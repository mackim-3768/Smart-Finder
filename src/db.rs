use crate::config::{get_profile_dir, sanitize_profile_name, TidySettings};
use crate::models::{EvolutionRunResult, FileRecord, VirtualTreeSnapshot};
use crate::safety::is_hidden_cache_path;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub fn utc_now_iso() -> String {
    Utc::now().to_rfc3339()
}

pub struct ProfileDatabase {
    pub profile: String,
    pub db_path: PathBuf,
}

impl ProfileDatabase {
    pub fn new(profile: &str) -> Self {
        let safe = sanitize_profile_name(profile);
        let db_path = get_profile_dir(&safe).join("smart_finder.db");
        Self::open_at(db_path, &safe)
    }

    pub fn open_at(db_path: PathBuf, profile: &str) -> Self {
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let safe = sanitize_profile_name(profile);
        let db = Self {
            profile: safe,
            db_path,
        };
        let _ = db.init_schema();
        db
    }

    pub fn connect(&self) -> rusqlite::Result<Connection> {
        let conn = Connection::open(&self.db_path)?;
        conn.busy_timeout(std::time::Duration::from_millis(5000))?;
        let _ = conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;");
        Ok(conn)
    }

    fn init_schema(&self) -> rusqlite::Result<()> {
        let conn = self.connect()?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS settings (
                profile TEXT PRIMARY KEY,
                json_data TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS files (
                id TEXT PRIMARY KEY,
                profile TEXT NOT NULL,
                path TEXT UNIQUE NOT NULL,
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
                is_sensitive INTEGER NOT NULL DEFAULT 0,
                is_readonly_source INTEGER NOT NULL DEFAULT 0,
                indexed_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_files_parent ON files(parent_dir);
            CREATE INDEX IF NOT EXISTS idx_files_modified ON files(modified_at DESC);
            CREATE TABLE IF NOT EXISTS embeddings (
                file_id TEXT PRIMARY KEY,
                backend TEXT NOT NULL,
                dim INTEGER NOT NULL,
                vector BLOB NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS feedback (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                file_id TEXT NOT NULL,
                target_folder TEXT NOT NULL,
                vector BLOB NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS virtual_tree (
                profile TEXT PRIMARY KEY,
                snapshot_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS evolution_runs (
                run_id TEXT PRIMARY KEY,
                profile TEXT NOT NULL,
                generation INTEGER NOT NULL,
                result_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            "#,
        )
    }

    pub fn load_settings(&self) -> TidySettings {
        if let Ok(conn) = self.connect() {
            if let Ok(Some(raw)) = conn
                .query_row(
                    "SELECT json_data FROM settings WHERE profile = ?1",
                    params![self.profile],
                    |row| row.get::<_, String>(0),
                )
                .optional()
            {
                if let Ok(mut parsed) = serde_json::from_str::<TidySettings>(&raw) {
                    parsed.profile = self.profile.clone();
                    let has_legacy_taxonomy = parsed.review_folder == "99. Review"
                        || parsed.categories.iter().any(|c| {
                            c.folder.starts_with("01. ThunderSoft")
                                || c.folder.starts_with("02. YONLAB")
                                || c.folder.starts_with("03. Personal")
                                || c.folder.starts_with("04. Development")
                                || c.folder.starts_with("05. Auto Clusters")
                                || c.folder.starts_with("99. Review")
                        });
                    if parsed.categories.is_empty() || has_legacy_taxonomy {
                        let fresh = TidySettings::default_for_profile(&self.profile);
                        parsed.categories = fresh.categories;
                        parsed.review_folder = fresh.review_folder;
                        if parsed.auto_threshold >= 85.0 {
                            parsed.auto_threshold = fresh.auto_threshold;
                        }
                        let _ = self.save_settings(&parsed);
                        let _ = conn.execute(
                            "DELETE FROM virtual_tree WHERE profile = ?1",
                            params![self.profile],
                        );
                    }
                    return parsed;
                }
            }
        }
        let defaults = TidySettings::default_for_profile(&self.profile);
        let _ = self.save_settings(&defaults);
        defaults
    }

    pub fn save_settings(&self, settings: &TidySettings) -> rusqlite::Result<()> {
        let conn = self.connect()?;
        let json = serde_json::to_string(settings).unwrap_or_else(|_| "{}".into());
        conn.execute(
            "INSERT INTO settings(profile, json_data, updated_at) VALUES(?1, ?2, ?3)
             ON CONFLICT(profile) DO UPDATE SET json_data=excluded.json_data, updated_at=excluded.updated_at",
            params![self.profile, json, utc_now_iso()],
        )?;
        Ok(())
    }

    fn row_to_file(row: &rusqlite::Row<'_>) -> rusqlite::Result<FileRecord> {
        let kw_raw: String = row.get("keywords_json")?;
        let keywords: Vec<String> = serde_json::from_str(&kw_raw).unwrap_or_default();
        Ok(FileRecord {
            id: row.get("id")?,
            profile: row.get("profile")?,
            path: row.get("path")?,
            filename: row.get("filename")?,
            extension: row.get("extension")?,
            parent_dir: row.get("parent_dir")?,
            size_bytes: row.get::<_, i64>("size_bytes")?.max(0) as u64,
            created_at: row.get("created_at")?,
            modified_at: row.get("modified_at")?,
            sha256: row.get("sha256")?,
            perceptual_hash: row.get("perceptual_hash")?,
            content_hash: row.get("content_hash")?,
            mime_group: row.get("mime_group")?,
            extracted_text: row.get("extracted_text")?,
            text_preview: row.get("text_preview")?,
            keywords,
            extraction_method: row.get("extraction_method")?,
            is_sensitive: row.get::<_, i64>("is_sensitive")? != 0,
            is_readonly_source: row.get::<_, i64>("is_readonly_source")? != 0,
            indexed_at: row.get("indexed_at")?,
        })
    }

    pub fn upsert_file(&self, rec: &FileRecord) -> rusqlite::Result<()> {
        let conn = self.connect()?;
        let kw_json = serde_json::to_string(&rec.keywords).unwrap_or_else(|_| "[]".into());
        conn.execute(
            r#"
            INSERT INTO files(
                id, profile, path, filename, extension, parent_dir, size_bytes,
                created_at, modified_at, sha256, perceptual_hash, content_hash,
                mime_group, extracted_text, text_preview, keywords_json,
                extraction_method, is_sensitive, is_readonly_source, indexed_at
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)
            ON CONFLICT(path) DO UPDATE SET
                filename=excluded.filename,
                extension=excluded.extension,
                parent_dir=excluded.parent_dir,
                size_bytes=excluded.size_bytes,
                modified_at=excluded.modified_at,
                sha256=excluded.sha256,
                perceptual_hash=excluded.perceptual_hash,
                content_hash=excluded.content_hash,
                mime_group=excluded.mime_group,
                extracted_text=excluded.extracted_text,
                text_preview=excluded.text_preview,
                keywords_json=excluded.keywords_json,
                extraction_method=excluded.extraction_method,
                is_sensitive=excluded.is_sensitive,
                is_readonly_source=excluded.is_readonly_source,
                indexed_at=excluded.indexed_at
            "#,
            params![
                rec.id,
                rec.profile,
                rec.path,
                rec.filename,
                rec.extension,
                rec.parent_dir,
                rec.size_bytes as i64,
                rec.created_at,
                rec.modified_at,
                rec.sha256,
                rec.perceptual_hash,
                rec.content_hash,
                rec.mime_group,
                rec.extracted_text,
                rec.text_preview,
                kw_json,
                rec.extraction_method,
                if rec.is_sensitive { 1 } else { 0 },
                if rec.is_readonly_source { 1 } else { 0 },
                rec.indexed_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_file_by_path(&self, path: &str) -> Option<FileRecord> {
        let conn = self.connect().ok()?;
        conn.query_row(
            "SELECT * FROM files WHERE path = ?1",
            params![path],
            Self::row_to_file,
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn list_recent_files(&self, limit: usize) -> Vec<FileRecord> {
        let Ok(conn) = self.connect() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare("SELECT * FROM files ORDER BY modified_at DESC LIMIT ?1")
        else {
            return Vec::new();
        };
        let rows = stmt
            .query_map(params![limit as i64], Self::row_to_file)
            .ok();
        match rows {
            Some(iter) => iter.filter_map(Result::ok).collect(),
            None => Vec::new(),
        }
    }

    pub fn list_files_under(&self, prefix: &str, limit: usize) -> Vec<FileRecord> {
        let Ok(conn) = self.connect() else {
            return Vec::new();
        };
        let clean = prefix.trim_end_matches('/');
        let like_pat = format!("{clean}/%");
        let Ok(mut stmt) = conn.prepare(
            "SELECT * FROM files WHERE path = ?1 OR path LIKE ?2 ORDER BY modified_at DESC LIMIT ?3",
        ) else {
            return Vec::new();
        };
        let rows = stmt
            .query_map(params![clean, like_pat, limit as i64], Self::row_to_file)
            .ok();
        match rows {
            Some(iter) => iter.filter_map(Result::ok).collect(),
            None => Vec::new(),
        }
    }

    pub fn count_files(&self) -> usize {
        let Ok(conn) = self.connect() else {
            return 0;
        };
        conn.query_row("SELECT COUNT(*) FROM files", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            .max(0) as usize
    }

    pub fn count_files_under_root(&self, root: &str) -> usize {
        let Ok(conn) = self.connect() else {
            return 0;
        };
        let clean = root.trim_end_matches('/');
        let like_pat = format!("{clean}/%");
        conn.query_row(
            "SELECT COUNT(*) FROM files WHERE path = ?1 OR path LIKE ?2",
            params![clean, like_pat],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
        .max(0) as usize
    }

    pub fn prune_missing_files(&self, root_dir: &str) -> usize {
        let Ok(conn) = self.connect() else {
            return 0;
        };
        let recs = self.list_files_under(root_dir, 50_000);
        let mut removed = 0;
        for rec in recs {
            if !Path::new(&rec.path).exists() {
                if conn
                    .execute("DELETE FROM files WHERE id = ?1", params![rec.id])
                    .is_ok()
                {
                    let _ = conn.execute("DELETE FROM embeddings WHERE file_id = ?1", params![rec.id]);
                    removed += 1;
                }
            }
        }
        removed
    }

    pub fn prune_hidden_files(&self) -> usize {
        let Ok(conn) = self.connect() else {
            return 0;
        };
        let mut stale_ids = Vec::new();
        if let Ok(mut stmt) = conn.prepare("SELECT id, path FROM files") {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            }) {
                for pair in rows.flatten() {
                    if is_hidden_cache_path(Path::new(&pair.1)) {
                        stale_ids.push(pair.0);
                    }
                }
            }
        }
        let mut removed = 0;
        for id in &stale_ids {
            let _ = conn.execute("DELETE FROM embeddings WHERE file_id = ?1", params![id]);
            if conn.execute("DELETE FROM files WHERE id = ?1", params![id]).is_ok() {
                removed += 1;
            }
        }
        removed
    }

    pub fn upsert_embedding(&self, file_id: &str, vec: &[f32], backend: &str) -> rusqlite::Result<()> {
        let conn = self.connect()?;
        let mut bytes = Vec::with_capacity(vec.len() * 4);
        for &v in vec {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        conn.execute(
            "INSERT INTO embeddings(file_id, backend, dim, vector, updated_at) VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(file_id) DO UPDATE SET backend=excluded.backend, dim=excluded.dim, vector=excluded.vector, updated_at=excluded.updated_at",
            params![file_id, backend, vec.len() as i64, bytes, utc_now_iso()],
        )?;
        Ok(())
    }

    pub fn get_embeddings(&self) -> HashMap<String, (String, Vec<f32>)> {
        let mut map = HashMap::new();
        let Ok(conn) = self.connect() else {
            return map;
        };
        let Ok(mut stmt) = conn.prepare("SELECT file_id, backend, vector FROM embeddings") else {
            return map;
        };
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Vec<u8>>(2)?,
            ))
        }) {
            for (fid, backend, blob) in rows.flatten() {
                if blob.len() % 4 == 0 {
                    let vec: Vec<f32> = blob
                        .chunks_exact(4)
                        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                        .collect();
                    map.insert(fid, (backend, vec));
                }
            }
        }
        map
    }

    pub fn add_feedback(&self, file_id: &str, target_folder: &str, vec: &[f32]) -> rusqlite::Result<()> {
        let conn = self.connect()?;
        let mut bytes = Vec::with_capacity(vec.len() * 4);
        for &v in vec {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        conn.execute(
            "INSERT INTO feedback(file_id, target_folder, vector, created_at) VALUES(?1,?2,?3,?4)",
            params![file_id, target_folder, bytes, utc_now_iso()],
        )?;
        Ok(())
    }

    pub fn list_feedback(&self) -> Vec<(String, Vec<f32>)> {
        let mut out = Vec::new();
        let Ok(conn) = self.connect() else {
            return out;
        };
        let Ok(mut stmt) = conn.prepare("SELECT target_folder, vector FROM feedback ORDER BY id DESC LIMIT 200") else {
            return out;
        };
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))) {
            for (folder, blob) in rows.flatten() {
                if blob.len() % 4 == 0 {
                    let vec: Vec<f32> = blob
                        .chunks_exact(4)
                        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                        .collect();
                    out.push((folder, vec));
                }
            }
        }
        out
    }

    pub fn save_virtual_tree(&self, snap: &VirtualTreeSnapshot) -> rusqlite::Result<()> {
        let conn = self.connect()?;
        let json = serde_json::to_string(snap).unwrap_or_else(|_| "{}".into());
        conn.execute(
            "INSERT INTO virtual_tree(profile, snapshot_json, updated_at) VALUES(?1,?2,?3)
             ON CONFLICT(profile) DO UPDATE SET snapshot_json=excluded.snapshot_json, updated_at=excluded.updated_at",
            params![self.profile, json, utc_now_iso()],
        )?;
        Ok(())
    }

    pub fn load_virtual_tree(&self) -> Option<VirtualTreeSnapshot> {
        let conn = self.connect().ok()?;
        let raw: String = conn
            .query_row(
                "SELECT snapshot_json FROM virtual_tree WHERE profile = ?1",
                params![self.profile],
                |r| r.get(0),
            )
            .optional()
            .ok()??;
        serde_json::from_str(&raw).ok()
    }

    pub fn next_evolution_generation(&self) -> u32 {
        let Ok(conn) = self.connect() else {
            return 1;
        };
        let max_gen: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(generation), 0) FROM evolution_runs WHERE profile = ?1",
                params![self.profile],
                |r| r.get(0),
            )
            .unwrap_or(0);
        (max_gen + 1).max(1) as u32
    }

    pub fn save_evolution_run(&self, run: &EvolutionRunResult) -> rusqlite::Result<()> {
        let conn = self.connect()?;
        let json = serde_json::to_string(run).unwrap_or_else(|_| "{}".into());
        conn.execute(
            "INSERT INTO evolution_runs(run_id, profile, generation, result_json, created_at) VALUES(?1,?2,?3,?4,?5)",
            params![run.run_id, self.profile, run.generation as i64, json, run.created_at],
        )?;
        Ok(())
    }

    pub fn list_evolution_runs(&self, limit: usize) -> Vec<EvolutionRunResult> {
        let Ok(conn) = self.connect() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT result_json FROM evolution_runs WHERE profile = ?1 ORDER BY generation DESC LIMIT ?2",
        ) else {
            return Vec::new();
        };
        let results = match stmt
            .query_map(params![self.profile, limit as i64], |r| r.get::<_, String>(0))
        {
            Ok(rows) => rows
                .flatten()
                .filter_map(|raw| serde_json::from_str::<EvolutionRunResult>(&raw).ok())
                .collect(),
            Err(_) => Vec::new(),
        };
        results
    }
}
