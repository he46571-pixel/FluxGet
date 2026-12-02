use crate::disk::{
    compute_file_md5, compute_file_sha256, finalize_part_file, parse_expected_hash,
    BufferedSegmentWriter, RandomAccessFile,
};
use crate::limiter::{HostPool, TokenBucketLimiter};
use crate::models::{
    compute_smart_connections, Category, DownloadTask, EngineSettings, LogLevel, ProbeRequest,
    ProbeResult, SegmentSnapshot, SegmentState, SpeedSmoothingMode, TaskDetailSnapshot,
    TaskStatus, TaskTuningUpdate, WorkerLogEntry, MAX_CONNECTIONS, MIN_CONNECTIONS,
};
use crate::network_routing::{ProxyClientPool, HTTP3_COMPILED};
use crate::platform::{get_available_disk_space, sanitize_windows_filename};
use crate::probe::{
    build_request_headers, check_mirror_consistency, client_for_target, probe_url_routed,
};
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

pub const SLOW_TAIL_MAX_REM_BYTES: u64 = 16 * 1024 * 1024; // 16 MB
pub const SLOW_TAIL_MIN_REM_BYTES: u64 = 64 * 1024; // 64 KB
pub const SLOW_TAIL_RATIO: f64 = 0.15; // 15% of active peer average EWMA speed
pub const SLOW_TAIL_MIN_AVG_BPS: u64 = 128 * 1024; // 128 KB/s floor
pub const SLOW_TAIL_DURATION_MS: u64 = 3000; // 3s sustained slow tail
pub const SLOW_TAIL_WARMUP_MS: u64 = 2000; // 2s warmup before evaluating

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn push_window_sample(
    samples: &mut VecDeque<(f64, u64)>,
    dt_secs: f64,
    bytes: u64,
    max_window_secs: f64,
) {
    samples.push_back((dt_secs, bytes));
    let mut total_dt: f64 = samples.iter().map(|(d, _)| *d).sum();
    while samples.len() > 1 && total_dt > max_window_secs {
        if let Some((old_dt, _)) = samples.front().copied() {
            if total_dt - old_dt >= max_window_secs * 0.85 {
                samples.pop_front();
                total_dt -= old_dt;
            } else {
                break;
            }
        }
    }
}

fn sliding_window_bps(samples: &VecDeque<(f64, u64)>, window_secs: f64) -> f64 {
    let mut sum_dt = 0.0f64;
    let mut sum_bytes = 0u64;
    for &(dt, b) in samples.iter().rev() {
        sum_dt += dt;
        sum_bytes = sum_bytes.saturating_add(b);
        if sum_dt >= window_secs {
            break;
        }
    }
    if sum_dt > 0.0 {
        (sum_bytes as f64) / sum_dt
    } else {
        0.0
    }
}

fn continuous_alpha(dt_secs: f64, tau_secs: f64) -> f64 {
    (1.0 - (-dt_secs / tau_secs).exp()).clamp(0.015, 0.85)
}

#[derive(Default)]
struct SegmentRateSmoother {
    samples: VecDeque<(f64, u64)>,
    ema_bps: f64,
}

impl SegmentRateSmoother {
    fn reset(&mut self) {
        self.samples.clear();
        self.ema_bps = 0.0;
    }

    fn push(&mut self, dt_secs: f64, bytes: u64, active: bool) -> u64 {
        if !active {
            self.reset();
            return 0;
        }
        if dt_secs <= 0.0 {
            return self.ema_bps.round().max(0.0) as u64;
        }
        push_window_sample(&mut self.samples, dt_secs, bytes, 2.2);
        let win_bps = sliding_window_bps(&self.samples, 2.0);
        if self.ema_bps <= 1.0 {
            self.ema_bps = win_bps;
        } else {
            let alpha = continuous_alpha(dt_secs, 0.45);
            self.ema_bps = self.ema_bps * (1.0 - alpha) + win_bps * alpha;
        }
        self.ema_bps.round().max(0.0) as u64
    }
}

#[derive(Default)]
pub struct RateSmoother {
    samples: VecDeque<(f64, u64)>,
    display_bps: f64,
    eta_bps: f64,
    warmup_secs: f64,
    zero_streak: u8,
}

impl RateSmoother {
    pub fn reset(&mut self) {
        self.samples.clear();
        self.display_bps = 0.0;
        self.eta_bps = 0.0;
        self.warmup_secs = 0.0;
        self.zero_streak = 0;
    }

    pub fn push(
        &mut self,
        dt_secs: f64,
        bytes: u64,
        mode: SpeedSmoothingMode,
        active: bool,
    ) -> (u64, u64) {
        if !active {
            self.reset();
            return (0, 0);
        }
        if dt_secs <= 0.0 {
            return (
                self.display_bps.round().max(0.0) as u64,
                self.eta_bps.round().max(0.0) as u64,
            );
        }

        self.warmup_secs = (self.warmup_secs + dt_secs).min(30.0);
        if bytes > 0 {
            self.zero_streak = 0;
        } else {
            self.zero_streak = self.zero_streak.saturating_add(1);
        }

        push_window_sample(&mut self.samples, dt_secs, bytes, 5.5);
        let (win_secs, tau_secs) = match mode {
            SpeedSmoothingMode::Fast => (1.5, 0.35),
            SpeedSmoothingMode::Balanced => (3.0, 0.75),
            SpeedSmoothingMode::Smooth => (5.0, 1.40),
        };

        let raw_win_bps = sliding_window_bps(&self.samples, win_secs);
        let target_bps =
            if self.warmup_secs >= 0.6 && self.display_bps > 16_384.0 && self.zero_streak < 15 {
                raw_win_bps.clamp(self.display_bps * 0.45, self.display_bps * 1.85)
            } else {
                raw_win_bps
            };

        if self.display_bps <= 1.0 {
            self.display_bps = target_bps;
        } else {
            let base_alpha = continuous_alpha(dt_secs, tau_secs);
            let rel_diff = (target_bps - self.display_bps).abs() / self.display_bps.max(1.0);
            let alpha = if rel_diff < 0.015 {
                base_alpha * 0.25
            } else {
                base_alpha
            };
            self.display_bps = self.display_bps * (1.0 - alpha) + target_bps * alpha;
            if self.zero_streak >= 25 && self.display_bps < 512.0 {
                self.display_bps = 0.0;
            }
        }

        let eta_win_bps = sliding_window_bps(&self.samples, 5.0);
        let eta_target = if self.display_bps <= 1.0 {
            0.0
        } else if self.warmup_secs >= 1.0 && self.eta_bps > 16_384.0 && self.zero_streak < 20 {
            eta_win_bps.clamp(self.eta_bps * 0.55, self.eta_bps * 1.65)
        } else {
            eta_win_bps
        };
        if self.eta_bps <= 1.0 {
            self.eta_bps = eta_target;
        } else {
            let alpha_eta = (1.0 - (-dt_secs / 2.0).exp()).clamp(0.01, 0.5);
            self.eta_bps = self.eta_bps * (1.0 - alpha_eta) + eta_target * alpha_eta;
            if self.display_bps < 1.0 {
                self.eta_bps = 0.0;
            }
        }

        (
            self.display_bps.round().max(0.0) as u64,
            self.eta_bps.round().max(0.0) as u64,
        )
    }
}

pub struct LiveSegment {
    pub id: u32,
    pub start: u64,
    pub current: AtomicU64,
    pub end: AtomicU64,
    pub window_bytes: AtomicU64,
    pub ema_speed_bps: AtomicU64,
    rate_smoother: Mutex<SegmentRateSmoother>,
    pub retries: AtomicU32,
    pub assigned: AtomicBool,
    pub started_at_ms: AtomicU64,
    pub slow_since_ms: AtomicU64,
    pub seg_cancel: Mutex<Option<CancellationToken>>,
    pub ejected: AtomicBool,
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
            rate_smoother: Mutex::new(SegmentRateSmoother::default()),
            retries: AtomicU32::new(0),
            assigned: AtomicBool::new(false),
            started_at_ms: AtomicU64::new(0),
            slow_since_ms: AtomicU64::new(0),
            seg_cancel: Mutex::new(None),
            ejected: AtomicBool::new(false),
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

#[derive(Debug, Clone)]
pub struct MirrorEndpointState {
    pub url: String,
    pub final_url: String,
    pub domain: String,
    pub etag: Option<String>,
    pub active_workers: usize,
    pub consecutive_errors: u32,
    pub disabled: bool,
    pub is_primary: bool,
}

#[derive(Debug, Default)]
pub struct MirrorPoolState {
    pub endpoints: Vec<MirrorEndpointState>,
    pub rr_cursor: usize,
}

impl MirrorPoolState {
    pub fn reset_with_primary(
        &mut self,
        url: String,
        final_url: String,
        domain: String,
        etag: Option<String>,
    ) {
        self.endpoints.clear();
        self.rr_cursor = 0;
        self.endpoints.push(MirrorEndpointState {
            url,
            final_url,
            domain,
            etag,
            active_workers: 0,
            consecutive_errors: 0,
            disabled: false,
            is_primary: true,
        });
    }

    pub fn add_mirror(&mut self, url: String, final_url: String, domain: String, etag: Option<String>) {
        if self.endpoints.iter().any(|e| e.url == url || e.final_url == final_url) {
            return;
        }
        self.endpoints.push(MirrorEndpointState {
            url,
            final_url,
            domain,
            etag,
            active_workers: 0,
            consecutive_errors: 0,
            disabled: false,
            is_primary: false,
        });
    }

    /// Picks the healthy endpoint with fewest active workers (round-robin tie-breaker).
    pub fn acquire_endpoint(&mut self) -> Option<MirrorEndpointState> {
        if self.endpoints.is_empty() {
            return None;
        }
        let len = self.endpoints.len();
        let mut best_idx: Option<usize> = None;
        let mut best_load = usize::MAX;
        for step in 0..len {
            let idx = (self.rr_cursor + step) % len;
            let ep = &self.endpoints[idx];
            if ep.disabled {
                continue;
            }
            if ep.active_workers < best_load {
                best_load = ep.active_workers;
                best_idx = Some(idx);
            }
        }
        let chosen = best_idx.or_else(|| self.endpoints.iter().position(|e| e.is_primary))?;
        self.rr_cursor = (chosen + 1) % len;
        self.endpoints[chosen].active_workers += 1;
        Some(self.endpoints[chosen].clone())
    }

    pub fn release_endpoint(&mut self, url: &str) {
        if let Some(ep) = self.endpoints.iter_mut().find(|e| e.url == url) {
            ep.active_workers = ep.active_workers.saturating_sub(1);
        }
    }

    pub fn mark_healthy(&mut self, url: &str) {
        if let Some(ep) = self.endpoints.iter_mut().find(|e| e.url == url) {
            ep.consecutive_errors = 0;
        }
    }

    /// Marks an error on `url`; returns true if the mirror has now been disabled.
    pub fn record_failure(&mut self, url: &str, force_disable: bool) -> bool {
        if let Some(ep) = self.endpoints.iter_mut().find(|e| e.url == url) {
            if ep.is_primary {
                return false;
            }
            ep.consecutive_errors = ep.consecutive_errors.saturating_add(1);
            if force_disable || ep.consecutive_errors >= 2 {
                ep.disabled = true;
                return true;
            }
        }
        false
    }
}

pub struct ManagedTask {
    pub meta: RwLock<DownloadTask>,
    pub segments: Mutex<Vec<Arc<LiveSegment>>>,
    pub mirror_pool: Mutex<MirrorPoolState>,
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
    pub rate_smoother: Mutex<RateSmoother>,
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
            mirror_pool: Mutex::new(MirrorPoolState::default()),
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
            rate_smoother: Mutex::new(RateSmoother::default()),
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
        self.tick_telemetry_with_mode(dt_secs, SpeedSmoothingMode::Balanced)
    }

    pub fn tick_telemetry_with_mode(&self, dt_secs: f64, mode: SpeedSmoothingMode) -> DownloadTask {
        let status = self.meta.read().status;
        let is_active = status == TaskStatus::Downloading;

        // Update per-segment speeds and total downloaded bytes
        let mut seg_snapshots = Vec::new();
        let mut sum_downloaded = 0u64;
        {
            let segs = self.segments.lock();
            for s in segs.iter() {
                let delta = s.window_bytes.swap(0, Ordering::Relaxed);
                let seg_active = is_active && s.assigned.load(Ordering::Acquire);
                let next_bps = s.rate_smoother.lock().push(dt_secs, delta, seg_active);
                s.ema_speed_bps.store(next_bps, Ordering::Relaxed);

                let snap = s.snapshot();
                sum_downloaded += snap.current_offset.saturating_sub(snap.start_offset);
                seg_snapshots.push(snap);
            }
        }
        seg_snapshots.sort_by_key(|s| s.start_offset);

        let task_delta = self.window_bytes.swap(0, Ordering::Relaxed);
        let (smoothed_bps, eta_bps) = self
            .rate_smoother
            .lock()
            .push(dt_secs, task_delta, mode, is_active);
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
        let effective_eta_bps = if eta_bps > 0 { eta_bps } else { smoothed_bps };
        meta.eta_seconds = if is_active && effective_eta_bps > 0 && meta.total_bytes > meta.downloaded_bytes {
            Some((meta.total_bytes - meta.downloaded_bytes) / effective_eta_bps)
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
    pub proxy_pool: Arc<ProxyClientPool>,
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
        || lower.contains("校驗不符")
}

fn is_transient_network_error(err_str: &str) -> bool {
    let lower = err_str.to_ascii_lowercase();
    lower.contains("timeout")
        || lower.contains("timed out")
        || lower.contains("connect")
        || lower.contains("dns")
        || lower.contains("network")
        || lower.contains("reset")
        || lower.contains("eof")
        || lower.contains("broken pipe")
        || lower.contains("網路連線中斷")
        || lower.contains("串流讀取中斷")
        || lower.contains("連線提早結束")
        || lower.contains("無法連線")
        || lower.contains("502")
        || lower.contains("503")
        || lower.contains("504")
}

/// Executes the complete download lifecycle for a single `ManagedTask`:
/// Probe -> NTFS Sparse Setup -> Gradual Ramp-up -> Dynamic Work-Stealing -> Hash Verify -> Atomic Rename.
pub async fn run_task_coordinator(task: Arc<ManagedTask>, deps: Arc<CoordinatorDeps>) {
    let token = CancellationToken::new();
    *task.cancel_token.lock() = Some(token.clone());
    task.meta.write().network_interrupted = false;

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
            task.meta.write().network_interrupted = false;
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
            m.network_interrupted = false;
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
                let auto_recover = deps.settings.read().auto_resume_on_network_recovery;
                if auto_recover && !is_non_retryable_error(&err_str) && is_transient_network_error(&err_str) {
                    let msg = format!("網路中斷，等待連線恢復後自動續傳: {err_str}");
                    {
                        let mut m = task.meta.write();
                        m.status = TaskStatus::Paused;
                        m.network_interrupted = true;
                        m.error_message = Some(msg.clone());
                        m.speed_bps = 0;
                    }
                    task.push_log(LogLevel::Warn, "NetworkRecovery", format!("🌐 {msg}"));
                } else {
                    {
                        let mut m = task.meta.write();
                        m.status = TaskStatus::Error;
                        m.network_interrupted = false;
                        m.error_message = Some(err_str.clone());
                        m.speed_bps = 0;
                    }
                    task.push_log(LogLevel::Error, "Coordinator", format!("❌ 任務失敗: {err_str}"));
                }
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
        let (url, headers, proxy_override, mirror_urls) = {
            let m = task.meta.read();
            (
                m.url.clone(),
                m.headers.clone(),
                m.proxy_override.clone(),
                m.mirror_urls.clone(),
            )
        };
        task.push_log(
            LogLevel::Info,
            "Probe",
            format!("發送探測請求 GET Range: bytes=0-0 -> {url}"),
        );

        let settings_snap = deps.settings.read().clone();
        let probe_req = ProbeRequest {
            url,
            headers: headers.clone(),
            proxy_override: proxy_override.clone(),
            mirror_urls: mirror_urls.clone(),
        };
        let probe_res = tokio::select! {
            _ = token.cancelled() => return Ok(Outcome::Cancelled),
            r = probe_url_routed(&deps.proxy_pool, &settings_snap, &probe_req) => r?,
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

    // Initialize Multi-Mirror Pool (#09) and validate mirror consistency (Range 206, total_bytes, strong ETag)
    {
        let (p_url, p_final, p_domain, p_etag, p_headers, p_proxy, p_sup_range, p_total, mirrors) = {
            let m = task.meta.read();
            (
                m.url.clone(),
                if m.final_url.is_empty() {
                    m.url.clone()
                } else {
                    m.final_url.clone()
                },
                m.domain.clone(),
                m.etag.clone(),
                m.headers.clone(),
                m.proxy_override.clone(),
                m.supports_range,
                m.total_bytes,
                m.mirror_urls.clone(),
            )
        };
        {
            let mut pool = task.mirror_pool.lock();
            pool.reset_with_primary(p_url.clone(), p_final.clone(), p_domain.clone(), p_etag.clone());
        }
        if p_sup_range && p_total > 0 && !mirrors.is_empty() {
            let primary_probe = ProbeResult {
                url: p_url.clone(),
                final_url: p_final.clone(),
                domain: p_domain,
                filename: String::new(),
                total_bytes: Some(p_total),
                supports_range: true,
                status_code: 206,
                mime_type: None,
                etag: p_etag,
                last_modified: None,
                category: Category::Other,
                recommended_connections: 1,
            };
            let settings_snap = deps.settings.read().clone();
            for raw_mirror in mirrors {
                let m_url = raw_mirror.trim().to_string();
                if m_url.is_empty() || m_url == p_url || m_url == p_final {
                    continue;
                }
                let m_req = ProbeRequest {
                    url: m_url.clone(),
                    headers: p_headers.clone(),
                    proxy_override: p_proxy.clone(),
                    mirror_urls: Vec::new(),
                };
                let probe_out = tokio::select! {
                    _ = token.cancelled() => return Ok(Outcome::Cancelled),
                    r = probe_url_routed(&deps.proxy_pool, &settings_snap, &m_req) => r,
                };
                match probe_out {
                    Ok(m_res) => {
                        let (ok, reason) = check_mirror_consistency(&primary_probe, &m_res);
                        if ok {
                            task.mirror_pool.lock().add_mirror(
                                m_url,
                                m_res.final_url,
                                m_res.domain.clone(),
                                m_res.etag,
                            );
                            task.push_log(
                                LogLevel::Success,
                                "MirrorPool",
                                format!("🪞 鏡像站通過一致性驗證並加入協作下載：{}", m_res.domain),
                            );
                        } else {
                            task.push_log(
                                LogLevel::Warn,
                                "MirrorPool",
                                format!(
                                    "⚠️ 鏡像站 {m_url} 驗證未通過，已自動略過：{}",
                                    reason.unwrap_or_else(|| "不一致".to_string())
                                ),
                            );
                        }
                    }
                    Err(e) => {
                        task.push_log(
                            LogLevel::Warn,
                            "MirrorPool",
                            format!("⚠️ 鏡像站 {m_url} 無法連線，已自動略過：{e:#}"),
                        );
                    }
                }
            }
        }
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
    let mut last_slow_tail_check = std::time::Instant::now();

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

        // #07 Slow-Tail Ejection & Hedged Racing check every 500ms
        if last_slow_tail_check.elapsed() >= Duration::from_millis(500) {
            if deps.settings.read().slow_tail_ejection_enabled && supports_range && total_bytes > 0 {
                let _ejected = evaluate_slow_tail_ejection(&task, now_ms());
            }
            last_slow_tail_check = std::time::Instant::now();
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

    // Compute hash automatically if expected_hash/expected_sha256 is set OR file <= 256 MB
    let (expected_raw, should_hash) = {
        let m = task.meta.read();
        let expected = m
            .expected_hash
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| m.expected_sha256.clone().filter(|s| !s.trim().is_empty()));
        let auto_hash = expected.is_some() || m.total_bytes <= 256 * 1024 * 1024;
        (expected, auto_hash)
    };

    if should_hash {
        if let Some(ref raw_exp) = expected_raw {
            let (algo, exp_hex) = parse_expected_hash(raw_exp)?;
            task.push_log(
                LogLevel::Info,
                "Verifier",
                format!("正在執行串流 {} 完整性雜湊校驗...", algo.to_ascii_uppercase()),
            );
            let digest = if algo == "md5" {
                compute_file_md5(final_path.clone()).await?
            } else {
                compute_file_sha256(final_path.clone()).await?
            };
            let matched = exp_hex.eq_ignore_ascii_case(&digest);
            if !matched {
                anyhow::bail!(
                    "{} 校驗不符！預期: {}，實際: {}",
                    algo.to_ascii_uppercase(),
                    exp_hex,
                    digest
                );
            }
            let mut m = task.meta.write();
            m.computed_hash = Some(digest.clone());
            m.hash_algorithm = Some(algo.to_string());
            m.hash_verified = Some(true);
            if algo == "sha256" {
                m.computed_sha256 = Some(digest.clone());
                m.sha256_verified = Some(true);
            }
            drop(m);
            task.push_log(
                LogLevel::Success,
                "Verifier",
                format!("{}: {digest}", algo.to_ascii_uppercase()),
            );
        } else {
            task.push_log(LogLevel::Info, "Verifier", "正在執行串流 SHA-256 完整性雜湊計算...");
            let digest = compute_file_sha256(final_path.clone()).await?;
            let mut m = task.meta.write();
            m.computed_sha256 = Some(digest.clone());
            m.sha256_verified = Some(true);
            m.computed_hash = Some(digest.clone());
            m.hash_algorithm = Some("sha256".to_string());
            m.hash_verified = Some(true);
            drop(m);
            task.push_log(LogLevel::Success, "Verifier", format!("SHA-256: {digest}"));
        }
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
        s.retries.store(0, Ordering::Release);
        s.slow_since_ms.store(0, Ordering::Release);
        s.ejected.store(false, Ordering::Release);
        s.set_state(SegmentState::Connecting, "建立連線中");
        return Some(s.clone());
    }
    None
}

/// Evaluates all assigned downloading segments for sustained slow-tail stalls (#07).
/// Returns the IDs of segments ejected so a fresh hedged/replacement worker can take over `[cur, end)`.
pub fn evaluate_slow_tail_ejection(task: &Arc<ManagedTask>, now: u64) -> Vec<u32> {
    let segs = task.segments.lock();
    let mut sum_bps: u64 = 0;
    let mut peer_count: u64 = 0;
    let mut assigned_count: usize = 0;

    for s in segs.iter() {
        if !s.assigned.load(Ordering::Acquire) {
            continue;
        }
        assigned_count += 1;
        let st = s.state.lock().0;
        if st != SegmentState::Downloading {
            continue;
        }
        let started = s.started_at_ms.load(Ordering::Relaxed);
        let spd = s.ema_speed_bps.load(Ordering::Relaxed);
        if started > 0 && now.saturating_sub(started) >= SLOW_TAIL_WARMUP_MS && spd > 0 {
            sum_bps = sum_bps.saturating_add(spd);
            peer_count += 1;
        }
    }

    if peer_count == 0 || (assigned_count <= 1 && task.effective_max.load(Ordering::Acquire) <= 1) {
        return Vec::new();
    }
    let avg_bps = sum_bps / peer_count;
    if avg_bps < SLOW_TAIL_MIN_AVG_BPS {
        for s in segs.iter() {
            s.slow_since_ms.store(0, Ordering::Release);
        }
        return Vec::new();
    }

    let threshold = ((avg_bps as f64) * SLOW_TAIL_RATIO) as u64;
    let mut ejected_ids = Vec::new();

    for s in segs.iter() {
        if !s.assigned.load(Ordering::Acquire) || s.ejected.load(Ordering::Acquire) {
            continue;
        }
        let st = s.state.lock().0;
        if st != SegmentState::Downloading {
            continue;
        }
        let started = s.started_at_ms.load(Ordering::Relaxed);
        if started == 0 || now.saturating_sub(started) < SLOW_TAIL_WARMUP_MS {
            continue;
        }
        let cur = s.current.load(Ordering::Acquire);
        let end = s.end.load(Ordering::Acquire);
        let rem = end.saturating_sub(cur);
        let spd = s.ema_speed_bps.load(Ordering::Relaxed);

        if rem > SLOW_TAIL_MIN_REM_BYTES && rem < SLOW_TAIL_MAX_REM_BYTES && spd < threshold {
            let slow_start = s.slow_since_ms.load(Ordering::Acquire);
            if slow_start == 0 {
                s.slow_since_ms.store(now, Ordering::Release);
            } else if now.saturating_sub(slow_start) >= SLOW_TAIL_DURATION_MS {
                s.ejected.store(true, Ordering::Release);
                if let Some(tok) = s.seg_cancel.lock().take() {
                    tok.cancel();
                }
                task.dynamic_splits.fetch_add(1, Ordering::Relaxed);
                ejected_ids.push(s.id);
                task.push_log(
                    LogLevel::Warn,
                    "SlowTail",
                    format!(
                        "⚡ 慢速尾段驅逐競速：Worker #{} 剩餘 {:.2} MB 速率過低 ({:.1} KB/s < 門檻 {:.1} KB/s)，安全讓渡接手",
                        s.id,
                        rem as f64 / 1_048_576.0,
                        spd as f64 / 1024.0,
                        threshold as f64 / 1024.0,
                    ),
                );
            }
        } else {
            s.slow_since_ms.store(0, Ordering::Release);
        }
    }

    ejected_ids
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
    let seg_token = token.child_token();
    *seg.seg_cancel.lock() = Some(seg_token.clone());
    seg.started_at_ms.store(now_ms(), Ordering::Release);
    seg.slow_since_ms.store(0, Ordering::Release);
    seg.ejected.store(false, Ordering::Release);
    task.active_workers.fetch_add(1, Ordering::AcqRel);
    join_set.spawn(async move {
        let res = run_segment_worker(
            task.clone(),
            seg.clone(),
            disk,
            deps,
            token,
            seg_token,
        )
        .await;
        *seg.seg_cancel.lock() = None;
        seg.assigned.store(false, Ordering::Release);
        seg.ema_speed_bps.store(0, Ordering::Relaxed);
        seg.slow_since_ms.store(0, Ordering::Release);
        task.active_workers.fetch_sub(1, Ordering::AcqRel);
        task.wake_notify.notify_one();
        res
    });
}

struct MirrorLease {
    task: Arc<ManagedTask>,
    url: String,
    final_url: String,
    domain: String,
    etag: Option<String>,
    is_primary: bool,
}

impl MirrorLease {
    fn acquire(task: Arc<ManagedTask>) -> Option<Self> {
        let ep = task.mirror_pool.lock().acquire_endpoint()?;
        Some(Self {
            task,
            url: ep.url,
            final_url: ep.final_url,
            domain: ep.domain,
            etag: ep.etag,
            is_primary: ep.is_primary,
        })
    }
}

impl Drop for MirrorLease {
    fn drop(&mut self) {
        self.task.mirror_pool.lock().release_endpoint(&self.url);
    }
}

async fn run_segment_worker(
    task: Arc<ManagedTask>,
    seg: Arc<LiveSegment>,
    disk: Arc<RandomAccessFile>,
    deps: Arc<CoordinatorDeps>,
    task_token: CancellationToken,
    seg_token: CancellationToken,
) -> Result<()> {
    let (fallback_url, fallback_domain, supports_range, fallback_etag, custom_headers, proxy_override) = {
        let m = task.meta.read();
        (
            m.final_url.clone(),
            m.domain.clone(),
            m.supports_range,
            m.etag.clone(),
            m.headers.clone(),
            m.proxy_override.clone(),
        )
    };

    let base_headers = build_request_headers(&custom_headers);
    let allow_insecure = custom_headers
        .keys()
        .any(|k| k.eq_ignore_ascii_case("X-FluxGet-Insecure-Tls"));

    let mut lease = MirrorLease::acquire(task.clone());
    let mut h3_fallback = false;

    loop {
        if seg_token.is_cancelled() {
            if !task_token.is_cancelled() && seg.ejected.load(Ordering::Acquire) {
                seg.retries.store(0, Ordering::Release);
                seg.ejected.store(false, Ordering::Release);
                seg.set_state(SegmentState::Idle, "慢速尾段已讓渡給競速連線");
            } else {
                seg.set_state(SegmentState::Idle, "已暫停");
            }
            return Ok(());
        }

        let start_cur = seg.current.load(Ordering::Acquire);
        let target_end = seg.end.load(Ordering::Acquire);
        if supports_range && target_end > 0 && start_cur >= target_end {
            seg.set_state(SegmentState::Completed, "已完成");
            return Ok(());
        }

        let (ep_url_key, req_url, ep_domain, ep_etag, is_primary) = match lease.as_ref() {
            Some(l) => (
                l.url.clone(),
                l.final_url.clone(),
                l.domain.clone(),
                l.etag.clone(),
                l.is_primary,
            ),
            None => (
                fallback_url.clone(),
                fallback_url.clone(),
                fallback_domain.clone(),
                fallback_etag.clone(),
                true,
            ),
        };

        // Respect per-domain connection cap (HostPool) per active mirror/primary host
        seg.set_state(SegmentState::Connecting, "等待網域連線配額");
        let _host_permit = tokio::select! {
            _ = seg_token.cancelled() => {
                if !task_token.is_cancelled() && seg.ejected.load(Ordering::Acquire) {
                    seg.retries.store(0, Ordering::Release);
                    seg.ejected.store(false, Ordering::Release);
                    seg.set_state(SegmentState::Idle, "慢速尾段已讓渡給競速連線");
                } else {
                    seg.set_state(SegmentState::Idle, "已暫停");
                }
                return Ok(());
            }
            permit = deps.host_pool.acquire(&ep_domain) => permit,
        };

        let settings_snap = deps.settings.read().clone();
        let http_client = match client_for_target(
            &deps.proxy_pool,
            &settings_snap,
            &req_url,
            proxy_override.as_deref(),
            allow_insecure,
            h3_fallback,
        )
        .await
        {
            Ok(c) => c,
            Err(_) => {
                if allow_insecure {
                    deps.insecure_client.clone()
                } else {
                    deps.client.clone()
                }
            }
        };

        seg.set_state(
            SegmentState::Connecting,
            if is_primary {
                "TLS / HTTP 交握中".to_string()
            } else {
                format!("鏡像 ({ep_domain}) 交握中")
            },
        );

        let mut req_builder = http_client.get(&req_url).headers(base_headers.clone());
        if supports_range && target_end > start_cur {
            let inclusive_end = target_end - 1;
            req_builder = req_builder.header(RANGE, format!("bytes={start_cur}-{inclusive_end}"));
            // Send strong ETag in If-Range when resuming non-zero offsets
            if start_cur > 0 {
                if let Some(ref tag) = ep_etag {
                    if !tag.starts_with("W/") {
                        req_builder = req_builder.header(IF_RANGE, tag.as_str());
                    }
                }
            }
        }

        let send_res = tokio::select! {
            _ = seg_token.cancelled() => {
                if !task_token.is_cancelled() && seg.ejected.load(Ordering::Acquire) {
                    seg.retries.store(0, Ordering::Release);
                    seg.ejected.store(false, Ordering::Release);
                    seg.set_state(SegmentState::Idle, "慢速尾段已讓渡給競速連線");
                } else {
                    seg.set_state(SegmentState::Idle, "已暫停");
                }
                return Ok(());
            }
            r = req_builder.send() => r,
        };

        let resp = match send_res {
            Ok(r) => r,
            Err(net_err) => {
                if HTTP3_COMPILED && settings_snap.prefer_http3 && !h3_fallback {
                    h3_fallback = true;
                    continue;
                }
                if !is_primary {
                    let disabled = task.mirror_pool.lock().record_failure(&ep_url_key, false);
                    task.push_log(
                        LogLevel::Warn,
                        format!("Worker #{}", seg.id),
                        format!(
                            "🪞 鏡像 {ep_domain} 連線中斷（{net_err}），切換下一來源繼續下載{}",
                            if disabled { "（已停用該鏡像）" } else { "" }
                        ),
                    );
                    drop(lease.take());
                    lease = MirrorLease::acquire(task.clone());
                    continue;
                }
                handle_worker_retry(
                    &task,
                    &seg,
                    &seg_token,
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
            if !is_primary {
                let disabled = task.mirror_pool.lock().record_failure(&ep_url_key, false);
                task.push_log(
                    LogLevel::Warn,
                    format!("Worker #{}", seg.id),
                    format!(
                        "🪞 鏡像 {ep_domain} 回應限流 HTTP {}，切換回穩定來源{}",
                        status.as_u16(),
                        if disabled { "（已冷卻停用）" } else { "" }
                    ),
                );
                drop(lease.take());
                lease = MirrorLease::acquire(task.clone());
                continue;
            }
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
                &seg_token,
                format!("伺服器限流 HTTP {}", status.as_u16()),
                true,
            )
            .await?;
            continue;
        }

        if !status.is_success() {
            if !is_primary {
                let force_disable = status.is_client_error();
                task.mirror_pool
                    .lock()
                    .record_failure(&ep_url_key, force_disable);
                task.push_log(
                    LogLevel::Warn,
                    format!("Worker #{}", seg.id),
                    format!(
                        "🪞 鏡像 {ep_domain} 回應錯誤 HTTP {}，切換回主來源續傳 (偏移 {start_cur})",
                        status.as_u16()
                    ),
                );
                drop(lease.take());
                lease = MirrorLease::acquire(task.clone());
                continue;
            }
            if status.is_server_error() {
                handle_worker_retry(
                    &task,
                    &seg,
                    &seg_token,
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
            if !is_primary {
                task.mirror_pool.lock().record_failure(&ep_url_key, true);
                task.push_log(
                    LogLevel::Warn,
                    format!("Worker #{}", seg.id),
                    format!("🪞 鏡像 {ep_domain} 未正確回傳 206 Partial Content，已停用並切換來源"),
                );
                drop(lease.take());
                lease = MirrorLease::acquire(task.clone());
                continue;
            }
            seg.set_state(SegmentState::Error, "伺服器拒絕分段續傳 (回傳 200)");
            anyhow::bail!(
                "遠端檔案已變更或不支援非零偏移續傳 (請求偏移 {start_cur} 卻收到 HTTP 200)"
            );
        }

        task.mirror_pool.lock().mark_healthy(&ep_url_key);
        seg.set_state(
            SegmentState::Downloading,
            if is_primary {
                "高速接收資料中".to_string()
            } else {
                format!("鏡像 ({ep_domain}) 高速接收中")
            },
        );
        let mut writer = BufferedSegmentWriter::new(disk.clone(), start_cur);
        let mut stream = resp.bytes_stream();
        let mut stream_err: Option<String> = None;

        loop {
            let next_item = tokio::select! {
                _ = seg_token.cancelled() => {
                    writer.flush().await?;
                    if !task_token.is_cancelled() && seg.ejected.load(Ordering::Acquire) {
                        seg.retries.store(0, Ordering::Release);
                        seg.ejected.store(false, Ordering::Release);
                        seg.set_state(SegmentState::Idle, "慢速尾段已讓渡給競速連線");
                    } else {
                        seg.set_state(SegmentState::Idle, "已暫停");
                    }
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
            if !is_primary {
                task.mirror_pool.lock().record_failure(&ep_url_key, false);
                drop(lease.take());
                lease = MirrorLease::acquire(task.clone());
                continue;
            }
            handle_worker_retry(&task, &seg, &seg_token, err_msg, false).await?;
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
            &seg_token,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn make_dummy_task(seg1_speed: u64, seg1_rem: u64, seg2_speed: u64) -> Arc<ManagedTask> {
        let model = DownloadTask {
            id: "t1".to_string(),
            url: "https://example.com/big.iso".to_string(),
            final_url: "https://example.com/big.iso".to_string(),
            domain: "example.com".to_string(),
            filename: "big.iso".to_string(),
            save_dir: "/tmp".to_string(),
            category: Category::DiskImage,
            total_bytes: 100 * 1024 * 1024,
            downloaded_bytes: 0,
            speed_bps: 0,
            eta_seconds: None,
            status: TaskStatus::Downloading,
            supports_range: true,
            sparse_allocated: true,
            etag: None,
            last_modified: None,
            mime_type: None,
            configured_max_connections: 8,
            effective_max_connections: 8,
            active_connections: 2,
            force_max_connections: false,
            speed_limit_bps: 0,
            headers: HashMap::new(),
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
            proxy_override: None,
            mirror_urls: Vec::new(),
        };
        let task = ManagedTask::from_model(model);
        let seg1_end = 50 * 1024 * 1024;
        let seg1_cur = seg1_end - seg1_rem;
        let s1 = LiveSegment::new(1, 0, seg1_cur, seg1_end, SegmentState::Downloading, "dl");
        s1.assigned.store(true, Ordering::Release);
        s1.ema_speed_bps.store(seg1_speed, Ordering::Release);
        s1.started_at_ms.store(1000, Ordering::Release);
        *s1.seg_cancel.lock() = Some(CancellationToken::new());

        let s2 = LiveSegment::new(
            2,
            50 * 1024 * 1024,
            70 * 1024 * 1024,
            100 * 1024 * 1024,
            SegmentState::Downloading,
            "dl",
        );
        s2.assigned.store(true, Ordering::Release);
        s2.ema_speed_bps.store(seg2_speed, Ordering::Release);
        s2.started_at_ms.store(1000, Ordering::Release);
        *s2.seg_cancel.lock() = Some(CancellationToken::new());

        *task.segments.lock() = vec![s1, s2];
        task
    }

    #[test]
    fn test_slow_tail_ejection_triggers_after_3s_and_preserves_offset() {
        // seg1: 40 KB/s with 4 MB left; seg2: 4 MB/s -> avg ~ 2.02 MB/s -> 15% threshold ~ 303 KB/s
        let task = make_dummy_task(40 * 1024, 4 * 1024 * 1024, 4 * 1024 * 1024);

        // At t=5000 (warmup passed, first slow observation) -> marks slow_since_ms, does not eject yet
        assert!(evaluate_slow_tail_ejection(&task, 5000).is_empty());
        // At t=7900 (< 3s) -> still not ejected
        assert!(evaluate_slow_tail_ejection(&task, 7900).is_empty());
        // At t=8100 (>= 3s sustained) -> ejects seg 1 cleanly!
        let ejected = evaluate_slow_tail_ejection(&task, 8100);
        assert_eq!(ejected, vec![1]);

        let segs = task.segments.lock();
        assert!(segs[0].ejected.load(Ordering::Acquire));
        assert_eq!(
            segs[0].current.load(Ordering::Acquire),
            50 * 1024 * 1024 - 4 * 1024 * 1024
        );
        assert!(!segs[1].ejected.load(Ordering::Acquire));
    }

    #[test]
    fn test_slow_tail_skips_when_remaining_above_16mb() {
        // seg1 has 20 MB left (> 16 MB), so should NOT be ejected by slow-tail rule
        let task = make_dummy_task(20 * 1024, 20 * 1024 * 1024, 4 * 1024 * 1024);
        assert!(evaluate_slow_tail_ejection(&task, 5000).is_empty());
        assert!(evaluate_slow_tail_ejection(&task, 9000).is_empty());
    }

    #[test]
    fn test_mirror_consistency_and_fallback_pool() {
        let primary = ProbeResult {
            url: "https://primary.example.com/model.gguf".to_string(),
            final_url: "https://primary.example.com/model.gguf".to_string(),
            domain: "primary.example.com".to_string(),
            filename: "model.gguf".to_string(),
            total_bytes: Some(1024 * 1024),
            supports_range: true,
            status_code: 206,
            mime_type: None,
            etag: Some("\"abc123\"".to_string()),
            last_modified: None,
            category: Category::Other,
            recommended_connections: 4,
        };

        let mut matching_mirror = primary.clone();
        matching_mirror.url = "https://mirror.example.com/model.gguf".to_string();
        matching_mirror.final_url = matching_mirror.url.clone();
        matching_mirror.domain = "mirror.example.com".to_string();
        assert!(check_mirror_consistency(&primary, &matching_mirror).0);

        let mut bad_etag = matching_mirror.clone();
        bad_etag.etag = Some("\"different\"".to_string());
        assert!(!check_mirror_consistency(&primary, &bad_etag).0);

        let mut bad_size = matching_mirror.clone();
        bad_size.total_bytes = Some(999);
        assert!(!check_mirror_consistency(&primary, &bad_size).0);

        let mut pool = MirrorPoolState::default();
        pool.reset_with_primary(
            primary.url.clone(),
            primary.final_url.clone(),
            primary.domain.clone(),
            primary.etag.clone(),
        );
        pool.add_mirror(
            matching_mirror.url.clone(),
            matching_mirror.final_url.clone(),
            matching_mirror.domain.clone(),
            matching_mirror.etag.clone(),
        );

        let ep1 = pool.acquire_endpoint().unwrap();
        let ep2 = pool.acquire_endpoint().unwrap();
        assert_ne!(ep1.domain, ep2.domain);
        pool.release_endpoint(&ep1.url);
        pool.release_endpoint(&ep2.url);

        // Two failures on mirror disable it and keep primary available
        assert!(!pool.record_failure(&matching_mirror.url, false));
        assert!(pool.record_failure(&matching_mirror.url, false));
        let ep3 = pool.acquire_endpoint().unwrap();
        assert!(ep3.is_primary);
    }
}
