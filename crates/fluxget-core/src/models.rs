use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const MIN_CONNECTIONS: u8 = 1;
pub const MAX_CONNECTIONS: u8 = 64;
pub const DEFAULT_CONNECTIONS: u8 = 16;
pub const SAFE_WARNING_CONNECTIONS: u8 = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskStatus {
    Queued,
    Probing,
    Downloading,
    Paused,
    Verifying,
    Completed,
    Error,
}

impl TaskStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Probing => "probing",
            Self::Downloading => "downloading",
            Self::Paused => "paused",
            Self::Verifying => "verifying",
            Self::Completed => "completed",
            Self::Error => "error",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "queued" => Self::Queued,
            "probing" => Self::Probing,
            "downloading" => Self::Downloading,
            "paused" => Self::Paused,
            "verifying" => Self::Verifying,
            "completed" => Self::Completed,
            "error" => Self::Error,
            _ => Self::Paused,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    Archive,
    Video,
    Audio,
    Application,
    DiskImage,
    Document,
    Other,
}

impl Category {
    pub fn from_filename(filename: &str) -> Self {
        let ext = filename
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" | "zst" | "tgz" => Self::Archive,
            "mp4" | "mkv" | "webm" | "avi" | "mov" | "flv" | "ts" | "m4v" | "wmv" => Self::Video,
            "mp3" | "flac" | "wav" | "aac" | "ogg" | "m4a" | "opus" => Self::Audio,
            "exe" | "msi" | "msix" | "appx" | "bat" | "cmd" | "apk" | "deb" | "rpm" => {
                Self::Application
            }
            "iso" | "img" | "vhd" | "vhdx" | "wim" | "dmg" | "qcow2" => Self::DiskImage,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "csv"
            | "epub" => Self::Document,
            _ => Self::Other,
        }
    }

    pub fn subfolder_name(&self) -> &'static str {
        match self {
            Self::Archive => "Compressed",
            Self::Video => "Videos",
            Self::Audio => "Music",
            Self::Application => "Programs",
            Self::DiskImage => "DiskImages",
            Self::Document => "Documents",
            Self::Other => "General",
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Application => "application",
            Self::DiskImage => "diskImage",
            Self::Document => "document",
            Self::Other => "other",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "archive" => Self::Archive,
            "video" => Self::Video,
            "audio" => Self::Audio,
            "application" => Self::Application,
            "diskImage" => Self::DiskImage,
            "document" => Self::Document,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SegmentState {
    Idle,
    Connecting,
    Downloading,
    Stealing,
    BackingOff,
    Completed,
    Error,
}

impl SegmentState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Connecting => "connecting",
            Self::Downloading => "downloading",
            Self::Stealing => "stealing",
            Self::BackingOff => "backingOff",
            Self::Completed => "completed",
            Self::Error => "error",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "completed" => Self::Completed,
            "error" => Self::Error,
            _ => Self::Idle,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentSnapshot {
    pub id: u32,
    pub start_offset: u64,
    pub current_offset: u64,
    pub end_offset: u64,
    pub speed_bps: u64,
    pub state: SegmentState,
    pub retries: u32,
    pub status_detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    Info,
    Success,
    Warn,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerLogEntry {
    pub seq: u64,
    pub timestamp_ms: u64,
    pub level: LogLevel,
    pub source: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTask {
    pub id: String,
    pub url: String,
    pub final_url: String,
    pub domain: String,
    pub filename: String,
    pub save_dir: String,
    pub category: Category,
    pub total_bytes: u64,
    pub downloaded_bytes: u64,
    pub speed_bps: u64,
    pub eta_seconds: Option<u64>,
    pub status: TaskStatus,
    pub supports_range: bool,
    pub sparse_allocated: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub mime_type: Option<String>,
    pub configured_max_connections: u8,
    pub effective_max_connections: u8,
    pub active_connections: u8,
    pub force_max_connections: bool,
    pub speed_limit_bps: u64,
    pub headers: HashMap<String, String>,
    pub expected_sha256: Option<String>,
    pub computed_sha256: Option<String>,
    pub sha256_verified: Option<bool>,
    #[serde(default)]
    pub expected_hash: Option<String>,
    #[serde(default)]
    pub computed_hash: Option<String>,
    #[serde(default)]
    pub hash_verified: Option<bool>,
    #[serde(default)]
    pub hash_algorithm: Option<String>,
    #[serde(default)]
    pub network_interrupted: bool,
    pub anti_ban_triggered: bool,
    pub anti_ban_note: Option<String>,
    pub dynamic_splits_count: u32,
    pub error_message: Option<String>,
    pub created_at_ms: u64,
    pub completed_at_ms: Option<u64>,
    pub segments: Vec<SegmentSnapshot>,
    #[serde(default)]
    pub media_options: Option<MediaTaskOptions>,
    #[serde(default)]
    pub auto_upload: Option<AutoUploadTarget>,
    #[serde(default)]
    pub auto_upload_status: Option<String>,
    #[serde(default)]
    pub auto_upload_note: Option<String>,
    #[serde(default)]
    pub defender_scan_status: Option<String>,
    #[serde(default)]
    pub defender_scan_note: Option<String>,
    #[serde(default)]
    pub motw_applied: Option<bool>,
    #[serde(default)]
    pub proxy_override: Option<String>,
    #[serde(default)]
    pub mirror_urls: Vec<String>,
}

/// Target destination for automatic post-download backup upload.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoUploadTarget {
    /// "webdav" | "gdrive" | "smb"
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub profile_id: String,
    #[serde(default)]
    pub remote_dir: String,
    #[serde(default)]
    pub smb_path: String,
    #[serde(default)]
    pub smb_username: String,
    #[serde(default)]
    pub smb_password: String,
    #[serde(default)]
    pub delete_local_after_upload: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmbProfile {
    pub id: String,
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchUploadResult {
    pub uploaded: usize,
    pub skipped: usize,
    pub failed: usize,
    pub total_bytes: u64,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaToolsStatus {
    pub yt_dlp_installed: bool,
    pub yt_dlp_version: Option<String>,
    pub yt_dlp_path: Option<String>,
    pub ffmpeg_installed: bool,
    pub ffmpeg_version: Option<String>,
    pub ffmpeg_path: Option<String>,
    pub bin_dir: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaInstallProgress {
    pub installing: bool,
    pub stage: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaFormatOption {
    pub format_id: String,
    pub label: String,
    pub ext: String,
    pub resolution: Option<String>,
    pub fps: Option<f32>,
    pub filesize_approx: Option<u64>,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub is_audio_only: bool,
    pub selector: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaPlaylistItem {
    pub index: u32,
    pub title: String,
    pub url: String,
    pub duration_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaProbeResult {
    pub url: String,
    pub extractor: String,
    pub title: String,
    pub uploader: Option<String>,
    pub duration_secs: Option<u64>,
    pub thumbnail: Option<String>,
    pub is_playlist: bool,
    pub playlist_count: Option<u32>,
    pub formats: Vec<MediaFormatOption>,
    pub subtitles: Vec<String>,
    #[serde(default)]
    pub playlist_items: Vec<MediaPlaylistItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaTaskOptions {
    pub format_selector: String,
    pub audio_only: bool,
    pub audio_format: Option<String>,
    pub merge_output_format: Option<String>,
    pub embed_subtitles: bool,
    pub subtitle_langs: Option<String>,
    pub extractor: Option<String>,
    pub thumbnail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaTaskRequest {
    pub url: String,
    pub title: Option<String>,
    pub save_dir: Option<String>,
    pub format_selector: String,
    #[serde(default)]
    pub audio_only: bool,
    pub audio_format: Option<String>,
    pub merge_output_format: Option<String>,
    #[serde(default)]
    pub embed_subtitles: bool,
    pub subtitle_langs: Option<String>,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub speed_limit_bps: u64,
    pub start_immediately: Option<bool>,
    pub extractor: Option<String>,
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub auto_upload: Option<AutoUploadTarget>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaInterceptPayload {
    pub url: String,
    pub page_url: Option<String>,
    pub title: Option<String>,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub is_direct_stream: bool,
    pub media_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateTaskUrlRequest {
    pub url: String,
    #[serde(default)]
    pub headers: Option<HashMap<String, String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskDetailSnapshot {
    pub task_id: String,
    pub speed_history: Vec<u64>,
    pub logs: Vec<WorkerLogEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeRequest {
    pub url: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub proxy_override: Option<String>,
    #[serde(default)]
    pub mirror_urls: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub url: String,
    pub final_url: String,
    pub domain: String,
    pub filename: String,
    pub total_bytes: Option<u64>,
    pub supports_range: bool,
    pub status_code: u16,
    pub mime_type: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub category: Category,
    pub recommended_connections: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorCandidateInfo {
    pub url: String,
    pub domain: String,
    pub reachable: bool,
    pub supports_range: bool,
    #[serde(default)]
    pub total_bytes: Option<u64>,
    #[serde(default)]
    pub etag: Option<String>,
    pub matches_primary: bool,
    pub latency_ms: u64,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorProbeResult {
    pub primary: ProbeResult,
    pub mirrors: Vec<MirrorCandidateInfo>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddTaskRequest {
    pub url: String,
    pub filename: Option<String>,
    pub save_dir: Option<String>,
    pub category: Option<Category>,
    pub max_connections: Option<u8>,
    #[serde(default)]
    pub force_max_connections: bool,
    #[serde(default)]
    pub speed_limit_bps: u64,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    pub expected_sha256: Option<String>,
    #[serde(default)]
    pub expected_hash: Option<String>,
    pub start_immediately: Option<bool>,
    #[serde(default)]
    pub auto_upload: Option<AutoUploadTarget>,
    #[serde(default)]
    pub proxy_override: Option<String>,
    #[serde(default)]
    pub mirror_urls: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskTuningUpdate {
    pub max_connections: Option<u8>,
    pub force_max_connections: Option<bool>,
    pub speed_limit_bps: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum DuplicateAction {
    #[default]
    Rename,
    Overwrite,
    Skip,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoRouteRule {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub domain_pattern: String,
    #[serde(default)]
    pub ext_pattern: String,
    #[serde(default)]
    pub keyword: String,
    pub target_dir: String,
    #[serde(default)]
    pub auto_upload: Option<AutoUploadTarget>,
}

fn default_true() -> bool {
    true
}

fn default_sched_start() -> u8 {
    1
}

fn default_sched_end() -> u8 {
    7
}

fn default_sched_peak_limit() -> u64 {
    5 * 1024 * 1024
}

fn default_retry_count() -> u8 {
    2
}

fn default_language() -> String {
    "zh-TW".to_string()
}

fn default_throttle_pct() -> u8 {
    20
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SpeedSmoothingMode {
    Fast,
    #[default]
    Balanced,
    Smooth,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineSettings {
    pub default_save_dir: String,
    pub default_max_connections: u8,
    pub max_concurrent_tasks: u8,
    pub per_host_connection_cap: u8,
    pub global_speed_limit_bps: u64,
    pub auto_categorize: bool,
    pub smart_size_quota: bool,
    pub gradual_ramp_up: bool,
    pub clipboard_monitor: bool,
    pub view_mode: String,
    pub theme: String,
    #[serde(default)]
    pub auto_extract: bool,
    #[serde(default)]
    pub auto_extract_delete_archive: bool,
    #[serde(default)]
    pub webhook_url: String,
    #[serde(default)]
    pub post_download_script: String,
    #[serde(default)]
    pub duplicate_action: DuplicateAction,
    #[serde(default)]
    pub completed_retention_days: u32,
    #[serde(default)]
    pub route_rules: Vec<AutoRouteRule>,
    #[serde(default)]
    pub cookie_browser: String,
    #[serde(default)]
    pub cookie_file: String,
    #[serde(default)]
    pub smb_profiles: Vec<SmbProfile>,
    #[serde(default)]
    pub schedule_enabled: bool,
    #[serde(default = "default_sched_start")]
    pub schedule_start_hour: u8,
    #[serde(default = "default_sched_end")]
    pub schedule_end_hour: u8,
    #[serde(default)]
    pub schedule_offpeak_limit_bps: u64,
    #[serde(default = "default_sched_peak_limit")]
    pub schedule_peak_limit_bps: u64,
    #[serde(default = "default_true")]
    pub schedule_auto_resume: bool,
    #[serde(default)]
    pub watch_folder_enabled: bool,
    #[serde(default)]
    pub watch_folder_dir: String,
    #[serde(default = "default_true")]
    pub sound_on_complete: bool,
    #[serde(default)]
    pub quiet_mode: bool,
    #[serde(default = "default_retry_count")]
    pub auto_retry_count: u8,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub auto_upload_target: Option<AutoUploadTarget>,
    #[serde(default)]
    pub always_minimize_to_tray: bool,
    #[serde(default = "default_true")]
    pub wake_lock_enabled: bool,
    #[serde(default = "default_true")]
    pub slow_tail_ejection_enabled: bool,
    #[serde(default = "default_true")]
    pub auto_resume_on_network_recovery: bool,
    #[serde(default)]
    pub update_channel: UpdateChannel,
    #[serde(default = "default_true")]
    pub interactive_toast_enabled: bool,
    #[serde(default = "default_true")]
    pub auto_fullscreen_quiet_mode: bool,
    #[serde(default = "default_throttle_pct")]
    pub fullscreen_throttle_percent: u8,
    #[serde(default = "default_true")]
    pub defender_scan_enabled: bool,
    #[serde(default = "default_true")]
    pub motw_enabled: bool,
    #[serde(default)]
    pub proxy_rules: Vec<crate::network_routing::ProxyRule>,
    #[serde(default)]
    pub default_proxy: String,
    #[serde(default)]
    pub doh_enabled: bool,
    #[serde(default)]
    pub doh_provider: crate::network_routing::DohProvider,
    #[serde(default)]
    pub doh_custom_url: String,
    #[serde(default)]
    pub prefer_http3: bool,
    #[serde(default)]
    pub speed_smoothing_mode: SpeedSmoothingMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

impl UpdateChannel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
        }
    }

    pub fn from_str_opt(raw: Option<&str>) -> Option<Self> {
        match raw.map(str::trim).filter(|s| !s.is_empty())?.to_ascii_lowercase().as_str() {
            "beta" | "prerelease" => Some(Self::Beta),
            "stable" => Some(Self::Stable),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteProfile {
    pub id: String,
    pub name: String,
    pub domain_pattern: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub cookie: String,
    #[serde(default)]
    pub user_agent: String,
    #[serde(default)]
    pub referer: String,
    #[serde(default)]
    pub max_connections: Option<u8>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub notes: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub install_mode: String,
    #[serde(default)]
    pub asset_name: Option<String>,
    #[serde(default)]
    pub asset_url: Option<String>,
    #[serde(default)]
    pub asset_size: Option<u64>,
    #[serde(default)]
    pub expected_sha256: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgressSnapshot {
    pub active: bool,
    pub stage: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub speed_bps: u64,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateApplyResult {
    pub started: bool,
    pub install_mode: String,
    pub staged_path: String,
    pub sha256_verified: bool,
    pub will_restart: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskSpaceInfo {
    pub path: String,
    pub free_bytes: Option<u64>,
    pub low_space: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupImportSummary {
    pub webdav_count: usize,
    pub rules_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformInfo {
    pub os_family: String,
    pub os_display: String,
    pub os_build: u32,
    pub is_windows_11: bool,
    pub is_windows_10: bool,
    pub backdrop_strategy: String,
    pub sparse_io_strategy: String,
    pub system_proxy: Option<String>,
    pub bridge_port: u16,
    #[serde(default)]
    pub http3_supported: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetrySnapshot {
    pub timestamp_ms: u64,
    pub global_speed_bps: u64,
    pub global_speed_limit_bps: u64,
    pub active_task_count: usize,
    pub active_worker_count: usize,
    pub host_pool_active: HashMap<String, usize>,
    pub tasks: Vec<DownloadTask>,
    pub inspected_detail: Option<TaskDetailSnapshot>,
    #[serde(default)]
    pub fullscreen_quiet_active: bool,
    #[serde(default)]
    pub active_segment_speeds: Vec<u64>,
    #[serde(default)]
    pub global_speed_history: Vec<u64>,
}

/// Persistent upload record covering both manual cloud uploads and post-download auto-backups.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadRecord {
    pub id: String,
    /// "manual" or "auto"
    pub source_kind: String,
    /// "webdav" | "gdrive" | "smb"
    pub target_kind: String,
    pub profile_id: String,
    pub target_label: String,
    pub remote_dir: String,
    pub local_path: String,
    pub filename: String,
    pub total_bytes: u64,
    pub uploaded_bytes: u64,
    /// "uploading" | "completed" | "failed"
    pub status: String,
    pub error_message: Option<String>,
    pub created_at_ms: u64,
    pub completed_at_ms: Option<u64>,
    pub task_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GdriveAccountSummary {
    pub id: String,
    pub email: String,
    pub display_name: String,
    pub client_id: String,
    #[serde(default)]
    pub storage_limit: Option<u64>,
    #[serde(default)]
    pub storage_usage: Option<u64>,
    pub is_active: bool,
    pub expires_at_ms: u64,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone)]
pub struct GdriveAccountRecord {
    pub id: String,
    pub email: String,
    pub display_name: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at_ms: u64,
    pub storage_limit: Option<u64>,
    pub storage_usage: Option<u64>,
    pub is_active: bool,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

impl From<&GdriveAccountRecord> for GdriveAccountSummary {
    fn from(r: &GdriveAccountRecord) -> Self {
        Self {
            id: r.id.clone(),
            email: r.email.clone(),
            display_name: r.display_name.clone(),
            client_id: r.client_id.clone(),
            storage_limit: r.storage_limit,
            storage_usage: r.storage_usage,
            is_active: r.is_active,
            expires_at_ms: r.expires_at_ms,
            updated_at_ms: r.updated_at_ms,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudExplorerTarget {
    pub key: String,
    pub target_kind: crate::remote_browse::RemoteTargetKind,
    pub profile_id: String,
    pub label: String,
    pub sublabel: String,
    pub default_path: String,
    pub connected: bool,
    #[serde(default)]
    pub is_active: bool,
}

/// Computes smart connection recommendation (1..=64) based on file size and user cap.
pub fn compute_smart_connections(
    total_bytes: Option<u64>,
    supports_range: bool,
    configured_max: u8,
    smart_quota: bool,
    force_max: bool,
) -> u8 {
    let clamped = configured_max.clamp(MIN_CONNECTIONS, MAX_CONNECTIONS);
    if !supports_range {
        return 1;
    }
    if force_max || !smart_quota {
        return clamped;
    }
    match total_bytes {
        None | Some(0) => 1,
        Some(sz) if sz < 2 * 1024 * 1024 => 1,
        Some(sz) if sz < 20 * 1024 * 1024 => clamped.min(4),
        Some(sz) if sz < 100 * 1024 * 1024 => clamped.min(8),
        Some(sz) if sz < 512 * 1024 * 1024 => clamped.min(16.max(clamped.min(32))),
        Some(_) => clamped,
    }
}
