export interface HybridWeights {
  content: number
  filename: number
  path: number
  filetype: number
  recency: number
}

export interface CategoryRule {
  folder: string
  description: string
  keywords: string[]
  extensions: string[]
}

export interface SafetyConfig {
  protect_git_repos: boolean
  protect_sync_folders: boolean
  follow_symlinks: boolean
  exclude_sensitive_content: boolean
  allow_external_api: boolean
  dry_run_default: boolean
  allow_auto_delete: boolean
  max_file_size_mb: number
  extra_excluded_dirs: string[]
}

export interface AIProviderConfig {
  embedding_backend: 'auto' | 'builtin' | 'ollama' | 'sentence_transformers'
  embedding_model: string
  local_st_model: string
  llm_backend: 'auto' | 'builtin' | 'ollama'
  llm_model: string
  ollama_base_url: string
  ocr_enabled: boolean
  ocr_languages: string
  vector_backend: 'sqlite_numpy' | 'lancedb'
}

export type AppLanguage = 'en' | 'ko'

export interface TidySettings {
  profile: string
  language?: AppLanguage
  auto_threshold: number
  review_folder: string
  enable_filename_standardization: boolean
  auto_sync_enabled?: boolean
  max_indexed_files?: number
  cluster_granularity?: 'compact' | 'balanced' | 'detailed'
  min_cluster_size?: number
  group_git_projects?: boolean
  evolution_interval_minutes?: number
  watched_source_dirs?: string[]
  weights: HybridWeights
  safety: SafetyConfig
  ai: AIProviderConfig
  categories: CategoryRule[]
}

export interface RootAuditReport {
  path: string
  name: string
  status: 'ok' | 'cap_reached' | 'sync_needed' | 'permission_blocked' | 'missing' | 'error'
  disk_top_items: number
  disk_indexable_files: number
  disk_git_projects: number
  indexed_in_db: number
  in_virtual_tree: number
  excluded_breakdown: Record<string, number>
  truncated: boolean
}

export interface CountAuditResponse {
  profile: string
  total_db_files: number
  total_virtual_tree_files: number
  total_virtual_folders: number
  max_indexed_files: number
  permission_blocked_count: number
  roots: RootAuditReport[]
}

export interface HealthResponse {
  status: string
  version: string
  os: string
  profile: string
  profiles: string[]
  local_only: boolean
  embedding_backend: string
  llm_backend: string
  watcher: WatcherStatus
  default_downloads: string
  default_organized: string
  demo_sandbox: {
    base_dir: string
    source_dir: string
    target_root: string
    exists: boolean
  }
  indexed_files_count: number
}

export interface ExcludedFileInfo {
  path: string
  reason: string
  category: string
}

export interface ScanSummary {
  profile: string
  source_dir: string
  total_scanned: number
  total_indexed: number
  total_excluded: number
  excluded_breakdown: Record<string, number>
  excluded_samples: ExcludedFileInfo[]
  embedding_backend_used: string
  duration_ms: number
}

export interface ScoreBreakdown {
  content_score: number
  filename_score: number
  path_score: number
  filetype_score: number
  recency_score: number
  feedback_boost: number
  total_score: number
}

export interface CandidateFolder {
  folder: string
  score: number
  breakdown: ScoreBreakdown
  reason: string
}

export interface DuplicateMember {
  file_id: string
  filename: string
  path: string
  size_bytes: number
  modified_at: string
  sha256: string
  similarity: number
  role: 'primary' | 'exact_duplicate' | 'content_duplicate' | 'similar_image'
}

export interface DuplicateGroup {
  group_id: string
  kind: 'exact_sha256' | 'normalized_text' | 'perceptual_image'
  label: string
  members: DuplicateMember[]
  reclaimable_bytes: number
  recommended_action: string
}

export interface VersionMember {
  file_id: string
  filename: string
  path: string
  modified_at: string
  size_bytes: number
  sha256: string
  version_label: string
  status: 'initial' | 'revision' | 'exact_duplicate' | 'latest_candidate'
  similarity_to_latest: number
  slide_diff_summary: string | null
}

export interface VersionGroup {
  group_id: string
  base_title: string
  project_folder: string
  members: VersionMember[]
  recommended_split: Record<string, number>
}

export interface PlanItem {
  item_id: string
  file_id: string
  filename: string
  source_path: string
  target_folder: string
  target_filename: string
  target_path: string
  recommended_standard_name: string | null
  use_standard_name: boolean
  score: number
  status: 'recommended' | 'review' | 'duplicate' | 'applied' | 'skipped' | 'conflict'
  mode_source: string
  breakdown: ScoreBreakdown
  top_candidates: CandidateFolder[]
  cluster_id: number | null
  cluster_label: string | null
  duplicate_group_id: string | null
  version_group_id: string | null
  reason: string
  text_preview: string
  extracted_excerpt: string
  size_bytes: number
  modified_at: string
  sha256: string
  extraction_method: string
  keywords: string[]
  selected: boolean
  manual_override: boolean
  conflict_note: string | null
}

export interface OrganizationPlan {
  plan_id: string
  profile: string
  source_dir: string
  target_root: string
  mode: 'existing' | 'auto_cluster' | 'hybrid'
  threshold: number
  created_at: string
  llm_backend_used: string
  embedding_backend_used: string
  total_files: number
  recommended_count: number
  review_count: number
  duplicate_count: number
  applied_count: number
  items: PlanItem[]
  duplicate_groups: DuplicateGroup[]
  version_groups: VersionGroup[]
  folder_tree: Record<string, string[]>
}

export interface OperationRecord {
  op_id: string
  batch_id: string
  file_id: string
  source_path: string
  target_path: string
  sha256_before: string
  sha256_after: string
  verified: boolean
  status: 'moved' | 'undone' | 'failed' | 'skipped'
  error: string | null
  created_at: string
}

export interface BatchRecord {
  batch_id: string
  plan_id: string | null
  profile: string
  source_dir: string
  target_root: string
  status: 'applied' | 'rolled_back' | 'partial'
  moved_count: number
  failed_count: number
  created_at: string
  rolled_back_at: string | null
  operations: OperationRecord[]
}

export interface SearchResult {
  file_id: string
  filename: string
  path: string
  folder_label: string
  score: number
  snippet: string
  keywords: string[]
  modified_at: string
  size_bytes: number
  extension: string
}

export interface WatcherStatus {
  running: boolean
  profile: string
  watch_dir: string | null
  target_root: string | null
  auto_move: boolean
}

export interface WatcherEvent {
  event_id: string
  profile: string
  source_path: string
  filename: string
  suggested_folder: string
  suggested_target_path: string
  score: number
  status: 'pending' | 'approved' | 'dismissed' | 'auto_moved'
  reason: string
  detected_at: string
}

export interface BrowseResponse {
  current: string
  parent: string | null
  directories: { name: string; path: string }[]
}

export interface FinderFavorite {
  id: string
  label: string
  path: string
  icon: string
  exists: boolean
}

export interface FinderAiTag {
  label: string
  group: string
  color: string
}

export interface FinderEntry {
  name: string
  path: string
  file_id?: string
  is_dir: boolean
  is_virtual_dir?: boolean
  is_symlink?: boolean
  extension: string
  kind: string
  size_bytes: number
  modified_at: string
  indexed: boolean
  is_sensitive: boolean
  is_image: boolean
  keywords: string[]
  text_preview: string
  real_parent_dir?: string
  ai_score?: number
  ai_reason?: string
  ai_tag: FinderAiTag | null
}

export interface FinderListResponse {
  current: string
  virtual_folder?: string
  is_virtual?: boolean
  parent: string | null
  breadcrumbs: { name: string; path: string }[]
  is_system: boolean
  is_git_repo: boolean
  is_sync_folder: boolean
  indexed_in_dir?: number
  total_entries?: number
  entries: FinderEntry[]
}

export interface TreeFileBrief {
  item_id: string
  file_id: string
  filename: string
  target_filename: string
  score: number
  size_bytes: number
  status: string
  reason: string
}

export interface FolderTreeNode {
  node_id: string
  name: string
  full_path: string
  depth: number
  file_count: number
  direct_file_count: number
  total_size_bytes: number
  avg_score: number
  cohesion_score: number
  source_type: string
  top_keywords: string[]
  rationale: string
  files: TreeFileBrief[]
  children: FolderTreeNode[]
}

export interface FolderStructureRow {
  project_group: string
  folder_path: string
  depth: number
  source_type: string
  file_count: number
  total_size_bytes: number
  avg_score: number
  cohesion_score: number
  top_keywords: string[]
  rationale: string
  sample_files: string[]
}

export interface VirtualFileMapping {
  file_id: string
  filename: string
  source_path: string
  parent_dir: string
  virtual_folder: string
  score: number
  size_bytes: number
  modified_at: string
  extension: string
  mime_group: string
  mode_source: string
  reason: string
  keywords: string[]
  text_preview: string
  is_duplicate: boolean
  version_status: string | null
  manual_override: boolean
}

export interface VirtualTreeSnapshot {
  profile: string
  mode: 'hybrid' | 'auto_cluster'
  generated_at: string
  llm_backend_used: string
  embedding_backend_used: string
  total_files: number
  total_folders: number
  source_dirs: string[]
  tree_nodes: FolderTreeNode[]
  structure_table: FolderStructureRow[]
  tree_markdown: string
  mappings: VirtualFileMapping[]
}

export interface EvolutionChange {
  kind: 'rehome' | 'merge' | 'split' | 'refine_label'
  title: string
  from_folder: string
  to_folder: string
  affected_files: number
  reason: string
  score_before?: number | null
  score_after?: number | null
}

export interface EvolutionRunResult {
  run_id: string
  profile: string
  generation: number
  created_at: string
  changes_count: number
  rehomed_count: number
  merged_count: number
  split_count: number
  avg_cohesion_before: number
  avg_cohesion_after: number
  summary: string
  changes: EvolutionChange[]
}

export interface FinderDetailResponse {
  name: string
  path: string
  is_dir: boolean
  extension?: string
  kind: string
  size_bytes: number
  child_count?: number
  created_at: string
  modified_at: string
  is_sensitive: boolean
  is_image: boolean
  indexed: boolean
  keywords: string[]
  extracted_text: string
  extraction_method: string
  sha256: string
  ai_tag: FinderAiTag | null
}

export interface RagCitation {
  index: number
  file_id: string
  filename: string
  path: string
  parent_dir: string
  folder_label: string
  score: number
  matched_passages: string[]
  keywords: string[]
  modified_at: string
  size_bytes: number
  extension: string
}

export interface RagQueryResponse {
  query: string
  answer: string
  llm_backend_used: string
  embedding_backend_used: string
  citations: RagCitation[]
  indexed_files_count: number
  duration_ms: number
}
