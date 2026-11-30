use crate::models::PlatformInfo;
use std::path::{Path, PathBuf};

/// Sanitizes any remote filename so it is 100% legal on Windows 10 & Windows 11 NTFS/FAT32/exFAT.
pub fn sanitize_windows_filename(raw: &str) -> String {
    let trimmed = raw.trim();
    let mut cleaned = String::with_capacity(trimmed.len().max(12));
    for ch in trimmed.chars() {
        if matches!(
            ch,
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
        ) || (ch as u32) < 32
        {
            cleaned.push('_');
        } else {
            cleaned.push(ch);
        }
    }

    // Windows forbids trailing dots and spaces on filenames
    let cleaned = cleaned.trim_end_matches(['.', ' ']).trim().to_string();
    if cleaned.is_empty() {
        return "download.bin".to_string();
    }

    // Guard against Windows reserved device names (CON, PRN, AUX, NUL, COM1..9, LPT1..9)
    let (stem, ext_opt) = match cleaned.split_once('.') {
        Some((s, e)) => (s, Some(e)),
        None => (cleaned.as_str(), None),
    };
    let upper = stem.to_ascii_uppercase();
    let is_reserved = matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );

    let safe_name = if is_reserved {
        match ext_opt {
            Some(ext) => format!("_{stem}.{ext}"),
            None => format!("_{stem}"),
        }
    } else {
        cleaned
    };

    // Keep filename under 200 UTF-8 bytes so full Windows paths stay well within MAX_PATH
    if safe_name.len() > 200 {
        let ext = safe_name.rsplit('.').next().unwrap_or("bin");
        let prefix_chars: String = safe_name.chars().take(120).collect();
        format!("{prefix_chars}.{ext}")
    } else {
        safe_name
    }
}

pub fn default_download_dir() -> PathBuf {
    if let Some(dl) = dirs::download_dir() {
        return dl.join("FluxGet");
    }
    if let Some(home) = dirs::home_dir() {
        return home.join("Downloads").join("FluxGet");
    }
    std::env::temp_dir().join("FluxGet")
}

pub fn default_app_data_dir() -> PathBuf {
    if let Some(data) = dirs::data_local_dir() {
        return data.join("FluxGet");
    }
    std::env::temp_dir().join("FluxGetData")
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    };

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_reg_sz(hkey: windows_sys::Win32::System::Registry::HKEY, subkey: &str, value: &str) -> Option<String> {
        let sub_w = to_wide_null(subkey);
        let val_w = to_wide_null(value);
        let mut buf = [0u16; 512];
        let mut byte_len = (buf.len() * 2) as u32;
        let status = unsafe {
            RegGetValueW(
                hkey,
                sub_w.as_ptr(),
                val_w.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut c_void,
                &mut byte_len,
            )
        };
        if status == 0 && byte_len >= 2 {
            let u16_len = (byte_len as usize / 2).saturating_sub(1);
            let s = String::from_utf16_lossy(&buf[..u16_len]);
            let trimmed = s.trim_end_matches('\0').trim().to_string();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
        None
    }

    fn read_reg_dword(hkey: windows_sys::Win32::System::Registry::HKEY, subkey: &str, value: &str) -> Option<u32> {
        let sub_w = to_wide_null(subkey);
        let val_w = to_wide_null(value);
        let mut data: u32 = 0;
        let mut byte_len = std::mem::size_of::<u32>() as u32;
        let status = unsafe {
            RegGetValueW(
                hkey,
                sub_w.as_ptr(),
                val_w.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                &mut data as *mut u32 as *mut c_void,
                &mut byte_len,
            )
        };
        if status == 0 {
            Some(data)
        } else {
            None
        }
    }

    pub fn detect_windows_build() -> u32 {
        read_reg_sz(
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
            "CurrentBuildNumber",
        )
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(19045)
    }

    pub fn detect_system_proxy() -> Option<String> {
        for var in ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy"] {
            if let Ok(val) = std::env::var(var) {
                if !val.trim().is_empty() {
                    return Some(val);
                }
            }
        }
        let internet_settings = "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings";
        let enabled = read_reg_dword(HKEY_CURRENT_USER, internet_settings, "ProxyEnable").unwrap_or(0);
        if enabled == 0 {
            return None;
        }
        let raw_proxy = read_reg_sz(HKEY_CURRENT_USER, internet_settings, "ProxyServer")?;
        // Handle formats like "127.0.0.1:7890" or "http=127.0.0.1:7890;https=127.0.0.1:7890"
        if raw_proxy.contains('=') {
            for part in raw_proxy.split(';') {
                if let Some((scheme, addr)) = part.split_once('=') {
                    if scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http") {
                        if addr.starts_with("http://") || addr.starts_with("https://") {
                            return Some(addr.to_string());
                        }
                        return Some(format!("http://{addr}"));
                    }
                }
            }
            None
        } else if raw_proxy.starts_with("http://")
            || raw_proxy.starts_with("https://")
            || raw_proxy.starts_with("socks5://")
        {
            Some(raw_proxy)
        } else {
            Some(format!("http://{raw_proxy}"))
        }
    }

    pub fn detect_platform_info(bridge_port: u16) -> PlatformInfo {
        let build = detect_windows_build();
        let is_win11 = build >= 22000;
        let is_win10 = !is_win11;
        PlatformInfo {
            os_family: "windows".to_string(),
            os_display: if is_win11 {
                format!("Windows 11 (Build {build})")
            } else {
                format!("Windows 10 相容模式 (Build {build})")
            },
            os_build: build,
            is_windows_11: is_win11,
            is_windows_10: is_win10,
            backdrop_strategy: if is_win11 {
                "Windows 11 原生 Mica 雲母材質 + Snap Layouts".to_string()
            } else {
                "Windows 10 高幀率純色 Fluent 表面 (防拖曳卡頓降級)".to_string()
            },
            sparse_io_strategy: "Win32 FSCTL_SET_SPARSE + OVERLAPPED seek_write (256KB Buffer)"
                .to_string(),
            system_proxy: detect_system_proxy(),
            bridge_port,
            http3_supported: crate::network_routing::HTTP3_COMPILED,
        }
    }

    const ES_CONTINUOUS: u32 = 0x8000_0000;
    const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(esFlags: u32) -> u32;
        fn GetDiskFreeSpaceExW(
            lpDirectoryName: *const u16,
            lpFreeBytesAvailableToCaller: *mut u64,
            lpTotalNumberOfBytes: *mut u64,
            lpTotalNumberOfFreeBytes: *mut u64,
        ) -> i32;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHQueryUserNotificationState(pquns: *mut i32) -> i32;
    }

    /// Returns `true` when Windows reports fullscreen D3D game, presentation mode, or busy state (#11).
    pub fn is_fullscreen_or_game_active() -> bool {
        let mut state: i32 = 0;
        let hr = unsafe { SHQueryUserNotificationState(&mut state) };
        hr == 0 && matches!(state, 2 | 3 | 4)
    }

    /// Prevents Windows from entering sleep while downloads are active (#14 Wake Lock).
    pub fn set_prevent_sleep(prevent: bool) {
        unsafe {
            if prevent {
                SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
            } else {
                SetThreadExecutionState(ES_CONTINUOUS);
            }
        }
    }

    /// Returns available free bytes on the volume hosting `dir` via Win32 `GetDiskFreeSpaceExW` (#08).
    pub fn get_available_disk_space(dir: &std::path::Path) -> Option<u64> {
        let mut probe_path = dir.to_path_buf();
        while !probe_path.exists() {
            if let Some(parent) = probe_path.parent() {
                probe_path = parent.to_path_buf();
            } else {
                break;
            }
        }
        let path_str = probe_path.to_string_lossy();
        let wide = to_wide_null(&path_str);
        let mut free_to_caller: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free_to_caller,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if ok != 0 {
            Some(free_to_caller)
        } else {
            None
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::*;

    pub fn detect_system_proxy() -> Option<String> {
        for var in ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY"] {
            if let Ok(val) = std::env::var(var) {
                if !val.trim().is_empty() {
                    return Some(val);
                }
            }
        }
        None
    }

    pub fn detect_platform_info(bridge_port: u16) -> PlatformInfo {
        PlatformInfo {
            os_family: std::env::consts::OS.to_string(),
            os_display: format!("Windows 11 / 10 引擎核心 (目前執行於 {})", std::env::consts::OS),
            os_build: 26100,
            is_windows_11: true,
            is_windows_10: false,
            backdrop_strategy: "Windows 11 Mica / Windows 10 Fluent 自動適配就緒".to_string(),
            sparse_io_strategy: "Zero-Merge Sparse Direct Offset Write (256KB Buffer)".to_string(),
            system_proxy: detect_system_proxy(),
            bridge_port,
            http3_supported: crate::network_routing::HTTP3_COMPILED,
        }
    }

    pub fn set_prevent_sleep(_prevent: bool) {}

    pub fn get_available_disk_space(_dir: &std::path::Path) -> Option<u64> {
        None
    }

    pub fn is_fullscreen_or_game_active() -> bool {
        false
    }
}

pub use imp::{
    detect_platform_info, detect_system_proxy, get_available_disk_space,
    is_fullscreen_or_game_active, set_prevent_sleep,
};

/// RAII Wake Lock guard (#06): holds Windows `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)`
/// while active tasks > 0 and releases automatically on drop; safe no-op on non-Windows.
#[derive(Debug, Default)]
pub struct WakeLockGuard {
    active: bool,
}

impl WakeLockGuard {
    pub fn acquire() -> Self {
        set_prevent_sleep(true);
        Self { active: true }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn release(&mut self) {
        if self.active {
            set_prevent_sleep(false);
            self.active = false;
        }
    }
}

impl Drop for WakeLockGuard {
    fn drop(&mut self) {
        self.release();
    }
}

/// Opens a file or folder with the OS default application using native detached launching,
/// avoiding command-line URL escaping bugs on CJK, spaces, or special characters.
pub fn open_path_native(path: &std::path::Path) -> anyhow::Result<()> {
    open::that_detached(path)
        .map_err(|e| anyhow::anyhow!("無法使用系統預設程式開啟檔案 {}: {e}", path.display()))
}

/// Returns current local hour (0..=23) without requiring external timezone crates.
pub fn current_local_hour() -> u8 {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        let mut st = SYSTEMTIME {
            wYear: 0,
            wMonth: 0,
            wDayOfWeek: 0,
            wDay: 0,
            wHour: 0,
            wMinute: 0,
            wSecond: 0,
            wMilliseconds: 0,
        };
        unsafe {
            GetLocalTime(&mut st);
        }
        return (st.wHour % 24) as u8;
    }
    #[cfg(not(target_os = "windows"))]
    {
        0
    }
}

const DPAPI_PREFIX: &str = "dpapi:v1:";

/// Encrypts a sensitive credential using Windows DPAPI (CurrentUser scope).
/// Empty strings are left empty; non-Windows targets pass through cleanly.
pub fn dpapi_protect_string(plain: &str) -> String {
    if plain.is_empty() || plain.starts_with(DPAPI_PREFIX) {
        return plain.to_string();
    }
    #[cfg(target_os = "windows")]
    {
        use base64::engine::general_purpose::STANDARD as BASE64;
        use base64::Engine as _;
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Cryptography::{
            CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        };

        let mut in_bytes = plain.as_bytes().to_vec();
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: in_bytes.len() as u32,
            pbData: in_bytes.as_mut_ptr(),
        };
        let mut out_blob = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &in_blob,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok != 0 && !out_blob.pbData.is_null() {
            let cipher = unsafe {
                std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec()
            };
            unsafe {
                LocalFree(out_blob.pbData as _);
            }
            return format!("{DPAPI_PREFIX}{}", BASE64.encode(&cipher));
        }
    }
    plain.to_string()
}

/// Decrypts a DPAPI-protected credential, transparently passing through legacy plaintext values.
pub fn dpapi_unprotect_string(stored: &str) -> String {
    if !stored.starts_with(DPAPI_PREFIX) {
        return stored.to_string();
    }
    #[cfg(target_os = "windows")]
    {
        use base64::engine::general_purpose::STANDARD as BASE64;
        use base64::Engine as _;
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Cryptography::{
            CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        };

        let b64 = &stored[DPAPI_PREFIX.len()..];
        if let Ok(mut cipher) = BASE64.decode(b64) {
            let in_blob = CRYPT_INTEGER_BLOB {
                cbData: cipher.len() as u32,
                pbData: cipher.as_mut_ptr(),
            };
            let mut out_blob = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: std::ptr::null_mut(),
            };
            let ok = unsafe {
                CryptUnprotectData(
                    &in_blob,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out_blob,
                )
            };
            if ok != 0 && !out_blob.pbData.is_null() {
                let plain_bytes = unsafe {
                    std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec()
                };
                unsafe {
                    LocalFree(out_blob.pbData as _);
                }
                if let Ok(text) = String::from_utf8(plain_bytes) {
                    return text;
                }
            }
        }
    }
    String::new()
}

/// Extracts `\\server\share` from a Windows UNC path for `WNetAddConnection2W`.
fn extract_unc_share_root(dest_dir: &str) -> Option<String> {
    let trimmed = dest_dir.trim();
    if !trimmed.starts_with("\\\\") {
        return None;
    }
    let mut parts = trimmed
        .trim_start_matches('\\')
        .split(['\\', '/'])
        .filter(|s| !s.is_empty());
    let server = parts.next()?;
    let share = parts.next()?;
    Some(format!("\\\\{server}\\{share}"))
}

fn sanitize_backup_filename(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download.bin");
    let cleaned: String = base
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if (c as u32) < 32 => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        "download.bin".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn ensure_smb_mounted(dest_dir: &str, username: &str, password: &str) -> anyhow::Result<()> {
    let dest_trimmed = dest_dir.trim();
    if dest_trimmed.is_empty() {
        anyhow::bail!("SMB 目標路徑不可為空");
    }

    #[cfg(target_os = "windows")]
    if (!username.is_empty() || !password.is_empty()) && dest_trimmed.starts_with("\\\\") {
        if let Some(share_root) = extract_unc_share_root(dest_trimmed) {
            use windows_sys::Win32::NetworkManagement::WNet::{
                WNetAddConnection2W, NETRESOURCEW, RESOURCETYPE_DISK,
            };

            let mut remote_w: Vec<u16> = share_root.encode_utf16().chain(Some(0)).collect();
            let user_w: Vec<u16> = username.encode_utf16().chain(Some(0)).collect();
            let pass_w: Vec<u16> = password.encode_utf16().chain(Some(0)).collect();

            let net_res = NETRESOURCEW {
                dwScope: 0,
                dwType: RESOURCETYPE_DISK,
                dwDisplayType: 0,
                dwUsage: 0,
                lpLocalName: std::ptr::null_mut(),
                lpRemoteName: remote_w.as_mut_ptr(),
                lpComment: std::ptr::null_mut(),
                lpProvider: std::ptr::null_mut(),
            };

            let user_ptr = if username.is_empty() {
                std::ptr::null()
            } else {
                user_w.as_ptr()
            };
            let pass_ptr = if password.is_empty() {
                std::ptr::null()
            } else {
                pass_w.as_ptr()
            };

            let rc = unsafe { WNetAddConnection2W(&net_res, pass_ptr, user_ptr, 0) };
            // 0 = NO_ERROR, 1219 = ERROR_SESSION_CREDENTIAL_CONFLICT (already connected),
            // 85 = ERROR_ALREADY_ASSIGNED, 2402 = ERROR_DEVICE_IN_USE
            if rc != 0 && rc != 1219 && rc != 85 && rc != 2402 {
                anyhow::bail!("SMB 掛載失敗 ({share_root}, Windows 錯誤碼 {rc})");
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (username, password);
    }

    Ok(())
}

/// Copies a completed local file to an SMB UNC share (`\\server\share\dir`) or mapped drive (`Z:\dir`).
/// On Windows, when `username` or `password` is provided for a UNC path, mounts the share via `WNetAddConnection2W`.
pub fn copy_file_to_smb(
    local_path: &Path,
    dest_dir: &str,
    filename: &str,
    username: &str,
    password: &str,
) -> anyhow::Result<PathBuf> {
    if !local_path.exists() {
        anyhow::bail!("本機檔案不存在：{}", local_path.display());
    }
    ensure_smb_mounted(dest_dir, username, password)?;

    let dest_path = Path::new(dest_dir.trim());
    std::fs::create_dir_all(dest_path)?;
    let safe_name = sanitize_backup_filename(filename);
    let dest_file = dest_path.join(safe_name);
    std::fs::copy(local_path, &dest_file)?;
    Ok(dest_file)
}

/// Lists immediate subdirectories of a local or SMB directory (`\\server\share\dir` or `Z:\dir`).
pub fn list_dir_subdirs(
    dir_path: &str,
    username: &str,
    password: &str,
) -> anyhow::Result<Vec<(String, String)>> {
    ensure_smb_mounted(dir_path, username, password)?;
    let p = Path::new(dir_path.trim());
    if !p.exists() {
        anyhow::bail!("找不到目錄：{}", p.display());
    }
    let mut dirs = Vec::new();
    for entry in std::fs::read_dir(p)? {
        let Ok(entry) = entry else { continue };
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            let full = entry.path().to_string_lossy().to_string();
            dirs.push((name, full));
        }
    }
    dirs.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
    Ok(dirs)
}

/// Recursively collects `(local_file_path, relative_slash_path, file_size)` items from files or directories
/// for batch cloud upload while preserving folder hierarchy.
pub fn collect_local_upload_items(paths: &[String]) -> anyhow::Result<Vec<(PathBuf, String, u64)>> {
    fn walk_dir(
        dir: &Path,
        prefix: &str,
        out: &mut Vec<(PathBuf, String, u64)>,
    ) -> anyhow::Result<()> {
        let mut entries: Vec<_> = std::fs::read_dir(dir)?
            .filter_map(|e| e.ok())
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let meta = entry.metadata()?;
            if meta.is_dir() {
                walk_dir(&p, &rel, out)?;
            } else if meta.is_file() {
                out.push((p, rel, meta.len()));
            }
        }
        Ok(())
    }

    let mut out = Vec::new();
    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = Path::new(trimmed);
        if !p.exists() {
            anyhow::bail!("找不到本機路徑：{}", p.display());
        }
        let base_name = p
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or("upload");
        let meta = std::fs::metadata(p)?;
        if meta.is_dir() {
            walk_dir(p, base_name, &mut out)?;
        } else if meta.is_file() {
            out.push((p.to_path_buf(), base_name.to_string(), meta.len()));
        }
    }
    Ok(out)
}

pub fn read_file_as_base64(path: &Path) -> anyhow::Result<String> {
    use base64::Engine as _;
    let bytes = std::fs::read(path)
        .map_err(|e| anyhow::anyhow!("無法讀取本機檔案 ({})：{e}", path.display()))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

#[derive(Debug, Clone)]
pub struct DefenderScanOutcome {
    pub status: String, // "clean" | "threat" | "skipped" | "error"
    pub note: String,
}

pub fn is_defender_scannable_filename(filename: &str) -> bool {
    let ext = filename
        .trim()
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "exe"
            | "msi"
            | "msix"
            | "appx"
            | "bat"
            | "cmd"
            | "ps1"
            | "vbs"
            | "js"
            | "dll"
            | "zip"
            | "7z"
            | "rar"
            | "tar"
            | "gz"
            | "tgz"
            | "iso"
            | "img"
            | "wim"
    )
}

pub fn build_motw_zone_content(source_url: &str) -> String {
    let clean_url: String = source_url
        .chars()
        .filter(|&c| c != '\r' && c != '\n')
        .collect();
    let host_url = url::Url::parse(clean_url.trim())
        .ok()
        .and_then(|u| {
            let scheme = u.scheme();
            let host = u.host_str()?;
            Some(match u.port() {
                Some(p) => format!("{scheme}://{host}:{p}/"),
                None => format!("{scheme}://{host}/"),
            })
        })
        .unwrap_or_else(|| clean_url.clone());

    format!(
        "[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl={}\r\nHostUrl={}\r\n",
        clean_url.trim(),
        host_url
    )
}

/// Applies NTFS Mark of the Web (`:Zone.Identifier` ADS) on Windows (#12).
/// Returns `Ok(false)` cleanly on non-Windows or unsupported filesystems.
pub fn apply_motw_zone_identifier(file_path: &Path, source_url: &str) -> anyhow::Result<bool> {
    #[cfg(target_os = "windows")]
    {
        use std::ffi::OsString;
        use std::io::Write;
        if !file_path.exists() {
            return Ok(false);
        }
        let mut ads_os: OsString = file_path.as_os_str().to_os_string();
        ads_os.push(":Zone.Identifier");
        let ads_path = PathBuf::from(ads_os);
        let content = build_motw_zone_content(source_url);
        let Ok(mut f) = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&ads_path)
        else {
            return Ok(false);
        };
        if f.write_all(content.as_bytes()).is_err() {
            return Ok(false);
        }
        Ok(true)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (file_path, source_url);
        Ok(false)
    }
}

#[cfg(target_os = "windows")]
fn find_mpcmdrun_exe() -> Option<PathBuf> {
    if let Ok(pf) = std::env::var("ProgramFiles") {
        let p = PathBuf::from(&pf).join("Windows Defender").join("MpCmdRun.exe");
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(pd) = std::env::var("ProgramData") {
        let platform_dir = PathBuf::from(&pd)
            .join("Microsoft")
            .join("Windows Defender")
            .join("Platform");
        if let Ok(rd) = std::fs::read_dir(&platform_dir) {
            let mut candidates: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path().join("MpCmdRun.exe"))
                .filter(|p| p.is_file())
                .collect();
            candidates.sort();
            if let Some(latest) = candidates.pop() {
                return Some(latest);
            }
        }
    }
    None
}

/// Scans a completed file with Windows Defender (`MpCmdRun.exe -Scan -ScanType 3 -File <path> -DisableRemediation`) (#12).
pub fn scan_file_with_defender(file_path: &Path) -> DefenderScanOutcome {
    if !file_path.exists() {
        return DefenderScanOutcome {
            status: "error".to_string(),
            note: format!("找不到待掃描檔案：{}", file_path.display()),
        };
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let Some(exe) = find_mpcmdrun_exe() else {
            return DefenderScanOutcome {
                status: "skipped".to_string(),
                note: "系統未找到 Windows Defender (MpCmdRun.exe)，已略過掃描".to_string(),
            };
        };

        let mut child = match std::process::Command::new(&exe)
            .args(["-Scan", "-ScanType", "3", "-File"])
            .arg(file_path)
            .arg("-DisableRemediation")
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                return DefenderScanOutcome {
                    status: "error".to_string(),
                    note: format!("無法啟動 Windows Defender 掃描程序：{e}"),
                };
            }
        };

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break Ok(st),
                Ok(None) => {
                    if std::time::Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        break Err("Windows Defender 掃描逾時（超過 60 秒）".to_string());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
                Err(e) => break Err(format!("等候 Defender 掃描結果失敗：{e}")),
            }
        };

        match status {
            Ok(st) => match st.code() {
                Some(0) => DefenderScanOutcome {
                    status: "clean".to_string(),
                    note: "Windows Defender 掃描完成：未發現威脅".to_string(),
                },
                Some(2) => DefenderScanOutcome {
                    status: "threat".to_string(),
                    note: "⚠️ Windows Defender 偵測到潛在威脅！請勿執行該檔案".to_string(),
                },
                code => DefenderScanOutcome {
                    status: "error".to_string(),
                    note: format!("Windows Defender 回傳非預期狀態碼 ({code:?})"),
                },
            },
            Err(err_msg) => DefenderScanOutcome {
                status: "error".to_string(),
                note: err_msg,
            },
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        DefenderScanOutcome {
            status: "skipped".to_string(),
            note: "僅支援於 Windows 系統執行 Windows Defender 掃描".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wake_lock_guard_lifecycle() {
        let mut guard = WakeLockGuard::acquire();
        assert!(guard.is_active());
        guard.release();
        assert!(!guard.is_active());
        drop(guard);
    }

    #[test]
    fn test_motw_zone_content_and_defender_ext_filter() {
        let content = build_motw_zone_content("https://dl.example.com/app/setup.exe?a=1\r\nEvil=1");
        assert!(content.contains("[ZoneTransfer]\r\nZoneId=3\r\n"));
        assert!(content.contains("HostUrl=https://dl.example.com/\r\n"));
        assert!(!content.contains("\nEvil=1"));

        assert!(is_defender_scannable_filename("installer.EXE"));
        assert!(is_defender_scannable_filename("bundle.tar.gz"));
        assert!(!is_defender_scannable_filename("document.pdf"));
        assert!(!is_fullscreen_or_game_active());
    }
}
