use crate::models::Category;
use crate::platform::sanitize_windows_filename;
use crate::probe::build_http_client;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use url::Url;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrabbedLinkItem {
    pub url: String,
    pub filename: String,
    pub ext: String,
    pub group: String,
    pub category: Category,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub source_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteGrabResult {
    pub page_url: String,
    pub page_title: String,
    #[serde(default)]
    pub detected_engine: String,
    #[serde(default)]
    pub available_exts: Vec<String>,
    pub items: Vec<GrabbedLinkItem>,
}

#[derive(Debug, Deserialize)]
struct OpenListListResponse {
    code: i64,
    #[serde(default)]
    message: String,
    data: Option<OpenListListData>,
}

#[derive(Debug, Deserialize)]
struct OpenListListData {
    #[serde(default)]
    content: Vec<OpenListEntry>,
}

#[derive(Debug, Deserialize)]
struct OpenListEntry {
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    is_dir: bool,
    #[serde(default)]
    sign: String,
    #[serde(default)]
    raw_url: String,
}

fn classify_grab_group(ext: &str) -> (&'static str, Category) {
    match ext {
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "zst" => {
            ("archive", Category::Archive)
        }
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "flv" | "m4v" | "ts" | "m3u8" | "mpd" => {
            ("video", Category::Video)
        }
        "mp3" | "flac" | "wav" | "aac" | "ogg" | "m4a" | "opus" => ("audio", Category::Audio),
        "exe" | "msi" | "msix" | "apk" | "dmg" | "deb" | "rpm" | "appimage" => {
            ("application", Category::Application)
        }
        "iso" | "img" | "vhd" | "vhdx" => ("diskImage", Category::DiskImage),
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "epub" | "txt" | "csv"
        | "json" | "md" | "srt" | "ass" | "vtt" => ("document", Category::Document),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" | "ico" | "avif" => {
            ("image", Category::Other)
        }
        _ => ("other", Category::Other),
    }
}

fn extract_title(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    if let Some(start) = lower.find("<title") {
        if let Some(gt) = lower[start..].find('>') {
            let content_start = start + gt + 1;
            if let Some(end) = lower[content_start..].find("</title>") {
                return html[content_start..content_start + end]
                    .trim()
                    .replace(['\r', '\n'], " ");
            }
        }
    }
    String::new()
}

fn extract_attr_and_inline_urls(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lower = html.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let orig_bytes = html.as_bytes();

    for attr in ["href=", "src=", "data-src=", "poster=", "data-url=", "data-href="] {
        let mut idx = 0usize;
        while let Some(found) = lower[idx..].find(attr) {
            let pos = idx + found + attr.len();
            idx = pos;
            if pos >= bytes.len() {
                break;
            }
            let quote = bytes[pos];
            if quote == b'"' || quote == b'\'' {
                let val_start = pos + 1;
                if let Some(end_rel) = bytes[val_start..].iter().position(|&b| b == quote) {
                    if end_rel > 0 && end_rel <= 2048 {
                        if let Ok(s) = std::str::from_utf8(&orig_bytes[val_start..val_start + end_rel])
                        {
                            out.push(s.trim().to_string());
                        }
                    }
                    idx = val_start + end_rel + 1;
                }
            }
        }
    }

    // Also capture direct https://... or http://... links embedded in inline JS/JSON
    let mut search_idx = 0usize;
    while let Some(rel) = html[search_idx..].find("http") {
        let abs = search_idx + rel;
        let rest = &html[abs..];
        if rest.starts_with("http://") || rest.starts_with("https://") {
            let end_rel = rest
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '\\' | ')' | ']')
                })
                .unwrap_or(rest.len().min(512));
            let candidate = &rest[..end_rel.min(512)];
            if candidate.len() > 10 {
                out.push(candidate.to_string());
            }
            search_idx = abs + end_rel.max(4);
        } else {
            search_idx = abs + 4;
        }
    }

    out
}

fn is_skipped_web_asset_ext(ext: &str) -> bool {
    matches!(
        ext,
        "html"
            | "htm"
            | "php"
            | "asp"
            | "aspx"
            | "jsp"
            | "css"
            | "js"
            | "mjs"
            | "woff"
            | "woff2"
            | "ttf"
            | "eot"
            | "map"
    )
}

pub fn normalize_openlist_start_path(url: &Url) -> String {
    let raw = if let Some(frag) = url.fragment().filter(|f| f.starts_with('/')) {
        frag.to_string()
    } else {
        url.path().to_string()
    };
    let decoded = percent_encoding::percent_decode_str(&raw)
        .decode_utf8_lossy()
        .to_string();
    let trimmed = decoded.trim();
    let without_d = if trimmed == "/d" {
        "/"
    } else if let Some(rest) = trimmed.strip_prefix("/d/") {
        rest
    } else {
        trimmed
    };
    let clean: Vec<&str> = without_d
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if clean.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", clean.join("/"))
    }
}

const OPENLIST_SEGMENT_ENCODE_SET: &percent_encoding::AsciiSet =
    &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');

fn build_openlist_download_url(
    origin: &Url,
    full_path: &str,
    entry: &OpenListEntry,
) -> Option<String> {
    let raw = entry.raw_url.trim();
    if raw.starts_with("http://") || raw.starts_with("https://") {
        return Some(raw.to_string());
    }
    let mut url = origin.clone();
    let mut dl_path = String::from("/d");
    for seg in full_path.split('/').filter(|s| !s.is_empty()) {
        dl_path.push('/');
        dl_path.push_str(
            &percent_encoding::utf8_percent_encode(seg, OPENLIST_SEGMENT_ENCODE_SET)
                .to_string(),
        );
    }
    url.set_path(&dl_path);
    url.set_query(None);
    if !entry.sign.trim().is_empty() {
        url.query_pairs_mut().append_pair("sign", entry.sign.trim());
    }
    Some(url.to_string())
}

fn looks_like_openlist_html(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    lower.contains("openlist")
        || lower.contains("alist")
        || lower.contains("<div id=\"root\"></div>")
}

async fn try_crawl_openlist(
    client: &reqwest::Client,
    base_url: &Url,
    headers: &HashMap<String, String>,
    password: &str,
    max_depth: u8,
) -> Result<Option<Vec<GrabbedLinkItem>>> {
    let mut origin = base_url.clone();
    origin.set_path("/");
    origin.set_query(None);
    origin.set_fragment(None);
    let api_list_url = origin.join("/api/fs/list")?;

    let start_path = normalize_openlist_start_path(base_url);
    let depth_limit = max_depth.min(3);
    let max_dirs_visited = 45usize;
    let max_items = 2000usize;

    let mut queue = VecDeque::new();
    queue.push_back((start_path.clone(), 0u8));
    let mut visited_dirs = HashSet::new();
    let mut items = Vec::new();
    let mut seen_urls = HashSet::new();

    while let Some((cur_path, depth)) = queue.pop_front() {
        if !visited_dirs.insert(cur_path.clone()) || visited_dirs.len() > max_dirs_visited {
            continue;
        }
        let body = serde_json::json!({
            "path": cur_path,
            "password": password,
            "page": 1,
            "per_page": 0,
            "refresh": false,
        });
        let mut req = client.post(api_list_url.clone()).json(&body);
        for (k, v) in headers {
            if !k.trim().is_empty() && !v.trim().is_empty() {
                req = req.header(k.trim(), v.trim());
            }
        }
        let resp = match req.send().await {
            Ok(r) if r.status().is_success() => r,
            _ if depth == 0 => return Ok(None),
            _ => continue,
        };
        let parsed: OpenListListResponse = match resp.json().await {
            Ok(p) => p,
            Err(_) if depth == 0 => return Ok(None),
            Err(_) => continue,
        };

        if parsed.code != 200 {
            if depth == 0 {
                if parsed.code == 403
                    || parsed.message.to_ascii_lowercase().contains("password")
                {
                    anyhow::bail!(
                        "此 OpenList / Alist 目錄需要訪問密碼（{}），請於進階爬蟲選項輸入密碼後重試",
                        parsed.message
                    );
                }
                anyhow::bail!("OpenList / Alist 目錄讀取失敗 ({}): {}", parsed.code, parsed.message);
            }
            continue;
        }

        let entries = parsed.data.map(|d| d.content).unwrap_or_default();
        for entry in entries {
            if items.len() >= max_items {
                break;
            }
            let child_path = if cur_path == "/" {
                format!("/{}", entry.name)
            } else {
                format!("{}/{}", cur_path.trim_end_matches('/'), entry.name)
            };

            if entry.is_dir {
                if depth < depth_limit {
                    queue.push_back((child_path, depth + 1));
                }
                continue;
            }

            let ext = entry
                .name
                .rsplit('.')
                .next()
                .filter(|e| *e != entry.name && e.len() <= 10)
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            if ext.is_empty() || is_skipped_web_asset_ext(&ext) {
                continue;
            }

            let Some(dl_url) = build_openlist_download_url(&origin, &child_path, &entry) else {
                continue;
            };
            if !seen_urls.insert(dl_url.clone()) {
                continue;
            }
            let (group, category) = classify_grab_group(&ext);
            items.push(GrabbedLinkItem {
                url: dl_url,
                filename: sanitize_windows_filename(&entry.name),
                ext,
                group: group.to_string(),
                category,
                size_bytes: Some(entry.size),
                source_path: Some(cur_path.clone()),
            });
        }

        if visited_dirs.len() > 5 {
            tokio::time::sleep(std::time::Duration::from_millis(35)).await;
        }
    }

    Ok(Some(items))
}

pub async fn grab_page_links(
    page_url: &str,
    headers: &HashMap<String, String>,
    password: Option<&str>,
    max_depth: u8,
    _system_proxy: Option<&str>,
) -> Result<SiteGrabResult> {
    let trimmed = page_url.trim();
    let base_url = Url::parse(trimmed)?;
    let client = build_http_client()?;

    let mut req = client.get(base_url.clone());
    for (k, v) in headers {
        if !k.trim().is_empty() && !v.trim().is_empty() {
            req = req.header(k.trim(), v.trim());
        }
    }

    let resp = req.send().await?.error_for_status()?;
    let final_url = resp.url().clone();
    let html = resp.text().await?;
    let page_title = extract_title(&html);

    let mut items = Vec::new();
    let mut detected_engine = "html".to_string();

    let pw = password.unwrap_or("").trim();
    if looks_like_openlist_html(&html) {
        if let Some(openlist_items) =
            try_crawl_openlist(&client, &final_url, headers, pw, max_depth).await?
        {
            items = openlist_items;
            detected_engine = "openlist".to_string();
        }
    }

    if detected_engine != "openlist" {
        let raw_urls = extract_attr_and_inline_urls(&html);
        let mut seen = HashSet::new();

        for raw in raw_urls {
            if raw.is_empty()
                || raw.starts_with('#')
                || raw.starts_with("javascript:")
                || raw.starts_with("mailto:")
                || raw.starts_with("data:")
            {
                continue;
            }
            let Ok(resolved) = final_url.join(&raw) else {
                continue;
            };
            if resolved.scheme() != "http" && resolved.scheme() != "https" {
                continue;
            }
            let full = resolved.to_string();
            if !seen.insert(full.clone()) {
                continue;
            }

            let last_seg = resolved
                .path_segments()
                .and_then(|mut s| s.rfind(|seg| !seg.is_empty()))
                .unwrap_or("");
            let decoded = percent_encoding::percent_decode_str(last_seg)
                .decode_utf8_lossy()
                .to_string();

            let ext = decoded
                .rsplit('.')
                .next()
                .filter(|e| *e != decoded && e.len() <= 10)
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();

            if ext.is_empty() || is_skipped_web_asset_ext(&ext) {
                continue;
            }

            let (group, category) = classify_grab_group(&ext);
            let filename = sanitize_windows_filename(&decoded);
            items.push(GrabbedLinkItem {
                url: full,
                filename,
                ext,
                group: group.to_string(),
                category,
                size_bytes: None,
                source_path: None,
            });
        }

        // Fallback probe for OpenList/Alist even if custom HTML title/theme hides keywords
        if items.is_empty() {
            if let Some(openlist_items) =
                try_crawl_openlist(&client, &final_url, headers, pw, max_depth).await?
            {
                items = openlist_items;
                detected_engine = "openlist".to_string();
            }
        }
    }

    let ext_set: BTreeSet<String> = items.iter().map(|it| it.ext.clone()).collect();
    let available_exts: Vec<String> = ext_set.into_iter().collect();

    Ok(SiteGrabResult {
        page_url: final_url.to_string(),
        page_title,
        detected_engine,
        available_exts,
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_openlist_start_path_normalization() {
        let u1 = Url::parse("https://openlist.chenqunxue.com/").unwrap();
        assert_eq!(normalize_openlist_start_path(&u1), "/");

        let u2 = Url::parse("https://openlist.chenqunxue.com/%E9%AB%98%E6%B8%85%E9%9B%BB%E5%BD%B1/").unwrap();
        assert_eq!(normalize_openlist_start_path(&u2), "/高清電影");

        let u3 = Url::parse("https://openlist.example.com/#/d/Movies/2026").unwrap();
        assert_eq!(normalize_openlist_start_path(&u3), "/Movies/2026");
    }

    #[test]
    fn test_inline_url_extraction() {
        let html = r#"<script>window.files=["https://cdn.example.com/a/movie_4k.mkv","https://cdn.example.com/a/sub.srt"];</script><a href="/dl/app.zip">dl</a>"#;
        let urls = extract_attr_and_inline_urls(html);
        assert!(urls.iter().any(|u| u.ends_with(".mkv")));
        assert!(urls.iter().any(|u| u.ends_with(".srt")));
        assert!(urls.iter().any(|u| u == "/dl/app.zip"));
    }
}
