use crate::media::create_hidden_command;
use crate::platform::{dpapi_protect_string, dpapi_unprotect_string};
use crate::webdav::{delete_profile, upsert_profile, WebDavProfile};
use anyhow::{Context, Result};
use futures_util::StreamExt;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

const RCLONE_DOWNLOAD_URL: &str = "https://downloads.rclone.org/rclone-current-windows-amd64.zip";
const RCLONE_CONF_FILE: &str = "rclone.conf";
const RCLONE_BRIDGE_FILE: &str = "rclone_bridge.json";
pub const PROFILE_ID_MYDRIVE: &str = "rclone-gdrive-mydrive";
pub const PROFILE_ID_SHARED: &str = "rclone-gdrive-shared";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RcloneDriveStatus {
    pub installed: bool,
    pub version: Option<String>,
    pub authorized: bool,
    pub running: bool,
    pub my_drive_port: u16,
    pub shared_port: u16,
    pub my_drive_profile_id: String,
    pub shared_profile_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BridgeCredentials {
    username: String,
    password: String,
}

struct RunningBridges {
    my_drive: Option<std::process::Child>,
    shared: Option<std::process::Child>,
    my_drive_port: u16,
    shared_port: u16,
}

pub struct RcloneManager {
    data_dir: PathBuf,
    bin_dir: PathBuf,
    bridges: Mutex<RunningBridges>,
}

impl Drop for RcloneManager {
    fn drop(&mut self) {
        self.stop_bridges();
    }
}

impl RcloneManager {
    pub fn new(data_dir: PathBuf, bin_dir: PathBuf) -> Self {
        Self {
            data_dir,
            bin_dir,
            bridges: Mutex::new(RunningBridges {
                my_drive: None,
                shared: None,
                my_drive_port: 0,
                shared_port: 0,
            }),
        }
    }

    pub fn rclone_conf_path(&self) -> PathBuf {
        self.data_dir.join(RCLONE_CONF_FILE)
    }

    fn load_or_create_creds(&self) -> Result<BridgeCredentials> {
        let p = self.data_dir.join(RCLONE_BRIDGE_FILE);
        if let Ok(raw) = std::fs::read_to_string(&p) {
            if let Ok(mut parsed) = serde_json::from_str::<BridgeCredentials>(&raw) {
                parsed.password = dpapi_unprotect_string(&parsed.password);
                if !parsed.password.is_empty() {
                    return Ok(parsed);
                }
            }
        }
        std::fs::create_dir_all(&self.data_dir)?;
        let plain_pass = uuid::Uuid::new_v4().simple().to_string()[..16].to_string();
        let stored = BridgeCredentials {
            username: "fluxget".to_string(),
            password: dpapi_protect_string(&plain_pass),
        };
        std::fs::write(&p, serde_json::to_string_pretty(&stored)?)?;
        Ok(BridgeCredentials {
            username: "fluxget".to_string(),
            password: plain_pass,
        })
    }

    pub fn is_authorized(&self) -> bool {
        let conf = self.rclone_conf_path();
        if let Ok(raw) = std::fs::read_to_string(&conf) {
            if raw.contains("[gdrive]") {
                return true;
            }
        }
        false
    }

    pub fn status(&self) -> RcloneDriveStatus {
        let bin = resolve_rclone_path(&self.bin_dir);
        let installed = bin.is_some();
        let version = bin.as_deref().and_then(read_rclone_version);
        let authorized = self.is_authorized();

        let mut g = self.bridges.lock();
        let my_alive = check_child_alive(&mut g.my_drive);
        let shared_alive = check_child_alive(&mut g.shared);
        let running = my_alive || shared_alive;

        RcloneDriveStatus {
            installed,
            version,
            authorized,
            running,
            my_drive_port: if my_alive { g.my_drive_port } else { 0 },
            shared_port: if shared_alive { g.shared_port } else { 0 },
            my_drive_profile_id: PROFILE_ID_MYDRIVE.to_string(),
            shared_profile_id: PROFILE_ID_SHARED.to_string(),
        }
    }

    pub async fn install_rclone(&self, client: &reqwest::Client) -> Result<RcloneDriveStatus> {
        std::fs::create_dir_all(&self.bin_dir)?;
        let tmp_dir = self.bin_dir.join(format!("_rclone_tmp_{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&tmp_dir)?;
        let zip_path = tmp_dir.join("rclone.zip");

        let resp = client
            .get(RCLONE_DOWNLOAD_URL)
            .timeout(Duration::from_secs(120))
            .send()
            .await
            .context("無法下載 Rclone 官方封裝檔")?;
        if !resp.status().is_success() {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            anyhow::bail!("下載 Rclone 失敗 (HTTP {})", resp.status().as_u16());
        }

        {
            let mut f = tokio::fs::File::create(&zip_path).await?;
            let mut stream = resp.bytes_stream();
            while let Some(chunk) = stream.next().await {
                let bytes = chunk.context("讀取 Rclone 下載串流失敗")?;
                f.write_all(&bytes).await?;
            }
            f.flush().await?;
        }

        let extract_dir = tmp_dir.join("extracted");
        std::fs::create_dir_all(&extract_dir)?;

        let mut tar_cmd = create_hidden_command(std::ffi::OsStr::new("tar.exe"));
        tar_cmd
            .arg("-xf")
            .arg(&zip_path)
            .arg("-C")
            .arg(&extract_dir);
        let tar_ok = tar_cmd.status().await.map(|s| s.success()).unwrap_or(false);

        if !tar_ok {
            let ps_script = format!(
                "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
                zip_path.display(),
                extract_dir.display()
            );
            let mut ps_cmd = create_hidden_command(std::ffi::OsStr::new("powershell"));
            ps_cmd.args(["-NoProfile", "-Command", &ps_script]);
            let ps_ok = ps_cmd.status().await.map(|s| s.success()).unwrap_or(false);
            if !ps_ok {
                let _ = std::fs::remove_dir_all(&tmp_dir);
                anyhow::bail!("解壓縮 Rclone 壓縮檔失敗");
            }
        }

        let found_exe = find_file_recursive(&extract_dir, "rclone.exe")
            .context("解壓縮後找不到 rclone.exe")?;
        let target_exe = self.bin_dir.join("rclone.exe");
        std::fs::copy(&found_exe, &target_exe).context("無法複製 rclone.exe 至 bin 目錄")?;
        let _ = std::fs::remove_dir_all(&tmp_dir);

        Ok(self.status())
    }

    pub async fn authorize_google_drive(&self) -> Result<RcloneDriveStatus> {
        let exe = resolve_rclone_path(&self.bin_dir)
            .context("尚未安裝 Rclone，請先點擊「一鍵安裝 Rclone」")?;

        let mut cmd = create_hidden_command(exe.as_os_str());
        cmd.args(["authorize", "drive"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let out = tokio::time::timeout(Duration::from_secs(180), cmd.output())
            .await
            .context("Google 授權逾時（超過 3 分鐘），請重試並在瀏覽器點擊允許")?
            .context("啟動 Rclone 授權程序失敗")?;

        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        if !out.status.success() {
            anyhow::bail!(
                "Rclone Google 授權失敗：{}",
                stderr.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("未知錯誤")
            );
        }

        let token_json = extract_rclone_token_json(&stdout)
            .context("無法從 Rclone 授權輸出解析 Google Token")?;

        std::fs::create_dir_all(&self.data_dir)?;
        let conf_content = format!("[gdrive]\ntype = drive\nscope = drive\ntoken = {token_json}\n");
        std::fs::write(self.rclone_conf_path(), conf_content)
            .context("無法寫入 Rclone 設定檔")?;

        self.start_bridges().await
    }

    pub async fn start_bridges(&self) -> Result<RcloneDriveStatus> {
        let exe = resolve_rclone_path(&self.bin_dir)
            .context("尚未安裝 Rclone，請先點擊「一鍵安裝 Rclone」")?;
        if !self.is_authorized() {
            anyhow::bail!("尚未登入授權 Google 帳號，請先點擊「使用 Google 帳號登入」");
        }

        let creds = self.load_or_create_creds()?;
        self.stop_bridges();

        let p_my = pick_local_port(5255)?;
        let p_shared = pick_local_port(if p_my == 5256 { 5257 } else { 5256 })?;
        let conf_str = self.rclone_conf_path().to_string_lossy().to_string();

        let child_my = spawn_serve_webdav(&exe, &conf_str, p_my, &creds, false)?;
        let child_shared = spawn_serve_webdav(&exe, &conf_str, p_shared, &creds, true)?;

        {
            let mut g = self.bridges.lock();
            g.my_drive = Some(child_my);
            g.shared = Some(child_shared);
            g.my_drive_port = p_my;
            g.shared_port = p_shared;
        }

        wait_local_port_ready(p_my).await;
        wait_local_port_ready(p_shared).await;

        upsert_profile(
            &self.data_dir,
            WebDavProfile {
                id: PROFILE_ID_MYDRIVE.to_string(),
                name: "Google Drive（我的雲端硬碟）".to_string(),
                base_url: format!("http://127.0.0.1:{p_my}"),
                username: creds.username.clone(),
                password: creds.password.clone(),
                allow_insecure_tls: false,
            },
        )?;
        upsert_profile(
            &self.data_dir,
            WebDavProfile {
                id: PROFILE_ID_SHARED.to_string(),
                name: "Google Drive（與我共用）".to_string(),
                base_url: format!("http://127.0.0.1:{p_shared}"),
                username: creds.username,
                password: creds.password,
                allow_insecure_tls: false,
            },
        )?;

        Ok(self.status())
    }

    pub fn stop_bridges(&self) {
        let mut g = self.bridges.lock();
        if let Some(mut ch) = g.my_drive.take() {
            let _ = ch.kill();
            let _ = ch.wait();
        }
        if let Some(mut ch) = g.shared.take() {
            let _ = ch.kill();
            let _ = ch.wait();
        }
        g.my_drive_port = 0;
        g.shared_port = 0;
    }

    pub fn logout(&self) -> Result<RcloneDriveStatus> {
        self.stop_bridges();
        let conf = self.rclone_conf_path();
        if conf.exists() {
            let _ = std::fs::remove_file(conf);
        }
        let _ = delete_profile(&self.data_dir, PROFILE_ID_MYDRIVE);
        let _ = delete_profile(&self.data_dir, PROFILE_ID_SHARED);
        Ok(self.status())
    }
}

fn build_serve_webdav_args(
    conf_path: &str,
    port: u16,
    creds: &BridgeCredentials,
    shared_with_me: bool,
) -> Vec<String> {
    let mut args = vec![
        "serve".to_string(),
        "webdav".to_string(),
        "gdrive:".to_string(),
        "--config".to_string(),
        conf_path.to_string(),
        "--addr".to_string(),
        format!("127.0.0.1:{port}"),
        "--user".to_string(),
        creds.username.clone(),
        "--pass".to_string(),
        creds.password.clone(),
        "--tpslimit".to_string(),
        "10".to_string(),
        "--tpslimit-burst".to_string(),
        "16".to_string(),
        "--dir-cache-time".to_string(),
        "30m".to_string(),
        "--vfs-fast-fingerprint".to_string(),
        "--drive-list-chunk".to_string(),
        "1000".to_string(),
        "--drive-skip-gdocs".to_string(),
    ];
    if shared_with_me {
        args.push("--drive-shared-with-me".to_string());
    }
    args
}

fn spawn_serve_webdav(
    exe: &Path,
    conf_path: &str,
    port: u16,
    creds: &BridgeCredentials,
    shared_with_me: bool,
) -> Result<std::process::Child> {
    let mut cmd = std::process::Command::new(exe);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.args(build_serve_webdav_args(
        conf_path,
        port,
        creds,
        shared_with_me,
    ));

    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("無法啟動 Rclone WebDAV 橋接服務")
}

fn check_child_alive(slot: &mut Option<std::process::Child>) -> bool {
    let Some(ch) = slot.as_mut() else {
        return false;
    };
    match ch.try_wait() {
        Ok(None) => true,
        _ => {
            *slot = None;
            false
        }
    }
}

fn pick_local_port(preferred: u16) -> Result<u16> {
    if let Ok(l) = TcpListener::bind(("127.0.0.1", preferred)) {
        return Ok(l.local_addr()?.port());
    }
    let l = TcpListener::bind(("127.0.0.1", 0))?;
    Ok(l.local_addr()?.port())
}

async fn wait_local_port_ready(port: u16) {
    for _ in 0..20 {
        if tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_ok()
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

pub fn resolve_rclone_path(bin_dir: &Path) -> Option<PathBuf> {
    let local = bin_dir.join(if cfg!(target_os = "windows") {
        "rclone.exe"
    } else {
        "rclone"
    });
    if local.is_file() {
        return Some(local);
    }
    None
}

fn read_rclone_version(exe: &Path) -> Option<String> {
    let mut cmd = std::process::Command::new(exe);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.arg("version").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let first = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if first.is_empty() {
        None
    } else {
        Some(first)
    }
}

fn find_file_recursive(dir: &Path, target_name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file()
            && p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(target_name))
        {
            return Some(p);
        }
        if p.is_dir() {
            if let Some(found) = find_file_recursive(&p, target_name) {
                return Some(found);
            }
        }
    }
    None
}

pub fn extract_rclone_token_json(stdout: &str) -> Option<String> {
    for line in stdout.lines() {
        let t = line.trim();
        if t.starts_with('{') && t.ends_with('}') {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(t) {
                if val.get("access_token").is_some() || val.get("refresh_token").is_some() {
                    return Some(t.to_string());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_rclone_token_json() {
        let sample = r#"
If your browser doesn't open automatically go to the following link: http://127.0.0.1:53682/auth
Log in and authorize rclone for access
Waiting for code...
Got code
Paste the following into your remote machine --->
{"access_token":"ya29.abc","token_type":"Bearer","refresh_token":"1//0xyz","expiry":"2026-11-29T08:00:00Z"}
<---End paste
"#;
        let tok = extract_rclone_token_json(sample).unwrap();
        assert!(tok.contains("ya29.abc"));
        assert!(tok.contains("1//0xyz"));
        assert!(extract_rclone_token_json("no json here").is_none());
    }

    #[test]
    fn test_build_serve_webdav_args_shared_flags() {
        let creds = BridgeCredentials {
            username: "u".to_string(),
            password: "p".to_string(),
        };
        let args_my = build_serve_webdav_args("rclone.conf", 5255, &creds, false);
        assert!(args_my.contains(&"--vfs-fast-fingerprint".to_string()));
        assert!(args_my.contains(&"--drive-list-chunk".to_string()));
        assert!(!args_my.contains(&"--drive-shared-with-me".to_string()));

        let args_shared = build_serve_webdav_args("rclone.conf", 5256, &creds, true);
        assert!(args_shared.contains(&"--drive-shared-with-me".to_string()));
        assert!(args_shared.contains(&"--drive-skip-gdocs".to_string()));
    }
}
