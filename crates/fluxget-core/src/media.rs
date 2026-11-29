use crate::coordinator::{now_ms, CoordinatorDeps, ManagedTask};
use crate::models::{
    LogLevel, MediaFormatOption, MediaInstallProgress, MediaPlaylistItem, MediaProbeResult,
    MediaToolsStatus, TaskStatus,
};
use anyhow::{Context, Result};
use futures_util::StreamExt;
use parking_lot::RwLock;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn create_hidden_command(program: &OsStr) -> Command {
    let mut cmd = Command::new(program);
    cmd.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub fn is_media_platform_url(raw_url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw_url.trim()) else {
        return false;
    };
    let host = parsed
        .host_str()
        .unwrap_or("")
        .to_ascii_lowercase();
    let path = parsed.path().to_ascii_lowercase();

    let platform_hosts = [
        "youtube.com",
        "youtu.be",
        "music.youtube.com",
        "bilibili.com",
        "b23.tv",
        "x.com",
        "twitter.com",
        "instagram.com",
        "tiktok.com",
        "facebook.com",
        "fb.watch",
        "twitch.tv",
        "vimeo.com",
        "soundcloud.com",
        "dailymotion.com",
        "nicovideo.jp",
    ];

    if platform_hosts
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
    {
        return true;
    }

    path.ends_with(".m3u8") || path.ends_with(".mpd")
}

fn tool_executable_names() -> (&'static str, &'static str) {
    if cfg!(target_os = "windows") {
        ("yt-dlp.exe", "ffmpeg.exe")
    } else {
        ("yt-dlp", "ffmpeg")
    }
}

fn find_in_path(exe_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn resolve_tool_paths(bin_dir: &Path) -> (Option<PathBuf>, Option<PathBuf>) {
    let (yt_name, ff_name) = tool_executable_names();

    let local_yt = bin_dir.join(yt_name);
    let yt = if local_yt.is_file() {
        Some(local_yt)
    } else {
        find_in_path(yt_name)
    };

    let local_ff = bin_dir.join(ff_name);
    let ff = if local_ff.is_file() {
        Some(local_ff)
    } else {
        find_in_path(ff_name)
    };

    (yt, ff)
}

async fn read_tool_version(path: &Path, arg: &str) -> Option<String> {
    let mut cmd = create_hidden_command(path.as_os_str());
    cmd.arg(arg).stdout(Stdio::piped()).stderr(Stdio::null());
    let output = tokio::time::timeout(Duration::from_secs(4), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let first_line = text.lines().next()?.trim();
    if first_line.is_empty() {
        None
    } else {
        Some(first_line.chars().take(64).collect())
    }
}

pub async fn get_media_tools_status(bin_dir: &Path) -> MediaToolsStatus {
    let (yt_path, ff_path) = resolve_tool_paths(bin_dir);
    let yt_ver = match &yt_path {
        Some(p) => read_tool_version(p, "--version").await,
        None => None,
    };
    let ff_ver = match &ff_path {
        Some(p) => read_tool_version(p, "-version").await,
        None => None,
    };

    MediaToolsStatus {
        yt_dlp_installed: yt_path.is_some(),
        yt_dlp_version: yt_ver,
        yt_dlp_path: yt_path.map(|p| p.to_string_lossy().to_string()),
        ffmpeg_installed: ff_path.is_some(),
        ffmpeg_version: ff_ver,
        ffmpeg_path: ff_path.map(|p| p.to_string_lossy().to_string()),
        bin_dir: bin_dir.to_string_lossy().to_string(),
    }
}

struct InstallResetGuard {
    progress: Arc<RwLock<MediaInstallProgress>>,
}

impl Drop for InstallResetGuard {
    fn drop(&mut self) {
        self.progress.write().installing = false;
    }
}

async fn download_binary_to(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    progress: &Arc<RwLock<MediaInstallProgress>>,
    stage: &str,
    pct_start: f64,
    pct_end: f64,
) -> Result<()> {
    let tmp = dest.with_extension("download.tmp");
    let resp = client
        .get(url)
        .send()
        .await
        .with_context(|| format!("無法下載影音元件: {url}"))?;
    if !resp.status().is_success() {
        anyhow::bail!("下載影音元件失敗 (HTTP {}): {url}", resp.status().as_u16());
    }
    let total = resp.content_length().unwrap_or(0);
    {
        let mut g = progress.write();
        g.installing = true;
        g.stage = stage.to_string();
        g.downloaded_bytes = 0;
        g.total_bytes = total;
        g.percent = pct_start;
    }

    let mut file = tokio::fs::File::create(&tmp).await?;
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut last_update = std::time::Instant::now();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        file.write_all(&bytes).await?;
        downloaded += bytes.len() as u64;
        if last_update.elapsed() >= Duration::from_millis(80) || (total > 0 && downloaded >= total) {
            last_update = std::time::Instant::now();
            let pct = if total > 0 {
                pct_start + (downloaded as f64 / total as f64).min(1.0) * (pct_end - pct_start)
            } else {
                pct_start + ((pct_end - pct_start) * 0.5)
            };
            let mut g = progress.write();
            g.downloaded_bytes = downloaded;
            g.total_bytes = total;
            g.percent = pct;
        }
    }
    file.flush().await?;
    drop(file);

    if dest.exists() {
        let _ = tokio::fs::remove_file(dest).await;
    }
    tokio::fs::rename(&tmp, dest).await?;
    {
        let mut g = progress.write();
        g.downloaded_bytes = downloaded;
        g.total_bytes = total.max(downloaded);
        g.percent = pct_end;
    }
    Ok(())
}

pub async fn install_or_update_media_tools(
    client: &reqwest::Client,
    bin_dir: &Path,
    progress: Arc<RwLock<MediaInstallProgress>>,
) -> Result<MediaToolsStatus> {
    {
        let mut g = progress.write();
        g.installing = true;
        g.stage = "準備建立影音解析核心目錄...".to_string();
        g.downloaded_bytes = 0;
        g.total_bytes = 0;
        g.percent = 2.0;
    }
    let _guard = InstallResetGuard {
        progress: progress.clone(),
    };

    tokio::fs::create_dir_all(bin_dir)
        .await
        .with_context(|| format!("無法建立影音核心資料夾: {}", bin_dir.display()))?;

    let (_, existing_ff) = resolve_tool_paths(bin_dir);
    let need_ffmpeg = cfg!(target_os = "windows") && existing_ff.is_none();
    let yt_pct_end = if need_ffmpeg { 20.0 } else { 98.0 };

    let (yt_name, ff_name) = tool_executable_names();
    let yt_dest = bin_dir.join(yt_name);
    let yt_url = if cfg!(target_os = "windows") {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe"
    } else {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp"
    };
    download_binary_to(
        client,
        yt_url,
        &yt_dest,
        &progress,
        "正在下載 yt-dlp 解析核心...",
        3.0,
        yt_pct_end,
    )
    .await?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(&yt_dest) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = std::fs::set_permissions(&yt_dest, perms);
        }
    }

    if need_ffmpeg {
        #[cfg(target_os = "windows")]
        {
            let ff_zip = bin_dir.join("ffmpeg-release-essentials.zip");
            let extract_dir = bin_dir.join("ffmpeg-extract-tmp");
            if extract_dir.exists() {
                let _ = tokio::fs::remove_dir_all(&extract_dir).await;
            }
            let ff_url = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
            download_binary_to(
                client,
                ff_url,
                &ff_zip,
                &progress,
                "正在下載 ffmpeg 合併元件 (約 80~100 MB)...",
                20.0,
                88.0,
            )
            .await?;

            {
                let mut g = progress.write();
                g.stage = "正在解壓縮並安裝 ffmpeg.exe...".to_string();
                g.downloaded_bytes = 0;
                g.total_bytes = 0;
                g.percent = 90.0;
            }

            let zip_str = ff_zip.to_string_lossy().replace('\'', "''");
            let ext_str = extract_dir.to_string_lossy().replace('\'', "''");
            let ps_script = format!(
                "Expand-Archive -Path '{zip_str}' -DestinationPath '{ext_str}' -Force"
            );
            let mut ps = create_hidden_command(OsStr::new("powershell"));
            ps.args(["-NoProfile", "-NonInteractive", "-Command", &ps_script])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let out = ps.output().await.context("解壓縮 ffmpeg 失敗")?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                anyhow::bail!("解壓縮 ffmpeg 失敗: {err}");
            }

            if let Some(found_ff) = find_file_recursive(&extract_dir, ff_name) {
                let ff_dest = bin_dir.join(ff_name);
                if ff_dest.exists() {
                    let _ = tokio::fs::remove_file(&ff_dest).await;
                }
                tokio::fs::copy(&found_ff, &ff_dest).await?;
                if let Some(parent) = found_ff.parent() {
                    let ffprobe_src = parent.join("ffprobe.exe");
                    if ffprobe_src.is_file() {
                        let _ = tokio::fs::copy(&ffprobe_src, bin_dir.join("ffprobe.exe")).await;
                    }
                }
            } else {
                anyhow::bail!("在 ffmpeg 壓縮包中找不到 {ff_name}");
            }

            let _ = tokio::fs::remove_file(&ff_zip).await;
            let _ = tokio::fs::remove_dir_all(&extract_dir).await;
        }
    }

    {
        let mut g = progress.write();
        g.stage = "影音解析核心安裝完成！".to_string();
        g.percent = 100.0;
    }
    Ok(get_media_tools_status(bin_dir).await)
}

#[cfg(target_os = "windows")]
fn find_file_recursive(dir: &Path, filename: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file()
            && p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(filename))
        {
            return Some(p);
        } else if p.is_dir() {
            if let Some(found) = find_file_recursive(&p, filename) {
                return Some(found);
            }
        }
    }
    None
}

fn is_explicit_playlist_url(url: &str) -> bool {
    url.contains("/playlist") || (url.contains("list=") && !url.contains("watch?v="))
}

fn is_youtube_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("youtube.com/")
        || lower.contains("youtu.be/")
        || lower.contains("music.youtube.com/")
}

fn is_bilibili_url(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return false;
    };
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    host == "bilibili.com" || host.ends_with(".bilibili.com") || host == "b23.tv"
}

/// Normalizes Bilibili international locale URLs (e.g. `/zh-Hans/video/BV...?trackid=...`)
/// to canonical `https://www.bilibili.com/video/BV...` so yt-dlp's BiliBili extractor matches
/// instead of falling back to Generic HTML extraction.
pub fn normalize_media_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let Ok(mut parsed) = url::Url::parse(trimmed) else {
        return trimmed.to_string();
    };
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if host == "bilibili.com" || host.ends_with(".bilibili.com") {
        if host == "m.bilibili.com" || host == "bilibili.com" {
            let _ = parsed.set_host(Some("www.bilibili.com"));
        }
        let orig_path = parsed.path().to_string();
        let lower_path = orig_path.to_ascii_lowercase();
        let mut new_path = orig_path.clone();
        for prefix in ["/zh-hans/", "/zh-hant/", "/en/"] {
            if let Some(rest) = lower_path.strip_prefix(prefix) {
                if rest.starts_with("video/") || rest.starts_with("bangumi/") {
                    new_path = format!("/{}", &orig_path[prefix.len()..]);
                    break;
                }
            }
        }
        if new_path.ends_with('/') && new_path.len() > 1 {
            new_path.pop();
        }
        parsed.set_path(&new_path);

        let kept_pairs: Vec<(String, String)> = parsed
            .query_pairs()
            .filter(|(k, _)| matches!(k.as_ref(), "p" | "t"))
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        if kept_pairs.is_empty() {
            parsed.set_query(None);
        } else {
            let mut serializer = url::form_urlencoded::Serializer::new(String::new());
            for (k, v) in kept_pairs {
                serializer.append_pair(&k, &v);
            }
            let q = serializer.finish();
            parsed.set_query(Some(&q));
        }
    }
    parsed.to_string()
}

fn is_direct_stream_url(url: &str) -> bool {
    let clean = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
    clean.ends_with(".m3u8")
        || clean.ends_with(".mpd")
        || clean.ends_with(".mp4")
        || clean.ends_with(".webm")
        || clean.ends_with(".flv")
        || clean.ends_with(".ts")
}

fn append_header_args(cmd: &mut Command, url: &str, headers: &HashMap<String, String>) {
    // YouTube and Bilibili extractors manage their own API clients/Referer/User-Agent.
    // Passing Chrome's raw Cookie or User-Agent via --add-header breaks format negotiation.
    if is_youtube_url(url) || is_bilibili_url(url) {
        return;
    }

    let allow_ua = is_direct_stream_url(url);
    for (k, v) in headers {
        let kt = k.trim();
        let vt = v.trim();
        if kt.is_empty() || vt.is_empty() {
            continue;
        }
        if kt.eq_ignore_ascii_case("cookie")
            || kt.eq_ignore_ascii_case("referer")
            || kt.eq_ignore_ascii_case("origin")
            || (allow_ua && kt.eq_ignore_ascii_case("user-agent"))
        {
            cmd.arg("--add-header").arg(format!("{kt}: {vt}"));
        }
    }
}

static YTDLP_NO_CHECK_CERT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn is_ssl_cert_error(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("certificate_verify_failed")
        || lower.contains("self-signed certificate")
        || lower.contains("certificate verify failed")
}

pub fn is_cookie_db_error(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    (lower.contains("could not copy") && lower.contains("cookie"))
        || (lower.contains("could not find") && lower.contains("cookies"))
        || (lower.contains("permission") && lower.contains("cookie"))
        || lower.contains("issues/7271")
        || lower.contains("app-bound")
        || lower.contains("failed to decrypt")
        || lower.contains("secretstorage")
}

fn append_cookie_args(
    cmd: &mut Command,
    cookie_file: Option<&str>,
    cookie_browser: Option<&str>,
    allow_browser_cookie: bool,
) -> bool {
    if let Some(cf) = cookie_file.map(str::trim).filter(|s| !s.is_empty()) {
        if Path::new(cf).is_file() {
            cmd.arg("--cookies").arg(cf);
            return false;
        }
    }
    if allow_browser_cookie {
        if let Some(browser) = cookie_browser
            .map(str::trim)
            .filter(|b| !b.is_empty() && *b != "none")
        {
            cmd.arg("--cookies-from-browser").arg(browser);
            return true;
        }
    }
    false
}

pub async fn probe_media(
    bin_dir: &Path,
    raw_url: &str,
    headers: &HashMap<String, String>,
    cookie_browser: Option<&str>,
    cookie_file: Option<&str>,
) -> Result<MediaProbeResult> {
    let url = normalize_media_url(raw_url);
    if url.trim().is_empty() {
        anyhow::bail!("請輸入有效的影音平台或串流網址");
    }

    let (yt_opt, _) = resolve_tool_paths(bin_dir);
    let yt_path = yt_opt.context("尚未安裝 yt-dlp 影音解析核心，請先點擊「一鍵安裝影音核心」")?;

    let mut no_check_cert = YTDLP_NO_CHECK_CERT.load(Ordering::Relaxed);
    let mut allow_browser_cookie = true;
    let output = loop {
        let mut cmd = create_hidden_command(yt_path.as_os_str());
        cmd.arg("--dump-single-json")
            .arg("--no-warnings")
            .arg("--skip-download");

        if no_check_cert {
            cmd.arg("--no-check-certificates");
        }

        let used_browser_cookie = append_cookie_args(
            &mut cmd,
            cookie_file,
            cookie_browser,
            allow_browser_cookie,
        );

        if is_explicit_playlist_url(&url) {
            cmd.arg("--flat-playlist");
        } else {
            cmd.arg("--no-playlist");
        }

        append_header_args(&mut cmd, &url, headers);
        cmd.arg(&url)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let out = tokio::time::timeout(Duration::from_secs(45), cmd.output())
            .await
            .context("影音解析逾時 (超過 45 秒)，請確認網路或代理設定")?
            .context("啟動 yt-dlp 解析失敗")?;

        if out.status.success() {
            break out;
        }

        let stderr = String::from_utf8_lossy(&out.stderr);
        if !no_check_cert && is_ssl_cert_error(&stderr) {
            YTDLP_NO_CHECK_CERT.store(true, Ordering::Relaxed);
            no_check_cert = true;
            continue;
        }
        if used_browser_cookie && is_cookie_db_error(&stderr) {
            allow_browser_cookie = false;
            continue;
        }

        let hint = stderr
            .lines()
            .rfind(|l| !l.trim().is_empty())
            .unwrap_or("解析失敗");
        anyhow::bail!("影音解析失敗：{hint}");
    };

    let json: Value =
        serde_json::from_slice(&output.stdout).context("無法解析 yt-dlp 回傳的中繼資料")?;

    let extractor = json
        .get("extractor_key")
        .or_else(|| json.get("extractor"))
        .and_then(|v| v.as_str())
        .unwrap_or("Media")
        .to_string();

    let title = json
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("未命名影音")
        .to_string();

    let uploader = json
        .get("uploader")
        .or_else(|| json.get("channel"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let duration_secs = json
        .get("duration")
        .and_then(|v| v.as_f64())
        .filter(|d| *d >= 0.0)
        .map(|d| d.round() as u64);

    let thumbnail = json
        .get("thumbnail")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let is_playlist = json
        .get("_type")
        .and_then(|v| v.as_str())
        .is_some_and(|t| t == "playlist");
    let playlist_count = json
        .get("playlist_count")
        .and_then(|v| v.as_u64())
        .or_else(|| {
            json.get("entries")
                .and_then(|e| e.as_array())
                .map(|a| a.len() as u64)
        })
        .map(|n| n as u32);

    let formats = build_curated_formats(&json);
    let subtitles = collect_subtitle_langs(&json);
    let playlist_items = collect_playlist_items(&json, &url);

    Ok(MediaProbeResult {
        url: url.to_string(),
        extractor,
        title,
        uploader,
        duration_secs,
        thumbnail,
        is_playlist,
        playlist_count,
        formats,
        subtitles,
        playlist_items,
    })
}

fn collect_playlist_items(json: &Value, parent_url: &str) -> Vec<MediaPlaylistItem> {
    let Some(entries) = json.get("entries").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for (idx, entry) in entries.iter().enumerate().take(100) {
        let title = entry
            .get("title")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("未命名集數")
            .to_string();
        let raw_u = entry
            .get("webpage_url")
            .or_else(|| entry.get("url"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let resolved_url = if raw_u.starts_with("http://") || raw_u.starts_with("https://") {
            raw_u.to_string()
        } else if !raw_u.is_empty() && parent_url.contains("youtube.com") {
            format!("https://www.youtube.com/watch?v={raw_u}")
        } else if let Some(id) = entry.get("id").and_then(|v| v.as_str()) {
            if parent_url.contains("youtube.com") {
                format!("https://www.youtube.com/watch?v={id}")
            } else {
                continue;
            }
        } else {
            continue;
        };
        let duration_secs = entry
            .get("duration")
            .and_then(|v| v.as_f64())
            .filter(|d| *d >= 0.0)
            .map(|d| d.round() as u64);
        items.push(MediaPlaylistItem {
            index: (idx + 1) as u32,
            title,
            url: resolved_url,
            duration_secs,
        });
    }
    items
}

fn collect_subtitle_langs(json: &Value) -> Vec<String> {
    let mut set = HashSet::new();
    for key in ["subtitles", "automatic_captions"] {
        if let Some(obj) = json.get(key).and_then(|v| v.as_object()) {
            for lang in obj.keys() {
                if !lang.eq_ignore_ascii_case("live_chat") {
                    set.insert(lang.clone());
                }
            }
        }
    }
    let mut list: Vec<String> = set.into_iter().collect();
    list.sort();
    list.truncate(24);
    list
}

fn build_curated_formats(json: &Value) -> Vec<MediaFormatOption> {
    let mut by_height: BTreeMap<u64, MediaFormatOption> = BTreeMap::new();
    let mut best_audio_size: Option<u64> = None;

    if let Some(arr) = json.get("formats").and_then(|v| v.as_array()) {
        for f in arr {
            let vc = f.get("vcodec").and_then(|v| v.as_str()).unwrap_or("none");
            let ac = f.get("acodec").and_then(|v| v.as_str()).unwrap_or("none");
            if vc == "none" && ac != "none" {
                if let Some(sz) = f
                    .get("filesize")
                    .or_else(|| f.get("filesize_approx"))
                    .and_then(|v| v.as_u64())
                {
                    best_audio_size = Some(best_audio_size.map_or(sz, |cur| cur.max(sz)));
                }
            }
        }
    }

    if let Some(arr) = json.get("formats").and_then(|v| v.as_array()) {
        for f in arr {
            let vcodec = f.get("vcodec").and_then(|v| v.as_str()).unwrap_or("none");
            let acodec = f.get("acodec").and_then(|v| v.as_str()).unwrap_or("none");
            let ext = f
                .get("ext")
                .and_then(|v| v.as_str())
                .unwrap_or("mp4")
                .to_string();
            let size = f
                .get("filesize")
                .or_else(|| f.get("filesize_approx"))
                .and_then(|v| v.as_u64());

            if vcodec == "none" && acodec != "none" {
                if let Some(sz) = size {
                    best_audio_size = Some(best_audio_size.map_or(sz, |cur| cur.max(sz)));
                }
                continue;
            }

            if vcodec == "none" {
                continue;
            }

            let height = f.get("height").and_then(|v| v.as_u64()).unwrap_or(0);
            if height < 144 {
                continue;
            }
            let fps = f.get("fps").and_then(|v| v.as_f64()).map(|v| v as f32);

            let approx_total = match (size, best_audio_size) {
                (Some(vs), Some(asize)) if acodec == "none" => Some(vs + asize),
                (Some(vs), _) => Some(vs),
                _ => None,
            };

            let quality_tag = match height {
                2160.. => "4K UHD (2160p)",
                1440..=2159 => "2K QHD (1440p)",
                1080..=1439 => "Full HD (1080p)",
                720..=1079 => "HD (720p)",
                480..=719 => "SD (480p)",
                _ => "標準畫質",
            };

            let fps_label = match fps {
                Some(fv) if fv >= 50.0 => format!(" {}fps", fv.round() as u32),
                _ => String::new(),
            };

            let entry = MediaFormatOption {
                format_id: format!("h-{height}"),
                label: format!("{quality_tag}{fps_label} · MP4"),
                ext: "mp4".to_string(),
                resolution: Some(format!("{height}p")),
                fps,
                filesize_approx: approx_total,
                vcodec: Some(vcodec.to_string()),
                acodec: Some(if acodec == "none" {
                    "merge+bestaudio".to_string()
                } else {
                    acodec.to_string()
                }),
                is_audio_only: false,
                selector: format!(
                    "bestvideo[height<={height}]+bestaudio/best[height<={height}]/best"
                ),
            };

            let replace = match by_height.get(&height) {
                None => true,
                Some(prev) => {
                    entry.fps.unwrap_or(0.0) > prev.fps.unwrap_or(0.0)
                        || (entry.filesize_approx.unwrap_or(0) > prev.filesize_approx.unwrap_or(0)
                            && ext == "mp4")
                }
            };
            if replace {
                by_height.insert(height, entry);
            }
        }
    }

    let mut out = Vec::new();
    for (_, opt) in by_height.into_iter().rev() {
        out.push(opt);
    }

    // Always provide universal automatic best + audio extraction options
    out.push(MediaFormatOption {
        format_id: "best-auto".to_string(),
        label: "最佳可用畫質 (自動合併音畫) · MP4".to_string(),
        ext: "mp4".to_string(),
        resolution: Some("Auto".to_string()),
        fps: None,
        filesize_approx: None,
        vcodec: Some("bestvideo".to_string()),
        acodec: Some("bestaudio".to_string()),
        is_audio_only: false,
        selector: "bestvideo+bestaudio/best".to_string(),
    });
    out.push(MediaFormatOption {
        format_id: "audio-mp3".to_string(),
        label: "純音訊萃取 (最高音質) · MP3".to_string(),
        ext: "mp3".to_string(),
        resolution: None,
        fps: None,
        filesize_approx: best_audio_size,
        vcodec: None,
        acodec: Some("mp3".to_string()),
        is_audio_only: true,
        selector: "bestaudio/best".to_string(),
    });
    out.push(MediaFormatOption {
        format_id: "audio-m4a".to_string(),
        label: "純音訊原音封裝 · M4A".to_string(),
        ext: "m4a".to_string(),
        resolution: None,
        fps: None,
        filesize_approx: best_audio_size,
        vcodec: None,
        acodec: Some("aac".to_string()),
        is_audio_only: true,
        selector: "bestaudio[ext=m4a]/bestaudio/best".to_string(),
    });

    out
}

pub async fn run_media_download(
    task: Arc<ManagedTask>,
    deps: Arc<CoordinatorDeps>,
    bin_dir: PathBuf,
) {
    let cancel_token = CancellationToken::new();
    {
        let mut ct = task.cancel_token.lock();
        *ct = Some(cancel_token.clone());
    }

    let (raw_url, save_dir, filename, headers, speed_limit_bps, media_opts) = {
        let mut m = task.meta.write();
        m.status = TaskStatus::Downloading;
        m.error_message = None;
        (
            m.url.clone(),
            m.save_dir.clone(),
            m.filename.clone(),
            m.headers.clone(),
            m.speed_limit_bps,
            m.media_options.clone(),
        )
    };
    let url = normalize_media_url(&raw_url);

    let Some(opts) = media_opts else {
        fail_media_task(&task, &deps, "缺少影音下載設定參數");
        return;
    };

    let (yt_opt, ff_opt) = resolve_tool_paths(&bin_dir);
    let Some(yt_path) = yt_opt else {
        fail_media_task(
            &task,
            &deps,
            "找不到 yt-dlp 解析核心，請至設定或新增影音頁點擊「一鍵安裝影音核心」",
        );
        return;
    };

    if let Err(e) = std::fs::create_dir_all(&save_dir) {
        fail_media_task(&task, &deps, &format!("無法建立儲存資料夾: {e}"));
        return;
    }

    let stem = Path::new(&filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("FluxGet_Media");
    let safe_stem = stem.replace('%', "%%");
    let output_tpl = Path::new(&save_dir)
        .join(format!("{safe_stem}.%(ext)s"))
        .to_string_lossy()
        .to_string();
    let has_ffmpeg = ff_opt.is_some();

    let mut allow_browser_cookie = true;
    loop {
        let mut cmd = create_hidden_command(yt_path.as_os_str());
        let (cookie_browser, cookie_file) = {
            let st = deps.settings.read();
            (st.cookie_browser.clone(), st.cookie_file.clone())
        };
        let used_browser_cookie = append_cookie_args(
            &mut cmd,
            Some(cookie_file.as_str()),
            Some(cookie_browser.as_str()),
            allow_browser_cookie,
        );
        if !is_explicit_playlist_url(&url) {
            cmd.arg("--no-playlist");
        }
    cmd.arg("--newline")
        .arg("--progress")
        .arg("--continue")
        .arg("--no-overwrites")
        .arg("--concurrent-fragments")
        .arg("8")
        .arg("--progress-template")
        .arg("download:FLUXGET_PROG|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s|%(progress.status)s")
        .arg("--print")
        .arg("after_move:FLUXGET_FILE|%(filepath)s");

    if let Some(ref ff) = ff_opt {
        if let Some(parent) = ff.parent() {
            cmd.arg("--ffmpeg-location").arg(parent);
        }
    }

    if opts.audio_only {
        let afmt = opts.audio_format.as_deref().unwrap_or("mp3");
        cmd.arg("-f")
            .arg(&opts.format_selector)
            .arg("-x")
            .arg("--audio-format")
            .arg(afmt)
            .arg("--audio-quality")
            .arg("0");
    } else {
        let mfmt = opts.merge_output_format.as_deref().unwrap_or("mp4");
        cmd.arg("-f")
            .arg(&opts.format_selector)
            .arg("--merge-output-format")
            .arg(mfmt);
    }

    if opts.embed_subtitles && !has_ffmpeg {
        task.push_log(
            LogLevel::Warn,
            "MediaCore",
            "未安裝 ffmpeg，已略過字幕內嵌 (請先安裝影音核心)",
        );
    }
    if opts.embed_subtitles && has_ffmpeg {
        let langs = opts
            .subtitle_langs
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("zh-Hant,zh-TW,zh-Hans,en");
        cmd.arg("--write-subs")
            .arg("--write-auto-subs")
            .arg("--sub-langs")
            .arg(langs)
            .arg("--embed-subs");
    }

    let global_limit = deps.global_limiter.rate_bps();
    let effective_limit = match (speed_limit_bps, global_limit) {
        (0, 0) => 0,
        (a, 0) => a,
        (0, b) => b,
        (a, b) => a.min(b),
    };
    if effective_limit > 0 {
        cmd.arg("--limit-rate").arg(effective_limit.to_string());
    }

    if YTDLP_NO_CHECK_CERT.load(Ordering::Relaxed) {
        cmd.arg("--no-check-certificates");
    }

    append_header_args(&mut cmd, &url, &headers);
    cmd.arg("-o")
        .arg(&output_tpl)
        .arg(&url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    task.push_log(
        LogLevel::Info,
        "MediaCore",
        format!(
            "啟動影音解析與下載 ({}) · 格式選擇器: {}",
            opts.extractor.as_deref().unwrap_or("yt-dlp"),
            opts.format_selector
        ),
    );
    task.active_workers.store(8, Ordering::Release);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            fail_media_task(&task, &deps, &format!("無法啟動 yt-dlp 程序: {e}"));
            return;
        }
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let mut out_lines = stdout.map(|s| BufReader::new(s).lines());
    let mut err_lines = stderr.map(|s| BufReader::new(s).lines());

    let mut last_err_line = String::new();
    let mut cookie_db_err = false;
    let mut completed_streams_bytes: u64 = 0;
    let mut current_stream_bytes: u64 = 0;
    let mut current_stream_total: u64 = 0;
    let mut final_filepath: Option<String> = None;
    let mut was_cancelled = false;

    loop {
        tokio::select! {
            _ = cancel_token.cancelled() => {
                was_cancelled = true;
                let _ = child.kill().await;
                break;
            }
            res = async {
                match out_lines.as_mut() {
                    Some(reader) => reader.next_line().await,
                    None => std::future::pending().await,
                }
            } => {
                match res {
                    Ok(Some(line)) => {
                        handle_stdout_line(
                            &line,
                            &task,
                            &mut completed_streams_bytes,
                            &mut current_stream_bytes,
                            &mut current_stream_total,
                            &mut final_filepath,
                        );
                    }
                    Ok(None) => {
                        out_lines = None;
                        if err_lines.is_none() {
                            break;
                        }
                    }
                    Err(_) => {
                        out_lines = None;
                    }
                }
            }
            res = async {
                match err_lines.as_mut() {
                    Some(reader) => reader.next_line().await,
                    None => std::future::pending().await,
                }
            } => {
                match res {
                    Ok(Some(line)) => {
                        let trimmed = line.trim();
                        if !trimmed.is_empty() {
                            if is_cookie_db_error(trimmed) {
                                cookie_db_err = true;
                            }
                            last_err_line = trimmed.to_string();
                            let lvl = if trimmed.starts_with("ERROR:") {
                                LogLevel::Error
                            } else if trimmed.starts_with("WARNING:") {
                                LogLevel::Warn
                            } else {
                                LogLevel::Info
                            };
                            task.push_log(lvl, "yt-dlp", trimmed.to_string());
                        }
                    }
                    Ok(None) => {
                        err_lines = None;
                        if out_lines.is_none() {
                            break;
                        }
                    }
                    Err(_) => {
                        err_lines = None;
                    }
                }
            }
        }
    }

    task.active_workers.store(0, Ordering::Release);
    *task.cancel_token.lock() = None;

    if was_cancelled {
        let _ = child.wait().await;
        let snap = {
            let mut m = task.meta.write();
            if m.status != TaskStatus::Paused {
                m.status = TaskStatus::Paused;
            }
            m.speed_bps = 0;
            m.active_connections = 0;
            m.eta_seconds = None;
            m.clone()
        };
        persist_unless_removed(&task, &deps, &snap);
        task.push_log(LogLevel::Warn, "MediaCore", "影音下載任務已暫停");
        return;
    }

    let status = child.wait().await;
    match status {
        Ok(exit) if exit.success() => {
            let snap = {
                let mut m = task.meta.write();
                if let Some(fp) = &final_filepath {
                    let p = Path::new(fp);
                    if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                        m.filename = name.to_string();
                    }
                    if let Ok(file_meta) = std::fs::metadata(p) {
                        m.total_bytes = file_meta.len();
                        m.downloaded_bytes = file_meta.len();
                    }
                }
                if m.total_bytes < m.downloaded_bytes {
                    m.total_bytes = m.downloaded_bytes;
                } else if m.total_bytes > 0 {
                    m.downloaded_bytes = m.total_bytes;
                }
                m.status = TaskStatus::Completed;
                m.speed_bps = 0;
                m.active_connections = 0;
                m.eta_seconds = None;
                m.completed_at_ms = Some(now_ms());
                m.clone()
            };
            persist_unless_removed(&task, &deps, &snap);
            task.push_log(
                LogLevel::Success,
                "MediaCore",
                format!("影音下載與音畫合併完成：{}", snap.filename),
            );
            return;
        }
        Ok(exit) => {
            if used_browser_cookie && allow_browser_cookie && cookie_db_err {
                task.push_log(
                    LogLevel::Warn,
                    "MediaCore",
                    "偵測到瀏覽器 Cookie 資料庫遭 Chrome/Edge 鎖定，已自動降級為「免 Cookie 模式」重試下載...",
                );
                allow_browser_cookie = false;
                continue;
            }
            let msg = if last_err_line.is_empty() {
                format!("yt-dlp 下載結束異常 (代碼 {:?})", exit.code())
            } else {
                last_err_line
            };
            if is_ssl_cert_error(&msg) && !YTDLP_NO_CHECK_CERT.swap(true, Ordering::Relaxed) {
                task.push_log(
                    LogLevel::Warn,
                    "MediaCore",
                    "偵測到企業防火牆／防毒自簽憑證環境，自動啟用相容憑證模式重試下載...",
                );
                let snap = {
                    let mut m = task.meta.write();
                    m.status = TaskStatus::Queued;
                    m.error_message = None;
                    m.clone()
                };
                persist_unless_removed(&task, &deps, &snap);
                deps.scheduler_notify.notify_one();
            } else {
                fail_media_task(&task, &deps, &msg);
            }
            return;
        }
        Err(e) => {
            fail_media_task(&task, &deps, &format!("等待 yt-dlp 程序失敗: {e}"));
            return;
        }
    }
    }
}

fn parse_u64_field(s: &str) -> Option<u64> {
    let t = s.trim();
    if t.is_empty() || t == "NA" || t == "None" {
        return None;
    }
    t.parse::<u64>()
        .ok()
        .or_else(|| t.parse::<f64>().ok().map(|v| v.max(0.0) as u64))
}

fn handle_stdout_line(
    line: &str,
    task: &Arc<ManagedTask>,
    completed_streams_bytes: &mut u64,
    current_stream_bytes: &mut u64,
    current_stream_total: &mut u64,
    final_filepath: &mut Option<String>,
) {
    let trimmed = line.trim();
    if let Some(fp) = trimmed.strip_prefix("FLUXGET_FILE|") {
        let cleaned = fp.trim();
        if !cleaned.is_empty() {
            *final_filepath = Some(cleaned.to_string());
        }
        return;
    }

    if let Some(rest) = trimmed.strip_prefix("FLUXGET_PROG|") {
        let parts: Vec<&str> = rest.split('|').collect();
        if parts.len() >= 6 {
            let dl = parse_u64_field(parts[0]).unwrap_or(0);
            let total = parse_u64_field(parts[1])
                .or_else(|| parse_u64_field(parts[2]))
                .unwrap_or(0);
            let status_str = parts[5].trim();

            if dl < *current_stream_bytes && *current_stream_bytes > 0 {
                *completed_streams_bytes += (*current_stream_total).max(*current_stream_bytes);
                *current_stream_bytes = 0;
                *current_stream_total = 0;
            }

            let delta = dl.saturating_sub(*current_stream_bytes);
            if delta > 0 {
                task.window_bytes.fetch_add(delta, Ordering::Relaxed);
            }
            *current_stream_bytes = dl;
            if total > 0 {
                *current_stream_total = total;
            }

            let cumulative_dl = *completed_streams_bytes + dl;
            let cumulative_total = *completed_streams_bytes + (*current_stream_total).max(dl);

            let mut m = task.meta.write();
            m.downloaded_bytes = cumulative_dl;
            if cumulative_total > 0 {
                m.total_bytes = cumulative_total;
            }
            if status_str == "finished" {
                m.status = TaskStatus::Verifying;
            } else {
                m.status = TaskStatus::Downloading;
            }
        }
        return;
    }

    if !trimmed.is_empty() && !trimmed.starts_with("[download]") {
        task.push_log(LogLevel::Info, "yt-dlp", trimmed.to_string());
    }
}

fn persist_unless_removed(task: &Arc<ManagedTask>, deps: &Arc<CoordinatorDeps>, snap: &crate::models::DownloadTask) {
    if task.removed.load(Ordering::Acquire) {
        return;
    }
    let _ = deps.storage.upsert_task_with_segments(snap);
}

fn fail_media_task(task: &Arc<ManagedTask>, deps: &Arc<CoordinatorDeps>, msg: &str) {
    task.active_workers.store(0, Ordering::Release);
    let snap = {
        let mut m = task.meta.write();
        m.status = TaskStatus::Error;
        m.speed_bps = 0;
        m.active_connections = 0;
        m.eta_seconds = None;
        m.error_message = Some(msg.to_string());
        m.clone()
    };
    persist_unless_removed(task, deps, &snap);
    task.push_log(LogLevel::Error, "MediaCore", msg.to_string());
}

#[cfg(test)]
mod tests {
    use super::is_cookie_db_error;

    #[test]
    fn test_is_cookie_db_error() {
        assert!(is_cookie_db_error(
            "ERROR: Could not copy Chrome cookie database. See https://github.com/yt-dlp/yt-dlp/issues/7271 for more info"
        ));
        assert!(is_cookie_db_error("ERROR: Failed to decrypt with DPAPI App-Bound"));
        assert!(!is_cookie_db_error("ERROR: Video unavailable"));
    }
}
