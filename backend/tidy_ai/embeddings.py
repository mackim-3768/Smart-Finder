"""로컬 임베딩 엔진 (Builtin 다국어 하이브리드 / Ollama / Sentence-Transformers) 및 벡터 인덱스."""

from __future__ import annotations

import hashlib
import math
import re
from typing import Iterable

import httpx
import numpy as np

from .config import AIProviderConfig, SafetyConfig, is_local_or_private_url
from .db import ProfileDatabase
from .safety import normalize_text_nfc

BUILTIN_DIM = 512

# 한/영 교차 의미 검색 및 분류 정확도를 높이기 위한 로컬 개념 브릿지
CONCEPT_GROUPS: tuple[tuple[str, ...], ...] = (
    ("삼성", "삼성전자", "samsung", "slsi", "s.lsi", "exynos", "thundersoft"),
    ("보안", "security", "pqc", "암호", "암호자산", "취약점", "이행점검", "접근제어", "audit", "점검", "보안팀"),
    ("aws", "클라우드", "cloud", "이관", "migration", "인프라", "iam", "vpc"),
    ("회의록", "회의", "meeting", "minutes", "미팅", "안건", "논의", "협의", "asa"),
    ("포털", "portal", "eco", "개선안", "기획", "보고", "보고서", "대시보드"),
    ("제안서", "proposal", "사업계획서", "사업기획", "과제", "정부과제", "기획서"),
    ("와이온랩", "yonlab", "care-light", "carelight", "학교폭력", "예방", "교육청"),
    ("워치", "watch", "웨어러블", "wearable", "센서", "ble", "심박", "펌웨어"),
    ("devicefarm", "device", "farm", "단말", "sdk", "cli", "release", "릴리스", "배포"),
    ("스크린샷", "screenshot", "캡처", "capture", "화면", "screen"),
    ("사진", "photo", "photos", "camera", "img", "jpeg", "jpg", "여행", "일상"),
    ("이력서", "resume", "cv", "경력", "자기소개서"),
    ("개발", "development", "code", "python", "typescript", "react", "api", "docker", "script"),
)

_TOKEN_RE = re.compile(r"[가-힣]{2,}|[a-z0-9][a-z0-9_.\-]{1,}")

# 역인덱스 생성: 단어 -> 소속 개념 ID 목록
_CONCEPT_LOOKUP: dict[str, list[str]] = {}
for idx, group in enumerate(CONCEPT_GROUPS):
    tag = f"__concept_{idx}__"
    for term in group:
        _CONCEPT_LOOKUP.setdefault(term.lower(), []).append(tag)


def _signed_hash_bucket(token: str, dim: int = BUILTIN_DIM) -> tuple[int, float]:
    digest = hashlib.blake2b(token.encode("utf-8"), digest_size=8).digest()
    val = int.from_bytes(digest, "little")
    bucket = val % dim
    sign = 1.0 if ((val >> 32) & 1) == 0 else -1.0
    return bucket, sign


def builtin_embed_text(text: str, dim: int = BUILTIN_DIM) -> np.ndarray:
    """Zero-dependency 다국어(한/영) 결정론적 의미 임베딩 (L2 정규화 512-dim)."""
    norm = normalize_text_nfc(text).lower()
    vec = np.zeros(dim, dtype=np.float32)

    tokens = _TOKEN_RE.findall(norm)
    if not tokens:
        return vec

    term_freq: dict[str, int] = {}
    for tok in tokens:
        cleaned = tok.strip("._-")
        if len(cleaned) < 2:
            continue
        term_freq[cleaned] = term_freq.get(cleaned, 0) + 1

    for token, freq in term_freq.items():
        weight = 1.0 + math.log1p(freq)
        # 1) 단어 자체 피처
        b, s = _signed_hash_bucket(f"w:{token}", dim)
        vec[b] += s * weight * 2.2

        # 2) 서브워드 / 한글 2~3글자 n-gram (복합어 매칭: 학교폭력예방 <-> 학교폭력, 암호자산조사표 <-> 암호자산)
        if len(token) >= 3:
            is_hangul = any("\uac00" <= ch <= "\ud7a3" for ch in token)
            if is_hangul:
                for n in (2, 3):
                    for i in range(0, len(token) - n + 1):
                        sub = token[i : i + n]
                        sb, ss = _signed_hash_bucket(f"k{n}:{sub}", dim)
                        vec[sb] += ss * weight * 0.85
            else:
                # 영문은 3~4글자 n-gram
                for n in (3, 4):
                    if len(token) >= n:
                        for i in range(0, min(len(token) - n + 1, 12)):
                            sub = token[i : i + n]
                            sb, ss = _signed_hash_bucket(f"e{n}:{sub}", dim)
                            vec[sb] += ss * weight * 0.45

        # 3) 한/영 교차 개념 브릿지
        matched_concepts: set[str] = set()
        if token in _CONCEPT_LOOKUP:
            matched_concepts.update(_CONCEPT_LOOKUP[token])
        else:
            for key, tags in _CONCEPT_LOOKUP.items():
                if len(key) >= 2 and key in token:
                    matched_concepts.update(tags)
        for ctag in matched_concepts:
            cb, cs = _signed_hash_bucket(ctag, dim)
            vec[cb] += cs * weight * 2.4

    norm_val = float(np.linalg.norm(vec))
    if norm_val > 1e-8:
        vec /= norm_val
    return vec


def cosine_similarity(a: np.ndarray, b: np.ndarray) -> float:
    if a.shape != b.shape or a.size == 0:
        return 0.0
    na = float(np.linalg.norm(a))
    nb = float(np.linalg.norm(b))
    if na < 1e-8 or nb < 1e-8:
        return 0.0
    val = float(np.dot(a, b) / (na * nb))
    return max(-1.0, min(1.0, val))


class EmbeddingEngine:
    """설정과 로컬 환경에 따라 Ollama / SentenceTransformers / Builtin 임베딩을 통합 제공."""

    def __init__(self, ai_cfg: AIProviderConfig, safety_cfg: SafetyConfig) -> None:
        self.ai_cfg = ai_cfg
        self.safety_cfg = safety_cfg
        self._st_model = None
        self._resolved_backend: str | None = None

    def _can_use_ollama_url(self) -> bool:
        if self.safety_cfg.allow_external_api:
            return True
        return is_local_or_private_url(self.ai_cfg.ollama_base_url)

    def _probe_ollama(self) -> bool:
        if not self._can_use_ollama_url():
            return False
        try:
            resp = httpx.get(f"{self.ai_cfg.ollama_base_url}/api/tags", timeout=1.2)
            return resp.status_code == 200
        except Exception:
            return False

    def resolve_backend(self) -> str:
        if self._resolved_backend is not None:
            return self._resolved_backend

        requested = self.ai_cfg.embedding_backend
        if requested == "builtin":
            self._resolved_backend = "builtin"
        elif requested == "ollama":
            self._resolved_backend = "ollama" if self._probe_ollama() else "builtin"
        elif requested == "sentence_transformers":
            try:
                import sentence_transformers  # noqa: F401
                self._resolved_backend = "sentence_transformers"
            except ImportError:
                self._resolved_backend = "builtin"
        else:  # auto
            if self._probe_ollama():
                self._resolved_backend = "ollama"
            else:
                self._resolved_backend = "builtin"
        return self._resolved_backend

    def embed_one(self, text: str) -> tuple[np.ndarray, str]:
        vecs, backend = self.embed_batch([text])
        return vecs[0], backend

    def embed_batch(self, texts: Iterable[str]) -> tuple[list[np.ndarray], str]:
        text_list = [t or "" for t in texts]
        if not text_list:
            return [], self.resolve_backend()

        backend = self.resolve_backend()
        if backend == "ollama":
            try:
                vecs = self._embed_ollama(text_list)
                return vecs, f"ollama:{self.ai_cfg.embedding_model}"
            except Exception:
                # Ollama 모델 미설치 등 런타임 오류 시 로컬 builtin으로 안전 폴백
                backend = "builtin"
        elif backend == "sentence_transformers":
            try:
                vecs = self._embed_st(text_list)
                return vecs, f"sentence_transformers:{self.ai_cfg.local_st_model}"
            except Exception:
                backend = "builtin"

        return [builtin_embed_text(t) for t in text_list], "builtin:multilingual-hybrid-512"

    def _embed_ollama(self, texts: list[str]) -> list[np.ndarray]:
        if not self._can_use_ollama_url():
            raise PermissionError("외부 AI API 호출이 안전 정책에 의해 차단되었습니다.")
        url = f"{self.ai_cfg.ollama_base_url}/api/embed"
        resp = httpx.post(
            url,
            json={"model": self.ai_cfg.embedding_model, "input": [t[:4000] for t in texts]},
            timeout=30.0,
        )
        resp.raise_for_status()
        data = resp.json()
        embeddings = data.get("embeddings")
        if not embeddings:
            raise ValueError("Ollama embed 응답에 embeddings가 없습니다.")
        results: list[np.ndarray] = []
        for emb in embeddings:
            arr = np.asarray(emb, dtype=np.float32)
            n = float(np.linalg.norm(arr))
            if n > 1e-8:
                arr = arr / n
            results.append(arr)
        return results

    def backend_signature(self) -> str:
        """캐시 호환성 검증용 정확한 백엔드+모델 시그니처."""
        backend = self.resolve_backend()
        if backend == "ollama":
            return f"ollama:{self.ai_cfg.embedding_model}"
        if backend == "sentence_transformers":
            return f"sentence_transformers:{self.ai_cfg.local_st_model}"
        return "builtin:multilingual-hybrid-512"

    def _embed_st(self, texts: list[str]) -> list[np.ndarray]:
        from sentence_transformers import SentenceTransformer

        if self._st_model is None:
            self._st_model = SentenceTransformer(
                self.ai_cfg.local_st_model,
                local_files_only=not self.safety_cfg.allow_external_api,
            )
        embs = self._st_model.encode(
            [t[:4000] for t in texts], normalize_embeddings=True, show_progress_bar=False
        )
        return [np.asarray(e, dtype=np.float32) for e in embs]


def build_file_embedding_input(filename: str, parent_dir: str, text: str, keywords: list[str]) -> str:
    """파일명 + 경로 힌트 + 키워드 + 본문 앞부분을 조합해 임베딩 입력 문자열 생성."""
    parent_tail = "/".join(parent_dir.replace("\\", "/").split("/")[-2:])
    kw_str = " ".join(keywords[:15])
    return f"filename: {filename}\nfolder: {parent_tail}\nkeywords: {kw_str}\ncontent:\n{text[:3500]}"


class VectorIndex:
    """SQLite 저장 기반 NumPy 코사인 벡터 검색 인덱스 (필요 시 LanceDB 어댑터 확장 가능)."""

    def __init__(self, db: ProfileDatabase) -> None:
        self.db = db

    def upsert(self, file_id: str, vector: np.ndarray, backend: str) -> None:
        self.db.upsert_embedding(file_id, vector, backend)

    def get_all(self, file_ids: list[str] | None = None) -> dict[str, tuple[str, np.ndarray]]:
        return self.db.get_embeddings(file_ids)

    def search(
        self,
        query_vector: np.ndarray,
        top_k: int = 10,
        candidate_ids: list[str] | None = None,
    ) -> list[tuple[str, float]]:
        stored = self.db.get_embeddings(candidate_ids)
        scored: list[tuple[str, float]] = []
        for fid, (_, vec) in stored.items():
            if vec.shape != query_vector.shape:
                continue
            sim = cosine_similarity(query_vector, vec)
            scored.append((fid, sim))
        scored.sort(key=lambda x: x[1], reverse=True)
        return scored[:top_k]
