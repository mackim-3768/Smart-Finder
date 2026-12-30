use crate::config::{is_local_or_private_url, TidySettings};
use crate::db::ProfileDatabase;
use crate::embeddings::{cosine_similarity, ensure_embeddings, EmbeddingEngine};
use crate::models::{FileRecord, RagCitation, RagResponse};
use crate::safety::normalize_text_nfc;
use std::time::{Duration, Instant};

fn tokenize_query(query: &str) -> Vec<String> {
    let norm = normalize_text_nfc(query).to_lowercase();
    let mut toks = Vec::new();
    let mut buf = String::new();
    for ch in norm.chars() {
        let is_hangul = ('\u{AC00}'..='\u{D7A3}').contains(&ch);
        if is_hangul || ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            buf.push(ch);
        } else if buf.chars().count() >= 2 {
            toks.push(std::mem::take(&mut buf));
        } else {
            buf.clear();
        }
    }
    if buf.chars().count() >= 2 {
        toks.push(buf);
    }
    if toks.is_empty() && !norm.trim().is_empty() {
        toks.push(norm.trim().to_string());
    }
    toks
}

fn extract_matched_passages(rec: &FileRecord, tokens: &[String]) -> Vec<String> {
    let clean = normalize_text_nfc(&rec.extracted_text);
    if clean.trim().is_empty() {
        return vec![rec.text_preview.clone()];
    }
    let mut scored: Vec<(usize, String)> = Vec::new();
    for line in clean.lines() {
        let t = line.trim();
        if t.len() < 8 {
            continue;
        }
        let low = t.to_lowercase();
        let hits = tokens.iter().filter(|tok| low.contains(tok.as_str())).count();
        if hits > 0 {
            scored.push((hits, t.chars().take(220).collect()));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out: Vec<String> = scored.into_iter().take(2).map(|(_, s)| s).collect();
    if out.is_empty() {
        out.push(
            clean
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(200)
                .collect(),
        );
    }
    out
}

fn try_ollama_rag_answer(
    query: &str,
    citations: &[RagCitation],
    settings: &TidySettings,
) -> Option<(String, String)> {
    if settings.ai.llm_backend == "builtin" {
        return None;
    }
    if !settings.safety.allow_external_api && !is_local_or_private_url(&settings.ai.ollama_base_url)
    {
        return None;
    }
    let url = format!(
        "{}/api/generate",
        settings.ai.ollama_base_url.trim_end_matches('/')
    );
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .build();
    let ctx: String = citations
        .iter()
        .take(5)
        .map(|c| {
            format!(
                "[{}] {} ({}): {}",
                c.index,
                c.filename,
                c.folder_label,
                c.matched_passages.first().cloned().unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let prompt = format!(
        "Answer the user question concisely using ONLY the local document excerpts below. Cite sources like [1], [2].\nQuestion: {query}\n\nDocuments:\n{ctx}"
    );
    let resp = agent
        .post(&url)
        .send_json(serde_json::json!({
            "model": settings.ai.llm_model,
            "prompt": prompt,
            "stream": false
        }))
        .ok()?;
    let val: serde_json::Value = resp.into_json().ok()?;
    let ans = val.get("response")?.as_str()?.trim().to_string();
    if ans.is_empty() {
        None
    } else {
        Some((ans, format!("ollama:{}", settings.ai.llm_model)))
    }
}

pub fn rag_query(
    query: &str,
    settings: &TidySettings,
    db: &ProfileDatabase,
    top_k: usize,
    path_prefix: Option<&str>,
) -> RagResponse {
    let t0 = Instant::now();
    let clean_query = normalize_text_nfc(query).trim().to_string();
    let indexed_count = db.count_files();
    let embedder = EmbeddingEngine::new(settings.ai.clone(), settings.safety.clone());

    if clean_query.is_empty() {
        return RagResponse {
            query: clean_query,
            answer: String::new(),
            llm_backend_used: "builtin:extractive-rag".into(),
            embedding_backend_used: embedder.backend_signature().to_string(),
            citations: Vec::new(),
            indexed_files_count: indexed_count,
            duration_ms: t0.elapsed().as_millis() as u64,
        };
    }

    let records = match path_prefix {
        Some(prefix) if !prefix.is_empty() => db.list_files_under(prefix, settings.max_indexed_files),
        _ => db.list_recent_files(settings.max_indexed_files),
    };
    let vectors = ensure_embeddings(&records, db, &embedder);
    let q_vec = embedder.embed_one(&clean_query);
    let q_tokens = tokenize_query(&clean_query);

    let mut ranked: Vec<(f32, &FileRecord)> = Vec::new();
    for rec in &records {
        let vec_sim = vectors
            .get(&rec.id)
            .map(|v| cosine_similarity(&q_vec, v).max(0.0))
            .unwrap_or(0.0);
        let fname_low = rec.filename.to_lowercase();
        let text_low = rec.extracted_text.to_lowercase();

        let mut fname_hits = 0usize;
        let mut text_hits = 0usize;
        for tok in &q_tokens {
            if fname_low.contains(tok.as_str()) {
                fname_hits += 1;
            }
            if text_low.contains(tok.as_str()) {
                text_hits += 1;
            }
        }
        let denom = q_tokens.len().max(1) as f32;
        let kw_score = ((fname_hits as f32 * 1.5 + text_hits as f32) / (denom * 1.8)).min(1.0);
        let total = (0.45 * (vec_sim / 0.45).min(1.0) + 0.55 * kw_score) * 100.0;
        if total >= 16.0 || fname_hits > 0 || text_hits > 0 {
            ranked.push((total.min(99.0), rec));
        }
    }

    ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    let citations: Vec<RagCitation> = ranked
        .into_iter()
        .take(top_k)
        .enumerate()
        .map(|(i, (score, rec))| {
            let folder_label = std::path::Path::new(&rec.parent_dir)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            RagCitation {
                index: i + 1,
                file_id: rec.id.clone(),
                filename: rec.filename.clone(),
                path: rec.path.clone(),
                parent_dir: rec.parent_dir.clone(),
                folder_label,
                score: (score * 10.0).round() / 10.0,
                matched_passages: extract_matched_passages(rec, &q_tokens),
                keywords: rec.keywords.iter().take(6).cloned().collect(),
                modified_at: rec.modified_at.clone(),
                size_bytes: rec.size_bytes,
                extension: rec.extension.clone(),
            }
        })
        .collect();

    let (answer, llm_used) = if citations.is_empty() {
        (
            "No matching local files found for that query.".to_string(),
            "builtin:extractive-rag".to_string(),
        )
    } else if let Some(res) = try_ollama_rag_answer(&clean_query, &citations, settings) {
        res
    } else {
        let mut lines = vec![format!(
            "Found {} matching local file(s) for \"{}\":",
            citations.len(),
            clean_query
        )];
        for c in citations.iter().take(4) {
            let snip = c
                .matched_passages
                .first()
                .map(|s| s.as_str())
                .unwrap_or("");
            lines.push(format!("[{}] {} — {}", c.index, c.filename, snip));
        }
        (lines.join("\n"), "builtin:extractive-rag".to_string())
    };

    RagResponse {
        query: clean_query,
        answer,
        llm_backend_used: llm_used,
        embedding_backend_used: embedder.backend_signature().to_string(),
        citations,
        indexed_files_count: indexed_count,
        duration_ms: t0.elapsed().as_millis() as u64,
    }
}
