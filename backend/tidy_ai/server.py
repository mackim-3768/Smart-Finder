"""TIDY AI FastAPI 서버 — Local First REST API, 보안 강화 SPA 서빙, OS 탐색기 연동."""

from __future__ import annotations

import os
import platform
import string
import subprocess
import sys
import threading
from contextlib import asynccontextmanager
from pathlib import Path
from typing import Literal

from fastapi import FastAPI, HTTPException, Query
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import FileResponse
from fastapi.staticfiles import StaticFiles
from pydantic import BaseModel, Field

from . import __version__
from .bg_indexer import BackgroundAutoIndexer
from .config import TidySettings, get_data_root, sanitize_profile_name
from .db import ProfileDatabase
from .demo_seed import create_demo_workspace
from .embeddings import EmbeddingEngine
from .evolution import list_evolution_history, run_evolution_pass
from .file_ops import apply_plan, rollback_batch
from .llm import LocalLLMHelper
from .planner import (
    build_organization_plan,
    bulk_update_plan_items,
    update_plan_item_override,
    update_plan_threshold,
)
from .rag import index_directory_for_rag, rag_query
from .safety import (
    PROTECTED_BUNDLE_SUFFIXES,
    ensure_within_root,
    has_git_ancestor,
    is_git_repository_dir,
    is_sensitive_file,
    is_sync_folder,
    is_system_path,
    normalize_text_nfc,
    sanitize_filename,
)
from .search import semantic_search
from .virtual_tree import (
    build_virtual_tree,
    load_or_build_virtual_tree,
    move_file_in_virtual_tree,
    rename_virtual_folder,
)
from .watcher import FolderWatcherManager

watcher_manager = FolderWatcherManager()
auto_indexer = BackgroundAutoIndexer()


@asynccontextmanager
async def _lifespan(_app: FastAPI):
    # Uvicorn이 포트를 즉시 연 뒤 백그라운드 스레드에서 자동 인덱싱·Watchdog 시작
    # (macOS TCC 권한 팝업이 서버 기동을 막지 않도록 반드시 비동기 지연 실행)
    startup_timer: threading.Timer | None = None
    if os.environ.get("TIDY_AI_DISABLE_AUTO_SYNC") != "1":
        def _kickoff_sync() -> None:
            try:
                db = ProfileDatabase("work")
                if db.load_settings().auto_sync_enabled:
                    auto_indexer.start_background_sync("work")
            except Exception:
                pass

        startup_timer = threading.Timer(1.2, _kickoff_sync)
        startup_timer.daemon = True
        startup_timer.start()
    try:
        yield
    finally:
        if startup_timer is not None:
            startup_timer.cancel()
        watcher_manager.stop()
        auto_indexer.stop()


app = FastAPI(
    title="Smart Finder — Local AI Finder for macOS",
    version=__version__,
    lifespan=_lifespan,
)

app.add_middleware(
    CORSMiddleware,
    allow_origins=[
        "http://localhost:5173",
        "http://127.0.0.1:5173",
        "http://localhost:8742",
        "http://127.0.0.1:8742",
        "http://localhost:1420",
        "tauri://localhost",
    ],
    allow_credentials=True,
    allow_methods=["*"],
    allow_headers=["*"],
)


# ---------- Request Models ----------


class PlanRequest(BaseModel):
    profile: str = "work"
    source_dir: str
    target_root: str
    mode: Literal["existing", "auto_cluster", "hybrid"] = "hybrid"
    threshold: float | None = Field(default=None, ge=0.0, le=100.0)
    organize_versions: bool = True


class ThresholdPatchRequest(BaseModel):
    threshold: float = Field(ge=0.0, le=100.0)


class PlanItemPatchRequest(BaseModel):
    target_folder: str | None = None
    use_standard_name: bool | None = None
    selected: bool | None = None
    record_user_feedback: bool = True


class BulkPlanUpdateRequest(BaseModel):
    item_ids: list[str]
    target_folder: str | None = None
    use_standard_name: bool | None = None
    selected: bool | None = None
    record_user_feedback: bool = True


class ApplyPlanRequest(BaseModel):
    item_ids: list[str] | None = None
    allow_sync_write: bool = False


class DemoCreateRequest(BaseModel):
    base_dir: str | None = None


class WatcherStartRequest(BaseModel):
    profile: str = "work"
    watch_dir: str
    target_root: str
    auto_move: bool = False


class RevealPathRequest(BaseModel):
    path: str


class RagQueryRequest(BaseModel):
    profile: str = "work"
    query: str = Field(min_length=1)
    top_k: int = Field(default=6, ge=1, le=20)
    path_prefix: str | None = None


class IndexDirRequest(BaseModel):
    profile: str = "work"
    path: str
    recursive: bool = True


class MkdirRequest(BaseModel):
    parent_path: str
    name: str
    profile: str = "work"


class RenameRequest(BaseModel):
    path: str
    new_name: str
    profile: str = "work"


class VirtualTreeRebuildRequest(BaseModel):
    profile: str = "work"
    scan_dirs: list[str] | None = None
    mode: Literal["hybrid", "auto_cluster"] = "hybrid"


class VirtualFolderRenameRequest(BaseModel):
    profile: str = "work"
    old_folder: str
    new_folder: str


class VirtualFileMoveRequest(BaseModel):
    profile: str = "work"
    file_id: str
    target_folder: str


class AutoSyncTriggerRequest(BaseModel):
    profile: str = "work"
    extra_dirs: list[str] | None = None
    mode: Literal["hybrid", "auto_cluster"] = "hybrid"


# ---------- Helpers ----------


def _get_db(profile: str) -> ProfileDatabase:
    return ProfileDatabase(sanitize_profile_name(profile))


def _list_profiles() -> list[str]:
    profiles_dir = get_data_root() / "profiles"
    found = {"work", "personal"}
    if profiles_dir.exists():
        for p in profiles_dir.iterdir():
            if p.is_dir():
                found.add(p.name)
    return sorted(found)


def _list_windows_drives() -> list[dict[str, str]]:
    drives: list[dict[str, str]] = []
    for letter in string.ascii_uppercase:
        root = Path(f"{letter}:\\")
        if root.exists():
            drives.append({"name": f"{letter}:\\", "path": str(root)})
    return drives


# ---------- Routes ----------


@app.get("/api/health")
def health(profile: str = Query(default="work")) -> dict:
    db = _get_db(profile)
    settings = db.load_settings()
    emb = EmbeddingEngine(settings.ai, settings.safety)
    llm = LocalLLMHelper(settings.ai, settings.safety)
    demo_base = get_data_root() / "demo_sandbox"
    return {
        "status": "ok",
        "version": __version__,
        "os": platform.system(),
        "profile": settings.profile,
        "profiles": _list_profiles(),
        "local_only": not settings.safety.allow_external_api,
        "embedding_backend": emb.backend_signature(),
        "llm_backend": llm.resolve_backend(),
        "watcher": watcher_manager.status(),
        "default_downloads": str((Path.home() / "Downloads").resolve()),
        "default_organized": str((Path.home() / "Organized").resolve()),
        "demo_sandbox": {
            "base_dir": str(demo_base),
            "source_dir": str(demo_base / "Downloads"),
            "target_root": str(demo_base / "Organized"),
            "exists": (demo_base / "Downloads").exists(),
        },
        "indexed_files_count": db.count_files(),
    }


@app.get("/api/profiles")
def get_profiles() -> dict:
    return {"profiles": _list_profiles()}


@app.get("/api/settings")
def get_settings(profile: str = Query(default="work")) -> TidySettings:
    db = _get_db(profile)
    return db.load_settings()


@app.put("/api/settings")
def put_settings(settings: TidySettings, profile: str = Query(default="work")) -> TidySettings:
    db = _get_db(profile)
    # 원본 자동 삭제는 시스템 불변 규칙으로 항상 차단
    settings.safety.allow_auto_delete = False
    return db.save_settings(settings)


@app.post("/api/demo/create")
def api_create_demo(req: DemoCreateRequest) -> dict:
    data_root = get_data_root().resolve()
    profiles_dir = (data_root / "profiles").resolve()
    if req.base_dir:
        candidate = Path(req.base_dir).expanduser().resolve()
        # API를 통한 임의 디렉토리·루트·프로필 DB 삭제 원천 차단
        try:
            ensure_within_root(candidate, data_root)
        except ValueError as exc:
            raise HTTPException(
                status_code=403,
                detail="데모 샌드박스는 TIDY AI 데이터 디렉토리 하위 경로에서만 생성할 수 있습니다.",
            ) from exc
        if candidate == data_root or candidate == profiles_dir or profiles_dir in candidate.parents:
            raise HTTPException(
                status_code=403,
                detail="데이터 루트 자체나 profiles DB 디렉토리는 데모 경로로 사용할 수 없습니다.",
            )
        base = candidate
    else:
        base = data_root / "demo_sandbox"

    try:
        paths = create_demo_workspace(base)
    except PermissionError as exc:
        raise HTTPException(status_code=403, detail=str(exc)) from exc
    return {"ok": True, **paths}


@app.post("/api/plan")
def api_create_plan(req: PlanRequest) -> dict:
    db = _get_db(req.profile)
    settings = db.load_settings()
    try:
        plan, scan_summary = build_organization_plan(
            source_dir=Path(req.source_dir),
            target_root=Path(req.target_root),
            settings=settings,
            db=db,
            mode=req.mode,
            threshold=req.threshold,
            organize_versions=req.organize_versions,
        )
    except FileNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    return {
        "plan": plan.model_dump(),
        "scan_summary": scan_summary.model_dump(),
    }


@app.get("/api/plans/latest")
def api_latest_plan(profile: str = Query(default="work")) -> dict:
    db = _get_db(profile)
    plan = db.get_latest_plan()
    return {"plan": plan.model_dump() if plan else None}


@app.get("/api/plans/{plan_id}")
def api_get_plan(plan_id: str, profile: str = Query(default="work")) -> dict:
    db = _get_db(profile)
    plan = db.get_plan(plan_id)
    if plan is None:
        raise HTTPException(status_code=404, detail="정리 계획을 찾을 수 없습니다.")
    return {"plan": plan.model_dump()}


@app.patch("/api/plans/{plan_id}/threshold")
def api_patch_threshold(
    plan_id: str,
    req: ThresholdPatchRequest,
    profile: str = Query(default="work"),
) -> dict:
    db = _get_db(profile)
    plan = db.get_plan(plan_id)
    if plan is None:
        raise HTTPException(status_code=404, detail="정리 계획을 찾을 수 없습니다.")
    updated = update_plan_threshold(plan, req.threshold, db)
    return {"plan": updated.model_dump()}


@app.patch("/api/plans/{plan_id}/items/{item_id}")
def api_patch_plan_item(
    plan_id: str,
    item_id: str,
    req: PlanItemPatchRequest,
    profile: str = Query(default="work"),
) -> dict:
    db = _get_db(profile)
    plan = db.get_plan(plan_id)
    if plan is None:
        raise HTTPException(status_code=404, detail="정리 계획을 찾을 수 없습니다.")
    try:
        updated = update_plan_item_override(
            plan=plan,
            item_id=item_id,
            db=db,
            target_folder=req.target_folder,
            use_standard_name=req.use_standard_name,
            selected=req.selected,
            record_user_feedback=req.record_user_feedback,
        )
    except KeyError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    return {"plan": updated.model_dump()}


@app.post("/api/plans/{plan_id}/bulk-update")
def api_bulk_update_plan_items(
    plan_id: str,
    req: BulkPlanUpdateRequest,
    profile: str = Query(default="work"),
) -> dict:
    db = _get_db(profile)
    plan = db.get_plan(plan_id)
    if plan is None:
        raise HTTPException(status_code=404, detail="정리 계획을 찾을 수 없습니다.")
    try:
        updated = bulk_update_plan_items(
            plan=plan,
            db=db,
            item_ids=req.item_ids,
            target_folder=req.target_folder,
            use_standard_name=req.use_standard_name,
            selected=req.selected,
            record_user_feedback=req.record_user_feedback,
        )
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    return {"plan": updated.model_dump()}


@app.post("/api/plans/{plan_id}/apply")
def api_apply_plan(
    plan_id: str,
    req: ApplyPlanRequest,
    profile: str = Query(default="work"),
) -> dict:
    db = _get_db(profile)
    settings = db.load_settings()
    plan = db.get_plan(plan_id)
    if plan is None:
        raise HTTPException(status_code=404, detail="정리 계획을 찾을 수 없습니다.")
    try:
        batch, updated_plan = apply_plan(
            plan=plan,
            settings=settings,
            db=db,
            item_ids=req.item_ids,
            allow_sync_write=req.allow_sync_write,
        )
    except PermissionError as exc:
        raise HTTPException(status_code=403, detail=str(exc)) from exc
    return {
        "batch": batch.model_dump(),
        "plan": updated_plan.model_dump(),
    }


@app.get("/api/batches")
def api_list_batches(profile: str = Query(default="work"), limit: int = Query(default=30, ge=1, le=200)) -> dict:
    db = _get_db(profile)
    return {"batches": [b.model_dump() for b in db.list_batches(limit=limit)]}


@app.post("/api/batches/{batch_id}/rollback")
def api_rollback_batch(batch_id: str, profile: str = Query(default="work")) -> dict:
    db = _get_db(profile)
    try:
        batch = rollback_batch(batch_id, db)
    except KeyError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
    return {"batch": batch.model_dump()}


@app.get("/api/search")
def api_search(
    q: str = Query(min_length=1),
    profile: str = Query(default="work"),
    top_k: int = Query(default=15, ge=1, le=100),
    path_prefix: str | None = Query(default=None),
) -> dict:
    db = _get_db(profile)
    settings = db.load_settings()
    results = semantic_search(query=q, settings=settings, db=db, top_k=top_k, path_prefix=path_prefix)
    return {
        "query": q,
        "count": len(results),
        "results": [r.model_dump() for r in results],
    }


@app.get("/api/watcher/status")
def api_watcher_status() -> dict:
    return watcher_manager.status()


@app.post("/api/watcher/start")
def api_watcher_start(req: WatcherStartRequest) -> dict:
    try:
        return watcher_manager.start(
            profile=sanitize_profile_name(req.profile),
            watch_dir=Path(req.watch_dir),
            target_root=Path(req.target_root),
            auto_move=req.auto_move,
        )
    except FileNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@app.post("/api/watcher/stop")
def api_watcher_stop() -> dict:
    return watcher_manager.stop()


@app.get("/api/watcher/events")
def api_watcher_events(profile: str = Query(default="work")) -> dict:
    db = _get_db(profile)
    return {
        "status": watcher_manager.status(),
        "events": [e.model_dump() for e in db.list_watcher_events()],
    }


@app.post("/api/watcher/events/{event_id}/approve")
def api_watcher_approve(event_id: str, profile: str = Query(default="work")) -> dict:
    try:
        return watcher_manager.approve_event(event_id, sanitize_profile_name(profile))
    except KeyError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
    except (FileNotFoundError, PermissionError, ValueError) as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc


@app.post("/api/watcher/events/{event_id}/dismiss")
def api_watcher_dismiss(event_id: str, profile: str = Query(default="work")) -> dict:
    try:
        evt = watcher_manager.dismiss_event(event_id, sanitize_profile_name(profile))
        return {"event": evt.model_dump()}
    except KeyError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@app.get("/api/fs/browse")
def api_browse_dirs(path: str | None = Query(default=None)) -> dict:
    """UI에서 폴더 선택을 돕는 크로스 플랫폼 디렉토리 목록 조회 (Windows 드라이브 전환 지원)."""
    if path == "__DRIVES__" and os.name == "nt":
        return {
            "current": "내 PC (드라이브)",
            "parent": None,
            "directories": _list_windows_drives(),
        }

    target = Path(path).expanduser().resolve() if path else Path.home().resolve()
    if not target.exists() or not target.is_dir():
        raise HTTPException(status_code=404, detail=f"디렉토리를 찾을 수 없습니다: {target}")
    subdirs: list[dict[str, str]] = []
    try:
        for entry in sorted(target.iterdir(), key=lambda p: p.name.lower()):
            if entry.is_dir() and not entry.name.startswith("."):
                subdirs.append({"name": entry.name, "path": str(entry.resolve())})
    except PermissionError:
        pass

    parent: str | None = str(target.parent) if target.parent != target else ("__DRIVES__" if os.name == "nt" else None)
    return {
        "current": str(target),
        "parent": parent,
        "directories": subdirs[:100],
    }


@app.post("/api/fs/reveal")
def api_reveal_path(req: RevealPathRequest) -> dict:
    """OS 파일 탐색기(Finder / Windows Explorer / xdg-open)에서 파일 위치를 바로 열어줌."""
    target = Path(req.path).expanduser().resolve()
    if not target.exists():
        raise HTTPException(status_code=404, detail="파일 또는 폴더가 현재 위치에 존재하지 않습니다.")
    if is_system_path(target):
        raise HTTPException(status_code=403, detail="OS 시스템 경로는 열 수 없습니다.")

    system = platform.system()
    try:
        if system == "Darwin":
            # 파일·폴더(.app 번들 포함) 모두 실행하지 않고 Finder에서 안전하게 선택 표시
            subprocess.Popen(["open", "-R", str(target)])
        elif system == "Windows":
            if target.is_file():
                subprocess.Popen(["explorer", f"/select,{target}"])
            else:
                subprocess.Popen(["explorer", str(target)])
        else:
            open_dir = target.parent if target.is_file() else target
            subprocess.Popen(["xdg-open", str(open_dir)])
    except Exception as exc:
        raise HTTPException(status_code=500, detail=f"파일 탐색기 실행 실패: {exc}") from exc
    return {"ok": True, "path": str(target)}


# ---------- Finder File Explorer & Local RAG APIs ----------

_PREVIEWABLE_IMAGE_EXTS = {".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp"}
_MAX_THUMBNAIL_BYTES = 25 * 1024 * 1024
_SENSITIVE_DIR_NAMES = {".ssh", ".aws", ".gnupg", ".kube"}
_BLOCKED_EXEC_OPEN_EXTS = {
    ".exe", ".msi", ".bat", ".cmd", ".ps1", ".sh", ".bash", ".zsh", ".command",
    ".app", ".pkg", ".dmg", ".vbs", ".scr", ".lnk", ".jar", ".hta", ".wsf",
    ".wsh", ".com", ".pif", ".reg", ".msc", ".cpl", ".url", ".desktop",
    ".terminal", ".workflow", ".action", ".applescript", ".scpt",
    ".appimage", ".deb", ".rpm", ".run",
}


def _is_sensitive_dir(path: Path) -> bool:
    return any(p.lower() in _SENSITIVE_DIR_NAMES for p in path.parts)


def _is_inside_bundle(path: Path) -> bool:
    return any(
        any(part.lower().endswith(suffix) for suffix in PROTECTED_BUNDLE_SUFFIXES)
        for part in path.parts
    )


def _file_kind_label(path: Path, is_dir: bool) -> str:
    if is_dir:
        return "폴더"
    ext = path.suffix.lower()
    mapping = {
        ".pdf": "PDF 문서",
        ".pptx": "PowerPoint 프레젠테이션",
        ".docx": "Word 문서",
        ".xlsx": "Excel 스프레드시트",
        ".hwpx": "한글 문서 (HWPX)",
        ".hwp": "한글 문서 (HWP)",
        ".md": "Markdown 문서",
        ".txt": "텍스트 문서",
        ".png": "PNG 이미지",
        ".jpg": "JPEG 이미지",
        ".jpeg": "JPEG 이미지",
        ".webp": "WebP 이미지",
        ".zip": "ZIP 압축파일",
        ".tar": "TAR 압축파일",
        ".gz": "GZ 압축파일",
        ".py": "Python 소스",
        ".ts": "TypeScript 소스",
        ".tsx": "React TypeScript",
        ".js": "JavaScript 소스",
        ".json": "JSON 데이터",
        ".yaml": "YAML 설정",
        ".yml": "YAML 설정",
        ".mp4": "MP4 동영상",
        ".mov": "MOV 동영상",
    }
    if ext in mapping:
        return mapping[ext]
    return f"{ext.lstrip('.').upper()} 파일" if ext else "문서"


def _build_breadcrumbs(target: Path) -> list[dict[str, str]]:
    crumbs: list[dict[str, str]] = []
    cur = target
    chain: list[Path] = [cur]
    while cur.parent != cur:
        cur = cur.parent
        chain.append(cur)
    for p in reversed(chain):
        label = p.name or str(p)
        crumbs.append({"name": label, "path": str(p)})
    return crumbs


def _infer_ai_tag(path_str: str, keywords: list[str], settings: TidySettings) -> dict[str, str] | None:
    hay = f"{path_str} {' '.join(keywords)}".lower()
    palette = [
        ("ThunderSoft", "#3b82f6"),
        ("Samsung", "#3b82f6"),
        ("YONLAB", "#a855f7"),
        ("Personal", "#10b981"),
        ("Development", "#f59e0b"),
        ("Review", "#64748b"),
    ]
    for cat in settings.categories:
        top = cat.folder.split("/")[0]
        if any(kw.lower() in hay for kw in cat.keywords[:6]) or cat.folder.lower() in hay:
            color = "#6366f1"
            for marker, col in palette:
                if marker.lower() in cat.folder.lower():
                    color = col
                    break
            return {"label": cat.folder, "group": top, "color": color}
    return None


@app.get("/api/fs/favorites")
def api_fs_favorites() -> dict:
    """Finder 좌측 사이드바 즐겨찾기 경로 목록 (macOS/Ubuntu/Windows 공통)."""
    home = Path.home().resolve()
    demo_dl = (get_data_root() / "demo_sandbox" / "Downloads").resolve()
    candidates = [
        ("demo", "데모 Downloads", demo_dl, "sparkles"),
        ("home", "홈", home, "home"),
        ("desktop", "데스크탑", home / "Desktop", "monitor"),
        ("downloads", "다운로드", home / "Downloads", "download"),
        ("documents", "문서", home / "Documents", "file-text"),
        ("organized", "Organized", home / "Organized", "folder-check"),
    ]
    items: list[dict] = []
    for fid, label, p, icon in candidates:
        items.append(
            {
                "id": fid,
                "label": label,
                "path": str(p),
                "icon": icon,
                "exists": p.exists() and p.is_dir(),
            }
        )
    return {
        "os": platform.system(),
        "favorites": items,
        "drives": _list_windows_drives() if os.name == "nt" else [],
    }


@app.get("/api/fs/list")
def api_fs_list(
    path: str | None = Query(default=None),
    profile: str = Query(default="work"),
    show_hidden: bool = Query(default=False),
) -> dict:
    """Finder 스타일 디렉토리 리스팅 + TIDY AI 인덱스 메타데이터 결합."""
    from datetime import datetime, timezone

    if path == "__DRIVES__" and os.name == "nt":
        drives = _list_windows_drives()
        return {
            "current": "내 PC (드라이브)",
            "parent": None,
            "breadcrumbs": [{"name": "내 PC", "path": "__DRIVES__"}],
            "is_system": False,
            "is_git_repo": False,
            "is_sync_folder": False,
            "entries": [
                {
                    "name": d["name"],
                    "path": d["path"],
                    "is_dir": True,
                    "extension": "",
                    "kind": "드라이브",
                    "size_bytes": 0,
                    "modified_at": "",
                    "indexed": False,
                    "is_sensitive": False,
                    "is_image": False,
                    "keywords": [],
                    "text_preview": "",
                    "ai_tag": None,
                }
                for d in drives
            ],
        }

    raw_target = Path(path).expanduser() if path else Path.home()
    if raw_target.is_symlink():
        raise HTTPException(status_code=403, detail="심볼릭 링크 경로는 보안 정책으로 열람이 제한됩니다.")
    target = raw_target.resolve()
    if not target.exists() or not target.is_dir():
        raise HTTPException(status_code=404, detail=f"폴더를 찾을 수 없습니다: {target}")
    if is_system_path(target) or _is_sensitive_dir(target):
        raise HTTPException(status_code=403, detail="OS 시스템 또는 민감 보안 폴더(.ssh/.aws/.gnupg/.kube)는 열람이 제한됩니다.")

    db = _get_db(profile)
    settings = db.load_settings()
    indexed_records = {r.path: r for r in db.list_files_in_dir(str(target))}

    entries: list[dict] = []
    try:
        for entry in os.scandir(target):
            name = normalize_text_nfc(entry.name)
            if not show_hidden and name.startswith("."):
                continue
            if name in (".DS_Store", "Thumbs.db", "desktop.ini"):
                continue
            ep = Path(entry.path)
            is_symlink = entry.is_symlink()
            is_dir = entry.is_dir(follow_symlinks=False)
            try:
                st = entry.stat(follow_symlinks=False)
                size_bytes = 0 if is_dir else int(st.st_size)
                mod_iso = datetime.fromtimestamp(st.st_mtime, tz=timezone.utc).isoformat()
            except OSError:
                size_bytes = 0
                mod_iso = ""

            resolved_str = str(ep.resolve()) if not is_symlink else str(ep)
            rec = indexed_records.get(resolved_str)
            sensitive = (not is_dir) and is_sensitive_file(ep)
            ext = "" if is_dir else ep.suffix.lower()

            entries.append(
                {
                    "name": name,
                    "path": resolved_str,
                    "is_dir": is_dir,
                    "is_symlink": is_symlink,
                    "extension": ext,
                    "kind": _file_kind_label(ep, is_dir),
                    "size_bytes": size_bytes,
                    "modified_at": mod_iso,
                    "indexed": rec is not None,
                    "is_sensitive": sensitive,
                    "is_image": (not is_dir) and (not sensitive) and ext in _PREVIEWABLE_IMAGE_EXTS,
                    "keywords": [] if sensitive else (rec.keywords[:6] if rec else []),
                    "text_preview": "" if sensitive else (rec.text_preview[:180] if rec else ""),
                    "ai_tag": None
                    if (is_dir or sensitive or rec is None)
                    else _infer_ai_tag(resolved_str, rec.keywords, settings),
                }
            )
    except PermissionError as exc:
        raise HTTPException(status_code=403, detail=f"폴더 접근 권한이 없습니다: {target}") from exc

    # 폴더 우선, 이름순 정렬
    entries.sort(key=lambda e: (0 if e["is_dir"] else 1, e["name"].lower()))
    parent = str(target.parent) if target.parent != target else ("__DRIVES__" if os.name == "nt" else None)

    return {
        "current": str(target),
        "parent": parent,
        "breadcrumbs": _build_breadcrumbs(target),
        "is_system": is_system_path(target),
        "is_git_repo": is_git_repository_dir(target) or has_git_ancestor(target),
        "is_sync_folder": is_sync_folder(target),
        "indexed_in_dir": sum(1 for e in entries if e["indexed"]),
        "total_entries": len(entries),
        "entries": entries[:500],
    }


@app.get("/api/fs/detail")
def api_fs_detail(
    path: str = Query(...),
    profile: str = Query(default="work"),
) -> dict:
    """Finder 우측 Quick Look 미리보기 패널용 파일/폴더 상세 정보."""
    from datetime import datetime, timezone
    from .extractors import extract_file_content

    raw_target = Path(path).expanduser()
    if raw_target.is_symlink():
        raise HTTPException(status_code=403, detail="심볼릭 링크 대상은 보안 정책으로 직접 열람이 제한됩니다.")
    target = raw_target.resolve()
    if not target.exists():
        raise HTTPException(status_code=404, detail="파일 또는 폴더를 찾을 수 없습니다.")
    if is_system_path(target) or _is_sensitive_dir(target):
        raise HTTPException(status_code=403, detail="OS 시스템 또는 민감 보안 경로는 열람할 수 없습니다.")

    is_dir = target.is_dir()
    try:
        st = target.stat()
    except OSError as exc:
        raise HTTPException(status_code=403, detail=f"파일 정보를 읽을 수 없습니다: {exc}") from exc
    created_ts = getattr(st, "st_birthtime", None) or st.st_ctime
    created_iso = datetime.fromtimestamp(created_ts, tz=timezone.utc).isoformat()
    modified_iso = datetime.fromtimestamp(st.st_mtime, tz=timezone.utc).isoformat()

    if is_dir:
        try:
            child_count = sum(1 for _ in target.iterdir())
        except OSError:
            child_count = 0
        return {
            "name": normalize_text_nfc(target.name),
            "path": str(target),
            "is_dir": True,
            "kind": "폴더",
            "size_bytes": 0,
            "child_count": child_count,
            "created_at": created_iso,
            "modified_at": modified_iso,
            "is_sensitive": False,
            "is_image": False,
            "indexed": False,
            "keywords": [],
            "extracted_text": "",
            "extraction_method": "",
            "sha256": "",
            "ai_tag": None,
        }

    sensitive = is_sensitive_file(target)
    db = _get_db(profile)
    settings = db.load_settings()
    rec = db.get_file_by_path(str(target))
    ext = target.suffix.lower()

    extracted_text = ""
    keywords: list[str] = []
    method = ""
    sha256 = rec.sha256 if rec else ""

    if sensitive:
        extracted_text = "🔒 민감 파일(.env / 인증키 / 인증서) 보호 정책에 의해 본문 미리보기와 인덱싱이 차단되었습니다."
    elif rec is not None:
        extracted_text = rec.extracted_text[:4000]
        keywords = rec.keywords[:10]
        method = rec.extraction_method
    elif st.st_size <= 25 * 1024 * 1024:
        # 아직 인덱싱 전이라도 Quick Look을 위해 읽기 전용 즉시 텍스트 미리보기 추출 (OCR 제외로 초고속)
        out = extract_file_content(target, ocr_enabled=False)
        extracted_text = out.text[:3000]
        keywords = out.keywords[:10]
        method = f"quicklook:{out.method}"

    return {
        "name": normalize_text_nfc(target.name),
        "path": str(target),
        "is_dir": False,
        "extension": ext,
        "kind": _file_kind_label(target, False),
        "size_bytes": int(st.st_size),
        "created_at": created_iso,
        "modified_at": modified_iso,
        "is_sensitive": sensitive,
        "is_image": (not sensitive) and ext in _PREVIEWABLE_IMAGE_EXTS,
        "indexed": rec is not None,
        "keywords": keywords,
        "extracted_text": extracted_text,
        "extraction_method": method,
        "sha256": sha256,
        "ai_tag": None if sensitive else _infer_ai_tag(str(target), keywords, settings),
    }


@app.get("/api/fs/thumbnail")
def api_fs_thumbnail(path: str = Query(...)):
    """Finder Quick Look용 안전한 로컬 이미지 미리보기 서빙."""
    raw_target = Path(path).expanduser()
    if raw_target.is_symlink():
        raise HTTPException(status_code=403, detail="심볼릭 링크 이미지는 미리보기가 차단되었습니다.")
    target = raw_target.resolve()
    if not target.exists() or not target.is_file():
        raise HTTPException(status_code=404, detail="이미지를 찾을 수 없습니다.")
    if is_system_path(target) or _is_sensitive_dir(target) or is_sensitive_file(target):
        raise HTTPException(status_code=403, detail="보안 정책으로 이미지 미리보기가 차단되었습니다.")
    if target.suffix.lower() not in _PREVIEWABLE_IMAGE_EXTS:
        raise HTTPException(status_code=400, detail="지원되는 이미지 형식이 아닙니다.")
    try:
        if target.stat().st_size > _MAX_THUMBNAIL_BYTES:
            raise HTTPException(status_code=413, detail="이미지 크기가 미리보기 상한(25MB)을 초과했습니다.")
    except OSError as exc:
        raise HTTPException(status_code=403, detail=f"이미지 접근 실패: {exc}") from exc
    return FileResponse(str(target), headers={"X-Content-Type-Options": "nosniff"})


@app.post("/api/fs/open")
def api_open_path(req: RevealPathRequest) -> dict:
    """Finder에서 더블클릭한 문서/이미지를 OS 기본 앱으로 안전하게 열기 (실행파일·심볼릭링크·민감파일 차단)."""
    raw_target = Path(req.path).expanduser()
    if raw_target.is_symlink():
        raise HTTPException(status_code=403, detail="심볼릭 링크는 직접 열 수 없습니다.")
    target = raw_target.resolve()
    if not target.exists() or not target.is_file():
        raise HTTPException(status_code=404, detail="파일을 찾을 수 없습니다.")
    if (
        is_system_path(target)
        or _is_sensitive_dir(target)
        or is_sensitive_file(target)
        or target.suffix.lower() in _BLOCKED_EXEC_OPEN_EXTS
        or (os.name == "posix" and os.access(str(target), os.X_OK))
    ):
        raise HTTPException(status_code=403, detail="실행 파일, 민감 파일, 또는 OS 시스템 파일은 직접 열 수 없습니다.")
    system = platform.system()
    try:
        if system == "Darwin":
            subprocess.Popen(["open", str(target)])
        elif system == "Windows":
            os.startfile(str(target))  # type: ignore[attr-defined]
        else:
            subprocess.Popen(["xdg-open", str(target)])
    except Exception as exc:
        raise HTTPException(status_code=500, detail=f"파일 열기 실패: {exc}") from exc
    return {"ok": True, "path": str(target)}


@app.post("/api/fs/mkdir")
def api_fs_mkdir(req: MkdirRequest) -> dict:
    """Finder 새 폴더 만들기 (안전 경로, 동기화 폴더, 번들/민감 디렉토리, 경로 탈출 방지)."""
    raw_name = req.name.strip()
    if not raw_name or raw_name in (".", "..") or "/" in raw_name or "\\" in raw_name:
        raise HTTPException(status_code=400, detail="유효하지 않은 폴더 이름입니다.")
    raw_parent = Path(req.parent_path).expanduser()
    if raw_parent.is_symlink():
        raise HTTPException(status_code=403, detail="심볼릭 링크 내부에는 폴더를 생성할 수 없습니다.")
    parent = raw_parent.resolve()
    if not parent.exists() or not parent.is_dir():
        raise HTTPException(status_code=404, detail="상위 폴더를 찾을 수 없습니다.")

    db = _get_db(req.profile)
    settings = db.load_settings()
    if (
        is_system_path(parent)
        or _is_sensitive_dir(parent)
        or _is_inside_bundle(parent)
        or (settings.safety.protect_git_repos and has_git_ancestor(parent))
    ):
        raise HTTPException(status_code=403, detail="시스템 경로, 앱 번들, 민감 폴더, 또는 Git 프로젝트 내부에서는 생성할 수 없습니다.")
    if settings.safety.protect_sync_folders and is_sync_folder(parent):
        raise HTTPException(status_code=403, detail="동기화 폴더는 기본 읽기 전용입니다.")

    safe_name = sanitize_filename(raw_name, fallback="")
    if not safe_name or safe_name in (".", ".."):
        raise HTTPException(status_code=400, detail="유효하지 않은 폴더 이름입니다.")
    new_dir = parent / safe_name
    ensure_within_root(new_dir, parent)
    if os.path.lexists(str(new_dir)):
        raise HTTPException(status_code=409, detail="같은 이름의 파일 또는 폴더가 이미 존재합니다.")
    new_dir.mkdir(exist_ok=False)
    return {"ok": True, "path": str(new_dir), "name": new_dir.name}


@app.post("/api/fs/rename")
def api_fs_rename(req: RenameRequest) -> dict:
    """Finder 인라인 이름 바꾸기 (심볼릭 링크 탈출, 민감 파일 우회, 덮어쓰기, 동기화 폴더 보호, DB 경로 동기화)."""
    raw_name = req.new_name.strip()
    if not raw_name or raw_name in (".", "..") or "/" in raw_name or "\\" in raw_name:
        raise HTTPException(status_code=400, detail="유효하지 않은 이름입니다.")

    raw_src = Path(req.path).expanduser()
    if raw_src.is_symlink():
        raise HTTPException(status_code=403, detail="심볼릭 링크는 안전 정책상 이름을 변경할 수 없습니다.")
    src = raw_src.resolve()
    if not src.exists():
        raise HTTPException(status_code=404, detail="대상을 찾을 수 없습니다.")

    db = _get_db(req.profile)
    settings = db.load_settings()
    if (
        is_system_path(src)
        or _is_sensitive_dir(src)
        or _is_inside_bundle(src)
        or (settings.safety.exclude_sensitive_content and not src.is_dir() and is_sensitive_file(src))
        or (settings.safety.protect_git_repos and (is_git_repository_dir(src) or has_git_ancestor(src)))
    ):
        raise HTTPException(status_code=403, detail="안전 정책(시스템/민감 파일/앱 번들/Git 프로젝트)으로 이름 변경이 차단되었습니다.")
    if settings.safety.protect_sync_folders and (is_sync_folder(src) or is_sync_folder(src.parent)):
        raise HTTPException(status_code=403, detail="동기화 폴더는 기본 읽기 전용입니다.")

    safe_name = sanitize_filename(raw_name, fallback="")
    if not safe_name or safe_name in (".", ".."):
        raise HTTPException(status_code=400, detail="유효하지 않은 이름입니다.")
    dst = src.parent / safe_name
    ensure_within_root(dst, src.parent)

    if str(dst) == str(src):
        return {"ok": True, "path": str(src), "name": src.name}

    # macOS/Windows case-insensitive 파일시스템에서 대소문자만 변경하는 경우(foo.txt -> Foo.txt) 허용
    is_case_only_rename = os.path.lexists(str(dst)) and dst.exists() and os.path.samefile(src, dst)
    if os.path.lexists(str(dst)) and not is_case_only_rename:
        raise HTTPException(status_code=409, detail="같은 이름의 파일 또는 폴더가 이미 존재합니다.")

    is_dir = src.is_dir()
    rec = None if is_dir else db.get_file_by_path(str(src))
    src.rename(dst)
    if is_dir:
        db.update_directory_prefix(src, dst)
    elif rec is not None:
        db.update_file_path(rec.id, str(dst))
    return {"ok": True, "path": str(dst), "name": dst.name}


@app.post("/api/fs/index")
def api_fs_index(req: IndexDirRequest) -> dict:
    """Finder에서 현재 보고 있는 폴더를 RAG 검색 + AI 가상 폴더 트리용으로 즉시 인덱싱."""
    db = _get_db(req.profile)
    settings = db.load_settings()
    try:
        res = index_directory_for_rag(
            directory=Path(req.path),
            settings=settings,
            db=db,
            recursive=req.recursive,
        )
        # 인덱싱 직후 AI 가상 폴더 트리도 자동 갱신 (원본 파일 무이동)
        vtree = build_virtual_tree(settings, db, mode="hybrid")
        res["virtual_tree"] = vtree.model_dump()
        return res
    except FileNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


# ---------- Zero-Move AI Virtual Folder Tree & Structure Table APIs ----------


@app.get("/api/virtual-tree")
def api_get_virtual_tree(
    profile: str = Query(default="work"),
    mode: Literal["hybrid", "auto_cluster"] | None = Query(default=None),
) -> dict:
    """원본 파일을 이동하지 않고 AI가 프로젝트·작업 연관성으로 설계한 가상 폴더 트리 & 구조표 조회."""
    db = _get_db(profile)
    settings = db.load_settings()
    snap = load_or_build_virtual_tree(settings, db, mode=mode)
    return snap.model_dump()


@app.post("/api/virtual-tree/rebuild")
def api_rebuild_virtual_tree(req: VirtualTreeRebuildRequest) -> dict:
    """지정 폴더(또는 전체 인덱싱 파일)를 분석해 Zero-Move AI 가상 폴더 트리 & 구조표 재설계."""
    db = _get_db(req.profile)
    settings = db.load_settings()
    dirs: list[Path] | None = None
    if req.scan_dirs:
        dirs = []
        for d in req.scan_dirs:
            raw_d = Path(d).expanduser()
            if raw_d.is_symlink():
                raise HTTPException(status_code=403, detail="심볼릭 링크 경로는 스캔할 수 없습니다.")
            resolved = raw_d.resolve()
            if is_system_path(resolved) or _is_sensitive_dir(resolved):
                raise HTTPException(status_code=403, detail="시스템 또는 민감 디렉토리는 스캔할 수 없습니다.")
            if resolved.exists() and resolved.is_dir():
                dirs.append(resolved)
    snap = build_virtual_tree(settings, db, scan_dirs=dirs, mode=req.mode)
    return snap.model_dump()


@app.get("/api/virtual-tree/folder")
def api_virtual_tree_folder_list(
    folder: str = Query(default=""),
    profile: str = Query(default="work"),
) -> dict:
    """특정 AI 가상 폴더 안의 하위 가상 폴더 + 파일들을 Finder와 동일한 형식으로 반환 (Zero-Move 탐색)."""
    db = _get_db(profile)
    settings = db.load_settings()
    snap = load_or_build_virtual_tree(settings, db)
    clean_folder = folder.strip().strip("/")

    # 브레드크럼 생성
    breadcrumbs = [{"name": "✨ AI 가상 폴더", "path": "__VIRTUAL__:"}]
    if clean_folder:
        acc: list[str] = []
        for part in clean_folder.split("/"):
            acc.append(part)
            breadcrumbs.append({"name": part, "path": f"__VIRTUAL__:{'/'.join(acc)}"})

    # 하위 가상 폴더 수집
    child_folder_counts: dict[str, int] = {}
    child_folder_sizes: dict[str, int] = {}
    direct_files: list[dict] = []

    for m in snap.mappings:
        # 디스크에 실존하는 파일만 노출
        src_p = Path(m.source_path)
        if not src_p.exists():
            continue
        vf = m.virtual_folder.strip("/")
        if vf == clean_folder:
            ext = m.extension.lower()
            is_git_proj = m.mime_group == "git_project" or src_p.is_dir()
            direct_files.append(
                {
                    "name": m.filename,
                    "path": m.source_path,
                    "file_id": m.file_id,
                    "is_dir": is_git_proj,
                    "is_virtual_dir": False,
                    "extension": "" if is_git_proj else ext,
                    "kind": "Git Project" if is_git_proj else _file_kind_label(src_p, False),
                    "size_bytes": m.size_bytes,
                    "modified_at": m.modified_at,
                    "indexed": True,
                    "is_sensitive": False,
                    "is_image": (not is_git_proj) and ext in _PREVIEWABLE_IMAGE_EXTS,
                    "keywords": m.keywords[:6],
                    "text_preview": m.text_preview,
                    "real_parent_dir": m.parent_dir,
                    "ai_score": m.score,
                    "ai_reason": m.reason,
                    "ai_tag": _infer_ai_tag(m.virtual_folder, m.keywords, settings),
                }
            )
        elif not clean_folder or vf.startswith(clean_folder + "/"):
            remainder = vf if not clean_folder else vf[len(clean_folder) + 1 :]
            next_seg = remainder.split("/")[0]
            child_full = next_seg if not clean_folder else f"{clean_folder}/{next_seg}"
            child_folder_counts[child_full] = child_folder_counts.get(child_full, 0) + 1
            child_folder_sizes[child_full] = child_folder_sizes.get(child_full, 0) + m.size_bytes

    entries: list[dict] = []
    for child_full in sorted(child_folder_counts.keys()):
        name = child_full.split("/")[-1]
        entries.append(
            {
                "name": name,
                "path": f"__VIRTUAL__:{child_full}",
                "is_dir": True,
                "is_virtual_dir": True,
                "extension": "",
                "kind": f"AI 가상 폴더 ({child_folder_counts[child_full]}개 파일)",
                "size_bytes": child_folder_sizes[child_full],
                "modified_at": snap.generated_at,
                "indexed": True,
                "is_sensitive": False,
                "is_image": False,
                "keywords": [],
                "text_preview": "",
                "ai_tag": None,
            }
        )

    direct_files.sort(key=lambda f: (-float(f.get("ai_score", 0)), f["name"].lower()))
    entries.extend(direct_files)

    parent_path: str | None = None
    if clean_folder:
        parts = clean_folder.split("/")
        parent_path = f"__VIRTUAL__:{'/'.join(parts[:-1])}" if len(parts) > 1 else "__VIRTUAL__:"

    return {
        "current": f"__VIRTUAL__:{clean_folder}",
        "virtual_folder": clean_folder,
        "is_virtual": True,
        "parent": parent_path,
        "breadcrumbs": breadcrumbs,
        "is_system": False,
        "is_git_repo": False,
        "is_sync_folder": False,
        "indexed_in_dir": len(direct_files),
        "total_entries": len(entries),
        "entries": entries,
    }


@app.post("/api/virtual-tree/rename-folder")
def api_virtual_rename_folder(req: VirtualFolderRenameRequest) -> dict:
    """실제 파일을 옮기지 않고 AI 가상 폴더명만 변경 (+ 피드백 학습)."""
    db = _get_db(req.profile)
    settings = db.load_settings()
    snap = rename_virtual_folder(req.old_folder, req.new_folder, settings, db)
    return snap.model_dump()


@app.post("/api/virtual-tree/move-file")
def api_virtual_move_file(req: VirtualFileMoveRequest) -> dict:
    """실제 파일을 옮기지 않고 파일의 AI 가상 폴더 소속만 변경 (+ 피드백 학습)."""
    db = _get_db(req.profile)
    settings = db.load_settings()
    try:
        snap = move_file_in_virtual_tree(req.file_id, req.target_folder, settings, db)
    except KeyError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
    return snap.model_dump()


@app.get("/api/auto-sync/status")
def api_auto_sync_status() -> dict:
    """백그라운드 자동 인덱서 + 실시간 감시 상태 조회."""
    return auto_indexer.status()


@app.post("/api/auto-sync/trigger")
def api_auto_sync_trigger(req: AutoSyncTriggerRequest) -> dict:
    """즉시 백그라운드 스캔 & AI 가상 폴더 트리 자동 갱신 시작 (추가 폴더는 감시 목록에 영구 등록)."""
    extra: list[Path] | None = None
    if req.extra_dirs:
        extra = []
        for d in req.extra_dirs:
            raw_d = Path(d).expanduser()
            if raw_d.is_symlink():
                raise HTTPException(status_code=403, detail="심볼릭 링크 경로는 스캔할 수 없습니다.")
            resolved = raw_d.resolve()
            if is_system_path(resolved) or _is_sensitive_dir(resolved):
                raise HTTPException(status_code=403, detail="시스템 또는 민감 디렉토리는 스캔할 수 없습니다.")
            if resolved.exists() and resolved.is_dir():
                extra.append(resolved)
    return auto_indexer.start_background_sync(
        profile=sanitize_profile_name(req.profile),
        extra_dirs=extra,
        mode=req.mode,
    )


@app.get("/api/evolution/history")
def api_evolution_history(
    profile: str = Query(default="work"),
    limit: int = Query(default=15, ge=1, le=50),
) -> dict:
    """AI 폴더 구조 지속 진화 이력(세대별 재배치·병합·분화 로그) 조회."""
    db = _get_db(profile)
    runs = list_evolution_history(db, limit=limit)
    return {
        "profile": sanitize_profile_name(profile),
        "latest_generation": runs[0].generation if runs else 0,
        "runs": [r.model_dump() for r in runs],
    }


@app.post("/api/evolution/run")
def api_evolution_run(profile: str = Query(default="work")) -> dict:
    """AI 폴더 구조 1세대 자기 진화(재배치 · 유사 군집 병합 · 저응집 폴더 분화) 즉시 실행."""
    db = _get_db(profile)
    settings = db.load_settings()
    evo_res, snap = run_evolution_pass(settings, db)
    return {
        "evolution": evo_res.model_dump(),
        "virtual_tree": snap.model_dump(),
    }


def _audit_single_root(
    root: Path,
    settings: TidySettings,
    indexed_in_db: int,
    in_virtual_tree: int,
    max_walk: int = 15000,
) -> dict:
    """단일 루트 폴더의 실제 디스크 파일 수 vs Smart Finder 인덱싱 수를 안전하게 대조 (TCC 타임아웃 방어)."""
    from collections import deque
    from concurrent.futures import ThreadPoolExecutor, TimeoutError as FuturesTimeoutError

    from .safety import check_dir_exclusion, check_file_exclusion, is_git_repository_dir

    def _scan_worker() -> dict:
        if not root.exists() or not root.is_dir():
            return {"status": "missing"}

        top_items = 0
        for e in os.scandir(root):
            if not e.name.startswith("."):
                top_items += 1

        indexable = 0
        git_projects = 0
        excluded: dict[str, int] = {}
        walked = 0
        truncated = False

        queue: deque[Path] = deque([root])
        while queue:
            cur = queue.popleft()
            try:
                entries = list(os.scandir(cur))
            except PermissionError:
                if cur == root:
                    return {"status": "permission_blocked"}
                excluded["unreadable"] = excluded.get("unreadable", 0) + 1
                continue
            except OSError:
                continue

            for entry in entries:
                walked += 1
                if walked > max_walk:
                    truncated = True
                    break
                ep = Path(entry.path)
                if entry.is_symlink() and not settings.safety.follow_symlinks:
                    excluded["symlink"] = excluded.get("symlink", 0) + 1
                    continue
                if entry.is_dir(follow_symlinks=False):
                    if is_git_repository_dir(ep):
                        if settings.group_git_projects:
                            git_projects += 1
                            indexable += 1
                        else:
                            excluded["git_project"] = excluded.get("git_project", 0) + 1
                        continue
                    excl, _, cat = check_dir_exclusion(ep, settings.safety, skip_hidden=True)
                    if excl:
                        k = cat or "excluded_dir"
                        excluded[k] = excluded.get(k, 0) + 1
                        continue
                    queue.append(ep)
                elif entry.is_file(follow_symlinks=False):
                    excl, _, cat = check_file_exclusion(ep, settings.safety, allow_large_metadata=True)
                    if excl:
                        k = cat or "excluded_dir"
                        excluded[k] = excluded.get(k, 0) + 1
                        continue
                    indexable += 1
            if truncated:
                break

        return {
            "status": "ok",
            "disk_top_items": top_items,
            "disk_indexable_files": indexable,
            "disk_git_projects": git_projects,
            "excluded_breakdown": excluded,
            "truncated": truncated,
        }

    pool = ThreadPoolExecutor(max_workers=1)
    fut = pool.submit(_scan_worker)
    try:
        res = fut.result(timeout=2.2)
    except FuturesTimeoutError:
        res = {"status": "permission_blocked"}
    except PermissionError:
        res = {"status": "permission_blocked"}
    except Exception as exc:
        res = {"status": "error", "error": str(exc)}
    finally:
        pool.shutdown(wait=False, cancel_futures=True)

    status = res.get("status", "ok")
    disk_indexable = int(res.get("disk_indexable_files", 0))
    if status == "ok":
        if disk_indexable > indexed_in_db:
            if indexed_in_db >= settings.max_indexed_files or res.get("truncated"):
                status = "cap_reached"
            else:
                status = "sync_needed"

    return {
        "path": str(root),
        "name": root.name or str(root),
        "status": status,
        "disk_top_items": int(res.get("disk_top_items", 0)),
        "disk_indexable_files": disk_indexable,
        "disk_git_projects": int(res.get("disk_git_projects", 0)),
        "indexed_in_db": indexed_in_db,
        "in_virtual_tree": in_virtual_tree,
        "excluded_breakdown": res.get("excluded_breakdown", {}),
        "truncated": bool(res.get("truncated", False)),
    }


@app.get("/api/audit/counts")
def api_audit_counts(profile: str = Query(default="work")) -> dict:
    """실제 감시 루트 폴더의 디스크 파일 수 vs Smart Finder 인덱싱/가상 트리 파일 수 정밀 대조."""
    db = _get_db(profile)
    settings = db.load_settings()
    roots = auto_indexer.resolve_watch_dirs(settings)
    snap = load_or_build_virtual_tree(settings, db)

    # DB 전체 경로 및 가상 트리 경로 집계 (단일 패스)
    vt_counts: dict[str, int] = {}
    root_strs = [str(r.resolve()) for r in roots]
    for m in snap.mappings:
        for rs in root_strs:
            if m.source_path == rs or m.source_path.startswith(rs + os.sep):
                vt_counts[rs] = vt_counts.get(rs, 0) + 1
                break

    db_counts: dict[str, int] = {}
    with db.connect() as conn:
        for rs in root_strs:
            cnt = conn.execute(
                "SELECT COUNT(*) FROM files WHERE path = ? OR path LIKE ?",
                (rs, rs + os.sep + "%"),
            ).fetchone()[0]
            db_counts[rs] = int(cnt)

    root_reports = [
        _audit_single_root(
            r.resolve(),
            settings,
            indexed_in_db=db_counts.get(str(r.resolve()), 0),
            in_virtual_tree=vt_counts.get(str(r.resolve()), 0),
        )
        for r in roots
    ]

    return {
        "profile": sanitize_profile_name(profile),
        "total_db_files": db.count_files(),
        "total_virtual_tree_files": snap.total_files,
        "total_virtual_folders": snap.total_folders,
        "max_indexed_files": settings.max_indexed_files,
        "permission_blocked_count": sum(1 for r in root_reports if r["status"] == "permission_blocked"),
        "roots": root_reports,
    }


@app.post("/api/rag/query")
def api_rag_query(req: RagQueryRequest) -> dict:
    """Finder 상단 통합 검색창의 Local RAG 질의응답."""
    db = _get_db(req.profile)
    settings = db.load_settings()
    res = rag_query(
        query=req.query,
        settings=settings,
        db=db,
        top_k=req.top_k,
        path_prefix=req.path_prefix,
    )
    return res.model_dump()


# ---------- Built Frontend SPA Static Serving (Path Traversal 완전 차단) ----------


def _resolve_frontend_dist() -> Path | None:
    candidates: list[Path] = []
    env_dist = os.environ.get("SMART_FINDER_FRONTEND_DIST")
    if env_dist:
        candidates.append(Path(env_dist).expanduser())
    meipass = getattr(sys, "_MEIPASS", None)
    if meipass:
        candidates.append(Path(meipass) / "frontend_dist")
    here = Path(__file__).resolve()
    if len(here.parents) > 2:
        candidates.append(here.parents[2] / "frontend" / "dist")
    if len(here.parents) > 1:
        candidates.append(here.parents[1] / "frontend" / "dist")
    for cand in candidates:
        if (cand / "index.html").exists():
            return cand.resolve()
    return None


_DIST_DIR = _resolve_frontend_dist()
if _DIST_DIR is not None:
    assets_dir = _DIST_DIR / "assets"
    if assets_dir.exists():
        app.mount("/assets", StaticFiles(directory=str(assets_dir)), name="assets")

    @app.get("/{full_path:path}")
    def serve_spa(full_path: str):
        if full_path.startswith("api/"):
            raise HTTPException(status_code=404, detail="API endpoint not found")
        cleaned = full_path.lstrip("/\\")
        if cleaned:
            # 절대경로 인젝션 및 .. 경로 탈출 원천 차단
            if ".." in Path(cleaned).parts:
                raise HTTPException(status_code=404, detail="Not found")
            try:
                candidate = ensure_within_root(_DIST_DIR / cleaned, _DIST_DIR)
            except ValueError:
                raise HTTPException(status_code=404, detail="Not found")
            if candidate.exists() and candidate.is_file():
                return FileResponse(str(candidate))
        return FileResponse(str(_DIST_DIR / "index.html"))
