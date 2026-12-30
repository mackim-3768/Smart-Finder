"""Local LLM 어댑터(Ollama Qwen3 등) 및 내장 지능형 폴더명·표준 파일명 생성기."""

from __future__ import annotations

import json
import re
from collections import Counter
from pathlib import Path

import httpx

from .config import AIProviderConfig, SafetyConfig, is_local_or_private_url
from .models import FileRecord
from .safety import normalize_text_nfc, sanitize_filename, sanitize_relative_folder

DATE_PATTERNS: tuple[re.Pattern[str], ...] = (
    re.compile(r"(20\d{2})[-._/]?(0[1-9]|1[0-2])[-._/]?(0[1-9]|[12]\d|3[01])"),
)

VERSION_PATTERNS: tuple[re.Pattern[str], ...] = (
    re.compile(r"(?:^|[_\-\s.])(v\d+(?:\.\d+)?|rev\d+)(?:$|[_\-\s.(])", re.IGNORECASE),
)

NOISY_STEM_PATTERNS: tuple[re.Pattern[str], ...] = (
    re.compile(r"\(\d+\)$"),
    re.compile(r"[_\-\s]*(최종|진짜최종|final|copy|복사본|사본|수정본|draft)+", re.IGNORECASE),
    re.compile(r"[_\-\s]*(v\d+(?:\.\d+)?|rev\d+)$", re.IGNORECASE),
)


class LocalLLMHelper:
    """임베딩/클러스터링이 묶은 그룹에 의미 있는 폴더명과 파일명을 추천."""

    def __init__(self, ai_cfg: AIProviderConfig, safety_cfg: SafetyConfig) -> None:
        self.ai_cfg = ai_cfg
        self.safety_cfg = safety_cfg
        self._backend_cache: str | None = None

    def _can_use_ollama(self) -> bool:
        if not self.safety_cfg.allow_external_api and not is_local_or_private_url(self.ai_cfg.ollama_base_url):
            return False
        try:
            r = httpx.get(f"{self.ai_cfg.ollama_base_url}/api/tags", timeout=1.0)
            return r.status_code == 200
        except Exception:
            return False

    def resolve_backend(self) -> str:
        if self._backend_cache is not None:
            return self._backend_cache
        if self.ai_cfg.llm_backend == "builtin":
            self._backend_cache = "builtin:keyphrase-namer"
        elif self.ai_cfg.llm_backend in ("auto", "ollama") and self._can_use_ollama():
            self._backend_cache = f"ollama:{self.ai_cfg.llm_model}"
        else:
            self._backend_cache = "builtin:keyphrase-namer"
        return self._backend_cache

    def name_cluster(self, records: list[FileRecord], cluster_idx: int) -> tuple[str, str]:
        """군집화된 파일 목록을 보고 계층 폴더명과 생성 근거를 반환."""
        backend = self.resolve_backend()
        if backend.startswith("ollama:"):
            try:
                folder, reason = self._name_cluster_ollama(records)
                if folder:
                    return sanitize_relative_folder(folder), reason
            except Exception:
                pass

        return self._name_cluster_builtin(records, cluster_idx)

    def _name_cluster_ollama(self, records: list[FileRecord]) -> tuple[str, str]:
        sample_lines = []
        for rec in records[:6]:
            sample_lines.append(
                f"- {rec.filename} | keywords: {', '.join(rec.keywords[:6])} | preview: {rec.text_preview[:120]}"
            )
        prompt = (
            "다음 로컬 파일들은 의미적으로 유사한 하나의 그룹입니다. "
            "가장 적합한 2단계 계층 폴더 경로(예: 'Auto/Samsung_Security' 또는 'Auto/YONLAB_제안서')를 "
            "JSON으로만 답하세요: {\"folder\": \"...\", \"reason\": \"...\"}\n\n"
            + "\n".join(sample_lines)
        )
        resp = httpx.post(
            f"{self.ai_cfg.ollama_base_url}/api/generate",
            json={
                "model": self.ai_cfg.llm_model,
                "prompt": prompt,
                "stream": False,
                "format": "json",
            },
            timeout=25.0,
        )
        resp.raise_for_status()
        raw = resp.json().get("response", "{}")
        parsed = json.loads(raw)
        folder = str(parsed.get("folder", "")).strip()
        reason = str(parsed.get("reason", "Local LLM이 군집 내용을 해석해 폴더명을 추천함")).strip()
        return folder, reason

    def _name_cluster_builtin(self, records: list[FileRecord], cluster_idx: int) -> tuple[str, str]:
        noisy_cluster_tokens = {
            "bool", "int", "float", "str", "bin", "png", "jpg", "jpeg", "gif", "webp",
            "pdf", "docx", "pptx", "xlsx", "txt", "json", "yaml", "yml", "csv", "zip",
            "tmp", "temp", "data", "file", "files", "true", "false", "null", "none",
            "image", "img", "var", "def", "class", "return", "import", "from", "const",
            "type", "index", "config", "item", "items", "value", "values", "name", "path",
            "new", "old", "test", "copy", "default", "output", "input", "result", "log",
            "hdr", "pro", "snc", "npy", "trk", "onnx", "back_end",
        }

        def _is_clean_topic_token(tok: str) -> bool:
            low = tok.strip().lower()
            if len(low) < 2 or len(low) > 22:
                return False
            if low in noisy_cluster_tokens:
                return False
            if low.isdigit():
                return False
            # 기계 생성 해시/버전성 긴 토큰(언더바 2개 이상 + 숫자 혼재) 제외
            if low.count("_") >= 2 and any(ch.isdigit() for ch in low):
                return False
            if re.fullmatch(r"[0-9a-f]{8,}", low):
                return False
            return True

        kw_counter: Counter[str] = Counter()
        mime_counter: Counter[str] = Counter()
        for rec in records:
            mime_counter[rec.mime_group] += 1
            for kw in rec.keywords[:8]:
                if _is_clean_topic_token(kw):
                    kw_counter[kw] += 1

        top_kws = [kw for kw, _ in kw_counter.most_common(2)]
        top_mime = mime_counter.most_common(1)[0][0] if mime_counter else "other"
        mime_label = {
            "presentation": "Slides",
            "document": "Docs",
            "spreadsheet": "Sheets",
            "image": "Images",
            "code": "Code",
            "git_project": "Projects",
            "archive": "Archives",
            "text": "Notes",
        }.get(top_mime, "Files")

        if len(top_kws) >= 2:
            folder = f"05. Auto Clusters/{top_kws[0]}_{top_kws[1]}"
        elif len(top_kws) == 1:
            folder = f"05. Auto Clusters/{top_kws[0]}_{mime_label}"
        else:
            folder = f"05. Auto Clusters/{mime_label}_{cluster_idx + 1}"

        reason = f"유사 파일 {len(records)}개 군집화 (핵심 키워드: {', '.join(top_kws) or mime_label})"
        return sanitize_relative_folder(folder), reason


def recommend_standard_filename(record: FileRecord, target_folder: str) -> str | None:
    """날짜·프로젝트·버전 근거가 확인되는 경우에만 표준 파일명을 추천 (기획서 9장 규칙 준수)."""
    ext = record.extension
    stem = normalize_text_nfc(Path(record.filename).stem)

    # 1) 날짜 근거 확인 (파일명 또는 본문 앞부분에서만 추출 — 근거 없으면 삽입 안 함!)
    date_token: str | None = None
    for candidate_source in (stem, record.extracted_text[:400]):
        for pat in DATE_PATTERNS:
            m = pat.search(candidate_source)
            if m:
                date_token = f"{m.group(1)}{m.group(2)}{m.group(3)}"
                break
        if date_token:
            break

    # 2) 버전 근거 확인 (파일명에서만 명확한 버전 토큰 확인)
    version_token: str | None = None
    for pat in VERSION_PATTERNS:
        m = pat.search(stem)
        if m:
            version_token = m.group(1).lower()
            break

    # 3) 프로젝트/카테고리 태그 도출
    folder_parts = [p for p in target_folder.split("/") if p and not p.startswith("99.")]
    project_tag = ""
    if folder_parts:
        raw_tag = re.sub(r"^\d+\.\s*", "", folder_parts[-1]).strip()
        project_tag = re.sub(r"[^가-힣A-Za-z0-9]+", "", raw_tag)[:16]

    # 4) 주제 핵심어 정제
    cleaned_stem = stem
    for pat in NOISY_STEM_PATTERNS:
        cleaned_stem = pat.sub("", cleaned_stem)
    cleaned_stem = re.sub(r"20\d{2}[-._/]?\d{2}[-._/]?\d{2}", "", cleaned_stem)
    cleaned_stem = re.sub(r"[\s_\-]+", "_", cleaned_stem).strip("_")

    generic_names = {"회의록", "제안서", "문서", "다운로드", "download", "무제", "untitled", "img", "스크린샷"}
    if not cleaned_stem or cleaned_stem.lower() in generic_names or cleaned_stem.lower().startswith(("img_", "다운로드", "최종")):
        # 본문 키워드에서 주제어 보강
        topic_kws = [
            kw for kw in record.keywords
            if kw.lower() != project_tag.lower() and len(kw) >= 2
        ][:2]
        if topic_kws:
            cleaned_stem = "_".join(topic_kws)
        elif not cleaned_stem:
            cleaned_stem = "Document"

    parts: list[str] = []
    if date_token:
        parts.append(date_token)
    if project_tag and project_tag.lower() not in cleaned_stem.lower():
        parts.append(project_tag)
    parts.append(cleaned_stem[:40])
    if version_token and version_token not in cleaned_stem.lower():
        parts.append(version_token)

    recommended = sanitize_filename("_".join(parts) + ext)
    if recommended == record.filename:
        return None
    return recommended
