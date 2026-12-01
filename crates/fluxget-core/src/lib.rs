pub mod ai_assistant;
pub mod archive_preview;
pub mod automation;
pub mod bridge;
pub mod cloud_sync_snapshot;
pub mod cloud_transfer;
pub mod cloud_watch;
pub mod coordinator;
pub mod curl_parser;
pub mod disk;
pub mod engine;
pub mod gdrive;
pub mod grabber;
pub mod limiter;
pub mod media;
pub mod model_hub;
pub mod models;
pub mod network_routing;
pub mod platform;
pub mod probe;
pub mod rclone;
pub mod remote_browse;
pub mod remote_control;
pub mod storage;
pub mod torrent;
pub mod webdav;

pub use ai_assistant::{
    AiCommandAction, AiConnectionTestResult, AiDiagnosisResult, AiProviderConfig, AiProviderKind,
    AiSuggestedFix, CleanedFilenameResult,
};
pub use archive_preview::{
    analyze_archive_security, preview_local_archive, preview_remote_zip, ArchiveEntryItem,
    ArchivePreviewResult, ArchiveSecuritySeverity, ArchiveSecurityWarning,
};
pub use automation::FileHashesResult;
pub use bridge::{build_bridge_router, start_bridge_server};
pub use cloud_sync_snapshot::{CloudSyncResult, CloudSyncTargetConfig};
pub use cloud_transfer::{
    CloudTransferContext, CloudTransferEndpoint, CloudTransferProgress, CloudTransferRequest,
};
pub use cloud_watch::{CloudWatchRule, CloudWatchSyncReport};
pub use curl_parser::{parse_curl_or_iwr, ParsedCommandRequest};
pub use disk::{compute_file_md5, compute_file_sha256, parse_expected_hash};
pub use engine::{DownloadEngine, APP_VERSION};
pub use gdrive::{GdriveExpandedFile, GdriveFileItem, GdriveFolderExpandResult, GdriveStatus};
pub use grabber::{GrabbedLinkItem, SiteGrabResult};
pub use media::{is_media_platform_url, normalize_media_url};
pub use model_hub::{ModelHubEnqueueRequest, ModelHubFileItem, ModelHubInspectResult};
pub use models::*;
pub use network_routing::{DohProvider, ProxyRule, HTTP3_COMPILED};
pub use platform::{is_fullscreen_or_game_active, DefenderScanOutcome, WakeLockGuard};
pub use rclone::{RcloneDriveStatus, RcloneManager};
pub use remote_browse::{
    GoogleDocExportOption, RemoteBrowseItem, RemoteBrowseQuery, RemoteBrowseResult,
    RemoteMatchMode, RemoteSearchScope, RemoteSortDir, RemoteSortField, RemoteTargetKind,
};
pub use remote_control::{LanRemoteStatus, TelegramBotConfig, TelegramBotStatus};
pub use torrent::{
    AddTorrentRequest, BtManager, BtSettings, TorrentFileItem, TorrentProbeResult,
    TorrentTaskSnapshot,
};
pub use webdav::{parse_webdav_date_ms, WebDavEntry, WebDavProfile, WebDavUploadProgress};

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::collections::HashMap;
    use std::time::Duration;

    #[test]
    fn test_windows_filename_sanitizer() {
        assert_eq!(
            platform::sanitize_windows_filename("  bad<name>:test|file?.zip.  "),
            "bad_name__test_file_.zip"
        );
        assert_eq!(platform::sanitize_windows_filename("CON.exe"), "_CON.exe");
        assert_eq!(platform::sanitize_windows_filename("nul"), "_nul");
    }

    #[test]
    fn test_smart_connection_quotas() {
        // Small < 2MB file -> 1 thread
        assert_eq!(
            compute_smart_connections(Some(512 * 1024), true, 32, true, false),
            1
        );
        // 50MB file -> capped at 8 unless forced
        assert_eq!(
            compute_smart_connections(Some(50 * 1024 * 1024), true, 32, true, false),
            8
        );
        // Forced 64 threads -> 64
        assert_eq!(
            compute_smart_connections(Some(50 * 1024 * 1024), true, 64, true, true),
            64
        );
        // Server without Range -> always 1
        assert_eq!(
            compute_smart_connections(Some(500 * 1024 * 1024), false, 64, true, true),
            1
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn test_multithreaded_work_stealing_and_antiban_integrity() -> anyhow::Result<()> {
        let tmp_root =
            std::env::temp_dir().join(format!("fluxget_test_{}", uuid::Uuid::new_v4()));
        let data_dir = tmp_root.join("data");
        let save_dir = tmp_root.join("downloads");
        std::fs::create_dir_all(&save_dir)?;

        let engine = DownloadEngine::new(Some(data_dir), 0)?;
        let addr = start_bridge_server(engine.clone(), 0).await?;
        let port = addr.port();

        // Compute expected SHA-256 of deterministic 48MB stream (`((pos * 1315423911) ^ (pos >> 7)) as u8`)
        let total_size: u64 = 48 * 1024 * 1024;
        let expected_sha = {
            let mut hasher = Sha256::new();
            let mut chunk = vec![0u8; 64 * 1024];
            let mut offset = 0u64;
            while offset < total_size {
                let n = (total_size - offset).min(64 * 1024) as usize;
                for (i, b) in chunk[..n].iter_mut().enumerate() {
                    let pos = offset + i as u64;
                    *b = ((pos.wrapping_mul(1315423911)) ^ (pos >> 7)) as u8;
                }
                hasher.update(&chunk[..n]);
                offset += n as u64;
            }
            hex::encode(hasher.finalize())
        };

        // Request 16 forced connections against `48mb-antiban` (which returns HTTP 429 above 6 concurrent streams!)
        let url = format!("http://127.0.0.1:{port}/api/v1/lab-file/48mb-antiban");
        let added = engine
            .add_task(AddTaskRequest {
                url,
                filename: Some("antiban_verified.zip".to_string()),
                save_dir: Some(save_dir.to_string_lossy().to_string()),
                category: Some(Category::Archive),
                max_connections: Some(16),
                force_max_connections: true,
                speed_limit_bps: 0,
                headers: HashMap::new(),
                expected_sha256: Some(expected_sha.clone()),
                expected_hash: None,
                start_immediately: Some(true),
                auto_upload: None,
                ..Default::default()
            })
            .await?;

        // Wait until Completed (or Error)
        let deadline = std::time::Instant::now() + Duration::from_secs(45);
        loop {
            let tasks = engine.list_tasks();
            let cur = tasks.iter().find(|t| t.id == added.id).unwrap();
            if cur.status == TaskStatus::Completed {
                assert_eq!(cur.computed_sha256.as_deref(), Some(expected_sha.as_str()));
                assert_eq!(cur.sha256_verified, Some(true));
                assert!(
                    cur.anti_ban_triggered,
                    "Expected HTTP 429 anti-ban auto-fallback to trigger"
                );
                break;
            }
            if cur.status == TaskStatus::Error {
                anyhow::bail!("Download task failed unexpectedly: {:?}", cur.error_message);
            }
            if std::time::Instant::now() > deadline {
                anyhow::bail!("Timed out waiting for multi-threaded download completion");
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }

        engine.shutdown();
        let _ = std::fs::remove_dir_all(&tmp_root);
        Ok(())
    }

    #[test]
    fn test_media_platform_url_detection() {
        assert!(is_media_platform_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ"));
        assert!(is_media_platform_url("https://youtu.be/dQw4w9WgXcQ"));
        assert!(is_media_platform_url("https://www.bilibili.com/video/BV1xx411c7mD"));
        assert!(is_media_platform_url("https://www.tiktok.com/@user/video/12345"));
        assert!(is_media_platform_url("https://x.com/user/status/123456"));
        assert!(is_media_platform_url("https://cdn.example.com/live/stream.m3u8?token=abc"));
        assert!(!is_media_platform_url("https://releases.ubuntu.com/24.04/ubuntu.iso"));
        assert!(!is_media_platform_url("not-a-url"));
    }

    #[test]
    fn test_normalize_bilibili_url() {
        assert_eq!(
            normalize_media_url(
                "https://www.bilibili.com/zh-Hans/video/BV1H9yUziEAR/?trackid=web_pegasus_0.ro"
            ),
            "https://www.bilibili.com/video/BV1H9yUziEAR"
        );
        assert_eq!(
            normalize_media_url(
                "https://m.bilibili.com/zh-Hant/video/BV1H9yUziEAR/?p=2&spm_id_from=333.1007"
            ),
            "https://www.bilibili.com/video/BV1H9yUziEAR?p=2"
        );
    }

    #[test]
    fn test_resolve_duplicate_filename() {
        let tmp = std::env::temp_dir().join(format!("fluxget_dup_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("report.pdf"), b"v1").unwrap();
        std::fs::write(tmp.join("report (1).pdf"), b"v2").unwrap();

        let renamed = engine::resolve_duplicate_filename_in_dir(
            &tmp,
            "report.pdf",
            DuplicateAction::Rename,
            &[],
        )
        .unwrap();
        assert_eq!(renamed, "report (2).pdf");

        let renamed_with_queue = engine::resolve_duplicate_filename_in_dir(
            &tmp,
            "report.pdf",
            DuplicateAction::Rename,
            &["report (2).pdf".to_string()],
        )
        .unwrap();
        assert_eq!(renamed_with_queue, "report (3).pdf");

        let overwrite = engine::resolve_duplicate_filename_in_dir(
            &tmp,
            "report.pdf",
            DuplicateAction::Overwrite,
            &[],
        )
        .unwrap();
        assert_eq!(overwrite, "report.pdf");

        let skipped = engine::resolve_duplicate_filename_in_dir(
            &tmp,
            "report.pdf",
            DuplicateAction::Skip,
            &[],
        );
        assert!(skipped.is_err());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_dpapi_roundtrip_and_plaintext_migration() {
        let secret = "P@ssw0rd_中文密碼!#%";
        let protected = platform::dpapi_protect_string(secret);
        #[cfg(target_os = "windows")]
        {
            assert!(protected.starts_with("dpapi:v1:"));
            assert_ne!(protected, secret);
        }
        assert_eq!(platform::dpapi_unprotect_string(&protected), secret);
        // Legacy plaintext passes through transparently
        assert_eq!(platform::dpapi_unprotect_string("legacy_plain"), "legacy_plain");
        assert_eq!(platform::dpapi_protect_string(""), "");
    }

    #[test]
    fn test_auto_route_rule_matching() {
        let rules = vec![
            AutoRouteRule {
                id: "r1".to_string(),
                name: "Linux ISO".to_string(),
                enabled: true,
                domain_pattern: "".to_string(),
                ext_pattern: "iso, img".to_string(),
                keyword: "".to_string(),
                target_dir: "D:\\ISO".to_string(),
                auto_upload: None,
            },
            AutoRouteRule {
                id: "r2".to_string(),
                name: "B站".to_string(),
                enabled: true,
                domain_pattern: "*.bilibili.com".to_string(),
                ext_pattern: "mp4".to_string(),
                keyword: "4K".to_string(),
                target_dir: "E:\\Bili4K".to_string(),
                auto_upload: None,
            },
        ];

        assert_eq!(
            engine::match_auto_route_rule(&rules, "releases.ubuntu.com", "ubuntu-24.04.iso"),
            Some("D:\\ISO".to_string())
        );
        assert_eq!(
            engine::match_auto_route_rule(&rules, "www.bilibili.com", "紀錄片_4K.mp4"),
            Some("E:\\Bili4K".to_string())
        );
        assert_eq!(
            engine::match_auto_route_rule(&rules, "www.bilibili.com", "紀錄片_1080p.mp4"),
            None
        );
    }

    #[tokio::test]
    async fn test_backup_export_import_roundtrip() -> anyhow::Result<()> {
        let tmp1 = std::env::temp_dir().join(format!("fluxget_bk1_{}", uuid::Uuid::new_v4()));
        let tmp2 = std::env::temp_dir().join(format!("fluxget_bk2_{}", uuid::Uuid::new_v4()));
        let eng1 = DownloadEngine::new(Some(tmp1.clone()), 0)?;
        let mut s = eng1.get_settings();
        s.route_rules.push(AutoRouteRule {
            id: "r1".to_string(),
            name: "ISO".to_string(),
            enabled: true,
            domain_pattern: "".to_string(),
            ext_pattern: "iso".to_string(),
            keyword: "".to_string(),
            target_dir: "D:\\ISO".to_string(),
            auto_upload: None,
        });
        eng1.update_settings(s)?;
        eng1.webdav_save_profile(WebDavProfile {
            id: "nas1".to_string(),
            name: "MyNAS".to_string(),
            base_url: "http://192.168.1.10:5005".to_string(),
            username: "admin".to_string(),
            password: "secret_password".to_string(),
            allow_insecure_tls: false,
        })?;

        let exported = eng1.export_backup_bundle(Some("myPass123".to_string()))?;
        let eng2 = DownloadEngine::new(Some(tmp2.clone()), 0)?;
        let summary = eng2
            .import_backup_bundle(&exported, Some("myPass123".to_string()))
            .await?;
        assert_eq!(summary.webdav_count, 1);
        assert_eq!(summary.rules_count, 1);
        assert_eq!(eng2.webdav_list_profiles()[0].password, "secret_password");
        assert_eq!(eng2.get_settings().route_rules[0].target_dir, "D:\\ISO");
        // Wrong passphrase must fail integrity check
        assert!(eng2
            .import_backup_bundle(&exported, Some("wrong".to_string()))
            .await
            .is_err());

        eng1.shutdown();
        eng2.shutdown();
        let _ = std::fs::remove_dir_all(&tmp1);
        let _ = std::fs::remove_dir_all(&tmp2);
        Ok(())
    }

    #[test]
    fn test_schedule_hour_in_window() {
        // Normal window 01:00..07:00
        assert!(engine::is_hour_in_schedule_window(1, 1, 7));
        assert!(engine::is_hour_in_schedule_window(6, 1, 7));
        assert!(!engine::is_hour_in_schedule_window(7, 1, 7));
        assert!(!engine::is_hour_in_schedule_window(23, 1, 7));
        // Overnight wrap 23:00..07:00
        assert!(engine::is_hour_in_schedule_window(23, 23, 7));
        assert!(engine::is_hour_in_schedule_window(0, 23, 7));
        assert!(engine::is_hour_in_schedule_window(6, 23, 7));
        assert!(!engine::is_hour_in_schedule_window(7, 23, 7));
        assert!(!engine::is_hour_in_schedule_window(14, 23, 7));
    }

    #[tokio::test]
    async fn test_watch_folder_import_and_rename() -> anyhow::Result<()> {
        let tmp = std::env::temp_dir().join(format!("fluxget_watch_{}", uuid::Uuid::new_v4()));
        let watch_dir = tmp.join("watch");
        std::fs::create_dir_all(&watch_dir)?;
        let eng = DownloadEngine::new(Some(tmp.join("data")), 0)?;

        let url_file = watch_dir.join("batch.fluxurls.txt");
        std::fs::write(
            &url_file,
            "# comment\nhttps://example.com/a.zip\nhttps://example.com/b.iso\n",
        )?;

        let count = eng.process_watch_folder_once(&watch_dir).await;
        assert_eq!(count, 2);
        assert!(!url_file.exists());
        assert!(watch_dir.join("batch.fluxurls.txt.imported").exists());
        assert_eq!(eng.list_tasks().len(), 2);

        eng.shutdown();
        let _ = std::fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn test_semver_compare() {
        assert!(engine::is_newer_semver("0.2.0", "0.3.0"));
        assert!(engine::is_newer_semver("0.2.0", "v1.0.0"));
        assert!(!engine::is_newer_semver("0.2.0", "0.2.0"));
        assert!(!engine::is_newer_semver("1.0.0", "0.9.9"));
    }

    #[tokio::test]
    async fn test_update_task_url_preserves_progress() -> anyhow::Result<()> {
        let tmp_root =
            std::env::temp_dir().join(format!("fluxget_url_test_{}", uuid::Uuid::new_v4()));
        let engine = DownloadEngine::new(Some(tmp_root.join("data")), 0)?;

        let added = engine
            .add_task(AddTaskRequest {
                url: "https://old-cdn.example.com/file.zip".to_string(),
                filename: Some("file.zip".to_string()),
                save_dir: Some(tmp_root.join("dl").to_string_lossy().to_string()),
                category: Some(Category::Archive),
                max_connections: Some(4),
                force_max_connections: false,
                speed_limit_bps: 0,
                headers: HashMap::new(),
                expected_sha256: None,
                expected_hash: None,
                start_immediately: Some(false),
                auto_upload: None,
                ..Default::default()
            })
            .await?;

        let mut new_hdrs = HashMap::new();
        new_hdrs.insert("Cookie".to_string(), "auth=newtoken".to_string());

        let updated = engine.update_task_url(
            &added.id,
            "https://new-cdn.example.org/file.zip?sig=fresh".to_string(),
            Some(new_hdrs),
        )?;

        assert_eq!(updated.url, "https://new-cdn.example.org/file.zip?sig=fresh");
        assert_eq!(updated.domain, "new-cdn.example.org");
        assert_eq!(
            updated.headers.get("Cookie").map(|s| s.as_str()),
            Some("auth=newtoken")
        );

        engine.shutdown();
        let _ = std::fs::remove_dir_all(&tmp_root);
        Ok(())
    }

    #[test]
    fn test_smb_local_backup_copy() -> anyhow::Result<()> {
        let tmp_root =
            std::env::temp_dir().join(format!("fluxget_smb_copy_{}", uuid::Uuid::new_v4()));
        let src_dir = tmp_root.join("src");
        let dest_dir = tmp_root.join("dest_share");
        std::fs::create_dir_all(&src_dir)?;
        let src_file = src_dir.join("sample.bin");
        std::fs::write(&src_file, b"fluxget-auto-backup-payload")?;

        let copied = platform::copy_file_to_smb(
            &src_file,
            &dest_dir.to_string_lossy(),
            "sample:renamed?.bin",
            "",
            "",
        )?;
        assert!(copied.exists());
        assert_eq!(std::fs::read(&copied)?, b"fluxget-auto-backup-payload");
        assert!(src_file.exists(), "Local file must always be kept");

        let _ = std::fs::remove_dir_all(&tmp_root);
        Ok(())
    }

    #[test]
    fn test_auto_upload_target_resolution() {
        let global = Some(AutoUploadTarget {
            kind: "gdrive".to_string(),
            remote_dir: "folder_global".to_string(),
            ..Default::default()
        });
        let rule = Some(AutoUploadTarget {
            kind: "smb".to_string(),
            smb_path: "\\\\NAS\\Backup".to_string(),
            ..Default::default()
        });
        let req = Some(AutoUploadTarget {
            kind: "webdav".to_string(),
            profile_id: "rclone-gdrive-mydrive".to_string(),
            remote_dir: "/Downloads".to_string(),
            ..Default::default()
        });

        let r1 = engine::resolve_auto_upload_target(req.clone(), rule.clone(), global.clone());
        assert_eq!(r1.as_ref().map(|t| t.kind.as_str()), Some("webdav"));

        let r2 = engine::resolve_auto_upload_target(None, rule.clone(), global.clone());
        assert_eq!(r2.as_ref().map(|t| t.kind.as_str()), Some("smb"));

        let r3 = engine::resolve_auto_upload_target(None, None, global.clone());
        assert_eq!(r3.as_ref().map(|t| t.kind.as_str()), Some("gdrive"));

        let disabled = Some(AutoUploadTarget {
            kind: "none".to_string(),
            ..Default::default()
        });
        let r4 = engine::resolve_auto_upload_target(disabled, None, None);
        assert!(r4.is_none());
    }

    #[tokio::test]
    async fn test_browse_local_folders_and_auto_upload_cleanup_semantics() -> anyhow::Result<()> {
        let tmp_root =
            std::env::temp_dir().join(format!("fluxget_cloud_browse_{}", uuid::Uuid::new_v4()));
        let save_dir = tmp_root.join("dl");
        std::fs::create_dir_all(save_dir.join("Movies"))?;
        std::fs::create_dir_all(save_dir.join("Music"))?;
        std::fs::write(save_dir.join("note.txt"), b"not a folder")?;

        let subdirs = platform::list_dir_subdirs(&save_dir.to_string_lossy(), "", "")?;
        assert_eq!(subdirs.len(), 2);
        assert_eq!(subdirs[0].0, "Movies");
        assert_eq!(subdirs[1].0, "Music");

        let data_dir = tmp_root.join("data");
        std::fs::create_dir_all(&data_dir)?;
        let engine = DownloadEngine::new(Some(data_dir.clone()), 0)?;

        let browse_res = engine
            .browse_upload_target("local", &save_dir.to_string_lossy())
            .await?;
        assert_eq!(browse_res["ok"], true);
        assert_eq!(browse_res["folders"].as_array().map(|v| v.len()), Some(2));

        // 1) Verified SMB upload with delete_local_after_upload=true cleans temp local file
        let smb_dest = tmp_root.join("smb_cloud");
        let src_ok = save_dir.join("done_ok.bin");
        let mut hdrs = HashMap::new();
        hdrs.insert("X-Test".to_string(), "1".to_string());

        let task_ok = engine
            .add_task(AddTaskRequest {
                url: "https://example.org/done_ok.bin".to_string(),
                filename: Some("done_ok.bin".to_string()),
                save_dir: Some(save_dir.to_string_lossy().to_string()),
                category: Some(Category::Other),
                max_connections: Some(1),
                force_max_connections: false,
                speed_limit_bps: 0,
                headers: hdrs.clone(),
                expected_sha256: None,
                expected_hash: None,
                start_immediately: Some(false),
                auto_upload: Some(AutoUploadTarget {
                    kind: "smb".to_string(),
                    smb_path: smb_dest.to_string_lossy().to_string(),
                    delete_local_after_upload: true,
                    ..Default::default()
                }),
                ..Default::default()
            })
            .await?;
        assert_eq!(task_ok.auto_upload_status.as_deref(), Some("pending"));

        std::fs::write(&src_ok, b"cloud-payload")?;
        engine.test_run_auto_upload_for_task(&task_ok.id, &src_ok).await;
        assert!(smb_dest.join("done_ok.bin").exists());
        assert!(
            !src_ok.exists(),
            "Local temp file should be cleaned after verified upload when delete_local_after_upload=true"
        );
        let done_task = engine
            .list_tasks()
            .into_iter()
            .find(|t| t.id == task_ok.id)
            .unwrap();
        assert_eq!(done_task.auto_upload_status.as_deref(), Some("done"));
        {
            let loaded = storage::Storage::open(&data_dir.join("fluxget.sqlite3"))?.load_all_tasks()?;
            assert!(loaded.iter().any(|t| t.id == task_ok.id && t.auto_upload_status.as_deref() == Some("done")));
        }

        // 2) Failed upload NEVER deletes local file even if delete_local_after_upload=true
        let src_fail = save_dir.join("keep_on_err.bin");
        std::fs::write(&src_fail, b"must-survive")?;
        let task_fail = engine
            .add_task(AddTaskRequest {
                url: "https://example.org/keep_on_err.bin".to_string(),
                filename: Some("keep_on_err.bin".to_string()),
                save_dir: Some(save_dir.to_string_lossy().to_string()),
                category: Some(Category::Other),
                max_connections: Some(1),
                force_max_connections: false,
                speed_limit_bps: 0,
                headers: hdrs,
                expected_sha256: None,
                expected_hash: None,
                start_immediately: Some(false),
                auto_upload: Some(AutoUploadTarget {
                    kind: "webdav".to_string(),
                    profile_id: "missing-profile".to_string(),
                    remote_dir: "/Movies".to_string(),
                    delete_local_after_upload: true,
                    ..Default::default()
                }),
                ..Default::default()
            })
            .await?;
        engine.test_run_auto_upload_for_task(&task_fail.id, &src_fail).await;
        assert!(
            src_fail.exists(),
            "Local file MUST be preserved when upload fails"
        );
        let failed_task = engine
            .list_tasks()
            .into_iter()
            .find(|t| t.id == task_fail.id)
            .unwrap();
        assert_eq!(failed_task.auto_upload_status.as_deref(), Some("failed"));

        engine.shutdown();
        let _ = std::fs::remove_dir_all(&tmp_root);
        Ok(())
    }
}
