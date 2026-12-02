use crate::cloud_watch::CloudWatchRule;
use crate::coordinator::now_ms;
use crate::gdrive::ensure_fresh_access_token_for_account;
use crate::models::{AutoRouteRule, Category, DownloadTask, EngineSettings, SiteProfile, TaskStatus};
use crate::network_routing::{DohProvider, ProxyRule};
use crate::probe::build_http_client;
use crate::storage::Storage;
use crate::webdav::{
    basic_auth_header, build_client as build_webdav_client, ensure_remote_dir_chain, find_profile,
    join_webdav_url, map_webdav_status_error, normalize_rel_path,
};
use anyhow::{Context, Result};
use base64::engine::general_purpose::STANDARD as B64_STD;
use base64::Engine as _;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::pbkdf2::{self, PBKDF2_HMAC_SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use tokio::sync::Mutex as AsyncMutex;

pub const DEFAULT_WEBDAV_SYNC_PATH: &str = "/.fluxget-sync/fluxget-sync-v1.enc.json";
pub const GDRIVE_APPDATA_FILENAME: &str = "fluxget-sync-v1.enc.json";
const SYNC_FORMAT: &str = "fluxget-sync-v1";
const SYNC_AAD: &[u8] = b"fluxget-sync-v1";
const PBKDF2_ITERATIONS: u32 = 100_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSyncTargetConfig {
    #[serde(default)]
    pub enabled: bool,
    pub target_kind: String, // "gdrive_appdata" | "webdav"
    #[serde(default)]
    pub profile_id: String,
    #[serde(default)]
    pub remote_path: String,
    #[serde(default)]
    pub auto_sync: bool,
    #[serde(default)]
    pub last_sync_ms: Option<u64>,
    #[serde(default)]
    pub last_revision: u64,
    #[serde(default)]
    pub last_direction: String,
    #[serde(default)]
    pub last_error: Option<String>,
}

impl Default for CloudSyncTargetConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            target_kind: "gdrive_appdata".to_string(),
            profile_id: String::new(),
            remote_path: DEFAULT_WEBDAV_SYNC_PATH.to_string(),
            auto_sync: false,
            last_sync_ms: None,
            last_revision: 0,
            last_direction: String::new(),
            last_error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSyncResult {
    pub direction: String,
    pub target_kind: String,
    pub revision: u64,
    pub synced_at_ms: u64,
    pub imported_route_rules: usize,
    pub imported_proxy_rules: usize,
    pub imported_watch_rules: usize,
    pub imported_queued_tasks: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableSiteProfile {
    pub id: String,
    pub name: String,
    pub domain_pattern: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub user_agent: String,
    #[serde(default)]
    pub referer: String,
    #[serde(default)]
    pub max_connections: Option<u8>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableQueuedTask {
    pub url: String,
    pub filename: String,
    pub category: Category,
    #[serde(default)]
    pub relative_subdir: String,
    pub configured_max_connections: u8,
    #[serde(default)]
    pub expected_hash: Option<String>,
    #[serde(default)]
    pub proxy_override: Option<String>,
    #[serde(default)]
    pub mirror_urls: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableSyncSnapshot {
    pub schema_version: u32,
    pub revision: u64,
    pub created_at_ms: u64,
    pub device_label: String,
    #[serde(default)]
    pub route_rules: Vec<AutoRouteRule>,
    #[serde(default)]
    pub proxy_rules: Vec<ProxyRule>,
    #[serde(default)]
    pub default_proxy: String,
    #[serde(default)]
    pub doh_enabled: bool,
    #[serde(default)]
    pub doh_provider: DohProvider,
    #[serde(default)]
    pub doh_custom_url: String,
    #[serde(default)]
    pub site_profiles: Vec<PortableSiteProfile>,
    #[serde(default)]
    pub watch_rules: Vec<CloudWatchRule>,
    #[serde(default)]
    pub queued_tasks: Vec<PortableQueuedTask>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FluxGetEncryptedSnapshotV1 {
    pub format: String,
    pub kdf: String,
    pub iterations: u32,
    pub salt_b64: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
    pub revision: u64,
    pub created_at_ms: u64,
    pub device_label: String,
}

fn is_secret_header_name(k: &str) -> bool {
    let lower = k.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "cookie" | "set-cookie" | "authorization" | "proxy-authorization" | "x-api-key" | "x-auth-token"
    )
}

/// Converts a machine-local directory path into a portable relative subfolder name (never leaking C:\Users\... or /home/...).
pub fn make_portable_subdir(abs_or_rel: &str, local_default_save_dir: &str) -> String {
    let raw = abs_or_rel.trim();
    if raw.is_empty() {
        return String::new();
    }
    let norm_raw = raw.replace('\\', "/");
    let norm_def = local_default_save_dir.trim().replace('\\', "/");
    let def_trimmed = norm_def.trim_end_matches('/');

    if !def_trimmed.is_empty() {
        let raw_lower = norm_raw.to_ascii_lowercase();
        let def_lower = def_trimmed.to_ascii_lowercase();
        if raw_lower == def_lower {
            return String::new();
        }
        if let Some(rest) = raw_lower.strip_prefix(&format!("{def_lower}/")) {
            let start = norm_raw.len() - rest.len();
            return norm_raw[start..].trim_matches('/').to_string();
        }
    }

    // Fallback: strip drive letters / leading slashes and preserve only final folder name safely
    let last_seg = norm_raw
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim();
    if last_seg.is_empty() || last_seg == "." || last_seg == ".." || last_seg.contains(':') {
        String::new()
    } else {
        last_seg.to_string()
    }
}

pub fn resolve_portable_subdir(portable_subdir: &str, local_default_save_dir: &str) -> String {
    let base = PathBuf::from(local_default_save_dir);
    let mut out = base;
    for seg in portable_subdir.replace('\\', "/").split('/') {
        let s = seg.trim();
        if s.is_empty() || s == "." || s == ".." || s.contains(':') {
            continue;
        }
        out.push(s);
    }
    out.to_string_lossy().to_string()
}

pub fn build_portable_snapshot(
    revision: u64,
    settings: &EngineSettings,
    site_profiles: &[SiteProfile],
    watch_rules: &[CloudWatchRule],
    tasks: &[DownloadTask],
) -> PortableSyncSnapshot {
    let device_label = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| std::env::consts::OS.to_string());

    let route_rules: Vec<AutoRouteRule> = settings
        .route_rules
        .iter()
        .cloned()
        .map(|mut r| {
            r.target_dir = make_portable_subdir(&r.target_dir, &settings.default_save_dir);
            if let Some(ref mut au) = r.auto_upload {
                au.smb_password.clear();
            }
            r
        })
        .collect();

    let portable_profiles: Vec<PortableSiteProfile> = site_profiles
        .iter()
        .map(|sp| PortableSiteProfile {
            id: sp.id.clone(),
            name: sp.name.clone(),
            domain_pattern: sp.domain_pattern.clone(),
            headers: sp
                .headers
                .iter()
                .filter(|(k, _)| !is_secret_header_name(k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            user_agent: sp.user_agent.clone(),
            referer: sp.referer.clone(),
            max_connections: sp.max_connections,
            enabled: sp.enabled,
        })
        .collect();

    let portable_watch: Vec<CloudWatchRule> = watch_rules
        .iter()
        .cloned()
        .map(|mut w| {
            w.save_dir = make_portable_subdir(&w.save_dir, &settings.default_save_dir);
            w.last_sync_ms = None;
            w.last_status = "idle".to_string();
            w.last_error = None;
            w
        })
        .collect();

    let queued_tasks: Vec<PortableQueuedTask> = tasks
        .iter()
        .filter(|t| {
            matches!(
                t.status,
                TaskStatus::Queued | TaskStatus::Paused | TaskStatus::Error | TaskStatus::Downloading
            )
        })
        .take(200)
        .map(|t| PortableQueuedTask {
            url: t.url.clone(),
            filename: t.filename.clone(),
            category: t.category,
            relative_subdir: make_portable_subdir(&t.save_dir, &settings.default_save_dir),
            configured_max_connections: t.configured_max_connections,
            expected_hash: t.expected_hash.clone().or_else(|| t.expected_sha256.clone()),
            proxy_override: t.proxy_override.clone(),
            mirror_urls: t.mirror_urls.clone(),
        })
        .collect();

    PortableSyncSnapshot {
        schema_version: 1,
        revision,
        created_at_ms: now_ms(),
        device_label,
        route_rules,
        proxy_rules: settings.proxy_rules.clone(),
        default_proxy: settings.default_proxy.clone(),
        doh_enabled: settings.doh_enabled,
        doh_provider: settings.doh_provider,
        doh_custom_url: settings.doh_custom_url.clone(),
        site_profiles: portable_profiles,
        watch_rules: portable_watch,
        queued_tasks,
    }
}

fn derive_aes256_key(passphrase: &str, salt: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 32];
    let iters = NonZeroU32::new(PBKDF2_ITERATIONS).expect("non-zero iterations");
    pbkdf2::derive(PBKDF2_HMAC_SHA256, iters, salt, passphrase.as_bytes(), &mut key);
    key
}

pub fn encrypt_snapshot(
    snapshot: &PortableSyncSnapshot,
    passphrase: &str,
) -> Result<FluxGetEncryptedSnapshotV1> {
    if passphrase.trim().len() < 4 {
        anyhow::bail!("請輸入至少 4 個字元的同步加密密碼 (Passphrase)");
    }
    let plaintext = serde_json::to_vec(snapshot)?;
    let rng = SystemRandom::new();

    let mut salt = [0u8; 16];
    rng.fill(&mut salt)
        .map_err(|_| anyhow::anyhow!("無法產生隨機 Salt"))?;
    let mut nonce_bytes = [0u8; 12];
    rng.fill(&mut nonce_bytes)
        .map_err(|_| anyhow::anyhow!("無法產生隨機 Nonce"))?;

    let key_bytes = derive_aes256_key(passphrase, &salt);
    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
        .map_err(|_| anyhow::anyhow!("無法初始化 AES-256-GCM 金鑰"))?;
    let key = LessSafeKey::new(unbound);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let mut in_out = plaintext;
    key.seal_in_place_append_tag(nonce, Aad::from(SYNC_AAD), &mut in_out)
        .map_err(|_| anyhow::anyhow!("AES-256-GCM 加密失敗"))?;

    Ok(FluxGetEncryptedSnapshotV1 {
        format: SYNC_FORMAT.to_string(),
        kdf: "pbkdf2-hmac-sha256".to_string(),
        iterations: PBKDF2_ITERATIONS,
        salt_b64: B64_STD.encode(salt),
        nonce_b64: B64_STD.encode(nonce_bytes),
        ciphertext_b64: B64_STD.encode(&in_out),
        revision: snapshot.revision,
        created_at_ms: snapshot.created_at_ms,
        device_label: snapshot.device_label.clone(),
    })
}

pub fn decrypt_snapshot(
    envelope: &FluxGetEncryptedSnapshotV1,
    passphrase: &str,
) -> Result<PortableSyncSnapshot> {
    if envelope.format != SYNC_FORMAT {
        anyhow::bail!("不支援的雲端同步封包格式: {}", envelope.format);
    }
    let salt = B64_STD
        .decode(envelope.salt_b64.trim())
        .context("同步封包 Salt Base64 格式錯誤")?;
    let nonce_vec = B64_STD
        .decode(envelope.nonce_b64.trim())
        .context("同步封包 Nonce Base64 格式錯誤")?;
    if nonce_vec.len() != 12 {
        anyhow::bail!("同步封包 Nonce 長度不正確");
    }
    let mut nonce_bytes = [0u8; 12];
    nonce_bytes.copy_from_slice(&nonce_vec);

    let mut ciphertext = B64_STD
        .decode(envelope.ciphertext_b64.trim())
        .context("同步封包密文 Base64 格式錯誤")?;

    let iters = NonZeroU32::new(envelope.iterations.max(10_000)).unwrap();
    let mut key_bytes = [0u8; 32];
    pbkdf2::derive(
        PBKDF2_HMAC_SHA256,
        iters,
        &salt,
        passphrase.as_bytes(),
        &mut key_bytes,
    );

    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
        .map_err(|_| anyhow::anyhow!("無法建立 AES-256-GCM 解密金鑰"))?;
    let key = LessSafeKey::new(unbound);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let plain_slice = key
        .open_in_place(nonce, Aad::from(SYNC_AAD), &mut ciphertext)
        .map_err(|_| anyhow::anyhow!("解密失敗：加密密碼不正確或雲端同步檔案已毀損"))?;

    let snap: PortableSyncSnapshot =
        serde_json::from_slice(plain_slice).context("無法解析解密後的同步快照 JSON")?;
    Ok(snap)
}

// ============================================================================
// Google Drive `appDataFolder` & WebDAV Snapshot Transport
// ============================================================================

#[derive(Deserialize)]
struct AppDataFileList {
    #[serde(default)]
    files: Vec<AppDataFileMeta>,
}

#[derive(Deserialize)]
struct AppDataFileMeta {
    id: String,
}

async fn find_gdrive_appdata_file_id(
    client: &reqwest::Client,
    token: &str,
) -> Result<Option<String>> {
    let mut url = url::Url::parse("https://www.googleapis.com/drive/v3/files")?;
    url.query_pairs_mut()
        .append_pair("spaces", "appDataFolder")
        .append_pair("fields", "files(id,name,modifiedTime)")
        .append_pair(
            "q",
            &format!("name = '{GDRIVE_APPDATA_FILENAME}' and trashed = false"),
        )
        .append_pair("pageSize", "5");

    let resp = client.get(url).bearer_auth(token).send().await?;
    if resp.status() == reqwest::StatusCode::FORBIDDEN {
        anyhow::bail!(
            "Google Drive 授權缺少 appDataFolder 權限，請於「Google Drive」視窗重新登入以授權隱藏同步空間"
        );
    }
    let body: AppDataFileList = resp.error_for_status()?.json().await?;
    Ok(body.files.into_iter().next().map(|f| f.id))
}

pub async fn push_envelope_to_target(
    data_dir: &Path,
    storage: &Storage,
    cfg: &CloudSyncTargetConfig,
    envelope: &FluxGetEncryptedSnapshotV1,
    system_proxy: Option<&str>,
) -> Result<()> {
    let payload_bytes = serde_json::to_vec_pretty(envelope)?;
    match cfg.target_kind.trim().to_ascii_lowercase().as_str() {
        "gdrive_appdata" | "gdrive" => {
            let acc_opt = (!cfg.profile_id.trim().is_empty()).then_some(cfg.profile_id.trim());
            let (token, _) =
                ensure_fresh_access_token_for_account(data_dir, Some(storage), acc_opt, system_proxy)
                    .await?;
            let client = build_http_client()?;
            let existing_id = find_gdrive_appdata_file_id(&client, &token).await?;

            let boundary = format!("fluxget_sync_{}", uuid::Uuid::new_v4().simple());
            let meta_json = if existing_id.is_some() {
                serde_json::json!({ "name": GDRIVE_APPDATA_FILENAME })
            } else {
                serde_json::json!({
                    "name": GDRIVE_APPDATA_FILENAME,
                    "parents": ["appDataFolder"],
                })
            };

            let mut body = Vec::with_capacity(payload_bytes.len() + 512);
            body.extend_from_slice(
                format!(
                    "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{}\r\n--{boundary}\r\nContent-Type: application/json\r\n\r\n",
                    meta_json
                )
                .as_bytes(),
            );
            body.extend_from_slice(&payload_bytes);
            body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

            let resp = if let Some(fid) = existing_id {
                client
                    .patch(format!(
                        "https://www.googleapis.com/upload/drive/v3/files/{fid}?uploadType=multipart"
                    ))
                    .bearer_auth(&token)
                    .header(
                        "Content-Type",
                        format!("multipart/related; boundary={boundary}"),
                    )
                    .body(body)
                    .send()
                    .await?
            } else {
                client
                    .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart")
                    .bearer_auth(&token)
                    .header(
                        "Content-Type",
                        format!("multipart/related; boundary={boundary}"),
                    )
                    .body(body)
                    .send()
                    .await?
            };
            resp.error_for_status()
                .context("上傳加密同步快照至 Google Drive appDataFolder 失敗")?;
            Ok(())
        }
        "webdav" => {
            let prof = find_profile(data_dir, &cfg.profile_id)?;
            let client = build_webdav_client(prof.allow_insecure_tls, 60)?;
            let auth = basic_auth_header(&prof.username, &prof.password);
            let raw_path = if cfg.remote_path.trim().is_empty() {
                DEFAULT_WEBDAV_SYNC_PATH
            } else {
                cfg.remote_path.trim()
            };
            let norm = normalize_rel_path(raw_path);
            if let Some((parent, _)) = norm.rsplit_once('/') {
                if !parent.is_empty() {
                    let dir_cache = AsyncMutex::new(HashSet::new());
                    let _ = ensure_remote_dir_chain(&client, &prof, parent, &dir_cache).await;
                }
            }
            let target_url = join_webdav_url(&prof.base_url, &norm)?;
            let mut req = client
                .put(target_url)
                .header("Content-Type", "application/json")
                .body(payload_bytes);
            if let Some(ref a) = auth {
                req = req.header("Authorization", a);
            }
            let resp = req.send().await?;
            let status = resp.status();
            if !status.is_success() {
                anyhow::bail!("{}", map_webdav_status_error(status, "上傳加密同步快照"));
            }
            Ok(())
        }
        other => anyhow::bail!("不支援的雲端同步目標類型: {other}"),
    }
}

pub async fn pull_envelope_from_target(
    data_dir: &Path,
    storage: &Storage,
    cfg: &CloudSyncTargetConfig,
    system_proxy: Option<&str>,
) -> Result<FluxGetEncryptedSnapshotV1> {
    match cfg.target_kind.trim().to_ascii_lowercase().as_str() {
        "gdrive_appdata" | "gdrive" => {
            let acc_opt = (!cfg.profile_id.trim().is_empty()).then_some(cfg.profile_id.trim());
            let (token, _) =
                ensure_fresh_access_token_for_account(data_dir, Some(storage), acc_opt, system_proxy)
                    .await?;
            let client = build_http_client()?;
            let file_id = find_gdrive_appdata_file_id(&client, &token)
                .await?
                .context("Google Drive appDataFolder 尚未建立任何加密同步快照")?;
            let resp = client
                .get(format!(
                    "https://www.googleapis.com/drive/v3/files/{file_id}?alt=media"
                ))
                .bearer_auth(&token)
                .send()
                .await?
                .error_for_status()?;
            let env: FluxGetEncryptedSnapshotV1 = resp.json().await?;
            Ok(env)
        }
        "webdav" => {
            let prof = find_profile(data_dir, &cfg.profile_id)?;
            let client = build_webdav_client(prof.allow_insecure_tls, 60)?;
            let auth = basic_auth_header(&prof.username, &prof.password);
            let raw_path = if cfg.remote_path.trim().is_empty() {
                DEFAULT_WEBDAV_SYNC_PATH
            } else {
                cfg.remote_path.trim()
            };
            let norm = normalize_rel_path(raw_path);
            let target_url = join_webdav_url(&prof.base_url, &norm)?;
            let mut req = client.get(target_url);
            if let Some(ref a) = auth {
                req = req.header("Authorization", a);
            }
            let resp = req.send().await?;
            let status = resp.status();
            if !status.is_success() {
                anyhow::bail!("{}", map_webdav_status_error(status, "下載加密同步快照"));
            }
            let env: FluxGetEncryptedSnapshotV1 = resp.json().await?;
            Ok(env)
        }
        other => anyhow::bail!("不支援的雲端同步目標類型: {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        AutoUploadTarget, DuplicateAction, SpeedSmoothingMode, UpdateChannel, DEFAULT_CONNECTIONS,
    };
    use crate::remote_browse::RemoteTargetKind;

    fn dummy_settings() -> EngineSettings {
        EngineSettings {
            default_save_dir: "C:\\Users\\Alice\\Downloads\\FluxGet".to_string(),
            default_max_connections: DEFAULT_CONNECTIONS,
            max_concurrent_tasks: 4,
            per_host_connection_cap: 24,
            global_speed_limit_bps: 0,
            auto_categorize: true,
            smart_size_quota: true,
            gradual_ramp_up: true,
            clipboard_monitor: true,
            view_mode: "basic".to_string(),
            theme: "dark".to_string(),
            auto_extract: false,
            auto_extract_delete_archive: false,
            webhook_url: String::new(),
            post_download_script: String::new(),
            duplicate_action: DuplicateAction::default(),
            completed_retention_days: 0,
            route_rules: vec![AutoRouteRule {
                id: "rr1".to_string(),
                name: "Models".to_string(),
                enabled: true,
                domain_pattern: "*.huggingface.co".to_string(),
                ext_pattern: "gguf".to_string(),
                keyword: String::new(),
                target_dir: "C:\\Users\\Alice\\Downloads\\FluxGet\\Models\\GGUF".to_string(),
                auto_upload: Some(AutoUploadTarget {
                    kind: "smb".to_string(),
                    smb_password: "dpapi:supersecret_password".to_string(),
                    ..Default::default()
                }),
            }],
            cookie_browser: String::new(),
            cookie_file: String::new(),
            smb_profiles: Vec::new(),
            schedule_enabled: false,
            schedule_start_hour: 1,
            schedule_end_hour: 7,
            schedule_offpeak_limit_bps: 0,
            schedule_peak_limit_bps: 0,
            schedule_auto_resume: true,
            watch_folder_enabled: false,
            watch_folder_dir: String::new(),
            sound_on_complete: true,
            quiet_mode: false,
            auto_retry_count: 2,
            language: "zh-TW".to_string(),
            auto_upload_target: None,
            always_minimize_to_tray: false,
            wake_lock_enabled: true,
            slow_tail_ejection_enabled: true,
            auto_resume_on_network_recovery: true,
            update_channel: UpdateChannel::Stable,
            interactive_toast_enabled: true,
            auto_fullscreen_quiet_mode: true,
            fullscreen_throttle_percent: 20,
            defender_scan_enabled: true,
            motw_enabled: true,
            proxy_rules: Vec::new(),
            default_proxy: String::new(),
            doh_enabled: true,
            doh_provider: DohProvider::Cloudflare,
            doh_custom_url: String::new(),
            prefer_http3: false,
            speed_smoothing_mode: SpeedSmoothingMode::Balanced,
        }
    }

    #[test]
    fn test_portable_snapshot_strips_abs_paths_and_secrets() {
        let settings = dummy_settings();
        let sp = SiteProfile {
            id: "sp1".to_string(),
            name: "HF".to_string(),
            domain_pattern: "*.huggingface.co".to_string(),
            headers: HashMap::from([
                ("Authorization".to_string(), "Bearer secret_tok".to_string()),
                ("Accept-Language".to_string(), "en-US".to_string()),
            ]),
            cookie: "sid=secret_cookie".to_string(),
            user_agent: "FluxGet".to_string(),
            referer: String::new(),
            max_connections: Some(8),
            enabled: true,
            updated_at_ms: 1,
        };
        let watch = CloudWatchRule {
            id: "w1".to_string(),
            name: "Watch".to_string(),
            enabled: true,
            target_kind: RemoteTargetKind::Gdrive,
            profile_id: "acc1".to_string(),
            folder_id_or_path: "folder123".to_string(),
            save_dir: "/home/bob/Downloads/ISO".to_string(),
            include_globs: "*.iso".to_string(),
            exclude_globs: String::new(),
            poll_interval_secs: 60,
            max_connections: None,
            recursive: false,
            last_sync_ms: Some(999),
            last_status: "ok".to_string(),
            last_error: Some("prev err".to_string()),
            created_at_ms: 1,
            updated_at_ms: 1,
        };
        let task = DownloadTask {
            id: "t1".to_string(),
            url: "https://example.com/file.iso".to_string(),
            final_url: "https://example.com/file.iso".to_string(),
            domain: "example.com".to_string(),
            filename: "file.iso".to_string(),
            save_dir: "C:\\Users\\Alice\\Downloads\\FluxGet\\DiskImages".to_string(),
            category: Category::DiskImage,
            total_bytes: 100,
            downloaded_bytes: 10,
            speed_bps: 0,
            eta_seconds: None,
            status: TaskStatus::Paused,
            supports_range: true,
            sparse_allocated: false,
            etag: None,
            last_modified: None,
            mime_type: None,
            configured_max_connections: 8,
            effective_max_connections: 8,
            active_connections: 0,
            force_max_connections: false,
            speed_limit_bps: 0,
            headers: HashMap::from([("Cookie".to_string(), "raw_secret".to_string())]),
            expected_sha256: None,
            computed_sha256: None,
            sha256_verified: None,
            expected_hash: Some("sha256:abcd".to_string()),
            computed_hash: None,
            hash_verified: None,
            hash_algorithm: None,
            network_interrupted: false,
            anti_ban_triggered: false,
            anti_ban_note: None,
            dynamic_splits_count: 0,
            error_message: None,
            created_at_ms: 1,
            completed_at_ms: None,
            segments: Vec::new(),
            media_options: None,
            auto_upload: None,
            auto_upload_status: None,
            auto_upload_note: None,
            defender_scan_status: None,
            defender_scan_note: None,
            motw_applied: None,
            proxy_override: Some("direct".to_string()),
            mirror_urls: vec!["https://mirror.example.com/file.iso".to_string()],
        };

        let snap = build_portable_snapshot(7, &settings, &[sp], &[watch], &[task]);
        let json_str = serde_json::to_string(&snap).unwrap();
        assert!(!json_str.contains("Alice"));
        assert!(!json_str.contains("/home/bob"));
        assert!(!json_str.contains("secret_tok"));
        assert!(!json_str.contains("secret_cookie"));
        assert!(!json_str.contains("supersecret_password"));
        assert!(!json_str.contains("raw_secret"));
        assert_eq!(snap.route_rules[0].target_dir, "Models/GGUF");
        assert_eq!(snap.watch_rules[0].save_dir, "ISO");
        assert_eq!(snap.queued_tasks[0].relative_subdir, "DiskImages");

        let resolved = resolve_portable_subdir("Models/GGUF", "/tmp/ReceiverDownloads");
        assert!(resolved.ends_with("GGUF"));
    }

    #[test]
    fn test_aes256_gcm_snapshot_encrypt_decrypt_and_wrong_passphrase() {
        let settings = dummy_settings();
        let snap = build_portable_snapshot(42, &settings, &[], &[], &[]);

        let env = encrypt_snapshot(&snap, "MyStrongPassphrase!2026").unwrap();
        assert_eq!(env.format, "fluxget-sync-v1");
        assert_eq!(env.iterations, 100_000);
        assert_eq!(env.revision, 42);
        assert!(!env.ciphertext_b64.contains("huggingface.co"));

        let decoded = decrypt_snapshot(&env, "MyStrongPassphrase!2026").unwrap();
        assert_eq!(decoded.revision, 42);
        assert_eq!(decoded.route_rules.len(), 1);
        assert!(decoded.doh_enabled);

        assert!(decrypt_snapshot(&env, "WrongPassphrase").is_err());
    }
}
