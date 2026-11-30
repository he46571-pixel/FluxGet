use crate::models::BatchUploadResult;
use anyhow::{Context, Result};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use futures_util::StreamExt;
use parking_lot::RwLock;
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex as AsyncMutex, Semaphore};
use tokio_util::io::ReaderStream;
use tokio_util::sync::CancellationToken;
use url::Url;

const PROFILES_FILE: &str = "webdav_profiles.json";

/// RFC 3986 unreserved characters preserved in individual path segments; all others (incl. spaces, #, %, UTF-8) are percent-encoded.
const WEBDAV_SEGMENT_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

const PROPFIND_TEST_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:">
  <d:prop>
    <d:resourcetype/>
  </d:prop>
</d:propfind>"#;

const PROPFIND_LIST_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:">
  <d:prop>
    <d:resourcetype/>
    <d:getcontentlength/>
    <d:getlastmodified/>
    <d:getcontenttype/>
  </d:prop>
</d:propfind>"#;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavProfile {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub allow_insecure_tls: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavEntry {
    pub name: String,
    pub path: String,
    pub full_url: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<String>,
    #[serde(default)]
    pub modified_epoch_ms: Option<u64>,
    pub content_type: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavUploadProgress {
    pub uploading: bool,
    pub filename: String,
    pub uploaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub speed_bps: u64,
    #[serde(default)]
    pub completed_files: usize,
    #[serde(default)]
    pub total_files: usize,
    #[serde(default)]
    pub skipped_files: usize,
    #[serde(default)]
    pub active_threads: usize,
}

pub fn load_profiles(data_dir: &Path) -> Vec<WebDavProfile> {
    let path = data_dir.join(PROFILES_FILE);
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut list: Vec<WebDavProfile> = serde_json::from_str(&raw).unwrap_or_default();
    let mut needs_migration = false;
    for p in &mut list {
        if !p.password.is_empty() && !p.password.starts_with("dpapi:v1:") {
            needs_migration = true;
        }
        p.password = crate::platform::dpapi_unprotect_string(&p.password);
    }
    if needs_migration {
        let _ = save_profiles(data_dir, &list);
    }
    list
}

pub fn save_profiles(data_dir: &Path, profiles: &[WebDavProfile]) -> Result<()> {
    std::fs::create_dir_all(data_dir).context("無法建立 WebDAV 設定資料目錄")?;
    let protected: Vec<WebDavProfile> = profiles
        .iter()
        .map(|p| {
            let mut cloned = p.clone();
            cloned.password = crate::platform::dpapi_protect_string(&cloned.password);
            cloned
        })
        .collect();
    let path = data_dir.join(PROFILES_FILE);
    let json = serde_json::to_string_pretty(&protected).context("無法序列化 WebDAV 伺服器設定")?;
    std::fs::write(path, json).context("無法寫入 WebDAV 伺服器設定檔")?;
    Ok(())
}

pub fn upsert_profile(data_dir: &Path, mut profile: WebDavProfile) -> Result<WebDavProfile> {
    let cleaned_url = profile.base_url.trim().trim_end_matches('/').to_string();
    let parsed = Url::parse(&cleaned_url)
        .context("WebDAV 伺服器網址須為有效的 http:// 或 https:// 位址")?;
    if !matches!(parsed.scheme(), "http" | "https") {
        anyhow::bail!("WebDAV 伺服器網址僅支援 http:// 或 https:// 協定");
    }

    profile.base_url = cleaned_url;
    profile.name = profile.name.trim().to_string();
    if profile.name.is_empty() {
        profile.name = parsed
            .host_str()
            .map(|h| h.to_string())
            .unwrap_or_else(|| "WebDAV 伺服器".to_string());
    }
    profile.username = profile.username.trim().to_string();
    if profile.id.trim().is_empty() {
        profile.id = uuid::Uuid::new_v4().to_string();
    } else {
        profile.id = profile.id.trim().to_string();
    }

    let mut profiles = load_profiles(data_dir);
    if let Some(existing) = profiles.iter_mut().find(|p| p.id == profile.id) {
        *existing = profile.clone();
    } else {
        profiles.push(profile.clone());
    }
    save_profiles(data_dir, &profiles)?;
    Ok(profile)
}

pub fn delete_profile(data_dir: &Path, profile_id: &str) -> Result<()> {
    let mut profiles = load_profiles(data_dir);
    let before = profiles.len();
    profiles.retain(|p| p.id != profile_id);
    if profiles.len() != before {
        save_profiles(data_dir, &profiles)?;
    }
    Ok(())
}

pub fn find_profile(data_dir: &Path, profile_id: &str) -> Result<WebDavProfile> {
    load_profiles(data_dir)
        .into_iter()
        .find(|p| p.id == profile_id)
        .with_context(|| format!("找不到指定的 WebDAV 伺服器設定: {profile_id}"))
}

pub fn basic_auth_header(username: &str, password: &str) -> Option<String> {
    if username.is_empty() && password.is_empty() {
        return None;
    }
    let creds = format!("{username}:{password}");
    Some(format!("Basic {}", BASE64.encode(creds.as_bytes())))
}

pub fn join_webdav_url(base_url: &str, rel_path: &str) -> Result<String> {
    let cleaned_base = base_url.trim().trim_end_matches('/');
    let mut parsed = Url::parse(cleaned_base)
        .with_context(|| format!("無效的 WebDAV 基礎網址: {cleaned_base}"))?;

    let base_path = parsed.path().trim_end_matches('/').to_string();
    let mut full_path = base_path;

    for raw_seg in rel_path.split('/') {
        let seg = raw_seg.trim();
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            anyhow::bail!("無效的 WebDAV 路徑：不可包含 ..");
        }
        full_path.push('/');
        let encoded = utf8_percent_encode(seg, WEBDAV_SEGMENT_ENCODE_SET).to_string();
        full_path.push_str(&encoded);
    }

    if full_path.is_empty() {
        full_path.push('/');
    }
    parsed.set_path(&full_path);
    Ok(parsed.to_string())
}

fn join_dir_url(base_url: &str, rel_path: &str) -> Result<String> {
    let mut url = join_webdav_url(base_url, rel_path)?;
    if !url.ends_with('/') {
        url.push('/');
    }
    Ok(url)
}

pub(crate) fn build_client(allow_insecure_tls: bool, timeout_secs: u64) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(timeout_secs))
        .danger_accept_invalid_certs(allow_insecure_tls)
        .user_agent("FluxGet/0.6 WebDAV")
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .context("無法初始化 WebDAV HTTP 用戶端")
}

pub(crate) fn map_webdav_status_error(status: reqwest::StatusCode, action: &str) -> anyhow::Error {
    match status.as_u16() {
        401 => anyhow::anyhow!("{action}失敗 (HTTP 401)：帳號或密碼錯誤，請檢查 WebDAV 認證資訊"),
        403 => anyhow::anyhow!("{action}失敗 (HTTP 403)：伺服器拒絕存取，請確認帳號權限"),
        404 => anyhow::anyhow!("{action}失敗 (HTTP 404)：找不到指定路徑，請確認基礎網址是否包含 /dav 或共用資料夾名稱"),
        405 => anyhow::anyhow!("{action}失敗 (HTTP 405)：目標網址不支援 WebDAV PROPFIND 方法，請確認是否已開啟 WebDAV 服務"),
        409 => anyhow::anyhow!("{action}失敗 (HTTP 409)：目標上層目錄不存在或路徑衝突"),
        507 => anyhow::anyhow!("{action}失敗 (HTTP 507)：遠端 NAS / 雲端硬碟剩餘空間不足"),
        code => anyhow::anyhow!("{action}失敗 (HTTP {code} {})", status.canonical_reason().unwrap_or("")),
    }
}

pub async fn test_connection(profile: &WebDavProfile) -> Result<String> {
    let url = join_dir_url(&profile.base_url, "/")?;
    let client = build_client(profile.allow_insecure_tls, 60)?;
    let method = reqwest::Method::from_bytes(b"PROPFIND")?;

    let mut req = client
        .request(method, &url)
        .header("Depth", "0")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(PROPFIND_TEST_BODY);

    if let Some(auth) = basic_auth_header(&profile.username, &profile.password) {
        req = req.header("Authorization", auth);
    }

    let resp = req.send().await.map_err(|e| {
        if e.is_timeout() {
            anyhow::anyhow!("WebDAV 連線逾時，請檢查伺服器 IP、連接埠或防火牆設定")
        } else {
            anyhow::anyhow!("無法連線至 WebDAV 伺服器 ({url})：{e}")
        }
    })?;

    let status = resp.status();
    if matches!(status.as_u16(), 200 | 204 | 207) {
        Ok(format!(
            "連線成功 (HTTP {} {})",
            status.as_u16(),
            status.canonical_reason().unwrap_or("OK")
        ))
    } else {
        Err(map_webdav_status_error(status, "WebDAV 連線測試"))
    }
}

pub async fn list_directory(profile: &WebDavProfile, rel_path: &str) -> Result<Vec<WebDavEntry>> {
    let url = join_dir_url(&profile.base_url, rel_path)?;
    let client = build_client(profile.allow_insecure_tls, 120)?;
    let method = reqwest::Method::from_bytes(b"PROPFIND")?;

    let mut req = client
        .request(method, &url)
        .header("Depth", "1")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(PROPFIND_LIST_BODY);

    if let Some(auth) = basic_auth_header(&profile.username, &profile.password) {
        req = req.header("Authorization", auth);
    }

    let resp = req
        .send()
        .await
        .with_context(|| format!("無法讀取 WebDAV 目錄 ({url})"))?;
    let status = resp.status();
    if !matches!(status.as_u16(), 200 | 207) {
        return Err(map_webdav_status_error(status, "讀取 WebDAV 目錄"));
    }

    let xml = resp.text().await.context("無法讀取 WebDAV 回應內容")?;
    parse_multistatus_xml(&xml, profile, rel_path)
}

/// Bounded concurrent recursive WebDAV PROPFIND search (#01, #04).
/// Traverses breadth-first with `Semaphore(4)`, depth cap `max_depth.clamp(1, 10)`,
/// entry limit `max_entries`, visited-path loop protection, and cancellation support.
pub async fn list_directory_recursive(
    profile: &WebDavProfile,
    rel_path: &str,
    max_depth: usize,
    max_entries: usize,
    cancel: CancellationToken,
) -> Result<(Vec<WebDavEntry>, bool)> {
    let depth_cap = max_depth.clamp(1, 10);
    let entry_cap = max_entries.max(1);
    let semaphore = Arc::new(Semaphore::new(4));
    let client = build_client(profile.allow_insecure_tls, 60)?;

    let mut all_entries = Vec::new();
    let mut visited = HashSet::new();
    let start = normalize_rel_path(rel_path);
    visited.insert(start.clone());
    let mut frontier = vec![start];
    let mut current_depth = 0usize;
    let mut truncated = false;

    while !frontier.is_empty() && current_depth <= depth_cap {
        if cancel.is_cancelled() {
            anyhow::bail!("WebDAV 遞迴搜尋已取消");
        }
        let mut futs = Vec::with_capacity(frontier.len());
        for dir_path in frontier.drain(..) {
            let sem = semaphore.clone();
            let cli = client.clone();
            let prof = profile.clone();
            let tok = cancel.clone();
            futs.push(async move {
                let _permit = tokio::select! {
                    _ = tok.cancelled() => return Err(anyhow::anyhow!("WebDAV 遞迴搜尋已取消")),
                    p = sem.acquire_owned() => p.map_err(|_| anyhow::anyhow!("Semaphore closed"))?,
                };
                if tok.is_cancelled() {
                    anyhow::bail!("WebDAV 遞迴搜尋已取消");
                }
                let url = join_dir_url(&prof.base_url, &dir_path)?;
                let method = reqwest::Method::from_bytes(b"PROPFIND")?;
                let mut req = cli
                    .request(method, &url)
                    .header("Depth", "1")
                    .header("Content-Type", "application/xml; charset=utf-8")
                    .body(PROPFIND_LIST_BODY);
                if let Some(auth) = basic_auth_header(&prof.username, &prof.password) {
                    req = req.header("Authorization", auth);
                }
                let resp = tokio::select! {
                    _ = tok.cancelled() => return Err(anyhow::anyhow!("WebDAV 遞迴搜尋已取消")),
                    r = req.send() => r.with_context(|| format!("無法讀取 WebDAV 目錄 ({url})"))?,
                };
                let status = resp.status();
                if !matches!(status.as_u16(), 200 | 207) {
                    return Err(map_webdav_status_error(status, "讀取 WebDAV 目錄"));
                }
                let xml = resp.text().await.context("無法讀取 WebDAV 回應內容")?;
                parse_multistatus_xml(&xml, &prof, &dir_path)
            });
        }

        let results = futures_util::future::join_all(futs).await;
        if cancel.is_cancelled() {
            anyhow::bail!("WebDAV 遞迴搜尋已取消");
        }

        let mut next_frontier = Vec::new();
        for res in results {
            let Ok(dir_entries) = res else {
                // Propagate fatal error on root depth; tolerate unreadable subdirs
                if current_depth == 0 {
                    return Err(res.unwrap_err());
                }
                continue;
            };
            for entry in dir_entries {
                if all_entries.len() >= entry_cap {
                    truncated = true;
                    break;
                }
                let is_dir = entry.is_dir;
                let path_key = normalize_rel_path(&entry.path);
                if is_dir && current_depth < depth_cap && visited.insert(path_key) {
                    next_frontier.push(entry.path.clone());
                }
                all_entries.push(entry);
            }
            if truncated {
                break;
            }
        }
        if truncated {
            break;
        }
        frontier = next_frontier;
        current_depth += 1;
    }

    Ok((all_entries, truncated))
}

struct UploadResetGuard(Option<Arc<RwLock<WebDavUploadProgress>>>);

impl Drop for UploadResetGuard {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let mut g = p.write();
            g.uploading = false;
            g.speed_bps = 0;
        }
    }
}

pub async fn upload_file(
    profile: &WebDavProfile,
    remote_dir: &str,
    local_path: &Path,
    remote_filename: Option<&str>,
) -> Result<String> {
    upload_file_with_progress(profile, remote_dir, local_path, remote_filename, None).await
}

pub async fn upload_file_with_progress(
    profile: &WebDavProfile,
    remote_dir: &str,
    local_path: &Path,
    remote_filename: Option<&str>,
    progress: Option<Arc<RwLock<WebDavUploadProgress>>>,
) -> Result<String> {
    if !local_path.exists() {
        anyhow::bail!("本機檔案不存在：{}", local_path.display());
    }

    let filename = match remote_filename {
        Some(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => local_path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .ok_or_else(|| anyhow::anyhow!("無法取得本機檔名"))?
            .to_string(),
    };

    let clean_dir = normalize_rel_path(remote_dir);
    let target_rel = if clean_dir == "/" {
        format!("/{filename}")
    } else {
        format!("{clean_dir}/{filename}")
    };
    let target_url = join_webdav_url(&profile.base_url, &target_rel)?;

    let file = tokio::fs::File::open(local_path)
        .await
        .with_context(|| format!("無法開啟本機檔案進行上傳：{}", local_path.display()))?;
    let size = file.metadata().await?.len();

    if let Some(p) = &progress {
        let mut g = p.write();
        *g = WebDavUploadProgress {
            uploading: true,
            filename: filename.clone(),
            uploaded_bytes: 0,
            total_bytes: size,
            percent: 0.0,
            speed_bps: 0,
            completed_files: 0,
            total_files: 1,
            skipped_files: 0,
            active_threads: 1,
        };
    }
    let _guard = UploadResetGuard(progress.clone());

    let client = build_client(profile.allow_insecure_tls, 3600)?;
    let dir_cache = Arc::new(AsyncMutex::new(HashSet::<String>::new()));
    ensure_remote_dir_chain(&client, profile, &clean_dir, &dir_cache).await?;
    let started = Instant::now();
    let uploaded_atomic = Arc::new(AtomicU64::new(0));
    stream_put_file(
        &client,
        profile,
        &target_url,
        file,
        size,
        uploaded_atomic,
        size,
        started,
        progress.clone(),
    )
    .await?;

    if let Some(p) = &progress {
        let mut g = p.write();
        g.uploaded_bytes = size;
        g.percent = 100.0;
        g.completed_files = 1;
    }
    Ok(target_url)
}

#[allow(clippy::too_many_arguments)]
async fn stream_put_file(
    client: &reqwest::Client,
    profile: &WebDavProfile,
    target_url: &str,
    file: tokio::fs::File,
    size: u64,
    aggregate_uploaded: Arc<AtomicU64>,
    aggregate_total: u64,
    started: Instant,
    progress: Option<Arc<RwLock<WebDavUploadProgress>>>,
) -> Result<()> {
    let stream = ReaderStream::with_capacity(file, 2 * 1024 * 1024).map(move |chunk| {
        if let Ok(ref bytes) = chunk {
            let now_total = aggregate_uploaded
                .fetch_add(bytes.len() as u64, Ordering::Relaxed)
                .saturating_add(bytes.len() as u64);
            if let Some(p) = &progress {
                let elapsed = started.elapsed().as_secs_f64().max(0.05);
                let mut g = p.write();
                g.uploaded_bytes = now_total;
                g.total_bytes = aggregate_total;
                g.percent = if aggregate_total > 0 {
                    ((now_total as f64 / aggregate_total as f64) * 100.0).min(100.0)
                } else {
                    100.0
                };
                g.speed_bps = (now_total as f64 / elapsed) as u64;
            }
        }
        chunk
    });
    let body = reqwest::Body::wrap_stream(stream);

    let mut req = client
        .put(target_url)
        .header("Content-Length", size)
        .header("Content-Type", "application/octet-stream")
        .body(body);

    if let Some(auth) = basic_auth_header(&profile.username, &profile.password) {
        req = req.header("Authorization", auth);
    }

    let resp = req
        .send()
        .await
        .with_context(|| format!("上傳檔案至 WebDAV 失敗 ({target_url})"))?;
    let status = resp.status();
    if status.is_success() {
        Ok(())
    } else {
        Err(map_webdav_status_error(status, "上傳檔案至 WebDAV"))
    }
}

pub(crate) async fn ensure_remote_dir_chain(
    client: &reqwest::Client,
    profile: &WebDavProfile,
    rel_dir: &str,
    cache: &AsyncMutex<HashSet<String>>,
) -> Result<()> {
    let clean = normalize_rel_path(rel_dir);
    if clean == "/" {
        return Ok(());
    }
    let mkcol = reqwest::Method::from_bytes(b"MKCOL")?;
    let mut cur = String::new();
    for seg in clean.split('/').filter(|s| !s.is_empty()) {
        cur.push('/');
        cur.push_str(seg);
        {
            let guard = cache.lock().await;
            if guard.contains(&cur) {
                continue;
            }
        }
        let dir_url = join_dir_url(&profile.base_url, &cur)?;
        let mut req = client.request(mkcol.clone(), &dir_url);
        if let Some(auth) = basic_auth_header(&profile.username, &profile.password) {
            req = req.header("Authorization", auth);
        }
        if let Ok(resp) = req.send().await {
            let code = resp.status().as_u16();
            if matches!(code, 200 | 201 | 204 | 301 | 302 | 405) {
                cache.lock().await.insert(cur.clone());
            }
        }
    }
    Ok(())
}

pub(crate) async fn remote_file_exists(
    client: &reqwest::Client,
    profile: &WebDavProfile,
    target_url: &str,
) -> bool {
    let mut req = client.head(target_url);
    if let Some(auth) = basic_auth_header(&profile.username, &profile.password) {
        req = req.header("Authorization", auth);
    }
    match req.send().await {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}

/// Uploads multiple local files and/or folders concurrently to WebDAV, preserving subdirectories.
pub async fn upload_paths_concurrent(
    profile: &WebDavProfile,
    remote_dir: &str,
    local_paths: &[String],
    concurrency: usize,
    overwrite: bool,
    progress: Option<Arc<RwLock<WebDavUploadProgress>>>,
) -> Result<BatchUploadResult> {
    let items = crate::platform::collect_local_upload_items(local_paths)?;
    if items.is_empty() {
        anyhow::bail!("所選路徑中沒有可上傳的檔案");
    }

    let threads = concurrency.clamp(1, 16);
    let total_files = items.len();
    let total_bytes: u64 = items.iter().map(|(_, _, s)| *s).sum();

    if let Some(p) = &progress {
        let mut g = p.write();
        *g = WebDavUploadProgress {
            uploading: true,
            filename: format!("準備並發上傳 {total_files} 個檔案 ({threads} 線程)..."),
            uploaded_bytes: 0,
            total_bytes,
            percent: 0.0,
            speed_bps: 0,
            completed_files: 0,
            total_files,
            skipped_files: 0,
            active_threads: threads,
        };
    }
    let _guard = UploadResetGuard(progress.clone());

    let client = build_client(profile.allow_insecure_tls, 3600)?;
    let base_remote = normalize_rel_path(remote_dir);
    let dir_cache = Arc::new(AsyncMutex::new(HashSet::<String>::new()));
    let _ = ensure_remote_dir_chain(&client, profile, &base_remote, &dir_cache).await;

    let started = Instant::now();
    let agg_uploaded = Arc::new(AtomicU64::new(0));
    let ok_count = Arc::new(AtomicUsize::new(0));
    let skip_count = Arc::new(AtomicUsize::new(0));
    let fail_count = Arc::new(AtomicUsize::new(0));
    let errors = Arc::new(AsyncMutex::new(Vec::<String>::new()));

    let profile_cloned = profile.clone();
    futures_util::stream::iter(items.into_iter().map(Ok::<_, anyhow::Error>))
        .for_each_concurrent(threads, |res| {
            let client = client.clone();
            let profile = profile_cloned.clone();
            let base_remote = base_remote.clone();
            let dir_cache = dir_cache.clone();
            let agg_uploaded = agg_uploaded.clone();
            let ok_count = ok_count.clone();
            let skip_count = skip_count.clone();
            let fail_count = fail_count.clone();
            let errors = errors.clone();
            let progress = progress.clone();
            async move {
                let Ok((local_file, rel_subpath, size)) = res else {
                    return;
                };
                let full_rel = if base_remote == "/" {
                    format!("/{rel_subpath}")
                } else {
                    format!("{base_remote}/{rel_subpath}")
                };
                if let Some((parent, _)) = full_rel.rsplit_once('/') {
                    let parent_dir = if parent.is_empty() { "/" } else { parent };
                    let _ = ensure_remote_dir_chain(&client, &profile, parent_dir, &dir_cache).await;
                }
                let target_url = match join_webdav_url(&profile.base_url, &full_rel) {
                    Ok(u) => u,
                    Err(e) => {
                        fail_count.fetch_add(1, Ordering::Relaxed);
                        errors.lock().await.push(format!("{rel_subpath}: {e}"));
                        return;
                    }
                };

                if !overwrite && remote_file_exists(&client, &profile, &target_url).await {
                    skip_count.fetch_add(1, Ordering::Relaxed);
                    agg_uploaded.fetch_add(size, Ordering::Relaxed);
                    if let Some(p) = &progress {
                        let mut g = p.write();
                        g.skipped_files = skip_count.load(Ordering::Relaxed);
                        g.completed_files = ok_count.load(Ordering::Relaxed);
                    }
                    return;
                }

                if let Some(p) = &progress {
                    p.write().filename = rel_subpath.clone();
                }

                match tokio::fs::File::open(&local_file).await {
                    Ok(f) => {
                        match stream_put_file(
                            &client,
                            &profile,
                            &target_url,
                            f,
                            size,
                            agg_uploaded.clone(),
                            total_bytes,
                            started,
                            progress.clone(),
                        )
                        .await
                        {
                            Ok(()) => {
                                let c = ok_count.fetch_add(1, Ordering::Relaxed) + 1;
                                if let Some(p) = &progress {
                                    p.write().completed_files = c;
                                }
                            }
                            Err(e) => {
                                fail_count.fetch_add(1, Ordering::Relaxed);
                                errors.lock().await.push(format!("{rel_subpath}: {e}"));
                            }
                        }
                    }
                    Err(e) => {
                        fail_count.fetch_add(1, Ordering::Relaxed);
                        errors.lock().await.push(format!("{rel_subpath}: {e}"));
                    }
                }
            }
        })
        .await;

    let errs = errors.lock().await.clone();
    Ok(BatchUploadResult {
        uploaded: ok_count.load(Ordering::Relaxed),
        skipped: skip_count.load(Ordering::Relaxed),
        failed: fail_count.load(Ordering::Relaxed),
        total_bytes,
        errors: errs,
    })
}

pub(crate) fn normalize_rel_path(raw: &str) -> String {
    let parts: Vec<&str> = raw
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if parts.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", parts.join("/"))
    }
}

fn collapse_slashes(raw: &str) -> String {
    let parts: Vec<&str> = raw.split('/').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", parts.join("/"))
    }
}

/// Namespace-agnostic WebDAV multi-status XML parser for Synology, QNAP, OpenList, Alist, Nextcloud & Nginx.
pub fn parse_multistatus_xml(
    xml: &str,
    profile: &WebDavProfile,
    req_rel_path: &str,
) -> Result<Vec<WebDavEntry>> {
    let base_parsed = Url::parse(profile.base_url.trim().trim_end_matches('/'))
        .context("無效的 WebDAV 基礎網址")?;
    let decoded_base_raw = percent_decode_str(base_parsed.path())
        .decode_utf8_lossy()
        .to_string();
    let norm_base = collapse_slashes(&decoded_base_raw);
    let norm_req = normalize_rel_path(req_rel_path);

    let mut entries = Vec::new();
    let mut seen_paths = std::collections::HashSet::new();

    for resp_xml in extract_elements(xml, "response") {
        let raw_href = extract_elements(resp_xml, "href")
            .into_iter()
            .map(decode_xml_text)
            .find(|s| !s.is_empty());
        let Some(href) = raw_href else {
            continue;
        };

        let href_path_raw = if href.to_ascii_lowercase().starts_with("http://")
            || href.to_ascii_lowercase().starts_with("https://")
        {
            match Url::parse(&href) {
                Ok(u) => u.path().to_string(),
                Err(_) => continue,
            }
        } else {
            href.split(['?', '#']).next().unwrap_or("").to_string()
        };

        let had_trailing_slash = href_path_raw.ends_with('/');
        let decoded_href = percent_decode_str(&href_path_raw)
            .decode_utf8_lossy()
            .to_string();
        let norm_href = if decoded_href.starts_with('/') {
            collapse_slashes(&decoded_href)
        } else if norm_req == "/" {
            collapse_slashes(&format!("/{decoded_href}"))
        } else {
            collapse_slashes(&format!("{norm_req}/{decoded_href}"))
        };

        let entry_rel = if norm_base != "/" {
            if norm_href == norm_base {
                "/".to_string()
            } else if let Some(rest) = norm_href.strip_prefix(&format!("{norm_base}/")) {
                normalize_rel_path(rest)
            } else {
                normalize_rel_path(&norm_href)
            }
        } else {
            normalize_rel_path(&norm_href)
        };

        // Skip root and requested self-directory entry
        if entry_rel == "/" || entry_rel == norm_req {
            continue;
        }

        let name = entry_rel
            .rsplit('/')
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }

        let has_collection = extract_elements(resp_xml, "resourcetype")
            .into_iter()
            .any(has_collection_tag);

        let content_len_text = extract_first_non_empty(resp_xml, "getcontentlength");
        let parsed_size = content_len_text
            .as_deref()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);

        let content_type = extract_first_non_empty(resp_xml, "getcontenttype");
        let is_dir = has_collection
            || (had_trailing_slash && content_len_text.is_none())
            || content_type
                .as_deref()
                .map(|ct| ct.to_ascii_lowercase().contains("directory"))
                .unwrap_or(false);

        let size = if is_dir { 0 } else { parsed_size };
        let modified = extract_first_non_empty(resp_xml, "getlastmodified");
        let modified_epoch_ms = modified.as_deref().and_then(parse_webdav_date_ms);

        if !seen_paths.insert(entry_rel.clone()) {
            continue;
        }

        let full_url = join_webdav_url(&profile.base_url, &entry_rel)?;
        entries.push(WebDavEntry {
            name,
            path: entry_rel,
            full_url,
            is_dir,
            size,
            modified,
            modified_epoch_ms,
            content_type,
        });
    }

    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    Ok(entries)
}

fn extract_first_non_empty(xml: &str, local_name: &str) -> Option<String> {
    extract_elements(xml, local_name)
        .into_iter()
        .map(decode_xml_text)
        .find(|s| !s.is_empty())
}

fn local_tag_name(raw_tag: &str) -> &str {
    match raw_tag.rsplit_once(':') {
        Some((_, local)) => local,
        None => raw_tag,
    }
}

/// Finds the byte index right after the closing `>` of a tag starting at `tag_start` (after `<`),
/// respecting quoted attribute values, and reports whether it is self-closing (`/>`).
fn scan_tag_end(bytes: &[u8], mut idx: usize) -> Option<(usize, bool)> {
    let mut quote: Option<u8> = None;
    let mut last_non_ws: u8 = 0;
    while idx < bytes.len() {
        let ch = bytes[idx];
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else {
            if ch == b'"' || ch == b'\'' {
                quote = Some(ch);
            } else if ch == b'>' {
                return Some((idx + 1, last_non_ws == b'/'));
            }
            if !ch.is_ascii_whitespace() {
                last_non_ws = ch;
            }
        }
        idx += 1;
    }
    None
}

fn find_bytes(haystack: &[u8], start: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || start + needle.len() > haystack.len() {
        return None;
    }
    haystack[start..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|pos| start + pos)
}

fn extract_elements<'a>(xml: &'a str, target_local: &str) -> Vec<&'a str> {
    let bytes = xml.as_bytes();
    let mut results = Vec::new();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"<!--") {
            i = find_bytes(bytes, i + 4, b"-->")
                .map(|p| p + 3)
                .unwrap_or(bytes.len());
            continue;
        }
        if bytes[i..].starts_with(b"<![CDATA[") {
            i = find_bytes(bytes, i + 9, b"]]>")
                .map(|p| p + 3)
                .unwrap_or(bytes.len());
            continue;
        }
        if bytes[i..].starts_with(b"<?") || bytes[i..].starts_with(b"<!") {
            i = scan_tag_end(bytes, i + 2)
                .map(|(end, _)| end)
                .unwrap_or(bytes.len());
            continue;
        }
        if i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i = scan_tag_end(bytes, i + 2)
                .map(|(end, _)| end)
                .unwrap_or(bytes.len());
            continue;
        }

        let name_start = i + 1;
        let mut name_end = name_start;
        while name_end < bytes.len()
            && !bytes[name_end].is_ascii_whitespace()
            && bytes[name_end] != b'>'
            && bytes[name_end] != b'/'
        {
            name_end += 1;
        }
        let raw_name = &xml[name_start..name_end];
        let Some((open_end, self_closing)) = scan_tag_end(bytes, name_end) else {
            break;
        };

        if !self_closing && local_tag_name(raw_name).eq_ignore_ascii_case(target_local) {
            let content_start = open_end;
            let mut depth = 1usize;
            let mut j = open_end;
            let mut content_end = None;

            while j < bytes.len() {
                if bytes[j] != b'<' {
                    j += 1;
                    continue;
                }
                if bytes[j..].starts_with(b"<!--") {
                    j = find_bytes(bytes, j + 4, b"-->")
                        .map(|p| p + 3)
                        .unwrap_or(bytes.len());
                    continue;
                }
                if bytes[j..].starts_with(b"<![CDATA[") {
                    j = find_bytes(bytes, j + 9, b"]]>")
                        .map(|p| p + 3)
                        .unwrap_or(bytes.len());
                    continue;
                }
                if bytes[j..].starts_with(b"<?") || bytes[j..].starts_with(b"<!") {
                    j = scan_tag_end(bytes, j + 2)
                        .map(|(end, _)| end)
                        .unwrap_or(bytes.len());
                    continue;
                }

                let is_close = j + 1 < bytes.len() && bytes[j + 1] == b'/';
                let inner_name_start = if is_close { j + 2 } else { j + 1 };
                let mut inner_name_end = inner_name_start;
                while inner_name_end < bytes.len()
                    && !bytes[inner_name_end].is_ascii_whitespace()
                    && bytes[inner_name_end] != b'>'
                    && bytes[inner_name_end] != b'/'
                {
                    inner_name_end += 1;
                }
                let inner_name = &xml[inner_name_start..inner_name_end];
                let Some((tag_end, inner_self_closing)) = scan_tag_end(bytes, inner_name_end) else {
                    break;
                };

                if local_tag_name(inner_name).eq_ignore_ascii_case(target_local) {
                    if is_close {
                        depth -= 1;
                        if depth == 0 {
                            content_end = Some(j);
                            i = tag_end;
                            break;
                        }
                    } else if !inner_self_closing {
                        depth += 1;
                    }
                }
                j = tag_end;
            }

            if let Some(end) = content_end {
                results.push(&xml[content_start..end]);
                continue;
            }
        }

        i = open_end;
    }

    results
}

fn has_collection_tag(xml: &str) -> bool {
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"<!--") {
            i = find_bytes(bytes, i + 4, b"-->")
                .map(|p| p + 3)
                .unwrap_or(bytes.len());
            continue;
        }
        if i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            continue;
        }
        let name_start = i + 1;
        let mut name_end = name_start;
        while name_end < bytes.len()
            && !bytes[name_end].is_ascii_whitespace()
            && bytes[name_end] != b'>'
            && bytes[name_end] != b'/'
        {
            name_end += 1;
        }
        let raw_name = &xml[name_start..name_end];
        if local_tag_name(raw_name).eq_ignore_ascii_case("collection") {
            return true;
        }
        i = name_end;
    }
    false
}

fn decode_xml_text(raw: &str) -> String {
    let trimmed = raw.trim();
    let inner = if trimmed.starts_with("<![CDATA[") && trimmed.ends_with("]]>") && trimmed.len() >= 12 {
        &trimmed[9..trimmed.len() - 3]
    } else {
        trimmed
    };

    if !inner.contains('&') {
        return inner.trim().to_string();
    }

    let mut out = String::with_capacity(inner.len());
    let mut rest = inner;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let entity = &after[..semi];
            let decoded_char = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => entity[1..]
                    .parse::<u32>()
                    .ok()
                    .and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded_char {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// Howard Hinnant's civil-to-days algorithm (days since 1970-01-01).
fn days_from_civil(year: i64, month: u32, day: u32) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = month as i64;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn month_from_abbr(s: &str) -> Option<u32> {
    match s.to_ascii_lowercase().as_str() {
        "jan" | "january" => Some(1),
        "feb" | "february" => Some(2),
        "mar" | "march" => Some(3),
        "apr" | "april" => Some(4),
        "may" => Some(5),
        "jun" | "june" => Some(6),
        "jul" | "july" => Some(7),
        "aug" | "august" => Some(8),
        "sep" | "sept" | "september" => Some(9),
        "oct" | "october" => Some(10),
        "nov" | "november" => Some(11),
        "dec" | "december" => Some(12),
        _ => None,
    }
}

fn parse_hms(s: &str) -> Option<(u32, u32, u32)> {
    let mut parts = s.split(':');
    let h: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let sec_part = parts.next()?;
    let sec_str = sec_part.split('.').next().unwrap_or(sec_part);
    let sec: u32 = sec_str.parse().ok()?;
    if parts.next().is_some() || h > 23 || m > 59 || sec > 60 {
        return None;
    }
    Some((h, m, sec))
}

fn to_epoch_ms(year: i64, month: u32, day: u32, h: u32, m: u32, s: u32, frac_ms: i64, tz_offset_secs: i64) -> Option<u64> {
    let days = days_from_civil(year, month, day)?;
    let secs = days * 86_400 + (h as i64) * 3600 + (m as i64) * 60 + (s as i64) - tz_offset_secs;
    let ms = secs.checked_mul(1000)?.checked_add(frac_ms)?;
    if ms < 0 {
        None
    } else {
        Some(ms as u64)
    }
}

/// Parses WebDAV & Google Drive timestamps (RFC 1123, RFC 850, asctime, ISO 8601 / RFC 3339) into UTC epoch ms.
pub fn parse_webdav_date_ms(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }

    // 1. ISO 8601 / RFC 3339: YYYY-MM-DD[T| ]HH:MM:SS[.fff][Z|+HH:MM|-HH:MM|+HHMM]
    if s.len() >= 19 && s.as_bytes().get(4) == Some(&b'-') && s.as_bytes().get(7) == Some(&b'-') {
        let year: i64 = s[0..4].parse().ok()?;
        let month: u32 = s[5..7].parse().ok()?;
        let day: u32 = s[8..10].parse().ok()?;
        let sep = s.as_bytes().get(10).copied()?;
        if sep == b'T' || sep == b't' || sep == b' ' {
            let rest = &s[11..];
            // Split time vs timezone suffix
            let (time_part, tz_offset_secs) = if let Some(no_z) = rest.strip_suffix(['Z', 'z']) {
                (no_z, 0i64)
            } else if let Some(pos) = rest.rfind(['+', '-']) {
                let (tp, tz) = rest.split_at(pos);
                let sign = if tz.starts_with('-') { -1i64 } else { 1i64 };
                let tz_digits = tz[1..].replace(':', "");
                if tz_digits.len() == 4 {
                    let tzh: i64 = tz_digits[0..2].parse().ok()?;
                    let tzm: i64 = tz_digits[2..4].parse().ok()?;
                    (tp, sign * (tzh * 3600 + tzm * 60))
                } else if tz_digits.len() == 2 {
                    let tzh: i64 = tz_digits[0..2].parse().ok()?;
                    (tp, sign * tzh * 3600)
                } else {
                    return None;
                }
            } else {
                (rest, 0i64)
            };

            let (hms_str, frac_ms) = if let Some((hms, frac)) = time_part.split_once('.') {
                let digits: String = frac.chars().take(3).collect();
                let mut ms_val: i64 = digits.parse().unwrap_or(0);
                for _ in digits.len()..3 {
                    ms_val *= 10;
                }
                (hms, ms_val)
            } else {
                (time_part, 0)
            };

            let (h, m, sec) = parse_hms(hms_str)?;
            return to_epoch_ms(year, month, day, h, m, sec, frac_ms, tz_offset_secs);
        }
    }

    // 2. RFC 1123 / RFC 850: "Wed, 21 Oct 2015 07:28:00 GMT" or "Wednesday, 21-Oct-15 07:28:00 GMT"
    if let Some((_, after_comma)) = s.split_once(',') {
        let parts: Vec<&str> = after_comma.split_whitespace().collect();
        if parts.len() >= 4 {
            // RFC 850: "21-Oct-15 07:28:00 GMT"
            if parts[0].contains('-') && parts.len() >= 3 {
                let dmy: Vec<&str> = parts[0].split('-').collect();
                if dmy.len() == 3 {
                    let day: u32 = dmy[0].parse().ok()?;
                    let month = month_from_abbr(dmy[1])?;
                    let yr_raw: i64 = dmy[2].parse().ok()?;
                    let year = if yr_raw < 100 {
                        if yr_raw >= 70 { 1900 + yr_raw } else { 2000 + yr_raw }
                    } else {
                        yr_raw
                    };
                    let (h, m, sec) = parse_hms(parts[1])?;
                    let tz_offset = parse_rfc_tz(parts[2]).unwrap_or(0);
                    return to_epoch_ms(year, month, day, h, m, sec, 0, tz_offset);
                }
            }
            // RFC 1123: "21 Oct 2015 07:28:00 GMT"
            if parts.len() >= 5 {
                let day: u32 = parts[0].parse().ok()?;
                let month = month_from_abbr(parts[1])?;
                let year: i64 = parts[2].parse().ok()?;
                let (h, m, sec) = parse_hms(parts[3])?;
                let tz_offset = parse_rfc_tz(parts[4]).unwrap_or(0);
                return to_epoch_ms(year, month, day, h, m, sec, 0, tz_offset);
            }
        }
    }

    // 3. ANSI C asctime(): "Wed Oct 21 07:28:00 2015"
    let asctime_parts: Vec<&str> = s.split_whitespace().collect();
    if asctime_parts.len() == 5 {
        if let Some(month) = month_from_abbr(asctime_parts[1]) {
            let day: u32 = asctime_parts[2].parse().ok()?;
            let (h, m, sec) = parse_hms(asctime_parts[3])?;
            let year: i64 = asctime_parts[4].parse().ok()?;
            return to_epoch_ms(year, month, day, h, m, sec, 0, 0);
        }
    }

    None
}

fn parse_rfc_tz(tz: &str) -> Option<i64> {
    let t = tz.trim().to_ascii_uppercase();
    if matches!(t.as_str(), "GMT" | "UTC" | "UT" | "Z") {
        return Some(0);
    }
    if (t.starts_with('+') || t.starts_with('-')) && t.len() == 5 {
        let sign = if t.starts_with('-') { -1i64 } else { 1i64 };
        let h: i64 = t[1..3].parse().ok()?;
        let m: i64 = t[3..5].parse().ok()?;
        return Some(sign * (h * 3600 + m * 60));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_webdav_multistatus_xml() {
        let profile = WebDavProfile {
            id: "test".to_string(),
            name: "Synology / OpenList".to_string(),
            base_url: "https://nas.example.com:5006/dav".to_string(),
            username: "admin".to_string(),
            password: "secret".to_string(),
            allow_insecure_tls: true,
        };

        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<D:multistatus xmlns:D="DAV:">
  <D:response>
    <D:href>/dav/</D:href>
    <D:propstat>
      <D:prop>
        <D:resourcetype><D:collection/></D:resourcetype>
      </D:prop>
      <D:status>HTTP/1.1 200 OK</D:status>
    </D:propstat>
  </D:response>
  <D:response>
    <D:href>/dav/video%20archive.mp4</D:href>
    <D:propstat>
      <D:prop>
        <D:resourcetype/>
        <D:getcontentlength>10485760</D:getcontentlength>
        <D:getlastmodified>Fri, 27 Nov 2026 10:00:00 GMT</D:getlastmodified>
        <D:getcontenttype>video/mp4</D:getcontenttype>
      </D:prop>
      <D:status>HTTP/1.1 200 OK</D:status>
    </D:propstat>
  </D:response>
  <response xmlns="DAV:">
    <href>/dav/%E5%BD%B1%E9%9F%B3%26%E8%B3%87%E6%96%99%E5%A4%BE/</href>
    <propstat>
      <prop>
        <resourcetype><collection xmlns="DAV:"/></resourcetype>
      </prop>
      <status>HTTP/1.1 200 OK</status>
    </propstat>
  </response>
</D:multistatus>"#;

        let entries = parse_multistatus_xml(xml, &profile, "/").unwrap();
        assert_eq!(entries.len(), 2, "Should skip self entry and keep 2 items");
        // Folders sorted first
        assert!(entries[0].is_dir);
        assert_eq!(entries[0].name, "影音&資料夾");
        assert_eq!(entries[0].path, "/影音&資料夾");
        assert!(!entries[1].is_dir);
        assert_eq!(entries[1].name, "video archive.mp4");
        assert_eq!(entries[1].size, 10_485_760);
        assert_eq!(
            entries[1].full_url,
            "https://nas.example.com:5006/dav/video%20archive.mp4"
        );
        assert!(entries[1].modified_epoch_ms.is_some());
    }

    #[test]
    fn test_parse_webdav_date_formats() {
        let ms_rfc1123 = parse_webdav_date_ms("Wed, 21 Oct 2015 07:28:00 GMT").unwrap();
        let ms_rfc850 = parse_webdav_date_ms("Wednesday, 21-Oct-15 07:28:00 GMT").unwrap();
        let ms_asctime = parse_webdav_date_ms("Wed Oct 21 07:28:00 2015").unwrap();
        let ms_iso = parse_webdav_date_ms("2015-10-21T07:28:00Z").unwrap();
        assert_eq!(ms_rfc1123, 1445412480000);
        assert_eq!(ms_rfc850, ms_rfc1123);
        assert_eq!(ms_asctime, ms_rfc1123);
        assert_eq!(ms_iso, ms_rfc1123);

        let ms_iso_tz = parse_webdav_date_ms("2015-10-21T15:28:00.500+08:00").unwrap();
        assert_eq!(ms_iso_tz, ms_rfc1123 + 500);
        assert!(parse_webdav_date_ms("not a date").is_none());
    }

    #[tokio::test]
    async fn test_webdav_http_propfind_and_upload_e2e() -> Result<()> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();

        let uploaded_payload = std::sync::Arc::new(tokio::sync::Mutex::new(Vec::<u8>::new()));
        let auth_seen = std::sync::Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
        let payload_clone = uploaded_payload.clone();
        let auth_clone = auth_seen.clone();

        let server = tokio::spawn(async move {
            // Serve 4 requests: PROPFIND (Depth 0), PROPFIND (Depth 1), MKCOL, PUT
            for _ in 0..4 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let mut header_end = None;
                loop {
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        break;
                    }
                }
                let Some(hend) = header_end else { continue };
                let head_str = String::from_utf8_lossy(&buf[..hend]).to_string();
                let content_len = head_str
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            v.trim().parse::<usize>().ok()
                        } else {
                            None
                        }
                    })
                    .unwrap_or(0);
                while buf.len() < hend + content_len {
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                if let Some(auth_line) = head_str
                    .lines()
                    .find(|l| l.to_ascii_lowercase().starts_with("authorization:"))
                {
                    auth_clone.lock().await.push(auth_line.trim().to_string());
                }

                if head_str.starts_with("PROPFIND ") {
                    let xml_body = r#"<?xml version="1.0" encoding="utf-8"?>
<d:multistatus xmlns:d="DAV:">
  <d:response><d:href>/dav/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
  <d:response><d:href>/dav/nas_sample.bin</d:href><d:propstat><d:prop><d:resourcetype/><d:getcontentlength>4096</d:getcontentlength></d:prop></d:propstat></d:response>
</d:multistatus>"#;
                    let resp = format!(
                        "HTTP/1.1 207 Multi-Status\r\nContent-Type: application/xml; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        xml_body.len(),
                        xml_body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else if head_str.starts_with("MKCOL ") {
                    let resp = "HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else if head_str.starts_with("PUT ") {
                    *payload_clone.lock().await = buf[hend..hend + content_len].to_vec();
                    let resp = "HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = sock.write_all(resp.as_bytes()).await;
                }
            }
        });

        let profile = WebDavProfile {
            id: "e2e".to_string(),
            name: "Local NAS Mock".to_string(),
            base_url: format!("http://127.0.0.1:{port}/dav"),
            username: "alice".to_string(),
            password: "s3cr3t".to_string(),
            allow_insecure_tls: false,
        };

        let status_msg = test_connection(&profile).await?;
        assert!(status_msg.contains("207"), "Unexpected status: {status_msg}");

        let list = list_directory(&profile, "/").await?;
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "nas_sample.bin");
        assert_eq!(list[0].size, 4096);

        let tmp_dir = std::env::temp_dir().join(format!("fluxget_webdav_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_dir)?;
        let local_file = tmp_dir.join("upload_test.txt");
        let expected_bytes = b"FluxGet WebDAV Upload Verification Payload 123456";
        std::fs::write(&local_file, expected_bytes)?;

        let put_url = upload_file(&profile, "/backups", &local_file, None).await?;
        assert_eq!(put_url, format!("http://127.0.0.1:{port}/dav/backups/upload_test.txt"));

        let _ = server.await;
        assert_eq!(*uploaded_payload.lock().await, expected_bytes);
        let auth_headers = auth_seen.lock().await;
        assert_eq!(auth_headers.len(), 4);
        let expected_basic = basic_auth_header("alice", "s3cr3t").unwrap();
        assert!(auth_headers.iter().all(|h| h.contains(&expected_basic)));

        let _ = std::fs::remove_dir_all(&tmp_dir);
        Ok(())
    }
}
