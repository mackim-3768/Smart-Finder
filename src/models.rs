use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExcludedFileInfo {
    pub path: String,
    pub reason: String,
    pub category: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRecord {
    pub id: String,
    pub profile: String,
    pub path: String,
    pub filename: String,
    pub extension: String,
    pub parent_dir: String,
    pub size_bytes: u64,
    pub created_at: String,
    pub modified_at: String,
    pub sha256: String,
    pub perceptual_hash: Option<String>,
    pub content_hash: Option<String>,
    pub mime_group: String,
    pub extracted_text: String,
    pub text_preview: String,
    pub keywords: Vec<String>,
    pub extraction_method: String,
    pub is_sensitive: bool,
    pub is_readonly_source: bool,
    pub indexed_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScanSummary {
    pub profile: String,
    pub source_dir: String,
    pub total_scanned: usize,
    pub total_indexed: usize,
    pub total_excluded: usize,
    pub excluded_breakdown: HashMap<String, usize>,
    pub excluded_samples: Vec<ExcludedFileInfo>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScoreBreakdown {
    pub content_score: f32,
    pub filename_score: f32,
    pub path_score: f32,
    pub filetype_score: f32,
    pub recency_score: f32,
    pub feedback_boost: f32,
    pub total_score: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VirtualFileMapping {
    pub file_id: String,
    pub filename: String,
    pub source_path: String,
    pub parent_dir: String,
    pub virtual_folder: String,
    pub score: f32,
    pub size_bytes: u64,
    pub modified_at: String,
    pub extension: String,
    pub mime_group: String,
    pub mode_source: String,
    pub reason: String,
    pub keywords: Vec<String>,
    pub text_preview: String,
    pub is_duplicate: bool,
    pub version_status: Option<String>,
    pub manual_override: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreeFileBrief {
    pub file_id: String,
    pub filename: String,
    pub source_path: String,
    pub score: f32,
    pub size_bytes: u64,
    pub extension: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderTreeNode {
    pub node_id: String,
    pub name: String,
    pub full_path: String,
    pub depth: usize,
    pub file_count: usize,
    pub total_size_bytes: u64,
    pub cohesion_score: f32,
    pub source_type: String,
    pub top_keywords: Vec<String>,
    pub rationale: String,
    pub files: Vec<TreeFileBrief>,
    pub children: Vec<FolderTreeNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderStructureRow {
    pub project_group: String,
    pub folder_path: String,
    pub source_type: String,
    pub file_count: usize,
    pub total_size_bytes: u64,
    pub cohesion_score: f32,
    pub top_keywords: Vec<String>,
    pub rationale: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VirtualTreeSnapshot {
    pub profile: String,
    pub mode: String, // "hybrid" | "auto_cluster"
    pub generated_at: String,
    pub llm_backend_used: String,
    pub embedding_backend_used: String,
    pub total_files: usize,
    pub total_folders: usize,
    pub source_dirs: Vec<String>,
    pub tree_nodes: Vec<FolderTreeNode>,
    pub structure_table: Vec<FolderStructureRow>,
    pub tree_markdown: String,
    pub mappings: Vec<VirtualFileMapping>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvolutionChange {
    pub kind: String, // "rehome" | "merge" | "split"
    pub title: String,
    pub from_folder: String,
    pub to_folder: String,
    pub affected_files: usize,
    pub reason: String,
    pub score_before: Option<f32>,
    pub score_after: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvolutionRunResult {
    pub run_id: String,
    pub profile: String,
    pub generation: u32,
    pub created_at: String,
    pub changes_count: usize,
    pub rehomed_count: usize,
    pub merged_count: usize,
    pub split_count: usize,
    pub avg_cohesion_before: f32,
    pub avg_cohesion_after: f32,
    pub summary: String,
    pub changes: Vec<EvolutionChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RagCitation {
    pub index: usize,
    pub file_id: String,
    pub filename: String,
    pub path: String,
    pub parent_dir: String,
    pub folder_label: String,
    pub score: f32,
    pub matched_passages: Vec<String>,
    pub keywords: Vec<String>,
    pub modified_at: String,
    pub size_bytes: u64,
    pub extension: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RagResponse {
    pub query: String,
    pub answer: String,
    pub llm_backend_used: String,
    pub embedding_backend_used: String,
    pub citations: Vec<RagCitation>,
    pub indexed_files_count: usize,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RootAuditStatus {
    Ok,
    SyncNeeded,
    CapReached,
    PermissionBlocked,
    Missing,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RootAuditReport {
    pub path: String,
    pub name: String,
    pub status: RootAuditStatus,
    pub disk_top_items: usize,
    pub disk_indexable_files: usize,
    pub disk_git_projects: usize,
    pub indexed_in_db: usize,
    pub in_virtual_tree: usize,
    pub excluded_breakdown: HashMap<String, usize>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CountAuditResponse {
    pub profile: String,
    pub total_db_files: usize,
    pub total_virtual_tree_files: usize,
    pub total_virtual_folders: usize,
    pub max_indexed_files: usize,
    pub permission_blocked_count: usize,
    pub roots: Vec<RootAuditReport>,
}

#[derive(Debug, Clone)]
pub struct FsEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_virtual_dir: bool,
    pub is_git_project: bool,
    pub extension: String,
    pub kind: String,
    pub size_bytes: u64,
    pub modified_at: String,
    pub is_sensitive: bool,
    pub is_image: bool,
    pub text_preview: String,
    pub keywords: Vec<String>,
    pub ai_reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct AutoSyncStatus {
    pub running: bool,
    pub phase: String, // "idle" | "scanning" | "building_tree" | "evolving"
    pub current_dir: String,
    pub indexed_files: usize,
    pub total_virtual_folders: usize,
    pub evolution_generation: u32,
    pub last_evolution_summary: Option<String>,
    pub last_synced_at: Option<String>,
    pub error: Option<String>,
}
