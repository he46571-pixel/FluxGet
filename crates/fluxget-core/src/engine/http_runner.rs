use super::DownloadEngine;
use crate::grabber::{grab_page_links, SiteGrabResult};
use crate::models::{
    MediaInstallProgress, MediaInterceptPayload, MediaProbeResult, MediaToolsStatus,
};
use crate::torrent::{AddTorrentRequest, BtSettings, TorrentProbeResult, TorrentTaskSnapshot};
use anyhow::Result;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;

impl DownloadEngine {
    /// Background BT watcher: enforces seed-ratio auto-stop every 10s.
    pub(super) fn spawn_bt_monitor_loop(engine: Arc<Self>) {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(10));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = engine.shutdown_notify.notified() => break,
                    _ = interval.tick() => {}
                }
                engine.bt.enforce_seed_ratios().await;
            }
        });
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.data_dir.join("bin")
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
}
