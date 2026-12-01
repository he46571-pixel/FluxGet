use crate::remote_browse::{RemoteBrowseItem, RemoteTargetKind};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

fn default_true() -> bool {
    true
}

fn default_poll_secs() -> u64 {
    120
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudWatchRule {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub target_kind: RemoteTargetKind,
    #[serde(default)]
    pub profile_id: String,
    pub folder_id_or_path: String,
    #[serde(default)]
    pub save_dir: String,
    #[serde(default)]
    pub include_globs: String,
    #[serde(default)]
    pub exclude_globs: String,
    #[serde(default = "default_poll_secs")]
    pub poll_interval_secs: u64,
    #[serde(default)]
    pub max_connections: Option<u8>,
    #[serde(default)]
    pub recursive: bool,
    #[serde(default)]
    pub last_sync_ms: Option<u64>,
    #[serde(default)]
    pub last_status: String,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub created_at_ms: u64,
    #[serde(default)]
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudWatchSyncReport {
    pub rule_id: String,
    pub rule_name: String,
    pub scanned_count: usize,
    pub matched_count: usize,
    pub enqueued_count: usize,
    pub skipped_count: usize,
    #[serde(default)]
    pub errors: Vec<String>,
    pub synced_at_ms: u64,
}

fn glob_match_ci(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.to_ascii_lowercase().chars().collect();
    let t: Vec<char> = text.to_ascii_lowercase().chars().collect();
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

pub fn matches_watch_globs(filename: &str, include_globs: &str, exclude_globs: &str) -> bool {
    let excludes: Vec<&str> = exclude_globs
        .split([',', ';', '\n', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    for pat in excludes {
        if glob_match_ci(pat, filename) {
            return false;
        }
    }

    let includes: Vec<&str> = include_globs
        .split([',', ';', '\n', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if includes.is_empty() {
        return true;
    }
    includes.iter().any(|pat| glob_match_ci(pat, filename))
}

pub fn compute_item_version_sig(item: &RemoteBrowseItem) -> String {
    format!(
        "{}|{}",
        item.size,
        item.modified_time.as_deref().unwrap_or("")
    )
}

pub fn diff_watch_candidates<'a>(
    rule: &CloudWatchRule,
    items: &'a [RemoteBrowseItem],
    seen_versions: &HashMap<String, String>,
) -> (Vec<&'a RemoteBrowseItem>, usize) {
    let mut to_enqueue = Vec::new();
    let mut matched = 0usize;

    for item in items {
        if item.is_folder {
            continue;
        }
        if !matches_watch_globs(&item.name, &rule.include_globs, &rule.exclude_globs) {
            continue;
        }
        matched += 1;
        let ver = compute_item_version_sig(item);
        if seen_versions
            .get(&item.id)
            .is_some_and(|prev| prev == &ver)
        {
            continue;
        }
        to_enqueue.push(item);
    }

    (to_enqueue, matched)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_item(id: &str, name: &str, size: u64, modified: &str, is_folder: bool) -> RemoteBrowseItem {
        RemoteBrowseItem {
            id: id.to_string(),
            name: name.to_string(),
            path: format!("/watched/{name}"),
            ext: name.rsplit('.').next().unwrap_or("").to_ascii_lowercase(),
            is_folder,
            size,
            mime_type: None,
            modified_time: Some(modified.to_string()),
            modified_epoch_ms: None,
            md5_checksum: None,
            sha256_checksum: None,
            is_google_doc: false,
            export_formats: Vec::new(),
            full_url: None,
        }
    }

    #[test]
    fn test_watch_glob_filtering_and_diff_dedup() {
        assert!(matches_watch_globs("Qwen-Q4_K_M.gguf", "*.gguf, *.zip", "*.tmp"));
        assert!(!matches_watch_globs("model.gguf.tmp", "*.gguf, *.zip", "*.tmp"));
        assert!(!matches_watch_globs("notes.txt", "*.gguf, *.zip", ""));
        assert!(matches_watch_globs("anything.bin", "", "*.part"));

        let rule = CloudWatchRule {
            id: "w1".to_string(),
            name: "Models Watch".to_string(),
            enabled: true,
            target_kind: RemoteTargetKind::Webdav,
            profile_id: "nas".to_string(),
            folder_id_or_path: "/watched".to_string(),
            save_dir: String::new(),
            include_globs: "*.gguf, *.zip".to_string(),
            exclude_globs: "*.tmp".to_string(),
            poll_interval_secs: 60,
            max_connections: Some(8),
            recursive: false,
            last_sync_ms: None,
            last_status: "idle".to_string(),
            last_error: None,
            created_at_ms: 1,
            updated_at_ms: 1,
        };

        let items = vec![
            make_item("folder1", "subdir", 0, "2026-12-01T00:00:00Z", true),
            make_item("f1", "a.gguf", 1000, "2026-12-01T01:00:00Z", false),
            make_item("f2", "b.gguf", 2000, "2026-12-01T02:00:00Z", false),
            make_item("f3", "c.gguf.tmp", 500, "2026-12-01T02:00:00Z", false),
        ];

        let mut seen = HashMap::new();
        seen.insert("f1".to_string(), "1000|2026-12-01T01:00:00Z".to_string());
        // f2 changed size/mtime -> must re-enqueue
        seen.insert("f2".to_string(), "1500|2026-12-01T01:00:00Z".to_string());

        let (enqueue, matched) = diff_watch_candidates(&rule, &items, &seen);
        assert_eq!(matched, 2);
        assert_eq!(enqueue.len(), 1);
        assert_eq!(enqueue[0].id, "f2");
    }
}
