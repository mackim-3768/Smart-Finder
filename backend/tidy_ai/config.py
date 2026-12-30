"""TIDY AI 설정, 프로필 분리, 기본 Taxonomy 및 AI 프로바이더 구성."""

from __future__ import annotations

import ipaddress
import os
import re
from pathlib import Path
from typing import Literal
from urllib.parse import urlparse

from pydantic import BaseModel, Field, field_validator


class HybridWeights(BaseModel):
    """하이브리드 분류 점수 가중치 (합계 1.0으로 정규화하여 사용)."""

    content: float = Field(default=0.60, ge=0.0, le=1.0)
    filename: float = Field(default=0.20, ge=0.0, le=1.0)
    path: float = Field(default=0.10, ge=0.0, le=1.0)
    filetype: float = Field(default=0.05, ge=0.0, le=1.0)
    recency: float = Field(default=0.05, ge=0.0, le=1.0)

    def normalized(self) -> "HybridWeights":
        total = self.content + self.filename + self.path + self.filetype + self.recency
        if total <= 0:
            return HybridWeights()
        return HybridWeights(
            content=self.content / total,
            filename=self.filename / total,
            path=self.path / total,
            filetype=self.filetype / total,
            recency=self.recency / total,
        )


class CategoryRule(BaseModel):
    """프로필별 기본 프로젝트/카테고리 프로토타입 정의."""

    folder: str
    description: str
    keywords: list[str] = Field(default_factory=list)
    extensions: list[str] = Field(default_factory=list)


class SafetyConfig(BaseModel):
    """개발자 PC 보호를 위한 안전장치 설정."""

    protect_git_repos: bool = True
    protect_sync_folders: bool = True
    follow_symlinks: bool = False
    exclude_sensitive_content: bool = True
    allow_external_api: bool = False
    dry_run_default: bool = True
    allow_auto_delete: bool = False  # 원본 파일 자동 삭제는 절대 비활성화
    max_file_size_mb: int = Field(default=200, ge=1, le=2048)
    extra_excluded_dirs: list[str] = Field(default_factory=list)


class AIProviderConfig(BaseModel):
    """로컬 AI 엔진(임베딩 / Local LLM / OCR) 설정."""

    embedding_backend: Literal["auto", "builtin", "ollama", "sentence_transformers"] = "auto"
    embedding_model: str = "bge-m3"
    local_st_model: str = "intfloat/multilingual-e5-small"
    llm_backend: Literal["auto", "builtin", "ollama"] = "auto"
    llm_model: str = "qwen3:4b"
    ollama_base_url: str = "http://127.0.0.1:11434"
    ocr_enabled: bool = True
    ocr_languages: str = "kor+eng"
    vector_backend: Literal["sqlite_numpy", "lancedb"] = "sqlite_numpy"

    @field_validator("ollama_base_url")
    @classmethod
    def validate_ollama_url(cls, value: str) -> str:
        value = value.strip().rstrip("/")
        if not value:
            return "http://127.0.0.1:11434"
        parsed = urlparse(value)
        if parsed.scheme not in ("http", "https"):
            raise ValueError("Ollama URL must start with http:// or https://")
        return value


class TidySettings(BaseModel):
    """프로필별 전체 설정."""

    profile: str = "work"
    language: Literal["en", "ko"] = "en"
    auto_threshold: float = Field(default=85.0, ge=0.0, le=100.0)
    review_folder: str = "99. Review"
    enable_filename_standardization: bool = False
    auto_sync_enabled: bool = True
    max_indexed_files: int = Field(default=10000, ge=500, le=20000)
    cluster_granularity: Literal["compact", "balanced", "detailed"] = "balanced"
    min_cluster_size: int = Field(default=3, ge=2, le=15)
    group_git_projects: bool = True
    evolution_interval_minutes: int = Field(default=3, ge=0, le=120)
    watched_source_dirs: list[str] = Field(default_factory=list)
    weights: HybridWeights = Field(default_factory=HybridWeights)
    safety: SafetyConfig = Field(default_factory=SafetyConfig)
    ai: AIProviderConfig = Field(default_factory=AIProviderConfig)
    categories: list[CategoryRule] = Field(default_factory=list)


def is_local_or_private_url(url: str) -> bool:
    """외부 인터넷 API 호출을 차단하기 위해 로컬/사설망/Tailscale 주소만 허용."""
    parsed = urlparse(url)
    host = (parsed.hostname or "").lower()
    if host in ("localhost", "127.0.0.1", "::1", "host.docker.internal"):
        return True
    if host.endswith(".local") or host.endswith(".ts.net"):
        return True
    try:
        ip = ipaddress.ip_address(host)
        if ip.is_unspecified:
            return False
        # RFC1918 private, loopback, link-local, Tailscale CGNAT (100.64.0.0/10)
        cgnat = ipaddress.ip_network("100.64.0.0/10")
        return ip.is_private or ip.is_loopback or ip.is_link_local or (
            isinstance(ip, ipaddress.IPv4Address) and ip in cgnat
        )
    except ValueError:
        return False


def sanitize_profile_name(profile: str) -> str:
    cleaned = re.sub(r"[^a-zA-Z0-9_-]+", "_", profile.strip().lower()).strip("_")
    return cleaned or "default"


def get_data_root() -> Path:
    """크로스 플랫폼 TIDY AI 데이터 저장 경로."""
    env_dir = os.environ.get("TIDY_AI_DATA_DIR")
    if env_dir:
        root = Path(env_dir).expanduser().resolve()
    else:
        root = (Path.home() / ".tidy_ai").resolve()
    root.mkdir(parents=True, exist_ok=True)
    return root


def get_profile_dir(profile: str) -> Path:
    safe_profile = sanitize_profile_name(profile)
    pdir = get_data_root() / "profiles" / safe_profile
    pdir.mkdir(parents=True, exist_ok=True)
    return pdir


def default_categories_for_profile(profile: str) -> list[CategoryRule]:
    """프로필별 기본 카테고리 체계 (회사/개인 인덱스 분리)."""
    safe = sanitize_profile_name(profile)
    if safe == "personal":
        return [
            CategoryRule(
                folder="01. Personal/Photos",
                description="개인 사진, 카메라 촬영 이미지, 여행 및 일상 사진",
                keywords=["photo", "img", "camera", "여행", "사진", "가족", "일상", "dcim", "jpeg"],
                extensions=[".jpg", ".jpeg", ".heic", ".raw", ".dng"],
            ),
            CategoryRule(
                folder="01. Personal/Screenshots",
                description="화면 캡처, 스크린샷, UI 캡처 이미지",
                keywords=["screenshot", "스크린샷", "캡처", "capture", "screen", "화면"],
                extensions=[".png", ".webp"],
            ),
            CategoryRule(
                folder="02. Personal/Documents",
                description="개인 문서, 이력서, 계약서, 영수증, 세금, 금융 문서",
                keywords=["이력서", "resume", "계약서", "영수증", "세금", "보험", "부동산", "증명서", "금융"],
                extensions=[".pdf", ".docx", ".hwpx", ".hwp", ".xlsx"],
            ),
            CategoryRule(
                folder="03. Development/Projects",
                description="개인 개발 소스코드, 스크립트, 설정, 아키텍처 메모",
                keywords=["python", "typescript", "react", "docker", "api", "script", "개발", "코드", "cli"],
                extensions=[".py", ".ts", ".tsx", ".js", ".json", ".yaml", ".md"],
            ),
            CategoryRule(
                folder="04. Archive/Installers",
                description="설치 파일, 압축 패키지, 유틸리티 도구",
                keywords=["installer", "setup", "release", "zip", "dmg", "exe", "msi", "tool"],
                extensions=[".zip", ".tar", ".gz", ".dmg", ".exe", ".msi"],
            ),
        ]

    # 기본 work / default 프로필 (기획서 시나리오 반영)
    return [
        CategoryRule(
            folder="01. ThunderSoft/Samsung/AI Portal",
            description="삼성전자 Exynos AI Portal 기획, 개선안, 보고서, 아키텍처 문서",
            keywords=[
                "exynos", "portal", "eco", "ai portal", "포털", "개선안", "기획", "보고",
                "thundersoft", "삼성", "samsung", "s.lsi", "slsi",
            ],
            extensions=[".pptx", ".pdf", ".docx"],
        ),
        CategoryRule(
            folder="01. ThunderSoft/Samsung/Security",
            description="삼성 보안점검, PQC 암호자산 조사표, AWS 보안 이행점검, 접근제어, 보안정책",
            keywords=[
                "pqc", "암호자산", "보안", "security", "이행점검", "체크리스트", "aws",
                "취약점", "접근제어", "감사", "audit", "조사표", "방화벽", "ssl", "tls",
            ],
            extensions=[".xlsx", ".pdf", ".docx", ".pptx"],
        ),
        CategoryRule(
            folder="01. ThunderSoft/Samsung/Device Farm",
            description="Samsung Device Farm CLI, SDK 릴리스, 배포 패키지, 테스트 장비 연동",
            keywords=[
                "devicefarm", "device farm", "cli", "release", "sdk", "빌드", "배포",
                "android", "adb", "단말", "테스트팜",
            ],
            extensions=[".zip", ".tar", ".gz", ".apk", ".whl", ".md"],
        ),
        CategoryRule(
            folder="01. ThunderSoft/Samsung/Meetings",
            description="삼성전자 S.LSI, ASA AWS 이관, 주간 회의록, 미팅 노트, 협의 결과",
            keywords=[
                "회의록", "meeting", "minutes", "asa", "이관", "논의", "협의", "안건",
                "참석자", "action item", "주간회의", "삼성전자", "s.lsi",
            ],
            extensions=[".docx", ".md", ".txt", ".pdf", ".hwpx"],
        ),
        CategoryRule(
            folder="02. YONLAB/Care-Light",
            description="와이온랩 Care-Light 학교폭력 예방 AI, 사업 제안서, 정부과제, 사업계획서",
            keywords=[
                "yonlab", "와이온랩", "care-light", "carelight", "학교폭력", "예방",
                "제안서", "사업계획서", "정부과제", "r&d", "교육청", "학생", "안전",
            ],
            extensions=[".pdf", ".pptx", ".docx", ".hwpx", ".hwp"],
        ),
        CategoryRule(
            folder="02. YONLAB/Watch",
            description="와이온랩 스마트워치, 웨어러블, 기술검토, 센서, BLE 연동, 펌웨어",
            keywords=[
                "watch", "워치", "웨어러블", "wearable", "기술검토", "센서", "ble",
                "심박", "배터리", "펌웨어", "yonlab", "와이온랩",
            ],
            extensions=[".pdf", ".docx", ".pptx", ".md"],
        ),
        CategoryRule(
            folder="03. Personal/Screenshots",
            description="화면 캡처, 스크린샷, 에러 캡처, UI 화면 이미지",
            keywords=["스크린샷", "screenshot", "capture", "캡처", "screen"],
            extensions=[".png", ".webp"],
        ),
        CategoryRule(
            folder="03. Personal/Photos",
            description="개인 사진, 카메라 원본 사진, 일상 이미지",
            keywords=["img_", "dsc_", "photo", "camera", "사진", "여행"],
            extensions=[".jpg", ".jpeg", ".heic"],
        ),
        CategoryRule(
            folder="04. Development/SDK & Tools",
            description="개발 도구, 스크립트, SDK, 코드, 인프라 설정 파일",
            keywords=[
                "sdk", "tool", "python", "typescript", "fastapi", "react", "docker",
                "terraform", "kubernetes", "script", "api", "개발", "소스",
            ],
            extensions=[".py", ".ts", ".tsx", ".js", ".sh", ".yaml", ".json", ".zip"],
        ),
    ]


def default_settings(profile: str = "work") -> TidySettings:
    safe = sanitize_profile_name(profile)
    return TidySettings(
        profile=safe,
        categories=default_categories_for_profile(safe),
    )
