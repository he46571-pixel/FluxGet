use fluxget_core::{
    AddTaskRequest, AddTorrentRequest, AiCommandAction, AiConnectionTestResult, AiDiagnosisResult,
    AiProviderConfig, AiSuggestedFix, AppUpdateInfo, ArchivePreviewResult, BackupImportSummary,
    BatchUploadResult, BtSettings, CleanedFilenameResult, CloudExplorerTarget,
    CloudSyncResult, CloudSyncTargetConfig, CloudTransferProgress, CloudTransferRequest,
    CloudWatchRule, CloudWatchSyncReport, DiskSpaceInfo, DohProvider, DownloadEngine,
    DownloadTask, EngineSettings, FileHashesResult, GdriveAccountSummary, GdriveFileItem,
    GdriveFolderExpandResult, GdriveStatus, LanRemoteStatus, MediaInstallProgress,
    MediaInterceptPayload, MediaProbeResult, MediaTaskRequest, MediaToolsStatus,
    MirrorProbeResult, ModelHubEnqueueRequest, ModelHubInspectResult, ParsedCommandRequest,
    PlatformInfo, ProbeRequest, ProbeResult, RcloneDriveStatus, RemoteBrowseQuery,
    RemoteBrowseResult, SiteGrabResult, SiteProfile, TaskDetailSnapshot, TaskTuningUpdate,
    TelegramBotConfig, TelegramBotStatus, TelemetrySnapshot, TorrentProbeResult,
    TorrentTaskSnapshot, UpdateApplyResult, UpdateProgressSnapshot, WebDavEntry, WebDavProfile,
    WebDavUploadProgress,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::ipc::Channel;
use tauri::{Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;

pub struct AppState {
    pub engine: Arc<DownloadEngine>,
    pub pending_torrent_path: std::sync::Mutex<Option<String>>,
    pub update_progress: Arc<std::sync::Mutex<UpdateProgressSnapshot>>,
    pub update_lock: Arc<tokio::sync::Mutex<()>>,
}

fn err_str(e: anyhow::Error) -> String {
    format!("{e:#}")
}

#[tauri::command]
pub fn get_platform_info(state: State<'_, AppState>) -> PlatformInfo {
    state.engine.platform_info()
}

#[tauri::command]
pub async fn probe_url_cmd(
    state: State<'_, AppState>,
    req: ProbeRequest,
) -> Result<ProbeResult, String> {
    state.engine.probe(req).await.map_err(err_str)
}

#[tauri::command]
pub fn list_tasks(state: State<'_, AppState>) -> Vec<DownloadTask> {
    state.engine.list_tasks()
}

#[tauri::command]
pub async fn add_task(
    state: State<'_, AppState>,
    req: AddTaskRequest,
) -> Result<DownloadTask, String> {
    state.engine.add_task(req).await.map_err(err_str)
}

#[tauri::command]
pub fn pause_task(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    state.engine.pause_task(&task_id).map_err(err_str)
}

#[tauri::command]
pub fn resume_task(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    state.engine.resume_task(&task_id).map_err(err_str)
}

#[tauri::command]
pub fn pause_all(state: State<'_, AppState>) -> Result<(), String> {
    state.engine.pause_all().map_err(err_str)
}

#[tauri::command]
pub fn resume_all(state: State<'_, AppState>) -> Result<(), String> {
    state.engine.resume_all().map_err(err_str)
}

#[tauri::command]
pub fn update_task_tuning(
    state: State<'_, AppState>,
    task_id: String,
    update: TaskTuningUpdate,
) -> Result<DownloadTask, String> {
    state
        .engine
        .update_task_tuning(&task_id, update)
        .map_err(err_str)
}

#[tauri::command]
pub fn get_task_detail(
    state: State<'_, AppState>,
    task_id: String,
) -> Result<TaskDetailSnapshot, String> {
    state.engine.set_inspected_task(Some(task_id.clone()));
    state
        .engine
        .get_task_detail(&task_id)
        .ok_or_else(|| "找不到指定的下載任務".to_string())
}

#[tauri::command]
pub fn set_inspected_task(state: State<'_, AppState>, task_id: Option<String>) {
    state.engine.set_inspected_task(task_id);
}

#[tauri::command]
pub fn delete_task(
    state: State<'_, AppState>,
    task_id: String,
    delete_files: bool,
) -> Result<(), String> {
    state
        .engine
        .delete_task(&task_id, delete_files)
        .map_err(err_str)
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> EngineSettings {
    state.engine.get_settings()
}

#[tauri::command]
pub fn update_settings(
    state: State<'_, AppState>,
    settings: EngineSettings,
) -> Result<EngineSettings, String> {
    state.engine.update_settings(settings).map_err(err_str)
}

#[tauri::command]
pub fn set_global_speed_limit(
    state: State<'_, AppState>,
    speed_limit_bps: u64,
) -> Result<EngineSettings, String> {
    state
        .engine
        .set_global_speed_limit(speed_limit_bps)
        .map_err(err_str)
}

/// Streams 10Hz aggregated telemetry snapshots to WebView2 via Tauri v2 high-speed Channel.
#[tauri::command]
pub async fn subscribe_telemetry(
    state: State<'_, AppState>,
    channel: Channel<TelemetrySnapshot>,
) -> Result<(), String> {
    let engine = state.engine.clone();
    let initial = engine.collect_telemetry(0.1, false);
    let _ = channel.send(initial);

    let mut rx = engine.subscribe_telemetry();
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(snap) => {
                    if channel.send(snap).is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn batch_add_tasks(
    state: State<'_, AppState>,
    reqs: Vec<AddTaskRequest>,
) -> Result<Vec<DownloadTask>, String> {
    state.engine.batch_add_tasks(reqs).await.map_err(err_str)
}

#[tauri::command]
pub fn update_task_url(
    state: State<'_, AppState>,
    task_id: String,
    new_url: String,
    headers: Option<HashMap<String, String>>,
) -> Result<DownloadTask, String> {
    state
        .engine
        .update_task_url(&task_id, new_url, headers)
        .map_err(err_str)
}

#[tauri::command]
pub async fn get_media_tools_status(state: State<'_, AppState>) -> Result<MediaToolsStatus, String> {
    Ok(state.engine.get_media_tools_status().await)
}

#[tauri::command]
pub async fn install_media_tools(state: State<'_, AppState>) -> Result<MediaToolsStatus, String> {
    state.engine.install_media_tools().await.map_err(err_str)
}

#[tauri::command]
pub fn get_media_install_progress(state: State<'_, AppState>) -> MediaInstallProgress {
    state.engine.get_media_install_progress()
}

#[tauri::command]
pub async fn probe_media_cmd(
    state: State<'_, AppState>,
    url: String,
    headers: HashMap<String, String>,
) -> Result<MediaProbeResult, String> {
    state.engine.probe_media(url, headers).await.map_err(err_str)
}

#[tauri::command]
pub async fn add_media_task(
    state: State<'_, AppState>,
    req: MediaTaskRequest,
) -> Result<DownloadTask, String> {
    state.engine.add_media_task(req).await.map_err(err_str)
}

#[tauri::command]
pub fn take_pending_media_intercept(
    state: State<'_, AppState>,
) -> Option<MediaInterceptPayload> {
    state.engine.take_pending_media_intercept()
}

pub fn open_task_file_by_id(engine: &DownloadEngine, task_id: &str) -> Result<(), String> {
    let (dir_path, full_path) = engine.get_task_file_path(task_id).map_err(err_str)?;
    let target = if full_path.exists() {
        full_path
    } else if dir_path.exists() {
        let stem = full_path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty());
        let mut alt_found: Option<PathBuf> = None;
        if let Some(stem_name) = stem {
            for ext in ["mp4", "mkv", "webm", "m4a", "mp3", "flv", "mov"] {
                let candidate = dir_path.join(format!("{stem_name}.{ext}"));
                if candidate.is_file() {
                    alt_found = Some(candidate);
                    break;
                }
            }
        }
        alt_found.ok_or_else(|| format!("檔案不存在或尚未完成：{}", full_path.display()))?
    } else {
        return Err(format!("檔案不存在或尚未完成：{}", full_path.display()));
    };

    fluxget_core::platform::open_path_native(&target).map_err(err_str)?;
    Ok(())
}

#[tauri::command]
pub fn open_task_file(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    open_task_file_by_id(&state.engine, &task_id)
}

pub fn reveal_task_in_folder_by_id(engine: &DownloadEngine, task_id: &str) -> Result<(), String> {
    let (dir_path, full_path) = engine.get_task_file_path(task_id).map_err(err_str)?;
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if full_path.exists() {
            std::process::Command::new("explorer.exe")
                .raw_arg(format!("/select,\"{}\"", full_path.display()))
                .spawn()
                .map_err(|e| format!("無法開啟檔案總管: {e}"))?;
        } else if dir_path.exists() {
            std::process::Command::new("explorer.exe")
                .arg(&dir_path)
                .spawn()
                .map_err(|e| format!("無法開啟資料夾: {e}"))?;
        } else {
            return Err(format!("資料夾不存在：{}", dir_path.display()));
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let target = if dir_path.exists() { &dir_path } else { &full_path };
        let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        std::process::Command::new(opener)
            .arg(target)
            .spawn()
            .map_err(|e| format!("無法開啟資料夾: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
pub fn reveal_task_in_folder(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    reveal_task_in_folder_by_id(&state.engine, &task_id)
}

#[tauri::command]
pub async fn pick_folder(
    app: tauri::AppHandle,
    default_path: Option<String>,
) -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(move || {
        let mut builder = app.dialog().file();
        if let Some(dir) = default_path.filter(|s| !s.trim().is_empty()) {
            let p = PathBuf::from(dir);
            if p.exists() {
                builder = builder.set_directory(p);
            }
        }
        builder
            .blocking_pick_folder()
            .map(|fp| fp.to_string())
    })
    .await
    .map_err(|e| format!("資料夾選擇視窗發生錯誤: {e}"))
}

#[tauri::command]
pub async fn pick_files_cmd(
    app: tauri::AppHandle,
    allow_multiple: bool,
    default_path: Option<String>,
) -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(move || {
        let mut builder = app.dialog().file();
        if let Some(dir) = default_path.filter(|s| !s.trim().is_empty()) {
            let p = PathBuf::from(dir);
            if p.exists() {
                builder = builder.set_directory(p);
            }
        }
        if allow_multiple {
            Ok(builder
                .blocking_pick_files()
                .unwrap_or_default()
                .into_iter()
                .map(|fp| fp.to_string())
                .collect())
        } else {
            Ok(builder
                .blocking_pick_file()
                .map(|fp| vec![fp.to_string()])
                .unwrap_or_default())
        }
    })
    .await
    .map_err(|e| format!("檔案選擇視窗發生錯誤: {e}"))?
}

#[tauri::command]
pub fn get_autostart_enabled(app: tauri::AppHandle) -> Result<bool, String> {
    app.autolaunch()
        .is_enabled()
        .map_err(|e| format!("無法讀取開機啟動狀態: {e}"))
}

#[tauri::command]
pub fn set_autostart_enabled(app: tauri::AppHandle, enabled: bool) -> Result<bool, String> {
    let mgr = app.autolaunch();
    if enabled {
        mgr.enable().map_err(|e| format!("無法啟用開機啟動: {e}"))?;
    } else {
        mgr.disable().map_err(|e| format!("無法停用開機啟動: {e}"))?;
    }
    mgr.is_enabled()
        .map_err(|e| format!("無法驗證開機啟動狀態: {e}"))
}

#[tauri::command]
pub fn trigger_post_complete_action(action: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        match action.as_str() {
            "shutdown" => {
                std::process::Command::new("shutdown")
                    .args(["/s", "/t", "30", "/c", "FluxGet 所有下載任務已完成，將於 30 秒後關機"])
                    .creation_flags(0x08000000)
                    .spawn()
                    .map_err(|e| format!("無法排程關機: {e}"))?;
            }
            "sleep" => {
                std::process::Command::new("rundll32.exe")
                    .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                    .creation_flags(0x08000000)
                    .spawn()
                    .map_err(|e| format!("無法進入休眠/睡眠模式: {e}"))?;
            }
            _ => {}
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn grab_site_links_cmd(
    state: State<'_, AppState>,
    url: String,
    headers: Option<HashMap<String, String>>,
    password: Option<String>,
    max_depth: Option<u8>,
) -> Result<SiteGrabResult, String> {
    state
        .engine
        .grab_site_links(&url, &headers.unwrap_or_default(), password.as_deref(), max_depth)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub fn gdrive_status_cmd(state: State<'_, AppState>) -> GdriveStatus {
    state.engine.gdrive_status()
}

#[tauri::command]
pub async fn gdrive_login_cmd(
    state: State<'_, AppState>,
    client_id: String,
    client_secret: Option<String>,
) -> Result<GdriveStatus, String> {
    state
        .engine
        .gdrive_login(&client_id, client_secret)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub fn gdrive_logout_cmd(state: State<'_, AppState>) -> Result<GdriveStatus, String> {
    state.engine.gdrive_logout().map_err(err_str)
}

#[tauri::command]
pub async fn gdrive_list_files_cmd(
    state: State<'_, AppState>,
    folder_id: Option<String>,
    search: Option<String>,
) -> Result<Vec<GdriveFileItem>, String> {
    state
        .engine
        .gdrive_list_files(folder_id.as_deref(), search.as_deref())
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn gdrive_download_file_cmd(
    state: State<'_, AppState>,
    file_id: String,
    max_connections: Option<u8>,
    save_dir: Option<String>,
    export_format: Option<String>,
    account_id: Option<String>,
) -> Result<DownloadTask, String> {
    state
        .engine
        .gdrive_download_file(&file_id, max_connections, save_dir, export_format, account_id)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn gdrive_upload_task_cmd(
    state: State<'_, AppState>,
    task_id: String,
    folder_id: Option<String>,
    account_id: Option<String>,
) -> Result<GdriveFileItem, String> {
    state
        .engine
        .gdrive_upload_task(&task_id, folder_id.as_deref(), account_id.as_deref())
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn gdrive_upload_paths_cmd(
    state: State<'_, AppState>,
    folder_id: Option<String>,
    local_paths: Vec<String>,
    concurrency: usize,
    overwrite: bool,
    account_id: Option<String>,
) -> Result<BatchUploadResult, String> {
    state
        .engine
        .gdrive_upload_paths(folder_id, local_paths, concurrency, overwrite, account_id)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn open_dropzone_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("dropzone") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(());
    }
    WebviewWindowBuilder::new(
        &app,
        "dropzone",
        WebviewUrl::App("index.html".into()),
    )
    .title("FluxGet 簡易懸浮窗")
    .inner_size(360.0, 315.0)
    .min_inner_size(250.0, 130.0)
    .resizable(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .center()
    .build()
    .map_err(|e| format!("無法建立懸浮球視窗: {e}"))?;
    Ok(())
}

#[tauri::command]
pub async fn open_cloud_explorer_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("cloud-explorer") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(());
    }
    WebviewWindowBuilder::new(
        &app,
        "cloud-explorer",
        WebviewUrl::App("index.html?window=cloud-explorer".into()),
    )
    .title("FluxGet 統一雲端與儲存空間總管")
    .inner_size(1200.0, 780.0)
    .min_inner_size(860.0, 560.0)
    .resizable(true)
    .center()
    .build()
    .map_err(|e| format!("無法建立獨立雲端總管視窗: {e}"))?;
    Ok(())
}

#[tauri::command]
pub fn focus_main_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    Ok(())
}

#[tauri::command]
pub async fn compute_task_hashes_cmd(
    state: State<'_, AppState>,
    task_id: String,
) -> Result<FileHashesResult, String> {
    state
        .engine
        .compute_task_hashes(&task_id)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn bt_probe_cmd(
    state: State<'_, AppState>,
    source: String,
    torrent_base64: Option<String>,
) -> Result<TorrentProbeResult, String> {
    state
        .engine
        .bt_probe(source, torrent_base64)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn bt_add_cmd(
    state: State<'_, AppState>,
    req: AddTorrentRequest,
) -> Result<TorrentTaskSnapshot, String> {
    state.engine.bt_add(req).await.map_err(err_str)
}

#[tauri::command]
pub async fn bt_list_cmd(state: State<'_, AppState>) -> Result<Vec<TorrentTaskSnapshot>, String> {
    Ok(state.engine.bt_list().await)
}

#[tauri::command]
pub async fn bt_pause_cmd(state: State<'_, AppState>, id: usize) -> Result<(), String> {
    state.engine.bt_pause(id).await.map_err(err_str)
}

#[tauri::command]
pub async fn bt_resume_cmd(state: State<'_, AppState>, id: usize) -> Result<(), String> {
    state.engine.bt_resume(id).await.map_err(err_str)
}

#[tauri::command]
pub async fn bt_delete_cmd(
    state: State<'_, AppState>,
    id: usize,
    delete_files: bool,
) -> Result<(), String> {
    state.engine.bt_delete(id, delete_files).await.map_err(err_str)
}

#[tauri::command]
pub async fn bt_update_files_cmd(
    state: State<'_, AppState>,
    id: usize,
    only_files: Vec<usize>,
) -> Result<(), String> {
    state.engine.bt_update_files(id, only_files).await.map_err(err_str)
}

#[tauri::command]
pub fn bt_get_settings_cmd(state: State<'_, AppState>) -> Result<BtSettings, String> {
    Ok(state.engine.bt_get_settings())
}

#[tauri::command]
pub async fn bt_update_settings_cmd(
    state: State<'_, AppState>,
    settings: BtSettings,
) -> Result<BtSettings, String> {
    state.engine.bt_update_settings(settings).await.map_err(err_str)
}

#[tauri::command]
pub fn bt_open_folder_cmd(state: State<'_, AppState>, id: usize) -> Result<(), String> {
    let dir = state
        .engine
        .bt_get_save_dir(id)
        .ok_or_else(|| "找不到指定的 BT 任務資料夾".to_string())?;
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer.exe")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("無法開啟資料夾: {e}"))?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        std::process::Command::new(opener)
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("無法開啟資料夾: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
pub fn webdav_list_profiles_cmd(state: State<'_, AppState>) -> Vec<WebDavProfile> {
    state.engine.webdav_list_profiles()
}

#[tauri::command]
pub fn webdav_save_profile_cmd(
    state: State<'_, AppState>,
    profile: WebDavProfile,
) -> Result<WebDavProfile, String> {
    state.engine.webdav_save_profile(profile).map_err(err_str)
}

#[tauri::command]
pub fn webdav_delete_profile_cmd(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<(), String> {
    state.engine.webdav_delete_profile(&profile_id).map_err(err_str)
}

#[tauri::command]
pub async fn webdav_test_cmd(
    state: State<'_, AppState>,
    profile: WebDavProfile,
) -> Result<String, String> {
    state.engine.webdav_test_connection(profile).await.map_err(err_str)
}

#[tauri::command]
pub async fn webdav_list_dir_cmd(
    state: State<'_, AppState>,
    profile_id: String,
    rel_path: String,
) -> Result<Vec<WebDavEntry>, String> {
    state.engine.webdav_list_dir(&profile_id, &rel_path).await.map_err(err_str)
}

#[tauri::command]
pub async fn webdav_download_file_cmd(
    state: State<'_, AppState>,
    profile_id: String,
    rel_path: String,
    filename: Option<String>,
    save_dir: Option<String>,
) -> Result<DownloadTask, String> {
    state
        .engine
        .webdav_download_file(&profile_id, &rel_path, filename, save_dir)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn webdav_upload_task_cmd(
    state: State<'_, AppState>,
    profile_id: String,
    task_id: String,
    remote_dir: String,
) -> Result<String, String> {
    state
        .engine
        .webdav_upload_task(&profile_id, &task_id, &remote_dir)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn webdav_upload_paths_cmd(
    state: State<'_, AppState>,
    profile_id: String,
    remote_dir: String,
    local_paths: Vec<String>,
    concurrency: usize,
    overwrite: bool,
) -> Result<BatchUploadResult, String> {
    state
        .engine
        .webdav_upload_paths(&profile_id, &remote_dir, local_paths, concurrency, overwrite)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub fn get_webdav_upload_progress_cmd(state: State<'_, AppState>) -> WebDavUploadProgress {
    state.engine.get_webdav_upload_progress()
}

#[tauri::command]
pub fn get_disk_space_info_cmd(
    state: State<'_, AppState>,
    path: Option<String>,
) -> Result<DiskSpaceInfo, String> {
    state.engine.get_disk_space_info(path).map_err(err_str)
}

#[tauri::command]
pub fn export_backup_bundle_cmd(
    state: State<'_, AppState>,
    passphrase: Option<String>,
) -> Result<String, String> {
    state
        .engine
        .export_backup_bundle(passphrase)
        .map_err(err_str)
}

#[tauri::command]
pub async fn import_backup_bundle_cmd(
    state: State<'_, AppState>,
    raw_json: String,
    passphrase: Option<String>,
) -> Result<BackupImportSummary, String> {
    state
        .engine
        .import_backup_bundle(&raw_json, passphrase)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn check_app_update_cmd(
    state: State<'_, AppState>,
    manifest_url: Option<String>,
    channel: Option<String>,
) -> Result<AppUpdateInfo, String> {
    let install_mode = crate::updater::detect_install_mode();
    state
        .engine
        .check_app_update(manifest_url, channel, Some(install_mode))
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn download_and_apply_update_cmd(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    asset_url: String,
    expected_sha256: Option<String>,
    asset_name: Option<String>,
    channel: Option<String>,
) -> Result<UpdateApplyResult, String> {
    crate::updater::download_and_apply_update(
        app,
        &state,
        asset_url,
        expected_sha256,
        asset_name,
        channel,
    )
    .await
}

#[tauri::command]
pub fn get_update_progress_cmd(state: State<'_, AppState>) -> UpdateProgressSnapshot {
    state
        .update_progress
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn rclone_status_cmd(state: State<'_, AppState>) -> RcloneDriveStatus {
    state.engine.rclone_status()
}

#[tauri::command]
pub async fn rclone_install_cmd(state: State<'_, AppState>) -> Result<RcloneDriveStatus, String> {
    state.engine.rclone_install().await.map_err(err_str)
}

#[tauri::command]
pub async fn rclone_authorize_cmd(state: State<'_, AppState>) -> Result<RcloneDriveStatus, String> {
    state
        .engine
        .rclone_authorize_gdrive()
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn rclone_start_cmd(state: State<'_, AppState>) -> Result<RcloneDriveStatus, String> {
    state.engine.rclone_start_bridges().await.map_err(err_str)
}

#[tauri::command]
pub fn rclone_stop_cmd(state: State<'_, AppState>) -> RcloneDriveStatus {
    state.engine.rclone_stop_bridges()
}

#[tauri::command]
pub fn rclone_logout_cmd(state: State<'_, AppState>) -> Result<RcloneDriveStatus, String> {
    state.engine.rclone_logout().map_err(err_str)
}

#[tauri::command]
pub async fn gdrive_expand_folder_cmd(
    state: State<'_, AppState>,
    url_or_id: String,
) -> Result<GdriveFolderExpandResult, String> {
    state
        .engine
        .gdrive_expand_folder(url_or_id)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub fn take_pending_torrent_file_cmd(state: State<'_, AppState>) -> Option<String> {
    state
        .pending_torrent_path
        .lock()
        .ok()
        .and_then(|mut g| g.take())
}

#[tauri::command]
pub fn read_torrent_file_base64_cmd(path: String) -> Result<serde_json::Value, String> {
    let p = PathBuf::from(path.trim());
    let name = p
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file.torrent")
        .to_string();
    let b64 = fluxget_core::platform::read_file_as_base64(&p).map_err(err_str)?;
    Ok(serde_json::json!({
        "filename": name,
        "base64": b64,
    }))
}

#[tauri::command]
pub fn check_torrent_association_cmd() -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("reg")
            .args(["query", r"HKCU\Software\Classes\.torrent", "/ve"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        if let Ok(o) = out {
            let txt = String::from_utf8_lossy(&o.stdout);
            return txt.contains("FluxGet.Torrent");
        }
        false
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

#[tauri::command]
pub fn register_torrent_association_cmd() -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let exe = std::env::current_exe().map_err(|e| format!("無法取得程式路徑：{e}"))?;
        let exe_str = exe.to_string_lossy().to_string();
        let cmd_val = format!("\"{exe_str}\" \"%1\"");

        let steps = [
            vec!["add", r"HKCU\Software\Classes\.torrent", "/ve", "/d", "FluxGet.Torrent", "/f"],
            vec!["add", r"HKCU\Software\Classes\FluxGet.Torrent", "/ve", "/d", "FluxGet BitTorrent 種子檔", "/f"],
            vec!["add", r"HKCU\Software\Classes\FluxGet.Torrent\DefaultIcon", "/ve", "/d", &exe_str, "/f"],
            vec!["add", r"HKCU\Software\Classes\FluxGet.Torrent\shell\open\command", "/ve", "/d", &cmd_val, "/f"],
        ];

        for args in steps {
            let out = std::process::Command::new("reg")
                .args(&args)
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|e| format!("執行登錄檔寫入失敗：{e}"))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                return Err(format!("設定 .torrent 關聯失敗：{err}"));
            }
        }
        Ok(true)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("僅支援 Windows 系統關聯".to_string())
    }
}

#[tauri::command]
pub fn list_upload_records_cmd(state: State<'_, AppState>) -> Vec<fluxget_core::UploadRecord> {
    state.engine.list_upload_records()
}

#[tauri::command]
pub fn delete_upload_record_cmd(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.engine.delete_upload_record(&id).map_err(err_str)
}

#[tauri::command]
pub fn clear_finished_upload_records_cmd(state: State<'_, AppState>) -> Result<(), String> {
    state.engine.clear_finished_upload_records().map_err(err_str)
}

#[tauri::command]
pub async fn retry_upload_record_cmd(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    state
        .engine
        .retry_upload_record(&id)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn browse_upload_target_cmd(
    state: State<'_, AppState>,
    key: String,
    path: String,
) -> Result<serde_json::Value, String> {
    state
        .engine
        .browse_upload_target(&key, &path)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn create_upload_folder_cmd(
    state: State<'_, AppState>,
    key: String,
    parent_path: String,
    folder_name: String,
) -> Result<String, String> {
    state
        .engine
        .create_upload_folder(&key, &parent_path, &folder_name)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn remote_browse_cmd(
    state: State<'_, AppState>,
    query: RemoteBrowseQuery,
) -> Result<RemoteBrowseResult, String> {
    state.engine.remote_browse(query).await.map_err(err_str)
}

#[tauri::command]
pub fn site_profile_list_cmd(state: State<'_, AppState>) -> Result<Vec<SiteProfile>, String> {
    state.engine.list_site_profiles().map_err(err_str)
}

#[tauri::command]
pub fn site_profile_save_cmd(
    state: State<'_, AppState>,
    profile: SiteProfile,
) -> Result<SiteProfile, String> {
    state.engine.save_site_profile(profile).map_err(err_str)
}

#[tauri::command]
pub fn site_profile_delete_cmd(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.engine.delete_site_profile(&id).map_err(err_str)
}

#[tauri::command]
pub fn parse_curl_cmd(raw: String) -> Result<ParsedCommandRequest, String> {
    fluxget_core::parse_curl_or_iwr(&raw).map_err(err_str)
}

#[tauri::command]
pub fn gdrive_list_accounts_cmd(
    state: State<'_, AppState>,
) -> Result<Vec<GdriveAccountSummary>, String> {
    state.engine.gdrive_list_accounts().map_err(err_str)
}

#[tauri::command]
pub fn gdrive_switch_account_cmd(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<GdriveStatus, String> {
    state.engine.gdrive_switch_account(&account_id).map_err(err_str)
}

#[tauri::command]
pub fn gdrive_remove_account_cmd(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<GdriveStatus, String> {
    state.engine.gdrive_remove_account(&account_id).map_err(err_str)
}

#[tauri::command]
pub fn list_cloud_targets_cmd(state: State<'_, AppState>) -> Vec<CloudExplorerTarget> {
    state.engine.list_cloud_targets()
}

#[tauri::command]
pub async fn cloud_transfer_start_cmd(
    _app: tauri::AppHandle,
    state: State<'_, AppState>,
    req: CloudTransferRequest,
) -> Result<CloudTransferProgress, String> {
    state.engine.cloud_transfer_start(req).await.map_err(err_str)
}

#[tauri::command]
pub fn cloud_transfer_list_cmd(state: State<'_, AppState>) -> Vec<CloudTransferProgress> {
    state.engine.cloud_transfer_list()
}

#[tauri::command]
pub fn cloud_transfer_cancel_cmd(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.engine.cloud_transfer_cancel(&id).map_err(err_str)
}

#[tauri::command]
pub fn cloud_transfer_clear_cmd(state: State<'_, AppState>) -> Result<(), String> {
    state.engine.cloud_transfer_clear().map_err(err_str)
}

#[tauri::command]
pub async fn scan_task_defender_cmd(
    state: State<'_, AppState>,
    task_id: String,
) -> Result<DownloadTask, String> {
    state.engine.scan_task_defender(&task_id).await.map_err(err_str)
}

#[tauri::command]
pub async fn preview_remote_archive_cmd(
    state: State<'_, AppState>,
    url: String,
    headers: Option<HashMap<String, String>>,
) -> Result<ArchivePreviewResult, String> {
    state
        .engine
        .preview_remote_archive(&url, headers)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn preview_local_archive_cmd(
    state: State<'_, AppState>,
    task_id: Option<String>,
    file_path: Option<String>,
) -> Result<ArchivePreviewResult, String> {
    state
        .engine
        .preview_local_archive(task_id.as_deref(), file_path.as_deref())
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn probe_mirrors_cmd(
    state: State<'_, AppState>,
    url: String,
    mirror_urls: Vec<String>,
    headers: Option<HashMap<String, String>>,
    proxy_override: Option<String>,
) -> Result<MirrorProbeResult, String> {
    state
        .engine
        .probe_mirrors(&url, mirror_urls, headers, proxy_override)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn test_doh_cmd(
    state: State<'_, AppState>,
    host: String,
    provider: DohProvider,
    custom_url: Option<String>,
) -> Result<Vec<String>, String> {
    state
        .engine
        .test_doh(&host, provider, custom_url)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub fn ai_list_providers_cmd(state: State<'_, AppState>) -> Result<Vec<AiProviderConfig>, String> {
    state.engine.ai_list_providers().map_err(err_str)
}

#[tauri::command]
pub fn ai_save_provider_cmd(
    state: State<'_, AppState>,
    config: AiProviderConfig,
) -> Result<AiProviderConfig, String> {
    state.engine.ai_save_provider(config).map_err(err_str)
}

#[tauri::command]
pub fn ai_delete_provider_cmd(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.engine.ai_delete_provider(&id).map_err(err_str)
}

#[tauri::command]
pub async fn ai_test_provider_cmd(
    state: State<'_, AppState>,
    config: AiProviderConfig,
) -> Result<AiConnectionTestResult, String> {
    state.engine.ai_test_provider(config).await.map_err(err_str)
}

#[tauri::command]
pub async fn ai_diagnose_task_cmd(
    state: State<'_, AppState>,
    task_id: String,
    use_ai: bool,
) -> Result<AiDiagnosisResult, String> {
    state
        .engine
        .ai_diagnose_task(&task_id, use_ai)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn ai_apply_fix_cmd(
    state: State<'_, AppState>,
    task_id: String,
    fix: AiSuggestedFix,
) -> Result<DownloadTask, String> {
    state
        .engine
        .ai_apply_fix(&task_id, fix)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn ai_parse_command_cmd(
    state: State<'_, AppState>,
    input: String,
    execute: bool,
    use_ai: bool,
) -> Result<AiCommandAction, String> {
    state
        .engine
        .ai_parse_command(&input, execute, use_ai)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn ai_clean_filename_cmd(
    state: State<'_, AppState>,
    filename: String,
    url: Option<String>,
    page_title: Option<String>,
    use_ai: bool,
) -> Result<CleanedFilenameResult, String> {
    state
        .engine
        .ai_clean_filename(&filename, url.as_deref(), page_title.as_deref(), use_ai)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn model_hub_inspect_cmd(
    state: State<'_, AppState>,
    url_or_repo: String,
    proxy_override: Option<String>,
) -> Result<ModelHubInspectResult, String> {
    state
        .engine
        .model_hub_inspect(&url_or_repo, proxy_override)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn model_hub_enqueue_cmd(
    state: State<'_, AppState>,
    req: ModelHubEnqueueRequest,
) -> Result<Vec<DownloadTask>, String> {
    state.engine.model_hub_enqueue(req).await.map_err(err_str)
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpClientConfigInfo {
    pub command: String,
    pub args: Vec<String>,
    pub bridge_port: u16,
    pub bridge_url: String,
    pub claude_desktop_json: String,
    pub cursor_json: String,
    pub antigravity_json: String,
    pub tools: Vec<String>,
}

#[tauri::command]
pub fn cloud_watch_list_cmd(state: State<'_, AppState>) -> Result<Vec<CloudWatchRule>, String> {
    state.engine.cloud_watch_list().map_err(err_str)
}

#[tauri::command]
pub fn cloud_watch_save_cmd(
    state: State<'_, AppState>,
    rule: CloudWatchRule,
) -> Result<CloudWatchRule, String> {
    state.engine.cloud_watch_save(rule).map_err(err_str)
}

#[tauri::command]
pub fn cloud_watch_delete_cmd(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.engine.cloud_watch_delete(&id).map_err(err_str)
}

#[tauri::command]
pub async fn cloud_watch_sync_now_cmd(
    state: State<'_, AppState>,
    id: Option<String>,
) -> Result<Vec<CloudWatchSyncReport>, String> {
    state
        .engine
        .cloud_watch_sync_now(id.as_deref())
        .await
        .map_err(err_str)
}

#[tauri::command]
pub fn telegram_get_config_cmd(state: State<'_, AppState>) -> Result<TelegramBotConfig, String> {
    state.engine.telegram_get_config().map_err(err_str)
}

#[tauri::command]
pub fn telegram_save_config_cmd(
    state: State<'_, AppState>,
    cfg: TelegramBotConfig,
) -> Result<TelegramBotConfig, String> {
    state.engine.telegram_save_config(cfg).map_err(err_str)
}

#[tauri::command]
pub fn telegram_status_cmd(state: State<'_, AppState>) -> TelegramBotStatus {
    state.engine.telegram_status()
}

#[tauri::command]
pub async fn telegram_test_bot_cmd(
    state: State<'_, AppState>,
    bot_token: Option<String>,
    chat_id: Option<i64>,
) -> Result<TelegramBotStatus, String> {
    state
        .engine
        .telegram_test_bot(bot_token, chat_id)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub fn lan_remote_status_cmd(state: State<'_, AppState>) -> LanRemoteStatus {
    state.engine.lan_remote_status()
}

#[tauri::command]
pub async fn lan_remote_set_enabled_cmd(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<LanRemoteStatus, String> {
    state
        .engine
        .lan_remote_set_enabled(enabled)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub fn lan_remote_rotate_token_cmd(state: State<'_, AppState>) -> Result<LanRemoteStatus, String> {
    state.engine.lan_remote_rotate_token().map_err(err_str)
}

#[tauri::command]
pub fn cloud_sync_get_config_cmd(
    state: State<'_, AppState>,
) -> Result<CloudSyncTargetConfig, String> {
    state.engine.cloud_sync_get_config().map_err(err_str)
}

#[tauri::command]
pub fn cloud_sync_save_config_cmd(
    state: State<'_, AppState>,
    cfg: CloudSyncTargetConfig,
) -> Result<CloudSyncTargetConfig, String> {
    state.engine.cloud_sync_save_config(cfg).map_err(err_str)
}

#[tauri::command]
pub async fn cloud_sync_push_cmd(
    state: State<'_, AppState>,
    passphrase: String,
    config: Option<CloudSyncTargetConfig>,
) -> Result<CloudSyncResult, String> {
    state
        .engine
        .cloud_sync_push(&passphrase, config)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub async fn cloud_sync_pull_cmd(
    state: State<'_, AppState>,
    passphrase: String,
    config: Option<CloudSyncTargetConfig>,
) -> Result<CloudSyncResult, String> {
    state
        .engine
        .cloud_sync_pull(&passphrase, config)
        .await
        .map_err(err_str)
}

#[tauri::command]
pub fn mcp_get_client_config_cmd(state: State<'_, AppState>) -> McpClientConfigInfo {
    let bridge_port = state.engine.platform_info().bridge_port;
    let bridge_url = format!("http://127.0.0.1:{bridge_port}");
    let bin_name = if cfg!(target_os = "windows") {
        "fluxget-daemon.exe"
    } else {
        "fluxget-daemon"
    };

    let command = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join(bin_name)))
        .filter(|p| p.exists())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| bin_name.to_string());

    let args = vec!["--mcp".to_string()];
    let snippet_obj = serde_json::json!({
        "mcpServers": {
            "fluxget": {
                "command": &command,
                "args": &args,
                "env": {
                    "FLUXGET_PORT": bridge_port.to_string()
                }
            }
        }
    });
    let pretty_json = serde_json::to_string_pretty(&snippet_obj).unwrap_or_default();

    McpClientConfigInfo {
        command,
        args,
        bridge_port,
        bridge_url,
        claude_desktop_json: pretty_json.clone(),
        cursor_json: pretty_json.clone(),
        antigravity_json: pretty_json,
        tools: vec![
            "fluxget_list_tasks".to_string(),
            "fluxget_add_download".to_string(),
            "fluxget_pause_task".to_string(),
            "fluxget_resume_task".to_string(),
            "fluxget_cloud_search".to_string(),
            "fluxget_model_hub_inspect".to_string(),
            "fluxget_cloud_watch_sync".to_string(),
        ],
    }
}
