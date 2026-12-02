use crate::coordinator::now_ms;
use crate::gdrive::{
    ensure_fresh_access_token_for_account, gdrive_export_url, get_gdrive_file_meta_for_account,
    init_gdrive_resumable_upload_session, is_google_workspace_doc, resolve_gdrive_export_target,
};
use crate::platform::sanitize_windows_filename;
use crate::probe::{build_http_client, build_request_headers, extract_filename};
use crate::rclone::RcloneManager;
use crate::storage::Storage;
use crate::webdav::{
    basic_auth_header, build_client as build_webdav_client, ensure_remote_dir_chain,
    join_webdav_url, map_webdav_status_error, normalize_rel_path, remote_file_exists,
};
use anyhow::{Context, Result};
use bytes::Bytes;
use futures_util::StreamExt;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc, Mutex as AsyncMutex};
use tokio_util::sync::CancellationToken;
use url::Url;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudTransferEndpoint {
    pub kind: String, // "gdrive" | "webdav" | "http"
    #[serde(default)]
    pub profile_id: Option<String>,
    pub path_or_id: String,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub export_format: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudTransferRequest {
    pub source: CloudTransferEndpoint,
    pub destination: CloudTransferEndpoint,
    #[serde(default = "default_true")]
    pub overwrite: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudTransferProgress {
    pub id: String,
    pub filename: String,
    pub source_kind: String,
    pub source_label: String,
    pub dest_kind: String,
    pub dest_label: String,
    pub dest_path: String,
    pub transferred_bytes: u64,
    #[serde(default)]
    pub total_bytes: Option<u64>,
    pub percent: f64,
    pub speed_bps: u64,
    pub status: String, // "queued" | "transferring" | "completed" | "failed" | "cancelled"
    #[serde(default)]
    pub error_message: Option<String>,
    pub created_at_ms: u64,
    #[serde(default)]
    pub completed_at_ms: Option<u64>,
}

#[derive(Clone)]
pub struct CloudTransferContext {
    pub data_dir: std::path::PathBuf,
    pub storage: Arc<Storage>,
    pub rclone: Arc<RcloneManager>,
    pub system_proxy: Option<String>,
    pub records: Arc<RwLock<Vec<CloudTransferProgress>>>,
    pub cancel_tokens: Arc<RwLock<HashMap<String, CancellationToken>>>,
    pub progress_tx: broadcast::Sender<CloudTransferProgress>,
}

fn update_and_emit(
    ctx: &CloudTransferContext,
    id: &str,
    mutator: impl FnOnce(&mut CloudTransferProgress),
) {
    let updated_opt = {
        let mut list = ctx.records.write();
        if let Some(rec) = list.iter_mut().find(|r| r.id == id) {
            mutator(rec);
            Some(rec.clone())
        } else {
            None
        }
    };
    if let Some(snap) = updated_opt {
        let _ = ctx.progress_tx.send(snap);
    }
}

pub fn start_cloud_transfer_job(
    ctx: CloudTransferContext,
    req: CloudTransferRequest,
) -> Result<CloudTransferProgress> {
    let src_kind = req.source.kind.trim().to_ascii_lowercase();
    let dst_kind = req.destination.kind.trim().to_ascii_lowercase();
    if !matches!(src_kind.as_str(), "gdrive" | "webdav" | "http") {
        anyhow::bail!("不支援的雲端串流來源類型：{src_kind}");
    }
    if !matches!(dst_kind.as_str(), "gdrive" | "webdav") {
        anyhow::bail!("不支援的雲端串流目標類型：{dst_kind}");
    }
    if req.source.path_or_id.trim().is_empty() {
        anyhow::bail!("雲端串流來源路徑或檔案 ID 不可為空");
    }

    let id = uuid::Uuid::new_v4().to_string();
    let initial_name = req
        .destination
        .filename
        .clone()
        .or_else(|| req.source.filename.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            req.source
                .path_or_id
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("stream_transfer.bin")
                .to_string()
        });

    let dest_path = if req.destination.path_or_id.trim().is_empty() {
        if dst_kind == "webdav" {
            "/".to_string()
        } else {
            "root".to_string()
        }
    } else {
        req.destination.path_or_id.trim().to_string()
    };

    let source_label = format_endpoint_label(&src_kind, req.source.profile_id.as_deref());
    let dest_label = format_endpoint_label(&dst_kind, req.destination.profile_id.as_deref());

    let initial = CloudTransferProgress {
        id: id.clone(),
        filename: initial_name,
        source_kind: src_kind,
        source_label,
        dest_kind: dst_kind,
        dest_label,
        dest_path,
        transferred_bytes: 0,
        total_bytes: None,
        percent: 0.0,
        speed_bps: 0,
        status: "queued".to_string(),
        error_message: None,
        created_at_ms: now_ms(),
        completed_at_ms: None,
    };

    {
        let mut list = ctx.records.write();
        list.insert(0, initial.clone());
        if list.len() > 200 {
            list.truncate(200);
        }
    }
    let token = CancellationToken::new();
    ctx.cancel_tokens.write().insert(id.clone(), token.clone());
    let _ = ctx.progress_tx.send(initial.clone());

    let ctx_bg = ctx.clone();
    let id_bg = id.clone();
    tokio::spawn(async move {
        let res = execute_cloud_transfer(ctx_bg.clone(), id_bg.clone(), req, token.clone()).await;
        ctx_bg.cancel_tokens.write().remove(&id_bg);

        match res {
            Ok((final_bytes, total_bytes)) => {
                update_and_emit(&ctx_bg, &id_bg, |rec| {
                    rec.status = "completed".to_string();
                    rec.transferred_bytes = final_bytes;
                    rec.total_bytes = total_bytes.or(Some(final_bytes));
                    rec.percent = 100.0;
                    rec.speed_bps = 0;
                    rec.completed_at_ms = Some(now_ms());
                });
            }
            Err(e) => {
                let is_cancel = token.is_cancelled();
                let err_str = format!("{e:#}");
                update_and_emit(&ctx_bg, &id_bg, |rec| {
                    rec.status = if is_cancel {
                        "cancelled".to_string()
                    } else {
                        "failed".to_string()
                    };
                    rec.speed_bps = 0;
                    rec.error_message = if is_cancel {
                        Some("使用者已取消串流傳輸".to_string())
                    } else {
                        Some(err_str)
                    };
                    rec.completed_at_ms = Some(now_ms());
                });
            }
        }
    });

    Ok(initial)
}

fn format_endpoint_label(kind: &str, profile_id: Option<&str>) -> String {
    match kind {
        "gdrive" => match profile_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(pid) => format!("Google Drive ({pid})"),
            None => "Google Drive".to_string(),
        },
        "webdav" => match profile_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(pid) => format!("WebDAV ({pid})"),
            None => "WebDAV".to_string(),
        },
        "http" => "HTTP/HTTPS".to_string(),
        other => other.to_string(),
    }
}

struct OpenedSourceStream {
    response: reqwest::Response,
    filename: String,
    total_bytes: Option<u64>,
    source_label: String,
}

async fn open_source_stream(
    ctx: &CloudTransferContext,
    ep: &CloudTransferEndpoint,
) -> Result<OpenedSourceStream> {
    let kind = ep.kind.trim().to_ascii_lowercase();
    match kind.as_str() {
        "gdrive" => {
            let acc_id = ep.profile_id.as_deref();
            let (token, resolved_acc_id) = ensure_fresh_access_token_for_account(
                &ctx.data_dir,
                Some(&ctx.storage),
                acc_id,
                ctx.system_proxy.as_deref(),
            )
            .await?;
            let meta = get_gdrive_file_meta_for_account(
                &ctx.data_dir,
                Some(&ctx.storage),
                resolved_acc_id.as_deref(),
                ep.path_or_id.trim(),
                ctx.system_proxy.as_deref(),
            )
            .await?;
            if meta.is_folder {
                anyhow::bail!("雲端對雲端串流不支援直接傳輸資料夾，請選擇檔案");
            }
            let client = build_http_client()?;
            let (url, fname, total_bytes) = if is_google_workspace_doc(&meta.mime_type) {
                let opt = resolve_gdrive_export_target(&meta.mime_type, ep.export_format.as_deref())
                    .context("此 Google 文件不支援匯出")?;
                let export_url = gdrive_export_url(&meta.id, &opt.mime_type);
                let out_name = if meta
                    .name
                    .to_ascii_lowercase()
                    .ends_with(&format!(".{}", opt.format))
                {
                    meta.name
                } else {
                    format!("{}.{}", meta.name, opt.format)
                };
                (export_url, out_name, None)
            } else {
                let dl_url = format!(
                    "https://www.googleapis.com/drive/v3/files/{}?alt=media&supportsAllDrives=true",
                    meta.id
                );
                let sz = if meta.size > 0 { Some(meta.size) } else { None };
                (dl_url, meta.name, sz)
            };

            let resp = client
                .get(&url)
                .bearer_auth(&token)
                .send()
                .await?
                .error_for_status()
                .context("無法開啟 Google Drive 下載串流")?;
            let content_len = total_bytes.or_else(|| resp.content_length());
            let acct_label = resolved_acc_id
                .as_deref()
                .and_then(|id| ctx.storage.get_gdrive_account(id).ok().flatten())
                .map(|a| {
                    if !a.email.is_empty() {
                        format!("Google Drive ({})", a.email)
                    } else {
                        "Google Drive".to_string()
                    }
                })
                .unwrap_or_else(|| "Google Drive".to_string());

            Ok(OpenedSourceStream {
                response: resp,
                filename: ep
                    .filename
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or(fname),
                total_bytes: content_len,
                source_label: acct_label,
            })
        }
        "webdav" => {
            let pid = ep
                .profile_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .context("WebDAV 來源需要提供 profileId")?;
            if pid.starts_with("rclone-gdrive-") && !ctx.rclone.status().running {
                ctx.rclone.start_bridges().await?;
            }
            let profile = crate::webdav::find_profile(&ctx.data_dir, pid)?;
            let url = join_webdav_url(&profile.base_url, ep.path_or_id.trim())?;
            let client = build_webdav_client(profile.allow_insecure_tls, 3600)?;
            let mut req = client.get(&url);
            if let Some(auth) = basic_auth_header(&profile.username, &profile.password) {
                req = req.header("Authorization", auth);
            }
            let resp = req
                .send()
                .await
                .with_context(|| format!("無法開啟 WebDAV 來源串流 ({url})"))?;
            let status = resp.status();
            if !status.is_success() {
                return Err(map_webdav_status_error(status, "讀取 WebDAV 檔案串流"));
            }
            let content_len = resp.content_length();
            let derived = ep
                .filename
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    ep.path_or_id
                        .trim_end_matches('/')
                        .rsplit('/')
                        .next()
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| "webdav_file.bin".to_string());
            Ok(OpenedSourceStream {
                response: resp,
                filename: derived,
                total_bytes: content_len,
                source_label: format!("WebDAV ({})", profile.name),
            })
        }
        "http" => {
            let parsed = Url::parse(ep.path_or_id.trim())
                .context("HTTP 串流來源必須為有效的 http:// 或 https:// 網址")?;
            let mut hdrs = ep.headers.clone();
            if let Some(host) = parsed.host_str() {
                if let Ok(profiles) = ctx.storage.list_site_profiles() {
                    if let Some(sp) = crate::engine::match_site_profile(&profiles, host) {
                        crate::engine::apply_site_profile_to_headers(sp, &mut hdrs);
                    }
                }
            }
            let client = build_http_client()?;
            let resp = client
                .get(parsed.clone())
                .headers(build_request_headers(&hdrs))
                .send()
                .await?
                .error_for_status()
                .context("無法開啟 HTTP 來源串流")?;
            let content_len = resp.content_length();
            let derived = ep
                .filename
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| extract_filename(resp.headers(), resp.url()));
            Ok(OpenedSourceStream {
                response: resp,
                filename: derived,
                total_bytes: content_len,
                source_label: parsed.host_str().unwrap_or("HTTP").to_string(),
            })
        }
        other => anyhow::bail!("不支援的來源類型：{other}"),
    }
}

/// Executes zero-local-staging streaming pipeline using a bounded `mpsc::channel(16)`.
pub async fn execute_cloud_transfer(
    ctx: CloudTransferContext,
    id: String,
    req: CloudTransferRequest,
    token: CancellationToken,
) -> Result<(u64, Option<u64>)> {
    if token.is_cancelled() {
        anyhow::bail!("已取消");
    }

    let source = open_source_stream(&ctx, &req.source).await?;
    let final_filename = sanitize_windows_filename(
        req.destination
            .filename
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&source.filename),
    );
    let total_bytes = source.total_bytes;

    // Resolve destination upload target before opening pipeline
    let dest_kind = req.destination.kind.trim().to_ascii_lowercase();
    let (dest_label, dest_upload_fut): (
        String,
        Box<
            dyn FnOnce(
                    mpsc::Receiver<std::result::Result<Bytes, std::io::Error>>,
                ) -> futures_util::future::BoxFuture<'static, Result<()>>
                + Send,
        >,
    ) = match dest_kind.as_str() {
        "gdrive" => {
            let acc_id = req.destination.profile_id.clone();
            let folder_spec = if req.destination.path_or_id.trim().is_empty() {
                None
            } else {
                Some(req.destination.path_or_id.trim().to_string())
            };
            let upload_url = init_gdrive_resumable_upload_session(
                &ctx.data_dir,
                Some(&ctx.storage),
                acc_id.as_deref(),
                &final_filename,
                folder_spec.as_deref(),
                req.overwrite,
                ctx.system_proxy.as_deref(),
            )
            .await?;

            let acct_label = acc_id
                .as_deref()
                .and_then(|aid| ctx.storage.get_gdrive_account(aid).ok().flatten())
                .or_else(|| ctx.storage.get_active_gdrive_account().ok().flatten())
                .map(|a| {
                    if !a.email.is_empty() {
                        format!("Google Drive ({})", a.email)
                    } else {
                        "Google Drive".to_string()
                    }
                })
                .unwrap_or_else(|| "Google Drive".to_string());

            let client = reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(7200))
                .build()?;

            let uploader = Box::new(
                move |rx: mpsc::Receiver<std::result::Result<Bytes, std::io::Error>>| {
                    Box::pin(async move {
                        let stream = futures_util::stream::unfold(rx, |mut rx| async move {
                            rx.recv().await.map(|item| (item, rx))
                        });
                        let body = reqwest::Body::wrap_stream(stream);
                        let mut put_req = client.put(&upload_url).body(body);
                        if let Some(sz) = total_bytes {
                            put_req = put_req.header("Content-Length", sz.to_string());
                        }
                        put_req
                            .send()
                            .await
                            .context("串流上傳至 Google Drive 失敗")?
                            .error_for_status()
                            .context("Google Drive 串流寫入回應錯誤")?;
                        Ok(())
                    }) as futures_util::future::BoxFuture<'static, Result<()>>
                },
            );
            (acct_label, uploader)
        }
        "webdav" => {
            let pid = req
                .destination
                .profile_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .context("WebDAV 目標需要提供 profileId")?;
            if pid.starts_with("rclone-gdrive-") && !ctx.rclone.status().running {
                ctx.rclone.start_bridges().await?;
            }
            let profile = crate::webdav::find_profile(&ctx.data_dir, pid)?;
            let clean_dir = normalize_rel_path(&req.destination.path_or_id);
            let target_rel = if clean_dir == "/" {
                format!("/{final_filename}")
            } else {
                format!("{clean_dir}/{final_filename}")
            };
            let target_url = join_webdav_url(&profile.base_url, &target_rel)?;
            let client = build_webdav_client(profile.allow_insecure_tls, 7200)?;
            let dir_cache = Arc::new(AsyncMutex::new(HashSet::<String>::new()));
            ensure_remote_dir_chain(&client, &profile, &clean_dir, &dir_cache).await?;

            if !req.overwrite && remote_file_exists(&client, &profile, &target_url).await {
                anyhow::bail!("WebDAV 目標已存在同名檔案（未啟用覆蓋）：{target_rel}");
            }

            let dlabel = format!("WebDAV ({})", profile.name);
            let prof_clone = profile.clone();
            let uploader = Box::new(
                move |rx: mpsc::Receiver<std::result::Result<Bytes, std::io::Error>>| {
                    Box::pin(async move {
                        let stream = futures_util::stream::unfold(rx, |mut rx| async move {
                            rx.recv().await.map(|item| (item, rx))
                        });
                        let body = reqwest::Body::wrap_stream(stream);
                        let mut put_req = client
                            .put(&target_url)
                            .header("Content-Type", "application/octet-stream")
                            .body(body);
                        if let Some(sz) = total_bytes {
                            put_req = put_req.header("Content-Length", sz.to_string());
                        }
                        if let Some(auth) =
                            basic_auth_header(&prof_clone.username, &prof_clone.password)
                        {
                            put_req = put_req.header("Authorization", auth);
                        }
                        let resp = put_req
                            .send()
                            .await
                            .with_context(|| format!("串流上傳至 WebDAV 失敗 ({target_url})"))?;
                        let status = resp.status();
                        if !status.is_success() {
                            return Err(map_webdav_status_error(status, "WebDAV 串流上傳"));
                        }
                        Ok(())
                    }) as futures_util::future::BoxFuture<'static, Result<()>>
                },
            );
            (dlabel, uploader)
        }
        other => anyhow::bail!("不支援的串流目標類型：{other}"),
    };

    update_and_emit(&ctx, &id, |rec| {
        rec.filename = final_filename.clone();
        rec.source_label = source.source_label.clone();
        rec.dest_label = dest_label;
        rec.total_bytes = total_bytes;
        rec.status = "transferring".to_string();
    });

    // Bounded in-memory channel (capacity 16 -> ~8 MB RAM ceiling, zero local SSD staging)
    let (tx, rx) = mpsc::channel::<std::result::Result<Bytes, std::io::Error>>(16);
    let upload_task = tokio::spawn(dest_upload_fut(rx));

    let started = Instant::now();
    let mut last_emit = Instant::now();
    let mut transferred: u64 = 0;
    let mut stream = source.response.bytes_stream();
    let mut producer_err: Option<anyhow::Error> = None;

    loop {
        let next_chunk = tokio::select! {
            _ = token.cancelled() => {
                let _ = tx.send(Err(std::io::Error::other("cloud transfer cancelled"))).await;
                producer_err = Some(anyhow::anyhow!("串流傳輸已取消"));
                break;
            }
            item = stream.next() => item,
        };

        let Some(chunk_res) = next_chunk else {
            break;
        };

        match chunk_res {
            Ok(bytes) => {
                if bytes.is_empty() {
                    continue;
                }
                let n = bytes.len() as u64;
                if tx.send(Ok(bytes)).await.is_err() {
                    producer_err = Some(anyhow::anyhow!("目標雲端寫入端提前中止"));
                    break;
                }
                transferred = transferred.saturating_add(n);

                if last_emit.elapsed() >= Duration::from_millis(200) {
                    let elapsed = started.elapsed().as_secs_f64().max(0.05);
                    let speed = (transferred as f64 / elapsed) as u64;
                    let pct = total_bytes
                        .filter(|&tb| tb > 0)
                        .map(|tb| ((transferred as f64 / tb as f64) * 100.0).min(100.0))
                        .unwrap_or(0.0);
                    update_and_emit(&ctx, &id, |rec| {
                        rec.transferred_bytes = transferred;
                        rec.speed_bps = speed;
                        rec.percent = pct;
                    });
                    last_emit = Instant::now();
                }
            }
            Err(e) => {
                let _ = tx
                    .send(Err(std::io::Error::other(format!("source stream error: {e}"))))
                    .await;
                producer_err = Some(anyhow::anyhow!("來源串流讀取中斷：{e}"));
                break;
            }
        }
    }

    drop(tx);

    let upload_res = upload_task
        .await
        .context("目標上傳協程異常終止")?;
    if let Some(err) = producer_err {
        return Err(err);
    }
    upload_res?;

    let _ = ctx.storage.invalidate_remote_cache(&dest_kind, None);
    let _ = Path::new(""); // keep lint clean if unused
    Ok((transferred, total_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webdav::WebDavProfile;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn test_cloud_transfer_http_to_webdav_zero_disk_e2e() -> Result<()> {
        let payload = vec![0x5Au8; 512 * 1024 + 123];
        let payload_src = payload.clone();
        let received_put = Arc::new(AsyncMutex::new(Vec::<u8>::new()));
        let received_clone = received_put.clone();

        // Start mock HTTP source + mock WebDAV destination on local loopback
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();

        let server = tokio::spawn(async move {
            // Expect 3 requests: GET /src.bin, MKCOL /dav/dest/, PUT /dav/dest/streamed.bin
            for _ in 0..3 {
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

                if head_str.starts_with("GET /src.bin") {
                    let resp_head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
                        payload_src.len()
                    );
                    let _ = sock.write_all(resp_head.as_bytes()).await;
                    let _ = sock.write_all(&payload_src).await;
                } else if head_str.starts_with("MKCOL ") {
                    let _ = sock
                        .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                } else if head_str.starts_with("PUT ") {
                    *received_clone.lock().await = buf[hend..hend + content_len].to_vec();
                    let _ = sock
                        .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                }
            }
        });

        let tmp = std::env::temp_dir().join(format!("fluxget_c2c_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp)?;
        let storage = Storage::open(&tmp.join("fluxget.sqlite3"))?;
        crate::webdav::upsert_profile(
            &tmp,
            WebDavProfile {
                id: "wd1".to_string(),
                name: "MockDAV".to_string(),
                base_url: format!("http://127.0.0.1:{port}/dav"),
                username: "u".to_string(),
                password: "p".to_string(),
                allow_insecure_tls: false,
            },
        )?;

        let (tx, _rx) = broadcast::channel(16);
        let ctx = CloudTransferContext {
            data_dir: tmp.clone(),
            storage,
            rclone: Arc::new(RcloneManager::new(tmp.clone(), tmp.join("bin"))),
            system_proxy: None,
            records: Arc::new(RwLock::new(Vec::new())),
            cancel_tokens: Arc::new(RwLock::new(HashMap::new())),
            progress_tx: tx,
        };

        let req = CloudTransferRequest {
            source: CloudTransferEndpoint {
                kind: "http".to_string(),
                profile_id: None,
                path_or_id: format!("http://127.0.0.1:{port}/src.bin"),
                filename: Some("streamed.bin".to_string()),
                headers: HashMap::new(),
                export_format: None,
            },
            destination: CloudTransferEndpoint {
                kind: "webdav".to_string(),
                profile_id: Some("wd1".to_string()),
                path_or_id: "/dest".to_string(),
                filename: Some("streamed.bin".to_string()),
                headers: HashMap::new(),
                export_format: None,
            },
            overwrite: true,
        };

        let (bytes_done, total) =
            execute_cloud_transfer(ctx, "job1".to_string(), req, CancellationToken::new()).await?;
        let _ = server.await;
        assert_eq!(bytes_done as usize, payload.len());
        assert_eq!(total, Some(payload.len() as u64));
        assert_eq!(*received_put.lock().await, payload);

        let _ = std::fs::remove_dir_all(&tmp);
        Ok(())
    }
}
