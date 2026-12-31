use crate::models::FileRecord;
use crate::safety::normalize_text_nfc;
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub fn detect_exact_duplicates(records: &[FileRecord]) -> HashSet<String> {
    let mut by_sha: HashMap<&str, Vec<&FileRecord>> = HashMap::new();
    for rec in records {
        if rec.mime_group == "git_project" || rec.sha256.is_empty() {
            continue;
        }
        by_sha.entry(rec.sha256.as_str()).or_default().push(rec);
    }
    let mut dup_ids = HashSet::new();
    for (_, mut group) in by_sha {
        if group.len() < 2 {
            continue;
        }
        // Keep the newest/shortest-named primary; mark others as duplicates
        group.sort_by(|a, b| {
            b.modified_at
                .cmp(&a.modified_at)
                .then_with(|| a.filename.len().cmp(&b.filename.len()))
        });
        for dup in group.into_iter().skip(1) {
            dup_ids.insert(dup.id.clone());
        }
    }
    dup_ids
}

pub fn extract_base_title(filename: &str) -> String {
    let norm = normalize_text_nfc(filename);
    let stem = Path::new(&norm)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or(norm);

    let mut cur = stem.trim().to_string();
    loop {
        let prev = cur.clone();
        // Strip trailing (1), (2), etc.
        if cur.ends_with(')') {
            if let Some(open) = cur.rfind('(') {
                let inner = &cur[open + 1..cur.len() - 1];
                if !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit()) {
                    cur = cur[..open].trim().to_string();
                }
            }
        }
        // Strip version/final suffixes
        for suffix in [
            "진짜최종",
            "최종",
            "수정본",
            "복사본",
            "사본",
            "final",
            "copy",
            "draft",
        ] {
            let low = cur.to_lowercase();
            if low.ends_with(suffix) && cur.len() > suffix.len() {
                let cut = cur.len() - suffix.len();
                if cur.is_char_boundary(cut) {
                    let trimmed = cur[..cut].trim_end_matches(['_', '-', ' ', '.']);
                    if !trimmed.is_empty() {
                        cur = trimmed.to_string();
                    }
                }
            }
        }
        // Strip _v4, _rev3, -v1.2
        if let Some(pos) = cur.rfind(['_', '-', ' ']) {
            let tail = cur[pos + 1..].to_lowercase();
            let is_ver = (tail.starts_with('v')
                && tail.len() >= 2
                && tail[1..].chars().all(|c| c.is_ascii_digit() || c == '.'))
                || (tail.starts_with("rev")
                    && tail.len() >= 4
                    && tail[3..].chars().all(|c| c.is_ascii_digit()));
            if is_ver && pos > 1 {
                cur = cur[..pos].trim().to_string();
            }
        }
        if cur == prev {
            break;
        }
    }
    cur.replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Returns file_id -> (status: "initial"|"revision"|"latest_candidate", project_folder)
pub fn detect_version_statuses(
    records: &[FileRecord],
    folder_map: &HashMap<String, String>,
) -> HashMap<String, (String, String)> {
    let mut buckets: HashMap<(String, String), Vec<&FileRecord>> = HashMap::new();
    for rec in records {
        if rec.mime_group == "git_project" {
            continue;
        }
        let base = extract_base_title(&rec.filename).to_lowercase();
        if base.chars().count() < 4 {
            continue;
        }
        buckets
            .entry((rec.extension.to_lowercase(), base))
            .or_default()
            .push(rec);
    }

    let mut out = HashMap::new();
    for (_, mut group) in buckets {
        // Require at least 2 distinct SHA-256 hashes (not just exact copies)
        let unique_shas: HashSet<&str> = group.iter().map(|r| r.sha256.as_str()).collect();
        if unique_shas.len() < 2 {
            continue;
        }
        group.sort_by(|a, b| {
            a.modified_at
                .cmp(&b.modified_at)
                .then_with(|| a.filename.cmp(&b.filename))
        });
        let latest = group.last().unwrap();
        let proj_folder = folder_map
            .get(&latest.id)
            .cloned()
            .unwrap_or_else(|| "MacKim/Documents".into());

        for (i, rec) in group.iter().enumerate() {
            let status = if i == group.len() - 1 {
                "latest_candidate"
            } else if i == 0 {
                "initial"
            } else {
                "revision"
            };
            out.insert(rec.id.clone(), (status.to_string(), proj_folder.clone()));
        }
    }
    out
}
