use anyhow::{Context, Result};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::time::UNIX_EPOCH;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteTargetKind {
    Gdrive,
    Webdav,
    Local,
    Smb,
}

impl RemoteTargetKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Gdrive => "gdrive",
            Self::Webdav => "webdav",
            Self::Local => "local",
            Self::Smb => "smb",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteSortField {
    #[default]
    Name,
    ModifiedTime,
    Size,
    Ext,
}

impl RemoteSortField {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::ModifiedTime => "modifiedTime",
            Self::Size => "size",
            Self::Ext => "ext",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteSortDir {
    #[default]
    Asc,
    Desc,
}

impl RemoteSortDir {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Asc => "asc",
            Self::Desc => "desc",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteSearchScope {
    #[default]
    CurrentDir,
    Recursive,
    Global,
}

impl RemoteSearchScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::CurrentDir => "currentDir",
            Self::Recursive => "recursive",
            Self::Global => "global",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteMatchMode {
    #[default]
    Contains,
    Exact,
    Wildcard,
    Regex,
}

impl RemoteMatchMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Contains => "contains",
            Self::Exact => "exact",
            Self::Wildcard => "wildcard",
            Self::Regex => "regex",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleDocExportOption {
    pub format: String,
    pub mime_type: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBrowseQuery {
    pub target_kind: RemoteTargetKind,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub folder_id_or_path: String,
    #[serde(default)]
    pub sort_by: RemoteSortField,
    #[serde(default)]
    pub sort_dir: RemoteSortDir,
    #[serde(default = "default_true")]
    pub folders_first: bool,
    #[serde(default)]
    pub search_query: Option<String>,
    #[serde(default)]
    pub search_scope: RemoteSearchScope,
    #[serde(default)]
    pub match_mode: RemoteMatchMode,
    #[serde(default)]
    pub ext_filters: Vec<String>,
    #[serde(default)]
    pub only_folders: bool,
    #[serde(default)]
    pub min_size_bytes: Option<u64>,
    #[serde(default)]
    pub max_size_bytes: Option<u64>,
    #[serde(default)]
    pub modified_after_ms: Option<u64>,
    #[serde(default)]
    pub modified_before_ms: Option<u64>,
    #[serde(default)]
    pub page_token: Option<String>,
    #[serde(default)]
    pub page_size: Option<u32>,
    #[serde(default)]
    pub force_refresh: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBrowseItem {
    pub id: String,
    pub name: String,
    pub path: String,
    pub ext: String,
    pub is_folder: bool,
    pub size: u64,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub modified_time: Option<String>,
    #[serde(default)]
    pub modified_epoch_ms: Option<u64>,
    #[serde(default)]
    pub md5_checksum: Option<String>,
    #[serde(default)]
    pub sha256_checksum: Option<String>,
    #[serde(default)]
    pub is_google_doc: bool,
    #[serde(default)]
    pub export_formats: Vec<GoogleDocExportOption>,
    #[serde(default)]
    pub full_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBrowseResult {
    pub target_kind: RemoteTargetKind,
    pub current_path: String,
    pub current_label: String,
    #[serde(default)]
    pub parent_path: Option<String>,
    pub can_go_up: bool,
    pub items: Vec<RemoteBrowseItem>,
    pub total_matched: usize,
    #[serde(default)]
    pub next_page_token: Option<String>,
    pub has_more: bool,
    pub from_cache: bool,
    #[serde(default)]
    pub cached_at_ms: Option<u64>,
    #[serde(default)]
    pub truncated: bool,
}

/// Extracts normalized lowercase extension without leading dot (`""` for folders or files without an extension).
pub fn extract_extension(name: &str, is_folder: bool) -> String {
    if is_folder {
        return String::new();
    }
    let trimmed = name.trim();
    match trimmed.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() && !ext.contains(['/', '\\']) => {
            ext.to_ascii_lowercase()
        }
        _ => String::new(),
    }
}

/// Expands extension filters and `@group` preset tokens into normalized lowercase extensions.
pub fn normalize_ext_filters(raw: &[String]) -> HashSet<String> {
    let mut set = HashSet::new();
    for entry in raw {
        for part in entry.split([',', ';']) {
            let token = part.trim().trim_start_matches('.').to_ascii_lowercase();
            if token.is_empty() {
                continue;
            }
            match token.as_str() {
                "@video" => set.extend(
                    ["mp4", "mkv", "webm", "avi", "mov", "flv", "ts", "m4v", "wmv"]
                        .into_iter()
                        .map(str::to_string),
                ),
                "@audio" => set.extend(
                    ["mp3", "flac", "wav", "aac", "ogg", "m4a", "opus"]
                        .into_iter()
                        .map(str::to_string),
                ),
                "@archive" => set.extend(
                    ["zip", "7z", "rar", "tar", "gz", "bz2", "xz", "zst", "tgz"]
                        .into_iter()
                        .map(str::to_string),
                ),
                "@document" => set.extend(
                    [
                        "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "csv",
                        "epub",
                    ]
                    .into_iter()
                    .map(str::to_string),
                ),
                "@image" => set.extend(
                    ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "tiff", "avif"]
                        .into_iter()
                        .map(str::to_string),
                ),
                "@application" => set.extend(
                    ["exe", "msi", "msix", "appx", "bat", "cmd", "apk", "deb", "rpm"]
                        .into_iter()
                        .map(str::to_string),
                ),
                "@diskimage" => set.extend(
                    ["iso", "img", "vhd", "vhdx", "wim", "dmg", "qcow2"]
                        .into_iter()
                        .map(str::to_string),
                ),
                _ => {
                    set.insert(token);
                }
            }
        }
    }
    set
}

enum CompiledNameMatcher {
    Contains {
        needle_lower: String,
        match_path: bool,
    },
    Exact {
        exact: String,
    },
    Pattern(Regex),
}

impl CompiledNameMatcher {
    fn matches(&self, item: &RemoteBrowseItem) -> bool {
        match self {
            Self::Contains {
                needle_lower,
                match_path,
            } => {
                if item.name.to_lowercase().contains(needle_lower) {
                    return true;
                }
                if *match_path && item.path.to_lowercase().contains(needle_lower) {
                    return true;
                }
                false
            }
            Self::Exact { exact } => item.name.eq_ignore_ascii_case(exact),
            Self::Pattern(re) => re.is_match(&item.name),
        }
    }
}

fn compile_wildcard_regex(pattern: &str) -> Result<Regex> {
    let mut rx = String::with_capacity(pattern.len() * 2 + 4);
    rx.push('^');
    for ch in pattern.chars() {
        match ch {
            '*' => rx.push_str(".*"),
            '?' => rx.push('.'),
            _ => {
                let mut buf = [0u8; 4];
                let s = ch.encode_utf8(&mut buf);
                rx.push_str(&regex::escape(s));
            }
        }
    }
    rx.push('$');
    RegexBuilder::new(&rx)
        .case_insensitive(true)
        .size_limit(256 * 1024)
        .build()
        .context("無效的萬用字元搜尋模式")
}

fn compile_name_matcher(
    search_query: Option<&str>,
    match_mode: RemoteMatchMode,
    scope: RemoteSearchScope,
) -> Result<Option<CompiledNameMatcher>> {
    let Some(raw) = search_query.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let matcher = match match_mode {
        RemoteMatchMode::Contains => CompiledNameMatcher::Contains {
            needle_lower: raw.to_lowercase(),
            match_path: scope != RemoteSearchScope::CurrentDir,
        },
        RemoteMatchMode::Exact => CompiledNameMatcher::Exact {
            exact: raw.to_string(),
        },
        RemoteMatchMode::Wildcard => CompiledNameMatcher::Pattern(compile_wildcard_regex(raw)?),
        RemoteMatchMode::Regex => {
            let re = RegexBuilder::new(raw)
                .case_insensitive(true)
                .size_limit(256 * 1024)
                .build()
                .map_err(|e| anyhow::anyhow!("正規表示式語法錯誤：{e}"))?;
            CompiledNameMatcher::Pattern(re)
        }
    };
    Ok(Some(matcher))
}

/// Validates and applies precision search filtering + unified sorting in-place.
pub fn filter_and_sort_items(
    items: Vec<RemoteBrowseItem>,
    query: &RemoteBrowseQuery,
) -> Result<Vec<RemoteBrowseItem>> {
    let matcher =
        compile_name_matcher(query.search_query.as_deref(), query.match_mode, query.search_scope)?;
    let ext_set = normalize_ext_filters(&query.ext_filters);
    let has_size_filter = query.min_size_bytes.is_some() || query.max_size_bytes.is_some();
    let has_date_filter = query.modified_after_ms.is_some() || query.modified_before_ms.is_some();
    let exclude_folders_for_file_filters =
        !query.only_folders && (has_size_filter || !ext_set.is_empty());

    let mut filtered: Vec<RemoteBrowseItem> = items
        .into_iter()
        .filter(|item| {
            if query.only_folders && !item.is_folder {
                return false;
            }
            if exclude_folders_for_file_filters && item.is_folder {
                return false;
            }
            if let Some(ref m) = matcher {
                if !m.matches(item) {
                    return false;
                }
            }
            if !ext_set.is_empty() && !item.is_folder && !ext_set.contains(&item.ext) {
                return false;
            }
            if !item.is_folder {
                if let Some(min_sz) = query.min_size_bytes {
                    if item.size < min_sz {
                        return false;
                    }
                }
                if let Some(max_sz) = query.max_size_bytes {
                    if item.size > max_sz {
                        return false;
                    }
                }
            }
            if has_date_filter {
                let Some(ts) = item.modified_epoch_ms else {
                    return false;
                };
                if let Some(after) = query.modified_after_ms {
                    if ts < after {
                        return false;
                    }
                }
                if let Some(before) = query.modified_before_ms {
                    if ts > before {
                        return false;
                    }
                }
            }
            true
        })
        .collect();

    sort_items(&mut filtered, query.sort_by, query.sort_dir, query.folders_first);
    Ok(filtered)
}

/// Sorts items according to `folders_first`, `sort_by`, and `sort_dir`.
pub fn sort_items(
    items: &mut [RemoteBrowseItem],
    sort_by: RemoteSortField,
    sort_dir: RemoteSortDir,
    folders_first: bool,
) {
    items.sort_by(|a, b| {
        if folders_first {
            let folder_ord = b.is_folder.cmp(&a.is_folder);
            if folder_ord != std::cmp::Ordering::Equal {
                return folder_ord;
            }
        }
        let sec = match sort_by {
            RemoteSortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            RemoteSortField::ModifiedTime => a
                .modified_epoch_ms
                .unwrap_or(0)
                .cmp(&b.modified_epoch_ms.unwrap_or(0)),
            RemoteSortField::Size => a.size.cmp(&b.size),
            RemoteSortField::Ext => a.ext.cmp(&b.ext),
        };
        let sec = match sort_dir {
            RemoteSortDir::Asc => sec,
            RemoteSortDir::Desc => sec.reverse(),
        };
        sec.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

/// Builds a deterministic SQLite cache key for remote browse queries.
pub fn build_cache_key(query: &RemoteBrowseQuery, resolved_folder: &str) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}",
        query.target_kind.as_str(),
        query.profile_id.as_deref().unwrap_or(""),
        resolved_folder,
        query.search_scope.as_str(),
        query.sort_by.as_str(),
        query.sort_dir.as_str(),
        query.page_token.as_deref().unwrap_or("")
    )
}

/// Lists a local or SMB directory (`CurrentDir`, `Recursive`, or `Global` up to depth 5 / 5000 entries).
pub fn browse_local_or_smb_dir(
    root_dir: &Path,
    scope: RemoteSearchScope,
    smb_username: &str,
    smb_password: &str,
) -> Result<(Vec<RemoteBrowseItem>, bool)> {
    let dir_str = root_dir.to_string_lossy().to_string();
    crate::platform::ensure_smb_mounted(&dir_str, smb_username, smb_password)?;
    if !root_dir.exists() {
        anyhow::bail!("找不到目錄：{}", root_dir.display());
    }

    const MAX_DEPTH: usize = 5;
    const MAX_ENTRIES: usize = 5000;

    let mut items = Vec::new();
    let mut truncated = false;
    let max_depth = match scope {
        RemoteSearchScope::CurrentDir => 0,
        RemoteSearchScope::Recursive | RemoteSearchScope::Global => MAX_DEPTH,
    };

    let mut queue = std::collections::VecDeque::new();
    queue.push_back((root_dir.to_path_buf(), 0usize));

    while let Some((cur_dir, depth)) = queue.pop_front() {
        let Ok(rd) = std::fs::read_dir(&cur_dir) else {
            continue;
        };
        for entry in rd.flatten() {
            if items.len() >= MAX_ENTRIES {
                truncated = true;
                break;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let is_folder = meta.is_dir();
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let full_path = path.to_string_lossy().to_string();
            let ext = extract_extension(&name, is_folder);
            let modified_epoch_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64);
            let size = if is_folder { 0 } else { meta.len() };

            items.push(RemoteBrowseItem {
                id: full_path.clone(),
                name,
                path: full_path,
                ext,
                is_folder,
                size,
                mime_type: None,
                modified_time: None,
                modified_epoch_ms,
                md5_checksum: None,
                sha256_checksum: None,
                is_google_doc: false,
                export_formats: Vec::new(),
                full_url: None,
            });

            if is_folder && depth < max_depth {
                queue.push_back((path, depth + 1));
            }
        }
        if truncated {
            break;
        }
    }

    Ok((items, truncated))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_item(name: &str, is_folder: bool, size: u64, modified_epoch_ms: Option<u64>) -> RemoteBrowseItem {
        RemoteBrowseItem {
            id: name.to_string(),
            name: name.to_string(),
            path: format!("/{name}"),
            ext: extract_extension(name, is_folder),
            is_folder,
            size,
            mime_type: None,
            modified_time: None,
            modified_epoch_ms,
            md5_checksum: None,
            sha256_checksum: None,
            is_google_doc: false,
            export_formats: Vec::new(),
            full_url: None,
        }
    }

    fn base_query() -> RemoteBrowseQuery {
        RemoteBrowseQuery {
            target_kind: RemoteTargetKind::Local,
            profile_id: None,
            folder_id_or_path: "/".to_string(),
            sort_by: RemoteSortField::Name,
            sort_dir: RemoteSortDir::Asc,
            folders_first: true,
            search_query: None,
            search_scope: RemoteSearchScope::CurrentDir,
            match_mode: RemoteMatchMode::Contains,
            ext_filters: Vec::new(),
            only_folders: false,
            min_size_bytes: None,
            max_size_bytes: None,
            modified_after_ms: None,
            modified_before_ms: None,
            page_token: None,
            page_size: None,
            force_refresh: false,
        }
    }

    #[test]
    fn test_extension_and_group_normalization() {
        assert_eq!(extract_extension("Report.PDF", false), "pdf");
        assert_eq!(extract_extension("archive.tar.gz", false), "gz");
        assert_eq!(extract_extension("Folder.v1", true), "");
        assert_eq!(extract_extension("README", false), "");

        let exts = normalize_ext_filters(&["@video".to_string(), ".ZIP".to_string()]);
        assert!(exts.contains("mp4"));
        assert!(exts.contains("mkv"));
        assert!(exts.contains("zip"));
    }

    #[test]
    fn test_sorting_folders_first_and_fields() {
        let items = vec![
            mk_item("zeta.txt", false, 100, Some(2000)),
            mk_item("AlphaDir", true, 0, Some(1000)),
            mk_item("beta.mp4", false, 5000, Some(3000)),
            mk_item("GammaDir", true, 0, Some(500)),
        ];

        let mut q = base_query();
        q.sort_by = RemoteSortField::Size;
        q.sort_dir = RemoteSortDir::Desc;
        let res = filter_and_sort_items(items.clone(), &q).unwrap();
        assert_eq!(res[0].name, "AlphaDir");
        assert_eq!(res[1].name, "GammaDir");
        assert_eq!(res[2].name, "beta.mp4");
        assert_eq!(res[3].name, "zeta.txt");

        q.folders_first = false;
        q.sort_by = RemoteSortField::ModifiedTime;
        q.sort_dir = RemoteSortDir::Asc;
        let res2 = filter_and_sort_items(items, &q).unwrap();
        assert_eq!(res2[0].name, "GammaDir");
        assert_eq!(res2[3].name, "beta.mp4");
    }

    #[test]
    fn test_match_modes_and_invalid_regex() {
        let items = vec![
            mk_item("Episode_01_1080p.mkv", false, 2_000_000, Some(1000)),
            mk_item("Episode_02_4K.mp4", false, 8_000_000, Some(2000)),
            mk_item("notes.txt", false, 100, Some(3000)),
            mk_item("Episodes", true, 0, Some(4000)),
        ];

        // Exact
        let mut q = base_query();
        q.match_mode = RemoteMatchMode::Exact;
        q.search_query = Some("notes.txt".to_string());
        let exact = filter_and_sort_items(items.clone(), &q).unwrap();
        assert_eq!(exact.len(), 1);
        assert_eq!(exact[0].name, "notes.txt");

        // Wildcard
        q.match_mode = RemoteMatchMode::Wildcard;
        q.search_query = Some("episode_*_4k.*".to_string());
        let wc = filter_and_sort_items(items.clone(), &q).unwrap();
        assert_eq!(wc.len(), 1);
        assert_eq!(wc[0].name, "Episode_02_4K.mp4");

        // Regex + size bound
        q.match_mode = RemoteMatchMode::Regex;
        q.search_query = Some(r"^Episode_\d{2}_".to_string());
        q.min_size_bytes = Some(5_000_000);
        let rx = filter_and_sort_items(items.clone(), &q).unwrap();
        assert_eq!(rx.len(), 1);
        assert_eq!(rx[0].name, "Episode_02_4K.mp4");

        // Invalid regex returns clean Err
        q.search_query = Some("[unclosed(".to_string());
        assert!(filter_and_sort_items(items, &q).is_err());
    }

    #[test]
    fn test_local_directory_browse_recursive() {
        let tmp = std::env::temp_dir().join(format!("fluxget_rb_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(tmp.join("sub")).unwrap();
        std::fs::write(tmp.join("a.zip"), b"12345").unwrap();
        std::fs::write(tmp.join("sub/b.mp4"), b"1234567890").unwrap();

        let (items, truncated) =
            browse_local_or_smb_dir(&tmp, RemoteSearchScope::Recursive, "", "").unwrap();
        assert!(!truncated);
        assert_eq!(items.len(), 3);
        assert!(items.iter().any(|i| i.name == "b.mp4" && i.size == 10));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
