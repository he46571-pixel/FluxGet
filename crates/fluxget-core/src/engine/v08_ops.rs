use super::DownloadEngine;
use crate::cloud_sync_snapshot::{
    build_portable_snapshot, decrypt_snapshot, encrypt_snapshot, pull_envelope_from_target,
    push_envelope_to_target, resolve_portable_subdir, CloudSyncResult, CloudSyncTargetConfig,
};
use crate::cloud_watch::{
    compute_item_version_sig, diff_watch_candidates, CloudWatchRule, CloudWatchSyncReport,
};
use crate::coordinator::now_ms;
use crate::models::{AddTaskRequest, TaskStatus};
use crate::remote_browse::{
    RemoteBrowseQuery, RemoteMatchMode, RemoteSearchScope, RemoteSortDir, RemoteSortField,
    RemoteTargetKind,
};
use crate::remote_control::{
    get_telegram_me, is_chat_authorized, parse_telegram_command, poll_telegram_updates,
    send_telegram_message, start_lan_remote_server, LanRemoteStatus, TelegramBotConfig,
    TelegramBotStatus, TelegramCommand,
};
use anyhow::Result;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

impl DownloadEngine {
    // ========================================================================
    // #05 Cloud Watch Folder
    // ========================================================================

    pub(super) fn spawn_cloud_watch_loop(engine: Arc<Self>) {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(15));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = engine.shutdown_notify.notified() => break,
                    _ = interval.tick() => {}
                }
                let rules = match engine.deps.storage.list_cloud_watch_rules() {
                    Ok(r) => r,
                    Err(_) => continue,
                };
                let now = now_ms();
                for rule in rules {
                    if !rule.enabled {
                        continue;
                    }
                    let interval_ms = rule.poll_interval_secs.max(30).saturating_mul(1000);
                    let due = rule
                        .last_sync_ms
                        .is_none_or(|prev| now.saturating_sub(prev) >= interval_ms);
                    if due {
                        let _ = engine.cloud_watch_sync_now(Some(&rule.id)).await;
                    }
                }
            }
        });
    }

    pub fn cloud_watch_list(&self) -> Result<Vec<CloudWatchRule>> {
        self.deps.storage.list_cloud_watch_rules()
    }

    pub fn cloud_watch_save(&self, rule: CloudWatchRule) -> Result<CloudWatchRule> {
        self.deps.storage.upsert_cloud_watch_rule(rule)
    }

    pub fn cloud_watch_delete(&self, id: &str) -> Result<()> {
        self.deps.storage.delete_cloud_watch_rule(id)
    }

    pub async fn cloud_watch_sync_now(
        &self,
        id: Option<&str>,
    ) -> Result<Vec<CloudWatchSyncReport>> {
        let _guard = self.cloud_watch_sync_lock.lock().await;
        let all_rules = self.deps.storage.list_cloud_watch_rules()?;
        let targets: Vec<CloudWatchRule> = match id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(target_id) => all_rules
                .into_iter()
                .filter(|r| r.id == target_id)
                .collect(),
            None => all_rules.into_iter().filter(|r| r.enabled).collect(),
        };

        let mut reports = Vec::with_capacity(targets.len());
        for rule in targets {
            let report = self.sync_single_watch_rule(&rule).await;
            reports.push(report);
        }
        Ok(reports)
    }

    async fn sync_single_watch_rule(&self, rule: &CloudWatchRule) -> CloudWatchSyncReport {
        let synced_at = now_ms();
        let query = RemoteBrowseQuery {
            target_kind: rule.target_kind,
            profile_id: (!rule.profile_id.trim().is_empty()).then(|| rule.profile_id.clone()),
            folder_id_or_path: rule.folder_id_or_path.clone(),
            sort_by: RemoteSortField::ModifiedTime,
            sort_dir: RemoteSortDir::Desc,
            folders_first: false,
            search_query: None,
            search_scope: if rule.recursive {
                RemoteSearchScope::Recursive
            } else {
                RemoteSearchScope::CurrentDir
            },
            match_mode: RemoteMatchMode::Contains,
            ext_filters: Vec::new(),
            only_folders: false,
            min_size_bytes: None,
            max_size_bytes: None,
            modified_after_ms: None,
            modified_before_ms: None,
            page_token: None,
            page_size: Some(200),
            force_refresh: true,
        };

        let browse_res = match self.remote_browse(query).await {
            Ok(r) => r,
            Err(e) => {
                let err_msg = format!("{e:#}");
                let _ = self.deps.storage.update_cloud_watch_sync_state(
                    &rule.id,
                    synced_at,
                    "error",
                    Some(&err_msg),
                );
                return CloudWatchSyncReport {
                    rule_id: rule.id.clone(),
                    rule_name: rule.name.clone(),
                    scanned_count: 0,
                    matched_count: 0,
                    enqueued_count: 0,
                    skipped_count: 0,
                    errors: vec![err_msg],
                    synced_at_ms: synced_at,
                };
            }
        };

        let scanned_count = browse_res.items.len();
        let seen = self
            .deps
            .storage
            .list_cloud_watch_seen(&rule.id)
            .unwrap_or_default();
        let (candidates, matched_count) = diff_watch_candidates(rule, &browse_res.items, &seen);
        let skipped_count = matched_count.saturating_sub(candidates.len());

        let mut enqueued_count = 0usize;
        let mut errors = Vec::new();
        let target_save_dir = (!rule.save_dir.trim().is_empty()).then(|| rule.save_dir.clone());

        for item in candidates {
            if item.is_google_doc {
                continue;
            }
            let dl_res = match rule.target_kind {
                RemoteTargetKind::Gdrive => {
                    let acc_id = (!rule.profile_id.trim().is_empty())
                        .then(|| rule.profile_id.clone());
                    self.gdrive_download_file(
                        &item.id,
                        rule.max_connections,
                        target_save_dir.clone(),
                        None,
                        acc_id,
                    )
                    .await
                }
                RemoteTargetKind::Webdav => {
                    self.webdav_download_file(
                        &rule.profile_id,
                        &item.path,
                        Some(item.name.clone()),
                        target_save_dir.clone(),
                    )
                    .await
                }
                _ => Err(anyhow::anyhow!("Cloud Watch 僅支援 Google Drive 或 WebDAV")),
            };

            match dl_res {
                Ok(task) => {
                    enqueued_count += 1;
                    let ver = compute_item_version_sig(item);
                    let _ = self.deps.storage.mark_cloud_watch_seen(
                        &rule.id,
                        &item.id,
                        &ver,
                        &item.name,
                        Some(&task.id),
                        synced_at,
                    );
                }
                Err(e) => {
                    errors.push(format!("{}: {e:#}", item.name));
                }
            }
        }

        let status = if errors.is_empty() { "ok" } else { "error" };
        let err_joined = if errors.is_empty() {
            None
        } else {
            Some(errors.join("; "))
        };
        let _ = self.deps.storage.update_cloud_watch_sync_state(
            &rule.id,
            synced_at,
            status,
            err_joined.as_deref(),
        );

        CloudWatchSyncReport {
            rule_id: rule.id.clone(),
            rule_name: rule.name.clone(),
            scanned_count,
            matched_count,
            enqueued_count,
            skipped_count,
            errors,
            synced_at_ms: synced_at,
        }
    }

    // ========================================================================
    // #17 Telegram Bot + LAN Mobile Web Remote
    // ========================================================================

    pub(super) fn spawn_telegram_loop(engine: Arc<Self>) {
        tokio::spawn(async move {
            let mut offset: i64 = 0;
            let mut last_bot_token = String::new();
            loop {
                tokio::select! {
                    _ = engine.shutdown_notify.notified() => break,
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                }

                let cfg = match engine.deps.storage.load_telegram_bot_config_raw() {
                    Ok(c) => c,
                    Err(_) => continue,
                };
                if !cfg.enabled || cfg.bot_token.trim().is_empty() {
                    let mut st = engine.telegram_status.write();
                    st.enabled = cfg.enabled;
                    st.running = false;
                    last_bot_token.clear();
                    continue;
                }

                if cfg.allowed_chat_ids.is_empty() {
                    let mut st = engine.telegram_status.write();
                    st.enabled = true;
                    st.running = false;
                    st.last_error = Some(
                        "安全防護：allowedChatIds 不可為空，請至少新增一個允許的 Telegram Chat ID"
                            .to_string(),
                    );
                    continue;
                }

                if cfg.bot_token != last_bot_token {
                    match get_telegram_me(&engine.deps.client, &cfg.bot_token).await {
                        Ok(uname) => {
                            let mut st = engine.telegram_status.write();
                            st.enabled = true;
                            st.running = true;
                            st.bot_username = Some(uname);
                            st.last_error = None;
                            last_bot_token = cfg.bot_token.clone();
                        }
                        Err(e) => {
                            let mut st = engine.telegram_status.write();
                            st.enabled = true;
                            st.running = false;
                            st.last_error = Some(format!("{e:#}"));
                            continue;
                        }
                    }
                }

                let updates = tokio::select! {
                    _ = engine.shutdown_notify.notified() => break,
                    res = poll_telegram_updates(&engine.deps.client, &cfg.bot_token, offset) => res,
                };

                match updates {
                    Ok(list) => {
                        {
                            let mut st = engine.telegram_status.write();
                            st.enabled = true;
                            st.running = true;
                            st.last_poll_ms = Some(now_ms());
                            st.last_error = None;
                        }
                        for upd in list {
                            offset = offset.max(upd.update_id + 1);
                            let Some(msg) = upd.message else {
                                continue;
                            };
                            let chat_id = msg.chat.id;
                            if !is_chat_authorized(&cfg.allowed_chat_ids, chat_id) {
                                engine.telegram_status.write().rejected_unauthorized += 1;
                                continue;
                            }
                            let Some(text) = msg.text else {
                                continue;
                            };
                            let reply = engine.handle_telegram_command(&text).await;
                            engine.telegram_status.write().handled_commands += 1;
                            let _ = send_telegram_message(
                                &engine.deps.client,
                                &cfg.bot_token,
                                chat_id,
                                &reply,
                            )
                            .await;
                        }
                    }
                    Err(e) => {
                        let mut st = engine.telegram_status.write();
                        st.enabled = true;
                        st.running = false;
                        st.last_error = Some(format!("{e:#}"));
                    }
                }
            }
        });
    }

    async fn handle_telegram_command(&self, text: &str) -> String {
        match parse_telegram_command(text) {
            TelegramCommand::Help => {
                "FluxGet 遠端遙控指令：\n/list - 列出近期任務\n/status - 檢視下載速率與統計\n/add <url> - 新增下載任務\n/pause <id前綴> - 暫停任務\n/resume <id前綴> - 恢復任務".to_string()
            }
            TelegramCommand::Status => {
                let tasks = self.list_tasks();
                let active = tasks
                    .iter()
                    .filter(|t| matches!(t.status, TaskStatus::Downloading | TaskStatus::Probing | TaskStatus::Queued))
                    .count();
                let done = tasks.iter().filter(|t| t.status == TaskStatus::Completed).count();
                let speed: u64 = tasks
                    .iter()
                    .filter(|t| t.status == TaskStatus::Downloading)
                    .map(|t| t.speed_bps)
                    .sum();
                format!(
                    "📊 FluxGet 狀態\n進行中：{active} | 已完成：{done} | 總任務：{}\n即時總速率：{:.2} MB/s",
                    tasks.len(),
                    speed as f64 / 1_048_576.0
                )
            }
            TelegramCommand::List => {
                let tasks = self.list_tasks();
                if tasks.is_empty() {
                    return "目前沒有任何下載任務。".to_string();
                }
                let mut lines = vec!["📋 近期任務清單：".to_string()];
                for t in tasks.into_iter().take(10) {
                    let short_id: String = t.id.chars().take(8).collect();
                    let pct = if t.total_bytes > 0 {
                        (t.downloaded_bytes as f64 / t.total_bytes as f64) * 100.0
                    } else if t.status == TaskStatus::Completed {
                        100.0
                    } else {
                        0.0
                    };
                    lines.push(format!(
                        "[{short_id}] {} ({:?}, {:.1}%)",
                        t.filename, t.status, pct
                    ));
                }
                lines.join("\n")
            }
            TelegramCommand::Add(url) => {
                if url.trim().is_empty() {
                    return "請提供下載網址：/add https://...".to_string();
                }
                match self
                    .add_task(AddTaskRequest {
                        url: url.trim().to_string(),
                        start_immediately: Some(true),
                        ..Default::default()
                    })
                    .await
                {
                    Ok(t) => format!("✅ 已加入下載：{}\nID：{}", t.filename, &t.id[..8.min(t.id.len())]),
                    Err(e) => format!("❌ 新增失敗：{e:#}"),
                }
            }
            TelegramCommand::Pause(prefix) => {
                let p = prefix.trim();
                if p.is_empty() {
                    return "請指定任務 ID 或前綴：/pause <id>".to_string();
                }
                let matched = self
                    .list_tasks()
                    .into_iter()
                    .find(|t| t.id == p || t.id.starts_with(p));
                match matched {
                    Some(t) => match self.pause_task(&t.id) {
                        Ok(()) => format!("⏸️ 已暫停：{}", t.filename),
                        Err(e) => format!("❌ 暫停失敗：{e:#}"),
                    },
                    None => format!("找不到符合 `{p}` 的任務"),
                }
            }
            TelegramCommand::Resume(prefix) => {
                let p = prefix.trim();
                if p.is_empty() {
                    return "請指定任務 ID 或前綴：/resume <id>".to_string();
                }
                let matched = self
                    .list_tasks()
                    .into_iter()
                    .find(|t| t.id == p || t.id.starts_with(p));
                match matched {
                    Some(t) => match self.resume_task(&t.id) {
                        Ok(()) => format!("▶️ 已恢復排程：{}", t.filename),
                        Err(e) => format!("❌ 恢復失敗：{e:#}"),
                    },
                    None => format!("找不到符合 `{p}` 的任務"),
                }
            }
            TelegramCommand::Unknown(_) => {
                "不支援的指令，請輸入 /help 查看可用指令。".to_string()
            }
        }
    }

    pub(super) async fn notify_telegram_completion(&self, filename: &str, total_bytes: u64) {
        let Ok(cfg) = self.deps.storage.load_telegram_bot_config_raw() else {
            return;
        };
        if !cfg.enabled || !cfg.notify_on_complete || cfg.bot_token.trim().is_empty() {
            return;
        }
        let mb = total_bytes as f64 / 1_048_576.0;
        let text = format!("✅ FluxGet 下載完成\n檔案：{filename}\n大小：{mb:.2} MB");
        for chat_id in cfg.allowed_chat_ids {
            let _ = send_telegram_message(&self.deps.client, &cfg.bot_token, chat_id, &text).await;
        }
    }

    pub fn telegram_get_config(&self) -> Result<TelegramBotConfig> {
        self.deps.storage.load_telegram_bot_config_masked()
    }

    pub fn telegram_save_config(&self, cfg: TelegramBotConfig) -> Result<TelegramBotConfig> {
        let saved = self.deps.storage.save_telegram_bot_config(cfg)?;
        {
            let mut st = self.telegram_status.write();
            st.enabled = saved.enabled;
            if !saved.enabled {
                st.running = false;
            }
            st.last_error = None;
        }
        Ok(saved)
    }

    pub fn telegram_status(&self) -> TelegramBotStatus {
        self.telegram_status.read().clone()
    }

    pub async fn telegram_test_bot(
        &self,
        bot_token: Option<String>,
        chat_id: Option<i64>,
    ) -> Result<TelegramBotStatus> {
        let raw_cfg = self.deps.storage.load_telegram_bot_config_raw()?;
        let effective_token = bot_token
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !s.contains("****"))
            .unwrap_or(raw_cfg.bot_token);
        if effective_token.trim().is_empty() {
            anyhow::bail!("請先輸入有效的 Telegram Bot Token");
        }
        let username = get_telegram_me(&self.deps.client, &effective_token).await?;
        let target_chat = chat_id.or_else(|| raw_cfg.allowed_chat_ids.first().copied());
        if let Some(cid) = target_chat {
            send_telegram_message(
                &self.deps.client,
                &effective_token,
                cid,
                "🔔 FluxGet v1.0.0 Telegram Bot 連線測試成功！",
            )
            .await?;
        }
        let mut st = self.telegram_status.write();
        st.enabled = raw_cfg.enabled;
        st.bot_username = Some(username);
        st.last_poll_ms = Some(now_ms());
        st.last_error = None;
        Ok(st.clone())
    }

    pub fn lan_remote_status(&self) -> LanRemoteStatus {
        self.lan_remote.write().snapshot(now_ms())
    }

    pub async fn lan_remote_set_enabled(&self, enabled: bool) -> Result<LanRemoteStatus> {
        if enabled {
            let needs_start = {
                let guard = self.lan_remote.read();
                !guard.enabled || guard.port == 0 || guard.shutdown_token.is_none()
            };
            if needs_start {
                let engine_arc = self.find_self_arc();
                start_lan_remote_server(engine_arc, self.lan_remote.clone()).await?;
            }
        } else {
            let mut guard = self.lan_remote.write();
            if let Some(tok) = guard.shutdown_token.take() {
                tok.cancel();
            }
            guard.enabled = false;
            guard.port = 0;
        }
        Ok(self.lan_remote_status())
    }

    pub fn lan_remote_rotate_token(&self) -> Result<LanRemoteStatus> {
        let mut guard = self.lan_remote.write();
        let now = now_ms();
        guard.rotate_token(now);
        Ok(guard.snapshot(now))
    }

    /// Helper to acquire an `Arc<DownloadEngine>` for spawning the isolated LAN HTTP remote listener.
    fn find_self_arc(&self) -> Arc<Self> {
        self.self_weak
            .read()
            .upgrade()
            .expect("DownloadEngine self_weak must remain valid while running")
    }

    // ========================================================================
    // #19 Encrypted Cross-Machine Config & Queue Sync
    // ========================================================================

    pub fn cloud_sync_get_config(&self) -> Result<CloudSyncTargetConfig> {
        self.deps.storage.load_cloud_sync_config()
    }

    pub fn cloud_sync_save_config(&self, cfg: CloudSyncTargetConfig) -> Result<CloudSyncTargetConfig> {
        self.deps.storage.save_cloud_sync_config(cfg)
    }

    pub async fn cloud_sync_push(
        &self,
        passphrase: &str,
        cfg_override: Option<CloudSyncTargetConfig>,
    ) -> Result<CloudSyncResult> {
        let mut cfg = match cfg_override {
            Some(c) => self.deps.storage.save_cloud_sync_config(c)?,
            None => self.deps.storage.load_cloud_sync_config()?,
        };
        let next_rev = cfg.last_revision.saturating_add(1);
        let settings = self.get_settings();
        let site_profiles = self.deps.storage.list_site_profiles().unwrap_or_default();
        let watch_rules = self.deps.storage.list_cloud_watch_rules().unwrap_or_default();
        let tasks = self.list_tasks();

        let snap = build_portable_snapshot(next_rev, &settings, &site_profiles, &watch_rules, &tasks);
        let envelope = encrypt_snapshot(&snap, passphrase)?;
        let sys_proxy = self.platform_info().system_proxy;

        if let Err(e) = push_envelope_to_target(
            &self.data_dir,
            &self.deps.storage,
            &cfg,
            &envelope,
            sys_proxy.as_deref(),
        )
        .await
        {
            cfg.last_error = Some(format!("{e:#}"));
            let _ = self.deps.storage.save_cloud_sync_config(cfg);
            return Err(e);
        }

        let now = now_ms();
        cfg.last_sync_ms = Some(now);
        cfg.last_revision = next_rev;
        cfg.last_direction = "push".to_string();
        cfg.last_error = None;
        let _ = self.deps.storage.save_cloud_sync_config(cfg.clone());

        Ok(CloudSyncResult {
            direction: "push".to_string(),
            target_kind: cfg.target_kind,
            revision: next_rev,
            synced_at_ms: now,
            imported_route_rules: snap.route_rules.len(),
            imported_proxy_rules: snap.proxy_rules.len(),
            imported_watch_rules: snap.watch_rules.len(),
            imported_queued_tasks: snap.queued_tasks.len(),
            message: format!("已以 AES-256-GCM 加密推送同步快照 (版本 r{next_rev})"),
        })
    }

    pub async fn cloud_sync_pull(
        &self,
        passphrase: &str,
        cfg_override: Option<CloudSyncTargetConfig>,
    ) -> Result<CloudSyncResult> {
        let mut cfg = match cfg_override {
            Some(c) => self.deps.storage.save_cloud_sync_config(c)?,
            None => self.deps.storage.load_cloud_sync_config()?,
        };
        let sys_proxy = self.platform_info().system_proxy;

        let envelope = match pull_envelope_from_target(
            &self.data_dir,
            &self.deps.storage,
            &cfg,
            sys_proxy.as_deref(),
        )
        .await
        {
            Ok(env) => env,
            Err(e) => {
                cfg.last_error = Some(format!("{e:#}"));
                let _ = self.deps.storage.save_cloud_sync_config(cfg);
                return Err(e);
            }
        };

        let snap = decrypt_snapshot(&envelope, passphrase)?;
        let mut settings = self.get_settings();
        let local_default_dir = settings.default_save_dir.clone();

        // Merge portable route rules without overwriting identical IDs destructively
        let mut imported_routes = 0usize;
        for mut rr in snap.route_rules {
            rr.target_dir = resolve_portable_subdir(&rr.target_dir, &local_default_dir);
            if let Some(pos) = settings.route_rules.iter().position(|x| x.id == rr.id) {
                settings.route_rules[pos] = rr;
            } else {
                settings.route_rules.push(rr);
            }
            imported_routes += 1;
        }

        let mut imported_proxies = 0usize;
        for pr in snap.proxy_rules {
            if let Some(pos) = settings.proxy_rules.iter().position(|x| x.id == pr.id) {
                settings.proxy_rules[pos] = pr;
            } else {
                settings.proxy_rules.push(pr);
            }
            imported_proxies += 1;
        }
        settings.default_proxy = snap.default_proxy;
        settings.doh_enabled = snap.doh_enabled;
        settings.doh_provider = snap.doh_provider;
        settings.doh_custom_url = snap.doh_custom_url;
        self.update_settings(settings)?;

        let mut imported_watch = 0usize;
        for mut wr in snap.watch_rules {
            if !wr.save_dir.trim().is_empty() {
                wr.save_dir = resolve_portable_subdir(&wr.save_dir, &local_default_dir);
            }
            let _ = self.deps.storage.upsert_cloud_watch_rule(wr);
            imported_watch += 1;
        }

        let existing_keys: std::collections::HashSet<(String, String)> = self
            .list_tasks()
            .into_iter()
            .map(|t| (t.url, t.filename))
            .collect();
        let mut imported_tasks = 0usize;
        for qt in snap.queued_tasks {
            if existing_keys.contains(&(qt.url.clone(), qt.filename.clone())) {
                continue;
            }
            let resolved_dir = if qt.relative_subdir.trim().is_empty() {
                None
            } else {
                Some(resolve_portable_subdir(&qt.relative_subdir, &local_default_dir))
            };
            if self
                .add_task(AddTaskRequest {
                    url: qt.url,
                    filename: (!qt.filename.trim().is_empty()).then_some(qt.filename),
                    save_dir: resolved_dir,
                    category: Some(qt.category),
                    max_connections: Some(qt.configured_max_connections),
                    expected_hash: qt.expected_hash,
                    start_immediately: Some(false),
                    proxy_override: qt.proxy_override,
                    mirror_urls: qt.mirror_urls,
                    ..Default::default()
                })
                .await
                .is_ok()
            {
                imported_tasks += 1;
            }
        }

        let now = now_ms();
        cfg.last_sync_ms = Some(now);
        cfg.last_revision = snap.revision;
        cfg.last_direction = "pull".to_string();
        cfg.last_error = None;
        let _ = self.deps.storage.save_cloud_sync_config(cfg.clone());
        self.mark_dirty();

        Ok(CloudSyncResult {
            direction: "pull".to_string(),
            target_kind: cfg.target_kind,
            revision: snap.revision,
            synced_at_ms: now,
            imported_route_rules: imported_routes,
            imported_proxy_rules: imported_proxies,
            imported_watch_rules: imported_watch,
            imported_queued_tasks: imported_tasks,
            message: format!(
                "已解密匯入跨機快照 (r{}，來源設備：{})",
                snap.revision, snap.device_label
            ),
        })
    }
}
