"""재귀 파일 스캐너, SHA-256 해시 계산 및 안전 필터 적용."""

from __future__ import annotations

import hashlib
import os
import time
import uuid
from datetime import datetime, timezone
from pathlib import Path

from .config import TidySettings
from .db import ProfileDatabase, utc_now_iso
from .extractors import extract_file_content
from .models import ExcludedFileInfo, FileRecord, ScanSummary
from .safety import (
    check_dir_exclusion,
    check_file_exclusion,
    has_git_ancestor,
    is_sync_folder,
    normalize_text_nfc,
)


def compute_sha256(path: Path, chunk_size: int = 1024 * 1024) -> str:
    """대용량 파일에도 메모리 안전하게 SHA-256 해시 계산."""
    hasher = hashlib.sha256()
    with path.open("rb") as fh:
        while True:
            chunk = fh.read(chunk_size)
            if not chunk:
                break
            hasher.update(chunk)
    return hasher.hexdigest()


def _ts_to_iso(ts: float) -> str:
    return datetime.fromtimestamp(ts, tz=timezone.utc).isoformat()


def scan_single_file(
    file_path: Path,
    settings: TidySettings,
    *,
    is_readonly: bool = False,
) -> tuple[FileRecord | None, ExcludedFileInfo | None]:
    """단일 파일에 대해 안전 검사 → SHA-256 → 콘텐츠 추출을 수행."""
    excluded, reason, category = check_file_exclusion(file_path, settings.safety)
    if excluded:
        return None, ExcludedFileInfo(
            path=str(file_path),
            reason=reason,
            category=category or "excluded_dir",
        )

    try:
        st = file_path.stat()
        sha = compute_sha256(file_path)
    except OSError as exc:
        return None, ExcludedFileInfo(
            path=str(file_path),
            reason=f"파일 접근 오류: {exc}",
            category="unreadable",
        )

    extracted = extract_file_content(
        file_path,
        ocr_enabled=settings.ai.ocr_enabled,
        ocr_languages=settings.ai.ocr_languages,
    )

    resolved = file_path.resolve()
    created_ts = getattr(st, "st_birthtime", None) or st.st_ctime
    record = FileRecord(
        id=str(uuid.uuid4()),
        profile=settings.profile,
        path=str(resolved),
        filename=normalize_text_nfc(resolved.name),
        extension=resolved.suffix.lower(),
        parent_dir=str(resolved.parent),
        size_bytes=int(st.st_size),
        created_at=_ts_to_iso(created_ts),
        modified_at=_ts_to_iso(st.st_mtime),
        sha256=sha,
        perceptual_hash=extracted.perceptual_hash,
        content_hash=extracted.content_hash,
        mime_group=extracted.mime_group,
        extracted_text=extracted.text,
        text_preview=extracted.preview,
        keywords=extracted.keywords,
        extraction_method=extracted.method,
        slide_texts=extracted.slide_texts,
        metadata=extracted.metadata,
        is_sensitive=False,
        is_readonly_source=is_readonly,
        indexed_at=utc_now_iso(),
    )
    return record, None


def scan_directory(
    source_dir: Path,
    settings: TidySettings,
    db: ProfileDatabase,
    *,
    recursive: bool = True,
    skip_dirs: set[Path] | None = None,
    max_files: int = 2000,
) -> tuple[list[FileRecord], ScanSummary]:
    """지정 경로를 안전하게 탐색·추출하고 SQLite에 캐싱 (변경 없는 파일은 SHA/mtime 캐시 재활용)."""
    t0 = time.perf_counter()
    root = source_dir.expanduser().resolve()
    if not root.exists() or not root.is_dir():
        raise FileNotFoundError(f"대상 폴더가 존재하지 않거나 디렉토리가 아닙니다: {root}")

    resolved_skip = {p.resolve() for p in (skip_dirs or set())}
    readonly_sync = settings.safety.protect_sync_folders and is_sync_folder(root)

    records: list[FileRecord] = []
    excluded_counts: dict[str, int] = {}
    excluded_samples: list[ExcludedFileInfo] = []
    total_scanned = 0

    def record_exclusion(info: ExcludedFileInfo) -> None:
        excluded_counts[info.category] = excluded_counts.get(info.category, 0) + 1
        if len(excluded_samples) < 50:
            excluded_samples.append(info)

    # source_dir 자체의 안전 규칙 검사 (Git 내부, 앱 번들, 시스템 경로, node_modules 등)
    root_excl, root_reason, root_cat = check_dir_exclusion(root, settings.safety)
    if root_excl:
        record_exclusion(
            ExcludedFileInfo(
                path=str(root),
                reason=root_reason,
                category=root_cat or "excluded_dir",
            )
        )
        duration_ms = int((time.perf_counter() - t0) * 1000)
        return [], ScanSummary(
            profile=settings.profile,
            source_dir=str(root),
            total_scanned=0,
            total_indexed=0,
            total_excluded=sum(excluded_counts.values()),
            excluded_breakdown=excluded_counts,
            excluded_samples=excluded_samples,
            duration_ms=duration_ms,
        )
    if settings.safety.protect_git_repos and has_git_ancestor(root):
        record_exclusion(
            ExcludedFileInfo(
                path=str(root),
                reason="Git 프로젝트 내부 경로는 안전 정책에 의해 스캔·이동이 금지됩니다",
                category="git_project",
            )
        )
        duration_ms = int((time.perf_counter() - t0) * 1000)
        return [], ScanSummary(
            profile=settings.profile,
            source_dir=str(root),
            total_scanned=0,
            total_indexed=0,
            total_excluded=sum(excluded_counts.values()),
            excluded_breakdown=excluded_counts,
            excluded_samples=excluded_samples,
            duration_ms=duration_ms,
        )

    def _walk(current_dir: Path) -> None:
        nonlocal total_scanned
        try:
            entries = sorted(os.scandir(current_dir), key=lambda e: e.name.lower())
        except OSError as exc:
            record_exclusion(
                ExcludedFileInfo(
                    path=str(current_dir),
                    reason=f"디렉토리 열기 실패: {exc}",
                    category="unreadable",
                )
            )
            return

        for entry in entries:
            if len(records) >= max_files:
                return
            entry_path = Path(entry.path)
            if entry.is_symlink() and not settings.safety.follow_symlinks:
                record_exclusion(
                    ExcludedFileInfo(
                        path=str(entry_path),
                        reason="심볼릭 링크 제외 정책",
                        category="symlink",
                    )
                )
                continue

            if entry.is_dir(follow_symlinks=settings.safety.follow_symlinks):
                if not recursive:
                    continue
                if entry_path.resolve() in resolved_skip:
                    continue
                is_excl, reason, cat = check_dir_exclusion(entry_path, settings.safety)
                if is_excl:
                    record_exclusion(
                        ExcludedFileInfo(
                            path=str(entry_path),
                            reason=reason,
                            category=cat or "excluded_dir",
                        )
                    )
                    continue
                _walk(entry_path)
            elif entry.is_file(follow_symlinks=settings.safety.follow_symlinks):
                total_scanned += 1
                resolved_file = entry_path.resolve()
                # DB 캐시 히트 체크 전에 반드시 최신 안전 정책(민감파일/크기/제외)을 우선 검사!
                is_file_excl, excl_reason, excl_cat = check_file_exclusion(resolved_file, settings.safety)
                if is_file_excl:
                    record_exclusion(
                        ExcludedFileInfo(
                            path=str(resolved_file),
                            reason=excl_reason,
                            category=excl_cat or "excluded_dir",
                        )
                    )
                    continue

                # 캐시 히트 검사 (경로 + 크기 + 수정시간 동일하면 재추출 생략)
                existing = db.get_file_by_path(str(resolved_file))
                if existing is not None:
                    try:
                        st = resolved_file.stat()
                        if (
                            existing.size_bytes == int(st.st_size)
                            and existing.modified_at == _ts_to_iso(st.st_mtime)
                        ):
                            records.append(existing)
                            continue
                    except OSError:
                        pass

                rec, excl_info = scan_single_file(
                    resolved_file,
                    settings,
                    is_readonly=readonly_sync,
                )
                if excl_info is not None:
                    record_exclusion(excl_info)
                elif rec is not None:
                    db.upsert_file(rec)
                    records.append(rec)

    _walk(root)
    db.prune_missing_files(str(root))

    duration_ms = int((time.perf_counter() - t0) * 1000)
    summary = ScanSummary(
        profile=settings.profile,
        source_dir=str(root),
        total_scanned=total_scanned,
        total_indexed=len(records),
        total_excluded=sum(excluded_counts.values()),
        excluded_breakdown=excluded_counts,
        excluded_samples=excluded_samples,
        duration_ms=duration_ms,
    )
    return records, summary
