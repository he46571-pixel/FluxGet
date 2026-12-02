use crate::models::{Category, DownloadTask};
use crate::network_routing::ProxyClientPool;
use crate::probe::client_for_target;
use crate::platform::sanitize_windows_filename;
use anyhow::{Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

fn default_true() -> bool {
    true
}

pub const ALLOWLIST_FIX_ACTIONS: &[&str] = &[
    "set_max_connections",
    "enable_gradual_ramp_up",
    "set_proxy",
    "update_headers",
    "enable_insecure_tls",
    "retry_task",
];

pub const ALLOWLIST_CMD_ACTIONS: &[&str] = &[
    "pause_all",
    "resume_all",
    "retry_failed",
    "set_global_speed_limit",
    "set_failed_max_connections",
    "filter_tasks",
    "open_modal",
    "add_task",
    "clean_filename",
];

pub const ALLOWLIST_MODAL_NAMES: &[&str] = &[
    "add",
    "settings",
    "cloud",
    "gdrive",
    "webdav",
    "bt",
    "stats",
    "modelHub",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AiProviderKind {
    #[default]
    Openai,
    Gemini,
    Claude,
    Ollama,
    Custom,
}

impl AiProviderKind {
    pub fn as_db(&self) -> &'static str {
        match self {
            Self::Openai => "openai",
            Self::Gemini => "gemini",
            Self::Claude => "claude",
            Self::Ollama => "ollama",
            Self::Custom => "custom",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "gemini" => Self::Gemini,
            "claude" | "anthropic" => Self::Claude,
            "ollama" => Self::Ollama,
            "custom" => Self::Custom,
            _ => Self::Openai,
        }
    }

    pub fn default_base_url(&self) -> &'static str {
        match self {
            Self::Openai => "https://api.openai.com/v1",
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            Self::Claude => "https://api.anthropic.com/v1",
            Self::Ollama => "http://127.0.0.1:11434",
            Self::Custom => "https://api.openai.com/v1",
        }
    }

    pub fn default_model(&self) -> &'static str {
        match self {
            Self::Openai => "gpt-4o-mini",
            Self::Gemini => "gemini-2.0-flash",
            Self::Claude => "claude-3-5-haiku-latest",
            Self::Ollama => "qwen2.5:7b",
            Self::Custom => "gpt-4o-mini",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProviderConfig {
    pub id: String,
    pub name: String,
    pub provider: AiProviderKind,
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    pub model: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub is_active: bool,
    #[serde(default = "default_true")]
    pub redact_secrets: bool,
    #[serde(default)]
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSuggestedFix {
    pub action: String,
    pub label: String,
    pub description: String,
    #[serde(default)]
    pub max_connections: Option<u8>,
    #[serde(default)]
    pub proxy_override: Option<String>,
    #[serde(default)]
    pub headers: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiDiagnosisResult {
    pub task_id: String,
    pub used_ai: bool,
    pub summary: String,
    pub root_cause: String,
    pub redacted_log_preview: String,
    pub suggested_fixes: Vec<AiSuggestedFix>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiCommandAction {
    pub action: String,
    pub summary: String,
    #[serde(default)]
    pub speed_limit_bps: Option<u64>,
    #[serde(default)]
    pub max_connections: Option<u8>,
    #[serde(default)]
    pub filter_status: Option<String>,
    #[serde(default)]
    pub search_query: Option<String>,
    #[serde(default)]
    pub modal_name: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub executed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanedFilenameResult {
    pub original_filename: String,
    pub suggested_filename: String,
    pub suggested_category: Category,
    pub used_ai: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConnectionTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub message: String,
}

pub fn is_valid_fix_action(action: &str) -> bool {
    ALLOWLIST_FIX_ACTIONS.contains(&action.trim())
}

pub fn is_valid_cmd_action(action: &str) -> bool {
    ALLOWLIST_CMD_ACTIONS.contains(&action.trim())
}

// ============================================================================
// Privacy Redactor (Cookies / Auth / Tokens / Query Secrets / URL Passwords)
// ============================================================================

pub fn redact_sensitive_text(raw: &str) -> String {
    static RE_HEADER: OnceLock<Regex> = OnceLock::new();
    static RE_BEARER_BASIC: OnceLock<Regex> = OnceLock::new();
    static RE_JWT: OnceLock<Regex> = OnceLock::new();
    static RE_QUERY: OnceLock<Regex> = OnceLock::new();
    static RE_URL_CREDS: OnceLock<Regex> = OnceLock::new();

    let re_header = RE_HEADER.get_or_init(|| {
        Regex::new(r"(?im)^((?:cookie|set-cookie|authorization|proxy-authorization|x-api-key|x-auth-token)\s*:\s*)(.+)$").unwrap()
    });
    let re_bearer = RE_BEARER_BASIC.get_or_init(|| {
        Regex::new(r"(?i)\b(Bearer|Basic)\s+([A-Za-z0-9\-._~+/=]{6,})").unwrap()
    });
    let re_jwt = RE_JWT.get_or_init(|| {
        Regex::new(r"\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{6,}\b").unwrap()
    });
    let re_query = RE_QUERY.get_or_init(|| {
        Regex::new(r#"(?i)([?&](?:token|key|api_key|apikey|sig|signature|x-amz-signature|x-amz-credential|x-amz-security-token|password|passwd|secret|auth|access_token|refresh_token|session)=)([^&\s#"']+)"#).unwrap()
    });
    let re_url_creds = RE_URL_CREDS.get_or_init(|| {
        Regex::new(r"([a-zA-Z][a-zA-Z0-9+.-]*://)([^\s/:@]+:[^\s/@]+)@").unwrap()
    });

    let step1 = re_header.replace_all(raw, "${1}[REDACTED]");
    let step2 = re_bearer.replace_all(&step1, "${1} [REDACTED]");
    let step3 = re_jwt.replace_all(&step2, "[REDACTED_JWT]");
    let step4 = re_query.replace_all(&step3, "${1}[REDACTED]");
    re_url_creds.replace_all(&step4, "${1}[REDACTED]@").into_owned()
}

// ============================================================================
// BYOK Provider HTTP Calls
// ============================================================================

async fn call_provider_prompt(
    pool: &ProxyClientPool,
    settings: &crate::models::EngineSettings,
    cfg: &AiProviderConfig,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<String> {
    let base = if cfg.base_url.trim().is_empty() {
        cfg.provider.default_base_url().to_string()
    } else {
        cfg.base_url.trim().trim_end_matches('/').to_string()
    };
    let model = if cfg.model.trim().is_empty() {
        cfg.provider.default_model().to_string()
    } else {
        cfg.model.trim().to_string()
    };

    let client = client_for_target(pool, settings, &base, None, false, false).await?;

    match cfg.provider {
        AiProviderKind::Openai | AiProviderKind::Custom => {
            let endpoint = format!("{base}/chat/completions");
            let mut req = client
                .post(&endpoint)
                .timeout(Duration::from_secs(25))
                .json(&serde_json::json!({
                    "model": model,
                    "temperature": 0.1,
                    "messages": [
                        { "role": "system", "content": system_prompt },
                        { "role": "user", "content": user_prompt }
                    ]
                }));
            if !cfg.api_key.trim().is_empty() {
                req = req.bearer_auth(cfg.api_key.trim());
            }
            let resp = req.send().await?.error_for_status()?;
            let body: serde_json::Value = resp.json().await?;
            body["choices"][0]["message"]["content"]
                .as_str()
                .map(str::to_string)
                .context("AI 回應格式缺少 choices[0].message.content")
        }
        AiProviderKind::Gemini => {
            let endpoint = format!("{base}/models/{model}:generateContent");
            let mut req = client
                .post(&endpoint)
                .timeout(Duration::from_secs(25))
                .json(&serde_json::json!({
                    "systemInstruction": { "parts": [{ "text": system_prompt }] },
                    "contents": [{ "role": "user", "parts": [{ "text": user_prompt }] }],
                    "generationConfig": { "temperature": 0.1 }
                }));
            if !cfg.api_key.trim().is_empty() {
                req = req.header("x-goog-api-key", cfg.api_key.trim());
            }
            let resp = req.send().await?.error_for_status()?;
            let body: serde_json::Value = resp.json().await?;
            body["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .map(str::to_string)
                .context("Gemini 回應格式缺少 candidates[0].content.parts[0].text")
        }
        AiProviderKind::Claude => {
            let endpoint = format!("{base}/messages");
            let mut req = client
                .post(&endpoint)
                .timeout(Duration::from_secs(25))
                .header("anthropic-version", "2023-06-01")
                .json(&serde_json::json!({
                    "model": model,
                    "max_tokens": 1024,
                    "system": system_prompt,
                    "messages": [{ "role": "user", "content": user_prompt }]
                }));
            if !cfg.api_key.trim().is_empty() {
                req = req.header("x-api-key", cfg.api_key.trim());
            }
            let resp = req.send().await?.error_for_status()?;
            let body: serde_json::Value = resp.json().await?;
            body["content"][0]["text"]
                .as_str()
                .map(str::to_string)
                .context("Claude 回應格式缺少 content[0].text")
        }
        AiProviderKind::Ollama => {
            let endpoint = format!("{base}/api/chat");
            let resp = client
                .post(&endpoint)
                .timeout(Duration::from_secs(30))
                .json(&serde_json::json!({
                    "model": model,
                    "stream": false,
                    "messages": [
                        { "role": "system", "content": system_prompt },
                        { "role": "user", "content": user_prompt }
                    ]
                }))
                .send()
                .await?
                .error_for_status()?;
            let body: serde_json::Value = resp.json().await?;
            body["message"]["content"]
                .as_str()
                .or_else(|| body["choices"][0]["message"]["content"].as_str())
                .map(str::to_string)
                .context("Ollama 回應格式缺少 message.content")
        }
    }
}

fn extract_json_object_str(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if let Some(start) = trimmed.find('{') {
        if let Some(end) = trimmed.rfind('}') {
            if end >= start {
                return Some(&trimmed[start..=end]);
            }
        }
    }
    None
}

pub async fn test_provider_connection(
    pool: &ProxyClientPool,
    settings: &crate::models::EngineSettings,
    cfg: &AiProviderConfig,
) -> AiConnectionTestResult {
    let started = Instant::now();
    match call_provider_prompt(
        pool,
        settings,
        cfg,
        "Reply briefly with OK.",
        "Ping connectivity check. Respond with JSON: {\"ok\": true}",
    )
    .await
    {
        Ok(reply) => AiConnectionTestResult {
            ok: true,
            latency_ms: started.elapsed().as_millis() as u64,
            message: format!("連線成功（回應摘要：{}）", reply.chars().take(80).collect::<String>()),
        },
        Err(e) => AiConnectionTestResult {
            ok: false,
            latency_ms: started.elapsed().as_millis() as u64,
            message: format!("連線測試失敗：{e:#}"),
        },
    }
}

// ============================================================================
// #14 AI Network Doctor (Redacted Logs + Allowlisted Fixes)
// ============================================================================

pub fn build_redacted_diagnostic_context(
    task: &DownloadTask,
    logs: &[crate::models::WorkerLogEntry],
    redact: bool,
) -> String {
    let mut raw = String::new();
    raw.push_str(&format!(
        "Task: {} | Status: {:?} | Connections: {}/{} (effective {}) | Proxy: {}\n",
        task.filename,
        task.status,
        task.active_connections,
        task.configured_max_connections,
        task.effective_max_connections,
        task.proxy_override.as_deref().unwrap_or("auto")
    ));
    raw.push_str(&format!("URL: {}\n", task.url));
    if !task.headers.is_empty() {
        for (k, v) in &task.headers {
            raw.push_str(&format!("{k}: {v}\n"));
        }
    }
    if let Some(ref err) = task.error_message {
        raw.push_str(&format!("Error: {err}\n"));
    }
    raw.push_str("--- Recent Logs ---\n");
    let start_idx = logs.len().saturating_sub(25);
    for entry in &logs[start_idx..] {
        raw.push_str(&format!("[{}] {}\n", entry.source, entry.message));
    }
    if redact {
        redact_sensitive_text(&raw)
    } else {
        raw
    }
}

fn heuristic_diagnose(task: &DownloadTask, redacted_preview: String) -> AiDiagnosisResult {
    let err_lower = task
        .error_message
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase()
        + " "
        + &redacted_preview.to_ascii_lowercase();

    let mut fixes = Vec::new();
    let (summary, root_cause) = if err_lower.contains("429")
        || err_lower.contains("503")
        || err_lower.contains("限流")
    {
        fixes.push(AiSuggestedFix {
            action: "set_max_connections".to_string(),
            label: "降為 4 線程並啟用平滑升檔".to_string(),
            description: "降低單一來源併發連線數，避免觸發伺服器或 CDN 速率限制 (429/503)。".to_string(),
            max_connections: Some(4),
            proxy_override: None,
            headers: HashMap::new(),
        });
        fixes.push(AiSuggestedFix {
            action: "enable_gradual_ramp_up".to_string(),
            label: "啟用階梯式平滑升檔".to_string(),
            description: "開啟全域 Gradual Ramp-Up，防止瞬間多線程被防火牆封鎖。".to_string(),
            max_connections: None,
            proxy_override: None,
            headers: HashMap::new(),
        });
        (
            "偵測到伺服器限流或過載保護 (HTTP 429 / 503)".to_string(),
            "併發連線數過高或短時間請求過密，導致遠端 CDN/Origin 暫時拒絕連線。".to_string(),
        )
    } else if err_lower.contains("403") || err_lower.contains("401") {
        let mut hdrs = HashMap::new();
        if let Some(host) = url::Url::parse(&task.url).ok().and_then(|u| u.host_str().map(str::to_string)) {
            hdrs.insert("Referer".to_string(), format!("https://{host}/"));
        }
        fixes.push(AiSuggestedFix {
            action: "update_headers".to_string(),
            label: "補齊瀏覽器 Referer 與 UA 標頭".to_string(),
            description: "為此任務注入同源 Referer，降低防盜鏈阻擋機率；若連結已過期請從來源頁面重新複製。".to_string(),
            max_connections: None,
            proxy_override: None,
            headers: hdrs,
        });
        fixes.push(AiSuggestedFix {
            action: "set_max_connections".to_string(),
            label: "切換單線程重試".to_string(),
            description: "部分簽名直鏈只允許單一併發下載。".to_string(),
            max_connections: Some(1),
            proxy_override: None,
            headers: HashMap::new(),
        });
        (
            "權限驗證失敗或防盜鏈阻擋 (HTTP 401 / 403)".to_string(),
            "可能因簽名 URL 過期、缺少 Cookie / Referer，或伺服器拒絕多線程同時存取同一授權連結。".to_string(),
        )
    } else if err_lower.contains("certificate")
        || err_lower.contains("tls")
        || err_lower.contains("ssl")
        || err_lower.contains("handshake")
    {
        fixes.push(AiSuggestedFix {
            action: "enable_insecure_tls".to_string(),
            label: "僅對此任務寬鬆驗證 TLS 憑證".to_string(),
            description: "注入內部寬鬆 TLS 旗標並重試，適用於自簽憑證 NAS 或內網鏡像站。".to_string(),
            max_connections: None,
            proxy_override: None,
            headers: HashMap::new(),
        });
        (
            "TLS / HTTPS 憑證交握失敗".to_string(),
            "遠端站點使用自簽憑證、憑證過期，或本機代理中間人憑證未受系統信任。".to_string(),
        )
    } else if err_lower.contains("timeout")
        || err_lower.contains("dns")
        || err_lower.contains("connect")
        || err_lower.contains("proxy")
        || err_lower.contains("reset")
    {
        fixes.push(AiSuggestedFix {
            action: "set_proxy".to_string(),
            label: "切換為直連 (direct) 並重試".to_string(),
            description: "排除系統或規則代理不穩造成的連線超時/中斷，改採直連繞過代理。".to_string(),
            max_connections: None,
            proxy_override: Some("direct".to_string()),
            headers: HashMap::new(),
        });
        fixes.push(AiSuggestedFix {
            action: "set_max_connections".to_string(),
            label: "降為 4 線程提升連線穩定性".to_string(),
            description: "減少併發連線以降低弱網或遠端節點掉包率。".to_string(),
            max_connections: Some(4),
            proxy_override: None,
            headers: HashMap::new(),
        });
        (
            "網路連線逾時、DNS 解析失敗或代理通道異常".to_string(),
            "目標主機可達性不穩、DNS 遭到干擾，或目前套用的代理伺服器連線失敗。".to_string(),
        )
    } else {
        fixes.push(AiSuggestedFix {
            action: "set_max_connections".to_string(),
            label: "調整為 4 線程並續傳".to_string(),
            description: "以較穩定的中等線程數重新建立分段連線並從已儲存偏移續傳。".to_string(),
            max_connections: Some(4),
            proxy_override: None,
            headers: HashMap::new(),
        });
        (
            "下載過程中發生異常中斷".to_string(),
            task.error_message
                .clone()
                .unwrap_or_else(|| "遠端連線異常或伺服器提早關閉傳輸串流。".to_string()),
        )
    };

    fixes.push(AiSuggestedFix {
        action: "retry_task".to_string(),
        label: "立即從斷點重試下載".to_string(),
        description: "保留 SQLite WAL 已記錄的位元組進度並立即重新排程下載。".to_string(),
        max_connections: None,
        proxy_override: None,
        headers: HashMap::new(),
    });

    AiDiagnosisResult {
        task_id: task.id.clone(),
        used_ai: false,
        summary,
        root_cause,
        redacted_log_preview: redacted_preview,
        suggested_fixes: fixes,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAiDiagnosisReply {
    #[serde(default)]
    summary: String,
    #[serde(default)]
    root_cause: String,
    #[serde(default)]
    suggested_fixes: Vec<AiSuggestedFix>,
}

pub async fn diagnose_task_with_ai(
    pool: &ProxyClientPool,
    settings: &crate::models::EngineSettings,
    task: &DownloadTask,
    logs: &[crate::models::WorkerLogEntry],
    provider: Option<&AiProviderConfig>,
    use_ai: bool,
) -> AiDiagnosisResult {
    let redacted_preview = build_redacted_diagnostic_context(task, logs, true);
    let fallback = heuristic_diagnose(task, redacted_preview.clone());

    if !use_ai {
        return fallback;
    }
    let Some(cfg) = provider.filter(|p| p.enabled) else {
        return fallback;
    };

    let prompt_context = build_redacted_diagnostic_context(task, logs, cfg.redact_secrets);
    let system_prompt = "You are FluxGet Network Doctor. Analyze the redacted download failure log and return ONLY valid JSON matching: {\"summary\": string, \"rootCause\": string, \"suggestedFixes\": [{\"action\": one of [\"set_max_connections\",\"enable_gradual_ramp_up\",\"set_proxy\",\"update_headers\",\"enable_insecure_tls\",\"retry_task\"], \"label\": string, \"description\": string, \"maxConnections\": number|null, \"proxyOverride\": string|null, \"headers\": object}]}. Respond in Traditional Chinese (zh-TW). Keep fixes safe and conservative.";

    if let Ok(raw_reply) = call_provider_prompt(pool, settings, cfg, system_prompt, &prompt_context).await {
        if let Some(json_str) = extract_json_object_str(&raw_reply) {
            if let Ok(parsed) = serde_json::from_str::<RawAiDiagnosisReply>(json_str) {
                let mut valid_fixes: Vec<AiSuggestedFix> = parsed
                    .suggested_fixes
                    .into_iter()
                    .filter(|f| is_valid_fix_action(&f.action))
                    .map(|mut f| {
                        if let Some(mc) = f.max_connections {
                            f.max_connections = Some(mc.clamp(1, 64));
                        }
                        f
                    })
                    .collect();
                if valid_fixes.is_empty() {
                    valid_fixes = fallback.suggested_fixes;
                }
                return AiDiagnosisResult {
                    task_id: task.id.clone(),
                    used_ai: true,
                    summary: if parsed.summary.trim().is_empty() {
                        fallback.summary
                    } else {
                        parsed.summary
                    },
                    root_cause: if parsed.root_cause.trim().is_empty() {
                        fallback.root_cause
                    } else {
                        parsed.root_cause
                    },
                    redacted_log_preview: redacted_preview,
                    suggested_fixes: valid_fixes,
                };
            }
        }
    }

    fallback
}

// ============================================================================
// #15 Ctrl+K Natural-Language Command Bar Parser & Smart Filename Cleaner
// ============================================================================

fn parse_speed_bps_from_text(lower: &str) -> Option<u64> {
    static RE_SPEED: OnceLock<Regex> = OnceLock::new();
    let re = RE_SPEED.get_or_init(|| {
        Regex::new(r"(?i)(\d+(?:\.\d+)?)\s*(k|kb|m|mb|g|gb)(?:/?s|ps)?").unwrap()
    });
    let caps = re.captures(lower)?;
    let num: f64 = caps.get(1)?.as_str().parse().ok()?;
    let unit = caps.get(2)?.as_str().to_ascii_lowercase();
    let mult = match unit.as_str() {
        "k" | "kb" => 1024.0,
        "m" | "mb" => 1024.0 * 1024.0,
        "g" | "gb" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((num * mult) as u64)
}

fn parse_thread_count_from_text(lower: &str) -> Option<u8> {
    static RE_THREADS: OnceLock<Regex> = OnceLock::new();
    let re = RE_THREADS.get_or_init(|| {
        Regex::new(r"(?i)(\d{1,2})\s*(?:線程|執行緒|連線|threads?|connections?|conn)").unwrap()
    });
    let caps = re.captures(lower)?;
    let n: u8 = caps.get(1)?.as_str().parse().ok()?;
    Some(n.clamp(1, 64))
}

pub fn deterministic_parse_command(raw_input: &str) -> Option<AiCommandAction> {
    let trimmed = raw_input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();

    // Direct URL paste -> add_task
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(AiCommandAction {
            action: "add_task".to_string(),
            summary: format!("新增下載任務：{trimmed}"),
            speed_limit_bps: None,
            max_connections: None,
            filter_status: None,
            search_query: None,
            modal_name: None,
            url: Some(trimmed.to_string()),
            executed: false,
        });
    }

    if lower.contains("pause all") || lower.contains("全部暫停") || lower.contains("暫停全部") || lower.contains("暫停所有") {
        return Some(AiCommandAction {
            action: "pause_all".to_string(),
            summary: "暫停全部下載中與排隊任務".to_string(),
            speed_limit_bps: None,
            max_connections: None,
            filter_status: None,
            search_query: None,
            modal_name: None,
            url: None,
            executed: false,
        });
    }

    if lower.contains("resume all") || lower.contains("全部繼續") || lower.contains("全部恢復") || lower.contains("恢復所有") {
        return Some(AiCommandAction {
            action: "resume_all".to_string(),
            summary: "恢復全部暫停任務".to_string(),
            speed_limit_bps: None,
            max_connections: None,
            filter_status: None,
            search_query: None,
            modal_name: None,
            url: None,
            executed: false,
        });
    }

    if (lower.contains("失敗") || lower.contains("error") || lower.contains("failed"))
        && (lower.contains("線程") || lower.contains("執行緒") || lower.contains("threads") || lower.contains("connections"))
    {
        if let Some(n) = parse_thread_count_from_text(&lower) {
            return Some(AiCommandAction {
                action: "set_failed_max_connections".to_string(),
                summary: format!("將所有失敗任務調整為 {n} 線程"),
                speed_limit_bps: None,
                max_connections: Some(n),
                filter_status: None,
                search_query: None,
                modal_name: None,
                url: None,
                executed: false,
            });
        }
    }

    if lower.contains("retry failed") || lower.contains("重試失敗") || lower.contains("全部重試") {
        return Some(AiCommandAction {
            action: "retry_failed".to_string(),
            summary: "重試所有失敗或錯誤任務".to_string(),
            speed_limit_bps: None,
            max_connections: None,
            filter_status: None,
            search_query: None,
            modal_name: None,
            url: None,
            executed: false,
        });
    }

    if lower.contains("取消限速") || lower.contains("不限速") || lower.contains("unlimited") {
        return Some(AiCommandAction {
            action: "set_global_speed_limit".to_string(),
            summary: "解除全域下載速度上限".to_string(),
            speed_limit_bps: Some(0),
            max_connections: None,
            filter_status: None,
            search_query: None,
            modal_name: None,
            url: None,
            executed: false,
        });
    }

    if lower.contains("限速") || lower.contains("limit") || lower.contains("throttle") {
        if let Some(bps) = parse_speed_bps_from_text(&lower) {
            return Some(AiCommandAction {
                action: "set_global_speed_limit".to_string(),
                summary: format!("設定全域下載限速為 {:.2} MB/s", bps as f64 / 1_048_576.0),
                speed_limit_bps: Some(bps),
                max_connections: None,
                filter_status: None,
                search_query: None,
                modal_name: None,
                url: None,
                executed: false,
            });
        }
    }

    // Open specific modals
    let modal = if lower.contains("model hub") || lower.contains("huggingface") || lower.contains("模型") || lower.contains("github release") {
        Some(("modelHub", "開啟 Model Hub 模型與 Release 通道"))
    } else if lower.contains("settings") || lower.contains("設定") || lower.contains("代理") || lower.contains("doh") {
        Some(("settings", "開啟系統與網路設定"))
    } else if lower.contains("cloud") || lower.contains("雲端總管") || lower.contains("瀏覽雲端") {
        Some(("cloud", "開啟統一雲端檔案總管"))
    } else if lower.contains("gdrive") || lower.contains("google drive") {
        Some(("gdrive", "開啟 Google Drive 連線視窗"))
    } else if lower.contains("webdav") {
        Some(("webdav", "開啟 WebDAV 連線視窗"))
    } else if lower.contains("torrent") || lower.contains("magnet") || lower.contains("種子") || lower == "bt" {
        Some(("bt", "開啟 BitTorrent / 磁力下載視窗"))
    } else if lower.contains("統計") || lower.contains("stats") {
        Some(("stats", "開啟流量統計面板"))
    } else if lower == "add" || lower.contains("新增下載") || lower.contains("new task") {
        Some(("add", "開啟新增下載視窗"))
    } else {
        None
    };

    if let Some((modal_name, summary)) = modal {
        return Some(AiCommandAction {
            action: "open_modal".to_string(),
            summary: summary.to_string(),
            speed_limit_bps: None,
            max_connections: None,
            filter_status: None,
            search_query: None,
            modal_name: Some(modal_name.to_string()),
            url: None,
            executed: false,
        });
    }

    // Filter keywords
    if lower == "失敗" || lower == "錯誤" || lower == "error" || lower == "failed" {
        return Some(AiCommandAction {
            action: "filter_tasks".to_string(),
            summary: "篩選失敗任務".to_string(),
            speed_limit_bps: None,
            max_connections: None,
            filter_status: Some("error".to_string()),
            search_query: None,
            modal_name: None,
            url: None,
            executed: false,
        });
    }
    if lower == "下載中" || lower == "downloading" {
        return Some(AiCommandAction {
            action: "filter_tasks".to_string(),
            summary: "篩選下載中任務".to_string(),
            speed_limit_bps: None,
            max_connections: None,
            filter_status: Some("downloading".to_string()),
            search_query: None,
            modal_name: None,
            url: None,
            executed: false,
        });
    }
    if lower == "已完成" || lower == "completed" {
        return Some(AiCommandAction {
            action: "filter_tasks".to_string(),
            summary: "篩選已完成任務".to_string(),
            speed_limit_bps: None,
            max_connections: None,
            filter_status: Some("completed".to_string()),
            search_query: None,
            modal_name: None,
            url: None,
            executed: false,
        });
    }

    None
}

pub async fn parse_natural_command_with_ai(
    pool: &ProxyClientPool,
    settings: &crate::models::EngineSettings,
    input: &str,
    provider: Option<&AiProviderConfig>,
    use_ai: bool,
) -> AiCommandAction {
    if let Some(matched) = deterministic_parse_command(input) {
        return matched;
    }

    let trimmed = input.trim();
    if use_ai && !trimmed.is_empty() {
        if let Some(cfg) = provider.filter(|p| p.enabled) {
            let system_prompt = "You are FluxGet Command Bar parser. Map the user's request to ONLY ONE allowlisted JSON command: {\"action\": one of [\"pause_all\",\"resume_all\",\"retry_failed\",\"set_global_speed_limit\",\"set_failed_max_connections\",\"filter_tasks\",\"open_modal\",\"add_task\",\"clean_filename\"], \"summary\": string, \"speedLimitBps\": number|null, \"maxConnections\": number|null, \"filterStatus\": string|null, \"searchQuery\": string|null, \"modalName\": one of [\"add\",\"settings\",\"cloud\",\"gdrive\",\"webdav\",\"bt\",\"stats\",\"modelHub\"]|null, \"url\": string|null}.";
            let safe_input = if cfg.redact_secrets {
                redact_sensitive_text(trimmed)
            } else {
                trimmed.to_string()
            };
            if let Ok(reply) = call_provider_prompt(pool, settings, cfg, system_prompt, &safe_input).await {
                if let Some(json_str) = extract_json_object_str(&reply) {
                    if let Ok(mut parsed) = serde_json::from_str::<AiCommandAction>(json_str) {
                        if is_valid_cmd_action(&parsed.action) {
                            if let Some(mc) = parsed.max_connections {
                                parsed.max_connections = Some(mc.clamp(1, 64));
                            }
                            if let Some(ref mn) = parsed.modal_name {
                                if !ALLOWLIST_MODAL_NAMES.contains(&mn.as_str()) {
                                    parsed.modal_name = None;
                                }
                            }
                            parsed.executed = false;
                            return parsed;
                        }
                    }
                }
            }
        }
    }

    AiCommandAction {
        action: "filter_tasks".to_string(),
        summary: format!("搜尋任務：「{trimmed}」"),
        speed_limit_bps: None,
        max_connections: None,
        filter_status: None,
        search_query: Some(trimmed.to_string()),
        modal_name: None,
        url: None,
        executed: false,
    }
}

// ============================================================================
// Smart Filename Cleaning & Categorization
// ============================================================================

pub fn heuristic_clean_filename(
    raw_filename: &str,
    url: Option<&str>,
    page_title: Option<&str>,
) -> CleanedFilenameResult {
    static RE_MULTI_SPACE: OnceLock<Regex> = OnceLock::new();
    static RE_LEADING_SITE_TAG: OnceLock<Regex> = OnceLock::new();

    let orig = raw_filename.trim().to_string();
    let mut name = orig
        .split('?')
        .next()
        .unwrap_or(&orig)
        .split('#')
        .next()
        .unwrap_or(&orig)
        .to_string();
    name = percent_encoding::percent_decode_str(&name)
        .decode_utf8_lossy()
        .to_string();

    let re_tag = RE_LEADING_SITE_TAG.get_or_init(|| {
        Regex::new(r"^(?:\[[^\]]{2,32}\]|【[^】]{2,32}】)\s*[-_]?\s*").unwrap()
    });
    let re_space = RE_MULTI_SPACE.get_or_init(|| Regex::new(r"\s{2,}").unwrap());

    // Strip redundant leading site tags unless filename becomes too short
    let stripped = re_tag.replace(&name, "").to_string();
    if stripped.len() >= 6 {
        name = stripped;
    }

    // Preserve extension if missing when page_title has a descriptive fallback
    if (name.is_empty() || name == "download" || name == "download.bin" || name == "file")
        && page_title.is_some_and(|t| !t.trim().is_empty())
    {
        let title_clean = sanitize_windows_filename(page_title.unwrap_or("download"));
        let ext = orig.rsplit('.').next().filter(|e| e.len() <= 8).unwrap_or("bin");
        if !title_clean.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
            name = format!("{title_clean}.{ext}");
        } else {
            name = title_clean;
        }
    }

    name = re_space.replace_all(&name, " ").trim().to_string();
    let safe = sanitize_windows_filename(&name);
    let category = Category::from_filename(&safe);

    let _ = url;
    CleanedFilenameResult {
        original_filename: orig,
        suggested_filename: safe,
        suggested_category: category,
        used_ai: false,
        reason: "規則清理：已移除網址查詢殘留、重複網站標籤並校驗 Windows NTFS 安全字元".to_string(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCleanReply {
    suggested_filename: String,
    #[serde(default)]
    reason: String,
}

pub async fn clean_filename_with_ai(
    pool: &ProxyClientPool,
    settings: &crate::models::EngineSettings,
    filename: &str,
    url: Option<&str>,
    page_title: Option<&str>,
    provider: Option<&AiProviderConfig>,
    use_ai: bool,
) -> CleanedFilenameResult {
    let fallback = heuristic_clean_filename(filename, url, page_title);
    if !use_ai {
        return fallback;
    }
    let Some(cfg) = provider.filter(|p| p.enabled) else {
        return fallback;
    };

    let safe_url = url.map(redact_sensitive_text).unwrap_or_default();
    let safe_title = page_title.unwrap_or("");
    let user_prompt = format!(
        "Original filename: {}\nPage title: {}\nRedacted URL: {}",
        fallback.original_filename, safe_title, safe_url
    );
    let system_prompt = "Clean the download filename into a clear Windows-safe filename while strictly preserving the original file extension (e.g. .zip, .gguf, .exe, .tar.gz). Respond ONLY with JSON: {\"suggestedFilename\": string, \"reason\": string}.";

    if let Ok(reply) = call_provider_prompt(pool, settings, cfg, system_prompt, &user_prompt).await {
        if let Some(json_str) = extract_json_object_str(&reply) {
            if let Ok(parsed) = serde_json::from_str::<RawCleanReply>(json_str) {
                let cleaned = sanitize_windows_filename(&parsed.suggested_filename);
                if !cleaned.is_empty() && cleaned != "download.bin" {
                    return CleanedFilenameResult {
                        original_filename: fallback.original_filename,
                        suggested_category: Category::from_filename(&cleaned),
                        suggested_filename: cleaned,
                        used_ai: true,
                        reason: if parsed.reason.trim().is_empty() {
                            "AI 智慧語義清理完成".to_string()
                        } else {
                            parsed.reason
                        },
                    };
                }
            }
        }
    }

    fallback
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::TaskStatus;

    #[test]
    fn test_privacy_redactor_masks_cookies_auth_jwt_and_query_secrets() {
        let raw = "\
Cookie: session_id=supersecretcookie123; theme=dark\n\
Authorization: Bearer sk-live-secret999999\n\
X-Api-Key: my-key-123\n\
URL: https://alice:mypassword@cdn.example.com/file.bin?token=abc123&X-Amz-Signature=deadbeef&dl=1\n\
JWT: eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTYifQ.somesig12345\n";

        let redacted = redact_sensitive_text(raw);
        assert!(!redacted.contains("supersecretcookie123"));
        assert!(!redacted.contains("sk-live-secret999999"));
        assert!(!redacted.contains("my-key-123"));
        assert!(!redacted.contains("mypassword"));
        assert!(!redacted.contains("abc123"));
        assert!(!redacted.contains("deadbeef"));
        assert!(!redacted.contains("somesig12345"));
        assert!(redacted.contains("dl=1"));
        assert!(redacted.contains("[REDACTED]"));
        assert!(redacted.contains("[REDACTED_JWT]"));
    }

    #[test]
    fn test_natural_language_command_parser_allowlist() {
        let a1 = deterministic_parse_command("全部暫停").unwrap();
        assert_eq!(a1.action, "pause_all");
        assert!(is_valid_cmd_action(&a1.action));

        let a2 = deterministic_parse_command("限速 5MB/s").unwrap();
        assert_eq!(a2.action, "set_global_speed_limit");
        assert_eq!(a2.speed_limit_bps, Some(5 * 1024 * 1024));

        let a3 = deterministic_parse_command("失敗任務改 4 線程").unwrap();
        assert_eq!(a3.action, "set_failed_max_connections");
        assert_eq!(a3.max_connections, Some(4));

        let a4 = deterministic_parse_command("開啟 Model Hub").unwrap();
        assert_eq!(a4.action, "open_modal");
        assert_eq!(a4.modal_name.as_deref(), Some("modelHub"));

        assert!(!is_valid_fix_action("run_arbitrary_shell"));
        assert!(is_valid_fix_action("set_max_connections"));
    }

    #[test]
    fn test_heuristic_diagnose_and_filename_cleaner() {
        let mut task = DownloadTask {
            id: "t-err".to_string(),
            url: "https://cdn.example.com/file.zip?token=secret999".to_string(),
            final_url: "https://cdn.example.com/file.zip".to_string(),
            domain: "cdn.example.com".to_string(),
            filename: "[ExampleSite] My%20Model_Q4_K_M.gguf?download=1".to_string(),
            save_dir: "/tmp".to_string(),
            category: Category::Other,
            total_bytes: 0,
            downloaded_bytes: 0,
            speed_bps: 0,
            eta_seconds: None,
            status: TaskStatus::Error,
            supports_range: false,
            sparse_allocated: false,
            etag: None,
            last_modified: None,
            mime_type: None,
            configured_max_connections: 16,
            effective_max_connections: 16,
            active_connections: 0,
            force_max_connections: false,
            speed_limit_bps: 0,
            headers: HashMap::from([("Cookie".to_string(), "sid=topsecret".to_string())]),
            expected_sha256: None,
            computed_sha256: None,
            sha256_verified: None,
            expected_hash: None,
            computed_hash: None,
            hash_verified: None,
            hash_algorithm: None,
            network_interrupted: false,
            anti_ban_triggered: false,
            anti_ban_note: None,
            dynamic_splits_count: 0,
            error_message: Some("HTTP 429 Too Many Requests".to_string()),
            created_at_ms: 1,
            completed_at_ms: None,
            segments: Vec::new(),
            media_options: None,
            auto_upload: None,
            auto_upload_status: None,
            auto_upload_note: None,
            defender_scan_status: None,
            defender_scan_note: None,
            motw_applied: None,
            proxy_override: None,
            mirror_urls: Vec::new(),
        };
        let preview = build_redacted_diagnostic_context(&task, &[], true);
        assert!(!preview.contains("topsecret"));
        assert!(!preview.contains("secret999"));
        let diag = heuristic_diagnose(&task, preview);
        assert!(diag.suggested_fixes.iter().any(|f| f.action == "set_max_connections"));

        let cleaned = heuristic_clean_filename(&task.filename, None, None);
        assert_eq!(cleaned.suggested_filename, "My Model_Q4_K_M.gguf");
        task.filename = cleaned.suggested_filename;
    }
}
