"""프로필별 분리 SQLite 메타데이터·벡터·작업이력·피드백 저장소."""

from __future__ import annotations

import json
import sqlite3
from contextlib import contextmanager
from datetime import datetime, timezone
from pathlib import Path
from typing import Iterator

import numpy as np

from .config import TidySettings, default_settings, get_profile_dir, sanitize_profile_name
from .models import (
    BatchRecord,
    FileRecord,
    OperationRecord,
    OrganizationPlan,
    WatcherEvent,
)
from .safety import restrict_file_permissions


def utc_now_iso() -> str:
    return datetime.now(timezone.utc).isoformat()


class ProfileDatabase:
    """프로필별 독립 SQLite DB (회사 자료와 개인 자료 인덱스 완전 분리)."""

    def __init__(self, profile: str = "work", db_path: Path | None = None) -> None:
        self.profile = sanitize_profile_name(profile)
        self.db_path = db_path or (get_profile_dir(self.profile) / "tidy_ai.db")
        self.db_path.parent.mkdir(parents=True, exist_ok=True)
        self._init_schema()
        restrict_file_permissions(self.db_path)

    @contextmanager
    def connect(self) -> Iterator[sqlite3.Connection]:
        conn = sqlite3.connect(str(self.db_path), timeout=30.0)
        conn.row_factory = sqlite3.Row
        conn.execute("PRAGMA journal_mode=WAL;")
        conn.execute("PRAGMA foreign_keys=ON;")
        try:
            yield conn
            conn.commit()
        except Exception:
            conn.rollback()
            raise
        finally:
            conn.close()

    def _init_schema(self) -> None:
        with self.connect() as conn:
            conn.executescript(
                """
                CREATE TABLE IF NOT EXISTS files (
                    id TEXT PRIMARY KEY,
                    profile TEXT NOT NULL,
                    path TEXT NOT NULL UNIQUE,
                    filename TEXT NOT NULL,
                    extension TEXT NOT NULL,
                    parent_dir TEXT NOT NULL,
                    size_bytes INTEGER NOT NULL,
                    created_at TEXT NOT NULL,
                    modified_at TEXT NOT NULL,
                    sha256 TEXT NOT NULL,
                    perceptual_hash TEXT,
                    content_hash TEXT,
                    mime_group TEXT NOT NULL,
                    extracted_text TEXT NOT NULL,
                    text_preview TEXT NOT NULL,
                    keywords_json TEXT NOT NULL,
                    extraction_method TEXT NOT NULL,
                    slide_texts_json TEXT NOT NULL,
                    metadata_json TEXT NOT NULL,
                    is_sensitive INTEGER NOT NULL DEFAULT 0,
                    is_readonly_source INTEGER NOT NULL DEFAULT 0,
                    indexed_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_files_sha256 ON files(sha256);
                CREATE INDEX IF NOT EXISTS idx_files_parent ON files(parent_dir);
                CREATE INDEX IF NOT EXISTS idx_files_modified ON files(modified_at DESC);

                CREATE TABLE IF NOT EXISTS embeddings (
                    file_id TEXT PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
                    backend TEXT NOT NULL,
                    dim INTEGER NOT NULL,
                    vector BLOB NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS plans (
                    plan_id TEXT PRIMARY KEY,
                    profile TEXT NOT NULL,
                    source_dir TEXT NOT NULL,
                    target_root TEXT NOT NULL,
                    mode TEXT NOT NULL,
                    threshold REAL NOT NULL,
                    payload_json TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS batches (
                    batch_id TEXT PRIMARY KEY,
                    plan_id TEXT,
                    profile TEXT NOT NULL,
                    source_dir TEXT NOT NULL,
                    target_root TEXT NOT NULL,
                    status TEXT NOT NULL,
                    moved_count INTEGER NOT NULL,
                    failed_count INTEGER NOT NULL,
                    created_dirs_json TEXT NOT NULL DEFAULT '[]',
                    created_at TEXT NOT NULL,
                    rolled_back_at TEXT
                );

                CREATE TABLE IF NOT EXISTS operations (
                    op_id TEXT PRIMARY KEY,
                    batch_id TEXT NOT NULL REFERENCES batches(batch_id) ON DELETE CASCADE,
                    file_id TEXT NOT NULL,
                    source_path TEXT NOT NULL,
                    target_path TEXT NOT NULL,
                    sha256_before TEXT NOT NULL,
                    sha256_after TEXT NOT NULL,
                    verified INTEGER NOT NULL,
                    status TEXT NOT NULL,
                    error TEXT,
                    created_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_ops_batch ON operations(batch_id);

                CREATE TABLE IF NOT EXISTS feedback (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    profile TEXT NOT NULL,
                    file_id TEXT NOT NULL,
                    filename TEXT NOT NULL,
                    keywords_json TEXT NOT NULL,
                    chosen_folder TEXT NOT NULL,
                    dim INTEGER NOT NULL,
                    vector BLOB,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS watcher_events (
                    event_id TEXT PRIMARY KEY,
                    profile TEXT NOT NULL,
                    source_path TEXT NOT NULL,
                    filename TEXT NOT NULL,
                    suggested_folder TEXT NOT NULL,
                    suggested_target_path TEXT NOT NULL,
                    target_root TEXT NOT NULL DEFAULT '',
                    score REAL NOT NULL,
                    status TEXT NOT NULL,
                    reason TEXT NOT NULL,
                    detected_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS settings (
                    profile TEXT PRIMARY KEY,
                    payload_json TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS virtual_trees (
                    profile TEXT PRIMARY KEY,
                    payload_json TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS evolution_runs (
                    run_id TEXT PRIMARY KEY,
                    profile TEXT NOT NULL,
                    generation INTEGER NOT NULL,
                    changes_count INTEGER NOT NULL,
                    summary TEXT NOT NULL,
                    payload_json TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_evo_created ON evolution_runs(created_at DESC);
                """
            )
            # 기존 DB 마이그레이션: watcher_events.target_root 누락 시 보강
            cols = {
                r["name"]
                for r in conn.execute("PRAGMA table_info(watcher_events)").fetchall()
            }
            if "target_root" not in cols:
                conn.execute("ALTER TABLE watcher_events ADD COLUMN target_root TEXT NOT NULL DEFAULT ''")

    # ---------- Settings ----------

    def load_settings(self) -> TidySettings:
        with self.connect() as conn:
            row = conn.execute(
                "SELECT payload_json FROM settings WHERE profile = ?", (self.profile,)
            ).fetchone()
        if row:
            try:
                return TidySettings.model_validate_json(row["payload_json"])
            except Exception:
                pass
        return default_settings(self.profile)

    def save_settings(self, settings: TidySettings) -> TidySettings:
        settings.profile = self.profile
        with self.connect() as conn:
            conn.execute(
                """
                INSERT INTO settings(profile, payload_json, updated_at)
                VALUES(?, ?, ?)
                ON CONFLICT(profile) DO UPDATE SET
                    payload_json = excluded.payload_json,
                    updated_at = excluded.updated_at
                """,
                (self.profile, settings.model_dump_json(), utc_now_iso()),
            )
        return settings

    # ---------- Virtual AI Folder Tree ----------

    def save_virtual_tree(self, payload_json: str) -> None:
        with self.connect() as conn:
            conn.execute(
                """
                INSERT INTO virtual_trees(profile, payload_json, updated_at)
                VALUES(?, ?, ?)
                ON CONFLICT(profile) DO UPDATE SET
                    payload_json = excluded.payload_json,
                    updated_at = excluded.updated_at
                """,
                (self.profile, payload_json, utc_now_iso()),
            )

    def load_virtual_tree(self) -> str | None:
        with self.connect() as conn:
            row = conn.execute(
                "SELECT payload_json FROM virtual_trees WHERE profile = ?", (self.profile,)
            ).fetchone()
        return str(row["payload_json"]) if row else None

    # ---------- Evolution History ----------

    def next_evolution_generation(self) -> int:
        with self.connect() as conn:
            row = conn.execute(
                "SELECT COALESCE(MAX(generation), 0) AS g FROM evolution_runs WHERE profile = ?",
                (self.profile,),
            ).fetchone()
        return int(row["g"]) + 1 if row else 1

    def save_evolution_run(
        self,
        run_id: str,
        generation: int,
        changes_count: int,
        summary: str,
        payload_json: str,
    ) -> None:
        with self.connect() as conn:
            conn.execute(
                """
                INSERT INTO evolution_runs(run_id, profile, generation, changes_count, summary, payload_json, created_at)
                VALUES(?, ?, ?, ?, ?, ?, ?)
                """,
                (run_id, self.profile, generation, changes_count, summary, payload_json, utc_now_iso()),
            )

    def list_evolution_runs(self, limit: int = 15) -> list[str]:
        with self.connect() as conn:
            rows = conn.execute(
                "SELECT payload_json FROM evolution_runs WHERE profile = ? ORDER BY generation DESC LIMIT ?",
                (self.profile, limit),
            ).fetchall()
        return [str(r["payload_json"]) for r in rows]

    # ---------- Files ----------

    def upsert_file(self, record: FileRecord) -> None:
        with self.connect() as conn:
            # 같은 경로에 기존 ID가 있으면 갱신 시 외래키 보존
            existing = conn.execute(
                "SELECT id FROM files WHERE path = ?", (record.path,)
            ).fetchone()
            if existing and existing["id"] != record.id:
                record.id = existing["id"]

            conn.execute(
                """
                INSERT INTO files (
                    id, profile, path, filename, extension, parent_dir, size_bytes,
                    created_at, modified_at, sha256, perceptual_hash, content_hash,
                    mime_group, extracted_text, text_preview, keywords_json,
                    extraction_method, slide_texts_json, metadata_json,
                    is_sensitive, is_readonly_source, indexed_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                ON CONFLICT(id) DO UPDATE SET
                    path = excluded.path,
                    filename = excluded.filename,
                    extension = excluded.extension,
                    parent_dir = excluded.parent_dir,
                    size_bytes = excluded.size_bytes,
                    created_at = excluded.created_at,
                    modified_at = excluded.modified_at,
                    sha256 = excluded.sha256,
                    perceptual_hash = excluded.perceptual_hash,
                    content_hash = excluded.content_hash,
                    mime_group = excluded.mime_group,
                    extracted_text = excluded.extracted_text,
                    text_preview = excluded.text_preview,
                    keywords_json = excluded.keywords_json,
                    extraction_method = excluded.extraction_method,
                    slide_texts_json = excluded.slide_texts_json,
                    metadata_json = excluded.metadata_json,
                    is_sensitive = excluded.is_sensitive,
                    is_readonly_source = excluded.is_readonly_source,
                    indexed_at = excluded.indexed_at
                """,
                (
                    record.id,
                    self.profile,
                    record.path,
                    record.filename,
                    record.extension,
                    record.parent_dir,
                    record.size_bytes,
                    record.created_at,
                    record.modified_at,
                    record.sha256,
                    record.perceptual_hash,
                    record.content_hash,
                    record.mime_group,
                    record.extracted_text,
                    record.text_preview,
                    json.dumps(record.keywords, ensure_ascii=False),
                    record.extraction_method,
                    json.dumps(record.slide_texts, ensure_ascii=False),
                    json.dumps(record.metadata, ensure_ascii=False),
                    1 if record.is_sensitive else 0,
                    1 if record.is_readonly_source else 0,
                    record.indexed_at or utc_now_iso(),
                ),
            )

    def _row_to_file(self, row: sqlite3.Row) -> FileRecord:
        return FileRecord(
            id=row["id"],
            profile=row["profile"],
            path=row["path"],
            filename=row["filename"],
            extension=row["extension"],
            parent_dir=row["parent_dir"],
            size_bytes=row["size_bytes"],
            created_at=row["created_at"],
            modified_at=row["modified_at"],
            sha256=row["sha256"],
            perceptual_hash=row["perceptual_hash"],
            content_hash=row["content_hash"],
            mime_group=row["mime_group"],
            extracted_text=row["extracted_text"],
            text_preview=row["text_preview"],
            keywords=json.loads(row["keywords_json"]),
            extraction_method=row["extraction_method"],
            slide_texts=json.loads(row["slide_texts_json"]),
            metadata=json.loads(row["metadata_json"]),
            is_sensitive=bool(row["is_sensitive"]),
            is_readonly_source=bool(row["is_readonly_source"]),
            indexed_at=row["indexed_at"],
        )

    def list_files_in_dir(self, parent_dir: str) -> list[FileRecord]:
        """특정 디렉토리 직속 파일만 인덱스로 O(log N) 초고속 조회 (Finder 리스팅 전용)."""
        norm = str(Path(parent_dir).resolve())
        with self.connect() as conn:
            rows = conn.execute(
                "SELECT * FROM files WHERE parent_dir = ?",
                (norm,),
            ).fetchall()
        return [self._row_to_file(r) for r in rows]

    def list_recent_files(self, limit: int = 10000) -> list[FileRecord]:
        """최근 수정된 상위 N개 파일만 조회 (대용량 DB에서도 빠른 가상 트리/검색 보장)."""
        with self.connect() as conn:
            rows = conn.execute(
                "SELECT * FROM files ORDER BY modified_at DESC LIMIT ?",
                (limit,),
            ).fetchall()
        return [self._row_to_file(r) for r in rows]

    def list_files(self, path_prefix: str | None = None) -> list[FileRecord]:
        with self.connect() as conn:
            if path_prefix:
                prefix_norm = str(Path(path_prefix).resolve())
                rows = conn.execute(
                    "SELECT * FROM files WHERE path = ? OR path LIKE ? ORDER BY modified_at DESC",
                    (prefix_norm, prefix_norm.rstrip("/\\") + "%"),
                ).fetchall()
            else:
                rows = conn.execute(
                    "SELECT * FROM files ORDER BY modified_at DESC"
                ).fetchall()
        records = [self._row_to_file(r) for r in rows]
        if path_prefix:
            root = Path(path_prefix).resolve()
            filtered: list[FileRecord] = []
            for rec in records:
                try:
                    Path(rec.path).resolve().relative_to(root)
                    filtered.append(rec)
                except ValueError:
                    continue
            return filtered
        return records

    def get_file(self, file_id: str) -> FileRecord | None:
        with self.connect() as conn:
            row = conn.execute("SELECT * FROM files WHERE id = ?", (file_id,)).fetchone()
        return self._row_to_file(row) if row else None

    def get_file_by_path(self, path: str) -> FileRecord | None:
        with self.connect() as conn:
            row = conn.execute("SELECT * FROM files WHERE path = ?", (path,)).fetchone()
        return self._row_to_file(row) if row else None

    def count_files(self) -> int:
        with self.connect() as conn:
            row = conn.execute("SELECT COUNT(*) AS cnt FROM files").fetchone()
        return int(row["cnt"]) if row else 0

    def update_file_path(self, file_id: str, new_path: str) -> None:
        p = Path(new_path)
        new_path_str = str(p)
        with self.connect() as conn:
            # 대상 경로에 남아있던 stale 레코드로 인한 UNIQUE 제약 충돌 방지
            conn.execute(
                "DELETE FROM files WHERE path = ? AND id != ?",
                (new_path_str, file_id),
            )
            conn.execute(
                "UPDATE files SET path = ?, filename = ?, parent_dir = ?, indexed_at = ? WHERE id = ?",
                (new_path_str, p.name, str(p.parent), utc_now_iso(), file_id),
            )

    def update_directory_prefix(self, old_dir: Path, new_dir: Path) -> int:
        """디렉토리 이름 변경 시 하위 인덱싱 파일들의 경로(path, parent_dir)를 일괄 갱신."""
        old_root = old_dir.resolve()
        new_root = new_dir.resolve()
        records = self.list_files(str(old_root))
        updated = 0
        with self.connect() as conn:
            for rec in records:
                try:
                    rel = Path(rec.path).resolve().relative_to(old_root)
                except ValueError:
                    continue
                new_path = new_root / rel
                new_path_str = str(new_path)
                conn.execute(
                    "DELETE FROM files WHERE path = ? AND id != ?",
                    (new_path_str, rec.id),
                )
                conn.execute(
                    "UPDATE files SET path = ?, filename = ?, parent_dir = ?, indexed_at = ? WHERE id = ?",
                    (new_path_str, new_path.name, str(new_path.parent), utc_now_iso(), rec.id),
                )
                updated += 1
        return updated

    def prune_missing_files(self, root_dir: str) -> int:
        """지정 경로 아래에서 실제 디스크에 더 이상 존재하지 않는 레코드 제거."""
        records = self.list_files(root_dir)
        removed = 0
        with self.connect() as conn:
            for rec in records:
                if not Path(rec.path).exists():
                    conn.execute("DELETE FROM files WHERE id = ?", (rec.id,))
                    removed += 1
        return removed

    def prune_hidden_files(self) -> int:
        """숨김 캐시 디렉토리(.agent-browser, .android 등) 및 숨김 파일 찌꺼기 레코드 일괄 정리."""
        from .safety import is_hidden_cache_path

        removed = 0
        with self.connect() as conn:
            rows = conn.execute("SELECT id, path FROM files").fetchall()
            stale_ids = [
                row["id"] for row in rows if is_hidden_cache_path(Path(row["path"]))
            ]
            if stale_ids:
                chunk_size = 500
                for i in range(0, len(stale_ids), chunk_size):
                    chunk = stale_ids[i : i + chunk_size]
                    placeholders = ",".join("?" for _ in chunk)
                    conn.execute(f"DELETE FROM embeddings WHERE file_id IN ({placeholders})", chunk)
                    conn.execute(f"DELETE FROM files WHERE id IN ({placeholders})", chunk)
                removed = len(stale_ids)
        return removed

    # ---------- Embeddings ----------

    def upsert_embedding(self, file_id: str, vector: np.ndarray, backend: str) -> None:
        vec = np.asarray(vector, dtype=np.float32).reshape(-1)
        with self.connect() as conn:
            conn.execute(
                """
                INSERT INTO embeddings(file_id, backend, dim, vector, updated_at)
                VALUES(?, ?, ?, ?, ?)
                ON CONFLICT(file_id) DO UPDATE SET
                    backend = excluded.backend,
                    dim = excluded.dim,
                    vector = excluded.vector,
                    updated_at = excluded.updated_at
                """,
                (file_id, backend, int(vec.shape[0]), vec.tobytes(), utc_now_iso()),
            )

    def get_embeddings(self, file_ids: list[str] | None = None) -> dict[str, tuple[str, np.ndarray]]:
        rows: list[sqlite3.Row] = []
        with self.connect() as conn:
            if file_ids is not None:
                if not file_ids:
                    return {}
                # SQLite 변수 한도(999) 초과 방지 청크 분할
                chunk_size = 500
                for i in range(0, len(file_ids), chunk_size):
                    chunk = file_ids[i : i + chunk_size]
                    placeholders = ",".join("?" for _ in chunk)
                    rows.extend(
                        conn.execute(
                            f"SELECT file_id, backend, dim, vector FROM embeddings WHERE file_id IN ({placeholders})",
                            chunk,
                        ).fetchall()
                    )
            else:
                rows = conn.execute(
                    "SELECT file_id, backend, dim, vector FROM embeddings"
                ).fetchall()
        result: dict[str, tuple[str, np.ndarray]] = {}
        for row in rows:
            arr = np.frombuffer(row["vector"], dtype=np.float32).copy()
            result[row["file_id"]] = (row["backend"], arr)
        return result

    # ---------- Plans ----------

    def save_plan(self, plan: OrganizationPlan) -> None:
        with self.connect() as conn:
            conn.execute(
                """
                INSERT INTO plans(plan_id, profile, source_dir, target_root, mode, threshold, payload_json, created_at)
                VALUES(?, ?, ?, ?, ?, ?, ?, ?)
                ON CONFLICT(plan_id) DO UPDATE SET
                    threshold = excluded.threshold,
                    payload_json = excluded.payload_json
                """,
                (
                    plan.plan_id,
                    self.profile,
                    plan.source_dir,
                    plan.target_root,
                    plan.mode,
                    plan.threshold,
                    plan.model_dump_json(),
                    plan.created_at,
                ),
            )

    def get_plan(self, plan_id: str) -> OrganizationPlan | None:
        with self.connect() as conn:
            row = conn.execute("SELECT payload_json FROM plans WHERE plan_id = ?", (plan_id,)).fetchone()
        if not row:
            return None
        return OrganizationPlan.model_validate_json(row["payload_json"])

    def get_latest_plan(self) -> OrganizationPlan | None:
        with self.connect() as conn:
            row = conn.execute(
                "SELECT payload_json FROM plans ORDER BY created_at DESC LIMIT 1"
            ).fetchone()
        if not row:
            return None
        return OrganizationPlan.model_validate_json(row["payload_json"])

    # ---------- Batches & Operations (Undo) ----------

    def save_batch(self, batch: BatchRecord, created_dirs: list[str] | None = None) -> None:
        with self.connect() as conn:
            conn.execute(
                """
                INSERT INTO batches(
                    batch_id, plan_id, profile, source_dir, target_root,
                    status, moved_count, failed_count, created_dirs_json, created_at, rolled_back_at
                ) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                ON CONFLICT(batch_id) DO UPDATE SET
                    status = excluded.status,
                    moved_count = excluded.moved_count,
                    failed_count = excluded.failed_count,
                    rolled_back_at = excluded.rolled_back_at
                """,
                (
                    batch.batch_id,
                    batch.plan_id,
                    self.profile,
                    batch.source_dir,
                    batch.target_root,
                    batch.status,
                    batch.moved_count,
                    batch.failed_count,
                    json.dumps(created_dirs or [], ensure_ascii=False),
                    batch.created_at,
                    batch.rolled_back_at,
                ),
            )
            for op in batch.operations:
                conn.execute(
                    """
                    INSERT INTO operations(
                        op_id, batch_id, file_id, source_path, target_path,
                        sha256_before, sha256_after, verified, status, error, created_at
                    ) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                    ON CONFLICT(op_id) DO UPDATE SET
                        status = excluded.status,
                        error = excluded.error
                    """,
                    (
                        op.op_id,
                        batch.batch_id,
                        op.file_id,
                        op.source_path,
                        op.target_path,
                        op.sha256_before,
                        op.sha256_after,
                        1 if op.verified else 0,
                        op.status,
                        op.error,
                        op.created_at,
                    ),
                )

    def list_batches(self, limit: int = 30) -> list[BatchRecord]:
        with self.connect() as conn:
            rows = conn.execute(
                "SELECT * FROM batches ORDER BY created_at DESC LIMIT ?", (limit,)
            ).fetchall()
            batches: list[BatchRecord] = []
            for row in rows:
                op_rows = conn.execute(
                    "SELECT * FROM operations WHERE batch_id = ? ORDER BY created_at ASC",
                    (row["batch_id"],),
                ).fetchall()
                ops = [
                    OperationRecord(
                        op_id=o["op_id"],
                        batch_id=o["batch_id"],
                        file_id=o["file_id"],
                        source_path=o["source_path"],
                        target_path=o["target_path"],
                        sha256_before=o["sha256_before"],
                        sha256_after=o["sha256_after"],
                        verified=bool(o["verified"]),
                        status=o["status"],
                        error=o["error"],
                        created_at=o["created_at"],
                    )
                    for o in op_rows
                ]
                batches.append(
                    BatchRecord(
                        batch_id=row["batch_id"],
                        plan_id=row["plan_id"],
                        profile=row["profile"],
                        source_dir=row["source_dir"],
                        target_root=row["target_root"],
                        status=row["status"],
                        moved_count=row["moved_count"],
                        failed_count=row["failed_count"],
                        created_at=row["created_at"],
                        rolled_back_at=row["rolled_back_at"],
                        operations=ops,
                    )
                )
        return batches

    def get_batch_with_dirs(self, batch_id: str) -> tuple[BatchRecord | None, list[str]]:
        with self.connect() as conn:
            row = conn.execute(
                "SELECT * FROM batches WHERE batch_id = ?", (batch_id,)
            ).fetchone()
            if not row:
                return None, []
            op_rows = conn.execute(
                "SELECT * FROM operations WHERE batch_id = ? ORDER BY created_at ASC",
                (batch_id,),
            ).fetchall()
        ops = [
            OperationRecord(
                op_id=o["op_id"],
                batch_id=o["batch_id"],
                file_id=o["file_id"],
                source_path=o["source_path"],
                target_path=o["target_path"],
                sha256_before=o["sha256_before"],
                sha256_after=o["sha256_after"],
                verified=bool(o["verified"]),
                status=o["status"],
                error=o["error"],
                created_at=o["created_at"],
            )
            for o in op_rows
        ]
        batch = BatchRecord(
            batch_id=row["batch_id"],
            plan_id=row["plan_id"],
            profile=row["profile"],
            source_dir=row["source_dir"],
            target_root=row["target_root"],
            status=row["status"],
            moved_count=row["moved_count"],
            failed_count=row["failed_count"],
            created_at=row["created_at"],
            rolled_back_at=row["rolled_back_at"],
            operations=ops,
        )
        created_dirs = json.loads(row["created_dirs_json"] or "[]")
        return batch, created_dirs

    # ---------- Feedback Learning ----------

    def record_feedback(
        self,
        file_id: str,
        filename: str,
        keywords: list[str],
        chosen_folder: str,
        vector: np.ndarray | None = None,
    ) -> None:
        vec_bytes = np.asarray(vector, dtype=np.float32).tobytes() if vector is not None else None
        dim = int(vector.shape[0]) if vector is not None else 0
        with self.connect() as conn:
            conn.execute(
                """
                INSERT INTO feedback(profile, file_id, filename, keywords_json, chosen_folder, dim, vector, created_at)
                VALUES(?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    self.profile,
                    file_id,
                    filename,
                    json.dumps(keywords, ensure_ascii=False),
                    chosen_folder,
                    dim,
                    vec_bytes,
                    utc_now_iso(),
                ),
            )

    def list_feedback(self) -> list[dict]:
        with self.connect() as conn:
            rows = conn.execute(
                "SELECT * FROM feedback ORDER BY created_at DESC LIMIT 500"
            ).fetchall()
        items: list[dict] = []
        for row in rows:
            vec = (
                np.frombuffer(row["vector"], dtype=np.float32).copy()
                if row["vector"] is not None
                else None
            )
            items.append(
                {
                    "id": row["id"],
                    "file_id": row["file_id"],
                    "filename": row["filename"],
                    "keywords": json.loads(row["keywords_json"]),
                    "chosen_folder": row["chosen_folder"],
                    "vector": vec,
                    "created_at": row["created_at"],
                }
            )
        return items

    # ---------- Watcher Events ----------

    def save_watcher_event(self, event: WatcherEvent) -> None:
        with self.connect() as conn:
            conn.execute(
                """
                INSERT INTO watcher_events(
                    event_id, profile, source_path, filename, suggested_folder,
                    suggested_target_path, target_root, score, status, reason, detected_at
                ) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                ON CONFLICT(event_id) DO UPDATE SET
                    status = excluded.status,
                    suggested_folder = excluded.suggested_folder,
                    suggested_target_path = excluded.suggested_target_path,
                    target_root = excluded.target_root
                """,
                (
                    event.event_id,
                    self.profile,
                    event.source_path,
                    event.filename,
                    event.suggested_folder,
                    event.suggested_target_path,
                    event.target_root,
                    event.score,
                    event.status,
                    event.reason,
                    event.detected_at,
                ),
            )

    def list_watcher_events(self, limit: int = 100) -> list[WatcherEvent]:
        with self.connect() as conn:
            rows = conn.execute(
                "SELECT * FROM watcher_events ORDER BY detected_at DESC LIMIT ?", (limit,)
            ).fetchall()
        return [
            WatcherEvent(
                event_id=r["event_id"],
                profile=r["profile"],
                source_path=r["source_path"],
                filename=r["filename"],
                suggested_folder=r["suggested_folder"],
                suggested_target_path=r["suggested_target_path"],
                target_root=r["target_root"] or "",
                score=r["score"],
                status=r["status"],
                reason=r["reason"],
                detected_at=r["detected_at"],
            )
            for r in rows
        ]

    def get_watcher_event(self, event_id: str) -> WatcherEvent | None:
        with self.connect() as conn:
            r = conn.execute(
                "SELECT * FROM watcher_events WHERE event_id = ?", (event_id,)
            ).fetchone()
        if not r:
            return None
        return WatcherEvent(
            event_id=r["event_id"],
            profile=r["profile"],
            source_path=r["source_path"],
            filename=r["filename"],
            suggested_folder=r["suggested_folder"],
            suggested_target_path=r["suggested_target_path"],
            target_root=r["target_root"] or "",
            score=r["score"],
            status=r["status"],
            reason=r["reason"],
            detected_at=r["detected_at"],
        )
