use crate::ai_assistant::{AiProviderConfig, AiProviderKind};
use crate::cloud_sync_snapshot::CloudSyncTargetConfig;
use crate::cloud_watch::CloudWatchRule;
use crate::models::{
    AutoUploadTarget, Category, DownloadTask, DuplicateAction, EngineSettings, GdriveAccountRecord,
    MediaTaskOptions, SegmentSnapshot, SegmentState, SiteProfile, SpeedSmoothingMode, TaskStatus,
    UpdateChannel, UploadRecord, DEFAULT_CONNECTIONS,
};
use crate::network_routing::DohProvider;
use crate::platform::{default_download_dir, dpapi_protect_string, dpapi_unprotect_string};
use crate::remote_browse::RemoteTargetKind;
use crate::remote_control::{mask_bot_token, TelegramBotConfig};
use anyhow::{Context, Result};
use parking_lot::Mutex;
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct RemoteCacheEntry {
    pub payload_json: String,
    pub next_page_token: Option<String>,
    pub updated_at_ms: u64,
}

pub struct Storage {
    conn: Mutex<Connection>,
}

impl Storage {
    pub fn open(db_path: &Path) -> Result<Arc<Self>> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("無法建立資料庫資料夾: {}", parent.display()))?;
        }
        let conn = Connection::open(db_path)
            .with_context(|| format!("無法開啟 SQLite 資料庫: {}", db_path.display()))?;

        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA temp_store = MEMORY;

            CREATE TABLE IF NOT EXISTS tasks (
                id TEXT PRIMARY KEY,
                url TEXT NOT NULL,
                final_url TEXT NOT NULL,
                domain TEXT NOT NULL,
                filename TEXT NOT NULL,
                save_dir TEXT NOT NULL,
                category TEXT NOT NULL,
                total_bytes INTEGER NOT NULL DEFAULT 0,
                downloaded_bytes INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL,
                supports_range INTEGER NOT NULL DEFAULT 0,
                sparse_allocated INTEGER NOT NULL DEFAULT 0,
                etag TEXT,
                last_modified TEXT,
                mime_type TEXT,
                configured_max_connections INTEGER NOT NULL DEFAULT 16,
                effective_max_connections INTEGER NOT NULL DEFAULT 16,
                force_max_connections INTEGER NOT NULL DEFAULT 0,
                speed_limit_bps INTEGER NOT NULL DEFAULT 0,
                headers_json TEXT NOT NULL DEFAULT '{}',
                expected_sha256 TEXT,
                computed_sha256 TEXT,
                sha256_verified INTEGER,
                anti_ban_triggered INTEGER NOT NULL DEFAULT 0,
                anti_ban_note TEXT,
                dynamic_splits_count INTEGER NOT NULL DEFAULT 0,
                error_message TEXT,
                created_at_ms INTEGER NOT NULL,
                completed_at_ms INTEGER,
                media_options_json TEXT,
                auto_upload_json TEXT,
                auto_upload_status TEXT,
                auto_upload_note TEXT
            );

            CREATE TABLE IF NOT EXISTS segments (
                task_id TEXT NOT NULL,
                seg_id INTEGER NOT NULL,
                start_offset INTEGER NOT NULL,
                current_offset INTEGER NOT NULL,
                end_offset INTEGER NOT NULL,
                state TEXT NOT NULL,
                PRIMARY KEY (task_id, seg_id),
                FOREIGN KEY (task_id) REFERENCES tasks(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS upload_records (
                id TEXT PRIMARY KEY,
                source_kind TEXT NOT NULL,
                target_kind TEXT NOT NULL,
                profile_id TEXT NOT NULL DEFAULT '',
                target_label TEXT NOT NULL,
                remote_dir TEXT NOT NULL,
                local_path TEXT NOT NULL,
                filename TEXT NOT NULL,
                total_bytes INTEGER NOT NULL DEFAULT 0,
                uploaded_bytes INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL,
                error_message TEXT,
                created_at_ms INTEGER NOT NULL,
                completed_at_ms INTEGER,
                task_id TEXT
            );

            CREATE TABLE IF NOT EXISTS remote_index_cache (
                cache_key TEXT PRIMARY KEY,
                target_kind TEXT NOT NULL,
                profile_id TEXT NOT NULL DEFAULT '',
                folder_key TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                next_page_token TEXT,
                updated_at_ms INTEGER NOT NULL,
                expires_at_ms INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_remote_index_cache_target
                ON remote_index_cache(target_kind, profile_id);

            CREATE TABLE IF NOT EXISTS site_profiles (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                domain_pattern TEXT NOT NULL,
                headers_json TEXT NOT NULL DEFAULT '{}',
                cookie TEXT NOT NULL DEFAULT '',
                user_agent TEXT NOT NULL DEFAULT '',
                referer TEXT NOT NULL DEFAULT '',
                max_connections INTEGER,
                enabled INTEGER NOT NULL DEFAULT 1,
                updated_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS gdrive_accounts (
                id TEXT PRIMARY KEY,
                email TEXT NOT NULL DEFAULT '',
                display_name TEXT NOT NULL DEFAULT '',
                client_id TEXT NOT NULL DEFAULT '',
                client_secret TEXT,
                access_token TEXT NOT NULL DEFAULT '',
                refresh_token TEXT,
                expires_at_ms INTEGER NOT NULL DEFAULT 0,
                storage_limit INTEGER,
                storage_usage INTEGER,
                is_active INTEGER NOT NULL DEFAULT 0,
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS ai_providers (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                provider TEXT NOT NULL,
                base_url TEXT NOT NULL,
                api_key TEXT NOT NULL DEFAULT '',
                model TEXT NOT NULL DEFAULT '',
                enabled INTEGER NOT NULL DEFAULT 1,
                is_active INTEGER NOT NULL DEFAULT 0,
                redact_secrets INTEGER NOT NULL DEFAULT 1,
                updated_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS cloud_watch_rules (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                target_kind TEXT NOT NULL,
                profile_id TEXT NOT NULL DEFAULT '',
                folder_id_or_path TEXT NOT NULL,
                save_dir TEXT NOT NULL DEFAULT '',
                include_globs TEXT NOT NULL DEFAULT '',
                exclude_globs TEXT NOT NULL DEFAULT '',
                poll_interval_secs INTEGER NOT NULL DEFAULT 120,
                max_connections INTEGER,
                recursive INTEGER NOT NULL DEFAULT 0,
                last_sync_ms INTEGER,
                last_status TEXT NOT NULL DEFAULT 'idle',
                last_error TEXT,
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS cloud_watch_seen (
                rule_id TEXT NOT NULL,
                item_key TEXT NOT NULL,
                version_sig TEXT NOT NULL,
                filename TEXT NOT NULL,
                enqueued_task_id TEXT,
                first_seen_ms INTEGER NOT NULL,
                PRIMARY KEY (rule_id, item_key),
                FOREIGN KEY (rule_id) REFERENCES cloud_watch_rules(id) ON DELETE CASCADE
            );
            ",
        )?;

        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN media_options_json TEXT", []);
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN auto_upload_json TEXT", []);
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN auto_upload_status TEXT", []);
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN auto_upload_note TEXT", []);
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN expected_hash TEXT", []);
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN computed_hash TEXT", []);
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN hash_verified INTEGER", []);
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN hash_algorithm TEXT", []);
        let _ = conn.execute(
            "ALTER TABLE tasks ADD COLUMN network_interrupted INTEGER NOT NULL DEFAULT 0",
            [],
        );
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN defender_scan_status TEXT", []);
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN defender_scan_note TEXT", []);
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN motw_applied INTEGER", []);
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN proxy_override TEXT", []);
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN mirror_urls_json TEXT", []);

        // Crash recovery: transition interrupted active tasks to Paused while preserving exact byte offsets
        conn.execute(
            "UPDATE tasks SET status = 'paused' WHERE status IN ('downloading', 'probing', 'verifying', 'queued')",
            [],
        )?;
        conn.execute(
            "UPDATE upload_records SET status = 'failed', error_message = COALESCE(error_message, '應用程式已重啟，上傳中斷') WHERE status = 'uploading'",
            [],
        )?;

        Ok(Arc::new(Self {
            conn: Mutex::new(conn),
        }))
    }

    /// Run a passive WAL checkpoint to keep the WAL file compact without blocking readers.
    pub fn checkpoint_wal(&self) {
        let conn = self.conn.lock();
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
    }

    pub fn load_settings(&self) -> Result<EngineSettings> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT value_json FROM settings WHERE key = 'engine'")?;
        let mut rows = stmt.query([])?;
        if let Some(row) = rows.next()? {
            let json_str: String = row.get(0)?;
            if let Ok(parsed) = serde_json::from_str::<EngineSettings>(&json_str) {
                return Ok(parsed);
            }
        }
        drop(rows);
        drop(stmt);

        let defaults = EngineSettings {
            default_save_dir: default_download_dir().to_string_lossy().to_string(),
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
            route_rules: Vec::new(),
            cookie_browser: String::new(),
            cookie_file: String::new(),
            smb_profiles: Vec::new(),
            schedule_enabled: false,
            schedule_start_hour: 1,
            schedule_end_hour: 7,
            schedule_offpeak_limit_bps: 0,
            schedule_peak_limit_bps: 5 * 1024 * 1024,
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
            doh_enabled: false,
            doh_provider: DohProvider::Cloudflare,
            doh_custom_url: String::new(),
            prefer_http3: false,
            speed_smoothing_mode: SpeedSmoothingMode::Balanced,
        };
        let serialized = serde_json::to_string(&defaults)?;
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('engine', ?1)",
            params![serialized],
        )?;
        Ok(defaults)
    }

    pub fn save_settings(&self, settings: &EngineSettings) -> Result<()> {
        let serialized = serde_json::to_string(settings)?;
        let conn = self.conn.lock();
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('engine', ?1)",
            params![serialized],
        )?;
        Ok(())
    }

    pub fn upsert_task_with_segments(&self, task: &DownloadTask) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;

        let headers_json = serde_json::to_string(&task.headers).unwrap_or_else(|_| "{}".to_string());
        let sha_verified_int = task.sha256_verified.map(|b| if b { 1i32 } else { 0i32 });
        let hash_verified_int = task.hash_verified.map(|b| if b { 1i32 } else { 0i32 });
        let motw_applied_int = task.motw_applied.map(|b| if b { 1i32 } else { 0i32 });
        let media_options_json: Option<String> = task
            .media_options
            .as_ref()
            .and_then(|opt| serde_json::to_string(opt).ok());
        let auto_upload_json: Option<String> = task
            .auto_upload
            .as_ref()
            .and_then(|opt| serde_json::to_string(opt).ok());
        let mirror_urls_json: String =
            serde_json::to_string(&task.mirror_urls).unwrap_or_else(|_| "[]".to_string());

        tx.execute(
            "
            INSERT INTO tasks (
                id, url, final_url, domain, filename, save_dir, category,
                total_bytes, downloaded_bytes, status, supports_range, sparse_allocated,
                etag, last_modified, mime_type,
                configured_max_connections, effective_max_connections, force_max_connections,
                speed_limit_bps, headers_json,
                expected_sha256, computed_sha256, sha256_verified,
                anti_ban_triggered, anti_ban_note, dynamic_splits_count,
                error_message, created_at_ms, completed_at_ms, media_options_json,
                auto_upload_json, auto_upload_status, auto_upload_note,
                expected_hash, computed_hash, hash_verified, hash_algorithm, network_interrupted,
                defender_scan_status, defender_scan_note, motw_applied,
                proxy_override, mirror_urls_json
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11, ?12,
                ?13, ?14, ?15,
                ?16, ?17, ?18,
                ?19, ?20,
                ?21, ?22, ?23,
                ?24, ?25, ?26,
                ?27, ?28, ?29, ?30,
                ?31, ?32, ?33,
                ?34, ?35, ?36, ?37, ?38,
                ?39, ?40, ?41,
                ?42, ?43
            )
            ON CONFLICT(id) DO UPDATE SET
                url = excluded.url,
                final_url = excluded.final_url,
                domain = excluded.domain,
                filename = excluded.filename,
                save_dir = excluded.save_dir,
                category = excluded.category,
                total_bytes = excluded.total_bytes,
                downloaded_bytes = excluded.downloaded_bytes,
                status = excluded.status,
                supports_range = excluded.supports_range,
                sparse_allocated = excluded.sparse_allocated,
                etag = excluded.etag,
                last_modified = excluded.last_modified,
                mime_type = excluded.mime_type,
                configured_max_connections = excluded.configured_max_connections,
                effective_max_connections = excluded.effective_max_connections,
                force_max_connections = excluded.force_max_connections,
                speed_limit_bps = excluded.speed_limit_bps,
                headers_json = excluded.headers_json,
                expected_sha256 = excluded.expected_sha256,
                computed_sha256 = excluded.computed_sha256,
                sha256_verified = excluded.sha256_verified,
                anti_ban_triggered = excluded.anti_ban_triggered,
                anti_ban_note = excluded.anti_ban_note,
                dynamic_splits_count = excluded.dynamic_splits_count,
                error_message = excluded.error_message,
                completed_at_ms = excluded.completed_at_ms,
                media_options_json = excluded.media_options_json,
                auto_upload_json = excluded.auto_upload_json,
                auto_upload_status = excluded.auto_upload_status,
                auto_upload_note = excluded.auto_upload_note,
                expected_hash = excluded.expected_hash,
                computed_hash = excluded.computed_hash,
                hash_verified = excluded.hash_verified,
                hash_algorithm = excluded.hash_algorithm,
                network_interrupted = excluded.network_interrupted,
                defender_scan_status = excluded.defender_scan_status,
                defender_scan_note = excluded.defender_scan_note,
                motw_applied = excluded.motw_applied,
                proxy_override = excluded.proxy_override,
                mirror_urls_json = excluded.mirror_urls_json
            ",
            params![
                task.id,
                task.url,
                task.final_url,
                task.domain,
                task.filename,
                task.save_dir,
                task.category.as_str(),
                task.total_bytes as i64,
                task.downloaded_bytes as i64,
                task.status.as_str(),
                task.supports_range as i32,
                task.sparse_allocated as i32,
                task.etag,
                task.last_modified,
                task.mime_type,
                task.configured_max_connections as i32,
                task.effective_max_connections as i32,
                task.force_max_connections as i32,
                task.speed_limit_bps as i64,
                headers_json,
                task.expected_sha256,
                task.computed_sha256,
                sha_verified_int,
                task.anti_ban_triggered as i32,
                task.anti_ban_note,
                task.dynamic_splits_count as i64,
                task.error_message,
                task.created_at_ms as i64,
                task.completed_at_ms.map(|v| v as i64),
                media_options_json,
                auto_upload_json,
                task.auto_upload_status,
                task.auto_upload_note,
                task.expected_hash,
                task.computed_hash,
                hash_verified_int,
                task.hash_algorithm,
                task.network_interrupted as i32,
                task.defender_scan_status,
                task.defender_scan_note,
                motw_applied_int,
                task.proxy_override,
                mirror_urls_json,
            ],
        )?;

        tx.execute("DELETE FROM segments WHERE task_id = ?1", params![task.id])?;
        if task.status != TaskStatus::Completed && !task.segments.is_empty() {
            let mut seg_stmt = tx.prepare(
                "INSERT INTO segments (task_id, seg_id, start_offset, current_offset, end_offset, state)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for seg in &task.segments {
                seg_stmt.execute(params![
                    task.id,
                    seg.id as i64,
                    seg.start_offset as i64,
                    seg.current_offset as i64,
                    seg.end_offset as i64,
                    seg.state.as_str(),
                ])?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    pub fn delete_task(&self, task_id: &str) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM tasks WHERE id = ?1", params![task_id])?;
        Ok(())
    }

    pub fn load_all_tasks(&self) -> Result<Vec<DownloadTask>> {
        let conn = self.conn.lock();

        let mut seg_map: HashMap<String, Vec<SegmentSnapshot>> = HashMap::new();
        {
            let mut seg_stmt = conn.prepare(
                "SELECT task_id, seg_id, start_offset, current_offset, end_offset, state
                 FROM segments ORDER BY seg_id ASC",
            )?;
            let rows = seg_stmt.query_map([], |row| {
                let task_id: String = row.get(0)?;
                let id = row.get::<_, i64>(1)? as u32;
                let start = row.get::<_, i64>(2)? as u64;
                let cur = row.get::<_, i64>(3)? as u64;
                let end = row.get::<_, i64>(4)? as u64;
                let st_str: String = row.get(5)?;
                let state = if end > start && cur >= end {
                    SegmentState::Completed
                } else {
                    SegmentState::from_db(&st_str)
                };
                Ok((
                    task_id,
                    SegmentSnapshot {
                        id,
                        start_offset: start,
                        current_offset: cur,
                        end_offset: end,
                        speed_bps: 0,
                        state,
                        retries: 0,
                        status_detail: if state == SegmentState::Completed {
                            "已完成".to_string()
                        } else {
                            "待續傳".to_string()
                        },
                    },
                ))
            })?;
            for item in rows {
                let (tid, seg) = item?;
                seg_map.entry(tid).or_default().push(seg);
            }
        }

        let mut stmt = conn.prepare(
            "SELECT
                id, url, final_url, domain, filename, save_dir, category,
                total_bytes, downloaded_bytes, status, supports_range, sparse_allocated,
                etag, last_modified, mime_type,
                configured_max_connections, effective_max_connections, force_max_connections,
                speed_limit_bps, headers_json,
                expected_sha256, computed_sha256, sha256_verified,
                anti_ban_triggered, anti_ban_note, dynamic_splits_count,
                error_message, created_at_ms, completed_at_ms, media_options_json,
                auto_upload_json, auto_upload_status, auto_upload_note,
                expected_hash, computed_hash, hash_verified, hash_algorithm, network_interrupted,
                defender_scan_status, defender_scan_note, motw_applied,
                proxy_override, mirror_urls_json
             FROM tasks ORDER BY created_at_ms DESC",
        )?;

        let tasks_iter = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let headers_json: String = row.get(19)?;
            let headers: HashMap<String, String> =
                serde_json::from_str(&headers_json).unwrap_or_default();
            let sha_ver: Option<i32> = row.get(22)?;
            let media_json: Option<String> = row.get(29)?;
            let media_options: Option<MediaTaskOptions> =
                media_json.and_then(|s| serde_json::from_str(&s).ok());
            let auto_upload_json: Option<String> = row.get(30)?;
            let auto_upload: Option<AutoUploadTarget> =
                auto_upload_json.and_then(|s| serde_json::from_str(&s).ok());
            let hash_ver: Option<i32> = row.get(35)?;
            let motw_int: Option<i32> = row.get(40)?;
            let mirror_json: Option<String> = row.get(42)?;
            let mirror_urls: Vec<String> = mirror_json
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();

            Ok(DownloadTask {
                id,
                url: row.get(1)?,
                final_url: row.get(2)?,
                domain: row.get(3)?,
                filename: row.get(4)?,
                save_dir: row.get(5)?,
                category: Category::from_db(&row.get::<_, String>(6)?),
                total_bytes: row.get::<_, i64>(7)?.max(0) as u64,
                downloaded_bytes: row.get::<_, i64>(8)?.max(0) as u64,
                speed_bps: 0,
                eta_seconds: None,
                status: TaskStatus::from_db(&row.get::<_, String>(9)?),
                supports_range: row.get::<_, i32>(10)? != 0,
                sparse_allocated: row.get::<_, i32>(11)? != 0,
                etag: row.get(12)?,
                last_modified: row.get(13)?,
                mime_type: row.get(14)?,
                configured_max_connections: (row.get::<_, i32>(15)?.clamp(1, 64)) as u8,
                effective_max_connections: (row.get::<_, i32>(16)?.clamp(1, 64)) as u8,
                active_connections: 0,
                force_max_connections: row.get::<_, i32>(17)? != 0,
                speed_limit_bps: row.get::<_, i64>(18)?.max(0) as u64,
                headers,
                expected_sha256: row.get(20)?,
                computed_sha256: row.get(21)?,
                sha256_verified: sha_ver.map(|v| v != 0),
                expected_hash: row.get(33)?,
                computed_hash: row.get(34)?,
                hash_verified: hash_ver.map(|v| v != 0),
                hash_algorithm: row.get(36)?,
                network_interrupted: row.get::<_, i32>(37)? != 0,
                anti_ban_triggered: row.get::<_, i32>(23)? != 0,
                anti_ban_note: row.get(24)?,
                dynamic_splits_count: row.get::<_, i64>(25)?.max(0) as u32,
                error_message: row.get(26)?,
                created_at_ms: row.get::<_, i64>(27)?.max(0) as u64,
                completed_at_ms: row.get::<_, Option<i64>>(28)?.map(|v| v.max(0) as u64),
                segments: Vec::new(),
                media_options,
                auto_upload,
                auto_upload_status: row.get(31)?,
                auto_upload_note: row.get(32)?,
                defender_scan_status: row.get(38)?,
                defender_scan_note: row.get(39)?,
                motw_applied: motw_int.map(|v| v != 0),
                proxy_override: row.get(41)?,
                mirror_urls,
            })
        })?;

        let mut list = Vec::new();
        for t in tasks_iter {
            let mut task = t?;
            if let Some(segs) = seg_map.remove(&task.id) {
                task.segments = segs;
            }
            list.push(task);
        }
        Ok(list)
    }

    pub fn upsert_upload_record(&self, r: &UploadRecord) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO upload_records (
                id, source_kind, target_kind, profile_id, target_label, remote_dir,
                local_path, filename, total_bytes, uploaded_bytes, status,
                error_message, created_at_ms, completed_at_ms, task_id
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
            ON CONFLICT(id) DO UPDATE SET
                source_kind = excluded.source_kind,
                target_kind = excluded.target_kind,
                profile_id = excluded.profile_id,
                target_label = excluded.target_label,
                remote_dir = excluded.remote_dir,
                local_path = excluded.local_path,
                filename = excluded.filename,
                total_bytes = excluded.total_bytes,
                uploaded_bytes = excluded.uploaded_bytes,
                status = excluded.status,
                error_message = excluded.error_message,
                created_at_ms = excluded.created_at_ms,
                completed_at_ms = excluded.completed_at_ms,
                task_id = excluded.task_id",
            params![
                r.id,
                r.source_kind,
                r.target_kind,
                r.profile_id,
                r.target_label,
                r.remote_dir,
                r.local_path,
                r.filename,
                r.total_bytes as i64,
                r.uploaded_bytes as i64,
                r.status,
                r.error_message,
                r.created_at_ms as i64,
                r.completed_at_ms.map(|v| v as i64),
                r.task_id,
            ],
        )?;
        Ok(())
    }

    pub fn load_all_upload_records(&self) -> Result<Vec<UploadRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, source_kind, target_kind, profile_id, target_label, remote_dir,
                    local_path, filename, total_bytes, uploaded_bytes, status,
                    error_message, created_at_ms, completed_at_ms, task_id
             FROM upload_records ORDER BY created_at_ms DESC LIMIT 200",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(UploadRecord {
                id: row.get(0)?,
                source_kind: row.get(1)?,
                target_kind: row.get(2)?,
                profile_id: row.get(3)?,
                target_label: row.get(4)?,
                remote_dir: row.get(5)?,
                local_path: row.get(6)?,
                filename: row.get(7)?,
                total_bytes: row.get::<_, i64>(8)?.max(0) as u64,
                uploaded_bytes: row.get::<_, i64>(9)?.max(0) as u64,
                status: row.get(10)?,
                error_message: row.get(11)?,
                created_at_ms: row.get::<_, i64>(12)?.max(0) as u64,
                completed_at_ms: row.get::<_, Option<i64>>(13)?.map(|v| v.max(0) as u64),
                task_id: row.get(14)?,
            })
        })?;
        let mut list = Vec::new();
        for item in rows {
            list.push(item?);
        }
        Ok(list)
    }

    pub fn delete_upload_record(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM upload_records WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn clear_finished_upload_records(&self) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM upload_records WHERE status != 'uploading'",
            [],
        )?;
        Ok(())
    }

    pub fn get_remote_cache(
        &self,
        cache_key: &str,
        now_ms: u64,
    ) -> Result<Option<RemoteCacheEntry>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT payload_json, next_page_token, updated_at_ms, expires_at_ms
             FROM remote_index_cache WHERE cache_key = ?1",
        )?;
        let mut rows = stmt.query(params![cache_key])?;
        if let Some(row) = rows.next()? {
            let expires = row.get::<_, i64>(3)?.max(0) as u64;
            if expires > now_ms {
                return Ok(Some(RemoteCacheEntry {
                    payload_json: row.get(0)?,
                    next_page_token: row.get(1)?,
                    updated_at_ms: row.get::<_, i64>(2)?.max(0) as u64,
                }));
            }
        }
        Ok(None)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn put_remote_cache(
        &self,
        cache_key: &str,
        target_kind: &str,
        profile_id: &str,
        folder_key: &str,
        payload_json: &str,
        next_page_token: Option<&str>,
        now_ms: u64,
        ttl_ms: u64,
    ) -> Result<()> {
        let conn = self.conn.lock();
        let expires_at_ms = now_ms.saturating_add(ttl_ms);
        conn.execute(
            "INSERT INTO remote_index_cache (
                cache_key, target_kind, profile_id, folder_key, payload_json,
                next_page_token, updated_at_ms, expires_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(cache_key) DO UPDATE SET
                payload_json = excluded.payload_json,
                next_page_token = excluded.next_page_token,
                updated_at_ms = excluded.updated_at_ms,
                expires_at_ms = excluded.expires_at_ms",
            params![
                cache_key,
                target_kind,
                profile_id,
                folder_key,
                payload_json,
                next_page_token,
                now_ms as i64,
                expires_at_ms as i64,
            ],
        )?;
        Ok(())
    }

    pub fn invalidate_remote_cache(
        &self,
        target_kind: &str,
        profile_id: Option<&str>,
    ) -> Result<()> {
        let conn = self.conn.lock();
        if let Some(pid) = profile_id {
            conn.execute(
                "DELETE FROM remote_index_cache WHERE target_kind = ?1 AND profile_id = ?2",
                params![target_kind, pid],
            )?;
        } else {
            conn.execute(
                "DELETE FROM remote_index_cache WHERE target_kind = ?1",
                params![target_kind],
            )?;
        }
        Ok(())
    }

    pub fn list_site_profiles(&self) -> Result<Vec<SiteProfile>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, domain_pattern, headers_json, cookie, user_agent, referer,
                    max_connections, enabled, updated_at_ms
             FROM site_profiles ORDER BY updated_at_ms DESC, name ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let headers_raw: String = row.get(3)?;
            let headers_plain = dpapi_unprotect_string(&headers_raw);
            let headers: HashMap<String, String> =
                serde_json::from_str(&headers_plain).unwrap_or_default();
            let cookie_raw: String = row.get(4)?;
            let cookie = dpapi_unprotect_string(&cookie_raw);
            let max_conn: Option<i32> = row.get(7)?;
            Ok(SiteProfile {
                id: row.get(0)?,
                name: row.get(1)?,
                domain_pattern: row.get(2)?,
                headers,
                cookie,
                user_agent: row.get(5)?,
                referer: row.get(6)?,
                max_connections: max_conn.map(|v| v.clamp(1, 64) as u8),
                enabled: row.get::<_, i32>(8)? != 0,
                updated_at_ms: row.get::<_, i64>(9)?.max(0) as u64,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item?);
        }
        Ok(out)
    }

    pub fn upsert_site_profile(&self, mut profile: SiteProfile) -> Result<SiteProfile> {
        profile.name = profile.name.trim().to_string();
        profile.domain_pattern = profile.domain_pattern.trim().to_string();
        if profile.domain_pattern.is_empty() {
            anyhow::bail!("網站設定檔的網域規則不可為空");
        }
        if profile.name.is_empty() {
            profile.name = profile.domain_pattern.clone();
        }
        if profile.id.trim().is_empty() {
            profile.id = uuid::Uuid::new_v4().to_string();
        } else {
            profile.id = profile.id.trim().to_string();
        }
        profile.max_connections = profile.max_connections.map(|c| c.clamp(1, 64));
        profile.updated_at_ms = crate::coordinator::now_ms();

        let headers_plain =
            serde_json::to_string(&profile.headers).unwrap_or_else(|_| "{}".to_string());
        let headers_protected = dpapi_protect_string(&headers_plain);
        let cookie_protected = dpapi_protect_string(&profile.cookie);

        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO site_profiles (
                id, name, domain_pattern, headers_json, cookie, user_agent, referer,
                max_connections, enabled, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                domain_pattern = excluded.domain_pattern,
                headers_json = excluded.headers_json,
                cookie = excluded.cookie,
                user_agent = excluded.user_agent,
                referer = excluded.referer,
                max_connections = excluded.max_connections,
                enabled = excluded.enabled,
                updated_at_ms = excluded.updated_at_ms",
            params![
                profile.id,
                profile.name,
                profile.domain_pattern,
                headers_protected,
                cookie_protected,
                profile.user_agent,
                profile.referer,
                profile.max_connections.map(|v| v as i32),
                profile.enabled as i32,
                profile.updated_at_ms as i64,
            ],
        )?;
        Ok(profile)
    }

    pub fn delete_site_profile(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM site_profiles WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn list_gdrive_accounts(&self) -> Result<Vec<GdriveAccountRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, email, display_name, client_id, client_secret, access_token,
                    refresh_token, expires_at_ms, storage_limit, storage_usage,
                    is_active, created_at_ms, updated_at_ms
             FROM gdrive_accounts
             ORDER BY is_active DESC, updated_at_ms DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            let cs_raw: Option<String> = row.get(4)?;
            let cs = cs_raw
                .map(|s| dpapi_unprotect_string(&s))
                .filter(|s| !s.is_empty());
            let at_raw: String = row.get(5)?;
            let at = dpapi_unprotect_string(&at_raw);
            let rt_raw: Option<String> = row.get(6)?;
            let rt = rt_raw
                .map(|s| dpapi_unprotect_string(&s))
                .filter(|s| !s.is_empty());
            Ok(GdriveAccountRecord {
                id: row.get(0)?,
                email: row.get(1)?,
                display_name: row.get(2)?,
                client_id: row.get(3)?,
                client_secret: cs,
                access_token: at,
                refresh_token: rt,
                expires_at_ms: row.get::<_, i64>(7)?.max(0) as u64,
                storage_limit: row.get::<_, Option<i64>>(8)?.map(|v| v.max(0) as u64),
                storage_usage: row.get::<_, Option<i64>>(9)?.map(|v| v.max(0) as u64),
                is_active: row.get::<_, i32>(10)? != 0,
                created_at_ms: row.get::<_, i64>(11)?.max(0) as u64,
                updated_at_ms: row.get::<_, i64>(12)?.max(0) as u64,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item?);
        }
        Ok(out)
    }

    pub fn get_gdrive_account(&self, id: &str) -> Result<Option<GdriveAccountRecord>> {
        Ok(self
            .list_gdrive_accounts()?
            .into_iter()
            .find(|a| a.id == id))
    }

    pub fn get_active_gdrive_account(&self) -> Result<Option<GdriveAccountRecord>> {
        let list = self.list_gdrive_accounts()?;
        Ok(list
            .iter()
            .find(|a| a.is_active)
            .cloned()
            .or_else(|| list.into_iter().next()))
    }

    pub fn upsert_gdrive_account(&self, mut acc: GdriveAccountRecord) -> Result<GdriveAccountRecord> {
        let now = crate::coordinator::now_ms();
        if acc.id.trim().is_empty() {
            acc.id = uuid::Uuid::new_v4().to_string();
        } else {
            acc.id = acc.id.trim().to_string();
        }
        if acc.created_at_ms == 0 {
            acc.created_at_ms = now;
        }
        acc.updated_at_ms = now;

        let cs_enc = acc
            .client_secret
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(dpapi_protect_string);
        let at_enc = dpapi_protect_string(&acc.access_token);
        let rt_enc = acc
            .refresh_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(dpapi_protect_string);

        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        if acc.is_active {
            tx.execute("UPDATE gdrive_accounts SET is_active = 0", [])?;
        }
        tx.execute(
            "INSERT INTO gdrive_accounts (
                id, email, display_name, client_id, client_secret, access_token,
                refresh_token, expires_at_ms, storage_limit, storage_usage,
                is_active, created_at_ms, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(id) DO UPDATE SET
                email = excluded.email,
                display_name = excluded.display_name,
                client_id = excluded.client_id,
                client_secret = COALESCE(excluded.client_secret, gdrive_accounts.client_secret),
                access_token = excluded.access_token,
                refresh_token = COALESCE(excluded.refresh_token, gdrive_accounts.refresh_token),
                expires_at_ms = excluded.expires_at_ms,
                storage_limit = excluded.storage_limit,
                storage_usage = excluded.storage_usage,
                is_active = excluded.is_active,
                updated_at_ms = excluded.updated_at_ms",
            params![
                acc.id,
                acc.email,
                acc.display_name,
                acc.client_id,
                cs_enc,
                at_enc,
                rt_enc,
                acc.expires_at_ms as i64,
                acc.storage_limit.map(|v| v as i64),
                acc.storage_usage.map(|v| v as i64),
                acc.is_active as i32,
                acc.created_at_ms as i64,
                acc.updated_at_ms as i64,
            ],
        )?;
        tx.commit()?;
        Ok(acc)
    }

    pub fn set_active_gdrive_account(&self, id: &str) -> Result<GdriveAccountRecord> {
        {
            let mut conn = self.conn.lock();
            let tx = conn.transaction()?;
            let updated = tx.execute(
                "UPDATE gdrive_accounts SET is_active = CASE WHEN id = ?1 THEN 1 ELSE 0 END",
                params![id],
            )?;
            let exists: i64 = tx.query_row(
                "SELECT COUNT(*) FROM gdrive_accounts WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )?;
            if exists == 0 || updated == 0 {
                anyhow::bail!("找不到指定的 Google Drive 帳號: {id}");
            }
            tx.commit()?;
        }
        self.get_gdrive_account(id)?
            .context("切換 Google Drive 帳號後無法載入資料")
    }

    pub fn update_gdrive_account_tokens(
        &self,
        id: &str,
        access_token: &str,
        refresh_token: Option<&str>,
        expires_at_ms: u64,
    ) -> Result<()> {
        let now = crate::coordinator::now_ms();
        let at_enc = dpapi_protect_string(access_token);
        let rt_enc = refresh_token
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(dpapi_protect_string);
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE gdrive_accounts
             SET access_token = ?2,
                 refresh_token = COALESCE(?3, refresh_token),
                 expires_at_ms = ?4,
                 updated_at_ms = ?5
             WHERE id = ?1",
            params![id, at_enc, rt_enc, expires_at_ms as i64, now as i64],
        )?;
        Ok(())
    }

    pub fn delete_gdrive_account(&self, id: &str) -> Result<Option<GdriveAccountRecord>> {
        {
            let mut conn = self.conn.lock();
            let tx = conn.transaction()?;
            tx.execute("DELETE FROM gdrive_accounts WHERE id = ?1", params![id])?;
            let active_count: i64 = tx.query_row(
                "SELECT COUNT(*) FROM gdrive_accounts WHERE is_active = 1",
                [],
                |r| r.get(0),
            )?;
            if active_count == 0 {
                tx.execute(
                    "UPDATE gdrive_accounts SET is_active = 1
                     WHERE id = (SELECT id FROM gdrive_accounts ORDER BY updated_at_ms DESC LIMIT 1)",
                    [],
                )?;
            }
            tx.commit()?;
        }
        self.get_active_gdrive_account()
    }

    pub fn list_ai_providers(&self) -> Result<Vec<AiProviderConfig>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, provider, base_url, api_key, model, enabled, is_active, redact_secrets, updated_at_ms
             FROM ai_providers
             ORDER BY is_active DESC, updated_at_ms DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            let enc_key: String = row.get(4)?;
            let raw_key = if enc_key.trim().is_empty() {
                String::new()
            } else {
                dpapi_unprotect_string(&enc_key)
            };
            Ok(AiProviderConfig {
                id: row.get(0)?,
                name: row.get(1)?,
                provider: AiProviderKind::from_db(&row.get::<_, String>(2)?),
                base_url: row.get(3)?,
                api_key: raw_key,
                model: row.get(5)?,
                enabled: row.get::<_, i32>(6)? != 0,
                is_active: row.get::<_, i32>(7)? != 0,
                redact_secrets: row.get::<_, i32>(8)? != 0,
                updated_at_ms: row.get::<_, i64>(9)?.max(0) as u64,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item?);
        }
        Ok(out)
    }

    pub fn get_active_ai_provider(&self) -> Result<Option<AiProviderConfig>> {
        let list = self.list_ai_providers()?;
        Ok(list
            .iter()
            .find(|p| p.enabled && p.is_active)
            .cloned()
            .or_else(|| list.into_iter().find(|p| p.enabled)))
    }

    pub fn upsert_ai_provider(&self, mut cfg: AiProviderConfig) -> Result<AiProviderConfig> {
        let now = crate::coordinator::now_ms();
        if cfg.id.trim().is_empty() {
            cfg.id = uuid::Uuid::new_v4().to_string();
        } else {
            cfg.id = cfg.id.trim().to_string();
        }
        cfg.updated_at_ms = now;
        if cfg.base_url.trim().is_empty() {
            cfg.base_url = cfg.provider.default_base_url().to_string();
        }
        if cfg.model.trim().is_empty() {
            cfg.model = cfg.provider.default_model().to_string();
        }

        let enc_key = if cfg.api_key.trim().is_empty() {
            String::new()
        } else {
            dpapi_protect_string(cfg.api_key.trim())
        };

        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        if cfg.is_active {
            tx.execute("UPDATE ai_providers SET is_active = 0", [])?;
        }
        tx.execute(
            "INSERT INTO ai_providers (
                id, name, provider, base_url, api_key, model, enabled, is_active, redact_secrets, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                provider = excluded.provider,
                base_url = excluded.base_url,
                api_key = CASE WHEN excluded.api_key = '' THEN ai_providers.api_key ELSE excluded.api_key END,
                model = excluded.model,
                enabled = excluded.enabled,
                is_active = excluded.is_active,
                redact_secrets = excluded.redact_secrets,
                updated_at_ms = excluded.updated_at_ms",
            params![
                cfg.id,
                cfg.name,
                cfg.provider.as_db(),
                cfg.base_url,
                enc_key,
                cfg.model,
                cfg.enabled as i32,
                cfg.is_active as i32,
                cfg.redact_secrets as i32,
                cfg.updated_at_ms as i64,
            ],
        )?;
        tx.commit()?;
        Ok(cfg)
    }

    pub fn delete_ai_provider(&self, id: &str) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM ai_providers WHERE id = ?1", params![id])?;
        let active_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM ai_providers WHERE is_active = 1",
            [],
            |r| r.get(0),
        )?;
        if active_count == 0 {
            tx.execute(
                "UPDATE ai_providers SET is_active = 1
                 WHERE id = (SELECT id FROM ai_providers WHERE enabled = 1 ORDER BY updated_at_ms DESC LIMIT 1)",
                [],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // ========================================================================
    // #05 Cloud Watch Folder CRUD & Seen Cache
    // ========================================================================

    pub fn list_cloud_watch_rules(&self) -> Result<Vec<CloudWatchRule>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, enabled, target_kind, profile_id, folder_id_or_path, save_dir,
                    include_globs, exclude_globs, poll_interval_secs, max_connections, recursive,
                    last_sync_ms, last_status, last_error, created_at_ms, updated_at_ms
             FROM cloud_watch_rules
             ORDER BY created_at_ms DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            let tk_str: String = row.get(3)?;
            let target_kind = match tk_str.to_ascii_lowercase().as_str() {
                "gdrive" => RemoteTargetKind::Gdrive,
                "webdav" => RemoteTargetKind::Webdav,
                "local" => RemoteTargetKind::Local,
                "smb" => RemoteTargetKind::Smb,
                _ => RemoteTargetKind::Webdav,
            };
            let mc: Option<i64> = row.get(10)?;
            Ok(CloudWatchRule {
                id: row.get(0)?,
                name: row.get(1)?,
                enabled: row.get::<_, i32>(2)? != 0,
                target_kind,
                profile_id: row.get(4)?,
                folder_id_or_path: row.get(5)?,
                save_dir: row.get(6)?,
                include_globs: row.get(7)?,
                exclude_globs: row.get(8)?,
                poll_interval_secs: row.get::<_, i64>(9)?.max(30) as u64,
                max_connections: mc.map(|v| v.clamp(1, 64) as u8),
                recursive: row.get::<_, i32>(11)? != 0,
                last_sync_ms: row.get::<_, Option<i64>>(12)?.map(|v| v.max(0) as u64),
                last_status: row.get(13)?,
                last_error: row.get(14)?,
                created_at_ms: row.get::<_, i64>(15)?.max(0) as u64,
                updated_at_ms: row.get::<_, i64>(16)?.max(0) as u64,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn upsert_cloud_watch_rule(&self, mut rule: CloudWatchRule) -> Result<CloudWatchRule> {
        let now = crate::coordinator::now_ms();
        if rule.id.trim().is_empty() {
            rule.id = uuid::Uuid::new_v4().to_string();
        } else {
            rule.id = rule.id.trim().to_string();
        }
        if rule.created_at_ms == 0 {
            rule.created_at_ms = now;
        }
        rule.updated_at_ms = now;
        rule.poll_interval_secs = rule.poll_interval_secs.max(30);
        if rule.last_status.trim().is_empty() {
            rule.last_status = "idle".to_string();
        }

        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO cloud_watch_rules (
                id, name, enabled, target_kind, profile_id, folder_id_or_path, save_dir,
                include_globs, exclude_globs, poll_interval_secs, max_connections, recursive,
                last_sync_ms, last_status, last_error, created_at_ms, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                enabled = excluded.enabled,
                target_kind = excluded.target_kind,
                profile_id = excluded.profile_id,
                folder_id_or_path = excluded.folder_id_or_path,
                save_dir = excluded.save_dir,
                include_globs = excluded.include_globs,
                exclude_globs = excluded.exclude_globs,
                poll_interval_secs = excluded.poll_interval_secs,
                max_connections = excluded.max_connections,
                recursive = excluded.recursive,
                updated_at_ms = excluded.updated_at_ms",
            params![
                rule.id,
                rule.name,
                rule.enabled as i32,
                rule.target_kind.as_str(),
                rule.profile_id,
                rule.folder_id_or_path,
                rule.save_dir,
                rule.include_globs,
                rule.exclude_globs,
                rule.poll_interval_secs as i64,
                rule.max_connections.map(|v| v as i64),
                rule.recursive as i32,
                rule.last_sync_ms.map(|v| v as i64),
                rule.last_status,
                rule.last_error,
                rule.created_at_ms as i64,
                rule.updated_at_ms as i64,
            ],
        )?;
        Ok(rule)
    }

    pub fn update_cloud_watch_sync_state(
        &self,
        rule_id: &str,
        synced_at_ms: u64,
        status: &str,
        error: Option<&str>,
    ) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE cloud_watch_rules
             SET last_sync_ms = ?2, last_status = ?3, last_error = ?4, updated_at_ms = ?2
             WHERE id = ?1",
            params![rule_id, synced_at_ms as i64, status, error],
        )?;
        Ok(())
    }

    pub fn delete_cloud_watch_rule(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM cloud_watch_rules WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn list_cloud_watch_seen(&self, rule_id: &str) -> Result<HashMap<String, String>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT item_key, version_sig FROM cloud_watch_seen WHERE rule_id = ?1",
        )?;
        let rows = stmt.query_map(params![rule_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut map = HashMap::new();
        for item in rows {
            let (k, v) = item?;
            map.insert(k, v);
        }
        Ok(map)
    }

    pub fn mark_cloud_watch_seen(
        &self,
        rule_id: &str,
        item_key: &str,
        version_sig: &str,
        filename: &str,
        enqueued_task_id: Option<&str>,
        seen_ms: u64,
    ) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO cloud_watch_seen (rule_id, item_key, version_sig, filename, enqueued_task_id, first_seen_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(rule_id, item_key) DO UPDATE SET
                version_sig = excluded.version_sig,
                filename = excluded.filename,
                enqueued_task_id = excluded.enqueued_task_id,
                first_seen_ms = excluded.first_seen_ms",
            params![
                rule_id,
                item_key,
                version_sig,
                filename,
                enqueued_task_id,
                seen_ms as i64
            ],
        )?;
        Ok(())
    }

    // ========================================================================
    // #17 Telegram Bot DPAPI Config & #19 Cloud Sync Config
    // ========================================================================

    pub fn load_telegram_bot_config_raw(&self) -> Result<TelegramBotConfig> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT value_json FROM settings WHERE key = 'telegram_bot'")?;
        let mut rows = stmt.query([])?;
        if let Some(row) = rows.next()? {
            let raw_json: String = row.get(0)?;
            if let Ok(mut cfg) = serde_json::from_str::<TelegramBotConfig>(&raw_json) {
                if !cfg.bot_token.trim().is_empty() {
                    cfg.bot_token = dpapi_unprotect_string(&cfg.bot_token);
                }
                cfg.has_token = !cfg.bot_token.trim().is_empty();
                return Ok(cfg);
            }
        }
        Ok(TelegramBotConfig {
            enabled: false,
            bot_token: String::new(),
            has_token: false,
            allowed_chat_ids: Vec::new(),
            notify_on_complete: true,
        })
    }

    pub fn load_telegram_bot_config_masked(&self) -> Result<TelegramBotConfig> {
        let mut cfg = self.load_telegram_bot_config_raw()?;
        cfg.has_token = !cfg.bot_token.trim().is_empty();
        cfg.bot_token = mask_bot_token(&cfg.bot_token);
        Ok(cfg)
    }

    pub fn save_telegram_bot_config(&self, mut cfg: TelegramBotConfig) -> Result<TelegramBotConfig> {
        let prev = self.load_telegram_bot_config_raw()?;
        let trimmed = cfg.bot_token.trim().to_string();
        let raw_token = if trimmed.is_empty() || trimmed.contains("****") {
            prev.bot_token
        } else {
            trimmed
        };

        let mut stored = cfg.clone();
        stored.has_token = !raw_token.is_empty();
        stored.bot_token = if raw_token.is_empty() {
            String::new()
        } else {
            dpapi_protect_string(&raw_token)
        };

        let serialized = serde_json::to_string(&stored)?;
        {
            let conn = self.conn.lock();
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('telegram_bot', ?1)",
                params![serialized],
            )?;
        }

        cfg.has_token = !raw_token.is_empty();
        cfg.bot_token = mask_bot_token(&raw_token);
        Ok(cfg)
    }

    pub fn load_cloud_sync_config(&self) -> Result<CloudSyncTargetConfig> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT value_json FROM settings WHERE key = 'cloud_sync'")?;
        let mut rows = stmt.query([])?;
        if let Some(row) = rows.next()? {
            let raw_json: String = row.get(0)?;
            if let Ok(cfg) = serde_json::from_str::<CloudSyncTargetConfig>(&raw_json) {
                return Ok(cfg);
            }
        }
        Ok(CloudSyncTargetConfig::default())
    }

    pub fn save_cloud_sync_config(&self, mut cfg: CloudSyncTargetConfig) -> Result<CloudSyncTargetConfig> {
        if cfg.target_kind.trim().is_empty() {
            cfg.target_kind = "gdrive_appdata".to_string();
        }
        if cfg.remote_path.trim().is_empty() {
            cfg.remote_path = crate::cloud_sync_snapshot::DEFAULT_WEBDAV_SYNC_PATH.to_string();
        }
        let serialized = serde_json::to_string(&cfg)?;
        let conn = self.conn.lock();
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('cloud_sync', ?1)",
            params![serialized],
        )?;
        Ok(cfg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_site_profiles_crud_and_remote_cache() -> Result<()> {
        let tmp = std::env::temp_dir().join(format!("fluxget_storage_{}", uuid::Uuid::new_v4()));
        let db = tmp.join("fluxget.sqlite3");
        let st = Storage::open(&db)?;

        let mut hdrs = HashMap::new();
        hdrs.insert("X-Token".to_string(), "secret_tok".to_string());
        let saved = st.upsert_site_profile(SiteProfile {
            id: String::new(),
            name: "MyCDN".to_string(),
            domain_pattern: "*.cdn.example.com".to_string(),
            headers: hdrs,
            cookie: "sid=abc123".to_string(),
            user_agent: "CustomUA/1.0".to_string(),
            referer: "https://cdn.example.com".to_string(),
            max_connections: Some(12),
            enabled: true,
            updated_at_ms: 0,
        })?;
        assert!(!saved.id.is_empty());

        let list = st.list_site_profiles()?;
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].cookie, "sid=abc123");
        assert_eq!(
            list[0].headers.get("X-Token").map(String::as_str),
            Some("secret_tok")
        );

        st.delete_site_profile(&saved.id)?;
        assert!(st.list_site_profiles()?.is_empty());

        st.put_remote_cache(
            "gdrive|root",
            "gdrive",
            "",
            "root",
            "[{\"id\":\"1\"}]",
            Some("tok2"),
            1000,
            5000,
        )?;
        assert!(st.get_remote_cache("gdrive|root", 3000)?.is_some());
        assert!(st.get_remote_cache("gdrive|root", 7000)?.is_none());

        st.invalidate_remote_cache("gdrive", None)?;
        assert!(st.get_remote_cache("gdrive|root", 2000)?.is_none());

        let _ = std::fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn test_gdrive_accounts_multi_crud_and_active_fallback() -> Result<()> {
        let tmp = std::env::temp_dir().join(format!("fluxget_gdacc_{}", uuid::Uuid::new_v4()));
        let db = tmp.join("fluxget.sqlite3");
        let st = Storage::open(&db)?;

        let a1 = st.upsert_gdrive_account(GdriveAccountRecord {
            id: "acc_1".to_string(),
            email: "one@example.com".to_string(),
            display_name: "Account One".to_string(),
            client_id: "cid_1".to_string(),
            client_secret: Some("sec_1".to_string()),
            access_token: "at_1".to_string(),
            refresh_token: Some("rt_1".to_string()),
            expires_at_ms: 9_999_999,
            storage_limit: Some(1000),
            storage_usage: Some(250),
            is_active: true,
            created_at_ms: 0,
            updated_at_ms: 0,
        })?;
        assert_eq!(a1.id, "acc_1");

        let _a2 = st.upsert_gdrive_account(GdriveAccountRecord {
            id: "acc_2".to_string(),
            email: "two@example.com".to_string(),
            display_name: "Account Two".to_string(),
            client_id: "cid_2".to_string(),
            client_secret: None,
            access_token: "at_2".to_string(),
            refresh_token: Some("rt_2".to_string()),
            expires_at_ms: 8_888_888,
            storage_limit: None,
            storage_usage: None,
            is_active: true,
            created_at_ms: 0,
            updated_at_ms: 0,
        })?;

        let list = st.list_gdrive_accounts()?;
        assert_eq!(list.len(), 2);
        let active = st.get_active_gdrive_account()?.unwrap();
        assert_eq!(active.id, "acc_2");
        assert_eq!(active.access_token, "at_2");

        let switched = st.set_active_gdrive_account("acc_1")?;
        assert!(switched.is_active);
        assert_eq!(switched.client_secret.as_deref(), Some("sec_1"));
        assert_eq!(st.get_active_gdrive_account()?.unwrap().id, "acc_1");

        st.update_gdrive_account_tokens("acc_1", "at_1_new", None, 11_111_111)?;
        let refreshed = st.get_gdrive_account("acc_1")?.unwrap();
        assert_eq!(refreshed.access_token, "at_1_new");
        assert_eq!(refreshed.refresh_token.as_deref(), Some("rt_1"));

        let fallback = st.delete_gdrive_account("acc_1")?.unwrap();
        assert_eq!(fallback.id, "acc_2");
        assert!(fallback.is_active);

        assert!(st.delete_gdrive_account("acc_2")?.is_none());
        let _ = std::fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn test_ai_providers_dpapi_crud() -> Result<()> {
        let tmp = std::env::temp_dir().join(format!("fluxget_ai_{}", uuid::Uuid::new_v4()));
        let db = tmp.join("fluxget.sqlite3");
        let st = Storage::open(&db)?;

        let p1 = st.upsert_ai_provider(AiProviderConfig {
            id: "openai-main".to_string(),
            name: "OpenAI Main".to_string(),
            provider: AiProviderKind::Openai,
            base_url: String::new(),
            api_key: "sk-secret-111".to_string(),
            model: String::new(),
            enabled: true,
            is_active: true,
            redact_secrets: true,
            updated_at_ms: 0,
        })?;
        assert_eq!(p1.base_url, "https://api.openai.com/v1");
        assert_eq!(p1.model, "gpt-4o-mini");

        let p2 = st.upsert_ai_provider(AiProviderConfig {
            id: "ollama-local".to_string(),
            name: "Ollama".to_string(),
            provider: AiProviderKind::Ollama,
            base_url: "http://127.0.0.1:11434".to_string(),
            api_key: String::new(),
            model: "qwen2.5:7b".to_string(),
            enabled: true,
            is_active: true,
            redact_secrets: true,
            updated_at_ms: 0,
        })?;
        assert_eq!(p2.id, "ollama-local");

        let list = st.list_ai_providers()?;
        assert_eq!(list.len(), 2);
        let active = st.get_active_ai_provider()?.unwrap();
        assert_eq!(active.id, "ollama-local");

        let loaded_p1 = list.into_iter().find(|p| p.id == "openai-main").unwrap();
        assert_eq!(loaded_p1.api_key, "sk-secret-111");
        assert!(!loaded_p1.is_active);

        st.delete_ai_provider("ollama-local")?;
        assert_eq!(st.get_active_ai_provider()?.unwrap().id, "openai-main");

        let _ = std::fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn test_cloud_watch_and_telegram_storage() -> Result<()> {
        let tmp = std::env::temp_dir().join(format!("fluxget_cw_{}", uuid::Uuid::new_v4()));
        let db = tmp.join("fluxget.sqlite3");
        let st = Storage::open(&db)?;

        let rule = st.upsert_cloud_watch_rule(CloudWatchRule {
            id: String::new(),
            name: "GDrive Watch".to_string(),
            enabled: true,
            target_kind: RemoteTargetKind::Gdrive,
            profile_id: "acc1".to_string(),
            folder_id_or_path: "folder_xyz".to_string(),
            save_dir: String::new(),
            include_globs: "*.gguf".to_string(),
            exclude_globs: "*.tmp".to_string(),
            poll_interval_secs: 15, // clamped to 30
            max_connections: Some(8),
            recursive: false,
            last_sync_ms: None,
            last_status: "idle".to_string(),
            last_error: None,
            created_at_ms: 0,
            updated_at_ms: 0,
        })?;
        assert_eq!(rule.poll_interval_secs, 30);

        st.mark_cloud_watch_seen(&rule.id, "item1", "1024|2026-12-01", "a.gguf", Some("t1"), 1234)?;
        let seen = st.list_cloud_watch_seen(&rule.id)?;
        assert_eq!(seen.get("item1").map(String::as_str), Some("1024|2026-12-01"));

        st.delete_cloud_watch_rule(&rule.id)?;
        assert!(st.list_cloud_watch_rules()?.is_empty());

        let saved_tg = st.save_telegram_bot_config(TelegramBotConfig {
            enabled: true,
            bot_token: "123456:ABCDEF_SECRET_TOKEN".to_string(),
            has_token: false,
            allowed_chat_ids: vec![987654321],
            notify_on_complete: true,
        })?;
        assert!(saved_tg.has_token);
        assert!(saved_tg.bot_token.contains("****"));
        let raw_tg = st.load_telegram_bot_config_raw()?;
        assert_eq!(raw_tg.bot_token, "123456:ABCDEF_SECRET_TOKEN");

        let _ = std::fs::remove_dir_all(&tmp);
        Ok(())
    }
}
