use crate::audit::{audit_counts, list_physical_dir};
use crate::bg_indexer::BackgroundCoordinator;
use crate::config::{AppLanguage, CategoryRule, ClusterGranularity, HybridWeights, TidySettings};
use crate::db::ProfileDatabase;
use crate::i18n::Text;
use crate::models::{
    CountAuditResponse, EvolutionRunResult, FsEntry, RagResponse, RootAuditStatus,
    VirtualTreeSnapshot,
};
use crate::rag::rag_query;
use crate::safety::is_executable_file;
use crate::virtual_tree::{list_virtual_folder, load_or_build_virtual_tree, rename_virtual_folder};
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, RichText, Stroke, Vec2,
};
use egui_extras::{Column, TableBuilder};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Finder,
    Blueprint,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Icons,
    List,
    Columns,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Audit,
    Tuning,
    Taxonomy,
    General,
}

struct ColumnPane {
    _path: String,
    entries: Vec<FsEntry>,
    selected_path: Option<String>,
}

pub struct SmartFinderApp {
    profile: String,
    settings: TidySettings,
    draft: TidySettings,
    screen: Screen,
    view_mode: ViewMode,
    settings_tab: SettingsTab,
    show_hidden: bool,

    // Data snapshots
    virtual_tree: VirtualTreeSnapshot,
    evolution_runs: Vec<EvolutionRunResult>,
    coordinator: BackgroundCoordinator,

    // Finder state
    current_path: String,
    columns: Vec<ColumnPane>,
    selected_entry: Option<FsEntry>,
    dir_error: Option<String>,
    nav_history: Vec<String>,
    nav_idx: usize,

    // Thumbnails cache
    thumb_textures: HashMap<String, Option<egui::TextureHandle>>,

    // RAG Search bar
    rag_query_text: String,
    rag_open: bool,
    rag_result: Option<RagResponse>,
    rag_loading: Arc<Mutex<bool>>,
    rag_pending: Arc<Mutex<Option<RagResponse>>>,

    // Blueprint state
    show_evo_log: bool,
    renaming_vfolder: Option<String>,
    rename_vfolder_input: String,
    expanded_bp_folder: Option<String>,

    // Audit state
    audit_report: Option<CountAuditResponse>,
    audit_loading: Arc<Mutex<bool>>,
    audit_pending: Arc<Mutex<Option<CountAuditResponse>>>,

    // Taxonomy editor inputs
    new_cat_folder: String,
    new_cat_keywords: String,

    // Toast
    toast: Option<(String, std::time::Instant)>,
}

impl SmartFinderApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_macos_fonts_and_style(&cc.egui_ctx);

        let profile = "work".to_string();
        let db = ProfileDatabase::new(&profile);
        let settings = db.load_settings();
        let draft = settings.clone();
        let virtual_tree = load_or_build_virtual_tree(&settings, &db);
        let evolution_runs = db.list_evolution_runs(15);

        let coordinator = BackgroundCoordinator::new();
        if settings.auto_sync_enabled {
            coordinator.trigger_sync(profile.clone(), "hybrid".into(), Vec::new());
            coordinator.start_periodic_loop(profile.clone());
        }

        let initial_path = if virtual_tree.total_files > 0 {
            "__VIRTUAL__:".to_string()
        } else {
            dirs::home_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| "/".into())
        };

        let mut app = Self {
            profile,
            settings,
            draft,
            screen: Screen::Finder,
            view_mode: ViewMode::Columns,
            settings_tab: SettingsTab::Audit,
            show_hidden: false,
            virtual_tree,
            evolution_runs,
            coordinator,
            current_path: initial_path.clone(),
            columns: Vec::new(),
            selected_entry: None,
            dir_error: None,
            nav_history: vec![initial_path.clone()],
            nav_idx: 0,
            thumb_textures: HashMap::new(),
            rag_query_text: String::new(),
            rag_open: false,
            rag_result: None,
            rag_loading: Arc::new(Mutex::new(false)),
            rag_pending: Arc::new(Mutex::new(None)),
            show_evo_log: false,
            renaming_vfolder: None,
            rename_vfolder_input: String::new(),
            expanded_bp_folder: None,
            audit_report: None,
            audit_loading: Arc::new(Mutex::new(false)),
            audit_pending: Arc::new(Mutex::new(None)),
            new_cat_folder: String::new(),
            new_cat_keywords: String::new(),
            toast: None,
        };
        app.load_root_path(&initial_path, false);
        app
    }

    fn notify(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), std::time::Instant::now()));
    }

    fn switch_profile(&mut self, next_profile: &str) {
        self.profile = next_profile.to_string();
        let db = ProfileDatabase::new(&self.profile);
        self.settings = db.load_settings();
        self.draft = self.settings.clone();
        self.virtual_tree = load_or_build_virtual_tree(&self.settings, &db);
        self.evolution_runs = db.list_evolution_runs(15);
        self.audit_report = None;
        self.load_root_path("__VIRTUAL__:", true);
        self.trigger_audit_async();
    }

    fn fetch_entries(&self, path: &str) -> Result<Vec<FsEntry>, String> {
        if let Some(vfolder) = path.strip_prefix("__VIRTUAL__:") {
            Ok(list_virtual_folder(&self.virtual_tree, vfolder))
        } else {
            list_physical_dir(Path::new(path), self.show_hidden)
        }
    }

    fn load_root_path(&mut self, path: &str, push_history: bool) {
        self.current_path = path.to_string();
        self.selected_entry = None;
        match self.fetch_entries(path) {
            Ok(entries) => {
                self.dir_error = None;
                self.columns = vec![ColumnPane {
                    _path: path.to_string(),
                    entries,
                    selected_path: None,
                }];
            }
            Err(err) => {
                self.dir_error = Some(err);
                self.columns = vec![ColumnPane {
                    _path: path.to_string(),
                    entries: Vec::new(),
                    selected_path: None,
                }];
            }
        }
        if push_history {
            if self.nav_idx + 1 < self.nav_history.len() {
                self.nav_history.truncate(self.nav_idx + 1);
            }
            if self.nav_history.last().map(|s| s.as_str()) != Some(path) {
                self.nav_history.push(path.to_string());
                self.nav_idx = self.nav_history.len() - 1;
            }
        }
    }

    fn open_os_file(&mut self, path: &str) {
        let p = Path::new(path);
        if !p.exists() {
            self.notify("File does not exist on disk.");
            return;
        }
        if p.is_file() && is_executable_file(p) {
            self.notify("Blocked direct execution of executable/script file (use Reveal in Finder).");
            return;
        }
        let _ = Command::new("open").arg(p).spawn();
    }

    fn reveal_in_finder(&self, path: &str) {
        let _ = Command::new("open").arg("-R").arg(path).spawn();
    }

    fn open_mac_privacy_settings(&self) {
        let _ = Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders")
            .spawn();
    }

    fn pick_and_add_watch_folder(&mut self) {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            let name = folder
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| folder.to_string_lossy().to_string());
            let path_str = folder.to_string_lossy().to_string();
            if !self.draft.watched_source_dirs.contains(&path_str) {
                self.draft.watched_source_dirs.push(path_str);
            }
            self.coordinator.trigger_sync(
                self.profile.clone(),
                self.virtual_tree.mode.clone(),
                vec![folder],
            );
            self.notify(format!("Added '{name}' and started background indexing."));
        }
    }

    fn trigger_rag_async(&mut self) {
        let q = self.rag_query_text.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.rag_open = true;
        *self.rag_loading.lock().unwrap() = true;
        let profile = self.profile.clone();
        let settings = self.settings.clone();
        let loading = Arc::clone(&self.rag_loading);
        let pending = Arc::clone(&self.rag_pending);
        thread::spawn(move || {
            let db = ProfileDatabase::new(&profile);
            let res = rag_query(&q, &settings, &db, 6, None);
            *pending.lock().unwrap() = Some(res);
            *loading.lock().unwrap() = false;
        });
    }

    fn trigger_audit_async(&mut self) {
        if *self.audit_loading.lock().unwrap() {
            return;
        }
        *self.audit_loading.lock().unwrap() = true;
        let profile = self.profile.clone();
        let settings = self.draft.clone();
        let loading = Arc::clone(&self.audit_loading);
        let pending = Arc::clone(&self.audit_pending);
        thread::spawn(move || {
            let db = ProfileDatabase::new(&profile);
            let rep = audit_counts(&settings, &db);
            *pending.lock().unwrap() = Some(rep);
            *loading.lock().unwrap() = false;
        });
    }

    fn poll_async_updates(&mut self) {
        let taken_tree = self.coordinator.latest_tree.lock().unwrap().take();
        if let Some(new_tree) = taken_tree {
            self.virtual_tree = new_tree;
            self.evolution_runs = self.coordinator.latest_evolution.lock().unwrap().clone();
            if self.current_path.starts_with("__VIRTUAL__:") {
                let cur = self.current_path.clone();
                self.load_root_path(&cur, false);
            }
        }
        let taken_rag = self.rag_pending.lock().unwrap().take();
        if let Some(res) = taken_rag {
            self.rag_result = Some(res);
        }
        let taken_audit = self.audit_pending.lock().unwrap().take();
        if let Some(rep) = taken_audit {
            self.audit_report = Some(rep);
        }
        if let Some((_, ts)) = &self.toast {
            if ts.elapsed().as_secs_f32() > 3.5 {
                self.toast = None;
            }
        }
    }

    fn get_or_load_thumb(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
        if let Some(cached) = self.thumb_textures.get(path) {
            return cached.clone();
        }
        let handle = image::open(path).ok().map(|img| {
            let thumb = img.thumbnail(240, 180).to_rgba8();
            let size = [thumb.width() as usize, thumb.height() as usize];
            let color_img = egui::ColorImage::from_rgba_unmultiplied(size, thumb.as_raw());
            ctx.load_texture(path, color_img, egui::TextureOptions::LINEAR)
        });
        if self.thumb_textures.len() > 120 {
            self.thumb_textures.clear();
        }
        self.thumb_textures.insert(path.to_string(), handle.clone());
        handle
    }
}

impl eframe::App for SmartFinderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_async_updates();

        let t = Text::new(self.settings.language);
        let sync_st = self.coordinator.status.lock().unwrap().clone();
        if sync_st.running
            || *self.rag_loading.lock().unwrap()
            || *self.audit_loading.lock().unwrap()
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }

        // Cmd+K shortcut for RAG search
        if ctx.input(|i| (i.modifiers.command || i.modifiers.ctrl) && i.key_pressed(egui::Key::K)) {
            self.rag_open = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.rag_open {
            self.rag_open = false;
        }

        // ========== LEFT SIDEBAR (macOS Finder 196px #F2F2F7) ==========
        egui::SidePanel::left("finder_sidebar")
            .exact_width(196.0)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(0xF2, 0xF2, 0xF7))
                    .inner_margin(egui::Margin::symmetric(8, 12))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xE5, 0xE5, 0xEA))),
            )
            .show(ctx, |ui| {
                // Bottom pinned Settings & Sync indicator
                egui::TopBottomPanel::bottom("sidebar_footer")
                    .frame(egui::Frame::NONE)
                    .show_inside(ui, |ui| {
                        if sync_st.running {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.spinner();
                                let label = match sync_st.phase.as_str() {
                                    "evolving" => "Evolving...",
                                    "building_tree" => "Building tree...",
                                    _ => "Analyzing...",
                                };
                                ui.label(
                                    RichText::new(format!(
                                        "{} ({})",
                                        if sync_st.current_dir.is_empty() {
                                            label
                                        } else {
                                            &sync_st.current_dir
                                        },
                                        sync_st.indexed_files
                                    ))
                                    .size(11.0)
                                    .color(Color32::from_rgb(0x6E, 0x6E, 0x73)),
                                );
                            });
                            ui.add_space(4.0);
                        }
                        ui.separator();
                        let active = self.screen == Screen::Settings;
                        if sidebar_row(ui, "⚙", t.sidebar_settings(), None, active).clicked() {
                            if self.screen == Screen::Settings {
                                self.screen = Screen::Finder;
                            } else {
                                self.screen = Screen::Settings;
                                self.trigger_audit_async();
                            }
                        }
                    });

                egui::ScrollArea::vertical().show(ui, |ui| {
                    // Section 1: AI Folders
                    ui.label(
                        RichText::new(t.ai_folders())
                            .size(11.0)
                            .strong()
                            .color(Color32::from_rgb(0x86, 0x86, 0x8B)),
                    );
                    ui.add_space(3.0);

                    let bp_cnt = if self.virtual_tree.total_folders > 0 {
                        Some(self.virtual_tree.total_folders)
                    } else {
                        None
                    };
                    if sidebar_row(
                        ui,
                        "▦",
                        t.structure_table(),
                        bp_cnt,
                        self.screen == Screen::Blueprint,
                    )
                    .clicked()
                    {
                        self.screen = Screen::Blueprint;
                    }

                    let all_active =
                        self.screen == Screen::Finder && self.current_path == "__VIRTUAL__:";
                    if sidebar_row(
                        ui,
                        "✦",
                        t.all_ai_folders(),
                        Some(self.virtual_tree.total_files),
                        all_active,
                    )
                    .clicked()
                    {
                        self.screen = Screen::Finder;
                        self.load_root_path("__VIRTUAL__:", true);
                    }

                    let root_nodes: Vec<(String, String, usize)> = self
                        .virtual_tree
                        .tree_nodes
                        .iter()
                        .map(|n| (n.name.clone(), n.full_path.clone(), n.file_count))
                        .collect();
                    for (name, full_path, cnt) in root_nodes {
                        let vpath = format!("__VIRTUAL__:{full_path}");
                        let active = self.screen == Screen::Finder && self.current_path == vpath;
                        if sidebar_row(ui, "📁", &name, Some(cnt), active).clicked() {
                            self.screen = Screen::Finder;
                            self.load_root_path(&vpath, true);
                        }
                    }

                    ui.add_space(14.0);
                    // Section 2: Locations
                    ui.label(
                        RichText::new(t.locations())
                            .size(11.0)
                            .strong()
                            .color(Color32::from_rgb(0x86, 0x86, 0x8B)),
                    );
                    ui.add_space(3.0);

                    if let Some(home) = dirs::home_dir() {
                        let locs = [
                            ("⌂", t.fav_home(), home.clone()),
                            ("🖥", t.fav_desktop(), home.join("Desktop")),
                            ("⬇", t.fav_downloads(), home.join("Downloads")),
                            ("📄", t.fav_documents(), home.join("Documents")),
                        ];
                        for (icon, label, p) in locs {
                            if p.exists() {
                                let ps = p.to_string_lossy().to_string();
                                let active =
                                    self.screen == Screen::Finder && self.current_path == ps;
                                if sidebar_row(ui, icon, label, None, active).clicked() {
                                    self.screen = Screen::Finder;
                                    self.load_root_path(&ps, true);
                                }
                            }
                        }
                    }
                });
            });

        // ========== TOP 1-LINE TOOLBAR (macOS Finder 48px #FBFBFD) ==========
        egui::TopBottomPanel::top("finder_toolbar")
            .exact_height(48.0)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(0xFB, 0xFB, 0xFD))
                    .inner_margin(egui::Margin::symmetric(14, 8))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xE5, 0xE5, 0xEA))),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    // Back / Forward
                    let can_back = self.nav_idx > 0;
                    if ui
                        .add_enabled(can_back, egui::Button::new("‹").frame(false))
                        .clicked()
                    {
                        self.nav_idx -= 1;
                        let target = self.nav_history[self.nav_idx].clone();
                        self.screen = Screen::Finder;
                        self.load_root_path(&target, false);
                    }
                    let can_fwd = self.nav_idx + 1 < self.nav_history.len();
                    if ui
                        .add_enabled(can_fwd, egui::Button::new("›").frame(false))
                        .clicked()
                    {
                        self.nav_idx += 1;
                        let target = self.nav_history[self.nav_idx].clone();
                        self.screen = Screen::Finder;
                        self.load_root_path(&target, false);
                    }

                    ui.add_space(6.0);
                    let title = match self.screen {
                        Screen::Blueprint => t.blueprint_title().to_string(),
                        Screen::Settings => t.settings_title().to_string(),
                        Screen::Finder => {
                            if self.current_path == "__VIRTUAL__:" {
                                t.all_ai_folders().to_string()
                            } else if let Some(v) = self.current_path.strip_prefix("__VIRTUAL__:") {
                                v.rsplit('/').next().unwrap_or(v).to_string()
                            } else {
                                Path::new(&self.current_path)
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| self.current_path.clone())
                            }
                        }
                    };
                    ui.label(
                        RichText::new(title)
                            .size(15.0)
                            .strong()
                            .color(Color32::from_rgb(0x1D, 0x1D, 0x1F)),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Top RAG Search input
                        let search_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.rag_query_text)
                                .desired_width(210.0)
                                .hint_text(t.rag_placeholder()),
                        );
                        if search_resp.gained_focus() {
                            self.rag_open = true;
                        }
                        if search_resp.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            self.trigger_rag_async();
                        }

                        // `···` Overflow Menu
                        ui.menu_button("···", |ui| {
                            if ui.button(t.more_evolve()).clicked() {
                                self.coordinator.trigger_evolution_only(self.profile.clone());
                                ui.close_menu();
                            }
                            if ui.button(t.more_rescan()).clicked() {
                                self.coordinator.trigger_sync(
                                    self.profile.clone(),
                                    self.virtual_tree.mode.clone(),
                                    Vec::new(),
                                );
                                self.notify("Background re-index started.");
                                ui.close_menu();
                            }
                            if ui.button(t.more_add_watch()).clicked() {
                                self.pick_and_add_watch_folder();
                                ui.close_menu();
                            }
                            let mode_lbl = if self.virtual_tree.mode == "auto_cluster" {
                                t.more_switch_mode_hybrid()
                            } else {
                                t.more_switch_mode_auto()
                            };
                            if ui.button(mode_lbl).clicked() {
                                let next_mode = if self.virtual_tree.mode == "auto_cluster" {
                                    "hybrid"
                                } else {
                                    "auto_cluster"
                                };
                                self.coordinator.trigger_sync(
                                    self.profile.clone(),
                                    next_mode.into(),
                                    Vec::new(),
                                );
                                ui.close_menu();
                            }
                            ui.separator();
                            let hid_lbl = if self.show_hidden {
                                t.more_hide_hidden()
                            } else {
                                t.more_show_hidden()
                            };
                            if ui.button(hid_lbl).clicked() {
                                self.show_hidden = !self.show_hidden;
                                let cur = self.current_path.clone();
                                self.load_root_path(&cur, false);
                                ui.close_menu();
                            }
                            if ui.button(t.more_settings()).clicked() {
                                self.screen = Screen::Settings;
                                self.trigger_audit_async();
                                ui.close_menu();
                            }
                        });

                        // View Mode 3-buttons
                        for (vm, lbl) in [
                            (ViewMode::Columns, t.view_columns()),
                            (ViewMode::List, t.view_list()),
                            (ViewMode::Icons, t.view_icons()),
                        ] {
                            let selected = self.screen == Screen::Finder && self.view_mode == vm;
                            if ui.selectable_label(selected, lbl).clicked() {
                                self.screen = Screen::Finder;
                                self.view_mode = vm;
                            }
                        }
                    });
                });
            });

        // ========== MAIN CONTENT PANEL ==========
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::WHITE))
            .show(ctx, |ui| match self.screen {
                Screen::Finder => self.render_finder_screen(ctx, ui, &t),
                Screen::Blueprint => self.render_blueprint_screen(ctx, ui, &t),
                Screen::Settings => self.render_settings_screen(ui, &t),
            });

        // ========== FLOATING SPOTLIGHT RAG POPOVER ==========
        if self.rag_open {
            self.render_rag_popover(ctx, &t);
        }

        // ========== TOAST ==========
        if let Some((msg, _)) = &self.toast {
            egui::Area::new(egui::Id::new("toast_area"))
                .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -16.0])
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(0x1D, 0x1D, 0x1F, 235))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.label(RichText::new(msg).size(12.0).color(Color32::WHITE));
                        });
                });
        }
    }
}

impl SmartFinderApp {
    fn render_finder_screen(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, t: &Text) {
        if let Some(ref err) = self.dir_error.clone() {
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(err)
                            .size(13.0)
                            .color(Color32::from_rgb(0xC8, 0x23, 0x33)),
                    );
                    ui.add_space(8.0);
                    if ui.button(t.open_mac_privacy()).clicked() {
                        self.open_mac_privacy_settings();
                    }
                });
            });
            return;
        }

        match self.view_mode {
            ViewMode::Columns => {
                let mut click_action: Option<(usize, FsEntry)> = None;
                let mut dbl_action: Option<FsEntry> = None;
                let mut reveal_path: Option<String> = None;

                egui::ScrollArea::horizontal()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            let h = ui.available_height();
                            for col_idx in 0..self.columns.len() {
                                egui::Frame::NONE
                                    .fill(Color32::WHITE)
                                    .stroke(Stroke::new(
                                        0.5_f32,
                                        Color32::from_rgb(0xE5, 0xE5, 0xEA),
                                    ))
                                    .inner_margin(egui::Margin::symmetric(6, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(240.0);
                                        ui.set_height(h);
                                        egui::ScrollArea::vertical()
                                            .id_salt(format!("col_{col_idx}"))
                                            .show(ui, |ui| {
                                                let col = &self.columns[col_idx];
                                                if col.entries.is_empty() {
                                                    ui.centered_and_justified(|ui| {
                                                        ui.label(
                                                            RichText::new(t.empty())
                                                                .size(12.0)
                                                                .color(Color32::from_rgb(
                                                                    0x86, 0x86, 0x8B,
                                                                )),
                                                        );
                                                    });
                                                }
                                                for entry in &col.entries {
                                                    let selected = col.selected_path.as_deref()
                                                        == Some(entry.path.as_str());
                                                    let resp = finder_column_row(ui, entry, selected);
                                                    if resp.clicked() {
                                                        click_action = Some((col_idx, entry.clone()));
                                                    }
                                                    if resp.double_clicked() {
                                                        dbl_action = Some(entry.clone());
                                                    }
                                                    resp.context_menu(|ui| {
                                                        if ui.button(t.open()).clicked() {
                                                            dbl_action = Some(entry.clone());
                                                            ui.close_menu();
                                                        }
                                                        if !entry.is_virtual_dir
                                                            && ui.button(t.reveal()).clicked()
                                                        {
                                                            reveal_path = Some(entry.path.clone());
                                                            ui.close_menu();
                                                        }
                                                    });
                                                }
                                            });
                                    });
                            }

                            // Quick Look preview column when a file is selected
                            if let Some(sel) = self.selected_entry.clone() {
                                if !sel.is_dir {
                                    egui::Frame::NONE
                                        .fill(Color32::WHITE)
                                        .inner_margin(egui::Margin::same(16))
                                        .show(ui, |ui| {
                                            ui.set_width(290.0);
                                            ui.set_height(h);
                                            egui::ScrollArea::vertical()
                                                .id_salt("quick_look")
                                                .show(ui, |ui| {
                                                    if sel.is_image {
                                                        if let Some(tex) =
                                                            self.get_or_load_thumb(ctx, &sel.path)
                                                        {
                                                            let sz = tex.size_vec2();
                                                            let scale = (240.0 / sz.x.max(1.0))
                                                                .min(160.0 / sz.y.max(1.0))
                                                                .min(1.0);
                                                            ui.image((tex.id(), sz * scale));
                                                            ui.add_space(10.0);
                                                        }
                                                    }
                                                    ui.label(
                                                        RichText::new(&sel.name)
                                                            .size(14.0)
                                                            .strong()
                                                            .color(Color32::from_rgb(
                                                                0x1D, 0x1D, 0x1F,
                                                            )),
                                                    );
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} · {}",
                                                            sel.kind,
                                                            format_bytes(sel.size_bytes)
                                                        ))
                                                        .size(11.0)
                                                        .color(Color32::from_rgb(0x86, 0x86, 0x8B)),
                                                    );
                                                    ui.add_space(8.0);
                                                    ui.horizontal(|ui| {
                                                        if primary_button(ui, t.open()).clicked() {
                                                            self.open_os_file(&sel.path);
                                                        }
                                                        if ui.button(t.reveal()).clicked() {
                                                            self.reveal_in_finder(&sel.path);
                                                        }
                                                    });
                                                    ui.add_space(10.0);
                                                    ui.separator();
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{}: {}",
                                                            t.col_modified(),
                                                            short_date(&sel.modified_at)
                                                        ))
                                                        .size(11.0)
                                                        .color(Color32::from_rgb(0x6E, 0x6E, 0x73)),
                                                    );
                                                    if !sel.ai_reason.is_empty() {
                                                        ui.add_space(6.0);
                                                        ui.label(
                                                            RichText::new(&sel.ai_reason)
                                                                .size(11.0)
                                                                .color(Color32::from_rgb(
                                                                    0x00, 0x7A, 0xFF,
                                                                )),
                                                        );
                                                    }
                                                    if !sel.text_preview.is_empty() {
                                                        ui.add_space(10.0);
                                                        ui.label(
                                                            RichText::new(t.ai_summary())
                                                                .size(11.0)
                                                                .strong()
                                                                .color(Color32::from_rgb(
                                                                    0x86, 0x86, 0x8B,
                                                                )),
                                                        );
                                                        egui::Frame::NONE
                                                            .fill(Color32::from_rgb(0xF5, 0xF5, 0xF7))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .inner_margin(egui::Margin::same(8))
                                                            .show(ui, |ui| {
                                                                ui.label(
                                                                    RichText::new(&sel.text_preview)
                                                                        .size(11.0)
                                                                        .color(Color32::from_rgb(
                                                                            0x3A, 0x3A, 0x3C,
                                                                        )),
                                                                );
                                                            });
                                                    }
                                                });
                                        });
                                }
                            }
                        });
                    });

                if let Some((col_idx, entry)) = click_action {
                    self.columns.truncate(col_idx + 1);
                    if let Some(c) = self.columns.get_mut(col_idx) {
                        c.selected_path = Some(entry.path.clone());
                    }
                    self.selected_entry = Some(entry.clone());
                    if entry.is_dir {
                        if let Ok(sub) = self.fetch_entries(&entry.path) {
                            self.columns.push(ColumnPane {
                                _path: entry.path.clone(),
                                entries: sub,
                                selected_path: None,
                            });
                        }
                    }
                }
                if let Some(entry) = dbl_action {
                    if entry.is_dir {
                        self.load_root_path(&entry.path, true);
                    } else {
                        self.open_os_file(&entry.path);
                    }
                }
                if let Some(rp) = reveal_path {
                    self.reveal_in_finder(&rp);
                }
            }
            ViewMode::List => {
                let entries = self
                    .columns
                    .first()
                    .map(|c| c.entries.clone())
                    .unwrap_or_default();
                let mut dbl_entry: Option<FsEntry> = None;
                let mut sel_entry: Option<FsEntry> = None;
                let selected_path = self.selected_entry.as_ref().map(|e| e.path.clone());

                TableBuilder::new(ui)
                    .striped(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::remainder().at_least(220.0))
                    .column(Column::initial(130.0))
                    .column(Column::initial(90.0))
                    .column(Column::initial(140.0))
                    .header(26.0, |mut h| {
                        h.col(|ui| { ui.strong(t.col_name()); });
                        h.col(|ui| { ui.strong(t.col_modified()); });
                        h.col(|ui| { ui.strong(t.col_size()); });
                        h.col(|ui| { ui.strong(t.col_kind()); });
                    })
                    .body(|body| {
                        body.rows(26.0, entries.len(), |mut row| {
                            let entry = &entries[row.index()];
                            let is_sel = selected_path.as_deref() == Some(entry.path.as_str());
                            row.set_selected(is_sel);
                            row.col(|ui| {
                                let icon = if entry.is_dir { "📁" } else { "📄" };
                                let resp = ui.selectable_label(
                                    is_sel,
                                    format!("{icon} {}", entry.name),
                                );
                                if resp.clicked() {
                                    sel_entry = Some(entry.clone());
                                }
                                if resp.double_clicked() {
                                    dbl_entry = Some(entry.clone());
                                }
                            });
                            row.col(|ui| {
                                ui.label(short_date(&entry.modified_at));
                            });
                            row.col(|ui| {
                                ui.label(if entry.is_dir {
                                    "--".into()
                                } else {
                                    format_bytes(entry.size_bytes)
                                });
                            });
                            row.col(|ui| {
                                ui.label(&entry.kind);
                            });
                        });
                    });

                if let Some(e) = sel_entry {
                    self.selected_entry = Some(e);
                }
                if let Some(e) = dbl_entry {
                    if e.is_dir {
                        self.load_root_path(&e.path, true);
                    } else {
                        self.open_os_file(&e.path);
                    }
                }
            }
            ViewMode::Icons => {
                let entries = self
                    .columns
                    .first()
                    .map(|c| c.entries.clone())
                    .unwrap_or_default();
                let mut dbl_entry: Option<FsEntry> = None;
                let mut sel_entry: Option<FsEntry> = None;

                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(12.0);
                    let cols = ((ui.available_width() / 120.0).floor() as usize).max(3);
                    egui::Grid::new("icons_grid")
                        .spacing([12.0, 14.0])
                        .show(ui, |ui| {
                            for (idx, entry) in entries.iter().enumerate() {
                                let is_sel = self
                                    .selected_entry
                                    .as_ref()
                                    .map(|e| e.path == entry.path)
                                    .unwrap_or(false);
                                ui.vertical_centered(|ui| {
                                    ui.set_width(104.0);
                                    let icon_txt = if entry.is_dir { "📁" } else { "📄" };
                                    let btn = ui.add(
                                        egui::Button::new(RichText::new(icon_txt).size(32.0))
                                            .fill(if is_sel {
                                                Color32::from_rgb(0xE5, 0xF0, 0xFF)
                                            } else {
                                                Color32::TRANSPARENT
                                            })
                                            .frame(is_sel),
                                    );
                                    if btn.clicked() {
                                        sel_entry = Some(entry.clone());
                                    }
                                    if btn.double_clicked() {
                                        dbl_entry = Some(entry.clone());
                                    }
                                    let short: String = entry.name.chars().take(18).collect();
                                    ui.label(RichText::new(short).size(11.0));
                                });
                                if (idx + 1) % cols == 0 {
                                    ui.end_row();
                                }
                            }
                        });
                });

                if let Some(e) = sel_entry {
                    self.selected_entry = Some(e);
                }
                if let Some(e) = dbl_entry {
                    if e.is_dir {
                        self.load_root_path(&e.path, true);
                    } else {
                        self.open_os_file(&e.path);
                    }
                }
            }
        }
    }

    fn render_blueprint_screen(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, t: &Text) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin::same(22))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(t.blueprint_title()).size(18.0).strong());
                            ui.label(
                                RichText::new(t.blueprint_subtitle())
                                    .size(12.0)
                                    .color(Color32::from_rgb(0x6E, 0x6E, 0x73)),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(t.copy_markdown()).clicked() {
                                ctx.copy_text(self.virtual_tree.tree_markdown.clone());
                                self.notify("Copied Markdown structure table.");
                            }
                            if ui.button(t.add_folder()).clicked() {
                                self.pick_and_add_watch_folder();
                            }
                            if primary_button(ui, t.evolve_now()).clicked() {
                                self.coordinator.trigger_evolution_only(self.profile.clone());
                            }
                            let is_auto = self.virtual_tree.mode == "auto_cluster";
                            if ui.selectable_label(is_auto, t.mode_auto()).clicked() && !is_auto {
                                self.coordinator.trigger_sync(
                                    self.profile.clone(),
                                    "auto_cluster".into(),
                                    Vec::new(),
                                );
                            }
                            if ui.selectable_label(!is_auto, t.mode_hybrid()).clicked() && is_auto {
                                self.coordinator.trigger_sync(
                                    self.profile.clone(),
                                    "hybrid".into(),
                                    Vec::new(),
                                );
                            }
                        });
                    });

                    ui.add_space(12.0);

                    // Evolution Generation Banner
                    if let Some(latest) = self.evolution_runs.first().cloned() {
                        egui::Frame::NONE
                            .fill(Color32::from_rgb(0xFB, 0xFB, 0xFD))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xE5, 0xE5, 0xEA)))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(14, 10))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "✦ AI Auto-Evolution Gen {} · {}",
                                            latest.generation, latest.summary
                                        ))
                                        .size(12.0)
                                        .strong(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .button(if self.show_evo_log {
                                                    "Hide"
                                                } else {
                                                    "History"
                                                })
                                                .clicked()
                                            {
                                                self.show_evo_log = !self.show_evo_log;
                                            }
                                        },
                                    );
                                });
                                if self.show_evo_log {
                                    ui.separator();
                                    for run in self.evolution_runs.iter().take(5) {
                                        ui.label(
                                            RichText::new(format!(
                                                "Gen {} · {} (Cohesion {:.0}% → {:.0}%)",
                                                run.generation,
                                                run.summary,
                                                run.avg_cohesion_before,
                                                run.avg_cohesion_after
                                            ))
                                            .size(11.0)
                                            .color(Color32::from_rgb(0x6E, 0x6E, 0x73)),
                                        );
                                    }
                                }
                            });
                        ui.add_space(12.0);
                    }

                    // Inline Rename virtual folder bar
                    if let Some(old_f) = self.renaming_vfolder.clone() {
                        ui.horizontal(|ui| {
                            ui.label(format!("Rename '{old_f}':"));
                            ui.text_edit_singleline(&mut self.rename_vfolder_input);
                            if primary_button(ui, "Save").clicked()
                                && !self.rename_vfolder_input.trim().is_empty()
                            {
                                let db = ProfileDatabase::new(&self.profile);
                                self.virtual_tree = rename_virtual_folder(
                                    &self.settings,
                                    &db,
                                    &old_f,
                                    self.rename_vfolder_input.trim(),
                                );
                                self.renaming_vfolder = None;
                                self.notify("Renamed virtual folder.");
                            }
                            if ui.button("Cancel").clicked() {
                                self.renaming_vfolder = None;
                            }
                        });
                        ui.add_space(8.0);
                    }

                    // Structure Table
                    let rows = self.virtual_tree.structure_table.clone();
                    let mut open_vfolder: Option<String> = None;
                    let mut open_file_path: Option<String> = None;

                    egui::Grid::new("blueprint_table")
                        .striped(true)
                        .min_col_width(60.0)
                        .spacing([12.0, 8.0])
                        .show(ui, |ui| {
                            ui.strong(t.th_project());
                            ui.strong(t.th_path());
                            ui.strong(t.th_files());
                            ui.strong(t.col_size());
                            ui.strong(t.th_cohesion());
                            ui.strong(t.th_rationale());
                            ui.strong("");
                            ui.end_row();

                            for r in &rows {
                                ui.label(&r.project_group);
                                if ui
                                    .link(
                                        RichText::new(&r.folder_path)
                                            .monospace()
                                            .size(11.5)
                                            .color(Color32::from_rgb(0x00, 0x7A, 0xFF)),
                                    )
                                    .clicked()
                                {
                                    if self.expanded_bp_folder.as_deref() == Some(&r.folder_path) {
                                        self.expanded_bp_folder = None;
                                    } else {
                                        self.expanded_bp_folder = Some(r.folder_path.clone());
                                    }
                                }
                                ui.label(format!("{}", r.file_count));
                                ui.label(format_bytes(r.total_size_bytes));
                                ui.label(format!("{:.0}%", r.cohesion_score));
                                let short_r: String = r.rationale.chars().take(54).collect();
                                ui.label(
                                    RichText::new(short_r)
                                        .size(11.0)
                                        .color(Color32::from_rgb(0x6E, 0x6E, 0x73)),
                                );
                                ui.horizontal(|ui| {
                                    if primary_button(ui, t.open()).clicked() {
                                        open_vfolder = Some(r.folder_path.clone());
                                    }
                                    if ui.small_button("✎").clicked() {
                                        self.renaming_vfolder = Some(r.folder_path.clone());
                                        self.rename_vfolder_input = r.folder_path.clone();
                                    }
                                });
                                ui.end_row();
                            }
                        });

                    if let Some(ref exp_folder) = self.expanded_bp_folder.clone() {
                        ui.add_space(12.0);
                        egui::Frame::NONE
                            .fill(Color32::from_rgb(0xF9, 0xF9, 0xFB))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xE5, 0xE5, 0xEA)))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ui.label(RichText::new(exp_folder).strong());
                                for m in self
                                    .virtual_tree
                                    .mappings
                                    .iter()
                                    .filter(|m| &m.virtual_folder == exp_folder)
                                    .take(30)
                                {
                                    ui.horizontal(|ui| {
                                        ui.label(&m.filename);
                                        ui.label(
                                            RichText::new(&m.source_path)
                                                .size(10.5)
                                                .monospace()
                                                .color(Color32::from_rgb(0x86, 0x86, 0x8B)),
                                        );
                                        if ui.small_button(t.open()).clicked() {
                                            open_file_path = Some(m.source_path.clone());
                                        }
                                    });
                                }
                            });
                    }

                    if let Some(vf) = open_vfolder {
                        self.screen = Screen::Finder;
                        self.load_root_path(&format!("__VIRTUAL__:{vf}"), true);
                    }
                    if let Some(fp) = open_file_path {
                        self.open_os_file(&fp);
                    }
                });
        });
    }

    fn render_settings_screen(&mut self, ui: &mut egui::Ui, t: &Text) {
        // Top Settings Sub-tab Bar + Save Buttons
        egui::Frame::NONE
            .fill(Color32::from_rgb(0xFB, 0xFB, 0xFD))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xE5, 0xE5, 0xEA)))
            .inner_margin(egui::Margin::symmetric(20, 12))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (tab_id, lbl) in [
                        (SettingsTab::Audit, t.tab_audit()),
                        (SettingsTab::Tuning, t.tab_tuning()),
                        (SettingsTab::Taxonomy, t.tab_taxonomy()),
                        (SettingsTab::General, t.tab_general()),
                    ] {
                        let active = self.settings_tab == tab_id;
                        if ui.selectable_label(active, lbl).clicked() {
                            self.settings_tab = tab_id;
                            if tab_id == SettingsTab::Audit && self.audit_report.is_none() {
                                self.trigger_audit_async();
                            }
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(ui, t.save_resync()).clicked() {
                            let db = ProfileDatabase::new(&self.profile);
                            let _ = db.save_settings(&self.draft);
                            self.settings = self.draft.clone();
                            self.coordinator.trigger_sync(
                                self.profile.clone(),
                                self.virtual_tree.mode.clone(),
                                Vec::new(),
                            );
                            self.notify("Settings saved. Re-indexing in background...");
                            self.trigger_audit_async();
                        }
                        if ui.button(t.save_settings()).clicked() {
                            let db = ProfileDatabase::new(&self.profile);
                            let _ = db.save_settings(&self.draft);
                            self.settings = self.draft.clone();
                            self.notify("Settings saved.");
                        }
                    });
                });
            });

        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin::same(24))
                .show(ui, |ui| {
                    match self.settings_tab {
                        SettingsTab::Audit => {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(t.tab_audit()).size(16.0).strong());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button(t.recheck_counts()).clicked() {
                                            self.trigger_audit_async();
                                        }
                                        if ui.button(t.add_folder()).clicked() {
                                            self.pick_and_add_watch_folder();
                                        }
                                    },
                                );
                            });
                            ui.add_space(10.0);

                            if *self.audit_loading.lock().unwrap() && self.audit_report.is_none() {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label("Checking actual disk files vs Smart Finder...");
                                });
                            }

                            if let Some(rep) = self.audit_report.clone() {
                                if rep.permission_blocked_count > 0 {
                                    egui::Frame::NONE
                                        .fill(Color32::from_rgb(0xFF, 0xF1, 0xF2))
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            Color32::from_rgb(0xFE, 0xCD, 0xD3),
                                        ))
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(egui::Margin::same(12))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(t.perm_banner())
                                                    .size(12.0)
                                                    .color(Color32::from_rgb(0x9F, 0x12, 0x39)),
                                            );
                                            ui.add_space(6.0);
                                            if ui.button(t.open_mac_privacy()).clicked() {
                                                self.open_mac_privacy_settings();
                                            }
                                        });
                                    ui.add_space(12.0);
                                }

                                // Summary cards
                                ui.horizontal(|ui| {
                                    stat_card(ui, "DB Indexed", &rep.total_db_files.to_string(), Color32::from_rgb(0x1D, 0x1D, 0x1F));
                                    stat_card(ui, "AI Virtual Tree", &rep.total_virtual_tree_files.to_string(), Color32::from_rgb(0x00, 0x7A, 0xFF));
                                    stat_card(ui, "Indexing Cap", &rep.max_indexed_files.to_string(), Color32::from_rgb(0x1D, 0x1D, 0x1F));
                                    stat_card(
                                        ui,
                                        "Permission Blocked",
                                        &rep.permission_blocked_count.to_string(),
                                        if rep.permission_blocked_count > 0 {
                                            Color32::from_rgb(0xDC, 0x26, 0x26)
                                        } else {
                                            Color32::from_rgb(0x05, 0x96, 0x69)
                                        },
                                    );
                                });
                                ui.add_space(14.0);

                                let mut remove_root: Option<String> = None;
                                egui::Grid::new("audit_table")
                                    .striped(true)
                                    .spacing([14.0, 10.0])
                                    .show(ui, |ui| {
                                        ui.strong("Watched Root");
                                        ui.strong("Finder Top");
                                        ui.strong("Disk Indexable");
                                        ui.strong("Smart Finder (DB / Tree)");
                                        ui.strong("Git Projects");
                                        ui.strong("Status");
                                        ui.strong("");
                                        ui.end_row();

                                        for r in &rep.roots {
                                            ui.vertical(|ui| {
                                                ui.label(RichText::new(&r.name).strong());
                                                ui.label(
                                                    RichText::new(&r.path)
                                                        .size(10.0)
                                                        .monospace()
                                                        .color(Color32::from_rgb(0x86, 0x86, 0x8B)),
                                                );
                                            });
                                            let blocked =
                                                r.status == RootAuditStatus::PermissionBlocked;
                                            ui.label(if blocked {
                                                "—".into()
                                            } else {
                                                r.disk_top_items.to_string()
                                            });
                                            ui.label(if blocked {
                                                "—".into()
                                            } else {
                                                format!(
                                                    "{}{}",
                                                    r.disk_indexable_files,
                                                    if r.truncated { "+" } else { "" }
                                                )
                                            });
                                            ui.label(format!(
                                                "{} / {}",
                                                r.indexed_in_db, r.in_virtual_tree
                                            ));
                                            ui.label(if blocked {
                                                "—".into()
                                            } else {
                                                r.disk_git_projects.to_string()
                                            });
                                            let (st_lbl, st_col) = match r.status {
                                                RootAuditStatus::Ok => {
                                                    (t.status_ok(), Color32::from_rgb(0x05, 0x96, 0x69))
                                                }
                                                RootAuditStatus::SyncNeeded => (
                                                    t.status_sync(),
                                                    Color32::from_rgb(0xD9, 0x77, 0x06),
                                                ),
                                                RootAuditStatus::CapReached => (
                                                    t.status_cap(),
                                                    Color32::from_rgb(0x02, 0x84, 0xC7),
                                                ),
                                                RootAuditStatus::PermissionBlocked => (
                                                    t.status_blocked(),
                                                    Color32::from_rgb(0xDC, 0x26, 0x26),
                                                ),
                                                _ => (
                                                    t.status_missing(),
                                                    Color32::from_rgb(0x6E, 0x6E, 0x73),
                                                ),
                                            };
                                            ui.label(RichText::new(st_lbl).color(st_col).strong());
                                            if ui.small_button("✕").clicked() {
                                                remove_root = Some(r.path.clone());
                                            }
                                            ui.end_row();
                                        }
                                    });

                                if let Some(rr) = remove_root {
                                    if self.draft.watched_source_dirs.is_empty() {
                                        self.draft.watched_source_dirs =
                                            rep.roots.iter().map(|r| r.path.clone()).collect();
                                    }
                                    self.draft.watched_source_dirs.retain(|p| p != &rr);
                                }
                            }
                        }
                        SettingsTab::Tuning => {
                            ui.label(RichText::new(t.tab_tuning()).size(16.0).strong());
                            ui.add_space(12.0);

                            ui.add(
                                egui::Slider::new(&mut self.draft.max_indexed_files, 500..=20_000)
                                    .step_by(500.0)
                                    .text("Max Indexed Files Cap"),
                            );
                            ui.add(
                                egui::Slider::new(&mut self.draft.auto_threshold, 50.0..=95.0)
                                    .step_by(1.0)
                                    .text("Auto-Classification Threshold"),
                            );
                            ui.add(
                                egui::Slider::new(&mut self.draft.min_cluster_size, 2..=15)
                                    .text("Min Files per Auto-Cluster"),
                            );
                            ui.add(
                                egui::Slider::new(
                                    &mut self.draft.safety.max_file_size_mb,
                                    50..=1000,
                                )
                                .step_by(50.0)
                                .text("Large File Metadata-Only Threshold (MB)"),
                            );

                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.label("Auto-Cluster Granularity:");
                                ui.selectable_value(
                                    &mut self.draft.cluster_granularity,
                                    ClusterGranularity::Compact,
                                    "Compact",
                                );
                                ui.selectable_value(
                                    &mut self.draft.cluster_granularity,
                                    ClusterGranularity::Balanced,
                                    "Balanced",
                                );
                                ui.selectable_value(
                                    &mut self.draft.cluster_granularity,
                                    ClusterGranularity::Detailed,
                                    "Detailed",
                                );
                            });

                            ui.horizontal(|ui| {
                                ui.label("Auto-Evolution Interval:");
                                for (mins, lbl) in [
                                    (0, "Manual"),
                                    (3, "3 min"),
                                    (10, "10 min"),
                                    (30, "30 min"),
                                    (60, "60 min"),
                                ] {
                                    ui.selectable_value(
                                        &mut self.draft.evolution_interval_minutes,
                                        mins,
                                        lbl,
                                    );
                                }
                            });

                            ui.checkbox(
                                &mut self.draft.group_git_projects,
                                "Group Git repositories (.git) as single Project Folders",
                            );

                            ui.add_space(14.0);
                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.strong("Hybrid Scoring Weights");
                                if ui.small_button("Reset Defaults").clicked() {
                                    self.draft.weights = HybridWeights::default();
                                }
                            });
                            ui.add(
                                egui::Slider::new(&mut self.draft.weights.content, 0.0..=1.0)
                                    .text("Content Similarity"),
                            );
                            ui.add(
                                egui::Slider::new(&mut self.draft.weights.filename, 0.0..=1.0)
                                    .text("Filename Similarity"),
                            );
                            ui.add(
                                egui::Slider::new(&mut self.draft.weights.path, 0.0..=1.0)
                                    .text("Path Context"),
                            );
                            ui.add(
                                egui::Slider::new(&mut self.draft.weights.filetype, 0.0..=1.0)
                                    .text("File Type"),
                            );
                            ui.add(
                                egui::Slider::new(&mut self.draft.weights.recency, 0.0..=1.0)
                                    .text("Recency"),
                            );
                        }
                        SettingsTab::Taxonomy => {
                            ui.label(RichText::new(t.tab_taxonomy()).size(16.0).strong());
                            ui.add_space(10.0);
                            let mut to_remove: Option<usize> = None;
                            for (idx, cat) in self.draft.categories.iter_mut().enumerate() {
                                egui::Frame::NONE
                                    .fill(Color32::from_rgb(0xFB, 0xFB, 0xFD))
                                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xE5, 0xE5, 0xEA)))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(&cat.folder)
                                                    .strong()
                                                    .color(Color32::from_rgb(0x00, 0x7A, 0xFF)),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui.small_button("✕").clicked() {
                                                        to_remove = Some(idx);
                                                    }
                                                },
                                            );
                                        });
                                        let mut kw_str = cat.keywords.join(", ");
                                        if ui
                                            .add(
                                                egui::TextEdit::singleline(&mut kw_str)
                                                    .desired_width(f32::INFINITY),
                                            )
                                            .changed()
                                        {
                                            cat.keywords = kw_str
                                                .split(',')
                                                .map(|s| s.trim().to_string())
                                                .filter(|s| !s.is_empty())
                                                .collect();
                                        }
                                    });
                                ui.add_space(6.0);
                            }
                            if let Some(i) = to_remove {
                                self.draft.categories.remove(i);
                            }

                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.new_cat_folder)
                                        .hint_text("New folder path (e.g. 01. Work/ProjectX)"),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.new_cat_keywords)
                                        .hint_text("Keywords (comma-separated)"),
                                );
                                if primary_button(ui, "+ Add").clicked()
                                    && !self.new_cat_folder.trim().is_empty()
                                {
                                    self.draft.categories.push(CategoryRule {
                                        folder: self.new_cat_folder.trim().to_string(),
                                        description: self.new_cat_folder.trim().to_string(),
                                        keywords: self
                                            .new_cat_keywords
                                            .split(',')
                                            .map(|s| s.trim().to_string())
                                            .filter(|s| !s.is_empty())
                                            .collect(),
                                        extensions: Vec::new(),
                                    });
                                    self.new_cat_folder.clear();
                                    self.new_cat_keywords.clear();
                                }
                            });
                        }
                        SettingsTab::General => {
                            ui.label(RichText::new(t.tab_general()).size(16.0).strong());
                            ui.add_space(12.0);

                            // Language switcher (default en, instant switch to ko)
                            ui.horizontal(|ui| {
                                ui.strong("Language / 언어:");
                                if ui
                                    .selectable_label(
                                        self.draft.language == AppLanguage::En,
                                        "English (en)",
                                    )
                                    .clicked()
                                {
                                    self.draft.language = AppLanguage::En;
                                    self.settings.language = AppLanguage::En;
                                }
                                if ui
                                    .selectable_label(
                                        self.draft.language == AppLanguage::Ko,
                                        "한국어 (ko)",
                                    )
                                    .clicked()
                                {
                                    self.draft.language = AppLanguage::Ko;
                                    self.settings.language = AppLanguage::Ko;
                                }
                            });

                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.strong("Profile:");
                                if ui
                                    .selectable_label(self.profile == "work", "Work")
                                    .clicked()
                                    && self.profile != "work"
                                {
                                    self.switch_profile("work");
                                }
                                if ui
                                    .selectable_label(self.profile == "personal", "Personal")
                                    .clicked()
                                    && self.profile != "personal"
                                {
                                    self.switch_profile("personal");
                                }
                            });

                            ui.add_space(14.0);
                            ui.separator();
                            ui.strong("Local Ollama (Optional)");
                            ui.horizontal(|ui| {
                                ui.label("Ollama URL:");
                                ui.text_edit_singleline(&mut self.draft.ai.ollama_base_url);
                            });
                            ui.horizontal(|ui| {
                                ui.label("Embedding Model:");
                                ui.text_edit_singleline(&mut self.draft.ai.embedding_model);
                                ui.label("LLM Model:");
                                ui.text_edit_singleline(&mut self.draft.ai.llm_model);
                            });

                            ui.add_space(14.0);
                            ui.separator();
                            ui.strong("Developer Mac Safety Guardrails");
                            ui.checkbox(
                                &mut self.draft.safety.protect_git_repos,
                                "Never move files inside .git repositories",
                            );
                            ui.checkbox(
                                &mut self.draft.safety.exclude_sensitive_content,
                                "Exclude .env, private keys (.pem/.key), and certificates",
                            );
                            ui.checkbox(
                                &mut self.draft.safety.protect_sync_folders,
                                "Treat OneDrive / Google Drive / Dropbox / iCloud as read-only",
                            );
                            ui.label(
                                RichText::new(
                                    "• External cloud AI APIs disabled by default · Auto-delete permanently disabled",
                                )
                                .size(11.0)
                                .color(Color32::from_rgb(0x05, 0x96, 0x69)),
                            );
                        }
                    }
                });
        });
    }

    fn render_rag_popover(&mut self, ctx: &egui::Context, t: &Text) {
        let mut jump_to: Option<(String, String)> = None;
        let mut open_p: Option<String> = None;

        egui::Window::new(t.rag_answer())
            .anchor(egui::Align2::RIGHT_TOP, [-16.0, 56.0])
            .default_width(460.0)
            .max_width(460.0)
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::WHITE)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xD1, 0xD1, 0xD6)))
                    .corner_radius(CornerRadius::same(14))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 8],
                        blur: 24,
                        spread: 0,
                        color: Color32::from_black_alpha(36),
                    })
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.rag_query_text)
                            .desired_width(310.0)
                            .hint_text(t.rag_placeholder()),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.trigger_rag_async();
                    }
                    if primary_button(ui, t.rag_search_btn()).clicked() {
                        self.trigger_rag_async();
                    }
                    if ui.button("✕").clicked() {
                        self.rag_open = false;
                    }
                });
                ui.add_space(8.0);

                if *self.rag_loading.lock().unwrap() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Searching local files...");
                    });
                } else if let Some(ref res) = self.rag_result {
                    egui::Frame::NONE
                        .fill(Color32::from_rgb(0xF0, 0xF7, 0xFF))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("✦ {}", t.rag_answer()))
                                        .strong()
                                        .color(Color32::from_rgb(0x00, 0x7A, 0xFF)),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(format!("{} ms", res.duration_ms))
                                                .size(10.5)
                                                .color(Color32::from_rgb(0x86, 0x86, 0x8B)),
                                        );
                                    },
                                );
                            });
                            ui.add_space(4.0);
                            ui.label(RichText::new(&res.answer).size(12.0));
                        });
                    ui.add_space(8.0);
                    if res.citations.is_empty() {
                        ui.label(
                            RichText::new(t.rag_no_matches())
                                .size(12.0)
                                .color(Color32::from_rgb(0x86, 0x86, 0x8B)),
                        );
                    } else {
                        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                            for c in &res.citations {
                                ui.horizontal(|ui| {
                                    let lbl = format!("[{}] {}", c.index, c.filename);
                                    if ui
                                        .link(
                                            RichText::new(lbl)
                                                .strong()
                                                .color(Color32::from_rgb(0x1D, 0x1D, 0x1F)),
                                        )
                                        .clicked()
                                    {
                                        jump_to = Some((c.parent_dir.clone(), c.path.clone()));
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button(t.open()).clicked() {
                                                open_p = Some(c.path.clone());
                                            }
                                            ui.label(
                                                RichText::new(format_bytes(c.size_bytes))
                                                    .size(10.5)
                                                    .color(Color32::from_rgb(0x86, 0x86, 0x8B)),
                                            );
                                        },
                                    );
                                });
                                if let Some(p) = c.matched_passages.first() {
                                    ui.label(
                                        RichText::new(p)
                                            .size(11.0)
                                            .color(Color32::from_rgb(0x6E, 0x6E, 0x73)),
                                    );
                                }
                                ui.add_space(4.0);
                            }
                        });
                    }
                }
            });

        if let Some((parent, _file)) = jump_to {
            self.screen = Screen::Finder;
            self.rag_open = false;
            self.load_root_path(&parent, true);
        }
        if let Some(p) = open_p {
            self.open_os_file(&p);
        }
    }
}

fn setup_macos_fonts_and_style(ctx: &egui::Context) {
    // Load macOS native Korean + English system fonts (AppleSDGothicNeo + AppleGothic fallback)
    let mut fonts = FontDefinitions::default();
    let font_candidates = [
        ("macos_sd_gothic", "/System/Library/Fonts/AppleSDGothicNeo.ttc"),
        ("macos_apple_gothic", "/System/Library/Fonts/Supplemental/AppleGothic.ttf"),
        ("macos_arial_uni", "/Library/Fonts/Arial Unicode.ttf"),
        (
            "macos_arial_uni_supp",
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        ),
    ];
    let mut loaded_keys = Vec::new();
    for (key, fp) in font_candidates {
        if let Ok(bytes) = std::fs::read(fp) {
            fonts
                .font_data
                .insert(key.to_owned(), std::sync::Arc::new(FontData::from_owned(bytes)));
            loaded_keys.push(key.to_owned());
            if loaded_keys.len() >= 2 {
                break;
            }
        }
    }
    for (i, key) in loaded_keys.iter().enumerate() {
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(i, key.clone());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push(key.clone());
    }
    ctx.set_fonts(fonts);

    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = Color32::WHITE;
    visuals.window_fill = Color32::WHITE;
    visuals.selection.bg_fill = Color32::from_rgb(0x00, 0x63, 0xE1);
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.hyperlink_color = Color32::from_rgb(0x00, 0x7A, 0xFF);
    ctx.set_visuals(visuals);
}

fn sidebar_row(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    count: Option<usize>,
    active: bool,
) -> egui::Response {
    let desired = Vec2::new(ui.available_width(), 24.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), Color32::from_rgba_unmultiplied(0, 0, 0, 22));
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), Color32::from_rgba_unmultiplied(0, 0, 0, 10));
    }
    let text_col = Color32::from_rgb(0x1D, 0x1D, 0x1F);
    let icon_col = Color32::from_rgb(0x00, 0x7A, 0xFF);
    ui.painter().text(
        rect.left_center() + egui::vec2(8.0, 0.0),
        egui::Align2::LEFT_CENTER,
        icon,
        egui::FontId::proportional(13.0),
        icon_col,
    );
    let short_lbl: String = label.chars().take(18).collect();
    ui.painter().text(
        rect.left_center() + egui::vec2(26.0, 0.0),
        egui::Align2::LEFT_CENTER,
        short_lbl,
        egui::FontId::proportional(12.5),
        text_col,
    );
    if let Some(c) = count {
        ui.painter().text(
            rect.right_center() - egui::vec2(8.0, 0.0),
            egui::Align2::RIGHT_CENTER,
            c.to_string(),
            egui::FontId::proportional(11.0),
            Color32::from_rgb(0x86, 0x86, 0x8B),
        );
    }
    resp
}

fn finder_column_row(ui: &mut egui::Ui, entry: &FsEntry, selected: bool) -> egui::Response {
    let desired = Vec2::new(ui.available_width(), 25.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    if selected {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(5),
            Color32::from_rgb(0x00, 0x63, 0xE1),
        );
    } else if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(5),
            Color32::from_rgba_unmultiplied(0, 0, 0, 10),
        );
    }
    let text_col = if selected {
        Color32::WHITE
    } else {
        Color32::from_rgb(0x1D, 0x1D, 0x1F)
    };
    let icon = if entry.is_git_project {
        "📦"
    } else if entry.is_dir {
        "📁"
    } else {
        "📄"
    };
    ui.painter().text(
        rect.left_center() + egui::vec2(6.0, 0.0),
        egui::Align2::LEFT_CENTER,
        icon,
        egui::FontId::proportional(13.0),
        if selected {
            Color32::WHITE
        } else {
            Color32::from_rgb(0x3D, 0xA9, 0xFC)
        },
    );
    let short_name: String = entry.name.chars().take(24).collect();
    ui.painter().text(
        rect.left_center() + egui::vec2(26.0, 0.0),
        egui::Align2::LEFT_CENTER,
        short_name,
        egui::FontId::proportional(12.5),
        text_col,
    );
    if entry.is_dir {
        ui.painter().text(
            rect.right_center() - egui::vec2(6.0, 0.0),
            egui::Align2::RIGHT_CENTER,
            "›",
            egui::FontId::proportional(14.0),
            if selected {
                Color32::WHITE
            } else {
                Color32::from_rgb(0xC7, 0xC7, 0xCC)
            },
        );
    }
    resp
}

fn primary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(Color32::WHITE).size(12.0))
            .fill(Color32::from_rgb(0x00, 0x7A, 0xFF))
            .corner_radius(CornerRadius::same(6)),
    )
}

fn stat_card(ui: &mut egui::Ui, label: &str, value: &str, val_color: Color32) {
    egui::Frame::NONE
        .fill(Color32::from_rgb(0xFB, 0xFB, 0xFD))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xE5, 0xE5, 0xEA)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_min_width(130.0);
            ui.label(
                RichText::new(label)
                    .size(11.0)
                    .color(Color32::from_rgb(0x86, 0x86, 0x8B)),
            );
            ui.label(RichText::new(value).size(18.0).strong().color(val_color));
        });
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn short_date(iso: &str) -> String {
    if iso.len() >= 16 {
        format!("{} {}", &iso[5..10], &iso[11..16])
    } else {
        iso.to_string()
    }
}
