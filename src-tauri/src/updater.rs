use crate::commands::AppState;
use fluxget_core::{AddTaskRequest, TaskStatus, UpdateApplyResult, UpdateProgressSnapshot};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub const UPDATE_PROGRESS_EVENT: &str = "fluxget://update-progress";

/// Detects whether the current running FluxGet binary is in `"portable"` or `"installer"` mode.
pub fn detect_install_mode() -> String {
    let exe_path = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return "installer".to_string(),
    };
    let Some(exe_dir) = exe_path.parent() else {
        return "installer".to_string();
    };

    if exe_dir.join(".portable").exists()
        || exe_dir.join("fluxget.sqlite3").exists()
        || exe_dir.join("data").is_dir()
    {
        return "portable".to_string();
    }

    #[cfg(target_os = "windows")]
    {
        let dir_lower = exe_dir.to_string_lossy().to_ascii_lowercase();
        let in_program_dirs = dir_lower.contains("\\program files\\")
            || dir_lower.contains("\\program files (x86)\\")
            || dir_lower.contains("\\appdata\\local\\programs\\");
        if !in_program_dirs && !has_matching_nsis_uninstall_entry(&dir_lower) {
            return "portable".to_string();
        }
    }

    "installer".to_string()
}

#[cfg(target_os = "windows")]
fn has_matching_nsis_uninstall_entry(exe_dir_lower: &str) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let keys = [
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\FluxGet",
        r"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\FluxGet",
        r"HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\FluxGet",
    ];
    for key in keys {
        if let Ok(out) = std::process::Command::new("reg")
            .args(["query", key])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            if out.status.success() {
                let txt = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
                if txt.contains(exe_dir_lower) {
                    return true;
                }
            }
        }
    }
    false
}

fn emit_progress(
    app: &AppHandle,
    progress_state: &Arc<Mutex<UpdateProgressSnapshot>>,
    snap: UpdateProgressSnapshot,
) {
    if let Ok(mut guard) = progress_state.lock() {
        *guard = snap.clone();
    }
    let _ = app.emit(UPDATE_PROGRESS_EVENT, &snap);
}

fn normalize_sha256_hex(raw: Option<String>) -> Option<String> {
    raw.map(|s| {
        s.trim()
            .strip_prefix("sha256:")
            .or_else(|| s.trim().strip_prefix("SHA256:"))
            .unwrap_or(s.trim())
            .to_ascii_lowercase()
    })
    .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn resolve_asset_filename(asset_url: &str, asset_name: Option<String>) -> String {
    let raw = asset_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            asset_url
                .split('?')
                .next()
                .and_then(|u| u.rsplit('/').next())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "FluxGet-update.bin".to_string());
    fluxget_core::platform::sanitize_windows_filename(&raw)
}

fn fail_with_progress(
    app: &AppHandle,
    progress_state: &Arc<Mutex<UpdateProgressSnapshot>>,
    msg: String,
) -> String {
    emit_progress(
        app,
        progress_state,
        UpdateProgressSnapshot {
            active: false,
            stage: "error".to_string(),
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0.0,
            speed_bps: 0,
            error: Some(msg.clone()),
        },
    );
    msg
}

pub async fn download_and_apply_update(
    app: AppHandle,
    state: &AppState,
    asset_url: String,
    expected_sha256: Option<String>,
    asset_name: Option<String>,
    _channel: Option<String>,
) -> Result<UpdateApplyResult, String> {
    let clean_url = asset_url.trim().to_string();
    if !clean_url.starts_with("http://") && !clean_url.starts_with("https://") {
        return Err("更新檔案網址必須為 http:// 或 https://".to_string());
    }

    let _guard = state
        .update_lock
        .try_lock()
        .map_err(|_| "已有更新正在下載或套用中，請稍候".to_string())?;

    let progress_state = state.update_progress.clone();
    let detected_mode = detect_install_mode();
    let safe_filename = resolve_asset_filename(&clean_url, asset_name);
    let lower_name = safe_filename.to_ascii_lowercase();

    let effective_mode = if lower_name.ends_with(".zip") {
        "portable".to_string()
    } else if lower_name.ends_with(".exe") || lower_name.ends_with(".msi") {
        "installer".to_string()
    } else {
        detected_mode
    };

    let updates_dir = state.engine.data_dir().join("updates");
    if let Err(e) = std::fs::create_dir_all(&updates_dir) {
        return Err(fail_with_progress(
            &app,
            &progress_state,
            format!("無法建立更新暫存目錄: {e}"),
        ));
    }

    let pre_target_path = updates_dir.join(&safe_filename);
    if pre_target_path.exists() {
        let _ = std::fs::remove_file(&pre_target_path);
    }

    let clean_sha = normalize_sha256_hex(expected_sha256);

    emit_progress(
        &app,
        &progress_state,
        UpdateProgressSnapshot {
            active: true,
            stage: "downloading".to_string(),
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0.0,
            speed_bps: 0,
            error: None,
        },
    );

    let task = state
        .engine
        .add_task(AddTaskRequest {
            url: clean_url.clone(),
            filename: Some(safe_filename.clone()),
            save_dir: Some(updates_dir.to_string_lossy().to_string()),
            max_connections: Some(64),
            force_max_connections: true,
            expected_sha256: clean_sha.clone(),
            expected_hash: clean_sha.as_ref().map(|h| format!("sha256:{h}")),
            start_immediately: Some(true),
            ..Default::default()
        })
        .await
        .map_err(|e| fail_with_progress(&app, &progress_state, format!("{e:#}")))?;

    let task_id = task.id.clone();

    // Stream download progress until completion or failure
    loop {
        let current = state
            .engine
            .list_tasks()
            .into_iter()
            .find(|t| t.id == task_id);

        let Some(t) = current else {
            return Err(fail_with_progress(
                &app,
                &progress_state,
                "更新下載任務已中斷或被移除".to_string(),
            ));
        };

        let pct = if t.total_bytes > 0 {
            ((t.downloaded_bytes as f64 / t.total_bytes as f64) * 100.0).min(100.0)
        } else {
            0.0
        };

        match t.status {
            TaskStatus::Queued | TaskStatus::Probing | TaskStatus::Downloading => {
                emit_progress(
                    &app,
                    &progress_state,
                    UpdateProgressSnapshot {
                        active: true,
                        stage: "downloading".to_string(),
                        downloaded_bytes: t.downloaded_bytes,
                        total_bytes: t.total_bytes,
                        percent: pct,
                        speed_bps: t.speed_bps,
                        error: None,
                    },
                );
            }
            TaskStatus::Verifying => {
                emit_progress(
                    &app,
                    &progress_state,
                    UpdateProgressSnapshot {
                        active: true,
                        stage: "verifying".to_string(),
                        downloaded_bytes: t.downloaded_bytes,
                        total_bytes: t.total_bytes,
                        percent: 100.0,
                        speed_bps: 0,
                        error: None,
                    },
                );
            }
            TaskStatus::Completed => {
                emit_progress(
                    &app,
                    &progress_state,
                    UpdateProgressSnapshot {
                        active: true,
                        stage: "verifying".to_string(),
                        downloaded_bytes: t.total_bytes,
                        total_bytes: t.total_bytes,
                        percent: 100.0,
                        speed_bps: 0,
                        error: None,
                    },
                );
                break;
            }
            TaskStatus::Error => {
                let err_msg = t
                    .error_message
                    .unwrap_or_else(|| "更新下載失敗".to_string());
                let _ = state.engine.delete_task(&task_id, true);
                return Err(fail_with_progress(&app, &progress_state, err_msg));
            }
            TaskStatus::Paused => {
                let _ = state.engine.delete_task(&task_id, true);
                return Err(fail_with_progress(
                    &app,
                    &progress_state,
                    "更新下載已暫停".to_string(),
                ));
            }
        }

        tokio::time::sleep(Duration::from_millis(150)).await;
    }

    let (_, staged_path) = state
        .engine
        .get_task_file_path(&task_id)
        .map_err(|e| fail_with_progress(&app, &progress_state, format!("{e:#}")))?;

    // Clean up temporary updater task record while keeping the downloaded artifact on disk
    let _ = state.engine.delete_task(&task_id, false);

    if !staged_path.is_file() {
        return Err(fail_with_progress(
            &app,
            &progress_state,
            format!("找不到已下載的更新檔案：{}", staged_path.display()),
        ));
    }

    // Explicit SHA-256 verification before executing installer or portable swap
    let sha256_verified = if let Some(expected) = clean_sha.as_ref() {
        let computed = fluxget_core::disk::compute_file_sha256(staged_path.clone())
            .await
            .map_err(|e| fail_with_progress(&app, &progress_state, format!("雜湊計算失敗: {e:#}")))?;

        if !computed.eq_ignore_ascii_case(expected) {
            let _ = std::fs::remove_file(&staged_path);
            return Err(fail_with_progress(
                &app,
                &progress_state,
                format!("SHA-256 驗證失敗 (預期 {expected}，實際 {computed})，已刪除檔案"),
            ));
        }
        true
    } else {
        false
    };

    if effective_mode == "portable" {
        apply_portable_track(
            app,
            state,
            &progress_state,
            &updates_dir,
            &staged_path,
            sha256_verified,
        )
        .await
    } else {
        apply_installer_track(app, state, &progress_state, &staged_path, sha256_verified).await
    }
}

async fn apply_installer_track(
    app: AppHandle,
    state: &AppState,
    progress_state: &Arc<Mutex<UpdateProgressSnapshot>>,
    staged_path: &Path,
    sha256_verified: bool,
) -> Result<UpdateApplyResult, String> {
    emit_progress(
        &app,
        progress_state,
        UpdateProgressSnapshot {
            active: false,
            stage: "applying".to_string(),
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 100.0,
            speed_bps: 0,
            error: None,
        },
    );

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let is_msi = staged_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("msi"))
            .unwrap_or(false);

        if is_msi {
            let staged_str = staged_path.to_string_lossy();
            std::process::Command::new("msiexec")
                .args(["/i", staged_str.as_ref(), "/passive"])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| fail_with_progress(&app, progress_state, format!("無法啟動 MSI 安裝程式: {e}")))?;
        } else {
            std::process::Command::new(staged_path)
                .spawn()
                .map_err(|e| fail_with_progress(&app, progress_state, format!("無法啟動安裝程式: {e}")))?;
        }

        schedule_graceful_exit(app, state.engine.clone());

        Ok(UpdateApplyResult {
            started: true,
            install_mode: "installer".to_string(),
            staged_path: staged_path.to_string_lossy().to_string(),
            sha256_verified,
            will_restart: true,
            message: "已啟動更新安裝程式，FluxGet 將自動關閉以完成覆寫安裝".to_string(),
        })
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = state;
        Ok(UpdateApplyResult {
            started: false,
            install_mode: "installer".to_string(),
            staged_path: staged_path.to_string_lossy().to_string(),
            sha256_verified,
            will_restart: false,
            message: "已下載並驗證更新檔（非 Windows 環境請手動執行安裝）".to_string(),
        })
    }
}

async fn apply_portable_track(
    app: AppHandle,
    state: &AppState,
    progress_state: &Arc<Mutex<UpdateProgressSnapshot>>,
    updates_dir: &Path,
    staged_zip_path: &Path,
    sha256_verified: bool,
) -> Result<UpdateApplyResult, String> {
    emit_progress(
        &app,
        progress_state,
        UpdateProgressSnapshot {
            active: true,
            stage: "staging".to_string(),
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 100.0,
            speed_bps: 0,
            error: None,
        },
    );

    let staging_dir = updates_dir.join("staging");
    if staging_dir.exists() {
        let _ = std::fs::remove_dir_all(&staging_dir);
    }
    if let Err(e) = std::fs::create_dir_all(&staging_dir) {
        return Err(fail_with_progress(
            &app,
            progress_state,
            format!("無法建立更新解壓暫存目錄: {e}"),
        ));
    }

    let script_path = updates_dir.join("apply-portable-update.ps1");
    let script_content = build_portable_swap_ps1();
    if let Err(e) = std::fs::write(&script_path, script_content) {
        return Err(fail_with_progress(
            &app,
            progress_state,
            format!("無法寫入可攜式更新腳本: {e}"),
        ));
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;

        let zip_clone = staged_zip_path.to_path_buf();
        let staging_clone = staging_dir.clone();
        let expand_res = tokio::task::spawn_blocking(move || {
            let cmd = format!(
                "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
                zip_clone.to_string_lossy().replace('\'', "''"),
                staging_clone.to_string_lossy().replace('\'', "''")
            );
            std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-Command", cmd.as_str()])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
        })
        .await
        .map_err(|e| fail_with_progress(&app, progress_state, format!("解壓工作失敗: {e}")))?
        .map_err(|e| fail_with_progress(&app, progress_state, format!("無法執行 PowerShell 解壓: {e}")))?;

        if !expand_res.status.success() {
            let stderr = String::from_utf8_lossy(&expand_res.stderr);
            return Err(fail_with_progress(
                &app,
                progress_state,
                format!("可攜式更新壓縮檔解壓失敗: {stderr}"),
            ));
        }

        let current_exe = std::env::current_exe()
            .map_err(|e| fail_with_progress(&app, progress_state, format!("無法取得目前程式路徑: {e}")))?;
        let exe_dir = current_exe
            .parent()
            .ok_or_else(|| fail_with_progress(&app, progress_state, "無法取得程式目錄".to_string()))?;
        let exe_name = current_exe
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("FluxGet.exe")
            .to_string();

        emit_progress(
            &app,
            progress_state,
            UpdateProgressSnapshot {
                active: false,
                stage: "applying".to_string(),
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 100.0,
                speed_bps: 0,
                error: None,
            },
        );

        let pid_str = std::process::id().to_string();
        let script_str = script_path.to_string_lossy();
        let staging_str = staging_dir.to_string_lossy();
        let exe_dir_str = exe_dir.to_string_lossy();
        std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
                script_str.as_ref(),
                "-OldPid",
                pid_str.as_str(),
                "-StagingDir",
                staging_str.as_ref(),
                "-TargetDir",
                exe_dir_str.as_ref(),
                "-ExeName",
                exe_name.as_str(),
            ])
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn()
            .map_err(|e| fail_with_progress(&app, progress_state, format!("無法啟動可攜式套用腳本: {e}")))?;

        schedule_graceful_exit(app, state.engine.clone());

        Ok(UpdateApplyResult {
            started: true,
            install_mode: "portable".to_string(),
            staged_path: staged_zip_path.to_string_lossy().to_string(),
            sha256_verified,
            will_restart: true,
            message: "已驗證可攜式更新包並啟動原子替換程序，FluxGet 將自動重啟".to_string(),
        })
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (state, staging_dir);
        emit_progress(
            &app,
            progress_state,
            UpdateProgressSnapshot {
                active: false,
                stage: "applying".to_string(),
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 100.0,
                speed_bps: 0,
                error: None,
            },
        );
        Ok(UpdateApplyResult {
            started: false,
            install_mode: "portable".to_string(),
            staged_path: staged_zip_path.to_string_lossy().to_string(),
            sha256_verified,
            will_restart: false,
            message: format!(
                "已下載並驗證更新檔，腳本已產生於 {}（僅於 Windows 自動執行套用）",
                script_path.display()
            ),
        })
    }
}

#[cfg(target_os = "windows")]
fn schedule_graceful_exit(app: AppHandle, engine: Arc<fluxget_core::DownloadEngine>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        engine.shutdown();
        app.exit(0);
    });
}

fn build_portable_swap_ps1() -> &'static str {
    r#"param(
    [Parameter(Mandatory = $true)][int]$OldPid,
    [Parameter(Mandatory = $true)][string]$StagingDir,
    [Parameter(Mandatory = $true)][string]$TargetDir,
    [Parameter(Mandatory = $true)][string]$ExeName
)

$ErrorActionPreference = "Stop"

# 1. Wait up to 15 seconds for running FluxGet process to flush SQLite WAL and exit
$deadline = (Get-Date).AddSeconds(15)
while ((Get-Date) -lt $deadline) {
    $proc = Get-Process -Id $OldPid -ErrorAction SilentlyContinue
    if (-not $proc) { break }
    Start-Sleep -Milliseconds 250
}

# Resolve inner single folder if archive wrapped everything inside one root directory
$SourceRoot = $StagingDir
$topItems = Get-ChildItem -LiteralPath $StagingDir -Force
if ($topItems.Count -eq 1 -and $topItems[0].PSIsContainer) {
    $innerExe = Join-Path $topItems[0].FullName $ExeName
    $innerFallback = Join-Path $topItems[0].FullName "FluxGet.exe"
    if ((Test-Path -LiteralPath $innerExe) -or (Test-Path -LiteralPath $innerFallback)) {
        $SourceRoot = $topItems[0].FullName
    }
}

function Test-IsPreservedRelativePath([string]$rel) {
    $norm = $rel.TrimStart('\', '/').ToLowerInvariant()
    if ($norm -eq "data" -or $norm.StartsWith("data\")) { return $true }
    if ($norm -eq ".portable") { return $true }
    if ($norm -like "fluxget.sqlite3*") { return $true }
    if ($norm -eq "webdav_profiles.json") { return $true }
    if ($norm -like "gdrive_*.json") { return $true }
    return $false
}

$backups = @()
try {
    $files = Get-ChildItem -LiteralPath $SourceRoot -Recurse -File -Force
    foreach ($f in $files) {
        $rel = $f.FullName.Substring($SourceRoot.Length).TrimStart('\', '/')
        if (Test-IsPreservedRelativePath $rel) { continue }

        $dest = Join-Path $TargetDir $rel
        $destParent = Split-Path -Parent $dest
        if (-not (Test-Path -LiteralPath $destParent)) {
            New-Item -ItemType Directory -Force -Path $destParent | Out-Null
        }
        if (Test-Path -LiteralPath $dest) {
            $bak = "$dest.bak"
            Copy-Item -LiteralPath $dest -Destination $bak -Force
            $backups += @{ Dest = $dest; Bak = $bak }
        }
        Copy-Item -LiteralPath $f.FullName -Destination $dest -Force
    }
} catch {
    # Atomic rollback from .bak files on any failure
    foreach ($entry in $backups) {
        if (Test-Path -LiteralPath $entry.Bak) {
            Copy-Item -LiteralPath $entry.Bak -Destination $entry.Dest -Force -ErrorAction SilentlyContinue
        }
    }
    throw
}

# Remove .bak files after clean swap and launch updated FluxGet executable
foreach ($entry in $backups) {
    Remove-Item -LiteralPath $entry.Bak -Force -ErrorAction SilentlyContinue
}

$launchExe = Join-Path $TargetDir $ExeName
if (-not (Test-Path -LiteralPath $launchExe)) {
    $fallbackExe = Join-Path $TargetDir "FluxGet.exe"
    if (Test-Path -LiteralPath $fallbackExe) { $launchExe = $fallbackExe }
}
Start-Process -FilePath $launchExe -WorkingDirectory $TargetDir
"#
}
