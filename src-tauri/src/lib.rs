pub mod commands;
pub mod toast;
pub mod updater;

use commands::AppState;
use fluxget_core::{start_bridge_server, DownloadEngine, TaskStatus, UpdateProgressSnapshot};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::{ProgressBarState, ProgressBarStatus};
use tauri::{Emitter, Manager, WindowEvent};

pub const BRIDGE_PORT: u16 = 17890;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(toast_uri) = argv
                .iter()
                .skip(1)
                .find(|a| a.to_ascii_lowercase().starts_with("fluxget://toast"))
            {
                if let Some(state) = app.try_state::<AppState>() {
                    if toast::handle_protocol_uri(&state.engine, toast_uri) {
                        return;
                    }
                }
            }
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
            if let Some(mh_url) = argv
                .iter()
                .skip(1)
                .find_map(|a| toast::parse_model_hub_uri(a))
            {
                let _ = app.emit(
                    "fluxget://model-hub-handoff",
                    serde_json::json!({ "url": mh_url }),
                );
            }
            if let Some(torrent_path) = argv
                .iter()
                .skip(1)
                .find(|a| a.to_ascii_lowercase().ends_with(".torrent"))
            {
                if let Some(state) = app.try_state::<AppState>() {
                    if let Ok(mut guard) = state.pending_torrent_path.lock() {
                        *guard = Some(torrent_path.clone());
                    }
                }
                let _ = app.emit("fluxget://open-torrent-file", torrent_path.clone());
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .setup(|app| {
            let engine = tauri::async_runtime::block_on(async {
                DownloadEngine::new(None, BRIDGE_PORT)
            })
            .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;

            let initial_torrent = std::env::args()
                .skip(1)
                .find(|a| a.to_ascii_lowercase().ends_with(".torrent"));

            app.manage(AppState {
                engine: engine.clone(),
                pending_torrent_path: std::sync::Mutex::new(initial_torrent),
                update_progress: Arc::new(Mutex::new(UpdateProgressSnapshot::default())),
                update_lock: Arc::new(tokio::sync::Mutex::new(())),
            });

            toast::register_fluxget_protocol_handler();
            if let Some(toast_uri) = std::env::args()
                .skip(1)
                .find(|a| a.to_ascii_lowercase().starts_with("fluxget://toast"))
            {
                toast::handle_protocol_uri(&engine, &toast_uri);
            }

            let app_handle = app.handle().clone();
            let engine_for_bridge = engine.clone();
            tauri::async_runtime::spawn(async move {
                let _ = start_bridge_server(engine_for_bridge, BRIDGE_PORT).await;
            });

            let app_for_transfer = app_handle.clone();
            let mut transfer_rx = engine.subscribe_cloud_transfer();
            tauri::async_runtime::spawn(async move {
                while let Ok(progress) = transfer_rx.recv().await {
                    let _ = app_for_transfer.emit("fluxget://cloud-transfer-progress", progress);
                }
            });

            let app_for_media = app_handle.clone();
            let mut media_rx = engine.subscribe_media_intercept();
            tauri::async_runtime::spawn(async move {
                while let Ok(payload) = media_rx.recv().await {
                    if let Some(w) = app_for_media.get_webview_window("main") {
                        let _ = w.show();
                        let _ = w.unminimize();
                        let _ = w.set_focus();
                    }
                    let _ = app_for_media.emit("fluxget://media-intercept", payload);
                }
            });

            let app_for_model_hub = app_handle.clone();
            let mut model_hub_rx = engine.subscribe_model_hub_handoff();
            tauri::async_runtime::spawn(async move {
                while let Ok(url) = model_hub_rx.recv().await {
                    if let Some(w) = app_for_model_hub.get_webview_window("main") {
                        let _ = w.show();
                        let _ = w.unminimize();
                        let _ = w.set_focus();
                    }
                    let _ = app_for_model_hub.emit(
                        "fluxget://model-hub-handoff",
                        serde_json::json!({ "url": url }),
                    );
                }
            });

            if let Some(mh_url) = std::env::args()
                .skip(1)
                .find_map(|a| toast::parse_model_hub_uri(&a))
            {
                let app_for_cold_mh = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                    let _ = app_for_cold_mh.emit(
                        "fluxget://model-hub-handoff",
                        serde_json::json!({ "url": mh_url }),
                    );
                });
            }

            // Use WebView2's native opaque surface without DwmExtendFrameIntoClientArea/apply_mica
            // to prevent Windows 11 Build 26xxx/28xxx DWM focus-switch white-screen repaint loss.
            let main_win_opt = app.get_webview_window("main");
            if let Some(ref main_win) = main_win_opt {
                // Start minimized support when launched at Windows boot
                if std::env::args().any(|a| a == "--minimized") {
                    let _ = main_win.hide();
                }
            }

            // Sync Windows 10 / 11 Taskbar Progress Overlay (`ITaskbarList3`) & Interactive Toast notifications
            let win_for_progress = main_win_opt;
            let engine_for_telemetry = engine.clone();
            let mut rx = engine.subscribe_telemetry();
            tauri::async_runtime::spawn(async move {
                let mut last_pct: Option<(u8, u64)> = None;
                let mut prev_statuses: HashMap<String, TaskStatus> = engine_for_telemetry
                    .list_tasks()
                    .into_iter()
                    .map(|t| (t.id, t.status))
                    .collect();

                while let Ok(snap) = rx.recv().await {
                    let mut sum_total = 0u64;
                    let mut sum_done = 0u64;
                    let mut any_downloading = false;
                    let mut any_paused = false;

                    for t in &snap.tasks {
                        let was_completed = prev_statuses
                            .get(&t.id)
                            .map(|s| *s == TaskStatus::Completed)
                            .unwrap_or(false);
                        if t.status == TaskStatus::Completed && !was_completed {
                            let settings = engine_for_telemetry.get_settings();
                            let quiet_fullscreen =
                                settings.auto_fullscreen_quiet_mode && snap.fullscreen_quiet_active;
                            if settings.interactive_toast_enabled
                                && !settings.quiet_mode
                                && !quiet_fullscreen
                            {
                                toast::dispatch_completed_toast(
                                    t.id.clone(),
                                    t.filename.clone(),
                                    t.save_dir.clone(),
                                );
                            }
                        }
                        prev_statuses.insert(t.id.clone(), t.status);

                        match t.status {
                            TaskStatus::Downloading | TaskStatus::Probing | TaskStatus::Verifying => {
                                any_downloading = true;
                                sum_total += t.total_bytes;
                                sum_done += t.downloaded_bytes;
                            }
                            TaskStatus::Paused => {
                                any_paused = true;
                                sum_total += t.total_bytes;
                                sum_done += t.downloaded_bytes;
                            }
                            _ => {}
                        }
                    }

                    if let Some(ref win) = win_for_progress {
                        let (status_code, status_enum, pct) = if any_downloading {
                            let p = if sum_total > 0 {
                                ((sum_done * 100) / sum_total).min(100)
                            } else {
                                10
                            };
                            (1u8, ProgressBarStatus::Normal, Some(p))
                        } else if any_paused && sum_total > 0 {
                            let p = ((sum_done * 100) / sum_total).min(100);
                            (2u8, ProgressBarStatus::Paused, Some(p))
                        } else {
                            (0u8, ProgressBarStatus::None, None)
                        };

                        let key = (status_code, pct.unwrap_or(0));
                        if last_pct != Some(key) {
                            last_pct = Some(key);
                            let _ = win.set_progress_bar(ProgressBarState {
                                status: Some(status_enum),
                                progress: pct,
                            });
                        }
                    }
                }
            });

            // Build Windows System Tray Menu
            let show_item = MenuItem::with_id(app, "show", "開啟 FluxGet 主視窗", true, None::<&str>)?;
            let resume_all_item = MenuItem::with_id(app, "resume_all", "全部開始下載", true, None::<&str>)?;
            let pause_all_item = MenuItem::with_id(app, "pause_all", "全部暫停", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "結束 FluxGet (保存斷點)", true, None::<&str>)?;
            let tray_menu = Menu::with_items(
                app,
                &[&show_item, &resume_all_item, &pause_all_item, &quit_item],
            )?;

            let engine_for_tray = engine.clone();
            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("FluxGet 極流下載器")
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                    "resume_all" => {
                        let _ = engine_for_tray.resume_all();
                    }
                    "pause_all" => {
                        let _ = engine_for_tray.pause_all();
                    }
                    "quit" => {
                        engine_for_tray.shutdown();
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(w) = tray.app_handle().get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _ = tray_builder.build(&app_handle)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            // Minimize main window to System Tray when downloads are active so accidental close never aborts transfers
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let dropzone_open = window.app_handle().get_webview_window("dropzone").is_some();
                    let cloud_open = window
                        .app_handle()
                        .get_webview_window("cloud-explorer")
                        .is_some();
                    if let Some(state) = window.try_state::<AppState>() {
                        let always_tray = state.engine.get_settings().always_minimize_to_tray;
                        let has_running = state.engine.list_tasks().iter().any(|t| {
                            matches!(
                                t.status,
                                TaskStatus::Downloading | TaskStatus::Probing | TaskStatus::Verifying
                            )
                        }) || state.engine.bt_has_active();
                        if always_tray || has_running || dropzone_open || cloud_open {
                            api.prevent_close();
                            let _ = window.hide();
                        } else {
                            state.engine.shutdown();
                        }
                    } else if dropzone_open || cloud_open {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_platform_info,
            commands::probe_url_cmd,
            commands::list_tasks,
            commands::add_task,
            commands::batch_add_tasks,
            commands::pause_task,
            commands::resume_task,
            commands::pause_all,
            commands::resume_all,
            commands::update_task_tuning,
            commands::update_task_url,
            commands::get_task_detail,
            commands::set_inspected_task,
            commands::delete_task,
            commands::get_settings,
            commands::update_settings,
            commands::set_global_speed_limit,
            commands::subscribe_telemetry,
            commands::get_media_tools_status,
            commands::install_media_tools,
            commands::get_media_install_progress,
            commands::probe_media_cmd,
            commands::add_media_task,
            commands::take_pending_media_intercept,
            commands::open_task_file,
            commands::reveal_task_in_folder,
            commands::pick_folder,
            commands::pick_files_cmd,
            commands::get_autostart_enabled,
            commands::set_autostart_enabled,
            commands::trigger_post_complete_action,
            commands::grab_site_links_cmd,
            commands::gdrive_status_cmd,
            commands::gdrive_login_cmd,
            commands::gdrive_logout_cmd,
            commands::gdrive_list_accounts_cmd,
            commands::gdrive_switch_account_cmd,
            commands::gdrive_remove_account_cmd,
            commands::gdrive_list_files_cmd,
            commands::gdrive_download_file_cmd,
            commands::gdrive_upload_task_cmd,
            commands::gdrive_upload_paths_cmd,
            commands::list_cloud_targets_cmd,
            commands::cloud_transfer_start_cmd,
            commands::cloud_transfer_list_cmd,
            commands::cloud_transfer_cancel_cmd,
            commands::cloud_transfer_clear_cmd,
            commands::scan_task_defender_cmd,
            commands::preview_remote_archive_cmd,
            commands::preview_local_archive_cmd,
            commands::probe_mirrors_cmd,
            commands::test_doh_cmd,
            commands::ai_list_providers_cmd,
            commands::ai_save_provider_cmd,
            commands::ai_delete_provider_cmd,
            commands::ai_test_provider_cmd,
            commands::ai_diagnose_task_cmd,
            commands::ai_apply_fix_cmd,
            commands::ai_parse_command_cmd,
            commands::ai_clean_filename_cmd,
            commands::model_hub_inspect_cmd,
            commands::model_hub_enqueue_cmd,
            commands::cloud_watch_list_cmd,
            commands::cloud_watch_save_cmd,
            commands::cloud_watch_delete_cmd,
            commands::cloud_watch_sync_now_cmd,
            commands::telegram_get_config_cmd,
            commands::telegram_save_config_cmd,
            commands::telegram_status_cmd,
            commands::telegram_test_bot_cmd,
            commands::lan_remote_status_cmd,
            commands::lan_remote_set_enabled_cmd,
            commands::lan_remote_rotate_token_cmd,
            commands::cloud_sync_get_config_cmd,
            commands::cloud_sync_save_config_cmd,
            commands::cloud_sync_push_cmd,
            commands::cloud_sync_pull_cmd,
            commands::mcp_get_client_config_cmd,
            commands::open_dropzone_window,
            commands::open_cloud_explorer_window,
            commands::focus_main_window,
            commands::compute_task_hashes_cmd,
            commands::bt_probe_cmd,
            commands::bt_add_cmd,
            commands::bt_list_cmd,
            commands::bt_pause_cmd,
            commands::bt_resume_cmd,
            commands::bt_delete_cmd,
            commands::bt_update_files_cmd,
            commands::bt_get_settings_cmd,
            commands::bt_update_settings_cmd,
            commands::bt_open_folder_cmd,
            commands::webdav_list_profiles_cmd,
            commands::webdav_save_profile_cmd,
            commands::webdav_delete_profile_cmd,
            commands::webdav_test_cmd,
            commands::webdav_list_dir_cmd,
            commands::webdav_download_file_cmd,
            commands::webdav_upload_task_cmd,
            commands::webdav_upload_paths_cmd,
            commands::get_webdav_upload_progress_cmd,
            commands::list_upload_records_cmd,
            commands::delete_upload_record_cmd,
            commands::clear_finished_upload_records_cmd,
            commands::retry_upload_record_cmd,
            commands::browse_upload_target_cmd,
            commands::create_upload_folder_cmd,
            commands::get_disk_space_info_cmd,
            commands::export_backup_bundle_cmd,
            commands::import_backup_bundle_cmd,
            commands::check_app_update_cmd,
            commands::download_and_apply_update_cmd,
            commands::get_update_progress_cmd,
            commands::remote_browse_cmd,
            commands::site_profile_list_cmd,
            commands::site_profile_save_cmd,
            commands::site_profile_delete_cmd,
            commands::parse_curl_cmd,
            commands::rclone_status_cmd,
            commands::rclone_install_cmd,
            commands::rclone_authorize_cmd,
            commands::rclone_start_cmd,
            commands::rclone_stop_cmd,
            commands::rclone_logout_cmd,
            commands::gdrive_expand_folder_cmd,
            commands::take_pending_torrent_file_cmd,
            commands::read_torrent_file_base64_cmd,
            commands::register_torrent_association_cmd,
            commands::check_torrent_association_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("執行 FluxGet Tauri 主程式失敗");
}
