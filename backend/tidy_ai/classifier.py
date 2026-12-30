"""Hybrid Scoring 기반 의미 분류기 (Mode A: 기존 폴더 활용 / Mode B: HDBSCAN 신규 군집화 / Hybrid)."""

from __future__ import annotations

import re
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path

import numpy as np
from sklearn.cluster import AgglomerativeClustering, HDBSCAN, MiniBatchKMeans

from .config import CategoryRule, HybridWeights, TidySettings
from .db import ProfileDatabase
from .embeddings import EmbeddingEngine, build_file_embedding_input, cosine_similarity
from .llm import LocalLLMHelper
from .models import CandidateFolder, FileRecord, ScoreBreakdown
from .safety import normalize_text_nfc, sanitize_relative_folder


@dataclass
class ClassificationDecision:
    target_folder: str
    score: float
    status: str  # "recommended" | "review"
    mode_source: str  # "existing_folder" | "taxonomy" | "cluster_llm" | "feedback" | "review"
    breakdown: ScoreBreakdown
    top_candidates: list[CandidateFolder]
    cluster_id: int | None = None
    cluster_label: str | None = None
    reason: str = ""


@dataclass
class _FolderPrototype:
    folder: str
    source: str  # "existing_folder" | "taxonomy"
    centroid: np.ndarray
    member_vectors: list[np.ndarray]
    keywords: set[str]
    extensions: set[str]
    recent_timestamps: list[float]


def _parse_iso_ts(iso_str: str) -> float:
    try:
        return datetime.fromisoformat(iso_str).timestamp()
    except Exception:
        return datetime.now(timezone.utc).timestamp()


def _tokenize_simple(text: str) -> set[str]:
    norm = normalize_text_nfc(text).lower()
    return {t for t in re.findall(r"[가-힣]{2,}|[a-z0-9]{2,}", norm) if len(t) >= 2}


def _compute_filename_score(
    record: FileRecord,
    proto: _FolderPrototype,
    filename_vec: np.ndarray,
) -> float:
    sim = max(0.0, cosine_similarity(filename_vec, proto.centroid))
    name_tokens = _tokenize_simple(Path(record.filename).stem)
    folder_tokens = _tokenize_simple(proto.folder) | proto.keywords
    overlap = 0.0
    if name_tokens and folder_tokens:
        hits = 0.0
        for nt in name_tokens:
            if nt in folder_tokens:
                hits += 1.0
            elif any((len(ft) >= 2 and (ft in nt or nt in ft)) for ft in folder_tokens):
                hits += 0.7
        overlap = min(1.0, hits / max(1.0, min(len(name_tokens), 3.0)))
    # 임베딩 유사도와 토큰 일치를 결합해 0~100 스케일로 변환
    return min(100.0, (0.55 * min(1.0, sim * 1.45) + 0.45 * overlap) * 100.0)


def _compute_path_score(record: FileRecord, proto: _FolderPrototype) -> float:
    parent_tokens = _tokenize_simple(record.parent_dir)
    folder_tokens = _tokenize_simple(proto.folder) | proto.keywords
    if not parent_tokens or not folder_tokens:
        return 35.0
    hits = sum(
        1 for pt in parent_tokens
        if pt in folder_tokens or any(len(ft) >= 3 and (ft in pt or pt in ft) for ft in folder_tokens)
    )
    if hits == 0:
        return 30.0
    return min(100.0, 45.0 + hits * 25.0)


def _compute_filetype_score(record: FileRecord, proto: _FolderPrototype) -> float:
    if not proto.extensions:
        return 60.0
    if record.extension.lower() in proto.extensions:
        return 100.0
    return 25.0


def _compute_recency_score(record: FileRecord, proto: _FolderPrototype) -> float:
    if not proto.recent_timestamps:
        return 65.0
    file_ts = _parse_iso_ts(record.modified_at)
    min_days = min(abs(file_ts - ts) / 86400.0 for ts in proto.recent_timestamps)
    if min_days <= 3:
        return 100.0
    if min_days <= 14:
        return 85.0
    if min_days <= 45:
        return 70.0
    return 50.0


def _compute_content_score(
    record: FileRecord,
    file_vec: np.ndarray,
    proto: _FolderPrototype,
) -> float:
    centroid_sim = max(0.0, cosine_similarity(file_vec, proto.centroid))
    knn_sim = centroid_sim
    if proto.member_vectors:
        sims = sorted(
            (max(0.0, cosine_similarity(file_vec, mv)) for mv in proto.member_vectors),
            reverse=True,
        )
        top_k = sims[:3]
        knn_sim = sum(top_k) / len(top_k)

    # 대표 벡터 + 개별 문서 KNN 결합 (기획서 5-3 반영)
    vec_sim = 0.45 * centroid_sim + 0.55 * knn_sim

    # 키워드 일치 보강
    doc_tokens = _tokenize_simple(f"{record.filename} {' '.join(record.keywords)} {record.text_preview}")
    kw_hits = 0.0
    for kw in proto.keywords:
        kw_low = kw.lower()
        if kw_low in doc_tokens or (len(kw_low) >= 2 and kw_low in normalize_text_nfc(record.extracted_text[:4000]).lower()):
            kw_hits += 1.0
    kw_ratio = min(1.0, kw_hits / 3.0)

    # 코사인 유사도가 0.35~0.75 구간에 분포하는 특성을 반영해 직관적인 0~100 점수로 매핑
    vec_scaled = min(1.0, vec_sim / 0.52) if vec_sim > 0 else 0.0
    combined = 0.65 * vec_scaled + 0.35 * kw_ratio
    return round(min(100.0, combined * 100.0), 1)


def build_prototypes(
    target_root: Path | None,
    settings: TidySettings,
    db: ProfileDatabase,
    embedder: EmbeddingEngine,
    *,
    include_taxonomy: bool = True,
    exclude_file_ids: set[str] | None = None,
) -> list[_FolderPrototype]:
    """기존 대상 폴더 내 문서(Mode A) + 설정 Taxonomy 프로토타입 구축."""
    prototypes_by_folder: dict[str, _FolderPrototype] = {}
    excluded_ids = exclude_file_ids or set()
    active_sig = embedder.backend_signature()

    # 1) 기존 Organized 루트 내 이미 존재하는 파일들에서 폴더별 대표 벡터 + 개별 문서 벡터 구성
    if target_root and target_root.exists():
        existing_records = db.list_files(str(target_root))
        stored_vecs = db.get_embeddings([r.id for r in existing_records])
        grouped: dict[str, list[tuple[FileRecord, np.ndarray]]] = {}
        root_resolved = target_root.resolve()
        for rec in existing_records:
            if rec.id in excluded_ids:
                continue
            try:
                rel = Path(rec.path).resolve().relative_to(root_resolved)
            except ValueError:
                continue
            if len(rel.parts) < 2:
                continue
            folder_rel = "/".join(rel.parts[:-1])
            if folder_rel.startswith(settings.review_folder):
                continue
            vec_tuple = stored_vecs.get(rec.id)
            if vec_tuple is None or vec_tuple[0] != active_sig:
                vec, _ = embedder.embed_one(
                    build_file_embedding_input(rec.filename, rec.parent_dir, rec.extracted_text, rec.keywords)
                )
            else:
                vec = vec_tuple[1]
            grouped.setdefault(folder_rel, []).append((rec, vec))

        for folder_rel, pairs in grouped.items():
            vecs = [v for _, v in pairs]
            # 차원 불일치 방지: 가장 최근 벡터 차원과 일치하는 벡터만 결합
            expected_dim = vecs[-1].shape[0]
            vecs = [v for v in vecs if v.shape[0] == expected_dim]
            if not vecs:
                continue
            centroid = np.mean(np.stack(vecs, axis=0), axis=0).astype(np.float32)
            norm = float(np.linalg.norm(centroid))
            if norm > 1e-8:
                centroid /= norm
            kws: set[str] = set()
            exts: set[str] = set()
            ts_list: list[float] = []
            for rec, _ in pairs:
                kws.update(k.lower() for k in rec.keywords[:8])
                exts.add(rec.extension.lower())
                ts_list.append(_parse_iso_ts(rec.modified_at))
            prototypes_by_folder[folder_rel] = _FolderPrototype(
                folder=folder_rel,
                source="existing_folder",
                centroid=centroid,
                member_vectors=vecs,
                keywords=kws,
                extensions=exts,
                recent_timestamps=ts_list,
            )

    # 2) 설정된 Taxonomy 프로토타입 병합/추가
    if include_taxonomy:
        cat_texts = [
            f"{cat.folder} {cat.description} {' '.join(cat.keywords)}"
            for cat in settings.categories
        ]
        cat_vecs, _ = embedder.embed_batch(cat_texts)
        for cat, cvec in zip(settings.categories, cat_vecs):
            folder_clean = sanitize_relative_folder(cat.folder)
            if folder_clean in prototypes_by_folder:
                # 기존 폴더가 이미 있으면 키워드/확장자 보강 및 centroid 혼합
                existing = prototypes_by_folder[folder_clean]
                if existing.centroid.shape == cvec.shape:
                    mixed = 0.65 * existing.centroid + 0.35 * cvec
                    n = float(np.linalg.norm(mixed))
                    if n > 1e-8:
                        mixed /= n
                    existing.centroid = mixed.astype(np.float32)
                existing.keywords.update(k.lower() for k in cat.keywords)
                existing.extensions.update(e.lower() for e in cat.extensions)
            else:
                prototypes_by_folder[folder_clean] = _FolderPrototype(
                    folder=folder_clean,
                    source="taxonomy",
                    centroid=cvec,
                    member_vectors=[],
                    keywords={k.lower() for k in cat.keywords},
                    extensions={e.lower() for e in cat.extensions},
                    recent_timestamps=[],
                )

    return list(prototypes_by_folder.values())


def _cluster_unassigned_files(
    records: list[FileRecord],
    vectors: dict[str, np.ndarray],
    *,
    min_cluster_size: int = 2,
    granularity: str = "balanced",
) -> dict[int, list[FileRecord]]:
    """HDBSCAN (대규모 시 MiniBatchKMeans, 소규모 시 Agglomerative 폴백)으로 유사 파일 자동 그룹화."""
    eff_min = max(2, min(min_cluster_size, len(records)))
    if len(records) < eff_min:
        return {}

    mat = np.stack([vectors[r.id] for r in records], axis=0).astype(np.float64)
    norms = np.linalg.norm(mat, axis=1, keepdims=True)
    norms[norms < 1e-8] = 1.0
    mat_norm = mat / norms

    divisor = {"compact": 85, "balanced": 45, "detailed": 22}.get(granularity, 45)
    max_k = {"compact": 18, "balanced": 32, "detailed": 56}.get(granularity, 32)
    dist_thresh = {"compact": 0.66, "balanced": 0.58, "detailed": 0.46}.get(granularity, 0.58)

    labels: np.ndarray
    if len(records) > 600:
        # 10,000개 규모에서도 O(N·K) 초고속 동작 (Agglomerative O(N^2) 메모리 폭발 방지)
        try:
            k = min(max_k, max(6, len(records) // divisor))
            km = MiniBatchKMeans(n_clusters=k, random_state=42, batch_size=512, n_init="auto")
            raw_labels = km.fit_predict(mat_norm)
            counts: dict[int, int] = {}
            for lb in raw_labels:
                counts[int(lb)] = counts.get(int(lb), 0) + 1
            labels = np.array([int(lb) if counts[int(lb)] >= eff_min else -1 for lb in raw_labels])
        except Exception:
            labels = np.full(len(records), -1)
    elif len(records) >= max(5, eff_min * 2):
        try:
            clusterer = HDBSCAN(min_cluster_size=eff_min, min_samples=1, metric="euclidean")
            labels = clusterer.fit_predict(mat_norm)
        except Exception:
            labels = np.full(len(records), -1)
    else:
        labels = np.full(len(records), -1)

    # HDBSCAN이 소규모 데이터에서 모두 노이즈(-1)로 둔 경우 코사인 거리 기반 계층 군집으로 보완
    if int(np.max(labels)) < 0 and eff_min <= len(records) <= 600:
        sim_matrix = np.clip(mat_norm @ mat_norm.T, -1.0, 1.0)
        dist_matrix = np.maximum(0.0, 1.0 - sim_matrix)
        try:
            agg = AgglomerativeClustering(
                n_clusters=None,
                distance_threshold=dist_thresh,
                metric="precomputed",
                linkage="average",
            )
            raw_labels = agg.fit_predict(dist_matrix)
            counts: dict[int, int] = {}
            for lb in raw_labels:
                counts[int(lb)] = counts.get(int(lb), 0) + 1
            labels = np.array([int(lb) if counts[int(lb)] >= eff_min else -1 for lb in raw_labels])
        except Exception:
            labels = np.full(len(records), -1)

    clusters: dict[int, list[FileRecord]] = {}
    for rec, lb in zip(records, labels):
        lb_int = int(lb)
        if lb_int >= 0:
            clusters.setdefault(lb_int, []).append(rec)
    return clusters


def classify_files(
    records: list[FileRecord],
    vectors: dict[str, np.ndarray],
    settings: TidySettings,
    db: ProfileDatabase,
    embedder: EmbeddingEngine,
    llm_helper: LocalLLMHelper,
    *,
    target_root: Path | None = None,
    mode: str = "hybrid",  # "existing" | "auto_cluster" | "hybrid"
    threshold: float | None = None,
) -> dict[str, ClassificationDecision]:
    """모든 파일에 대해 Hybrid Scoring + Feedback 학습 + HDBSCAN 군집화 기반 분류 수행."""
    effective_threshold = settings.auto_threshold if threshold is None else threshold
    weights: HybridWeights = settings.weights.normalized()
    feedback_rows = db.list_feedback()

    decisions: dict[str, ClassificationDecision] = {}

    if mode == "auto_cluster":
        # Mode B: 전체 파일을 임베딩 군집화 후 AI 폴더명 생성
        clusters = _cluster_unassigned_files(
            records,
            vectors,
            min_cluster_size=min(settings.min_cluster_size, 2) if len(records) <= 10 else settings.min_cluster_size,
            granularity=settings.cluster_granularity,
        )
        assigned_ids: set[str] = set()
        for cid, members in clusters.items():
            folder_name, cluster_reason = llm_helper.name_cluster(members, cid)
            centroid = np.mean(np.stack([vectors[m.id] for m in members], axis=0), axis=0)
            for rec in members:
                sim = max(0.0, cosine_similarity(vectors[rec.id], centroid))
                score = round(min(97.0, max(72.0, sim * 105.0)), 1)
                bd = ScoreBreakdown(
                    content_score=score,
                    filename_score=score,
                    path_score=50.0,
                    filetype_score=80.0,
                    recency_score=75.0,
                    total_score=score,
                )
                decisions[rec.id] = ClassificationDecision(
                    target_folder=folder_name,
                    score=score,
                    status="recommended" if score >= effective_threshold else "review",
                    mode_source="cluster_llm",
                    breakdown=bd,
                    top_candidates=[CandidateFolder(folder=folder_name, score=score, breakdown=bd, reason=cluster_reason)],
                    cluster_id=cid,
                    cluster_label=folder_name,
                    reason=cluster_reason,
                )
                assigned_ids.add(rec.id)

        for rec in records:
            if rec.id not in assigned_ids:
                bd = ScoreBreakdown(content_score=35.0, filename_score=35.0, total_score=35.0)
                decisions[rec.id] = ClassificationDecision(
                    target_folder=settings.review_folder,
                    score=35.0,
                    status="review",
                    mode_source="review",
                    breakdown=bd,
                    top_candidates=[],
                    reason="군집에 속하지 않은 단독 파일 — 수동 검토 보류",
                )
        return decisions

    # Mode A ("existing") 및 "hybrid": 프로토타입 기반 Hybrid Scoring
    prototypes = build_prototypes(
        target_root=target_root,
        settings=settings,
        db=db,
        embedder=embedder,
        include_taxonomy=True,
        exclude_file_ids={r.id for r in records},
    )

    filename_vecs, _ = embedder.embed_batch([Path(r.filename).stem for r in records])
    fn_vec_map = {rec.id: fv for rec, fv in zip(records, filename_vecs)}

    low_confidence_records: list[FileRecord] = []

    for rec in records:
        fvec = vectors[rec.id]
        fnvec = fn_vec_map[rec.id]
        candidates: list[CandidateFolder] = []

        # 사용자 피드백 기반 폴더별 부스트 계산
        fb_boost_by_folder: dict[str, float] = {}
        for fb in feedback_rows:
            fb_vec = fb.get("vector")
            sim_fb = cosine_similarity(fvec, fb_vec) if (fb_vec is not None and fb_vec.shape == fvec.shape) else 0.0
            kw_overlap = len(set(k.lower() for k in rec.keywords) & set(k.lower() for k in fb.get("keywords", [])))
            if sim_fb >= 0.72 or kw_overlap >= 2:
                boost = min(28.0, sim_fb * 24.0 + kw_overlap * 4.0)
                folder_fb = fb["chosen_folder"]
                fb_boost_by_folder[folder_fb] = max(fb_boost_by_folder.get(folder_fb, 0.0), boost)

        for proto in prototypes:
            c_score = _compute_content_score(rec, fvec, proto)
            fn_score = _compute_filename_score(rec, proto, fnvec)
            p_score = _compute_path_score(rec, proto)
            ft_score = _compute_filetype_score(rec, proto)
            r_score = _compute_recency_score(rec, proto)
            fb_boost = fb_boost_by_folder.get(proto.folder, 0.0)

            weighted = (
                c_score * weights.content
                + fn_score * weights.filename
                + p_score * weights.path
                + ft_score * weights.filetype
                + r_score * weights.recency
                + fb_boost
            )
            total = round(min(99.5, max(0.0, weighted)), 1)
            bd = ScoreBreakdown(
                content_score=round(c_score, 1),
                filename_score=round(fn_score, 1),
                path_score=round(p_score, 1),
                filetype_score=round(ft_score, 1),
                recency_score=round(r_score, 1),
                feedback_boost=round(fb_boost, 1),
                total_score=total,
            )
            reason_parts = [f"본문 {bd.content_score:.0f}", f"파일명 {bd.filename_score:.0f}"]
            if fb_boost > 0:
                reason_parts.append(f"사용자 피드백 +{fb_boost:.0f}")
            candidates.append(
                CandidateFolder(
                    folder=proto.folder,
                    score=total,
                    breakdown=bd,
                    reason=", ".join(reason_parts),
                )
            )

        # 피드백에만 존재하는 사용자 커스텀 폴더 반영
        known_folders = {p.folder for p in prototypes}
        for fb_folder, fb_boost in fb_boost_by_folder.items():
            if fb_folder not in known_folders and fb_boost >= 16.0:
                total = round(min(96.0, 68.0 + fb_boost), 1)
                bd = ScoreBreakdown(
                    content_score=70.0,
                    filename_score=65.0,
                    feedback_boost=round(fb_boost, 1),
                    total_score=total,
                )
                candidates.append(
                    CandidateFolder(
                        folder=fb_folder,
                        score=total,
                        breakdown=bd,
                        reason=f"사용자 수동 분류 학습 반영 (+{fb_boost:.0f})",
                    )
                )

        candidates.sort(key=lambda c: c.score, reverse=True)
        top3 = candidates[:3]
        best = top3[0] if top3 else None

        if best is None:
            bd = ScoreBreakdown(total_score=0.0)
            decisions[rec.id] = ClassificationDecision(
                target_folder=settings.review_folder,
                score=0.0,
                status="review",
                mode_source="review",
                breakdown=bd,
                top_candidates=[],
                reason="매칭 가능한 후보 폴더 없음",
            )
            low_confidence_records.append(rec)
            continue

        proto_source = next((p.source for p in prototypes if p.folder == best.folder), "feedback")
        if best.breakdown.feedback_boost >= 12.0:
            mode_source = "feedback"
        else:
            mode_source = proto_source

        if best.score >= effective_threshold:
            decisions[rec.id] = ClassificationDecision(
                target_folder=best.folder,
                score=best.score,
                status="recommended",
                mode_source=mode_source,
                breakdown=best.breakdown,
                top_candidates=top3,
                reason=f"Hybrid Score {best.score:.1f}점 ({best.reason})",
            )
        else:
            # 임계치 미만이지만 가장 유력한 후보 폴더는 유지 표시하되 status='review'로 보류 가능
            decisions[rec.id] = ClassificationDecision(
                target_folder=best.folder if best.score >= 55.0 else settings.review_folder,
                score=best.score,
                status="review",
                mode_source="review",
                breakdown=best.breakdown,
                top_candidates=top3,
                reason=f"기준 점수({effective_threshold:.0f}점) 미만 ({best.score:.1f}점) — 검토 필요",
            )
            if best.score < 55.0:
                low_confidence_records.append(rec)

    # Hybrid 모드에서는 전혀 매칭되지 않은 저신뢰 파일들끼리 군집화해 신규 폴더 제안
    if mode == "hybrid" and len(low_confidence_records) >= 2:
        clusters = _cluster_unassigned_files(
            low_confidence_records,
            vectors,
            min_cluster_size=min(settings.min_cluster_size, 2) if len(low_confidence_records) <= 10 else settings.min_cluster_size,
            granularity=settings.cluster_granularity,
        )
        for cid, members in clusters.items():
            folder_name, cluster_reason = llm_helper.name_cluster(members, cid)
            for rec in members:
                prev = decisions[rec.id]
                prev.target_folder = folder_name
                prev.cluster_id = cid
                prev.cluster_label = folder_name
                prev.mode_source = "cluster_llm"
                prev.reason = f"신규 AI 군집 제안: {cluster_reason}"

    return decisions
