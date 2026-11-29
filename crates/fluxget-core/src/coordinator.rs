use crate::disk::{compute_file_sha256, finalize_part_file, BufferedSegmentWriter, RandomAccessFile};
use crate::limiter::{HostPool, TokenBucketLimiter};
use crate::models::{
    compute_smart_connections, Category, DownloadTask, EngineSettings, LogLevel, ProbeRequest,
    SegmentSnapshot, SegmentState, TaskDetailSnapshot, TaskStatus, TaskTuningUpdate,
    WorkerLogEntry, MAX_CONNECTIONS, MIN_CONNECTIONS,
};
use crate::platform::{get_available_disk_space, sanitize_windows_filename};
use crate::probe::{build_request_headers, probe_url};
use crate::storage::Storage;
use anyhow::Result;
use futures_util::StreamExt;
use parking_lot::{Mutex, RwLock};
use reqwest::header::{IF_RANGE, RANGE};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

pub const MIN_SPLIT_BYTES: u64 = 512 * 1024; // 512 KB minimum half-chunk when dynamically splitting
pub const MAX_LOG_ENTRIES: usize = 250;
pub const SPEED_HISTORY_LEN: usize = 60;
pub const MAX_WORKER_RETRIES: u32 = 8;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub struct LiveSegment {
    pub id: u32,
    pub start: u64,
    pub current: AtomicU64,
    pub end: AtomicU64,
    pub window_bytes: AtomicU64,
    pub ema_speed_bps: AtomicU64,
    pub retries: AtomicU32,
    pub assigned: AtomicBool,
    pub state: Mutex<(SegmentState, String)>,
}

impl LiveSegment {
    pub fn new(id: u32, start: u64, current: u64, end: u64, state: SegmentState, detail: &str) -> Arc<Self> {
        Arc::new(Self {
            id,
            start,
            current: AtomicU64::new(current),
            end: AtomicU64::new(end),
            window_bytes: AtomicU64::new(0),
            ema_speed_bps: AtomicU64::new(0),
            retries: AtomicU32::new(0),
            assigned: AtomicBool::new(false),
            state: Mutex::new((state, detail.to_string())),
        })
    }

    pub fn set_state(&self, st: SegmentState, detail: impl Into<String>) {
        let mut g = self.state.lock();
        *g = (st, detail.into());
    }

    pub fn snapshot(&self) -> SegmentSnapshot {
        let (state, status_detail) = self.state.lock().clone();
        SegmentSnapshot {
            id: self.id,
            start_offset: self.start,
            current_offset: self.current.load(Ordering::Acquire),
            end_offset: self.end.load(Ordering::Acquire),
            speed_bps: self.ema_speed_bps.load(Ordering::Relaxed),
            state,
            retries: self.retries.load(Ordering::Relaxed),
            status_detail,
        }
    }
}

pub struct ManagedTask {
    pub meta: RwLock<DownloadTask>,
    pub segments: Mutex<Vec<Arc<LiveSegment>>>,
    pub next_seg_id: AtomicU32,
    pub configured_max: AtomicU8,
    pub effective_max: AtomicU8,
    pub force_max: AtomicBool,
    pub active_workers: AtomicU8,
    pub dynamic_splits: AtomicU32,
    pub anti_ban_triggered: AtomicBool,
    pub task_limiter: Arc<TokenBucketLimiter>,
    pub window_bytes: AtomicU64,
    pub ema_speed_bps: AtomicU64,
    pub speed_history: Mutex<VecDeque<u64>>,
    pub logs: Mutex<VecDeque<WorkerLogEntry>>,
    pub log_seq: AtomicU64,
    pub cancel_token: Mutex<Option<CancellationToken>>,
    pub wake_notify: Notify,
    pub removed: AtomicBool,
}

impl ManagedTask {
    pub fn from_model(task: DownloadTask) -> Arc<Self> {
        let mut live_segs = Vec::with_capacity(task.segments.len());
        let mut max_id = 0u32;
        for s in &task.segments {
            max_id = max_id.max(s.id);
            live_segs.push(LiveSegment::new(
                s.id,
                s.start_offset,
                s.current_offset,
                s.end_offset,
                s.state,
                &s.status_detail,
            ));
        }

        let cfg_max = task.configured_max_connections.clamp(MIN_CONNECTIONS, MAX_CONNECTIONS);
        let eff_max = task.effective_max_connections.clamp(MIN_CONNECTIONS, MAX_CONNECTIONS);
        let force = task.force_max_connections;
        let speed_limit = task.speed_limit_bps;
        let splits = task.dynamic_splits_count;
        let anti_ban = task.anti_ban_triggered;

        let mut hist = VecDeque::with_capacity(SPEED_HISTORY_LEN);
        for _ in 0..SPEED_HISTORY_LEN {
            hist.push_back(0);
        }

        let instance = Arc::new(Self {
            meta: RwLock::new(task),
            segments: Mutex::new(live_segs),
            next_seg_id: AtomicU32::new(max_id + 1),
            configured_max: AtomicU8::new(cfg_max),
            effective_max: AtomicU8::new(eff_max),
            force_max: AtomicBool::new(force),
            active_workers: AtomicU8::new(0),
            dynamic_splits: AtomicU32::new(splits),
            anti_ban_triggered: AtomicBool::new(anti_ban),
            task_limiter: TokenBucketLimiter::new(speed_limit),
            window_bytes: AtomicU64::new(0),
            ema_speed_bps: AtomicU64::new(0),
            speed_history: Mutex::new(hist),
            logs: Mutex::new(VecDeque::with_capacity(MAX_LOG_ENTRIES)),
            log_seq: AtomicU64::new(1),
            cancel_token: Mutex::new(None),
            wake_notify: Notify::new(),
            removed: AtomicBool::new(false),
        });

        instance.push_log(
            LogLevel::Info,
            "Engine",
            "任務已載入就緒，等待排程或使用者操作",
        );
        instance
    }

    pub fn push_log(&self, level: LogLevel, source: impl Into<String>, message: impl Into<String>) {
        let seq = self.log_seq.fetch_add(1, Ordering::Relaxed);
        let entry = WorkerLogEntry {
            seq,
            timestamp_ms: now_ms(),
            level,
            source: source.into(),
            message: message.into(),
        };
        let mut logs = self.logs.lock();
        if logs.len() >= MAX_LOG_ENTRIES {
            logs.pop_front();
        }
        logs.push_back(entry);
    }

    pub fn tick_telemetry(&self, dt_secs: f64) -> DownloadTask {
        let status = self.meta.read().status;
        let is_active = status == TaskStatus::Downloading;

        // Update per-segment speeds and total downloaded bytes
        let mut seg_snapshots = Vec::new();
        let mut sum_downloaded = 0u64;
        {
            let segs = self.segments.lock();
            for s in segs.iter() {
                let delta = s.window_bytes.swap(0, Ordering::Relaxed);
                let inst_bps = if dt_secs > 0.0 {
                    (delta as f64 / dt_secs) as u64
                } else {
                    0
                };
                let prev = s.ema_speed_bps.load(Ordering::Relaxed);
                let next_bps = if !is_active || !s.assigned.load(Ordering::Relaxed) {
                    0
                } else if prev == 0 {
                    inst_bps
                } else {
                    ((prev as f64 * 0.65) + (inst_bps as f64 * 0.35)) as u64
                };
                s.ema_speed_bps.store(next_bps, Ordering::Relaxed);

                let snap = s.snapshot();
                sum_downloaded += snap.current_offset.saturating_sub(snap.start_offset);
                seg_snapshots.push(snap);
            }
        }
        seg_snapshots.sort_by_key(|s| s.start_offset);

        let task_delta = self.window_bytes.swap(0, Ordering::Relaxed);
        let inst_task_bps = if dt_secs > 0.0 {
            (task_delta as f64 / dt_secs) as u64
        } else {
            0
        };
        let prev_task_bps = self.ema_speed_bps.load(Ordering::Relaxed);
        let smoothed_bps = if !is_active {
            0
        } else if prev_task_bps == 0 {
            inst_task_bps
        } else {
            ((prev_task_bps as f64 * 0.7) + (inst_task_bps as f64 * 0.3)) as u64
        };
        self.ema_speed_bps.store(smoothed_bps, Ordering::Relaxed);

        let mut meta = self.meta.write();
        if !seg_snapshots.is_empty() && meta.status != TaskStatus::Completed {
            meta.downloaded_bytes = sum_downloaded.min(meta.total_bytes.max(sum_downloaded));
        }
        meta.speed_bps = smoothed_bps;
        meta.configured_max_connections = self.configured_max.load(Ordering::Relaxed);
        meta.effective_max_connections = self.effective_max.load(Ordering::Relaxed);
        meta.force_max_connections = self.force_max.load(Ordering::Relaxed);
        meta.active_connections = self.active_workers.load(Ordering::Relaxed);
        meta.speed_limit_bps = self.task_limiter.rate_bps();
        meta.dynamic_splits_count = self.dynamic_splits.load(Ordering::Relaxed);
        meta.anti_ban_triggered = self.anti_ban_triggered.load(Ordering::Relaxed);
        meta.eta_seconds = if is_active && smoothed_bps > 0 && meta.total_bytes > meta.downloaded_bytes {
            Some((meta.total_bytes - meta.downloaded_bytes) / smoothed_bps)
        } else {
            None
        };
        meta.segments = seg_snapshots;
        meta.clone()
    }

    pub fn record_1s_history(&self) {
        let bps = self.ema_speed_bps.load(Ordering::Relaxed);
        let mut hist = self.speed_history.lock();
        if hist.len() >= SPEED_HISTORY_LEN {
            hist.pop_front();
        }
        hist.push_back(bps);
    }

    pub fn detail_snapshot(&self) -> TaskDetailSnapshot {
        let id = self.meta.read().id.clone();
        TaskDetailSnapshot {
            task_id: id,
            speed_history: self.speed_history.lock().iter().copied().collect(),
            logs: self.logs.lock().iter().cloned().collect(),
        }
    }

    pub fn apply_tuning(&self, update: TaskTuningUpdate, smart_quota: bool) {
        if let Some(force) = update.force_max_connections {
            self.force_max.store(force, Ordering::Release);
            self.meta.write().force_max_connections = force;
        }
        if let Some(max_c) = update.max_connections {
            let clamped = max_c.clamp(MIN_CONNECTIONS, MAX_CONNECTIONS);
            self.configured_max.store(clamped, Ordering::Release);
            let (total, supports_range) = {
                let m = self.meta.read();
                (Some(m.total_bytes), m.supports_range)
            };
            let eff = compute_smart_connections(
                total,
                supports_range,
                clamped,
                smart_quota,
                self.force_max.load(Ordering::Acquire),
            );
            self.effective_max.store(eff, Ordering::Release);
            self.anti_ban_triggered.store(false, Ordering::Release);
            {
                let mut m = self.meta.write();
                m.configured_max_connections = clamped;
                m.effective_max_connections = eff;
                m.anti_ban_triggered = false;
                m.anti_ban_note = None;
            }
            self.push_log(
                LogLevel::Info,
                "Tuning",
                format!("使用者即時調整最大線程上限為 {clamped} (實際生效: {eff} 線程)"),
            );
            self.wake_notify.notify_one();
        }
        if let Some(limit) = update.speed_limit_bps {
            self.task_limiter.set_rate_bps(limit);
            self.meta.write().speed_limit_bps = limit;
            let msg = if limit == 0 {
                "已解除此任務單獨限速 (全速模式)".to_string()
            } else {
                format!("已設定此任務單獨限速為 {:.2} MB/s", limit as f64 / 1_048_576.0)
            };
            self.push_log(LogLevel::Info, "Limiter", msg);
        }
    }

    pub fn trigger_anti_ban(&self, status_code: u16, worker_id: u32) {
        let prev = self.effective_max.load(Ordering::Acquire);
        let downgraded = (prev / 2).max(1);
        self.effective_max.store(downgraded, Ordering::Release);
        self.anti_ban_triggered.store(true, Ordering::Release);
        let note = format!(
            "偵測到伺服器限流 (HTTP {status_code})，已自動由 {prev} 線程降檔至 {downgraded} 線程保護 IP"
        );
        self.meta.write().anti_ban_note = Some(note.clone());
        self.push_log(
            LogLevel::Warn,
            format!("Worker #{worker_id}"),
            format!("🛡️ 防封鎖保護觸發：{note}"),
        );
    }

    pub fn request_stop(&self) {
        if let Some(tok) = self.cancel_token.lock().take() {
            tok.cancel();
        }
    }
}

pub struct CoordinatorDeps {
    pub client: reqwest::Client,
    pub insecure_client: reqwest::Client,
    pub storage: Arc<Storage>,
    pub global_limiter: Arc<TokenBucketLimiter>,
    pub host_pool: Arc<HostPool>,
    pub settings: Arc<RwLock<EngineSettings>>,
    pub scheduler_notify: Arc<Notify>,
}

fn is_non_retryable_error(err_str: &str) -> bool {
    let lower = err_str.to_ascii_lowercase();
    lower.contains("401")
        || lower.contains("403")
        || lower.contains("404")
        || lower.contains("410")
        || lower.contains("剩餘空間不足")
        || lower.contains("略過重複")
}

/// Executes the complete download lifecycle for a single `ManagedTask`:
/// Probe -> NTFS Sparse Setup -> Gradual Ramp-up -> Dynamic Work-Stealing -> SHA-256 Verify -> Atomic Rename.
pub async fn run_task_coordinator(task: Arc<ManagedTask>, deps: Arc<CoordinatorDeps>) {
    let token = CancellationToken::new();
    *task.cancel_token.lock() = Some(token.clone());

    let mut attempt: u8 = 0;
    let result = loop {
        let res = execute_task_inner(task.clone(), deps.clone(), token.clone()).await;
        match res {
            Err(ref err) if !token.is_cancelled() => {
                let err_str = format!("{err:#}");
                let max_retries = deps.settings.read().auto_retry_count.min(5);
                if attempt < max_retries && !is_non_retryable_error(&err_str) {
                    attempt += 1;
                    let delay_secs = (3u64.saturating_pow((attempt - 1) as u32)).min(60);
                    task.active_workers.store(0, Ordering::Release);
                    task.meta.write().speed_bps = 0;
                    task.push_log(
                        LogLevel::Warn,
                        "Retry",
                        format!(
                            "🔄 偵測到暫時性錯誤，將於 {delay_secs} 秒後自動重試（第 {attempt}/{max_retries} 次）：{err_str}"
                        ),
                    );
                    tokio::select! {
                        _ = token.cancelled() => break Ok(Outcome::Cancelled),
                        _ = tokio::time::sleep(Duration::from_secs(delay_secs)) => {}
                    }
                    continue;
                }
                break res;
            }
            other => break other,
        }
    };

    task.active_workers.store(0, Ordering::Release);
    *task.cancel_token.lock() = None;

    match result {
        Ok(Outcome::Completed) => {
            task.push_log(
                LogLevel::Success,
                "Coordinator",
                "✅ 全區段零合併校驗完成，已原子重新命名為正式檔案！",
            );
        }
        Ok(Outcome::Cancelled) => {
            let mut m = task.meta.write();
            if m.status == TaskStatus::Downloading || m.status == TaskStatus::Probing {
                m.status = TaskStatus::Paused;
            }
            m.speed_bps = 0;
            drop(m);
            task.push_log(
                LogLevel::Info,
                "Coordinator",
                "⏸️ 任務已安全暫停，所有分段位元組偏移已寫入 SQLite WAL",
            );
        }
        Err(err) => {
            if token.is_cancelled() {
                let mut m = task.meta.write();
                if m.status != TaskStatus::Completed {
                    m.status = TaskStatus::Paused;
                }
            } else {
                let err_str = format!("{err:#}");
                {
                    let mut m = task.meta.write();
                    m.status = TaskStatus::Error;
                    m.error_message = Some(err_str.clone());
                    m.speed_bps = 0;
                }
                task.push_log(LogLevel::Error, "Coordinator", format!("❌ 任務失敗: {err_str}"));
            }
        }
    }

    let snapshot = task.tick_telemetry(0.0);
    let _ = deps.storage.upsert_task_with_segments(&snapshot);
    deps.scheduler_notify.notify_one();
}

enum Outcome {
    Completed,
    Cancelled,
}

async fn execute_task_inner(
    task: Arc<ManagedTask>,
    deps: Arc<CoordinatorDeps>,
    token: CancellationToken,
) -> Result<Outcome> {
    // Step 1: Probe if metadata hasn't been probed yet (or total_bytes == 0)
    let needs_probe = {
        let m = task.meta.read();
        m.total_bytes == 0 && m.segments.is_empty()
    };

    if needs_probe {
        {
            let mut m = task.meta.write();
            m.status = TaskStatus::Probing;
            m.error_message = None;
        }
        let (url, headers) = {
            let m = task.meta.read();
            (m.url.clone(), m.headers.clone())
        };
        task.push_log(
            LogLevel::Info,
            "Probe",
            format!("發送探測請求 GET Range: bytes=0-0 -> {url}"),
        );

        let allow_insecure = headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("X-FluxGet-Insecure-Tls"));
        let probe_client = if allow_insecure {
            &deps.insecure_client
        } else {
            &deps.client
        };
        let probe_req = ProbeRequest { url, headers };
        let probe_res = tokio::select! {
            _ = token.cancelled() => return Ok(Outcome::Cancelled),
            r = probe_url(probe_client, &probe_req) => r?,
        };

        let (smart_quota, auto_cat) = {
            let s = deps.settings.read();
            (s.smart_size_quota, s.auto_categorize)
        };
        let cfg_max = task.configured_max.load(Ordering::Acquire);
        let force_max = task.force_max.load(Ordering::Acquire);
        let eff = compute_smart_connections(
            probe_res.total_bytes,
            probe_res.supports_range,
            cfg_max,
            smart_quota,
            force_max,
        );
        task.effective_max.store(eff, Ordering::Release);

        {
            let mut m = task.meta.write();
            m.final_url = probe_res.final_url.clone();
            m.domain = probe_res.domain.clone();
            let probed_clean = sanitize_windows_filename(&probe_res.filename);
            let should_update_name = m.filename.is_empty()
                || m.filename == "探测中..."
                || m.filename == "download.bin"
                || (!m.filename.contains('.') && probed_clean.contains('.'));
            if should_update_name && !probed_clean.is_empty() {
                m.filename = probed_clean;
                m.category = Category::from_filename(&m.filename);
                let s_guard = deps.settings.read();
                if let Some(routed) = crate::engine::match_auto_route_rule(
                    &s_guard.route_rules,
                    &m.domain,
                    &m.filename,
                ) {
                    m.save_dir = routed;
                } else if auto_cat {
                    let base = PathBuf::from(&s_guard.default_save_dir);
                    m.save_dir = base.join(m.category.subfolder_name()).to_string_lossy().to_string();
                }
            }
            m.total_bytes = probe_res.total_bytes.unwrap_or(0);
            m.supports_range = probe_res.supports_range;
            m.etag = probe_res.etag.clone();
            m.last_modified = probe_res.last_modified.clone();
            m.mime_type = probe_res.mime_type.clone();
            m.effective_max_connections = eff;
        }

        // Disk space pre-check after probe determines file size
        if let Some(tb) = probe_res.total_bytes.filter(|&v| v > 0) {
            let save_dir_check = task.meta.read().save_dir.clone();
            if let Some(free_bytes) = get_available_disk_space(std::path::Path::new(&save_dir_check)) {
                if free_bytes < tb {
                    let req_mb = tb as f64 / 1_048_576.0;
                    let free_mb = free_bytes as f64 / 1_048_576.0;
                    anyhow::bail!(
                        "目標磁碟剩餘空間不足（需要 {req_mb:.1} MB，目前僅剩 {free_mb:.1} MB），請更換儲存目錄或釋放空間後重試"
                    );
                }
            }
        }

        task.push_log(
            LogLevel::Success,
            "Probe",
            format!(
                "HTTP {} | 檔案大小: {:.2} MB | Range 支援: {} | ETag: {} | 核定併發: {} 線程",
                probe_res.status_code,
                probe_res.total_bytes.unwrap_or(0) as f64 / 1_048_576.0,
                if probe_res.supports_range { "是 (206)" } else { "否 (單線串流)" },
                probe_res.etag.as_deref().unwrap_or("無"),
                eff
            ),
        );
    }

    if token.is_cancelled() {
        return Ok(Outcome::Cancelled);
    }

    // Step 2: Open / Pre-allocate `.fluxpart` sparse file
    let (save_dir, filename, total_bytes, supports_range, has_existing_progress) = {
        let m = task.meta.read();
        let segs = task.segments.lock();
        let any_progress = segs.iter().any(|s| s.current.load(Ordering::Acquire) > s.start);
        (
            PathBuf::from(&m.save_dir),
            m.filename.clone(),
            m.total_bytes,
            m.supports_range,
            any_progress,
        )
    };

    let part_path = save_dir.join(format!("{filename}.fluxpart"));
    let truncate = !has_existing_progress;
    let alloc_size = if supports_range && total_bytes > 0 {
        Some(total_bytes)
    } else {
        None
    };

    let disk = RandomAccessFile::open_or_create(&part_path, alloc_size, truncate)?;
    {
        let mut m = task.meta.write();
        m.sparse_allocated = disk.is_sparse();
        m.status = TaskStatus::Downloading;
        m.error_message = None;
    }

    if truncate {
        task.push_log(
            LogLevel::Info,
            "DiskIO",
            format!(
                "已配置零合併暫存檔 {}.fluxpart (Sparse 模式: {})",
                filename,
                if disk.is_sparse() { "啟用" } else { "標準" }
            ),
        );
    } else {
        task.push_log(
            LogLevel::Info,
            "DiskIO",
            format!("已掛載既有斷點暫存檔 {}.fluxpart，準備無縫續傳", filename),
        );
    }

    // Step 3: Build initial segments if empty
    {
        let mut segs = task.segments.lock();
        if segs.is_empty() {
            if !supports_range || total_bytes == 0 {
                let s = LiveSegment::new(1, 0, 0, total_bytes, SegmentState::Idle, "準備串流");
                segs.push(s);
                task.next_seg_id.store(2, Ordering::Release);
            } else {
                let eff = task.effective_max.load(Ordering::Acquire).max(1) as u64;
                // Ensure each initial segment is at least MIN_SPLIT_BYTES (512 KB)
                let max_by_size = (total_bytes / MIN_SPLIT_BYTES).max(1);
                let init_count = eff.min(max_by_size).clamp(1, MAX_CONNECTIONS as u64);
                let base_chunk = total_bytes / init_count;
                for i in 0..init_count {
                    let start = i * base_chunk;
                    let end = if i + 1 == init_count {
                        total_bytes
                    } else {
                        (i + 1) * base_chunk
                    };
                    segs.push(LiveSegment::new(
                        (i + 1) as u32,
                        start,
                        start,
                        end,
                        SegmentState::Idle,
                        "佇列待命",
                    ));
                }
                task.next_seg_id
                    .store((init_count + 1) as u32, Ordering::Release);
            }
        } else {
            for s in segs.iter() {
                s.assigned.store(false, Ordering::Release);
                let cur = s.current.load(Ordering::Acquire);
                let end = s.end.load(Ordering::Acquire);
                if supports_range && end > s.start && cur >= end {
                    s.set_state(SegmentState::Completed, "已完成");
                } else {
                    s.set_state(SegmentState::Idle, "待續傳");
                }
            }
        }
    }

    // Persist initial segmented layout immediately
    let init_snap = task.tick_telemetry(0.0);
    let _ = deps.storage.upsert_task_with_segments(&init_snap);

    // Step 4: Gradual Ramp-up + Dynamic Work-Stealing Supervision Loop
    let gradual_ramp = deps.settings.read().gradual_ramp_up;
    let ramp_steps: &[u8] = &[1, 4, 8, 16, 32, 64];
    let mut ramp_idx: usize = if gradual_ramp { 0 } else { ramp_steps.len() - 1 };
    let mut last_ramp_advance = std::time::Instant::now();
    let mut last_db_checkpoint = std::time::Instant::now();

    let mut worker_handles = tokio::task::JoinSet::new();

    loop {
        if token.is_cancelled() {
            worker_handles.abort_all();
            while worker_handles.join_next().await.is_some() {}
            return Ok(Outcome::Cancelled);
        }

        // Advance Gradual Ramp-up wave every 180ms unless anti-ban triggered
        let target_eff = task.effective_max.load(Ordering::Acquire).max(1);
        if !task.anti_ban_triggered.load(Ordering::Acquire)
            && ramp_idx + 1 < ramp_steps.len()
            && last_ramp_advance.elapsed() >= Duration::from_millis(180)
        {
            let prev_cap = ramp_steps[ramp_idx].min(target_eff);
            ramp_idx += 1;
            let next_cap = ramp_steps[ramp_idx].min(target_eff);
            last_ramp_advance = std::time::Instant::now();
            if next_cap > prev_cap {
                task.push_log(
                    LogLevel::Info,
                    "RampUp",
                    format!("🚀 階梯式平滑升檔：併發視窗擴展至 {next_cap} 線程"),
                );
            }
        }

        let current_allowed = ramp_steps[ramp_idx].min(target_eff);

        // Spawn workers for Idle segments OR Dynamically Steal from slowest active segment
        while (worker_handles.len() as u8) < current_allowed {
            if let Some(idle_seg) = claim_next_idle_segment(&task, supports_range) {
                spawn_segment_worker(
                    &mut worker_handles,
                    task.clone(),
                    idle_seg,
                    disk.clone(),
                    deps.clone(),
                    token.clone(),
                );
            } else if supports_range && total_bytes > 0 {
                if let Some(stolen_seg) = try_dynamic_work_steal(&task) {
                    spawn_segment_worker(
                        &mut worker_handles,
                        task.clone(),
                        stolen_seg,
                        disk.clone(),
                        deps.clone(),
                        token.clone(),
                    );
                } else {
                    break;
                }
            } else {
                break;
            }
        }

        // Periodic SQLite WAL checkpoint every 500ms
        if last_db_checkpoint.elapsed() >= Duration::from_millis(500) {
            let snap = task.meta.read().clone();
            let _ = deps.storage.upsert_task_with_segments(&snap);
            last_db_checkpoint = std::time::Instant::now();
        }

        // Check if all segments are completed and no workers remain
        if worker_handles.is_empty() && all_segments_completed(&task, supports_range) {
            break;
        }

        let ramp_pending = !task.anti_ban_triggered.load(Ordering::Acquire)
            && ramp_idx + 1 < ramp_steps.len()
            && ramp_steps[ramp_idx] < target_eff;
        let wait_timeout = if ramp_pending {
            Duration::from_millis(90)
        } else {
            Duration::from_millis(250)
        };

        tokio::select! {
            _ = token.cancelled() => {
                worker_handles.abort_all();
                while worker_handles.join_next().await.is_some() {}
                return Ok(Outcome::Cancelled);
            }
            _ = task.wake_notify.notified() => {}
            _ = tokio::time::sleep(wait_timeout) => {}
            Some(join_res) = worker_handles.join_next(), if !worker_handles.is_empty() => {
                match join_res {
                    Ok(Ok(())) => {}
                    Ok(Err(worker_err)) => {
                        if token.is_cancelled() {
                            return Ok(Outcome::Cancelled);
                        }
                        // Fatal worker error after exhausting retries
                        worker_handles.abort_all();
                        while worker_handles.join_next().await.is_some() {}
                        return Err(worker_err);
                    }
                    Err(join_err) if !join_err.is_cancelled() => {
                        worker_handles.abort_all();
                        return Err(anyhow::anyhow!("Worker 異常終止: {join_err}"));
                    }
                    Err(_) => {}
                }
            }
        }
    }

    // Step 5: Sync disk, finalize rename, and compute optional/automatic SHA-256
    {
        let mut m = task.meta.write();
        m.status = TaskStatus::Verifying;
        m.speed_bps = 0;
        if m.total_bytes == 0 {
            // Single-stream unknown length: compute actual bytes downloaded
            let segs = task.segments.lock();
            let total_actual: u64 = segs
                .iter()
                .map(|s| s.current.load(Ordering::Acquire).saturating_sub(s.start))
                .sum();
            m.total_bytes = total_actual;
            m.downloaded_bytes = total_actual;
        } else {
            m.downloaded_bytes = m.total_bytes;
        }
    }

    let disk_sync = disk.clone();
    tokio::task::spawn_blocking(move || disk_sync.sync_data()).await??;
    drop(disk);

    let final_path = finalize_part_file(&part_path, &save_dir, &filename)?;
    let final_filename = final_path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or(filename);

    // Compute SHA-256 automatically if expected_sha256 is set OR file <= 256 MB
    let (expected_sha, should_hash) = {
        let m = task.meta.read();
        let expected = m.expected_sha256.clone().filter(|s| !s.trim().is_empty());
        let auto_hash = expected.is_some() || m.total_bytes <= 256 * 1024 * 1024;
        (expected, auto_hash)
    };

    if should_hash {
        task.push_log(LogLevel::Info, "Verifier", "正在執行串流 SHA-256 完整性雜湊計算...");
        let digest = compute_file_sha256(final_path.clone()).await?;
        let verified = expected_sha
            .as_ref()
            .map(|exp| exp.trim().eq_ignore_ascii_case(&digest));

        if let Some(false) = verified {
            anyhow::bail!(
                "SHA-256 校驗不符！預期: {}，實際: {}",
                expected_sha.unwrap_or_default(),
                digest
            );
        }
        let mut m = task.meta.write();
        m.computed_sha256 = Some(digest.clone());
        m.sha256_verified = verified.or(Some(true));
        drop(m);
        task.push_log(LogLevel::Success, "Verifier", format!("SHA-256: {digest}"));
    }

    {
        let mut m = task.meta.write();
        m.filename = final_filename;
        m.status = TaskStatus::Completed;
        m.completed_at_ms = Some(now_ms());
        m.eta_seconds = Some(0);
    }

    Ok(Outcome::Completed)
}

fn claim_next_idle_segment(
    task: &Arc<ManagedTask>,
    supports_range: bool,
) -> Option<Arc<LiveSegment>> {
    let segs = task.segments.lock();
    for s in segs.iter() {
        if s.assigned.load(Ordering::Acquire) {
            continue;
        }
        let cur = s.current.load(Ordering::Acquire);
        let end = s.end.load(Ordering::Acquire);
        let st = s.state.lock().0;
        if st == SegmentState::Completed {
            continue;
        }
        if supports_range && end > 0 && cur >= end {
            s.set_state(SegmentState::Completed, "已完成");
            continue;
        }
        s.assigned.store(true, Ordering::Release);
        s.set_state(SegmentState::Connecting, "建立連線中");
        return Some(s.clone());
    }
    None
}

/// IDM-style Dynamic Work-Stealing: finds the active worker with the largest remaining byte span
/// and atomically truncates its `end` boundary in-flight without dropping its existing TCP stream!
fn try_dynamic_work_steal(task: &Arc<ManagedTask>) -> Option<Arc<LiveSegment>> {
    let mut segs = task.segments.lock();
    let mut best_idx: Option<usize> = None;
    let mut best_rem: u64 = 0;

    for (idx, s) in segs.iter().enumerate() {
        if !s.assigned.load(Ordering::Acquire) {
            continue;
        }
        let cur = s.current.load(Ordering::Acquire);
        let end = s.end.load(Ordering::Acquire);
        let rem = end.saturating_sub(cur);
        if rem >= MIN_SPLIT_BYTES * 2 && rem > best_rem {
            best_rem = rem;
            best_idx = Some(idx);
        }
    }

    let victim_idx = best_idx?;
    let victim = segs[victim_idx].clone();
    let cur = victim.current.load(Ordering::Acquire);
    let old_end = victim.end.load(Ordering::Acquire);
    let rem = old_end.saturating_sub(cur);
    if rem < MIN_SPLIT_BYTES * 2 {
        return None;
    }

    // Align split point to 4 KB NTFS cluster boundary when possible
    let raw_mid = cur + rem / 2;
    let aligned_mid = (raw_mid / 4096) * 4096;
    let mid = if aligned_mid > cur + MIN_SPLIT_BYTES / 2 && aligned_mid + MIN_SPLIT_BYTES / 2 < old_end
    {
        aligned_mid
    } else {
        raw_mid
    };

    // Atomically truncate victim's upper bound so victim keeps its warm TCP stream and stops cleanly at `mid`
    victim.end.store(mid, Ordering::Release);

    let new_id = task.next_seg_id.fetch_add(1, Ordering::Relaxed);
    let stolen = LiveSegment::new(
        new_id,
        mid,
        mid,
        old_end,
        SegmentState::Stealing,
        "動態切分支援中",
    );
    stolen.assigned.store(true, Ordering::Release);
    segs.push(stolen.clone());

    task.dynamic_splits.fetch_add(1, Ordering::Relaxed);
    task.push_log(
        LogLevel::Info,
        format!("Worker #{new_id}"),
        format!(
            "⚡ 動態切分支援：接手 Worker #{} 後半段 [{:.2} MB - {:.2} MB]",
            victim.id,
            mid as f64 / 1_048_576.0,
            old_end as f64 / 1_048_576.0
        ),
    );

    Some(stolen)
}

fn all_segments_completed(task: &Arc<ManagedTask>, supports_range: bool) -> bool {
    let segs = task.segments.lock();
    if segs.is_empty() {
        return false;
    }
    segs.iter().all(|s| {
        if s.assigned.load(Ordering::Acquire) {
            return false;
        }
        let st = s.state.lock().0;
        if st == SegmentState::Completed {
            return true;
        }
        if supports_range {
            let cur = s.current.load(Ordering::Acquire);
            let end = s.end.load(Ordering::Acquire);
            end > 0 && cur >= end
        } else {
            false
        }
    })
}

fn spawn_segment_worker(
    join_set: &mut tokio::task::JoinSet<Result<()>>,
    task: Arc<ManagedTask>,
    seg: Arc<LiveSegment>,
    disk: Arc<RandomAccessFile>,
    deps: Arc<CoordinatorDeps>,
    token: CancellationToken,
) {
    task.active_workers.fetch_add(1, Ordering::AcqRel);
    join_set.spawn(async move {
        let res = run_segment_worker(task.clone(), seg.clone(), disk, deps, token).await;
        seg.assigned.store(false, Ordering::Release);
        seg.ema_speed_bps.store(0, Ordering::Relaxed);
        task.active_workers.fetch_sub(1, Ordering::AcqRel);
        task.wake_notify.notify_one();
        res
    });
}

async fn run_segment_worker(
    task: Arc<ManagedTask>,
    seg: Arc<LiveSegment>,
    disk: Arc<RandomAccessFile>,
    deps: Arc<CoordinatorDeps>,
    token: CancellationToken,
) -> Result<()> {
    let (url, domain, supports_range, etag, custom_headers) = {
        let m = task.meta.read();
        (
            m.final_url.clone(),
            m.domain.clone(),
            m.supports_range,
            m.etag.clone(),
            m.headers.clone(),
        )
    };

    // Respect per-domain connection cap (HostPool)
    seg.set_state(SegmentState::Connecting, "等待網域連線配額");
    let _host_permit = tokio::select! {
        _ = token.cancelled() => {
            seg.set_state(SegmentState::Idle, "已暫停");
            return Ok(());
        }
        permit = deps.host_pool.acquire(&domain) => permit,
    };

    let base_headers = build_request_headers(&custom_headers);
    let allow_insecure = custom_headers
        .keys()
        .any(|k| k.eq_ignore_ascii_case("X-FluxGet-Insecure-Tls"));
    let http_client = if allow_insecure {
        &deps.insecure_client
    } else {
        &deps.client
    };

    loop {
        if token.is_cancelled() {
            seg.set_state(SegmentState::Idle, "已暫停");
            return Ok(());
        }

        let start_cur = seg.current.load(Ordering::Acquire);
        let target_end = seg.end.load(Ordering::Acquire);
        if supports_range && target_end > 0 && start_cur >= target_end {
            seg.set_state(SegmentState::Completed, "已完成");
            return Ok(());
        }

        seg.set_state(SegmentState::Connecting, "TLS / HTTP 交握中");

        let mut req_builder = http_client.get(&url).headers(base_headers.clone());
        if supports_range && target_end > start_cur {
            let inclusive_end = target_end - 1;
            req_builder = req_builder.header(RANGE, format!("bytes={start_cur}-{inclusive_end}"));
            // Send strong ETag in If-Range when resuming non-zero offsets
            if start_cur > 0 {
                if let Some(ref tag) = etag {
                    if !tag.starts_with("W/") {
                        req_builder = req_builder.header(IF_RANGE, tag.as_str());
                    }
                }
            }
        }

        let send_res = tokio::select! {
            _ = token.cancelled() => {
                seg.set_state(SegmentState::Idle, "已暫停");
                return Ok(());
            }
            r = req_builder.send() => r,
        };

        let resp = match send_res {
            Ok(r) => r,
            Err(net_err) => {
                handle_worker_retry(
                    &task,
                    &seg,
                    &token,
                    format!("網路連線中斷: {net_err}"),
                    false,
                )
                .await?;
                continue;
            }
        };

        let status = resp.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS
            || status == reqwest::StatusCode::SERVICE_UNAVAILABLE
        {
            task.trigger_anti_ban(status.as_u16(), seg.id);
            // If current active workers exceed the newly downgraded limit, yield this segment cleanly back to Idle
            let active = task.active_workers.load(Ordering::Acquire);
            let allowed = task.effective_max.load(Ordering::Acquire);
            if active > allowed {
                seg.set_state(SegmentState::Idle, "防封鎖降檔釋放連線");
                return Ok(());
            }
            handle_worker_retry(
                &task,
                &seg,
                &token,
                format!("伺服器限流 HTTP {}", status.as_u16()),
                true,
            )
            .await?;
            continue;
        }

        if !status.is_success() {
            if status.is_server_error() {
                handle_worker_retry(
                    &task,
                    &seg,
                    &token,
                    format!("伺服器暫時錯誤 HTTP {}", status.as_u16()),
                    false,
                )
                .await?;
                continue;
            }
            seg.set_state(SegmentState::Error, format!("HTTP {}", status.as_u16()));
            anyhow::bail!("Worker #{} 收到不可恢復錯誤 HTTP {}", seg.id, status.as_u16());
        }

        // Safety check: if we requested a non-zero byte offset, server MUST return 206 Partial Content
        if supports_range && start_cur > 0 && status != reqwest::StatusCode::PARTIAL_CONTENT {
            seg.set_state(SegmentState::Error, "伺服器拒絕分段續傳 (回傳 200)");
            anyhow::bail!(
                "遠端檔案已變更或不支援非零偏移續傳 (請求偏移 {start_cur} 卻收到 HTTP 200)"
            );
        }

        seg.set_state(SegmentState::Downloading, "高速接收資料中");
        let mut writer = BufferedSegmentWriter::new(disk.clone(), start_cur);
        let mut stream = resp.bytes_stream();
        let mut stream_err: Option<String> = None;

        loop {
            let next_item = tokio::select! {
                _ = token.cancelled() => {
                    let _ = writer.flush().await;
                    seg.set_state(SegmentState::Idle, "已暫停");
                    return Ok(());
                }
                item = stream.next() => item,
            };

            let Some(chunk_res) = next_item else {
                break;
            };

            let chunk = match chunk_res {
                Ok(c) => c,
                Err(e) => {
                    stream_err = Some(format!("串流讀取中斷: {e}"));
                    break;
                }
            };

            if chunk.is_empty() {
                continue;
            }

            let cur = seg.current.load(Ordering::Acquire);
            let live_end = seg.end.load(Ordering::Acquire);

            if supports_range && live_end > 0 && cur >= live_end {
                break;
            }

            let usable = if supports_range && live_end > 0 {
                (live_end - cur).min(chunk.len() as u64) as usize
            } else {
                chunk.len()
            };

            if usable == 0 {
                break;
            }

            // Dual-layer Token Bucket Rate Limiting (Global + Per-Task)
            deps.global_limiter.consume(usable).await;
            task.task_limiter.consume(usable).await;

            if let Err(io_err) = writer.write(cur, &chunk[..usable]).await {
                let _ = writer.flush().await;
                seg.set_state(SegmentState::Error, "磁碟寫入失敗");
                return Err(io_err.into());
            }

            let new_cur = cur + usable as u64;
            seg.current.store(new_cur, Ordering::Release);
            seg.window_bytes.fetch_add(usable as u64, Ordering::Relaxed);
            task.window_bytes.fetch_add(usable as u64, Ordering::Relaxed);

            if supports_range && live_end > 0 && new_cur >= live_end {
                break;
            }
        }

        // Unconditionally flush remaining bytes in the 256 KB write buffer to disk!
        writer.flush().await?;

        if let Some(err_msg) = stream_err {
            handle_worker_retry(&task, &seg, &token, err_msg, false).await?;
            continue;
        }

        let final_cur = seg.current.load(Ordering::Acquire);
        let final_end = seg.end.load(Ordering::Acquire);
        if !supports_range || (final_end > 0 && final_cur >= final_end) {
            seg.set_state(SegmentState::Completed, "已完成");
            return Ok(());
        }

        // Premature EOF before reaching `final_end` -> retry remaining bytes seamlessly
        handle_worker_retry(
            &task,
            &seg,
            &token,
            format!("連線提早結束 ({final_cur}/{final_end})，準備續傳"),
            false,
        )
        .await?;
    }
}

async fn handle_worker_retry(
    task: &Arc<ManagedTask>,
    seg: &Arc<LiveSegment>,
    token: &CancellationToken,
    reason: String,
    is_rate_limited: bool,
) -> Result<()> {
    let attempt = seg.retries.fetch_add(1, Ordering::AcqRel) + 1;
    if attempt > MAX_WORKER_RETRIES {
        seg.set_state(SegmentState::Error, "超過最大重試次數");
        anyhow::bail!("Worker #{} 重試 {MAX_WORKER_RETRIES} 次後仍失敗: {reason}", seg.id);
    }

    let base_ms: u64 = if is_rate_limited { 1200 } else { 500 };
    let exp_ms = (base_ms.saturating_mul(1u64 << attempt.min(5))).min(12_000);
    let jitter_ms = (now_ms() % 250) + (seg.id as u64 * 37 % 200);
    let backoff = Duration::from_millis(exp_ms + jitter_ms);

    seg.set_state(
        SegmentState::BackingOff,
        format!("退避重試 ({attempt}/{MAX_WORKER_RETRIES})"),
    );
    task.push_log(
        LogLevel::Warn,
        format!("Worker #{}", seg.id),
        format!("{reason} — 將於 {}ms 後進行第 {attempt} 次重試", backoff.as_millis()),
    );

    tokio::select! {
        _ = token.cancelled() => {}
        _ = tokio::time::sleep(backoff) => {}
    }
    Ok(())
}
