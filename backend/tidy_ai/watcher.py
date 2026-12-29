"""Watchdog 기반 실시간 폴더 감시기 — 스레드 안전, 프로필 격리(generation 토큰), 스레드풀 제한."""

from __future__ import annotations

import os
import platform
import threading
import time
import uuid
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

from watchdog.events import FileSystemEvent, FileSystemEventHandler
from watchdog.observers import Observer
from watchdog.observers.polling import PollingObserver

from .classifier import classify_files
from .db import ProfileDatabase, utc_now_iso
from .embeddings import EmbeddingEngine, build_file_embedding_input
from .file_ops import move_single_file_as_batch
from .llm import LocalLLMHelper
from .models import WatcherEvent
from .safety import check_file_exclusion, is_sync_folder, sanitize_relative_folder
from .scanner import scan_single_file

IGNORED_DOWNLOAD_SUFFIXES = (".crdownload", ".part", ".tmp", ".download")
RECENT_TTL_SECONDS = 600.0


class _TidyWatchHandler(FileSystemEventHandler):
    def __init__(self, manager: "FolderWatcherManager", generation: int) -> None:
        super().__init__()
        self.manager = manager
        self.generation = generation

    def on_created(self, event: FileSystemEvent) -> None:
        if not event.is_directory:
            self.manager.enqueue_file(Path(os.fsdecode(event.src_path)), self.generation)

    def on_moved(self, event: FileSystemEvent) -> None:
        if not event.is_directory and getattr(event, "dest_path", None):
            self.manager.enqueue_file(Path(os.fsdecode(event.dest_path)), self.generation)


class FolderWatcherManager:
    """프로필당 1개 감시 루프를 generation 토큰과 유한 스레드풀로 안전하게 관리."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._observer: Any = None
        self._executor: ThreadPoolExecutor = ThreadPoolExecutor(max_workers=2, thread_name_prefix="tidy-watch")
        self._running: bool = False
        self._generation: int = 0
        self._profile: str = "work"
        self._watch_dir: Path | None = None
        self._target_root: Path | None = None
        self._auto_move: bool = False
        self._recent_paths: dict[str, float] = {}

    def status(self) -> dict:
        with self._lock:
            return {
                "running": self._running,
                "profile": self._profile,
                "watch_dir": str(self._watch_dir) if self._watch_dir else None,
                "target_root": str(self._target_root) if self._target_root else None,
                "auto_move": self._auto_move,
            }

    def start(
        self,
        profile: str,
        watch_dir: Path,
        target_root: Path,
        *,
        auto_move: bool = False,
    ) -> dict:
        wdir = watch_dir.expanduser().resolve()
        troot = target_root.expanduser().resolve()
        if not wdir.exists() or not wdir.is_dir():
            raise FileNotFoundError(f"감시할 폴더가 존재하지 않습니다: {wdir}")
        troot.mkdir(parents=True, exist_ok=True)

        self.stop()
        with self._lock:
            self._generation += 1
            gen = self._generation
            self._profile = profile
            self._watch_dir = wdir
            self._target_root = troot
            self._auto_move = auto_move
            self._recent_paths.clear()
            observer = PollingObserver(timeout=2.0) if platform.system() == "Darwin" else Observer()
            observer.schedule(_TidyWatchHandler(self, gen), str(wdir), recursive=False)
            observer.daemon = True
            observer.start()
            self._observer = observer
            self._running = True
        return self.status()

    def stop(self) -> dict:
        with self._lock:
            self._generation += 1
            observer = self._observer
            self._observer = None
            self._running = False
        if observer is not None:
            try:
                observer.stop()
                observer.join(timeout=3.0)
            except Exception:
                pass
        return self.status()

    def enqueue_file(self, path: Path, generation: int) -> None:
        if path.suffix.lower() in IGNORED_DOWNLOAD_SUFFIXES or path.name.startswith("."):
            return
        now = time.time()
        key = str(path)
        with self._lock:
            if not self._running or generation != self._generation or self._target_root is None:
                return
            # 만료된 recent_paths 정리 (메모리 누수 방지)
            if len(self._recent_paths) > 256:
                cutoff = now - RECENT_TTL_SECONDS
                self._recent_paths = {k: v for k, v in self._recent_paths.items() if v >= cutoff}
            last = self._recent_paths.get(key, 0.0)
            if now - last < 2.0:
                return
            self._recent_paths[key] = now

            # 이벤트 시점의 설정 스냅샷 캡처 (프로필 전환 시 기밀 누출 원천 차단!)
            snapshot = (generation, self._profile, self._target_root, self._auto_move)

        self._executor.submit(self._process_incoming, path, snapshot)

    def _is_generation_active(self, generation: int) -> bool:
        with self._lock:
            return self._running and self._generation == generation

    def _wait_file_stable(self, path: Path, generation: int, timeout: float = 3.0) -> bool:
        prev_size = -1
        deadline = time.time() + timeout
        while time.time() < deadline:
            if not self._is_generation_active(generation) or not path.exists():
                return False
            try:
                size = path.stat().st_size
            except OSError:
                return False
            if size == prev_size and size >= 0:
                return True
            prev_size = size
            time.sleep(0.25)
        return self._is_generation_active(generation) and path.exists()

    def _process_incoming(
        self,
        path: Path,
        snapshot: tuple[int, str, Path, bool],
    ) -> None:
        generation, profile, target_root, auto_move = snapshot
        if not self._wait_file_stable(path, generation):
            return
        if not self._is_generation_active(generation):
            return

        db = ProfileDatabase(profile)
        settings = db.load_settings()
        excluded, _, _ = check_file_exclusion(path, settings.safety)
        if excluded:
            return

        readonly_sync = settings.safety.protect_sync_folders and (
            is_sync_folder(path.parent) or is_sync_folder(target_root)
        )
        rec, excl = scan_single_file(path, settings, is_readonly=readonly_sync)
        if excl or rec is None:
            return
        if not self._is_generation_active(generation):
            return
        db.upsert_file(rec)

        embedder = EmbeddingEngine(settings.ai, settings.safety)
        llm_helper = LocalLLMHelper(settings.ai, settings.safety)
        vec, backend = embedder.embed_one(
            build_file_embedding_input(rec.filename, rec.parent_dir, rec.extracted_text, rec.keywords)
        )
        db.upsert_embedding(rec.id, vec, backend)

        decisions = classify_files(
            records=[rec],
            vectors={rec.id: vec},
            settings=settings,
            db=db,
            embedder=embedder,
            llm_helper=llm_helper,
            target_root=target_root,
            mode="hybrid",
        )
        dec = decisions[rec.id]
        folder = sanitize_relative_folder(dec.target_folder)
        suggested_target = target_root / Path(*folder.split("/")) / rec.filename

        status = "pending"
        if auto_move and not readonly_sync and dec.score >= settings.auto_threshold:
            try:
                move_single_file_as_batch(
                    file_id=rec.id,
                    source_path=path,
                    target_root=target_root,
                    target_folder=folder,
                    target_filename=rec.filename,
                    settings=settings,
                    db=db,
                )
                status = "auto_moved"
            except Exception:
                status = "pending"

        event = WatcherEvent(
            event_id=f"wevt-{uuid.uuid4().hex[:10]}",
            profile=profile,
            source_path=str(path.resolve()),
            filename=rec.filename,
            suggested_folder=folder,
            suggested_target_path=str(suggested_target),
            target_root=str(target_root),
            score=dec.score,
            status=status,
            reason=dec.reason,
            detected_at=utc_now_iso(),
        )
        if self._is_generation_active(generation):
            db.save_watcher_event(event)
            # Zero-Move AI 가상 폴더 트리에도 신규 파일 즉시 반영
            try:
                from .virtual_tree import build_virtual_tree

                build_virtual_tree(settings, db, mode="hybrid")
            except Exception:
                pass

    def approve_event(self, event_id: str, profile: str) -> dict:
        db = ProfileDatabase(profile)
        settings = db.load_settings()
        evt = db.get_watcher_event(event_id)
        if evt is None:
            raise KeyError(f"감시 이벤트를 찾을 수 없습니다: {event_id}")
        if evt.status != "pending":
            raise ValueError(f"대기(pending) 상태가 아닌 이벤트는 승인할 수 없습니다 (현재: {evt.status})")

        src = Path(evt.source_path)
        rec = db.get_file_by_path(str(src.resolve()))
        file_id = rec.id if rec else str(uuid.uuid4())
        target_path = Path(evt.suggested_target_path)

        if evt.target_root:
            target_root = Path(evt.target_root)
        else:
            folder_depth = len([p for p in evt.suggested_folder.split("/") if p])
            target_root = target_path.parent
            for _ in range(folder_depth):
                target_root = target_root.parent

        batch = move_single_file_as_batch(
            file_id=file_id,
            source_path=src,
            target_root=target_root,
            target_folder=evt.suggested_folder,
            target_filename=target_path.name,
            settings=settings,
            db=db,
        )
        evt.status = "approved"
        db.save_watcher_event(evt)
        return {"event": evt.model_dump(), "batch": batch.model_dump()}

    def dismiss_event(self, event_id: str, profile: str) -> WatcherEvent:
        db = ProfileDatabase(profile)
        evt = db.get_watcher_event(event_id)
        if evt is None:
            raise KeyError(f"감시 이벤트를 찾을 수 없습니다: {event_id}")
        evt.status = "dismissed"
        db.save_watcher_event(evt)
        return evt
