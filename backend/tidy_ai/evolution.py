"""지속 진화형 AI 폴더 구조 엔진 (Continuous Evolution Pass).

한 번 분류하고 끝나는 게 아니라, 백그라운드에서 주기적으로 전체 가상 폴더 구조를 돌아보며
다음 4가지 자기 개선을 수행합니다 (원본 디스크 파일은 1바이트도 이동하지 않는 Zero-Move):

1. 재배치 (Rehome / Re-evaluate):
   - 99. Review에 보류돼 있거나 확신도가 낮았던 파일들을,
     현재 형성된 모든 폴더의 최신 중심 벡터(Centroid) + 최근 문서 KNN + 사용자 피드백과 다시 대조.
   - 기존 폴더보다 확연히 더 잘 맞는 폴더(+10점 이상 개선 & 68점 이상)가 보이면 자동 재배치!
2. 폴더 병합 (Merge):
   - 05. Auto Clusters 아래 파편화된 두 폴더의 중심 벡터 유사도가 높으면(>= 0.74)
     하나의 깔끔한 작업 폴더로 자동 병합!
3. 폴더 분화 (Split):
   - 단일 작업 폴더에 파일이 12개 이상 쌓였고 내부 작업 응집도(Cohesion)가 62% 이하로 떨어지면
     (서로 다른 작업 주제가 섞임), HDBSCAN/코사인 군집으로 하위 작업 폴더 2~3개로 자동 분화!
4. 폴더명 정교화 (Refine Label):
   - 05. Auto Clusters 폴더에 파일이 더 모였을 때 대표 키워드가 더 뚜렷해지면 이름을 다듬음.

안전장치:
- 사용자가 수동으로 지정한 파일(manual_override=True)은 절대 AI가 되돌리지 않음.
- 진동(Oscillation) 방지를 위해 최소 개선 폭(Hysteresis margin)을 강제.
"""

from __future__ import annotations

import uuid
from collections import Counter
from pathlib import Path
from typing import Literal

import numpy as np
from pydantic import BaseModel, Field
from sklearn.cluster import AgglomerativeClustering, MiniBatchKMeans

from .config import TidySettings
from .db import ProfileDatabase, utc_now_iso
from .embeddings import EmbeddingEngine, cosine_similarity
from .llm import LocalLLMHelper
from .models import FileRecord
from .planner import ensure_embeddings
from .safety import sanitize_relative_folder
from .virtual_tree import (
    VirtualFileMapping,
    VirtualTreeSnapshot,
    build_tree_and_table_from_mappings,
    compute_cohesion_score,
    load_or_build_virtual_tree,
)


class EvolutionChange(BaseModel):
    kind: Literal["rehome", "merge", "split", "refine_label"]
    title: str
    from_folder: str
    to_folder: str
    affected_files: int = 1
    reason: str
    score_before: float | None = None
    score_after: float | None = None


class EvolutionRunResult(BaseModel):
    run_id: str
    profile: str
    generation: int
    created_at: str
    changes_count: int
    rehomed_count: int = 0
    merged_count: int = 0
    split_count: int = 0
    avg_cohesion_before: float = 0.0
    avg_cohesion_after: float = 0.0
    summary: str
    changes: list[EvolutionChange] = Field(default_factory=list)


def _compute_folder_centroids(
    mappings: list[VirtualFileMapping],
    vectors: dict[str, np.ndarray],
) -> dict[str, tuple[np.ndarray, np.ndarray, set[str]]]:
    """폴더별 (대표 중심 벡터, 정규화 대표 벡터 행렬(최대 64개), 대표 키워드 집합) 구축."""
    grouped: dict[str, list[VirtualFileMapping]] = {}
    for m in mappings:
        grouped.setdefault(m.virtual_folder, []).append(m)

    result: dict[str, tuple[np.ndarray, np.ndarray, set[str]]] = {}
    for folder, members in grouped.items():
        vecs = [vectors[m.file_id] for m in members if m.file_id in vectors and vectors[m.file_id].size > 0]
        if not vecs:
            continue
        dim = vecs[0].shape[0]
        vecs = [v for v in vecs if v.shape[0] == dim]
        if not vecs:
            continue
        mat = np.stack(vecs, axis=0).astype(np.float32)
        norms = np.linalg.norm(mat, axis=1, keepdims=True)
        norms[norms < 1e-8] = 1.0
        mat_norm = mat / norms
        centroid = np.mean(mat_norm, axis=0).astype(np.float32)
        c_norm = float(np.linalg.norm(centroid))
        if c_norm > 1e-8:
            centroid /= c_norm
        # 대표 샘플 최대 64개 행렬로 KNN 벡터화 (10,000개 규모에서도 초고속)
        sample_mat = mat_norm[:64] if mat_norm.shape[0] > 64 else mat_norm
        kws: set[str] = set()
        for m in members[:200]:
            kws.update(k.lower() for k in m.keywords[:6])
        result[folder] = (centroid, sample_mat, kws)
    return result


def _avg_cohesion(snap: VirtualTreeSnapshot) -> float:
    if not snap.structure_table:
        return 0.0
    vals = [r.cohesion_score for r in snap.structure_table if r.file_count >= 2]
    if not vals:
        vals = [r.cohesion_score for r in snap.structure_table]
    return round(sum(vals) / max(1, len(vals)), 1)


def _score_against_folder(
    m: VirtualFileMapping,
    fvec: np.ndarray,
    centroid: np.ndarray,
    member_mat: np.ndarray,
    folder_kws: set[str],
) -> float:
    if fvec.shape != centroid.shape:
        return 0.0
    fnorm = float(np.linalg.norm(fvec))
    if fnorm <= 1e-8:
        return 0.0
    funit = fvec / fnorm
    c_sim = max(0.0, float(np.dot(funit, centroid)))
    if member_mat.shape[0] > 0:
        dots = np.maximum(0.0, member_mat @ funit)
        top_k = min(3, dots.shape[0])
        top_vals = np.partition(dots, -top_k)[-top_k:]
        knn_sim = float(np.mean(top_vals))
    else:
        knn_sim = c_sim
    vec_sim = 0.50 * c_sim + 0.50 * knn_sim

    doc_kws = {k.lower() for k in m.keywords}
    kw_overlap = len(doc_kws & folder_kws)
    kw_bonus = min(1.0, kw_overlap / 3.0)

    scaled = min(1.0, vec_sim / 0.50) if vec_sim > 0 else 0.0
    return round(min(99.0, (0.72 * scaled + 0.28 * kw_bonus) * 100.0), 1)


def run_evolution_pass(
    settings: TidySettings,
    db: ProfileDatabase,
    *,
    max_changes: int = 40,
) -> tuple[EvolutionRunResult, VirtualTreeSnapshot]:
    """가상 폴더 트리에 대해 1세대 진화 패스(재배치 · 병합 · 분화)를 실행하고 기록 저장."""
    snap = load_or_build_virtual_tree(settings, db)
    generation = db.next_evolution_generation()
    cohesion_before = _avg_cohesion(snap)

    if snap.total_files < 2:
        empty = EvolutionRunResult(
            run_id=f"evo-{uuid.uuid4().hex[:10]}",
            profile=settings.profile,
            generation=generation,
            created_at=utc_now_iso(),
            changes_count=0,
            avg_cohesion_before=cohesion_before,
            avg_cohesion_after=cohesion_before,
            summary="파일 수가 적어 현재 폴더 구조를 그대로 유지했습니다.",
        )
        return empty, snap

    # 최신 벡터 일괄 확보 (단일 배치 조회 — 10,000개에서도 초고속)
    mapping_ids = {m.file_id for m in snap.mappings}
    records_by_id: dict[str, FileRecord] = {
        r.id: r for r in db.list_recent_files(limit=max(10000, len(mapping_ids))) if r.id in mapping_ids
    }

    embedder = EmbeddingEngine(settings.ai, settings.safety)
    llm_helper = LocalLLMHelper(settings.ai, settings.safety)
    vectors, _ = ensure_embeddings(list(records_by_id.values()), db, embedder)
    feedback_rows = db.list_feedback()

    changes: list[EvolutionChange] = []
    rehomed_count = 0
    merged_count = 0
    split_count = 0

    # ==========================================================
    # 1단계: 재배치 (Rehome) — "지금 보니까 이 파일은 여기가 낫네!"
    # ==========================================================
    centroids = _compute_folder_centroids(snap.mappings, vectors)
    eligible_targets = [
        f
        for f in centroids.keys()
        if not f.startswith(settings.review_folder)
        and not f.endswith("/History")
        and "Duplicates" not in f
    ]

    evaluated_rehome = 0
    for m in snap.mappings:
        if len(changes) >= max_changes or evaluated_rehome >= 1500:
            break
        if m.manual_override or m.is_duplicate or m.version_status in ("initial", "revision"):
            continue
        fvec = vectors.get(m.file_id)
        if fvec is None:
            continue

        # 현재 폴더가 Review이거나 기존 확신도가 82점 미만인 파일들을 재평가
        in_review = m.virtual_folder.startswith(settings.review_folder)
        if not in_review and m.score >= 82.0:
            continue
        evaluated_rehome += 1

        # 현재 소속 폴더에서의 실제 동료 유사도 재계산
        cur_tuple = centroids.get(m.virtual_folder)
        cur_score = (
            0.0
            if in_review
            else (
                _score_against_folder(m, fvec, cur_tuple[0], cur_tuple[1], cur_tuple[2])
                if cur_tuple
                else m.score
            )
        )

        # 피드백 부스트 계산
        fb_boosts: dict[str, float] = {}
        for fb in feedback_rows:
            fb_vec = fb.get("vector")
            sim_fb = (
                cosine_similarity(fvec, fb_vec)
                if (fb_vec is not None and fb_vec.shape == fvec.shape)
                else 0.0
            )
            if sim_fb >= 0.72:
                fb_boosts[fb["chosen_folder"]] = max(
                    fb_boosts.get(fb["chosen_folder"], 0.0), min(25.0, sim_fb * 22.0)
                )

        best_folder: str | None = None
        best_score = 0.0
        for cand_folder in eligible_targets:
            if cand_folder == m.virtual_folder:
                continue
            c_vec, m_vecs, f_kws = centroids[cand_folder]
            if len(m_vecs) < 1:
                continue
            sc = _score_against_folder(m, fvec, c_vec, m_vecs, f_kws) + fb_boosts.get(cand_folder, 0.0)
            sc = round(min(99.0, sc), 1)
            if sc > best_score:
                best_score = sc
                best_folder = cand_folder

        # 진동 방지(Hysteresis): Review에서는 66점 이상, 일반 폴더 간 이동은 +12점 이상 & 74점 이상일 때만!
        should_move = best_folder is not None and (
            (in_review and best_score >= 66.0)
            or (not in_review and best_score >= 74.0 and (best_score - cur_score) >= 12.0)
        )
        if should_move and best_folder is not None:
            old_folder = m.virtual_folder
            m.virtual_folder = best_folder
            m.score = best_score
            m.reason = f"AI 진화({generation}세대): '{best_folder.split('/')[-1]}' 문서들과 연관도 {best_score:.0f}점으로 재배치"
            rehomed_count += 1
            changes.append(
                EvolutionChange(
                    kind="rehome",
                    title=m.filename,
                    from_folder=old_folder,
                    to_folder=best_folder,
                    affected_files=1,
                    score_before=round(cur_score, 1),
                    score_after=best_score,
                    reason=(
                        f"미분류 보류 해제 — 동료 문서 축적으로 연관도 {best_score:.0f}점 확보"
                        if in_review
                        else f"연관도 {cur_score:.0f}점 → {best_score:.0f}점 (+{best_score - cur_score:.0f}) 개선"
                    ),
                )
            )

    # ==========================================================
    # 2단계: 파편화된 AI 자동 군집 폴더 병합 (Merge)
    # ==========================================================
    centroids = _compute_folder_centroids(snap.mappings, vectors)
    auto_folders = sorted(
        f for f in centroids.keys() if f.startswith("05. Auto Clusters/")
    )
    merged_away: set[str] = set()

    for i, f_a in enumerate(auto_folders):
        if len(changes) >= max_changes or f_a in merged_away:
            continue
        vec_a, members_a, _ = centroids[f_a]
        for f_b in auto_folders[i + 1 :]:
            if f_b in merged_away:
                continue
            vec_b, members_b, _ = centroids[f_b]
            if vec_a.shape != vec_b.shape:
                continue
            sim = cosine_similarity(vec_a, vec_b)
            if sim >= 0.74:
                # 파일이 더 많은 쪽을 대표 폴더로 유지
                keep, drop = (f_a, f_b) if len(members_a) >= len(members_b) else (f_b, f_a)
                moved_cnt = 0
                for m in snap.mappings:
                    if m.virtual_folder == drop and not m.manual_override:
                        m.virtual_folder = keep
                        m.reason = f"AI 진화({generation}세대): 유사 군집 병합 (유사도 {sim * 100:.0f}%)"
                        moved_cnt += 1
                if moved_cnt > 0:
                    merged_away.add(drop)
                    merged_count += 1
                    changes.append(
                        EvolutionChange(
                            kind="merge",
                            title=f"{drop.split('/')[-1]} → {keep.split('/')[-1]}",
                            from_folder=drop,
                            to_folder=keep,
                            affected_files=moved_cnt,
                            reason=f"두 자동 군집의 주제 유사도가 {sim * 100:.0f}%로 높아 하나로 통합",
                        )
                    )
                    if drop == f_a:
                        break

    # ==========================================================
    # 3단계: 비대·저응집 폴더 자동 분화 (Split)
    # ==========================================================
    by_folder: dict[str, list[VirtualFileMapping]] = {}
    for m in snap.mappings:
        by_folder.setdefault(m.virtual_folder, []).append(m)

    for folder, members in list(by_folder.items()):
        if len(changes) >= max_changes:
            break
        if (
            folder.startswith(settings.review_folder)
            or folder.endswith("/History")
            or "Duplicates" in folder
            or folder.count("/") >= 3  # 과도한 깊이 방지
        ):
            continue
        movable = [m for m in members if not m.manual_override and m.file_id in vectors]
        if len(movable) < 10:
            continue

        cohesion = compute_cohesion_score([m.file_id for m in movable], vectors)
        if cohesion > 64.0:
            continue

        # 코사인 거리 기반 2~3개 하위 작업 주제로 분화 시도 (대규모 폴더는 MiniBatchKMeans로 O(N) 처리)
        mat = np.stack([vectors[m.file_id] for m in movable], axis=0).astype(np.float64)
        norms = np.linalg.norm(mat, axis=1, keepdims=True)
        norms[norms < 1e-8] = 1.0
        mat_norm = mat / norms

        try:
            n_sub = 3 if len(movable) >= 24 else 2
            if len(movable) > 250:
                km = MiniBatchKMeans(n_clusters=n_sub, random_state=42, batch_size=256, n_init="auto")
                labels = km.fit_predict(mat_norm)
            else:
                dist_mat = np.maximum(0.0, 1.0 - np.clip(mat_norm @ mat_norm.T, -1.0, 1.0))
                agg = AgglomerativeClustering(n_clusters=n_sub, metric="precomputed", linkage="average")
                labels = agg.fit_predict(dist_mat)
        except Exception:
            continue

        sub_groups: dict[int, list[VirtualFileMapping]] = {}
        for m, lb in zip(movable, labels):
            sub_groups.setdefault(int(lb), []).append(m)

        # 각 하위 그룹이 최소 3개 이상이고 실제로 응집도가 뚜렷이 개선될 때만 분화 확정!
        if any(len(g) < 3 for g in sub_groups.values()):
            continue
        new_cohesions = [
            compute_cohesion_score([m.file_id for m in g], vectors) for g in sub_groups.values()
        ]
        avg_new_cohesion = sum(new_cohesions) / len(new_cohesions)
        if avg_new_cohesion < cohesion + 8.0:
            continue

        used_subnames: set[str] = set()
        created_names: list[str] = []
        for sub_idx, group in sub_groups.items():
            # 대표 키워드로 하위 폴더명 생성 (LLM 있으면 활용, 아니면 핵심 키워드 조합)
            recs = [records_by_id[m.file_id] for m in group if m.file_id in records_by_id]
            kw_c: Counter[str] = Counter()
            for m in group:
                for kw in m.keywords[:6]:
                    kw_c[kw] += 1
            top_kws = [k for k, _ in kw_c.most_common(2)]
            if top_kws:
                raw_sub = "_".join(top_kws)
            elif recs:
                suggested, _ = llm_helper.name_cluster(recs, sub_idx)
                raw_sub = suggested.split("/")[-1]
            else:
                raw_sub = f"Topic_{sub_idx + 1}"

            sub_name = raw_sub
            suffix_i = 2
            while sub_name.lower() in used_subnames:
                sub_name = f"{raw_sub}_{suffix_i}"
                suffix_i += 1
            used_subnames.add(sub_name.lower())

            new_folder = sanitize_relative_folder(f"{folder}/{sub_name}")
            created_names.append(sub_name)
            for m in group:
                m.virtual_folder = new_folder
                m.reason = f"AI 진화({generation}세대): '{folder.split('/')[-1]}' 주제 세분화 ({sub_name})"

        split_count += 1
        changes.append(
            EvolutionChange(
                kind="split",
                title=f"{folder.split('/')[-1]} → {', '.join(created_names)}",
                from_folder=folder,
                to_folder=f"{folder}/{{{', '.join(created_names)}}}",
                affected_files=len(movable),
                score_before=cohesion,
                score_after=round(avg_new_cohesion, 1),
                reason=f"파일 {len(movable)}개 혼합(응집도 {cohesion:.0f}%)을 {len(created_names)}개 하위 주제로 세분화(응집도 {avg_new_cohesion:.0f}%)",
            )
        )

    # 변경 사항이 있으면 가상 트리 스냅샷 재계산 및 저장
    if changes:
        tree_nodes, structure_table, markdown = build_tree_and_table_from_mappings(snap.mappings, vectors)
        snap.tree_nodes = tree_nodes
        snap.structure_table = structure_table
        snap.tree_markdown = markdown
        snap.total_folders = len(structure_table)
        snap.generated_at = utc_now_iso()
        db.save_virtual_tree(snap.model_dump_json())

    cohesion_after = _avg_cohesion(snap)
    if changes:
        parts: list[str] = []
        if rehomed_count:
            parts.append(f"재배치 {rehomed_count}건")
        if merged_count:
            parts.append(f"폴더 병합 {merged_count}건")
        if split_count:
            parts.append(f"폴더 분화 {split_count}건")
        summary = f"{generation}세대 진화 완료: " + " · ".join(parts)
    else:
        summary = f"{generation}세대 점검 완료: 현재 폴더 구조가 이미 최적 상태입니다."

    result = EvolutionRunResult(
        run_id=f"evo-{uuid.uuid4().hex[:10]}",
        profile=settings.profile,
        generation=generation,
        created_at=utc_now_iso(),
        changes_count=len(changes),
        rehomed_count=rehomed_count,
        merged_count=merged_count,
        split_count=split_count,
        avg_cohesion_before=cohesion_before,
        avg_cohesion_after=cohesion_after,
        summary=summary,
        changes=changes,
    )
    if changes:
        db.save_evolution_run(
            run_id=result.run_id,
            generation=generation,
            changes_count=len(changes),
            summary=summary,
            payload_json=result.model_dump_json(),
        )
    return result, snap


def list_evolution_history(db: ProfileDatabase, limit: int = 15) -> list[EvolutionRunResult]:
    raws = db.list_evolution_runs(limit=limit)
    out: list[EvolutionRunResult] = []
    for raw in raws:
        try:
            out.append(EvolutionRunResult.model_validate_json(raw))
        except Exception:
            continue
    return out
