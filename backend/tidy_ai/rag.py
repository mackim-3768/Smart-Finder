"""Local-First RAG (Retrieval-Augmented Generation) 검색 엔진.

- 1단계 (Retrieve): 로컬 벡터 임베딩 + 키워드 매칭으로 관련 문서를 검색하고,
  문서 내부를 문단/슬라이드/줄 단위 청크로 분할해 질의와 가장 밀접한 근거 발췌문을 추출.
- 2단계 (Generate): 로컬/Tailscale Ollama LLM 가용 시 근거 기반 한국어 답변 생성,
  미설치/오프라인 시 내장 Extractive RAG Synthesizer가 근거 인용([1], [2])과 함께 즉시 답변 생성.
"""

from __future__ import annotations

import re
import time
from pathlib import Path

import httpx
from pydantic import BaseModel, Field

from .config import TidySettings, is_local_or_private_url
from .db import ProfileDatabase
from .embeddings import EmbeddingEngine, cosine_similarity
from .models import FileRecord
from .planner import ensure_embeddings
from .safety import is_sensitive_file, normalize_text_nfc
from .scanner import scan_directory
from .search import semantic_search

_QUERY_TOK_RE = re.compile(r"[가-힣]{2,}|[A-Za-z0-9_.\-]{2,}")


class RagCitation(BaseModel):
    index: int
    file_id: str
    filename: str
    path: str
    parent_dir: str
    folder_label: str
    score: float
    matched_passages: list[str] = Field(default_factory=list)
    keywords: list[str] = Field(default_factory=list)
    modified_at: str
    size_bytes: int
    extension: str


class RagResponse(BaseModel):
    query: str
    answer: str
    llm_backend_used: str
    embedding_backend_used: str
    citations: list[RagCitation] = Field(default_factory=list)
    indexed_files_count: int = 0
    duration_ms: int = 0


def _split_passages(text: str, max_chunk_chars: int = 320) -> list[str]:
    """문서 본문을 슬라이드/문단/줄 단위 근거 청크로 분할."""
    clean = normalize_text_nfc(text).strip()
    if not clean:
        return []
    raw_blocks = re.split(r"\n{2,}|(?=\[Slide \d+\])|(?=\[Sheet:)", clean)
    passages: list[str] = []
    for block in raw_blocks:
        block = re.sub(r"\s+", " ", block).strip()
        if not block:
            continue
        if len(block) <= max_chunk_chars:
            passages.append(block)
        else:
            # 문장 또는 파이프(|) 단위로 추가 분할
            sentences = re.split(r"(?<=[.!?다요])\s+|\s+\|\s+", block)
            buf = ""
            for sent in sentences:
                sent = sent.strip()
                if not sent:
                    continue
                if len(buf) + len(sent) + 1 <= max_chunk_chars:
                    buf = f"{buf} {sent}".strip()
                else:
                    if buf:
                        passages.append(buf)
                    buf = sent[:max_chunk_chars]
            if buf:
                passages.append(buf)
    return passages[:40]


def _pick_top_passages(
    record: FileRecord,
    query: str,
    q_vec,
    embedder: EmbeddingEngine,
    max_passages: int = 2,
) -> list[str]:
    passages = _split_passages(record.extracted_text)
    if not passages:
        return [record.text_preview or "(메타데이터 기반 매칭)"]
    if len(passages) <= max_passages:
        return passages

    q_tokens = [t.lower() for t in _QUERY_TOK_RE.findall(normalize_text_nfc(query))]
    if not q_tokens:
        q_tokens = [query.strip().lower()]

    p_vecs, _ = embedder.embed_batch(passages)
    scored: list[tuple[float, str]] = []
    for p, pv in zip(passages, p_vecs):
        sim = max(0.0, cosine_similarity(q_vec, pv)) if pv.shape == q_vec.shape else 0.0
        low = p.lower()
        kw_hits = sum(1 for qt in q_tokens if qt in low)
        kw_bonus = min(0.5, kw_hits * 0.14)
        scored.append((sim + kw_bonus, p))

    scored.sort(key=lambda x: x[0], reverse=True)
    return [p for _, p in scored[:max_passages]]


def _try_ollama_rag_answer(
    query: str,
    citations: list[RagCitation],
    settings: TidySettings,
) -> tuple[str, str] | None:
    if settings.ai.llm_backend == "builtin":
        return None
    if not settings.safety.allow_external_api and not is_local_or_private_url(settings.ai.ollama_base_url):
        return None
    try:
        ping = httpx.get(f"{settings.ai.ollama_base_url}/api/tags", timeout=1.0)
        if ping.status_code != 200:
            return None
    except Exception:
        return None

    context_blocks: list[str] = []
    for c in citations[:5]:
        passages_txt = "\n".join(f"  - {p}" for p in c.matched_passages)
        context_blocks.append(
            f"[{c.index}] 파일명: {c.filename} (폴더: {c.folder_label}, 수정일: {c.modified_at[:10]})\n{passages_txt}"
        )

    prompt = (
        "당신은 사용자의 로컬 PC 파일을 기반으로 답변하는 Local-First RAG 파일 어시스턴트입니다.\n"
        "아래 검색된 로컬 문서 근거만을 사용해 사용자의 질문에 한국어로 간결하고 정확하게 답하세요.\n"
        "근거에 없는 내용은 추측하지 말고, 모든 사실 옆에 출처 번호 [1], [2]를 표기하세요.\n\n"
        f"질문: {query}\n\n"
        "검색된 로컬 파일 근거:\n"
        + "\n\n".join(context_blocks)
    )
    try:
        resp = httpx.post(
            f"{settings.ai.ollama_base_url}/api/generate",
            json={
                "model": settings.ai.llm_model,
                "prompt": prompt,
                "stream": False,
            },
            timeout=30.0,
        )
        resp.raise_for_status()
        answer = str(resp.json().get("response", "")).strip()
        if answer:
            return answer, f"ollama:{settings.ai.llm_model}"
    except Exception:
        return None
    return None


def _synthesize_extractive_rag_answer(query: str, citations: list[RagCitation]) -> str:
    """Ollama 미설치/오프라인 환경에서도 근거 인용([1], [2])과 함께 즉각 정확한 로컬 RAG 답변 생성."""
    if not citations:
        return (
            f"'{query}'와 관련된 인덱싱된 로컬 문서를 찾지 못했습니다. "
            "상단 '이 폴더 RAG 인덱싱' 버튼을 눌러 현재 폴더의 문서 내용을 먼저 인덱싱해 주세요."
        )

    q_low = query.lower()
    want_latest = any(k in q_low for k in ("최근", "최신", "마지막", "latest", "recent"))
    want_largest = any(k in q_low for k in ("용량", "큰", "크기", "largest"))

    ordered = list(citations)
    lead_note = ""
    if want_latest:
        newest = max(ordered, key=lambda c: c.modified_at)
        lead_note = (
            f"가장 최근 수정된 관련 문서는 **{newest.filename}** [{newest.index}] "
            f"({newest.modified_at[:10]}, 관련도 {newest.score:.0f}점)입니다.\n\n"
        )
    elif want_largest:
        biggest = max(ordered, key=lambda c: c.size_bytes)
        lead_note = (
            f"관련 문서 중 용량이 가장 큰 파일은 **{biggest.filename}** [{biggest.index}] "
            f"({biggest.size_bytes:,} bytes)입니다.\n\n"
        )

    lines: list[str] = [
        f"로컬 인덱스에서 **'{query}'**와 관련된 문서 **{len(citations)}건**을 찾았습니다."
    ]
    if lead_note:
        lines.append(lead_note.strip())

    for c in citations[:4]:
        snippet = c.matched_passages[0] if c.matched_passages else ""
        if len(snippet) > 190:
            snippet = snippet[:190] + "..."
        lines.append(
            f"- **[{c.index}] {c.filename}** ({c.folder_label} · 관련도 {c.score:.0f}점): {snippet}"
        )

    return "\n".join(lines)


def rag_query(
    query: str,
    settings: TidySettings,
    db: ProfileDatabase,
    *,
    top_k: int = 6,
    path_prefix: str | None = None,
) -> RagResponse:
    """로컬 파일 인덱스 대상 End-to-End RAG 질의응답."""
    t0 = time.perf_counter()
    clean_query = normalize_text_nfc(query).strip()
    indexed_count = db.count_files()
    embedder = EmbeddingEngine(settings.ai, settings.safety)
    emb_sig = embedder.backend_signature()

    if not clean_query:
        return RagResponse(
            query="",
            answer="검색어 또는 자연어 질문을 입력해 주세요.",
            llm_backend_used="builtin:extractive-rag",
            embedding_backend_used=emb_sig,
            citations=[],
            indexed_files_count=indexed_count,
            duration_ms=int((time.perf_counter() - t0) * 1000),
        )

    hits = semantic_search(
        query=clean_query,
        settings=settings,
        db=db,
        top_k=max(top_k * 2, top_k + 4),
        path_prefix=path_prefix,
        embedder=embedder,
    )
    q_vec, emb_used = embedder.embed_one(clean_query)

    citations: list[RagCitation] = []
    for hit in hits:
        if len(citations) >= top_k:
            break
        rec = db.get_file(hit.file_id)
        if rec is None:
            continue
        rec_path = Path(rec.path)
        # 삭제된 파일이나 민감 파일 보호 정책 대상은 RAG 근거·프롬프트에서 제외
        if not rec_path.exists():
            continue
        if settings.safety.exclude_sensitive_content and is_sensitive_file(rec_path):
            continue
        passages = _pick_top_passages(rec, clean_query, q_vec, embedder, max_passages=2)
        citations.append(
            RagCitation(
                index=len(citations) + 1,
                file_id=rec.id,
                filename=rec.filename,
                path=rec.path,
                parent_dir=rec.parent_dir,
                folder_label=hit.folder_label,
                score=hit.score,
                matched_passages=passages,
                keywords=rec.keywords[:8],
                modified_at=rec.modified_at,
                size_bytes=rec.size_bytes,
                extension=rec.extension,
            )
        )

    llm_result = _try_ollama_rag_answer(clean_query, citations, settings) if citations else None
    if llm_result is not None:
        answer, llm_used = llm_result
    else:
        answer = _synthesize_extractive_rag_answer(clean_query, citations)
        llm_used = "builtin:extractive-rag"

    return RagResponse(
        query=clean_query,
        answer=answer,
        llm_backend_used=llm_used,
        embedding_backend_used=emb_used,
        citations=citations,
        indexed_files_count=indexed_count,
        duration_ms=int((time.perf_counter() - t0) * 1000),
    )


def index_directory_for_rag(
    directory: Path,
    settings: TidySettings,
    db: ProfileDatabase,
    *,
    recursive: bool = True,
) -> dict:
    """Finder에서 현재 보고 있는 폴더의 파일 내용을 변경 없이 RAG 인덱싱."""
    records, summary = scan_directory(
        directory,
        settings,
        db,
        recursive=recursive,
        max_files=10000,
        include_git_projects=True,
    )
    embedder = EmbeddingEngine(settings.ai, settings.safety)
    _, emb_backend = ensure_embeddings(records, db, embedder)
    summary.embedding_backend_used = emb_backend
    return {
        "scan_summary": summary.model_dump(),
        "indexed_files_count": db.count_files(),
    }
