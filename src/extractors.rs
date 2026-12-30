use crate::safety::normalize_text_nfc;
use quick_xml::events::Event;
use quick_xml::Reader;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

#[derive(Debug, Clone)]
pub struct ExtractionOutput {
    pub text: String,
    pub preview: String,
    pub keywords: Vec<String>,
    pub mime_group: String,
    pub method: String,
    pub perceptual_hash: Option<String>,
    pub content_hash: Option<String>,
}

const STOPWORDS: &[&str] = &[
    "the", "and", "for", "with", "that", "this", "from", "have", "are", "was", "were", "will",
    "can", "not", "but", "into", "about", "your", "our", "all", "has", "had", "use", "using",
    "http", "https", "www", "com", "org", "net", "true", "false", "null", "none", "return",
    "import", "export", "const", "function", "class", "public", "private", "static", "void",
    "그리고", "하지만", "그러나", "대한", "관련", "통해", "위한", "에서", "으로", "입니다",
    "합니다", "하는", "있는", "없는", "파일", "문서", "내용",
];

pub fn extract_keywords(text: &str, filename: &str, top_k: usize) -> Vec<String> {
    let combined = format!("{} {} {}", filename, filename, text);
    let normalized = normalize_text_nfc(&combined);
    let mut counts: HashMap<String, (String, usize)> = HashMap::new();

    let mut buf = String::new();
    let flush = |b: &mut String, map: &mut HashMap<String, (String, usize)>| {
        if b.chars().count() >= 2 && b.chars().count() <= 32 {
            let low = b.to_lowercase();
            if !STOPWORDS.contains(&low.as_str()) && !low.chars().all(|c| c.is_ascii_digit()) {
                let entry = map.entry(low).or_insert_with(|| (b.clone(), 0));
                entry.1 += 1;
            }
        }
        b.clear();
    };

    for ch in normalized.chars() {
        let is_hangul = ('\u{AC00}'..='\u{D7A3}').contains(&ch);
        if is_hangul || ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            buf.push(ch);
        } else {
            flush(&mut buf, &mut counts);
        }
    }
    flush(&mut buf, &mut counts);

    let mut items: Vec<(String, usize)> = counts.into_values().collect();
    items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    items.into_iter().take(top_k).map(|(w, _)| w).collect()
}

fn normalized_content_hash(text: &str) -> Option<String> {
    let compact: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if compact.len() < 24 {
        return None;
    }
    let mut hasher = Sha256::new();
    hasher.update(compact.as_bytes());
    Some(format!("{:x}", hasher.finalize()))
}

fn xml_extract_text(xml: &str, max_chars: usize) -> String {
    let mut reader = Reader::from_str(xml);
    let mut out = String::new();
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Text(e)) => {
                if let Ok(t) = e.unescape() {
                    let trimmed = t.trim();
                    if !trimmed.is_empty() {
                        if !out.is_empty() {
                            out.push(' ');
                        }
                        out.push_str(trimmed);
                        if out.len() >= max_chars {
                            break;
                        }
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

fn extract_zip_based(path: &Path, ext: &str) -> Option<(String, String, String)> {
    let file = File::open(path).ok()?;
    let mut archive = ZipArchive::new(file).ok()?;
    let mut text = String::new();

    match ext {
        ".docx" => {
            if let Ok(entry) = archive.by_name("word/document.xml") {
                let mut xml = String::new();
                let _ = entry.take(2_000_000).read_to_string(&mut xml);
                text = xml_extract_text(&xml, 12_000);
            }
            Some((text, "document".into(), "rust-docx-xml".into()))
        }
        ".pptx" => {
            let mut slide_names: Vec<String> = (0..archive.len())
                .filter_map(|i| archive.by_index(i).ok().map(|f| f.name().to_string()))
                .filter(|n| {
                    (n.starts_with("ppt/slides/slide") || n.starts_with("ppt/notesSlides/notesSlide"))
                        && n.ends_with(".xml")
                })
                .collect();
            slide_names.sort();
            for sname in slide_names.into_iter().take(40) {
                if let Ok(entry) = archive.by_name(&sname) {
                    let mut xml = String::new();
                    let _ = entry.take(500_000).read_to_string(&mut xml);
                    let chunk = xml_extract_text(&xml, 2000);
                    if !chunk.is_empty() {
                        text.push_str(&chunk);
                        text.push('\n');
                    }
                    if text.len() >= 12_000 {
                        break;
                    }
                }
            }
            Some((text, "presentation".into(), "rust-pptx-xml".into()))
        }
        ".xlsx" => {
            let mut parts = Vec::new();
            if let Ok(entry) = archive.by_name("xl/workbook.xml") {
                let mut xml = String::new();
                let _ = entry.take(200_000).read_to_string(&mut xml);
                // Extract sheet names via naive attribute scan
                for seg in xml.split("name=\"").skip(1).take(15) {
                    if let Some(end) = seg.find('"') {
                        parts.push(seg[..end].to_string());
                    }
                }
            }
            if let Ok(entry) = archive.by_name("xl/sharedStrings.xml") {
                let mut xml = String::new();
                let _ = entry.take(2_000_000).read_to_string(&mut xml);
                let ss = xml_extract_text(&xml, 10_000);
                if !ss.is_empty() {
                    parts.push(ss);
                }
            }
            Some((parts.join("\n"), "spreadsheet".into(), "rust-xlsx-xml".into()))
        }
        ".hwpx" => {
            let mut sec_names: Vec<String> = (0..archive.len())
                .filter_map(|i| archive.by_index(i).ok().map(|f| f.name().to_string()))
                .filter(|n| n.starts_with("Contents/section") && n.ends_with(".xml"))
                .collect();
            sec_names.sort();
            for sname in sec_names.into_iter().take(20) {
                if let Ok(entry) = archive.by_name(&sname) {
                    let mut xml = String::new();
                    let _ = entry.take(1_000_000).read_to_string(&mut xml);
                    let chunk = xml_extract_text(&xml, 4000);
                    if !chunk.is_empty() {
                        text.push_str(&chunk);
                        text.push('\n');
                    }
                }
            }
            Some((text, "document".into(), "rust-hwpx-xml".into()))
        }
        ".zip" => {
            let mut names = Vec::new();
            for i in 0..archive.len().min(80) {
                if let Ok(f) = archive.by_index(i) {
                    names.push(f.name().to_string());
                }
            }
            Some((
                format!("Archive contents: {}", names.join(", ")),
                "archive".into(),
                "rust-zip-manifest".into(),
            ))
        }
        _ => None,
    }
}

fn extract_pdf(path: &Path) -> Option<String> {
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.len() > 15 * 1024 * 1024 {
            return None;
        }
    }
    let doc = lopdf::Document::load(path).ok()?;
    let pages: Vec<u32> = doc.get_pages().keys().copied().take(20).collect();
    if pages.is_empty() {
        return None;
    }
    let text = doc.extract_text(&pages).ok()?;
    let clean: String = text.chars().take(12_000).collect();
    if clean.trim().is_empty() {
        None
    } else {
        Some(clean)
    }
}

fn compute_image_dhash(path: &Path) -> Option<(String, u32, u32)> {
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.len() > 25 * 1024 * 1024 {
            return None;
        }
    }
    let img = image::open(path).ok()?;
    let w = img.width();
    let h = img.height();
    let gray = img
        .resize_exact(9, 8, image::imageops::FilterType::Triangle)
        .to_luma8();
    let mut hash: u64 = 0;
    for y in 0..8 {
        for x in 0..8 {
            let left = gray.get_pixel(x, y)[0];
            let right = gray.get_pixel(x + 1, y)[0];
            hash <<= 1;
            if left > right {
                hash |= 1;
            }
        }
    }
    Some((format!("{:016x}", hash), w, h))
}

pub fn extract_file_content(path: &Path) -> ExtractionOutput {
    let fname = normalize_text_nfc(&path.file_name().unwrap_or_default().to_string_lossy());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
        .unwrap_or_default();

    let mut text = String::new();
    let mut mime_group = "other".to_string();
    let mut method = "metadata".to_string();
    let mut phash = None;

    if matches!(ext.as_str(), ".docx" | ".pptx" | ".xlsx" | ".hwpx" | ".zip") {
        if let Some((t, mg, m)) = extract_zip_based(path, &ext) {
            text = t;
            mime_group = mg;
            method = m;
        }
    } else if ext == ".pdf" {
        mime_group = "document".into();
        if let Some(t) = extract_pdf(path) {
            text = t;
            method = "rust-lopdf".into();
        } else {
            method = "pdf-metadata".into();
        }
    } else if matches!(ext.as_str(), ".png" | ".jpg" | ".jpeg" | ".webp" | ".gif") {
        mime_group = "image".into();
        if let Some((dh, w, h)) = compute_image_dhash(path) {
            phash = Some(dh);
            text = format!("Image {} ({}x{})", fname, w, h);
            method = "rust-image-dhash".into();
        }
    } else if matches!(
        ext.as_str(),
        ".rs"
            | ".py"
            | ".ts"
            | ".tsx"
            | ".js"
            | ".jsx"
            | ".go"
            | ".java"
            | ".c"
            | ".cpp"
            | ".h"
            | ".hpp"
            | ".sh"
            | ".zsh"
            | ".sql"
            | ".html"
            | ".css"
            | ".toml"
            | ".yaml"
            | ".yml"
            | ".json"
            | ".xml"
    ) {
        mime_group = "code".into();
        if let Ok(mut f) = File::open(path) {
            let mut buf = vec![0u8; 16_384];
            if let Ok(n) = f.read(&mut buf) {
                text = String::from_utf8_lossy(&buf[..n]).to_string();
                method = "rust-code-parser".into();
            }
        }
    } else if matches!(ext.as_str(), ".md" | ".txt" | ".csv" | ".log" | ".rst") {
        mime_group = if ext == ".csv" {
            "spreadsheet".into()
        } else {
            "text".into()
        };
        if let Ok(mut f) = File::open(path) {
            let mut buf = vec![0u8; 16_384];
            if let Ok(n) = f.read(&mut buf) {
                text = String::from_utf8_lossy(&buf[..n]).to_string();
                method = "rust-text-parser".into();
            }
        }
    } else if matches!(ext.as_str(), ".tar" | ".gz" | ".tgz" | ".dmg" | ".pkg" | ".iso") {
        mime_group = "archive".into();
        method = "archive-metadata".into();
    } else if matches!(ext.as_str(), ".mp4" | ".mov" | ".mkv" | ".avi" | ".mp3" | ".wav") {
        mime_group = "media".into();
        method = "media-metadata".into();
    }

    let clean_text = normalize_text_nfc(&text).chars().take(12_000).collect::<String>();
    let preview: String = clean_text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(220)
        .collect();
    let keywords = extract_keywords(&clean_text, &fname, 12);
    let content_hash = normalized_content_hash(&clean_text);

    ExtractionOutput {
        text: clean_text,
        preview,
        keywords,
        mime_group,
        method,
        perceptual_hash: phash,
        content_hash,
    }
}
