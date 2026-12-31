use crate::config::{is_local_or_private_url, ClusterGranularity, TidySettings};
use crate::db::ProfileDatabase;
use crate::embeddings::{cosine_similarity, l2_normalize, EmbeddingEngine};
use crate::models::{FileRecord, ScoreBreakdown};
use crate::safety::sanitize_relative_folder;
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ClassificationDecision {
    pub target_folder: String,
    pub score: f32,
    pub status: String,      // "recommended" | "review"
    pub mode_source: String, // "taxonomy" | "cluster_llm" | "feedback" | "review"
    pub breakdown: ScoreBreakdown,
    pub reason: String,
}

struct FolderPrototype {
    folder: String,
    centroid: Vec<f32>,
    keywords: HashSet<String>,
    extensions: HashSet<String>,
}

const NOISY_CLUSTER_TOKENS: &[&str] = &[
    "bool", "int", "float", "str", "bin", "png", "jpg", "jpeg", "gif", "webp", "pdf", "docx",
    "pptx", "xlsx", "txt", "json", "yaml", "yml", "csv", "zip", "tmp", "temp", "data", "file",
    "files", "true", "false", "null", "none", "image", "img", "var", "def", "class", "return",
    "import", "from", "const", "type", "index", "config", "item", "items", "value", "values",
    "name", "path", "new", "old", "test", "copy", "default", "output", "input", "result", "log",
    "hdr", "pro", "snc", "npy", "trk", "onnx", "back_end",
];

fn is_clean_topic_token(tok: &str) -> bool {
    let low = tok.trim().to_lowercase();
    let len = low.chars().count();
    if !(2..=22).contains(&len) {
        return false;
    }
    if NOISY_CLUSTER_TOKENS.contains(&low.as_str()) {
        return false;
    }
    if low.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    if low.matches('_').count() >= 2 && low.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    if len >= 8 && low.chars().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    true
}

pub fn name_cluster(
    records: &[&FileRecord],
    cluster_idx: usize,
    settings: &TidySettings,
) -> (String, String) {
    if (settings.ai.llm_backend == "ollama" || settings.ai.llm_backend == "auto")
        && (settings.safety.allow_external_api
            || is_local_or_private_url(&settings.ai.ollama_base_url))
    {
        if let Some(res) = try_ollama_name_cluster(records, settings) {
            return res;
        }
    }

    let mut kw_counts: HashMap<String, usize> = HashMap::new();
    let mut mime_counts: HashMap<&str, usize> = HashMap::new();
    for rec in records {
        *mime_counts.entry(rec.mime_group.as_str()).or_insert(0) += 1;
        for kw in rec.keywords.iter().take(8) {
            if is_clean_topic_token(kw) {
                *kw_counts.entry(kw.clone()).or_insert(0) += 1;
            }
        }
    }
    let mut kws: Vec<(String, usize)> = kw_counts.into_iter().collect();
    kws.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let top_kws: Vec<String> = kws.into_iter().take(2).map(|(k, _)| k).collect();

    let top_mime = mime_counts
        .into_iter()
        .max_by_key(|(_, c)| *c)
        .map(|(m, _)| m)
        .unwrap_or("other");
    let mime_label = match top_mime {
        "presentation" => "Slides",
        "document" => "Docs",
        "spreadsheet" => "Sheets",
        "image" => "Images",
        "code" => "Code",
        "git_project" => "Projects",
        "archive" => "Archives",
        "text" => "Notes",
        _ => "Files",
    };

    let folder = if top_kws.len() >= 2 {
        format!("MacKim/{}_{}", top_kws[0], top_kws[1])
    } else if top_kws.len() == 1 {
        format!("MacKim/{}_{}", top_kws[0], mime_label)
    } else {
        format!("MacKim/{}_{}", mime_label, cluster_idx + 1)
    };
    let kw_desc = if top_kws.is_empty() {
        mime_label.to_string()
    } else {
        top_kws.join(", ")
    };
    let reason = format!(
        "Auto-clustered {} similar files (topics: {})",
        records.len(),
        kw_desc
    );
    (sanitize_relative_folder(&folder), reason)
}

fn try_ollama_name_cluster(
    records: &[&FileRecord],
    settings: &TidySettings,
) -> Option<(String, String)> {
    let url = format!(
        "{}/api/generate",
        settings.ai.ollama_base_url.trim_end_matches('/')
    );
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    let sample: String = records
        .iter()
        .take(5)
        .map(|r| format!("- {} ({})", r.filename, r.keywords.join(", ")))
        .collect::<Vec<_>>()
        .join("\n");
    let prompt = format!(
        "Group these local files into one concise 2-level folder path starting with 'MacKim/'. Return JSON only: {{\"folder\": \"...\", \"reason\": \"...\"}}\n{sample}"
    );
    let resp = agent
        .post(&url)
        .send_json(serde_json::json!({
            "model": settings.ai.llm_model,
            "prompt": prompt,
            "stream": false,
            "format": "json"
        }))
        .ok()?;
    let val: serde_json::Value = resp.into_json().ok()?;
    let raw = val.get("response")?.as_str()?;
    let parsed: serde_json::Value = serde_json::from_str(raw).ok()?;
    let folder = parsed.get("folder")?.as_str()?.trim();
    if folder.is_empty() {
        return None;
    }
    let reason = parsed
        .get("reason")
        .and_then(|v| v.as_str())
        .unwrap_or("Local LLM cluster naming")
        .to_string();
    Some((sanitize_relative_folder(folder), reason))
}

/// O(N * K) Pure-Rust Cosine K-Means++ clustering for arbitrary scale up to 10,000+ files.
pub fn cluster_vectors_kmeans(
    ids: &[String],
    vectors: &HashMap<String, Vec<f32>>,
    k: usize,
    min_cluster_size: usize,
) -> HashMap<usize, Vec<String>> {
    let valid: Vec<(&String, &Vec<f32>)> = ids
        .iter()
        .filter_map(|id| vectors.get(id).filter(|v| !v.is_empty()).map(|v| (id, v)))
        .collect();
    if valid.len() < min_cluster_size.max(2) {
        return HashMap::new();
    }
    let dim = valid[0].1.len();
    let k = k.clamp(2, (valid.len() / min_cluster_size.max(2)).max(2));

    // Deterministic evenly-spaced initialization (reproducible, O(K))
    let step = (valid.len() / k).max(1);
    let mut centroids: Vec<Vec<f32>> = (0..k)
        .map(|i| valid[(i * step) % valid.len()].1.clone())
        .collect();

    let mut assignments = vec![0usize; valid.len()];
    for _iter in 0..8 {
        let mut changed = false;
        for (idx, (_, vec)) in valid.iter().enumerate() {
            let mut best_c = 0usize;
            let mut best_sim = f32::NEG_INFINITY;
            for (c_idx, cen) in centroids.iter().enumerate() {
                let s = cosine_similarity(vec, cen);
                if s > best_sim {
                    best_sim = s;
                    best_c = c_idx;
                }
            }
            if assignments[idx] != best_c {
                assignments[idx] = best_c;
                changed = true;
            }
        }
        if !changed {
            break;
        }
        let mut sums = vec![vec![0.0f32; dim]; k];
        let mut counts = vec![0usize; k];
        for (idx, (_, vec)) in valid.iter().enumerate() {
            let c = assignments[idx];
            counts[c] += 1;
            for d in 0..dim {
                sums[c][d] += vec[d];
            }
        }
        for c in 0..k {
            if counts[c] > 0 {
                l2_normalize(&mut sums[c]);
                centroids[c] = std::mem::take(&mut sums[c]);
            }
        }
    }

    let mut groups: HashMap<usize, Vec<String>> = HashMap::new();
    for (idx, (id, _)) in valid.iter().enumerate() {
        groups.entry(assignments[idx]).or_default().push((*id).clone());
    }
    groups.retain(|_, v| v.len() >= min_cluster_size.max(2));
    groups
}

pub fn classify_files(
    records: &[FileRecord],
    vectors: &HashMap<String, Vec<f32>>,
    settings: &TidySettings,
    db: &ProfileDatabase,
    embedder: &EmbeddingEngine,
    mode: &str, // "hybrid" | "auto_cluster"
) -> HashMap<String, ClassificationDecision> {
    let mut decisions = HashMap::new();
    if records.is_empty() {
        return decisions;
    }

    let eff_min = if records.len() <= 10 {
        settings.min_cluster_size.min(2)
    } else {
        settings.min_cluster_size.max(2)
    };
    let divisor = match settings.cluster_granularity {
        ClusterGranularity::Compact => 85,
        ClusterGranularity::Balanced => 45,
        ClusterGranularity::Detailed => 22,
    };
    let max_k = match settings.cluster_granularity {
        ClusterGranularity::Compact => 16,
        ClusterGranularity::Balanced => 28,
        ClusterGranularity::Detailed => 48,
    };

    if mode == "auto_cluster" {
        let ids: Vec<String> = records.iter().map(|r| r.id.clone()).collect();
        let k = (records.len() / divisor).clamp(2, max_k);
        let clusters = cluster_vectors_kmeans(&ids, vectors, k, eff_min);
        let by_id: HashMap<&str, &FileRecord> = records.iter().map(|r| (r.id.as_str(), r)).collect();
        let mut assigned = HashSet::new();
        for (cid, member_ids) in clusters {
            let members: Vec<&FileRecord> = member_ids
                .iter()
                .filter_map(|id| by_id.get(id.as_str()).copied())
                .collect();
            let (folder, reason) = name_cluster(&members, cid, settings);
            for rec in members {
                assigned.insert(rec.id.clone());
                decisions.insert(
                    rec.id.clone(),
                    ClassificationDecision {
                        target_folder: folder.clone(),
                        score: 78.0,
                        status: "recommended".into(),
                        mode_source: "cluster_llm".into(),
                        breakdown: ScoreBreakdown {
                            content_score: 78.0,
                            total_score: 78.0,
                            ..Default::default()
                        },
                        reason: reason.clone(),
                    },
                );
            }
        }
        for rec in records {
            if !assigned.contains(&rec.id) {
                let (fallback_folder, fallback_reason) = classify_mackim_fallback(rec);
                decisions.insert(
                    rec.id.clone(),
                    ClassificationDecision {
                        target_folder: fallback_folder,
                        score: 58.0,
                        status: "recommended".into(),
                        mode_source: "taxonomy".into(),
                        breakdown: ScoreBreakdown {
                            total_score: 58.0,
                            ..Default::default()
                        },
                        reason: fallback_reason,
                    },
                );
            }
        }
        return decisions;
    }

    // Hybrid Mode: Build Taxonomy prototypes
    let prototypes: Vec<FolderPrototype> = settings
        .categories
        .iter()
        .map(|cat| {
            let prompt = format!(
                "{} {} {}",
                cat.folder,
                cat.description,
                cat.keywords.join(" ")
            );
            FolderPrototype {
                folder: sanitize_relative_folder(&cat.folder),
                centroid: embedder.embed_one(&prompt),
                keywords: cat.keywords.iter().map(|k| k.to_lowercase()).collect(),
                extensions: cat.extensions.iter().map(|e| e.to_lowercase()).collect(),
            }
        })
        .collect();

    let feedback_rows = db.list_feedback();
    let weights = settings.weights.normalized();
    let now_ts = Utc::now().timestamp() as f64;

    for rec in records {
        let Some(fvec) = vectors.get(&rec.id) else {
            continue;
        };
        let fname_lower = rec.filename.to_lowercase();
        let parent_lower = rec.parent_dir.to_lowercase();
        let text_lower = rec.extracted_text.to_lowercase();
        let ext_lower = rec.extension.to_lowercase();
        let rec_ts = DateTime::parse_from_rfc3339(&rec.modified_at)
            .map(|dt| dt.timestamp() as f64)
            .unwrap_or(now_ts);
        let age_days = ((now_ts - rec_ts) / 86400.0).max(0.0);
        let recency_val = (1.0 - (age_days / 365.0).min(1.0)) as f32;

        // Feedback boosts per folder
        let mut fb_boosts: HashMap<&str, f32> = HashMap::new();
        for (fb_folder, fb_vec) in &feedback_rows {
            let sim = cosine_similarity(fvec, fb_vec);
            if sim > 0.55 {
                let entry = fb_boosts.entry(fb_folder.as_str()).or_insert(0.0);
                *entry = (*entry).max((sim - 0.50) * 35.0);
            }
        }

        let mut best_folder = settings.review_folder.clone();
        let mut best_score = 0.0f32;
        let mut best_breakdown = ScoreBreakdown::default();
        let mut best_reason = String::new();
        let mut best_source = "review";

        for proto in &prototypes {
            let sim = cosine_similarity(fvec, &proto.centroid).max(0.0);
            let content_raw = (sim / 0.38).min(1.0);

            let mut kw_hits = 0usize;
            let mut fname_hits = 0usize;
            let mut path_hits = 0usize;
            for kw in &proto.keywords {
                if fname_lower.contains(kw) {
                    fname_hits += 1;
                    kw_hits += 1;
                } else if text_lower.contains(kw) {
                    kw_hits += 1;
                }
                if parent_lower.contains(kw) {
                    path_hits += 1;
                }
            }
            let kw_boost = (kw_hits as f32 / 2.5).min(1.0);
            let content_s = (0.45 * content_raw + 0.55 * kw_boost).min(1.0);
            let fname_s = (fname_hits as f32 / 1.5).min(1.0);
            let path_s = (path_hits as f32 / 1.5).min(1.0);
            let ftype_s = if proto.extensions.contains(&ext_lower) {
                1.0
            } else {
                0.2
            };
            let fb_b = *fb_boosts.get(proto.folder.as_str()).unwrap_or(&0.0);

            let weighted = (weights.content * content_s
                + weights.filename * fname_s
                + weights.path * path_s
                + weights.filetype * ftype_s
                + weights.recency * recency_val)
                * 100.0
                + fb_b;
            let total = weighted.clamp(0.0, 99.0);

            if total > best_score {
                best_score = total;
                best_folder = proto.folder.clone();
                best_source = if fb_b > 5.0 { "feedback" } else { "taxonomy" };
                best_reason = if kw_hits > 0 {
                    format!(
                        "Matched {} ({:.0} pts · {} keyword hits)",
                        proto.folder, total, kw_hits
                    )
                } else {
                    format!("Semantic similarity to {} ({:.0} pts)", proto.folder, total)
                };
                best_breakdown = ScoreBreakdown {
                    content_score: (content_s * 100.0).round(),
                    filename_score: (fname_s * 100.0).round(),
                    path_score: (path_s * 100.0).round(),
                    filetype_score: (ftype_s * 100.0).round(),
                    recency_score: (recency_val * 100.0).round(),
                    feedback_boost: fb_b.round(),
                    total_score: (total * 10.0).round() / 10.0,
                };
            }
        }

        // Accept taxonomy match if score >= 44.0; otherwise cleanly route into MacKim by file type (never Auto Clusters / Review!)
        let accept_floor = (settings.auto_threshold - 30.0).clamp(42.0, 62.0);
        if best_score >= accept_floor {
            decisions.insert(
                rec.id.clone(),
                ClassificationDecision {
                    target_folder: best_folder,
                    score: (best_score * 10.0).round() / 10.0,
                    status: if best_score >= settings.auto_threshold {
                        "recommended".into()
                    } else {
                        "review".into()
                    },
                    mode_source: best_source.into(),
                    breakdown: best_breakdown,
                    reason: best_reason,
                },
            );
        } else {
            let (fallback_folder, fallback_reason) = classify_mackim_fallback(rec);
            decisions.insert(
                rec.id.clone(),
                ClassificationDecision {
                    target_folder: fallback_folder,
                    score: best_score.max(58.0),
                    status: "recommended".into(),
                    mode_source: "taxonomy".into(),
                    breakdown: best_breakdown,
                    reason: fallback_reason,
                },
            );
        }
    }
    decisions
}

fn classify_mackim_fallback(rec: &FileRecord) -> (String, String) {
    let ext = rec.extension.to_lowercase();
    let mg = rec.mime_group.as_str();
    if mg == "git_project"
        || mg == "code"
        || matches!(
            ext.as_str(),
            ".rs" | ".py" | ".ts" | ".tsx" | ".js" | ".jsx" | ".go" | ".sh" | ".toml" | ".json"
                | ".yaml" | ".yml" | ".c" | ".cpp" | ".swift" | ".patch"
        )
    {
        (
            "MacKim/Projects".into(),
            "Personal development / code project".into(),
        )
    } else if mg == "image"
        || mg == "video"
        || mg == "audio"
        || matches!(
            ext.as_str(),
            ".png" | ".jpg" | ".jpeg" | ".webp" | ".gif" | ".heic" | ".mp4" | ".mov" | ".m4a"
                | ".mp3" | ".wav"
        )
    {
        (
            "MacKim/Media & Screenshots".into(),
            "Personal media / image / recording".into(),
        )
    } else if mg == "archive"
        || matches!(
            ext.as_str(),
            ".zip" | ".tar" | ".gz" | ".tgz" | ".dmg" | ".pkg" | ".iso" | ".7z"
        )
    {
        (
            "MacKim/Archives & Installers".into(),
            "Downloaded archive / installer package".into(),
        )
    } else {
        (
            "MacKim/Documents".into(),
            "Personal document / general file".into(),
        )
    }
}
