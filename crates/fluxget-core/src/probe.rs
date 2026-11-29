use crate::models::{
    compute_smart_connections, Category, ProbeRequest, ProbeResult, DEFAULT_CONNECTIONS,
};
use crate::platform::{detect_system_proxy, sanitize_windows_filename};
use anyhow::{Context, Result};
use percent_encoding::percent_decode_str;
use reqwest::header::{
    HeaderMap, HeaderName, HeaderValue, ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH,
    CONTENT_RANGE, CONTENT_TYPE, ETAG, LAST_MODIFIED, RANGE, USER_AGENT,
};
use std::collections::HashMap;
use std::str::FromStr;
use std::time::Duration;
use url::Url;

pub const DEFAULT_BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";

pub fn build_http_client() -> Result<reqwest::Client> {
    build_http_client_with_tls(false)
}

pub fn build_http_client_with_tls(allow_insecure_tls: bool) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .pool_idle_timeout(Duration::from_secs(60))
        .pool_max_idle_per_host(64)
        .tcp_nodelay(true)
        .danger_accept_invalid_certs(allow_insecure_tls)
        .redirect(reqwest::redirect::Policy::limited(10));

    if let Some(proxy_str) = detect_system_proxy() {
        if let Ok(proxy) = reqwest::Proxy::all(&proxy_str) {
            let proxy =
                proxy.no_proxy(reqwest::NoProxy::from_string("localhost,127.0.0.1,::1"));
            builder = builder.proxy(proxy);
        }
    }

    builder.build().context("無法初始化 HTTP/TLS 用戶端")
}

pub fn build_request_headers(custom: &HashMap<String, String>) -> HeaderMap {
    let mut map = HeaderMap::new();
    let mut has_ua = false;

    for (k, v) in custom {
        let key_trim = k.trim();
        let val_trim = v.trim();
        if key_trim.is_empty()
            || val_trim.is_empty()
            || key_trim.to_ascii_lowercase().starts_with("x-fluxget-")
        {
            continue;
        }
        if key_trim.eq_ignore_ascii_case("user-agent") {
            has_ua = true;
        }
        if let (Ok(name), Ok(val)) = (
            HeaderName::from_str(key_trim),
            HeaderValue::from_str(val_trim),
        ) {
            map.insert(name, val);
        }
    }

    if !has_ua {
        map.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_BROWSER_UA));
    }
    map
}

pub async fn probe_url(client: &reqwest::Client, req: &ProbeRequest) -> Result<ProbeResult> {
    let parsed_initial = Url::parse(req.url.trim()).context("無效的下載網址格式 (需包含 http:// 或 https://)")?;
    let base_headers = build_request_headers(&req.headers);

    let resp = client
        .get(parsed_initial.clone())
        .headers(base_headers.clone())
        .header(RANGE, "bytes=0-0")
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .with_context(|| format!("無法連線至目標伺服器: {}", parsed_initial))?;

    let status = resp.status();
    let final_url = resp.url().clone();
    let domain = final_url.host_str().unwrap_or("unknown").to_string();
    let headers = resp.headers().clone();

    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        drop(resp);
        // Possibly a 0-byte file; check via HEAD
        let head_resp = client
            .head(final_url.clone())
            .headers(base_headers)
            .send()
            .await?;
        let head_headers = head_resp.headers();
        let filename = extract_filename(head_headers, &final_url);
        let category = Category::from_filename(&filename);
        return Ok(ProbeResult {
            url: req.url.trim().to_string(),
            final_url: final_url.to_string(),
            domain,
            filename,
            total_bytes: Some(0),
            supports_range: false,
            status_code: head_resp.status().as_u16(),
            mime_type: header_string(head_headers, CONTENT_TYPE),
            etag: header_string(head_headers, ETAG),
            last_modified: header_string(head_headers, LAST_MODIFIED),
            category,
            recommended_connections: 1,
        });
    }

    if !status.is_success() {
        anyhow::bail!("伺服器回應錯誤狀態碼: HTTP {}", status.as_u16());
    }

    let (supports_range, total_bytes) = if status == reqwest::StatusCode::PARTIAL_CONTENT {
        let total_from_cr = headers
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_range_total);
        (total_from_cr.is_some(), total_from_cr)
    } else {
        // Server ignored `Range: bytes=0-0` and returned 200 OK
        let len = headers
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());
        let accept_bytes = headers
            .get(ACCEPT_RANGES)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.eq_ignore_ascii_case("bytes"))
            .unwrap_or(false);
        // Even if Accept-Ranges header is set, returning 200 to a valid Range request means range isn't honored
        let _ = accept_bytes;
        (false, len)
    };

    // Drop stream immediately so we don't download a 200 OK body during probing
    drop(resp);

    let mut filename = extract_filename(&headers, &final_url);
    // Some servers (including certain CDN/cloud download endpoints) omit Content-Disposition
    // on Range: bytes=0-0 responses; fall back to HEAD when filename still lacks an extension.
    if !filename.contains('.') && !headers.contains_key(CONTENT_DISPOSITION) {
        if let Ok(head_resp) = client
            .head(final_url.clone())
            .headers(base_headers)
            .timeout(Duration::from_secs(6))
            .send()
            .await
        {
            if let Some(cd) = head_resp
                .headers()
                .get(CONTENT_DISPOSITION)
                .and_then(|v| v.to_str().ok())
            {
                if let Some(name) = parse_content_disposition_filename(cd) {
                    let clean = sanitize_windows_filename(&name);
                    if !clean.is_empty() {
                        filename = clean;
                    }
                }
            }
        }
    }
    let category = Category::from_filename(&filename);
    let recommended_connections = compute_smart_connections(
        total_bytes,
        supports_range,
        DEFAULT_CONNECTIONS,
        true,
        false,
    );

    Ok(ProbeResult {
        url: req.url.trim().to_string(),
        final_url: final_url.to_string(),
        domain,
        filename,
        total_bytes,
        supports_range,
        status_code: status.as_u16(),
        mime_type: header_string(&headers, CONTENT_TYPE),
        etag: header_string(&headers, ETAG),
        last_modified: header_string(&headers, LAST_MODIFIED),
        category,
        recommended_connections,
    })
}

fn header_string(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Parses `bytes 0-0/104857600` -> `Some(104857600)`
pub fn parse_content_range_total(val: &str) -> Option<u64> {
    let (_, total_part) = val.rsplit_once('/')?;
    let trimmed = total_part.trim();
    if trimmed == "*" {
        return None;
    }
    trimmed.parse::<u64>().ok()
}

pub fn extract_filename(headers: &HeaderMap, final_url: &Url) -> String {
    if let Some(cd) = headers.get(CONTENT_DISPOSITION).and_then(|v| v.to_str().ok()) {
        if let Some(name) = parse_content_disposition_filename(cd) {
            return sanitize_windows_filename(&name);
        }
    }

    if let Some(mut segs) = final_url.path_segments() {
        if let Some(last) = segs.next_back() {
            let decoded = percent_decode_str(last).decode_utf8_lossy().to_string();
            let clean = decoded.trim();
            if !clean.is_empty() && clean != "/" {
                let mut candidate = sanitize_windows_filename(clean);
                if !candidate.contains('.') {
                    if let Some(ext) = guess_ext_from_mime(headers) {
                        candidate.push('.');
                        candidate.push_str(ext);
                    }
                }
                return candidate;
            }
        }
    }

    let ext = guess_ext_from_mime(headers).unwrap_or("bin");
    format!("download.{ext}")
}

fn parse_content_disposition_filename(cd: &str) -> Option<String> {
    // 1. Prefer RFC 5987 `filename*=UTF-8''...`
    for part in cd.split(';') {
        let p = part.trim();
        if let Some(rest) = p.strip_prefix("filename*=").or_else(|| p.strip_prefix("FILENAME*=")) {
            let unquoted = rest.trim_matches('"').trim_matches('\'');
            let encoded = if let Some((_, after_lang)) = unquoted.split_once("''") {
                after_lang
            } else {
                unquoted
            };
            let decoded = percent_decode_str(encoded).decode_utf8_lossy().to_string();
            if !decoded.trim().is_empty() {
                return Some(decoded);
            }
        }
    }
    // 2. Fallback to standard `filename="..."`
    for part in cd.split(';') {
        let p = part.trim();
        if let Some(rest) = p.strip_prefix("filename=").or_else(|| p.strip_prefix("FILENAME=")) {
            let unquoted = rest.trim_matches('"').trim_matches('\'');
            let decoded = percent_decode_str(unquoted).decode_utf8_lossy().to_string();
            if !decoded.trim().is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

fn guess_ext_from_mime(headers: &HeaderMap) -> Option<&'static str> {
    let ct = headers.get(CONTENT_TYPE)?.to_str().ok()?;
    let mime = ct.split(';').next()?.trim().to_ascii_lowercase();
    match mime.as_str() {
        "application/zip" => Some("zip"),
        "application/x-7z-compressed" => Some("7z"),
        "application/vnd.rar" | "application/x-rar-compressed" => Some("rar"),
        "application/gzip" => Some("gz"),
        "application/pdf" => Some("pdf"),
        "application/x-msdownload" | "application/vnd.microsoft.portable-executable" => Some("exe"),
        "application/x-iso9660-image" => Some("iso"),
        "video/mp4" => Some("mp4"),
        "video/x-matroska" => Some("mkv"),
        "video/webm" => Some("webm"),
        "audio/mpeg" => Some("mp3"),
        "audio/flac" => Some("flac"),
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "text/plain" => Some("txt"),
        "application/json" => Some("json"),
        _ => None,
    }
}
