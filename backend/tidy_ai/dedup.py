"""중복 파일 탐지 (SHA-256 / 정규화 텍스트 / dHash 유사 이미지) 및 문서 버전 계보 분석."""

from __future__ import annotations

import re
import uuid
from difflib import SequenceMatcher
from pathlib import Path

import numpy as np

from .embeddings import cosine_similarity
from .extractors import hamming_distance_hex
from .models import (
    DuplicateGroup,
    DuplicateMember,
    FileRecord,
    VersionGroup,
    VersionMember,
)
from .safety import normalize_text_nfc

VERSION_STRIP_PATTERNS: tuple[re.Pattern[str], ...] = (
    re.compile(r"\s*\(\d+\)\s*$"),
    re.compile(r"(?:^|[_\-\s.])(?:v|ver|rev)(\d+(?:\.\d+)?)\b", re.IGNORECASE),
    re.compile(r"[_\-\s.]+r(\d+(?:\.\d+)?)$", re.IGNORECASE),
    re.compile(r"[_\-\s.]*(?:최종|진짜최종|final|draft|수정본|복사본|사본|copy|new|old)\b", re.IGNORECASE),
    re.compile(r"^\d{6,8}[_\-\s.]+"),
    re.compile(r"[_\-\s.]+\d{6,8}$"),
)

VERSION_NUM_RE = re.compile(r"(?:^|[_\-\s.])(?:v|ver|rev)(\d+)(?:\.(\d+))?", re.IGNORECASE)
COPY_SUFFIX_RE = re.compile(r"\(\d+\)\s*$")


def extract_base_title(filename: str) -> str:
    """파일명에서 버전·복사본·최종 접미사를 제거한 기본 문서 제목."""
    stem = normalize_text_nfc(Path(filename).stem)
    prev = None
    cur = stem
    while cur != prev:
        prev = cur
        for pat in VERSION_STRIP_PATTERNS:
            cur = pat.sub("", cur).strip(" _-.")
    cur = re.sub(r"[_\-\s]+", " ", cur).strip()
    return cur or stem


def extract_version_sort_key(record: FileRecord) -> tuple[int, int, str]:
    """버전 번호가 있으면 우선하고, 그다음 수정 시간을 기준으로 순서 추정."""
    stem = normalize_text_nfc(Path(record.filename).stem)
    m = VERSION_NUM_RE.search(stem)
    if m:
        major = int(m.group(1))
        minor = int(m.group(2) or 0)
        return (major, minor, record.modified_at)
    if "진짜최종" in stem:
        return (99, 1, record.modified_at)
    if "최종" in stem or "final" in stem.lower():
        return (98, 0, record.modified_at)
    return (0, 0, record.modified_at)


def compute_slide_diff_summary(prev_slides: list[str], curr_slides: list[str]) -> str | None:
    """PPTX 두 버전 간 슬라이드 변경 요약 (기획서 8장 슬라이드별 Diff)."""
    if not prev_slides or not curr_slides:
        return None
    added = max(0, len(curr_slides) - len(prev_slides))
    removed = max(0, len(prev_slides) - len(curr_slides))
    changed = 0
    for s_old, s_new in zip(prev_slides, curr_slides):
        ratio = SequenceMatcher(None, s_old, s_new).ratio()
        if ratio < 0.96:
            changed += 1
    if added == 0 and removed == 0 and changed == 0:
        return f"슬라이드 {len(curr_slides)}장 동일"
    parts = [f"총 {len(curr_slides)}장"]
    if changed:
        parts.append(f"수정 {changed}장")
    if added:
        parts.append(f"추가 +{added}장")
    if removed:
        parts.append(f"삭제 -{removed}장")
    return " · ".join(parts)


def detect_duplicates(records: list[FileRecord]) -> list[DuplicateGroup]:
    """SHA-256 완전 중복, 정규화 텍스트 동일 후보, Perceptual Hash 유사 이미지 탐지."""
    groups: list[DuplicateGroup] = []
    seen_exact_ids: set[str] = set()

    # 1) SHA-256 완전 동일 파일
    by_sha: dict[str, list[FileRecord]] = {}
    for rec in records:
        if rec.size_bytes > 0:
            by_sha.setdefault(rec.sha256, []).append(rec)

    for sha, members in by_sha.items():
        if len(members) < 2:
            continue
        # 가장 깔끔한 파일명(복사본 접미사 없는 것) + 오래된/원본 우선
        members_sorted = sorted(
            members,
            key=lambda r: (bool(COPY_SUFFIX_RE.search(Path(r.filename).stem)), len(r.filename), r.modified_at),
        )
        dup_members: list[DuplicateMember] = []
        for idx, rec in enumerate(members_sorted):
            # primary는 유지해야 하므로 중복본(idx > 0)만 seen_exact_ids에 등록
            # (그래야 primary와 내용이 같은 다른 파일의 normalized_text/perceptual 중복이 누락되지 않음)
            if idx > 0:
                seen_exact_ids.add(rec.id)
            dup_members.append(
                DuplicateMember(
                    file_id=rec.id,
                    filename=rec.filename,
                    path=rec.path,
                    size_bytes=rec.size_bytes,
                    modified_at=rec.modified_at,
                    sha256=rec.sha256,
                    similarity=100.0,
                    role="primary" if idx == 0 else "exact_duplicate",
                )
            )
        reclaimable = sum(m.size_bytes for m in dup_members[1:])
        groups.append(
            DuplicateGroup(
                group_id=f"dup-sha-{sha[:10]}",
                kind="exact_sha256",
                label=f"{members_sorted[0].filename} (완전 동일 {len(members_sorted)}개)",
                members=dup_members,
                reclaimable_bytes=reclaimable,
                recommended_action="원본 1개 유지, 나머지 동일 파일은 Duplicates 폴더로 안전 분리 (자동 삭제 금지)",
            )
        )

    # 2) 정규화 텍스트 동일 (서식/파일명 변경 후보, SHA-256은 다름)
    by_content: dict[str, list[FileRecord]] = {}
    for rec in records:
        if rec.content_hash and rec.id not in seen_exact_ids:
            by_content.setdefault(rec.content_hash, []).append(rec)

    for chash, members in by_content.items():
        if len(members) < 2:
            continue
        members_sorted = sorted(members, key=lambda r: r.modified_at, reverse=True)
        dup_members = [
            DuplicateMember(
                file_id=rec.id,
                filename=rec.filename,
                path=rec.path,
                size_bytes=rec.size_bytes,
                modified_at=rec.modified_at,
                sha256=rec.sha256,
                similarity=99.0,
                role="primary" if idx == 0 else "content_duplicate",
            )
            for idx, rec in enumerate(members_sorted)
        ]
        groups.append(
            DuplicateGroup(
                group_id=f"dup-txt-{chash[:10]}",
                kind="normalized_text",
                label=f"{members_sorted[0].filename} (내용 동일·서식 상이 {len(members_sorted)}개)",
                members=dup_members,
                reclaimable_bytes=sum(m.size_bytes for m in dup_members[1:]),
                recommended_action="최신 수정본을 확인 후 이전 사본은 Review/Duplicates로 검토",
            )
        )

    # 3) Perceptual Hash (dHash) 유사 이미지 탐지
    images = [r for r in records if r.perceptual_hash and r.id not in seen_exact_ids]
    visited_img: set[str] = set()
    for i, img_a in enumerate(images):
        if img_a.id in visited_img:
            continue
        cluster = [img_a]
        for img_b in images[i + 1 :]:
            if img_b.id in visited_img:
                continue
            dist = hamming_distance_hex(img_a.perceptual_hash, img_b.perceptual_hash)
            if dist <= 6:
                cluster.append(img_b)
        if len(cluster) >= 2:
            for c in cluster:
                visited_img.add(c.id)
            cluster.sort(key=lambda r: r.size_bytes, reverse=True)
            dup_members = [
                DuplicateMember(
                    file_id=rec.id,
                    filename=rec.filename,
                    path=rec.path,
                    size_bytes=rec.size_bytes,
                    modified_at=rec.modified_at,
                    sha256=rec.sha256,
                    similarity=round((1.0 - hamming_distance_hex(cluster[0].perceptual_hash, rec.perceptual_hash) / 64.0) * 100.0, 1),
                    role="primary" if idx == 0 else "similar_image",
                )
                for idx, rec in enumerate(cluster)
            ]
            groups.append(
                DuplicateGroup(
                    group_id=f"dup-img-{uuid.uuid4().hex[:8]}",
                    kind="perceptual_image",
                    label=f"{cluster[0].filename} (유사 이미지 {len(cluster)}장)",
                    members=dup_members,
                    reclaimable_bytes=sum(m.size_bytes for m in dup_members[1:]),
                    recommended_action="고해상도 원본 유지, 유사 이미지는 Review에서 비교 후 정리",
                )
            )

    return groups


def detect_version_groups(
    records: list[FileRecord],
    vectors: dict[str, np.ndarray],
    folder_map: dict[str, str],
) -> list[VersionGroup]:
    """수정본/파생 문서 계보 탐지 (예: Portal_개선안 -> rev2 -> rev3 -> rev3(1) -> v4)."""
    # 동일 확장자 버킷 내에서만 비교하여 대용량(수백~수천 파일)에서도 O(N) 수준으로 빠르게 동작
    doc_records = [r for r in records if r.mime_group in ("presentation", "document", "spreadsheet", "text")]
    by_ext: dict[str, list[FileRecord]] = {}
    for r in doc_records:
        by_ext.setdefault(r.extension, []).append(r)

    used: set[str] = set()
    groups: list[VersionGroup] = []

    for ext_records in by_ext.values():
        if len(ext_records) < 2:
            continue
        # 확장자당 최대 250개(최신순)로 비교 상한을 두어 초대형 폴더에서도 지연 방지
        scoped = sorted(ext_records, key=lambda r: r.modified_at, reverse=True)[:250]
        base_titles = {r.id: extract_base_title(r.filename) for r in scoped}

        for i, rec_a in enumerate(scoped):
            if rec_a.id in used:
                continue
            base_a = base_titles[rec_a.id]
            base_a_low = base_a.lower()
            family = [rec_a]
            for rec_b in scoped[i + 1 :]:
                if rec_b.id in used:
                    continue
                base_b = base_titles[rec_b.id]
                base_b_low = base_b.lower()
                # 빠른 사전 필터: 길이 차이가 너무 크면 SequenceMatcher 생략
                if abs(len(base_a_low) - len(base_b_low)) > max(12, min(len(base_a_low), len(base_b_low))):
                    title_ratio = 0.0
                else:
                    title_ratio = SequenceMatcher(None, base_a_low, base_b_low).ratio()
                vec_sim = (
                    cosine_similarity(vectors[rec_a.id], vectors[rec_b.id])
                    if (title_ratio >= 0.45 and rec_a.id in vectors and rec_b.id in vectors)
                    else 0.0
                )

                same_family = (
                    title_ratio >= 0.78
                    or (title_ratio >= 0.55 and vec_sim >= 0.68)
                )
                if same_family:
                    family.append(rec_b)

            if len(family) < 2:
                continue

            unique_hashes = {r.sha256 for r in family}
            if len(unique_hashes) == 1:
                continue

            for m in family:
                used.add(m.id)

            family.sort(key=extract_version_sort_key)

            canonical_by_sha: dict[str, FileRecord] = {}
            for rec in family:
                prev_c = canonical_by_sha.get(rec.sha256)
                if prev_c is None:
                    canonical_by_sha[rec.sha256] = rec
                else:
                    prev_is_copy = bool(COPY_SUFFIX_RE.search(Path(prev_c.filename).stem))
                    curr_is_copy = bool(COPY_SUFFIX_RE.search(Path(rec.filename).stem))
                    if prev_is_copy and not curr_is_copy:
                        canonical_by_sha[rec.sha256] = rec

            canonical_ids = {r.id for r in canonical_by_sha.values()}
            canonical_ordered = [r for r in family if r.id in canonical_ids]
            latest = canonical_ordered[-1]
            latest_vec = vectors.get(latest.id)

            version_members: list[VersionMember] = []
            dup_count = 0
            history_count = 0
            first_canonical_seen = False

            for idx, rec in enumerate(family):
                stem = normalize_text_nfc(Path(rec.filename).stem)
                m_ver = VERSION_NUM_RE.search(stem)
                ver_label = m_ver.group(0).strip(" _-.") if m_ver else (
                    "최초" if idx == 0 else f"v{idx + 1}"
                )

                is_exact_dup = rec.id not in canonical_ids

                if rec.id == latest.id:
                    status = "latest_candidate"
                elif is_exact_dup:
                    status = "exact_duplicate"
                    dup_count += 1
                elif not first_canonical_seen:
                    status = "initial"
                    first_canonical_seen = True
                    history_count += 1
                else:
                    status = "revision"
                    history_count += 1

                sim_latest = 100.0
                if latest_vec is not None and rec.id in vectors and rec.id != latest.id:
                    sim_latest = round(max(0.0, cosine_similarity(vectors[rec.id], latest_vec)) * 100.0, 1)

                slide_diff = None
                if idx > 0 and rec.extension == ".pptx":
                    slide_diff = compute_slide_diff_summary(family[idx - 1].slide_texts, rec.slide_texts)

                version_members.append(
                    VersionMember(
                        file_id=rec.id,
                        filename=rec.filename,
                        path=rec.path,
                        modified_at=rec.modified_at,
                        size_bytes=rec.size_bytes,
                        sha256=rec.sha256,
                        version_label=ver_label,
                        status=status,
                        similarity_to_latest=sim_latest,
                        slide_diff_summary=slide_diff,
                    )
                )

            groups.append(
                VersionGroup(
                    group_id=f"ver-{uuid.uuid4().hex[:8]}",
                    base_title=base_a,
                    project_folder=folder_map.get(latest.id, "99. Review"),
                    members=version_members,
                    recommended_split={
                        "Current": 1,
                        "History": history_count,
                        "Duplicates": dup_count,
                    },
                )
            )

    return groups
