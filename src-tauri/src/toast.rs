use fluxget_core::DownloadEngine;

#[cfg(target_os = "windows")]
const APP_USER_MODEL_ID: &str = "com.fluxget.app";

/// Registers the `fluxget://` custom URI protocol handler and AUMID under HKCU
/// (no administrator privileges required) so interactive Toast buttons can launch actions.
pub fn register_fluxget_protocol_handler() {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let exe_str = exe.to_string_lossy().to_string();
        let cmd_val = format!("\"{exe_str}\" \"%1\"");
        let aumid_key = format!(r"HKCU\Software\Classes\AppUserModelId\{APP_USER_MODEL_ID}");

        let steps: Vec<Vec<&str>> = vec![
            vec!["add", r"HKCU\Software\Classes\fluxget", "/ve", "/d", "URL:FluxGet Protocol", "/f"],
            vec!["add", r"HKCU\Software\Classes\fluxget", "/v", "URL Protocol", "/t", "REG_SZ", "/d", "", "/f"],
            vec!["add", r"HKCU\Software\Classes\fluxget\DefaultIcon", "/ve", "/d", &exe_str, "/f"],
            vec!["add", r"HKCU\Software\Classes\fluxget\shell\open\command", "/ve", "/d", &cmd_val, "/f"],
            vec!["add", &aumid_key, "/v", "DisplayName", "/t", "REG_SZ", "/d", "FluxGet 極流下載器", "/f"],
            vec!["add", &aumid_key, "/v", "IconUri", "/t", "REG_SZ", "/d", &exe_str, "/f"],
        ];

        for args in steps {
            let _ = std::process::Command::new("reg")
                .args(&args)
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        }
    }
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((hi << 4) | lo) as u8);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Parses `fluxget://toast?action=open|reveal&taskId=<id>` into `(action, task_id)`.
pub fn parse_toast_uri(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim().trim_matches('"');
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("fluxget://toast") {
        return None;
    }
    let query = trimmed.split_once('?')?.1.trim_end_matches('/');
    let mut action: Option<String> = None;
    let mut task_id: Option<String> = None;

    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = percent_decode(v.trim());
        if val.is_empty() {
            continue;
        }
        if key == "action" {
            action = Some(val.to_ascii_lowercase());
        } else if key == "taskid" || key == "task_id" {
            task_id = Some(val);
        }
    }

    match (action, task_id) {
        (Some(act), Some(id)) if act == "open" || act == "reveal" => Some((act, id)),
        _ => None,
    }
}

/// Parses `fluxget://model-hub?url=<encoded_url>` into the target URL.
pub fn parse_model_hub_uri(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"');
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("fluxget://model-hub") {
        return None;
    }
    let query = trimmed.split_once('?')?.1.trim_end_matches('/');
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if k.trim().eq_ignore_ascii_case("url") {
            let decoded = percent_decode(v.trim());
            if !decoded.is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

/// Executes a `fluxget://toast?...` URI action if valid, returning true when handled.
pub fn handle_protocol_uri(engine: &DownloadEngine, raw_uri: &str) -> bool {
    let Some((action, task_id)) = parse_toast_uri(raw_uri) else {
        return false;
    };

    let res = match action.as_str() {
        "open" => crate::commands::open_task_file_by_id(engine, &task_id),
        "reveal" => crate::commands::reveal_task_in_folder_by_id(engine, &task_id),
        _ => return false,
    };

    if let Err(err) = res {
        tracing::warn!("處理 Toast URI 動作失敗 ({action} / {task_id}): {err}");
    }
    true
}

#[cfg(target_os = "windows")]
fn escape_xml(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\r' | '\n' | '\0' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

/// Dispatches an interactive Windows 10/11 Toast notification with "Open File" and
/// "Open Folder" protocol action buttons. Safe no-op on non-Windows hosts.
pub fn dispatch_completed_toast(task_id: String, filename: String, save_dir: String) {
    #[cfg(target_os = "windows")]
    {
        tokio::task::spawn_blocking(move || {
            use base64::engine::general_purpose::STANDARD as BASE64;
            use base64::Engine as _;
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;

            let safe_name = escape_xml(&filename);
            let safe_dir = escape_xml(&save_dir);
            let safe_id = escape_xml(&task_id);

            let open_uri = format!("fluxget://toast?action=open&amp;taskId={safe_id}");
            let reveal_uri = format!("fluxget://toast?action=reveal&amp;taskId={safe_id}");

            let toast_xml = format!(
                "<toast activationType=\"foreground\">\
                   <visual>\
                     <binding template=\"ToastGeneric\">\
                       <text>FluxGet 下載完成</text>\
                       <text>{safe_name}</text>\
                       <text placement=\"attribution\">{safe_dir}</text>\
                     </binding>\
                   </visual>\
                   <actions>\
                     <action content=\"開啟檔案\" activationType=\"protocol\" arguments=\"{open_uri}\" />\
                     <action content=\"開啟資料夾\" activationType=\"protocol\" arguments=\"{reveal_uri}\" />\
                   </actions>\
                 </toast>"
            );

            let xml_b64 = BASE64.encode(toast_xml.as_bytes());
            let ps_script = format!(
                "$ErrorActionPreference='Stop';\
                 [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null;\
                 [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null;\
                 $xmlStr = [System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String('{xml_b64}'));\
                 $doc = New-Object Windows.Data.Xml.Dom.XmlDocument;\
                 $doc.LoadXml($xmlStr);\
                 $toast = [Windows.UI.Notifications.ToastNotification]::new($doc);\
                 try {{\
                   [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{APP_USER_MODEL_ID}').Show($toast);\
                 }} catch {{\
                   [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}}\\WindowsPowerShell\\v1.0\\powershell.exe').Show($toast);\
                 }}"
            );

            let utf16_le: Vec<u8> = ps_script
                .encode_utf16()
                .flat_map(|u| u.to_le_bytes())
                .collect();
            let encoded_cmd = BASE64.encode(&utf16_le);

            let _ = std::process::Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-EncodedCommand",
                    encoded_cmd.as_str(),
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        });
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (task_id, filename, save_dir);
    }
}
