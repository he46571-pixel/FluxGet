use super::{apply_site_profile_to_headers, match_site_profile, DownloadEngine};
use crate::automation::{
    auto_extract_archive, compute_file_hashes, run_post_download_script, send_webhook_notification,
    FileHashesResult,
};
use crate::coordinator::{now_ms, run_task_coordinator, ManagedTask};
use crate::gdrive::{self, extract_gdrive_file_id};
use crate::models::{
    AddTaskRequest, AutoRouteRule, AutoUploadTarget, Category, DownloadTask, DuplicateAction,
    LogLevel, MediaTaskOptions, MediaTaskRequest, ProbeRequest, ProbeResult, TaskStatus,
    TaskTuningUpdate, MAX_CONNECTIONS, MIN_CONNECTIONS,
};
use crate::platform::{
    apply_motw_zone_identifier, is_defender_scannable_filename, sanitize_windows_filename,
    scan_file_with_defender,
};
use crate::probe::probe_url_routed;
use crate::torrent::AddTorrentRequest;
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use url::Url;

impl DownloadEngine {
    /// Background off-peak scheduler: applies peak/off-peak speed limits and auto-resumes queued/paused tasks when entering the off-peak window.
    pub(super) fn spawn_schedule_loop(engine: Arc<Self>) {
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
                let fs_quiet_now = engine.fullscreen_quiet_active.load(Ordering::Acquire);
                let configured_now = engine.deps.settings.read().global_speed_limit_bps;
                if configured_now != target_bps {
                    engine.deps.settings.write().global_speed_limit_bps = target_bps;
                    if !fs_quiet_now {
                        engine.deps.global_limiter.set_rate_bps(target_bps);
                    }
                    engine.mark_dirty();
                } else if !fs_quiet_now && engine.deps.global_limiter.rate_bps() != target_bps {
                    engine.deps.global_limiter.set_rate_bps(target_bps);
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
    pub(super) fn spawn_watch_folder_loop(engine: Arc<Self>) {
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

    /// Background network recovery monitor (#06): probes connectivity every 5s when tasks are
    /// paused with `network_interrupted == true`, and auto-resumes them once reachable.
    pub(super) fn spawn_network_recovery_loop(engine: Arc<Self>) {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(5));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = engine.shutdown_notify.notified() => break,
                    _ = interval.tick() => {}
                }
                if !engine.deps.settings.read().auto_resume_on_network_recovery {
                    continue;
                }
                let interrupted: Vec<(String, String)> = {
                    let list = engine.tasks.read();
                    list.iter()
                        .filter_map(|t| {
                            let m = t.meta.read();
                            if m.status == TaskStatus::Paused && m.network_interrupted {
                                Some((m.id.clone(), m.final_url.clone()))
                            } else {
                                None
                            }
                        })
                        .collect()
                };
                if interrupted.is_empty() {
                    continue;
                }

                for (task_id, probe_target) in interrupted {
                    let probe_ok = check_host_reachable(&engine.deps.client, &probe_target).await;
                    if probe_ok {
                        if let Ok(task) = engine.find_task(&task_id) {
                            task.meta.write().network_interrupted = false;
                            task.push_log(
                                LogLevel::Info,
                                "NetworkRecovery",
                                "🌐 偵測到網路連線已恢復，正在自動續傳任務",
                            );
                        }
                        let _ = engine.resume_task(&task_id);
                    }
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
            let Some(name_lower) = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.to_ascii_lowercase())
            else {
                continue;
            };

            if name_lower.ends_with(".torrent") {
                if let Ok(bytes) = std::fs::read(&path) {
                    let b64 = BASE64.encode(&bytes);
                    let req = AddTorrentRequest {
                        source: path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("watch.torrent")
                            .to_string(),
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
                                start_immediately: Some(true),
                                ..Default::default()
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

    pub(super) fn spawn_scheduler_loop(engine: Arc<Self>) {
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
                            .rev()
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
                                if st.motw_enabled {
                                    let fp = full_path.clone();
                                    let su = source_url.clone();
                                    if let Ok(Ok(applied)) = tokio::task::spawn_blocking(move || {
                                        apply_motw_zone_identifier(&fp, &su)
                                    })
                                    .await
                                    {
                                        let snap = {
                                            let mut m = task.meta.write();
                                            m.motw_applied = Some(applied);
                                            m.clone()
                                        };
                                        let _ = deps_clone.storage.upsert_task_with_segments(&snap);
                                        engine_for_post.mark_dirty();
                                    }
                                }
                                if st.defender_scan_enabled
                                    && is_defender_scannable_filename(&filename)
                                {
                                    {
                                        let mut m = task.meta.write();
                                        m.defender_scan_status = Some("scanning".to_string());
                                        m.defender_scan_note =
                                            Some("正在執行 Windows Defender 安全掃描...".to_string());
                                    }
                                    engine_for_post.mark_dirty();
                                    let fp = full_path.clone();
                                    if let Ok(outcome) = tokio::task::spawn_blocking(move || {
                                        scan_file_with_defender(&fp)
                                    })
                                    .await
                                    {
                                        let level = if outcome.status == "threat" {
                                            LogLevel::Error
                                        } else if outcome.status == "error" {
                                            LogLevel::Warn
                                        } else {
                                            LogLevel::Info
                                        };
                                        task.push_log(level, "Defender", outcome.note.clone());
                                        let snap = {
                                            let mut m = task.meta.write();
                                            m.defender_scan_status = Some(outcome.status);
                                            m.defender_scan_note = Some(outcome.note);
                                            m.clone()
                                        };
                                        let _ = deps_clone.storage.upsert_task_with_segments(&snap);
                                        engine_for_post.mark_dirty();
                                    }
                                }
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
                                engine_for_post
                                    .notify_telegram_completion(&filename, total_bytes)
                                    .await;
                            }
                        }
                    });
                }
            }
        });
    }

    pub async fn probe(&self, mut req: ProbeRequest) -> Result<ProbeResult> {
        if let Some(folder_id) = crate::gdrive::extract_gdrive_folder_id(&req.url) {
            let proxy = self.platform_info().system_proxy;
            let folder_name = if gdrive::get_status_with_storage(&self.data_dir, &self.deps.storage).signed_in {
                gdrive::get_gdrive_file_meta_for_account(
                    &self.data_dir,
                    Some(&self.deps.storage),
                    None,
                    &folder_id,
                    proxy.as_deref(),
                )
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
            if gdrive::get_status_with_storage(&self.data_dir, &self.deps.storage).signed_in {
                let proxy = self.platform_info().system_proxy;
                if let Ok(meta) = gdrive::get_gdrive_file_meta_for_account(
                    &self.data_dir,
                    Some(&self.deps.storage),
                    None,
                    &file_id,
                    proxy.as_deref(),
                )
                .await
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

        if let Ok(parsed) = Url::parse(req.url.trim()) {
            if let Some(host) = parsed.host_str() {
                if let Ok(profiles) = self.deps.storage.list_site_profiles() {
                    if let Some(sp) = match_site_profile(&profiles, host) {
                        apply_site_profile_to_headers(sp, &mut req.headers);
                    }
                }
            }
        }

        let settings_snap = self.deps.settings.read().clone();
        probe_url_routed(&self.deps.proxy_pool, &settings_snap, &req).await
    }

    pub async fn add_task(&self, mut req: AddTaskRequest) -> Result<DownloadTask> {
        if let Some(file_id) = extract_gdrive_file_id(&req.url) {
            if gdrive::get_status_with_storage(&self.data_dir, &self.deps.storage).signed_in {
                if let Ok((token, resolved_acc)) = gdrive::ensure_fresh_access_token_for_account(
                    &self.data_dir,
                    Some(&self.deps.storage),
                    None,
                    self.platform_info().system_proxy.as_deref(),
                )
                .await
                {
                    if let Ok(meta) = gdrive::get_gdrive_file_meta_for_account(
                        &self.data_dir,
                        Some(&self.deps.storage),
                        resolved_acc.as_deref(),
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
                                req.expected_sha256 = meta.sha256_checksum.clone();
                            }
                            if req.expected_hash.as_deref().is_none_or(|s| s.trim().is_empty()) {
                                req.expected_hash = meta
                                    .sha256_checksum
                                    .map(|s| format!("sha256:{s}"))
                                    .or_else(|| meta.md5_checksum.map(|m| format!("md5:{m}")));
                            }
                        }
                    }
                }
            }
        }

        let parsed_url = Url::parse(req.url.trim())
            .context("請輸入有效的 http:// 或 https:// 下載連結")?;
        let domain = parsed_url.host_str().unwrap_or("unknown").to_string();

        // #10 SiteProfile matching & injection
        let mut profile_max_conn: Option<u8> = None;
        if let Ok(profiles) = self.deps.storage.list_site_profiles() {
            if let Some(sp) = match_site_profile(&profiles, &domain) {
                apply_site_profile_to_headers(sp, &mut req.headers);
                profile_max_conn = sp.max_connections;
            }
        }

        let settings = self.deps.settings.read().clone();
        let configured_max = req
            .max_connections
            .or(profile_max_conn)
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

        let expected_sha256 = req.expected_sha256.filter(|s| !s.trim().is_empty());
        let expected_hash = req
            .expected_hash
            .filter(|s| !s.trim().is_empty())
            .or_else(|| expected_sha256.clone());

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
            expected_sha256,
            computed_sha256: None,
            sha256_verified: None,
            expected_hash,
            computed_hash: None,
            hash_verified: None,
            hash_algorithm: None,
            network_interrupted: false,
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
            defender_scan_status: None,
            defender_scan_note: None,
            motw_applied: None,
            proxy_override: req
                .proxy_override
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            mirror_urls: req
                .mirror_urls
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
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
            expected_hash: None,
            computed_hash: None,
            hash_verified: None,
            hash_algorithm: None,
            network_interrupted: false,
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
            defender_scan_status: None,
            defender_scan_note: None,
            motw_applied: None,
            proxy_override: None,
            mirror_urls: Vec::new(),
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
                m.network_interrupted = false;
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
                m.network_interrupted = false;
            }
        }
        task.anti_ban_triggered.store(false, Ordering::Release);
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

    pub async fn scan_task_defender(&self, task_id: &str) -> Result<DownloadTask> {
        let task = self.find_task(task_id)?;
        let (status, full_path) = {
            let m = task.meta.read();
            (
                m.status,
                std::path::PathBuf::from(&m.save_dir).join(&m.filename),
            )
        };
        if status != TaskStatus::Completed {
            anyhow::bail!("僅支援對已完成的下載任務執行安全掃描");
        }
        if !full_path.exists() {
            anyhow::bail!("找不到待掃描的本機檔案：{}", full_path.display());
        }

        {
            let mut m = task.meta.write();
            m.defender_scan_status = Some("scanning".to_string());
            m.defender_scan_note = Some("正在執行 Windows Defender 安全掃描...".to_string());
        }
        self.mark_dirty();

        let fp = full_path.clone();
        let outcome = tokio::task::spawn_blocking(move || scan_file_with_defender(&fp))
            .await
            .context("Windows Defender 掃描程序異常")?;

        let level = if outcome.status == "threat" {
            LogLevel::Error
        } else if outcome.status == "error" {
            LogLevel::Warn
        } else {
            LogLevel::Info
        };
        task.push_log(level, "Defender", outcome.note.clone());

        let snap = {
            let mut m = task.meta.write();
            m.defender_scan_status = Some(outcome.status);
            m.defender_scan_note = Some(outcome.note);
            m.clone()
        };
        self.deps.storage.upsert_task_with_segments(&snap)?;
        self.mark_dirty();
        Ok(snap)
    }
}

async fn check_host_reachable(client: &reqwest::Client, url: &str) -> bool {
    let target = if url.starts_with("http://") || url.starts_with("https://") {
        url
    } else {
        "https://www.msftconnecttest.com/connecttest.txt"
    };
    client
        .head(target)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .is_ok()
}

pub(super) fn protect_auto_upload_target(target: &mut AutoUploadTarget) {
    if !target.smb_password.is_empty() && !target.smb_password.starts_with("dpapi:") {
        target.smb_password = crate::platform::dpapi_protect_string(&target.smb_password);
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
