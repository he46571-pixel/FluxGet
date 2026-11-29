use anyhow::{Context, Result};
use base64::Engine as _;
use librqbit::api::TorrentIdOrHash;
use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, Session, SessionOptions,
    SessionPersistenceConfig,
};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::OnceCell;

/// Curated public trackers appended to magnet/torrent tasks for faster metadata & peer discovery.
const DEFAULT_PUBLIC_TRACKERS: &[&str] = &[
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://tracker.bittor.pw:1337/announce",
    "udp://public.popcorn-tracker.org:6969/announce",
    "udp://tracker.dler.org:6969/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://open.demonii.com:1337/announce",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentFileItem {
    pub id: usize,
    pub name: String,
    pub length: u64,
    pub downloaded_bytes: u64,
    pub included: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentProbeResult {
    pub info_hash: String,
    pub name: String,
    pub total_bytes: u64,
    pub files: Vec<TorrentFileItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddTorrentRequest {
    /// Magnet URI, 40-char hex InfoHash, or HTTP(S) .torrent URL.
    #[serde(default)]
    pub source: String,
    /// Optional base64-encoded `.torrent` file contents (from local file picker / drag-drop).
    pub torrent_base64: Option<String>,
    /// Custom output folder (defaults to FluxGet default download dir).
    pub save_dir: Option<String>,
    /// Selective file indices to download; `None` downloads all files.
    pub only_files: Option<Vec<usize>>,
    /// Whether to start downloading immediately (default true).
    pub start_immediately: Option<bool>,
    /// Optional per-torrent seed ratio limit (0.0 = stop seeding immediately on completion).
    pub seed_ratio_limit: Option<f64>,
    /// Extra tracker URLs to merge.
    pub extra_trackers: Option<Vec<String>>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BtSettings {
    /// Global BT upload speed limit in bytes/sec (0 = unlimited).
    pub upload_limit_bps: u64,
    /// Global BT download speed limit in bytes/sec (0 = unlimited).
    pub download_limit_bps: u64,
    /// Default seed ratio limit (0.0 = stop seeding right after download finishes; < 0 = unlimited).
    pub seed_ratio_limit: f64,
    /// Automatically append curated public trackers for faster peer discovery.
    pub use_public_trackers: bool,
    /// Automatically wrap multi-file torrents without a single root folder into a subfolder named after the torrent.
    #[serde(default = "default_true")]
    pub auto_create_subfolder: bool,
    /// User-defined custom tracker URLs (one per line in UI).
    #[serde(default)]
    pub custom_trackers: Vec<String>,
}

impl Default for BtSettings {
    fn default() -> Self {
        Self {
            upload_limit_bps: 0,
            download_limit_bps: 0,
            seed_ratio_limit: 0.0,
            use_public_trackers: true,
            auto_create_subfolder: true,
            custom_trackers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentTaskSnapshot {
    pub id: usize,
    pub info_hash: String,
    pub name: String,
    pub save_dir: String,
    pub state: String,
    pub total_bytes: u64,
    pub downloaded_bytes: u64,
    pub uploaded_bytes: u64,
    pub download_speed_bps: u64,
    pub upload_speed_bps: u64,
    pub eta_seconds: Option<u64>,
    pub peers_live: usize,
    pub peers_seen: usize,
    pub seed_ratio: f64,
    pub seed_ratio_limit: f64,
    pub finished: bool,
    pub error: Option<String>,
    pub files: Vec<TorrentFileItem>,
}

pub struct BtManager {
    data_dir: PathBuf,
    default_save_dir: RwLock<PathBuf>,
    session: OnceCell<Arc<Session>>,
    settings: RwLock<BtSettings>,
    /// Per-torrent custom seed ratio limits keyed by info_hash hex.
    ratio_limits: RwLock<HashMap<String, f64>>,
    /// Per-torrent output directories keyed by info_hash hex.
    save_dirs: RwLock<HashMap<String, PathBuf>>,
}

impl BtManager {
    pub fn new(data_dir: PathBuf, default_save_dir: PathBuf) -> Arc<Self> {
        let settings = load_bt_settings(&data_dir).unwrap_or_default();
        Arc::new(Self {
            data_dir,
            default_save_dir: RwLock::new(default_save_dir),
            session: OnceCell::new(),
            settings: RwLock::new(settings),
            ratio_limits: RwLock::new(HashMap::new()),
            save_dirs: RwLock::new(HashMap::new()),
        })
    }

    pub fn set_default_save_dir(&self, dir: PathBuf) {
        *self.default_save_dir.write() = dir;
    }

    pub fn get_settings(&self) -> BtSettings {
        self.settings.read().clone()
    }

    pub async fn update_settings(&self, next: BtSettings) -> Result<BtSettings> {
        *self.settings.write() = next.clone();
        save_bt_settings(&self.data_dir, &next)?;
        if let Some(session) = self.session.get() {
            let up = u64_to_nonzero_u32(next.upload_limit_bps);
            let down = u64_to_nonzero_u32(next.download_limit_bps);
            session.ratelimits.set_upload_bps(up);
            session.ratelimits.set_download_bps(down);
        }
        Ok(next)
    }

    async fn get_or_init_session(&self) -> Result<Arc<Session>> {
        let session = self
            .session
            .get_or_try_init(|| async {
                let save_dir = self.default_save_dir.read().clone();
                std::fs::create_dir_all(&save_dir).ok();
                let persist_dir = self.data_dir.join("bt_session");
                std::fs::create_dir_all(&persist_dir).ok();

                let st = self.settings.read().clone();
                let mut trackers = HashSet::new();
                if st.use_public_trackers {
                    for t in DEFAULT_PUBLIC_TRACKERS {
                        if let Ok(u) = url::Url::parse(t) {
                            trackers.insert(u);
                        }
                    }
                }
                for t in &st.custom_trackers {
                    if let Ok(u) = url::Url::parse(t.trim()) {
                        trackers.insert(u);
                    }
                }

                let opts = SessionOptions {
                    fastresume: true,
                    persistence: Some(SessionPersistenceConfig::Json {
                        folder: Some(persist_dir),
                    }),
                    ratelimits: LimitsConfig {
                        upload_bps: u64_to_nonzero_u32(st.upload_limit_bps),
                        download_bps: u64_to_nonzero_u32(st.download_limit_bps),
                    },
                    trackers,
                    peer_limit: Some(128),
                    client_name_and_version: Some("FluxGet/0.3.0".to_string()),
                    ..Default::default()
                };

                Session::new_with_opts(save_dir, opts)
                    .await
                    .context("無法啟動 BitTorrent 引擎 Session")
            })
            .await?;

        Ok(session.clone())
    }

    fn build_add_torrent<'a>(
        source: &'a str,
        torrent_base64: Option<&str>,
    ) -> Result<AddTorrent<'a>> {
        if let Some(b64) = torrent_base64.filter(|s| !s.trim().is_empty()) {
            let cleaned = b64
                .split(',')
                .next_back()
                .unwrap_or(b64)
                .trim();
            let raw = base64::engine::general_purpose::STANDARD
                .decode(cleaned)
                .context("無效的 .torrent 檔案編碼")?;
            return Ok(AddTorrent::from_bytes(raw));
        }

        let trimmed = source.trim();
        if trimmed.is_empty() {
            anyhow::bail!("請提供磁力連結 (magnet:) 或 .torrent 種子檔");
        }
        Ok(AddTorrent::from_url(trimmed))
    }

    /// Inspect a `.torrent` file or `magnet:` link without downloading any data, returning file list for selective download.
    pub async fn probe_torrent(
        &self,
        source: String,
        torrent_base64: Option<String>,
    ) -> Result<TorrentProbeResult> {
        let session = self.get_or_init_session().await?;
        let add = Self::build_add_torrent(&source, torrent_base64.as_deref())?;
        let st = self.settings.read().clone();
        let mut trackers: Vec<String> = if st.use_public_trackers {
            DEFAULT_PUBLIC_TRACKERS.iter().map(|s| s.to_string()).collect()
        } else {
            Vec::new()
        };
        trackers.extend(
            st.custom_trackers
                .iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
        );
        let trackers = if trackers.is_empty() { None } else { Some(trackers) };

        let opts = AddTorrentOptions {
            list_only: true,
            trackers,
            ..Default::default()
        };

        let resp = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            session.add_torrent(add, Some(opts)),
        )
        .await
        .context("解析磁力連結逾時（30 秒內未取得種子中繼資料，請確認網路或換一個有種子的連結）")??;

        match resp {
            AddTorrentResponse::ListOnly(list_resp) => {
                let info_hash = list_resp.info_hash.as_string();
                let name = list_resp
                    .info
                    .name()
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("torrent_{}", &info_hash[..8.min(info_hash.len())]));

                let mut files = Vec::new();
                let mut total_bytes = 0u64;
                for (idx, fd) in list_resp.info.iter_file_details().enumerate() {
                    let fname = fd.filename.to_pathbuf().to_string_lossy().to_string();
                    total_bytes = total_bytes.saturating_add(fd.len);
                    files.push(TorrentFileItem {
                        id: idx,
                        name: fname,
                        length: fd.len,
                        downloaded_bytes: 0,
                        included: true,
                    });
                }

                Ok(TorrentProbeResult {
                    info_hash,
                    name,
                    total_bytes,
                    files,
                })
            }
            AddTorrentResponse::AlreadyManaged(_, handle)
            | AddTorrentResponse::Added(_, handle) => {
                let default_dir = self.default_save_dir.read().to_string_lossy().to_string();
                let snap = snapshot_handle(
                    handle.id(),
                    &handle,
                    self.settings.read().seed_ratio_limit,
                    default_dir,
                );
                Ok(TorrentProbeResult {
                    info_hash: snap.info_hash,
                    name: snap.name,
                    total_bytes: snap.total_bytes,
                    files: snap.files,
                })
            }
        }
    }

    pub async fn add_torrent(&self, req: AddTorrentRequest) -> Result<TorrentTaskSnapshot> {
        let session = self.get_or_init_session().await?;
        let add = Self::build_add_torrent(&req.source, req.torrent_base64.as_deref())?;

        let st = self.settings.read().clone();
        let mut trackers: Vec<String> = if st.use_public_trackers {
            DEFAULT_PUBLIC_TRACKERS.iter().map(|s| s.to_string()).collect()
        } else {
            Vec::new()
        };
        trackers.extend(
            st.custom_trackers
                .iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
        );
        if let Some(extra) = req.extra_trackers {
            trackers.extend(extra.into_iter().filter(|s| !s.trim().is_empty()));
        }

        let base_dir_str = req
            .save_dir
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| self.default_save_dir.read().to_string_lossy().to_string());

        let mut output_dir_path = PathBuf::from(&base_dir_str);
        if st.auto_create_subfolder {
            if let Ok(probe_add) = Self::build_add_torrent(&req.source, req.torrent_base64.as_deref()) {
                let probe_opts = AddTorrentOptions {
                    list_only: true,
                    trackers: if trackers.is_empty() {
                        None
                    } else {
                        Some(trackers.clone())
                    },
                    ..Default::default()
                };
                if let Ok(Ok(AddTorrentResponse::ListOnly(list_resp))) = tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    session.add_torrent(probe_add, Some(probe_opts)),
                )
                .await
                {
                    let file_names: Vec<String> = list_resp
                        .info
                        .iter_file_details()
                        .map(|fd| fd.filename.to_pathbuf().to_string_lossy().to_string())
                        .collect();
                    let t_name = list_resp
                        .info
                        .name()
                        .map(|s| s.to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| {
                            let h = list_resp.info_hash.as_string();
                            format!("torrent_{}", &h[..8.min(h.len())])
                        });
                    if should_create_bt_subfolder(&file_names) {
                        let safe_sub = crate::platform::sanitize_windows_filename(&t_name);
                        let already_nested = output_dir_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.eq_ignore_ascii_case(&safe_sub));
                        if !safe_sub.is_empty() && !already_nested {
                            output_dir_path = output_dir_path.join(safe_sub);
                        }
                    }
                } else if let Some(dn_name) = extract_magnet_dn(&req.source) {
                    let safe_sub = crate::platform::sanitize_windows_filename(&dn_name);
                    let already_nested = output_dir_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.eq_ignore_ascii_case(&safe_sub));
                    if !safe_sub.is_empty() && !already_nested {
                        output_dir_path = output_dir_path.join(safe_sub);
                    }
                }
            }
        }

        std::fs::create_dir_all(&output_dir_path).ok();
        let output_dir_str = output_dir_path.to_string_lossy().to_string();
        let output_folder = Some(output_dir_str.clone());

        let opts = AddTorrentOptions {
            paused: !req.start_immediately.unwrap_or(true),
            only_files: req.only_files,
            overwrite: true,
            output_folder,
            trackers: if trackers.is_empty() { None } else { Some(trackers) },
            ..Default::default()
        };

        let resp = session
            .add_torrent(add, Some(opts))
            .await
            .context("加入 BT／磁力任務失敗")?;

        let handle = resp
            .into_handle()
            .context("未能取得 BT 任務控制代碼")?;

        let info_hash = handle.info_hash().as_string();
        let ratio_limit = req.seed_ratio_limit.unwrap_or(st.seed_ratio_limit);
        self.ratio_limits.write().insert(info_hash.clone(), ratio_limit);
        self.save_dirs
            .write()
            .insert(info_hash, PathBuf::from(&output_dir_str));

        Ok(snapshot_handle(handle.id(), &handle, ratio_limit, output_dir_str))
    }

    pub async fn list_torrents(&self) -> Vec<TorrentTaskSnapshot> {
        let session = match self.session.get() {
            Some(s) => s.clone(),
            None => {
                // Auto-restore persisted BT session if previous torrents exist on disk
                let persist_dir = self.data_dir.join("bt_session");
                let has_persisted = std::fs::read_dir(&persist_dir)
                    .ok()
                    .and_then(|mut it| it.next())
                    .is_some();
                if !has_persisted {
                    return Vec::new();
                }
                match self.get_or_init_session().await {
                    Ok(s) => s,
                    Err(_) => return Vec::new(),
                }
            }
        };

        let default_ratio = self.settings.read().seed_ratio_limit;
        let default_dir = self.default_save_dir.read().to_string_lossy().to_string();
        let limits = self.ratio_limits.read().clone();
        let save_dirs = self.save_dirs.read().clone();

        let (mut snapshots, to_auto_pause) = session.with_torrents(|iter| {
            let mut list = Vec::new();
            let mut pause_handles = Vec::new();
            for (id, handle) in iter {
                let hash = handle.info_hash().as_string();
                let limit = limits.get(&hash).copied().unwrap_or(default_ratio);
                let dir = save_dirs
                    .get(&hash)
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| default_dir.clone());
                let snap = snapshot_handle(id, handle, limit, dir);
                // Enforce seed ratio limit automatically once download finishes
                if snap.finished
                    && snap.state == "live"
                    && limit >= 0.0
                    && snap.seed_ratio >= limit
                {
                    pause_handles.push(handle.clone());
                }
                list.push(snap);
            }
            (list, pause_handles)
        });

        for handle in to_auto_pause {
            let _ = session.pause(&handle).await;
        }

        snapshots.sort_by_key(|s| std::cmp::Reverse(s.id));
        snapshots
    }

    pub async fn pause_torrent(&self, id: usize) -> Result<()> {
        let session = self.get_or_init_session().await?;
        let handle = session
            .get(TorrentIdOrHash::Id(id))
            .context("找不到指定的 BT 任務")?;
        session.pause(&handle).await?;
        Ok(())
    }

    pub async fn resume_torrent(&self, id: usize) -> Result<()> {
        let session = self.get_or_init_session().await?;
        let handle = session
            .get(TorrentIdOrHash::Id(id))
            .context("找不到指定的 BT 任務")?;
        session.unpause(&handle).await?;
        Ok(())
    }

    pub async fn delete_torrent(&self, id: usize, delete_files: bool) -> Result<()> {
        let session = self.get_or_init_session().await?;
        session.delete(TorrentIdOrHash::Id(id), delete_files).await?;
        Ok(())
    }

    pub async fn update_torrent_files(&self, id: usize, only_files: Vec<usize>) -> Result<()> {
        let session = self.get_or_init_session().await?;
        let handle = session
            .get(TorrentIdOrHash::Id(id))
            .context("找不到指定的 BT 任務")?;
        let set: HashSet<usize> = only_files.into_iter().collect();
        session.update_only_files(&handle, &set).await?;
        Ok(())
    }

    pub fn get_torrent_save_dir(&self, id: usize) -> Option<PathBuf> {
        let session = self.session.get()?;
        let handle = session.get(TorrentIdOrHash::Id(id))?;
        let hash = handle.info_hash().as_string();
        if let Some(dir) = self.save_dirs.read().get(&hash).cloned() {
            return Some(dir);
        }
        Some(self.default_save_dir.read().clone())
    }

    /// Background maintenance: enforce seed ratio limits even when BT modal is closed.
    pub async fn enforce_seed_ratios(&self) {
        let Some(session) = self.session.get() else {
            return;
        };
        let default_ratio = self.settings.read().seed_ratio_limit;
        let limits = self.ratio_limits.read().clone();
        let to_pause = session.with_torrents(|iter| {
            let mut list = Vec::new();
            for (_, handle) in iter {
                let st = handle.stats();
                if st.finished && st.state.to_string() == "live" {
                    let hash = handle.info_hash().as_string();
                    let limit = limits.get(&hash).copied().unwrap_or(default_ratio);
                    let ratio = if st.progress_bytes > 0 {
                        st.uploaded_bytes as f64 / st.progress_bytes as f64
                    } else {
                        0.0
                    };
                    if limit >= 0.0 && ratio >= limit {
                        list.push(handle.clone());
                    }
                }
            }
            list
        });
        for h in to_pause {
            let _ = session.pause(&h).await;
        }
    }

    pub fn has_active_torrents_sync(&self) -> bool {
        let Some(session) = self.session.get() else {
            return false;
        };
        session.with_torrents(|iter| {
            for (_, handle) in iter {
                let st = handle.stats();
                if !st.finished && matches!(st.state.to_string().as_str(), "live" | "initializing") {
                    return true;
                }
            }
            false
        })
    }

    pub fn shutdown(&self) {
        if let Some(session) = self.session.get() {
            session.cancellation_token().cancel();
        }
    }
}

fn u64_to_nonzero_u32(bps: u64) -> Option<NonZeroU32> {
    if bps == 0 {
        None
    } else {
        NonZeroU32::new(bps.min(u32::MAX as u64) as u32)
    }
}

fn snapshot_handle(
    id: usize,
    handle: &Arc<librqbit::ManagedTorrent>,
    seed_ratio_limit: f64,
    save_dir: String,
) -> TorrentTaskSnapshot {
    let stats = handle.stats();
    let info_hash = handle.info_hash().as_string();
    let name = handle
        .name()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("magnet_{}", &info_hash[..8.min(info_hash.len())]));

    let (download_speed_bps, upload_speed_bps, eta_seconds, peers_live, peers_seen) =
        if let Some(live) = &stats.live {
            let down = (live.download_speed.mbps * 1_048_576.0).max(0.0) as u64;
            let up = (live.upload_speed.mbps * 1_048_576.0).max(0.0) as u64;
            let eta = if !stats.finished && down > 0 && stats.total_bytes > stats.progress_bytes {
                Some((stats.total_bytes - stats.progress_bytes) / down)
            } else {
                None
            };
            (
                down,
                up,
                eta,
                live.snapshot.peer_stats.live as usize,
                live.snapshot.peer_stats.seen as usize,
            )
        } else {
            (0, 0, None, 0, 0)
        };

    let seed_ratio = if stats.progress_bytes > 0 {
        stats.uploaded_bytes as f64 / stats.progress_bytes as f64
    } else {
        0.0
    };

    let files = handle
        .with_metadata(|meta| {
            let only_set: Option<HashSet<usize>> = handle.only_files().map(|v| v.into_iter().collect());
            meta.file_infos
                .iter()
                .enumerate()
                .map(|(idx, fi)| {
                    let downloaded = stats.file_progress.get(idx).copied().unwrap_or(0);
                    let included = only_set
                        .as_ref()
                        .map(|s| s.contains(&idx))
                        .unwrap_or(true);
                    TorrentFileItem {
                        id: idx,
                        name: fi.relative_filename.to_string_lossy().to_string(),
                        length: fi.len,
                        downloaded_bytes: downloaded,
                        included,
                    }
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let state = if stats.finished && stats.state.to_string() == "paused" {
        "completed".to_string()
    } else {
        stats.state.to_string()
    };

    TorrentTaskSnapshot {
        id,
        info_hash,
        name,
        save_dir,
        state,
        total_bytes: stats.total_bytes,
        downloaded_bytes: stats.progress_bytes,
        uploaded_bytes: stats.uploaded_bytes,
        download_speed_bps,
        upload_speed_bps,
        eta_seconds,
        peers_live,
        peers_seen,
        seed_ratio,
        seed_ratio_limit,
        finished: stats.finished,
        error: stats.error,
        files,
    }
}

fn bt_settings_path(data_dir: &Path) -> PathBuf {
    data_dir.join("bt_settings.json")
}

fn load_bt_settings(data_dir: &Path) -> Option<BtSettings> {
    let raw = std::fs::read_to_string(bt_settings_path(data_dir)).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_bt_settings(data_dir: &Path, settings: &BtSettings) -> Result<()> {
    std::fs::create_dir_all(data_dir).ok();
    let json = serde_json::to_string_pretty(settings)?;
    std::fs::write(bt_settings_path(data_dir), json)?;
    Ok(())
}

/// Returns `true` if a torrent would scatter multiple top-level items directly into `save_dir`
/// (i.e. > 1 files and NOT all nested under a single shared top-level folder).
fn should_create_bt_subfolder(file_paths: &[String]) -> bool {
    if file_paths.len() <= 1 {
        return false;
    }
    let mut top_folder: Option<String> = None;
    for raw in file_paths {
        let normalized = raw.replace('\\', "/");
        let segs: Vec<&str> = normalized.split('/').filter(|s| !s.is_empty()).collect();
        if segs.len() < 2 {
            return true;
        }
        match &top_folder {
            None => top_folder = Some(segs[0].to_string()),
            Some(first) if first != segs[0] => return true,
            _ => {}
        }
    }
    false
}

fn extract_magnet_dn(source: &str) -> Option<String> {
    let trimmed = source.trim();
    if !trimmed.to_ascii_lowercase().starts_with("magnet:?") {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    for (k, v) in parsed.query_pairs() {
        if k.eq_ignore_ascii_case("dn") {
            let name = v.trim().to_string();
            if !name.is_empty() {
                return Some(name);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_should_create_bt_subfolder() {
        assert!(!should_create_bt_subfolder(&["movie.mkv".to_string()]));
        assert!(!should_create_bt_subfolder(&[
            "Pack/a.exe".to_string(),
            "Pack/b/c.txt".to_string(),
        ]));
        assert!(should_create_bt_subfolder(&[
            "Setup/setup.exe".to_string(),
            "AppDoze.net.url".to_string(),
            "FAQ.txt".to_string(),
        ]));
        assert!(should_create_bt_subfolder(&[
            "DirA/a.txt".to_string(),
            "DirB/b.txt".to_string(),
        ]));
    }

    #[test]
    fn test_extract_magnet_dn() {
        assert_eq!(
            extract_magnet_dn("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Ubuntu+24.04"),
            Some("Ubuntu 24.04".to_string())
        );
        assert_eq!(extract_magnet_dn("https://example.com/file.torrent"), None);
    }
}
