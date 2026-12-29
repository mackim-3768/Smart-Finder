"""Organization Planner — 스캔·임베딩·분류·중복/버전 분석·Before/After 트리 미리보기(Dry Run)."""

from __future__ import annotations

import uuid
from pathlib import Path
from typing import Literal

import numpy as np

from .classifier import classify_files
from .config import TidySettings
from .db import ProfileDatabase, utc_now_iso
from .dedup import detect_duplicates, detect_version_groups
from .embeddings import EmbeddingEngine, build_file_embedding_input
from .llm import LocalLLMHelper, recommend_standard_filename
from .models import FileRecord, OrganizationPlan, PlanItem, ScanSummary
from .safety import ensure_within_root, sanitize_filename, sanitize_relative_folder
from .scanner import scan_directory


def ensure_embeddings(
    records: list[FileRecord],
    db: ProfileDatabase,
    embedder: EmbeddingEngine,
) -> tuple[dict[str, np.ndarray], str]:
    """캐시된 임베딩은 정확한 백엔드+모델 시그니처와 차원이 일치할 때만 재사용."""
    if not records:
        return {}, embedder.backend_signature()

    stored = db.get_embeddings([r.id for r in records])
    active_sig = embedder.backend_signature()
    missing: list[FileRecord] = []
    vectors: dict[str, np.ndarray] = {}
    used_backend = active_sig

    for rec in records:
        item = stored.get(rec.id)
        if item is not None and item[0] == active_sig and item[1].size > 0:
            used_backend = item[0]
            vectors[rec.id] = item[1]
        else:
            missing.append(rec)

    if missing:
        inputs = [
            build_file_embedding_input(r.filename, r.parent_dir, r.extracted_text, r.keywords)
            for r in missing
        ]
        new_vecs, used_backend = embedder.embed_batch(inputs)
        for rec, vec in zip(missing, new_vecs):
            db.upsert_embedding(rec.id, vec, used_backend)
            vectors[rec.id] = vec

    # 차원 불일치 방지 최종 검증
    dims = {v.shape[0] for v in vectors.values()}
    if len(dims) > 1:
        inputs = [
            build_file_embedding_input(r.filename, r.parent_dir, r.extracted_text, r.keywords)
            for r in records
        ]
        new_vecs, used_backend = embedder.embed_batch(inputs)
        for rec, vec in zip(records, new_vecs):
            db.upsert_embedding(rec.id, vec, used_backend)
            vectors[rec.id] = vec

    return vectors, used_backend


def _build_folder_tree(items: list[PlanItem]) -> dict[str, list[str]]:
    tree: dict[str, list[str]] = {}
    for item in items:
        tree.setdefault(item.target_folder, []).append(item.target_filename)
    return {k: sorted(v) for k, v in sorted(tree.items())}


def _recount_plan(plan: OrganizationPlan) -> OrganizationPlan:
    plan.total_files = len(plan.items)
    plan.recommended_count = sum(1 for i in plan.items if i.status == "recommended")
    plan.review_count = sum(1 for i in plan.items if i.status == "review")
    plan.duplicate_count = sum(1 for i in plan.items if i.status == "duplicate")
    plan.applied_count = sum(1 for i in plan.items if i.status == "applied")
    plan.folder_tree = _build_folder_tree(plan.items)
    return plan


def build_organization_plan(
    source_dir: Path,
    target_root: Path,
    settings: TidySettings,
    db: ProfileDatabase,
    *,
    mode: Literal["existing", "auto_cluster", "hybrid"] = "hybrid",
    threshold: float | None = None,
    organize_versions: bool = True,
) -> tuple[OrganizationPlan, ScanSummary]:
    """실제 파일을 한 개도 건드리지 않고(Dry Run) 전체 정리 계획과 Before/After 미리보기 생성."""
    src_resolved = source_dir.expanduser().resolve()
    dst_resolved = target_root.expanduser().resolve()

    embedder = EmbeddingEngine(settings.ai, settings.safety)
    llm_helper = LocalLLMHelper(settings.ai, settings.safety)

    # 1) 기존 Organized 폴더가 있고 소스와 다르면 기존 폴더 문서도 인덱싱 (Mode A 활용)
    if dst_resolved.exists() and dst_resolved != src_resolved:
        existing_dst_records, _ = scan_directory(dst_resolved, settings, db, recursive=True)
        ensure_embeddings(existing_dst_records, db, embedder)

    # 2) 소스 폴더 스캔
    #    - target_root가 source_dir 하위인 경우 자기참조 제외
    #    - source_dir == target_root인 경우 루트 직하 미정리 파일만 스캔(이미 정리된 하위 폴더 재오염 방지)
    skip_dirs = {dst_resolved} if dst_resolved != src_resolved else set()
    records, scan_summary = scan_directory(
        src_resolved,
        settings,
        db,
        recursive=(dst_resolved != src_resolved),
        skip_dirs=skip_dirs,
    )

    # 3) 임베딩 생성
    vectors, emb_backend = ensure_embeddings(records, db, embedder)
    scan_summary.embedding_backend_used = emb_backend

    # 4) Hybrid Scoring + Feedback + HDBSCAN 군집화 분류
    effective_threshold = settings.auto_threshold if threshold is None else threshold
    decisions = classify_files(
        records=records,
        vectors=vectors,
        settings=settings,
        db=db,
        embedder=embedder,
        llm_helper=llm_helper,
        target_root=dst_resolved if dst_resolved.exists() else None,
        mode=mode,
        threshold=effective_threshold,
    )

    # 5) 중복 파일 및 버전 계보 탐지
    dup_groups = detect_duplicates(records)
    folder_map = {fid: dec.target_folder for fid, dec in decisions.items()}
    version_groups = detect_version_groups(records, vectors, folder_map)

    exact_dup_to_group: dict[str, str] = {}
    for dg in dup_groups:
        if dg.kind == "exact_sha256":
            for m in dg.members:
                if m.role == "exact_duplicate":
                    exact_dup_to_group[m.file_id] = dg.group_id

    version_role_by_file: dict[str, tuple[str, str, str]] = {}
    for vg in version_groups:
        for vm in vg.members:
            version_role_by_file[vm.file_id] = (vg.group_id, vm.status, vg.project_folder)

    # 6) PlanItem 조립 + 표준 파일명 추천 + 대상 경로 충돌 체크
    planned_targets: set[str] = set()
    items: list[PlanItem] = []

    for rec in records:
        dec = decisions[rec.id]
        target_folder = sanitize_relative_folder(dec.target_folder)
        status = dec.status
        mode_source = dec.mode_source
        reason = dec.reason
        dup_gid = exact_dup_to_group.get(rec.id)
        ver_info = version_role_by_file.get(rec.id)
        ver_gid = ver_info[0] if ver_info else None

        if dup_gid:
            target_folder = sanitize_relative_folder(f"{settings.review_folder}/Duplicates")
            status = "duplicate"
            mode_source = "duplicate"
            reason = "SHA-256 완전 동일 중복 파일 — 자동 삭제 없이 Duplicates 폴더로 안전 분리 권장"
        elif organize_versions and ver_info:
            _, v_status, v_project = ver_info
            if v_status in ("initial", "revision"):
                target_folder = sanitize_relative_folder(f"{v_project}/History")
                reason = f"이전 버전({v_status}) — 최신 후보 보존을 위해 History 하위 폴더 분리 권장"
            elif v_status == "exact_duplicate":
                target_folder = sanitize_relative_folder(f"{settings.review_folder}/Duplicates")
                status = "duplicate"
                mode_source = "duplicate"
                reason = "버전 그룹 내 완전 동일 사본 — Duplicates 폴더 분리 권장"

        std_name = recommend_standard_filename(rec, target_folder)
        use_std = bool(settings.enable_filename_standardization and std_name and status != "duplicate")
        target_filename = sanitize_filename(std_name if use_std and std_name else rec.filename)

        candidate_path = dst_resolved / Path(*target_folder.split("/")) / target_filename
        ensure_within_root(candidate_path, dst_resolved)

        conflict_note: str | None = None
        if str(candidate_path) in planned_targets or (candidate_path.exists() and candidate_path.resolve() != Path(rec.path).resolve()):
            conflict_note = "동일 파일명 존재 — 실행 시 덮어쓰기 대신 번호 접미사가 자동 부여됩니다"
        planned_targets.add(str(candidate_path))

        items.append(
            PlanItem(
                item_id=f"item-{uuid.uuid4().hex[:10]}",
                file_id=rec.id,
                filename=rec.filename,
                source_path=rec.path,
                target_folder=target_folder,
                target_filename=target_filename,
                target_path=str(candidate_path),
                recommended_standard_name=std_name,
                use_standard_name=use_std,
                score=dec.score,
                status=status,
                mode_source=mode_source,
                breakdown=dec.breakdown,
                top_candidates=dec.top_candidates,
                cluster_id=dec.cluster_id,
                cluster_label=dec.cluster_label,
                duplicate_group_id=dup_gid,
                version_group_id=ver_gid,
                reason=reason,
                text_preview=rec.text_preview,
                extracted_excerpt=rec.extracted_text[:2000],
                size_bytes=rec.size_bytes,
                modified_at=rec.modified_at,
                sha256=rec.sha256,
                extraction_method=rec.extraction_method,
                keywords=rec.keywords,
                selected=(status == "recommended"),
                manual_override=False,
                conflict_note=conflict_note,
            )
        )

    # 점수 높은 순으로 정렬하되 duplicate/review도 직관적으로 보이게
    items.sort(key=lambda x: (0 if x.status == "recommended" else (1 if x.status == "review" else 2), -x.score))

    plan = OrganizationPlan(
        plan_id=f"plan-{uuid.uuid4().hex[:12]}",
        profile=settings.profile,
        source_dir=str(src_resolved),
        target_root=str(dst_resolved),
        mode=mode,
        threshold=effective_threshold,
        created_at=utc_now_iso(),
        llm_backend_used=llm_helper.resolve_backend(),
        embedding_backend_used=emb_backend,
        items=items,
        duplicate_groups=dup_groups,
        version_groups=version_groups,
    )
    _recount_plan(plan)
    db.save_plan(plan)
    return plan, scan_summary


def update_plan_item_override(
    plan: OrganizationPlan,
    item_id: str,
    db: ProfileDatabase,
    *,
    target_folder: str | None = None,
    use_standard_name: bool | None = None,
    selected: bool | None = None,
    record_user_feedback: bool = True,
) -> OrganizationPlan:
    """사용자가 미리보기에서 항목을 수정하면 즉시 반영하고 피드백 학습 DB에 기록."""
    dst_root = Path(plan.target_root).resolve()
    target_item = next((i for i in plan.items if i.item_id == item_id), None)
    if target_item is None:
        raise KeyError(f"Plan item not found: {item_id}")
    if target_item.status == "applied":
        raise ValueError("이미 정리 완료(applied)된 항목은 수정할 수 없습니다.")

    folder_changed = False
    if target_folder is not None:
        clean_folder = sanitize_relative_folder(target_folder)
        if clean_folder != target_item.target_folder or target_item.status == "review":
            target_item.target_folder = clean_folder
            folder_changed = True
            target_item.manual_override = True
            if target_item.status == "review":
                target_item.status = "recommended"
                target_item.selected = True
            target_item.reason = f"사용자 수동 지정: {clean_folder}"

    if use_standard_name is not None:
        target_item.use_standard_name = bool(use_standard_name and target_item.recommended_standard_name)
        target_item.target_filename = sanitize_filename(
            target_item.recommended_standard_name
            if target_item.use_standard_name and target_item.recommended_standard_name
            else target_item.filename
        )

    if selected is not None:
        target_item.selected = selected

    new_target_path = dst_root / Path(*target_item.target_folder.split("/")) / target_item.target_filename
    ensure_within_root(new_target_path, dst_root)
    target_item.target_path = str(new_target_path)

    # 사용자 수동 분류 피드백 학습 저장
    if folder_changed and record_user_feedback:
        stored_vecs = db.get_embeddings([target_item.file_id])
        vec = stored_vecs[target_item.file_id][1] if target_item.file_id in stored_vecs else None
        db.record_feedback(
            file_id=target_item.file_id,
            filename=target_item.filename,
            keywords=target_item.keywords,
            chosen_folder=target_item.target_folder,
            vector=vec,
        )

    _recount_plan(plan)
    db.save_plan(plan)
    return plan


def bulk_update_plan_items(
    plan: OrganizationPlan,
    db: ProfileDatabase,
    *,
    item_ids: list[str],
    target_folder: str | None = None,
    use_standard_name: bool | None = None,
    selected: bool | None = None,
    record_user_feedback: bool = True,
) -> OrganizationPlan:
    """선택된 여러 파일의 대상 폴더·표준 파일명·선택 여부를 한 번에 변경."""
    id_set = set(item_ids)
    dst_root = Path(plan.target_root).resolve()
    clean_folder = sanitize_relative_folder(target_folder) if target_folder is not None else None
    stored_vecs = db.get_embeddings([i.file_id for i in plan.items if i.item_id in id_set]) if (clean_folder and record_user_feedback) else {}

    for item in plan.items:
        if item.item_id not in id_set or item.status == "applied":
            continue
        if clean_folder is not None and (clean_folder != item.target_folder or item.status == "review"):
            item.target_folder = clean_folder
            item.manual_override = True
            if item.status == "review":
                item.status = "recommended"
                item.selected = True
            item.reason = f"사용자 일괄 지정: {clean_folder}"
            if record_user_feedback:
                vec = stored_vecs[item.file_id][1] if item.file_id in stored_vecs else None
                db.record_feedback(
                    file_id=item.file_id,
                    filename=item.filename,
                    keywords=item.keywords,
                    chosen_folder=item.target_folder,
                    vector=vec,
                )
        if use_standard_name is not None:
            item.use_standard_name = bool(use_standard_name and item.recommended_standard_name)
            item.target_filename = sanitize_filename(
                item.recommended_standard_name
                if item.use_standard_name and item.recommended_standard_name
                else item.filename
            )
        if selected is not None:
            item.selected = selected

        new_target_path = dst_root / Path(*item.target_folder.split("/")) / item.target_filename
        ensure_within_root(new_target_path, dst_root)
        item.target_path = str(new_target_path)

    _recount_plan(plan)
    db.save_plan(plan)
    return plan


def update_plan_threshold(
    plan: OrganizationPlan,
    threshold: float,
    db: ProfileDatabase,
) -> OrganizationPlan:
    """UI 슬라이더로 자동 분류 기준 점수를 조절할 때 즉시 상태/선택 여부 재계산 (수동 지정 항목은 보존)."""
    plan.threshold = max(0.0, min(100.0, threshold))
    for item in plan.items:
        if item.status in ("applied", "duplicate") or item.manual_override:
            continue
        if item.score >= plan.threshold:
            item.status = "recommended"
            item.selected = True
        else:
            item.status = "review"
            item.selected = False
    _recount_plan(plan)
    db.save_plan(plan)
    return plan
