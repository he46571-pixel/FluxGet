use crate::probe::{build_request_headers, probe_url};
use crate::models::ProbeRequest;
use anyhow::{Context, Result};
use flate2::read::GzDecoder;
use reqwest::header::RANGE;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const MAX_PREVIEW_ENTRIES: usize = 5000;
const MAX_REMOTE_CD_BYTES: u64 = 16 * 1024 * 1024;
const TAIL_FETCH_BYTES: u64 = 65_558;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArchiveSecuritySeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveSecurityWarning {
    pub code: String,
    pub severity: ArchiveSecuritySeverity,
    pub entry_path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveEntryItem {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub uncompressed_size: u64,
    pub compressed_size: u64,
    #[serde(default)]
    pub crc32: Option<String>,
    #[serde(default)]
    pub modified: Option<String>,
    pub encrypted: bool,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivePreviewResult {
    pub source: String,
    pub archive_type: String, // "zip" | "tar" | "tar.gz" | "7z"
    pub preview_mode: String, // "remote_range_eocd" | "local_file"
    #[serde(default)]
    pub total_archive_bytes: Option<u64>,
    pub total_entries: usize,
    pub total_uncompressed_bytes: u64,
    pub truncated: bool,
    pub entries: Vec<ArchiveEntryItem>,
    pub warnings: Vec<ArchiveSecurityWarning>,
    pub risk_level: String, // "safe" | "caution" | "danger"
}

fn read_u16_le(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

fn read_u32_le(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn read_u64_le(buf: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
        buf[off + 4],
        buf[off + 5],
        buf[off + 6],
        buf[off + 7],
    ])
}

fn format_dos_datetime(dos_date: u16, dos_time: u16) -> Option<String> {
    if dos_date == 0 && dos_time == 0 {
        return None;
    }
    let year = ((dos_date >> 9) & 0x7f) as u32 + 1980;
    let month = (dos_date >> 5) & 0x0f;
    let day = dos_date & 0x1f;
    let hour = (dos_time >> 11) & 0x1f;
    let min = (dos_time >> 5) & 0x3f;
    let sec = (dos_time & 0x1f) * 2;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(format!(
        "{year:04}-{month:02}-{day:02} {hour:02}:{min:02}:{sec:02}"
    ))
}

#[derive(Debug, Clone)]
struct EocdInfo {
    cd_offset: u64,
    cd_size: u64,
    total_entries: u64,
    zip64_eocd_offset: Option<u64>,
}

fn find_eocd_in_tail(tail: &[u8], tail_start_offset: u64) -> Result<EocdInfo> {
    if tail.len() < 22 {
        anyhow::bail!("檔案過小，不是有效的 ZIP 壓縮檔");
    }
    let mut pos = tail.len() - 22;
    loop {
        if &tail[pos..pos + 4] == b"PK\x05\x06" {
            let comment_len = read_u16_le(tail, pos + 20) as usize;
            if pos + 22 + comment_len == tail.len() {
                let entries_disk = read_u16_le(tail, pos + 8) as u64;
                let entries_total = read_u16_le(tail, pos + 10) as u64;
                let cd_size = read_u32_le(tail, pos + 12) as u64;
                let cd_offset = read_u32_le(tail, pos + 16) as u64;
                let total_entries = entries_total.max(entries_disk);

                let mut zip64_eocd_offset = None;
                if pos >= 20 && &tail[pos - 20..pos - 16] == b"PK\x06\x07" {
                    let z64_off = read_u64_le(tail, pos - 12);
                    zip64_eocd_offset = Some(z64_off);
                }

                // Check if Zip64 EOCD itself is already inside `tail`
                if let Some(z64_off) = zip64_eocd_offset {
                    if z64_off >= tail_start_offset {
                        let rel = (z64_off - tail_start_offset) as usize;
                        if rel + 56 <= tail.len() && &tail[rel..rel + 4] == b"PK\x06\x06" {
                            let z_entries = read_u64_le(tail, rel + 32);
                            let z_cd_size = read_u64_le(tail, rel + 40);
                            let z_cd_offset = read_u64_le(tail, rel + 48);
                            return Ok(EocdInfo {
                                cd_offset: z_cd_offset,
                                cd_size: z_cd_size,
                                total_entries: z_entries,
                                zip64_eocd_offset: None,
                            });
                        }
                    }
                }

                return Ok(EocdInfo {
                    cd_offset,
                    cd_size,
                    total_entries,
                    zip64_eocd_offset,
                });
            }
        }
        if pos == 0 {
            break;
        }
        pos -= 1;
    }
    anyhow::bail!("找不到 ZIP Central Directory End 標記 (PK\\x05\\x06)")
}

fn parse_central_directory(
    cd_bytes: &[u8],
    expected_entries: Option<u64>,
) -> Result<(Vec<ArchiveEntryItem>, bool)> {
    let mut entries = Vec::new();
    let mut off = 0usize;
    let mut truncated = false;

    while off + 46 <= cd_bytes.len() {
        if &cd_bytes[off..off + 4] != b"PK\x01\x02" {
            break;
        }
        if entries.len() >= MAX_PREVIEW_ENTRIES {
            truncated = true;
            break;
        }
        let flags = read_u16_le(cd_bytes, off + 8);
        let mod_time = read_u16_le(cd_bytes, off + 12);
        let mod_date = read_u16_le(cd_bytes, off + 14);
        let crc = read_u32_le(cd_bytes, off + 16);
        let mut comp_sz = read_u32_le(cd_bytes, off + 20) as u64;
        let mut uncomp_sz = read_u32_le(cd_bytes, off + 24) as u64;
        let name_len = read_u16_le(cd_bytes, off + 28) as usize;
        let extra_len = read_u16_le(cd_bytes, off + 30) as usize;
        let comment_len = read_u16_le(cd_bytes, off + 32) as usize;

        let name_start = off + 46;
        let extra_start = name_start + name_len;
        let next_off = extra_start + extra_len + comment_len;
        if next_off > cd_bytes.len() {
            truncated = true;
            break;
        }

        let raw_name = &cd_bytes[name_start..extra_start];
        let path_str = String::from_utf8_lossy(raw_name).to_string();

        // Parse Zip64 extra field (0x0001) if 32-bit sizes are sentinel 0xFFFFFFFF
        if comp_sz == u32::MAX as u64 || uncomp_sz == u32::MAX as u64 {
            let mut ex = extra_start;
            let extra_end = extra_start + extra_len;
            while ex + 4 <= extra_end {
                let tag = read_u16_le(cd_bytes, ex);
                let sz = read_u16_le(cd_bytes, ex + 2) as usize;
                let data_start = ex + 4;
                if data_start + sz > extra_end {
                    break;
                }
                if tag == 0x0001 {
                    let mut p = data_start;
                    if uncomp_sz == u32::MAX as u64 && p + 8 <= data_start + sz {
                        uncomp_sz = read_u64_le(cd_bytes, p);
                        p += 8;
                    }
                    if comp_sz == u32::MAX as u64 && p + 8 <= data_start + sz {
                        comp_sz = read_u64_le(cd_bytes, p);
                    }
                    break;
                }
                ex = data_start + sz;
            }
        }

        let is_dir = path_str.ends_with('/') || path_str.ends_with('\\');
        let clean_for_name = path_str.trim_end_matches(['/', '\\']);
        let name = clean_for_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(clean_for_name)
            .to_string();
        let encrypted = (flags & 0x0001) != 0;
        let crc32 = if is_dir {
            None
        } else {
            Some(format!("{crc:08x}"))
        };

        entries.push(ArchiveEntryItem {
            path: path_str,
            name,
            is_dir,
            uncompressed_size: uncomp_sz,
            compressed_size: comp_sz,
            crc32,
            modified: format_dos_datetime(mod_date, mod_time),
            encrypted,
            warnings: Vec::new(),
        });

        off = next_off;
    }

    if let Some(exp) = expected_entries {
        if (entries.len() as u64) < exp && exp as usize > MAX_PREVIEW_ENTRIES {
            truncated = true;
        }
    }

    Ok((entries, truncated))
}

/// Inspects a remote ZIP archive via HTTP Range EOCD peek without downloading the full archive (#13).
pub async fn preview_remote_zip(
    client: &reqwest::Client,
    url: &str,
    headers: &HashMap<String, String>,
) -> Result<ArchivePreviewResult> {
    let probe_res = probe_url(
        client,
        &ProbeRequest {
            url: url.trim().to_string(),
            headers: headers.clone(),
            ..Default::default()
        },
    )
    .await?;

    if !probe_res.supports_range {
        anyhow::bail!("遠端伺服器不支援 HTTP Range (206)，無法在不完整下載的情況下預覽壓縮包");
    }
    let total_bytes = probe_res
        .total_bytes
        .filter(|&b| b >= 22)
        .context("無法取得有效的遠端壓縮包總大小")?;

    let req_headers = build_request_headers(headers);
    let tail_start = total_bytes.saturating_sub(TAIL_FETCH_BYTES);
    let tail_resp = client
        .get(&probe_res.final_url)
        .headers(req_headers.clone())
        .header(RANGE, format!("bytes={tail_start}-{}", total_bytes - 1))
        .send()
        .await?
        .error_for_status()?;
    let tail_bytes = tail_resp.bytes().await?;
    let mut eocd = find_eocd_in_tail(&tail_bytes, tail_start)?;

    if let Some(z64_off) = eocd.zip64_eocd_offset {
        if z64_off + 56 <= total_bytes {
            let z64_resp = client
                .get(&probe_res.final_url)
                .headers(req_headers.clone())
                .header(RANGE, format!("bytes={z64_off}-{}", z64_off + 55))
                .send()
                .await?
                .error_for_status()?;
            let z64_bytes = z64_resp.bytes().await?;
            if z64_bytes.len() >= 56 && &z64_bytes[0..4] == b"PK\x06\x06" {
                eocd.total_entries = read_u64_le(&z64_bytes, 32);
                eocd.cd_size = read_u64_le(&z64_bytes, 40);
                eocd.cd_offset = read_u64_le(&z64_bytes, 48);
            }
        }
    }

    if eocd.cd_size == 0 {
        return Ok(ArchivePreviewResult {
            source: url.to_string(),
            archive_type: "zip".to_string(),
            preview_mode: "remote_range_eocd".to_string(),
            total_archive_bytes: Some(total_bytes),
            total_entries: 0,
            total_uncompressed_bytes: 0,
            truncated: false,
            entries: Vec::new(),
            warnings: Vec::new(),
            risk_level: "safe".to_string(),
        });
    }

    let cd_fetch_size = eocd.cd_size.min(MAX_REMOTE_CD_BYTES);
    let mut truncated_fetch = eocd.cd_size > MAX_REMOTE_CD_BYTES;
    let cd_end = eocd
        .cd_offset
        .saturating_add(cd_fetch_size)
        .saturating_sub(1)
        .min(total_bytes - 1);

    let cd_bytes: Vec<u8> = if eocd.cd_offset >= tail_start
        && cd_end < total_bytes
        && (cd_end - tail_start + 1) as usize <= tail_bytes.len()
    {
        let rel_s = (eocd.cd_offset - tail_start) as usize;
        let rel_e = (cd_end - tail_start + 1) as usize;
        tail_bytes[rel_s..rel_e].to_vec()
    } else {
        let cd_resp = client
            .get(&probe_res.final_url)
            .headers(req_headers)
            .header(RANGE, format!("bytes={}-{cd_end}", eocd.cd_offset))
            .send()
            .await?
            .error_for_status()?;
        cd_resp.bytes().await?.to_vec()
    };

    let (mut entries, cd_trunc) = parse_central_directory(&cd_bytes, Some(eocd.total_entries))?;
    truncated_fetch |= cd_trunc;
    let total_uncompressed_bytes: u64 = entries.iter().map(|e| e.uncompressed_size).sum();
    let total_entries = if truncated_fetch && eocd.total_entries > entries.len() as u64 {
        eocd.total_entries as usize
    } else {
        entries.len()
    };
    let (warnings, risk_level) = analyze_archive_security(&mut entries);

    Ok(ArchivePreviewResult {
        source: url.to_string(),
        archive_type: "zip".to_string(),
        preview_mode: "remote_range_eocd".to_string(),
        total_archive_bytes: Some(total_bytes),
        total_entries,
        total_uncompressed_bytes,
        truncated: truncated_fetch,
        entries,
        warnings,
        risk_level,
    })
}

/// Inspects a local `.zip`, `.tar`, `.tar.gz`/`.tgz`, or `.7z` archive (#13).
pub fn preview_local_archive(file_path: &Path) -> Result<ArchivePreviewResult> {
    if !file_path.exists() {
        anyhow::bail!("找不到本機壓縮檔：{}", file_path.display());
    }
    let meta = std::fs::metadata(file_path)?;
    let total_archive_bytes = Some(meta.len());
    let name_lower = file_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let source = file_path.to_string_lossy().to_string();

    let (archive_type, mut entries, truncated) = if name_lower.ends_with(".zip") {
        let (items, trunc) = read_local_zip(file_path, meta.len())?;
        ("zip".to_string(), items, trunc)
    } else if name_lower.ends_with(".tar.gz") || name_lower.ends_with(".tgz") {
        let f = std::fs::File::open(file_path)?;
        let gz = GzDecoder::new(f);
        let (items, trunc) = read_tar_stream(gz)?;
        ("tar.gz".to_string(), items, trunc)
    } else if name_lower.ends_with(".tar") {
        let f = std::fs::File::open(file_path)?;
        let (items, trunc) = read_tar_stream(f)?;
        ("tar".to_string(), items, trunc)
    } else if name_lower.ends_with(".7z") {
        let (items, trunc) = read_local_7z(file_path)?;
        ("7z".to_string(), items, trunc)
    } else {
        anyhow::bail!("不支援的壓縮檔預覽格式（僅支援 .zip / .tar / .tar.gz / .tgz / .7z）");
    };

    let total_entries = entries.len();
    let total_uncompressed_bytes: u64 = entries.iter().map(|e| e.uncompressed_size).sum();
    let (warnings, risk_level) = analyze_archive_security(&mut entries);

    Ok(ArchivePreviewResult {
        source,
        archive_type,
        preview_mode: "local_file".to_string(),
        total_archive_bytes,
        total_entries,
        total_uncompressed_bytes,
        truncated,
        entries,
        warnings,
        risk_level,
    })
}

fn read_local_zip(file_path: &Path, total_bytes: u64) -> Result<(Vec<ArchiveEntryItem>, bool)> {
    let mut f = std::fs::File::open(file_path)?;
    let tail_start = total_bytes.saturating_sub(TAIL_FETCH_BYTES);
    let tail_len = (total_bytes - tail_start) as usize;
    f.seek(SeekFrom::Start(tail_start))?;
    let mut tail_bytes = vec![0u8; tail_len];
    f.read_exact(&mut tail_bytes)?;

    let mut eocd = find_eocd_in_tail(&tail_bytes, tail_start)?;
    if let Some(z64_off) = eocd.zip64_eocd_offset {
        if z64_off + 56 <= total_bytes {
            f.seek(SeekFrom::Start(z64_off))?;
            let mut z64 = [0u8; 56];
            f.read_exact(&mut z64)?;
            if &z64[0..4] == b"PK\x06\x06" {
                eocd.total_entries = read_u64_le(&z64, 32);
                eocd.cd_size = read_u64_le(&z64, 40);
                eocd.cd_offset = read_u64_le(&z64, 48);
            }
        }
    }
    if eocd.cd_size == 0 {
        return Ok((Vec::new(), false));
    }
    let fetch_sz = eocd.cd_size.min(MAX_REMOTE_CD_BYTES) as usize;
    let mut cd_bytes = vec![0u8; fetch_sz];
    f.seek(SeekFrom::Start(eocd.cd_offset))?;
    f.read_exact(&mut cd_bytes)?;
    let (entries, trunc) = parse_central_directory(&cd_bytes, Some(eocd.total_entries))?;
    Ok((entries, trunc || eocd.cd_size > MAX_REMOTE_CD_BYTES))
}

fn read_tar_stream<R: Read>(mut reader: R) -> Result<(Vec<ArchiveEntryItem>, bool)> {
    let mut entries = Vec::new();
    let mut truncated = false;
    let mut header = [0u8; 512];
    let mut long_name: Option<String> = None;

    loop {
        let mut read_total = 0usize;
        while read_total < 512 {
            let n = reader.read(&mut header[read_total..])?;
            if n == 0 {
                break;
            }
            read_total += n;
        }
        if read_total < 512 || header.iter().all(|&b| b == 0) {
            break;
        }

        let name_raw = parse_tar_cstr(&header[0..100]);
        let size = parse_tar_octal(&header[124..136]).unwrap_or(0);
        let mtime = parse_tar_octal(&header[136..148]);
        let typeflag = header[156];
        let prefix = if &header[257..262] == b"ustar" {
            parse_tar_cstr(&header[345..500])
        } else {
            String::new()
        };

        let padded_size = size.div_ceil(512) * 512;

        // GNU long name (`L`)
        if typeflag == b'L' && size > 0 && size <= 64 * 1024 {
            let mut data = vec![0u8; padded_size as usize];
            reader.read_exact(&mut data)?;
            let txt = String::from_utf8_lossy(&data[..size as usize]);
            long_name = Some(txt.trim_end_matches('\0').to_string());
            continue;
        }

        let full_path = if let Some(ln) = long_name.take() {
            ln
        } else if !prefix.is_empty() {
            format!("{prefix}/{name_raw}")
        } else {
            name_raw
        };

        if typeflag != b'x' && typeflag != b'g' && !full_path.is_empty() {
            if entries.len() >= MAX_PREVIEW_ENTRIES {
                truncated = true;
                break;
            }
            let is_dir = typeflag == b'5' || full_path.ends_with('/');
            let clean = full_path.trim_end_matches(['/', '\\']);
            let name = clean
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(clean)
                .to_string();
            entries.push(ArchiveEntryItem {
                path: full_path,
                name,
                is_dir,
                uncompressed_size: if is_dir { 0 } else { size },
                compressed_size: if is_dir { 0 } else { size },
                crc32: None,
                modified: mtime.map(|secs| format!("{secs}")),
                encrypted: false,
                warnings: Vec::new(),
            });
        }

        if padded_size > 0 {
            let mut remaining = padded_size;
            let mut skip_buf = [0u8; 8192];
            while remaining > 0 {
                let to_read = (remaining as usize).min(skip_buf.len());
                let n = reader.read(&mut skip_buf[..to_read])?;
                if n == 0 {
                    break;
                }
                remaining -= n as u64;
            }
        }
    }

    Ok((entries, truncated))
}

fn parse_tar_cstr(slice: &[u8]) -> String {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).to_string()
}

fn parse_tar_octal(slice: &[u8]) -> Option<u64> {
    let s = parse_tar_cstr(slice);
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    u64::from_str_radix(trimmed, 8).ok()
}

fn read_local_7z(file_path: &Path) -> Result<(Vec<ArchiveEntryItem>, bool)> {
    let seven_z_candidates = [
        "C:\\Program Files\\7-Zip\\7z.exe",
        "C:\\Program Files (x86)\\7-Zip\\7z.exe",
        "7z.exe",
        "7z",
    ];
    let exe = seven_z_candidates
        .iter()
        .find(|p| Path::new(p).is_file())
        .copied()
        .unwrap_or(if cfg!(target_os = "windows") {
            "7z.exe"
        } else {
            "7z"
        });

    let mut cmd = std::process::Command::new(exe);
    cmd.args(["l", "-slt", "-ba"]).arg(file_path);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .context("無法執行 7z 預覽指令（請確認系統已安裝 7-Zip）")?;
    if !out.status.success() {
        anyhow::bail!(
            "7z 讀取失敗：{}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut entries = Vec::new();
    let mut truncated = false;

    for block in text.split("\n\n") {
        let mut path = String::new();
        let mut size = 0u64;
        let mut packed = 0u64;
        let mut is_dir = false;
        let mut encrypted = false;
        let mut crc = None;
        let mut modified = None;

        for line in block.lines() {
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim();
                let val = v.trim();
                match key {
                    "Path" => path = val.to_string(),
                    "Size" => size = val.parse().unwrap_or(0),
                    "Packed Size" => packed = val.parse().unwrap_or(0),
                    "Folder" => is_dir = val == "+",
                    "Encrypted" => encrypted = val == "+",
                    "CRC" if !val.is_empty() => crc = Some(val.to_ascii_lowercase()),
                    "Modified" if !val.is_empty() => modified = Some(val.to_string()),
                    _ => {}
                }
            }
        }
        if path.is_empty() {
            continue;
        }
        if entries.len() >= MAX_PREVIEW_ENTRIES {
            truncated = true;
            break;
        }
        let clean = path.trim_end_matches(['/', '\\']);
        let name = clean
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(clean)
            .to_string();
        entries.push(ArchiveEntryItem {
            path,
            name,
            is_dir,
            uncompressed_size: size,
            compressed_size: packed,
            crc32: crc,
            modified,
            encrypted,
            warnings: Vec::new(),
        });
    }

    Ok((entries, truncated))
}

/// Scans parsed archive entries for path traversal, absolute paths, RTL override spoofing,
/// double-extension masquerading, executable/script payloads, and encrypted entries (#13).
pub fn analyze_archive_security(
    entries: &mut [ArchiveEntryItem],
) -> (Vec<ArchiveSecurityWarning>, String) {
    let mut warnings = Vec::new();
    let mut has_critical = false;
    let mut has_warning = false;

    const DECOY_EXTS: &[&str] = &[
        "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "rtf", "csv", "jpg", "jpeg",
        "png", "gif", "bmp", "webp", "mp3", "mp4", "mkv", "avi", "mov", "wav", "html", "htm",
    ];
    const EXEC_EXTS: &[&str] = &["exe", "dll", "scr", "msi", "com", "pif", "lnk"];
    const SCRIPT_EXTS: &[&str] = &["bat", "cmd", "ps1", "vbs", "vbe", "js", "jse", "hta"];

    let mut push_warn = |entry: &mut ArchiveEntryItem,
                         code: &str,
                         severity: ArchiveSecuritySeverity,
                         msg: String| {
        match severity {
            ArchiveSecuritySeverity::Critical => has_critical = true,
            ArchiveSecuritySeverity::Warning => has_warning = true,
            ArchiveSecuritySeverity::Info => {}
        }
        if !entry.warnings.iter().any(|w| w == code) {
            entry.warnings.push(code.to_string());
        }
        warnings.push(ArchiveSecurityWarning {
            code: code.to_string(),
            severity,
            entry_path: entry.path.clone(),
            message: msg,
        });
    };

    for entry in entries.iter_mut() {
        let p = entry.path.clone();
        if p.split(['/', '\\']).any(|seg| seg == "..") {
            let msg = format!("偵測到路徑穿越序列 (..)：{p}");
            push_warn(entry, "path_traversal", ArchiveSecuritySeverity::Critical, msg);
        }

        let bytes = p.as_bytes();
        let is_drive_abs =
            bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
        if p.starts_with('/') || p.starts_with('\\') || is_drive_abs {
            let msg = format!("偵測到絕對路徑寫入風險：{p}");
            push_warn(entry, "absolute_path", ArchiveSecuritySeverity::Critical, msg);
        }

        if p.contains('\u{202E}') {
            let msg = format!("偵測到 Unicode RTL 字元偽裝 (U+202E)：{p}");
            push_warn(entry, "rtl_override", ArchiveSecuritySeverity::Critical, msg);
        }

        if !entry.is_dir {
            let lower_name = entry.name.to_ascii_lowercase();
            let parts: Vec<&str> = lower_name.split('.').collect();
            if parts.len() >= 2 {
                let last_ext = *parts.last().unwrap_or(&"");
                let is_exec = EXEC_EXTS.contains(&last_ext);
                let is_script = SCRIPT_EXTS.contains(&last_ext);

                if parts.len() >= 3 && (is_exec || is_script) {
                    let prev_ext = parts[parts.len() - 2];
                    if DECOY_EXTS.contains(&prev_ext) {
                        let msg = format!(
                            "偵測到雙重副檔名偽裝（.{prev_ext}.{last_ext}）：{}",
                            entry.name
                        );
                        push_warn(
                            entry,
                            "double_extension",
                            ArchiveSecuritySeverity::Critical,
                            msg,
                        );
                    }
                }

                if is_exec {
                    let msg = format!("內含可執行檔 (.{last_ext})：{}", entry.name);
                    push_warn(
                        entry,
                        "executable_payload",
                        ArchiveSecuritySeverity::Warning,
                        msg,
                    );
                } else if is_script {
                    let msg = format!("內含可執行腳本 (.{last_ext})：{}", entry.name);
                    push_warn(
                        entry,
                        "script_payload",
                        ArchiveSecuritySeverity::Warning,
                        msg,
                    );
                }
            }
        }

        if entry.encrypted {
            let msg = format!("檔案已加密（無法預先掃描內容）：{}", entry.path);
            push_warn(
                entry,
                "encrypted_entries",
                ArchiveSecuritySeverity::Warning,
                msg,
            );
        }
    }

    let risk_level = if has_critical {
        "danger".to_string()
    } else if has_warning {
        "caution".to_string()
    } else {
        "safe".to_string()
    };

    (warnings, risk_level)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_minimal_zip_with_entries(names: &[&str]) -> Vec<u8> {
        let mut cd = Vec::new();
        for name in names {
            let nb = name.as_bytes();
            let mut rec = Vec::new();
            rec.extend_from_slice(b"PK\x01\x02"); // sig
            rec.extend_from_slice(&20u16.to_le_bytes()); // version made
            rec.extend_from_slice(&20u16.to_le_bytes()); // version needed
            rec.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
            rec.extend_from_slice(&0u16.to_le_bytes()); // compression
            rec.extend_from_slice(&0u16.to_le_bytes()); // mod time
            rec.extend_from_slice(&0u16.to_le_bytes()); // mod date
            rec.extend_from_slice(&0x12345678u32.to_le_bytes()); // crc32
            rec.extend_from_slice(&100u32.to_le_bytes()); // comp size
            rec.extend_from_slice(&200u32.to_le_bytes()); // uncomp size
            rec.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            rec.extend_from_slice(&0u16.to_le_bytes()); // extra len
            rec.extend_from_slice(&0u16.to_le_bytes()); // comment len
            rec.extend_from_slice(&0u16.to_le_bytes()); // disk start
            rec.extend_from_slice(&0u16.to_le_bytes()); // internal attr
            rec.extend_from_slice(&0u32.to_le_bytes()); // external attr
            rec.extend_from_slice(&0u32.to_le_bytes()); // local header offset
            rec.extend_from_slice(nb);
            cd.extend_from_slice(&rec);
        }

        let cd_offset = 32u32;
        let mut zip = vec![0u8; cd_offset as usize];
        let cd_size = cd.len() as u32;
        zip.extend_from_slice(&cd);

        let count = names.len() as u16;
        zip.extend_from_slice(b"PK\x05\x06");
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&count.to_le_bytes());
        zip.extend_from_slice(&count.to_le_bytes());
        zip.extend_from_slice(&cd_size.to_le_bytes());
        zip.extend_from_slice(&cd_offset.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip
    }

    #[test]
    fn test_local_zip_preview_and_security_warnings() {
        let tmp = std::env::temp_dir().join(format!("fluxget_arch_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let zip_path = tmp.join("sample.zip");
        let bytes = build_minimal_zip_with_entries(&[
            "docs/readme.txt",
            "invoice.pdf.exe",
            "../../evil.bat",
            "spoof\u{202E}gpj.exe",
        ]);
        std::fs::write(&zip_path, &bytes).unwrap();

        let res = preview_local_archive(&zip_path).unwrap();
        assert_eq!(res.archive_type, "zip");
        assert_eq!(res.total_entries, 4);
        assert_eq!(res.risk_level, "danger");
        assert!(res.warnings.iter().any(|w| w.code == "double_extension"));
        assert!(res.warnings.iter().any(|w| w.code == "path_traversal"));
        assert!(res.warnings.iter().any(|w| w.code == "rtl_override"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn test_remote_zip_range_eocd_preview() -> Result<()> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let zip_bytes = build_minimal_zip_with_entries(&["folder/data.csv", "run.ps1"]);
        let total = zip_bytes.len();
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();

        let server = tokio::spawn(async move {
            for _ in 0..3 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let range_hdr = req
                    .lines()
                    .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                    .unwrap_or("");
                let (s, e) = if let Some((_, spec)) = range_hdr.split_once("bytes=") {
                    let (a, b) = spec.trim().split_once('-').unwrap_or(("0", "0"));
                    let s = a.parse::<usize>().unwrap_or(0);
                    let e = b.parse::<usize>().unwrap_or(total - 1).min(total - 1);
                    (s, e)
                } else {
                    (0, total - 1)
                };
                let slice = &zip_bytes[s..=e];
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {s}-{e}/{total}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                    slice.len()
                );
                let _ = sock.write_all(head.as_bytes()).await;
                let _ = sock.write_all(slice).await;
            }
        });

        let client = reqwest::Client::new();
        let res = preview_remote_zip(
            &client,
            &format!("http://127.0.0.1:{port}/bundle.zip"),
            &HashMap::new(),
        )
        .await?;
        let _ = server.await;
        assert_eq!(res.preview_mode, "remote_range_eocd");
        assert_eq!(res.total_entries, 2);
        assert_eq!(res.risk_level, "caution");
        assert!(res.warnings.iter().any(|w| w.code == "script_payload"));
        Ok(())
    }
}
