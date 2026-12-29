"""개발자 PC 안전장치(Rule Engine) 및 크로스 플랫폼 경로 보안 유틸리티."""

from __future__ import annotations

import os
import re
import unicodedata
from pathlib import Path
from typing import Literal

from .config import SafetyConfig

# 스캔 제외 디렉토리 이름 (소문자 비교)
EXCLUDED_DIR_NAMES: set[str] = {
    "node_modules",
    ".venv",
    "venv",
    "env",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
    ".nox",
    ".gradle",
    ".cargo",
    ".rustup",
    ".npm",
    ".pnpm-store",
    ".yarn",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".terraform",
    ".git",
    ".svn",
    ".hg",
    ".ssh",
    ".aws",
    ".gnupg",
    ".kube",
    "$recycle.bin",
    "system volume information",
    ".trash",
    ".trashes",
    ".spotlight-v100",
    ".fseventsd",
    "docker_volumes",
    "docker-volumes",
    ".tidy_ai",
}

# macOS 번들/패키지 디렉토리 (내부를 풀어서 이동하면 앱 손상)
PROTECTED_BUNDLE_SUFFIXES: tuple[str, ...] = (
    ".app",
    ".pkg",
    ".framework",
    ".bundle",
    ".kext",
    ".xcodeproj",
    ".xcworkspace",
    ".photoslibrary",
)

# Windows / macOS / Linux 시스템 폴더 접두어 (정규화 후 비교)
SYSTEM_ROOT_PREFIXES: tuple[str, ...] = (
    "/system",
    "/library",
    "/applications",
    "/private/var/db",
    "/private/var/root",
    "/private/var/vm",
    "/private/var/run",
    "/private/var/log",
    "/private/etc",
    "/proc",
    "/sys",
    "/dev",
    "/etc",
    "/usr",
    "/bin",
    "/sbin",
    "/boot",
    "/lib",
    "/lib64",
    "/var/lib/docker",
    "/var/run",
    "/root",
    "/run",
    "/snap",
    "c:/windows",
    "c:/program files",
    "c:/program files (x86)",
    "c:/programdata",
    "c:/recovery",
)

def _dynamic_system_prefixes() -> tuple[str, ...]:
    prefixes = list(SYSTEM_ROOT_PREFIXES)
    for env_key in ("SystemRoot", "WINDIR", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"):
        val = os.environ.get(env_key)
        if val:
            norm = Path(val).as_posix().lower().rstrip("/")
            if norm and norm not in prefixes:
                prefixes.append(norm)
    return tuple(prefixes)

# 클라우드 동기화 폴더 식별 키워드 (기본 읽기 전용)
SYNC_FOLDER_MARKERS: tuple[str, ...] = (
    "onedrive",
    "google drive",
    "googledrive",
    "dropbox",
    "icloud drive",
    "mobile documents",
    "cloudstorage",
    "box sync",
)

# 민감 파일 (내용 추출 및 임베딩 제외)
SENSITIVE_FILENAMES: set[str] = {
    ".env",
    ".env.local",
    ".env.production",
    ".env.development",
    ".env.staging",
    "id_rsa",
    "id_ed25519",
    "id_ecdsa",
    "id_dsa",
    "authorized_keys",
    "known_hosts",
    "credentials",
    "credentials.json",
    "secrets.json",
    "secrets.yaml",
    "secrets.yml",
    ".npmrc",
    ".pypirc",
    ".netrc",
    ".pgpass",
    "kubeconfig",
    "terraform.tfstate",
    "terraform.tfstate.backup",
    "token.json",
}

SENSITIVE_EXTENSIONS: set[str] = {
    ".pem",
    ".key",
    ".p12",
    ".pfx",
    ".jks",
    ".keystore",
    ".crt",
    ".cer",
    ".der",
    ".kdbx",
    ".ovpn",
    ".ppk",
    ".gpg",
    ".tfvars",
    ".tfstate",
}

# AI/ML 모델 토크나이저 메타 파일 (민감 토큰 오탐 방지)
SAFE_ML_TOKENIZER_FILES: set[str] = {
    "tokenizer.json",
    "tokenizer_config.json",
    "special_tokens_map.json",
    "added_tokens.json",
    "vocab.json",
}

SENSITIVE_PATTERNS: tuple[re.Pattern[str], ...] = (
    re.compile(r"^\.env(\..+)?$", re.IGNORECASE),
    re.compile(r"(secret|credential|private[_-]?key|service[_-]?account|token).*\.(json|ya?ml|toml|txt|ini)$", re.IGNORECASE),
)

# Windows 예약 파일명
WINDOWS_RESERVED_NAMES: set[str] = {
    "CON", "PRN", "AUX", "NUL",
    *(f"COM{i}" for i in range(1, 10)),
    *(f"LPT{i}" for i in range(1, 10)),
}

INVALID_FILENAME_CHARS = re.compile(r'[<>:"/\\|?*\x00-\x1f]')


def normalize_text_nfc(text: str) -> str:
    """macOS(NFD)와 Windows/Linux(NFC) 간 한글 파일명 차이를 NFC로 통일."""
    return unicodedata.normalize("NFC", text)


def normalize_posix_lower(path: Path) -> str:
    return path.as_posix().lower()


def is_system_path(path: Path) -> bool:
    norm = normalize_posix_lower(path.resolve())
    for prefix in _dynamic_system_prefixes():
        if norm == prefix or norm.startswith(prefix + "/"):
            return True
    # 임의 드라이브의 Windows 시스템 폴더 (예: D:/Windows, D:/Program Files)
    if re.match(r"^[a-z]:/(windows|program files|program files \(x86\)|programdata|recovery)(/|$)", norm):
        return True
    # Docker 볼륨 패턴
    parts_lower = {p.lower() for p in path.parts}
    if "docker" in parts_lower and ("volumes" in parts_lower or "overlay2" in parts_lower):
        return True
    return False


def is_sync_folder(path: Path) -> bool:
    norm = normalize_posix_lower(path)
    return any(marker in norm for marker in SYNC_FOLDER_MARKERS)


def is_git_repository_dir(directory: Path) -> bool:
    """디렉토리가 .git을 포함하면 프로젝트 루트로 간주."""
    try:
        return (directory / ".git").exists()
    except OSError:
        return False


def has_git_ancestor(path: Path, stop_at: Path | None = None) -> bool:
    """파일이 git 저장소 내부에 있는지 확인."""
    current = path.parent if path.is_file() else path
    stop_resolved = stop_at.resolve() if stop_at else None
    try:
        current_resolved = current.resolve()
    except OSError:
        return False

    while True:
        if is_git_repository_dir(current_resolved):
            return True
        if stop_resolved and current_resolved == stop_resolved:
            break
        parent = current_resolved.parent
        if parent == current_resolved:
            break
        current_resolved = parent
    return False


def is_sensitive_file(path: Path) -> bool:
    """`.env`, 인증키, 인증서, 시크릿 설정 파일 등 민감 파일 탐지."""
    name = normalize_text_nfc(path.name)
    name_lower = name.lower()
    ext_lower = path.suffix.lower()
    parts_lower = {p.lower() for p in path.parts}

    if parts_lower & {".ssh", ".aws", ".gnupg", ".kube"}:
        return True
    if ".docker" in parts_lower and name_lower == "config.json":
        return True
    if name_lower in SENSITIVE_FILENAMES:
        return True
    if ext_lower in SENSITIVE_EXTENSIONS:
        return True
    if name_lower in SAFE_ML_TOKENIZER_FILES:
        return False
    for pattern in SENSITIVE_PATTERNS:
        if pattern.search(name):
            return True
    return False


def is_hidden_cache_path(path: Path) -> bool:
    """숨김 디렉토리/파일(.agent-browser, .android, .cache 등) 여부 판단 (데모 샌드박스는 예외)."""
    posix = path.as_posix()
    if "/.tidy_ai/demo_sandbox/" in posix or posix.endswith("/.tidy_ai/demo_sandbox"):
        return False
    for part in path.parts:
        if part.startswith(".") and part not in (".", ".."):
            return True
    return False


def check_dir_exclusion(
    directory: Path,
    safety: SafetyConfig,
    *,
    skip_hidden: bool = False,
) -> tuple[bool, str, Literal["git_project", "excluded_dir", "system_dir", "symlink", "sync_folder"] | None]:
    """디렉토리 진입 전 안전 규칙 검사."""
    if not safety.follow_symlinks and directory.is_symlink():
        return True, "심볼릭 링크 제외 정책", "symlink"

    name_lower = directory.name.lower()
    extra = {d.lower() for d in safety.extra_excluded_dirs}

    if skip_hidden and directory.name.startswith("."):
        return True, f"숨김 디렉토리 제외 ({directory.name})", "excluded_dir"

    if name_lower in EXCLUDED_DIR_NAMES or name_lower in extra:
        return True, f"제외 디렉토리 정책 ({directory.name})", "excluded_dir"

    if any(name_lower.endswith(suffix) for suffix in PROTECTED_BUNDLE_SUFFIXES):
        return True, f"앱/패키지 번들 보호 ({directory.name})", "excluded_dir"

    if is_system_path(directory):
        return True, "OS 시스템 폴더 보호", "system_dir"

    if safety.protect_git_repos and is_git_repository_dir(directory):
        return True, "Git 프로젝트 내부 이동 금지 정책", "git_project"

    return False, "", None


def check_file_exclusion(
    file_path: Path,
    safety: SafetyConfig,
    *,
    allow_large_metadata: bool = False,
) -> tuple[
    bool,
    str,
    Literal["git_project", "excluded_dir", "system_dir", "sensitive", "symlink", "sync_folder", "too_large", "unreadable"] | None,
]:
    """개별 파일 안전 규칙 검사."""
    if not safety.follow_symlinks and file_path.is_symlink():
        return True, "심볼릭 링크 제외 정책", "symlink"

    name = file_path.name
    if name in (".DS_Store", "Thumbs.db", "desktop.ini") or name.startswith("~$"):
        return True, "OS/임시 메타 파일 제외", "excluded_dir"

    if is_system_path(file_path):
        return True, "OS 시스템 경로 보호", "system_dir"

    if safety.exclude_sensitive_content and is_sensitive_file(file_path):
        return True, "민감 파일(.env/인증키/인증서) 내용 분석 제외", "sensitive"

    if name.startswith(".") and not is_sensitive_file(file_path):
        return True, f"숨김 파일 제외 ({name})", "excluded_dir"

    try:
        size = file_path.stat().st_size
    except OSError as exc:
        return True, f"파일 읽기 불가: {exc}", "unreadable"

    if not allow_large_metadata and size > safety.max_file_size_mb * 1024 * 1024:
        return True, f"최대 분석 크기({safety.max_file_size_mb}MB) 초과", "too_large"

    return False, "", None


def sanitize_filename(name: str, fallback: str = "untitled") -> str:
    """Windows/macOS/Linux 모든 OS에서 안전한 파일명 생성 (확장자 보존 및 이중 확장자 예약어 방지)."""
    clean = normalize_text_nfc(name).strip()
    clean = INVALID_FILENAME_CHARS.sub("_", clean)
    clean = re.sub(r"\s+", " ", clean).strip(". ")
    if not clean:
        clean = fallback

    # 확장자 보존 절단 (최대 180자)
    p = Path(clean)
    ext = p.suffix
    if ext and len(ext) <= 20 and p.stem:
        max_stem = max(1, 180 - len(ext))
        stem_part = p.stem[:max_stem].rstrip(". ")
        clean = (stem_part or fallback) + ext
    else:
        clean = clean[:180].rstrip(". ") or fallback

    # Windows 예약어는 첫 '.' 앞 베이스 이름으로 검사 (예: CON.tar.gz -> _CON.tar.gz)
    first_segment = clean.split(".", 1)[0].strip().upper()
    if first_segment in WINDOWS_RESERVED_NAMES:
        clean = f"_{clean}"
    return clean


def sanitize_relative_folder(folder: str) -> str:
    """Path traversal(`..`)을 차단하고 OS 안전 상대 폴더 경로를 반환."""
    parts = re.split(r"[/\\]+", folder.strip())
    safe_parts: list[str] = []
    for part in parts:
        part = part.strip()
        if not part or part in (".", ".."):
            continue
        safe_part = sanitize_filename(part, fallback="Misc")
        safe_parts.append(safe_part)
    return "/".join(safe_parts) if safe_parts else "99. Review"


def ensure_within_root(target_path: Path, root_dir: Path) -> Path:
    """대상 경로가 지정된 루트 디렉토리 내부에 있는지 엄격히 검증."""
    resolved_root = root_dir.resolve()
    resolved_target = target_path.resolve()
    try:
        resolved_target.relative_to(resolved_root)
    except ValueError as exc:
        raise ValueError(f"대상 경로가 허용된 루트 밖을 가리킵니다: {resolved_target}") from exc
    return resolved_target


def restrict_file_permissions(path: Path) -> None:
    """POSIX 환경에서 DB/인덱스 파일 권한을 소유자 전용(0600)으로 제한."""
    if os.name == "posix" and path.exists():
        try:
            os.chmod(path, 0o600)
        except OSError:
            pass
