use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Notify;

struct BucketState {
    available_tokens: f64,
    last_refill: Instant,
}

/// Smooth async Token Bucket rate limiter supporting live updates (`0` = unlimited).
pub struct TokenBucketLimiter {
    rate_bps: AtomicU64,
    state: Mutex<BucketState>,
}

impl TokenBucketLimiter {
    pub fn new(rate_bps: u64) -> Arc<Self> {
        Arc::new(Self {
            rate_bps: AtomicU64::new(rate_bps),
            state: Mutex::new(BucketState {
                available_tokens: rate_bps as f64 * 0.08,
                last_refill: Instant::now(),
            }),
        })
    }

    pub fn set_rate_bps(&self, rate_bps: u64) {
        self.rate_bps.store(rate_bps, Ordering::Release);
        let mut st = self.state.lock();
        st.available_tokens = (rate_bps as f64 * 0.08).min(st.available_tokens.max(16_384.0));
        st.last_refill = Instant::now();
    }

    pub fn rate_bps(&self) -> u64 {
        self.rate_bps.load(Ordering::Acquire)
    }

    pub async fn consume(&self, bytes: usize) {
        if bytes == 0 {
            return;
        }
        loop {
            let rate = self.rate_bps.load(Ordering::Acquire);
            if rate == 0 {
                return;
            }

            let wait_dur = {
                let mut st = self.state.lock();
                let now = Instant::now();
                let elapsed = now.duration_since(st.last_refill).as_secs_f64();
                st.last_refill = now;
                let max_burst = (rate as f64 * 0.12).max(bytes as f64).max(16_384.0);
                st.available_tokens = (st.available_tokens + elapsed * rate as f64).min(max_burst);

                let needed = bytes as f64;
                if st.available_tokens >= needed {
                    st.available_tokens -= needed;
                    None
                } else {
                    let deficit = needed - st.available_tokens;
                    st.available_tokens = 0.0;
                    let secs = (deficit / rate as f64).clamp(0.002, 0.050);
                    Some(Duration::from_secs_f64(secs))
                }
            };

            match wait_dur {
                None => return,
                Some(d) => tokio::time::sleep(d).await,
            }
        }
    }
}

struct HostEntry {
    active: AtomicUsize,
    notify: Notify,
}

/// Per-domain connection pool preventing multi-task connection storms that trigger WAF / IP bans.
pub struct HostPool {
    per_host_cap: AtomicUsize,
    hosts: Mutex<HashMap<String, Arc<HostEntry>>>,
}

pub struct HostPermit {
    entry: Arc<HostEntry>,
}

impl Drop for HostPermit {
    fn drop(&mut self) {
        self.entry.active.fetch_sub(1, Ordering::AcqRel);
        self.entry.notify.notify_one();
    }
}

impl HostPool {
    pub fn new(per_host_cap: u8) -> Arc<Self> {
        Arc::new(Self {
            per_host_cap: AtomicUsize::new(per_host_cap.max(1) as usize),
            hosts: Mutex::new(HashMap::new()),
        })
    }

    pub fn set_per_host_cap(&self, cap: u8) {
        self.per_host_cap.store(cap.max(1) as usize, Ordering::Release);
        let entries: Vec<Arc<HostEntry>> = self.hosts.lock().values().cloned().collect();
        for e in entries {
            e.notify.notify_waiters();
        }
    }

    pub async fn acquire(&self, host: &str) -> HostPermit {
        let entry = {
            let mut map = self.hosts.lock();
            map.entry(host.to_ascii_lowercase())
                .or_insert_with(|| {
                    Arc::new(HostEntry {
                        active: AtomicUsize::new(0),
                        notify: Notify::new(),
                    })
                })
                .clone()
        };

        loop {
            let notified = entry.notify.notified();
            let cap = self.per_host_cap.load(Ordering::Acquire).max(1);
            let cur = entry.active.load(Ordering::Acquire);
            if cur < cap
                && entry
                    .active
                    .compare_exchange(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                return HostPermit {
                    entry: entry.clone(),
                };
            }
            notified.await;
        }
    }

    /// Non-blocking try_acquire used during opportunistic dynamic work-stealing.
    pub fn try_acquire(&self, host: &str) -> Option<HostPermit> {
        let entry = {
            let mut map = self.hosts.lock();
            map.entry(host.to_ascii_lowercase())
                .or_insert_with(|| {
                    Arc::new(HostEntry {
                        active: AtomicUsize::new(0),
                        notify: Notify::new(),
                    })
                })
                .clone()
        };
        let cap = self.per_host_cap.load(Ordering::Acquire).max(1);
        let mut cur = entry.active.load(Ordering::Acquire);
        while cur < cap {
            match entry.active.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(HostPermit { entry }),
                Err(actual) => cur = actual,
            }
        }
        None
    }

    pub fn snapshot(&self) -> HashMap<String, usize> {
        let map = self.hosts.lock();
        map.iter()
            .filter_map(|(k, v)| {
                let c = v.active.load(Ordering::Relaxed);
                if c > 0 {
                    Some((k.clone(), c))
                } else {
                    None
                }
            })
            .collect()
    }
}
