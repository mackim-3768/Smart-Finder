use crate::config::{default_user_watch_dirs, TidySettings};
use crate::db::ProfileDatabase;
use crate::models::{CountAuditResponse, RootAuditReport, RootAuditStatus};
use crate::safety::{
    check_dir_exclusion, check_file_exclusion, is_git_repository_dir, is_system_path,
};
use crate::virtual_tree::load_or_build_virtual_tree;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

pub fn resolve_watch_dirs(settings: &TidySettings) -> Vec<PathBuf> {
    if !settings.watched_source_dirs.is_empty() {
        let dirs: Vec<PathBuf> = settings
            .watched_source_dirs
            .iter()
            .map(PathBuf::from)
            .filter(|p| !p.is_symlink() && p.exists() && p.is_dir() && !is_system_path(p))
            .map(|p| p.canonicalize().unwrap_or(p))
            .collect();
        if !dirs.is_empty() {
            return dirs;
        }
    }
    default_user_watch_dirs()
}

fn audit_single_root(
    root: PathBuf,
    settings: TidySettings,
    indexed_in_db: usize,
    in_virtual_tree: usize,
) -> RootAuditReport {
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| root.to_string_lossy().to_string());
    let path_str = root.to_string_lossy().to_string();

    let (tx, rx) = mpsc::channel();
    let root_clone = root.clone();
    let safety = settings.safety.clone();
    let group_git = settings.group_git_projects;

    thread::spawn(move || {
        let result = (|| -> (
            RootAuditStatus,
            usize,
            usize,
            usize,
            HashMap<String, usize>,
            bool,
        ) {
            if !root_clone.exists() || !root_clone.is_dir() {
                return (RootAuditStatus::Missing, 0, 0, 0, HashMap::new(), false);
            }
            let top_rd = match fs::read_dir(&root_clone) {
                Ok(rd) => rd,
                Err(_) => {
                    return (
                        RootAuditStatus::PermissionBlocked,
                        0,
                        0,
                        0,
                        HashMap::new(),
                        false,
                    )
                }
            };
            let top_items = top_rd
                .flatten()
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .count();

            let mut indexable = 0usize;
            let mut git_projects = 0usize;
            let mut excluded: HashMap<String, usize> = HashMap::new();
            let mut walked = 0usize;
            let mut truncated = false;
            let max_walk = 15_000usize;

            let mut queue = VecDeque::new();
            queue.push_back(root_clone.clone());
            while let Some(cur) = queue.pop_front() {
                let Ok(rd) = fs::read_dir(&cur) else {
                    if cur == root_clone {
                        return (
                            RootAuditStatus::PermissionBlocked,
                            0,
                            0,
                            0,
                            HashMap::new(),
                            false,
                        );
                    }
                    *excluded.entry("unreadable".into()).or_insert(0) += 1;
                    continue;
                };
                for entry in rd.flatten() {
                    walked += 1;
                    if walked > max_walk {
                        truncated = true;
                        break;
                    }
                    let ep = entry.path();
                    let Ok(ft) = entry.file_type() else {
                        continue;
                    };
                    if ft.is_symlink() && !safety.follow_symlinks {
                        *excluded.entry("symlink".into()).or_insert(0) += 1;
                        continue;
                    }
                    if ft.is_dir() {
                        if is_git_repository_dir(&ep) {
                            if group_git {
                                git_projects += 1;
                                indexable += 1;
                            } else {
                                *excluded.entry("git_project".into()).or_insert(0) += 1;
                            }
                            continue;
                        }
                        if let Some((cat, _)) = check_dir_exclusion(&ep, &safety, true) {
                            *excluded.entry(cat.to_string()).or_insert(0) += 1;
                            continue;
                        }
                        queue.push_back(ep);
                    } else if ft.is_file() {
                        if let Some((cat, _)) = check_file_exclusion(&ep, &safety, true) {
                            *excluded.entry(cat.to_string()).or_insert(0) += 1;
                            continue;
                        }
                        indexable += 1;
                    }
                }
                if truncated {
                    break;
                }
            }
            (
                RootAuditStatus::Ok,
                top_items,
                indexable,
                git_projects,
                excluded,
                truncated,
            )
        })();
        let _ = tx.send(result);
    });

    let (mut status, disk_top_items, disk_indexable_files, disk_git_projects, excluded_breakdown, truncated) =
        rx.recv_timeout(Duration::from_millis(2200)).unwrap_or((
            RootAuditStatus::PermissionBlocked,
            0,
            0,
            0,
            HashMap::new(),
            false,
        ));

    if status == RootAuditStatus::Ok && disk_indexable_files > indexed_in_db {
        if indexed_in_db >= settings.max_indexed_files || truncated {
            status = RootAuditStatus::CapReached;
        } else {
            status = RootAuditStatus::SyncNeeded;
        }
    }

    RootAuditReport {
        path: path_str,
        name,
        status,
        disk_top_items,
        disk_indexable_files,
        disk_git_projects,
        indexed_in_db,
        in_virtual_tree,
        excluded_breakdown,
        truncated,
    }
}

pub fn audit_counts(settings: &TidySettings, db: &ProfileDatabase) -> CountAuditResponse {
    let roots = resolve_watch_dirs(settings);
    let snap = load_or_build_virtual_tree(settings, db);

    let root_strs: Vec<String> = roots
        .iter()
        .map(|r| {
            r.canonicalize()
                .unwrap_or_else(|_| r.clone())
                .to_string_lossy()
                .to_string()
        })
        .collect();

    let mut vt_counts: HashMap<String, usize> = HashMap::new();
    for m in &snap.mappings {
        for rs in &root_strs {
            let prefix = format!("{}/", rs.trim_end_matches('/'));
            if &m.source_path == rs || m.source_path.starts_with(&prefix) {
                *vt_counts.entry(rs.clone()).or_insert(0) += 1;
                break;
            }
        }
    }

    let reports: Vec<RootAuditReport> = roots
        .into_iter()
        .map(|r| {
            let resolved = r.canonicalize().unwrap_or(r);
            let rs = resolved.to_string_lossy().to_string();
            let db_cnt = db.count_files_under_root(&rs);
            let vt_cnt = *vt_counts.get(&rs).unwrap_or(&0);
            audit_single_root(resolved, settings.clone(), db_cnt, vt_cnt)
        })
        .collect();

    let permission_blocked_count = reports
        .iter()
        .filter(|r| r.status == RootAuditStatus::PermissionBlocked)
        .count();

    CountAuditResponse {
        profile: settings.profile.clone(),
        total_db_files: db.count_files(),
        total_virtual_tree_files: snap.total_files,
        total_virtual_folders: snap.total_folders,
        max_indexed_files: settings.max_indexed_files,
        permission_blocked_count,
        roots: reports,
    }
}

pub fn list_physical_dir(dir: &Path, show_hidden: bool) -> Result<Vec<crate::models::FsEntry>, String> {
    if dir.is_symlink() {
        return Err("Symlink directory access blocked by safety policy".into());
    }
    let resolved = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    if crate::safety::is_system_path(&resolved) || crate::safety::is_sensitive_dir(&resolved) {
        return Err("OS system or sensitive directory blocked".into());
    }

    // Bounded 2.2s probe so macOS TCC dialog never freezes the GUI thread!
    let (tx, rx) = mpsc::channel();
    let res_clone = resolved.clone();
    thread::spawn(move || {
        let out = (|| -> Result<Vec<crate::models::FsEntry>, String> {
            let rd = fs::read_dir(&res_clone).map_err(|e| format!("Permission denied: {e}"))?;
            let mut entries = Vec::new();
            for entry in rd.flatten() {
                let name = crate::safety::normalize_text_nfc(&entry.file_name().to_string_lossy());
                if !show_hidden && (name.starts_with('.') || name.starts_with("~$")) {
                    continue;
                }
                if matches!(name.as_str(), ".DS_Store" | "Thumbs.db" | "desktop.ini") {
                    continue;
                }
                let ep = entry.path();
                let ft = entry.file_type().ok();
                let is_dir = ft.map(|f| f.is_dir()).unwrap_or(false);
                let is_git = is_dir && is_git_repository_dir(&ep);
                let meta = fs::metadata(&ep).ok();
                let size_bytes = if is_dir {
                    0
                } else {
                    meta.as_ref().map(|m| m.len()).unwrap_or(0)
                };
                let modified_at = meta
                    .and_then(|m| m.modified().ok())
                    .map(|t| {
                        let dt: chrono::DateTime<chrono::Utc> = t.into();
                        dt.to_rfc3339()
                    })
                    .unwrap_or_default();
                let ext = if is_dir {
                    String::new()
                } else {
                    ep.extension()
                        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
                        .unwrap_or_default()
                };
                let sensitive = !is_dir && crate::safety::is_sensitive_file(&ep);
                let is_image = !is_dir
                    && !sensitive
                    && matches!(ext.as_str(), ".png" | ".jpg" | ".jpeg" | ".webp" | ".gif");
                entries.push(crate::models::FsEntry {
                    name,
                    path: ep.to_string_lossy().to_string(),
                    is_dir,
                    is_virtual_dir: false,
                    is_git_project: is_git,
                    extension: ext.clone(),
                    kind: if is_git {
                        "Git Project".into()
                    } else if is_dir {
                        "Folder".into()
                    } else {
                        crate::virtual_tree::file_kind_label(&ext)
                    },
                    size_bytes,
                    modified_at,
                    is_sensitive: sensitive,
                    is_image,
                    text_preview: String::new(),
                    keywords: Vec::new(),
                    ai_reason: String::new(),
                });
            }
            entries.sort_by(|a, b| {
                b.is_dir
                    .cmp(&a.is_dir)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
            Ok(entries)
        })();
        let _ = tx.send(out);
    });

    rx.recv_timeout(Duration::from_millis(2200))
        .unwrap_or_else(|_| {
            Err("macOS permission required for this folder (grant access in Settings → Folders & File Audit)".into())
        })
}
