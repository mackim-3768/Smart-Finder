"""Zero-Move AI 가상 폴더 트리 & 구조표 엔진.

원본 파일을 디스크에서 1바이트도 이동하지 않고(Non-Destructive),
아무 위치에나 흩어져 있는 파일들의 본문·키워드·임베딩 유사도를 분석하여
프로젝트·작업 연관성 기반의 계층형 가상 폴더 트리 + 구조표(Blueprint)를 자동 설계합니다.
"""

from __future__ import annotations

from collections import Counter
from pathlib import Path
from typing import Literal

import numpy as np
from pydantic import BaseModel, Field

from .classifier import classify_files
from .config import TidySettings
from .db import ProfileDatabase, utc_now_iso
from .dedup import detect_duplicates, detect_version_groups
from .embeddings import EmbeddingEngine, cosine_similarity
from .llm import LocalLLMHelper
from .models import FileRecord, FolderStructureRow, FolderTreeNode, TreeFileBrief
from .planner import ensure_embeddings
from .safety import is_sensitive_file, sanitize_relative_folder
from .scanner import scan_directory


class VirtualFileMapping(BaseModel):
    file_id: str
    filename: str
    source_path: str
    parent_dir: str
    virtual_folder: str
    score: float
    size_bytes: int
    modified_at: str
    extension: str
    mime_group: str = "other"
    mode_source: str = "taxonomy"
    reason: str = ""
    keywords: list[str] = Field(default_factory=list)
    text_preview: str = ""
    is_duplicate: bool = False
    version_status: str | None = None
    manual_override: bool = False


class VirtualTreeSnapshot(BaseModel):
    profile: str
    mode: Literal["hybrid", "auto_cluster"] = "hybrid"
    generated_at: str
    llm_backend_used: str = "builtin"
    embedding_backend_used: str = "builtin"
    total_files: int = 0
    total_folders: int = 0
    source_dirs: list[str] = Field(default_factory=list)
    tree_nodes: list[FolderTreeNode] = Field(default_factory=list)
    structure_table: list[FolderStructureRow] = Field(default_factory=list)
    tree_markdown: str = ""
    mappings: list[VirtualFileMapping] = Field(default_factory=list)


def compute_cohesion_score(file_ids: list[str], vectors: dict[str, np.ndarray]) -> float:
    """폴더 내 파일들의 평균 페어와이즈 코사인 유사도로 작업 연관성(응집도 0~100%) 계산."""
    vecs = [vectors[fid] for fid in file_ids if fid in vectors and vectors[fid].size > 0]
    if len(vecs) == 0:
        return 0.0
    if len(vecs) == 1:
        return 100.0
    # 차원 일치 검증
    dim = vecs[0].shape[0]
    vecs = [v for v in vecs if v.shape[0] == dim]
    if len(vecs) < 2:
        return 100.0

    mat = np.stack(vecs, axis=0).astype(np.float64)
    norms = np.linalg.norm(mat, axis=1, keepdims=True)
    norms[norms < 1e-8] = 1.0
    mat = mat / norms
    n = mat.shape[0]
    if n > 80:
        # 대규모 폴더(최대 10,000개)에서는 중심 벡터 대비 평균 코사인 유사도로 O(N) 고속 계산
        centroid = np.mean(mat, axis=0)
        c_norm = float(np.linalg.norm(centroid))
        if c_norm > 1e-8:
            centroid = centroid / c_norm
            mean_sim = float(np.mean(np.maximum(0.0, mat @ centroid)))
        else:
            mean_sim = 0.0
    else:
        sim = mat @ mat.T
        upper_sum = float(np.sum(np.triu(sim, k=1)))
        pair_count = n * (n - 1) / 2.0
        mean_sim = max(0.0, upper_sum / pair_count) if pair_count > 0 else 0.0
    # 512d 해시/다국어 벡터의 실효 코사인 분포(0.15~0.75)를 직관적 0~100% 스케일로 보정
    scaled = min(100.0, max(20.0, (mean_sim / 0.55) * 100.0)) if mean_sim > 0.05 else round(mean_sim * 100.0, 1)
    return round(scaled, 1)


def _source_type_label(source_type: str) -> str:
    return {
        "cluster_llm": "AI 자율 군집",
        "existing_folder": "기존 폴더 학습",
        "taxonomy": "프로젝트 연관 매칭",
        "version_history": "문서 버전 이력",
        "duplicate": "동일 사본 그룹",
        "review": "미분류 · 검토",
        "project_root": "프로젝트 대분류",
    }.get(source_type, "AI 자동 분류")


def _build_rationale(
    folder_path: str,
    files: list[VirtualFileMapping],
    cohesion: float,
    top_kws: list[str],
    source_type: str,
) -> str:
    kw_txt = ", ".join(top_kws[:4]) if top_kws else "메타데이터"
    if source_type == "version_history":
        return f"동일 문서의 이전 수정본 {len(files)}건을 버전 계보로 묶어 최신본과 구분 ({kw_txt})"
    if source_type == "duplicate":
        return f"SHA-256 완전 동일 중복 파일 {len(files)}건 (원본 삭제 없이 가상 분류)"
    if source_type == "cluster_llm":
        return f"본문·임베딩 유사도 기반 AI 자율 군집으로 {len(files)}건 묶음 · 작업 응집도 {cohesion:.0f}% ({kw_txt})"
    if source_type == "review":
        return f"특정 프로젝트 연관도가 낮아 별도 검토 그룹으로 분리 ({len(files)}건)"
    avg = sum(f.score for f in files) / max(1, len(files))
    return f"'{folder_path.split('/')[-1]}' 주제 키워드({kw_txt}) 기준 {len(files)}건 자동 배치 · 평균 연관도 {avg:.0f}점"


def _render_tree_markdown(nodes: list[FolderTreeNode], table: list[FolderStructureRow]) -> str:
    lines: list[str] = ["# Smart Finder — AI Virtual Folder Tree Structure", "", "```text", "AI Virtual Workspace/"]

    def _walk(node_list: list[FolderTreeNode], prefix: str) -> None:
        for idx, node in enumerate(node_list):
            is_last = idx == len(node_list) - 1
            branch = "└── " if is_last else "├── "
            kw_note = f"  [{', '.join(node.top_keywords[:3])}]" if node.top_keywords else ""
            lines.append(f"{prefix}{branch}{node.name}/ ({node.file_count}개 · 응집도 {node.cohesion_score:.0f}%){kw_note}")
            child_prefix = prefix + ("    " if is_last else "│   ")
            shown_files = node.files[:20]
            hidden_count = len(node.files) - len(shown_files)
            for f_idx, f in enumerate(shown_files):
                f_last = (f_idx == len(shown_files) - 1) and hidden_count == 0 and len(node.children) == 0
                f_branch = "└── " if f_last else "├── "
                lines.append(f"{child_prefix}{f_branch}{f.filename} ({f.score:.0f}점)")
            if hidden_count > 0:
                more_branch = "└── " if len(node.children) == 0 else "├── "
                lines.append(f"{child_prefix}{more_branch}... (+{hidden_count} more)")
            if node.children:
                _walk(node.children, child_prefix)

    _walk(nodes, "")
    lines.append("```")
    lines.append("")
    lines.append("| 프로젝트(대분류) | AI 폴더 경로 | 생성 방식 | 파일 수 | 작업 연관성 | 핵심 키워드 | AI 설계 근거 |")
    lines.append("|---|---|---|---:|---:|---|---|")
    for row in table:
        lines.append(
            f"| {row.project_group} | `{row.folder_path}` | {_source_type_label(row.source_type)} "
            f"| {row.file_count} | {row.cohesion_score:.0f}% | {', '.join(row.top_keywords[:4])} | {row.rationale} |"
        )
    return "\n".join(lines)


def build_tree_and_table_from_mappings(
    mappings: list[VirtualFileMapping],
    vectors: dict[str, np.ndarray],
) -> tuple[list[FolderTreeNode], list[FolderStructureRow], str]:
    """VirtualFileMapping 목록으로부터 재귀 계층 트리 + 구조표 + Markdown 생성."""
    by_folder: dict[str, list[VirtualFileMapping]] = {}
    for m in mappings:
        by_folder.setdefault(m.virtual_folder, []).append(m)

    # 계층 노드 사전 구축
    node_map: dict[str, FolderTreeNode] = {}

    def _ensure_node(path_parts: list[str]) -> FolderTreeNode:
        full_path = "/".join(path_parts)
        if full_path in node_map:
            return node_map[full_path]
        node = FolderTreeNode(
            node_id=full_path,
            name=path_parts[-1],
            full_path=full_path,
            depth=len(path_parts) - 1,
            source_type="project_root" if len(path_parts) == 1 else "taxonomy",
        )
        node_map[full_path] = node
        if len(path_parts) > 1:
            parent = _ensure_node(path_parts[:-1])
            if all(c.full_path != full_path for c in parent.children):
                parent.children.append(node)
        return node

    structure_rows: list[FolderStructureRow] = []

    for folder_path in sorted(by_folder.keys()):
        members = sorted(by_folder[folder_path], key=lambda x: (-x.score, x.filename.lower()))
        parts = [p for p in folder_path.split("/") if p]
        if not parts:
            parts = ["99. Review"]
            folder_path = "99. Review"

        leaf = _ensure_node(parts)
        kw_counter: Counter[str] = Counter()
        for m in members:
            for kw in m.keywords[:6]:
                kw_counter[kw] += 1
        top_kws = [k for k, _ in kw_counter.most_common(5)]

        if folder_path.endswith("/History") or any(m.version_status in ("initial", "revision") for m in members):
            src_type = "version_history"
        elif any(m.is_duplicate for m in members) or "Duplicates" in folder_path:
            src_type = "duplicate"
        elif any(m.mode_source == "cluster_llm" for m in members):
            src_type = "cluster_llm"
        elif folder_path.startswith("99.") or all(m.mode_source == "review" for m in members):
            src_type = "review"
        elif any(m.mode_source == "existing_folder" for m in members):
            src_type = "existing_folder"
        else:
            src_type = "taxonomy"

        cohesion = compute_cohesion_score([m.file_id for m in members], vectors)
        avg_score = round(sum(m.score for m in members) / max(1, len(members)), 1)
        total_size = sum(m.size_bytes for m in members)
        rationale = _build_rationale(folder_path, members, cohesion, top_kws, src_type)

        leaf.source_type = src_type  # type: ignore[assignment]
        leaf.direct_file_count = len(members)
        leaf.top_keywords = top_kws
        leaf.rationale = rationale
        leaf.cohesion_score = cohesion
        leaf.avg_score = avg_score
        leaf.files = [
            TreeFileBrief(
                item_id=m.file_id,
                file_id=m.file_id,
                filename=m.filename,
                target_filename=m.filename,
                score=m.score,
                size_bytes=m.size_bytes,
                status="duplicate" if m.is_duplicate else "recommended",
                reason=m.reason,
            )
            for m in members
        ]

        structure_rows.append(
            FolderStructureRow(
                project_group=parts[0],
                folder_path=folder_path,
                depth=len(parts) - 1,
                source_type=src_type,
                file_count=len(members),
                total_size_bytes=total_size,
                avg_score=avg_score,
                cohesion_score=cohesion,
                top_keywords=top_kws,
                rationale=rationale,
                sample_files=[m.filename for m in members[:4]],
            )
        )

    # 루트부터 재귀적으로 하위 집계(file_count, total_size_bytes, avg_score, cohesion, keywords) 계산
    roots = sorted((n for n in node_map.values() if n.depth == 0), key=lambda n: n.name.lower())

    def _aggregate(node: FolderTreeNode) -> tuple[list[VirtualFileMapping], int]:
        node.children.sort(key=lambda c: c.name.lower())
        all_members: list[VirtualFileMapping] = list(by_folder.get(node.full_path, []))
        total_sz = sum(m.size_bytes for m in all_members)
        for ch in node.children:
            ch_members, ch_sz = _aggregate(ch)
            all_members.extend(ch_members)
            total_sz += ch_sz

        node.file_count = len(all_members)
        node.total_size_bytes = total_sz
        if all_members:
            node.avg_score = round(sum(m.score for m in all_members) / len(all_members), 1)
            if node.direct_file_count == 0:
                node.cohesion_score = compute_cohesion_score([m.file_id for m in all_members], vectors)
                kw_c: Counter[str] = Counter()
                for m in all_members:
                    for kw in m.keywords[:5]:
                        kw_c[kw] += 1
                node.top_keywords = [k for k, _ in kw_c.most_common(5)]
                node.rationale = (
                    f"{len(node.children)}개 하위 작업 폴더 · 총 {node.file_count}개 파일 통합 관리"
                )
        return all_members, total_sz

    for r in roots:
        _aggregate(r)

    markdown = _render_tree_markdown(roots, structure_rows)
    return roots, structure_rows, markdown


def build_virtual_tree(
    settings: TidySettings,
    db: ProfileDatabase,
    *,
    scan_dirs: list[Path] | None = None,
    mode: Literal["hybrid", "auto_cluster"] = "hybrid",
    max_files: int | None = None,
) -> VirtualTreeSnapshot:
    """실제 파일을 옮기지 않고 인덱싱된 파일(최신순 최대 max_indexed_files개)로 AI 가상 폴더 트리 & 구조표 생성."""
    effective_cap = max_files if max_files is not None else settings.max_indexed_files
    db.prune_hidden_files()
    if scan_dirs:
        for sd in scan_dirs:
            if sd.exists() and sd.is_dir():
                scan_directory(
                    sd,
                    settings,
                    db,
                    recursive=True,
                    max_files=effective_cap,
                    include_git_projects=settings.group_git_projects,
                )

    # 대용량 DB에서도 절대 멈추지 않도록 최근 수정순 상위 effective_cap개 처리
    candidate_records = db.list_recent_files(limit=effective_cap)
    all_records = [
        r
        for r in candidate_records
        if Path(r.path).exists()
        and not (settings.safety.exclude_sensitive_content and is_sensitive_file(Path(r.path)))
    ]

    embedder = EmbeddingEngine(settings.ai, settings.safety)
    llm_helper = LocalLLMHelper(settings.ai, settings.safety)

    if not all_records:
        empty = VirtualTreeSnapshot(
            profile=settings.profile,
            mode=mode,
            generated_at=utc_now_iso(),
            llm_backend_used=llm_helper.resolve_backend(),
            embedding_backend_used=embedder.backend_signature(),
        )
        db.save_virtual_tree(empty.model_dump_json())
        return empty

    vectors, emb_backend = ensure_embeddings(all_records, db, embedder)
    decisions = classify_files(
        records=all_records,
        vectors=vectors,
        settings=settings,
        db=db,
        embedder=embedder,
        llm_helper=llm_helper,
        target_root=None,
        mode=mode,
        threshold=settings.auto_threshold,
    )

    non_git_records = [r for r in all_records if r.mime_group != "git_project"]
    dup_groups = detect_duplicates(non_git_records)
    folder_map = {fid: dec.target_folder for fid, dec in decisions.items()}
    version_groups = detect_version_groups(non_git_records, vectors, folder_map)

    exact_dup_ids: set[str] = set()
    for dg in dup_groups:
        if dg.kind == "exact_sha256":
            for m in dg.members:
                if m.role == "exact_duplicate":
                    exact_dup_ids.add(m.file_id)

    version_info: dict[str, tuple[str, str]] = {}
    for vg in version_groups:
        for vm in vg.members:
            version_info[vm.file_id] = (vm.status, vg.project_folder)

    # 기존 수동 가상 폴더 매핑 보존 (사용자가 가상 폴더에서 옮겨둔 파일 유지)
    prev_raw = db.load_virtual_tree()
    prev_overrides: dict[str, str] = {}
    if prev_raw and mode == "hybrid":
        try:
            prev_snap = VirtualTreeSnapshot.model_validate_json(prev_raw)
            for pm in prev_snap.mappings:
                if pm.manual_override:
                    prev_overrides[pm.file_id] = pm.virtual_folder
        except Exception:
            pass

    mappings: list[VirtualFileMapping] = []
    source_dir_set: set[str] = set()

    for rec in all_records:
        dec = decisions[rec.id]
        source_dir_set.add(rec.parent_dir)
        is_dup = rec.id in exact_dup_ids
        v_tuple = version_info.get(rec.id)
        v_status = v_tuple[0] if v_tuple else None

        manual = False
        if rec.id in prev_overrides:
            vfolder = sanitize_relative_folder(prev_overrides[rec.id])
            reason = f"사용자 지정 가상 폴더 ({vfolder})"
            manual = True
        elif is_dup:
            vfolder = sanitize_relative_folder(f"{settings.review_folder}/Duplicates")
            reason = "SHA-256 완전 동일 중복 파일 (가상 분리)"
        elif v_tuple and v_tuple[0] in ("initial", "revision"):
            vfolder = sanitize_relative_folder(f"{v_tuple[1]}/History")
            reason = f"동일 문서 이전 버전({v_tuple[0]}) — 최신 후보와 구분"
        elif v_tuple and v_tuple[0] == "exact_duplicate":
            vfolder = sanitize_relative_folder(f"{settings.review_folder}/Duplicates")
            is_dup = True
            reason = "버전 그룹 내 완전 동일 사본 (가상 분리)"
        else:
            vfolder = sanitize_relative_folder(dec.target_folder)
            reason = dec.reason
            # Git 프로젝트 폴더가 미분류(Review)로 빠지면 04. Development/Projects 로 깔끔하게 정리
            if rec.mime_group == "git_project" and vfolder.startswith(settings.review_folder):
                vfolder = "04. Development/Projects"
                reason = "Git 프로젝트 폴더 단위 그룹화"

        mappings.append(
            VirtualFileMapping(
                file_id=rec.id,
                filename=rec.filename,
                source_path=rec.path,
                parent_dir=rec.parent_dir,
                virtual_folder=vfolder,
                score=dec.score,
                size_bytes=rec.size_bytes,
                modified_at=rec.modified_at,
                extension=rec.extension,
                mime_group=rec.mime_group,
                mode_source=dec.mode_source,
                reason=reason,
                keywords=rec.keywords[:6],
                text_preview=rec.text_preview[:120],
                is_duplicate=is_dup,
                version_status=v_status,
                manual_override=manual,
            )
        )

    tree_nodes, structure_table, markdown = build_tree_and_table_from_mappings(mappings, vectors)
    snapshot = VirtualTreeSnapshot(
        profile=settings.profile,
        mode=mode,
        generated_at=utc_now_iso(),
        llm_backend_used=llm_helper.resolve_backend(),
        embedding_backend_used=emb_backend,
        total_files=len(mappings),
        total_folders=len(structure_table),
        source_dirs=sorted(source_dir_set)[:20],
        tree_nodes=tree_nodes,
        structure_table=structure_table,
        tree_markdown=markdown,
        mappings=mappings,
    )
    db.save_virtual_tree(snapshot.model_dump_json())
    return snapshot


def load_or_build_virtual_tree(
    settings: TidySettings,
    db: ProfileDatabase,
    *,
    mode: Literal["hybrid", "auto_cluster"] | None = None,
) -> VirtualTreeSnapshot:
    """저장된 가상 트리 스냅샷이 있으면 O(1) 즉시 반환 (GET 요청에서 대용량 재계산 블로킹 방지)."""
    raw = db.load_virtual_tree()
    if raw:
        try:
            snap = VirtualTreeSnapshot.model_validate_json(raw)
            if mode is None or snap.mode == mode:
                return snap
        except Exception:
            pass
    return build_virtual_tree(settings, db, mode=mode or "hybrid")


def rename_virtual_folder(
    old_folder: str,
    new_folder: str,
    settings: TidySettings,
    db: ProfileDatabase,
) -> VirtualTreeSnapshot:
    """실제 파일은 건드리지 않고 가상 폴더 경로명만 일괄 변경 (+ 피드백 학습)."""
    snap = load_or_build_virtual_tree(settings, db)
    old_clean = sanitize_relative_folder(old_folder)
    new_clean = sanitize_relative_folder(new_folder)
    if old_clean == new_clean:
        return snap

    stored_vecs = db.get_embeddings([m.file_id for m in snap.mappings])
    vectors = {fid: v for fid, (_, v) in stored_vecs.items()}

    changed = False
    for m in snap.mappings:
        if m.virtual_folder == old_clean:
            m.virtual_folder = new_clean
            m.manual_override = True
            changed = True
        elif m.virtual_folder.startswith(old_clean + "/"):
            suffix = m.virtual_folder[len(old_clean) :]
            m.virtual_folder = sanitize_relative_folder(new_clean + suffix)
            m.manual_override = True
            changed = True

    if changed:
        # 대표 파일 1건으로 피드백 학습
        for m in snap.mappings:
            if m.virtual_folder == new_clean:
                db.record_feedback(
                    file_id=m.file_id,
                    filename=m.filename,
                    keywords=m.keywords,
                    chosen_folder=new_clean,
                    vector=vectors.get(m.file_id),
                )
                break
        tree_nodes, structure_table, markdown = build_tree_and_table_from_mappings(snap.mappings, vectors)
        snap.tree_nodes = tree_nodes
        snap.structure_table = structure_table
        snap.tree_markdown = markdown
        snap.total_folders = len(structure_table)
        snap.generated_at = utc_now_iso()
        db.save_virtual_tree(snap.model_dump_json())
    return snap


def move_file_in_virtual_tree(
    file_id: str,
    target_folder: str,
    settings: TidySettings,
    db: ProfileDatabase,
) -> VirtualTreeSnapshot:
    """실제 디스크 이동 없이 파일의 가상 폴더 소속만 변경 (+ 피드백 학습)."""
    snap = load_or_build_virtual_tree(settings, db)
    clean_target = sanitize_relative_folder(target_folder)
    stored_vecs = db.get_embeddings([m.file_id for m in snap.mappings])
    vectors = {fid: v for fid, (_, v) in stored_vecs.items()}

    found = False
    for m in snap.mappings:
        if m.file_id == file_id:
            m.virtual_folder = clean_target
            m.manual_override = True
            m.reason = f"사용자 지정 가상 폴더 ({clean_target})"
            found = True
            db.record_feedback(
                file_id=m.file_id,
                filename=m.filename,
                keywords=m.keywords,
                chosen_folder=clean_target,
                vector=vectors.get(m.file_id),
            )
            break

    if not found:
        raise KeyError(f"가상 트리에서 파일을 찾을 수 없습니다: {file_id}")

    tree_nodes, structure_table, markdown = build_tree_and_table_from_mappings(snap.mappings, vectors)
    snap.tree_nodes = tree_nodes
    snap.structure_table = structure_table
    snap.tree_markdown = markdown
    snap.total_folders = len(structure_table)
    snap.generated_at = utc_now_iso()
    db.save_virtual_tree(snap.model_dump_json())
    return snap
