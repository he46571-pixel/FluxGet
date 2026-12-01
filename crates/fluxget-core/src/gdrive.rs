use crate::models::{BatchUploadResult, GdriveAccountRecord, GdriveAccountSummary};
use crate::probe::build_http_client;
use crate::remote_browse::{
    extract_extension, GoogleDocExportOption, RemoteBrowseItem, RemoteMatchMode, RemoteSearchScope,
    RemoteSortDir, RemoteSortField,
};
use crate::storage::Storage;
use crate::webdav::{parse_webdav_date_ms, WebDavUploadProgress};
use anyhow::{Context, Result};
use futures_util::StreamExt;
use parking_lot::RwLock;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{Mutex as AsyncMutex, Semaphore};
use url::Url;

const CONFIG_FILE: &str = "gdrive_config.json";
const SESSION_FILE: &str = "gdrive_session.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GdriveConfig {
    pub client_id: String,
    #[serde(default)]
    pub client_secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GdriveSession {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at_ms: u64,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub storage_limit: Option<u64>,
    pub storage_usage: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GdriveStatus {
    pub configured: bool,
    pub signed_in: bool,
    pub client_id: String,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub storage_limit: Option<u64>,
    pub storage_usage: Option<u64>,
    #[serde(default)]
    pub active_account_id: Option<String>,
    #[serde(default)]
    pub accounts: Vec<GdriveAccountSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GdriveFileItem {
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub size: u64,
    pub md5_checksum: Option<String>,
    pub sha256_checksum: Option<String>,
    pub modified_time: Option<String>,
    pub is_folder: bool,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn base64_url_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((input.len() * 4).div_ceil(3));
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i];
        let b1 = if i + 1 < input.len() { input[i + 1] } else { 0 };
        let b2 = if i + 2 < input.len() { input[i + 2] } else { 0 };

        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < input.len() {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        }
        if i + 2 < input.len() {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        }
        i += 3;
    }
    out
}

fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join(CONFIG_FILE)
}

fn session_path(data_dir: &Path) -> PathBuf {
    data_dir.join(SESSION_FILE)
}

pub fn load_config(data_dir: &Path) -> Option<GdriveConfig> {
    let raw = std::fs::read_to_string(config_path(data_dir)).ok()?;
    let mut cfg: GdriveConfig = serde_json::from_str(&raw).ok()?;
    if let Some(ref secret) = cfg.client_secret {
        let needs_mig = !secret.is_empty() && !secret.starts_with("dpapi:v1:");
        let plain = crate::platform::dpapi_unprotect_string(secret);
        cfg.client_secret = if plain.is_empty() { None } else { Some(plain.clone()) };
        if needs_mig {
            let _ = save_config(data_dir, &cfg.client_id, cfg.client_secret.clone());
        }
    }
    Some(cfg)
}

pub fn save_config(data_dir: &Path, client_id: &str, client_secret: Option<String>) -> Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let cfg = GdriveConfig {
        client_id: client_id.trim().to_string(),
        client_secret: client_secret.and_then(|s| {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(crate::platform::dpapi_protect_string(t))
            }
        }),
    };
    std::fs::write(config_path(data_dir), serde_json::to_string_pretty(&cfg)?)?;
    Ok(())
}

fn save_session_protected(data_dir: &Path, session: &GdriveSession) -> Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let mut protected = session.clone();
    protected.access_token = crate::platform::dpapi_protect_string(&protected.access_token);
    protected.refresh_token = protected
        .refresh_token
        .map(|rt| crate::platform::dpapi_protect_string(&rt));
    std::fs::write(session_path(data_dir), serde_json::to_string_pretty(&protected)?)?;
    Ok(())
}

pub fn load_session(data_dir: &Path) -> Option<GdriveSession> {
    let raw = std::fs::read_to_string(session_path(data_dir)).ok()?;
    let mut sess: GdriveSession = serde_json::from_str(&raw).ok()?;
    let needs_mig = (!sess.access_token.is_empty() && !sess.access_token.starts_with("dpapi:v1:"))
        || sess
            .refresh_token
            .as_deref()
            .is_some_and(|rt| !rt.is_empty() && !rt.starts_with("dpapi:v1:"));
    sess.access_token = crate::platform::dpapi_unprotect_string(&sess.access_token);
    sess.refresh_token = sess
        .refresh_token
        .map(|rt| crate::platform::dpapi_unprotect_string(&rt));
    if needs_mig {
        let _ = save_session_protected(data_dir, &sess);
    }
    Some(sess)
}

pub fn clear_session(data_dir: &Path) -> Result<()> {
    let p = session_path(data_dir);
    if p.exists() {
        std::fs::remove_file(p)?;
    }
    Ok(())
}

pub fn mirror_active_account_to_session(
    data_dir: &Path,
    active: Option<&GdriveAccountRecord>,
) {
    match active {
        Some(acc) => {
            let sess = GdriveSession {
                access_token: acc.access_token.clone(),
                refresh_token: acc.refresh_token.clone(),
                expires_at_ms: acc.expires_at_ms,
                email: if acc.email.is_empty() {
                    None
                } else {
                    Some(acc.email.clone())
                },
                display_name: if acc.display_name.is_empty() {
                    None
                } else {
                    Some(acc.display_name.clone())
                },
                storage_limit: acc.storage_limit,
                storage_usage: acc.storage_usage,
            };
            let _ = save_session_protected(data_dir, &sess);
            if !acc.client_id.trim().is_empty() {
                let _ = save_config(data_dir, &acc.client_id, acc.client_secret.clone());
            }
        }
        None => {
            let _ = clear_session(data_dir);
        }
    }
}

pub fn migrate_legacy_gdrive_if_needed(data_dir: &Path, storage: &Storage) {
    let existing = match storage.list_gdrive_accounts() {
        Ok(list) => list,
        Err(_) => return,
    };
    if !existing.is_empty() {
        return;
    }
    let Some(sess) = load_session(data_dir) else {
        return;
    };
    let cfg = load_config(data_dir);
    let now = now_ms();
    let rec = GdriveAccountRecord {
        id: uuid::Uuid::new_v4().to_string(),
        email: sess.email.unwrap_or_default(),
        display_name: sess.display_name.unwrap_or_default(),
        client_id: cfg.as_ref().map(|c| c.client_id.clone()).unwrap_or_default(),
        client_secret: cfg.and_then(|c| c.client_secret),
        access_token: sess.access_token,
        refresh_token: sess.refresh_token,
        expires_at_ms: sess.expires_at_ms,
        storage_limit: sess.storage_limit,
        storage_usage: sess.storage_usage,
        is_active: true,
        created_at_ms: now,
        updated_at_ms: now,
    };
    let _ = storage.upsert_gdrive_account(rec);
}

pub fn get_status(data_dir: &Path) -> GdriveStatus {
    let cfg = load_config(data_dir);
    let sess = load_session(data_dir);
    GdriveStatus {
        configured: cfg.as_ref().is_some_and(|c| !c.client_id.is_empty()),
        signed_in: sess.is_some(),
        client_id: cfg.map(|c| c.client_id).unwrap_or_default(),
        email: sess.as_ref().and_then(|s| s.email.clone()),
        display_name: sess.as_ref().and_then(|s| s.display_name.clone()),
        storage_limit: sess.as_ref().and_then(|s| s.storage_limit),
        storage_usage: sess.as_ref().and_then(|s| s.storage_usage),
        active_account_id: None,
        accounts: Vec::new(),
    }
}

pub fn get_status_with_storage(data_dir: &Path, storage: &Storage) -> GdriveStatus {
    migrate_legacy_gdrive_if_needed(data_dir, storage);
    let cfg = load_config(data_dir);
    let accounts = storage.list_gdrive_accounts().unwrap_or_default();
    if accounts.is_empty() {
        return get_status(data_dir);
    }
    let active = accounts
        .iter()
        .find(|a| a.is_active)
        .or_else(|| accounts.first())
        .cloned();
    let summaries: Vec<GdriveAccountSummary> = accounts.iter().map(GdriveAccountSummary::from).collect();
    let active_client_id = active
        .as_ref()
        .map(|a| a.client_id.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| cfg.as_ref().map(|c| c.client_id.clone()))
        .unwrap_or_default();

    GdriveStatus {
        configured: !active_client_id.is_empty(),
        signed_in: active.is_some(),
        client_id: active_client_id,
        email: active.as_ref().and_then(|a| {
            if a.email.is_empty() { None } else { Some(a.email.clone()) }
        }),
        display_name: active.as_ref().and_then(|a| {
            if a.display_name.is_empty() { None } else { Some(a.display_name.clone()) }
        }),
        storage_limit: active.as_ref().and_then(|a| a.storage_limit),
        storage_usage: active.as_ref().and_then(|a| a.storage_usage),
        active_account_id: active.map(|a| a.id),
        accounts: summaries,
    }
}

/// Extracts Google Drive file ID from common share/view/open/uc URLs (#61).
pub fn extract_gdrive_file_id(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host != "drive.google.com" && host != "docs.google.com" {
        return None;
    }

    let segs: Vec<&str> = parsed
        .path_segments()
        .map(|s| s.filter(|x| !x.is_empty()).collect())
        .unwrap_or_default();

    // e.g. /file/d/<FILE_ID>/view or /document/d/<FILE_ID>/edit
    if let Some(pos) = segs.iter().position(|&s| s == "d") {
        if let Some(id) = segs.get(pos + 1) {
            if id.len() >= 10 && *id != "u" {
                return Some((*id).to_string());
            }
        }
    }

    // e.g. /open?id=<FILE_ID> or /uc?id=<FILE_ID>
    for (k, v) in parsed.query_pairs() {
        if k == "id" && v.len() >= 10 {
            return Some(v.into_owned());
        }
    }

    None
}

fn open_browser_url(url: &str) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(0x0800_0000)
            .spawn()?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(url).spawn()?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(url).spawn()?;
        return Ok(());
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}

#[derive(Deserialize)]
struct DriveAboutResponse {
    user: Option<DriveUser>,
    #[serde(rename = "storageQuota")]
    storage_quota: Option<DriveQuota>,
}

#[derive(Deserialize)]
struct DriveUser {
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    #[serde(rename = "emailAddress")]
    email_address: Option<String>,
}

#[derive(Deserialize)]
struct DriveQuota {
    limit: Option<String>,
    usage: Option<String>,
}

pub async fn start_oauth_pkce_login(
    data_dir: &Path,
    client_id: &str,
    client_secret: Option<String>,
    _system_proxy: Option<&str>,
) -> Result<GdriveStatus> {
    start_oauth_pkce_login_inner(data_dir, None, client_id, client_secret, _system_proxy).await
}

pub async fn start_oauth_pkce_login_with_storage(
    data_dir: &Path,
    storage: &Storage,
    client_id: &str,
    client_secret: Option<String>,
    _system_proxy: Option<&str>,
) -> Result<GdriveStatus> {
    start_oauth_pkce_login_inner(
        data_dir,
        Some(storage),
        client_id,
        client_secret,
        _system_proxy,
    )
    .await
}

async fn start_oauth_pkce_login_inner(
    data_dir: &Path,
    storage: Option<&Storage>,
    client_id: &str,
    client_secret: Option<String>,
    _system_proxy: Option<&str>,
) -> Result<GdriveStatus> {
    let cid = client_id.trim();
    if cid.is_empty() {
        anyhow::bail!("請先輸入 Google Cloud OAuth 2.0 桌面應用程式 Client ID");
    }
    save_config(data_dir, cid, client_secret.clone())?;

    let verifier_raw = format!(
        "{}{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let code_verifier = &verifier_raw[..64];
    let mut hasher = Sha256::new();
    hasher.update(code_verifier.as_bytes());
    let challenge_bytes = hasher.finalize();
    let code_challenge = base64_url_encode(&challenge_bytes);

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let expected_state = uuid::Uuid::new_v4().simple().to_string();

    let mut auth_url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth")?;
    auth_url
        .query_pairs_mut()
        .append_pair("client_id", cid)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair(
            "scope",
            "https://www.googleapis.com/auth/drive https://www.googleapis.com/auth/drive.appdata https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/userinfo.profile",
        )
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent")
        .append_pair("state", &expected_state)
        .append_pair("code_challenge", &code_challenge)
        .append_pair("code_challenge_method", "S256");

    open_browser_url(auth_url.as_str())?;

    let code = tokio::time::timeout(std::time::Duration::from_secs(180), async {
        loop {
            let (mut socket, _) = listener.accept().await?;
            let mut buf = [0u8; 4096];
            let n = socket.read(&mut buf).await?;
            let req_str = String::from_utf8_lossy(&buf[..n]);
            let first_line = req_str.lines().next().unwrap_or("");
            let path = first_line.split_whitespace().nth(1).unwrap_or("/");
            if path.starts_with("/callback") {
                let parsed = Url::parse(&format!("http://127.0.0.1:{port}{path}"))?;
                let returned_state = parsed
                    .query_pairs()
                    .find(|(k, _)| k == "state")
                    .map(|(_, v)| v.into_owned())
                    .unwrap_or_default();
                let code_opt = parsed
                    .query_pairs()
                    .find(|(k, _)| k == "code")
                    .map(|(_, v)| v.into_owned());
                let err_opt = parsed
                    .query_pairs()
                    .find(|(k, _)| k == "error")
                    .map(|(_, v)| v.into_owned());

                let state_ok = returned_state == expected_state;
                let body = if state_ok && code_opt.is_some() {
                    "<html><meta charset='utf-8'><body style='font-family:sans-serif;text-align:center;padding:60px'><h2>✅ Google 帳號授權成功</h2><p>您可以關閉此分頁並返回 FluxGet 極流下載器。</p></body></html>"
                } else {
                    "<html><meta charset='utf-8'><body style='font-family:sans-serif;text-align:center;padding:60px'><h2>❌ 授權已取消或驗證失敗</h2><p>請返回 FluxGet 重試。</p></body></html>"
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;

                if !state_ok {
                    anyhow::bail!("Google OAuth 安全狀態碼 (state) 驗證失敗，已拒絕授權");
                }
                if let Some(c) = code_opt {
                    return Ok::<String, anyhow::Error>(c);
                }
                anyhow::bail!("Google OAuth 授權失敗: {}", err_opt.unwrap_or_default());
            } else {
                let _ = socket
                    .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
                let _ = socket.shutdown().await;
            }
        }
    })
    .await
    .context("等待 Google 登入授權逾時（180 秒）")??;

    let client = build_http_client()?;
    let mut form = vec![
        ("code", code),
        ("client_id", cid.to_string()),
        ("redirect_uri", redirect_uri),
        ("grant_type", "authorization_code".to_string()),
        ("code_verifier", code_verifier.to_string()),
    ];
    if let Some(secret) = client_secret.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        form.push(("client_secret", secret.to_string()));
    }

    let token_resp: TokenResponse = client
        .post("https://oauth2.googleapis.com/token")
        .form(&form)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let about: DriveAboutResponse = client
        .get("https://www.googleapis.com/drive/v3/about?fields=user,storageQuota")
        .bearer_auth(&token_resp.access_token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let expires_in_secs = token_resp.expires_in.unwrap_or(3600);
    let session = GdriveSession {
        access_token: token_resp.access_token,
        refresh_token: token_resp.refresh_token,
        expires_at_ms: now_ms() + expires_in_secs * 1000,
        email: about.user.as_ref().and_then(|u| u.email_address.clone()),
        display_name: about.user.as_ref().and_then(|u| u.display_name.clone()),
        storage_limit: about
            .storage_quota
            .as_ref()
            .and_then(|q| q.limit.as_deref())
            .and_then(|s| s.parse::<u64>().ok()),
        storage_usage: about
            .storage_quota
            .as_ref()
            .and_then(|q| q.usage.as_deref())
            .and_then(|s| s.parse::<u64>().ok()),
    };

    save_session_protected(data_dir, &session)?;
    if let Some(st) = storage {
        migrate_legacy_gdrive_if_needed(data_dir, st);
        let email_val = session.email.clone().unwrap_or_default();
        let existing_id = st
            .list_gdrive_accounts()
            .unwrap_or_default()
            .into_iter()
            .find(|a| {
                !email_val.is_empty()
                    && a.email.eq_ignore_ascii_case(&email_val)
                    && a.client_id == cid
            })
            .map(|a| a.id)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let now = now_ms();
        let rec = GdriveAccountRecord {
            id: existing_id,
            email: email_val,
            display_name: session.display_name.clone().unwrap_or_default(),
            client_id: cid.to_string(),
            client_secret: client_secret.clone().filter(|s| !s.trim().is_empty()),
            access_token: session.access_token.clone(),
            refresh_token: session.refresh_token.clone(),
            expires_at_ms: session.expires_at_ms,
            storage_limit: session.storage_limit,
            storage_usage: session.storage_usage,
            is_active: true,
            created_at_ms: now,
            updated_at_ms: now,
        };
        let saved = st.upsert_gdrive_account(rec)?;
        mirror_active_account_to_session(data_dir, Some(&saved));
        return Ok(get_status_with_storage(data_dir, st));
    }
    Ok(get_status(data_dir))
}

pub async fn ensure_fresh_access_token(
    data_dir: &Path,
    _system_proxy: Option<&str>,
) -> Result<String> {
    let (token, _) =
        ensure_fresh_access_token_for_account(data_dir, None, None, _system_proxy).await?;
    Ok(token)
}

pub async fn ensure_fresh_access_token_for_account(
    data_dir: &Path,
    storage: Option<&Storage>,
    account_id: Option<&str>,
    _system_proxy: Option<&str>,
) -> Result<(String, Option<String>)> {
    if let Some(st) = storage {
        migrate_legacy_gdrive_if_needed(data_dir, st);
        let target_acc = match account_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(aid) => st
                .get_gdrive_account(aid)?
                .with_context(|| format!("找不到指定的 Google Drive 帳號: {aid}"))?,
            None => match st.get_active_gdrive_account()? {
                Some(acc) => acc,
                None => return ensure_fresh_legacy_token(data_dir).await.map(|t| (t, None)),
            },
        };

        if now_ms() + 60_000 < target_acc.expires_at_ms {
            return Ok((target_acc.access_token, Some(target_acc.id)));
        }

        let refresh = target_acc
            .refresh_token
            .clone()
            .context("Google Refresh Token 已失效，請重新登入")?;
        let client_id = if target_acc.client_id.trim().is_empty() {
            load_config(data_dir)
                .map(|c| c.client_id)
                .context("找不到 Google OAuth 設定")?
        } else {
            target_acc.client_id.clone()
        };
        let client_secret = target_acc
            .client_secret
            .clone()
            .or_else(|| load_config(data_dir).and_then(|c| c.client_secret));

        let client = build_http_client()?;
        let mut form = vec![
            ("client_id", client_id),
            ("refresh_token", refresh),
            ("grant_type", "refresh_token".to_string()),
        ];
        if let Some(secret) = client_secret.filter(|s| !s.is_empty()) {
            form.push(("client_secret", secret));
        }

        let token_resp: TokenResponse = client
            .post("https://oauth2.googleapis.com/token")
            .form(&form)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        let new_expires = now_ms() + token_resp.expires_in.unwrap_or(3600) * 1000;
        st.update_gdrive_account_tokens(
            &target_acc.id,
            &token_resp.access_token,
            token_resp.refresh_token.as_deref(),
            new_expires,
        )?;
        if target_acc.is_active {
            if let Ok(Some(refreshed)) = st.get_gdrive_account(&target_acc.id) {
                mirror_active_account_to_session(data_dir, Some(&refreshed));
            }
        }
        return Ok((token_resp.access_token, Some(target_acc.id)));
    }

    ensure_fresh_legacy_token(data_dir).await.map(|t| (t, None))
}

async fn ensure_fresh_legacy_token(data_dir: &Path) -> Result<String> {
    let mut sess = load_session(data_dir).context("尚未登入 Google 帳號")?;
    if now_ms() + 60_000 < sess.expires_at_ms {
        return Ok(sess.access_token);
    }

    let refresh = sess
        .refresh_token
        .clone()
        .context("Google Refresh Token 已失效，請重新登入")?;
    let cfg = load_config(data_dir).context("找不到 Google OAuth 設定")?;
    let client = build_http_client()?;

    let mut form = vec![
        ("client_id", cfg.client_id),
        ("refresh_token", refresh),
        ("grant_type", "refresh_token".to_string()),
    ];
    if let Some(secret) = cfg.client_secret.filter(|s| !s.is_empty()) {
        form.push(("client_secret", secret));
    }

    let token_resp: TokenResponse = client
        .post("https://oauth2.googleapis.com/token")
        .form(&form)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    sess.access_token = token_resp.access_token.clone();
    sess.expires_at_ms = now_ms() + token_resp.expires_in.unwrap_or(3600) * 1000;
    save_session_protected(data_dir, &sess)?;
    Ok(sess.access_token)
}

#[derive(Deserialize)]
struct DriveRawFile {
    id: String,
    name: String,
    #[serde(rename = "mimeType")]
    mime_type: String,
    size: Option<String>,
    #[serde(rename = "md5Checksum")]
    md5_checksum: Option<String>,
    #[serde(rename = "sha256Checksum")]
    sha256_checksum: Option<String>,
    #[serde(rename = "modifiedTime")]
    modified_time: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    parents: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct DriveFileListResponse {
    #[serde(default)]
    files: Vec<DriveRawFile>,
    #[serde(rename = "nextPageToken", default)]
    next_page_token: Option<String>,
}

impl From<DriveRawFile> for GdriveFileItem {
    fn from(f: DriveRawFile) -> Self {
        let is_folder = f.mime_type == "application/vnd.google-apps.folder";
        Self {
            id: f.id,
            name: f.name,
            mime_type: f.mime_type,
            size: f.size.and_then(|s| s.parse::<u64>().ok()).unwrap_or(0),
            md5_checksum: f.md5_checksum,
            sha256_checksum: f.sha256_checksum,
            modified_time: f.modified_time,
            is_folder,
        }
    }
}

pub fn is_google_workspace_doc(mime_type: &str) -> bool {
    matches!(
        mime_type,
        "application/vnd.google-apps.document"
            | "application/vnd.google-apps.spreadsheet"
            | "application/vnd.google-apps.presentation"
            | "application/vnd.google-apps.drawing"
    )
}

pub fn gdrive_export_options(mime_type: &str) -> Vec<GoogleDocExportOption> {
    match mime_type {
        "application/vnd.google-apps.document" => vec![
            GoogleDocExportOption {
                format: "pdf".to_string(),
                mime_type: "application/pdf".to_string(),
                label: "PDF (.pdf)".to_string(),
            },
            GoogleDocExportOption {
                format: "docx".to_string(),
                mime_type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                    .to_string(),
                label: "Word (.docx)".to_string(),
            },
            GoogleDocExportOption {
                format: "txt".to_string(),
                mime_type: "text/plain".to_string(),
                label: "Plain Text (.txt)".to_string(),
            },
        ],
        "application/vnd.google-apps.spreadsheet" => vec![
            GoogleDocExportOption {
                format: "xlsx".to_string(),
                mime_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
                    .to_string(),
                label: "Excel (.xlsx)".to_string(),
            },
            GoogleDocExportOption {
                format: "pdf".to_string(),
                mime_type: "application/pdf".to_string(),
                label: "PDF (.pdf)".to_string(),
            },
            GoogleDocExportOption {
                format: "csv".to_string(),
                mime_type: "text/csv".to_string(),
                label: "CSV (.csv)".to_string(),
            },
        ],
        "application/vnd.google-apps.presentation" => vec![
            GoogleDocExportOption {
                format: "pptx".to_string(),
                mime_type:
                    "application/vnd.openxmlformats-officedocument.presentationml.presentation"
                        .to_string(),
                label: "PowerPoint (.pptx)".to_string(),
            },
            GoogleDocExportOption {
                format: "pdf".to_string(),
                mime_type: "application/pdf".to_string(),
                label: "PDF (.pdf)".to_string(),
            },
        ],
        "application/vnd.google-apps.drawing" => vec![
            GoogleDocExportOption {
                format: "png".to_string(),
                mime_type: "image/png".to_string(),
                label: "PNG (.png)".to_string(),
            },
            GoogleDocExportOption {
                format: "svg".to_string(),
                mime_type: "image/svg+xml".to_string(),
                label: "SVG (.svg)".to_string(),
            },
            GoogleDocExportOption {
                format: "pdf".to_string(),
                mime_type: "application/pdf".to_string(),
                label: "PDF (.pdf)".to_string(),
            },
        ],
        _ => Vec::new(),
    }
}

pub fn resolve_gdrive_export_target(
    mime_type: &str,
    requested_format: Option<&str>,
) -> Option<GoogleDocExportOption> {
    let options = gdrive_export_options(mime_type);
    if options.is_empty() {
        return None;
    }
    let fmt = requested_format
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("pdf")
        .to_ascii_lowercase();
    options
        .iter()
        .find(|o| o.format == fmt)
        .cloned()
        .or_else(|| options.iter().find(|o| o.format == "pdf").cloned())
        .or_else(|| options.into_iter().next())
}

pub fn gdrive_export_url(file_id: &str, export_mime: &str) -> String {
    let encoded = utf8_percent_encode(export_mime, NON_ALPHANUMERIC).to_string();
    format!("https://www.googleapis.com/drive/v3/files/{file_id}/export?mimeType={encoded}")
}

pub fn gdrive_order_by(sort_by: RemoteSortField, sort_dir: RemoteSortDir) -> &'static str {
    match (sort_by, sort_dir) {
        (RemoteSortField::Name, RemoteSortDir::Asc) => "folder,name",
        (RemoteSortField::Name, RemoteSortDir::Desc) => "folder,name desc",
        (RemoteSortField::ModifiedTime, RemoteSortDir::Asc) => "folder,modifiedTime",
        (RemoteSortField::ModifiedTime, RemoteSortDir::Desc) => "folder,modifiedTime desc",
        (RemoteSortField::Size, RemoteSortDir::Asc) => "folder,quotaBytesUsed",
        (RemoteSortField::Size, RemoteSortDir::Desc) => "folder,quotaBytesUsed desc",
        (RemoteSortField::Ext, _) => "folder,name",
    }
}

pub fn build_gdrive_list_query(
    folder_id: Option<&str>,
    search: Option<&str>,
    scope: RemoteSearchScope,
    match_mode: RemoteMatchMode,
) -> String {
    let parent = folder_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("root");
    let kw_opt = search.map(str::trim).filter(|s| !s.is_empty());

    let mut clauses = Vec::new();
    match scope {
        RemoteSearchScope::Global => {}
        RemoteSearchScope::CurrentDir | RemoteSearchScope::Recursive => {
            if parent == "sharedWithMe" {
                clauses.push("sharedWithMe = true".to_string());
            } else {
                let escaped_parent = parent.replace('\'', "\\'");
                clauses.push(format!("'{escaped_parent}' in parents"));
            }
        }
    }
    clauses.push("trashed = false".to_string());
    if let Some(kw) = kw_opt {
        if match_mode == RemoteMatchMode::Contains {
            let escaped = kw.replace('\\', "\\\\").replace('\'', "\\'");
            clauses.push(format!("name contains '{escaped}'"));
        }
    }
    clauses.join(" and ")
}

pub fn gdrive_item_to_remote_browse_item(
    item: GdriveFileItem,
    parent_path: &str,
) -> RemoteBrowseItem {
    let ext = extract_extension(&item.name, item.is_folder);
    let modified_epoch_ms = item
        .modified_time
        .as_deref()
        .and_then(parse_webdav_date_ms);
    let is_google_doc = is_google_workspace_doc(&item.mime_type);
    let export_formats = if is_google_doc {
        gdrive_export_options(&item.mime_type)
    } else {
        Vec::new()
    };
    let path = if parent_path.trim().is_empty() || parent_path == "root" {
        format!("/{}", item.name)
    } else {
        format!("{}/{}", parent_path.trim_end_matches('/'), item.name)
    };
    RemoteBrowseItem {
        id: item.id,
        name: item.name,
        path,
        ext,
        is_folder: item.is_folder,
        size: item.size,
        mime_type: Some(item.mime_type),
        modified_time: item.modified_time,
        modified_epoch_ms,
        md5_checksum: item.md5_checksum,
        sha256_checksum: item.sha256_checksum,
        is_google_doc,
        export_formats,
        full_url: None,
    }
}

pub async fn list_gdrive_files_paged(
    data_dir: &Path,
    folder_id: Option<&str>,
    search: Option<&str>,
    scope: RemoteSearchScope,
    match_mode: RemoteMatchMode,
    order_by: &str,
    page_token: Option<&str>,
    page_size: Option<u32>,
    _system_proxy: Option<&str>,
) -> Result<(Vec<GdriveFileItem>, Option<String>)> {
    list_gdrive_files_paged_for_account(
        data_dir,
        None,
        None,
        folder_id,
        search,
        scope,
        match_mode,
        order_by,
        page_token,
        page_size,
        _system_proxy,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn list_gdrive_files_paged_for_account(
    data_dir: &Path,
    storage: Option<&Storage>,
    account_id: Option<&str>,
    folder_id: Option<&str>,
    search: Option<&str>,
    scope: RemoteSearchScope,
    match_mode: RemoteMatchMode,
    order_by: &str,
    page_token: Option<&str>,
    page_size: Option<u32>,
    _system_proxy: Option<&str>,
) -> Result<(Vec<GdriveFileItem>, Option<String>)> {
    let (token, _) =
        ensure_fresh_access_token_for_account(data_dir, storage, account_id, _system_proxy)
            .await?;
    let client = build_http_client()?;

    let q = build_gdrive_list_query(folder_id, search, scope, match_mode);
    let size_str = page_size.unwrap_or(100).clamp(1, 1000).to_string();

    let mut url = Url::parse("https://www.googleapis.com/drive/v3/files")?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("q", &q)
            .append_pair("pageSize", &size_str)
            .append_pair("orderBy", order_by)
            .append_pair("supportsAllDrives", "true")
            .append_pair("includeItemsFromAllDrives", "true")
            .append_pair(
                "fields",
                "nextPageToken,files(id,name,mimeType,size,md5Checksum,sha256Checksum,modifiedTime,parents)",
            );
        if let Some(pt) = page_token.map(str::trim).filter(|s| !s.is_empty()) {
            qp.append_pair("pageToken", pt);
        }
    }

    let list_resp: DriveFileListResponse = client
        .get(url)
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    Ok((
        list_resp.files.into_iter().map(GdriveFileItem::from).collect(),
        list_resp.next_page_token,
    ))
}

/// Bounded concurrent BFS traversal under `folder_id` (depth <= 6, items <= 3000, Semaphore(4)).
pub async fn browse_gdrive_recursive(
    data_dir: &Path,
    folder_id: Option<&str>,
    order_by: &str,
    max_depth: usize,
    max_items: usize,
    _system_proxy: Option<&str>,
) -> Result<(Vec<(GdriveFileItem, String)>, bool)> {
    browse_gdrive_recursive_for_account(
        data_dir,
        None,
        None,
        folder_id,
        order_by,
        max_depth,
        max_items,
        _system_proxy,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn browse_gdrive_recursive_for_account(
    data_dir: &Path,
    storage: Option<&Storage>,
    account_id: Option<&str>,
    folder_id: Option<&str>,
    order_by: &str,
    max_depth: usize,
    max_items: usize,
    _system_proxy: Option<&str>,
) -> Result<(Vec<(GdriveFileItem, String)>, bool)> {
    let depth_cap = max_depth.clamp(1, 6);
    let item_cap = max_items.clamp(1, 3000);
    let (token, _) =
        ensure_fresh_access_token_for_account(data_dir, storage, account_id, _system_proxy)
            .await?;
    let client = build_http_client()?;
    let sem = Arc::new(Semaphore::new(4));

    let root_id = folder_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("root")
        .to_string();

    let mut all_items: Vec<(GdriveFileItem, String)> = Vec::new();
    let mut visited = HashSet::new();
    visited.insert(root_id.clone());
    let mut frontier = vec![(root_id, String::new())];
    let mut depth = 0usize;
    let mut truncated = false;

    while !frontier.is_empty() && depth <= depth_cap {
        let mut futs = Vec::with_capacity(frontier.len());
        for (cur_id, rel_prefix) in frontier.drain(..) {
            let sem_c = sem.clone();
            let cli = client.clone();
            let tok = token.clone();
            let ob = order_by.to_string();
            futs.push(async move {
                let _permit = sem_c
                    .acquire_owned()
                    .await
                    .map_err(|_| anyhow::anyhow!("Semaphore closed"))?;
                let q = build_gdrive_list_query(
                    Some(&cur_id),
                    None,
                    RemoteSearchScope::CurrentDir,
                    RemoteMatchMode::Contains,
                );
                let mut collected = Vec::new();
                let mut pt: Option<String> = None;
                for _page in 0..10 {
                    let mut url = Url::parse("https://www.googleapis.com/drive/v3/files")?;
                    {
                        let mut qp = url.query_pairs_mut();
                        qp.append_pair("q", &q)
                            .append_pair("pageSize", "200")
                            .append_pair("orderBy", &ob)
                            .append_pair("supportsAllDrives", "true")
                            .append_pair("includeItemsFromAllDrives", "true")
                            .append_pair(
                                "fields",
                                "nextPageToken,files(id,name,mimeType,size,md5Checksum,sha256Checksum,modifiedTime,parents)",
                            );
                        if let Some(ref p) = pt {
                            qp.append_pair("pageToken", p);
                        }
                    }
                    let resp: DriveFileListResponse = cli
                        .get(url)
                        .bearer_auth(&tok)
                        .send()
                        .await?
                        .error_for_status()?
                        .json()
                        .await?;
                    collected.extend(resp.files.into_iter().map(GdriveFileItem::from));
                    pt = resp.next_page_token;
                    if pt.is_none() {
                        break;
                    }
                }
                Ok::<_, anyhow::Error>((rel_prefix, collected))
            });
        }

        let results = futures_util::future::join_all(futs).await;
        let mut next_frontier = Vec::new();
        for res in results {
            let (rel_prefix, items) = match res {
                Ok(v) => v,
                Err(e) => {
                    if depth == 0 {
                        return Err(e);
                    }
                    continue;
                }
            };
            for item in items {
                if all_items.len() >= item_cap {
                    truncated = true;
                    break;
                }
                let item_path = if rel_prefix.is_empty() {
                    format!("/{}", item.name)
                } else {
                    format!("{rel_prefix}/{}", item.name)
                };
                if item.is_folder && depth < depth_cap && visited.insert(item.id.clone()) {
                    next_frontier.push((item.id.clone(), item_path.clone()));
                }
                all_items.push((item, rel_prefix.clone()));
            }
            if truncated {
                break;
            }
        }
        if truncated {
            break;
        }
        frontier = next_frontier;
        depth += 1;
    }

    Ok((all_items, truncated))
}

pub async fn list_gdrive_files(
    data_dir: &Path,
    folder_id: Option<&str>,
    search: Option<&str>,
    _system_proxy: Option<&str>,
) -> Result<Vec<GdriveFileItem>> {
    let scope = if search.map(str::trim).is_some_and(|s| !s.is_empty()) {
        RemoteSearchScope::Global
    } else {
        RemoteSearchScope::CurrentDir
    };
    let (items, _) = list_gdrive_files_paged(
        data_dir,
        folder_id,
        search,
        scope,
        RemoteMatchMode::Contains,
        "folder,name",
        None,
        Some(100),
        _system_proxy,
    )
    .await?;
    Ok(items)
}

pub async fn get_gdrive_file_meta(
    data_dir: &Path,
    file_id: &str,
    _system_proxy: Option<&str>,
) -> Result<GdriveFileItem> {
    get_gdrive_file_meta_for_account(data_dir, None, None, file_id, _system_proxy).await
}

pub async fn get_gdrive_file_meta_for_account(
    data_dir: &Path,
    storage: Option<&Storage>,
    account_id: Option<&str>,
    file_id: &str,
    _system_proxy: Option<&str>,
) -> Result<GdriveFileItem> {
    let (token, _) =
        ensure_fresh_access_token_for_account(data_dir, storage, account_id, _system_proxy)
            .await?;
    let client = build_http_client()?;
    let url = format!(
        "https://www.googleapis.com/drive/v3/files/{file_id}?supportsAllDrives=true&fields=id,name,mimeType,size,md5Checksum,sha256Checksum,modifiedTime"
    );
    let raw: DriveRawFile = client
        .get(&url)
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(raw.into())
}

pub async fn upload_file_to_gdrive(
    data_dir: &Path,
    local_path: &Path,
    filename: &str,
    folder_id: Option<&str>,
    _system_proxy: Option<&str>,
) -> Result<GdriveFileItem> {
    upload_file_to_gdrive_for_account(
        data_dir,
        None,
        None,
        local_path,
        filename,
        folder_id,
        _system_proxy,
    )
    .await
}

pub async fn upload_file_to_gdrive_for_account(
    data_dir: &Path,
    storage: Option<&Storage>,
    account_id: Option<&str>,
    local_path: &Path,
    filename: &str,
    folder_id: Option<&str>,
    _system_proxy: Option<&str>,
) -> Result<GdriveFileItem> {
    if !local_path.exists() {
        anyhow::bail!("找不到本機檔案：{}", local_path.display());
    }
    let (token, _) =
        ensure_fresh_access_token_for_account(data_dir, storage, account_id, _system_proxy)
            .await?;
    let client = build_http_client()?;

    let mut meta = serde_json::json!({ "name": filename });
    if let Some(pid) = folder_id.map(str::trim).filter(|s| !s.is_empty() && *s != "root") {
        meta["parents"] = serde_json::json!([pid]);
    }

    let init_resp = client
        .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=resumable&supportsAllDrives=true&fields=id,name,mimeType,size,md5Checksum,sha256Checksum,modifiedTime")
        .bearer_auth(&token)
        .header("Content-Type", "application/json; charset=UTF-8")
        .json(&meta)
        .send()
        .await?
        .error_for_status()?;

    let upload_url = init_resp
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .context("Google Drive 未回傳 Resumable Upload URI")?
        .to_string();

    let file = tokio::fs::File::open(local_path).await?;
    let file_len = file.metadata().await?.len();
    let stream = tokio_util::io::ReaderStream::with_capacity(file, 4 * 1024 * 1024);
    let body = reqwest::Body::wrap_stream(stream);

    let uploaded: DriveRawFile = client
        .put(&upload_url)
        .header("Content-Length", file_len.to_string())
        .body(body)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    Ok(uploaded.into())
}

#[derive(Deserialize)]
struct DriveSearchList {
    files: Vec<DriveRawFile>,
}

async fn find_or_create_gdrive_folder(
    client: &reqwest::Client,
    token: &str,
    parent_id: &str,
    name: &str,
    cache: &AsyncMutex<HashMap<(String, String), String>>,
) -> Result<String> {
    let key = (parent_id.to_string(), name.to_string());
    {
        if let Some(id) = cache.lock().await.get(&key) {
            return Ok(id.clone());
        }
    }

    let mut guard = cache.lock().await;
    if let Some(id) = guard.get(&key) {
        return Ok(id.clone());
    }

    let escaped_name = name.replace('\\', "\\\\").replace('\'', "\\'");
    let q = format!(
        "mimeType = 'application/vnd.google-apps.folder' and name = '{escaped_name}' and '{parent_id}' in parents and trashed = false"
    );
    let list_res: DriveSearchList = client
        .get("https://www.googleapis.com/drive/v3/files")
        .bearer_auth(token)
        .query(&[
            ("q", q.as_str()),
            ("supportsAllDrives", "true"),
            ("includeItemsFromAllDrives", "true"),
            ("fields", "files(id,name)"),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    if let Some(existing) = list_res.files.into_iter().next() {
        guard.insert(key, existing.id.clone());
        return Ok(existing.id);
    }

    let meta = serde_json::json!({
        "name": name,
        "mimeType": "application/vnd.google-apps.folder",
        "parents": [parent_id]
    });
    let created: DriveRawFile = client
        .post("https://www.googleapis.com/drive/v3/files?supportsAllDrives=true&fields=id,name")
        .bearer_auth(token)
        .header("Content-Type", "application/json; charset=UTF-8")
        .json(&meta)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    guard.insert(key, created.id.clone());
    Ok(created.id)
}

/// Resolves a Google Drive folder specification into an existing/created folder ID.
/// Accepts `""`/`"root"`, an existing folder ID, `"parentId|sub/path"`, or `"/sub/path"`.
pub async fn resolve_gdrive_folder_spec(
    data_dir: &Path,
    spec: Option<&str>,
    _system_proxy: Option<&str>,
) -> Result<Option<String>> {
    resolve_gdrive_folder_spec_for_account(data_dir, None, None, spec, _system_proxy).await
}

pub async fn resolve_gdrive_folder_spec_for_account(
    data_dir: &Path,
    storage: Option<&Storage>,
    account_id: Option<&str>,
    spec: Option<&str>,
    _system_proxy: Option<&str>,
) -> Result<Option<String>> {
    let raw = spec.map(str::trim).unwrap_or("");
    if raw.is_empty() || raw == "root" {
        return Ok(None);
    }

    let (base_parent, subpath) = if let Some((left, right)) = raw.split_once('|') {
        let b = left.trim();
        let base = if b.is_empty() || b == "root" { "root" } else { b };
        (base.to_string(), right.trim().to_string())
    } else if raw.starts_with('/') {
        ("root".to_string(), raw.trim_start_matches('/').to_string())
    } else {
        return Ok(Some(raw.to_string()));
    };

    let segs: Vec<&str> = subpath
        .split(['/', '\\'])
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "." && *s != "..")
        .collect();
    if segs.is_empty() {
        return Ok(if base_parent == "root" {
            None
        } else {
            Some(base_parent)
        });
    }

    let (token, _) =
        ensure_fresh_access_token_for_account(data_dir, storage, account_id, _system_proxy)
            .await?;
    let client = build_http_client()?;
    let cache = AsyncMutex::new(HashMap::new());
    let mut cur = base_parent;
    for seg in segs {
        cur = find_or_create_gdrive_folder(&client, &token, &cur, seg, &cache).await?;
    }
    Ok(if cur == "root" { None } else { Some(cur) })
}

async fn find_existing_gdrive_file(
    client: &reqwest::Client,
    token: &str,
    parent_id: &str,
    name: &str,
) -> Option<String> {
    let escaped_name = name.replace('\\', "\\\\").replace('\'', "\\'");
    let q = format!(
        "mimeType != 'application/vnd.google-apps.folder' and name = '{escaped_name}' and '{parent_id}' in parents and trashed = false"
    );
    let resp = client
        .get("https://www.googleapis.com/drive/v3/files")
        .bearer_auth(token)
        .query(&[
            ("q", q.as_str()),
            ("supportsAllDrives", "true"),
            ("includeItemsFromAllDrives", "true"),
            ("fields", "files(id,name)"),
        ])
        .send()
        .await
        .ok()?;
    let list: DriveSearchList = resp.json().await.ok()?;
    list.files.into_iter().next().map(|f| f.id)
}

/// Uploads multiple local files and/or folders concurrently to Google Drive, preserving folder structure.
pub async fn upload_paths_to_gdrive(
    data_dir: &Path,
    local_paths: &[String],
    root_folder_id: Option<&str>,
    concurrency: usize,
    overwrite: bool,
    progress: Option<Arc<RwLock<WebDavUploadProgress>>>,
    system_proxy: Option<&str>,
) -> Result<BatchUploadResult> {
    upload_paths_to_gdrive_for_account(
        data_dir,
        None,
        None,
        local_paths,
        root_folder_id,
        concurrency,
        overwrite,
        progress,
        system_proxy,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn upload_paths_to_gdrive_for_account(
    data_dir: &Path,
    storage: Option<&Storage>,
    account_id: Option<&str>,
    local_paths: &[String],
    root_folder_id: Option<&str>,
    concurrency: usize,
    overwrite: bool,
    progress: Option<Arc<RwLock<WebDavUploadProgress>>>,
    system_proxy: Option<&str>,
) -> Result<BatchUploadResult> {
    let items = crate::platform::collect_local_upload_items(local_paths)?;
    if items.is_empty() {
        anyhow::bail!("所選路徑中沒有可上傳的檔案");
    }
    let (token, _) =
        ensure_fresh_access_token_for_account(data_dir, storage, account_id, system_proxy)
            .await?;
    let client = build_http_client()?;
    let threads = concurrency.clamp(1, 16);
    let total_files = items.len();
    let total_bytes: u64 = items.iter().map(|(_, _, s)| *s).sum();
    let root_id = root_folder_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("root")
        .to_string();

    if let Some(p) = &progress {
        let mut g = p.write();
        *g = WebDavUploadProgress {
            uploading: true,
            filename: format!("準備並發上傳 {total_files} 個檔案至 Google Drive ({threads} 線程)..."),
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

    let started = Instant::now();
    let agg_uploaded = Arc::new(AtomicU64::new(0));
    let ok_count = Arc::new(AtomicUsize::new(0));
    let skip_count = Arc::new(AtomicUsize::new(0));
    let fail_count = Arc::new(AtomicUsize::new(0));
    let folder_cache = Arc::new(AsyncMutex::new(HashMap::<(String, String), String>::new()));
    let errors = Arc::new(AsyncMutex::new(Vec::<String>::new()));

    futures_util::stream::iter(items.into_iter().map(Ok::<_, anyhow::Error>))
        .for_each_concurrent(threads, |res| {
            let client = client.clone();
            let token = token.clone();
            let root_id = root_id.clone();
            let folder_cache = folder_cache.clone();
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
                let parts: Vec<&str> = rel_subpath.split('/').filter(|s| !s.is_empty()).collect();
                let Some((&fname, dirs)) = parts.split_last() else {
                    return;
                };

                let mut parent_id = root_id;
                for dir_name in dirs {
                    match find_or_create_gdrive_folder(
                        &client,
                        &token,
                        &parent_id,
                        dir_name,
                        &folder_cache,
                    )
                    .await
                    {
                        Ok(next_id) => parent_id = next_id,
                        Err(e) => {
                            fail_count.fetch_add(1, Ordering::Relaxed);
                            errors.lock().await.push(format!("{rel_subpath}: {e}"));
                            return;
                        }
                    }
                }

                let existing_id =
                    find_existing_gdrive_file(&client, &token, &parent_id, fname).await;
                if existing_id.is_some() && !overwrite {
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

                let init_res = if let Some(fid) = existing_id {
                    client
                        .patch(format!(
                            "https://www.googleapis.com/upload/drive/v3/files/{fid}?uploadType=resumable&supportsAllDrives=true&fields=id,name"
                        ))
                        .bearer_auth(&token)
                        .header("Content-Type", "application/json; charset=UTF-8")
                        .json(&serde_json::json!({ "name": fname }))
                        .send()
                        .await
                } else {
                    client
                        .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=resumable&supportsAllDrives=true&fields=id,name")
                        .bearer_auth(&token)
                        .header("Content-Type", "application/json; charset=UTF-8")
                        .json(&serde_json::json!({ "name": fname, "parents": [parent_id] }))
                        .send()
                        .await
                };

                let upload_url = match init_res.and_then(|r| r.error_for_status()) {
                    Ok(resp) => match resp.headers().get("location").and_then(|v| v.to_str().ok()) {
                        Some(u) => u.to_string(),
                        None => {
                            fail_count.fetch_add(1, Ordering::Relaxed);
                            errors
                                .lock()
                                .await
                                .push(format!("{rel_subpath}: 未取得上傳 URI"));
                            return;
                        }
                    },
                    Err(e) => {
                        fail_count.fetch_add(1, Ordering::Relaxed);
                        errors.lock().await.push(format!("{rel_subpath}: {e}"));
                        return;
                    }
                };

                match tokio::fs::File::open(&local_file).await {
                    Ok(f) => {
                        let agg_c = agg_uploaded.clone();
                        let prog_c = progress.clone();
                        let stream =
                            tokio_util::io::ReaderStream::with_capacity(f, 4 * 1024 * 1024).map(
                                move |chunk| {
                                    if let Ok(ref bytes) = chunk {
                                        let now_total = agg_c
                                            .fetch_add(bytes.len() as u64, Ordering::Relaxed)
                                            .saturating_add(bytes.len() as u64);
                                        if let Some(p) = &prog_c {
                                            let elapsed = started.elapsed().as_secs_f64().max(0.05);
                                            let mut g = p.write();
                                            g.uploaded_bytes = now_total;
                                            g.total_bytes = total_bytes;
                                            g.percent = if total_bytes > 0 {
                                                ((now_total as f64 / total_bytes as f64) * 100.0)
                                                    .min(100.0)
                                            } else {
                                                100.0
                                            };
                                            g.speed_bps = (now_total as f64 / elapsed) as u64;
                                        }
                                    }
                                    chunk
                                },
                            );
                        let body = reqwest::Body::wrap_stream(stream);
                        match client
                            .put(&upload_url)
                            .header("Content-Length", size.to_string())
                            .body(body)
                            .send()
                            .await
                            .and_then(|r| r.error_for_status())
                        {
                            Ok(_) => {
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

    if let Some(p) = &progress {
        let mut g = p.write();
        g.uploading = false;
        g.speed_bps = 0;
        g.active_threads = 0;
    }

    let errs = errors.lock().await.clone();
    Ok(BatchUploadResult {
        uploaded: ok_count.load(Ordering::Relaxed),
        skipped: skip_count.load(Ordering::Relaxed),
        failed: fail_count.load(Ordering::Relaxed),
        total_bytes,
        errors: errs,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GdriveExpandedFile {
    pub id: String,
    pub name: String,
    pub subpath: String,
    pub size: u64,
    pub mime_type: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GdriveFolderExpandResult {
    pub folder_id: String,
    pub folder_name: String,
    pub files: Vec<GdriveExpandedFile>,
    pub used_api: bool,
}

/// Extracts Google Drive folder ID from `/drive/folders/<ID>` or `/drive/u/0/folders/<ID>`.
pub fn extract_gdrive_folder_id(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host != "drive.google.com" && !host.ends_with(".drive.google.com") {
        return None;
    }
    let segs: Vec<&str> = parsed.path_segments()?.collect();
    for i in 0..segs.len() {
        if segs[i].eq_ignore_ascii_case("folders") {
            if let Some(id) = segs.get(i + 1) {
                let clean = id.trim();
                if !clean.is_empty() && clean.len() >= 10 {
                    return Some(clean.to_string());
                }
            }
        }
    }
    None
}

/// Extracts Google Drive file ID from `/file/d/<ID>`, `/open?id=<ID>`, or `/uc?id=<ID>`.
pub fn extract_gdrive_file_id_from_url(raw_url: &str) -> Option<String> {
    if extract_gdrive_folder_id(raw_url).is_some() {
        return None;
    }
    let parsed = Url::parse(raw_url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host != "drive.google.com" && host != "docs.google.com" {
        return None;
    }
    let segs: Vec<&str> = parsed.path_segments()?.collect();
    if let Some(pos) = segs.iter().position(|s| *s == "d") {
        if let Some(id) = segs.get(pos + 1) {
            if !id.trim().is_empty() {
                return Some(id.trim().to_string());
            }
        }
    }
    for (k, v) in parsed.query_pairs() {
        if k == "id" && !v.trim().is_empty() {
            return Some(v.trim().to_string());
        }
    }
    None
}

/// Expands a Google Drive folder link into downloadable files (recursively up to 6 levels / 500 files).
/// Uses authenticated Drive API when signed in; falls back to `embeddedfolderview` HTML for public links.
pub async fn expand_gdrive_folder(
    data_dir: &Path,
    folder_url_or_id: &str,
    system_proxy: Option<&str>,
) -> Result<GdriveFolderExpandResult> {
    let folder_id = extract_gdrive_folder_id(folder_url_or_id)
        .unwrap_or_else(|| folder_url_or_id.trim().to_string());
    if folder_id.is_empty() {
        anyhow::bail!("無效的 Google Drive 資料夾連結或 ID");
    }

    if load_session(data_dir).is_some() {
        let folder_name = match get_gdrive_file_meta(data_dir, &folder_id, system_proxy).await {
            Ok(meta) if !meta.name.trim().is_empty() => meta.name,
            _ => format!("GoogleDrive_{}", &folder_id[..8.min(folder_id.len())]),
        };

        let mut files = Vec::new();
        let mut visited = std::collections::HashSet::new();
        let mut queue: std::collections::VecDeque<(String, String, usize)> =
            std::collections::VecDeque::new();
        queue.push_back((folder_id.clone(), String::new(), 0));

        while let Some((cur_id, rel_prefix, depth)) = queue.pop_front() {
            if !visited.insert(cur_id.clone()) || depth > 6 || files.len() >= 500 {
                continue;
            }
            let items = list_gdrive_files(data_dir, Some(&cur_id), None, system_proxy).await?;
            for item in items {
                if item.is_folder {
                    let next_prefix = if rel_prefix.is_empty() {
                        crate::platform::sanitize_windows_filename(&item.name)
                    } else {
                        format!(
                            "{}/{}",
                            rel_prefix,
                            crate::platform::sanitize_windows_filename(&item.name)
                        )
                    };
                    queue.push_back((item.id, next_prefix, depth + 1));
                } else {
                    if item.mime_type.starts_with("application/vnd.google-apps.") {
                        continue;
                    }
                    let url = format!("https://drive.google.com/file/d/{}/view", item.id);
                    files.push(GdriveExpandedFile {
                        id: item.id,
                        name: item.name,
                        subpath: rel_prefix.clone(),
                        size: item.size,
                        mime_type: item.mime_type,
                        url,
                    });
                    if files.len() >= 500 {
                        break;
                    }
                }
            }
        }

        return Ok(GdriveFolderExpandResult {
            folder_id,
            folder_name,
            files,
            used_api: true,
        });
    }

    // Public link fallback via Google Drive's embeddedfolderview
    let client = build_http_client()?;
    let embed_url = format!("https://drive.google.com/embeddedfolderview?id={folder_id}#list");
    let html = client
        .get(&embed_url)
        .header("User-Agent", crate::probe::DEFAULT_BROWSER_UA)
        .send()
        .await
        .context("無法連線至 Google Drive 公開資料夾頁面")?
        .error_for_status()?
        .text()
        .await?;

    let title_re = regex::Regex::new(r#"(?is)<title>(.*?)</title>"#).unwrap();
    let folder_name = title_re
        .captures(&html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().replace(" - Google Drive", ""))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("GoogleDrive_{}", &folder_id[..8.min(folder_id.len())]));

    let entry_re = regex::Regex::new(
        r#"(?is)id="entry-([A-Za-z0-9_-]{10,})".*?<div class="flip-entry-title">(.*?)</div>"#,
    )
    .unwrap();
    let mut files = Vec::new();
    for cap in entry_re.captures_iter(&html) {
        let id = cap[1].trim().to_string();
        let name = cap[2].trim().to_string();
        if id.is_empty() || name.is_empty() {
            continue;
        }
        let url = format!("https://drive.google.com/uc?export=download&id={id}");
        files.push(GdriveExpandedFile {
            id,
            name,
            subpath: String::new(),
            size: 0,
            mime_type: "application/octet-stream".to_string(),
            url,
        });
    }

    if files.is_empty() {
        anyhow::bail!(
            "無法讀取此 Google Drive 資料夾內容：若為私人或需登入權限的資料夾，請先至「Google Drive 雲端」面板登入帳號後再展開。"
        );
    }

    Ok(GdriveFolderExpandResult {
        folder_id,
        folder_name,
        files,
        used_api: false,
    })
}

/// Initiates a Google Drive Resumable Upload session URI for zero-disk cloud-to-cloud streaming (#03).
pub async fn init_gdrive_resumable_upload_session(
    data_dir: &Path,
    storage: Option<&Storage>,
    account_id: Option<&str>,
    filename: &str,
    folder_id_or_spec: Option<&str>,
    overwrite: bool,
    system_proxy: Option<&str>,
) -> Result<String> {
    let (token, _) =
        ensure_fresh_access_token_for_account(data_dir, storage, account_id, system_proxy)
            .await?;
    let resolved_folder = resolve_gdrive_folder_spec_for_account(
        data_dir,
        storage,
        account_id,
        folder_id_or_spec,
        system_proxy,
    )
    .await?;
    let parent_id = resolved_folder.as_deref().unwrap_or("root");
    let client = build_http_client()?;

    let existing_id = find_existing_gdrive_file(&client, &token, parent_id, filename).await;
    if existing_id.is_some() && !overwrite {
        anyhow::bail!("Google Drive 目標資料夾已存在同名檔案（未啟用覆蓋）：{filename}");
    }

    let init_resp = if let Some(fid) = existing_id {
        client
            .patch(format!(
                "https://www.googleapis.com/upload/drive/v3/files/{fid}?uploadType=resumable&supportsAllDrives=true&fields=id,name,size"
            ))
            .bearer_auth(&token)
            .header("Content-Type", "application/json; charset=UTF-8")
            .json(&serde_json::json!({ "name": filename }))
            .send()
            .await?
    } else {
        let mut meta = serde_json::json!({ "name": filename });
        if parent_id != "root" {
            meta["parents"] = serde_json::json!([parent_id]);
        }
        client
            .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=resumable&supportsAllDrives=true&fields=id,name,size")
            .bearer_auth(&token)
            .header("Content-Type", "application/json; charset=UTF-8")
            .json(&meta)
            .send()
            .await?
    }
    .error_for_status()?;

    init_resp
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .context("Google Drive 未回傳 Resumable Upload URI")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_gdrive_folder_and_file_ids() {
        assert_eq!(
            extract_gdrive_folder_id("https://drive.google.com/drive/folders/1hOq2OxYK8CDXZjdDAlgqYZX--er_7hNS?usp=drive_link"),
            Some("1hOq2OxYK8CDXZjdDAlgqYZX--er_7hNS".to_string())
        );
        assert_eq!(
            extract_gdrive_folder_id("https://drive.google.com/drive/u/0/folders/1hOq2OxYK8CDXZjdDAlgqYZX--er_7hNS"),
            Some("1hOq2OxYK8CDXZjdDAlgqYZX--er_7hNS".to_string())
        );
        assert_eq!(
            extract_gdrive_file_id_from_url("https://drive.google.com/drive/folders/1hOq2OxYK8CDXZjdDAlgqYZX--er_7hNS"),
            None
        );
        assert_eq!(
            extract_gdrive_file_id_from_url("https://drive.google.com/file/d/1AbCdEfGhIjKlMnOpQrStUvWxYz/view"),
            Some("1AbCdEfGhIjKlMnOpQrStUvWxYz".to_string())
        );
    }

    #[test]
    fn test_gdrive_query_orderby_pagination_and_export() {
        assert_eq!(
            gdrive_order_by(RemoteSortField::ModifiedTime, RemoteSortDir::Desc),
            "folder,modifiedTime desc"
        );
        assert_eq!(
            gdrive_order_by(RemoteSortField::Size, RemoteSortDir::Asc),
            "folder,quotaBytesUsed"
        );

        let q1 = build_gdrive_list_query(
            Some("folder123"),
            Some("it's test"),
            RemoteSearchScope::CurrentDir,
            RemoteMatchMode::Contains,
        );
        assert_eq!(
            q1,
            "'folder123' in parents and trashed = false and name contains 'it\\'s test'"
        );

        let q2 = build_gdrive_list_query(
            Some("folder123"),
            Some("^foo.*$"),
            RemoteSearchScope::Global,
            RemoteMatchMode::Regex,
        );
        assert_eq!(q2, "trashed = false");

        let raw_json = r#"{
            "nextPageToken": "tok_page_2",
            "files": [
                {
                    "id": "doc1",
                    "name": "Spec",
                    "mimeType": "application/vnd.google-apps.document",
                    "modifiedTime": "2026-11-30T09:00:00Z"
                }
            ]
        }"#;
        let parsed: DriveFileListResponse = serde_json::from_str(raw_json).unwrap();
        assert_eq!(parsed.next_page_token.as_deref(), Some("tok_page_2"));
        assert_eq!(parsed.files.len(), 1);

        let opt = resolve_gdrive_export_target("application/vnd.google-apps.document", Some("docx")).unwrap();
        assert_eq!(opt.format, "docx");
        assert!(gdrive_export_url("doc1", &opt.mime_type).contains("/files/doc1/export?mimeType="));
    }

    #[test]
    fn test_migrate_legacy_gdrive_session_to_storage() {
        let tmp = std::env::temp_dir().join(format!("fluxget_gdmig_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let st = Storage::open(&tmp.join("fluxget.sqlite3")).unwrap();

        save_config(&tmp, "legacy_client", Some("legacy_secret".to_string())).unwrap();
        save_session_protected(
            &tmp,
            &GdriveSession {
                access_token: "legacy_at".to_string(),
                refresh_token: Some("legacy_rt".to_string()),
                expires_at_ms: 123_456_789,
                email: Some("legacy@example.com".to_string()),
                display_name: Some("Legacy User".to_string()),
                storage_limit: Some(5000),
                storage_usage: Some(1234),
            },
        )
        .unwrap();

        migrate_legacy_gdrive_if_needed(&tmp, &st);
        let status = get_status_with_storage(&tmp, &st);
        assert!(status.signed_in);
        assert_eq!(status.email.as_deref(), Some("legacy@example.com"));
        assert_eq!(status.accounts.len(), 1);
        assert_eq!(status.active_account_id.as_deref(), Some(status.accounts[0].id.as_str()));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
