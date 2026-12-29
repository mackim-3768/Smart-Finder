"""자연어 기반 시맨틱 파일 검색 엔진."""

from __future__ import annotations

import re
from pathlib import Path

from .config import TidySettings
from .db import ProfileDatabase
from .embeddings import EmbeddingEngine, cosine_similarity
from .models import SearchResult
from .planner import ensure_embeddings
from .safety import normalize_text_nfc

_QUERY_TOK_RE = re.compile(r"[가-힣]{2,}|[A-Za-z0-9_.\-]{2,}")


def _extract_snippet(text: str, query_tokens: list[str], max_len: int = 200) -> str:
    clean = re.sub(r"\s+", " ", normalize_text_nfc(text)).strip()
    if not clean:
        return "(본문 텍스트 없음 — 파일명/메타데이터 기반 매칭)"
    low = clean.lower()
    best_idx = -1
    for tok in query_tokens:
        idx = low.find(tok.lower())
        if idx != -1:
            best_idx = idx
            break
    if best_idx == -1:
        return clean[:max_len] + ("..." if len(clean) > max_len else "")
    start = max(0, best_idx - 50)
    end = min(len(clean), start + max_len)
    prefix = "..." if start > 0 else ""
    suffix = "..." if end < len(clean) else ""
    return f"{prefix}{clean[start:end]}{suffix}"


def semantic_search(
    query: str,
    settings: TidySettings,
    db: ProfileDatabase,
    *,
    top_k: int = 15,
    path_prefix: str | None = None,
    embedder: EmbeddingEngine | None = None,
) -> list[SearchResult]:
    """인덱싱된 로컬 파일들을 임베딩 유사도 + 키워드 일치로 자연어 검색."""
    query = normalize_text_nfc(query).strip()
    if not query:
        return []

    records = (
        db.list_files(path_prefix=path_prefix)[:10000]
        if path_prefix
        else db.list_recent_files(limit=10000)
    )
    if not records:
        return []

    active_embedder = embedder or EmbeddingEngine(settings.ai, settings.safety)
    # 이미 임베딩된 파일은 즉시 사용하고, 미임베딩 파일은 질의 지연 방지를 위해 상위 200개까지만 즉석 임베딩
    stored = db.get_embeddings([r.id for r in records])
    active_sig = active_embedder.backend_signature()
    need_emb = [r for r in records if r.id not in stored or stored[r.id][0] != active_sig][:200]
    if need_emb:
        ensure_embeddings(need_emb, db, active_embedder)
        stored = db.get_embeddings([r.id for r in records])
    vectors = {fid: vec for fid, (_, vec) in stored.items()}
    q_vec, _ = active_embedder.embed_one(query)

    q_tokens = [t.lower() for t in _QUERY_TOK_RE.findall(query)]
    if not q_tokens:
        # 1글자 검색어("C", "차" 등) 폴백 지원
        q_tokens = [query.lower()]
    results: list[SearchResult] = []

    for rec in records:
        vec = vectors.get(rec.id)
        if vec is None or vec.shape != q_vec.shape:
            continue
        vec_sim = max(0.0, cosine_similarity(q_vec, vec))

        # 홈 경로명(Users/admin 등) 오탐을 막기 위해 상위 2개 폴더명만 검색 대상에 포함
        parent_tail = " ".join(Path(rec.parent_dir).parts[-2:])
        searchable = normalize_text_nfc(
            f"{rec.filename} {parent_tail} {' '.join(rec.keywords)} {rec.extracted_text[:4000]}"
        ).lower()

        lex_hits = 0.0
        for qt in q_tokens:
            if qt in searchable:
                lex_hits += 1.0
            elif len(qt) >= 3 and qt[:2] in searchable:
                lex_hits += 0.35
        lex_ratio = min(1.0, lex_hits / max(1.0, min(len(q_tokens), 4.0)))

        # 파일명 직접 매칭 보너스
        fn_low = rec.filename.lower()
        fn_bonus = 0.08 if any(qt in fn_low for qt in q_tokens) else 0.0

        scaled_vec = min(1.0, vec_sim / 0.45) if vec_sim > 0 else 0.0
        raw_score = min(0.99, 0.62 * scaled_vec + 0.30 * lex_ratio + fn_bonus)
        score = round(raw_score * 100.0, 1)

        if score < 18.0:
            continue

        parent_parts = Path(rec.parent_dir).parts
        folder_label = " / ".join(parent_parts[-3:]) if len(parent_parts) >= 2 else rec.parent_dir

        results.append(
            SearchResult(
                file_id=rec.id,
                filename=rec.filename,
                path=rec.path,
                folder_label=folder_label,
                score=score,
                snippet=_extract_snippet(rec.extracted_text, q_tokens),
                keywords=rec.keywords[:8],
                modified_at=rec.modified_at,
                size_bytes=rec.size_bytes,
                extension=rec.extension,
            )
        )

    results.sort(key=lambda r: r.score, reverse=True)
    return results[:top_k]
