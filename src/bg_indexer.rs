use crate::audit::resolve_watch_dirs;
use crate::db::{utc_now_iso, ProfileDatabase};
use crate::evolution::run_evolution_pass;
use crate::models::{AutoSyncStatus, EvolutionRunResult, VirtualTreeSnapshot};
use crate::safety::check_dir_exclusion;
use crate::scanner::scan_directory;
use crate::virtual_tree::build_virtual_tree;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct BackgroundCoordinator {
    pub status: Arc<Mutex<AutoSyncStatus>>,
    pub latest_tree: Arc<Mutex<Option<VirtualTreeSnapshot>>>,
    pub latest_evolution: Arc<Mutex<Vec<EvolutionRunResult>>>,
}

impl BackgroundCoordinator {
    pub fn new() -> Self {
        Self {
            status: Arc::new(Mutex::new(AutoSyncStatus {
                phase: "idle".into(),
                ..Default::default()
            })),
            latest_tree: Arc::new(Mutex::new(None)),
            latest_evolution: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn trigger_sync(&self, profile: String, mode: String, extra_dirs: Vec<PathBuf>) {
        {
            let mut st = self.status.lock().unwrap();
            if st.running {
                return;
            }
            st.running = true;
            st.phase = "scanning".into();
            st.error = None;
        }

        let status = Arc::clone(&self.status);
        let latest_tree = Arc::clone(&self.latest_tree);
        let latest_evo = Arc::clone(&self.latest_evolution);

        thread::spawn(move || {
            let db = ProfileDatabase::new(&profile);
            let mut settings = db.load_settings();

            if !extra_dirs.is_empty() {
                let mut current: Vec<String> = if settings.watched_source_dirs.is_empty() {
                    resolve_watch_dirs(&settings)
                        .into_iter()
                        .map(|p| p.to_string_lossy().to_string())
                        .collect()
                } else {
                    settings.watched_source_dirs.clone()
                };
                let mut changed = false;
                for ed in extra_dirs {
                    let s = ed
                        .canonicalize()
                        .unwrap_or(ed)
                        .to_string_lossy()
                        .to_string();
                    if !current.contains(&s) {
                        current.push(s);
                        changed = true;
                    }
                }
                if changed {
                    settings.watched_source_dirs = current;
                    let _ = db.save_settings(&settings);
                }
            }

            db.prune_hidden_files();
            let target_dirs = resolve_watch_dirs(&settings);
            let per_dir_cap = (settings.max_indexed_files / target_dirs.len().max(1)).max(500);
            let mut indexed_acc = 0usize;

            for dir in &target_dirs {
                if check_dir_exclusion(dir, &settings.safety, false).is_some() {
                    continue;
                }
                {
                    let mut st = status.lock().unwrap();
                    st.current_dir = dir
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                }
                let (recs, _) = scan_directory(
                    dir,
                    &settings,
                    &db,
                    true,
                    per_dir_cap,
                    settings.group_git_projects,
                );
                indexed_acc += recs.len();
                {
                    let mut st = status.lock().unwrap();
                    st.indexed_files = indexed_acc;
                }
            }

            {
                let mut st = status.lock().unwrap();
                st.phase = "building_tree".into();
                st.current_dir.clear();
            }
            let _ = build_virtual_tree(&settings, &db, None, &mode, Some(settings.max_indexed_files));

            {
                let mut st = status.lock().unwrap();
                st.phase = "evolving".into();
            }
            let (evo_res, evolved_snap) = run_evolution_pass(&settings, &db, 40);
            let runs = db.list_evolution_runs(15);

            {
                let mut lt = latest_tree.lock().unwrap();
                *lt = Some(evolved_snap.clone());
            }
            {
                let mut le = latest_evo.lock().unwrap();
                *le = runs;
            }
            {
                let mut st = status.lock().unwrap();
                st.running = false;
                st.phase = "idle".into();
                st.indexed_files = evolved_snap.total_files;
                st.total_virtual_folders = evolved_snap.total_folders;
                st.evolution_generation = evo_res.generation;
                st.last_evolution_summary = Some(evo_res.summary);
                st.last_synced_at = Some(utc_now_iso());
            }
        });
    }

    pub fn trigger_evolution_only(&self, profile: String) {
        {
            let mut st = self.status.lock().unwrap();
            if st.running {
                return;
            }
            st.running = true;
            st.phase = "evolving".into();
        }
        let status = Arc::clone(&self.status);
        let latest_tree = Arc::clone(&self.latest_tree);
        let latest_evo = Arc::clone(&self.latest_evolution);
        thread::spawn(move || {
            let db = ProfileDatabase::new(&profile);
            let settings = db.load_settings();
            let (evo_res, snap) = run_evolution_pass(&settings, &db, 40);
            let runs = db.list_evolution_runs(15);
            *latest_tree.lock().unwrap() = Some(snap.clone());
            *latest_evo.lock().unwrap() = runs;
            let mut st = status.lock().unwrap();
            st.running = false;
            st.phase = "idle".into();
            st.indexed_files = snap.total_files;
            st.total_virtual_folders = snap.total_folders;
            st.evolution_generation = evo_res.generation;
            st.last_evolution_summary = Some(evo_res.summary);
            st.last_synced_at = Some(utc_now_iso());
        });
    }

    /// Spawns periodic pure-Rust evolution timer loop (no FSEvents C-extension GIL deadlock).
    pub fn start_periodic_loop(&self, profile: String) {
        let coord = self.clone();
        thread::spawn(move || {
            let mut last_tick = Instant::now();
            loop {
                thread::sleep(Duration::from_secs(15));
                let db = ProfileDatabase::new(&profile);
                let settings = db.load_settings();
                if settings.evolution_interval_minutes == 0 {
                    continue;
                }
                let interval = Duration::from_secs(settings.evolution_interval_minutes as u64 * 60);
                if last_tick.elapsed() >= interval {
                    last_tick = Instant::now();
                    coord.trigger_evolution_only(profile.clone());
                }
            }
        });
    }
}
