"""재귀 파일 스캐너(BFS), Git 프로젝트 폴더 단위 요약, 대용량 메타데이터 인덱싱 및 안전 필터."""

from __future__ import annotations

from collections import deque
import hashlib
import json
import os
import re
import time
import uuid
from datetime import datetime, timezone
from pathlib import Path

from .config import TidySettings
from .db import ProfileDatabase, utc_now_iso
from .extractors import extract_file_content, extract_keywords
from .models import ExcludedFileInfo, FileRecord, ScanSummary
from .safety import (
    check_dir_exclusion,
    check_file_exclusion,
    has_git_ancestor,
    is_git_repository_dir,
    is_sync_folder,
    normalize_text_nfc,
)

_GIT_REMOTE_URL_RE = re.compile(r"url\s*=\s*(.+)")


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


def compute_fast_large_hash(path: Path, size: int) -> str:
    """200MB 초과 대용량 파일용 고속 부분 해시(앞 64KB + 뒤 64KB + 크기)."""
    hasher = hashlib.sha256()
    hasher.update(f"large:{size}:".encode("utf-8"))
    sample_bytes = 65536
    with path.open("rb") as fh:
        head = fh.read(sample_bytes)
        hasher.update(head)
        if size > sample_bytes:
            fh.seek(max(0, size - sample_bytes))
            hasher.update(fh.read(sample_bytes))
    return hasher.hexdigest()


def _ts_to_iso(ts: float) -> str:
    return datetime.fromtimestamp(ts, tz=timezone.utc).isoformat()


def _sanitize_git_remote_label(raw_url: str) -> str:
    """Git remote URL에서 자격증명(user:token@)을 완전 제거하고 저장소명만 안전하게 추출."""
    cleaned = raw_url.strip()
    if "@" in cleaned:
        cleaned = cleaned.split("@", 1)[-1]
    cleaned = re.sub(r"^https?://", "", cleaned)
    cleaned = cleaned.rstrip("/")
    if cleaned.endswith(".git"):
        cleaned = cleaned[:-4]
    parts = [p for p in re.split(r"[:/]", cleaned) if p]
    return "/".join(parts[-2:]) if len(parts) >= 2 else (parts[-1] if parts else "")


def scan_git_project_folder(
    repo_dir: Path,
    settings: TidySettings,
) -> FileRecord | None:
    """Git 저장소를 개별 소스파일로 풀지 않고 단일 프로젝트 폴더 레코드로 요약 인덱싱(읽기 전용)."""
    try:
        resolved = repo_dir.expanduser().resolve()
        st = resolved.stat()
    except OSError:
        return None

    name = normalize_text_nfc(resolved.name)
    snippets: list[str] = [f"Git Project: {name}"]

    # 1) .git/config 에서 원격 저장소명만 안전 추출 (자격증명 제거)
    git_cfg = resolved / ".git" / "config"
    if git_cfg.is_file():
        try:
            cfg_txt = git_cfg.read_text(encoding="utf-8", errors="ignore")[:4096]
            m = _GIT_REMOTE_URL_RE.search(cfg_txt)
            if m:
                repo_label = _sanitize_git_remote_label(m.group(1))
                if repo_label:
                    snippets.append(f"Repository: {repo_label}")
        except OSError:
            pass

    # 2) README / 패키지 메타데이터에서 프로젝트 설명 추출 (민감 파일은 절대 읽지 않음)
    for readme_name in ("README.md", "README.MD", "README.txt", "README.rst", "README"):
        rp = resolved / readme_name
        if rp.is_file():
            try:
                snippets.append(rp.read_text(encoding="utf-8", errors="ignore")[:3000])
            except OSError:
                pass
            break

    pkg_json = resolved / "package.json"
    if pkg_json.is_file():
        try:
            pkg = json.loads(pkg_json.read_text(encoding="utf-8", errors="ignore")[:8192])
            if isinstance(pkg, dict):
                desc = " ".join(
                    str(pkg.get(k, "")).strip()
                    for k in ("name", "description")
                    if pkg.get(k)
                )
                if desc:
                    snippets.append(f"Package: {desc}")
        except Exception:
            pass

    for meta_file in ("pyproject.toml", "Cargo.toml", "go.mod"):
        mp = resolved / meta_file
        if mp.is_file():
            try:
                head_lines = mp.read_text(encoding="utf-8", errors="ignore").splitlines()[:25]
                snippets.append("\n".join(head_lines)[:1200])
            except OSError:
                pass
            break

    # 3) 최상위 가시 항목 목록 요약
    top_names: list[str] = []
    try:
        for entry in sorted(os.scandir(resolved), key=lambda e: e.name.lower()):
            if entry.name.startswith("."):
                continue
            top_names.append(entry.name + ("/" if entry.is_dir(follow_symlinks=False) else ""))
            if len(top_names) >= 25:
                break
    except OSError:
        pass
    if top_names:
        snippets.append("Top-level: " + ", ".join(top_names))

    full_text = normalize_text_nfc("\n".join(s for s in snippets if s.strip()))[:6000]
    preview = re.sub(r"\s+", " ", full_text).strip()[:280]
    keywords = extract_keywords(full_text, name, top_k=12)
    created_ts = getattr(st, "st_birthtime", None) or st.st_ctime
    proj_hash = hashlib.sha256(f"git-project:{resolved}:{int(st.st_mtime)}".encode("utf-8")).hexdigest()

    return FileRecord(
        id=str(uuid.uuid4()),
        profile=settings.profile,
        path=str(resolved),
        filename=name,
        extension="",
        parent_dir=str(resolved.parent),
        size_bytes=0,
        created_at=_ts_to_iso(created_ts),
        modified_at=_ts_to_iso(st.st_mtime),
        sha256=proj_hash,
        perceptual_hash=None,
        content_hash=None,
        mime_group="git_project",
        extracted_text=full_text,
        text_preview=preview,
        keywords=keywords,
        extraction_method="git_project",
        slide_texts=[],
        metadata={
            "is_git_project": True,
            "repo_name": name,
            "top_items_count": len(top_names),
        },
        is_sensitive=False,
        is_readonly_source=True,
        indexed_at=utc_now_iso(),
    )


def scan_single_file(
    file_path: Path,
    settings: TidySettings,
    *,
    is_readonly: bool = False,
    allow_large_metadata: bool = True,
) -> tuple[FileRecord | None, ExcludedFileInfo | None]:
    """단일 파일에 대해 안전 검사 → SHA-256 → 콘텐츠 추출 수행 (대용량 파일은 메타데이터 고속 인덱싱)."""
    excluded, reason, category = check_file_exclusion(
        file_path,
        settings.safety,
        allow_large_metadata=allow_large_metadata,
    )
    if excluded:
        return None, ExcludedFileInfo(
            path=str(file_path),
            reason=reason,
            category=category or "excluded_dir",
        )

    try:
        st = file_path.stat()
        size_bytes = int(st.st_size)
        is_large = size_bytes > settings.safety.max_file_size_mb * 1024 * 1024
        sha = compute_fast_large_hash(file_path, size_bytes) if is_large else compute_sha256(file_path)
    except OSError as exc:
        return None, ExcludedFileInfo(
            path=str(file_path),
            reason=f"파일 접근 오류: {exc}",
            category="unreadable",
        )

    resolved = file_path.resolve()
    created_ts = getattr(st, "st_birthtime", None) or st.st_ctime

    if is_large:
        # 200MB 초과 대용량 파일(.dmg, 대형 SDK .zip 등)은 본문 파싱을 생략하고 파일명·경로 메타데이터로 인덱싱
        fname = normalize_text_nfc(resolved.name)
        mb = round(size_bytes / (1024 * 1024), 1)
        meta_text = f"{fname} {resolved.parent.name} ({mb} MB)"
        kws = extract_keywords(meta_text, fname, top_k=10)
        ext = resolved.suffix.lower()
        mime_group = "archive" if ext in (".zip", ".tar", ".gz", ".tgz", ".dmg", ".pkg", ".iso") else "other"
        record = FileRecord(
            id=str(uuid.uuid4()),
            profile=settings.profile,
            path=str(resolved),
            filename=fname,
            extension=ext,
            parent_dir=str(resolved.parent),
            size_bytes=size_bytes,
            created_at=_ts_to_iso(created_ts),
            modified_at=_ts_to_iso(st.st_mtime),
            sha256=sha,
            perceptual_hash=None,
            content_hash=None,
            mime_group=mime_group,
            extracted_text=meta_text,
            text_preview=f"Large file ({mb} MB) — metadata indexed",
            keywords=kws,
            extraction_method="large_file_metadata",
            slide_texts=[],
            metadata={"large_file_metadata_only": True, "size_mb": mb},
            is_sensitive=False,
            is_readonly_source=is_readonly,
            indexed_at=utc_now_iso(),
        )
        return record, None

    extracted = extract_file_content(
        file_path,
        ocr_enabled=settings.ai.ocr_enabled,
        ocr_languages=settings.ai.ocr_languages,
    )

    record = FileRecord(
        id=str(uuid.uuid4()),
        profile=settings.profile,
        path=str(resolved),
        filename=normalize_text_nfc(resolved.name),
        extension=resolved.suffix.lower(),
        parent_dir=str(resolved.parent),
        size_bytes=size_bytes,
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
    max_files: int = 10000,
    include_git_projects: bool = False,
) -> tuple[list[FileRecord], ScanSummary]:
    """지정 경로를 BFS로 안전 탐색·추출하고 SQLite에 캐싱.

    - BFS(너비 우선 탐색)로 최상위 파일/폴더부터 우선 수집 (깊은 하위 폴더에 상한이 소모되지 않음)
    - include_git_projects=True(Zero-Move 가상 폴더/RAG): .git 저장소를 풀지 않고 프로젝트 폴더 1건으로 요약 등록
    - include_git_projects=False(물리 이동 Planner): .git 저장소를 이동 보호 대상으로 완전 제외
    """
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

    # root 자체가 .git 저장소인 경우
    if is_git_repository_dir(root):
        if include_git_projects:
            proj = scan_git_project_folder(root, settings)
            if proj is not None:
                db.upsert_file(proj)
                records.append(proj)
        else:
            record_exclusion(
                ExcludedFileInfo(
                    path=str(root),
                    reason="Git 프로젝트 내부 이동 금지 정책",
                    category="git_project",
                )
            )
        duration_ms = int((time.perf_counter() - t0) * 1000)
        return records, ScanSummary(
            profile=settings.profile,
            source_dir=str(root),
            total_scanned=len(records),
            total_indexed=len(records),
            total_excluded=sum(excluded_counts.values()),
            excluded_breakdown=excluded_counts,
            excluded_samples=excluded_samples,
            duration_ms=duration_ms,
        )

    # source_dir 자체의 안전 규칙 검사 (앱 번들, 시스템 경로, node_modules 등)
    root_excl, root_reason, root_cat = check_dir_exclusion(root, settings.safety, skip_hidden=False)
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

    queue: deque[Path] = deque([root])
    while queue and len(records) < max_files:
        current_dir = queue.popleft()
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
            continue

        subdirs_to_enqueue: list[Path] = []
        for entry in entries:
            if len(records) >= max_files:
                break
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

                # Git 저장소는 내부 소스파일을 풀지 않고 프로젝트 폴더 단위로 처리
                if is_git_repository_dir(entry_path):
                    if include_git_projects:
                        resolved_repo = entry_path.resolve()
                        existing_proj = db.get_file_by_path(str(resolved_repo))
                        try:
                            st_repo = resolved_repo.stat()
                            if (
                                existing_proj is not None
                                and existing_proj.mime_group == "git_project"
                                and existing_proj.modified_at == _ts_to_iso(st_repo.st_mtime)
                            ):
                                records.append(existing_proj)
                                total_scanned += 1
                                continue
                        except OSError:
                            pass
                        proj = scan_git_project_folder(resolved_repo, settings)
                        if proj is not None:
                            db.upsert_file(proj)
                            records.append(proj)
                            total_scanned += 1
                    else:
                        record_exclusion(
                            ExcludedFileInfo(
                                path=str(entry_path),
                                reason="Git 프로젝트 내부 이동 금지 정책",
                                category="git_project",
                            )
                        )
                    continue

                is_excl, reason, cat = check_dir_exclusion(
                    entry_path, settings.safety, skip_hidden=True
                )
                if is_excl:
                    record_exclusion(
                        ExcludedFileInfo(
                            path=str(entry_path),
                            reason=reason,
                            category=cat or "excluded_dir",
                        )
                    )
                    continue
                subdirs_to_enqueue.append(entry_path)

            elif entry.is_file(follow_symlinks=settings.safety.follow_symlinks):
                total_scanned += 1
                resolved_file = entry_path.resolve()
                is_file_excl, excl_reason, excl_cat = check_file_exclusion(
                    resolved_file,
                    settings.safety,
                    allow_large_metadata=True,
                )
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
                    allow_large_metadata=True,
                )
                if excl_info is not None:
                    record_exclusion(excl_info)
                elif rec is not None:
                    db.upsert_file(rec)
                    records.append(rec)

        for sd in subdirs_to_enqueue:
            queue.append(sd)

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
