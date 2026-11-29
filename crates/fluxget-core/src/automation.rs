use crate::probe::build_http_client;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileHashesResult {
    pub file_path: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub sha512: String,
    pub crc32: String,
}

fn update_crc32(mut crc: u32, buf: &[u8]) -> u32 {
    crc = !crc;
    for &b in buf {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

pub fn compute_file_hashes(file_path: &Path) -> Result<FileHashesResult> {
    if !file_path.exists() {
        anyhow::bail!("找不到檔案：{}", file_path.display());
    }
    let mut file = std::fs::File::open(file_path)?;
    let size_bytes = file.metadata()?.len();

    let mut sha256 = Sha256::new();
    let mut sha512 = Sha512::new();
    let mut crc32: u32 = 0;
    let mut buf = vec![0u8; 1024 * 1024];

    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let slice = &buf[..n];
        sha256.update(slice);
        sha512.update(slice);
        crc32 = update_crc32(crc32, slice);
    }

    Ok(FileHashesResult {
        file_path: file_path.to_string_lossy().to_string(),
        size_bytes,
        sha256: hex::encode(sha256.finalize()),
        sha512: hex::encode(sha512.finalize()),
        crc32: format!("{crc32:08x}"),
    })
}

pub fn is_supported_archive(file_path: &Path) -> bool {
    let lower = file_path.to_string_lossy().to_ascii_lowercase();
    lower.ends_with(".zip")
        || lower.ends_with(".tar.gz")
        || lower.ends_with(".tgz")
        || lower.ends_with(".tar")
        || lower.ends_with(".7z")
}

pub fn auto_extract_archive(file_path: &Path, delete_archive: bool) -> Result<Option<PathBuf>> {
    if !file_path.exists() || !is_supported_archive(file_path) {
        return Ok(None);
    }

    let parent = file_path.parent().context("無法取得壓縮檔所在目錄")?;
    let name = file_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("extracted");
    let folder_stem = if name.to_ascii_lowercase().ends_with(".tar.gz") {
        &name[..name.len() - 7]
    } else if let Some((s, _)) = name.rsplit_once('.') {
        s
    } else {
        name
    };
    let out_dir = parent.join(folder_stem);
    std::fs::create_dir_all(&out_dir)?;

    let lower = name.to_ascii_lowercase();

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        if lower.ends_with(".7z") {
            let seven_z = ["C:\\Program Files\\7-Zip\\7z.exe", "C:\\Program Files (x86)\\7-Zip\\7z.exe", "7z.exe"]
                .into_iter()
                .find(|p| Path::new(p).exists() || *p == "7z.exe")
                .unwrap_or("7z.exe");
            let status = std::process::Command::new(seven_z)
                .args(["x", "-y"])
                .arg(file_path)
                .arg(format!("-o{}", out_dir.display()))
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .context("執行 7z 解壓失敗")?;
            if !status.success() {
                anyhow::bail!("7z 解壓縮失敗（結束碼 {:?}）", status.code());
            }
        } else {
            // Windows 10/11 built-in bsdtar (supports .zip, .tar, .tar.gz, .tgz)
            let status = std::process::Command::new("tar.exe")
                .arg("-xf")
                .arg(file_path)
                .arg("-C")
                .arg(&out_dir)
                .creation_flags(CREATE_NO_WINDOW)
                .status();

            let ok = status.as_ref().is_ok_and(|s| s.success());
            if !ok && lower.ends_with(".zip") {
                let ps_status = std::process::Command::new("powershell.exe")
                    .args([
                        "-NoProfile",
                        "-Command",
                        "Expand-Archive -LiteralPath $env:FLUX_ZIP -DestinationPath $env:FLUX_OUT -Force",
                    ])
                    .env("FLUX_ZIP", file_path)
                    .env("FLUX_OUT", &out_dir)
                    .creation_flags(CREATE_NO_WINDOW)
                    .status()?;
                if !ps_status.success() {
                    anyhow::bail!("ZIP 解壓縮失敗");
                }
            } else if !ok {
                anyhow::bail!("tar 解壓縮失敗");
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let status = if lower.ends_with(".zip") {
            std::process::Command::new("unzip")
                .arg("-o")
                .arg(file_path)
                .arg("-d")
                .arg(&out_dir)
                .status()?
        } else {
            std::process::Command::new("tar")
                .arg("-xf")
                .arg(file_path)
                .arg("-C")
                .arg(&out_dir)
                .status()?
        };
        if !status.success() {
            anyhow::bail!("解壓縮失敗");
        }
    }

    if delete_archive {
        let _ = std::fs::remove_file(file_path);
    }

    Ok(Some(out_dir))
}

fn format_human_size(bytes: u64) -> String {
    if bytes >= 1_073_741_824 {
        format!("{:.2} GB", bytes as f64 / 1_073_741_824.0)
    } else if bytes >= 1_048_576 {
        format!("{:.2} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub async fn send_webhook_notification(
    webhook_url: &str,
    filename: &str,
    total_bytes: u64,
    source_url: &str,
) -> Result<()> {
    let target = webhook_url.trim();
    if target.is_empty() {
        return Ok(());
    }
    let client = build_http_client()?;
    let size_str = format_human_size(total_bytes);
    let summary = format!("✅ FluxGet 下載完成：{filename}（{size_str}）");

    let payload = if target.contains("discord.com/api/webhooks") || target.contains("discordapp.com/api/webhooks") {
        serde_json::json!({ "content": summary })
    } else {
        serde_json::json!({
            "event": "download_completed",
            "filename": filename,
            "totalBytes": total_bytes,
            "sizeDisplay": size_str,
            "url": source_url,
            "text": summary,
        })
    };

    client
        .post(target)
        .json(&payload)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

pub fn run_post_download_script(
    script_path: &str,
    file_path: &Path,
    filename: &str,
) -> Result<()> {
    let trimmed = script_path.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let script = Path::new(trimmed);
    if !script.exists() {
        anyhow::bail!("找不到自訂完成腳本：{}", script.display());
    }
    let save_dir = file_path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let lower = trimmed.to_ascii_lowercase();
        let mut cmd = if lower.ends_with(".ps1") {
            let mut c = std::process::Command::new("powershell.exe");
            c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", trimmed])
                .arg(file_path);
            c
        } else {
            let mut c = std::process::Command::new("cmd.exe");
            c.args(["/C", "call", trimmed]).arg(file_path);
            c
        };
        cmd.env("FLUXGET_FILE_PATH", file_path)
            .env("FLUXGET_FILE_NAME", filename)
            .env("FLUXGET_SAVE_DIR", save_dir)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
    }

    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new(trimmed)
            .arg(file_path)
            .env("FLUXGET_FILE_PATH", file_path)
            .env("FLUXGET_FILE_NAME", filename)
            .env("FLUXGET_SAVE_DIR", save_dir)
            .spawn()?;
    }

    Ok(())
}
