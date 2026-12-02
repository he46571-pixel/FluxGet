mod cloud_sync;
mod http_runner;
mod task_lifecycle;
mod telemetry;
mod v08_ops;

pub use task_lifecycle::{
    describe_auto_upload_target, is_hour_in_schedule_window, match_auto_route_rule,
    match_auto_route_rule_full, resolve_auto_upload_target, resolve_duplicate_filename_in_dir,
};

use crate::ai_assistant::{
    clean_filename_with_ai, diagnose_task_with_ai, is_valid_fix_action,
    parse_natural_command_with_ai, test_provider_connection, AiCommandAction,
    AiConnectionTestResult, AiDiagnosisResult, AiProviderConfig, AiSuggestedFix,
    CleanedFilenameResult,
};
use crate::archive_preview::{preview_local_archive, preview_remote_zip, ArchivePreviewResult};
use crate::cloud_transfer::CloudTransferProgress;
use crate::coordinator::{now_ms, CoordinatorDeps, ManagedTask};
use crate::curl_parser::{parse_curl_or_iwr, ParsedCommandRequest};
use crate::gdrive::{
    self, browse_gdrive_recursive_for_account, gdrive_item_to_remote_browse_item, gdrive_order_by,
    list_gdrive_files_paged_for_account,
};
use crate::limiter::{HostPool, TokenBucketLimiter};
use crate::model_hub::{inspect_model_hub, ModelHubEnqueueRequest, ModelHubInspectResult};
use crate::models::{
    AddTaskRequest, AppUpdateInfo, AutoUploadTarget, BackupImportSummary, DiskSpaceInfo,
    DownloadTask, EngineSettings, LogLevel, MediaInstallProgress, MediaInterceptPayload,
    MirrorProbeResult, PlatformInfo, SiteProfile, TaskStatus, TaskTuningUpdate, TelemetrySnapshot,
    UpdateChannel, UpdateProgressSnapshot, UploadRecord, MAX_CONNECTIONS, MIN_CONNECTIONS,
};
use crate::network_routing::{resolve_host_doh, DohProvider, ProxyClientPool};
use crate::platform::{default_app_data_dir, detect_platform_info};
use crate::probe::{
    build_http_client, build_http_client_with_tls, client_for_target, probe_mirrors_routed,
};
use crate::rclone::RcloneManager;
use crate::remote_browse::{
    browse_local_or_smb_dir, build_cache_key, extract_extension, filter_and_sort_items,
    RemoteBrowseItem, RemoteBrowseQuery, RemoteBrowseResult, RemoteMatchMode, RemoteSearchScope,
    RemoteTargetKind,
};
use crate::remote_control::{LanRemoteRuntime, TelegramBotStatus};
use crate::storage::Storage;
use crate::torrent::{BtManager, BtSettings};
use anyhow::{Context, Result};
use parking_lot::{Mutex, RwLock};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;
use tokio::sync::{broadcast, Notify};
use tokio_util::sync::CancellationToken;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const REMOTE_CACHE_TTL_MS: u64 = 300_000;

pub struct DownloadEngine {
    pub(super) deps: Arc<CoordinatorDeps>,
    pub(super) data_dir: PathBuf,
    pub(super) bt: Arc<BtManager>,
    pub(super) rclone: Arc<RcloneManager>,
    pub(super) tasks: RwLock<Vec<Arc<ManagedTask>>>,
    pub(super) global_speed_history: Mutex<VecDeque<u64>>,
    pub(super) telemetry_tx: broadcast::Sender<TelemetrySnapshot>,
    pub(super) media_intercept_tx: broadcast::Sender<MediaInterceptPayload>,
    pub(super) pending_media_intercept: Mutex<Option<MediaInterceptPayload>>,
    pub(super) media_install_progress: Arc<RwLock<MediaInstallProgress>>,
    pub(super) webdav_upload_progress: Arc<RwLock<crate::webdav::WebDavUploadProgress>>,
    pub(super) update_progress: Arc<RwLock<UpdateProgressSnapshot>>,
    pub(super) upload_records: RwLock<Vec<UploadRecord>>,
    pub(super) cloud_transfer_records: Arc<RwLock<Vec<CloudTransferProgress>>>,
    pub(super) cloud_transfer_cancels: Arc<RwLock<HashMap<String, CancellationToken>>>,
    pub(super) cloud_transfer_tx: broadcast::Sender<CloudTransferProgress>,
    pub(super) model_hub_handoff_tx: broadcast::Sender<String>,
    pub(super) fullscreen_quiet_active: AtomicBool,
    pub(super) self_weak: RwLock<Weak<DownloadEngine>>,
    pub(super) telegram_status: Arc<RwLock<TelegramBotStatus>>,
    pub(super) lan_remote: Arc<RwLock<LanRemoteRuntime>>,
    pub(super) cloud_watch_sync_lock: Arc<tokio::sync::Mutex<()>>,
    pub(super) inspected_task_id: RwLock<Option<String>>,
    pub(super) bridge_port: u16,
    pub(super) shutdown_notify: Arc<Notify>,
    pub(super) telemetry_dirty: AtomicBool,
    pub(super) telemetry_notify: Arc<Notify>,
}

impl DownloadEngine {
    pub fn new(custom_data_dir: Option<PathBuf>, bridge_port: u16) -> Result<Arc<Self>> {
        let data_dir = custom_data_dir.unwrap_or_else(default_app_data_dir);
        std::fs::create_dir_all(&data_dir)?;
        let db_path = data_dir.join("fluxget.sqlite3");

        let storage = Storage::open(&db_path)?;
        gdrive::migrate_legacy_gdrive_if_needed(&data_dir, &storage);
        let initial_settings = storage.load_settings()?;
        std::fs::create_dir_all(&initial_settings.default_save_dir).ok();

        let client = build_http_client()?;
        let insecure_client = build_http_client_with_tls(true)?;
        let global_limiter = TokenBucketLimiter::new(initial_settings.global_speed_limit_bps);
        let host_pool = HostPool::new(initial_settings.per_host_connection_cap);
        let bt_default_save_dir = PathBuf::from(&initial_settings.default_save_dir);
        let initial_retention_days = initial_settings.completed_retention_days;
        let settings = Arc::new(RwLock::new(initial_settings));
        let scheduler_notify = Arc::new(Notify::new());

        let persisted = storage.load_all_tasks()?;
        let managed_list: Vec<Arc<ManagedTask>> =
            persisted.into_iter().map(ManagedTask::from_model).collect();
        let persisted_uploads = storage.load_all_upload_records().unwrap_or_default();

        let deps = Arc::new(CoordinatorDeps {
            client,
            insecure_client,
            proxy_pool: Arc::new(ProxyClientPool::new()),
            storage,
            global_limiter,
            host_pool,
            settings,
            scheduler_notify,
        });

        let (telemetry_tx, _) = broadcast::channel(32);
        let (media_intercept_tx, _) = broadcast::channel(16);
        let (cloud_transfer_tx, _) = broadcast::channel(32);
        let (model_hub_handoff_tx, _) = broadcast::channel(16);

        let bt = BtManager::new(data_dir.clone(), bt_default_save_dir);
        let rclone = Arc::new(RcloneManager::new(data_dir.clone(), data_dir.join("bin")));

        let engine = Arc::new(Self {
            deps,
            data_dir,
            bt,
            rclone,
            tasks: RwLock::new(managed_list),
            global_speed_history: Mutex::new(VecDeque::with_capacity(64)),
            telemetry_tx,
            media_intercept_tx,
            pending_media_intercept: Mutex::new(None),
            media_install_progress: Arc::new(RwLock::new(MediaInstallProgress::default())),
            webdav_upload_progress: Arc::new(RwLock::new(
                crate::webdav::WebDavUploadProgress::default(),
            )),
            update_progress: Arc::new(RwLock::new(UpdateProgressSnapshot {
                stage: "idle".to_string(),
                ..Default::default()
            })),
            upload_records: RwLock::new(persisted_uploads),
            cloud_transfer_records: Arc::new(RwLock::new(Vec::new())),
            cloud_transfer_cancels: Arc::new(RwLock::new(HashMap::new())),
            cloud_transfer_tx,
            model_hub_handoff_tx,
            fullscreen_quiet_active: AtomicBool::new(false),
            self_weak: RwLock::new(Weak::new()),
            telegram_status: Arc::new(RwLock::new(TelegramBotStatus::default())),
            lan_remote: Arc::new(RwLock::new(LanRemoteRuntime::new())),
            cloud_watch_sync_lock: Arc::new(tokio::sync::Mutex::new(())),
            inspected_task_id: RwLock::new(None),
            bridge_port,
            shutdown_notify: Arc::new(Notify::new()),
            telemetry_dirty: AtomicBool::new(true),
            telemetry_notify: Arc::new(Notify::new()),
        });

        *engine.self_weak.write() = Arc::downgrade(&engine);

        Self::spawn_scheduler_loop(engine.clone());
        Self::spawn_telemetry_loop(engine.clone());
        Self::spawn_bt_monitor_loop(engine.clone());
        Self::spawn_schedule_loop(engine.clone());
        Self::spawn_watch_folder_loop(engine.clone());
        Self::spawn_network_recovery_loop(engine.clone());
        Self::spawn_cloud_watch_loop(engine.clone());
        Self::spawn_telegram_loop(engine.clone());
        engine.prune_completed_tasks(initial_retention_days);

        Ok(engine)
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn http_client(&self) -> &reqwest::Client {
        &self.deps.client
    }

    pub fn platform_info(&self) -> PlatformInfo {
        detect_platform_info(self.bridge_port)
    }

    pub fn get_settings(&self) -> EngineSettings {
        self.deps.settings.read().clone()
    }

    pub fn update_settings(&self, mut next: EngineSettings) -> Result<EngineSettings> {
        next.default_max_connections = next
            .default_max_connections
            .clamp(MIN_CONNECTIONS, MAX_CONNECTIONS);
        next.max_concurrent_tasks = next.max_concurrent_tasks.clamp(1, 16);
        next.per_host_connection_cap = next.per_host_connection_cap.clamp(1, 64);

        if let Some(ref mut target) = next.auto_upload_target {
            task_lifecycle::protect_auto_upload_target(target);
        }
        for rule in &mut next.route_rules {
            if let Some(ref mut target) = rule.auto_upload {
                task_lifecycle::protect_auto_upload_target(target);
            }
        }
        for smb in &mut next.smb_profiles {
            if !smb.password.is_empty() && !smb.password.starts_with("dpapi:") {
                smb.password = crate::platform::dpapi_protect_string(&smb.password);
            }
        }

        self.deps
            .global_limiter
            .set_rate_bps(next.global_speed_limit_bps);
        self.deps
            .host_pool
            .set_per_host_cap(next.per_host_connection_cap);
        self.deps.storage.save_settings(&next)?;
        self.bt
            .set_default_save_dir(PathBuf::from(&next.default_save_dir));
        let retention = next.completed_retention_days;
        *self.deps.settings.write() = next.clone();
        if retention > 0 {
            self.prune_completed_tasks(retention);
        }
        self.mark_dirty();
        self.deps.scheduler_notify.notify_one();
        Ok(next)
    }

    pub fn set_global_speed_limit(&self, bps: u64) -> Result<EngineSettings> {
        let mut s = self.get_settings();
        s.global_speed_limit_bps = bps;
        self.update_settings(s)
    }

    pub fn list_site_profiles(&self) -> Result<Vec<SiteProfile>> {
        self.deps.storage.list_site_profiles()
    }

    pub fn save_site_profile(&self, profile: SiteProfile) -> Result<SiteProfile> {
        self.deps.storage.upsert_site_profile(profile)
    }

    pub fn delete_site_profile(&self, id: &str) -> Result<()> {
        self.deps.storage.delete_site_profile(id)
    }

    pub fn parse_curl_command(raw: &str) -> Result<ParsedCommandRequest> {
        parse_curl_or_iwr(raw)
    }

    pub fn get_update_progress(&self) -> UpdateProgressSnapshot {
        self.update_progress.read().clone()
    }

    pub fn set_update_progress(&self, snap: UpdateProgressSnapshot) {
        *self.update_progress.write() = snap;
    }

    pub fn get_disk_space_info(&self, path: Option<String>) -> Result<DiskSpaceInfo> {
        let target = path
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.get_settings().default_save_dir);
        let mut probe_path = PathBuf::from(&target);
        while !probe_path.exists() {
            let Some(parent) = probe_path.parent() else {
                break;
            };
            probe_path = parent.to_path_buf();
        }
        let free_bytes = crate::platform::get_available_disk_space(&probe_path);
        let low_space = free_bytes.is_some_and(|b| b < 2 * 1024 * 1024 * 1024);
        Ok(DiskSpaceInfo {
            path: target,
            free_bytes,
            low_space,
        })
    }

    pub fn export_backup_bundle(&self, passphrase: Option<String>) -> Result<String> {
        use base64::engine::general_purpose::STANDARD as BASE64;
        use base64::Engine as _;
        use sha2::{Digest, Sha256};

        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct BackupPayload {
            settings: EngineSettings,
            bt_settings: BtSettings,
            webdav_profiles: Vec<crate::webdav::WebDavProfile>,
            site_profiles: Vec<SiteProfile>,
        }

        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct BackupEnvelope {
            format: &'static str,
            version: u32,
            exported_at_ms: u64,
            encrypted: bool,
            salt_hex: String,
            mac_hex: String,
            payload_b64: String,
        }

        let payload = BackupPayload {
            settings: self.get_settings(),
            bt_settings: self.bt_get_settings(),
            webdav_profiles: self.webdav_list_profiles(),
            site_profiles: self.list_site_profiles().unwrap_or_default(),
        };
        let plain_bytes = serde_json::to_vec_pretty(&payload)?;
        let pass = passphrase.unwrap_or_default();
        let pass_trim = pass.trim();

        if pass_trim.is_empty() {
            let mac_hex = hex::encode(Sha256::digest(&plain_bytes));
            return serde_json::to_string_pretty(&BackupEnvelope {
                format: "fluxget-backup",
                version: 1,
                exported_at_ms: now_ms(),
                encrypted: false,
                salt_hex: String::new(),
                mac_hex,
                payload_b64: BASE64.encode(&plain_bytes),
            })
            .map_err(Into::into);
        }

        let salt = uuid::Uuid::new_v4().as_bytes().to_vec();
        let mut mac_hasher = Sha256::new();
        mac_hasher.update(pass_trim.as_bytes());
        mac_hasher.update(&salt);
        mac_hasher.update(&plain_bytes);
        let mac_hex = hex::encode(mac_hasher.finalize());

        let cipher_bytes = xor_keystream(pass_trim.as_bytes(), &salt, &plain_bytes);
        serde_json::to_string_pretty(&BackupEnvelope {
            format: "fluxget-backup",
            version: 1,
            exported_at_ms: now_ms(),
            encrypted: true,
            salt_hex: hex::encode(&salt),
            mac_hex,
            payload_b64: BASE64.encode(&cipher_bytes),
        })
        .map_err(Into::into)
    }

    pub async fn import_backup_bundle(
        &self,
        raw_json: &str,
        passphrase: Option<String>,
    ) -> Result<BackupImportSummary> {
        use base64::engine::general_purpose::STANDARD as BASE64;
        use base64::Engine as _;
        use sha2::{Digest, Sha256};

        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct BackupPayload {
            settings: EngineSettings,
            bt_settings: BtSettings,
            #[serde(default)]
            webdav_profiles: Vec<crate::webdav::WebDavProfile>,
            #[serde(default)]
            site_profiles: Vec<SiteProfile>,
        }

        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct BackupEnvelope {
            format: String,
            encrypted: bool,
            #[serde(default)]
            salt_hex: String,
            #[serde(default)]
            mac_hex: String,
            payload_b64: String,
        }

        let env: BackupEnvelope =
            serde_json::from_str(raw_json).context("無效的 FluxGet 備份檔格式")?;
        if env.format != "fluxget-backup" {
            anyhow::bail!("不支援的備份檔類型：{}", env.format);
        }

        let raw_bytes = BASE64
            .decode(env.payload_b64.trim())
            .context("備份檔內容解碼失敗")?;

        let plain_bytes = if env.encrypted {
            let pass = passphrase.unwrap_or_default();
            let pass_trim = pass.trim();
            if pass_trim.is_empty() {
                anyhow::bail!("此備份檔已加密，請輸入保護密碼");
            }
            let salt = hex::decode(env.salt_hex.trim()).context("備份檔 Salt 毀損")?;
            let decrypted = xor_keystream(pass_trim.as_bytes(), &salt, &raw_bytes);
            let mut mac_hasher = Sha256::new();
            mac_hasher.update(pass_trim.as_bytes());
            mac_hasher.update(&salt);
            mac_hasher.update(&decrypted);
            let actual_mac = hex::encode(mac_hasher.finalize());
            if actual_mac != env.mac_hex {
                anyhow::bail!("備份保護密碼錯誤，或檔案內容已遭修改");
            }
            decrypted
        } else {
            raw_bytes
        };

        let payload: BackupPayload =
            serde_json::from_slice(&plain_bytes).context("解析備份設定內容失敗")?;

        let rules_count = payload.settings.route_rules.len();
        let webdav_count = payload.webdav_profiles.len();

        self.update_settings(payload.settings)?;
        self.bt_update_settings(payload.bt_settings).await?;
        for prof in payload.webdav_profiles {
            self.webdav_save_profile(prof)?;
        }
        for sp in payload.site_profiles {
            let _ = self.save_site_profile(sp);
        }

        Ok(BackupImportSummary {
            webdav_count,
            rules_count,
        })
    }

    pub async fn check_app_update(
        &self,
        manifest_url: Option<String>,
        channel: Option<String>,
        install_mode: Option<String>,
    ) -> Result<AppUpdateInfo> {
        let current_version = APP_VERSION.to_string();
        let effective_channel = UpdateChannel::from_str_opt(channel.as_deref())
            .unwrap_or_else(|| self.get_settings().update_channel);
        let effective_mode = install_mode
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("installer")
            .to_string();

        let target_url = manifest_url
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
            .unwrap_or_else(|| match effective_channel {
                UpdateChannel::Stable => {
                    "https://api.github.com/repos/fluxget/fluxget/releases/latest".to_string()
                }
                UpdateChannel::Beta => {
                    "https://api.github.com/repos/fluxget/fluxget/releases?per_page=10".to_string()
                }
            });

        let resp = self
            .deps
            .client
            .get(&target_url)
            .header("Accept", "application/json")
            .header("User-Agent", format!("FluxGet-Updater/{current_version}"))
            .timeout(Duration::from_secs(12))
            .send()
            .await
            .with_context(|| format!("無法連線至更新伺服器：{target_url}"))?;

        if !resp.status().is_success() {
            anyhow::bail!("更新伺服器回應狀態碼 HTTP {}", resp.status().as_u16());
        }

        let raw_json: serde_json::Value = resp.json().await.context("無法解析更新資訊 JSON")?;
        let release_obj = if let Some(arr) = raw_json.as_array() {
            arr.iter()
                .find(|item| !item.get("draft").and_then(|v| v.as_bool()).unwrap_or(false))
                .cloned()
                .unwrap_or_else(|| serde_json::json!({}))
        } else {
            raw_json
        };

        let latest_raw = release_obj
            .get("tag_name")
            .or_else(|| release_obj.get("version"))
            .and_then(|v| v.as_str())
            .unwrap_or(&current_version);
        let latest_version = latest_raw.trim_start_matches(['v', 'V']).to_string();
        let release_url = release_obj
            .get("html_url")
            .or_else(|| release_obj.get("download_url"))
            .and_then(|v| v.as_str())
            .unwrap_or(&target_url)
            .to_string();
        let body_text = release_obj
            .get("body")
            .or_else(|| release_obj.get("notes"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let notes: String = body_text.chars().take(2000).collect();
        let published_at = release_obj
            .get("published_at")
            .and_then(|v| v.as_str())
            .map(str::to_string);

        let (asset_name, asset_url, asset_size, sha256_url) =
            select_release_asset(&release_obj, &effective_mode);

        let mut expected_sha256 = None;
        if let (Some(ref aname), Some(ref sums_url)) = (&asset_name, &sha256_url) {
            if let Ok(sum_resp) = self
                .deps
                .client
                .get(sums_url)
                .header("User-Agent", format!("FluxGet-Updater/{current_version}"))
                .timeout(Duration::from_secs(6))
                .send()
                .await
            {
                if let Ok(sum_text) = sum_resp.text().await {
                    expected_sha256 = extract_sha256_for_asset(&sum_text, aname);
                }
            }
        }
        if expected_sha256.is_none() {
            expected_sha256 = extract_sha256_from_notes(body_text);
        }

        let has_update = is_newer_semver(&current_version, &latest_version);
        Ok(AppUpdateInfo {
            current_version,
            latest_version,
            has_update,
            release_url,
            notes,
            channel: effective_channel.as_str().to_string(),
            install_mode: effective_mode,
            asset_name,
            asset_url,
            asset_size,
            expected_sha256,
            published_at,
        })
    }

    pub async fn remote_browse(&self, query: RemoteBrowseQuery) -> Result<RemoteBrowseResult> {
        let now = now_ms();
        match query.target_kind {
            RemoteTargetKind::Gdrive => {
                let requested_acc = query
                    .profile_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let resolved_acc_id = requested_acc
                    .map(str::to_string)
                    .or_else(|| {
                        self.deps
                            .storage
                            .get_active_gdrive_account()
                            .ok()
                            .flatten()
                            .map(|a| a.id)
                    })
                    .unwrap_or_default();

                let cur_raw = query.folder_id_or_path.trim();
                let cur_folder = if cur_raw.is_empty() || cur_raw == "root" {
                    ""
                } else {
                    cur_raw
                };
                let folder_key = if cur_folder.is_empty() {
                    "root".to_string()
                } else {
                    cur_folder.to_string()
                };
                let proxy = self.platform_info().system_proxy;
                let order_by = gdrive_order_by(query.sort_by, query.sort_dir);

                let mut cache_key = format!("acc:{resolved_acc_id}|{}", build_cache_key(&query, &folder_key));
                if query.search_scope != RemoteSearchScope::Recursive
                    && query.match_mode == RemoteMatchMode::Contains
                {
                    if let Some(ref sq) = query.search_query {
                        if !sq.trim().is_empty() {
                            cache_key.push('|');
                            cache_key.push_str(sq.trim());
                        }
                    }
                }

                let mut from_cache = false;
                let mut cached_at_ms = None;
                let mut truncated = false;
                let mut next_page_token = None;
                let raw_items: Vec<RemoteBrowseItem> = if !query.force_refresh {
                    if let Ok(Some(entry)) = self.deps.storage.get_remote_cache(&cache_key, now) {
                        if let Ok(parsed) = serde_json::from_str::<Vec<RemoteBrowseItem>>(&entry.payload_json) {
                            from_cache = true;
                            cached_at_ms = Some(entry.updated_at_ms);
                            next_page_token = entry.next_page_token;
                            parsed
                        } else {
                            Vec::new()
                        }
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                };

                let raw_items = if from_cache {
                    raw_items
                } else if query.search_scope == RemoteSearchScope::Recursive {
                    let (list, trunc) = browse_gdrive_recursive_for_account(
                        &self.data_dir,
                        Some(&self.deps.storage),
                        if resolved_acc_id.is_empty() { None } else { Some(resolved_acc_id.as_str()) },
                        if cur_folder.is_empty() { None } else { Some(cur_folder) },
                        order_by,
                        6,
                        3000,
                        proxy.as_deref(),
                    )
                    .await?;
                    truncated = trunc;
                    let converted: Vec<RemoteBrowseItem> = list
                        .into_iter()
                        .map(|(it, rel)| gdrive_item_to_remote_browse_item(it, &rel))
                        .collect();
                    if let Ok(json) = serde_json::to_string(&converted) {
                        let _ = self.deps.storage.put_remote_cache(
                            &cache_key,
                            "gdrive",
                            &resolved_acc_id,
                            &folder_key,
                            &json,
                            None,
                            now,
                            REMOTE_CACHE_TTL_MS,
                        );
                    }
                    converted
                } else {
                    let (list, npt) = list_gdrive_files_paged_for_account(
                        &self.data_dir,
                        Some(&self.deps.storage),
                        if resolved_acc_id.is_empty() { None } else { Some(resolved_acc_id.as_str()) },
                        if cur_folder.is_empty() { None } else { Some(cur_folder) },
                        query.search_query.as_deref(),
                        query.search_scope,
                        query.match_mode,
                        order_by,
                        query.page_token.as_deref(),
                        query.page_size,
                        proxy.as_deref(),
                    )
                    .await?;
                    next_page_token = npt.clone();
                    let converted: Vec<RemoteBrowseItem> = list
                        .into_iter()
                        .map(|it| gdrive_item_to_remote_browse_item(it, cur_folder))
                        .collect();
                    if let Ok(json) = serde_json::to_string(&converted) {
                        let _ = self.deps.storage.put_remote_cache(
                            &cache_key,
                            "gdrive",
                            &resolved_acc_id,
                            &folder_key,
                            &json,
                            npt.as_deref(),
                            now,
                            REMOTE_CACHE_TTL_MS,
                        );
                    }
                    converted
                };

                let items = filter_and_sort_items(raw_items, &query)?;
                let total_matched = items.len();
                let current_label = if cur_folder.is_empty() {
                    "我的雲端硬碟 (根目錄)".to_string()
                } else if cur_folder == "sharedWithMe" {
                    "與我共用的項目".to_string()
                } else {
                    cur_folder.to_string()
                };
                let parent_path = if cur_folder.is_empty() {
                    None
                } else {
                    Some(String::new())
                };
                Ok(RemoteBrowseResult {
                    target_kind: RemoteTargetKind::Gdrive,
                    current_path: cur_folder.to_string(),
                    current_label,
                    parent_path,
                    can_go_up: !cur_folder.is_empty(),
                    items,
                    total_matched,
                    has_more: next_page_token.is_some(),
                    next_page_token,
                    from_cache,
                    cached_at_ms,
                    truncated,
                })
            }
            RemoteTargetKind::Webdav => {
                let pid = query
                    .profile_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .context("WebDAV 瀏覽需要提供 profileId")?;
                if pid.starts_with("rclone-gdrive-") && !self.rclone.status().running {
                    self.rclone.start_bridges().await?;
                }
                let profile = crate::webdav::find_profile(&self.data_dir, pid)?;
                let normalized = query.folder_id_or_path.trim().replace('\\', "/");
                let clean_segs: Vec<&str> = normalized
                    .split('/')
                    .filter(|s| !s.is_empty() && *s != "." && *s != "..")
                    .collect();
                let cur = if clean_segs.is_empty() {
                    "/".to_string()
                } else {
                    format!("/{}", clean_segs.join("/"))
                };

                let cache_key = format!(
                    "webdav|{}|{}|{}",
                    pid,
                    cur,
                    query.search_scope.as_str()
                );
                let mut from_cache = false;
                let mut cached_at_ms = None;
                let mut truncated = false;
                let cached_items = if !query.force_refresh {
                    if let Ok(Some(entry)) = self.deps.storage.get_remote_cache(&cache_key, now) {
                        serde_json::from_str::<Vec<RemoteBrowseItem>>(&entry.payload_json)
                            .ok()
                            .map(|items| {
                                from_cache = true;
                                cached_at_ms = Some(entry.updated_at_ms);
                                items
                            })
                    } else {
                        None
                    }
                } else {
                    None
                };

                let raw_items = if let Some(items) = cached_items {
                    items
                } else {
                    let (entries, trunc) = match query.search_scope {
                        RemoteSearchScope::CurrentDir => {
                            (crate::webdav::list_directory(&profile, &cur).await?, false)
                        }
                        RemoteSearchScope::Recursive => {
                            crate::webdav::list_directory_recursive(
                                &profile,
                                &cur,
                                6,
                                5000,
                                CancellationToken::new(),
                            )
                            .await?
                        }
                        RemoteSearchScope::Global => {
                            crate::webdav::list_directory_recursive(
                                &profile,
                                "/",
                                6,
                                5000,
                                CancellationToken::new(),
                            )
                            .await?
                        }
                    };
                    truncated = trunc;
                    let converted: Vec<RemoteBrowseItem> = entries
                        .into_iter()
                        .map(|e| RemoteBrowseItem {
                            id: e.path.clone(),
                            ext: extract_extension(&e.name, e.is_dir),
                            name: e.name,
                            path: e.path,
                            is_folder: e.is_dir,
                            size: e.size,
                            mime_type: e.content_type,
                            modified_time: e.modified,
                            modified_epoch_ms: e.modified_epoch_ms,
                            md5_checksum: None,
                            sha256_checksum: None,
                            is_google_doc: false,
                            export_formats: Vec::new(),
                            full_url: Some(e.full_url),
                        })
                        .collect();
                    if let Ok(json) = serde_json::to_string(&converted) {
                        let _ = self.deps.storage.put_remote_cache(
                            &cache_key,
                            "webdav",
                            pid,
                            &cur,
                            &json,
                            None,
                            now,
                            REMOTE_CACHE_TTL_MS,
                        );
                    }
                    converted
                };

                let items = filter_and_sort_items(raw_items, &query)?;
                let total_matched = items.len();
                let parent_path = if cur == "/" {
                    None
                } else if clean_segs.len() <= 1 {
                    Some("/".to_string())
                } else {
                    Some(format!("/{}", clean_segs[..clean_segs.len() - 1].join("/")))
                };

                Ok(RemoteBrowseResult {
                    target_kind: RemoteTargetKind::Webdav,
                    current_path: cur.clone(),
                    current_label: cur.clone(),
                    parent_path,
                    can_go_up: cur != "/",
                    items,
                    total_matched,
                    next_page_token: None,
                    has_more: false,
                    from_cache,
                    cached_at_ms,
                    truncated,
                })
            }
            RemoteTargetKind::Local => {
                let settings = self.get_settings();
                let mut cur = if query.folder_id_or_path.trim().is_empty() {
                    settings.default_save_dir
                } else {
                    query.folder_id_or_path.trim().to_string()
                };
                if cur.len() == 2 && cur.as_bytes()[1] == b':' {
                    cur.push('\\');
                }
                let cur_clone = cur.clone();
                let scope = query.search_scope;
                let (raw_items, truncated) = tokio::task::spawn_blocking(move || {
                    browse_local_or_smb_dir(Path::new(&cur_clone), scope, "", "")
                })
                .await
                .context("本機目錄列舉背景工作異常")??;

                let items = filter_and_sort_items(raw_items, &query)?;
                let total_matched = items.len();
                let parent_path = Path::new(&cur)
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .filter(|p| !p.is_empty() && p != &cur);

                Ok(RemoteBrowseResult {
                    target_kind: RemoteTargetKind::Local,
                    current_path: cur.clone(),
                    current_label: cur,
                    can_go_up: parent_path.is_some(),
                    parent_path,
                    items,
                    total_matched,
                    next_page_token: None,
                    has_more: false,
                    from_cache: false,
                    cached_at_ms: None,
                    truncated,
                })
            }
            RemoteTargetKind::Smb => {
                let settings = self.get_settings();
                let pid = query.profile_id.as_deref().unwrap_or("").trim();
                let (base_dir, user, pass_raw) = if pid.is_empty() || pid == "default" {
                    let Some(ref auto_t) = settings.auto_upload_target else {
                        anyhow::bail!("找不到全域 SMB 備份設定");
                    };
                    (
                        auto_t.smb_path.trim().to_string(),
                        auto_t.smb_username.clone(),
                        auto_t.smb_password.clone(),
                    )
                } else {
                    let prof = settings
                        .smb_profiles
                        .iter()
                        .find(|p| p.id == pid)
                        .cloned()
                        .ok_or_else(|| anyhow::anyhow!("找不到 SMB 設定檔 ({pid})"))?;
                    (prof.path, prof.username, prof.password)
                };
                let cur = if query.folder_id_or_path.trim().is_empty() {
                    base_dir.clone()
                } else {
                    query.folder_id_or_path.trim().to_string()
                };
                let cur_clone = cur.clone();
                let pass = crate::platform::dpapi_unprotect_string(&pass_raw);
                let scope = query.search_scope;
                let (raw_items, truncated) = tokio::task::spawn_blocking(move || {
                    browse_local_or_smb_dir(Path::new(&cur_clone), scope, &user, &pass)
                })
                .await
                .context("SMB 目錄列舉背景工作異常")??;

                let items = filter_and_sort_items(raw_items, &query)?;
                let total_matched = items.len();
                let norm = |s: &str| s.trim().trim_end_matches(['\\', '/']).to_ascii_lowercase();
                let parent_path = if norm(&cur) == norm(&base_dir) {
                    None
                } else {
                    Path::new(&cur)
                        .parent()
                        .map(|p| p.to_string_lossy().to_string())
                        .filter(|p| !p.is_empty() && norm(p) != norm(&cur))
                };

                Ok(RemoteBrowseResult {
                    target_kind: RemoteTargetKind::Smb,
                    current_path: cur.clone(),
                    current_label: cur,
                    can_go_up: parent_path.is_some(),
                    parent_path,
                    items,
                    total_matched,
                    next_page_token: None,
                    has_more: false,
                    from_cache: false,
                    cached_at_ms: None,
                    truncated,
                })
            }
        }
    }

    pub async fn preview_remote_archive(
        &self,
        url: &str,
        headers: Option<HashMap<String, String>>,
    ) -> Result<ArchivePreviewResult> {
        let mut hdrs = headers.unwrap_or_default();
        if let Ok(parsed) = url::Url::parse(url.trim()) {
            if let Some(host) = parsed.host_str() {
                if let Ok(profiles) = self.deps.storage.list_site_profiles() {
                    if let Some(sp) = match_site_profile(&profiles, host) {
                        apply_site_profile_to_headers(sp, &mut hdrs);
                    }
                }
            }
        }
        let settings_snap = self.get_settings();
        let client = client_for_target(
            &self.deps.proxy_pool,
            &settings_snap,
            url,
            None,
            false,
            false,
        )
        .await
        .unwrap_or_else(|_| self.deps.client.clone());
        preview_remote_zip(&client, url, &hdrs).await
    }

    pub async fn preview_local_archive(
        &self,
        task_id: Option<&str>,
        file_path: Option<&str>,
    ) -> Result<ArchivePreviewResult> {
        let resolved_path = if let Some(fp) = file_path.map(str::trim).filter(|s| !s.is_empty()) {
            PathBuf::from(fp)
        } else if let Some(tid) = task_id.map(str::trim).filter(|s| !s.is_empty()) {
            let (_, full) = self.get_task_file_path(tid)?;
            full
        } else {
            anyhow::bail!("請提供要預覽的本機檔案路徑或任務 ID");
        };
        tokio::task::spawn_blocking(move || preview_local_archive(&resolved_path))
            .await
            .context("壓縮檔預覽背景工作異常")?
    }

    // ========================================================================
    // #08 & #09: Mirror Probing & DoH Encrypted DNS
    // ========================================================================

    pub async fn probe_mirrors(
        &self,
        url: &str,
        mirror_urls: Vec<String>,
        headers: Option<HashMap<String, String>>,
        proxy_override: Option<String>,
    ) -> Result<MirrorProbeResult> {
        let mut hdrs = headers.unwrap_or_default();
        if let Ok(parsed) = url::Url::parse(url.trim()) {
            if let Some(host) = parsed.host_str() {
                if let Ok(profiles) = self.deps.storage.list_site_profiles() {
                    if let Some(sp) = match_site_profile(&profiles, host) {
                        apply_site_profile_to_headers(sp, &mut hdrs);
                    }
                }
            }
        }
        let settings_snap = self.get_settings();
        probe_mirrors_routed(
            &self.deps.proxy_pool,
            &settings_snap,
            url,
            &mirror_urls,
            &hdrs,
            proxy_override.as_deref(),
        )
        .await
    }

    pub async fn test_doh(
        &self,
        host: &str,
        provider: DohProvider,
        custom_url: Option<String>,
    ) -> Result<Vec<String>> {
        let sys_proxy = self.platform_info().system_proxy;
        resolve_host_doh(
            host,
            provider,
            custom_url.as_deref().unwrap_or(""),
            sys_proxy.as_deref(),
        )
        .await
    }

    // ========================================================================
    // #14 & #15: BYOK AI Network Doctor, Ctrl+K Command Bar & Filename Cleaner
    // ========================================================================

    pub fn ai_list_providers(&self) -> Result<Vec<AiProviderConfig>> {
        self.deps.storage.list_ai_providers()
    }

    pub fn ai_save_provider(&self, config: AiProviderConfig) -> Result<AiProviderConfig> {
        self.deps.storage.upsert_ai_provider(config)
    }

    pub fn ai_delete_provider(&self, id: &str) -> Result<()> {
        self.deps.storage.delete_ai_provider(id)
    }

    pub async fn ai_test_provider(&self, mut config: AiProviderConfig) -> Result<AiConnectionTestResult> {
        if config.api_key.trim().is_empty() && !config.id.trim().is_empty() {
            if let Ok(list) = self.deps.storage.list_ai_providers() {
                if let Some(existing) = list.into_iter().find(|p| p.id == config.id) {
                    config.api_key = existing.api_key;
                }
            }
        }
        let settings_snap = self.get_settings();
        Ok(test_provider_connection(&self.deps.proxy_pool, &settings_snap, &config).await)
    }

    pub async fn ai_diagnose_task(&self, task_id: &str, use_ai: bool) -> Result<AiDiagnosisResult> {
        let task = self.find_task(task_id)?;
        let model = task.meta.read().clone();
        let logs: Vec<_> = task.logs.lock().iter().cloned().collect();
        let provider = self.deps.storage.get_active_ai_provider().unwrap_or(None);
        let settings_snap = self.get_settings();
        Ok(diagnose_task_with_ai(
            &self.deps.proxy_pool,
            &settings_snap,
            &model,
            &logs,
            provider.as_ref(),
            use_ai,
        )
        .await)
    }

    pub async fn ai_apply_fix(&self, task_id: &str, fix: AiSuggestedFix) -> Result<DownloadTask> {
        let action = fix.action.trim();
        if !is_valid_fix_action(action) {
            anyhow::bail!("拒絕執行未經允許的 AI 修復動作：{action}");
        }
        let task = self.find_task(task_id)?;
        match action {
            "set_max_connections" => {
                let mc = fix.max_connections.unwrap_or(4).clamp(MIN_CONNECTIONS, MAX_CONNECTIONS);
                let _ = self.update_task_tuning(
                    task_id,
                    TaskTuningUpdate {
                        max_connections: Some(mc),
                        force_max_connections: Some(true),
                        speed_limit_bps: None,
                    },
                )?;
                task.push_log(
                    LogLevel::Info,
                    "AI Doctor",
                    format!("已套用修復：調整任務併發上限為 {mc} 線程"),
                );
                let _ = self.resume_task(task_id);
            }
            "enable_gradual_ramp_up" => {
                let mut s = self.get_settings();
                s.gradual_ramp_up = true;
                self.update_settings(s)?;
                task.push_log(
                    LogLevel::Info,
                    "AI Doctor",
                    "已套用修復：啟用全域階梯式平滑升檔 (Gradual Ramp-Up)",
                );
                let _ = self.resume_task(task_id);
            }
            "set_proxy" => {
                let proxy_val = fix
                    .proxy_override
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                {
                    let mut m = task.meta.write();
                    m.proxy_override = proxy_val.clone();
                }
                let snap = task.meta.read().clone();
                self.deps.storage.upsert_task_with_segments(&snap)?;
                task.push_log(
                    LogLevel::Info,
                    "AI Doctor",
                    format!(
                        "已套用修復：設定任務專屬代理為 {}",
                        proxy_val.as_deref().unwrap_or("auto")
                    ),
                );
                let _ = self.resume_task(task_id);
            }
            "update_headers" => {
                {
                    let mut m = task.meta.write();
                    for (k, v) in &fix.headers {
                        if !k.trim().is_empty() && !v.trim().is_empty() {
                            m.headers.insert(k.trim().to_string(), v.trim().to_string());
                        }
                    }
                }
                let snap = task.meta.read().clone();
                self.deps.storage.upsert_task_with_segments(&snap)?;
                task.push_log(
                    LogLevel::Info,
                    "AI Doctor",
                    "已套用修復：更新請求 HTTP 標頭",
                );
                let _ = self.resume_task(task_id);
            }
            "enable_insecure_tls" => {
                {
                    let mut m = task.meta.write();
                    m.headers
                        .insert("X-FluxGet-Insecure-Tls".to_string(), "1".to_string());
                }
                let snap = task.meta.read().clone();
                self.deps.storage.upsert_task_with_segments(&snap)?;
                task.push_log(
                    LogLevel::Info,
                    "AI Doctor",
                    "已套用修復：為此任務啟用寬鬆 TLS 憑證驗證",
                );
                let _ = self.resume_task(task_id);
            }
            "retry_task" => {
                self.resume_task(task_id)?;
            }
            _ => anyhow::bail!("未知的 AI 修復動作：{action}"),
        }

        self.mark_dirty();
        Ok(self.find_task(task_id)?.meta.read().clone())
    }

    pub async fn ai_parse_command(
        &self,
        input: &str,
        execute: bool,
        use_ai: bool,
    ) -> Result<AiCommandAction> {
        let provider = self.deps.storage.get_active_ai_provider().unwrap_or(None);
        let settings_snap = self.get_settings();
        let mut cmd = parse_natural_command_with_ai(
            &self.deps.proxy_pool,
            &settings_snap,
            input,
            provider.as_ref(),
            use_ai,
        )
        .await;

        if execute {
            match cmd.action.as_str() {
                "pause_all" => {
                    self.pause_all()?;
                    cmd.executed = true;
                }
                "resume_all" => {
                    self.resume_all()?;
                    cmd.executed = true;
                }
                "retry_failed" => {
                    let ids: Vec<String> = self
                        .tasks
                        .read()
                        .iter()
                        .filter_map(|t| {
                            let m = t.meta.read();
                            if m.status == TaskStatus::Error || m.network_interrupted {
                                Some(m.id.clone())
                            } else {
                                None
                            }
                        })
                        .collect();
                    for id in ids {
                        let _ = self.resume_task(&id);
                    }
                    cmd.executed = true;
                }
                "set_global_speed_limit" => {
                    let bps = cmd.speed_limit_bps.unwrap_or(0);
                    self.set_global_speed_limit(bps)?;
                    cmd.executed = true;
                }
                "set_failed_max_connections" => {
                    let mc = cmd
                        .max_connections
                        .unwrap_or(4)
                        .clamp(MIN_CONNECTIONS, MAX_CONNECTIONS);
                    let ids: Vec<String> = self
                        .tasks
                        .read()
                        .iter()
                        .filter_map(|t| {
                            let m = t.meta.read();
                            if m.status == TaskStatus::Error || m.network_interrupted {
                                Some(m.id.clone())
                            } else {
                                None
                            }
                        })
                        .collect();
                    for id in ids {
                        let _ = self.update_task_tuning(
                            &id,
                            TaskTuningUpdate {
                                max_connections: Some(mc),
                                force_max_connections: Some(true),
                                speed_limit_bps: None,
                            },
                        );
                        let _ = self.resume_task(&id);
                    }
                    cmd.executed = true;
                }
                "add_task" => {
                    if let Some(ref u) = cmd.url {
                        let _ = self
                            .add_task(AddTaskRequest {
                                url: u.clone(),
                                ..Default::default()
                            })
                            .await?;
                        cmd.executed = true;
                    }
                }
                _ => {}
            }
        }

        Ok(cmd)
    }

    pub async fn ai_clean_filename(
        &self,
        filename: &str,
        url: Option<&str>,
        page_title: Option<&str>,
        use_ai: bool,
    ) -> Result<CleanedFilenameResult> {
        let provider = self.deps.storage.get_active_ai_provider().unwrap_or(None);
        let settings_snap = self.get_settings();
        Ok(clean_filename_with_ai(
            &self.deps.proxy_pool,
            &settings_snap,
            filename,
            url,
            page_title,
            provider.as_ref(),
            use_ai,
        )
        .await)
    }

    // ========================================================================
    // #18 GitHub Releases & HuggingFace Model Hub Channel
    // ========================================================================

    pub fn subscribe_model_hub_handoff(&self) -> broadcast::Receiver<String> {
        self.model_hub_handoff_tx.subscribe()
    }

    pub fn notify_model_hub_handoff(&self, url: String) {
        let _ = self.model_hub_handoff_tx.send(url);
    }

    pub async fn model_hub_inspect(
        &self,
        url_or_repo: &str,
        proxy_override: Option<String>,
    ) -> Result<ModelHubInspectResult> {
        let settings_snap = self.get_settings();
        inspect_model_hub(
            &self.deps.proxy_pool,
            &settings_snap,
            url_or_repo,
            proxy_override.as_deref(),
        )
        .await
    }

    pub async fn model_hub_enqueue(&self, req: ModelHubEnqueueRequest) -> Result<Vec<DownloadTask>> {
        if req.items.is_empty() {
            anyhow::bail!("請至少選擇一個要下載的模型權重或 Release 資產");
        }
        let mut created = Vec::with_capacity(req.items.len());
        for item in req.items {
            if item.download_url.trim().is_empty() {
                continue;
            }
            let sha_opt = item
                .sha256
                .clone()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let task = self
                .add_task(AddTaskRequest {
                    url: item.download_url,
                    filename: if item.name.trim().is_empty() {
                        None
                    } else {
                        Some(item.name)
                    },
                    save_dir: req.save_dir.clone(),
                    category: None,
                    max_connections: req.max_connections,
                    force_max_connections: false,
                    speed_limit_bps: 0,
                    headers: HashMap::new(),
                    expected_sha256: sha_opt.clone(),
                    expected_hash: sha_opt.map(|s| format!("sha256:{s}")),
                    start_immediately: Some(req.start_immediately),
                    auto_upload: None,
                    proxy_override: req.proxy_override.clone(),
                    mirror_urls: Vec::new(),
                })
                .await?;
            created.push(task);
        }
        Ok(created)
    }

    pub fn shutdown(&self) {
        self.bt.shutdown();
        self.rclone.stop_bridges();
        if let Some(tok) = self.lan_remote.write().shutdown_token.take() {
            tok.cancel();
        }
        let list = self.tasks.read().clone();
        for t in list {
            t.request_stop();
            let mut m = t.meta.write();
            if matches!(
                m.status,
                TaskStatus::Downloading | TaskStatus::Probing | TaskStatus::Queued
            ) {
                m.status = TaskStatus::Paused;
            }
            let _ = self.deps.storage.upsert_task_with_segments(&m);
        }
        self.shutdown_notify.notify_waiters();
    }

    pub(super) fn find_task(&self, task_id: &str) -> Result<Arc<ManagedTask>> {
        self.tasks
            .read()
            .iter()
            .find(|t| t.meta.read().id == task_id)
            .cloned()
            .with_context(|| format!("找不到指定的下載任務: {task_id}"))
    }
}

/// Matches the highest-priority enabled `SiteProfile` for `domain`.
/// Exact domain match takes precedence over `*.suffix`; longer suffix beats shorter suffix.
pub fn match_site_profile<'a>(
    profiles: &'a [SiteProfile],
    domain: &str,
) -> Option<&'a SiteProfile> {
    let host = domain.trim().to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }

    let mut best: Option<(u8, usize, &'a SiteProfile)> = None;
    for p in profiles {
        if !p.enabled {
            continue;
        }
        for raw_pat in p.domain_pattern.split([',', ';']) {
            let pat = raw_pat.trim().to_ascii_lowercase();
            if pat.is_empty() {
                continue;
            }
            let (tier, spec_len) = if let Some(suffix) = pat.strip_prefix("*.") {
                if !suffix.is_empty() && (host == suffix || host.ends_with(&format!(".{suffix}"))) {
                    (1u8, suffix.len())
                } else {
                    continue;
                }
            } else if host == pat {
                (2u8, pat.len())
            } else {
                continue;
            };

            let replace = match best {
                None => true,
                Some((best_tier, best_len, _)) => {
                    tier > best_tier || (tier == best_tier && spec_len > best_len)
                }
            };
            if replace {
                best = Some((tier, spec_len, p));
            }
        }
    }
    best.map(|(_, _, p)| p)
}

pub fn apply_site_profile_to_headers(
    profile: &SiteProfile,
    headers: &mut HashMap<String, String>,
) {
    let has_ci = |map: &HashMap<String, String>, target: &str| {
        map.keys().any(|k| k.eq_ignore_ascii_case(target))
    };

    if !profile.user_agent.trim().is_empty() && !has_ci(headers, "User-Agent") {
        headers.insert("User-Agent".to_string(), profile.user_agent.trim().to_string());
    }
    if !profile.referer.trim().is_empty() && !has_ci(headers, "Referer") {
        headers.insert("Referer".to_string(), profile.referer.trim().to_string());
    }
    if !profile.cookie.trim().is_empty() && !has_ci(headers, "Cookie") {
        headers.insert("Cookie".to_string(), profile.cookie.trim().to_string());
    }
    for (k, v) in &profile.headers {
        let kt = k.trim();
        let vt = v.trim();
        if !kt.is_empty() && !vt.is_empty() && !has_ci(headers, kt) {
            headers.insert(kt.to_string(), vt.to_string());
        }
    }
}

pub fn is_newer_semver(current: &str, candidate: &str) -> bool {
    let parse = |s: &str| -> (u64, u64, u64) {
        let cleaned = s.trim().trim_start_matches(['v', 'V']);
        let mut parts = cleaned.split('.').map(|p| {
            p.split('-')
                .next()
                .unwrap_or("0")
                .parse::<u64>()
                .unwrap_or(0)
        });
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    };
    parse(candidate) > parse(current)
}

fn select_release_asset(
    release: &serde_json::Value,
    install_mode: &str,
) -> (Option<String>, Option<String>, Option<u64>, Option<String>) {
    let Some(assets) = release.get("assets").and_then(|v| v.as_array()) else {
        return (None, None, None, None);
    };

    let mut sha256_url = None;
    for a in assets {
        let name = a
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if name == "sha256sums.txt" || name.contains("sha256") && name.ends_with(".txt") {
            sha256_url = a
                .get("browser_download_url")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            break;
        }
    }

    let score_asset = |name_lower: &str| -> i32 {
        if install_mode == "portable" {
            if name_lower.contains("portable") && name_lower.ends_with(".zip") {
                return 100;
            }
            if name_lower.ends_with(".zip") {
                return 80;
            }
            0
        } else {
            if name_lower.ends_with("-setup.exe") || name_lower.ends_with("_setup.exe") {
                return 100;
            }
            if name_lower.ends_with(".exe") {
                return 85;
            }
            if name_lower.ends_with(".msi") {
                return 70;
            }
            0
        }
    };

    let mut best_score = 0;
    let mut chosen: Option<&serde_json::Value> = None;
    for a in assets {
        let name_lower = a
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let sc = score_asset(&name_lower);
        if sc > best_score {
            best_score = sc;
            chosen = Some(a);
        }
    }

    if let Some(a) = chosen {
        (
            a.get("name").and_then(|v| v.as_str()).map(str::to_string),
            a.get("browser_download_url")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            a.get("size").and_then(|v| v.as_u64()),
            sha256_url,
        )
    } else {
        (None, None, None, sha256_url)
    }
}

fn extract_sha256_for_asset(sums_txt: &str, asset_name: &str) -> Option<String> {
    let target_lower = asset_name.to_ascii_lowercase();
    for line in sums_txt.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() >= 2 && parts[0].len() == 64 && parts[0].bytes().all(|b| b.is_ascii_hexdigit())
        {
            let file_part = parts[1].trim_start_matches('*').to_ascii_lowercase();
            if file_part == target_lower || file_part.ends_with(&format!("/{target_lower}")) {
                return Some(parts[0].to_ascii_lowercase());
            }
        }
    }
    None
}

fn extract_sha256_from_notes(notes: &str) -> Option<String> {
    let re = regex::Regex::new(r"(?i)sha256[:\s]+([0-9a-f]{64})").ok()?;
    re.captures(notes)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_ascii_lowercase())
}

fn xor_keystream(pass: &[u8], salt: &[u8], input: &[u8]) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let mut out = Vec::with_capacity(input.len());
    let mut counter: u64 = 0;
    let mut offset = 0;
    while offset < input.len() {
        let mut h = Sha256::new();
        h.update(pass);
        h.update(salt);
        h.update(counter.to_le_bytes());
        let block = h.finalize();
        let take = (input.len() - offset).min(block.len());
        for i in 0..take {
            out.push(input[offset + i] ^ block[i]);
        }
        offset += take;
        counter += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_site_profile_domain_matching_precedence() {
        let profiles = vec![
            SiteProfile {
                id: "p1".to_string(),
                name: "Wildcard".to_string(),
                domain_pattern: "*.example.com".to_string(),
                headers: HashMap::new(),
                cookie: "a=1".to_string(),
                user_agent: "UA1".to_string(),
                referer: "".to_string(),
                max_connections: Some(4),
                enabled: true,
                updated_at_ms: 1,
            },
            SiteProfile {
                id: "p2".to_string(),
                name: "Exact".to_string(),
                domain_pattern: "cdn.example.com".to_string(),
                headers: HashMap::new(),
                cookie: "b=2".to_string(),
                user_agent: "UA2".to_string(),
                referer: "https://example.com".to_string(),
                max_connections: Some(16),
                enabled: true,
                updated_at_ms: 2,
            },
        ];

        let matched_exact = match_site_profile(&profiles, "CDN.example.com").unwrap();
        assert_eq!(matched_exact.id, "p2");

        let matched_wild = match_site_profile(&profiles, "sub.example.com").unwrap();
        assert_eq!(matched_wild.id, "p1");

        let mut hdrs = HashMap::new();
        hdrs.insert("cookie".to_string(), "existing=1".to_string());
        apply_site_profile_to_headers(matched_exact, &mut hdrs);
        // Existing case-insensitive Cookie must NOT be overwritten
        assert_eq!(hdrs.get("cookie").map(String::as_str), Some("existing=1"));
        assert!(!hdrs.contains_key("Cookie"));
        assert_eq!(hdrs.get("User-Agent").map(String::as_str), Some("UA2"));
        assert_eq!(
            hdrs.get("Referer").map(String::as_str),
            Some("https://example.com")
        );
    }
}
