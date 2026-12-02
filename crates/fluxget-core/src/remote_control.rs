use crate::coordinator::now_ms;
use crate::engine::DownloadEngine;
use crate::models::{AddTaskRequest, TaskStatus};
use anyhow::{Context, Result};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use parking_lot::RwLock;
use ring::constant_time::verify_slices_are_equal;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub const PAIRING_TOKEN_TTL_MS: u64 = 24 * 60 * 60 * 1000;
pub const SESSION_TOKEN_TTL_MS: u64 = 12 * 60 * 60 * 1000;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelegramBotConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub bot_token: String,
    #[serde(default)]
    pub has_token: bool,
    #[serde(default)]
    pub allowed_chat_ids: Vec<i64>,
    #[serde(default = "default_true")]
    pub notify_on_complete: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelegramBotStatus {
    pub enabled: bool,
    pub running: bool,
    #[serde(default)]
    pub bot_username: Option<String>,
    #[serde(default)]
    pub last_poll_ms: Option<u64>,
    #[serde(default)]
    pub last_error: Option<String>,
    pub handled_commands: u64,
    pub rejected_unauthorized: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanRemoteConfig {
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanRemoteStatus {
    pub enabled: bool,
    pub listen_addr: String,
    pub port: u16,
    pub lan_ip: String,
    pub remote_url: String,
    pub pairing_token: String,
    pub token_expires_at_ms: u64,
    pub active_sessions: usize,
}

// ============================================================================
// Telegram Bot Logic (#17)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TelegramCommand {
    List,
    Status,
    Help,
    Add(String),
    Pause(String),
    Resume(String),
    Unknown(String),
}

pub fn is_chat_authorized(allowed_chat_ids: &[i64], chat_id: i64) -> bool {
    !allowed_chat_ids.is_empty() && allowed_chat_ids.contains(&chat_id)
}

pub fn parse_telegram_command(text: &str) -> TelegramCommand {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return TelegramCommand::Unknown(String::new());
    }
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let raw_cmd = parts.next().unwrap_or("");
    let arg = parts.next().unwrap_or("").trim().to_string();
    let cmd_base = raw_cmd
        .split('@')
        .next()
        .unwrap_or(raw_cmd)
        .to_ascii_lowercase();

    match cmd_base.as_str() {
        "/list" | "/ls" => TelegramCommand::List,
        "/status" | "/stat" => TelegramCommand::Status,
        "/help" | "/start" => TelegramCommand::Help,
        "/add" => TelegramCommand::Add(arg),
        "/pause" => TelegramCommand::Pause(arg),
        "/resume" => TelegramCommand::Resume(arg),
        _ => TelegramCommand::Unknown(cmd_base),
    }
}

pub fn mask_bot_token(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return String::new();
    }
    if t.len() <= 8 {
        return "****".to_string();
    }
    format!("{}****{}", &t[..4], &t[t.len() - 4..])
}

#[derive(Debug, Deserialize)]
pub struct TelegramUpdate {
    pub update_id: i64,
    #[serde(default)]
    pub message: Option<TelegramMessage>,
}

#[derive(Debug, Deserialize)]
pub struct TelegramMessage {
    pub chat: TelegramChat,
    #[serde(default)]
    pub text: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TelegramChat {
    pub id: i64,
}

#[derive(Deserialize)]
struct TgApiResponse<T> {
    ok: bool,
    #[serde(default)]
    result: Option<T>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Default, Deserialize)]
struct TgUser {
    #[serde(default)]
    username: Option<String>,
}

pub async fn get_telegram_me(client: &reqwest::Client, bot_token: &str) -> Result<String> {
    let url = format!("https://api.telegram.org/bot{}/getMe", bot_token.trim());
    let resp = client
        .get(&url)
        .timeout(Duration::from_secs(10))
        .send()
        .await?
        .json::<TgApiResponse<TgUser>>()
        .await?;
    if !resp.ok {
        anyhow::bail!(
            "Telegram getMe 失敗: {}",
            resp.description.unwrap_or_else(|| "unknown".to_string())
        );
    }
    Ok(resp
        .result
        .and_then(|u| u.username)
        .unwrap_or_else(|| "FluxGetBot".to_string()))
}

pub async fn send_telegram_message(
    client: &reqwest::Client,
    bot_token: &str,
    chat_id: i64,
    text: &str,
) -> Result<()> {
    let url = format!("https://api.telegram.org/bot{}/sendMessage", bot_token.trim());
    let resp = client
        .post(&url)
        .timeout(Duration::from_secs(10))
        .json(&serde_json::json!({
            "chat_id": chat_id,
            "text": text,
            "disable_web_page_preview": true,
        }))
        .send()
        .await?
        .json::<TgApiResponse<serde_json::Value>>()
        .await?;
    if !resp.ok {
        anyhow::bail!(
            "Telegram sendMessage 失敗: {}",
            resp.description.unwrap_or_else(|| "unknown".to_string())
        );
    }
    Ok(())
}

pub async fn poll_telegram_updates(
    client: &reqwest::Client,
    bot_token: &str,
    offset: i64,
) -> Result<Vec<TelegramUpdate>> {
    let url = format!("https://api.telegram.org/bot{}/getUpdates", bot_token.trim());
    let resp = client
        .get(&url)
        .query(&[("offset", offset.to_string()), ("timeout", "20".to_string())])
        .timeout(Duration::from_secs(30))
        .send()
        .await?
        .json::<TgApiResponse<Vec<TelegramUpdate>>>()
        .await?;
    if !resp.ok {
        anyhow::bail!(
            "Telegram getUpdates 失敗: {}",
            resp.description.unwrap_or_else(|| "unknown".to_string())
        );
    }
    Ok(resp.result.unwrap_or_default())
}

// ============================================================================
// LAN Mobile Web Remote Auth & Server (#17)
// ============================================================================

pub fn generate_random_token(byte_len: usize) -> String {
    let rng = SystemRandom::new();
    let mut buf = vec![0u8; byte_len.max(16)];
    rng.fill(&mut buf).expect("SystemRandom fill failed");
    URL_SAFE_NO_PAD.encode(&buf)
}

pub fn constant_time_str_eq(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    verify_slices_are_equal(a.as_bytes(), b.as_bytes()).is_ok()
}

pub fn detect_lan_ipv4() -> String {
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(local) = sock.local_addr() {
                let ip = local.ip();
                if !ip.is_loopback() && !ip.is_unspecified() {
                    return ip.to_string();
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

pub struct LanRemoteRuntime {
    pub enabled: bool,
    pub port: u16,
    pub lan_ip: String,
    pub pairing_token: String,
    pub token_expires_at_ms: u64,
    pub sessions: HashMap<String, u64>,
    pub shutdown_token: Option<CancellationToken>,
}

impl LanRemoteRuntime {
    pub fn new() -> Self {
        let now = now_ms();
        Self {
            enabled: false,
            port: 0,
            lan_ip: detect_lan_ipv4(),
            pairing_token: generate_random_token(32),
            token_expires_at_ms: now + PAIRING_TOKEN_TTL_MS,
            sessions: HashMap::new(),
            shutdown_token: None,
        }
    }

    pub fn rotate_token(&mut self, now: u64) {
        self.pairing_token = generate_random_token(32);
        self.token_expires_at_ms = now + PAIRING_TOKEN_TTL_MS;
        self.sessions.clear();
        self.lan_ip = detect_lan_ipv4();
    }

    pub fn prune_expired_sessions(&mut self, now: u64) {
        self.sessions.retain(|_, exp| *exp > now);
    }

    pub fn verify_token(&mut self, presented: &str, now: u64) -> bool {
        let candidate = presented.trim();
        if candidate.is_empty() {
            return false;
        }
        self.prune_expired_sessions(now);
        let pairing_valid =
            now < self.token_expires_at_ms && constant_time_str_eq(&self.pairing_token, candidate);

        let mut session_valid = false;
        for (sess_tok, exp) in &self.sessions {
            if *exp > now && constant_time_str_eq(sess_tok, candidate) {
                session_valid = true;
            }
        }
        pairing_valid || session_valid
    }

    pub fn exchange_pairing_for_session(&mut self, presented: &str, now: u64) -> Option<String> {
        let candidate = presented.trim();
        if candidate.is_empty() || now >= self.token_expires_at_ms {
            return None;
        }
        if !constant_time_str_eq(&self.pairing_token, candidate) {
            return None;
        }
        self.prune_expired_sessions(now);
        if self.sessions.len() >= 32 {
            self.sessions.clear();
        }
        let session_tok = generate_random_token(32);
        self.sessions
            .insert(session_tok.clone(), now + SESSION_TOKEN_TTL_MS);
        Some(session_tok)
    }

    pub fn snapshot(&mut self, now: u64) -> LanRemoteStatus {
        self.prune_expired_sessions(now);
        let remote_url = if self.enabled && self.port > 0 {
            format!(
                "http://{}:{}/remote?token={}",
                self.lan_ip, self.port, self.pairing_token
            )
        } else {
            String::new()
        };
        LanRemoteStatus {
            enabled: self.enabled,
            listen_addr: if self.enabled && self.port > 0 {
                format!("0.0.0.0:{}", self.port)
            } else {
                String::new()
            },
            port: self.port,
            lan_ip: self.lan_ip.clone(),
            remote_url,
            pairing_token: self.pairing_token.clone(),
            token_expires_at_ms: self.token_expires_at_ms,
            active_sessions: self.sessions.len(),
        }
    }
}

impl Default for LanRemoteRuntime {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
struct LanRemoteState {
    engine: Arc<DownloadEngine>,
    runtime: Arc<RwLock<LanRemoteRuntime>>,
}

#[derive(Deserialize)]
struct AuthQuery {
    #[serde(default)]
    token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthBody {
    token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteAddBody {
    url: String,
    #[serde(default)]
    filename: Option<String>,
}

fn extract_presented_token(headers: &HeaderMap, q_token: Option<&str>) -> Option<String> {
    if let Some(v) = headers
        .get("x-fluxget-remote-token")
        .and_then(|h| h.to_str().ok())
    {
        let t = v.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if let Some(auth) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
    {
        if let Some(bearer) = auth.strip_prefix("Bearer ").or_else(|| auth.strip_prefix("bearer ")) {
            let t = bearer.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    q_token
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn authorize_lan_request(
    st: &LanRemoteState,
    headers: &HeaderMap,
    q: Option<&AuthQuery>,
) -> std::result::Result<(), (StatusCode, Json<serde_json::Value>)> {
    let presented = extract_presented_token(headers, q.and_then(|x| x.token.as_deref()))
        .unwrap_or_default();
    let ok = st.runtime.write().verify_token(&presented, now_ms());
    if !ok {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "Unauthorized or expired LAN pairing token" })),
        ));
    }
    Ok(())
}

pub fn build_lan_remote_router(
    engine: Arc<DownloadEngine>,
    runtime: Arc<RwLock<LanRemoteRuntime>>,
) -> Router {
    let state = LanRemoteState { engine, runtime };
    Router::new()
        .route("/", get(handle_mobile_page))
        .route("/remote", get(handle_mobile_page))
        .route("/remote/api/auth", post(handle_lan_auth))
        .route("/remote/api/tasks", get(handle_lan_tasks))
        .route("/remote/api/tasks/add", post(handle_lan_add_task))
        .route("/remote/api/tasks/{id}/pause", post(handle_lan_pause_task))
        .route("/remote/api/tasks/{id}/resume", post(handle_lan_resume_task))
        .with_state(state)
}

pub async fn start_lan_remote_server(
    engine: Arc<DownloadEngine>,
    runtime: Arc<RwLock<LanRemoteRuntime>>,
) -> Result<SocketAddr> {
    let listener = tokio::net::TcpListener::bind("0.0.0.0:0")
        .await
        .context("無法啟動 LAN 行動遙控監聽器")?;
    let local_addr = listener.local_addr()?;
    let cancel = CancellationToken::new();

    {
        let mut guard = runtime.write();
        if let Some(old) = guard.shutdown_token.take() {
            old.cancel();
        }
        guard.enabled = true;
        guard.port = local_addr.port();
        guard.lan_ip = detect_lan_ipv4();
        guard.shutdown_token = Some(cancel.clone());
    }

    let app = build_lan_remote_router(engine, runtime.clone());
    tokio::spawn(async move {
        let server = axum::serve(listener, app).with_graceful_shutdown(async move {
            cancel.cancelled().await;
        });
        let _ = server.await;
    });

    Ok(local_addr)
}

async fn handle_mobile_page() -> impl IntoResponse {
    Html(MOBILE_REMOTE_HTML)
}

async fn handle_lan_auth(
    State(st): State<LanRemoteState>,
    Json(body): Json<AuthBody>,
) -> impl IntoResponse {
    if let Some(session) = st
        .runtime
        .write()
        .exchange_pairing_for_session(&body.token, now_ms())
    {
        (
            StatusCode::OK,
            Json(serde_json::json!({ "ok": true, "sessionToken": session })),
        )
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "ok": false, "error": "Invalid or expired pairing token" })),
        )
    }
}

async fn handle_lan_tasks(
    State(st): State<LanRemoteState>,
    headers: HeaderMap,
    Query(q): Query<AuthQuery>,
) -> std::result::Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    authorize_lan_request(&st, &headers, Some(&q))?;
    let tasks = st.engine.list_tasks();
    let global_speed_bps: u64 = tasks
        .iter()
        .filter(|t| t.status == TaskStatus::Downloading)
        .map(|t| t.speed_bps)
        .sum();
    Ok(Json(serde_json::json!({
        "globalSpeedBps": global_speed_bps,
        "tasks": tasks,
    })))
}

async fn handle_lan_add_task(
    State(st): State<LanRemoteState>,
    headers: HeaderMap,
    Query(q): Query<AuthQuery>,
    Json(body): Json<RemoteAddBody>,
) -> std::result::Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    authorize_lan_request(&st, &headers, Some(&q))?;
    let task = st
        .engine
        .add_task(AddTaskRequest {
            url: body.url,
            filename: body.filename,
            start_immediately: Some(true),
            ..Default::default()
        })
        .await
        .map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": format!("{e:#}") })),
            )
        })?;
    Ok((StatusCode::CREATED, Json(task)))
}

async fn handle_lan_pause_task(
    State(st): State<LanRemoteState>,
    headers: HeaderMap,
    Query(q): Query<AuthQuery>,
    Path(id): Path<String>,
) -> std::result::Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    authorize_lan_request(&st, &headers, Some(&q))?;
    st.engine.pause_task(&id).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": format!("{e:#}") })),
        )
    })?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn handle_lan_resume_task(
    State(st): State<LanRemoteState>,
    headers: HeaderMap,
    Query(q): Query<AuthQuery>,
    Path(id): Path<String>,
) -> std::result::Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    authorize_lan_request(&st, &headers, Some(&q))?;
    st.engine.resume_task(&id).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": format!("{e:#}") })),
        )
    })?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

const MOBILE_REMOTE_HTML: &str = r#"<!doctype html>
<html lang="zh-Hant">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1" />
<title>FluxGet LAN 行動遙控</title>
<style>
  :root { color-scheme: dark light; --bg:#0f172a; --card:#1e293b; --fg:#f8fafc; --muted:#94a3b8; --accent:#38bdf8; --ok:#22c55e; --warn:#f59e0b; --err:#ef4444; }
  @media (prefers-color-scheme: light) { :root { --bg:#f1f5f9; --card:#ffffff; --fg:#0f172a; --muted:#64748b; --accent:#0284c7; } }
  * { box-sizing:border-box; }
  body { margin:0; font-family:system-ui,-apple-system,sans-serif; background:var(--bg); color:var(--fg); padding:14px; }
  .wrap { max-width:640px; margin:0 auto; }
  .hdr { display:flex; justify-content:space-between; align-items:center; margin-bottom:12px; }
  .badge { background:var(--card); padding:6px 12px; border-radius:999px; font-size:13px; border:1px solid rgba(148,163,184,0.25); }
  .add { display:flex; gap:8px; margin-bottom:14px; }
  input { flex:1; padding:10px 12px; border-radius:10px; border:1px solid rgba(148,163,184,0.35); background:var(--card); color:var(--fg); font-size:14px; }
  button { padding:10px 14px; border:none; border-radius:10px; background:var(--accent); color:#fff; font-weight:600; cursor:pointer; }
  button.sec { background:rgba(148,163,184,0.2); color:var(--fg); padding:6px 10px; font-size:12px; }
  .card { background:var(--card); border-radius:14px; padding:12px; margin-bottom:10px; border:1px solid rgba(148,163,184,0.2); }
  .row { display:flex; justify-content:space-between; align-items:center; gap:8px; }
  .name { font-weight:600; font-size:14px; word-break:break-all; }
  .meta { font-size:12px; color:var(--muted); margin-top:4px; }
  .bar { height:6px; border-radius:999px; background:rgba(148,163,184,0.2); overflow:hidden; margin-top:8px; }
  .fill { height:100%; background:var(--accent); transition:width 0.3s; }
</style>
</head>
<body>
<div class="wrap">
  <div class="hdr">
    <h2 style="margin:0;font-size:18px;">FluxGet 行動遙控</h2>
    <div id="spd" class="badge">0 KB/s</div>
  </div>
  <div class="add">
    <input id="urlInput" type="url" placeholder="貼上 http/https 下載連結..." />
    <button onclick="addTask()">下載</button>
  </div>
  <div id="statusMsg" class="meta" style="margin-bottom:8px;"></div>
  <div id="list"></div>
</div>
<script>
let tok = new URLSearchParams(location.search).get('token') || localStorage.getItem('fluxget_lan_token') || '';
if (new URLSearchParams(location.search).get('token')) {
  localStorage.setItem('fluxget_lan_token', tok);
  history.replaceState({}, '', '/remote');
}
async function ensureSession() {
  if (!tok) return;
  try {
    const r = await fetch('/remote/api/auth', { method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify({token:tok}) });
    if (r.ok) { const j = await r.json(); if (j.sessionToken) { tok = j.sessionToken; localStorage.setItem('fluxget_lan_token', tok); } }
  } catch {}
}
function escHtml(s){ return String(s||'').replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;').replace(/'/g,'&#39;'); }
function fmtBytes(b){ if(!b)return '0 B'; const u=['B','KB','MB','GB']; let i=0; while(b>=1024&&i<3){b/=1024;i++;} return b.toFixed(i?1:0)+' '+u[i]; }
async function api(path, opts={}){
  const r = await fetch(path, { ...opts, headers: { 'Content-Type':'application/json', 'X-FluxGet-Remote-Token': tok, ...(opts.headers||{}) } });
  if (r.status === 401) { document.getElementById('statusMsg').textContent = '配對權杖已過期或無效，請重新掃描 QR Code'; throw new Error('unauthorized'); }
  return r.json();
}
async function refresh(){
  try {
    const data = await api('/remote/api/tasks');
    document.getElementById('spd').textContent = fmtBytes(data.globalSpeedBps) + '/s';
    const root = document.getElementById('list');
    root.innerHTML = '';
    for (const t of (data.tasks || []).slice(0, 30)) {
      const pct = t.totalBytes > 0 ? Math.min(100, (t.downloadedBytes / t.totalBytes) * 100) : (t.status === 'completed' ? 100 : 0);
      const canPause = ['downloading','queued','probing'].includes(t.status);
      const canResume = ['paused','error'].includes(t.status);
      const safeId = escHtml(t.id);
      const safeStatus = escHtml(t.status);
      const div = document.createElement('div');
      div.className = 'card';
      div.innerHTML = `<div class="row"><div class="name">${escHtml(t.filename)}</div>` +
        (canPause ? `<button class="sec" onclick="act('${safeId}','pause')">暫停</button>` :
         canResume ? `<button class="sec" onclick="act('${safeId}','resume')">繼續</button>` : `<span class="meta">${safeStatus}</span>`) +
        `</div><div class="meta">${safeStatus} · ${fmtBytes(t.downloadedBytes)} / ${fmtBytes(t.totalBytes)} · ${fmtBytes(t.speedBps)}/s</div>` +
        `<div class="bar"><div class="fill" style="width:${pct.toFixed(1)}%"></div></div>`;
      root.appendChild(div);
    }
    document.getElementById('statusMsg').textContent = '';
  } catch {}
}
async function addTask(){
  const inp = document.getElementById('urlInput');
  const url = inp.value.trim(); if(!url) return;
  await api('/remote/api/tasks/add', { method:'POST', body:JSON.stringify({url}) });
  inp.value = ''; refresh();
}
async function act(id, op){ await api(`/remote/api/tasks/${id}/${op}`, { method:'POST' }); refresh(); }
ensureSession().then(() => { refresh(); setInterval(refresh, 1500); });
</script>
</body>
</html>"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_telegram_allowlist_and_command_parser() {
        assert!(!is_chat_authorized(&[], 123456));
        assert!(!is_chat_authorized(&[111, 222], 999));
        assert!(is_chat_authorized(&[111, 222], 222));

        assert_eq!(parse_telegram_command("/list@MyBot"), TelegramCommand::List);
        assert_eq!(parse_telegram_command("/status"), TelegramCommand::Status);
        assert_eq!(
            parse_telegram_command("/add https://example.com/a.zip"),
            TelegramCommand::Add("https://example.com/a.zip".to_string())
        );
        assert_eq!(
            parse_telegram_command("/pause abc-123"),
            TelegramCommand::Pause("abc-123".to_string())
        );
        assert_eq!(
            parse_telegram_command("/resume abc-123"),
            TelegramCommand::Resume("abc-123".to_string())
        );
    }

    #[test]
    fn test_lan_remote_system_random_token_ttl_and_rotate() {
        let mut rt = LanRemoteRuntime::new();
        let now = 1_700_000_000_000u64;
        rt.token_expires_at_ms = now + 60_000;
        let orig_tok = rt.pairing_token.clone();
        assert!(orig_tok.len() >= 32);

        assert!(rt.verify_token(&orig_tok, now + 1000));
        assert!(!rt.verify_token("wrong-token", now + 1000));
        assert!(!rt.verify_token("", now + 1000));
        // Expired pairing token rejected
        assert!(!rt.verify_token(&orig_tok, now + 60_001));

        // Exchange pairing token for session token
        let sess = rt.exchange_pairing_for_session(&orig_tok, now + 1000).unwrap();
        assert!(rt.verify_token(&sess, now + 1000));

        // Rotate invalidates both previous pairing token and previous session tokens
        rt.rotate_token(now + 2000);
        assert!(!rt.verify_token(&orig_tok, now + 3000));
        assert!(!rt.verify_token(&sess, now + 3000));
        assert!(rt.verify_token(&rt.pairing_token.clone(), now + 3000));
    }
}
