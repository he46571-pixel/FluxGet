use crate::models::EngineSettings;
use crate::network_routing::ProxyClientPool;
use crate::probe::client_for_target;
use anyhow::{Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;
use url::Url;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelHubFileItem {
    pub name: String,
    pub path: String,
    pub ext: String,
    pub size: u64,
    pub download_url: String,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub is_model_weight: bool,
    #[serde(default)]
    pub quant_tag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelHubInspectResult {
    pub provider: String,
    pub repo_id: String,
    pub revision_or_tag: String,
    pub title: String,
    pub source_url: String,
    #[serde(default)]
    pub notes: String,
    pub files: Vec<ModelHubFileItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelHubEnqueueRequest {
    pub items: Vec<ModelHubFileItem>,
    #[serde(default)]
    pub save_dir: Option<String>,
    #[serde(default)]
    pub max_connections: Option<u8>,
    #[serde(default)]
    pub proxy_override: Option<String>,
    #[serde(default = "default_true")]
    pub start_immediately: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelHubTarget {
    GitHubRelease {
        owner: String,
        repo: String,
        tag: Option<String>,
    },
    HuggingFace {
        is_dataset: bool,
        repo_id: String,
        revision: String,
    },
}

pub fn parse_model_hub_target(raw: &str) -> Result<ModelHubTarget> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        anyhow::bail!("請輸入 GitHub Releases 或 HuggingFace 模型庫網址 / 代號");
    }

    // Shorthand: gh:owner/repo[@tag]
    if let Some(rest) = trimmed.strip_prefix("gh:") {
        let (repo_part, tag) = match rest.split_once('@') {
            Some((r, t)) => (r, Some(t.trim().to_string()).filter(|s| !s.is_empty())),
            None => (rest, None),
        };
        let parts: Vec<&str> = repo_part.trim_matches('/').split('/').collect();
        if parts.len() >= 2 && !parts[0].is_empty() && !parts[1].is_empty() {
            return Ok(ModelHubTarget::GitHubRelease {
                owner: parts[0].to_string(),
                repo: parts[1].trim_end_matches(".git").to_string(),
                tag,
            });
        }
        anyhow::bail!("無效的 GitHub 簡寫格式（應為 gh:owner/repo）");
    }

    // Shorthand: hf:[datasets/]owner/repo[@rev]
    if let Some(rest) = trimmed.strip_prefix("hf:") {
        let (repo_part, rev) = match rest.split_once('@') {
            Some((r, t)) => (r, t.trim().to_string()),
            None => (rest, "main".to_string()),
        };
        let clean = repo_part.trim_matches('/');
        let (is_dataset, sub) = if let Some(d) = clean.strip_prefix("datasets/") {
            (true, d)
        } else {
            (false, clean)
        };
        let parts: Vec<&str> = sub.split('/').collect();
        if parts.len() >= 2 && !parts[0].is_empty() && !parts[1].is_empty() {
            return Ok(ModelHubTarget::HuggingFace {
                is_dataset,
                repo_id: format!("{}/{}", parts[0], parts[1]),
                revision: if rev.is_empty() { "main".to_string() } else { rev },
            });
        }
        anyhow::bail!("無效的 HuggingFace 簡寫格式（應為 hf:owner/repo）");
    }

    if let Ok(url) = Url::parse(trimmed) {
        let host = url.host_str().unwrap_or("").to_ascii_lowercase();
        let segs: Vec<&str> = url
            .path_segments()
            .map(|s| s.filter(|p| !p.is_empty()).collect())
            .unwrap_or_default();

        if host == "github.com" || host == "www.github.com" {
            if segs.len() >= 2 {
                let owner = segs[0].to_string();
                let repo = segs[1].trim_end_matches(".git").to_string();
                let tag = if segs.len() >= 5 && segs[2] == "releases" && segs[3] == "tag" {
                    Some(segs[4].to_string())
                } else {
                    None
                };
                return Ok(ModelHubTarget::GitHubRelease { owner, repo, tag });
            }
        }

        if host == "huggingface.co" || host == "www.huggingface.co" || host == "hf-mirror.com" {
            if segs.first().copied() == Some("datasets") && segs.len() >= 3 {
                let repo_id = format!("{}/{}", segs[1], segs[2]);
                let rev = if segs.len() >= 5 && (segs[3] == "tree" || segs[3] == "blob") {
                    segs[4].to_string()
                } else {
                    "main".to_string()
                };
                return Ok(ModelHubTarget::HuggingFace {
                    is_dataset: true,
                    repo_id,
                    revision: rev,
                });
            }
            if segs.len() >= 2 {
                let repo_id = format!("{}/{}", segs[0], segs[1]);
                let rev = if segs.len() >= 4 && (segs[2] == "tree" || segs[2] == "blob" || segs[2] == "resolve") {
                    segs[3].to_string()
                } else {
                    "main".to_string()
                };
                return Ok(ModelHubTarget::HuggingFace {
                    is_dataset: false,
                    repo_id,
                    revision: rev,
                });
            }
        }
    }

    // Bare `owner/repo` fallback -> try HuggingFace if model-like, otherwise fail clearly
    let bare: Vec<&str> = trimmed.trim_matches('/').split('/').collect();
    if bare.len() == 2 && !bare[0].is_empty() && !bare[1].is_empty() {
        return Ok(ModelHubTarget::HuggingFace {
            is_dataset: false,
            repo_id: format!("{}/{}", bare[0], bare[1]),
            revision: "main".to_string(),
        });
    }

    anyhow::bail!("無法辨識來源：支援 github.com/.../releases、huggingface.co/owner/repo、gh:owner/repo 或 hf:owner/repo")
}

pub fn extract_quant_tag(filename: &str) -> Option<String> {
    static RE_QUANT: OnceLock<Regex> = OnceLock::new();
    let re = RE_QUANT.get_or_init(|| {
        Regex::new(r"(?i)(?:^|[._-])(IQ[1-4]_(?:XXS|XS|S|M)|Q[2-8]_K_[SML]|Q[2-8]_K|Q[2-8]_[01]|BF16|FP16|FP32|F16|F32|INT8|INT4)(?:[._-]|$)").unwrap()
    });
    re.captures(filename)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_ascii_uppercase())
}

pub fn is_model_weight_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "gguf" | "safetensors" | "bin" | "onnx" | "pt" | "pth" | "ckpt" | "msgpack" | "h5" | "pb" | "tflite" | "mlmodel"
    )
}

fn parse_sha256_checksum_text(text: &str) -> HashMap<String, String> {
    static RE_LINE: OnceLock<Regex> = OnceLock::new();
    static RE_BSD: OnceLock<Regex> = OnceLock::new();
    let re_line = RE_LINE
        .get_or_init(|| Regex::new(r"(?im)^\s*([a-f0-9]{64})\s+\*?([^\r\n]+?)\s*$").unwrap());
    let re_bsd = RE_BSD.get_or_init(|| {
        Regex::new(r"(?im)^\s*SHA256\s*\(([^)]+)\)\s*=\s*([a-f0-9]{64})\s*$").unwrap()
    });

    let mut map = HashMap::new();
    for cap in re_line.captures_iter(text) {
        let hex = cap[1].to_ascii_lowercase();
        let fname = cap[2]
            .trim()
            .rsplit('/')
            .next()
            .unwrap_or(&cap[2])
            .trim()
            .to_string();
        if !fname.is_empty() {
            map.insert(fname, hex);
        }
    }
    for cap in re_bsd.captures_iter(text) {
        let fname = cap[1]
            .trim()
            .rsplit('/')
            .next()
            .unwrap_or(&cap[1])
            .trim()
            .to_string();
        let hex = cap[2].to_ascii_lowercase();
        if !fname.is_empty() {
            map.insert(fname, hex);
        }
    }
    map
}

fn normalize_sha256_hex(raw: &str) -> Option<String> {
    let trimmed = raw.trim().strip_prefix("sha256:").unwrap_or(raw.trim());
    if trimmed.len() == 64 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(trimmed.to_ascii_lowercase())
    } else {
        None
    }
}

// ============================================================================
// GitHub Releases Inspector
// ============================================================================

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    #[serde(default)]
    size: u64,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

async fn inspect_github_release(
    pool: &ProxyClientPool,
    settings: &EngineSettings,
    owner: &str,
    repo: &str,
    tag: Option<&str>,
    proxy_override: Option<&str>,
) -> Result<ModelHubInspectResult> {
    let api_url = match tag {
        Some(t) => format!("https://api.github.com/repos/{owner}/{repo}/releases/tags/{t}"),
        None => format!("https://api.github.com/repos/{owner}/{repo}/releases/latest"),
    };
    let client = client_for_target(pool, settings, &api_url, proxy_override, false, false).await?;

    let resp = client
        .get(&api_url)
        .header("User-Agent", "FluxGet/0.7 ModelHub")
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(15))
        .send()
        .await?;

    let release: GhRelease = if resp.status() == reqwest::StatusCode::NOT_FOUND && tag.is_none() {
        // Fallback to newest release list (handles repos that only publish prereleases)
        let list_url = format!("https://api.github.com/repos/{owner}/{repo}/releases?per_page=1");
        let list_resp = client
            .get(&list_url)
            .header("User-Agent", "FluxGet/0.7 ModelHub")
            .header("Accept", "application/vnd.github+json")
            .timeout(Duration::from_secs(15))
            .send()
            .await?
            .error_for_status()?;
        let items: Vec<GhRelease> = list_resp.json().await?;
        items
            .into_iter()
            .next()
            .context("此 GitHub 儲存庫尚未發佈任何 Release 資產")?
    } else {
        resp.error_for_status()?.json().await?
    };

    let mut hash_map: HashMap<String, String> = release
        .body
        .as_deref()
        .map(parse_sha256_checksum_text)
        .unwrap_or_default();

    // Fetch SHA256SUMS / *.sha256 sidecar asset if small (< 256 KB)
    for asset in &release.assets {
        let lower = asset.name.to_ascii_lowercase();
        if asset.size > 0
            && asset.size <= 256 * 1024
            && (lower == "sha256sums"
                || lower == "sha256sums.txt"
                || lower == "checksums.txt"
                || lower.ends_with(".sha256"))
        {
            if let Ok(sum_resp) = client
                .get(&asset.browser_download_url)
                .header("User-Agent", "FluxGet/0.7 ModelHub")
                .timeout(Duration::from_secs(10))
                .send()
                .await
            {
                if sum_resp.status().is_success() {
                    if let Ok(sum_text) = sum_resp.text().await {
                        let parsed = parse_sha256_checksum_text(&sum_text);
                        if parsed.is_empty() && lower.ends_with(".sha256") {
                            if let Some(hex) = sum_text.split_whitespace().next().and_then(normalize_sha256_hex) {
                                let target_name = asset.name[..asset.name.len() - ".sha256".len()].to_string();
                                hash_map.insert(target_name, hex);
                            }
                        } else {
                            for (k, v) in parsed {
                                hash_map.entry(k).or_insert(v);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut files: Vec<ModelHubFileItem> = release
        .assets
        .into_iter()
        .map(|a| {
            let ext = a
                .name
                .rsplit('.')
                .next()
                .filter(|e| *e != a.name)
                .unwrap_or("")
                .to_ascii_lowercase();
            let sha256 = a
                .digest
                .as_deref()
                .and_then(normalize_sha256_hex)
                .or_else(|| hash_map.get(&a.name).cloned());
            let quant_tag = extract_quant_tag(&a.name);
            let is_weight = is_model_weight_ext(&ext);
            ModelHubFileItem {
                name: a.name.clone(),
                path: a.name,
                ext,
                size: a.size,
                download_url: a.browser_download_url,
                sha256,
                is_model_weight: is_weight,
                quant_tag,
            }
        })
        .collect();

    files.sort_by(|a, b| {
        b.is_model_weight
            .cmp(&a.is_model_weight)
            .then_with(|| b.size.cmp(&a.size))
            .then_with(|| a.name.cmp(&b.name))
    });

    Ok(ModelHubInspectResult {
        provider: "github".to_string(),
        repo_id: format!("{owner}/{repo}"),
        revision_or_tag: release.tag_name.clone(),
        title: release
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("{owner}/{repo} {}", release.tag_name)),
        source_url: if release.html_url.is_empty() {
            format!("https://github.com/{owner}/{repo}/releases/tag/{}", release.tag_name)
        } else {
            release.html_url
        },
        notes: release.body.unwrap_or_default().chars().take(1200).collect(),
        files,
    })
}

// ============================================================================
// HuggingFace Model/Dataset Repo Inspector
// ============================================================================

#[derive(Deserialize)]
struct HfTreeEntry {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    lfs: Option<HfLfsMeta>,
}

#[derive(Deserialize)]
struct HfLfsMeta {
    #[serde(default)]
    oid: String,
    #[serde(default)]
    size: u64,
}

const HF_PATH_ENCODE_SET: &percent_encoding::AsciiSet =
    &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');

fn parse_hf_tree_entries(
    entries: Vec<HfTreeEntry>,
    is_dataset: bool,
    repo_id: &str,
    revision: &str,
) -> Vec<ModelHubFileItem> {
    let prefix = if is_dataset { "datasets/" } else { "" };
    let mut files: Vec<ModelHubFileItem> = entries
        .into_iter()
        .filter(|e| e.kind == "file" && !e.path.trim().is_empty())
        .map(|e| {
            let name = e
                .path
                .rsplit('/')
                .next()
                .unwrap_or(&e.path)
                .to_string();
            let ext = name
                .rsplit('.')
                .next()
                .filter(|x| *x != name)
                .unwrap_or("")
                .to_ascii_lowercase();
            let size = e
                .lfs
                .as_ref()
                .map(|l| l.size)
                .filter(|&s| s > 0)
                .unwrap_or(e.size);
            let sha256 = e
                .lfs
                .as_ref()
                .and_then(|l| normalize_sha256_hex(&l.oid));
            let is_weight = is_model_weight_ext(&ext);
            let quant_tag = extract_quant_tag(&name);
            let encoded_path: String = e
                .path
                .split('/')
                .map(|seg| percent_encoding::utf8_percent_encode(seg, HF_PATH_ENCODE_SET).to_string())
                .collect::<Vec<_>>()
                .join("/");
            let download_url = format!(
                "https://huggingface.co/{prefix}{repo_id}/resolve/{revision}/{encoded_path}?download=true"
            );
            ModelHubFileItem {
                name,
                path: e.path,
                ext,
                size,
                download_url,
                sha256,
                is_model_weight: is_weight,
                quant_tag,
            }
        })
        .collect();

    files.sort_by(|a, b| {
        b.is_model_weight
            .cmp(&a.is_model_weight)
            .then_with(|| b.size.cmp(&a.size))
            .then_with(|| a.path.cmp(&b.path))
    });
    files
}

async fn inspect_huggingface(
    pool: &ProxyClientPool,
    settings: &EngineSettings,
    is_dataset: bool,
    repo_id: &str,
    revision: &str,
    proxy_override: Option<&str>,
) -> Result<ModelHubInspectResult> {
    let kind_seg = if is_dataset { "datasets" } else { "models" };
    let api_url = format!(
        "https://huggingface.co/api/{kind_seg}/{repo_id}/tree/{revision}?recursive=true"
    );
    let client = client_for_target(pool, settings, &api_url, proxy_override, false, false).await?;

    let resp = client
        .get(&api_url)
        .header("User-Agent", "FluxGet/0.7 ModelHub")
        .timeout(Duration::from_secs(20))
        .send()
        .await?
        .error_for_status()
        .with_context(|| format!("無法讀取 HuggingFace 儲存庫 {repo_id} (分支 {revision})"))?;

    let entries: Vec<HfTreeEntry> = resp.json().await?;
    let files = parse_hf_tree_entries(entries, is_dataset, repo_id, revision);
    let prefix = if is_dataset { "datasets/" } else { "" };

    Ok(ModelHubInspectResult {
        provider: "huggingface".to_string(),
        repo_id: repo_id.to_string(),
        revision_or_tag: revision.to_string(),
        title: format!("{repo_id} ({revision})"),
        source_url: format!("https://huggingface.co/{prefix}{repo_id}/tree/{revision}"),
        notes: format!(
            "共偵測到 {} 個檔案（其中 {} 個為模型權重 / 量化檔案，附 LFS SHA-256 自動校驗）",
            files.len(),
            files.iter().filter(|f| f.is_model_weight).count()
        ),
        files,
    })
}

pub async fn inspect_model_hub(
    pool: &ProxyClientPool,
    settings: &EngineSettings,
    url_or_repo: &str,
    proxy_override: Option<&str>,
) -> Result<ModelHubInspectResult> {
    match parse_model_hub_target(url_or_repo)? {
        ModelHubTarget::GitHubRelease { owner, repo, tag } => {
            inspect_github_release(pool, settings, &owner, &repo, tag.as_deref(), proxy_override)
                .await
        }
        ModelHubTarget::HuggingFace {
            is_dataset,
            repo_id,
            revision,
        } => inspect_huggingface(pool, settings, is_dataset, &repo_id, &revision, proxy_override).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_github_and_huggingface_targets() {
        assert_eq!(
            parse_model_hub_target("https://github.com/ggerganov/llama.cpp/releases/tag/b4500").unwrap(),
            ModelHubTarget::GitHubRelease {
                owner: "ggerganov".to_string(),
                repo: "llama.cpp".to_string(),
                tag: Some("b4500".to_string())
            }
        );
        assert_eq!(
            parse_model_hub_target("gh:FluxGet/FluxGet").unwrap(),
            ModelHubTarget::GitHubRelease {
                owner: "FluxGet".to_string(),
                repo: "FluxGet".to_string(),
                tag: None
            }
        );
        assert_eq!(
            parse_model_hub_target("https://huggingface.co/Qwen/Qwen2.5-7B-Instruct-GGUF/tree/main").unwrap(),
            ModelHubTarget::HuggingFace {
                is_dataset: false,
                repo_id: "Qwen/Qwen2.5-7B-Instruct-GGUF".to_string(),
                revision: "main".to_string()
            }
        );
        assert_eq!(
            parse_model_hub_target("hf:datasets/allenai/c4@main").unwrap(),
            ModelHubTarget::HuggingFace {
                is_dataset: true,
                repo_id: "allenai/c4".to_string(),
                revision: "main".to_string()
            }
        );
    }

    #[test]
    fn test_hf_tree_quant_and_sha256sums_parsing() {
        let raw_tree = r#"[
            {"type":"directory","path":"split"},
            {"type":"file","path":"qwen2.5-7b-instruct-q4_k_m.gguf","size":4680000000,"lfs":{"oid":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","size":4680000123}},
            {"type":"file","path":"README.md","size":2048}
        ]"#;
        let entries: Vec<HfTreeEntry> = serde_json::from_str(raw_tree).unwrap();
        let files = parse_hf_tree_entries(entries, false, "Qwen/Qwen2.5-7B-Instruct-GGUF", "main");
        assert_eq!(files.len(), 2);
        assert!(files[0].is_model_weight);
        assert_eq!(files[0].quant_tag.as_deref(), Some("Q4_K_M"));
        assert_eq!(
            files[0].sha256.as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(files[0].size, 4_680_000_123);
        assert!(files[0]
            .download_url
            .ends_with("/resolve/main/qwen2.5-7b-instruct-q4_k_m.gguf?download=true"));

        let sums = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  FluxGet-x64.msi\nSHA256 (FluxGet.exe) = bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\n";
        let map = parse_sha256_checksum_text(sums);
        assert_eq!(
            map.get("FluxGet-x64.msi").map(String::as_str),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(
            map.get("FluxGet.exe").map(String::as_str),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        );
    }
}
