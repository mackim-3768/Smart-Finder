"""안전 파일 이동 엔진 — 덮어쓰기 금지, SHA-256 전후 무결성 검증, DB 원자성, 배치 단위 전체 Undo."""

from __future__ import annotations

import os
import shutil
import uuid
from pathlib import Path

from .config import TidySettings
from .db import ProfileDatabase, utc_now_iso
from .models import BatchRecord, OperationRecord, OrganizationPlan
from .safety import (
    ensure_within_root,
    has_git_ancestor,
    is_sync_folder,
    is_system_path,
    sanitize_filename,
)
from .scanner import compute_sha256


def _path_occupied(path: Path) -> bool:
    """깨진 심볼릭 링크(broken symlink)까지 포함하여 경로 점유 여부 확인."""
    return os.path.lexists(str(path))


def _resolve_non_colliding_path(target_path: Path) -> Path:
    """파일 덮어쓰기 절대 금지: 동일 파일명(심볼릭 링크 포함)이 이미 있으면 `_1`, `_2` 접미사 부여."""
    if not _path_occupied(target_path):
        return target_path
    stem = target_path.stem
    suffix = target_path.suffix
    parent = target_path.parent
    counter = 1
    while True:
        candidate = parent / f"{stem}_{counter}{suffix}"
        if not _path_occupied(candidate):
            return candidate
        counter += 1


def _mkdir_tracking(directory: Path, created_dirs: list[str]) -> None:
    """Undo 시 새로 만든 빈 폴더만 정리할 수 있도록 신규 생성 디렉토리를 기록."""
    missing_chain: list[Path] = []
    cur = directory
    while not cur.exists():
        missing_chain.append(cur)
        parent = cur.parent
        if parent == cur:
            break
        cur = parent
    for d in reversed(missing_chain):
        d.mkdir(exist_ok=True)
        s = str(d)
        if s not in created_dirs:
            created_dirs.append(s)


def _validate_target_root_safety(
    target_root: Path,
    settings: TidySettings,
    *,
    allow_sync_write: bool = False,
) -> None:
    if is_system_path(target_root):
        raise PermissionError(f"OS 시스템 폴더에는 파일을 정리할 수 없습니다: {target_root}")
    if settings.safety.protect_git_repos and has_git_ancestor(target_root):
        raise PermissionError(f"Git 프로젝트 내부에는 파일을 이동할 수 없습니다: {target_root}")
    if settings.safety.protect_sync_folders and is_sync_folder(target_root) and not allow_sync_write:
        raise PermissionError(
            "동기화 폴더(OneDrive/Google Drive/Dropbox/iCloud)는 기본 읽기 전용입니다. "
            "설정을 해제하거나 명시적으로 허용해야 대상 폴더로 사용할 수 있습니다."
        )


def _recompute_plan_tree_and_counts(plan: OrganizationPlan) -> None:
    plan.applied_count = sum(1 for i in plan.items if i.status == "applied")
    plan.recommended_count = sum(1 for i in plan.items if i.status == "recommended")
    plan.review_count = sum(1 for i in plan.items if i.status == "review")
    plan.duplicate_count = sum(1 for i in plan.items if i.status == "duplicate")
    tree: dict[str, list[str]] = {}
    for it in plan.items:
        tree.setdefault(it.target_folder, []).append(it.target_filename)
    plan.folder_tree = {k: sorted(v) for k, v in sorted(tree.items())}


def apply_plan(
    plan: OrganizationPlan,
    settings: TidySettings,
    db: ProfileDatabase,
    *,
    item_ids: list[str] | None = None,
    allow_sync_write: bool = False,
) -> tuple[BatchRecord, OrganizationPlan]:
    """승인된 계획 항목들을 무결성 검증 및 DB 원자적 보상 롤백과 함께 실제 이동하고 배치 이력 저장."""
    target_root = Path(plan.target_root).resolve()
    source_root = Path(plan.source_dir).resolve()

    if settings.safety.protect_sync_folders and is_sync_folder(source_root) and not allow_sync_write:
        raise PermissionError(
            "동기화 폴더(OneDrive/Google Drive/Dropbox/iCloud)는 기본 읽기 전용입니다. "
            "설정을 해제하거나 명시적으로 허용해야 이동할 수 있습니다."
        )
    _validate_target_root_safety(target_root, settings, allow_sync_write=allow_sync_write)

    batch_id = f"batch-{uuid.uuid4().hex[:12]}"
    created_dirs: list[str] = []
    operations: list[OperationRecord] = []
    moved_count = 0
    failed_count = 0

    selected_set = set(item_ids) if item_ids is not None else None

    for item in plan.items:
        if item.status == "applied":
            continue
        if selected_set is not None:
            if item.item_id not in selected_set:
                continue
        elif not item.selected:
            continue

        src = Path(item.source_path)
        op_id = f"op-{uuid.uuid4().hex[:10]}"

        if not src.exists():
            failed_count += 1
            operations.append(
                OperationRecord(
                    op_id=op_id,
                    batch_id=batch_id,
                    file_id=item.file_id,
                    source_path=str(src),
                    target_path=item.target_path,
                    sha256_before="",
                    sha256_after="",
                    verified=False,
                    status="failed",
                    error="원본 파일이 존재하지 않습니다",
                    created_at=utc_now_iso(),
                )
            )
            continue

        if is_system_path(src) or (settings.safety.protect_git_repos and has_git_ancestor(src)):
            failed_count += 1
            operations.append(
                OperationRecord(
                    op_id=op_id,
                    batch_id=batch_id,
                    file_id=item.file_id,
                    source_path=str(src),
                    target_path=item.target_path,
                    sha256_before="",
                    sha256_after="",
                    verified=False,
                    status="failed",
                    error="안전 정책(시스템 경로 또는 Git 프로젝트 내부)으로 이동이 차단되었습니다",
                    created_at=utc_now_iso(),
                )
            )
            continue

        moved_on_disk = False
        final_target: Path | None = None
        try:
            desired_target = Path(item.target_path)
            ensure_within_root(desired_target.parent, target_root)

            if not desired_target.is_symlink() and desired_target.exists() and os.path.samefile(src, desired_target):
                item.status = "applied"
                item.selected = False
                continue

            sha_before = compute_sha256(src)
            _mkdir_tracking(desired_target.parent, created_dirs)
            final_target = _resolve_non_colliding_path(desired_target)
            ensure_within_root(final_target, target_root)

            shutil.move(str(src), str(final_target))
            moved_on_disk = True

            sha_after = compute_sha256(final_target)
            if sha_before != sha_after:
                shutil.move(str(final_target), str(src))
                moved_on_disk = False
                raise RuntimeError("이동 후 SHA-256 무결성 검증 실패로 원복됨")

            # DB 갱신 실패 시 파일시스템까지 즉시 보상 롤백하여 고아 파일 원천 차단!
            db.update_file_path(item.file_id, str(final_target))

            item.target_path = str(final_target)
            item.target_filename = final_target.name
            item.status = "applied"
            item.selected = False
            moved_count += 1

            operations.append(
                OperationRecord(
                    op_id=op_id,
                    batch_id=batch_id,
                    file_id=item.file_id,
                    source_path=str(src),
                    target_path=str(final_target),
                    sha256_before=sha_before,
                    sha256_after=sha_after,
                    verified=True,
                    status="moved",
                    created_at=utc_now_iso(),
                )
            )
        except Exception as exc:
            if moved_on_disk and final_target is not None and final_target.exists() and not _path_occupied(src):
                try:
                    shutil.move(str(final_target), str(src))
                except Exception:
                    pass
            failed_count += 1
            operations.append(
                OperationRecord(
                    op_id=op_id,
                    batch_id=batch_id,
                    file_id=item.file_id,
                    source_path=str(src),
                    target_path=item.target_path,
                    sha256_before="",
                    sha256_after="",
                    verified=False,
                    status="failed",
                    error=str(exc),
                    created_at=utc_now_iso(),
                )
            )

    batch_status = "applied" if failed_count == 0 else "partial"
    batch = BatchRecord(
        batch_id=batch_id,
        plan_id=plan.plan_id,
        profile=plan.profile,
        source_dir=plan.source_dir,
        target_root=plan.target_root,
        status=batch_status,
        moved_count=moved_count,
        failed_count=failed_count,
        created_at=utc_now_iso(),
        operations=operations,
    )
    # 실제 작업이 1건 이상 발생한 경우에만 배치 이력 저장 (0건 빈 배치 누적 방지)
    if operations:
        db.save_batch(batch, created_dirs=created_dirs)

    _recompute_plan_tree_and_counts(plan)
    db.save_plan(plan)
    return batch, plan


def move_single_file_as_batch(
    file_id: str,
    source_path: Path,
    target_root: Path,
    target_folder: str,
    target_filename: str,
    settings: TidySettings,
    db: ProfileDatabase,
    *,
    allow_sync_write: bool = False,
) -> BatchRecord:
    """실시간 감시(Watcher) 승인 등 단일 파일 이동도 동일하게 안전 검사 + 무결성 검증 + Undo 배치 기록."""
    src = source_path.expanduser().resolve()
    root = target_root.expanduser().resolve()
    if not src.exists():
        raise FileNotFoundError(f"원본 파일이 존재하지 않습니다: {src}")
    if is_system_path(src) or (settings.safety.protect_git_repos and has_git_ancestor(src)):
        raise PermissionError("안전 정책으로 인해 이동할 수 없는 경로입니다.")
    if settings.safety.protect_sync_folders and is_sync_folder(src.parent) and not allow_sync_write:
        raise PermissionError("동기화 폴더 원본은 기본 읽기 전용입니다.")
    _validate_target_root_safety(root, settings, allow_sync_write=allow_sync_write)

    desired = root / Path(*target_folder.split("/")) / sanitize_filename(target_filename)
    ensure_within_root(desired.parent, root)

    # 동일 경로 이동 시도 시 강제 개명 방지
    if not desired.is_symlink() and desired.exists() and os.path.samefile(src, desired):
        return BatchRecord(
            batch_id=f"batch-{uuid.uuid4().hex[:12]}",
            plan_id=None,
            profile=settings.profile,
            source_dir=str(src.parent),
            target_root=str(root),
            status="applied",
            moved_count=0,
            failed_count=0,
            created_at=utc_now_iso(),
            operations=[],
        )

    created_dirs: list[str] = []
    sha_before = compute_sha256(src)
    _mkdir_tracking(desired.parent, created_dirs)
    final_target = _resolve_non_colliding_path(desired)
    ensure_within_root(final_target, root)
    shutil.move(str(src), str(final_target))
    try:
        sha_after = compute_sha256(final_target)
        if sha_before != sha_after:
            raise RuntimeError("이동 후 SHA-256 무결성 검증 실패로 원복됨")
        db.update_file_path(file_id, str(final_target))
    except Exception:
        if final_target.exists() and not _path_occupied(src):
            shutil.move(str(final_target), str(src))
        raise

    batch_id = f"batch-{uuid.uuid4().hex[:12]}"
    op = OperationRecord(
        op_id=f"op-{uuid.uuid4().hex[:10]}",
        batch_id=batch_id,
        file_id=file_id,
        source_path=str(src),
        target_path=str(final_target),
        sha256_before=sha_before,
        sha256_after=sha_after,
        verified=True,
        status="moved",
        created_at=utc_now_iso(),
    )
    batch = BatchRecord(
        batch_id=batch_id,
        plan_id=None,
        profile=settings.profile,
        source_dir=str(src.parent),
        target_root=str(root),
        status="applied",
        moved_count=1,
        failed_count=0,
        created_at=utc_now_iso(),
        operations=[op],
    )
    db.save_batch(batch, created_dirs=created_dirs)
    return batch


def rollback_batch(batch_id: str, db: ProfileDatabase) -> BatchRecord:
    """배치 단위로 이동했던 모든 파일을 원래 경로로 무결성 검증과 함께 완전 원상복구."""
    batch, created_dirs = db.get_batch_with_dirs(batch_id)
    if batch is None:
        raise KeyError(f"작업을 찾을 수 없습니다: {batch_id}")
    if batch.status == "rolled_back":
        return batch

    errors = 0
    for op in reversed(batch.operations):
        if op.status != "moved":
            continue
        dst = Path(op.target_path)
        orig = Path(op.source_path)

        if not dst.exists():
            op.error = "복구 대상 파일이 현재 위치에 존재하지 않습니다"
            errors += 1
            continue
        if _path_occupied(orig):
            op.error = "원래 위치에 다른 파일(또는 링크)이 이미 존재하여 덮어쓰기를 방지했습니다"
            errors += 1
            continue

        try:
            orig.parent.mkdir(parents=True, exist_ok=True)
            shutil.move(str(dst), str(orig))
            sha_restored = compute_sha256(orig)
            if op.sha256_before and sha_restored != op.sha256_before:
                op.error = "복원 후 SHA-256 해시 불일치 경고"
            op.status = "undone"
            db.update_file_path(op.file_id, str(orig))
        except Exception as exc:
            op.error = str(exc)
            errors += 1

    # 배치 실행 시 새로 만들었던 디렉토리 중 비어 있는 디렉토리만 깊은 경로 순으로 정리
    for dir_str in sorted(created_dirs, key=len, reverse=True):
        d = Path(dir_str)
        try:
            if d.exists() and d.is_dir() and not any(d.iterdir()):
                d.rmdir()
        except OSError:
            pass

    batch.status = "rolled_back" if errors == 0 else "partial"
    batch.rolled_back_at = utc_now_iso()
    db.save_batch(batch, created_dirs=created_dirs)

    # 연결된 Plan 상태 및 원래 target_filename / target_path / folder_tree 복원
    if batch.plan_id:
        plan = db.get_plan(batch.plan_id)
        if plan:
            dst_root = Path(plan.target_root).resolve()
            undone_file_ids = {op.file_id for op in batch.operations if op.status == "undone"}
            for item in plan.items:
                if item.file_id in undone_file_ids:
                    item.status = "duplicate" if item.duplicate_group_id else (
                        "recommended" if (item.manual_override or item.score >= plan.threshold) else "review"
                    )
                    item.selected = (item.status == "recommended")
                    desired_name = sanitize_filename(
                        item.recommended_standard_name
                        if item.use_standard_name and item.recommended_standard_name
                        else item.filename
                    )
                    item.target_filename = desired_name
                    item.target_path = str(dst_root / Path(*item.target_folder.split("/")) / desired_name)
            _recompute_plan_tree_and_counts(plan)
            db.save_plan(plan)

    return batch
