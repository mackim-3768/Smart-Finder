use serde::{Deserialize, Serialize};
use std::env;
use std::net::IpAddr;
use std::path::PathBuf;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppLanguage {
    En,
    Ko,
}

impl Default for AppLanguage {
    fn default() -> Self {
        Self::En
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClusterGranularity {
    Compact,
    Balanced,
    Detailed,
}

impl Default for ClusterGranularity {
    fn default() -> Self {
        Self::Balanced
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HybridWeights {
    pub content: f32,
    pub filename: f32,
    pub path: f32,
    pub filetype: f32,
    pub recency: f32,
}

impl Default for HybridWeights {
    fn default() -> Self {
        Self {
            content: 0.60,
            filename: 0.20,
            path: 0.10,
            filetype: 0.05,
            recency: 0.05,
        }
    }
}

impl HybridWeights {
    pub fn normalized(&self) -> Self {
        let sum = self.content + self.filename + self.path + self.filetype + self.recency;
        if sum <= 1e-6 {
            return Self::default();
        }
        Self {
            content: self.content / sum,
            filename: self.filename / sum,
            path: self.path / sum,
            filetype: self.filetype / sum,
            recency: self.recency / sum,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryRule {
    pub folder: String,
    pub description: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub extensions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SafetyConfig {
    #[serde(default = "default_true")]
    pub protect_git_repos: bool,
    #[serde(default = "default_true")]
    pub protect_sync_folders: bool,
    #[serde(default)]
    pub follow_symlinks: bool,
    #[serde(default = "default_true")]
    pub exclude_sensitive_content: bool,
    #[serde(default)]
    pub allow_external_api: bool,
    #[serde(default = "default_true")]
    pub dry_run_default: bool,
    #[serde(default)]
    pub allow_auto_delete: bool,
    #[serde(default = "default_max_mb")]
    pub max_file_size_mb: u64,
    #[serde(default)]
    pub extra_excluded_dirs: Vec<String>,
}

fn default_true() -> bool {
    true
}
fn default_max_mb() -> u64 {
    200
}
fn default_threshold() -> f32 {
    85.0
}
fn default_review_folder() -> String {
    "MacKim/Documents".to_string()
}
fn default_max_indexed() -> usize {
    10_000
}
fn default_min_cluster() -> usize {
    3
}
fn default_evo_interval() -> u32 {
    3
}
fn default_ollama_url() -> String {
    "http://127.0.0.1:11434".to_string()
}
fn default_embed_model() -> String {
    "bge-m3".to_string()
}
fn default_llm_model() -> String {
    "qwen3:4b".to_string()
}
fn default_backend_auto() -> String {
    "auto".to_string()
}

impl Default for SafetyConfig {
    fn default() -> Self {
        Self {
            protect_git_repos: true,
            protect_sync_folders: true,
            follow_symlinks: false,
            exclude_sensitive_content: true,
            allow_external_api: false,
            dry_run_default: true,
            allow_auto_delete: false,
            max_file_size_mb: 200,
            extra_excluded_dirs: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIProviderConfig {
    #[serde(default = "default_backend_auto")]
    pub embedding_backend: String, // "auto" | "builtin" | "ollama"
    #[serde(default = "default_embed_model")]
    pub embedding_model: String,
    #[serde(default = "default_backend_auto")]
    pub llm_backend: String, // "auto" | "builtin" | "ollama"
    #[serde(default = "default_llm_model")]
    pub llm_model: String,
    #[serde(default = "default_ollama_url")]
    pub ollama_base_url: String,
}

impl Default for AIProviderConfig {
    fn default() -> Self {
        Self {
            embedding_backend: "auto".to_string(),
            embedding_model: "bge-m3".to_string(),
            llm_backend: "auto".to_string(),
            llm_model: "qwen3:4b".to_string(),
            ollama_base_url: "http://127.0.0.1:11434".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TidySettings {
    pub profile: String,
    #[serde(default)]
    pub language: AppLanguage,
    #[serde(default = "default_threshold")]
    pub auto_threshold: f32,
    #[serde(default = "default_review_folder")]
    pub review_folder: String,
    #[serde(default)]
    pub enable_filename_standardization: bool,
    #[serde(default = "default_true")]
    pub auto_sync_enabled: bool,
    #[serde(default = "default_max_indexed")]
    pub max_indexed_files: usize,
    #[serde(default)]
    pub cluster_granularity: ClusterGranularity,
    #[serde(default = "default_min_cluster")]
    pub min_cluster_size: usize,
    #[serde(default = "default_true")]
    pub group_git_projects: bool,
    #[serde(default = "default_evo_interval")]
    pub evolution_interval_minutes: u32,
    #[serde(default)]
    pub watched_source_dirs: Vec<String>,
    #[serde(default)]
    pub weights: HybridWeights,
    #[serde(default)]
    pub safety: SafetyConfig,
    #[serde(default)]
    pub ai: AIProviderConfig,
    #[serde(default)]
    pub categories: Vec<CategoryRule>,
}

impl TidySettings {
    pub fn default_for_profile(profile: &str) -> Self {
        let safe = sanitize_profile_name(profile);
        let categories = if safe == "personal" {
            default_personal_categories()
        } else {
            default_work_categories()
        };
        Self {
            profile: safe,
            language: AppLanguage::En,
            auto_threshold: 75.0,
            review_folder: "MacKim/Documents".to_string(),
            enable_filename_standardization: false,
            auto_sync_enabled: true,
            max_indexed_files: 10_000,
            cluster_granularity: ClusterGranularity::Balanced,
            min_cluster_size: 3,
            group_git_projects: true,
            evolution_interval_minutes: 3,
            watched_source_dirs: Vec::new(),
            weights: HybridWeights::default(),
            safety: SafetyConfig::default(),
            ai: AIProviderConfig::default(),
            categories,
        }
    }
}

pub fn default_work_categories() -> Vec<CategoryRule> {
    vec![
        // ========== 1. ThunderSoft ==========
        CategoryRule {
            folder: "ThunderSoft/AI Portal".into(),
            description: "Samsung Exynos Eco AI Portal planning, decks, vendor room, and reports".into(),
            keywords: vec![
                "exynos", "portal", "ai portal", "eco portal", "thundersoft", "samsung",
                "벤더룸", "pepero", "ts_", "tsk_", "기획", "개선안", "보고서", "대응_현황",
                "검토 사항", "aiweb", "ai_web", "llm 신청자", "삼성",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            extensions: vec![".pptx", ".pdf", ".docx", ".xlsx", ".md"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
        CategoryRule {
            folder: "ThunderSoft/Security".into(),
            description: "Security audit, AWS compliance, PQC cryptography inventory, incident reports".into(),
            keywords: vec![
                "pqc", "보안", "security", "aws", "암호자산", "점검", "이행점검", "취약점",
                "보안사고", "사실관계확인서", "audit", "compliance",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            extensions: vec![".xlsx", ".pdf", ".pptx", ".docx"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
        CategoryRule {
            folder: "ThunderSoft/Device Farm".into(),
            description: "Device Farm CLI, SDK releases, ASA validation tools, Gauss, ENN".into(),
            keywords: vec![
                "devicefarm", "device farm", "sdk", "release", "asa", "validator", "enn",
                "snr", "latency", "gauss", "릴리스", "regression", "bart", "ebart",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            extensions: vec![".zip", ".tar", ".gz", ".dmg", ".sh", ".eml"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
        CategoryRule {
            folder: "ThunderSoft/Meetings".into(),
            description: "Samsung S.LSI / ASA meeting notes, onboarding, and team ops".into(),
            keywords: vec![
                "회의록", "meeting", "minutes", "이관", "삼성전자", "s.lsi", "onboarding",
                "11_ts", "12_sst",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            extensions: vec![".docx", ".md", ".txt", ".pptx", ".eml"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
        // ========== 2. YOnLab ==========
        CategoryRule {
            folder: "YOnLab/Care-Light".into(),
            description: "YOnLab Care-Light AI proposals, requirements, Q&A, and business plans".into(),
            keywords: vec![
                "yonlab", "와이온랩", "care-light", "carelight", "학교폭력", "예방", "제안서",
                "사업계획서", "요구사항", "질의사항", "답변서", "ai_자동화", "ai 자동화", "13_yl",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            extensions: vec![".pdf", ".pptx", ".docx", ".hwpx"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
        CategoryRule {
            folder: "YOnLab/Watch".into(),
            description: "YOnLab wearable sensor & smartwatch technical review".into(),
            keywords: vec![
                "watch", "웨어러블", "센서", "기술검토", "심박", "wearable", "iot", "redeye",
                "15_redeye",
            ]
                .into_iter()
                .map(String::from)
                .collect(),
            extensions: vec![".md", ".pdf", ".docx"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
        CategoryRule {
            folder: "YOnLab/Meetings & Ops".into(),
            description: "YOnLab team calls, founder discussions, and operational notes".into(),
            keywords: vec!["yubi", "이근영", "와이온", "돌봄", "통화"]
                .into_iter()
                .map(String::from)
                .collect(),
            extensions: vec![".m4a", ".mp3", ".docx", ".md", ".txt"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
        // ========== 3. MacKim (Personal Projects & Files) ==========
        CategoryRule {
            folder: "MacKim/Projects".into(),
            description: "MacKim personal Git projects, HomeLab, Smart Finder, scripts, and dev tools".into(),
            keywords: vec![
                "git project", "repository", "homelab", "smart-finder", "smart finder", "tidyai",
                "mackim", "cargo", "rust", "python", "docker", "script", "diagnostics", "motrex",
                "14_mac", "01_workspace",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            extensions: vec![".rs", ".py", ".ts", ".js", ".sh", ".json", ".toml", ".yaml"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
        CategoryRule {
            folder: "MacKim/Documents".into(),
            description: "Personal documents, resumes, receipts, research notes, and emails".into(),
            keywords: vec![
                "이력서", "resume", "계약서", "영수증", "invoice", "메모", "note", "study",
                "research", "시나리오",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            extensions: vec![".pdf", ".docx", ".xlsx", ".md", ".txt", ".eml"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
        CategoryRule {
            folder: "MacKim/Media & Screenshots".into(),
            description: "Screenshots, personal photos, generated images, audio, and video".into(),
            keywords: vec![
                "스크린샷", "screenshot", "capture", "캡처", "screen shot", "img_", "photo",
                "사진", "gemini_generated", "dsc_",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            extensions: vec![".png", ".jpg", ".jpeg", ".webp", ".heic", ".gif", ".mp4", ".mov", ".m4a"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
        CategoryRule {
            folder: "MacKim/Archives & Installers".into(),
            description: "Downloaded archives, disk images, and installers".into(),
            keywords: vec!["archive", "backup", "installer", "setup", "download"]
                .into_iter()
                .map(String::from)
                .collect(),
            extensions: vec![".zip", ".tar", ".gz", ".tgz", ".dmg", ".pkg"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
    ]
}

pub fn default_personal_categories() -> Vec<CategoryRule> {
    vec![
        CategoryRule {
            folder: "01. Photos & Media".into(),
            description: "Personal photos, screenshots, and videos".into(),
            keywords: vec!["img_", "photo", "스크린샷", "screenshot", "사진", "영상"]
                .into_iter()
                .map(String::from)
                .collect(),
            extensions: vec![".jpg", ".jpeg", ".png", ".heic", ".mp4", ".mov"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
        CategoryRule {
            folder: "02. Documents & Finance".into(),
            description: "Receipts, resumes, tax docs, personal notes".into(),
            keywords: vec!["이력서", "resume", "영수증", "계약서", "세금", "invoice", "receipt"]
                .into_iter()
                .map(String::from)
                .collect(),
            extensions: vec![".pdf", ".docx", ".xlsx", ".hwpx"]
                .into_iter()
                .map(String::from)
                .collect(),
        },
        CategoryRule {
            folder: "03. Side Projects".into(),
            description: "Personal Git repositories and coding experiments".into(),
            keywords: vec!["git project", "repository", "rust", "python", "app", "cli"]
                .into_iter()
                .map(String::from)
                .collect(),
            extensions: vec![".rs", ".py", ".ts", ".md"].into_iter().map(String::from).collect(),
        },
    ]
}

pub fn sanitize_profile_name(profile: &str) -> String {
    let cleaned: String = profile
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        "work".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn is_local_or_private_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw.trim()) else {
        return false;
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower = host.trim_matches(|c| c == '[' || c == ']').to_lowercase();
    if matches!(
        lower.as_str(),
        "localhost" | "127.0.0.1" | "::1" | "host.docker.internal"
    ) {
        return true;
    }
    if lower.ends_with(".local") || lower.ends_with(".ts.net") {
        return true;
    }
    if let Ok(ip) = lower.parse::<IpAddr>() {
        if ip.is_unspecified() {
            return false;
        }
        match ip {
            IpAddr::V4(v4) => {
                let oct = v4.octets();
                let is_cgnat = oct[0] == 100 && (oct[1] & 0b1100_0000) == 64; // 100.64.0.0/10
                v4.is_private() || v4.is_loopback() || v4.is_link_local() || is_cgnat
            }
            IpAddr::V6(v6) => v6.is_loopback() || ((v6.segments()[0] & 0xfe00) == 0xfc00),
        }
    } else {
        false
    }
}

pub fn get_data_root() -> PathBuf {
    let root = env::var("SMART_FINDER_DATA_DIR")
        .or_else(|_| env::var("TIDY_AI_DATA_DIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".tidy_ai")
        });
    let _ = std::fs::create_dir_all(&root);
    root
}

pub fn get_profile_dir(profile: &str) -> PathBuf {
    let pdir = get_data_root()
        .join("profiles")
        .join(sanitize_profile_name(profile));
    let _ = std::fs::create_dir_all(&pdir);
    pdir
}

pub fn default_user_watch_dirs() -> Vec<PathBuf> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    ["Downloads", "Desktop", "Documents"]
        .into_iter()
        .map(|name| home.join(name))
        .filter(|p| p.exists() && p.is_dir() && !p.is_symlink())
        .collect()
}
