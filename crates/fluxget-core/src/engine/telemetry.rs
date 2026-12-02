use super::DownloadEngine;
use crate::coordinator::{now_ms, ManagedTask};
use crate::models::{SegmentState, TaskDetailSnapshot, TaskStatus, TelemetrySnapshot};
use crate::platform::WakeLockGuard;
use parking_lot::Mutex;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

impl DownloadEngine {
    pub(super) fn spawn_telemetry_loop(engine: Arc<Self>) {
        let last_tick = Mutex::new(Instant::now());
        tokio::spawn(async move {
            let mut tick_count: u64 = 0;
            let mut prev_had_active = false;
            let mut wake_guard: Option<WakeLockGuard> = None;
            let mut last_fs_check = Instant::now() - Duration::from_secs(5);
            let mut fs_active = false;
            let mut prev_fs_quiet_applied = false;
            let mut interval = tokio::time::interval(Duration::from_millis(100));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                tokio::select! {
                    _ = engine.shutdown_notify.notified() => {
                        drop(wake_guard.take());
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
                let (wake_enabled, auto_fs_quiet, base_limit_bps, fs_throttle_pct) = {
                    let s = engine.deps.settings.read();
                    (
                        s.wake_lock_enabled,
                        s.auto_fullscreen_quiet_mode,
                        s.global_speed_limit_bps,
                        s.fullscreen_throttle_percent,
                    )
                };
                let effective_active = has_active || bt_active;

                // #06 RAII WakeLockGuard tied to active task count & wake_lock_enabled setting
                if effective_active && wake_enabled {
                    if wake_guard.is_none() {
                        wake_guard = Some(WakeLockGuard::acquire());
                    }
                } else if wake_guard.is_some() {
                    drop(wake_guard.take());
                }

                // #11 Fullscreen / Game Quiet Mode polling (~2s interval)
                let mut fs_changed = false;
                if auto_fs_quiet {
                    if last_fs_check.elapsed() >= Duration::from_secs(2) {
                        last_fs_check = Instant::now();
                        let detected = crate::platform::is_fullscreen_or_game_active();
                        if detected != fs_active {
                            fs_active = detected;
                            fs_changed = true;
                        }
                    }
                    engine
                        .fullscreen_quiet_active
                        .store(fs_active, Ordering::Release);
                    if fs_active {
                        if base_limit_bps > 0 {
                            let pct = fs_throttle_pct.clamp(1, 100) as u128;
                            let throttled = ((base_limit_bps as u128 * pct) / 100).max(1) as u64;
                            if engine.deps.global_limiter.rate_bps() != throttled {
                                engine.deps.global_limiter.set_rate_bps(throttled);
                            }
                        }
                        prev_fs_quiet_applied = true;
                    } else if prev_fs_quiet_applied {
                        engine.deps.global_limiter.set_rate_bps(base_limit_bps);
                        prev_fs_quiet_applied = false;
                    }
                } else {
                    if fs_active {
                        fs_active = false;
                        fs_changed = true;
                    }
                    engine
                        .fullscreen_quiet_active
                        .store(false, Ordering::Release);
                    if prev_fs_quiet_applied {
                        engine.deps.global_limiter.set_rate_bps(base_limit_bps);
                        prev_fs_quiet_applied = false;
                    }
                }

                if fs_changed {
                    engine.mark_dirty();
                }

                let was_dirty = engine.telemetry_dirty.swap(false, Ordering::AcqRel);

                if !has_active && !prev_had_active && !was_dirty {
                    tokio::select! {
                        _ = engine.shutdown_notify.notified() => {
                            drop(wake_guard.take());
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

    pub(super) fn mark_dirty(&self) {
        self.telemetry_dirty.store(true, Ordering::Release);
        self.telemetry_notify.notify_one();
    }

    pub fn collect_telemetry(&self, dt_secs: f64, record_1s_chart: bool) -> TelemetrySnapshot {
        let list: Vec<Arc<ManagedTask>> = self.tasks.read().clone();
        let smoothing_mode = self.deps.settings.read().speed_smoothing_mode;
        let mut global_speed = 0u64;
        let mut active_tasks = 0usize;
        let mut active_workers = 0usize;
        let mut snapshots = Vec::with_capacity(list.len());
        let mut seg_speeds: Vec<u64> = Vec::with_capacity(32);

        for t in &list {
            let mut snap = t.tick_telemetry_with_mode(dt_secs, smoothing_mode);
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

                let before_len = seg_speeds.len();
                for seg in &snap.segments {
                    if matches!(
                        seg.state,
                        SegmentState::Downloading
                            | SegmentState::Stealing
                            | SegmentState::Connecting
                    ) {
                        seg_speeds.push(seg.speed_bps);
                    }
                }
                if seg_speeds.len() == before_len && snap.speed_bps > 0 {
                    seg_speeds.push(snap.speed_bps);
                }
            }
            if snap.status == TaskStatus::Completed {
                snap.segments = Vec::new();
            }
            snapshots.push(snap);
        }

        seg_speeds.sort_unstable_by(|a, b| b.cmp(a));
        seg_speeds.truncate(16);

        let global_history = {
            let mut hist = self.global_speed_history.lock();
            if record_1s_chart && (active_tasks > 0 || hist.back().copied().unwrap_or(0) > 0) {
                if hist.len() >= 60 {
                    hist.pop_front();
                }
                hist.push_back(global_speed);
            } else if active_tasks > 0 && hist.is_empty() {
                hist.push_back(global_speed);
            }
            hist.iter().copied().collect::<Vec<u64>>()
        };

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
            fullscreen_quiet_active: self.fullscreen_quiet_active.load(Ordering::Acquire),
            active_segment_speeds: seg_speeds,
            global_speed_history: global_history,
        }
    }

    pub fn subscribe_telemetry(&self) -> broadcast::Receiver<TelemetrySnapshot> {
        self.telemetry_tx.subscribe()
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
}
