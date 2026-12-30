"""백그라운드 자동 스캐너 + 멀티 폴더 실시간 Watchdog 감시기 (Zero-Move).

앱이 실행되면 사용자의 주요 폴더(Downloads, Desktop, Documents + 사용자 추가 폴더)를
원본 파일 이동 없이 백그라운드에서 조용히 스캔·임베딩·AI 가상 폴더 트리에 자동 반영합니다.
"""

from __future__ import annotations

import os
import platform
import threading
import time
from pathlib import Path
from typing import Any, Literal

from watchdog.events import FileSystemEvent, FileSystemEventHandler
from watchdog.observers import Observer
from watchdog.observers.polling import PollingObserver

from .config import TidySettings, sanitize_profile_name
from .db import ProfileDatabase, utc_now_iso
from .evolution import run_evolution_pass
from .safety import check_dir_exclusion, check_file_exclusion, is_system_path
from .scanner import scan_directory, scan_single_file
from .virtual_tree import build_virtual_tree

IGNORED_TEMP_SUFFIXES = (".crdownload", ".part", ".tmp", ".download")


def default_user_watch_dirs() -> list[Path]:
    """macOS / Ubuntu / Windows 공통 기본 사용자 파일 폴더 (실제 존재하는 폴더만 반환)."""
    home = Path.home().resolve()
    candidates = [
        home / "Downloads",
        home / "Desktop",
        home / "Documents",
    ]
    result: list[Path] = []
    for p in candidates:
        if p.exists() and p.is_dir() and not p.is_symlink():
            result.append(p)
    return result


class _AutoSyncWatchHandler(FileSystemEventHandler):
    def __init__(self, indexer: "BackgroundAutoIndexer", profile: str) -> None:
        super().__init__()
        self.indexer = indexer
        self.profile = profile

    def on_created(self, event: FileSystemEvent) -> None:
        if not event.is_directory:
            self.indexer.notify_fs_change(self.profile, Path(os.fsdecode(event.src_path)))

    def on_moved(self, event: FileSystemEvent) -> None:
        if not event.is_directory and getattr(event, "dest_path", None):
            self.indexer.notify_fs_change(self.profile, Path(os.fsdecode(event.dest_path)))


class BackgroundAutoIndexer:
    """앱 기동 시 자동 백그라운드 인덱싱 + 실시간 파일 추가 감지(Zero-Move)."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._running = False
        self._phase: Literal["idle", "scanning", "building_tree", "evolving"] = "idle"
        self._profile = "work"
        self._current_dir = ""
        self._scanned_dirs_done = 0
        self._scanned_dirs_total = 0
        self._indexed_files = 0
        self._total_virtual_folders = 0
        self._evolution_generation = 0
        self._last_evolution_summary: str | None = None
        self._last_synced_at: str | None = None
        self._error: str | None = None
        self._watched_dirs: list[str] = []
        self._observer: Any = None
        self._debounce_timer: threading.Timer | None = None
        self._evo_timer: threading.Timer | None = None
        self._pending_paths: set[str] = set()
        self._stop_event = threading.Event()

    def status(self) -> dict:
        with self._lock:
            return {
                "running": self._running,
                "phase": self._phase,
                "profile": self._profile,
                "current_dir": self._current_dir,
                "scanned_dirs_done": self._scanned_dirs_done,
                "scanned_dirs_total": self._scanned_dirs_total,
                "indexed_files": self._indexed_files,
                "total_virtual_folders": self._total_virtual_folders,
                "evolution_generation": self._evolution_generation,
                "last_evolution_summary": self._last_evolution_summary,
                "watched_dirs": list(self._watched_dirs),
                "last_synced_at": self._last_synced_at,
                "error": self._error,
            }

    def resolve_watch_dirs(self, settings: TidySettings) -> list[Path]:
        if settings.watched_source_dirs:
            dirs: list[Path] = []
            for d in settings.watched_source_dirs:
                p = Path(d).expanduser()
                if not p.is_symlink() and p.exists() and p.is_dir() and not is_system_path(p):
                    dirs.append(p.resolve())
            if dirs:
                return dirs
        return default_user_watch_dirs()

    def start_background_sync(
        self,
        profile: str = "work",
        *,
        extra_dirs: list[Path] | None = None,
        mode: Literal["hybrid", "auto_cluster"] = "hybrid",
    ) -> dict:
        safe_profile = sanitize_profile_name(profile)
        db = ProfileDatabase(safe_profile)
        settings = db.load_settings()

        # 사용자가 추가한 폴더는 설정에 영구 저장해 다음 실행 때도 자동 감시
        if extra_dirs:
            current_set = list(settings.watched_source_dirs) if settings.watched_source_dirs else [
                str(p) for p in default_user_watch_dirs()
            ]
            changed = False
            for ed in extra_dirs:
                s = str(ed.resolve())
                if s not in current_set:
                    current_set.append(s)
                    changed = True
            if changed:
                settings.watched_source_dirs = current_set
                db.save_settings(settings)

        target_dirs = self.resolve_watch_dirs(settings)

        with self._lock:
            if self._running:
                return self.status()
            self._running = True
            self._phase = "scanning"
            self._profile = safe_profile
            self._scanned_dirs_done = 0
            self._scanned_dirs_total = len(target_dirs)
            self._indexed_files = 0
            self._error = None
            self._watched_dirs = [str(d) for d in target_dirs]

        worker = threading.Thread(
            target=self._run_sync_worker,
            args=(safe_profile, target_dirs, mode),
            daemon=True,
            name="tidy-bg-indexer",
        )
        worker.start()
        return self.status()

    def _restart_observer(self, profile: str, dirs: list[Path]) -> None:
        if self._observer is not None:
            try:
                self._observer.stop()
                self._observer.join(timeout=2.0)
            except Exception:
                pass
            self._observer = None

        if not dirs:
            return
        try:
            # macOS의 _watchdog_fsevents C 확장은 FSEventStreamCreate 호출 중 GIL을 해제하지 않아
            # GUI 앱(.app)의 TCC 권한 팝업 대기 시 전체 Python 서버를 교착시킴 → macOS는 PollingObserver 사용
            obs = PollingObserver(timeout=3.0) if platform.system() == "Darwin" else Observer()
            handler = _AutoSyncWatchHandler(self, profile)
            for d in dirs:
                if d.exists() and d.is_dir():
                    obs.schedule(handler, str(d), recursive=False)
            obs.daemon = True
            obs.start()
            self._observer = obs
        except Exception:
            self._observer = None

    def notify_fs_change(self, profile: str, path: Path) -> None:
        if path.suffix.lower() in IGNORED_TEMP_SUFFIXES or path.name.startswith("."):
            return
        with self._lock:
            self._pending_paths.add(str(path))
            if self._debounce_timer is not None:
                self._debounce_timer.cancel()
            self._debounce_timer = threading.Timer(
                2.5, self._flush_pending_changes, args=(profile,)
            )
            self._debounce_timer.daemon = True
            self._debounce_timer.start()

    def _flush_pending_changes(self, profile: str) -> None:
        with self._lock:
            paths = list(self._pending_paths)
            self._pending_paths.clear()
            if self._running or not paths:
                return
            self._running = True
            self._phase = "scanning"

        try:
            db = ProfileDatabase(profile)
            settings = db.load_settings()
            # 빠른 백그라운드 반응성을 위해 실시간 증분 시 OCR은 가볍게 비활성
            fast_settings = settings.model_copy(deep=True)
            fast_settings.ai.ocr_enabled = False
            added = 0
            for ps in paths:
                p = Path(ps)
                if not p.exists() or not p.is_file():
                    continue
                excl, _, _ = check_file_exclusion(
                    p, fast_settings.safety, allow_large_metadata=True
                )
                if excl:
                    continue
                rec, e = scan_single_file(p, fast_settings, allow_large_metadata=True)
                if e is None and rec is not None:
                    db.upsert_file(rec)
                    added += 1
            if added > 0:
                with self._lock:
                    self._phase = "building_tree"
                snap = build_virtual_tree(
                    fast_settings,
                    db,
                    mode="hybrid",
                    max_files=fast_settings.max_indexed_files,
                )
                with self._lock:
                    self._phase = "evolving"
                evo_res, snap = run_evolution_pass(fast_settings, db)
                with self._lock:
                    self._indexed_files = snap.total_files
                    self._total_virtual_folders = snap.total_folders
                    self._evolution_generation = evo_res.generation
                    if evo_res.changes_count > 0:
                        self._last_evolution_summary = evo_res.summary
                    self._last_synced_at = utc_now_iso()
        except Exception as exc:
            with self._lock:
                self._error = str(exc)
        finally:
            with self._lock:
                self._running = False
                self._phase = "idle"

    def _run_sync_worker(
        self,
        profile: str,
        target_dirs: list[Path],
        mode: Literal["hybrid", "auto_cluster"],
    ) -> None:
        self._restart_observer(profile, target_dirs)
        try:
            db = ProfileDatabase(profile)
            settings = db.load_settings()
            # 과거 숨김 캐시 찌꺼기(.agent-browser, .android 등) 자동 정리
            db.prune_hidden_files()
            # 백그라운드 자동 인덱싱은 체감 속도를 위해 OCR을 끄고(문서/텍스트/PPT/PDF/XLSX/코드/ZIP/Git프로젝트 초고속 추출)
            fast_settings = settings.model_copy(deep=True)
            fast_settings.ai.ocr_enabled = False

            max_cap = fast_settings.max_indexed_files
            per_dir_cap = max(500, max_cap // max(1, len(target_dirs)))
            total_indexed = 0

            for idx, d in enumerate(target_dirs):
                if self._stop_event.is_set():
                    return
                excl, _, _ = check_dir_exclusion(d, fast_settings.safety)
                if excl:
                    continue
                with self._lock:
                    self._current_dir = d.name
                    self._scanned_dirs_done = idx
                try:
                    recs, _ = scan_directory(
                        d,
                        fast_settings,
                        db,
                        recursive=True,
                        max_files=per_dir_cap,
                        include_git_projects=fast_settings.group_git_projects,
                    )
                    total_indexed += len(recs)
                    with self._lock:
                        self._indexed_files = total_indexed
                        self._scanned_dirs_done = idx + 1
                except Exception:
                    continue

            with self._lock:
                self._phase = "building_tree"
                self._current_dir = ""

            snap = build_virtual_tree(fast_settings, db, mode=mode, max_files=max_cap)

            # 초기 트리 구축 직후 1세대 자기 진화(재배치 · 병합 · 분화) 자동 실행!
            with self._lock:
                self._phase = "evolving"
            evo_res, snap = run_evolution_pass(fast_settings, db)

            with self._lock:
                self._indexed_files = snap.total_files
                self._total_virtual_folders = snap.total_folders
                self._evolution_generation = evo_res.generation
                self._last_evolution_summary = evo_res.summary
                self._last_synced_at = utc_now_iso()
        except Exception as exc:
            with self._lock:
                self._error = str(exc)
        finally:
            with self._lock:
                self._running = False
                self._phase = "idle"
            interval_min = getattr(settings, "evolution_interval_minutes", 3)
            if interval_min > 0:
                self._schedule_next_evolution(profile, delay_seconds=float(interval_min * 60))

    def _schedule_next_evolution(self, profile: str, delay_seconds: float = 180.0) -> None:
        """유휴 상태에서 주기적으로(기본 3분) 폴더 구조를 재점검하며 계속 진화."""
        if self._stop_event.is_set():
            return
        with self._lock:
            if self._evo_timer is not None:
                self._evo_timer.cancel()
            t = threading.Timer(delay_seconds, self._periodic_evolution_tick, args=(profile,))
            t.daemon = True
            t.start()
            self._evo_timer = t

    def _periodic_evolution_tick(self, profile: str) -> None:
        if self._stop_event.is_set():
            return
        with self._lock:
            if self._running:
                self._schedule_next_evolution(profile, delay_seconds=180.0)
                return
            self._running = True
            self._phase = "evolving"
            self._current_dir = ""
        try:
            db = ProfileDatabase(profile)
            settings = db.load_settings()
            evo_res, snap = run_evolution_pass(settings, db)
            with self._lock:
                self._indexed_files = snap.total_files
                self._total_virtual_folders = snap.total_folders
                self._evolution_generation = evo_res.generation
                if evo_res.changes_count > 0:
                    self._last_evolution_summary = evo_res.summary
                    self._last_synced_at = utc_now_iso()
        except Exception as exc:
            with self._lock:
                self._error = str(exc)
        finally:
            with self._lock:
                self._running = False
                self._phase = "idle"
            self._schedule_next_evolution(profile, delay_seconds=180.0)

    def stop(self) -> None:
        self._stop_event.set()
        with self._lock:
            if self._debounce_timer is not None:
                self._debounce_timer.cancel()
                self._debounce_timer = None
            if self._evo_timer is not None:
                self._evo_timer.cancel()
                self._evo_timer = None
            obs = self._observer
            self._observer = None
        if obs is not None:
            try:
                obs.stop()
                obs.join(timeout=2.0)
            except Exception:
                pass
