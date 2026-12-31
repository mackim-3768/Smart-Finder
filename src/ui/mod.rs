mod icons;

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
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Pos2, Rect, RichText,
    Stroke, Vec2,
};
use egui_extras::{Column, TableBuilder};
use icons::{
    draw_macos_file, draw_macos_folder, draw_sidebar_icon, draw_toolbar_icon, SidebarIconKind,
    ToolbarIconKind,
};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

// Apple HIG macOS Tahoe (Liquid Glass) Finder Light Palette
const COL_SIDEBAR_CARD: Color32 = Color32::from_rgb(0xF4, 0xF4, 0xF6);
const COL_TOOLBAR_BG: Color32 = Color32::from_rgb(0xFA, 0xFA, 0xFC);
const COL_CANVAS_BG: Color32 = Color32::from_rgb(0xF5, 0xF5, 0xF7);
const COL_HAIRLINE: Color32 = Color32::from_rgb(0xE8, 0xE8, 0xED);
const COL_COL_DIVIDER: Color32 = Color32::from_rgb(0xF0, 0xF0, 0xF4);
const COL_ACCENT: Color32 = Color32::from_rgb(0x00, 0x7A, 0xFF);
const COL_SELECTION: Color32 = Color32::from_rgb(0x00, 0x63, 0xE1);
const COL_SIDEBAR_ICON: Color32 = Color32::from_rgb(0x2C, 0x2C, 0x2E);
const COL_TEXT_PRIMARY: Color32 = Color32::from_rgb(0x1D, 0x1D, 0x1F);
const COL_TEXT_SECONDARY: Color32 = Color32::from_rgb(0x6E, 0x6E, 0x73);
const COL_TEXT_MUTED: Color32 = Color32::from_rgb(0x8E, 0x8E, 0x93);
const COL_ROW_ALT: Color32 = Color32::from_rgb(0xF9, 0xF9, 0xFB);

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
    rag_focus_requested: bool,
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
            rag_focus_requested: false,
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

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), std::time::Instant::now()));
    }

    fn fetch_entries(&self, path: &str) -> Result<Vec<FsEntry>, String> {
        if let Some(vf) = path.strip_prefix("__VIRTUAL__:") {
            Ok(list_virtual_folder(&self.virtual_tree, vf))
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

    fn navigate_back(&mut self) {
        if self.nav_idx > 0 {
            self.nav_idx -= 1;
            let p = self.nav_history[self.nav_idx].clone();
            self.load_root_path(&p, false);
        }
    }

    fn navigate_forward(&mut self) {
        if self.nav_idx + 1 < self.nav_history.len() {
            self.nav_idx += 1;
            let p = self.nav_history[self.nav_idx].clone();
            self.load_root_path(&p, false);
        }
    }

    fn open_os_file(&mut self, path: &str) {
        let p = Path::new(path);
        if is_executable_file(p) {
            self.show_toast("Executable launch blocked by safety policy. Use Reveal in Finder.");
            return;
        }
        let _ = Command::new("open").arg(path).spawn();
    }

    fn reveal_in_finder(&self, path: &str) {
        let _ = Command::new("open").arg("-R").arg(path).spawn();
    }

    fn open_macos_privacy(&self) {
        let _ = Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders")
            .spawn();
    }

    fn trigger_rag_async(&mut self) {
        let q = self.rag_query_text.trim().to_string();
        if q.is_empty() {
            return;
        }
        {
            let mut l = self.rag_loading.lock().unwrap();
            if *l {
                return;
            }
            *l = true;
        }
        self.rag_open = true;
        let profile = self.profile.clone();
        let settings = self.settings.clone();
        let loading = Arc::clone(&self.rag_loading);
        let pending = Arc::clone(&self.rag_pending);
        thread::spawn(move || {
            let db = ProfileDatabase::new(&profile);
            let res = rag_query(&q, &settings, &db, 8, None);
            *pending.lock().unwrap() = Some(res);
            *loading.lock().unwrap() = false;
        });
    }

    fn trigger_audit_async(&mut self) {
        {
            let mut l = self.audit_loading.lock().unwrap();
            if *l {
                return;
            }
            *l = true;
        }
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
            let was_empty = self.virtual_tree.total_files == 0;
            self.virtual_tree = new_tree;
            self.evolution_runs = self.coordinator.latest_evolution.lock().unwrap().clone();
            if self.current_path.starts_with("__VIRTUAL__:") {
                let cur = self.current_path.clone();
                self.load_root_path(&cur, false);
            } else if was_empty && self.virtual_tree.total_files > 0 && self.nav_history.len() <= 1
            {
                // Auto-present AI Folders once first-paint tree finishes on initial boot
                self.load_root_path("__VIRTUAL__:", true);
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

    fn current_title(&self, t: &Text) -> String {
        if self.screen == Screen::Blueprint {
            return t.structure_table().to_string();
        }
        if self.screen == Screen::Settings {
            return t.settings_title().to_string();
        }
        if let Some(vf) = self.current_path.strip_prefix("__VIRTUAL__:") {
            if vf.is_empty() {
                t.all_ai_folders().to_string()
            } else {
                vf.rsplit('/').next().unwrap_or(vf).to_string()
            }
        } else {
            Path::new(&self.current_path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| self.current_path.clone())
        }
    }
}

impl eframe::App for SmartFinderApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Pure white OpenGL clear color eliminates black seams & rounded corner artifacts
        [1.0, 1.0, 1.0, 1.0]
    }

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
            self.rag_focus_requested = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.rag_open {
            self.rag_open = false;
        }

        // ========== LEFT FLOATING LIQUID GLASS SIDEBAR (macOS Tahoe Finder) ==========
        egui::SidePanel::left("finder_sidebar")
            .exact_width(214.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::WHITE)
                    .inner_margin(egui::Margin {
                        left: 6,
                        right: 4,
                        top: 6,
                        bottom: 8,
                    }),
            )
            .show(ctx, |ui| {
                // Floating rounded glass sidebar card (wraps cleanly around macOS traffic lights)
                let card_frame = egui::Frame::NONE
                    .fill(COL_SIDEBAR_CARD)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xE6, 0xE6, 0xEC)))
                    .corner_radius(CornerRadius::same(14))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 2],
                        blur: 12,
                        spread: 0,
                        color: Color32::from_black_alpha(14),
                    })
                    .inner_margin(egui::Margin {
                        left: 8,
                        right: 8,
                        top: 6,
                        bottom: 8,
                    });

                card_frame.show(ui, |ui| {
                    ui.set_min_size(ui.available_size());

                    // Top traffic lights safe spacer inside floating card (matches real macOS Finder)
                    let drag_zone = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 34.0),
                        egui::Sense::drag(),
                    );
                    if drag_zone.1.drag_started() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }

                    // Bottom pinned Settings & Live Sync indicator inside card
                    egui::TopBottomPanel::bottom("sidebar_footer")
                        .frame(egui::Frame::NONE.fill(Color32::TRANSPARENT))
                        .show_separator_line(false)
                        .show_inside(ui, |ui| {
                            if sync_st.running {
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(6.0);
                                    ui.add(egui::Spinner::new().size(11.0).color(COL_TEXT_MUTED));
                                    let dir_lbl = if sync_st.current_dir.is_empty() {
                                        sync_st.phase.clone()
                                    } else {
                                        sync_st.current_dir.clone()
                                    };
                                    ui.label(
                                        RichText::new(format!(
                                            "{} ({})",
                                            truncate_chars(&dir_lbl, 11),
                                            sync_st.indexed_files
                                        ))
                                        .size(10.5)
                                        .color(COL_TEXT_MUTED),
                                    );
                                });
                                ui.add_space(4.0);
                            }
                            if sidebar_row(
                                ui,
                                SidebarIconKind::Gear,
                                t.settings_title(),
                                None,
                                self.screen == Screen::Settings,
                            )
                            .clicked()
                            {
                                self.draft = self.settings.clone();
                                self.screen = Screen::Settings;
                                if self.audit_report.is_none() {
                                    self.trigger_audit_async();
                                }
                            }
                        });

                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            // 1) AI Folders section (monochrome dark charcoal line icons)
                            sidebar_section_header(ui, t.ai_folders());

                            if sidebar_row(
                                ui,
                                SidebarIconKind::Sparkles,
                                t.all_ai_folders(),
                                Some(self.virtual_tree.total_files),
                                self.screen == Screen::Finder && self.current_path == "__VIRTUAL__:",
                            )
                            .clicked()
                            {
                                self.screen = Screen::Finder;
                                self.load_root_path("__VIRTUAL__:", true);
                            }

                            if sidebar_row(
                                ui,
                                SidebarIconKind::Table,
                                t.structure_table(),
                                None,
                                self.screen == Screen::Blueprint,
                            )
                            .clicked()
                            {
                                self.screen = Screen::Blueprint;
                            }

                            // 2) Locations section (matches real Finder 위치/즐겨찾기)
                            ui.add_space(10.0);
                            sidebar_section_header(ui, t.locations());

                            let home = dirs::home_dir().unwrap_or_else(|| "/".into());
                            let locs: Vec<(SidebarIconKind, &str, String)> = vec![
                                (
                                    SidebarIconKind::Home,
                                    t.fav_home(),
                                    home.to_string_lossy().to_string(),
                                ),
                                (
                                    SidebarIconKind::Desktop,
                                    t.fav_desktop(),
                                    home.join("Desktop").to_string_lossy().to_string(),
                                ),
                                (
                                    SidebarIconKind::Downloads,
                                    t.fav_downloads(),
                                    home.join("Downloads").to_string_lossy().to_string(),
                                ),
                                (
                                    SidebarIconKind::Documents,
                                    t.fav_documents(),
                                    home.join("Documents").to_string_lossy().to_string(),
                                ),
                            ];
                            for (icon_kind, lbl, loc_path) in locs {
                                let active =
                                    self.screen == Screen::Finder && self.current_path == loc_path;
                                if sidebar_row(ui, icon_kind, lbl, None, active).clicked() {
                                    self.screen = Screen::Finder;
                                    self.load_root_path(&loc_path, true);
                                }
                            }

                            // 3) AI Project Tags section (colored circular dots like macOS Finder Tags!)
                            if !self.virtual_tree.tree_nodes.is_empty() {
                                ui.add_space(10.0);
                                sidebar_section_header(
                                    ui,
                                    if self.settings.language == AppLanguage::Ko {
                                        "AI 프로젝트"
                                    } else {
                                        "AI Projects"
                                    },
                                );
                                let mut nav_target: Option<String> = None;
                                for (idx, node) in
                                    self.virtual_tree.tree_nodes.iter().take(10).enumerate()
                                {
                                    let vpath = format!("__VIRTUAL__:{}", node.full_path);
                                    let is_active =
                                        self.screen == Screen::Finder && self.current_path == vpath;
                                    let dot_color = tag_dot_color(&node.name, idx);
                                    if sidebar_tag_row(
                                        ui,
                                        dot_color,
                                        &node.name,
                                        Some(node.file_count),
                                        is_active,
                                    )
                                    .clicked()
                                    {
                                        nav_target = Some(vpath);
                                    }
                                }
                                if let Some(vp) = nav_target {
                                    self.screen = Screen::Finder;
                                    self.load_root_path(&vp, true);
                                }
                            }
                        });
                });
            });

        // ========== MAIN AREA (Borderless Pure White Toolbar + Content in 1 Unified Panel — Zero Seam!) ==========
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(match self.screen {
                Screen::Finder => Color32::WHITE,
                Screen::Blueprint | Screen::Settings => COL_CANVAS_BG,
            }))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;

                // Seamless 56px borderless toolbar header at the top of CentralPanel
                egui::Frame::NONE
                    .fill(Color32::WHITE)
                    .inner_margin(egui::Margin {
                        left: 12,
                        right: 16,
                        top: 12,
                        bottom: 10,
                    })
                    .show(ui, |ui| {
                        ui.set_height(34.0);
                        let tb_rect = ui.max_rect();
                        let bg_drag =
                            ui.interact(tb_rect, ui.id().with("tb_drag"), egui::Sense::drag());
                        if bg_drag.drag_started() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                        }

                        ui.horizontal_centered(|ui| {
                            // Left group: Floating [ ‹  › ] pill capsule + Bold Title
                            let can_back = self.screen == Screen::Finder && self.nav_idx > 0;
                            let can_fwd = self.screen == Screen::Finder
                                && self.nav_idx + 1 < self.nav_history.len();
                            let (go_back, go_fwd) = nav_pill_capsule(ui, can_back, can_fwd);
                            if go_back {
                                self.navigate_back();
                            }
                            if go_fwd {
                                self.navigate_forward();
                            }

                            ui.add_space(10.0);
                            let title = truncate_chars(&self.current_title(&t), 28);
                            ui.label(
                                RichText::new(title)
                                    .size(15.5)
                                    .strong()
                                    .color(COL_TEXT_PRIMARY),
                            );

                            // Right group: Floating Liquid Glass pills matching macOS Tahoe Finder
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    // 1) Circular [ 🔍 ] RAG Search floating button (or compact query pill)
                                    if rag_search_circle_or_pill(
                                        ui,
                                        &self.rag_query_text,
                                        t.rag_placeholder(),
                                    )
                                    .clicked()
                                    {
                                        self.rag_open = true;
                                        self.rag_focus_requested = true;
                                    }

                                    ui.add_space(8.0);

                                    // 2) Circular [ ⋯ ] Actions floating button
                                    let more_id = ui.make_persistent_id("toolbar_more_menu");
                                    let more_resp = floating_circle_icon_btn(
                                        ui,
                                        ToolbarIconKind::MoreDots,
                                        "Actions",
                                    );
                                    if more_resp.clicked() {
                                        ui.memory_mut(|m| m.toggle_popup(more_id));
                                    }
                                    egui::popup_below_widget(
                                        ui,
                                        more_id,
                                        &more_resp,
                                        egui::PopupCloseBehavior::CloseOnClick,
                                        |ui| {
                                            ui.set_min_width(210.0);
                                            if ui.button(t.more_rescan()).clicked() {
                                                self.coordinator.trigger_sync(
                                                    self.profile.clone(),
                                                    "hybrid".into(),
                                                    Vec::new(),
                                                );
                                                self.show_toast("Background AI sync started");
                                            }
                                            if ui.button(t.more_evolve()).clicked() {
                                                self.coordinator
                                                    .trigger_evolution_only(self.profile.clone());
                                                self.show_toast("AI structure evolution started");
                                            }
                                            if ui.button(t.more_add_watch()).clicked() {
                                                if let Some(picked) =
                                                    rfd::FileDialog::new().pick_folder()
                                                {
                                                    self.coordinator.trigger_sync(
                                                        self.profile.clone(),
                                                        "hybrid".into(),
                                                        vec![picked.clone()],
                                                    );
                                                    self.show_toast(format!(
                                                        "Added & syncing: {}",
                                                        picked.display()
                                                    ));
                                                }
                                            }
                                            ui.separator();
                                            if ui.button(t.more_settings()).clicked() {
                                                self.draft = self.settings.clone();
                                                self.screen = Screen::Settings;
                                                self.trigger_audit_async();
                                            }
                                            if ui
                                                .checkbox(
                                                    &mut self.show_hidden,
                                                    t.more_show_hidden(),
                                                )
                                                .changed()
                                            {
                                                let cur = self.current_path.clone();
                                                self.load_root_path(&cur, false);
                                            }
                                        },
                                    );

                                    // 3) Floating Pill View Mode Control [ Icons | List | Columns ]
                                    if self.screen == Screen::Finder {
                                        ui.add_space(8.0);
                                        view_mode_segmented_control(ui, &mut self.view_mode, &t);
                                    }
                                },
                            );
                        });
                    });

                // Main screen body seamlessly right below the borderless toolbar
                match self.screen {
                    Screen::Finder => self.render_finder_screen(ctx, ui, &t),
                    Screen::Blueprint => self.render_blueprint_screen(ui, &t),
                    Screen::Settings => self.render_settings_screen(ui, &t),
                }
            });

        // ========== RAG SEARCH FLOATING POPOVER (⌘K) ==========
        if self.rag_open {
            self.render_rag_popover(ctx, &t);
        }

        // ========== TOAST NOTIFICATION ==========
        if let Some((ref msg, _)) = self.toast {
            egui::Area::new(egui::Id::new("toast_area"))
                .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -38.0])
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(29, 29, 31, 232))
                        .corner_radius(CornerRadius::same(18))
                        .inner_margin(egui::Margin::symmetric(16, 8))
                        .show(ui, |ui| {
                            ui.label(RichText::new(msg).color(Color32::WHITE).size(12.0));
                        });
                });
        }
    }
}

impl SmartFinderApp {
    fn render_finder_screen(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, t: &Text) {
        if let Some(ref err) = self.dir_error.clone() {
            ui.centered_and_justified(|ui| {
                egui::Frame::NONE
                    .fill(Color32::from_rgb(0xFF, 0xF5, 0xF5))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xFE, 0xCD, 0xD3)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(20))
                    .show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(err)
                                    .size(13.0)
                                    .color(Color32::from_rgb(0x9F, 0x12, 0x39)),
                            );
                            ui.add_space(10.0);
                            if primary_button(ui, t.open_mac_privacy()).clicked() {
                                self.open_macos_privacy();
                            }
                        });
                    });
            });
            return;
        }

        let entries_empty = self
            .columns
            .first()
            .map(|c| c.entries.is_empty())
            .unwrap_or(true);

        if entries_empty && self.current_path.starts_with("__VIRTUAL__:") {
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    let (icon_rect, _) =
                        ui.allocate_exact_size(Vec2::new(68.0, 56.0), egui::Sense::hover());
                    draw_macos_folder(ui.painter(), icon_rect, false, true);
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(t.empty_ai_folders())
                            .size(13.5)
                            .color(COL_TEXT_SECONDARY),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, t.more_rescan()).clicked() {
                            self.coordinator.trigger_sync(
                                self.profile.clone(),
                                "hybrid".into(),
                                Vec::new(),
                            );
                        }
                        if secondary_button(ui, t.open_mac_privacy()).clicked() {
                            self.open_macos_privacy();
                        }
                    });
                });
            });
            return;
        }

        match self.view_mode {
            ViewMode::Columns => self.render_columns_view(ctx, ui, t),
            ViewMode::List => self.render_list_view(ui, t),
            ViewMode::Icons => self.render_icons_view(ctx, ui),
        }
    }

    fn render_columns_view(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, t: &Text) {
        let mut click_action: Option<(usize, FsEntry)> = None;
        let mut dbl_action: Option<FsEntry> = None;
        let mut open_action: Option<String> = None;
        let mut reveal_action: Option<String> = None;

        let avail_h = ui.available_height().max(240.0);
        egui::ScrollArea::horizontal()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.horizontal_top(|ui| {
                    let total_cols = self.columns.len();
                    for col_idx in 0..total_cols {
                        let is_last_col = col_idx + 1 == total_cols;
                        ui.allocate_ui_with_layout(
                            Vec2::new(232.0, avail_h),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                let col_rect = ui.max_rect();
                                // Subtle 1px macOS Finder vertical divider + tiny bottom resize grip (||)
                                ui.painter().line_segment(
                                    [col_rect.right_top(), col_rect.right_bottom()],
                                    Stroke::new(1.0_f32, COL_COL_DIVIDER),
                                );
                                let gx = col_rect.right() - 1.0;
                                let gy = col_rect.bottom() - 12.0;
                                ui.painter().line_segment(
                                    [Pos2::new(gx - 2.0, gy), Pos2::new(gx - 2.0, gy + 7.0)],
                                    Stroke::new(1.0_f32, Color32::from_rgb(0xC8, 0xC8, 0xCE)),
                                );
                                ui.painter().line_segment(
                                    [Pos2::new(gx + 0.5, gy), Pos2::new(gx + 0.5, gy + 7.0)],
                                    Stroke::new(1.0_f32, Color32::from_rgb(0xC8, 0xC8, 0xCE)),
                                );
                                egui::Frame::NONE
                                    .inner_margin(egui::Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        egui::ScrollArea::vertical()
                                            .id_salt(format!("miller_col_{col_idx}"))
                                            .auto_shrink([false, false])
                                            .show(ui, |ui| {
                                                ui.spacing_mut().item_spacing.y = 1.0;
                                                let col = &self.columns[col_idx];
                                                for entry in &col.entries {
                                                    let is_sel = col.selected_path.as_deref()
                                                        == Some(&entry.path);
                                                    let resp = finder_column_row(
                                                        ui,
                                                        entry,
                                                        is_sel,
                                                        is_last_col,
                                                    );
                                                    if resp.clicked() {
                                                        click_action =
                                                            Some((col_idx, entry.clone()));
                                                    }
                                                    if resp.double_clicked() {
                                                        dbl_action = Some(entry.clone());
                                                    }
                                                    resp.context_menu(|ui| {
                                                        if !entry.is_virtual_dir {
                                                            if ui.button(t.open()).clicked() {
                                                                open_action =
                                                                    Some(entry.path.clone());
                                                                ui.close_menu();
                                                            }
                                                            if ui
                                                                .button(t.reveal())
                                                                .clicked()
                                                            {
                                                                reveal_action =
                                                                    Some(entry.path.clone());
                                                                ui.close_menu();
                                                            }
                                                        }
                                                    });
                                                }
                                            });
                                    });
                            },
                        );
                    }

                    // Quick Look Inspector Column on the right
                    if let Some(sel) = self.selected_entry.clone() {
                        if !sel.is_virtual_dir {
                            ui.allocate_ui_with_layout(
                                Vec2::new(272.0, avail_h),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    egui::Frame::NONE
                                        .fill(Color32::WHITE)
                                        .inner_margin(egui::Margin::same(16))
                                        .show(ui, |ui| {
                                            egui::ScrollArea::vertical()
                                                .id_salt("quick_look_pane")
                                                .auto_shrink([false, false])
                                                .show(ui, |ui| {
                                                    ui.vertical_centered(|ui| {
                                                        if sel.is_image {
                                                            if let Some(tex) =
                                                                self.get_or_load_thumb(ctx, &sel.path)
                                                            {
                                                                let sz = tex.size_vec2();
                                                                let scale = (210.0 / sz.x)
                                                                    .min(150.0 / sz.y)
                                                                    .min(1.0);
                                                                ui.add(
                                                                    egui::Image::new((
                                                                        tex.id(),
                                                                        sz * scale,
                                                                    ))
                                                                    .corner_radius(
                                                                        CornerRadius::same(8),
                                                                    ),
                                                                );
                                                            } else {
                                                                let (r, _) = ui.allocate_exact_size(
                                                                    Vec2::new(72.0, 68.0),
                                                                    egui::Sense::hover(),
                                                                );
                                                                draw_macos_file(
                                                                    ui.painter(),
                                                                    r,
                                                                    &sel.extension,
                                                                );
                                                            }
                                                        } else if sel.is_dir {
                                                            let (r, _) = ui.allocate_exact_size(
                                                                Vec2::new(78.0, 64.0),
                                                                egui::Sense::hover(),
                                                            );
                                                            draw_macos_folder(
                                                                ui.painter(),
                                                                r,
                                                                sel.is_git_project,
                                                                sel.is_virtual_dir,
                                                            );
                                                        } else {
                                                            let (r, _) = ui.allocate_exact_size(
                                                                Vec2::new(66.0, 74.0),
                                                                egui::Sense::hover(),
                                                            );
                                                            draw_macos_file(
                                                                ui.painter(),
                                                                r,
                                                                &sel.extension,
                                                            );
                                                        }

                                                        ui.add_space(10.0);
                                                        ui.label(
                                                            RichText::new(&sel.name)
                                                                .size(13.5)
                                                                .strong()
                                                                .color(COL_TEXT_PRIMARY),
                                                        );
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{}  ·  {}",
                                                                sel.kind,
                                                                format_bytes(sel.size_bytes)
                                                            ))
                                                            .size(11.5)
                                                            .color(COL_TEXT_MUTED),
                                                        );
                                                    });

                                                    ui.add_space(12.0);
                                                    paint_hairline_h(ui);
                                                    ui.add_space(10.0);

                                                    // Metadata Info rows
                                                    inspector_kv(
                                                        ui,
                                                        t.col_modified(),
                                                        &short_date(&sel.modified_at),
                                                    );
                                                    if !sel.ai_reason.is_empty() {
                                                        inspector_kv(ui, "AI", &sel.ai_reason);
                                                    }
                                                    if !sel.keywords.is_empty() {
                                                        ui.add_space(6.0);
                                                        ui.horizontal_wrapped(|ui| {
                                                            for kw in sel.keywords.iter().take(6) {
                                                                egui::Frame::NONE
                                                                    .fill(Color32::from_rgb(
                                                                        0xF0, 0xF5, 0xFF,
                                                                    ))
                                                                    .corner_radius(
                                                                        CornerRadius::same(10),
                                                                    )
                                                                    .inner_margin(
                                                                        egui::Margin::symmetric(
                                                                            7, 2,
                                                                        ),
                                                                    )
                                                                    .show(ui, |ui| {
                                                                        ui.label(
                                                                            RichText::new(kw)
                                                                                .size(10.5)
                                                                                .color(COL_ACCENT),
                                                                        );
                                                                    });
                                                            }
                                                        });
                                                    }
                                                    if !sel.text_preview.is_empty() {
                                                        ui.add_space(10.0);
                                                        egui::Frame::NONE
                                                            .fill(COL_ROW_ALT)
                                                            .stroke(Stroke::new(
                                                                1.0_f32,
                                                                COL_HAIRLINE,
                                                            ))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .inner_margin(egui::Margin::same(10))
                                                            .show(ui, |ui| {
                                                                ui.label(
                                                                    RichText::new(truncate_chars(
                                                                        &sel.text_preview,
                                                                        240,
                                                                    ))
                                                                    .size(11.0)
                                                                    .color(COL_TEXT_SECONDARY),
                                                                );
                                                            });
                                                    }

                                                    ui.add_space(14.0);
                                                    ui.horizontal(|ui| {
                                                        if primary_button(ui, t.open()).clicked() {
                                                            open_action = Some(sel.path.clone());
                                                        }
                                                        if secondary_button(
                                                            ui,
                                                            t.reveal(),
                                                        )
                                                        .clicked()
                                                        {
                                                            reveal_action = Some(sel.path.clone());
                                                        }
                                                    });
                                                });
                                        });
                                },
                            );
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
        if let Some(p) = open_action {
            self.open_os_file(&p);
        }
        if let Some(p) = reveal_action {
            self.reveal_in_finder(&p);
        }
    }

    fn render_list_view(&mut self, ui: &mut egui::Ui, t: &Text) {
        let entries = self
            .columns
            .first()
            .map(|c| c.entries.clone())
            .unwrap_or_default();
        let selected_path = self.selected_entry.as_ref().map(|e| e.path.clone());
        let mut new_sel: Option<FsEntry> = None;
        let mut dbl_entry: Option<FsEntry> = None;

        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                TableBuilder::new(ui)
                    .striped(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::remainder().at_least(240.0).clip(true))
                    .column(Column::exact(140.0).clip(true))
                    .column(Column::exact(96.0).clip(true))
                    .column(Column::exact(140.0).clip(true))
                    .header(26.0, |mut header| {
                        for h in [t.col_name(), t.col_modified(), t.col_size(), t.col_kind()] {
                            header.col(|ui| {
                                ui.label(
                                    RichText::new(h)
                                        .size(11.5)
                                        .strong()
                                        .color(COL_TEXT_SECONDARY),
                                );
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(28.0, entries.len(), |mut row| {
                            let idx = row.index();
                            let entry = &entries[idx];
                            let is_sel = selected_path.as_deref() == Some(&entry.path);
                            row.set_selected(is_sel);

                            let text_col = if is_sel {
                                Color32::WHITE
                            } else {
                                COL_TEXT_PRIMARY
                            };
                            let muted_col = if is_sel {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 210)
                            } else {
                                COL_TEXT_SECONDARY
                            };

                            row.col(|ui| {
                                let (icon_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(18.0, 16.0),
                                    egui::Sense::hover(),
                                );
                                if entry.is_dir {
                                    draw_macos_folder(
                                        ui.painter(),
                                        icon_rect,
                                        entry.is_git_project,
                                        entry.is_virtual_dir,
                                    );
                                } else {
                                    draw_macos_file(ui.painter(), icon_rect, &entry.extension);
                                }
                                ui.add_space(4.0);
                                let resp = ui.add(
                                    egui::Label::new(
                                        RichText::new(&entry.name).size(12.5).color(text_col),
                                    )
                                    .truncate()
                                    .sense(egui::Sense::click()),
                                );
                                if resp.clicked() {
                                    new_sel = Some(entry.clone());
                                }
                                if resp.double_clicked() {
                                    dbl_entry = Some(entry.clone());
                                }
                            });
                            row.col(|ui| {
                                ui.label(
                                    RichText::new(short_date(&entry.modified_at))
                                        .size(11.5)
                                        .color(muted_col),
                                );
                            });
                            row.col(|ui| {
                                let sz = if entry.is_dir && !entry.is_git_project {
                                    "—".into()
                                } else {
                                    format_bytes(entry.size_bytes)
                                };
                                ui.label(RichText::new(sz).size(11.5).color(muted_col));
                            });
                            row.col(|ui| {
                                ui.label(
                                    RichText::new(&entry.kind).size(11.5).color(muted_col),
                                );
                            });
                        });
                    });
            });

        if let Some(e) = new_sel {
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

    fn render_icons_view(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let entries = self
            .columns
            .first()
            .map(|c| c.entries.clone())
            .unwrap_or_default();
        let selected_path = self.selected_entry.as_ref().map(|e| e.path.clone());
        let mut new_sel: Option<FsEntry> = None;
        let mut dbl_entry: Option<FsEntry> = None;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        let avail_w = ui.available_width().max(260.0);
                        let cell_w = 112.0;
                        let cell_h = 104.0;
                        let cols = ((avail_w / cell_w).floor() as usize).max(2);

                        for chunk in entries.chunks(cols) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 10.0);
                                for entry in chunk {
                                    let is_sel = selected_path.as_deref() == Some(&entry.path);
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(cell_w - 6.0, cell_h),
                                        egui::Sense::click(),
                                    );
                                    let painter = ui.painter().with_clip_rect(rect);

                                    // Selection / hover icon highlight box (macOS Finder style)
                                    let icon_box = Rect::from_center_size(
                                        Pos2::new(rect.center().x, rect.top() + 34.0),
                                        Vec2::new(72.0, 60.0),
                                    );
                                    if is_sel {
                                        painter.rect_filled(
                                            icon_box,
                                            CornerRadius::same(8),
                                            Color32::from_rgba_unmultiplied(0, 0, 0, 20),
                                        );
                                    } else if resp.hovered() {
                                        painter.rect_filled(
                                            icon_box,
                                            CornerRadius::same(8),
                                            Color32::from_rgba_unmultiplied(0, 0, 0, 8),
                                        );
                                    }

                                    // Icon / Thumbnail
                                    let mut drew_thumb = false;
                                    if entry.is_image && !entry.is_dir {
                                        if let Some(tex) = self.get_or_load_thumb(ctx, &entry.path)
                                        {
                                            let sz = tex.size_vec2();
                                            let scale = (58.0 / sz.x).min(48.0 / sz.y).min(1.0);
                                            let img_r = Rect::from_center_size(
                                                icon_box.center(),
                                                sz * scale,
                                            );
                                            painter.image(
                                                tex.id(),
                                                img_r,
                                                Rect::from_min_max(
                                                    Pos2::ZERO,
                                                    Pos2::new(1.0, 1.0),
                                                ),
                                                Color32::WHITE,
                                            );
                                            painter.rect_stroke(
                                                img_r,
                                                CornerRadius::same(4),
                                                Stroke::new(0.8_f32, COL_HAIRLINE),
                                                egui::StrokeKind::Outside,
                                            );
                                            drew_thumb = true;
                                        }
                                    }
                                    if !drew_thumb {
                                        if entry.is_dir {
                                            let fr = Rect::from_center_size(
                                                icon_box.center(),
                                                Vec2::new(56.0, 46.0),
                                            );
                                            draw_macos_folder(
                                                &painter,
                                                fr,
                                                entry.is_git_project,
                                                entry.is_virtual_dir,
                                            );
                                        } else {
                                            let dr = Rect::from_center_size(
                                                icon_box.center(),
                                                Vec2::new(46.0, 52.0),
                                            );
                                            draw_macos_file(&painter, dr, &entry.extension);
                                        }
                                    }

                                    // Centered filename pill below icon (single clean line with ellipsis)
                                    let short = truncate_chars(&entry.name, 14);
                                    let label_center =
                                        Pos2::new(rect.center().x, rect.top() + 79.0);
                                    if is_sel {
                                        let pill = Rect::from_center_size(
                                            label_center,
                                            Vec2::new(rect.width() - 8.0, 20.0),
                                        );
                                        painter.rect_filled(
                                            pill,
                                            CornerRadius::same(5),
                                            COL_SELECTION,
                                        );
                                    }
                                    painter.text(
                                        label_center,
                                        egui::Align2::CENTER_CENTER,
                                        short,
                                        egui::FontId::proportional(11.5),
                                        if is_sel {
                                            Color32::WHITE
                                        } else {
                                            COL_TEXT_PRIMARY
                                        },
                                    );

                                    if resp.clicked() {
                                        new_sel = Some(entry.clone());
                                    }
                                    if resp.double_clicked() {
                                        dbl_entry = Some(entry.clone());
                                    }
                                }
                            });
                            ui.add_space(6.0);
                        }
                    });
            });

        if let Some(e) = new_sel {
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

    fn render_blueprint_screen(&mut self, ui: &mut egui::Ui, t: &Text) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::same(22))
                    .show(ui, |ui| {
                        // Top Action Header Card
                        white_card(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(t.blueprint_title())
                                            .size(16.0)
                                            .strong()
                                            .color(COL_TEXT_PRIMARY),
                                    );
                                    ui.label(
                                        RichText::new(t.blueprint_subtitle())
                                            .size(12.0)
                                            .color(COL_TEXT_SECONDARY),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if primary_button(ui, t.evolve_now()).clicked() {
                                            self.coordinator
                                                .trigger_evolution_only(self.profile.clone());
                                            self.show_toast("Running AI structure evolution...");
                                        }
                                        if secondary_button(ui, t.copy_markdown()).clicked() {
                                            ui.ctx()
                                                .copy_text(self.virtual_tree.tree_markdown.clone());
                                            self.show_toast("Copied Markdown tree to clipboard");
                                        }
                                    },
                                );
                            });
                        });

                        ui.add_space(12.0);

                        // Evolution Banner
                        if let Some(latest) = self.evolution_runs.first().cloned() {
                            white_card(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "AI Auto-Evolution Gen {}  ·  {}",
                                            latest.generation, latest.summary
                                        ))
                                        .size(12.0)
                                        .strong()
                                        .color(COL_ACCENT),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if secondary_button(ui, t.evolution_log()).clicked() {
                                                self.show_evo_log = !self.show_evo_log;
                                            }
                                        },
                                    );
                                });
                                if self.show_evo_log {
                                    ui.add_space(8.0);
                                    paint_hairline_h(ui);
                                    ui.add_space(6.0);
                                    for run in self.evolution_runs.iter().take(6) {
                                        ui.label(
                                            RichText::new(format!(
                                                "Gen {} ({}) — {} (cohesion {:.1}% -> {:.1}%)",
                                                run.generation,
                                                short_date(&run.created_at),
                                                run.summary,
                                                run.avg_cohesion_before,
                                                run.avg_cohesion_after
                                            ))
                                            .size(11.5)
                                            .color(COL_TEXT_SECONDARY),
                                        );
                                    }
                                }
                            });
                            ui.add_space(12.0);
                        }

                        // Structure Table Card
                        let rows = self.virtual_tree.structure_table.clone();
                        let mut open_vfolder: Option<String> = None;
                        let mut open_file_path: Option<String> = None;

                        white_card(ui, |ui| {
                            if rows.is_empty() {
                                ui.label(
                                    RichText::new(t.empty_ai_folders())
                                        .size(13.0)
                                        .color(COL_TEXT_MUTED),
                                );
                            } else {
                                TableBuilder::new(ui)
                                    .striped(true)
                                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                                    .column(Column::exact(140.0).clip(true))
                                    .column(Column::remainder().at_least(210.0).clip(true))
                                    .column(Column::exact(60.0))
                                    .column(Column::exact(76.0))
                                    .column(Column::exact(140.0))
                                    .header(28.0, |mut h| {
                                        for lbl in [
                                            "Project",
                                            "AI Folder Path",
                                            "Files",
                                            "Cohesion",
                                            "Actions",
                                        ] {
                                            h.col(|ui| {
                                                ui.label(
                                                    RichText::new(lbl)
                                                        .size(11.5)
                                                        .strong()
                                                        .color(COL_TEXT_SECONDARY),
                                                );
                                            });
                                        }
                                    })
                                    .body(|body| {
                                        body.rows(30.0, rows.len(), |mut r| {
                                            let row = &rows[r.index()];
                                            r.col(|ui| {
                                                ui.label(
                                                    RichText::new(&row.project_group)
                                                        .size(12.0)
                                                        .strong(),
                                                );
                                            });
                                            r.col(|ui| {
                                                if self.renaming_vfolder.as_deref()
                                                    == Some(&row.folder_path)
                                                {
                                                    let te = ui.text_edit_singleline(
                                                        &mut self.rename_vfolder_input,
                                                    );
                                                    if te.lost_focus()
                                                        && ui.input(|i| {
                                                            i.key_pressed(egui::Key::Enter)
                                                        })
                                                    {
                                                        let db = ProfileDatabase::new(&self.profile);
                                                        self.virtual_tree = rename_virtual_folder(
                                                            &self.settings,
                                                            &db,
                                                            &row.folder_path,
                                                            &self.rename_vfolder_input,
                                                        );
                                                        self.renaming_vfolder = None;
                                                        self.show_toast("AI folder renamed");
                                                    }
                                                } else if ui
                                                    .link(
                                                        RichText::new(&row.folder_path)
                                                            .size(12.0)
                                                            .color(COL_ACCENT),
                                                    )
                                                    .clicked()
                                                {
                                                    if self.expanded_bp_folder.as_deref()
                                                        == Some(&row.folder_path)
                                                    {
                                                        self.expanded_bp_folder = None;
                                                    } else {
                                                        self.expanded_bp_folder =
                                                            Some(row.folder_path.clone());
                                                    }
                                                }
                                            });
                                            r.col(|ui| {
                                                ui.label(
                                                    RichText::new(row.file_count.to_string())
                                                        .size(12.0),
                                                );
                                            });
                                            r.col(|ui| {
                                                let col = if row.cohesion_score >= 65.0 {
                                                    Color32::from_rgb(0x16, 0xA3, 0x4A)
                                                } else {
                                                    Color32::from_rgb(0xD9, 0x77, 0x06)
                                                };
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{:.0}%",
                                                        row.cohesion_score
                                                    ))
                                                    .size(12.0)
                                                    .strong()
                                                    .color(col),
                                                );
                                            });
                                            r.col(|ui| {
                                                if secondary_small_btn(ui, t.open()).clicked() {
                                                    open_vfolder = Some(row.folder_path.clone());
                                                }
                                                if secondary_small_btn(ui, t.rename()).clicked() {
                                                    self.renaming_vfolder =
                                                        Some(row.folder_path.clone());
                                                    self.rename_vfolder_input =
                                                        row.folder_path.clone();
                                                }
                                            });
                                        });
                                    });
                            }
                        });

                        if let Some(ref exp_folder) = self.expanded_bp_folder.clone() {
                            ui.add_space(12.0);
                            white_card(ui, |ui| {
                                ui.label(RichText::new(exp_folder).size(13.0).strong());
                                ui.add_space(6.0);
                                for m in self
                                    .virtual_tree
                                    .mappings
                                    .iter()
                                    .filter(|m| &m.virtual_folder == exp_folder)
                                    .take(25)
                                {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&m.filename).size(12.0));
                                        ui.label(
                                            RichText::new(truncate_chars(&m.source_path, 58))
                                                .size(10.5)
                                                .monospace()
                                                .color(COL_TEXT_MUTED),
                                        );
                                        if secondary_small_btn(ui, t.open()).clicked() {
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
        // Top Settings Segmented Tab Bar + Save Buttons
        egui::Frame::NONE
            .fill(COL_TOOLBAR_BG)
            .inner_margin(egui::Margin::symmetric(22, 10))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    egui::Frame::NONE
                        .fill(Color32::from_rgb(0xE8, 0xE8, 0xED))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::same(3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for (tab_id, lbl) in [
                                    (SettingsTab::Audit, t.tab_audit()),
                                    (SettingsTab::Tuning, t.tab_tuning()),
                                    (SettingsTab::Taxonomy, t.tab_taxonomy()),
                                    (SettingsTab::General, t.tab_general()),
                                ] {
                                    let active = self.settings_tab == tab_id;
                                    let btn = egui::Button::new(
                                        RichText::new(lbl).size(12.0).color(if active {
                                            COL_TEXT_PRIMARY
                                        } else {
                                            COL_TEXT_SECONDARY
                                        }),
                                    )
                                    .fill(if active {
                                        Color32::WHITE
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .stroke(if active {
                                        Stroke::new(0.8_f32, COL_HAIRLINE)
                                    } else {
                                        Stroke::NONE
                                    })
                                    .corner_radius(CornerRadius::same(6));
                                    if ui.add(btn).clicked() {
                                        self.settings_tab = tab_id;
                                        if tab_id == SettingsTab::Audit
                                            && self.audit_report.is_none()
                                        {
                                            self.trigger_audit_async();
                                        }
                                    }
                                }
                            });
                        });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(ui, t.save_resync()).clicked() {
                            self.settings = self.draft.clone();
                            let db = ProfileDatabase::new(&self.profile);
                            let _ = db.save_settings(&self.settings);
                            self.coordinator.trigger_sync(
                                self.profile.clone(),
                                "hybrid".into(),
                                Vec::new(),
                            );
                            self.show_toast("Settings saved — resync started");
                        }
                        if secondary_button(ui, t.save_settings()).clicked() {
                            self.settings = self.draft.clone();
                            let db = ProfileDatabase::new(&self.profile);
                            let _ = db.save_settings(&self.settings);
                            self.show_toast("Settings saved");
                        }
                    });
                });
            });
        paint_hairline_h(ui);

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::same(22))
                    .show(ui, |ui| match self.settings_tab {
                        SettingsTab::Audit => {
                            white_card(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(t.audit_heading())
                                            .size(15.0)
                                            .strong()
                                            .color(COL_TEXT_PRIMARY),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if primary_button(ui, t.recheck_counts()).clicked() {
                                                self.trigger_audit_async();
                                            }
                                            if secondary_button(ui, t.add_folder()).clicked() {
                                                if let Some(p) =
                                                    rfd::FileDialog::new().pick_folder()
                                                {
                                                    let s = p.to_string_lossy().to_string();
                                                    if !self.draft.watched_source_dirs.contains(&s)
                                                    {
                                                        self.draft.watched_source_dirs.push(s);
                                                        self.trigger_audit_async();
                                                    }
                                                }
                                            }
                                        },
                                    );
                                });
                                ui.add_space(12.0);

                                if *self.audit_loading.lock().unwrap() {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label("Auditing disk counts vs Smart Finder DB...");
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
                                                if primary_button(ui, t.open_mac_privacy()).clicked() {
                                                    self.open_macos_privacy();
                                                }
                                            });
                                        ui.add_space(12.0);
                                    }

                                    // Summary cards
                                    ui.horizontal_wrapped(|ui| {
                                        stat_card(
                                            ui,
                                            "Indexed in DB",
                                            &rep.total_db_files.to_string(),
                                            COL_TEXT_PRIMARY,
                                        );
                                        stat_card(
                                            ui,
                                            "In AI Tree",
                                            &rep.total_virtual_tree_files.to_string(),
                                            COL_ACCENT,
                                        );
                                        stat_card(
                                            ui,
                                            "Max Limit",
                                            &rep.max_indexed_files.to_string(),
                                            COL_TEXT_SECONDARY,
                                        );
                                    });
                                    ui.add_space(14.0);

                                    // Parity Table
                                    TableBuilder::new(ui)
                                        .striped(true)
                                        .cell_layout(egui::Layout::left_to_right(
                                            egui::Align::Center,
                                        ))
                                        .column(Column::remainder().at_least(180.0).clip(true))
                                        .column(Column::exact(96.0))
                                        .column(Column::exact(96.0))
                                        .column(Column::exact(76.0))
                                        .column(Column::exact(76.0))
                                        .column(Column::exact(126.0))
                                        .header(26.0, |mut h| {
                                            for lbl in [
                                                "Folder",
                                                "Disk (Top)",
                                                "Disk (Total)",
                                                "Git",
                                                "In DB",
                                                "Status",
                                            ] {
                                                h.col(|ui| {
                                                    ui.label(
                                                        RichText::new(lbl)
                                                            .size(11.5)
                                                            .strong()
                                                            .color(COL_TEXT_SECONDARY),
                                                    );
                                                });
                                            }
                                        })
                                        .body(|body| {
                                            body.rows(30.0, rep.roots.len(), |mut r| {
                                                let rt = &rep.roots[r.index()];
                                                r.col(|ui| {
                                                    ui.label(
                                                        RichText::new(&rt.name)
                                                            .size(12.0)
                                                            .strong(),
                                                    );
                                                });
                                                r.col(|ui| {
                                                    ui.label(rt.disk_top_items.to_string());
                                                });
                                                r.col(|ui| {
                                                    let s = if rt.truncated {
                                                        format!("{}+", rt.disk_indexable_files)
                                                    } else {
                                                        rt.disk_indexable_files.to_string()
                                                    };
                                                    ui.label(s);
                                                });
                                                r.col(|ui| {
                                                    ui.label(rt.disk_git_projects.to_string());
                                                });
                                                r.col(|ui| {
                                                    ui.label(
                                                        RichText::new(rt.indexed_in_db.to_string())
                                                            .strong()
                                                            .color(COL_ACCENT),
                                                    );
                                                });
                                                r.col(|ui| {
                                                    let (badge, col) = match rt.status {
                                                        RootAuditStatus::Ok => (
                                                            "OK · Synced",
                                                            Color32::from_rgb(0x16, 0xA3, 0x4A),
                                                        ),
                                                        RootAuditStatus::SyncNeeded => (
                                                            "Sync Needed",
                                                            Color32::from_rgb(0xD9, 0x77, 0x06),
                                                        ),
                                                        RootAuditStatus::CapReached => (
                                                            "Cap Reached",
                                                            COL_ACCENT,
                                                        ),
                                                        RootAuditStatus::PermissionBlocked => (
                                                            "Permission Blocked",
                                                            Color32::from_rgb(0xDC, 0x26, 0x26),
                                                        ),
                                                        RootAuditStatus::Missing => {
                                                            ("Missing", COL_TEXT_MUTED)
                                                        }
                                                        RootAuditStatus::Error => (
                                                            "Error",
                                                            Color32::from_rgb(0xDC, 0x26, 0x26),
                                                        ),
                                                    };
                                                    ui.label(
                                                        RichText::new(badge)
                                                            .size(11.5)
                                                            .strong()
                                                            .color(col),
                                                    );
                                                });
                                            });
                                        });
                                }
                            });
                        }
                        SettingsTab::Tuning => {
                            white_card(ui, |ui| {
                                ui.label(
                                    RichText::new(t.tab_tuning())
                                        .size(15.0)
                                        .strong()
                                        .color(COL_TEXT_PRIMARY),
                                );
                                ui.add_space(12.0);

                                ui.horizontal(|ui| {
                                    ui.label(t.max_files_label());
                                    ui.add(
                                        egui::Slider::new(
                                            &mut self.draft.max_indexed_files,
                                            500..=20_000,
                                        )
                                        .step_by(500.0),
                                    );
                                });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.label(t.auto_threshold_label());
                                    ui.add(
                                        egui::Slider::new(
                                            &mut self.draft.auto_threshold,
                                            50.0..=95.0,
                                        )
                                        .step_by(1.0),
                                    );
                                });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.label(t.granularity_label());
                                    for (g, lbl) in [
                                        (ClusterGranularity::Compact, "Compact"),
                                        (ClusterGranularity::Balanced, "Balanced"),
                                        (ClusterGranularity::Detailed, "Detailed"),
                                    ] {
                                        if ui
                                            .selectable_label(self.draft.cluster_granularity == g, lbl)
                                            .clicked()
                                        {
                                            self.draft.cluster_granularity = g;
                                        }
                                    }
                                });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.label(t.evo_interval_label());
                                    ui.add(
                                        egui::Slider::new(
                                            &mut self.draft.evolution_interval_minutes,
                                            0..=60,
                                        )
                                        .suffix(" min"),
                                    );
                                });
                                ui.add_space(8.0);
                                ui.checkbox(
                                    &mut self.draft.group_git_projects,
                                    t.group_git_label(),
                                );

                                ui.add_space(14.0);
                                paint_hairline_h(ui);
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("5-Axis Hybrid Scoring Weights").strong(),
                                    );
                                    if secondary_small_btn(ui, "Reset Defaults").clicked() {
                                        self.draft.weights = HybridWeights::default();
                                    }
                                });
                                ui.add_space(6.0);
                                ui.add(
                                    egui::Slider::new(&mut self.draft.weights.content, 0.0..=1.0)
                                        .text("Content Semantic"),
                                );
                                ui.add(
                                    egui::Slider::new(&mut self.draft.weights.filename, 0.0..=1.0)
                                        .text("Filename"),
                                );
                                ui.add(
                                    egui::Slider::new(&mut self.draft.weights.path, 0.0..=1.0)
                                        .text("Path Context"),
                                );
                                ui.add(
                                    egui::Slider::new(
                                        &mut self.draft.weights.filetype,
                                        0.0..=1.0,
                                    )
                                    .text("File Format"),
                                );
                                ui.add(
                                    egui::Slider::new(&mut self.draft.weights.recency, 0.0..=1.0)
                                        .text("Recency"),
                                );
                            });
                        }
                        SettingsTab::Taxonomy => {
                            white_card(ui, |ui| {
                                ui.label(
                                    RichText::new(t.tab_taxonomy())
                                        .size(15.0)
                                        .strong()
                                        .color(COL_TEXT_PRIMARY),
                                );
                                ui.add_space(10.0);
                                let mut to_remove: Option<usize> = None;
                                for (idx, cat) in self.draft.categories.iter_mut().enumerate() {
                                    egui::Frame::NONE
                                        .fill(COL_ROW_ALT)
                                        .stroke(Stroke::new(1.0_f32, COL_HAIRLINE))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(egui::Margin::same(10))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&cat.folder)
                                                        .strong()
                                                        .color(COL_ACCENT),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        if secondary_small_btn(ui, "Remove")
                                                            .clicked()
                                                        {
                                                            to_remove = Some(idx);
                                                        }
                                                    },
                                                );
                                            });
                                            let mut kws = cat.keywords.join(", ");
                                            if ui
                                                .add(
                                                    egui::TextEdit::singleline(&mut kws)
                                                        .desired_width(f32::INFINITY),
                                                )
                                                .changed()
                                            {
                                                cat.keywords = kws
                                                    .split(',')
                                                    .map(|s| s.trim().to_string())
                                                    .filter(|s| !s.is_empty())
                                                    .collect();
                                            }
                                        });
                                    ui.add_space(6.0);
                                }
                                if let Some(idx) = to_remove {
                                    self.draft.categories.remove(idx);
                                }

                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.new_cat_folder)
                                            .hint_text("05. Research/Papers")
                                            .desired_width(210.0),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.new_cat_keywords)
                                            .hint_text("arxiv, paper, experiment")
                                            .desired_width(240.0),
                                    );
                                    if primary_button(ui, "+ Add Rule").clicked()
                                        && !self.new_cat_folder.trim().is_empty()
                                    {
                                        self.draft.categories.push(CategoryRule {
                                            folder: self.new_cat_folder.trim().to_string(),
                                            description: String::new(),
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
                            });
                        }
                        SettingsTab::General => {
                            white_card(ui, |ui| {
                                ui.label(
                                    RichText::new(t.tab_general())
                                        .size(15.0)
                                        .strong()
                                        .color(COL_TEXT_PRIMARY),
                                );
                                ui.add_space(12.0);

                                // Language Selector (English default / Korean instant switch)
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(t.language_label()).strong());
                                    if ui
                                        .selectable_label(
                                            self.draft.language == AppLanguage::En,
                                            "English (Default)",
                                        )
                                        .clicked()
                                    {
                                        self.draft.language = AppLanguage::En;
                                        self.settings.language = AppLanguage::En;
                                        let db = ProfileDatabase::new(&self.profile);
                                        let _ = db.save_settings(&self.settings);
                                    }
                                    if ui
                                        .selectable_label(
                                            self.draft.language == AppLanguage::Ko,
                                            "한국어",
                                        )
                                        .clicked()
                                    {
                                        self.draft.language = AppLanguage::Ko;
                                        self.settings.language = AppLanguage::Ko;
                                        let db = ProfileDatabase::new(&self.profile);
                                        let _ = db.save_settings(&self.settings);
                                    }
                                });

                                ui.add_space(14.0);
                                paint_hairline_h(ui);
                                ui.add_space(10.0);
                                ui.label(RichText::new("Local AI Backend (100% Local-First)").strong());
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.label("LLM Backend:");
                                    for b in ["builtin", "ollama"] {
                                        if ui
                                            .selectable_label(self.draft.ai.llm_backend == b, b)
                                            .clicked()
                                        {
                                            self.draft.ai.llm_backend = b.to_string();
                                        }
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Ollama URL (Local/Tailscale):");
                                    ui.add(
                                        egui::TextEdit::singleline(
                                            &mut self.draft.ai.ollama_base_url,
                                        )
                                        .desired_width(260.0),
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Ollama Model:");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.draft.ai.llm_model)
                                            .desired_width(200.0),
                                    );
                                });

                                ui.add_space(14.0);
                                paint_hairline_h(ui);
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new("Safety Guardrails (Developer Mac)").strong(),
                                );
                                ui.add_space(6.0);
                                ui.checkbox(
                                    &mut self.draft.safety.exclude_sensitive_content,
                                    "Exclude .env, private keys, tokens, .ssh, .aws",
                                );
                                ui.checkbox(
                                    &mut self.draft.safety.protect_git_repos,
                                    "Never move files inside .git repositories",
                                );
                                ui.checkbox(
                                    &mut self.draft.safety.protect_sync_folders,
                                    "Treat iCloud / OneDrive / Dropbox as read-only",
                                );
                                ui.checkbox(
                                    &mut self.draft.safety.allow_external_api,
                                    "Allow external non-private AI endpoints (Default: OFF)",
                                );
                            });
                        }
                    });
            });
    }

    fn render_rag_popover(&mut self, ctx: &egui::Context, t: &Text) {
        let mut jump_to: Option<(String, String)> = None;
        let mut open_p: Option<String> = None;

        egui::Window::new(t.rag_answer())
            .anchor(egui::Align2::RIGHT_TOP, [-16.0, 58.0])
            .default_width(470.0)
            .max_width(470.0)
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::WHITE)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xD1, 0xD1, 0xD6)))
                    .corner_radius(CornerRadius::same(14))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 10],
                        blur: 28,
                        spread: 0,
                        color: Color32::from_black_alpha(38),
                    })
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.rag_query_text)
                            .desired_width(324.0)
                            .hint_text(t.rag_placeholder()),
                    );
                    if self.rag_focus_requested {
                        resp.request_focus();
                        self.rag_focus_requested = false;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.trigger_rag_async();
                    }
                    if primary_button(ui, t.rag_search_btn()).clicked() {
                        self.trigger_rag_async();
                    }
                    if secondary_small_btn(ui, "Close").clicked() {
                        self.rag_open = false;
                    }
                });
                ui.add_space(10.0);

                if *self.rag_loading.lock().unwrap() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Searching local files...");
                    });
                } else if let Some(ref res) = self.rag_result {
                    egui::Frame::NONE
                        .fill(Color32::from_rgb(0xF0, 0xF7, 0xFF))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xD0, 0xE5, 0xFF)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(t.rag_answer())
                                        .strong()
                                        .color(COL_ACCENT),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(format!("{} ms", res.duration_ms))
                                                .size(10.5)
                                                .color(COL_TEXT_MUTED),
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
                                .color(COL_TEXT_MUTED),
                        );
                    } else {
                        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                            for c in &res.citations {
                                ui.horizontal(|ui| {
                                    let lbl = format!("[{}] {}", c.index, c.filename);
                                    if ui
                                        .link(
                                            RichText::new(truncate_chars(&lbl, 40))
                                                .strong()
                                                .color(COL_TEXT_PRIMARY),
                                        )
                                        .clicked()
                                    {
                                        jump_to = Some((c.parent_dir.clone(), c.path.clone()));
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if secondary_small_btn(ui, t.open()).clicked() {
                                                open_p = Some(c.path.clone());
                                            }
                                            ui.label(
                                                RichText::new(format_bytes(c.size_bytes))
                                                    .size(10.5)
                                                    .color(COL_TEXT_MUTED),
                                            );
                                        },
                                    );
                                });
                                if let Some(p) = c.matched_passages.first() {
                                    ui.label(
                                        RichText::new(truncate_chars(p, 140))
                                            .size(11.0)
                                            .color(COL_TEXT_SECONDARY),
                                    );
                                }
                                ui.add_space(6.0);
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
        (
            "macos_apple_gothic",
            "/System/Library/Fonts/Supplemental/AppleGothic.ttf",
        ),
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
    visuals.window_stroke = Stroke::new(1.0_f32, COL_HAIRLINE);
    visuals.faint_bg_color = COL_ROW_ALT;
    visuals.extreme_bg_color = Color32::WHITE;
    // Crucial: soften egui's default dark panel separator lines to macOS 1px hairline!
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, COL_HAIRLINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, COL_TEXT_PRIMARY);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(0xF2, 0xF2, 0xF7);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(0xF2, 0xF2, 0xF7);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, COL_HAIRLINE);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0xE8, 0xE8, 0xEE);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0xE8, 0xE8, 0xEE);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0xD1, 0xD1, 0xD6));
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.bg_fill = Color32::from_rgb(0xDC, 0xDC, 0xE4);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, COL_ACCENT);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);
    visuals.selection.bg_fill = COL_SELECTION;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.hyperlink_color = COL_ACCENT;
    ctx.set_visuals(visuals);
}

fn paint_hairline_h(ui: &mut egui::Ui) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), egui::Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, COL_HAIRLINE),
    );
}

fn sidebar_section_header(ui: &mut egui::Ui, label: &str) {
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.label(
            RichText::new(label)
                .size(11.0)
                .strong()
                .color(COL_TEXT_MUTED),
        );
    });
    ui.add_space(3.0);
}

fn tag_dot_color(name: &str, idx: usize) -> Color32 {
    let low = name.to_lowercase();
    if low.contains("review") || low.contains("99.") {
        Color32::from_rgb(0xFF, 0x3B, 0x30) // Red
    } else if low.contains("development") || low.contains("04.") {
        Color32::from_rgb(0xFF, 0x95, 0x00) // Orange
    } else if low.contains("cluster") || low.contains("05.") {
        Color32::from_rgb(0xFF, 0xCC, 0x00) // Yellow
    } else if low.contains("personal") || low.contains("03.") {
        Color32::from_rgb(0x34, 0xC7, 0x59) // Green
    } else if low.contains("thundersoft") || low.contains("01.") {
        Color32::from_rgb(0x00, 0x7A, 0xFF) // Blue
    } else if low.contains("yonlab") || low.contains("02.") {
        Color32::from_rgb(0xAF, 0x52, 0xDE) // Purple
    } else {
        const PALETTE: [Color32; 7] = [
            Color32::from_rgb(0x00, 0x7A, 0xFF),
            Color32::from_rgb(0xAF, 0x52, 0xDE),
            Color32::from_rgb(0x34, 0xC7, 0x59),
            Color32::from_rgb(0xFF, 0x95, 0x00),
            Color32::from_rgb(0xFF, 0xCC, 0x00),
            Color32::from_rgb(0xFF, 0x3B, 0x30),
            Color32::from_rgb(0x8E, 0x8E, 0x93),
        ];
        PALETTE[idx % PALETTE.len()]
    }
}

fn sidebar_row(
    ui: &mut egui::Ui,
    icon: SidebarIconKind,
    label: &str,
    count: Option<usize>,
    active: bool,
) -> egui::Response {
    let desired = Vec2::new(ui.available_width(), 28.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let painter = ui.painter().with_clip_rect(rect);

    if active {
        painter.rect_filled(
            rect,
            CornerRadius::same(10),
            Color32::from_rgb(0xE6, 0xE6, 0xEB),
        );
    } else if resp.hovered() {
        painter.rect_filled(
            rect,
            CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(0, 0, 0, 9),
        );
    }

    draw_sidebar_icon(
        &painter,
        Pos2::new(rect.left() + 15.0, rect.center().y),
        icon,
        COL_SIDEBAR_ICON,
    );

    let max_chars = if count.is_some() { 14 } else { 18 };
    painter.text(
        Pos2::new(rect.left() + 30.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        truncate_chars(label, max_chars),
        egui::FontId::proportional(12.5),
        COL_TEXT_PRIMARY,
    );

    if let Some(c) = count {
        painter.text(
            Pos2::new(rect.right() - 8.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            c.to_string(),
            egui::FontId::proportional(10.5),
            COL_TEXT_MUTED,
        );
    }
    resp
}

fn sidebar_tag_row(
    ui: &mut egui::Ui,
    dot_color: Color32,
    label: &str,
    count: Option<usize>,
    active: bool,
) -> egui::Response {
    let desired = Vec2::new(ui.available_width(), 27.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let painter = ui.painter().with_clip_rect(rect);

    if active {
        painter.rect_filled(
            rect,
            CornerRadius::same(10),
            Color32::from_rgb(0xE6, 0xE6, 0xEB),
        );
    } else if resp.hovered() {
        painter.rect_filled(
            rect,
            CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(0, 0, 0, 9),
        );
    }

    // Authentic macOS Finder colored circular tag dot
    painter.circle_filled(Pos2::new(rect.left() + 15.0, rect.center().y), 5.0, dot_color);

    let max_chars = if count.is_some() { 17 } else { 20 };
    painter.text(
        Pos2::new(rect.left() + 30.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        truncate_chars(label, max_chars),
        egui::FontId::proportional(12.5),
        COL_TEXT_PRIMARY,
    );

    if let Some(c) = count {
        painter.text(
            Pos2::new(rect.right() - 8.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            c.to_string(),
            egui::FontId::proportional(10.5),
            COL_TEXT_MUTED,
        );
    }
    resp
}

fn glass_pill_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(Color32::from_rgb(0xFB, 0xFB, 0xFD))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xE6, 0xE6, 0xEC)))
        .corner_radius(CornerRadius::same(16))
        .shadow(egui::epaint::Shadow {
            offset: [0, 1],
            blur: 6,
            spread: 0,
            color: Color32::from_black_alpha(12),
        })
}

fn nav_pill_capsule(ui: &mut egui::Ui, can_back: bool, can_fwd: bool) -> (bool, bool) {
    let mut go_back = false;
    let mut go_fwd = false;
    ui.allocate_ui_with_layout(
        Vec2::new(66.0, 32.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            glass_pill_frame()
                .inner_margin(egui::Margin::symmetric(4, 2))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let (r1, resp1) = ui.allocate_exact_size(
                            Vec2::new(28.0, 26.0),
                            if can_back {
                                egui::Sense::click()
                            } else {
                                egui::Sense::hover()
                            },
                        );
                        if can_back && resp1.hovered() {
                            ui.painter().rect_filled(
                                r1,
                                CornerRadius::same(12),
                                Color32::from_rgba_unmultiplied(0, 0, 0, 12),
                            );
                        }
                        draw_toolbar_icon(
                            ui.painter(),
                            r1.center(),
                            ToolbarIconKind::ChevronLeft,
                            if can_back {
                                COL_TEXT_PRIMARY
                            } else {
                                Color32::from_rgb(0xC7, 0xC7, 0xCC)
                            },
                        );
                        if resp1.on_hover_text("Back").clicked() {
                            go_back = true;
                        }

                        let (r2, resp2) = ui.allocate_exact_size(
                            Vec2::new(28.0, 26.0),
                            if can_fwd {
                                egui::Sense::click()
                            } else {
                                egui::Sense::hover()
                            },
                        );
                        if can_fwd && resp2.hovered() {
                            ui.painter().rect_filled(
                                r2,
                                CornerRadius::same(12),
                                Color32::from_rgba_unmultiplied(0, 0, 0, 12),
                            );
                        }
                        draw_toolbar_icon(
                            ui.painter(),
                            r2.center(),
                            ToolbarIconKind::ChevronRight,
                            if can_fwd {
                                COL_TEXT_PRIMARY
                            } else {
                                Color32::from_rgb(0xC7, 0xC7, 0xCC)
                            },
                        );
                        if resp2.on_hover_text("Forward").clicked() {
                            go_fwd = true;
                        }
                    });
                });
        },
    );
    (go_back, go_fwd)
}

fn floating_circle_icon_btn(
    ui: &mut egui::Ui,
    icon: ToolbarIconKind,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(32.0, 32.0), egui::Sense::click());
    let bg = if resp.hovered() {
        Color32::from_rgb(0xF2, 0xF2, 0xF7)
    } else {
        Color32::from_rgb(0xFB, 0xFB, 0xFD)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(16), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(16),
        Stroke::new(1.0_f32, Color32::from_rgb(0xE6, 0xE6, 0xEC)),
        egui::StrokeKind::Inside,
    );
    draw_toolbar_icon(ui.painter(), rect.center(), icon, COL_SIDEBAR_ICON);
    resp.on_hover_text(tooltip)
}

fn view_mode_segmented_control(ui: &mut egui::Ui, mode: &mut ViewMode, t: &Text) {
    ui.allocate_ui_with_layout(
        Vec2::new(102.0, 32.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            glass_pill_frame()
                .inner_margin(egui::Margin::symmetric(4, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (m, icon, tip) in [
                            (ViewMode::Icons, ToolbarIconKind::ViewIcons, t.view_icons()),
                            (ViewMode::List, ToolbarIconKind::ViewList, t.view_list()),
                            (
                                ViewMode::Columns,
                                ToolbarIconKind::ViewColumns,
                                t.view_columns(),
                            ),
                        ] {
                            let active = *mode == m;
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(30.0, 24.0), egui::Sense::click());
                            if active {
                                ui.painter().rect_filled(
                                    rect,
                                    CornerRadius::same(12),
                                    Color32::from_rgb(0xE8, 0xE8, 0xEE),
                                );
                            } else if resp.hovered() {
                                ui.painter().rect_filled(
                                    rect,
                                    CornerRadius::same(12),
                                    Color32::from_rgba_unmultiplied(0, 0, 0, 10),
                                );
                            }
                            let col = if active {
                                COL_TEXT_PRIMARY
                            } else {
                                COL_TEXT_SECONDARY
                            };
                            draw_toolbar_icon(ui.painter(), rect.center(), icon, col);
                            if resp.on_hover_text(tip).clicked() {
                                *mode = m;
                            }
                        }
                    });
                });
        },
    );
}

fn rag_search_circle_or_pill(
    ui: &mut egui::Ui,
    current_query: &str,
    placeholder: &str,
) -> egui::Response {
    if current_query.trim().is_empty() {
        // Authentic macOS Tahoe Finder circular floating search icon button (⌘K opens RAG popover)
        floating_circle_icon_btn(ui, ToolbarIconKind::Search, placeholder)
    } else {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(160.0, 32.0), egui::Sense::click());
        let painter = ui.painter().with_clip_rect(rect);
        let bg = if resp.hovered() {
            Color32::from_rgb(0xF2, 0xF2, 0xF7)
        } else {
            Color32::from_rgb(0xFB, 0xFB, 0xFD)
        };
        painter.rect_filled(rect, CornerRadius::same(16), bg);
        painter.rect_stroke(
            rect,
            CornerRadius::same(16),
            Stroke::new(1.0_f32, Color32::from_rgb(0xE6, 0xE6, 0xEC)),
            egui::StrokeKind::Inside,
        );
        draw_toolbar_icon(
            &painter,
            Pos2::new(rect.left() + 16.0, rect.center().y),
            ToolbarIconKind::Search,
            COL_SIDEBAR_ICON,
        );
        painter.text(
            Pos2::new(rect.left() + 28.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            truncate_chars(current_query, 14),
            egui::FontId::proportional(12.0),
            COL_TEXT_PRIMARY,
        );
        resp.on_hover_text(placeholder)
    }
}

fn finder_column_row(
    ui: &mut egui::Ui,
    entry: &FsEntry,
    selected: bool,
    focused_column: bool,
) -> egui::Response {
    let desired = Vec2::new(ui.available_width(), 24.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let painter = ui.painter().with_clip_rect(rect);

    let active_blue = selected && focused_column;
    if active_blue {
        painter.rect_filled(rect, CornerRadius::same(6), COL_SELECTION);
    } else if selected {
        painter.rect_filled(
            rect,
            CornerRadius::same(6),
            Color32::from_rgb(0xEB, 0xEB, 0xF0),
        );
    } else if resp.hovered() {
        painter.rect_filled(
            rect,
            CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(0, 0, 0, 8),
        );
    }

    let icon_rect = if entry.is_dir {
        Rect::from_center_size(
            Pos2::new(rect.left() + 14.0, rect.center().y),
            Vec2::new(16.0, 13.0),
        )
    } else {
        Rect::from_center_size(
            Pos2::new(rect.left() + 14.0, rect.center().y),
            Vec2::new(13.0, 15.0),
        )
    };
    if entry.is_dir {
        draw_macos_folder(&painter, icon_rect, entry.is_git_project, entry.is_virtual_dir);
    } else {
        draw_macos_file(&painter, icon_rect, &entry.extension);
    }

    let text_col = if active_blue {
        Color32::WHITE
    } else {
        COL_TEXT_PRIMARY
    };
    painter.text(
        Pos2::new(rect.left() + 27.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        middle_ellipsis(&entry.name, 22),
        egui::FontId::proportional(12.5),
        text_col,
    );

    if entry.is_dir {
        draw_toolbar_icon(
            &painter,
            Pos2::new(rect.right() - 8.0, rect.center().y),
            ToolbarIconKind::SmallChevronRight,
            if active_blue {
                Color32::WHITE
            } else {
                Color32::from_rgb(0xB8, 0xB8, 0xC0)
            },
        );
    }
    resp
}

fn middle_ellipsis(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        return s.to_string();
    }
    if max_chars <= 5 {
        return truncate_chars(s, max_chars);
    }
    let keep_left = (max_chars - 1) * 55 / 100;
    let keep_right = max_chars - 1 - keep_left;
    let left: String = chars[..keep_left].iter().collect();
    let right: String = chars[chars.len() - keep_right..].iter().collect();
    format!("{left}…{right}")
}

fn inspector_kv(ui: &mut egui::Ui, key: &str, val: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).size(11.0).color(COL_TEXT_MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(truncate_chars(val, 26))
                    .size(11.0)
                    .color(COL_TEXT_PRIMARY),
            );
        });
    });
}

fn white_card(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(Color32::WHITE)
        .stroke(Stroke::new(1.0_f32, COL_HAIRLINE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(16))
        .show(ui, add_contents);
}

fn primary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(Color32::WHITE).size(12.0))
            .fill(COL_ACCENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(7)),
    )
}

fn secondary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(COL_TEXT_PRIMARY).size(12.0))
            .fill(Color32::WHITE)
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xD5, 0xD5, 0xDC)))
            .corner_radius(CornerRadius::same(7)),
    )
}

fn secondary_small_btn(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(COL_TEXT_PRIMARY).size(11.0))
            .fill(Color32::WHITE)
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xD5, 0xD5, 0xDC)))
            .corner_radius(CornerRadius::same(5)),
    )
}

fn stat_card(ui: &mut egui::Ui, label: &str, value: &str, val_color: Color32) {
    egui::Frame::NONE
        .fill(COL_ROW_ALT)
        .stroke(Stroke::new(1.0_f32, COL_HAIRLINE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_min_width(136.0);
            ui.label(RichText::new(label).size(11.0).color(COL_TEXT_MUTED));
            ui.label(RichText::new(value).size(18.0).strong().color(val_color));
        });
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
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
