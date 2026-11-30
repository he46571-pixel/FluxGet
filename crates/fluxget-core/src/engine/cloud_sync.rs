use super::task_lifecycle::describe_auto_upload_target;
use super::DownloadEngine;
use crate::cloud_transfer::{
    start_cloud_transfer_job, CloudTransferContext, CloudTransferProgress, CloudTransferRequest,
};
use crate::coordinator::{now_ms, ManagedTask};
use crate::gdrive::{
    self, gdrive_export_url, is_google_workspace_doc, resolve_gdrive_export_target,
    GdriveFileItem, GdriveStatus,
};
use crate::models::{
    AddTaskRequest, BatchUploadResult, CloudExplorerTarget, DownloadTask, GdriveAccountSummary,
    LogLevel, TaskStatus, UploadRecord,
};
use crate::platform::sanitize_windows_filename;
use crate::probe::build_http_client_with_tls;
use crate::rclone::RcloneDriveStatus;
use crate::remote_browse::{RemoteMatchMode, RemoteSearchScope, RemoteTargetKind};
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::broadcast;

impl DownloadEngine {
    pub fn gdrive_status(&self) -> GdriveStatus {
        gdrive::get_status_with_storage(&self.data_dir, &self.deps.storage)
    }

    pub fn gdrive_list_accounts(&self) -> Result<Vec<GdriveAccountSummary>> {
        gdrive::migrate_legacy_gdrive_if_needed(&self.data_dir, &self.deps.storage);
        let accounts = self.deps.storage.list_gdrive_accounts()?;
        Ok(accounts.iter().map(GdriveAccountSummary::from).collect())
    }

    pub fn gdrive_switch_account(&self, account_id: &str) -> Result<GdriveStatus> {
        gdrive::migrate_legacy_gdrive_if_needed(&self.data_dir, &self.deps.storage);
        let active = self.deps.storage.set_active_gdrive_account(account_id)?;
        gdrive::mirror_active_account_to_session(&self.data_dir, Some(&active));
        let _ = self.deps.storage.invalidate_remote_cache("gdrive", None);
        Ok(gdrive::get_status_with_storage(
            &self.data_dir,
            &self.deps.storage,
        ))
    }

    pub fn gdrive_remove_account(&self, account_id: &str) -> Result<GdriveStatus> {
        gdrive::migrate_legacy_gdrive_if_needed(&self.data_dir, &self.deps.storage);
        let remaining_active = self.deps.storage.delete_gdrive_account(account_id)?;
        gdrive::mirror_active_account_to_session(&self.data_dir, remaining_active.as_ref());
        if remaining_active.is_none() {
            let _ = gdrive::clear_session(&self.data_dir);
        }
        let _ = self.deps.storage.invalidate_remote_cache("gdrive", None);
        Ok(gdrive::get_status_with_storage(
            &self.data_dir,
            &self.deps.storage,
        ))
    }

    pub async fn gdrive_login(
        &self,
        client_id: &str,
        client_secret: Option<String>,
    ) -> Result<GdriveStatus> {
        let proxy = self.platform_info().system_proxy;
        gdrive::start_oauth_pkce_login_with_storage(
            &self.data_dir,
            &self.deps.storage,
            client_id,
            client_secret,
            proxy.as_deref(),
        )
        .await
    }

    pub fn gdrive_logout(&self) -> Result<GdriveStatus> {
        if let Ok(accounts) = self.deps.storage.list_gdrive_accounts() {
            for acc in accounts {
                let _ = self.deps.storage.delete_gdrive_account(&acc.id);
            }
        }
        gdrive::clear_session(&self.data_dir)?;
        let _ = self.deps.storage.invalidate_remote_cache("gdrive", None);
        Ok(gdrive::get_status_with_storage(
            &self.data_dir,
            &self.deps.storage,
        ))
    }

    pub async fn gdrive_expand_folder(
        &self,
        url_or_id: String,
    ) -> Result<crate::gdrive::GdriveFolderExpandResult> {
        let proxy = self.platform_info().system_proxy;
        crate::gdrive::expand_gdrive_folder(&self.data_dir, &url_or_id, proxy.as_deref()).await
    }

    pub async fn gdrive_list_files(
        &self,
        folder_id: Option<&str>,
        search: Option<&str>,
    ) -> Result<Vec<GdriveFileItem>> {
        let proxy = self.platform_info().system_proxy;
        let (items, _) = gdrive::list_gdrive_files_paged_for_account(
            &self.data_dir,
            Some(&self.deps.storage),
            None,
            folder_id,
            search,
            RemoteSearchScope::CurrentDir,
            RemoteMatchMode::Contains,
            "folder,name_natural",
            None,
            Some(200),
            proxy.as_deref(),
        )
        .await?;
        Ok(items)
    }

    pub async fn gdrive_download_file(
        &self,
        file_id: &str,
        max_connections: Option<u8>,
        save_dir: Option<String>,
        export_format: Option<String>,
        account_id: Option<String>,
    ) -> Result<DownloadTask> {
        let proxy = self.platform_info().system_proxy;
        let acc_ref = account_id.as_deref();
        let (token, _) = gdrive::ensure_fresh_access_token_for_account(
            &self.data_dir,
            Some(&self.deps.storage),
            acc_ref,
            proxy.as_deref(),
        )
        .await?;
        let meta = gdrive::get_gdrive_file_meta_for_account(
            &self.data_dir,
            Some(&self.deps.storage),
            acc_ref,
            file_id,
            proxy.as_deref(),
        )
        .await?;
        if meta.is_folder {
            anyhow::bail!("請先進入資料夾後選取檔案下載");
        }
        let mut headers = HashMap::new();
        headers.insert("Authorization".to_string(), format!("Bearer {token}"));

        if is_google_workspace_doc(&meta.mime_type) {
            let export_opt =
                resolve_gdrive_export_target(&meta.mime_type, export_format.as_deref())
                    .context("此 Google 文件類型不支援匯出下載")?;
            let export_url = gdrive_export_url(file_id, &export_opt.mime_type);
            let out_name = apply_export_extension(&meta.name, &export_opt.format);

            return self
                .add_task(AddTaskRequest {
                    url: export_url,
                    filename: Some(out_name),
                    save_dir,
                    category: None,
                    max_connections: Some(1),
                    force_max_connections: false,
                    speed_limit_bps: 0,
                    headers,
                    expected_sha256: None,
                    expected_hash: None,
                    start_immediately: Some(true),
                    auto_upload: None,
                    ..Default::default()
                })
                .await;
        }

        let expected_hash = meta
            .sha256_checksum
            .as_ref()
            .map(|s| format!("sha256:{s}"))
            .or_else(|| meta.md5_checksum.as_ref().map(|m| format!("md5:{m}")));

        self.add_task(AddTaskRequest {
            url: format!(
                "https://www.googleapis.com/drive/v3/files/{file_id}?alt=media&supportsAllDrives=true"
            ),
            filename: Some(meta.name),
            save_dir,
            category: None,
            max_connections,
            force_max_connections: false,
            speed_limit_bps: 0,
            headers,
            expected_sha256: meta.sha256_checksum,
            expected_hash,
            start_immediately: Some(true),
            auto_upload: None,
            ..Default::default()
        })
        .await
    }

    pub async fn gdrive_upload_task(
        &self,
        task_id: &str,
        folder_id: Option<&str>,
        account_id: Option<&str>,
    ) -> Result<GdriveFileItem> {
        let (local_path, filename) = {
            let task = self.find_task(task_id)?;
            let meta = task.meta.read();
            if meta.status != TaskStatus::Completed {
                anyhow::bail!("僅支援將已完成下載的檔案備份上傳至 Google Drive");
            }
            (
                std::path::PathBuf::from(&meta.save_dir).join(&meta.filename),
                meta.filename.clone(),
            )
        };
        let proxy = self.platform_info().system_proxy;
        let file_bytes = std::fs::metadata(&local_path).map(|m| m.len()).unwrap_or(0);
        let mut rec = UploadRecord {
            id: uuid::Uuid::new_v4().to_string(),
            source_kind: "manual".to_string(),
            target_kind: "gdrive".to_string(),
            profile_id: account_id.unwrap_or("").to_string(),
            target_label: "Google Drive API".to_string(),
            remote_dir: folder_id.unwrap_or("root").to_string(),
            local_path: local_path.to_string_lossy().to_string(),
            filename: filename.clone(),
            total_bytes: file_bytes,
            uploaded_bytes: 0,
            status: "uploading".to_string(),
            error_message: None,
            created_at_ms: now_ms(),
            completed_at_ms: None,
            task_id: Some(task_id.to_string()),
        };
        self.upsert_upload_record(rec.clone());
        match gdrive::upload_file_to_gdrive_for_account(
            &self.data_dir,
            Some(&self.deps.storage),
            account_id,
            &local_path,
            &filename,
            folder_id,
            proxy.as_deref(),
        )
        .await
        {
            Ok(item) => {
                rec.status = "completed".to_string();
                rec.uploaded_bytes = rec.total_bytes;
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                let _ = self.deps.storage.invalidate_remote_cache("gdrive", None);
                Ok(item)
            }
            Err(e) => {
                rec.status = "failed".to_string();
                rec.error_message = Some(e.to_string());
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                Err(e)
            }
        }
    }

    pub async fn gdrive_upload_paths(
        &self,
        folder_id: Option<String>,
        local_paths: Vec<String>,
        concurrency: usize,
        overwrite: bool,
        account_id: Option<String>,
    ) -> Result<BatchUploadResult> {
        let proxy = self.platform_info().system_proxy;
        let (disp_name, total_sz) = summarize_local_paths(&local_paths);
        let mut rec = UploadRecord {
            id: uuid::Uuid::new_v4().to_string(),
            source_kind: "manual".to_string(),
            target_kind: "gdrive".to_string(),
            profile_id: account_id.clone().unwrap_or_default(),
            target_label: "Google Drive API".to_string(),
            remote_dir: folder_id.clone().unwrap_or_else(|| "root".to_string()),
            local_path: local_paths.join("|"),
            filename: disp_name,
            total_bytes: total_sz,
            uploaded_bytes: 0,
            status: "uploading".to_string(),
            error_message: None,
            created_at_ms: now_ms(),
            completed_at_ms: None,
            task_id: None,
        };
        self.upsert_upload_record(rec.clone());
        match crate::gdrive::upload_paths_to_gdrive_for_account(
            &self.data_dir,
            Some(&self.deps.storage),
            account_id.as_deref(),
            &local_paths,
            folder_id.as_deref(),
            concurrency,
            overwrite,
            Some(self.webdav_upload_progress.clone()),
            proxy.as_deref(),
        )
        .await
        {
            Ok(res) => {
                rec.status = if res.failed > 0 && res.uploaded == 0 {
                    "failed".to_string()
                } else {
                    "completed".to_string()
                };
                rec.uploaded_bytes = rec.total_bytes;
                if res.failed > 0 {
                    rec.error_message = res.errors.first().cloned().or_else(|| {
                        Some(format!("部分失敗：成功 {}、失敗 {}", res.uploaded, res.failed))
                    });
                }
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                let _ = self.deps.storage.invalidate_remote_cache("gdrive", None);
                Ok(res)
            }
            Err(e) => {
                rec.status = "failed".to_string();
                rec.error_message = Some(e.to_string());
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                Err(e)
            }
        }
    }

    pub fn webdav_list_profiles(&self) -> Vec<crate::webdav::WebDavProfile> {
        crate::webdav::load_profiles(&self.data_dir)
    }

    pub fn webdav_save_profile(
        &self,
        profile: crate::webdav::WebDavProfile,
    ) -> Result<crate::webdav::WebDavProfile> {
        crate::webdav::upsert_profile(&self.data_dir, profile)
    }

    pub fn webdav_delete_profile(&self, profile_id: &str) -> Result<()> {
        let _ = self
            .deps
            .storage
            .invalidate_remote_cache("webdav", Some(profile_id));
        crate::webdav::delete_profile(&self.data_dir, profile_id)
    }

    pub async fn webdav_test_connection(
        &self,
        profile: crate::webdav::WebDavProfile,
    ) -> Result<String> {
        crate::webdav::test_connection(&profile).await
    }

    pub async fn webdav_list_dir(
        &self,
        profile_id: &str,
        rel_path: &str,
    ) -> Result<Vec<crate::webdav::WebDavEntry>> {
        if profile_id.starts_with("rclone-gdrive-") && !self.rclone.status().running {
            self.rclone.start_bridges().await?;
        }
        let profile = crate::webdav::find_profile(&self.data_dir, profile_id)?;
        crate::webdav::list_directory(&profile, rel_path).await
    }

    pub async fn webdav_download_file(
        &self,
        profile_id: &str,
        rel_path: &str,
        filename: Option<String>,
        save_dir: Option<String>,
    ) -> Result<DownloadTask> {
        if profile_id.starts_with("rclone-gdrive-") && !self.rclone.status().running {
            self.rclone.start_bridges().await?;
        }
        let profile = crate::webdav::find_profile(&self.data_dir, profile_id)?;
        let url = crate::webdav::join_webdav_url(&profile.base_url, rel_path)?;
        let mut headers = HashMap::new();
        if let Some(auth) =
            crate::webdav::basic_auth_header(&profile.username, &profile.password)
        {
            headers.insert("Authorization".to_string(), auth);
        }
        if profile.allow_insecure_tls {
            headers.insert("X-FluxGet-Insecure-Tls".to_string(), "1".to_string());
        }

        let derived_name = filename.filter(|s| !s.trim().is_empty()).or_else(|| {
            rel_path
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
        });

        self.add_task(AddTaskRequest {
            url,
            filename: derived_name,
            save_dir,
            category: None,
            max_connections: None,
            force_max_connections: false,
            speed_limit_bps: 0,
            headers,
            expected_sha256: None,
            expected_hash: None,
            start_immediately: Some(true),
            auto_upload: None,
            ..Default::default()
        })
        .await
    }

    pub async fn webdav_upload_task(
        &self,
        profile_id: &str,
        task_id: &str,
        remote_dir: &str,
    ) -> Result<String> {
        let profile = crate::webdav::find_profile(&self.data_dir, profile_id)?;
        let (status, dir_path, full_path) = {
            let task = self.find_task(task_id)?;
            let meta = task.meta.read();
            let dir = PathBuf::from(&meta.save_dir);
            let full = dir.join(&meta.filename);
            (meta.status, dir, full)
        };
        if status != TaskStatus::Completed {
            anyhow::bail!("僅支援將已完成下載的檔案上傳至 WebDAV");
        }

        let target_local = if full_path.is_file() {
            full_path
        } else {
            let mut alt = None;
            if let Some(stem) = full_path.file_stem().and_then(|s| s.to_str()) {
                for ext in ["mp4", "mkv", "webm", "m4a", "mp3", "flv", "mov"] {
                    let cand = dir_path.join(format!("{stem}.{ext}"));
                    if cand.is_file() {
                        alt = Some(cand);
                        break;
                    }
                }
            }
            alt.ok_or_else(|| anyhow::anyhow!("找不到本機已完成檔案：{}", full_path.display()))?
        };

        let file_bytes = std::fs::metadata(&target_local).map(|m| m.len()).unwrap_or(0);
        let fname = target_local
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .to_string();
        let mut rec = UploadRecord {
            id: uuid::Uuid::new_v4().to_string(),
            source_kind: "manual".to_string(),
            target_kind: "webdav".to_string(),
            profile_id: profile_id.to_string(),
            target_label: profile.name.clone(),
            remote_dir: if remote_dir.trim().is_empty() {
                "/".to_string()
            } else {
                remote_dir.trim().to_string()
            },
            local_path: target_local.to_string_lossy().to_string(),
            filename: fname,
            total_bytes: file_bytes,
            uploaded_bytes: 0,
            status: "uploading".to_string(),
            error_message: None,
            created_at_ms: now_ms(),
            completed_at_ms: None,
            task_id: Some(task_id.to_string()),
        };
        self.upsert_upload_record(rec.clone());
        match crate::webdav::upload_file_with_progress(
            &profile,
            remote_dir,
            &target_local,
            None,
            Some(self.webdav_upload_progress.clone()),
        )
        .await
        {
            Ok(url) => {
                rec.status = "completed".to_string();
                rec.uploaded_bytes = rec.total_bytes;
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                let _ = self
                    .deps
                    .storage
                    .invalidate_remote_cache("webdav", Some(profile_id));
                Ok(url)
            }
            Err(e) => {
                rec.status = "failed".to_string();
                rec.error_message = Some(e.to_string());
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                Err(e)
            }
        }
    }

    pub async fn webdav_upload_paths(
        &self,
        profile_id: &str,
        remote_dir: &str,
        local_paths: Vec<String>,
        concurrency: usize,
        overwrite: bool,
    ) -> Result<BatchUploadResult> {
        if profile_id.starts_with("rclone-gdrive-") && !self.rclone.status().running {
            let _ = self.rclone.start_bridges().await;
        }
        let profile = crate::webdav::find_profile(&self.data_dir, profile_id)?;
        let (disp_name, total_sz) = summarize_local_paths(&local_paths);
        let mut rec = UploadRecord {
            id: uuid::Uuid::new_v4().to_string(),
            source_kind: "manual".to_string(),
            target_kind: "webdav".to_string(),
            profile_id: profile_id.to_string(),
            target_label: profile.name.clone(),
            remote_dir: if remote_dir.trim().is_empty() {
                "/".to_string()
            } else {
                remote_dir.trim().to_string()
            },
            local_path: local_paths.join("|"),
            filename: disp_name,
            total_bytes: total_sz,
            uploaded_bytes: 0,
            status: "uploading".to_string(),
            error_message: None,
            created_at_ms: now_ms(),
            completed_at_ms: None,
            task_id: None,
        };
        self.upsert_upload_record(rec.clone());
        match crate::webdav::upload_paths_concurrent(
            &profile,
            remote_dir,
            &local_paths,
            concurrency,
            overwrite,
            Some(self.webdav_upload_progress.clone()),
        )
        .await
        {
            Ok(res) => {
                rec.status = if res.failed > 0 && res.uploaded == 0 {
                    "failed".to_string()
                } else {
                    "completed".to_string()
                };
                rec.uploaded_bytes = rec.total_bytes;
                if res.failed > 0 {
                    rec.error_message = res.errors.first().cloned().or_else(|| {
                        Some(format!("部分失敗：成功 {}、失敗 {}", res.uploaded, res.failed))
                    });
                }
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                let _ = self
                    .deps
                    .storage
                    .invalidate_remote_cache("webdav", Some(profile_id));
                Ok(res)
            }
            Err(e) => {
                rec.status = "failed".to_string();
                rec.error_message = Some(e.to_string());
                rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(rec);
                Err(e)
            }
        }
    }

    pub fn list_upload_targets(&self) -> serde_json::Value {
        let settings = self.get_settings();
        let mut targets = Vec::new();
        targets.push(serde_json::json!({
            "key": "local",
            "kind": "local",
            "label": "本機預設資料夾",
            "sub": settings.default_save_dir,
            "profileId": "",
            "defaultDir": settings.default_save_dir,
        }));

        let rclone_status = self.rclone.status();
        for p in crate::webdav::load_profiles(&self.data_dir) {
            if p.id.starts_with("rclone-gdrive-") && !rclone_status.authorized {
                continue;
            }
            let (label, sub) = if p.id == crate::rclone::PROFILE_ID_MYDRIVE {
                (
                    "Google 雲端 · 我的雲端硬碟 (Rclone)".to_string(),
                    "免建 GCP · 多線程自動喚醒上傳".to_string(),
                )
            } else if p.id == crate::rclone::PROFILE_ID_SHARED {
                (
                    "Google 雲端 · 共用雲端硬碟 (Rclone)".to_string(),
                    "免建 GCP · 多線程自動喚醒上傳".to_string(),
                )
            } else {
                (format!("WebDAV ({})", p.name), p.base_url.clone())
            };
            targets.push(serde_json::json!({
                "key": format!("webdav:{}", p.id),
                "kind": "webdav",
                "label": label,
                "sub": sub,
                "profileId": p.id,
                "defaultDir": "/",
            }));
        }

        let gd = crate::gdrive::get_status_with_storage(&self.data_dir, &self.deps.storage);
        if gd.signed_in {
            if gd.accounts.is_empty() {
                let acct = gd
                    .email
                    .clone()
                    .or(gd.display_name.clone())
                    .unwrap_or_else(|| "已登入 Google 帳號".to_string());
                targets.push(serde_json::json!({
                    "key": "gdrive",
                    "kind": "gdrive",
                    "label": format!("Google Drive API ({acct})"),
                    "sub": "即時瀏覽我的雲端硬碟 / 與我共用資料夾",
                    "profileId": "",
                    "defaultDir": "",
                }));
            } else {
                for acc in &gd.accounts {
                    let acct_label = if !acc.display_name.trim().is_empty() {
                        acc.display_name.trim().to_string()
                    } else if !acc.email.trim().is_empty() {
                        acc.email.trim().to_string()
                    } else {
                        "已登入 Google 帳號".to_string()
                    };
                    let key = if acc.is_active {
                        "gdrive".to_string()
                    } else {
                        format!("gdrive:{}", acc.id)
                    };
                    targets.push(serde_json::json!({
                        "key": key,
                        "kind": "gdrive",
                        "label": format!("Google Drive API ({acct_label})"),
                        "sub": acc.email,
                        "profileId": acc.id,
                        "defaultDir": "",
                    }));
                }
            }
        }

        let mut smb_paths_seen = std::collections::HashSet::new();
        for s in &settings.smb_profiles {
            if s.path.trim().is_empty() {
                continue;
            }
            smb_paths_seen.insert(s.path.trim().to_ascii_lowercase());
            let name = if s.name.trim().is_empty() {
                s.path.trim()
            } else {
                s.name.trim()
            };
            targets.push(serde_json::json!({
                "key": format!("smb:{}", s.id),
                "kind": "smb",
                "label": format!("SMB ({name})"),
                "sub": s.path,
                "profileId": s.id,
                "defaultDir": s.path,
            }));
        }

        if let Some(ref auto_t) = settings.auto_upload_target {
            if auto_t.kind.eq_ignore_ascii_case("smb") && !auto_t.smb_path.trim().is_empty() {
                let norm = auto_t.smb_path.trim().to_ascii_lowercase();
                if !smb_paths_seen.contains(&norm) {
                    targets.push(serde_json::json!({
                        "key": "smb:default",
                        "kind": "smb",
                        "label": "SMB (全域預設備份)",
                        "sub": auto_t.smb_path,
                        "profileId": "",
                        "defaultDir": auto_t.smb_path,
                    }));
                }
            }
        }

        serde_json::json!({
            "ok": true,
            "defaultSaveDir": settings.default_save_dir,
            "targets": targets,
        })
    }

    pub async fn browse_upload_target(&self, key: &str, path: &str) -> Result<serde_json::Value> {
        let key_trimmed = key.trim();
        let settings = self.get_settings();

        if key_trimmed == "local" {
            let mut cur = if path.trim().is_empty() {
                settings.default_save_dir.clone()
            } else {
                path.trim().to_string()
            };
            if cur.len() == 2 && cur.as_bytes()[1] == b':' {
                cur.push('\\');
            }
            let cur_clone = cur.clone();
            let raw_dirs = tokio::task::spawn_blocking(move || {
                crate::platform::list_dir_subdirs(&cur_clone, "", "")
            })
            .await
            .context("本機資料夾列舉工作異常")??;
            let parent_path = Path::new(&cur)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .filter(|p| !p.is_empty() && p != &cur);
            let folders: Vec<serde_json::Value> = raw_dirs
                .into_iter()
                .map(|(name, full)| serde_json::json!({ "name": name, "path": full }))
                .collect();
            return Ok(serde_json::json!({
                "ok": true,
                "key": key_trimmed,
                "kind": "local",
                "currentPath": cur,
                "currentLabel": cur,
                "parentPath": parent_path,
                "canGoUp": parent_path.is_some(),
                "folders": folders,
            }));
        }

        if let Some(profile_id) = key_trimmed.strip_prefix("webdav:") {
            let pid = profile_id.trim();
            if pid.is_empty() {
                anyhow::bail!("無效的 WebDAV 目標識別碼");
            }
            if pid.starts_with("rclone-gdrive-") && !self.rclone.status().running {
                self.rclone
                    .start_bridges()
                    .await
                    .context("自動喚醒 Rclone Google Drive 橋接失敗")?;
            }
            let profile = crate::webdav::find_profile(&self.data_dir, pid)?;
            let normalized = path.trim().replace('\\', "/");
            let clean_segs: Vec<&str> = normalized
                .split('/')
                .filter(|s| !s.is_empty() && *s != "." && *s != "..")
                .collect();
            let cur = if clean_segs.is_empty() {
                "/".to_string()
            } else {
                format!("/{}", clean_segs.join("/"))
            };
            let entries = crate::webdav::list_directory(&profile, &cur).await?;
            let mut dirs: Vec<_> = entries.into_iter().filter(|e| e.is_dir).collect();
            dirs.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
            let parent_path = if cur == "/" {
                None
            } else if clean_segs.len() <= 1 {
                Some("/".to_string())
            } else {
                Some(format!("/{}", clean_segs[..clean_segs.len() - 1].join("/")))
            };
            let folders: Vec<serde_json::Value> = dirs
                .into_iter()
                .map(|d| serde_json::json!({ "name": d.name, "path": d.path }))
                .collect();
            return Ok(serde_json::json!({
                "ok": true,
                "key": key_trimmed,
                "kind": "webdav",
                "currentPath": cur,
                "currentLabel": cur,
                "parentPath": parent_path,
                "canGoUp": cur != "/",
                "folders": folders,
            }));
        }

        if key_trimmed == "gdrive" || key_trimmed.starts_with("gdrive:") {
            let account_id = key_trimmed.strip_prefix("gdrive:").filter(|s| !s.is_empty());
            let cur_raw = path.trim();
            let cur = if cur_raw.is_empty() || cur_raw == "root" {
                ""
            } else {
                cur_raw
            };
            let proxy = self.platform_info().system_proxy;
            let folder_arg = if cur.is_empty() { None } else { Some(cur) };
            let (items, _) = crate::gdrive::list_gdrive_files_paged_for_account(
                &self.data_dir,
                Some(&self.deps.storage),
                account_id,
                folder_arg,
                None,
                RemoteSearchScope::CurrentDir,
                RemoteMatchMode::Contains,
                "folder,name_natural",
                None,
                Some(200),
                proxy.as_deref(),
            )
            .await?;
            let mut folders: Vec<serde_json::Value> = Vec::new();
            if cur.is_empty() {
                folders.push(serde_json::json!({
                    "name": "與我共用的項目 (Shared with me)",
                    "path": "sharedWithMe",
                }));
            }
            let mut sub_dirs: Vec<_> = items.into_iter().filter(|f| f.is_folder).collect();
            sub_dirs.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
            for d in sub_dirs {
                folders.push(serde_json::json!({ "name": d.name, "path": d.id }));
            }
            let current_label = if cur.is_empty() {
                "我的雲端硬碟 (根目錄)"
            } else if cur == "sharedWithMe" {
                "與我共用的項目"
            } else {
                cur
            };
            let parent_path = if cur.is_empty() {
                None
            } else {
                Some(String::new())
            };
            return Ok(serde_json::json!({
                "ok": true,
                "key": key_trimmed,
                "kind": "gdrive",
                "currentPath": cur,
                "currentLabel": current_label,
                "parentPath": parent_path,
                "canGoUp": !cur.is_empty(),
                "folders": folders,
            }));
        }

        if let Some(smb_id) = key_trimmed.strip_prefix("smb:") {
            let (base_dir, user, pass_raw) = if smb_id == "default" {
                let Some(ref auto_t) = settings.auto_upload_target else {
                    anyhow::bail!("找不到全域 SMB 備份設定");
                };
                if !auto_t.kind.eq_ignore_ascii_case("smb") || auto_t.smb_path.trim().is_empty() {
                    anyhow::bail!("全域 SMB 備份路徑未設定");
                }
                (
                    auto_t.smb_path.trim().to_string(),
                    auto_t.smb_username.clone(),
                    auto_t.smb_password.clone(),
                )
            } else {
                let prof = settings
                    .smb_profiles
                    .iter()
                    .find(|p| p.id == smb_id)
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("找不到 SMB 設定檔 ({smb_id})"))?;
                (prof.path, prof.username, prof.password)
            };
            if base_dir.trim().is_empty() {
                anyhow::bail!("SMB 共享路徑不可為空");
            }
            let cur = if path.trim().is_empty() {
                base_dir.clone()
            } else {
                path.trim().to_string()
            };
            let cur_clone = cur.clone();
            let pass = crate::platform::dpapi_unprotect_string(&pass_raw);
            let raw_dirs = tokio::task::spawn_blocking(move || {
                crate::platform::list_dir_subdirs(&cur_clone, &user, &pass)
            })
            .await
            .context("SMB 資料夾列舉背景工作異常")??;

            let norm = |s: &str| s.trim().trim_end_matches(['\\', '/']).to_ascii_lowercase();
            let at_base = norm(&cur) == norm(&base_dir);
            let parent_path = if at_base {
                None
            } else {
                Path::new(&cur)
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .filter(|p| !p.is_empty() && norm(p) != norm(&cur))
            };
            let folders: Vec<serde_json::Value> = raw_dirs
                .into_iter()
                .map(|(name, full)| serde_json::json!({ "name": name, "path": full }))
                .collect();
            return Ok(serde_json::json!({
                "ok": true,
                "key": key_trimmed,
                "kind": "smb",
                "currentPath": cur,
                "currentLabel": cur,
                "parentPath": parent_path,
                "canGoUp": parent_path.is_some(),
                "folders": folders,
            }));
        }

        anyhow::bail!("不支援的目標類型：{key_trimmed}")
    }

    pub async fn create_upload_folder(
        &self,
        key: &str,
        parent_path: &str,
        folder_name: &str,
    ) -> Result<String> {
        let name_clean = sanitize_windows_filename(folder_name.trim());
        if name_clean.is_empty() {
            anyhow::bail!("資料夾名稱不可為空");
        }
        let key_trimmed = key.trim();
        if key_trimmed == "local" || key_trimmed.starts_with("smb:") {
            let base = if parent_path.trim().is_empty() {
                self.get_settings().default_save_dir
            } else {
                parent_path.trim().to_string()
            };
            let target = PathBuf::from(&base).join(&name_clean);
            let target_clone = target.clone();
            tokio::task::spawn_blocking(move || std::fs::create_dir_all(&target_clone))
                .await
                .context("建立資料夾工作異常")??;
            return Ok(target.to_string_lossy().to_string());
        }
        if let Some(profile_id) = key_trimmed.strip_prefix("webdav:") {
            let pid = profile_id.trim();
            if pid.starts_with("rclone-gdrive-") && !self.rclone.status().running {
                self.rclone.start_bridges().await?;
            }
            let profile = crate::webdav::find_profile(&self.data_dir, pid)?;
            let parent_clean = parent_path.trim().trim_end_matches('/');
            let new_rel = if parent_clean.is_empty() || parent_clean == "/" {
                format!("/{name_clean}")
            } else {
                format!("{parent_clean}/{name_clean}")
            };
            let client = build_http_client_with_tls(profile.allow_insecure_tls)?;
            let mkcol = reqwest::Method::from_bytes(b"MKCOL")?;
            let url = format!("{}{}", profile.base_url.trim_end_matches('/'), new_rel);
            let mut req = client.request(mkcol, &url);
            if !profile.username.trim().is_empty() || !profile.password.is_empty() {
                req = req.basic_auth(&profile.username, Some(&profile.password));
            }
            let resp = req.send().await?;
            let code = resp.status().as_u16();
            if !matches!(code, 200 | 201 | 204 | 301 | 302 | 405) {
                anyhow::bail!("WebDAV 建立資料夾失敗：HTTP {code}");
            }
            let _ = self.deps.storage.invalidate_remote_cache("webdav", Some(pid));
            return Ok(new_rel);
        }
        if key_trimmed == "gdrive" || key_trimmed.starts_with("gdrive:") {
            let account_id = key_trimmed.strip_prefix("gdrive:").filter(|s| !s.is_empty());
            let proxy = self.platform_info().system_proxy;
            let parent = if parent_path.trim().is_empty() {
                "root"
            } else {
                parent_path.trim()
            };
            let spec = format!("{parent}|{name_clean}");
            let created_id = crate::gdrive::resolve_gdrive_folder_spec_for_account(
                &self.data_dir,
                Some(&self.deps.storage),
                account_id,
                Some(&spec),
                proxy.as_deref(),
            )
            .await?
            .unwrap_or_default();
            let _ = self.deps.storage.invalidate_remote_cache("gdrive", None);
            return Ok(created_id);
        }
        anyhow::bail!("不支援的目標類型：{key_trimmed}")
    }

    pub fn get_webdav_upload_progress(&self) -> crate::webdav::WebDavUploadProgress {
        self.webdav_upload_progress.read().clone()
    }

    fn upsert_upload_record(&self, record: UploadRecord) {
        {
            let mut list = self.upload_records.write();
            if let Some(pos) = list.iter().position(|r| r.id == record.id) {
                list[pos] = record.clone();
            } else {
                list.insert(0, record.clone());
                if list.len() > 200 {
                    list.truncate(200);
                }
            }
        }
        let _ = self.deps.storage.upsert_upload_record(&record);
    }

    pub fn list_upload_records(&self) -> Vec<UploadRecord> {
        self.upload_records.read().clone()
    }

    pub fn delete_upload_record(&self, id: &str) -> Result<()> {
        self.upload_records.write().retain(|r| r.id != id);
        self.deps.storage.delete_upload_record(id)
    }

    pub fn clear_finished_upload_records(&self) -> Result<()> {
        self.upload_records
            .write()
            .retain(|r| r.status == "uploading");
        self.deps.storage.clear_finished_upload_records()
    }

    pub async fn retry_upload_record(&self, id: &str) -> Result<()> {
        let rec = self
            .upload_records
            .read()
            .iter()
            .find(|r| r.id == id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("找不到該筆上傳紀錄"))?;
        let paths: Vec<String> = rec
            .local_path
            .split('|')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        if paths.is_empty() || !paths.iter().all(|p| Path::new(p).exists()) {
            anyhow::bail!("找不到本機原始檔案或資料夾，無法重試上傳");
        }
        match rec.target_kind.as_str() {
            "webdav" => {
                let _ = self
                    .webdav_upload_paths(&rec.profile_id, &rec.remote_dir, paths, 4, true)
                    .await?;
                Ok(())
            }
            "gdrive" => {
                let fid = if rec.remote_dir.trim().is_empty() || rec.remote_dir == "root" {
                    None
                } else {
                    Some(rec.remote_dir.clone())
                };
                let acc_id = (!rec.profile_id.trim().is_empty())
                    .then(|| rec.profile_id.trim().to_string());
                let _ = self
                    .gdrive_upload_paths(fid, paths, 4, true, acc_id)
                    .await?;
                Ok(())
            }
            "smb" => {
                let fp = PathBuf::from(&paths[0]);
                let fname = fp
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&rec.filename)
                    .to_string();
                let settings = self.get_settings();
                let (dest, user, pass_raw) = if !rec.profile_id.trim().is_empty() {
                    let prof = settings
                        .smb_profiles
                        .iter()
                        .find(|p| p.id == rec.profile_id)
                        .cloned();
                    if let Some(p) = prof {
                        (rec.remote_dir.clone(), p.username, p.password)
                    } else {
                        (rec.remote_dir.clone(), String::new(), String::new())
                    }
                } else {
                    (rec.remote_dir.clone(), String::new(), String::new())
                };
                let pass = crate::platform::dpapi_unprotect_string(&pass_raw);
                tokio::task::spawn_blocking(move || {
                    crate::platform::copy_file_to_smb(&fp, &dest, &fname, &user, &pass)
                })
                .await
                .context("SMB 重試上傳背景工作異常")??;
                let mut updated = rec;
                updated.status = "completed".to_string();
                updated.error_message = None;
                updated.uploaded_bytes = updated.total_bytes;
                updated.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(updated);
                Ok(())
            }
            other => anyhow::bail!("不支援重試的上傳目標類型：{other}"),
        }
    }

    fn update_task_auto_upload_state(
        &self,
        task: &Arc<ManagedTask>,
        status: Option<&str>,
        note: Option<String>,
    ) {
        let snap = {
            let mut m = task.meta.write();
            m.auto_upload_status = status.map(str::to_string);
            m.auto_upload_note = note;
            m.clone()
        };
        let _ = self.deps.storage.upsert_task_with_segments(&snap);
        self.mark_dirty();
    }

    #[cfg(test)]
    pub async fn test_run_auto_upload_for_task(&self, task_id: &str, full_path: &Path) {
        let managed = self
            .tasks
            .read()
            .iter()
            .find(|t| t.meta.read().id == task_id)
            .cloned();
        if let Some(task) = managed {
            self.run_auto_upload_backup(&task, full_path).await;
        }
    }

    pub async fn run_auto_upload_backup(&self, task: &Arc<ManagedTask>, full_path: &Path) {
        let (target_opt, filename) = {
            let m = task.meta.read();
            (m.auto_upload.clone(), m.filename.clone())
        };
        let Some(target) = target_opt else {
            return;
        };
        let kind = target.kind.trim().to_ascii_lowercase();
        if kind.is_empty() || kind == "none" {
            return;
        }
        if !full_path.exists() {
            let msg = format!("跳過自動上傳：找不到本機檔案 {}", full_path.display());
            task.push_log(LogLevel::Warn, "AutoBackup", msg.clone());
            self.update_task_auto_upload_state(task, Some("failed"), Some(msg));
            return;
        }

        let dest_desc = describe_auto_upload_target(&target);
        self.update_task_auto_upload_state(
            task,
            Some("uploading"),
            Some(format!("正在上傳至 {dest_desc}...")),
        );

        let task_id_for_rec = task.meta.read().id.clone();
        let file_bytes = std::fs::metadata(full_path).map(|m| m.len()).unwrap_or(0);
        let remote_dir_disp = if kind == "smb" {
            target.smb_path.trim().to_string()
        } else if target.remote_dir.trim().is_empty() {
            "/".to_string()
        } else {
            target.remote_dir.trim().to_string()
        };
        let mut upload_rec = UploadRecord {
            id: uuid::Uuid::new_v4().to_string(),
            source_kind: "auto".to_string(),
            target_kind: kind.clone(),
            profile_id: target.profile_id.clone(),
            target_label: dest_desc.clone(),
            remote_dir: remote_dir_disp,
            local_path: full_path.to_string_lossy().to_string(),
            filename: filename.clone(),
            total_bytes: file_bytes,
            uploaded_bytes: 0,
            status: "uploading".to_string(),
            error_message: None,
            created_at_ms: now_ms(),
            completed_at_ms: None,
            task_id: Some(task_id_for_rec),
        };
        self.upsert_upload_record(upload_rec.clone());

        let outcome: std::result::Result<String, String> = match kind.as_str() {
            "webdav" => {
                let profile_id = target.profile_id.trim();
                if profile_id.is_empty() {
                    Err("跳過 WebDAV 自動上傳：未指定設定檔".to_string())
                } else {
                    let wake_err = if profile_id.starts_with("rclone-gdrive-") && !self.rclone.status().running {
                        self.rclone
                            .start_bridges()
                            .await
                            .err()
                            .map(|e| format!("自動喚醒 Rclone Google Drive 橋接失敗：{e}"))
                    } else {
                        None
                    };
                    if let Some(e) = wake_err {
                        Err(e)
                    } else {
                        match crate::webdav::find_profile(&self.data_dir, profile_id) {
                            Ok(profile) => {
                                match crate::webdav::upload_file_with_progress(
                                    &profile,
                                    target.remote_dir.trim(),
                                    full_path,
                                    None,
                                    Some(self.webdav_upload_progress.clone()),
                                )
                                .await
                                {
                                    Ok(remote_url) => {
                                        task.push_log(
                                            LogLevel::Info,
                                            "AutoBackup",
                                            format!("遠端目標網址：{remote_url}"),
                                        );
                                        let _ = self
                                            .deps
                                            .storage
                                            .invalidate_remote_cache("webdav", Some(profile_id));
                                        Ok(format!("已上傳至 {dest_desc}"))
                                    }
                                    Err(e) => Err(format!("WebDAV 自動上傳失敗：{e}")),
                                }
                            }
                            Err(e) => Err(format!("找不到 WebDAV 設定檔 ({profile_id})：{e}")),
                        }
                    }
                }
            }
            "gdrive" => {
                let proxy = self.platform_info().system_proxy;
                let account_id = (!target.profile_id.trim().is_empty())
                    .then_some(target.profile_id.trim());
                match crate::gdrive::resolve_gdrive_folder_spec_for_account(
                    &self.data_dir,
                    Some(&self.deps.storage),
                    account_id,
                    Some(target.remote_dir.trim()),
                    proxy.as_deref(),
                )
                .await
                {
                    Ok(resolved_folder) => {
                        match crate::gdrive::upload_file_to_gdrive_for_account(
                            &self.data_dir,
                            Some(&self.deps.storage),
                            account_id,
                            full_path,
                            &filename,
                            resolved_folder.as_deref(),
                            proxy.as_deref(),
                        )
                        .await
                        {
                            Ok(item) => {
                                let _ = self.deps.storage.invalidate_remote_cache("gdrive", None);
                                Ok(format!("已上傳至 {dest_desc}（{}）", item.name))
                            }
                            Err(e) => Err(format!("Google Drive 自動上傳失敗：{e}")),
                        }
                    }
                    Err(e) => Err(format!("解析/建立 Google Drive 目標資料夾失敗：{e}")),
                }
            }
            "smb" => {
                let fp = full_path.to_path_buf();
                let fname = filename.clone();
                let profile_opt = if !target.profile_id.trim().is_empty() {
                    let pid = target.profile_id.trim();
                    self.deps
                        .settings
                        .read()
                        .smb_profiles
                        .iter()
                        .find(|p| p.id == pid)
                        .cloned()
                } else {
                    None
                };
                let (dest, user, pass_raw) = if let Some(prof) = profile_opt {
                    let raw_sub = target.smb_path.trim();
                    let dest_resolved = if raw_sub.is_empty() {
                        prof.path.clone()
                    } else if raw_sub.starts_with("\\\\") || raw_sub.contains(':') {
                        raw_sub.to_string()
                    } else {
                        PathBuf::from(&prof.path)
                            .join(raw_sub.trim_start_matches(['\\', '/']))
                            .to_string_lossy()
                            .to_string()
                    };
                    let u = if target.smb_username.trim().is_empty() {
                        prof.username
                    } else {
                        target.smb_username.clone()
                    };
                    let p = if target.smb_password.is_empty() {
                        prof.password
                    } else {
                        target.smb_password.clone()
                    };
                    (dest_resolved, u, p)
                } else {
                    (
                        target.smb_path.clone(),
                        target.smb_username.clone(),
                        target.smb_password.clone(),
                    )
                };
                let pass = crate::platform::dpapi_unprotect_string(&pass_raw);
                match tokio::task::spawn_blocking(move || {
                    crate::platform::copy_file_to_smb(&fp, &dest, &fname, &user, &pass)
                })
                .await
                {
                    Ok(Ok(dest_file)) => {
                        Ok(format!("已上傳至 SMB：{}", dest_file.display()))
                    }
                    Ok(Err(e)) => Err(format!("SMB 自動上傳失敗：{e}")),
                    Err(e) => Err(format!("SMB 自動上傳背景執行異常：{e}")),
                }
            }
            other => Err(format!("未知的自動上傳目標類型：{other}")),
        };

        match outcome {
            Ok(mut ok_note) => {
                if target.delete_local_after_upload {
                    match tokio::fs::remove_file(full_path).await {
                        Ok(()) => {
                            ok_note.push_str("（已自動清除本機暫存檔）");
                            task.push_log(LogLevel::Success, "AutoBackup", ok_note.clone());
                        }
                        Err(e) => {
                            ok_note.push_str(&format!("（已上傳，移除本機暫存檔失敗：{e}）"));
                            task.push_log(LogLevel::Warn, "AutoBackup", ok_note.clone());
                        }
                    }
                } else {
                    ok_note.push_str("（已保留本機副本）");
                    task.push_log(LogLevel::Success, "AutoBackup", ok_note.clone());
                }
                self.update_task_auto_upload_state(task, Some("done"), Some(ok_note));
                upload_rec.status = "completed".to_string();
                upload_rec.uploaded_bytes = upload_rec.total_bytes;
                upload_rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(upload_rec);
            }
            Err(mut err_msg) => {
                err_msg.push_str("（已保留本機檔案於原儲存目錄）");
                task.push_log(LogLevel::Warn, "AutoBackup", err_msg.clone());
                self.update_task_auto_upload_state(task, Some("failed"), Some(err_msg.clone()));
                upload_rec.status = "failed".to_string();
                upload_rec.error_message = Some(err_msg);
                upload_rec.completed_at_ms = Some(now_ms());
                self.upsert_upload_record(upload_rec);
            }
        }
    }

    pub fn list_cloud_targets(&self) -> Vec<CloudExplorerTarget> {
        let settings = self.deps.settings.read().clone();
        let mut out = Vec::new();

        let gd = gdrive::get_status_with_storage(&self.data_dir, &self.deps.storage);
        if gd.accounts.is_empty() {
            if gd.signed_in {
                let acct = gd
                    .email
                    .clone()
                    .or(gd.display_name.clone())
                    .unwrap_or_else(|| "Google Drive".to_string());
                out.push(CloudExplorerTarget {
                    key: "gdrive".to_string(),
                    target_kind: RemoteTargetKind::Gdrive,
                    profile_id: String::new(),
                    label: format!("Google Drive ({acct})"),
                    sublabel: gd.email.unwrap_or_else(|| "我的雲端硬碟".to_string()),
                    default_path: String::new(),
                    connected: true,
                    is_active: true,
                });
            }
        } else {
            for acc in gd.accounts {
                let display = if !acc.display_name.trim().is_empty() {
                    acc.display_name.trim().to_string()
                } else if !acc.email.trim().is_empty() {
                    acc.email.trim().to_string()
                } else {
                    acc.id.clone()
                };
                out.push(CloudExplorerTarget {
                    key: format!("gdrive:{}", acc.id),
                    target_kind: RemoteTargetKind::Gdrive,
                    profile_id: acc.id,
                    label: format!("Google Drive ({display})"),
                    sublabel: acc.email,
                    default_path: String::new(),
                    connected: true,
                    is_active: acc.is_active,
                });
            }
        }

        let rclone_status = self.rclone.status();
        let webdav_profiles = self.webdav_list_profiles();
        for p in &webdav_profiles {
            if p.id.starts_with("rclone-gdrive-") && !rclone_status.authorized {
                continue;
            }
            if p.base_url.trim().is_empty() {
                continue;
            }
            let (label, sublabel) = if p.id == crate::rclone::PROFILE_ID_MYDRIVE {
                (
                    "Google 雲端 · 我的雲端硬碟 (Rclone)".to_string(),
                    "免建 GCP · 內建 WebDAV 橋接".to_string(),
                )
            } else if p.id == crate::rclone::PROFILE_ID_SHARED {
                (
                    "Google 雲端 · 共用雲端硬碟 (Rclone)".to_string(),
                    "免建 GCP · 內建 WebDAV 橋接".to_string(),
                )
            } else if p.name.trim().is_empty() {
                (p.base_url.trim().to_string(), p.base_url.clone())
            } else {
                (format!("WebDAV ({})", p.name.trim()), p.base_url.clone())
            };
            out.push(CloudExplorerTarget {
                key: format!("webdav:{}", p.id),
                target_kind: RemoteTargetKind::Webdav,
                profile_id: p.id.clone(),
                label,
                sublabel,
                default_path: "/".to_string(),
                connected: true,
                is_active: false,
            });
        }

        for s in &settings.smb_profiles {
            if s.path.trim().is_empty() {
                continue;
            }
            let label = if s.name.trim().is_empty() {
                format!("SMB ({})", s.path.trim())
            } else {
                format!("SMB ({})", s.name.trim())
            };
            out.push(CloudExplorerTarget {
                key: format!("smb:{}", s.id),
                target_kind: RemoteTargetKind::Smb,
                profile_id: s.id.clone(),
                label,
                sublabel: s.path.clone(),
                default_path: s.path.clone(),
                connected: Path::new(s.path.trim()).exists(),
                is_active: false,
            });
        }

        out.push(CloudExplorerTarget {
            key: "local:default".to_string(),
            target_kind: RemoteTargetKind::Local,
            profile_id: String::new(),
            label: "本機預設下載空間".to_string(),
            sublabel: settings.default_save_dir.clone(),
            default_path: settings.default_save_dir,
            connected: true,
            is_active: false,
        });

        out
    }

    fn cloud_transfer_ctx(&self) -> CloudTransferContext {
        CloudTransferContext {
            data_dir: self.data_dir.clone(),
            storage: self.deps.storage.clone(),
            rclone: self.rclone.clone(),
            system_proxy: self.platform_info().system_proxy,
            records: self.cloud_transfer_records.clone(),
            cancel_tokens: self.cloud_transfer_cancels.clone(),
            progress_tx: self.cloud_transfer_tx.clone(),
        }
    }

    pub fn subscribe_cloud_transfer(&self) -> broadcast::Receiver<CloudTransferProgress> {
        self.cloud_transfer_tx.subscribe()
    }

    pub async fn cloud_transfer_start(
        &self,
        req: CloudTransferRequest,
    ) -> Result<CloudTransferProgress> {
        start_cloud_transfer_job(self.cloud_transfer_ctx(), req)
    }

    pub fn cloud_transfer_list(&self) -> Vec<CloudTransferProgress> {
        self.cloud_transfer_records.read().clone()
    }

    pub fn cloud_transfer_cancel(&self, id: &str) -> Result<()> {
        if let Some(tok) = self.cloud_transfer_cancels.read().get(id).cloned() {
            tok.cancel();
            return Ok(());
        }
        anyhow::bail!("找不到進行中的雲端串流任務：{id}")
    }

    pub fn cloud_transfer_clear(&self) -> Result<()> {
        let mut records = self.cloud_transfer_records.write();
        records.retain(|r| r.status == "queued" || r.status == "transferring");
        Ok(())
    }

    pub fn rclone_status(&self) -> RcloneDriveStatus {
        self.rclone.status()
    }

    pub async fn rclone_install(&self) -> Result<RcloneDriveStatus> {
        self.rclone.install_rclone(&self.deps.client).await
    }

    pub async fn rclone_authorize_gdrive(&self) -> Result<RcloneDriveStatus> {
        self.rclone.authorize_google_drive().await
    }

    pub async fn rclone_start_bridges(&self) -> Result<RcloneDriveStatus> {
        self.rclone.start_bridges().await
    }

    pub fn rclone_stop_bridges(&self) -> RcloneDriveStatus {
        self.rclone.stop_bridges();
        self.rclone.status()
    }

    pub fn rclone_logout(&self) -> Result<RcloneDriveStatus> {
        self.rclone.logout()
    }
}

fn apply_export_extension(name: &str, ext: &str) -> String {
    let clean_ext = ext.trim().trim_start_matches('.');
    if clean_ext.is_empty() {
        return name.to_string();
    }
    if name
        .to_ascii_lowercase()
        .ends_with(&format!(".{clean_ext}"))
    {
        return name.to_string();
    }
    format!("{name}.{clean_ext}")
}

fn summarize_local_paths(paths: &[String]) -> (String, u64) {
    let mut total = 0u64;
    for raw in paths {
        let p = Path::new(raw);
        if let Ok(meta) = std::fs::metadata(p) {
            if meta.is_file() {
                total = total.saturating_add(meta.len());
            } else if meta.is_dir() {
                let mut stack = vec![p.to_path_buf()];
                while let Some(dir) = stack.pop() {
                    if let Ok(rd) = std::fs::read_dir(&dir) {
                        for entry in rd.flatten() {
                            if let Ok(m) = entry.metadata() {
                                if m.is_file() {
                                    total = total.saturating_add(m.len());
                                } else if m.is_dir() {
                                    stack.push(entry.path());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let first_name = paths
        .first()
        .and_then(|s| Path::new(s).file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("檔案")
        .to_string();
    let display = if paths.len() <= 1 {
        first_name
    } else {
        format!("{first_name} 等 {} 項", paths.len())
    };
    (display, total)
}
