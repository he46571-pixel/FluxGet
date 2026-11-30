use crate::models::{
    compute_smart_connections, Category, EngineSettings, MirrorCandidateInfo, MirrorProbeResult,
    ProbeRequest, ProbeResult, DEFAULT_CONNECTIONS,
};
use crate::network_routing::{resolve_effective_proxy, ProxyClientPool, HTTP3_COMPILED};
use crate::platform::{detect_system_proxy, sanitize_windows_filename};
use anyhow::{Context, Result};
use futures_util::future::join_all;
use percent_encoding::percent_decode_str;
use reqwest::header::{
    HeaderMap, HeaderName, HeaderValue, ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH,
    CONTENT_RANGE, CONTENT_TYPE, ETAG, LAST_MODIFIED, RANGE, USER_AGENT,
};
use std::collections::{HashMap, HashSet};
use std::str::FromStr;
use std::time::{Duration, Instant};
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

pub async fn client_for_target(
    pool: &ProxyClientPool,
    settings: &EngineSettings,
    url: &str,
    proxy_override: Option<&str>,
    allow_insecure_tls: bool,
    force_no_http3: bool,
) -> Result<reqwest::Client> {
    let sys_proxy = detect_system_proxy();
    let eff_proxy = resolve_effective_proxy(
        url,
        proxy_override,
        &settings.proxy_rules,
        &settings.default_proxy,
        sys_proxy.as_deref(),
    );
    pool.get_or_build(
        &eff_proxy,
        allow_insecure_tls,
        settings.doh_enabled,
        settings.doh_provider,
        &settings.doh_custom_url,
        settings.prefer_http3 && !force_no_http3,
    )
    .await
}

pub async fn probe_url_routed(
    pool: &ProxyClientPool,
    settings: &EngineSettings,
    req: &ProbeRequest,
) -> Result<ProbeResult> {
    let allow_insecure = req
        .headers
        .keys()
        .any(|k| k.eq_ignore_ascii_case("X-FluxGet-Insecure-Tls"));
    let client = client_for_target(
        pool,
        settings,
        &req.url,
        req.proxy_override.as_deref(),
        allow_insecure,
        false,
    )
    .await?;

    match probe_url(&client, req).await {
        Ok(res) => Ok(res),
        Err(first_err) if HTTP3_COMPILED && settings.prefer_http3 => {
            let fallback_client = client_for_target(
                pool,
                settings,
                &req.url,
                req.proxy_override.as_deref(),
                allow_insecure,
                true,
            )
            .await?;
            probe_url(&fallback_client, req).await.map_err(|_| first_err)
        }
        Err(e) => Err(e),
    }
}

pub fn check_mirror_consistency(primary: &ProbeResult, mirror: &ProbeResult) -> (bool, Option<String>) {
    if !primary.supports_range {
        return (
            false,
            Some("主來源不支援 HTTP Range (206)，無法多鏡像分塊協作".to_string()),
        );
    }
    if !mirror.supports_range {
        return (false, Some("鏡像站不支援 HTTP Range (206)".to_string()));
    }
    match (primary.total_bytes, mirror.total_bytes) {
        (Some(p_sz), Some(m_sz)) if p_sz > 0 && p_sz == m_sz => {}
        (Some(p_sz), Some(m_sz)) => {
            return (
                false,
                Some(format!("檔案大小不一致（主來源 {p_sz} B vs 鏡像 {m_sz} B）")),
            );
        }
        _ => {
            return (false, Some("無法確認鏡像站檔案總大小".to_string()));
        }
    }
    if let (Some(ref p_etag), Some(ref m_etag)) = (&primary.etag, &mirror.etag) {
        let p_trim = p_etag.trim();
        let m_trim = m_etag.trim();
        if !p_trim.is_empty()
            && !m_trim.is_empty()
            && !p_trim.starts_with("W/")
            && !m_trim.starts_with("W/")
            && p_trim != m_trim
        {
            return (
                false,
                Some(format!("強 ETag 不一致（主來源 {p_trim} vs 鏡像 {m_trim}）")),
            );
        }
    }
    (true, None)
}

pub async fn probe_mirrors_routed(
    pool: &ProxyClientPool,
    settings: &EngineSettings,
    primary_url: &str,
    mirror_urls: &[String],
    headers: &HashMap<String, String>,
    proxy_override: Option<&str>,
) -> Result<MirrorProbeResult> {
    let primary_req = ProbeRequest {
        url: primary_url.trim().to_string(),
        headers: headers.clone(),
        proxy_override: proxy_override.map(str::to_string),
        mirror_urls: mirror_urls.to_vec(),
    };
    let primary = probe_url_routed(pool, settings, &primary_req).await?;

    let mut seen = HashSet::new();
    seen.insert(primary.url.clone());
    seen.insert(primary.final_url.clone());

    let mut candidates = Vec::new();
    for raw in mirror_urls {
        let u = raw.trim();
        if u.is_empty() || !seen.insert(u.to_string()) {
            continue;
        }
        candidates.push(u.to_string());
    }

    let futs = candidates.into_iter().map(|mirror_url| {
        let headers = headers.clone();
        let proxy_ovr = proxy_override.map(str::to_string);
        let primary_ref = primary.clone();
        async move {
            let started = Instant::now();
            let domain = Url::parse(&mirror_url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_else(|| "unknown".to_string());
            let req = ProbeRequest {
                url: mirror_url.clone(),
                headers,
                proxy_override: proxy_ovr,
                mirror_urls: Vec::new(),
            };
            match probe_url_routed(pool, settings, &req).await {
                Ok(m_res) => {
                    let latency_ms = started.elapsed().as_millis() as u64;
                    let (matches, err_msg) = check_mirror_consistency(&primary_ref, &m_res);
                    MirrorCandidateInfo {
                        url: mirror_url,
                        domain: m_res.domain,
                        reachable: true,
                        supports_range: m_res.supports_range,
                        total_bytes: m_res.total_bytes,
                        etag: m_res.etag,
                        matches_primary: matches,
                        latency_ms,
                        error: err_msg,
                    }
                }
                Err(e) => MirrorCandidateInfo {
                    url: mirror_url,
                    domain,
                    reachable: false,
                    supports_range: false,
                    total_bytes: None,
                    etag: None,
                    matches_primary: false,
                    latency_ms: started.elapsed().as_millis() as u64,
                    error: Some(format!("{e:#}")),
                },
            }
        }
    });

    let mirrors = join_all(futs).await;
    Ok(MirrorProbeResult { primary, mirrors })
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
