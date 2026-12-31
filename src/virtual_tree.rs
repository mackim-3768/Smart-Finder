use crate::classifier::classify_files;
use crate::config::TidySettings;
use crate::db::{utc_now_iso, ProfileDatabase};
use crate::dedup::{detect_exact_duplicates, detect_version_statuses};
use crate::embeddings::{cosine_similarity, ensure_embeddings, l2_normalize, EmbeddingEngine};
use crate::models::{
    FolderStructureRow, FolderTreeNode, FsEntry, TreeFileBrief, VirtualFileMapping,
    VirtualTreeSnapshot,
};
use crate::safety::{is_sensitive_file, sanitize_relative_folder};
use crate::scanner::scan_directory;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

pub fn compute_cohesion_score(
    file_ids: &[String],
    vectors: &HashMap<String, Vec<f32>>,
) -> f32 {
    let vecs: Vec<&Vec<f32>> = file_ids
        .iter()
        .filter_map(|id| vectors.get(id).filter(|v| !v.is_empty()))
        .collect();
    if vecs.is_empty() {
        return 0.0;
    }
    if vecs.len() == 1 {
        return 100.0;
    }
    let dim = vecs[0].len();
    let vecs: Vec<&Vec<f32>> = vecs.into_iter().filter(|v| v.len() == dim).collect();
    if vecs.len() < 2 {
        return 100.0;
    }

    let mean_sim = if vecs.len() > 80 {
        let mut centroid = vec![0.0f32; dim];
        for v in &vecs {
            for d in 0..dim {
                centroid[d] += v[d];
            }
        }
        l2_normalize(&mut centroid);
        let sum: f32 = vecs
            .iter()
            .map(|v| cosine_similarity(v, &centroid).max(0.0))
            .sum();
        sum / vecs.len() as f32
    } else {
        let mut sum = 0.0f32;
        let mut pairs = 0usize;
        for i in 0..vecs.len() {
            for j in (i + 1)..vecs.len() {
                sum += cosine_similarity(vecs[i], vecs[j]).max(0.0);
                pairs += 1;
            }
        }
        if pairs > 0 {
            sum / pairs as f32
        } else {
            0.0
        }
    };

    let scaled = if mean_sim > 0.05 {
        ((mean_sim / 0.55) * 100.0).clamp(20.0, 100.0)
    } else {
        mean_sim * 100.0
    };
    (scaled * 10.0).round() / 10.0
}

pub fn build_tree_and_table_from_mappings(
    mappings: &[VirtualFileMapping],
    vectors: &HashMap<String, Vec<f32>>,
) -> (Vec<FolderTreeNode>, Vec<FolderStructureRow>, String) {
    let mut by_folder: BTreeMap<String, Vec<&VirtualFileMapping>> = BTreeMap::new();
    for m in mappings {
        by_folder
            .entry(m.virtual_folder.clone())
            .or_default()
            .push(m);
    }

    let mut structure_rows = Vec::new();
    for (folder, members) in &by_folder {
        let ids: Vec<String> = members.iter().map(|m| m.file_id.clone()).collect();
        let cohesion = compute_cohesion_score(&ids, vectors);
        let total_size: u64 = members.iter().map(|m| m.size_bytes).sum();

        let mut kw_c: HashMap<String, usize> = HashMap::new();
        for m in members {
            for kw in m.keywords.iter().take(6) {
                *kw_c.entry(kw.clone()).or_insert(0) += 1;
            }
        }
        let mut kws: Vec<(String, usize)> = kw_c.into_iter().collect();
        kws.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let top_kws: Vec<String> = kws.into_iter().take(4).map(|(k, _)| k).collect();

        let source_type = if folder.ends_with("/History") {
            "version_history"
        } else if folder.contains("Duplicates") {
            "duplicate"
        } else {
            "taxonomy"
        };
        let project_group = folder.split('/').next().unwrap_or("Other").to_string();
        let avg_score: f32 = members.iter().map(|m| m.score).sum::<f32>() / members.len().max(1) as f32;
        let kw_txt = if top_kws.is_empty() {
            "metadata".to_string()
        } else {
            top_kws.join(", ")
        };
        let rationale = match source_type {
            "duplicate" => format!("{} exact SHA-256 duplicate copies (virtual separation)", members.len()),
            "version_history" => format!("{} previous revisions separated from latest ({})", members.len(), kw_txt),
            "cluster_llm" => format!("Auto-clustered {} files · cohesion {:.0}% ({})", members.len(), cohesion, kw_txt),
            "review" => format!("{} uncategorized items pending review", members.len()),
            _ => format!("{} items matched ({}) · avg {:.0} pts", members.len(), kw_txt, avg_score),
        };

        structure_rows.push(FolderStructureRow {
            project_group,
            folder_path: folder.clone(),
            source_type: source_type.to_string(),
            file_count: members.len(),
            total_size_bytes: total_size,
            cohesion_score: cohesion,
            top_keywords: top_kws,
            rationale,
        });
    }

    // Build nested FolderTreeNode hierarchy
    let mut nodes_map: BTreeMap<String, FolderTreeNode> = BTreeMap::new();
    for row in &structure_rows {
        let parts: Vec<&str> = row.folder_path.split('/').collect();
        let mut acc = Vec::new();
        for (depth, part) in parts.iter().enumerate() {
            acc.push(*part);
            let full = acc.join("/");
            nodes_map.entry(full.clone()).or_insert_with(|| FolderTreeNode {
                node_id: full.clone(),
                name: (*part).to_string(),
                full_path: full.clone(),
                depth,
                file_count: 0,
                total_size_bytes: 0,
                cohesion_score: 0.0,
                source_type: if depth == 0 {
                    "project_root".into()
                } else {
                    row.source_type.clone()
                },
                top_keywords: Vec::new(),
                rationale: String::new(),
                files: Vec::new(),
                children: Vec::new(),
            });
        }
        if let Some(leaf) = nodes_map.get_mut(&row.folder_path) {
            leaf.source_type = row.source_type.clone();
            leaf.cohesion_score = row.cohesion_score;
            leaf.top_keywords = row.top_keywords.clone();
            leaf.rationale = row.rationale.clone();
            if let Some(members) = by_folder.get(&row.folder_path) {
                leaf.files = members
                    .iter()
                    .take(50)
                    .map(|m| TreeFileBrief {
                        file_id: m.file_id.clone(),
                        filename: m.filename.clone(),
                        source_path: m.source_path.clone(),
                        score: m.score,
                        size_bytes: m.size_bytes,
                        extension: m.extension.clone(),
                    })
                    .collect();
            }
        }
    }

    // Aggregate counts bottom-up
    let all_keys: Vec<String> = {
        let mut ks: Vec<String> = nodes_map.keys().cloned().collect();
        ks.sort_by(|a, b| b.matches('/').count().cmp(&a.matches('/').count()).then_with(|| a.cmp(b)));
        ks
    };

    for key in all_keys {
        let direct_members = by_folder.get(&key);
        let direct_cnt = direct_members.map(|v| v.len()).unwrap_or(0);
        let direct_sz: u64 = direct_members
            .map(|v| v.iter().map(|m| m.size_bytes).sum())
            .unwrap_or(0);

        if let Some(node) = nodes_map.get_mut(&key) {
            let child_cnt: usize = node.children.iter().map(|c| c.file_count).sum();
            let child_sz: u64 = node.children.iter().map(|c| c.total_size_bytes).sum();
            node.file_count = direct_cnt + child_cnt;
            node.total_size_bytes = direct_sz + child_sz;
            if node.cohesion_score == 0.0 && !node.children.is_empty() {
                node.cohesion_score = node.children.iter().map(|c| c.cohesion_score).sum::<f32>()
                    / node.children.len() as f32;
            }
            node.children.sort_by(|a, b| a.name.cmp(&b.name));
        }

        if let Some(slash) = key.rfind('/') {
            let parent_key = key[..slash].to_string();
            if let Some(child_node) = nodes_map.remove(&key) {
                if let Some(parent) = nodes_map.get_mut(&parent_key) {
                    parent.children.push(child_node);
                }
            }
        }
    }

    let mut roots: Vec<FolderTreeNode> = nodes_map.into_values().collect();
    roots.sort_by(|a, b| a.name.cmp(&b.name));
    for r in &mut roots {
        r.children.sort_by(|a, b| a.name.cmp(&b.name));
    }

    let markdown = render_tree_markdown(&roots, &structure_rows);
    (roots, structure_rows, markdown)
}

fn render_tree_markdown(roots: &[FolderTreeNode], rows: &[FolderStructureRow]) -> String {
    let mut lines = vec![
        "# Smart Finder — AI Virtual Folder Tree Structure".to_string(),
        String::new(),
        "```text".to_string(),
        "AI Virtual Workspace/".to_string(),
    ];
    fn walk(nodes: &[FolderTreeNode], prefix: &str, lines: &mut Vec<String>) {
        for (i, n) in nodes.iter().enumerate() {
            let is_last = i + 1 == nodes.len();
            let branch = if is_last { "└── " } else { "├── " };
            lines.push(format!(
                "{prefix}{branch}{}/ ({} files · cohesion {:.0}%)",
                n.name, n.file_count, n.cohesion_score
            ));
            let next_prefix = format!("{prefix}{}", if is_last { "    " } else { "│   " });
            let shown = n.files.len().min(15);
            for (fi, f) in n.files.iter().take(shown).enumerate() {
                let flast = fi + 1 == shown && n.files.len() <= shown && n.children.is_empty();
                let fb = if flast { "└── " } else { "├── " };
                lines.push(format!("{next_prefix}{fb}{} ({:.0})", f.filename, f.score));
            }
            if n.files.len() > shown {
                let fb = if n.children.is_empty() { "└── " } else { "├── " };
                lines.push(format!(
                    "{next_prefix}{fb}... (+{} more)",
                    n.files.len() - shown
                ));
            }
            if !n.children.is_empty() {
                walk(&n.children, &next_prefix, lines);
            }
        }
    }
    walk(roots, "", &mut lines);
    lines.push("```".to_string());
    lines.push(String::new());
    lines.push("| Project | AI Folder Path | Files | Cohesion | Rationale |".to_string());
    lines.push("|---|---|---:|---:|---|".to_string());
    for r in rows {
        lines.push(format!(
            "| {} | `{}` | {} | {:.0}% | {} |",
            r.project_group, r.folder_path, r.file_count, r.cohesion_score, r.rationale
        ));
    }
    lines.join("\n")
}

pub fn build_virtual_tree(
    settings: &TidySettings,
    db: &ProfileDatabase,
    scan_dirs: Option<&[PathBuf]>,
    mode: &str,
    max_files: Option<usize>,
) -> VirtualTreeSnapshot {
    let cap = max_files.unwrap_or(settings.max_indexed_files);
    db.prune_hidden_files();

    if let Some(dirs) = scan_dirs {
        for sd in dirs {
            if sd.exists() && sd.is_dir() {
                scan_directory(sd, settings, db, true, cap, settings.group_git_projects);
            }
        }
    }

    let candidate_records = db.list_recent_files(cap);
    let all_records: Vec<_> = candidate_records
        .into_iter()
        .filter(|r| {
            let p = Path::new(&r.path);
            p.exists() && !(settings.safety.exclude_sensitive_content && is_sensitive_file(p))
        })
        .collect();

    let embedder = EmbeddingEngine::new(settings.ai.clone(), settings.safety.clone());
    if all_records.is_empty() {
        let empty = VirtualTreeSnapshot {
            profile: settings.profile.clone(),
            mode: mode.to_string(),
            generated_at: utc_now_iso(),
            llm_backend_used: "builtin:keyphrase-namer".into(),
            embedding_backend_used: embedder.backend_signature().to_string(),
            ..Default::default()
        };
        let _ = db.save_virtual_tree(&empty);
        return empty;
    }

    let vectors = ensure_embeddings(&all_records, db, &embedder);
    let decisions = classify_files(&all_records, &vectors, settings, db, &embedder, mode);

    let exact_dup_ids = detect_exact_duplicates(&all_records);
    let folder_map: HashMap<String, String> = decisions
        .iter()
        .map(|(k, d)| (k.clone(), d.target_folder.clone()))
        .collect();
    let version_info = detect_version_statuses(&all_records, &folder_map);

    // Preserve manual overrides (skip legacy 5-root names during migration)
    let mut prev_overrides: HashMap<String, String> = HashMap::new();
    if mode == "hybrid" {
        if let Some(prev) = db.load_virtual_tree() {
            for pm in prev.mappings {
                let is_legacy = pm.virtual_folder.starts_with("01. ThunderSoft")
                    || pm.virtual_folder.starts_with("02. YONLAB")
                    || pm.virtual_folder.starts_with("03. Personal")
                    || pm.virtual_folder.starts_with("04. Development")
                    || pm.virtual_folder.contains("Auto Clusters")
                    || pm.virtual_folder.starts_with("99. Review");
                if pm.manual_override && !is_legacy {
                    prev_overrides.insert(pm.file_id, pm.virtual_folder);
                }
            }
        }
    }

    let mut mappings = Vec::with_capacity(all_records.len());
    let mut source_dirs = HashSet::new();

    for rec in &all_records {
        let Some(dec) = decisions.get(&rec.id) else {
            continue;
        };
        source_dirs.insert(rec.parent_dir.clone());
        let is_dup = exact_dup_ids.contains(&rec.id);
        let v_tuple = version_info.get(&rec.id);
        let v_status = v_tuple.map(|(s, _)| s.clone());

        let (vfolder, reason, manual) = if let Some(ov) = prev_overrides.get(&rec.id) {
            (
                sanitize_relative_folder(ov),
                format!("Manual override ({ov})"),
                true,
            )
        } else if is_dup {
            let root_proj = dec
                .target_folder
                .split('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("MacKim");
            (
                sanitize_relative_folder(&format!("{root_proj}/Duplicates")),
                "Exact SHA-256 duplicate (virtual separation)".into(),
                false,
            )
        } else if let Some((st, proj)) = v_tuple {
            if st == "initial" || st == "revision" {
                (
                    sanitize_relative_folder(&format!("{proj}/History")),
                    format!("Previous document version ({st})"),
                    false,
                )
            } else {
                (sanitize_relative_folder(&dec.target_folder), dec.reason.clone(), false)
            }
        } else {
            let mut vf = sanitize_relative_folder(&dec.target_folder);
            let mut rsn = dec.reason.clone();
            if rec.mime_group == "git_project" && vf == "MacKim/Documents" {
                vf = "MacKim/Projects".into();
                rsn = "Git project folder grouping".into();
            }
            (vf, rsn, false)
        };

        mappings.push(VirtualFileMapping {
            file_id: rec.id.clone(),
            filename: rec.filename.clone(),
            source_path: rec.path.clone(),
            parent_dir: rec.parent_dir.clone(),
            virtual_folder: vfolder,
            score: dec.score,
            size_bytes: rec.size_bytes,
            modified_at: rec.modified_at.clone(),
            extension: rec.extension.clone(),
            mime_group: rec.mime_group.clone(),
            mode_source: dec.mode_source.clone(),
            reason,
            keywords: rec.keywords.iter().take(6).cloned().collect(),
            text_preview: rec.text_preview.chars().take(120).collect(),
            is_duplicate: is_dup,
            version_status: v_status,
            manual_override: manual,
        });
    }

    let (tree_nodes, structure_table, tree_markdown) =
        build_tree_and_table_from_mappings(&mappings, &vectors);
    let mut sdirs: Vec<String> = source_dirs.into_iter().collect();
    sdirs.sort();

    let snap = VirtualTreeSnapshot {
        profile: settings.profile.clone(),
        mode: mode.to_string(),
        generated_at: utc_now_iso(),
        llm_backend_used: if settings.ai.llm_backend == "ollama" {
            format!("ollama:{}", settings.ai.llm_model)
        } else {
            "builtin:keyphrase-namer".into()
        },
        embedding_backend_used: embedder.backend_signature().to_string(),
        total_files: mappings.len(),
        total_folders: structure_table.len(),
        source_dirs: sdirs,
        tree_nodes,
        structure_table,
        tree_markdown,
        mappings,
    };
    let _ = db.save_virtual_tree(&snap);
    snap
}

pub fn load_or_build_virtual_tree(settings: &TidySettings, db: &ProfileDatabase) -> VirtualTreeSnapshot {
    if let Some(snap) = db.load_virtual_tree() {
        let has_legacy = snap.tree_nodes.iter().any(|n| {
            n.name.starts_with("01. ThunderSoft")
                || n.name.starts_with("02. YONLAB")
                || n.name.starts_with("03. Personal")
                || n.name.starts_with("04. Development")
                || n.name.contains("Auto Clusters")
                || n.name.contains("Review")
        });
        if !has_legacy {
            return snap;
        }
    }
    build_virtual_tree(settings, db, None, "hybrid", None)
}

pub fn list_virtual_folder(snap: &VirtualTreeSnapshot, folder: &str) -> Vec<FsEntry> {
    let clean = folder.trim().trim_matches('/');
    let mut child_counts: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    let mut direct_files = Vec::new();

    for m in &snap.mappings {
        let vf = m.virtual_folder.trim_matches('/');
        if vf == clean {
            let is_git_proj = m.mime_group == "git_project";
            let ext = m.extension.to_lowercase();
            let is_img = !is_git_proj && matches!(ext.as_str(), ".png" | ".jpg" | ".jpeg" | ".webp" | ".gif");
            direct_files.push(FsEntry {
                name: m.filename.clone(),
                path: m.source_path.clone(),
                is_dir: is_git_proj,
                is_virtual_dir: false,
                is_git_project: is_git_proj,
                extension: if is_git_proj { String::new() } else { ext.clone() },
                kind: if is_git_proj {
                    "Git Project".into()
                } else {
                    file_kind_label(&ext)
                },
                size_bytes: m.size_bytes,
                modified_at: m.modified_at.clone(),
                is_sensitive: false,
                is_image: is_img,
                text_preview: m.text_preview.clone(),
                keywords: m.keywords.clone(),
                ai_reason: m.reason.clone(),
            });
        } else if clean.is_empty() || vf.starts_with(&format!("{clean}/")) {
            let rem = if clean.is_empty() {
                vf
            } else {
                &vf[clean.len() + 1..]
            };
            if let Some(next_seg) = rem.split('/').next() {
                let child_full = if clean.is_empty() {
                    next_seg.to_string()
                } else {
                    format!("{clean}/{next_seg}")
                };
                let entry = child_counts.entry(child_full).or_insert((0, 0));
                entry.0 += 1;
                entry.1 += m.size_bytes;
            }
        }
    }

    let mut entries = Vec::new();
    for (child_full, (cnt, sz)) in child_counts {
        let name = child_full.rsplit('/').next().unwrap_or(&child_full).to_string();
        entries.push(FsEntry {
            name,
            path: format!("__VIRTUAL__:{child_full}"),
            is_dir: true,
            is_virtual_dir: true,
            is_git_project: false,
            extension: String::new(),
            kind: format!("AI Folder ({cnt})"),
            size_bytes: sz,
            modified_at: snap.generated_at.clone(),
            is_sensitive: false,
            is_image: false,
            text_preview: String::new(),
            keywords: Vec::new(),
            ai_reason: String::new(),
        });
    }
    direct_files.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    entries.extend(direct_files);
    entries
}

pub fn rename_virtual_folder(
    settings: &TidySettings,
    db: &ProfileDatabase,
    old_folder: &str,
    new_folder: &str,
) -> VirtualTreeSnapshot {
    let mut snap = load_or_build_virtual_tree(settings, db);
    let old_clean = sanitize_relative_folder(old_folder);
    let new_clean = sanitize_relative_folder(new_folder);
    for m in &mut snap.mappings {
        if m.virtual_folder == old_clean {
            m.virtual_folder = new_clean.clone();
            m.manual_override = true;
        } else if let Some(rest) = m.virtual_folder.strip_prefix(&format!("{old_clean}/")) {
            m.virtual_folder = format!("{new_clean}/{rest}");
            m.manual_override = true;
        }
    }
    let stored = db.get_embeddings();
    let vecs: HashMap<String, Vec<f32>> = stored.into_iter().map(|(k, (_, v))| (k, v)).collect();
    let (nodes, table, md) = build_tree_and_table_from_mappings(&snap.mappings, &vecs);
    snap.tree_nodes = nodes;
    snap.structure_table = table;
    snap.tree_markdown = md;
    snap.total_folders = snap.structure_table.len();
    snap.generated_at = utc_now_iso();
    let _ = db.save_virtual_tree(&snap);
    snap
}

pub fn file_kind_label(ext: &str) -> String {
    match ext {
        ".pdf" => "PDF Document",
        ".pptx" => "Presentation",
        ".docx" | ".hwpx" | ".hwp" => "Document",
        ".xlsx" | ".csv" => "Spreadsheet",
        ".png" | ".jpg" | ".jpeg" | ".webp" | ".gif" | ".heic" => "Image",
        ".zip" | ".tar" | ".gz" | ".tgz" | ".dmg" => "Archive / Disk Image",
        ".rs" | ".py" | ".ts" | ".tsx" | ".js" | ".go" | ".sh" | ".json" | ".toml" | ".yaml" => {
            "Source / Config"
        }
        ".md" | ".txt" => "Text / Markdown",
        ".mp4" | ".mov" | ".mkv" => "Video",
        _ => "File",
    }
    .to_string()
}
