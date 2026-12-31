use crate::config::TidySettings;
use crate::db::{utc_now_iso, ProfileDatabase};
use crate::extractors::{extract_file_content, extract_keywords};
use crate::models::{ExcludedFileInfo, FileRecord, ScanSummary};
use crate::safety::{
    check_dir_exclusion, check_file_exclusion, has_git_ancestor, is_git_repository_dir,
    is_sync_folder, normalize_text_nfc,
};
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};
use uuid::Uuid;

pub fn compute_sha256(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn compute_fast_large_hash(path: &Path, size: u64) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    hasher.update(format!("large:{size}:").as_bytes());
    let sample = 65_536usize;
    let mut buf = vec![0u8; sample];
    let n = file.read(&mut buf)?;
    hasher.update(&buf[..n]);
    if size > sample as u64 {
        file.seek(SeekFrom::Start(size.saturating_sub(sample as u64)))?;
        let n2 = file.read(&mut buf)?;
        hasher.update(&buf[..n2]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn system_time_to_iso(st: SystemTime) -> String {
    let dt: DateTime<Utc> = st.into();
    dt.to_rfc3339()
}

fn sanitize_git_remote_label(raw_url: &str) -> String {
    let mut cleaned = raw_url.trim();
    if let Some((_, after)) = cleaned.split_once('@') {
        cleaned = after;
    }
    cleaned = cleaned
        .strip_prefix("https://")
        .or_else(|| cleaned.strip_prefix("http://"))
        .unwrap_or(cleaned)
        .trim_end_matches('/');
    if let Some(stripped) = cleaned.strip_suffix(".git") {
        cleaned = stripped;
    }
    let parts: Vec<&str> = cleaned
        .split([':', '/'])
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() >= 2 {
        format!("{}/{}", parts[parts.len() - 2], parts[parts.len() - 1])
    } else {
        parts.last().copied().unwrap_or("").to_string()
    }
}

pub fn scan_git_project_folder(repo_dir: &Path, settings: &TidySettings) -> Option<FileRecord> {
    let resolved = repo_dir.canonicalize().ok()?;
    let meta = fs::metadata(&resolved).ok()?;
    let name = normalize_text_nfc(&resolved.file_name().unwrap_or_default().to_string_lossy());
    let mut snippets = vec![format!("Git Project: {name}")];

    // 1) .git/config remote repo name (credentials stripped!)
    let git_cfg = resolved.join(".git").join("config");
    if git_cfg.is_file() {
        if let Ok(cfg) = fs::read_to_string(&git_cfg) {
            for line in cfg.lines().take(80) {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("url") {
                    if let Some((_, val)) = rest.split_once('=') {
                        let label = sanitize_git_remote_label(val);
                        if !label.is_empty() {
                            snippets.push(format!("Repository: {label}"));
                            break;
                        }
                    }
                }
            }
        }
    }

    // 2) README
    for rname in ["README.md", "README.MD", "README.txt", "README.rst", "README"] {
        let rp = resolved.join(rname);
        if rp.is_file() {
            if let Ok(txt) = fs::read_to_string(&rp) {
                snippets.push(txt.chars().take(3000).collect());
            }
            break;
        }
    }

    // 3) Cargo.toml / package.json / pyproject.toml / go.mod
    for mfile in ["Cargo.toml", "package.json", "pyproject.toml", "go.mod"] {
        let mp = resolved.join(mfile);
        if mp.is_file() {
            if let Ok(txt) = fs::read_to_string(&mp) {
                let head: String = txt.lines().take(25).collect::<Vec<_>>().join("\n");
                snippets.push(head.chars().take(1200).collect());
            }
            break;
        }
    }

    // 4) Top-level visible entries
    let mut top_names = Vec::new();
    if let Ok(rd) = fs::read_dir(&resolved) {
        let mut items: Vec<String> = rd
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with('.') {
                    return None;
                }
                let is_d = e.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
                Some(if is_d { format!("{n}/") } else { n })
            })
            .collect();
        items.sort();
        top_names.extend(items.into_iter().take(25));
    }
    if !top_names.is_empty() {
        snippets.push(format!("Top-level: {}", top_names.join(", ")));
    }

    let full_text: String = normalize_text_nfc(&snippets.join("\n"))
        .chars()
        .take(6000)
        .collect();
    let preview: String = full_text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(240)
        .collect();
    let keywords = extract_keywords(&full_text, &name, 12);

    let mod_iso = meta
        .modified()
        .map(system_time_to_iso)
        .unwrap_or_else(|_| utc_now_iso());
    let cre_iso = meta
        .created()
        .or_else(|_| meta.modified())
        .map(system_time_to_iso)
        .unwrap_or_else(|_| mod_iso.clone());

    let mut h = Sha256::new();
    h.update(format!("git-project:{}:{}", resolved.display(), mod_iso).as_bytes());
    let proj_hash = format!("{:x}", h.finalize());

    Some(FileRecord {
        id: Uuid::new_v4().to_string(),
        profile: settings.profile.clone(),
        path: resolved.to_string_lossy().to_string(),
        filename: name,
        extension: String::new(),
        parent_dir: resolved
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
        size_bytes: 0,
        created_at: cre_iso,
        modified_at: mod_iso,
        sha256: proj_hash,
        perceptual_hash: None,
        content_hash: None,
        mime_group: "git_project".into(),
        extracted_text: full_text,
        text_preview: preview,
        keywords,
        extraction_method: "git_project".into(),
        is_sensitive: false,
        is_readonly_source: true,
        indexed_at: utc_now_iso(),
    })
}

pub fn scan_single_file(
    file_path: &Path,
    settings: &TidySettings,
    is_readonly: bool,
    allow_large_metadata: bool,
) -> Result<FileRecord, ExcludedFileInfo> {
    if let Some((cat, reason)) =
        check_file_exclusion(file_path, &settings.safety, allow_large_metadata)
    {
        return Err(ExcludedFileInfo {
            path: file_path.to_string_lossy().to_string(),
            reason,
            category: cat.to_string(),
        });
    }

    let resolved = file_path.canonicalize().unwrap_or_else(|_| file_path.to_path_buf());
    let meta = fs::metadata(&resolved).map_err(|e| ExcludedFileInfo {
        path: resolved.to_string_lossy().to_string(),
        reason: format!("Metadata error: {e}"),
        category: "unreadable".into(),
    })?;
    let size_bytes = meta.len();
    let is_large = size_bytes > settings.safety.max_file_size_mb * 1024 * 1024;
    let sha = if is_large {
        compute_fast_large_hash(&resolved, size_bytes)
    } else {
        compute_sha256(&resolved)
    }
    .map_err(|e| ExcludedFileInfo {
        path: resolved.to_string_lossy().to_string(),
        reason: format!("Hash error: {e}"),
        category: "unreadable".into(),
    })?;

    let mod_iso = meta
        .modified()
        .map(system_time_to_iso)
        .unwrap_or_else(|_| utc_now_iso());
    let cre_iso = meta
        .created()
        .or_else(|_| meta.modified())
        .map(system_time_to_iso)
        .unwrap_or_else(|_| mod_iso.clone());
    let fname = normalize_text_nfc(&resolved.file_name().unwrap_or_default().to_string_lossy());
    let ext = resolved
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    let parent_dir = resolved
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();

    if is_large {
        let mb = (size_bytes as f64) / (1024.0 * 1024.0);
        let parent_name = resolved
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let meta_text = format!("{fname} {parent_name} ({mb:.1} MB)");
        let kws = extract_keywords(&meta_text, &fname, 10);
        let mg = if matches!(ext.as_str(), ".zip" | ".tar" | ".gz" | ".tgz" | ".dmg" | ".pkg" | ".iso") {
            "archive"
        } else {
            "other"
        };
        return Ok(FileRecord {
            id: Uuid::new_v4().to_string(),
            profile: settings.profile.clone(),
            path: resolved.to_string_lossy().to_string(),
            filename: fname,
            extension: ext,
            parent_dir,
            size_bytes,
            created_at: cre_iso,
            modified_at: mod_iso,
            sha256: sha,
            perceptual_hash: None,
            content_hash: None,
            mime_group: mg.into(),
            extracted_text: meta_text,
            text_preview: format!("Large file ({mb:.1} MB) — metadata indexed"),
            keywords: kws,
            extraction_method: "large_file_metadata".into(),
            is_sensitive: false,
            is_readonly_source: is_readonly,
            indexed_at: utc_now_iso(),
        });
    }

    let extracted = extract_file_content(&resolved);
    Ok(FileRecord {
        id: Uuid::new_v4().to_string(),
        profile: settings.profile.clone(),
        path: resolved.to_string_lossy().to_string(),
        filename: fname,
        extension: ext,
        parent_dir,
        size_bytes,
        created_at: cre_iso,
        modified_at: mod_iso,
        sha256: sha,
        perceptual_hash: extracted.perceptual_hash,
        content_hash: extracted.content_hash,
        mime_group: extracted.mime_group,
        extracted_text: extracted.text,
        text_preview: extracted.preview,
        keywords: extracted.keywords,
        extraction_method: extracted.method,
        is_sensitive: false,
        is_readonly_source: is_readonly,
        indexed_at: utc_now_iso(),
    })
}

pub fn scan_directory(
    source_dir: &Path,
    settings: &TidySettings,
    db: &ProfileDatabase,
    recursive: bool,
    max_files: usize,
    include_git_projects: bool,
) -> (Vec<FileRecord>, ScanSummary) {
    scan_directory_with_progress(
        source_dir,
        settings,
        db,
        recursive,
        max_files,
        include_git_projects,
        None,
    )
}

pub fn scan_directory_with_progress(
    source_dir: &Path,
    settings: &TidySettings,
    db: &ProfileDatabase,
    recursive: bool,
    max_files: usize,
    include_git_projects: bool,
    on_progress: Option<&dyn Fn(usize)>,
) -> (Vec<FileRecord>, ScanSummary) {
    let t0 = Instant::now();
    let root = source_dir
        .canonicalize()
        .unwrap_or_else(|_| source_dir.to_path_buf());
    let mut records = Vec::new();
    let mut excluded_breakdown: HashMap<String, usize> = HashMap::new();
    let mut excluded_samples = Vec::new();
    let mut total_scanned = 0usize;

    let mut rec_excl = |info: ExcludedFileInfo| {
        *excluded_breakdown.entry(info.category.clone()).or_insert(0) += 1;
        if excluded_samples.len() < 50 {
            excluded_samples.push(info);
        }
    };

    if !root.exists() || !root.is_dir() {
        return (
            records,
            ScanSummary {
                profile: settings.profile.clone(),
                source_dir: root.to_string_lossy().to_string(),
                ..Default::default()
            },
        );
    }

    if is_git_repository_dir(&root) {
        if include_git_projects {
            if let Some(proj) = scan_git_project_folder(&root, settings) {
                let _ = db.upsert_file(&proj);
                records.push(proj);
                total_scanned = 1;
            }
        } else {
            rec_excl(ExcludedFileInfo {
                path: root.to_string_lossy().to_string(),
                reason: "Git repository protected".into(),
                category: "git_project".into(),
            });
        }
        return (
            records.clone(),
            ScanSummary {
                profile: settings.profile.clone(),
                source_dir: root.to_string_lossy().to_string(),
                total_scanned,
                total_indexed: records.len(),
                total_excluded: excluded_breakdown.values().sum(),
                excluded_breakdown,
                excluded_samples,
                duration_ms: t0.elapsed().as_millis() as u64,
            },
        );
    }

    if let Some((cat, reason)) = check_dir_exclusion(&root, &settings.safety, false) {
        rec_excl(ExcludedFileInfo {
            path: root.to_string_lossy().to_string(),
            reason,
            category: cat.into(),
        });
        return (
            records,
            ScanSummary {
                profile: settings.profile.clone(),
                source_dir: root.to_string_lossy().to_string(),
                total_excluded: excluded_breakdown.values().sum(),
                excluded_breakdown,
                excluded_samples,
                duration_ms: t0.elapsed().as_millis() as u64,
                ..Default::default()
            },
        );
    }

    if settings.safety.protect_git_repos && has_git_ancestor(&root, None) {
        rec_excl(ExcludedFileInfo {
            path: root.to_string_lossy().to_string(),
            reason: "Inside Git repository".into(),
            category: "git_project".into(),
        });
        return (
            records,
            ScanSummary {
                profile: settings.profile.clone(),
                source_dir: root.to_string_lossy().to_string(),
                total_excluded: excluded_breakdown.values().sum(),
                excluded_breakdown,
                excluded_samples,
                duration_ms: t0.elapsed().as_millis() as u64,
                ..Default::default()
            },
        );
    }

    let readonly_sync = settings.safety.protect_sync_folders && is_sync_folder(&root);
    let mut queue: VecDeque<PathBuf> = VecDeque::new();
    queue.push_back(root.clone());

    while let Some(cur) = queue.pop_front() {
        if records.len() >= max_files {
            break;
        }
        let Ok(rd) = fs::read_dir(&cur) else {
            rec_excl(ExcludedFileInfo {
                path: cur.to_string_lossy().to_string(),
                reason: "Permission denied or unreadable".into(),
                category: "unreadable".into(),
            });
            continue;
        };
        let mut entries: Vec<_> = rd.flatten().collect();
        // Scan newest-modified entries first so recently downloaded files appear immediately
        entries.sort_by(|a, b| {
            let ma = a
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            let mb = b
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            mb.cmp(&ma)
        });

        let mut next_dirs = Vec::new();
        for entry in entries {
            if records.len() >= max_files {
                break;
            }
            let ep = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() && !settings.safety.follow_symlinks {
                rec_excl(ExcludedFileInfo {
                    path: ep.to_string_lossy().to_string(),
                    reason: "Symlink excluded".into(),
                    category: "symlink".into(),
                });
                continue;
            }

            if ft.is_dir() {
                if !recursive {
                    continue;
                }
                if is_git_repository_dir(&ep) {
                    if include_git_projects {
                        let resolved_repo = ep.canonicalize().unwrap_or_else(|_| ep.clone());
                        let repo_str = resolved_repo.to_string_lossy().to_string();
                        let mod_iso = fs::metadata(&resolved_repo)
                            .and_then(|m| m.modified())
                            .map(system_time_to_iso)
                            .unwrap_or_default();
                        if let Some(existing) = db.get_file_by_path(&repo_str) {
                            if existing.mime_group == "git_project" && existing.modified_at == mod_iso {
                                records.push(existing);
                                total_scanned += 1;
                                continue;
                            }
                        }
                        if let Some(proj) = scan_git_project_folder(&resolved_repo, settings) {
                            let _ = db.upsert_file(&proj);
                            records.push(proj);
                            total_scanned += 1;
                            if let Some(cb) = on_progress {
                                if records.len() % 20 == 0 {
                                    cb(records.len());
                                }
                            }
                        }
                    } else {
                        rec_excl(ExcludedFileInfo {
                            path: ep.to_string_lossy().to_string(),
                            reason: "Git repository protected".into(),
                            category: "git_project".into(),
                        });
                    }
                    continue;
                }
                if let Some((cat, reason)) = check_dir_exclusion(&ep, &settings.safety, true) {
                    rec_excl(ExcludedFileInfo {
                        path: ep.to_string_lossy().to_string(),
                        reason,
                        category: cat.into(),
                    });
                    continue;
                }
                next_dirs.push(ep);
            } else if ft.is_file() {
                total_scanned += 1;
                let resolved_file = ep.canonicalize().unwrap_or_else(|_| ep.clone());
                if let Some((cat, reason)) =
                    check_file_exclusion(&resolved_file, &settings.safety, true)
                {
                    rec_excl(ExcludedFileInfo {
                        path: resolved_file.to_string_lossy().to_string(),
                        reason,
                        category: cat.into(),
                    });
                    continue;
                }
                let fstr = resolved_file.to_string_lossy().to_string();
                if let Some(existing) = db.get_file_by_path(&fstr) {
                    if let Ok(meta) = fs::metadata(&resolved_file) {
                        let mod_iso = meta.modified().map(system_time_to_iso).unwrap_or_default();
                        if existing.size_bytes == meta.len() && existing.modified_at == mod_iso {
                            records.push(existing);
                            continue;
                        }
                    }
                }
                match scan_single_file(&resolved_file, settings, readonly_sync, true) {
                    Ok(rec) => {
                        let _ = db.upsert_file(&rec);
                        records.push(rec);
                        if let Some(cb) = on_progress {
                            if records.len() % 20 == 0 {
                                cb(records.len());
                            }
                        }
                    }
                    Err(info) => rec_excl(info),
                }
            }
        }
        for nd in next_dirs {
            queue.push_back(nd);
        }
    }

    db.prune_missing_files(&root.to_string_lossy());

    let summary = ScanSummary {
        profile: settings.profile.clone(),
        source_dir: root.to_string_lossy().to_string(),
        total_scanned,
        total_indexed: records.len(),
        total_excluded: excluded_breakdown.values().sum(),
        excluded_breakdown,
        excluded_samples,
        duration_ms: t0.elapsed().as_millis() as u64,
    };
    (records, summary)
}
