use crate::automation::{
    auto_extract_archive, compute_file_hashes, run_post_download_script, send_webhook_notification,
    FileHashesResult,
};
use crate::coordinator::{now_ms, run_task_coordinator, CoordinatorDeps, ManagedTask};
use crate::limiter::{HostPool, TokenBucketLimiter};
use crate::gdrive::{
    self, extract_gdrive_file_id, GdriveFileItem, GdriveStatus,
};
use crate::grabber::{grab_page_links, SiteGrabResult};
use crate::models::{
    AddTaskRequest, AppUpdateInfo, AutoRouteRule, AutoUploadTarget, BackupImportSummary,
    BatchUploadResult, Category, DiskSpaceInfo,
    DownloadTask, DuplicateAction, EngineSettings, LogLevel, MediaInstallProgress,
    MediaInterceptPayload, MediaProbeResult, MediaTaskOptions, MediaTaskRequest, MediaToolsStatus,
    PlatformInfo, ProbeRequest, ProbeResult, TaskDetailSnapshot, TaskStatus, TaskTuningUpdate,
    TelemetrySnapshot, UploadRecord, MAX_CONNECTIONS, MIN_CONNECTIONS,
};
use crate::platform::{
    default_app_data_dir, detect_platform_info, sanitize_windows_filename, set_prevent_sleep,
};
use crate::probe::{build_http_client, build_http_client_with_tls, probe_url};
use crate::rclone::{RcloneDriveStatus, RcloneManager};
use crate::storage::Storage;
use crate::torrent::{
    AddTorrentRequest, BtManager, BtSettings, TorrentProbeResult, TorrentTaskSnapshot,
};
use anyhow::{Context, Result};
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, Notify};
use url::Url;

pub struct DownloadEngine {
    deps: Arc<CoordinatorDeps>,
    data_dir: PathBuf,
    bt: Arc<BtManager>,
    rclone: Arc<RcloneManager>,
    tasks: RwLock<Vec<Arc<ManagedTask>>>,
    telemetry_tx: broadcast::Sender<TelemetrySnapshot>,
    media_intercept_tx: broadcast::Sender<MediaInterceptPayload>,
    pending_media_intercept: Mutex<Option<MediaInterceptPayload>>,
    media_install_progress: Arc<RwLock<MediaInstallProgress>>,
    webdav_upload_progress: Arc<RwLock<crate::webdav::WebDavUploadProgress>>,
    upload_records: RwLock<Vec<UploadRecord>>,
    inspected_task_id: RwLock<Option<String>>,
    bridge_port: u16,
    shutdown_notify: Arc<Notify>,
    telemetry_dirty: AtomicBool,
    telemetry_notify: Arc<Notify>,
}

impl DownloadEngine {
    pub fn new(custom_data_dir: Option<PathBuf>, bridge_port: u16) -> Result<Arc<Self>> {
        let data_dir = custom_data_dir.unwrap_or_else(default_app_data_dir);
        std::fs::create_dir_all(&data_dir)?;
        let db_path = data_dir.join("fluxget.sqlite3");

        let storage = Storage::open(&db_path)?;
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
            storage,
            global_limiter,
            host_pool,
            settings,
            scheduler_notify,
        });

        let (telemetry_tx, _) = broadcast::channel(32);
        let (media_intercept_tx, _) = broadcast::channel(16);

        let bt = BtManager::new(data_dir.clone(), bt_default_save_dir);
        let rclone = Arc::new(RcloneManager::new(data_dir.clone(), data_dir.join("bin")));

        let engine = Arc::new(Self {
            deps,
            data_dir,
            bt,
            rclone,
            tasks: RwLock::new(managed_list),
            telemetry_tx,
            media_intercept_tx,
            pending_media_intercept: Mutex::new(None),
            media_install_progress: Arc::new(RwLock::new(MediaInstallProgress::default())),
            webdav_upload_progress: Arc::new(RwLock::new(
                crate::webdav::WebDavUploadProgress::default(),
            )),
            upload_records: RwLock::new(persisted_uploads),
            inspected_task_id: RwLock::new(None),
            bridge_port,
            shutdown_notify: Arc::new(Notify::new()),
            telemetry_dirty: AtomicBool::new(true),
            telemetry_notify: Arc::new(Notify::new()),
        });

        Self::spawn_scheduler_loop(engine.clone());
        Self::spawn_telemetry_loop(engine.clone());
        Self::spawn_bt_monitor_loop(engine.clone());
        Self::spawn_schedule_loop(engine.clone());
        Self::spawn_watch_folder_loop(engine.clone());
        engine.prune_completed_tasks(initial_retention_days);

        Ok(engine)
    }

    /// Background BT watcher: keeps Windows awake during active BT downloads and enforces seed-ratio auto-stop every 10s.
    fn spawn_bt_monitor_loop(engine: Arc<Self>) {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(10));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = engine.shutdown_notify.notified() => break,
                    _ = interval.tick() => {}
                }
                engine.bt.enforce_seed_ratios().await;
                if engine.bt.has_active_torrents_sync() {
                    set_prevent_sleep(true);
                }
            }
        });
    }

    /// Background off-peak scheduler: applies peak/off-peak speed limits and auto-resumes queued/paused tasks when entering the off-peak window.
    fn spawn_schedule_loop(engine: Arc<Self>) {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(30));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut was_in_window: Option<bool> = None;
            loop {
                tokio::select! {
                    _ = engine.shutdown_notify.notified() => break,
                    _ = interval.tick() => {}
                }
                let s = engine.deps.settings.read().clone();
                if !s.schedule_enabled {
                    was_in_window = None;
                    continue;
                }
                let hour = crate::platform::current_local_hour();
                let in_window = is_hour_in_schedule_window(
                    hour,
                    s.schedule_start_hour,
                    s.schedule_end_hour,
                );
                let target_bps = if in_window {
                    s.schedule_offpeak_limit_bps
                } else {
                    s.schedule_peak_limit_bps
                };
                if engine.deps.global_limiter.rate_bps() != target_bps {
                    engine.deps.global_limiter.set_rate_bps(target_bps);
                    engine.deps.settings.write().global_speed_limit_bps = target_bps;
                    engine.mark_dirty();
                }
                if in_window && was_in_window == Some(false) && s.schedule_auto_resume {
                    let _ = engine.resume_all();
                }
                was_in_window = Some(in_window);
            }
        });
    }

    /// Background Watch Folder scanner: auto-imports `.torrent` and `.fluxurls.txt` files every 5s.
    fn spawn_watch_folder_loop(engine: Arc<Self>) {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(5));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = engine.shutdown_notify.notified() => break,
                    _ = interval.tick() => {}
                }
                let (enabled, dir_str) = {
                    let s = engine.deps.settings.read();
                    (s.watch_folder_enabled, s.watch_folder_dir.clone())
                };
                if !enabled || dir_str.trim().is_empty() {
                    continue;
                }
                let dir = PathBuf::from(dir_str.trim());
                if dir.is_dir() {
                    let _ = engine.process_watch_folder_once(&dir).await;
                }
            }
        });
    }

    pub async fn process_watch_folder_once(&self, dir: &Path) -> usize {
        use base64::engine::general_purpose::STANDARD as BASE64;
        use base64::Engine as _;

        let Ok(entries) = std::fs::read_dir(dir) else {
            return 0;
        };
        let mut imported = 0usize;
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name_lower) = path.file_name().and_then(|n| n.to_str()).map(|s| s.to_ascii_lowercase()) else {
                continue;
            };

            if name_lower.ends_with(".torrent") {
                if let Ok(bytes) = std::fs::read(&path) {
                    let b64 = BASE64.encode(&bytes);
                    let req = AddTorrentRequest {
                        source: path.file_name().and_then(|n| n.to_str()).unwrap_or("watch.torrent").to_string(),
                        torrent_base64: Some(b64),
                        save_dir: None,
                        only_files: None,
                        start_immediately: Some(true),
                        seed_ratio_limit: None,
                        extra_trackers: None,
                    };
                    if self.bt_add(req).await.is_ok() {
                        imported += 1;
                        let done_path = path.with_extension("torrent.imported");
                        let _ = std::fs::rename(&path, done_path);
                    }
                }
            } else if name_lower.ends_with(".fluxurls.txt") {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    for line in text.lines() {
                        let u = line.trim();
                        if u.is_empty() || u.starts_with('#') {
                            continue;
                        }
                        if u.to_ascii_lowercase().starts_with("magnet:?") {
                            let req = AddTorrentRequest {
                                source: u.to_string(),
                                torrent_base64: None,
                                save_dir: None,
                                only_files: None,
                                start_immediately: Some(true),
                                seed_ratio_limit: None,
                                extra_trackers: None,
                            };
                            if self.bt_add(req).await.is_ok() {
                                imported += 1;
                            }
                        } else if u.starts_with("http://") || u.starts_with("https://") {
                            let req = AddTaskRequest {
                                url: u.to_string(),
                                filename: None,
                                save_dir: None,
                                category: None,
                                max_connections: None,
                                force_max_connections: false,
                                speed_limit_bps: 0,
                                headers: HashMap::new(),
                                expected_sha256: None,
                                start_immediately: Some(true),
                                auto_upload: None,
                            };
                            if self.add_task(req).await.is_ok() {
                                imported += 1;
                            }
                        }
                    }
                    let done_path = PathBuf::from(format!("{}.imported", path.display()));
                    let _ = std::fs::rename(&path, done_path);
                }
            }
        }
        imported
    }

    fn mark_dirty(&self) {
        self.telemetry_dirty.store(true, Ordering::Release);
        self.telemetry_notify.notify_one();
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.data_dir.join("bin")
    }

    fn spawn_scheduler_loop(engine: Arc<Self>) {
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = engine.shutdown_notify.notified() => break,
                    _ = engine.deps.scheduler_notify.notified() => {}
                    _ = tokio::time::sleep(Duration::from_millis(400)) => {}
                }

                let max_concurrent = engine.deps.settings.read().max_concurrent_tasks.max(1) as usize;

                loop {
                    let active_count = {
                        let list = engine.tasks.read();
                        list.iter()
                            .filter(|t| {
                                matches!(
                                    t.meta.read().status,
                                    TaskStatus::Downloading
                                        | TaskStatus::Probing
                                        | TaskStatus::Verifying
                                )
                            })
                            .count()
                    };

                    if active_count >= max_concurrent {
                        break;
                    }

                    let next_queued = {
                        let list = engine.tasks.read();
                        list.iter()
                            .rev() // FIFO order for queued tasks (since list is newest-first)
                            .find(|t| t.meta.read().status == TaskStatus::Queued)
                            .cloned()
                    };

                    let Some(task) = next_queued else {
                        break;
                    };

                    let is_media_task = {
                        let mut m = task.meta.write();
                        m.status = TaskStatus::Probing;
                        m.media_options.is_some()
                    };

                    let deps_clone = engine.deps.clone();
                    let bin_dir = engine.bin_dir();
                    let engine_for_post = engine.clone();
                    tokio::spawn(async move {
                        if is_media_task {
                            crate::media::run_media_download(task.clone(), deps_clone.clone(), bin_dir).await;
                        } else {
                            run_task_coordinator(task.clone(), deps_clone.clone()).await;
                        }

                        if !task.removed.load(Ordering::Acquire) {
                            let (is_done, full_path, filename, total_bytes, source_url) = {
                                let m = task.meta.read();
                                (
                                    m.status == TaskStatus::Completed,
                                    std::path::PathBuf::from(&m.save_dir).join(&m.filename),
                                    m.filename.clone(),
                                    m.total_bytes,
                                    m.url.clone(),
                                )
                            };
                            if is_done {
                                let st = deps_clone.settings.read().clone();
                                if st.auto_extract {
                                    let fp = full_path.clone();
                                    let del = st.auto_extract_delete_archive;
                                    match tokio::task::spawn_blocking(move || auto_extract_archive(&fp, del)).await {
                                        Ok(Ok(Some(out_dir))) => {
                                            task.push_log(
                                                LogLevel::Info,
                                                "AutoExtract",
                                                format!("已完成自動解壓縮至：{}", out_dir.display()),
                                            );
                                        }
                                        Ok(Err(e)) => {
                                            task.push_log(
                                                LogLevel::Warn,
                                                "AutoExtract",
                                                format!("自動解壓縮失敗：{e}"),
                                            );
                                        }
                                        _ => {}
                                    }
                                }
                                if !st.webhook_url.trim().is_empty() {
                                    let wh = st.webhook_url.clone();
                                    let fn_c = filename.clone();
                                    let su_c = source_url.clone();
                                    tokio::spawn(async move {
                                        let _ = send_webhook_notification(&wh, &fn_c, total_bytes, &su_c).await;
                                    });
                                }
                                if !st.post_download_script.trim().is_empty() {
                                    if let Err(e) = run_post_download_script(
                                        &st.post_download_script,
                                        &full_path,
                                        &filename,
                                    ) {
                                        task.push_log(
                                            LogLevel::Warn,
                                            "PostHook",
                                            format!("自訂腳本執行失敗：{e}"),
                                        );
                                    } else {
                                        task.push_log(
                                            LogLevel::Info,
                                            "PostHook",
                                            format!("已觸發自訂完成腳本：{}", st.post_download_script),
                                        );
                                    }
                                }
                                engine_for_post.run_auto_upload_backup(&task, &full_path).await;
                            }
                        }
                    });
                }
            }
        });
    }

    fn spawn_telemetry_loop(engine: Arc<Self>) {
        let last_tick = Mutex::new(Instant::now());
        tokio::spawn(async move {
            let mut tick_count: u64 = 0;
            let mut prev_had_active = false;
            let mut interval = tokio::time::interval(Duration::from_millis(100));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                tokio::select! {
                    _ = engine.shutdown_notify.notified() => {
                        set_prevent_sleep(false);
                        break;
                    }
                    _ = interval.tick() => {}
                }

                let has_active = {
                    let list = engine.tasks.read();
                    list.iter().any(|t| {
                        matches!(
                            t.meta.read().status,
                            TaskStatus::Downloading
                                | TaskStatus::Probing
                                | TaskStatus::Verifying
                                | TaskStatus::Queued
                        )
                    })
                };
                let bt_active = engine.bt.has_active_torrents_sync();
                let effective_active = has_active || bt_active;
                if effective_active != prev_had_active {
                    set_prevent_sleep(effective_active);
                }
                let was_dirty = engine.telemetry_dirty.swap(false, Ordering::AcqRel);

                if !has_active && !prev_had_active && !was_dirty {
                    // Truly idle: sleep until woken by mark_dirty() or run periodic WAL checkpoint every 60s
                    tokio::select! {
                        _ = engine.shutdown_notify.notified() => {
                            set_prevent_sleep(false);
                            break;
                        }
                        _ = engine.telemetry_notify.notified() => {}
                        _ = tokio::time::sleep(Duration::from_secs(60)) => {
                            engine.deps.storage.checkpoint_wal();
                        }
                    }
                    continue;
                }
                prev_had_active = effective_active;

                let dt = {
                    let mut lt = last_tick.lock();
                    let now = Instant::now();
                    let d = now.duration_since(*lt).as_secs_f64().max(0.02);
                    *lt = now;
                    d
                };

                tick_count = tick_count.wrapping_add(1);
                let snap = engine.collect_telemetry(dt, tick_count % 10 == 0);
                let _ = engine.telemetry_tx.send(snap);
            }
        });
    }

    pub fn collect_telemetry(&self, dt_secs: f64, record_1s_chart: bool) -> TelemetrySnapshot {
        let list: Vec<Arc<ManagedTask>> = self.tasks.read().clone();
        let mut global_speed = 0u64;
        let mut active_tasks = 0usize;
        let mut active_workers = 0usize;
        let mut snapshots = Vec::with_capacity(list.len());

        for t in &list {
            let mut snap = t.tick_telemetry(dt_secs);
            if record_1s_chart {
                t.record_1s_history();
            }
            if matches!(
                snap.status,
                TaskStatus::Downloading | TaskStatus::Probing | TaskStatus::Verifying
            ) {
                active_tasks += 1;
                global_speed += snap.speed_bps;
                active_workers += snap.active_connections as usize;
            }
            if snap.status == TaskStatus::Completed {
                snap.segments = Vec::new();
            }
            snapshots.push(snap);
        }

        let inspected_id = self.inspected_task_id.read().clone();
        let inspected_detail = inspected_id.and_then(|id| {
            list.iter()
                .find(|t| t.meta.read().id == id)
                .map(|t| t.detail_snapshot())
        });

        TelemetrySnapshot {
            timestamp_ms: now_ms(),
            global_speed_bps: global_speed,
            global_speed_limit_bps: self.deps.global_limiter.rate_bps(),
            active_task_count: active_tasks,
            active_worker_count: active_workers,
            host_pool_active: self.deps.host_pool.snapshot(),
            tasks: snapshots,
            inspected_detail,
        }
    }

    pub fn subscribe_telemetry(&self) -> broadcast::Receiver<TelemetrySnapshot> {
        self.telemetry_tx.subscribe()
    }

    pub fn subscribe_media_intercept(&self) -> broadcast::Receiver<MediaInterceptPayload> {
        self.media_intercept_tx.subscribe()
    }

    pub fn notify_media_intercept(&self, payload: MediaInterceptPayload) {
        *self.pending_media_intercept.lock() = Some(payload.clone());
        let _ = self.media_intercept_tx.send(payload);
    }

    pub fn take_pending_media_intercept(&self) -> Option<MediaInterceptPayload> {
        self.pending_media_intercept.lock().take()
    }

    pub fn set_inspected_task(&self, task_id: Option<String>) {
        *self.inspected_task_id.write() = task_id;
        self.mark_dirty();
    }

    pub fn get_task_detail(&self, task_id: &str) -> Option<TaskDetailSnapshot> {
        let list = self.tasks.read();
        list.iter()
            .find(|t| t.meta.read().id == task_id)
            .map(|t| t.detail_snapshot())
    }

    pub fn platform_info(&self) -> PlatformInfo {
        detect_platform_info(self.bridge_port)
    }

    pub async fn gdrive_expand_folder(
        &self,
        url_or_id: String,
    ) -> Result<crate::gdrive::GdriveFolderExpandResult> {
        let proxy = self.platform_info().system_proxy;
        crate::gdrive::expand_gdrive_folder(&self.data_dir, &url_or_id, proxy.as_deref()).await
    }

    pub async fn probe(&self, req: ProbeRequest) -> Result<ProbeResult> {
        if let Some(folder_id) = crate::gdrive::extract_gdrive_folder_id(&req.url) {
            let proxy = self.platform_info().system_proxy;
            let folder_name = if gdrive::load_session(&self.data_dir).is_some() {
                gdrive::get_gdrive_file_meta(&self.data_dir, &folder_id, proxy.as_deref())
                    .await
                    .ok()
                    .map(|m| m.name)
                    .filter(|s| !s.trim().is_empty())
            } else {
                None
            };
            let display_name = folder_name
                .map(|n| format!("[雲端資料夾] {n}"))
                .unwrap_or_else(|| format!("[雲端資料夾] {folder_id}"));
            return Ok(ProbeResult {
                url: req.url.trim().to_string(),
                final_url: req.url.trim().to_string(),
                domain: "drive.google.com".to_string(),
                filename: display_name,
                total_bytes: None,
                supports_range: true,
                status_code: 200,
                mime_type: Some("application/vnd.google-apps.folder".to_string()),
                etag: None,
                last_modified: None,
                category: Category::Other,
                recommended_connections: 16,
            });
        }

        if let Some(file_id) = crate::gdrive::extract_gdrive_file_id_from_url(&req.url) {
            if gdrive::load_session(&self.data_dir).is_some() {
                let proxy = self.platform_info().system_proxy;
                if let Ok(meta) =
                    gdrive::get_gdrive_file_meta(&self.data_dir, &file_id, proxy.as_deref()).await
                {
                    if !meta.is_folder {
                        let category = Category::from_filename(&meta.name);
                        let rec = crate::models::compute_smart_connections(
                            Some(meta.size),
                            true,
                            crate::models::DEFAULT_CONNECTIONS,
                            true,
                            false,
                        );
                        return Ok(ProbeResult {
                            url: req.url.trim().to_string(),
                            final_url: req.url.trim().to_string(),
                            domain: "drive.google.com".to_string(),
                            filename: meta.name,
                            total_bytes: Some(meta.size),
                            supports_range: true,
                            status_code: 200,
                            mime_type: Some(meta.mime_type),
                            etag: None,
                            last_modified: meta.modified_time,
                            category,
                            recommended_connections: rec,
                        });
                    }
                }
            }
        }

        probe_url(&self.deps.client, &req).await
    }

    pub async fn add_task(&self, mut req: AddTaskRequest) -> Result<DownloadTask> {
        // #61: Automatically route Google Drive share URLs through official Drive API when signed in
        if let Some(file_id) = extract_gdrive_file_id(&req.url) {
            if gdrive::load_session(&self.data_dir).is_some() {
                if let Ok(token) = gdrive::ensure_fresh_access_token(
                    &self.data_dir,
                    self.platform_info().system_proxy.as_deref(),
                )
                .await
                {
                    if let Ok(meta) = gdrive::get_gdrive_file_meta(
                        &self.data_dir,
                        &file_id,
                        self.platform_info().system_proxy.as_deref(),
                    )
                    .await
                    {
                        if !meta.is_folder {
                            req.url = format!(
                                "https://www.googleapis.com/drive/v3/files/{file_id}?alt=media&supportsAllDrives=true"
                            );
                            req.headers
                                .insert("Authorization".to_string(), format!("Bearer {token}"));
                            if req.filename.as_deref().is_none_or(|s| s.trim().is_empty()) {
                                req.filename = Some(meta.name);
                            }
                            if req.expected_sha256.as_deref().is_none_or(|s| s.trim().is_empty()) {
                                req.expected_sha256 = meta.sha256_checksum;
                            }
                        }
                    }
                }
            }
        }

        let parsed_url = Url::parse(req.url.trim())
            .context("請輸入有效的 http:// 或 https:// 下載連結")?;
        let domain = parsed_url.host_str().unwrap_or("unknown").to_string();

        // Non-blocking fast path: insert task immediately (< 5ms) so UI shows it right away;
        // actual HTTP probe runs asynchronously in coordinator Step 1.
        let settings = self.deps.settings.read().clone();
        let configured_max = req
            .max_connections
            .unwrap_or(settings.default_max_connections)
            .clamp(MIN_CONNECTIONS, MAX_CONNECTIONS);

        let url_fallback_name = parsed_url
            .path_segments()
            .and_then(|mut s| s.next_back())
            .filter(|s| !s.is_empty())
            .map(|seg| {
                percent_encoding::percent_decode_str(seg)
                    .decode_utf8_lossy()
                    .to_string()
            })
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "download.bin".to_string());

        let raw_filename = req
            .filename
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.to_string())
            .unwrap_or(url_fallback_name);
        let filename = sanitize_windows_filename(&raw_filename);
        let category = req
            .category
            .unwrap_or_else(|| Category::from_filename(&filename));

        let matched_rule = match_auto_route_rule_full(&settings.route_rules, &domain, &filename);
        let save_dir = match req.save_dir.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(custom) => custom.to_string(),
            None => {
                if let Some(rule) = matched_rule {
                    rule.target_dir.trim().to_string()
                } else {
                    let base = Path::new(&settings.default_save_dir);
                    if settings.auto_categorize {
                        base.join(category.subfolder_name())
                            .to_string_lossy()
                            .to_string()
                    } else {
                        settings.default_save_dir.clone()
                    }
                }
            }
        };
        let auto_upload = resolve_auto_upload_target(
            req.auto_upload,
            matched_rule.and_then(|r| r.auto_upload.clone()),
            settings.auto_upload_target.clone(),
        );

        let existing_names: Vec<String> = self
            .tasks
            .read()
            .iter()
            .filter_map(|t| {
                let m = t.meta.read();
                if m.save_dir.eq_ignore_ascii_case(&save_dir) {
                    Some(m.filename.clone())
                } else {
                    None
                }
            })
            .collect();
        let filename = resolve_duplicate_filename_in_dir(
            Path::new(&save_dir),
            &filename,
            settings.duplicate_action,
            &existing_names,
        )?;

        let start_now = req.start_immediately.unwrap_or(true);
        let id = uuid::Uuid::new_v4().to_string();

        let task_model = DownloadTask {
            id: id.clone(),
            url: req.url.trim().to_string(),
            final_url: req.url.trim().to_string(),
            domain,
            filename,
            save_dir,
            category,
            total_bytes: 0,
            downloaded_bytes: 0,
            speed_bps: 0,
            eta_seconds: None,
            status: if start_now {
                TaskStatus::Queued
            } else {
                TaskStatus::Paused
            },
            supports_range: false,
            sparse_allocated: false,
            etag: None,
            last_modified: None,
            mime_type: None,
            configured_max_connections: configured_max,
            effective_max_connections: configured_max,
            active_connections: 0,
            force_max_connections: req.force_max_connections,
            speed_limit_bps: req.speed_limit_bps,
            headers: req.headers,
            expected_sha256: req.expected_sha256.filter(|s| !s.trim().is_empty()),
            computed_sha256: None,
            sha256_verified: None,
            anti_ban_triggered: false,
            anti_ban_note: None,
            dynamic_splits_count: 0,
            error_message: None,
            created_at_ms: now_ms(),
            completed_at_ms: None,
            segments: Vec::new(),
            media_options: None,
            auto_upload_status: auto_upload.as_ref().map(|_| "pending".to_string()),
            auto_upload_note: auto_upload
                .as_ref()
                .map(|t| format!("完成後將上傳：{}", describe_auto_upload_target(t))),
            auto_upload,
        };

        self.deps.storage.upsert_task_with_segments(&task_model)?;
        let managed = ManagedTask::from_model(task_model.clone());
        self.tasks.write().insert(0, managed);
        self.mark_dirty();

        if start_now {
            self.deps.scheduler_notify.notify_one();
        }

        Ok(task_model)
    }

    pub async fn batch_add_tasks(&self, reqs: Vec<AddTaskRequest>) -> Result<Vec<DownloadTask>> {
        let mut created = Vec::with_capacity(reqs.len());
        for req in reqs {
            if req.url.trim().is_empty() {
                continue;
            }
            if let Ok(task) = self.add_task(req).await {
                created.push(task);
            }
        }
        Ok(created)
    }

    pub async fn get_media_tools_status(&self) -> MediaToolsStatus {
        crate::media::get_media_tools_status(&self.bin_dir()).await
    }

    pub async fn install_media_tools(&self) -> Result<MediaToolsStatus> {
        crate::media::install_or_update_media_tools(
            &self.deps.client,
            &self.bin_dir(),
            self.media_install_progress.clone(),
        )
        .await
    }

    pub fn get_media_install_progress(&self) -> MediaInstallProgress {
        self.media_install_progress.read().clone()
    }

    pub async fn probe_media(
        &self,
        url: String,
        headers: HashMap<String, String>,
    ) -> Result<MediaProbeResult> {
        let (cookie_browser, cookie_file) = {
            let st = self.deps.settings.read();
            (st.cookie_browser.clone(), st.cookie_file.clone())
        };
        let cb_opt = if cookie_browser.trim().is_empty() {
            None
        } else {
            Some(cookie_browser.as_str())
        };
        let cf_opt = if cookie_file.trim().is_empty() {
            None
        } else {
            Some(cookie_file.as_str())
        };
        crate::media::probe_media(&self.bin_dir(), &url, &headers, cb_opt, cf_opt).await
    }

    pub async fn add_media_task(&self, req: MediaTaskRequest) -> Result<DownloadTask> {
        let normalized_url = crate::media::normalize_media_url(&req.url);
        let parsed_url = Url::parse(&normalized_url)
            .context("請輸入有效的 http:// 或 https:// 影音平台連結")?;
        let domain = parsed_url.host_str().unwrap_or("media").to_string();
        let settings = self.deps.settings.read().clone();

        let ext = if req.audio_only {
            req.audio_format.as_deref().unwrap_or("mp3")
        } else {
            req.merge_output_format.as_deref().unwrap_or("mp4")
        };

        let raw_title = req
            .title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("FluxGet_Media");
        let sanitized_stem = sanitize_windows_filename(raw_title);
        let filename = if sanitized_stem.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
            sanitized_stem
        } else {
            format!("{sanitized_stem}.{ext}")
        };
        let category = if req.audio_only {
            Category::Audio
        } else {
            Category::Video
        };

        let matched_rule = match_auto_route_rule_full(&settings.route_rules, &domain, &filename);
        let save_dir = match req.save_dir.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(custom) => custom.to_string(),
            None => {
                if let Some(rule) = matched_rule {
                    rule.target_dir.trim().to_string()
                } else {
                    let base = Path::new(&settings.default_save_dir);
                    if settings.auto_categorize {
                        base.join(category.subfolder_name())
                            .to_string_lossy()
                            .to_string()
                    } else {
                        settings.default_save_dir.clone()
                    }
                }
            }
        };
        let auto_upload = resolve_auto_upload_target(
            req.auto_upload,
            matched_rule.and_then(|r| r.auto_upload.clone()),
            settings.auto_upload_target.clone(),
        );

        let existing_names: Vec<String> = self
            .tasks
            .read()
            .iter()
            .filter_map(|t| {
                let m = t.meta.read();
                if m.save_dir.eq_ignore_ascii_case(&save_dir) {
                    Some(m.filename.clone())
                } else {
                    None
                }
            })
            .collect();
        let filename = resolve_duplicate_filename_in_dir(
            Path::new(&save_dir),
            &filename,
            settings.duplicate_action,
            &existing_names,
        )?;

        let start_now = req.start_immediately.unwrap_or(true);
        let id = uuid::Uuid::new_v4().to_string();
        let media_options = MediaTaskOptions {
            format_selector: req.format_selector,
            audio_only: req.audio_only,
            audio_format: req.audio_format,
            merge_output_format: req.merge_output_format,
            embed_subtitles: req.embed_subtitles,
            subtitle_langs: req.subtitle_langs,
            extractor: req.extractor,
            thumbnail: req.thumbnail,
        };

        let task_model = DownloadTask {
            id,
            url: normalized_url.clone(),
            final_url: normalized_url,
            domain,
            filename,
            save_dir,
            category,
            total_bytes: 0,
            downloaded_bytes: 0,
            speed_bps: 0,
            eta_seconds: None,
            status: if start_now {
                TaskStatus::Queued
            } else {
                TaskStatus::Paused
            },
            supports_range: true,
            sparse_allocated: false,
            etag: None,
            last_modified: None,
            mime_type: Some(if req.audio_only { "audio/mpeg" } else { "video/mp4" }.to_string()),
            configured_max_connections: 8,
            effective_max_connections: 8,
            active_connections: 0,
            force_max_connections: false,
            speed_limit_bps: req.speed_limit_bps,
            headers: req.headers,
            expected_sha256: None,
            computed_sha256: None,
            sha256_verified: None,
            anti_ban_triggered: false,
            anti_ban_note: None,
            dynamic_splits_count: 0,
            error_message: None,
            created_at_ms: now_ms(),
            completed_at_ms: None,
            segments: Vec::new(),
            media_options: Some(media_options),
            auto_upload_status: auto_upload.as_ref().map(|_| "pending".to_string()),
            auto_upload_note: auto_upload
                .as_ref()
                .map(|t| format!("完成後將上傳：{}", describe_auto_upload_target(t))),
            auto_upload,
        };

        self.deps.storage.upsert_task_with_segments(&task_model)?;
        let managed = ManagedTask::from_model(task_model.clone());
        self.tasks.write().insert(0, managed);
        self.mark_dirty();

        if start_now {
            self.deps.scheduler_notify.notify_one();
        }

        Ok(task_model)
    }

    pub fn update_task_url(
        &self,
        task_id: &str,
        new_url: String,
        headers: Option<HashMap<String, String>>,
    ) -> Result<DownloadTask> {
        let trimmed = new_url.trim();
        let parsed_url = Url::parse(trimmed).context("請輸入有效的 http:// 或 https:// 下載連結")?;
        let domain = parsed_url.host_str().unwrap_or("unknown").to_string();
        let task = self.find_task(task_id)?;

        let snap = {
            let mut m = task.meta.write();
            if m.domain != domain {
                m.etag = None;
                m.last_modified = None;
            }
            m.url = trimmed.to_string();
            m.final_url = trimmed.to_string();
            m.domain = domain;
            m.error_message = None;
            if let Some(hdrs) = headers {
                for (k, v) in hdrs {
                    if v.trim().is_empty() {
                        m.headers.remove(&k);
                    } else {
                        m.headers.insert(k, v);
                    }
                }
            }
            m.clone()
        };

        task.push_log(
            LogLevel::Info,
            "Engine",
            format!("已更新下載連結為 {}，保留原有斷點偏移量", snap.url),
        );
        self.deps.storage.upsert_task_with_segments(&snap)?;
        self.mark_dirty();
        Ok(snap)
    }

    pub fn get_task_file_path(&self, task_id: &str) -> Result<(PathBuf, PathBuf)> {
        let task = self.find_task(task_id)?;
        let m = task.meta.read();
        let dir = PathBuf::from(&m.save_dir);
        let full = dir.join(&m.filename);
        Ok((dir, full))
    }

    pub fn list_tasks(&self) -> Vec<DownloadTask> {
        self.tasks
            .read()
            .iter()
            .map(|t| t.meta.read().clone())
            .collect()
    }

    pub fn pause_task(&self, task_id: &str) -> Result<()> {
        let task = self.find_task(task_id)?;
        {
            let mut m = task.meta.write();
            if matches!(
                m.status,
                TaskStatus::Queued | TaskStatus::Downloading | TaskStatus::Probing
            ) {
                m.status = TaskStatus::Paused;
                m.speed_bps = 0;
            }
        }
        task.request_stop();
        let snap = task.meta.read().clone();
        self.deps.storage.upsert_task_with_segments(&snap)?;
        self.mark_dirty();
        self.deps.scheduler_notify.notify_one();
        Ok(())
    }

    pub fn resume_task(&self, task_id: &str) -> Result<()> {
        let task = self.find_task(task_id)?;
        {
            let mut m = task.meta.write();
            if matches!(m.status, TaskStatus::Paused | TaskStatus::Error) {
                m.status = TaskStatus::Queued;
                m.error_message = None;
            }
        }
        task.anti_ban_triggered
            .store(false, std::sync::atomic::Ordering::Release);
        let snap = task.meta.read().clone();
        self.deps.storage.upsert_task_with_segments(&snap)?;
        self.mark_dirty();
        self.deps.scheduler_notify.notify_one();
        Ok(())
    }

    pub fn pause_all(&self) -> Result<()> {
        let ids: Vec<String> = self
            .tasks
            .read()
            .iter()
            .filter_map(|t| {
                let m = t.meta.read();
                if matches!(
                    m.status,
                    TaskStatus::Downloading | TaskStatus::Queued | TaskStatus::Probing
                ) {
                    Some(m.id.clone())
                } else {
                    None
                }
            })
            .collect();
        for id in ids {
            let _ = self.pause_task(&id);
        }
        Ok(())
    }

    pub fn resume_all(&self) -> Result<()> {
        let ids: Vec<String> = self
            .tasks
            .read()
            .iter()
            .filter_map(|t| {
                let m = t.meta.read();
                if matches!(m.status, TaskStatus::Paused | TaskStatus::Error) {
                    Some(m.id.clone())
                } else {
                    None
                }
            })
            .collect();
        for id in ids {
            let _ = self.resume_task(&id);
        }
        Ok(())
    }

    pub fn update_task_tuning(&self, task_id: &str, update: TaskTuningUpdate) -> Result<DownloadTask> {
        let task = self.find_task(task_id)?;
        let smart_quota = self.deps.settings.read().smart_size_quota;
        task.apply_tuning(update, smart_quota);
        let snap = task.meta.read().clone();
        self.deps.storage.upsert_task_with_segments(&snap)?;
        self.mark_dirty();
        Ok(snap)
    }

    pub fn delete_task(&self, task_id: &str, delete_files: bool) -> Result<()> {
        let removed = {
            let mut list = self.tasks.write();
            let pos = list.iter().position(|t| t.meta.read().id == task_id);
            pos.map(|idx| list.remove(idx))
        };

        if let Some(task) = removed {
            task.removed.store(true, Ordering::Release);
            task.request_stop();
            let m = task.meta.read().clone();
            let part_path = Path::new(&m.save_dir).join(format!("{}.fluxpart", m.filename));
            let _ = std::fs::remove_file(part_path);
            if delete_files {
                let final_path = Path::new(&m.save_dir).join(&m.filename);
                let _ = std::fs::remove_file(&final_path);
                let _ = std::fs::remove_file(Path::new(&m.save_dir).join(format!("{}.part", m.filename)));
            }
        }

        self.deps.storage.delete_task(task_id)?;
        self.mark_dirty();
        self.deps.scheduler_notify.notify_one();
        Ok(())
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
            protect_auto_upload_target(target);
        }
        for rule in &mut next.route_rules {
            if let Some(ref mut target) = rule.auto_upload {
                protect_auto_upload_target(target);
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

    fn update_task_auto_upload_state(
        &self,
        task: &Arc<ManagedTask>,
        status: Option<&str>,
        note: Option<String>,
    ) {
        let snap = {
            let mut m = task.meta.write();
            m.auto_upload_status = status.map(str::to_string);
            m.auto_upload_note = note;
            m.clone()
        };
        let _ = self.deps.storage.upsert_task_with_segments(&snap);
        self.mark_dirty();
    }

    #[cfg(test)]
    pub async fn test_run_auto_upload_for_task(&self, task_id: &str, full_path: &Path) {
        let managed = self
            .tasks
            .read()
            .iter()
            .find(|t| t.meta.read().id == task_id)
            .cloned();
        if let Some(task) = managed {
            self.run_auto_upload_backup(&task, full_path).await;
        }
    }

    /// Executes post-download backup/cloud upload (WebDAV / Rclone Google Drive / Google Drive API / SMB).
    /// Removes the temporary local file ONLY after verified upload success AND when `delete_local_after_upload` is enabled.
    pub async fn run_auto_upload_backup(&self, task: &Arc<ManagedTask>, full_path: &Path) {
        let (target_opt, filename) = {
            let m = task.meta.read();
            (m.auto_upload.clone(), m.filename.clone())
        };
        let Some(target) = target_opt else {
            return;
        };
        let kind = target.kind.trim().to_ascii_lowercase();
        if kind.is_empty() || kind == "none" {
            return;
        }
        if !full_path.exists() {
            let msg = format!("跳過自動上傳：找不到本機檔案 {}", full_path.display());
            task.push_log(LogLevel::Warn, "AutoBackup", msg.clone());
            self.update_task_auto_upload_state(task, Some("failed"), Some(msg));
            return;
        }

        let dest_desc = describe_auto_upload_target(&target);
        self.update_task_auto_upload_state(
            task,
            Some("uploading"),
            Some(format!("正在上傳至 {dest_desc}...")),
        );

        let task_id_for_rec = task.meta.read().id.clone();
        let file_bytes = std::fs::metadata(full_path).map(|m| m.len()).unwrap_or(0);
        let remote_dir_disp = if kind == "smb" {
            target.smb_path.trim().to_string()
        } else if target.remote_dir.trim().is_empty() {
            "/".to_string()
        } else {
            target.remote_dir.trim().to_string()
        };
        let mut upload_rec = UploadRecord {
            id: uuid::Uuid::new_v4().to_string(),
            source_kind: "auto".to_string(),
            target_kind: kind.clone(),
            profile_id: target.profile_id.clone(),
            target_label: dest_desc.clone(),
            remote_dir: remote_dir_disp,
            local_path: full_path.to_string_lossy().to_string(),
            filename: filename.clone(),
            total_bytes: file_bytes,
            uploaded_bytes: 0,
            status: "uploading".to_string(),
            error_message: None,
            created_at_ms: now_ms(),
            completed_at_ms: None,
            task_id: Some(task_id_for_rec),
        };
        self.upsert_upload_record(upload_rec.clone());

        let outcome: std::result::Result<String, String> = match kind.as_str() {
            "webdav" => {
                let profile_id = target.profile_id.trim();
                if profile_id.is_empty() {
                    Err("跳過 WebDAV 自動上傳：未指定設定檔".to_string())
                } else {
                    let wake_err = if profile_id.starts_with("rclone-gdrive-") && !self.rclone.status().running {
                        self.rclone
                            .start_bridges()
                            .await
                            .err()
                            .map(|e| format!("自動喚醒 Rclone Google Drive 橋接失敗：{e}"))
                    } else {
                        None
                    };
                    if let Some(e) = wake_err {
                        Err(e)
                    } else {
                        match crate::webdav::find_profile(&self.data_dir, profile_id) {
                            Ok(profile) => {
                                match crate::webdav::upload_file_with_progress(
                                    &profile,
                                    target.remote_dir.trim(),
                                    full_path,
                                    None,
                                    Some(self.webdav_upload_progress.clone()),
                                )
                                .await
                                {
                                    Ok(remote_url) => {
                                        task.push_log(
                                            LogLevel::Info,
                                            "AutoBackup",
                                            format!("遠端目標網址：{remote_url}"),
                                        );
                                        Ok(format!("已上傳至 {dest_desc}"))
                                    }
                                    Err(e) => Err(format!("WebDAV 自動上傳失敗：{e}")),
                                }
                            }
                            Err(e) => Err(format!("找不到 WebDAV 設定檔 ({profile_id})：{e}")),
                        }
                    }
                }
            }
            "gdrive" => {
                let proxy = self.platform_info().system_proxy;
                match crate::gdrive::resolve_gdrive_folder_spec(
                    &self.data_dir,
                    Some(target.remote_dir.trim()),
                    proxy.as_deref(),
                )
                .await
                {
                    Ok(resolved_folder) => {
                        match crate::gdrive::upload_file_to_gdrive(
                            &self.data_dir,
                            full_path,
                            &filename,
                            resolved_folder.as_deref(),
                            proxy.as_deref(),
                        )
                        .await
                        {
                            Ok(item) => Ok(format!("已上傳至 {dest_desc}（{}）", item.name)),
                            Err(e) => Err(format!("Google Drive 自動上傳失敗：{e}")),
                        }
                    }
                    Err(e) => Err(format!("解析/建立 Google Drive 目標資料夾失敗：{e}")),
                }
            }
            "smb" => {
                let fp = full_path.to_path_buf();
                let fname = filename.clone();
                let profile_opt = if !target.profile_id.trim().is_empty() {
                    let pid = target.profile_id.trim();
                    self.deps
                        .settings
                        .read()
                        .smb_profiles
                        .iter()
                        .find(|p| p.id == pid)
                        .cloned()
                } else {
                    None
                };
                let (dest, user, pass_raw) = if let Some(prof) = profile_opt {
                    let raw_sub = target.smb_path.trim();
                    let dest_resolved = if raw_sub.is_empty() {
                        prof.path.clone()
                    } else if raw_sub.starts_with("\\\\") || raw_sub.contains(':') {
                        raw_sub.to_string()
                    } else {
                        PathBuf::from(&prof.path)
                            .join(raw_sub.trim_start_matches(['\\', '/']))
                            .to_string_lossy()
                            .to_string()
                    };
                    let u = if target.smb_username.trim().is_empty() {
                        prof.username
                    } else {
                        target.smb_username.clone()
                    };
                    let p = if target.smb_password.is_empty() {
                        prof.password
                    } else {
                        target.smb_password.clone()
                    };
                    (dest_resolved, u, p)
                } else {
                    (
                        target.smb_path.clone(),
                        target.smb_username.clone(),
                        target.smb_password.clone(),
                    )
                };
                let pass = crate::platform::dpapi_unprotect_string(&pass_raw);
                match tokio::task::spawn_blocking(move || {
                    crate::platform::copy_file_to_smb(&fp, &dest, &fname, &user, &pass)
                })
                .await
                {
                    Ok(Ok(dest_file)) => {
                        Ok(format!("已上傳至 SMB：{}", dest_file.display()))
                    }
                    Ok(Err(e)) => Err(format!("SMB 自動上傳失敗：{e}")),
                    Err(e) => Err(format!("SMB 自動上傳背景執行異常：{e}")),
                }
            }
            other => Err(format!("未知的自動上傳目標類型：{other}")),
        };

        match outcome {
            Ok(mut ok_note) => {
                if target.delete_local_after_upload {
                    match tokio::fs::remove_file(full_path).await {
                        Ok(()) => {
                            ok_note.push_str("（已自動清除本機暫存檔）");
                            task.push_log(LogLevel::Success, "AutoBackup", ok_note.clone());
                        }
                        Err(e) => {
                            ok_note.push_str(&format!("（已上傳，移除本機暫存檔失敗：{e}）"));
                            task.push_log(LogLevel::Warn, "AutoBackup", ok_note.clone());
                        }
                    }
                } else {
                    ok_note.push_str("（已保留本機副本）");
                    task.push_log(LogLevel::Success, "AutoBackup", ok_note.clone());
                }
                self.update_task_auto_upload_state(task, Some("done"), Some(ok_note));
                upload_rec.status = "completed".to_string();
                upload_rec.uploaded_bytes = upload_rec.total_bytes;
                upload_rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(upload_rec);
            }
            Err(mut err_msg) => {
                err_msg.push_str("（已保留本機檔案於原儲存目錄）");
                task.push_log(LogLevel::Warn, "AutoBackup", err_msg.clone());
                self.update_task_auto_upload_state(task, Some("failed"), Some(err_msg.clone()));
                upload_rec.status = "failed".to_string();
                upload_rec.error_message = Some(err_msg);
                upload_rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(upload_rec);
            }
        }
    }

    pub fn prune_completed_tasks(&self, retention_days: u32) -> usize {
        if retention_days == 0 {
            return 0;
        }
        let cutoff_ms = now_ms().saturating_sub((retention_days as u64).saturating_mul(86_400_000));
        let mut removed_ids = Vec::new();
        {
            let mut list = self.tasks.write();
            list.retain(|t| {
                let m = t.meta.read();
                let ts = m.completed_at_ms.unwrap_or(m.created_at_ms);
                if m.status == TaskStatus::Completed && ts < cutoff_ms {
                    removed_ids.push(m.id.clone());
                    false
                } else {
                    true
                }
            });
        }
        let count = removed_ids.len();
        for id in removed_ids {
            let _ = self.deps.storage.delete_task(&id);
        }
        if count > 0 {
            self.mark_dirty();
        }
        count
    }

    pub fn set_global_speed_limit(&self, bps: u64) -> Result<EngineSettings> {
        let mut s = self.get_settings();
        s.global_speed_limit_bps = bps;
        self.update_settings(s)
    }

    pub async fn grab_site_links(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
        password: Option<&str>,
        max_depth: Option<u8>,
    ) -> Result<SiteGrabResult> {
        let proxy = self.platform_info().system_proxy;
        grab_page_links(url, headers, password, max_depth.unwrap_or(1), proxy.as_deref()).await
    }

    pub fn gdrive_status(&self) -> GdriveStatus {
        gdrive::get_status(&self.data_dir)
    }

    pub async fn gdrive_login(
        &self,
        client_id: &str,
        client_secret: Option<String>,
    ) -> Result<GdriveStatus> {
        let proxy = self.platform_info().system_proxy;
        gdrive::start_oauth_pkce_login(&self.data_dir, client_id, client_secret, proxy.as_deref())
            .await
    }

    pub fn gdrive_logout(&self) -> Result<GdriveStatus> {
        gdrive::clear_session(&self.data_dir)?;
        Ok(gdrive::get_status(&self.data_dir))
    }

    pub async fn gdrive_list_files(
        &self,
        folder_id: Option<&str>,
        search: Option<&str>,
    ) -> Result<Vec<GdriveFileItem>> {
        let proxy = self.platform_info().system_proxy;
        gdrive::list_gdrive_files(&self.data_dir, folder_id, search, proxy.as_deref()).await
    }

    pub async fn gdrive_download_file(
        &self,
        file_id: &str,
        max_connections: Option<u8>,
        save_dir: Option<String>,
    ) -> Result<DownloadTask> {
        let proxy = self.platform_info().system_proxy;
        let token = gdrive::ensure_fresh_access_token(&self.data_dir, proxy.as_deref()).await?;
        let meta = gdrive::get_gdrive_file_meta(&self.data_dir, file_id, proxy.as_deref()).await?;
        if meta.is_folder {
            anyhow::bail!("請先進入資料夾後選取檔案下載");
        }
        let mut headers = HashMap::new();
        headers.insert("Authorization".to_string(), format!("Bearer {token}"));

        self.add_task(AddTaskRequest {
            url: format!(
                "https://www.googleapis.com/drive/v3/files/{file_id}?alt=media&supportsAllDrives=true"
            ),
            filename: Some(meta.name),
            save_dir,
            category: None,
            max_connections,
            force_max_connections: false,
            speed_limit_bps: 0,
            headers,
            expected_sha256: meta.sha256_checksum,
            start_immediately: Some(true),
            auto_upload: None,
        })
        .await
    }

    pub async fn gdrive_upload_task(
        &self,
        task_id: &str,
        folder_id: Option<&str>,
    ) -> Result<GdriveFileItem> {
        let (local_path, filename) = {
            let task = self.find_task(task_id)?;
            let meta = task.meta.read();
            if meta.status != TaskStatus::Completed {
                anyhow::bail!("僅支援將已完成下載的檔案備份上傳至 Google Drive");
            }
            (
                std::path::PathBuf::from(&meta.save_dir).join(&meta.filename),
                meta.filename.clone(),
            )
        };
        let proxy = self.platform_info().system_proxy;
        let file_bytes = std::fs::metadata(&local_path).map(|m| m.len()).unwrap_or(0);
        let mut rec = UploadRecord {
            id: uuid::Uuid::new_v4().to_string(),
            source_kind: "manual".to_string(),
            target_kind: "gdrive".to_string(),
            profile_id: String::new(),
            target_label: "Google Drive API".to_string(),
            remote_dir: folder_id.unwrap_or("root").to_string(),
            local_path: local_path.to_string_lossy().to_string(),
            filename: filename.clone(),
            total_bytes: file_bytes,
            uploaded_bytes: 0,
            status: "uploading".to_string(),
            error_message: None,
            created_at_ms: now_ms(),
            completed_at_ms: None,
            task_id: Some(task_id.to_string()),
        };
        self.upsert_upload_record(rec.clone());
        match gdrive::upload_file_to_gdrive(&self.data_dir, &local_path, &filename, folder_id, proxy.as_deref()).await {
            Ok(item) => {
                rec.status = "completed".to_string();
                rec.uploaded_bytes = rec.total_bytes;
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                Ok(item)
            }
            Err(e) => {
                rec.status = "failed".to_string();
                rec.error_message = Some(e.to_string());
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                Err(e)
            }
        }
    }

    pub async fn compute_task_hashes(&self, task_id: &str) -> Result<FileHashesResult> {
        let full_path = {
            let task = self.find_task(task_id)?;
            let meta = task.meta.read();
            std::path::PathBuf::from(&meta.save_dir).join(&meta.filename)
        };
        tokio::task::spawn_blocking(move || compute_file_hashes(&full_path))
            .await
            .context("計算檔案雜湊發生錯誤")?
    }

    pub async fn bt_probe(
        &self,
        source: String,
        torrent_base64: Option<String>,
    ) -> Result<TorrentProbeResult> {
        self.bt.probe_torrent(source, torrent_base64).await
    }

    pub async fn bt_add(&self, req: AddTorrentRequest) -> Result<TorrentTaskSnapshot> {
        self.bt.add_torrent(req).await
    }

    pub async fn bt_list(&self) -> Vec<TorrentTaskSnapshot> {
        self.bt.list_torrents().await
    }

    pub async fn bt_pause(&self, id: usize) -> Result<()> {
        self.bt.pause_torrent(id).await
    }

    pub async fn bt_resume(&self, id: usize) -> Result<()> {
        self.bt.resume_torrent(id).await
    }

    pub async fn bt_delete(&self, id: usize, delete_files: bool) -> Result<()> {
        self.bt.delete_torrent(id, delete_files).await
    }

    pub async fn bt_update_files(&self, id: usize, only_files: Vec<usize>) -> Result<()> {
        self.bt.update_torrent_files(id, only_files).await
    }

    pub fn bt_get_settings(&self) -> BtSettings {
        self.bt.get_settings()
    }

    pub async fn bt_update_settings(&self, next: BtSettings) -> Result<BtSettings> {
        self.bt.update_settings(next).await
    }

    pub fn bt_get_save_dir(&self, id: usize) -> Option<PathBuf> {
        self.bt.get_torrent_save_dir(id)
    }

    pub fn bt_has_active(&self) -> bool {
        self.bt.has_active_torrents_sync()
    }

    pub fn webdav_list_profiles(&self) -> Vec<crate::webdav::WebDavProfile> {
        crate::webdav::load_profiles(&self.data_dir)
    }

    pub fn webdav_save_profile(
        &self,
        profile: crate::webdav::WebDavProfile,
    ) -> Result<crate::webdav::WebDavProfile> {
        crate::webdav::upsert_profile(&self.data_dir, profile)
    }

    pub fn webdav_delete_profile(&self, profile_id: &str) -> Result<()> {
        crate::webdav::delete_profile(&self.data_dir, profile_id)
    }

    pub async fn webdav_test_connection(
        &self,
        profile: crate::webdav::WebDavProfile,
    ) -> Result<String> {
        crate::webdav::test_connection(&profile).await
    }

    pub async fn webdav_list_dir(
        &self,
        profile_id: &str,
        rel_path: &str,
    ) -> Result<Vec<crate::webdav::WebDavEntry>> {
        if profile_id.starts_with("rclone-gdrive-") && !self.rclone.status().running {
            self.rclone.start_bridges().await?;
        }
        let profile = crate::webdav::find_profile(&self.data_dir, profile_id)?;
        crate::webdav::list_directory(&profile, rel_path).await
    }

    pub async fn webdav_download_file(
        &self,
        profile_id: &str,
        rel_path: &str,
        filename: Option<String>,
        save_dir: Option<String>,
    ) -> Result<DownloadTask> {
        if profile_id.starts_with("rclone-gdrive-") && !self.rclone.status().running {
            self.rclone.start_bridges().await?;
        }
        let profile = crate::webdav::find_profile(&self.data_dir, profile_id)?;
        let url = crate::webdav::join_webdav_url(&profile.base_url, rel_path)?;
        let mut headers = HashMap::new();
        if let Some(auth) =
            crate::webdav::basic_auth_header(&profile.username, &profile.password)
        {
            headers.insert("Authorization".to_string(), auth);
        }
        if profile.allow_insecure_tls {
            headers.insert("X-FluxGet-Insecure-Tls".to_string(), "1".to_string());
        }

        let derived_name = filename.filter(|s| !s.trim().is_empty()).or_else(|| {
            rel_path
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
        });

        self.add_task(AddTaskRequest {
            url,
            filename: derived_name,
            save_dir,
            category: None,
            max_connections: None,
            force_max_connections: false,
            speed_limit_bps: 0,
            headers,
            expected_sha256: None,
            start_immediately: Some(true),
            auto_upload: None,
        })
        .await
    }

    pub async fn webdav_upload_task(
        &self,
        profile_id: &str,
        task_id: &str,
        remote_dir: &str,
    ) -> Result<String> {
        let profile = crate::webdav::find_profile(&self.data_dir, profile_id)?;
        let (status, dir_path, full_path) = {
            let task = self.find_task(task_id)?;
            let meta = task.meta.read();
            let dir = PathBuf::from(&meta.save_dir);
            let full = dir.join(&meta.filename);
            (meta.status, dir, full)
        };
        if status != TaskStatus::Completed {
            anyhow::bail!("僅支援將已完成下載的檔案上傳至 WebDAV");
        }

        let target_local = if full_path.is_file() {
            full_path
        } else {
            let mut alt = None;
            if let Some(stem) = full_path.file_stem().and_then(|s| s.to_str()) {
                for ext in ["mp4", "mkv", "webm", "m4a", "mp3", "flv", "mov"] {
                    let cand = dir_path.join(format!("{stem}.{ext}"));
                    if cand.is_file() {
                        alt = Some(cand);
                        break;
                    }
                }
            }
            alt.ok_or_else(|| anyhow::anyhow!("找不到本機已完成檔案：{}", full_path.display()))?
        };

        let file_bytes = std::fs::metadata(&target_local).map(|m| m.len()).unwrap_or(0);
        let fname = target_local
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .to_string();
        let mut rec = UploadRecord {
            id: uuid::Uuid::new_v4().to_string(),
            source_kind: "manual".to_string(),
            target_kind: "webdav".to_string(),
            profile_id: profile_id.to_string(),
            target_label: profile.name.clone(),
            remote_dir: if remote_dir.trim().is_empty() { "/".to_string() } else { remote_dir.trim().to_string() },
            local_path: target_local.to_string_lossy().to_string(),
            filename: fname,
            total_bytes: file_bytes,
            uploaded_bytes: 0,
            status: "uploading".to_string(),
            error_message: None,
            created_at_ms: now_ms(),
            completed_at_ms: None,
            task_id: Some(task_id.to_string()),
        };
        self.upsert_upload_record(rec.clone());
        match crate::webdav::upload_file_with_progress(
            &profile,
            remote_dir,
            &target_local,
            None,
            Some(self.webdav_upload_progress.clone()),
        )
        .await
        {
            Ok(url) => {
                rec.status = "completed".to_string();
                rec.uploaded_bytes = rec.total_bytes;
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                Ok(url)
            }
            Err(e) => {
                rec.status = "failed".to_string();
                rec.error_message = Some(e.to_string());
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                Err(e)
            }
        }
    }

    pub async fn webdav_upload_paths(
        &self,
        profile_id: &str,
        remote_dir: &str,
        local_paths: Vec<String>,
        concurrency: usize,
        overwrite: bool,
    ) -> Result<BatchUploadResult> {
        if profile_id.starts_with("rclone-gdrive-") && !self.rclone.status().running {
            let _ = self.rclone.start_bridges().await;
        }
        let profile = crate::webdav::find_profile(&self.data_dir, profile_id)?;
        let (disp_name, total_sz) = summarize_local_paths(&local_paths);
        let mut rec = UploadRecord {
            id: uuid::Uuid::new_v4().to_string(),
            source_kind: "manual".to_string(),
            target_kind: "webdav".to_string(),
            profile_id: profile_id.to_string(),
            target_label: profile.name.clone(),
            remote_dir: if remote_dir.trim().is_empty() { "/".to_string() } else { remote_dir.trim().to_string() },
            local_path: local_paths.join("|"),
            filename: disp_name,
            total_bytes: total_sz,
            uploaded_bytes: 0,
            status: "uploading".to_string(),
            error_message: None,
            created_at_ms: now_ms(),
            completed_at_ms: None,
            task_id: None,
        };
        self.upsert_upload_record(rec.clone());
        match crate::webdav::upload_paths_concurrent(
            &profile,
            remote_dir,
            &local_paths,
            concurrency,
            overwrite,
            Some(self.webdav_upload_progress.clone()),
        )
        .await
        {
            Ok(res) => {
                rec.status = if res.failed > 0 && res.uploaded == 0 {
                    "failed".to_string()
                } else {
                    "completed".to_string()
                };
                rec.uploaded_bytes = rec.total_bytes;
                if res.failed > 0 {
                    rec.error_message = res.errors.first().cloned().or_else(|| {
                        Some(format!("部分失敗：成功 {}、失敗 {}", res.uploaded, res.failed))
                    });
                }
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                Ok(res)
            }
            Err(e) => {
                rec.status = "failed".to_string();
                rec.error_message = Some(e.to_string());
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                Err(e)
            }
        }
    }

    pub async fn gdrive_upload_paths(
        &self,
        folder_id: Option<String>,
        local_paths: Vec<String>,
        concurrency: usize,
        overwrite: bool,
    ) -> Result<BatchUploadResult> {
        let proxy = self.platform_info().system_proxy;
        let (disp_name, total_sz) = summarize_local_paths(&local_paths);
        let mut rec = UploadRecord {
            id: uuid::Uuid::new_v4().to_string(),
            source_kind: "manual".to_string(),
            target_kind: "gdrive".to_string(),
            profile_id: String::new(),
            target_label: "Google Drive API".to_string(),
            remote_dir: folder_id.clone().unwrap_or_else(|| "root".to_string()),
            local_path: local_paths.join("|"),
            filename: disp_name,
            total_bytes: total_sz,
            uploaded_bytes: 0,
            status: "uploading".to_string(),
            error_message: None,
            created_at_ms: now_ms(),
            completed_at_ms: None,
            task_id: None,
        };
        self.upsert_upload_record(rec.clone());
        match crate::gdrive::upload_paths_to_gdrive(
            &self.data_dir,
            &local_paths,
            folder_id.as_deref(),
            concurrency,
            overwrite,
            Some(self.webdav_upload_progress.clone()),
            proxy.as_deref(),
        )
        .await
        {
            Ok(res) => {
                rec.status = if res.failed > 0 && res.uploaded == 0 {
                    "failed".to_string()
                } else {
                    "completed".to_string()
                };
                rec.uploaded_bytes = rec.total_bytes;
                if res.failed > 0 {
                    rec.error_message = res.errors.first().cloned().or_else(|| {
                        Some(format!("部分失敗：成功 {}、失敗 {}", res.uploaded, res.failed))
                    });
                }
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                Ok(res)
            }
            Err(e) => {
                rec.status = "failed".to_string();
                rec.error_message = Some(e.to_string());
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                Err(e)
            }
        }
    }

    /// Returns connected upload/save destinations for the browser extension hover menu.
    pub fn list_upload_targets(&self) -> serde_json::Value {
        let settings = self.get_settings();
        let mut targets = Vec::new();
        targets.push(serde_json::json!({
            "key": "local",
            "kind": "local",
            "label": "本機預設資料夾",
            "sub": settings.default_save_dir,
            "profileId": "",
            "defaultDir": settings.default_save_dir,
        }));

        let rclone_status = self.rclone.status();
        for p in crate::webdav::load_profiles(&self.data_dir) {
            if p.id.starts_with("rclone-gdrive-") && !rclone_status.authorized {
                continue;
            }
            let (label, sub) = if p.id == crate::rclone::PROFILE_ID_MYDRIVE {
                (
                    "Google 雲端 · 我的雲端硬碟 (Rclone)".to_string(),
                    "免建 GCP · 多線程自動喚醒上傳".to_string(),
                )
            } else if p.id == crate::rclone::PROFILE_ID_SHARED {
                (
                    "Google 雲端 · 共用雲端硬碟 (Rclone)".to_string(),
                    "免建 GCP · 多線程自動喚醒上傳".to_string(),
                )
            } else {
                (format!("WebDAV ({})", p.name), p.base_url.clone())
            };
            targets.push(serde_json::json!({
                "key": format!("webdav:{}", p.id),
                "kind": "webdav",
                "label": label,
                "sub": sub,
                "profileId": p.id,
                "defaultDir": "/",
            }));
        }

        let gd = crate::gdrive::get_status(&self.data_dir);
        if gd.signed_in {
            let acct = gd
                .email
                .clone()
                .or(gd.display_name.clone())
                .unwrap_or_else(|| "已登入 Google 帳號".to_string());
            targets.push(serde_json::json!({
                "key": "gdrive",
                "kind": "gdrive",
                "label": format!("Google Drive API ({acct})"),
                "sub": "即時瀏覽我的雲端硬碟 / 與我共用資料夾",
                "profileId": "",
                "defaultDir": "",
            }));
        }

        let mut smb_paths_seen = std::collections::HashSet::new();
        for s in &settings.smb_profiles {
            if s.path.trim().is_empty() {
                continue;
            }
            smb_paths_seen.insert(s.path.trim().to_ascii_lowercase());
            let name = if s.name.trim().is_empty() {
                s.path.trim()
            } else {
                s.name.trim()
            };
            targets.push(serde_json::json!({
                "key": format!("smb:{}", s.id),
                "kind": "smb",
                "label": format!("SMB ({name})"),
                "sub": s.path,
                "profileId": s.id,
                "defaultDir": s.path,
            }));
        }

        if let Some(ref auto_t) = settings.auto_upload_target {
            if auto_t.kind.eq_ignore_ascii_case("smb") && !auto_t.smb_path.trim().is_empty() {
                let norm = auto_t.smb_path.trim().to_ascii_lowercase();
                if !smb_paths_seen.contains(&norm) {
                    targets.push(serde_json::json!({
                        "key": "smb:default",
                        "kind": "smb",
                        "label": "SMB (全域預設備份)",
                        "sub": auto_t.smb_path,
                        "profileId": "",
                        "defaultDir": auto_t.smb_path,
                    }));
                }
            }
        }

        serde_json::json!({
            "ok": true,
            "defaultSaveDir": settings.default_save_dir,
            "targets": targets,
        })
    }

    /// Browses real subfolders inside a connected target (`local`, `webdav:<id>`, `gdrive`, `smb:<id>` / `smb:default`)
    /// so the browser extension hover menu can let the user pick or create an exact folder.
    pub async fn browse_upload_target(&self, key: &str, path: &str) -> Result<serde_json::Value> {
        let key_trimmed = key.trim();
        let settings = self.get_settings();

        if key_trimmed == "local" {
            let mut cur = if path.trim().is_empty() {
                settings.default_save_dir.clone()
            } else {
                path.trim().to_string()
            };
            if cur.len() == 2 && cur.as_bytes()[1] == b':' {
                cur.push('\\');
            }
            let cur_clone = cur.clone();
            let raw_dirs = tokio::task::spawn_blocking(move || {
                crate::platform::list_dir_subdirs(&cur_clone, "", "")
            })
            .await
            .context("本機資料夾列舉工作異常")??;
            let parent_path = Path::new(&cur)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .filter(|p| !p.is_empty() && p != &cur);
            let folders: Vec<serde_json::Value> = raw_dirs
                .into_iter()
                .map(|(name, full)| serde_json::json!({ "name": name, "path": full }))
                .collect();
            return Ok(serde_json::json!({
                "ok": true,
                "key": key_trimmed,
                "kind": "local",
                "currentPath": cur,
                "currentLabel": cur,
                "parentPath": parent_path,
                "canGoUp": parent_path.is_some(),
                "folders": folders,
            }));
        }

        if let Some(profile_id) = key_trimmed.strip_prefix("webdav:") {
            let pid = profile_id.trim();
            if pid.is_empty() {
                anyhow::bail!("無效的 WebDAV 目標識別碼");
            }
            if pid.starts_with("rclone-gdrive-") && !self.rclone.status().running {
                self.rclone
                    .start_bridges()
                    .await
                    .context("自動喚醒 Rclone Google Drive 橋接失敗")?;
            }
            let profile = crate::webdav::find_profile(&self.data_dir, pid)?;
            let normalized = path.trim().replace('\\', "/");
            let clean_segs: Vec<&str> = normalized
                .split('/')
                .filter(|s| !s.is_empty() && *s != "." && *s != "..")
                .collect();
            let cur = if clean_segs.is_empty() {
                "/".to_string()
            } else {
                format!("/{}", clean_segs.join("/"))
            };
            let entries = crate::webdav::list_directory(&profile, &cur).await?;
            let mut dirs: Vec<_> = entries.into_iter().filter(|e| e.is_dir).collect();
            dirs.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
            let parent_path = if cur == "/" {
                None
            } else if clean_segs.len() <= 1 {
                Some("/".to_string())
            } else {
                Some(format!("/{}", clean_segs[..clean_segs.len() - 1].join("/")))
            };
            let folders: Vec<serde_json::Value> = dirs
                .into_iter()
                .map(|d| serde_json::json!({ "name": d.name, "path": d.path }))
                .collect();
            return Ok(serde_json::json!({
                "ok": true,
                "key": key_trimmed,
                "kind": "webdav",
                "currentPath": cur,
                "currentLabel": cur,
                "parentPath": parent_path,
                "canGoUp": cur != "/",
                "folders": folders,
            }));
        }

        if key_trimmed == "gdrive" {
            let cur_raw = path.trim();
            let cur = if cur_raw.is_empty() || cur_raw == "root" {
                ""
            } else {
                cur_raw
            };
            let proxy = self.platform_info().system_proxy;
            let folder_arg = if cur.is_empty() { None } else { Some(cur) };
            let items = crate::gdrive::list_gdrive_files(
                &self.data_dir,
                folder_arg,
                None,
                proxy.as_deref(),
            )
            .await?;
            let mut folders: Vec<serde_json::Value> = Vec::new();
            if cur.is_empty() {
                folders.push(serde_json::json!({
                    "name": "與我共用的項目 (Shared with me)",
                    "path": "sharedWithMe",
                }));
            }
            let mut sub_dirs: Vec<_> = items.into_iter().filter(|f| f.is_folder).collect();
            sub_dirs.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
            for d in sub_dirs {
                folders.push(serde_json::json!({ "name": d.name, "path": d.id }));
            }
            let current_label = if cur.is_empty() {
                "我的雲端硬碟 (根目錄)"
            } else if cur == "sharedWithMe" {
                "與我共用的項目"
            } else {
                cur
            };
            let parent_path = if cur.is_empty() {
                None
            } else {
                Some(String::new())
            };
            return Ok(serde_json::json!({
                "ok": true,
                "key": key_trimmed,
                "kind": "gdrive",
                "currentPath": cur,
                "currentLabel": current_label,
                "parentPath": parent_path,
                "canGoUp": !cur.is_empty(),
                "folders": folders,
            }));
        }

        if let Some(smb_id) = key_trimmed.strip_prefix("smb:") {
            let (base_dir, user, pass_raw) = if smb_id == "default" {
                let Some(ref auto_t) = settings.auto_upload_target else {
                    anyhow::bail!("找不到全域 SMB 備份設定");
                };
                if !auto_t.kind.eq_ignore_ascii_case("smb") || auto_t.smb_path.trim().is_empty() {
                    anyhow::bail!("全域 SMB 備份路徑未設定");
                }
                (
                    auto_t.smb_path.trim().to_string(),
                    auto_t.smb_username.clone(),
                    auto_t.smb_password.clone(),
                )
            } else {
                let prof = settings
                    .smb_profiles
                    .iter()
                    .find(|p| p.id == smb_id)
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("找不到 SMB 設定檔 ({smb_id})"))?;
                (prof.path, prof.username, prof.password)
            };
            if base_dir.trim().is_empty() {
                anyhow::bail!("SMB 共享路徑不可為空");
            }
            let cur = if path.trim().is_empty() {
                base_dir.clone()
            } else {
                path.trim().to_string()
            };
            let cur_clone = cur.clone();
            let pass = crate::platform::dpapi_unprotect_string(&pass_raw);
            let raw_dirs = tokio::task::spawn_blocking(move || {
                crate::platform::list_dir_subdirs(&cur_clone, &user, &pass)
            })
            .await
            .context("SMB 資料夾列舉背景工作異常")??;

            let norm = |s: &str| s.trim().trim_end_matches(['\\', '/']).to_ascii_lowercase();
            let at_base = norm(&cur) == norm(&base_dir);
            let parent_path = if at_base {
                None
            } else {
                Path::new(&cur)
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .filter(|p| !p.is_empty() && norm(p) != norm(&cur))
            };
            let folders: Vec<serde_json::Value> = raw_dirs
                .into_iter()
                .map(|(name, full)| serde_json::json!({ "name": name, "path": full }))
                .collect();
            return Ok(serde_json::json!({
                "ok": true,
                "key": key_trimmed,
                "kind": "smb",
                "currentPath": cur,
                "currentLabel": cur,
                "parentPath": parent_path,
                "canGoUp": parent_path.is_some(),
                "folders": folders,
            }));
        }

        anyhow::bail!("不支援的目標類型：{key_trimmed}")
    }

    pub fn get_webdav_upload_progress(&self) -> crate::webdav::WebDavUploadProgress {
        self.webdav_upload_progress.read().clone()
    }

    fn upsert_upload_record(&self, record: UploadRecord) {
        {
            let mut list = self.upload_records.write();
            if let Some(pos) = list.iter().position(|r| r.id == record.id) {
                list[pos] = record.clone();
            } else {
                list.insert(0, record.clone());
                if list.len() > 200 {
                    list.truncate(200);
                }
            }
        }
        let _ = self.deps.storage.upsert_upload_record(&record);
    }

    pub fn list_upload_records(&self) -> Vec<UploadRecord> {
        self.upload_records.read().clone()
    }

    pub fn delete_upload_record(&self, id: &str) -> Result<()> {
        self.upload_records.write().retain(|r| r.id != id);
        self.deps.storage.delete_upload_record(id)
    }

    pub fn clear_finished_upload_records(&self) -> Result<()> {
        self.upload_records
            .write()
            .retain(|r| r.status == "uploading");
        self.deps.storage.clear_finished_upload_records()
    }

    pub async fn retry_upload_record(&self, id: &str) -> Result<()> {
        let rec = self
            .upload_records
            .read()
            .iter()
            .find(|r| r.id == id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("找不到該筆上傳紀錄"))?;
        let paths: Vec<String> = rec
            .local_path
            .split('|')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        if paths.is_empty() || !paths.iter().all(|p| Path::new(p).exists()) {
            anyhow::bail!("找不到本機原始檔案或資料夾，無法重試上傳");
        }
        match rec.target_kind.as_str() {
            "webdav" => {
                let _ = self
                    .webdav_upload_paths(&rec.profile_id, &rec.remote_dir, paths, 4, true)
                    .await?;
                Ok(())
            }
            "gdrive" => {
                let fid = if rec.remote_dir.trim().is_empty() || rec.remote_dir == "root" {
                    None
                } else {
                    Some(rec.remote_dir.clone())
                };
                let _ = self.gdrive_upload_paths(fid, paths, 4, true).await?;
                Ok(())
            }
            "smb" => {
                let fp = PathBuf::from(&paths[0]);
                let fname = fp
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&rec.filename)
                    .to_string();
                let settings = self.get_settings();
                let (dest, user, pass_raw) = if !rec.profile_id.trim().is_empty() {
                    let prof = settings
                        .smb_profiles
                        .iter()
                        .find(|p| p.id == rec.profile_id)
                        .cloned();
                    if let Some(p) = prof {
                        (rec.remote_dir.clone(), p.username, p.password)
                    } else {
                        (rec.remote_dir.clone(), String::new(), String::new())
                    }
                } else {
                    (rec.remote_dir.clone(), String::new(), String::new())
                };
                let pass = crate::platform::dpapi_unprotect_string(&pass_raw);
                tokio::task::spawn_blocking(move || {
                    crate::platform::copy_file_to_smb(&fp, &dest, &fname, &user, &pass)
                })
                .await
                .context("SMB 重試上傳背景工作異常")??;
                let mut updated = rec;
                updated.status = "completed".to_string();
                updated.error_message = None;
                updated.uploaded_bytes = updated.total_bytes;
                updated.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(updated);
                Ok(())
            }
            other => anyhow::bail!("不支援重試的上傳目標類型：{other}"),
        }
    }

    pub async fn create_upload_folder(
        &self,
        key: &str,
        parent_path: &str,
        folder_name: &str,
    ) -> Result<String> {
        let name_clean = sanitize_windows_filename(folder_name.trim());
        if name_clean.is_empty() {
            anyhow::bail!("資料夾名稱不可為空");
        }
        let key_trimmed = key.trim();
        if key_trimmed == "local" || key_trimmed.starts_with("smb:") {
            let base = if parent_path.trim().is_empty() {
                self.get_settings().default_save_dir
            } else {
                parent_path.trim().to_string()
            };
            let target = PathBuf::from(&base).join(&name_clean);
            let target_clone = target.clone();
            tokio::task::spawn_blocking(move || std::fs::create_dir_all(&target_clone))
                .await
                .context("建立資料夾工作異常")??;
            return Ok(target.to_string_lossy().to_string());
        }
        if let Some(profile_id) = key_trimmed.strip_prefix("webdav:") {
            let pid = profile_id.trim();
            if pid.starts_with("rclone-gdrive-") && !self.rclone.status().running {
                self.rclone.start_bridges().await?;
            }
            let profile = crate::webdav::find_profile(&self.data_dir, pid)?;
            let parent_clean = parent_path.trim().trim_end_matches('/');
            let new_rel = if parent_clean.is_empty() || parent_clean == "/" {
                format!("/{name_clean}")
            } else {
                format!("{parent_clean}/{name_clean}")
            };
            let client = build_http_client_with_tls(profile.allow_insecure_tls)?;
            let mkcol = reqwest::Method::from_bytes(b"MKCOL")?;
            let url = format!("{}{}", profile.base_url.trim_end_matches('/'), new_rel);
            let mut req = client.request(mkcol, &url);
            if !profile.username.trim().is_empty() || !profile.password.is_empty() {
                req = req.basic_auth(&profile.username, Some(&profile.password));
            }
            let resp = req.send().await?;
            let code = resp.status().as_u16();
            if !matches!(code, 200 | 201 | 204 | 301 | 302 | 405) {
                anyhow::bail!("WebDAV 建立資料夾失敗：HTTP {code}");
            }
            return Ok(new_rel);
        }
        if key_trimmed == "gdrive" {
            let proxy = self.platform_info().system_proxy;
            let parent = if parent_path.trim().is_empty() {
                "root"
            } else {
                parent_path.trim()
            };
            let spec = format!("{parent}|{name_clean}");
            let created_id =
                crate::gdrive::resolve_gdrive_folder_spec(&self.data_dir, Some(&spec), proxy.as_deref())
                    .await?
                    .unwrap_or_default();
            return Ok(created_id);
        }
        anyhow::bail!("不支援的目標類型：{key_trimmed}")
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

        Ok(BackupImportSummary {
            webdav_count,
            rules_count,
        })
    }

    pub async fn check_app_update(&self, manifest_url: Option<String>) -> Result<AppUpdateInfo> {
        let current_version = "0.2.0".to_string();
        let target_url = manifest_url
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
            .unwrap_or_else(|| {
                "https://api.github.com/repos/fluxget/fluxget/releases/latest".to_string()
            });

        let resp = self
            .deps
            .client
            .get(&target_url)
            .header("Accept", "application/json")
            .header("User-Agent", "FluxGet-Updater/0.2")
            .timeout(Duration::from_secs(12))
            .send()
            .await
            .with_context(|| format!("無法連線至更新伺服器：{target_url}"))?;

        if !resp.status().is_success() {
            anyhow::bail!("更新伺服器回應狀態碼 HTTP {}", resp.status().as_u16());
        }

        let json: serde_json::Value = resp.json().await.context("無法解析更新資訊 JSON")?;
        let latest_raw = json
            .get("tag_name")
            .or_else(|| json.get("version"))
            .and_then(|v| v.as_str())
            .unwrap_or(&current_version);
        let latest_version = latest_raw.trim_start_matches(['v', 'V']).to_string();
        let release_url = json
            .get("html_url")
            .or_else(|| json.get("download_url"))
            .and_then(|v| v.as_str())
            .unwrap_or(&target_url)
            .to_string();
        let notes = json
            .get("body")
            .or_else(|| json.get("notes"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .chars()
            .take(400)
            .collect();

        let has_update = is_newer_semver(&current_version, &latest_version);
        Ok(AppUpdateInfo {
            current_version,
            latest_version,
            has_update,
            release_url,
            notes,
        })
    }

    pub fn rclone_status(&self) -> RcloneDriveStatus {
        self.rclone.status()
    }

    pub async fn rclone_install(&self) -> Result<RcloneDriveStatus> {
        self.rclone.install_rclone(&self.deps.client).await
    }

    pub async fn rclone_authorize_gdrive(&self) -> Result<RcloneDriveStatus> {
        self.rclone.authorize_google_drive().await
    }

    pub async fn rclone_start_bridges(&self) -> Result<RcloneDriveStatus> {
        self.rclone.start_bridges().await
    }

    pub fn rclone_stop_bridges(&self) -> RcloneDriveStatus {
        self.rclone.stop_bridges();
        self.rclone.status()
    }

    pub fn rclone_logout(&self) -> Result<RcloneDriveStatus> {
        self.rclone.logout()
    }

    pub fn shutdown(&self) {
        self.bt.shutdown();
        self.rclone.stop_bridges();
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

    fn find_task(&self, task_id: &str) -> Result<Arc<ManagedTask>> {
        self.tasks
            .read()
            .iter()
            .find(|t| t.meta.read().id == task_id)
            .cloned()
            .with_context(|| format!("找不到指定的下載任務: {task_id}"))
    }
}

pub fn resolve_duplicate_filename_in_dir(
    save_dir: &Path,
    filename: &str,
    action: DuplicateAction,
    existing_names: &[String],
) -> Result<String> {
    let collides = |candidate: &str| -> bool {
        save_dir.join(candidate).exists()
            || save_dir.join(format!("{candidate}.fluxpart")).exists()
            || existing_names
                .iter()
                .any(|n| n.eq_ignore_ascii_case(candidate))
    };

    if !collides(filename) || action == DuplicateAction::Overwrite {
        return Ok(filename.to_string());
    }
    if action == DuplicateAction::Skip {
        anyhow::bail!("偵測到同名檔案，已依設定略過重複下載：{filename}");
    }

    let (stem, ext) = match filename.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.is_empty() => (s, Some(e)),
        _ => (filename, None),
    };
    for idx in 1..=999 {
        let candidate = match ext {
            Some(e) => format!("{stem} ({idx}).{e}"),
            None => format!("{stem} ({idx})"),
        };
        if !collides(&candidate) {
            return Ok(candidate);
        }
    }
    Ok(format!("{}_{}", uuid::Uuid::new_v4().simple(), filename))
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

fn protect_auto_upload_target(target: &mut AutoUploadTarget) {
    if !target.smb_password.is_empty() && !target.smb_password.starts_with("dpapi:") {
        target.smb_password = crate::platform::dpapi_protect_string(&target.smb_password);
    }
}

pub fn describe_auto_upload_target(target: &AutoUploadTarget) -> String {
    match target.kind.trim().to_ascii_lowercase().as_str() {
        "webdav" => {
            let dir = if target.remote_dir.trim().is_empty() {
                "/"
            } else {
                target.remote_dir.trim()
            };
            if target.profile_id == crate::rclone::PROFILE_ID_MYDRIVE {
                format!("Google 雲端 (Rclone 我的雲端硬碟) {dir}")
            } else if target.profile_id == crate::rclone::PROFILE_ID_SHARED {
                format!("Google 雲端 (Rclone 共用雲端硬碟) {dir}")
            } else {
                format!("WebDAV ({}) {dir}", target.profile_id)
            }
        }
        "gdrive" => {
            let dir = target.remote_dir.trim();
            if dir.is_empty() || dir == "root" {
                "Google Drive (根目錄)".to_string()
            } else if let Some((_, sub)) = dir.split_once('|') {
                format!("Google Drive ({sub})")
            } else {
                format!("Google Drive ({dir})")
            }
        }
        "smb" => {
            let sub = target.smb_path.trim();
            if sub.is_empty() {
                "SMB 網路芳鄰".to_string()
            } else {
                format!("SMB ({sub})")
            }
        }
        _ => String::new(),
    }
}

pub fn resolve_auto_upload_target(
    req_target: Option<AutoUploadTarget>,
    rule_target: Option<AutoUploadTarget>,
    global_target: Option<AutoUploadTarget>,
) -> Option<AutoUploadTarget> {
    let normalize = |opt: Option<AutoUploadTarget>| -> Option<AutoUploadTarget> {
        let t = opt?;
        let kind = t.kind.trim().to_ascii_lowercase();
        if kind.is_empty() || kind == "none" {
            None
        } else {
            Some(t)
        }
    };
    normalize(req_target)
        .or_else(|| normalize(rule_target))
        .or_else(|| normalize(global_target))
}

pub fn match_auto_route_rule(
    rules: &[AutoRouteRule],
    domain: &str,
    filename: &str,
) -> Option<String> {
    match_auto_route_rule_full(rules, domain, filename).map(|r| r.target_dir.trim().to_string())
}

pub fn match_auto_route_rule_full<'a>(
    rules: &'a [AutoRouteRule],
    domain: &str,
    filename: &str,
) -> Option<&'a AutoRouteRule> {
    let host = domain.trim().to_ascii_lowercase();
    let fname_lower = filename.trim().to_ascii_lowercase();
    let ext = Path::new(&fname_lower)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");

    for rule in rules {
        if !rule.enabled || rule.target_dir.trim().is_empty() {
            continue;
        }
        let dom_pat = rule.domain_pattern.trim();
        let ext_pat = rule.ext_pattern.trim();
        let kw_pat = rule.keyword.trim();
        if dom_pat.is_empty() && ext_pat.is_empty() && kw_pat.is_empty() {
            continue;
        }

        if !dom_pat.is_empty() {
            let dom_ok = dom_pat
                .split([',', ';'])
                .map(|p| p.trim().trim_start_matches("*.").to_ascii_lowercase())
                .filter(|p| !p.is_empty())
                .any(|p| host == p || host.ends_with(&format!(".{p}")));
            if !dom_ok {
                continue;
            }
        }

        if !ext_pat.is_empty() {
            let ext_ok = ext_pat
                .split([',', ';'])
                .map(|p| p.trim().trim_start_matches('.').to_ascii_lowercase())
                .filter(|p| !p.is_empty())
                .any(|p| p == ext);
            if !ext_ok {
                continue;
            }
        }

        if !kw_pat.is_empty() {
            let kw_ok = kw_pat
                .split([',', ';'])
                .map(|p| p.trim().to_ascii_lowercase())
                .filter(|p| !p.is_empty())
                .any(|p| fname_lower.contains(&p));
            if !kw_ok {
                continue;
            }
        }

        return Some(rule);
    }
    None
}

pub fn is_hour_in_schedule_window(hour: u8, start: u8, end: u8) -> bool {
    let h = hour % 24;
    let s = start % 24;
    let e = end % 24;
    if s == e {
        return true;
    }
    if s < e {
        h >= s && h < e
    } else {
        h >= s || h < e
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

fn summarize_local_paths(paths: &[String]) -> (String, u64) {
    let mut total = 0u64;
    for raw in paths {
        let p = Path::new(raw);
        if let Ok(meta) = std::fs::metadata(p) {
            if meta.is_file() {
                total = total.saturating_add(meta.len());
            } else if meta.is_dir() {
                let mut stack = vec![p.to_path_buf()];
                while let Some(dir) = stack.pop() {
                    if let Ok(rd) = std::fs::read_dir(&dir) {
                        for entry in rd.flatten() {
                            if let Ok(m) = entry.metadata() {
                                if m.is_file() {
                                    total = total.saturating_add(m.len());
                                } else if m.is_dir() {
                                    stack.push(entry.path());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let first_name = paths
        .first()
        .and_then(|s| Path::new(s).file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("檔案")
        .to_string();
    let display = if paths.len() <= 1 {
        first_name
    } else {
        format!("{first_name} 等 {} 項", paths.len())
    };
    (display, total)
}
