use crate::engine::DownloadEngine;
use crate::model_hub::ModelHubEnqueueRequest;
use crate::models::{
    AddTaskRequest, EngineSettings, MediaInterceptPayload, MediaTaskRequest, ProbeRequest,
    TaskTuningUpdate, UpdateTaskUrlRequest,
};
use crate::remote_browse::RemoteBrowseQuery;
use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tower_http::cors::{Any, CorsLayer};

#[derive(Clone)]
struct BridgeState {
    engine: Arc<DownloadEngine>,
    lab_conn_seq: Arc<AtomicU64>,
    lab_antiban_active: Arc<AtomicUsize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeleteQuery {
    #[serde(default)]
    delete_files: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BrowseTargetQuery {
    key: String,
    #[serde(default)]
    path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GlobalSpeedBody {
    speed_limit_bps: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WsClientCommand {
    inspect_task_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelHubInspectBody {
    url: String,
    #[serde(default)]
    proxy_override: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelHubHandoffBody {
    url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CloudWatchSyncBody {
    #[serde(default)]
    rule_id: Option<String>,
}

#[derive(Serialize)]
struct ErrorReply {
    error: String,
}

fn json_err(err: anyhow::Error) -> (StatusCode, Json<ErrorReply>) {
    (
        StatusCode::BAD_REQUEST,
        Json(ErrorReply {
            error: format!("{err:#}"),
        }),
    )
}

pub fn build_bridge_router(engine: Arc<DownloadEngine>) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let state = BridgeState {
        engine,
        lab_conn_seq: Arc::new(AtomicU64::new(0)),
        lab_antiban_active: Arc::new(AtomicUsize::new(0)),
    };

    Router::new()
        .route("/api/v1/health", get(handle_health))
        .route("/api/v1/platform", get(handle_platform))
        .route("/api/v1/probe", post(handle_probe))
        .route("/api/v1/tasks", get(handle_list_tasks).post(handle_add_task))
        .route("/api/v1/tasks/batch", post(handle_batch_add_tasks))
        .route("/api/v1/tasks/pause-all", post(handle_pause_all))
        .route("/api/v1/tasks/resume-all", post(handle_resume_all))
        .route("/api/v1/tasks/{id}/pause", post(handle_pause_task))
        .route("/api/v1/tasks/{id}/resume", post(handle_resume_task))
        .route("/api/v1/tasks/{id}/tuning", patch(handle_task_tuning))
        .route("/api/v1/tasks/{id}/url", patch(handle_update_task_url))
        .route("/api/v1/tasks/{id}/detail", get(handle_task_detail))
        .route("/api/v1/tasks/{id}", delete(handle_delete_task))
        .route("/api/v1/media/tools", get(handle_media_tools_status))
        .route("/api/v1/media/tools/install", post(handle_install_media_tools))
        .route("/api/v1/media/tools/progress", get(handle_media_install_progress))
        .route("/api/v1/media/probe", post(handle_probe_media))
        .route("/api/v1/media/tasks", post(handle_add_media_task))
        .route("/api/v1/media/intercept", post(handle_media_intercept))
        .route("/api/v1/model-hub/inspect", post(handle_model_hub_inspect))
        .route("/api/v1/model-hub/enqueue", post(handle_model_hub_enqueue))
        .route("/api/v1/model-hub/handoff", post(handle_model_hub_handoff))
        .route("/api/v1/cloud/search", post(handle_remote_browse_search))
        .route("/api/v1/remote/browse", post(handle_remote_browse_search))
        .route("/api/v1/cloud-watch", get(handle_cloud_watch_list))
        .route("/api/v1/cloud-watch/sync", post(handle_cloud_watch_sync))
        .route(
            "/api/v1/settings",
            get(handle_get_settings).put(handle_update_settings),
        )
        .route("/api/v1/settings/speed-limit", put(handle_set_speed_limit))
        .route("/api/v1/targets", get(handle_list_targets))
        .route("/api/v1/targets/browse", get(handle_browse_targets))
        .route("/api/v1/intercept", post(handle_browser_intercept))
        .route("/api/v1/lab-file/{preset}", get(handle_lab_stream))
        .route("/downloads/{filename}", get(handle_bundle_download))
        .route("/ws/telemetry", get(handle_ws_upgrade))
        .layer(cors)
        .with_state(state)
}

pub async fn start_bridge_server(engine: Arc<DownloadEngine>, port: u16) -> anyhow::Result<SocketAddr> {
    let app = build_bridge_router(engine);
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let local_addr = listener.local_addr()?;
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok(local_addr)
}

async fn handle_health(State(st): State<BridgeState>) -> impl IntoResponse {
    Json(serde_json::json!({
        "ok": true,
        "app": "FluxGet",
        "version": env!("CARGO_PKG_VERSION"),
        "platform": st.engine.platform_info(),
    }))
}

async fn handle_platform(State(st): State<BridgeState>) -> impl IntoResponse {
    Json(st.engine.platform_info())
}

async fn handle_probe(
    State(st): State<BridgeState>,
    Json(req): Json<ProbeRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let res = st.engine.probe(req).await.map_err(json_err)?;
    Ok(Json(res))
}

async fn handle_list_tasks(State(st): State<BridgeState>) -> impl IntoResponse {
    Json(st.engine.list_tasks())
}

async fn handle_add_task(
    State(st): State<BridgeState>,
    Json(req): Json<AddTaskRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let task = st.engine.add_task(req).await.map_err(json_err)?;
    Ok(Json(task))
}

/// Dedicated endpoint for Chrome / Edge Manifest V3 extension auto-interception
async fn handle_browser_intercept(
    State(st): State<BridgeState>,
    Json(req): Json<AddTaskRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let task = st.engine.add_task(req).await.map_err(json_err)?;
    Ok(Json(serde_json::json!({
        "accepted": true,
        "taskId": task.id,
        "filename": task.filename,
    })))
}

async fn handle_batch_add_tasks(
    State(st): State<BridgeState>,
    Json(reqs): Json<Vec<AddTaskRequest>>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let tasks = st.engine.batch_add_tasks(reqs).await.map_err(json_err)?;
    Ok(Json(tasks))
}

async fn handle_update_task_url(
    State(st): State<BridgeState>,
    Path(id): Path<String>,
    Json(body): Json<UpdateTaskUrlRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let updated = st
        .engine
        .update_task_url(&id, body.url, body.headers)
        .map_err(json_err)?;
    Ok(Json(updated))
}

async fn handle_media_tools_status(State(st): State<BridgeState>) -> impl IntoResponse {
    Json(st.engine.get_media_tools_status().await)
}

async fn handle_install_media_tools(
    State(st): State<BridgeState>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let status = st.engine.install_media_tools().await.map_err(json_err)?;
    Ok(Json(status))
}

async fn handle_media_install_progress(State(st): State<BridgeState>) -> impl IntoResponse {
    Json(st.engine.get_media_install_progress())
}

async fn handle_probe_media(
    State(st): State<BridgeState>,
    Json(req): Json<ProbeRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let res = st
        .engine
        .probe_media(req.url, req.headers)
        .await
        .map_err(json_err)?;
    Ok(Json(res))
}

async fn handle_add_media_task(
    State(st): State<BridgeState>,
    Json(req): Json<MediaTaskRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let task = st.engine.add_media_task(req).await.map_err(json_err)?;
    Ok(Json(task))
}

async fn handle_media_intercept(
    State(st): State<BridgeState>,
    Json(payload): Json<MediaInterceptPayload>,
) -> impl IntoResponse {
    st.engine.notify_media_intercept(payload);
    Json(serde_json::json!({
        "accepted": true,
        "mode": "mediaPicker",
    }))
}

async fn handle_pause_task(
    State(st): State<BridgeState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    st.engine.pause_task(&id).map_err(json_err)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn handle_resume_task(
    State(st): State<BridgeState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    st.engine.resume_task(&id).map_err(json_err)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn handle_pause_all(
    State(st): State<BridgeState>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    st.engine.pause_all().map_err(json_err)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn handle_resume_all(
    State(st): State<BridgeState>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    st.engine.resume_all().map_err(json_err)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn handle_task_tuning(
    State(st): State<BridgeState>,
    Path(id): Path<String>,
    Json(update): Json<TaskTuningUpdate>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let updated = st.engine.update_task_tuning(&id, update).map_err(json_err)?;
    Ok(Json(updated))
}

async fn handle_task_detail(
    State(st): State<BridgeState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    st.engine.set_inspected_task(Some(id.clone()));
    match st.engine.get_task_detail(&id) {
        Some(detail) => Ok(Json(detail)),
        None => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorReply {
                error: "找不到指定任務".to_string(),
            }),
        )),
    }
}

async fn handle_delete_task(
    State(st): State<BridgeState>,
    Path(id): Path<String>,
    Query(q): Query<DeleteQuery>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    st.engine
        .delete_task(&id, q.delete_files)
        .map_err(json_err)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn handle_get_settings(State(st): State<BridgeState>) -> impl IntoResponse {
    Json(st.engine.get_settings())
}

async fn handle_list_targets(State(st): State<BridgeState>) -> impl IntoResponse {
    Json(st.engine.list_upload_targets())
}

async fn handle_browse_targets(
    State(st): State<BridgeState>,
    Query(q): Query<BrowseTargetQuery>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let res = st
        .engine
        .browse_upload_target(&q.key, &q.path)
        .await
        .map_err(json_err)?;
    Ok(Json(res))
}

async fn handle_update_settings(
    State(st): State<BridgeState>,
    Json(next): Json<EngineSettings>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let saved = st.engine.update_settings(next).map_err(json_err)?;
    Ok(Json(saved))
}

async fn handle_set_speed_limit(
    State(st): State<BridgeState>,
    Json(body): Json<GlobalSpeedBody>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let saved = st
        .engine
        .set_global_speed_limit(body.speed_limit_bps)
        .map_err(json_err)?;
    Ok(Json(saved))
}

async fn handle_model_hub_inspect(
    State(st): State<BridgeState>,
    Json(body): Json<ModelHubInspectBody>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let res = st
        .engine
        .model_hub_inspect(&body.url, body.proxy_override)
        .await
        .map_err(json_err)?;
    Ok(Json(res))
}

async fn handle_model_hub_enqueue(
    State(st): State<BridgeState>,
    Json(req): Json<ModelHubEnqueueRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let tasks = st
        .engine
        .model_hub_enqueue(req)
        .await
        .map_err(json_err)?;
    Ok((StatusCode::CREATED, Json(tasks)))
}

async fn handle_model_hub_handoff(
    State(st): State<BridgeState>,
    Json(body): Json<ModelHubHandoffBody>,
) -> impl IntoResponse {
    st.engine.notify_model_hub_handoff(body.url);
    (StatusCode::ACCEPTED, Json(serde_json::json!({ "ok": true })))
}

async fn handle_remote_browse_search(
    State(st): State<BridgeState>,
    Json(query): Json<RemoteBrowseQuery>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let res = st.engine.remote_browse(query).await.map_err(json_err)?;
    Ok(Json(res))
}

async fn handle_cloud_watch_list(
    State(st): State<BridgeState>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let rules = st.engine.cloud_watch_list().map_err(json_err)?;
    Ok(Json(rules))
}

async fn handle_cloud_watch_sync(
    State(st): State<BridgeState>,
    body: Option<Json<CloudWatchSyncBody>>,
) -> Result<impl IntoResponse, (StatusCode, Json<ErrorReply>)> {
    let rule_id = body.and_then(|Json(b)| b.rule_id);
    let reports = st
        .engine
        .cloud_watch_sync_now(rule_id.as_deref())
        .await
        .map_err(json_err)?;
    Ok(Json(reports))
}

async fn handle_ws_upgrade(
    ws: WebSocketUpgrade,
    State(st): State<BridgeState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws_client(socket, st.engine))
}

async fn handle_ws_client(mut socket: WebSocket, engine: Arc<DownloadEngine>) {
    let mut rx = engine.subscribe_telemetry();
    // Push initial snapshot right away
    let initial = engine.collect_telemetry(0.1, false);
    if let Ok(txt) = serde_json::to_string(&initial) {
        if socket.send(Message::Text(txt.into())).await.is_err() {
            return;
        }
    }

    loop {
        tokio::select! {
            res = rx.recv() => {
                match res {
                    Ok(snap) => {
                        if let Ok(txt) = serde_json::to_string(&snap) {
                            if socket.send(Message::Text(txt.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(txt))) => {
                        if let Ok(cmd) = serde_json::from_str::<WsClientCommand>(&txt) {
                            engine.set_inspected_task(cmd.inspect_task_id);
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
}

struct AntiBanGuard {
    counter: Arc<AtomicUsize>,
}

impl Drop for AntiBanGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Built-in deterministic HTTP 206 Partial Content benchmark & Work-Stealing / Anti-Ban lab server!
async fn handle_lab_stream(
    State(st): State<BridgeState>,
    Path(preset): Path<String>,
    headers: HeaderMap,
) -> Response {
    let (total_bytes, filename, etag, enforce_antiban_limit): (u64, &str, &str, Option<usize>) =
        match preset.as_str() {
            "128mb-turbo" => (
                128 * 1024 * 1024,
                "FluxGet_Win11_SDK_Image_128MB.iso",
                "\"fluxget-lab-128mb-v1\"",
                None,
            ),
            "256mb-extreme" => (
                256 * 1024 * 1024,
                "FluxGet_UltraAssets_256MB.7z",
                "\"fluxget-lab-256mb-v1\"",
                None,
            ),
            "48mb-antiban" => (
                48 * 1024 * 1024,
                "CloudWAF_Strict_Protected_48MB.zip",
                "\"fluxget-lab-48mb-waf\"",
                Some(6), // Rejects > 6 concurrent range connections with HTTP 429!
            ),
            _ => (
                64 * 1024 * 1024,
                "FluxGet_Benchmark_64MB.bin",
                "\"fluxget-lab-64mb-v1\"",
                None,
            ),
        };

    // Parse Range header: `bytes=start-end`
    let range_hdr = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    let (is_partial, start, end_inclusive) = if let Some(spec) = range_hdr.strip_prefix("bytes=") {
        if let Some((s_str, e_str)) = spec.split_once('-') {
            let s = s_str.trim().parse::<u64>().unwrap_or(0);
            let e = if e_str.trim().is_empty() {
                total_bytes - 1
            } else {
                e_str.trim().parse::<u64>().unwrap_or(total_bytes - 1).min(total_bytes - 1)
            };
            if s <= e && s < total_bytes {
                (true, s, e)
            } else {
                return Response::builder()
                    .status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{total_bytes}"))
                    .body(Body::empty())
                    .unwrap();
            }
        } else {
            (false, 0, total_bytes - 1)
        }
    } else {
        (false, 0, total_bytes - 1)
    };

    let content_len = end_inclusive - start + 1;
    let is_probe = content_len <= 1;

    // Simulate strict WAF 429 rate-limit on `48mb-antiban` when non-probe connections > 6
    let guard_opt = if let (false, Some(max_allowed)) = (is_probe, enforce_antiban_limit) {
        let prev = st.lab_antiban_active.fetch_add(1, Ordering::AcqRel);
        if prev >= max_allowed {
            st.lab_antiban_active.fetch_sub(1, Ordering::AcqRel);
            return Response::builder()
                .status(StatusCode::TOO_MANY_REQUESTS)
                .header("Retry-After", "2")
                .body(Body::from("429 Too Many Concurrent Connections from Single IP"))
                .unwrap();
        }
        Some(AntiBanGuard {
            counter: st.lab_antiban_active.clone(),
        })
    } else {
        None
    };

    let conn_num = st.lab_conn_seq.fetch_add(1, Ordering::Relaxed);
    // Simulate realistic heterogeneous internet routes: every 3rd TCP connection is slower (~1.6 MB/s)
    // while fast routes stream at ~5.5 MB/s, making IDM-style Dynamic Work-Stealing clearly visible!
    let chunk_delay_ms: u64 = if is_probe {
        0
    } else if conn_num % 3 == 1 {
        38 // ~1.6 MB/s per slow route (64KB / 38ms)
    } else {
        11 // ~5.8 MB/s per fast route (64KB / 11ms)
    };

    let stream = futures_util::stream::unfold(
        (start, end_inclusive, guard_opt),
        move |(cur, end_inc, guard)| async move {
            if cur > end_inc {
                drop(guard);
                return None;
            }
            if chunk_delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(chunk_delay_ms)).await;
            }
            let step = (end_inc - cur + 1).min(64 * 1024) as usize;
            // Deterministic byte pattern `((offset >> 3) ^ offset) as u8` so multi-thread vs single-thread SHA-256 matches 100%!
            let mut buf = vec![0u8; step];
            for (i, b) in buf.iter_mut().enumerate() {
                let pos = cur + i as u64;
                *b = ((pos.wrapping_mul(1315423911)) ^ (pos >> 7)) as u8;
            }
            Some((Ok::<Bytes, std::io::Error>(Bytes::from(buf)), (cur + step as u64, end_inc, guard)))
        },
    );

    let mut builder = Response::builder()
        .status(if is_partial {
            StatusCode::PARTIAL_CONTENT
        } else {
            StatusCode::OK
        })
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, content_len.to_string())
        .header(header::ETAG, etag)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        );

    if is_partial {
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{end_inclusive}/{total_bytes}"),
        );
    }

    builder.body(Body::from_stream(stream)).unwrap()
}

async fn handle_bundle_download(Path(filename): Path<String>) -> Response {
    if filename.contains("..") || filename.contains('/') || filename.contains('\\') {
        return (StatusCode::BAD_REQUEST, "Invalid filename").into_response();
    }
    let bundle_dir = std::env::var("FLUXGET_BUNDLE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("/home/antigravity/fluxget/release-bundles"));
    let target = bundle_dir.join(&filename);
    let Ok(data) = tokio::fs::read(&target).await else {
        return (StatusCode::NOT_FOUND, "Bundle file not found").into_response();
    };
    let ctype = if filename.ends_with(".zip") {
        "application/zip"
    } else if filename.ends_with(".md") {
        "text/markdown; charset=utf-8"
    } else {
        "application/octet-stream"
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, ctype)
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        )
        .body(Body::from(data))
        .unwrap()
}
