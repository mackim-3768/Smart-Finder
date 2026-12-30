use crate::config::{is_local_or_private_url, AIProviderConfig, SafetyConfig};
use crate::db::ProfileDatabase;
use crate::models::FileRecord;
use crate::safety::normalize_text_nfc;
use rayon::prelude::*;
use std::collections::HashMap;
use std::time::Duration;

pub const EMBED_DIM: usize = 512;

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn builtin_embed_text(text: &str) -> Vec<f32> {
    let norm = normalize_text_nfc(text).to_lowercase();
    let mut vec = vec![0.0f32; EMBED_DIM];

    // 1) Word tokens (weight 1.6)
    let mut tok = String::new();
    let mut tokens = Vec::new();
    for ch in norm.chars() {
        let is_hangul = ('\u{AC00}'..='\u{D7A3}').contains(&ch);
        if is_hangul || ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            tok.push(ch);
        } else if !tok.is_empty() {
            if tok.chars().count() >= 2 {
                tokens.push(std::mem::take(&mut tok));
            } else {
                tok.clear();
            }
        }
    }
    if tok.chars().count() >= 2 {
        tokens.push(tok);
    }

    for t in &tokens {
        let h = fnv1a_64(t.as_bytes());
        let idx = (h as usize) % EMBED_DIM;
        let sign = if (h >> 63) == 0 { 1.0f32 } else { -1.0f32 };
        vec[idx] += 1.6 * sign;

        // Character 3-grams for multilingual Korean/English morphological similarity
        let chars: Vec<char> = t.chars().collect();
        if chars.len() >= 3 {
            for win in chars.windows(3).take(16) {
                let g: String = win.iter().collect();
                let gh = fnv1a_64(g.as_bytes());
                let gidx = (gh as usize) % EMBED_DIM;
                let gsign = if (gh >> 63) == 0 { 1.0f32 } else { -1.0f32 };
                vec[gidx] += 0.55 * gsign;
            }
        }
    }

    l2_normalize(&mut vec);
    vec
}

pub fn l2_normalize(vec: &mut [f32]) {
    let norm = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 1e-8 {
        for v in vec.iter_mut() {
            *v /= norm;
        }
    }
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let na = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if na <= 1e-8 || nb <= 1e-8 {
        return 0.0;
    }
    (dot / (na * nb)).clamp(-1.0, 1.0)
}

pub fn build_file_embedding_input(rec: &FileRecord) -> String {
    let parent_name = std::path::Path::new(&rec.parent_dir)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let excerpt: String = rec.extracted_text.chars().take(1200).collect();
    format!(
        "{} {} {} {} {}",
        rec.filename,
        rec.filename,
        parent_name,
        rec.keywords.join(" "),
        excerpt
    )
}

pub struct EmbeddingEngine {
    pub ai: AIProviderConfig,
    pub safety: SafetyConfig,
    backend_sig: String,
}

impl EmbeddingEngine {
    pub fn new(ai: AIProviderConfig, safety: SafetyConfig) -> Self {
        let mut eng = Self {
            ai,
            safety,
            backend_sig: "builtin:multilingual-hybrid-512".into(),
        };
        if (eng.ai.embedding_backend == "ollama" || eng.ai.embedding_backend == "auto")
            && eng.can_use_ollama()
        {
            eng.backend_sig = format!("ollama:{}", eng.ai.embedding_model);
        }
        eng
    }

    pub fn backend_signature(&self) -> &str {
        &self.backend_sig
    }

    fn can_use_ollama(&self) -> bool {
        if !self.safety.allow_external_api && !is_local_or_private_url(&self.ai.ollama_base_url) {
            return false;
        }
        let url = format!("{}/api/tags", self.ai.ollama_base_url.trim_end_matches('/'));
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_millis(600))
            .build();
        agent.get(&url).call().map(|r| r.status() == 200).unwrap_or(false)
    }

    fn embed_ollama(&self, text: &str) -> Option<Vec<f32>> {
        let url = format!("{}/api/embed", self.ai.ollama_base_url.trim_end_matches('/'));
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(12))
            .build();
        let resp = agent
            .post(&url)
            .send_json(serde_json::json!({
                "model": self.ai.embedding_model,
                "input": text.chars().take(2000).collect::<String>(),
            }))
            .ok()?;
        let val: serde_json::Value = resp.into_json().ok()?;
        let arr = val.get("embeddings")?.as_array()?.first()?.as_array()?;
        let mut v: Vec<f32> = arr
            .iter()
            .filter_map(|x| x.as_f64().map(|f| f as f32))
            .collect();
        if v.is_empty() {
            return None;
        }
        l2_normalize(&mut v);
        Some(v)
    }

    pub fn embed_one(&self, text: &str) -> Vec<f32> {
        if self.backend_sig.starts_with("ollama:") {
            if let Some(v) = self.embed_ollama(text) {
                return v;
            }
        }
        builtin_embed_text(text)
    }
}

pub fn ensure_embeddings(
    records: &[FileRecord],
    db: &ProfileDatabase,
    embedder: &EmbeddingEngine,
) -> HashMap<String, Vec<f32>> {
    let mut stored = db.get_embeddings();
    let sig = embedder.backend_signature();

    let missing: Vec<&FileRecord> = records
        .iter()
        .filter(|r| match stored.get(&r.id) {
            Some((b, v)) => b != sig || v.is_empty(),
            None => true,
        })
        .collect();

    if !missing.is_empty() {
        let computed: Vec<(String, Vec<f32>)> = missing
            .par_iter()
            .map(|r| {
                let input = build_file_embedding_input(r);
                (r.id.clone(), embedder.embed_one(&input))
            })
            .collect();

        for (fid, vec) in computed {
            let _ = db.upsert_embedding(&fid, &vec, sig);
            stored.insert(fid, (sig.to_string(), vec));
        }
    }

    records
        .iter()
        .filter_map(|r| stored.get(&r.id).map(|(_, v)| (r.id.clone(), v.clone())))
        .collect()
}
