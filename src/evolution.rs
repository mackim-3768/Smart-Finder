use crate::classifier::cluster_vectors_kmeans;
use crate::config::TidySettings;
use crate::db::{utc_now_iso, ProfileDatabase};
use crate::embeddings::{cosine_similarity, ensure_embeddings, l2_normalize, EmbeddingEngine};
use crate::models::{EvolutionChange, EvolutionRunResult, VirtualFileMapping, VirtualTreeSnapshot};
use crate::safety::sanitize_relative_folder;
use crate::virtual_tree::{
    build_tree_and_table_from_mappings, compute_cohesion_score, load_or_build_virtual_tree,
};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

struct FolderProfile {
    centroid: Vec<f32>,
    sample_vecs: Vec<Vec<f32>>,
    keywords: HashSet<String>,
}

fn compute_folder_profiles(
    mappings: &[VirtualFileMapping],
    vectors: &HashMap<String, Vec<f32>>,
) -> HashMap<String, FolderProfile> {
    let mut grouped: HashMap<&str, Vec<&VirtualFileMapping>> = HashMap::new();
    for m in mappings {
        grouped.entry(m.virtual_folder.as_str()).or_default().push(m);
    }
    let mut out = HashMap::new();
    for (folder, members) in grouped {
        let vecs: Vec<&Vec<f32>> = members
            .iter()
            .filter_map(|m| vectors.get(&m.file_id).filter(|v| !v.is_empty()))
            .collect();
        if vecs.is_empty() {
            continue;
        }
        let dim = vecs[0].len();
        let mut centroid = vec![0.0f32; dim];
        let mut sample_vecs = Vec::new();
        for v in &vecs {
            if v.len() == dim {
                for d in 0..dim {
                    centroid[d] += v[d];
                }
                if sample_vecs.len() < 64 {
                    sample_vecs.push((*v).clone());
                }
            }
        }
        l2_normalize(&mut centroid);
        let mut kws = HashSet::new();
        for m in members.iter().take(200) {
            for k in m.keywords.iter().take(6) {
                kws.insert(k.to_lowercase());
            }
        }
        out.insert(
            folder.to_string(),
            FolderProfile {
                centroid,
                sample_vecs,
                keywords: kws,
            },
        );
    }
    out
}

fn avg_cohesion(snap: &VirtualTreeSnapshot) -> f32 {
    if snap.structure_table.is_empty() {
        return 0.0;
    }
    let vals: Vec<f32> = snap
        .structure_table
        .iter()
        .filter(|r| r.file_count >= 2)
        .map(|r| r.cohesion_score)
        .collect();
    let use_vals = if vals.is_empty() {
        snap.structure_table.iter().map(|r| r.cohesion_score).collect()
    } else {
        vals
    };
    let avg = use_vals.iter().sum::<f32>() / use_vals.len().max(1) as f32;
    (avg * 10.0).round() / 10.0
}

fn score_against_folder(m: &VirtualFileMapping, fvec: &[f32], fp: &FolderProfile) -> f32 {
    let c_sim = cosine_similarity(fvec, &fp.centroid).max(0.0);
    let mut top3 = [0.0f32; 3];
    for sv in &fp.sample_vecs {
        let s = cosine_similarity(fvec, sv).max(0.0);
        if s > top3[2] {
            top3[2] = s;
            if top3[2] > top3[1] {
                top3.swap(1, 2);
            }
            if top3[1] > top3[0] {
                top3.swap(0, 1);
            }
        }
    }
    let knn_sim = (top3[0] + top3[1] + top3[2]) / fp.sample_vecs.len().clamp(1, 3) as f32;
    let vec_sim = 0.50 * c_sim + 0.50 * knn_sim;

    let overlap = m
        .keywords
        .iter()
        .filter(|k| fp.keywords.contains(&k.to_lowercase()))
        .count();
    let kw_bonus = (overlap as f32 / 3.0).min(1.0);
    let scaled = if vec_sim > 0.0 {
        (vec_sim / 0.50).min(1.0)
    } else {
        0.0
    };
    (((0.72 * scaled + 0.28 * kw_bonus) * 100.0).min(99.0) * 10.0).round() / 10.0
}

pub fn run_evolution_pass(
    settings: &TidySettings,
    db: &ProfileDatabase,
    max_changes: usize,
) -> (EvolutionRunResult, VirtualTreeSnapshot) {
    let mut snap = load_or_build_virtual_tree(settings, db);
    let generation = db.next_evolution_generation();
    let cohesion_before = avg_cohesion(&snap);

    if snap.total_files < 2 {
        let empty = EvolutionRunResult {
            run_id: format!("evo-{}", &Uuid::new_v4().to_string()[..10]),
            profile: settings.profile.clone(),
            generation,
            created_at: utc_now_iso(),
            changes_count: 0,
            rehomed_count: 0,
            merged_count: 0,
            split_count: 0,
            avg_cohesion_before: cohesion_before,
            avg_cohesion_after: cohesion_before,
            summary: format!("Gen {generation}: Structure kept as-is (few files)"),
            changes: Vec::new(),
        };
        return (empty, snap);
    }

    let records = db.list_recent_files(settings.max_indexed_files.max(snap.mappings.len()));
    let embedder = EmbeddingEngine::new(settings.ai.clone(), settings.safety.clone());
    let vectors = ensure_embeddings(&records, db, &embedder);
    let feedback_rows = db.list_feedback();

    let mut changes = Vec::new();
    let mut rehomed_count = 0usize;
    let mut merged_count = 0usize;
    let mut split_count = 0usize;

    // 1) Rehome: Rescue Review / low-confidence items
    let profiles = compute_folder_profiles(&snap.mappings, &vectors);
    let eligible: Vec<String> = profiles
        .keys()
        .filter(|f| {
            !f.starts_with(&settings.review_folder)
                && !f.ends_with("/History")
                && !f.contains("Duplicates")
        })
        .cloned()
        .collect();

    let mut evaluated = 0usize;
    for m in &mut snap.mappings {
        if changes.len() >= max_changes || evaluated >= 1500 {
            break;
        }
        if m.manual_override
            || m.is_duplicate
            || matches!(m.version_status.as_deref(), Some("initial" | "revision"))
        {
            continue;
        }
        let Some(fvec) = vectors.get(&m.file_id) else {
            continue;
        };
        let in_review = m.virtual_folder.starts_with(&settings.review_folder);
        if !in_review && m.score >= 82.0 {
            continue;
        }
        evaluated += 1;

        let cur_score = if in_review {
            0.0
        } else {
            profiles
                .get(&m.virtual_folder)
                .map(|fp| score_against_folder(m, fvec, fp))
                .unwrap_or(m.score)
        };

        let mut best_target: Option<String> = None;
        let mut best_score = cur_score;
        for cand in &eligible {
            if cand == &m.virtual_folder {
                continue;
            }
            if let Some(fp) = profiles.get(cand) {
                let mut sc = score_against_folder(m, fvec, fp);
                for (fb_folder, fb_vec) in &feedback_rows {
                    if fb_folder == cand {
                        let s = cosine_similarity(fvec, fb_vec);
                        if s > 0.60 {
                            sc = (sc + 12.0).min(99.0);
                        }
                    }
                }
                if sc > best_score {
                    best_score = sc;
                    best_target = Some(cand.clone());
                }
            }
        }

        let min_accept = if in_review { 58.0 } else { 68.0 };
        let min_gain = if in_review { 0.0 } else { 10.0 };
        if let Some(target) = best_target {
            if best_score >= min_accept && best_score >= cur_score + min_gain {
                let old_f = m.virtual_folder.clone();
                m.virtual_folder = target.clone();
                m.score = best_score;
                m.reason = format!(
                    "AI Evolution (Gen {generation}): Rehomed to '{}' ({:.0} pts)",
                    target.rsplit('/').next().unwrap_or(&target),
                    best_score
                );
                rehomed_count += 1;
                changes.push(EvolutionChange {
                    kind: "rehome".into(),
                    title: m.filename.clone(),
                    from_folder: old_f,
                    to_folder: target,
                    affected_files: 1,
                    reason: format!("Improved affinity {:.0} → {:.0}", cur_score, best_score),
                    score_before: Some(cur_score),
                    score_after: Some(best_score),
                });
            }
        }
    }

    // 2) Merge similar 05. Auto Clusters folders (>= 0.74 cosine)
    let profiles2 = compute_folder_profiles(&snap.mappings, &vectors);
    let mut auto_folders: Vec<String> = profiles2
        .keys()
        .filter(|f| f.starts_with("05. Auto Clusters/"))
        .cloned()
        .collect();
    auto_folders.sort();

    let mut merged_away: HashSet<String> = HashSet::new();
    for i in 0..auto_folders.len() {
        if changes.len() >= max_changes {
            break;
        }
        let fa = &auto_folders[i];
        if merged_away.contains(fa) {
            continue;
        }
        for j in (i + 1)..auto_folders.len() {
            if changes.len() >= max_changes {
                break;
            }
            let fb = &auto_folders[j];
            if merged_away.contains(fb) {
                continue;
            }
            if let (Some(pa), Some(pb)) = (profiles2.get(fa), profiles2.get(fb)) {
                let sim = cosine_similarity(&pa.centroid, &pb.centroid);
                if sim >= 0.74 {
                    let cnt_a = snap.mappings.iter().filter(|m| m.virtual_folder == *fa).count();
                    let cnt_b = snap.mappings.iter().filter(|m| m.virtual_folder == *fb).count();
                    let (keep, drop_f) = if cnt_a >= cnt_b { (fa, fb) } else { (fb, fa) };
                    let mut moved = 0usize;
                    for m in &mut snap.mappings {
                        if m.virtual_folder == *drop_f && !m.manual_override {
                            m.virtual_folder = keep.clone();
                            m.reason = format!(
                                "AI Evolution (Gen {generation}): Merged similar cluster ({:.0}%)",
                                sim * 100.0
                            );
                            moved += 1;
                        }
                    }
                    if moved > 0 {
                        merged_away.insert(drop_f.clone());
                        merged_count += 1;
                        changes.push(EvolutionChange {
                            kind: "merge".into(),
                            title: format!(
                                "{} → {}",
                                drop_f.rsplit('/').next().unwrap_or(drop_f),
                                keep.rsplit('/').next().unwrap_or(keep)
                            ),
                            from_folder: drop_f.clone(),
                            to_folder: keep.clone(),
                            affected_files: moved,
                            reason: format!("High cluster similarity ({:.0}%)", sim * 100.0),
                            score_before: None,
                            score_after: Some((sim * 100.0).round()),
                        });
                        if drop_f == fa {
                            break;
                        }
                    }
                }
            }
        }
    }

    // 3) Split oversized (>=10) low-cohesion (<=64%) folders using O(N) K-Means
    let mut folder_members: HashMap<String, Vec<String>> = HashMap::new();
    for m in &snap.mappings {
        if !m.manual_override
            && !m.virtual_folder.starts_with(&settings.review_folder)
            && !m.virtual_folder.ends_with("/History")
            && !m.virtual_folder.contains("Duplicates")
            && m.virtual_folder.matches('/').count() < 3
        {
            folder_members
                .entry(m.virtual_folder.clone())
                .or_default()
                .push(m.file_id.clone());
        }
    }

    for (folder, member_ids) in folder_members {
        if changes.len() >= max_changes || member_ids.len() < 10 {
            continue;
        }
        let coh = compute_cohesion_score(&member_ids, &vectors);
        if coh > 64.0 {
            continue;
        }
        let n_sub = if member_ids.len() >= 24 { 3 } else { 2 };
        let sub_groups = cluster_vectors_kmeans(&member_ids, &vectors, n_sub, 3);
        if sub_groups.len() < 2 {
            continue;
        }
        let avg_new = sub_groups
            .values()
            .map(|ids| compute_cohesion_score(ids, &vectors))
            .sum::<f32>()
            / sub_groups.len() as f32;
        if avg_new < coh + 8.0 {
            continue;
        }

        let mut created_names = Vec::new();
        let mut used = HashSet::new();
        for (sub_idx, sub_ids) in sub_groups {
            let sub_set: HashSet<&str> = sub_ids.iter().map(|s| s.as_str()).collect();
            let mut kw_c: HashMap<String, usize> = HashMap::new();
            for m in &snap.mappings {
                if sub_set.contains(m.file_id.as_str()) {
                    for k in m.keywords.iter().take(4) {
                        *kw_c.entry(k.clone()).or_insert(0) += 1;
                    }
                }
            }
            let mut kws: Vec<(String, usize)> = kw_c.into_iter().collect();
            kws.sort_by(|a, b| b.1.cmp(&a.1));
            let base = if !kws.is_empty() {
                kws.into_iter()
                    .take(2)
                    .map(|(k, _)| k)
                    .collect::<Vec<_>>()
                    .join("_")
            } else {
                format!("Topic_{}", sub_idx + 1)
            };
            let mut sub_name = base.clone();
            let mut n = 2;
            while !used.insert(sub_name.to_lowercase()) {
                sub_name = format!("{base}_{n}");
                n += 1;
            }
            let new_folder = sanitize_relative_folder(&format!("{folder}/{sub_name}"));
            created_names.push(sub_name.clone());
            for m in &mut snap.mappings {
                if sub_set.contains(m.file_id.as_str()) && !m.manual_override {
                    m.virtual_folder = new_folder.clone();
                    m.reason = format!("AI Evolution (Gen {generation}): Split into {sub_name}");
                }
            }
        }
        split_count += 1;
        changes.push(EvolutionChange {
            kind: "split".into(),
            title: format!(
                "{} → {}",
                folder.rsplit('/').next().unwrap_or(&folder),
                created_names.join(", ")
            ),
            from_folder: folder.clone(),
            to_folder: format!("{folder}/{{{}}}", created_names.join(", ")),
            affected_files: member_ids.len(),
            reason: format!("Cohesion improved {:.0}% → {:.0}%", coh, avg_new),
            score_before: Some(coh),
            score_after: Some(avg_new),
        });
    }

    let (nodes, table, md) = build_tree_and_table_from_mappings(&snap.mappings, &vectors);
    snap.tree_nodes = nodes;
    snap.structure_table = table;
    snap.tree_markdown = md;
    snap.total_folders = snap.structure_table.len();
    snap.generated_at = utc_now_iso();
    let _ = db.save_virtual_tree(&snap);

    let cohesion_after = avg_cohesion(&snap);
    let summary = if changes.is_empty() {
        format!("Gen {generation}: Optimal structure preserved (cohesion {cohesion_after:.0}%)")
    } else {
        format!(
            "Gen {generation}: Rehomed {rehomed_count}, Merged {merged_count}, Split {split_count}"
        )
    };

    let result = EvolutionRunResult {
        run_id: format!("evo-{}", &Uuid::new_v4().to_string()[..10]),
        profile: settings.profile.clone(),
        generation,
        created_at: utc_now_iso(),
        changes_count: changes.len(),
        rehomed_count,
        merged_count,
        split_count,
        avg_cohesion_before: cohesion_before,
        avg_cohesion_after: cohesion_after,
        summary,
        changes,
    };
    let _ = db.save_evolution_run(&result);
    (result, snap)
}
