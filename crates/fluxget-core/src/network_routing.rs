use crate::platform::detect_system_proxy;
use anyhow::{Context, Result};
use parking_lot::{Mutex, RwLock};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

pub const HTTP3_COMPILED: bool = cfg!(feature = "http3");

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DohProvider {
    #[default]
    Cloudflare,
    Google,
    Custom,
}

impl DohProvider {
    pub fn endpoint_url(&self, custom_url: &str) -> String {
        match self {
            Self::Cloudflare => "https://cloudflare-dns.com/dns-query".to_string(),
            Self::Google => "https://dns.google/resolve".to_string(),
            Self::Custom => {
                let trimmed = custom_url.trim();
                if trimmed.is_empty() {
                    "https://cloudflare-dns.com/dns-query".to_string()
                } else {
                    trimmed.to_string()
                }
            }
        }
    }

    pub fn signature(&self, custom_url: &str) -> String {
        match self {
            Self::Cloudflare => "cloudflare".to_string(),
            Self::Google => "google".to_string(),
            Self::Custom => format!("custom:{}", custom_url.trim()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyRule {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub domain_pattern: String,
    pub proxy_url: String,
    #[serde(default)]
    pub note: String,
}

fn wildcard_glob_match(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            star_t = ti;
            pi += 1;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn match_domain_specificity(pattern_list: &str, domain: &str) -> Option<usize> {
    let host = domain.trim().to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let mut best: Option<usize> = None;
    for raw in pattern_list.split([',', ';', '\n', ' ']) {
        let pat = raw.trim().to_ascii_lowercase();
        if pat.is_empty() {
            continue;
        }
        let score = if pat == "*" {
            Some(1)
        } else if let Some(suffix) = pat.strip_prefix("*.") {
            if !suffix.is_empty() && (host == suffix || host.ends_with(&format!(".{suffix}"))) {
                Some(100 + suffix.len())
            } else {
                None
            }
        } else if pat.contains('*') || pat.contains('?') {
            if wildcard_glob_match(&pat, &host) {
                Some(50 + pat.len())
            } else {
                None
            }
        } else if host == pat {
            Some(1000 + pat.len())
        } else {
            None
        };
        if let Some(s) = score {
            best = Some(best.map_or(s, |prev| prev.max(s)));
        }
    }
    best
}

pub fn normalize_proxy_spec(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "direct" || lower == "none" || lower == "no_proxy" {
        return "direct".to_string();
    }
    if lower == "system" {
        return "system".to_string();
    }
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("socks5://")
        || lower.starts_with("socks5h://")
    {
        return trimmed.to_string();
    }
    if lower.starts_with("socks://") {
        return format!("socks5://{}", &trimmed["socks://".len()..]);
    }
    format!("http://{trimmed}")
}

pub fn resolve_effective_proxy(
    url: &str,
    proxy_override: Option<&str>,
    rules: &[ProxyRule],
    default_proxy: &str,
    system_proxy: Option<&str>,
) -> String {
    if let Some(ovr) = proxy_override.map(normalize_proxy_spec).filter(|s| !s.is_empty()) {
        return ovr;
    }

    let domain = Url::parse(url.trim())
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default();

    if !domain.is_empty() {
        let mut best_rule: Option<(usize, String)> = None;
        for rule in rules {
            if !rule.enabled {
                continue;
            }
            let spec = normalize_proxy_spec(&rule.proxy_url);
            if spec.is_empty() {
                continue;
            }
            if let Some(score) = match_domain_specificity(&rule.domain_pattern, &domain) {
                if best_rule.as_ref().is_none_or(|(b, _)| score > *b) {
                    best_rule = Some((score, spec));
                }
            }
        }
        if let Some((_, spec)) = best_rule {
            return spec;
        }
    }

    let def = normalize_proxy_spec(default_proxy);
    if !def.is_empty() {
        if def == "system" {
            return system_proxy
                .map(normalize_proxy_spec)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "direct".to_string());
        }
        return def;
    }

    system_proxy
        .map(normalize_proxy_spec)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "direct".to_string())
}

// ============================================================================
// Pure-Reqwest DoH Encrypted DNS Resolver
// ============================================================================

#[derive(Deserialize)]
struct DohJsonResponse {
    #[serde(rename = "Status", default)]
    status: i32,
    #[serde(rename = "Answer", default)]
    answer: Vec<DohJsonAnswer>,
}

#[derive(Deserialize)]
struct DohJsonAnswer {
    #[serde(rename = "type", default)]
    rr_type: u16,
    #[serde(rename = "TTL", default)]
    ttl: u64,
    #[serde(default)]
    data: String,
}

#[derive(Clone)]
pub struct DohResolver {
    endpoint_url: String,
    bootstrap_client: reqwest::Client,
    cache: Arc<RwLock<HashMap<String, (Vec<IpAddr>, Instant)>>>,
}

impl DohResolver {
    pub fn new(provider: DohProvider, custom_url: &str, system_proxy: Option<&str>) -> Self {
        let mut builder = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(3))
            .pool_idle_timeout(Duration::from_secs(60));
        if let Some(sp) = system_proxy.map(normalize_proxy_spec).filter(|s| {
            !s.is_empty()
                && s != "direct"
                && s != "system"
                && (s.starts_with("http://") || s.starts_with("https://"))
        }) {
            if let Ok(p) = reqwest::Proxy::all(&sp) {
                builder = builder.proxy(p);
            }
        }
        let bootstrap_client = builder.build().unwrap_or_else(|_| reqwest::Client::new());
        Self {
            endpoint_url: provider.endpoint_url(custom_url),
            bootstrap_client,
            cache: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    async fn query_rr(&self, host: &str, rr_type: &str) -> Result<(Vec<IpAddr>, u64)> {
        let mut url = Url::parse(&self.endpoint_url).context("無效的 DoH 伺服器網址")?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("name", host).append_pair("type", rr_type);
        }
        let resp = self
            .bootstrap_client
            .get(url)
            .header("Accept", "application/dns-json")
            .timeout(Duration::from_secs(3))
            .send()
            .await?
            .error_for_status()?;
        let payload: DohJsonResponse = resp.json().await?;
        if payload.status != 0 {
            return Ok((Vec::new(), 60));
        }
        let mut ips = Vec::new();
        let mut min_ttl = 300u64;
        for ans in payload.answer {
            if ans.rr_type == 1 || ans.rr_type == 28 {
                if let Ok(ip) = ans.data.trim().parse::<IpAddr>() {
                    ips.push(ip);
                    if ans.ttl > 0 {
                        min_ttl = min_ttl.min(ans.ttl);
                    }
                }
            }
        }
        Ok((ips, min_ttl.clamp(30, 300)))
    }

    pub async fn resolve_host(&self, host: &str) -> Result<Vec<IpAddr>> {
        let trimmed = host.trim();
        if let Ok(ip) = trimmed.parse::<IpAddr>() {
            return Ok(vec![ip]);
        }
        let key = trimmed.to_ascii_lowercase();
        let now = Instant::now();
        {
            let guard = self.cache.read();
            if let Some((ips, exp)) = guard.get(&key) {
                if *exp > now && !ips.is_empty() {
                    return Ok(ips.clone());
                }
            }
        }

        let (a_res, aaaa_res) = tokio::join!(
            self.query_rr(&key, "A"),
            self.query_rr(&key, "AAAA")
        );
        let mut combined = Vec::new();
        let mut ttl_secs = 120u64;
        if let Ok((ips, ttl)) = a_res {
            ttl_secs = ttl_secs.min(ttl);
            combined.extend(ips);
        }
        if let Ok((ips, ttl)) = aaaa_res {
            ttl_secs = ttl_secs.min(ttl);
            combined.extend(ips);
        }

        if combined.is_empty() {
            // Graceful fallback to system DNS resolver
            let addrs = tokio::net::lookup_host((key.as_str(), 0))
                .await
                .with_context(|| format!("DoH 與系統 DNS 皆無法解析主機: {key}"))?;
            combined = addrs.map(|sa| sa.ip()).collect();
            if combined.is_empty() {
                anyhow::bail!("無法解析主機位址: {key}");
            }
        }

        {
            let mut guard = self.cache.write();
            if guard.len() >= 512 {
                guard.clear();
            }
            guard.insert(
                key,
                (
                    combined.clone(),
                    Instant::now() + Duration::from_secs(ttl_secs.clamp(30, 300)),
                ),
            );
        }

        Ok(combined)
    }
}

impl Resolve for DohResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let resolver = self.clone();
        let host = name.as_str().to_string();
        Box::pin(async move {
            let ips = resolver
                .resolve_host(&host)
                .await
                .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
                    Box::new(std::io::Error::new(
                        std::io::ErrorKind::Other,
                        e.to_string(),
                    ))
                })?;
            let addrs: Addrs = Box::new(ips.into_iter().map(|ip| SocketAddr::new(ip, 0)));
            Ok(addrs)
        })
    }
}

pub async fn resolve_host_doh(
    host: &str,
    provider: DohProvider,
    custom_url: &str,
    system_proxy: Option<&str>,
) -> Result<Vec<String>> {
    let resolver = DohResolver::new(provider, custom_url, system_proxy);
    let ips = resolver.resolve_host(host).await?;
    Ok(ips.into_iter().map(|ip| ip.to_string()).collect())
}

// ============================================================================
// Pure-Tokio Local HTTP CONNECT <-> RFC 1928 SOCKS5/SOCKS5h Bridge
// ============================================================================

#[derive(Clone)]
struct SocksUpstream {
    host: String,
    port: u16,
    username: Option<String>,
    password: Option<String>,
    remote_dns: bool,
}

fn parse_socks5_upstream(spec: &str) -> Result<SocksUpstream> {
    let url = Url::parse(spec).with_context(|| format!("無效的 SOCKS5 代理網址: {spec}"))?;
    let scheme = url.scheme().to_ascii_lowercase();
    if scheme != "socks5" && scheme != "socks5h" {
        anyhow::bail!("非 SOCKS5 代理協定: {scheme}");
    }
    let host = url
        .host_str()
        .context("SOCKS5 代理缺少主機位址")?
        .to_string();
    let port = url.port().unwrap_or(1080);
    let username = if url.username().is_empty() {
        None
    } else {
        Some(
            percent_encoding::percent_decode_str(url.username())
                .decode_utf8_lossy()
                .to_string(),
        )
    };
    let password = url.password().map(|p| {
        percent_encoding::percent_decode_str(p)
            .decode_utf8_lossy()
            .to_string()
    });
    Ok(SocksUpstream {
        host,
        port,
        username,
        password,
        remote_dns: scheme == "socks5h",
    })
}

async fn dial_socks5(
    upstream: &SocksUpstream,
    target_host: &str,
    target_port: u16,
) -> Result<TcpStream> {
    let mut stream = tokio::time::timeout(
        Duration::from_secs(10),
        TcpStream::connect((upstream.host.as_str(), upstream.port)),
    )
    .await
    .context("連線至 SOCKS5 代理逾時")?
    .with_context(|| format!("無法連線至 SOCKS5 代理 {}:{}", upstream.host, upstream.port))?;
    let _ = stream.set_nodelay(true);

    // Greeting (RFC 1928)
    let has_auth = upstream.username.is_some() || upstream.password.is_some();
    if has_auth {
        stream.write_all(&[0x05, 0x02, 0x00, 0x02]).await?;
    } else {
        stream.write_all(&[0x05, 0x01, 0x00]).await?;
    }
    let mut method_reply = [0u8; 2];
    stream.read_exact(&mut method_reply).await?;
    if method_reply[0] != 0x05 {
        anyhow::bail!("SOCKS5 代理回傳非法的協定版本: {}", method_reply[0]);
    }
    match method_reply[1] {
        0x00 => {}
        0x02 => {
            let user = upstream.username.as_deref().unwrap_or("");
            let pass = upstream.password.as_deref().unwrap_or("");
            let ubytes = user.as_bytes();
            let pbytes = pass.as_bytes();
            if ubytes.len() > 255 || pbytes.len() > 255 {
                anyhow::bail!("SOCKS5 使用者名稱或密碼過長");
            }
            let mut auth_buf = Vec::with_capacity(3 + ubytes.len() + pbytes.len());
            auth_buf.push(0x01);
            auth_buf.push(ubytes.len() as u8);
            auth_buf.extend_from_slice(ubytes);
            auth_buf.push(pbytes.len() as u8);
            auth_buf.extend_from_slice(pbytes);
            stream.write_all(&auth_buf).await?;
            let mut auth_reply = [0u8; 2];
            stream.read_exact(&mut auth_reply).await?;
            if auth_reply[1] != 0x00 {
                anyhow::bail!("SOCKS5 代理帳號密碼驗證失敗");
            }
        }
        0xff => anyhow::bail!("SOCKS5 代理拒絕所有驗證方式"),
        other => anyhow::bail!("不支援的 SOCKS5 驗證方式: {other}"),
    }

    // CONNECT request
    let mut req = Vec::with_capacity(64);
    req.extend_from_slice(&[0x05, 0x01, 0x00]);
    if let Ok(ip) = target_host.parse::<IpAddr>() {
        match ip {
            IpAddr::V4(v4) => {
                req.push(0x01);
                req.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                req.push(0x04);
                req.extend_from_slice(&v6.octets());
            }
        }
    } else if upstream.remote_dns {
        let host_bytes = target_host.as_bytes();
        if host_bytes.len() > 255 {
            anyhow::bail!("目標網域名稱超過 SOCKS5 上限");
        }
        req.push(0x03);
        req.push(host_bytes.len() as u8);
        req.extend_from_slice(host_bytes);
    } else {
        // Resolve locally for `socks5://` and send IP; fall back to ATYP=0x03 if needed.
        match tokio::net::lookup_host((target_host, target_port)).await {
            Ok(mut addrs) => {
                if let Some(sa) = addrs.next() {
                    match sa.ip() {
                        IpAddr::V4(v4) => {
                            req.push(0x01);
                            req.extend_from_slice(&v4.octets());
                        }
                        IpAddr::V6(v6) => {
                            req.push(0x04);
                            req.extend_from_slice(&v6.octets());
                        }
                    }
                } else {
                    let host_bytes = target_host.as_bytes();
                    req.push(0x03);
                    req.push(host_bytes.len().min(255) as u8);
                    req.extend_from_slice(&host_bytes[..host_bytes.len().min(255)]);
                }
            }
            Err(_) => {
                let host_bytes = target_host.as_bytes();
                req.push(0x03);
                req.push(host_bytes.len().min(255) as u8);
                req.extend_from_slice(&host_bytes[..host_bytes.len().min(255)]);
            }
        }
    }
    req.extend_from_slice(&target_port.to_be_bytes());
    stream.write_all(&req).await?;

    let mut hdr = [0u8; 4];
    stream.read_exact(&mut hdr).await?;
    if hdr[0] != 0x05 || hdr[1] != 0x00 {
        anyhow::bail!("SOCKS5 CONNECT 失敗 (錯誤碼: {})", hdr[1]);
    }
    match hdr[3] {
        0x01 => {
            let mut b = [0u8; 6];
            stream.read_exact(&mut b).await?;
        }
        0x04 => {
            let mut b = [0u8; 18];
            stream.read_exact(&mut b).await?;
        }
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await?;
            let mut b = vec![0u8; len[0] as usize + 2];
            stream.read_exact(&mut b).await?;
        }
        other => anyhow::bail!("SOCKS5 回應未知位址類型: {other}"),
    }

    Ok(stream)
}

fn parse_host_port_authority(authority: &str, default_port: u16) -> Option<(String, u16)> {
    let trimmed = authority.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        let (ip, after) = rest.split_once(']')?;
        let port = after
            .strip_prefix(':')
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(default_port);
        return Some((ip.to_string(), port));
    }
    if let Some((h, p)) = trimmed.rsplit_once(':') {
        if let Ok(port) = p.parse::<u16>() {
            return Some((h.to_string(), port));
        }
    }
    if trimmed.is_empty() {
        None
    } else {
        Some((trimmed.to_string(), default_port))
    }
}

async fn handle_local_http_to_socks_conn(
    inbound: TcpStream,
    upstream: SocksUpstream,
) -> Result<()> {
    let _ = inbound.set_nodelay(true);
    let mut reader = BufReader::new(inbound);
    let mut req_line = String::new();
    let n = reader.read_line(&mut req_line).await?;
    if n == 0 {
        return Ok(());
    }

    let mut header_lines = Vec::new();
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).await?;
        if read == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        header_lines.push(line);
    }

    let parts: Vec<&str> = req_line.trim_end().split_whitespace().collect();
    if parts.len() < 3 {
        let mut client = reader.into_inner();
        let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
        return Ok(());
    }
    let method = parts[0];
    let target = parts[1];
    let version = parts[2];

    if method.eq_ignore_ascii_case("CONNECT") {
        let (host, port) = parse_host_port_authority(target, 443)
            .context("CONNECT 目標位址格式錯誤")?;
        let mut outbound = match dial_socks5(&upstream, &host, port).await {
            Ok(s) => s,
            Err(e) => {
                let mut client = reader.into_inner();
                let _ = client
                    .write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n")
                    .await;
                return Err(e);
            }
        };
        let buffered = reader.buffer().to_vec();
        let mut client = reader.into_inner();
        client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await?;
        if !buffered.is_empty() {
            outbound.write_all(&buffered).await?;
        }
        let _ = tokio::io::copy_bidirectional(&mut client, &mut outbound).await;
        return Ok(());
    }

    // Plain HTTP request forwarded through SOCKS5 tunnel
    let parsed_url = Url::parse(target).with_context(|| format!("無效 HTTP 代理請求: {target}"))?;
    let host = parsed_url
        .host_str()
        .context("HTTP 請求缺少主機名稱")?
        .to_string();
    let port = parsed_url.port_or_known_default().unwrap_or(80);
    let mut outbound = dial_socks5(&upstream, &host, port).await?;

    let mut rel_path = parsed_url.path().to_string();
    if rel_path.is_empty() {
        rel_path.push('/');
    }
    if let Some(q) = parsed_url.query() {
        rel_path.push('?');
        rel_path.push_str(q);
    }

    let mut forwarded = format!("{method} {rel_path} {version}\r\n");
    for hl in header_lines {
        if hl.to_ascii_lowercase().starts_with("proxy-connection:") {
            continue;
        }
        forwarded.push_str(&hl);
    }
    forwarded.push_str("\r\n");
    outbound.write_all(forwarded.as_bytes()).await?;

    let buffered = reader.buffer().to_vec();
    if !buffered.is_empty() {
        outbound.write_all(&buffered).await?;
    }
    let mut client = reader.into_inner();
    let _ = tokio::io::copy_bidirectional(&mut client, &mut outbound).await;
    Ok(())
}

static SOCKS_BRIDGE_PORTS: std::sync::OnceLock<Mutex<HashMap<String, u16>>> =
    std::sync::OnceLock::new();

pub async fn ensure_socks5_http_bridge(socks_url: &str) -> Result<String> {
    let normalized = normalize_proxy_spec(socks_url);
    let map = SOCKS_BRIDGE_PORTS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(port) = map.lock().get(&normalized).copied() {
        return Ok(format!("http://127.0.0.1:{port}"));
    }

    let upstream = parse_socks5_upstream(&normalized)?;
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .context("無法啟動本機 SOCKS5 橋接監聽器")?;
    let port = listener.local_addr()?.port();

    {
        let mut guard = map.lock();
        if let Some(existing) = guard.get(&normalized).copied() {
            drop(listener);
            return Ok(format!("http://127.0.0.1:{existing}"));
        }
        guard.insert(normalized, port);
    }

    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let up = upstream.clone();
            tokio::spawn(async move {
                let _ = handle_local_http_to_socks_conn(stream, up).await;
            });
        }
    });

    Ok(format!("http://127.0.0.1:{port}"))
}

// ============================================================================
// Cached Per-Rule reqwest Client Pool
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ClientCacheKey {
    proxy_spec: String,
    allow_insecure_tls: bool,
    doh_sig: String,
    prefer_http3: bool,
}

pub struct ProxyClientPool {
    cache: RwLock<HashMap<ClientCacheKey, reqwest::Client>>,
}

impl ProxyClientPool {
    pub fn new() -> Self {
        Self {
            cache: RwLock::new(HashMap::new()),
        }
    }

    pub async fn get_or_build(
        &self,
        effective_proxy: &str,
        allow_insecure_tls: bool,
        doh_enabled: bool,
        doh_provider: DohProvider,
        doh_custom_url: &str,
        prefer_http3: bool,
    ) -> Result<reqwest::Client> {
        let proxy_norm = normalize_proxy_spec(effective_proxy);
        let sys_proxy = detect_system_proxy();
        let resolved_proxy = if proxy_norm == "system" {
            sys_proxy
                .as_deref()
                .map(normalize_proxy_spec)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "direct".to_string())
        } else if proxy_norm.is_empty() {
            "direct".to_string()
        } else {
            proxy_norm
        };

        let is_proxied = resolved_proxy != "direct";
        let effective_h3 = HTTP3_COMPILED && prefer_http3 && !is_proxied;
        let doh_sig = if doh_enabled {
            doh_provider.signature(doh_custom_url)
        } else {
            String::new()
        };

        let key = ClientCacheKey {
            proxy_spec: resolved_proxy.clone(),
            allow_insecure_tls,
            doh_sig,
            prefer_http3: effective_h3,
        };

        if let Some(client) = self.cache.read().get(&key).cloned() {
            return Ok(client);
        }

        let mut builder = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .pool_idle_timeout(Duration::from_secs(60))
            .pool_max_idle_per_host(64)
            .tcp_nodelay(true)
            .danger_accept_invalid_certs(allow_insecure_tls)
            .redirect(reqwest::redirect::Policy::limited(10));

        if resolved_proxy == "direct" {
            builder = builder.no_proxy();
        } else {
            let lower = resolved_proxy.to_ascii_lowercase();
            let http_proxy_url = if lower.starts_with("socks5://") || lower.starts_with("socks5h://")
            {
                ensure_socks5_http_bridge(&resolved_proxy).await?
            } else {
                resolved_proxy.clone()
            };
            let proxy = reqwest::Proxy::all(&http_proxy_url)
                .with_context(|| format!("無效的代理位址: {resolved_proxy}"))?
                .no_proxy(reqwest::NoProxy::from_string("localhost,127.0.0.1,::1"));
            builder = builder.proxy(proxy);
        }

        if doh_enabled {
            let resolver = Arc::new(DohResolver::new(
                doh_provider,
                doh_custom_url,
                sys_proxy.as_deref(),
            ));
            builder = builder.dns_resolver(resolver);
        }

        #[cfg(feature = "http3")]
        if effective_h3 {
            builder = builder.http3_prior_knowledge();
        }

        let client = builder.build().context("無法建立網路路由 HTTP 用戶端")?;
        {
            let mut guard = self.cache.write();
            if guard.len() >= 32 {
                guard.clear();
            }
            guard.insert(key, client.clone());
        }
        Ok(client)
    }
}

impl Default for ProxyClientPool {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_proxy_rule_specificity_and_precedence() {
        let rules = vec![
            ProxyRule {
                id: "r1".to_string(),
                name: "CatchAll".to_string(),
                enabled: true,
                domain_pattern: "*.huggingface.co".to_string(),
                proxy_url: "http://127.0.0.1:7890".to_string(),
                note: String::new(),
            },
            ProxyRule {
                id: "r2".to_string(),
                name: "ExactCDN".to_string(),
                enabled: true,
                domain_pattern: "cdn-lfs.huggingface.co".to_string(),
                proxy_url: "socks5h://127.0.0.1:1080".to_string(),
                note: String::new(),
            },
            ProxyRule {
                id: "r3".to_string(),
                name: "Disabled".to_string(),
                enabled: false,
                domain_pattern: "example.com".to_string(),
                proxy_url: "http://127.0.0.1:9999".to_string(),
                note: String::new(),
            },
        ];

        // Task override beats everything
        assert_eq!(
            resolve_effective_proxy(
                "https://cdn-lfs.huggingface.co/model.gguf",
                Some("direct"),
                &rules,
                "http://127.0.0.1:8080",
                None
            ),
            "direct"
        );
        // Exact rule beats wildcard rule
        assert_eq!(
            resolve_effective_proxy(
                "https://cdn-lfs.huggingface.co/model.gguf",
                None,
                &rules,
                "http://127.0.0.1:8080",
                None
            ),
            "socks5h://127.0.0.1:1080"
        );
        // Wildcard matches base domain too
        assert_eq!(
            resolve_effective_proxy(
                "https://huggingface.co/api/models",
                None,
                &rules,
                "http://127.0.0.1:8080",
                None
            ),
            "http://127.0.0.1:7890"
        );
        // Disabled rule falls back to default_proxy
        assert_eq!(
            resolve_effective_proxy(
                "https://example.com/file.zip",
                None,
                &rules,
                "127.0.0.1:8080",
                None
            ),
            "http://127.0.0.1:8080"
        );
    }

    #[test]
    fn test_doh_json_deserialize() {
        let raw = r#"{
            "Status": 0,
            "Answer": [
                {"name": "example.com.", "type": 1, "TTL": 120, "data": "93.184.216.34"},
                {"name": "example.com.", "type": 28, "TTL": 45, "data": "2606:2800:220:1:248:1893:25c8:1946"}
            ]
        }"#;
        let parsed: DohJsonResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.status, 0);
        assert_eq!(parsed.answer.len(), 2);
        assert_eq!(parsed.answer[0].data.parse::<IpAddr>().unwrap().to_string(), "93.184.216.34");
    }

    #[tokio::test]
    async fn test_socks5h_local_bridge_handshake() {
        // Spin up a mock SOCKS5 server expecting no-auth + ATYP=0x03 domain CONNECT
        let socks_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let socks_port = socks_listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((mut s, _)) = socks_listener.accept().await {
                let mut g = [0u8; 3];
                s.read_exact(&mut g).await.unwrap();
                assert_eq!(g, [0x05, 0x01, 0x00]);
                s.write_all(&[0x05, 0x00]).await.unwrap();

                let mut h = [0u8; 4];
                s.read_exact(&mut h).await.unwrap();
                assert_eq!(h[0], 0x05);
                assert_eq!(h[1], 0x01);
                assert_eq!(h[3], 0x03); // remote_dns sends ATYP=0x03!
                let mut len = [0u8; 1];
                s.read_exact(&mut len).await.unwrap();
                let mut host = vec![0u8; len[0] as usize];
                s.read_exact(&mut host).await.unwrap();
                assert_eq!(std::str::from_utf8(&host).unwrap(), "secret.onion.test");
                let mut port_buf = [0u8; 2];
                s.read_exact(&mut port_buf).await.unwrap();
                assert_eq!(u16::from_be_bytes(port_buf), 443);

                s.write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 80])
                    .await
                    .unwrap();
                let _ = s.write_all(b"OK_TUNNEL").await;
            }
        });

        let bridge_url = ensure_socks5_http_bridge(&format!("socks5h://127.0.0.1:{socks_port}"))
            .await
            .unwrap();
        let bridge_addr = bridge_url.strip_prefix("http://").unwrap();
        let mut client = TcpStream::connect(bridge_addr).await.unwrap();
        client
            .write_all(b"CONNECT secret.onion.test:443 HTTP/1.1\r\nHost: secret.onion.test:443\r\n\r\n")
            .await
            .unwrap();
        let mut buf = [0u8; 64];
        let n = client.read(&mut buf).await.unwrap();
        let text = String::from_utf8_lossy(&buf[..n]);
        assert!(text.contains("200 Connection Established"));
    }
}
