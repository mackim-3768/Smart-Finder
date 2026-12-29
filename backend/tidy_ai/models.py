"""TIDY AI 도메인 데이터 모델."""

from __future__ import annotations

from typing import Any, Literal
from pydantic import BaseModel, Field


class ExcludedFileInfo(BaseModel):
    path: str
    reason: str
    category: Literal[
        "git_project",
        "excluded_dir",
        "system_dir",
        "sensitive",
        "symlink",
        "sync_folder",
        "too_large",
        "unreadable",
    ]


class FileRecord(BaseModel):
    id: str
    profile: str
    path: str
    filename: str
    extension: str
    parent_dir: str
    size_bytes: int
    created_at: str
    modified_at: str
    sha256: str
    perceptual_hash: str | None = None
    content_hash: str | None = None
    mime_group: str = "other"
    extracted_text: str = ""
    text_preview: str = ""
    keywords: list[str] = Field(default_factory=list)
    extraction_method: str = "metadata"
    slide_texts: list[str] = Field(default_factory=list)
    metadata: dict[str, Any] = Field(default_factory=dict)
    is_sensitive: bool = False
    is_readonly_source: bool = False
    indexed_at: str = ""


class ScanSummary(BaseModel):
    profile: str
    source_dir: str
    total_scanned: int
    total_indexed: int
    total_excluded: int
    excluded_breakdown: dict[str, int] = Field(default_factory=dict)
    excluded_samples: list[ExcludedFileInfo] = Field(default_factory=list)
    embedding_backend_used: str = "builtin"
    duration_ms: int = 0


class ScoreBreakdown(BaseModel):
    content_score: float = 0.0
    filename_score: float = 0.0
    path_score: float = 0.0
    filetype_score: float = 0.0
    recency_score: float = 0.0
    feedback_boost: float = 0.0
    total_score: float = 0.0


class CandidateFolder(BaseModel):
    folder: str
    score: float
    breakdown: ScoreBreakdown
    reason: str = ""


class DuplicateMember(BaseModel):
    file_id: str
    filename: str
    path: str
    size_bytes: int
    modified_at: str
    sha256: str
    similarity: float = 100.0
    role: Literal["primary", "exact_duplicate", "content_duplicate", "similar_image"] = "exact_duplicate"


class DuplicateGroup(BaseModel):
    group_id: str
    kind: Literal["exact_sha256", "normalized_text", "perceptual_image"]
    label: str
    members: list[DuplicateMember]
    reclaimable_bytes: int = 0
    recommended_action: str = "원본은 유지하고 중복 후보만 Duplicates 폴더로 분리 이동"


class VersionMember(BaseModel):
    file_id: str
    filename: str
    path: str
    modified_at: str
    size_bytes: int
    sha256: str
    version_label: str
    status: Literal["initial", "revision", "exact_duplicate", "latest_candidate"]
    similarity_to_latest: float = 100.0
    slide_diff_summary: str | None = None


class VersionGroup(BaseModel):
    group_id: str
    base_title: str
    project_folder: str
    members: list[VersionMember]
    recommended_split: dict[str, int] = Field(default_factory=dict)


class PlanItem(BaseModel):
    item_id: str
    file_id: str
    filename: str
    source_path: str
    target_folder: str
    target_filename: str
    target_path: str
    recommended_standard_name: str | None = None
    use_standard_name: bool = False
    score: float
    status: Literal["recommended", "review", "duplicate", "applied", "skipped", "conflict"]
    mode_source: Literal["existing_folder", "taxonomy", "cluster_llm", "feedback", "duplicate", "review"]
    breakdown: ScoreBreakdown
    top_candidates: list[CandidateFolder] = Field(default_factory=list)
    cluster_id: int | None = None
    cluster_label: str | None = None
    duplicate_group_id: str | None = None
    version_group_id: str | None = None
    reason: str = ""
    text_preview: str = ""
    extracted_excerpt: str = ""
    size_bytes: int = 0
    modified_at: str = ""
    sha256: str = ""
    extraction_method: str = ""
    keywords: list[str] = Field(default_factory=list)
    selected: bool = True
    manual_override: bool = False
    conflict_note: str | None = None


class TreeFileBrief(BaseModel):
    item_id: str
    file_id: str
    filename: str
    target_filename: str
    score: float
    size_bytes: int = 0
    status: str = "recommended"
    reason: str = ""


class FolderTreeNode(BaseModel):
    node_id: str
    name: str
    full_path: str
    depth: int
    file_count: int = 0
    direct_file_count: int = 0
    total_size_bytes: int = 0
    avg_score: float = 0.0
    cohesion_score: float = 0.0
    source_type: Literal["project_root", "existing_folder", "taxonomy", "cluster_llm", "version_history", "review", "duplicate"] = "taxonomy"
    top_keywords: list[str] = Field(default_factory=list)
    rationale: str = ""
    files: list[TreeFileBrief] = Field(default_factory=list)
    children: list["FolderTreeNode"] = Field(default_factory=list)


class FolderStructureRow(BaseModel):
    project_group: str
    folder_path: str
    depth: int
    source_type: str
    file_count: int
    total_size_bytes: int
    avg_score: float
    cohesion_score: float
    top_keywords: list[str] = Field(default_factory=list)
    rationale: str = ""
    sample_files: list[str] = Field(default_factory=list)


class OrganizationPlan(BaseModel):
    plan_id: str
    profile: str
    source_dir: str
    target_root: str
    mode: Literal["existing", "auto_cluster", "hybrid"] = "hybrid"
    threshold: float = 85.0
    created_at: str
    llm_backend_used: str = "builtin"
    embedding_backend_used: str = "builtin"
    total_files: int = 0
    recommended_count: int = 0
    review_count: int = 0
    duplicate_count: int = 0
    applied_count: int = 0
    items: list[PlanItem] = Field(default_factory=list)
    duplicate_groups: list[DuplicateGroup] = Field(default_factory=list)
    version_groups: list[VersionGroup] = Field(default_factory=list)
    folder_tree: dict[str, list[str]] = Field(default_factory=dict)
    ai_tree_nodes: list[FolderTreeNode] = Field(default_factory=list)
    ai_structure_table: list[FolderStructureRow] = Field(default_factory=list)
    ai_tree_markdown: str = ""


class OperationRecord(BaseModel):
    op_id: str
    batch_id: str
    file_id: str
    source_path: str
    target_path: str
    sha256_before: str
    sha256_after: str
    verified: bool
    status: Literal["moved", "undone", "failed", "skipped"]
    error: str | None = None
    created_at: str


class BatchRecord(BaseModel):
    batch_id: str
    plan_id: str | None = None
    profile: str
    source_dir: str
    target_root: str
    status: Literal["applied", "rolled_back", "partial"]
    moved_count: int
    failed_count: int
    created_at: str
    rolled_back_at: str | None = None
    operations: list[OperationRecord] = Field(default_factory=list)


class SearchResult(BaseModel):
    file_id: str
    filename: str
    path: str
    folder_label: str
    score: float
    snippet: str
    keywords: list[str] = Field(default_factory=list)
    modified_at: str
    size_bytes: int
    extension: str


class WatcherEvent(BaseModel):
    event_id: str
    profile: str
    source_path: str
    filename: str
    suggested_folder: str
    suggested_target_path: str
    target_root: str = ""
    score: float
    status: Literal["pending", "approved", "dismissed", "auto_moved"]
    reason: str
    detected_at: str
