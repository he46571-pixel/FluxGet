use anyhow::{Context, Result};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedCommandRequest {
    pub kind: String, // "curl" | "powershell"
    pub url: String,
    pub method: String,
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub cookie: Option<String>,
    #[serde(default)]
    pub referer: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub insecure_tls: bool,
}

/// Pure-Rust lexical parser for `curl` / `curl.exe` and PowerShell `Invoke-WebRequest` (`iwr` / `irm`).
/// Never spawns any shell or external process.
pub fn parse_curl_or_iwr(raw: &str) -> Result<ParsedCommandRequest> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        anyhow::bail!("請輸入 cURL 或 Invoke-WebRequest 指令");
    }

    let is_ps = detect_powershell_command(trimmed);
    if is_ps {
        parse_powershell_iwr(trimmed)
    } else {
        parse_curl_command(trimmed)
    }
}

fn detect_powershell_command(raw: &str) -> bool {
    let first_word = raw
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(['"', '\''])
        .to_ascii_lowercase();
    if matches!(
        first_word.as_str(),
        "invoke-webrequest" | "iwr" | "invoke-restmethod" | "irm"
    ) {
        return true;
    }
    if matches!(first_word.as_str(), "curl" | "curl.exe") {
        // Windows PowerShell aliases `curl` to `Invoke-WebRequest` when `-Uri` or `-Headers @{` is used
        let lower = raw.to_ascii_lowercase();
        return lower.contains("-uri ") || lower.contains("-headers @{") || lower.contains("`\n");
    }
    false
}

fn tokenize_curl(raw: &str) -> Result<Vec<String>> {
    let chars: Vec<char> = raw.chars().collect();
    let len = chars.len();
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut i = 0usize;

    #[derive(Copy, Clone, Eq, PartialEq)]
    enum Quote {
        None,
        Single,
        Double,
        CmdCaretDouble,
        AnsiC,
    }
    let mut quote = Quote::None;

    while i < len {
        let ch = chars[i];
        match quote {
            Quote::None => {
                // Line continuation: `\` + newline or `^` + newline
                if ch == '\\' || ch == '^' {
                    if i + 1 < len && chars[i + 1] == '\n' {
                        i += 2;
                        continue;
                    }
                    if i + 2 < len && chars[i + 1] == '\r' && chars[i + 2] == '\n' {
                        i += 3;
                        continue;
                    }
                }
                // `^"` cmd.exe caret-quoted string
                if ch == '^' && i + 1 < len && chars[i + 1] == '"' {
                    quote = Quote::CmdCaretDouble;
                    in_token = true;
                    i += 2;
                    continue;
                }
                // `^` cmd.exe escape inside unquoted region
                if ch == '^' {
                    if i + 1 < len {
                        cur.push(chars[i + 1]);
                        in_token = true;
                        i += 2;
                        continue;
                    }
                    i += 1;
                    continue;
                }
                if ch == '\\' {
                    if i + 1 < len {
                        cur.push(chars[i + 1]);
                        in_token = true;
                        i += 2;
                        continue;
                    }
                    i += 1;
                    continue;
                }
                if ch.is_ascii_whitespace() {
                    if in_token {
                        tokens.push(std::mem::take(&mut cur));
                        in_token = false;
                    }
                    i += 1;
                    continue;
                }
                if ch == '$' && i + 1 < len && chars[i + 1] == '\'' {
                    quote = Quote::AnsiC;
                    in_token = true;
                    i += 2;
                    continue;
                }
                if ch == '\'' {
                    quote = Quote::Single;
                    in_token = true;
                    i += 1;
                    continue;
                }
                if ch == '"' {
                    quote = Quote::Double;
                    in_token = true;
                    i += 1;
                    continue;
                }
                cur.push(ch);
                in_token = true;
                i += 1;
            }
            Quote::Single => {
                if ch == '\'' {
                    quote = Quote::None;
                } else {
                    cur.push(ch);
                }
                i += 1;
            }
            Quote::Double => {
                if ch == '"' {
                    quote = Quote::None;
                    i += 1;
                } else if ch == '\\' && i + 1 < len {
                    let next = chars[i + 1];
                    match next {
                        '"' | '\\' | '$' | '`' => {
                            cur.push(next);
                            i += 2;
                        }
                        '\n' => {
                            i += 2;
                        }
                        '\r' if i + 2 < len && chars[i + 2] == '\n' => {
                            i += 3;
                        }
                        _ => {
                            cur.push('\\');
                            cur.push(next);
                            i += 2;
                        }
                    }
                } else if ch == '^' && i + 1 < len && chars[i + 1] == '"' {
                    cur.push('"');
                    i += 2;
                } else {
                    cur.push(ch);
                    i += 1;
                }
            }
            Quote::CmdCaretDouble => {
                if ch == '^' && i + 1 < len && chars[i + 1] == '"' {
                    quote = Quote::None;
                    i += 2;
                } else if ch == '^' && i + 1 < len {
                    cur.push(chars[i + 1]);
                    i += 2;
                } else {
                    cur.push(ch);
                    i += 1;
                }
            }
            Quote::AnsiC => {
                if ch == '\'' {
                    quote = Quote::None;
                    i += 1;
                } else if ch == '\\' && i + 1 < len {
                    let next = chars[i + 1];
                    match next {
                        'n' => {
                            cur.push('\n');
                            i += 2;
                        }
                        'r' => {
                            cur.push('\r');
                            i += 2;
                        }
                        't' => {
                            cur.push('\t');
                            i += 2;
                        }
                        '\\' | '\'' | '"' => {
                            cur.push(next);
                            i += 2;
                        }
                        'x' if i + 3 < len => {
                            let hex_s: String = chars[i + 2..i + 4].iter().collect();
                            if let Ok(b) = u8::from_str_radix(&hex_s, 16) {
                                cur.push(b as char);
                                i += 4;
                            } else {
                                cur.push('\\');
                                i += 1;
                            }
                        }
                        _ => {
                            cur.push(next);
                            i += 2;
                        }
                    }
                } else {
                    cur.push(ch);
                    i += 1;
                }
            }
        }
    }

    if quote != Quote::None {
        anyhow::bail!("cURL 指令引號未正確閉合");
    }
    if in_token {
        tokens.push(cur);
    }
    Ok(tokens)
}

fn insert_header(req: &mut ParsedCommandRequest, raw_key: &str, raw_val: &str) {
    let key = raw_key.trim();
    let val = raw_val.trim();
    if key.is_empty() {
        return;
    }
    if key.eq_ignore_ascii_case("cookie") {
        let merged = match &req.cookie {
            Some(prev) if !prev.is_empty() => format!("{prev}; {val}"),
            _ => val.to_string(),
        };
        req.cookie = Some(merged.clone());
        set_header_ci(&mut req.headers, "Cookie", merged);
    } else if key.eq_ignore_ascii_case("referer") {
        req.referer = Some(val.to_string());
        set_header_ci(&mut req.headers, "Referer", val.to_string());
    } else if key.eq_ignore_ascii_case("user-agent") {
        req.user_agent = Some(val.to_string());
        set_header_ci(&mut req.headers, "User-Agent", val.to_string());
    } else {
        set_header_ci(&mut req.headers, key, val.to_string());
    }
}

fn set_header_ci(map: &mut HashMap<String, String>, key: &str, val: String) {
    if let Some(existing_key) = map
        .keys()
        .find(|k| k.eq_ignore_ascii_case(key))
        .cloned()
    {
        map.remove(&existing_key);
    }
    map.insert(key.to_string(), val);
}

fn parse_curl_command(raw: &str) -> Result<ParsedCommandRequest> {
    let tokens = tokenize_curl(raw)?;
    if tokens.is_empty() {
        anyhow::bail!("無法解析空的 cURL 指令");
    }

    let mut req = ParsedCommandRequest {
        kind: "curl".to_string(),
        method: "GET".to_string(),
        ..Default::default()
    };
    let mut explicit_method = false;

    let mut idx = 0usize;
    let first_lower = tokens[0].to_ascii_lowercase();
    if first_lower == "curl" || first_lower == "curl.exe" || first_lower.ends_with("/curl") || first_lower.ends_with("\\curl.exe") {
        idx = 1;
    }

    while idx < tokens.len() {
        let tok = &tokens[idx];

        let take_next = |i: &mut usize| -> Option<String> {
            if *i + 1 < tokens.len() {
                *i += 1;
                Some(tokens[*i].clone())
            } else {
                None
            }
        };

        if let Some(val) = tok.strip_prefix("--url=") {
            req.url = val.to_string();
        } else if tok == "--url" {
            if let Some(v) = take_next(&mut idx) {
                req.url = v;
            }
        } else if let Some(val) = tok.strip_prefix("--request=") {
            req.method = val.to_ascii_uppercase();
            explicit_method = true;
        } else if tok == "-X" || tok == "--request" {
            if let Some(v) = take_next(&mut idx) {
                req.method = v.to_ascii_uppercase();
                explicit_method = true;
            }
        } else if tok.starts_with("-X") && tok.len() > 2 {
            req.method = tok[2..].to_ascii_uppercase();
            explicit_method = true;
        } else if let Some(val) = tok.strip_prefix("--header=") {
            if let Some((k, v)) = val.split_once(':') {
                insert_header(&mut req, k, v);
            }
        } else if tok == "-H" || tok == "--header" {
            if let Some(v) = take_next(&mut idx) {
                if let Some((k, hv)) = v.split_once(':') {
                    insert_header(&mut req, k, hv);
                }
            }
        } else if let Some(val) = tok.strip_prefix("--cookie=") {
            insert_header(&mut req, "Cookie", val);
        } else if tok == "-b" || tok == "--cookie" {
            if let Some(v) = take_next(&mut idx) {
                insert_header(&mut req, "Cookie", &v);
            }
        } else if let Some(val) = tok.strip_prefix("--user-agent=") {
            insert_header(&mut req, "User-Agent", val);
        } else if tok == "-A" || tok == "--user-agent" {
            if let Some(v) = take_next(&mut idx) {
                insert_header(&mut req, "User-Agent", &v);
            }
        } else if let Some(val) = tok.strip_prefix("--referer=") {
            insert_header(&mut req, "Referer", val);
        } else if tok == "-e" || tok == "--referer" {
            if let Some(v) = take_next(&mut idx) {
                insert_header(&mut req, "Referer", &v);
            }
        } else if let Some(val) = tok.strip_prefix("--user=") {
            let encoded = BASE64.encode(val.as_bytes());
            insert_header(&mut req, "Authorization", &format!("Basic {encoded}"));
        } else if tok == "-u" || tok == "--user" {
            if let Some(v) = take_next(&mut idx) {
                let encoded = BASE64.encode(v.as_bytes());
                insert_header(&mut req, "Authorization", &format!("Basic {encoded}"));
            }
        } else if let Some(val) = tok.strip_prefix("--output=") {
            if !val.trim().is_empty() {
                req.filename = Some(val.trim().to_string());
            }
        } else if tok == "-o" || tok == "--output" {
            if let Some(v) = take_next(&mut idx) {
                if !v.trim().is_empty() {
                    req.filename = Some(v.trim().to_string());
                }
            }
        } else if tok == "-k" || tok == "--insecure" {
            req.insecure_tls = true;
            set_header_ci(&mut req.headers, "X-FluxGet-Insecure-Tls", "1".to_string());
        } else if matches!(
            tok.as_str(),
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--data-urlencode" | "-F" | "--form"
        ) {
            let _ = take_next(&mut idx);
            if !explicit_method {
                req.method = "POST".to_string();
            }
        } else if tok.starts_with("--data=") || tok.starts_with("--data-raw=") {
            if !explicit_method {
                req.method = "POST".to_string();
            }
        } else if matches!(
            tok.as_str(),
            "-c" | "--cookie-jar"
                | "--connect-timeout"
                | "-m"
                | "--max-time"
                | "-x"
                | "--proxy"
                | "--retry"
                | "--interface"
                | "--resolve"
        ) {
            let _ = take_next(&mut idx);
        } else if !tok.starts_with('-') {
            if req.url.is_empty()
                && (tok.starts_with("http://") || tok.starts_with("https://"))
            {
                req.url = tok.clone();
            } else if req.url.is_empty() && tok.contains("://") {
                req.url = tok.clone();
            }
        }

        idx += 1;
    }

    if req.url.trim().is_empty() {
        anyhow::bail!("在 cURL 指令中找不到有效的 http(s):// 目標網址");
    }
    url::Url::parse(req.url.trim()).context("cURL 指令中的目標網址格式無效")?;
    Ok(req)
}

fn tokenize_powershell(raw: &str) -> Result<Vec<String>> {
    let chars: Vec<char> = raw.chars().collect();
    let len = chars.len();
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut i = 0usize;
    let mut brace_depth = 0usize;

    #[derive(Copy, Clone, Eq, PartialEq)]
    enum Quote {
        None,
        Single,
        Double,
    }
    let mut quote = Quote::None;

    while i < len {
        let ch = chars[i];
        match quote {
            Quote::None => {
                if ch == '`' {
                    if i + 1 < len && chars[i + 1] == '\n' {
                        i += 2;
                        continue;
                    }
                    if i + 2 < len && chars[i + 1] == '\r' && chars[i + 2] == '\n' {
                        i += 3;
                        continue;
                    }
                    if i + 1 < len {
                        cur.push(chars[i + 1]);
                        in_token = true;
                        i += 2;
                        continue;
                    }
                }
                if ch == '@' && i + 1 < len && chars[i + 1] == '{' && !in_token {
                    brace_depth = 1;
                    cur.push_str("@{");
                    in_token = true;
                    i += 2;
                    continue;
                }
                if brace_depth > 0 {
                    cur.push(ch);
                    if ch == '{' {
                        brace_depth += 1;
                    } else if ch == '}' {
                        brace_depth -= 1;
                        if brace_depth == 0 {
                            tokens.push(std::mem::take(&mut cur));
                            in_token = false;
                        }
                    } else if ch == '\'' {
                        quote = Quote::Single;
                    } else if ch == '"' {
                        quote = Quote::Double;
                    }
                    i += 1;
                    continue;
                }

                if ch.is_ascii_whitespace() {
                    if in_token {
                        tokens.push(std::mem::take(&mut cur));
                        in_token = false;
                    }
                    i += 1;
                    continue;
                }
                if ch == '\'' {
                    quote = Quote::Single;
                    in_token = true;
                    i += 1;
                    continue;
                }
                if ch == '"' {
                    quote = Quote::Double;
                    in_token = true;
                    i += 1;
                    continue;
                }
                cur.push(ch);
                in_token = true;
                i += 1;
            }
            Quote::Single => {
                if brace_depth > 0 {
                    cur.push(ch);
                }
                if ch == '\'' {
                    if i + 1 < len && chars[i + 1] == '\'' {
                        if brace_depth > 0 {
                            cur.push('\'');
                        } else {
                            cur.push('\'');
                        }
                        i += 2;
                        continue;
                    }
                    quote = Quote::None;
                } else if brace_depth == 0 {
                    cur.push(ch);
                }
                i += 1;
            }
            Quote::Double => {
                if brace_depth > 0 {
                    cur.push(ch);
                    if ch == '`' && i + 1 < len {
                        cur.push(chars[i + 1]);
                        i += 2;
                        continue;
                    }
                    if ch == '"' {
                        quote = Quote::None;
                    }
                    i += 1;
                    continue;
                }
                if ch == '"' {
                    quote = Quote::None;
                    i += 1;
                } else if ch == '`' && i + 1 < len {
                    let next = chars[i + 1];
                    match next {
                        'n' => cur.push('\n'),
                        'r' => cur.push('\r'),
                        't' => cur.push('\t'),
                        _ => cur.push(next),
                    }
                    i += 2;
                } else {
                    cur.push(ch);
                    i += 1;
                }
            }
        }
    }

    if quote != Quote::None || brace_depth > 0 {
        anyhow::bail!("PowerShell 指令引號或 Hashtable 區塊未正確閉合");
    }
    if in_token {
        tokens.push(cur);
    }
    Ok(tokens)
}

fn parse_ps_hashtable(block: &str, req: &mut ParsedCommandRequest) {
    let trimmed = block.trim();
    let inner = trimmed
        .strip_prefix("@{")
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or(trimmed);

    let chars: Vec<char> = inner.chars().collect();
    let len = chars.len();
    let mut i = 0usize;

    let read_atom = |pos: &mut usize| -> Option<String> {
        while *pos < len && (chars[*pos].is_ascii_whitespace() || chars[*pos] == ';') {
            *pos += 1;
        }
        if *pos >= len {
            return None;
        }
        let q = chars[*pos];
        if q == '\'' || q == '"' {
            *pos += 1;
            let mut val = String::new();
            while *pos < len {
                let c = chars[*pos];
                if q == '\'' && c == '\'' {
                    if *pos + 1 < len && chars[*pos + 1] == '\'' {
                        val.push('\'');
                        *pos += 2;
                        continue;
                    }
                    *pos += 1;
                    break;
                } else if q == '"' && c == '"' {
                    *pos += 1;
                    break;
                } else if q == '"' && c == '`' && *pos + 1 < len {
                    let n = chars[*pos + 1];
                    match n {
                        'n' => val.push('\n'),
                        'r' => val.push('\r'),
                        't' => val.push('\t'),
                        _ => val.push(n),
                    }
                    *pos += 2;
                } else {
                    val.push(c);
                    *pos += 1;
                }
            }
            Some(val)
        } else {
            let mut val = String::new();
            while *pos < len
                && !matches!(chars[*pos], '=' | ';' | '\n' | '\r')
            {
                val.push(chars[*pos]);
                *pos += 1;
            }
            Some(val.trim().to_string())
        }
    };

    while i < len {
        let Some(k) = read_atom(&mut i) else {
            break;
        };
        while i < len && chars[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < len && chars[i] == '=' {
            i += 1;
            if let Some(v) = read_atom(&mut i) {
                insert_header(req, &k, &v);
            }
        }
    }
}

fn parse_powershell_iwr(raw: &str) -> Result<ParsedCommandRequest> {
    let tokens = tokenize_powershell(raw)?;
    if tokens.is_empty() {
        anyhow::bail!("無法解析空的 PowerShell 指令");
    }
    let mut req = ParsedCommandRequest {
        kind: "powershell".to_string(),
        method: "GET".to_string(),
        ..Default::default()
    };

    let mut idx = 0usize;
    let first_lower = tokens[0].to_ascii_lowercase();
    if matches!(
        first_lower.as_str(),
        "invoke-webrequest" | "iwr" | "invoke-restmethod" | "irm" | "curl" | "curl.exe"
    ) {
        idx = 1;
    }

    while idx < tokens.len() {
        let tok = &tokens[idx];
        let lower = tok.to_ascii_lowercase();

        let take_next = |i: &mut usize| -> Option<String> {
            if *i + 1 < tokens.len() {
                *i += 1;
                Some(tokens[*i].clone())
            } else {
                None
            }
        };

        if lower == "-uri" {
            if let Some(v) = take_next(&mut idx) {
                req.url = v;
            }
        } else if lower == "-method" {
            if let Some(v) = take_next(&mut idx) {
                req.method = v.to_ascii_uppercase();
            }
        } else if lower == "-useragent" {
            if let Some(v) = take_next(&mut idx) {
                insert_header(&mut req, "User-Agent", &v);
            }
        } else if lower == "-outfile" {
            if let Some(v) = take_next(&mut idx) {
                if !v.trim().is_empty() {
                    req.filename = Some(v.trim().to_string());
                }
            }
        } else if lower == "-headers" {
            if let Some(v) = take_next(&mut idx) {
                if v.trim_start().starts_with("@{") {
                    parse_ps_hashtable(&v, &mut req);
                }
            }
        } else if lower == "-skipcertificatecheck" {
            req.insecure_tls = true;
            set_header_ci(&mut req.headers, "X-FluxGet-Insecure-Tls", "1".to_string());
        } else if lower.starts_with('-') {
            if matches!(
                lower.as_str(),
                "-contenttype" | "-body" | "-websession" | "-timeoutsec" | "-maximumredirection"
            ) {
                let _ = take_next(&mut idx);
            }
        } else if req.url.is_empty() && (tok.starts_with("http://") || tok.starts_with("https://")) {
            req.url = tok.clone();
        }

        idx += 1;
    }

    if req.url.trim().is_empty() {
        anyhow::bail!("在 PowerShell 指令中找不到有效的 -Uri 目標網址");
    }
    url::Url::parse(req.url.trim()).context("PowerShell 指令中的目標網址格式無效")?;
    Ok(req)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_chrome_devtools_curl_posix() {
        let raw = r#"curl 'https://cdn.example.com/archive/build.zip?token=123' \
  -H 'Accept: */*' \
  -H 'Referer: https://example.com/downloads' \
  -H 'User-Agent: Mozilla/5.0 Custom' \
  -b 'session=abc; theme=dark' \
  -o 'my_build.zip' \
  --compressed"#;

        let parsed = parse_curl_or_iwr(raw).unwrap();
        assert_eq!(parsed.kind, "curl");
        assert_eq!(parsed.method, "GET");
        assert_eq!(
            parsed.url,
            "https://cdn.example.com/archive/build.zip?token=123"
        );
        assert_eq!(parsed.cookie.as_deref(), Some("session=abc; theme=dark"));
        assert_eq!(
            parsed.referer.as_deref(),
            Some("https://example.com/downloads")
        );
        assert_eq!(parsed.user_agent.as_deref(), Some("Mozilla/5.0 Custom"));
        assert_eq!(parsed.filename.as_deref(), Some("my_build.zip"));
        assert_eq!(parsed.headers.get("Accept").map(String::as_str), Some("*/*"));
    }

    #[test]
    fn test_parse_curl_cmd_exe_caret_escapes_and_basic_auth() {
        let raw = r#"curl.exe ^"https://dl.example.org/file.iso^?a^=1^&b^=2^" ^
  -X POST ^
  -u alice:s3cr3t ^
  -k ^
  -H ^"X-Custom: val^""#;
        let parsed = parse_curl_or_iwr(raw).unwrap();
        assert_eq!(parsed.kind, "curl");
        assert_eq!(parsed.method, "POST");
        assert_eq!(parsed.url, "https://dl.example.org/file.iso?a=1&b=2");
        assert!(parsed.insecure_tls);
        assert_eq!(
            parsed.headers.get("Authorization").map(String::as_str),
            Some("Basic YWxpY2U6czNjcjN0")
        );
        assert_eq!(parsed.headers.get("X-Custom").map(String::as_str), Some("val"));
    }

    #[test]
    fn test_parse_powershell_invoke_webrequest() {
        let raw = r#"Invoke-WebRequest -Uri "https://mirror.example.net/sdk.7z" `
  -Method GET `
  -UserAgent "FluxPS/1.0" `
  -Headers @{
    "Referer" = "https://mirror.example.net/"
    'Cookie' = 'sid=xyz'
    "X-Api-Key" = "k123"
  } `
  -OutFile "sdk-latest.7z""#;

        let parsed = parse_curl_or_iwr(raw).unwrap();
        assert_eq!(parsed.kind, "powershell");
        assert_eq!(parsed.url, "https://mirror.example.net/sdk.7z");
        assert_eq!(parsed.method, "GET");
        assert_eq!(parsed.user_agent.as_deref(), Some("FluxPS/1.0"));
        assert_eq!(parsed.cookie.as_deref(), Some("sid=xyz"));
        assert_eq!(
            parsed.referer.as_deref(),
            Some("https://mirror.example.net/")
        );
        assert_eq!(parsed.filename.as_deref(), Some("sdk-latest.7z"));
        assert_eq!(
            parsed.headers.get("X-Api-Key").map(String::as_str),
            Some("k123")
        );
    }

    #[test]
    fn test_parse_rejects_missing_url_and_never_executes() {
        assert!(parse_curl_or_iwr("curl -H 'X-Test: 1'").is_err());
        assert!(parse_curl_or_iwr("").is_err());
    }
}
