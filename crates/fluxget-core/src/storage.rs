use crate::models::{
    AutoUploadTarget, Category, DownloadTask, DuplicateAction, EngineSettings, MediaTaskOptions,
    SegmentSnapshot, SegmentState, TaskStatus, UploadRecord, DEFAULT_CONNECTIONS,
};
use crate::platform::default_download_dir;
use anyhow::{Context, Result};
use parking_lot::Mutex;
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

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
            ",
        )?;

        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN media_options_json TEXT", []);
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN auto_upload_json TEXT", []);
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN auto_upload_status TEXT", []);
        let _ = conn.execute("ALTER TABLE tasks ADD COLUMN auto_upload_note TEXT", []);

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
        let media_options_json: Option<String> = task
            .media_options
            .as_ref()
            .and_then(|opt| serde_json::to_string(opt).ok());
        let auto_upload_json: Option<String> = task
            .auto_upload
            .as_ref()
            .and_then(|opt| serde_json::to_string(opt).ok());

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
                auto_upload_json, auto_upload_status, auto_upload_note
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11, ?12,
                ?13, ?14, ?15,
                ?16, ?17, ?18,
                ?19, ?20,
                ?21, ?22, ?23,
                ?24, ?25, ?26,
                ?27, ?28, ?29, ?30,
                ?31, ?32, ?33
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
                auto_upload_note = excluded.auto_upload_note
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
                auto_upload_json, auto_upload_status, auto_upload_note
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
}
