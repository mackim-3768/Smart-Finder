mod appkit_helpers;

use crate::audit::{audit_counts, list_physical_dir};
use crate::bg_indexer::BackgroundCoordinator;
use crate::config::{AppLanguage, CategoryRule, ClusterGranularity, TidySettings};
use crate::db::ProfileDatabase;
use crate::i18n::Text;
use crate::models::{
    CountAuditResponse, EvolutionRunResult, FsEntry, RagResponse, RootAuditStatus,
    VirtualTreeSnapshot,
};
use crate::rag::rag_query;
use crate::safety::is_executable_file;
use crate::virtual_tree::{list_virtual_folder, load_or_build_virtual_tree, rename_virtual_folder};
use appkit_helpers::{
    format_bytes, format_finder_date, macos_entry_icon, make_icon_view, make_label,
    make_right_label, ns_string, sf_symbol, tag_dot_image,
};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSApp, NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate,
    NSAutoresizingMaskOptions, NSBackingStoreType, NSBezelStyle, NSBitmapImageFileType, NSBox,
    NSBoxType, NSButton, NSColor, NSControlStateValueOff, NSControlStateValueOn,
    NSControlTextEditingDelegate, NSEventModifierFlags, NSFont, NSImage, NSMenu, NSMenuItem,
    NSMenuToolbarItem, NSModalResponseOK, NSOpenPanel, NSPasteboard, NSPasteboardTypeString,
    NSPopover, NSPopoverBehavior, NSScrollView, NSSearchField, NSSearchFieldDelegate,
    NSSearchToolbarItem, NSSegmentSwitchTracking, NSSegmentedControl, NSSlider,
    NSSplitViewController, NSSplitViewItem, NSTabView, NSTabViewItem, NSTableCellView,
    NSTableColumn, NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTableViewStyle,
    NSTextAlignment, NSTextField, NSTextFieldDelegate, NSToolbar, NSToolbarDelegate,
    NSToolbarDisplayMode, NSToolbarFlexibleSpaceItemIdentifier, NSToolbarItem,
    NSToolbarItemIdentifier, NSToolbarSidebarTrackingSeparatorItemIdentifier, NSView,
    NSViewController, NSWindow, NSWindowStyleMask, NSWindowTitleVisibility, NSWindowToolbarStyle,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSData, NSDictionary, NSIndexSet, NSInteger, NSNotification,
    NSObject, NSObjectProtocol, NSRect, NSRectEdge, NSSize, NSString, NSTimer, NSUserDefaults,
};
use std::cell::RefCell;
use std::path::Path;
use std::process::Command;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};
use std::thread;

const TAG_SIDEBAR: isize = 100;
const TAG_LIST: isize = 200;
const TAG_COL_BASE: isize = 300;
const TAG_BLUEPRINT: isize = 400;
const TAG_AUDIT: isize = 500;
const TAG_TAXONOMY: isize = 600;
const TAG_RAG_RESULTS: isize = 700;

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

#[derive(Debug, Clone)]
enum SidebarEntry {
    GroupHeader(String),
    AllAiFolders,
    StructureTable,
    Location {
        label: String,
        symbol: &'static str,
        path: String,
    },
    AiProject {
        name: String,
        full_path: String,
        idx: usize,
    },
    Settings,
}

struct ColumnData {
    entries: Vec<FsEntry>,
    selected_path: Option<String>,
}

struct AppState {
    profile: String,
    settings: TidySettings,
    draft: TidySettings,
    screen: Screen,
    view_mode: ViewMode,
    show_hidden: bool,

    virtual_tree: VirtualTreeSnapshot,
    evolution_runs: Vec<EvolutionRunResult>,
    coordinator: BackgroundCoordinator,

    sidebar_rows: Vec<SidebarEntry>,
    current_path: String,
    columns: Vec<ColumnData>,
    selected_entry: Option<FsEntry>,
    dir_error: Option<String>,
    nav_history: Vec<String>,
    nav_idx: usize,

    // Async RAG
    rag_query_text: String,
    rag_result: Option<RagResponse>,
    rag_loading: Arc<Mutex<bool>>,
    rag_pending: Arc<Mutex<Option<RagResponse>>>,

    // Async Audit
    audit_report: Option<CountAuditResponse>,
    audit_loading: Arc<Mutex<bool>>,
    audit_pending: Arc<Mutex<Option<CountAuditResponse>>>,

    // Retained AppKit UI references (main thread only)
    window: Option<Retained<NSWindow>>,
    split_vc: Option<Retained<NSSplitViewController>>,
    toolbar: Option<Retained<NSToolbar>>,
    sidebar_table: Option<Retained<NSTableView>>,
    content_container: Option<Retained<NSView>>,
    nav_control: Option<Retained<NSSegmentedControl>>,
    view_menu_item: Option<Retained<NSMenuToolbarItem>>,
    search_item: Option<Retained<NSSearchToolbarItem>>,
    rag_popover: Option<Retained<NSPopover>>,
    rag_answer_label: Option<Retained<NSTextField>>,
    rag_table: Option<Retained<NSTableView>>,

    // Live references to active content views
    list_table: Option<Retained<NSTableView>>,
    col_tables: Vec<Retained<NSTableView>>,
    blueprint_table: Option<Retained<NSTableView>>,
    audit_table: Option<Retained<NSTableView>>,
    taxonomy_table: Option<Retained<NSTableView>>,
    audit_summary_label: Option<Retained<NSTextField>>,
    rename_input: Option<Retained<NSTextField>>,
    new_cat_folder_input: Option<Retained<NSTextField>>,
    new_cat_kw_input: Option<Retained<NSTextField>>,
    ollama_url_input: Option<Retained<NSTextField>>,
    ollama_model_input: Option<Retained<NSTextField>>,
    max_files_val_label: Option<Retained<NSTextField>>,
    threshold_val_label: Option<Retained<NSTextField>>,
    evo_val_label: Option<Retained<NSTextField>>,
    poll_timer: Option<Retained<NSTimer>>,
    suppress_sidebar_select: bool,
}

impl AppState {
    fn new() -> Self {
        let profile = "work".to_string();
        let db = ProfileDatabase::new(&profile);
        let settings = db.load_settings();
        let draft = settings.clone();
        let virtual_tree = load_or_build_virtual_tree(&settings, &db);
        let evolution_runs = db.list_evolution_runs(15);

        let coordinator = BackgroundCoordinator::new();

        let initial_path = "__VIRTUAL__:".to_string();

        let mut st = Self {
            profile,
            settings,
            draft,
            screen: Screen::Finder,
            view_mode: ViewMode::List,
            show_hidden: false,
            virtual_tree,
            evolution_runs,
            coordinator,
            sidebar_rows: Vec::new(),
            current_path: initial_path.clone(),
            columns: Vec::new(),
            selected_entry: None,
            dir_error: None,
            nav_history: vec![initial_path.clone()],
            nav_idx: 0,
            rag_query_text: String::new(),
            rag_result: None,
            rag_loading: Arc::new(Mutex::new(false)),
            rag_pending: Arc::new(Mutex::new(None)),
            audit_report: None,
            audit_loading: Arc::new(Mutex::new(false)),
            audit_pending: Arc::new(Mutex::new(None)),
            window: None,
            split_vc: None,
            toolbar: None,
            sidebar_table: None,
            content_container: None,
            nav_control: None,
            view_menu_item: None,
            search_item: None,
            rag_popover: None,
            rag_answer_label: None,
            rag_table: None,
            list_table: None,
            col_tables: Vec::new(),
            blueprint_table: None,
            audit_table: None,
            taxonomy_table: None,
            audit_summary_label: None,
            rename_input: None,
            new_cat_folder_input: None,
            new_cat_kw_input: None,
            ollama_url_input: None,
            ollama_model_input: None,
            max_files_val_label: None,
            threshold_val_label: None,
            evo_val_label: None,
            poll_timer: None,
            suppress_sidebar_select: false,
        };
        st.rebuild_sidebar_model();
        st.load_root_path(&initial_path, false);
        st
    }

    fn rebuild_sidebar_model(&mut self) {
        let t = Text::new(self.settings.language);
        let home = dirs::home_dir().unwrap_or_else(|| "/".into());
        let mut rows = Vec::new();

        rows.push(SidebarEntry::GroupHeader(t.ai_folders().to_string()));
        rows.push(SidebarEntry::AllAiFolders);
        rows.push(SidebarEntry::StructureTable);

        rows.push(SidebarEntry::GroupHeader(t.locations().to_string()));
        rows.push(SidebarEntry::Location {
            label: t.fav_home().to_string(),
            symbol: "house",
            path: home.to_string_lossy().to_string(),
        });
        rows.push(SidebarEntry::Location {
            label: t.fav_desktop().to_string(),
            symbol: "macwindow",
            path: home.join("Desktop").to_string_lossy().to_string(),
        });
        rows.push(SidebarEntry::Location {
            label: t.fav_downloads().to_string(),
            symbol: "arrow.down.circle",
            path: home.join("Downloads").to_string_lossy().to_string(),
        });
        rows.push(SidebarEntry::Location {
            label: t.fav_documents().to_string(),
            symbol: "doc",
            path: home.join("Documents").to_string_lossy().to_string(),
        });

        if !self.virtual_tree.tree_nodes.is_empty() {
            rows.push(SidebarEntry::GroupHeader(
                if self.settings.language == AppLanguage::Ko {
                    "태그 · AI 프로젝트".into()
                } else {
                    "Tags · AI Projects".into()
                },
            ));
            for (idx, n) in self.virtual_tree.tree_nodes.iter().take(10).enumerate() {
                rows.push(SidebarEntry::AiProject {
                    name: n.name.clone(),
                    full_path: n.full_path.clone(),
                    idx,
                });
            }
        }

        rows.push(SidebarEntry::GroupHeader(
            if self.settings.language == AppLanguage::Ko {
                "환경설정".into()
            } else {
                "Preferences".into()
            },
        ));
        rows.push(SidebarEntry::Settings);
        self.sidebar_rows = rows;
    }

    fn fetch_entries(&self, path: &str) -> Result<Vec<FsEntry>, String> {
        if let Some(vf) = path.strip_prefix("__VIRTUAL__:") {
            Ok(list_virtual_folder(&self.virtual_tree, vf))
        } else {
            let mut items = list_physical_dir(Path::new(path), self.show_hidden)?;
            // In Downloads, default sort newest modified first just like macOS Finder Downloads!
            if path.ends_with("/Downloads") {
                items.sort_by(|a, b| b.modified_at.cmp(&a.modified_at));
            }
            Ok(items)
        }
    }

    fn load_root_path(&mut self, path: &str, push_history: bool) {
        self.current_path = path.to_string();
        self.selected_entry = None;
        match self.fetch_entries(path) {
            Ok(entries) => {
                self.dir_error = None;
                self.columns = vec![ColumnData {
                    entries,
                    selected_path: None,
                }];
            }
            Err(err) => {
                self.dir_error = Some(err);
                self.columns = vec![ColumnData {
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

    fn current_title(&self) -> String {
        let t = Text::new(self.settings.language);
        match self.screen {
            Screen::Blueprint => t.structure_table().to_string(),
            Screen::Settings => t.settings_title().to_string(),
            Screen::Finder => {
                if let Some(vf) = self.current_path.strip_prefix("__VIRTUAL__:") {
                    if vf.is_empty() {
                        t.all_ai_folders().to_string()
                    } else {
                        vf.rsplit('/').next().unwrap_or(vf).to_string()
                    }
                } else {
                    let home = dirs::home_dir()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if self.current_path == format!("{home}/Downloads") {
                        t.fav_downloads().to_string()
                    } else if self.current_path == format!("{home}/Desktop") {
                        t.fav_desktop().to_string()
                    } else if self.current_path == format!("{home}/Documents") {
                        t.fav_documents().to_string()
                    } else {
                        Path::new(&self.current_path)
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| self.current_path.clone())
                    }
                }
            }
        }
    }
}

pub struct ControllerIvars {
    state: RefCell<AppState>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ControllerIvars]
    pub struct SmartFinderController;

    unsafe impl NSObjectProtocol for SmartFinderController {}

    unsafe impl NSApplicationDelegate for SmartFinderController {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn application_did_finish_launching(&self, _notification: &NSNotification) {
            self.setup_app_icon_and_menus();
            self.build_main_window();

            // Optional CLI snapshot verification mode: --snapshot <out.png> [--dir <path>] [--view list|columns|icons|blueprint|settings]
            let args: Vec<String> = std::env::args().collect();
            if let Some(pos) = args.iter().position(|a| a == "--snapshot") {
                if let Some(out_path) = args.get(pos + 1).cloned() {
                    if let Some(dpos) = args.iter().position(|a| a == "--dir") {
                        if let Some(d) = args.get(dpos + 1) {
                            self.ivars().state.borrow_mut().load_root_path(d, false);
                        }
                    }
                    if let Some(vpos) = args.iter().position(|a| a == "--view") {
                        if let Some(v) = args.get(vpos + 1) {
                            let mut st = self.ivars().state.borrow_mut();
                            match v.as_str() {
                                "columns" => {
                                    st.screen = Screen::Finder;
                                    st.view_mode = ViewMode::Columns;
                                }
                                "icons" => {
                                    st.screen = Screen::Finder;
                                    st.view_mode = ViewMode::Icons;
                                }
                                "blueprint" => {
                                    st.screen = Screen::Blueprint;
                                }
                                "settings" => {
                                    st.screen = Screen::Settings;
                                }
                                _ => {
                                    st.screen = Screen::Finder;
                                    st.view_mode = ViewMode::List;
                                }
                            }
                        }
                    }
                    self.refresh_window_chrome();
                    self.sync_sidebar_selection();
                    self.rebuild_content_view();
                    let ctrl_ptr = self as *const Self as usize;
                    let block = RcBlock::new(move |_t: NonNull<NSTimer>| {
                        let ctrl = unsafe { &*(ctrl_ptr as *const SmartFinderController) };
                        ctrl.capture_window_snapshot(&out_path);
                        let mtm = MainThreadMarker::from(ctrl);
                        NSApp(mtm).terminate(None);
                    });
                    let timer = unsafe {
                        NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.6, false, &block)
                    };
                    self.ivars().state.borrow_mut().poll_timer = Some(timer);
                    return;
                }
            }

            self.start_poll_timer();
            // Start background sync AFTER the native main window is visible so TCC never blocks window creation
            let st = self.ivars().state.borrow();
            if st.settings.auto_sync_enabled {
                st.coordinator
                    .trigger_sync(st.profile.clone(), "hybrid".into(), Vec::new());
                st.coordinator.start_periodic_loop(st.profile.clone());
            }
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn application_should_terminate_after_last_window_closed(
            &self,
            _sender: &NSApplication,
        ) -> bool {
            true
        }
    }

    unsafe impl NSToolbarDelegate for SmartFinderController {
        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn toolbar_default_item_identifiers(
            &self,
            _toolbar: &NSToolbar,
        ) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            self.default_toolbar_identifiers()
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn toolbar_allowed_item_identifiers(
            &self,
            _toolbar: &NSToolbar,
        ) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            self.default_toolbar_identifiers()
        }

        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn toolbar_item_for_identifier(
            &self,
            _toolbar: &NSToolbar,
            item_identifier: &NSToolbarItemIdentifier,
            _flag: bool,
        ) -> Option<Retained<NSToolbarItem>> {
            let mtm = MainThreadMarker::from(self);
            let id_str = item_identifier.to_string();
            match id_str.as_str() {
                "sf.nav" => {
                    let item = NSToolbarItem::initWithItemIdentifier(
                        NSToolbarItem::alloc(mtm),
                        item_identifier,
                    );
                    item.setNavigational(true);
                    let img_l = sf_symbol("chevron.left").unwrap();
                    let img_r = sf_symbol("chevron.right").unwrap();
                    let imgs = NSArray::from_retained_slice(&[img_l, img_r]);
                    let seg = unsafe {
                        NSSegmentedControl::segmentedControlWithImages_trackingMode_target_action(
                            &imgs,
                            NSSegmentSwitchTracking::Momentary,
                            Some(self),
                            Some(sel!(onNavClick:)),
                            mtm,
                        )
                    };
                    seg.setWidth_forSegment(28.0, 0);
                    seg.setWidth_forSegment(28.0, 1);
                    item.setView(Some(&seg));
                    item.setLabel(&ns_string("Back / Forward"));
                    self.ivars().state.borrow_mut().nav_control = Some(seg);
                    Some(item)
                }
                "sf.view" => {
                    let item = NSMenuToolbarItem::initWithItemIdentifier(
                        NSMenuToolbarItem::alloc(mtm),
                        item_identifier,
                    );
                    let menu = self.build_view_mode_menu(mtm);
                    item.setMenu(&menu);
                    item.setShowsIndicator(true);
                    let cur_mode = self.ivars().state.borrow().view_mode;
                    let sym = match cur_mode {
                        ViewMode::Icons => "square.grid.2x2",
                        ViewMode::List => "list.bullet",
                        ViewMode::Columns => "rectangle.split.3x1",
                    };
                    if let Some(img) = sf_symbol(sym) {
                        item.setImage(Some(&img));
                    }
                    item.setLabel(&ns_string("View"));
                    let as_base: Retained<NSToolbarItem> = item.clone().into_super();
                    self.ivars().state.borrow_mut().view_menu_item = Some(item);
                    Some(as_base)
                }
                "sf.actions" => {
                    let item = NSMenuToolbarItem::initWithItemIdentifier(
                        NSMenuToolbarItem::alloc(mtm),
                        item_identifier,
                    );
                    let menu = self.build_actions_menu(mtm);
                    item.setMenu(&menu);
                    item.setShowsIndicator(false);
                    if let Some(img) = sf_symbol("ellipsis") {
                        item.setImage(Some(&img));
                    }
                    item.setLabel(&ns_string("Actions"));
                    Some(item.into_super())
                }
                "sf.search" => {
                    let item = NSSearchToolbarItem::initWithItemIdentifier(
                        NSSearchToolbarItem::alloc(mtm),
                        item_identifier,
                    );
                    let sf = item.searchField();
                    let t = Text::new(self.ivars().state.borrow().settings.language);
                    sf.setPlaceholderString(Some(&ns_string(t.rag_placeholder())));
                    unsafe {
                        sf.setTarget(Some(self));
                        sf.setAction(Some(sel!(onSearchSubmit:)));
                        sf.setDelegate(Some(ProtocolObject::from_ref(self)));
                    }
                    sf.setSendsWholeSearchString(true);
                    item.setPreferredWidthForSearchField(240.0);
                    let as_base: Retained<NSToolbarItem> = item.clone().into_super();
                    self.ivars().state.borrow_mut().search_item = Some(item);
                    Some(as_base)
                }
                _ => None,
            }
        }
    }

    unsafe impl NSControlTextEditingDelegate for SmartFinderController {}
    unsafe impl NSTextFieldDelegate for SmartFinderController {}
    unsafe impl NSSearchFieldDelegate for SmartFinderController {}

    unsafe impl NSTableViewDataSource for SmartFinderController {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, table_view: &NSTableView) -> NSInteger {
            let st = self.ivars().state.borrow();
            let tag = table_view.tag();
            match tag {
                TAG_SIDEBAR => st.sidebar_rows.len() as NSInteger,
                TAG_LIST => st
                    .columns
                    .first()
                    .map(|c| c.entries.len())
                    .unwrap_or(0) as NSInteger,
                TAG_BLUEPRINT => st.virtual_tree.structure_table.len() as NSInteger,
                TAG_AUDIT => st
                    .audit_report
                    .as_ref()
                    .map(|r| r.roots.len())
                    .unwrap_or(0) as NSInteger,
                TAG_TAXONOMY => st.draft.categories.len() as NSInteger,
                TAG_RAG_RESULTS => st
                    .rag_result
                    .as_ref()
                    .map(|r| r.citations.len())
                    .unwrap_or(0) as NSInteger,
                t if t >= TAG_COL_BASE && t < TAG_COL_BASE + 20 => {
                    let idx = (t - TAG_COL_BASE) as usize;
                    st.columns
                        .get(idx)
                        .map(|c| c.entries.len())
                        .unwrap_or(0) as NSInteger
                }
                _ => 0,
            }
        }
    }

    unsafe impl NSTableViewDelegate for SmartFinderController {
        #[unsafe(method(tableView:isGroupRow:))]
        fn is_group_row(&self, table_view: &NSTableView, row: NSInteger) -> bool {
            if table_view.tag() == TAG_SIDEBAR {
                let st = self.ivars().state.borrow();
                matches!(st.sidebar_rows.get(row as usize), Some(SidebarEntry::GroupHeader(_)))
            } else {
                false
            }
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn should_select_row(&self, table_view: &NSTableView, row: NSInteger) -> bool {
            if table_view.tag() == TAG_SIDEBAR {
                let st = self.ivars().state.borrow();
                !matches!(
                    st.sidebar_rows.get(row as usize),
                    Some(SidebarEntry::GroupHeader(_))
                )
            } else {
                true
            }
        }

        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_column_row(
            &self,
            table_view: &NSTableView,
            table_column: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<NSView>> {
            self.build_cell_view(table_view, table_column, row)
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn table_selection_did_change(&self, notification: &NSNotification) {
            let Some(obj) = notification.object() else {
                return;
            };
            let Ok(tv) = obj.downcast::<NSTableView>() else {
                return;
            };
            let tag = tv.tag();
            let sel = tv.selectedRow();
            if sel < 0 {
                return;
            }
            let r = sel as usize;

            if tag == TAG_SIDEBAR {
                if self.ivars().state.borrow().suppress_sidebar_select {
                    return;
                }
                let entry = self.ivars().state.borrow().sidebar_rows.get(r).cloned();
                if let Some(item) = entry {
                    self.handle_sidebar_click(item);
                }
            } else if tag == TAG_LIST {
                let mut st = self.ivars().state.borrow_mut();
                if let Some(e) = st.columns.first().and_then(|c| c.entries.get(r)).cloned() {
                    st.selected_entry = Some(e);
                }
            } else if tag >= TAG_COL_BASE && tag < TAG_COL_BASE + 20 {
                let col_idx = (tag - TAG_COL_BASE) as usize;
                let clicked_entry = {
                    let mut st = self.ivars().state.borrow_mut();
                    let entry = st
                        .columns
                        .get(col_idx)
                        .and_then(|c| c.entries.get(r))
                        .cloned();
                    if let Some(ref e) = entry {
                        st.columns.truncate(col_idx + 1);
                        if let Some(c) = st.columns.get_mut(col_idx) {
                            c.selected_path = Some(e.path.clone());
                        }
                        st.selected_entry = Some(e.clone());
                        if e.is_dir {
                            if let Ok(sub) = st.fetch_entries(&e.path) {
                                st.columns.push(ColumnData {
                                    entries: sub,
                                    selected_path: None,
                                });
                            }
                        }
                    }
                    entry
                };
                if clicked_entry.is_some() {
                    self.rebuild_content_view();
                }
            }
        }
    }

    impl SmartFinderController {
        #[unsafe(method(onNavClick:))]
        fn on_nav_click(&self, sender: &NSSegmentedControl) {
            let seg = sender.selectedSegment();
            let mut changed = false;
            {
                let mut st = self.ivars().state.borrow_mut();
                if st.screen == Screen::Finder {
                    if seg == 0 && st.nav_idx > 0 {
                        st.nav_idx -= 1;
                        let p = st.nav_history[st.nav_idx].clone();
                        st.load_root_path(&p, false);
                        changed = true;
                    } else if seg == 1 && st.nav_idx + 1 < st.nav_history.len() {
                        st.nav_idx += 1;
                        let p = st.nav_history[st.nav_idx].clone();
                        st.load_root_path(&p, false);
                        changed = true;
                    }
                }
            }
            if changed {
                self.refresh_window_chrome();
                self.rebuild_content_view();
            }
        }

        #[unsafe(method(onSetViewIcons:))]
        fn on_set_view_icons(&self, _sender: &AnyObject) {
            self.set_view_mode(ViewMode::Icons);
        }

        #[unsafe(method(onSetViewList:))]
        fn on_set_view_list(&self, _sender: &AnyObject) {
            self.set_view_mode(ViewMode::List);
        }

        #[unsafe(method(onSetViewColumns:))]
        fn on_set_view_columns(&self, _sender: &AnyObject) {
            self.set_view_mode(ViewMode::Columns);
        }

        #[unsafe(method(onTableDoubleClick:))]
        fn on_table_double_click(&self, sender: &NSTableView) {
            let row = sender.clickedRow();
            if row < 0 {
                return;
            }
            let r = row as usize;
            let tag = sender.tag();
            match tag {
                TAG_LIST => {
                    let entry = self
                        .ivars()
                        .state
                        .borrow()
                        .columns
                        .first()
                        .and_then(|c| c.entries.get(r))
                        .cloned();
                    if let Some(e) = entry {
                        self.open_or_enter_entry(&e);
                    }
                }
                t if t >= TAG_COL_BASE && t < TAG_COL_BASE + 20 => {
                    let col_idx = (t - TAG_COL_BASE) as usize;
                    let entry = self
                        .ivars()
                        .state
                        .borrow()
                        .columns
                        .get(col_idx)
                        .and_then(|c| c.entries.get(r))
                        .cloned();
                    if let Some(e) = entry {
                        self.open_or_enter_entry(&e);
                    }
                }
                TAG_BLUEPRINT => {
                    let vf = self
                        .ivars()
                        .state
                        .borrow()
                        .virtual_tree
                        .structure_table
                        .get(r)
                        .map(|x| x.folder_path.clone());
                    if let Some(folder) = vf {
                        {
                            let mut st = self.ivars().state.borrow_mut();
                            st.screen = Screen::Finder;
                            st.load_root_path(&format!("__VIRTUAL__:{folder}"), true);
                        }
                        self.refresh_window_chrome();
                        self.rebuild_content_view();
                    }
                }
                TAG_RAG_RESULTS => {
                    let cit = self
                        .ivars()
                        .state
                        .borrow()
                        .rag_result
                        .as_ref()
                        .and_then(|res| res.citations.get(r))
                        .cloned();
                    if let Some(c) = cit {
                        let pop_opt = self.ivars().state.borrow().rag_popover.clone();
                        if let Some(pop) = pop_opt {
                            pop.close();
                        }
                        {
                            let mut st = self.ivars().state.borrow_mut();
                            st.screen = Screen::Finder;
                            st.load_root_path(&c.parent_dir, true);
                        }
                        self.refresh_window_chrome();
                        self.rebuild_content_view();
                    }
                }
                _ => {}
            }
        }

        #[unsafe(method(onContextOpen:))]
        fn on_context_open(&self, _sender: &AnyObject) {
            let entry = self.ivars().state.borrow().selected_entry.clone();
            if let Some(e) = entry {
                self.open_or_enter_entry(&e);
            }
        }

        #[unsafe(method(onContextReveal:))]
        fn on_context_reveal(&self, _sender: &AnyObject) {
            let entry = self.ivars().state.borrow().selected_entry.clone();
            if let Some(e) = entry {
                if !e.is_virtual_dir {
                    let _ = Command::new("open").arg("-R").arg(&e.path).spawn();
                }
            }
        }

        #[unsafe(method(onRescan:))]
        fn on_rescan(&self, _sender: &AnyObject) {
            let st = self.ivars().state.borrow();
            st.coordinator
                .trigger_sync(st.profile.clone(), "hybrid".into(), Vec::new());
        }

        #[unsafe(method(onEvolve:))]
        fn on_evolve(&self, _sender: &AnyObject) {
            let st = self.ivars().state.borrow();
            st.coordinator.trigger_evolution_only(st.profile.clone());
        }

        #[unsafe(method(onAddFolder:))]
        fn on_add_folder(&self, _sender: &AnyObject) {
            let mtm = MainThreadMarker::from(self);
            let panel = NSOpenPanel::openPanel(mtm);
            panel.setCanChooseDirectories(true);
            panel.setCanChooseFiles(false);
            panel.setAllowsMultipleSelection(false);
            if panel.runModal() == NSModalResponseOK {
                let urls = panel.URLs();
                if urls.count() > 0 {
                    let url = urls.objectAtIndex(0);
                    if let Some(p) = url.path() {
                        let pstr = p.to_string();
                        let pb = std::path::PathBuf::from(&pstr);
                        let mut st = self.ivars().state.borrow_mut();
                        if !st.draft.watched_source_dirs.contains(&pstr) {
                            st.draft.watched_source_dirs.push(pstr);
                        }
                        st.coordinator
                            .trigger_sync(st.profile.clone(), "hybrid".into(), vec![pb]);
                    }
                }
            }
        }

        #[unsafe(method(onToggleHidden:))]
        fn on_toggle_hidden(&self, _sender: &AnyObject) {
            {
                let mut st = self.ivars().state.borrow_mut();
                st.show_hidden = !st.show_hidden;
                let cur = st.current_path.clone();
                st.load_root_path(&cur, false);
            }
            self.rebuild_content_view();
        }

        #[unsafe(method(onOpenSettings:))]
        fn on_open_settings(&self, _sender: &AnyObject) {
            self.handle_sidebar_click(SidebarEntry::Settings);
        }

        #[unsafe(method(onOpenPrivacy:))]
        fn on_open_privacy(&self, _sender: &AnyObject) {
            let _ = Command::new("open")
                .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders")
                .spawn();
        }

        #[unsafe(method(onFocusSearch:))]
        fn on_focus_search(&self, _sender: &AnyObject) {
            let si_opt = self.ivars().state.borrow().search_item.clone();
            if let Some(si) = si_opt {
                si.beginSearchInteraction();
            }
        }

        #[unsafe(method(onSearchSubmit:))]
        fn on_search_submit(&self, sender: &NSSearchField) {
            let q = sender.stringValue().to_string();
            let trimmed = q.trim().to_string();
            if trimmed.is_empty() {
                return;
            }
            {
                let mut st = self.ivars().state.borrow_mut();
                st.rag_query_text = trimmed.clone();
                let mut loading = st.rag_loading.lock().unwrap();
                if !*loading {
                    *loading = true;
                    let profile = st.profile.clone();
                    let settings = st.settings.clone();
                    let load_arc = Arc::clone(&st.rag_loading);
                    let pend_arc = Arc::clone(&st.rag_pending);
                    thread::spawn(move || {
                        let db = ProfileDatabase::new(&profile);
                        let res = rag_query(&trimmed, &settings, &db, 8, None);
                        *pend_arc.lock().unwrap() = Some(res);
                        *load_arc.lock().unwrap() = false;
                    });
                }
            }
            self.show_rag_popover(sender);
        }

        #[unsafe(method(onCopyMarkdown:))]
        fn on_copy_markdown(&self, _sender: &AnyObject) {
            let md = self.ivars().state.borrow().virtual_tree.tree_markdown.clone();
            let pb = NSPasteboard::generalPasteboard();
            pb.clearContents();
            unsafe {
                pb.setString_forType(&ns_string(&md), NSPasteboardTypeString);
            }
        }

        #[unsafe(method(onRenameFolder:))]
        fn on_rename_folder(&self, _sender: &AnyObject) {
            let (old_folder, new_name) = {
                let st = self.ivars().state.borrow();
                let sel_row = st
                    .blueprint_table
                    .as_ref()
                    .map(|t| t.selectedRow())
                    .unwrap_or(-1);
                let old = if sel_row >= 0 {
                    st.virtual_tree
                        .structure_table
                        .get(sel_row as usize)
                        .map(|r| r.folder_path.clone())
                } else {
                    None
                };
                let new_n = st
                    .rename_input
                    .as_ref()
                    .map(|tf| tf.stringValue().to_string())
                    .unwrap_or_default();
                (old, new_n)
            };
            if let Some(old_f) = old_folder {
                if !new_name.trim().is_empty() {
                    {
                        let mut st = self.ivars().state.borrow_mut();
                        let db = ProfileDatabase::new(&st.profile);
                        st.virtual_tree =
                            rename_virtual_folder(&st.settings, &db, &old_f, new_name.trim());
                        st.rebuild_sidebar_model();
                    }
                    self.reload_sidebar();
                    self.rebuild_content_view();
                }
            }
        }

        #[unsafe(method(onRecheckAudit:))]
        fn on_recheck_audit(&self, _sender: &AnyObject) {
            self.trigger_audit_async();
        }

        #[unsafe(method(onSaveSettings:))]
        fn on_save_settings(&self, _sender: &AnyObject) {
            self.commit_draft_settings(false);
        }

        #[unsafe(method(onSaveResync:))]
        fn on_save_resync(&self, _sender: &AnyObject) {
            self.commit_draft_settings(true);
        }

        #[unsafe(method(onLanguageChanged:))]
        fn on_language_changed(&self, sender: &NSSegmentedControl) {
            let lang = if sender.selectedSegment() == 1 {
                AppLanguage::Ko
            } else {
                AppLanguage::En
            };
            {
                let mut st = self.ivars().state.borrow_mut();
                st.draft.language = lang;
                st.settings.language = lang;
                let db = ProfileDatabase::new(&st.profile);
                let _ = db.save_settings(&st.settings);
                st.rebuild_sidebar_model();
            }
            self.refresh_window_chrome();
            self.reload_sidebar();
            self.rebuild_content_view();
        }

        #[unsafe(method(onGranularityChanged:))]
        fn on_granularity_changed(&self, sender: &NSSegmentedControl) {
            let g = match sender.selectedSegment() {
                0 => ClusterGranularity::Compact,
                2 => ClusterGranularity::Detailed,
                _ => ClusterGranularity::Balanced,
            };
            self.ivars().state.borrow_mut().draft.cluster_granularity = g;
        }

        #[unsafe(method(onMaxFilesSlider:))]
        fn on_max_files_slider(&self, sender: &NSSlider) {
            let val = ((sender.doubleValue() / 500.0).round() as usize * 500).clamp(500, 20_000);
            let mut st = self.ivars().state.borrow_mut();
            st.draft.max_indexed_files = val;
            if let Some(lbl) = &st.max_files_val_label {
                lbl.setStringValue(&ns_string(&format!("{val}")));
            }
        }

        #[unsafe(method(onThresholdSlider:))]
        fn on_threshold_slider(&self, sender: &NSSlider) {
            let val = sender.doubleValue().round() as f32;
            let mut st = self.ivars().state.borrow_mut();
            st.draft.auto_threshold = val;
            if let Some(lbl) = &st.threshold_val_label {
                lbl.setStringValue(&ns_string(&format!("{val:.0}")));
            }
        }

        #[unsafe(method(onEvoIntervalSlider:))]
        fn on_evo_interval_slider(&self, sender: &NSSlider) {
            let val = sender.doubleValue().round() as u32;
            let mut st = self.ivars().state.borrow_mut();
            st.draft.evolution_interval_minutes = val;
            if let Some(lbl) = &st.evo_val_label {
                lbl.setStringValue(&ns_string(&format!("{val} min")));
            }
        }

        #[unsafe(method(onToggleCheck:))]
        fn on_toggle_check(&self, sender: &NSButton) {
            let on = sender.state() == NSControlStateValueOn;
            let mut st = self.ivars().state.borrow_mut();
            match sender.tag() {
                1 => st.draft.group_git_projects = on,
                2 => st.draft.safety.exclude_sensitive_content = on,
                3 => st.draft.safety.protect_git_repos = on,
                4 => st.draft.safety.protect_sync_folders = on,
                5 => st.draft.safety.allow_external_api = on,
                _ => {}
            }
        }

        #[unsafe(method(onAddCategory:))]
        fn on_add_category(&self, _sender: &AnyObject) {
            let mut added = false;
            {
                let mut st = self.ivars().state.borrow_mut();
                let folder = st
                    .new_cat_folder_input
                    .as_ref()
                    .map(|t| t.stringValue().to_string())
                    .unwrap_or_default();
                let kws = st
                    .new_cat_kw_input
                    .as_ref()
                    .map(|t| t.stringValue().to_string())
                    .unwrap_or_default();
                if !folder.trim().is_empty() {
                    st.draft.categories.push(CategoryRule {
                        folder: folder.trim().to_string(),
                        description: String::new(),
                        keywords: kws
                            .split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect(),
                        extensions: Vec::new(),
                    });
                    if let Some(tf) = &st.new_cat_folder_input {
                        tf.setStringValue(&ns_string(""));
                    }
                    if let Some(tf) = &st.new_cat_kw_input {
                        tf.setStringValue(&ns_string(""));
                    }
                    added = true;
                }
            }
            if added {
                let tbl_opt = self.ivars().state.borrow().taxonomy_table.clone();
                if let Some(tbl) = tbl_opt {
                    tbl.reloadData();
                }
            }
        }

        #[unsafe(method(onRemoveCategory:))]
        fn on_remove_category(&self, _sender: &AnyObject) {
            let mut removed = false;
            {
                let mut st = self.ivars().state.borrow_mut();
                if let Some(tbl) = &st.taxonomy_table {
                    let r = tbl.selectedRow();
                    if r >= 0 && (r as usize) < st.draft.categories.len() {
                        st.draft.categories.remove(r as usize);
                        removed = true;
                    }
                }
            }
            if removed {
                let tbl_opt = self.ivars().state.borrow().taxonomy_table.clone();
                if let Some(tbl) = tbl_opt {
                    tbl.reloadData();
                }
            }
        }

        #[unsafe(method(onIconItemClick:))]
        fn on_icon_item_click(&self, sender: &NSButton) {
            let idx = sender.tag() as usize;
            let entry = self
                .ivars()
                .state
                .borrow()
                .columns
                .first()
                .and_then(|c| c.entries.get(idx))
                .cloned();
            if let Some(e) = entry {
                self.open_or_enter_entry(&e);
            }
        }
    }
);

impl SmartFinderController {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(ControllerIvars {
            state: RefCell::new(AppState::new()),
        });
        unsafe { msg_send![super(this), init] }
    }

    fn default_toolbar_identifiers(&self) -> Retained<NSArray<NSToolbarItemIdentifier>> {
        let id_nav = ns_string("sf.nav");
        let id_view = ns_string("sf.view");
        let id_actions = ns_string("sf.actions");
        let id_search = ns_string("sf.search");
        unsafe {
            let ids: Vec<&NSToolbarItemIdentifier> = vec![
                NSToolbarSidebarTrackingSeparatorItemIdentifier,
                &id_nav,
                NSToolbarFlexibleSpaceItemIdentifier,
                &id_view,
                &id_actions,
                &id_search,
            ];
            NSArray::from_slice(&ids)
        }
    }

    fn build_cell_view(
        &self,
        table_view: &NSTableView,
        table_column: Option<&NSTableColumn>,
        row: NSInteger,
    ) -> Option<Retained<NSView>> {
        let mtm = MainThreadMarker::from(self);
        let st = self.ivars().state.borrow();
        let tag = table_view.tag();
        let r = row as usize;
        let col_w = table_column.map(|c| c.width()).unwrap_or(200.0).max(40.0);

        match tag {
            TAG_SIDEBAR => {
                let item = st.sidebar_rows.get(r)?;
                let cell = NSTableCellView::initWithFrame(
                    NSTableCellView::alloc(mtm),
                    CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(col_w, 26.0)),
                );
                match item {
                    SidebarEntry::GroupHeader(title) => {
                        let tf = make_label(mtm, title, 11.0, true, true);
                        tf.setFrame(CGRect::new(
                            CGPoint::new(6.0, 4.0),
                            CGSize::new((col_w - 12.0).max(20.0), 16.0),
                        ));
                        tf.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
                        cell.addSubview(&tf);
                        unsafe { cell.setTextField(Some(&tf)) };
                    }
                    SidebarEntry::AllAiFolders => {
                        let t = Text::new(st.settings.language);
                        self.populate_sidebar_cell(mtm, &cell, col_w, sf_symbol("sparkles"), t.all_ai_folders(), true);
                    }
                    SidebarEntry::StructureTable => {
                        let t = Text::new(st.settings.language);
                        self.populate_sidebar_cell(mtm, &cell, col_w, sf_symbol("tablecells"), t.structure_table(), true);
                    }
                    SidebarEntry::Location { label, symbol, .. } => {
                        self.populate_sidebar_cell(mtm, &cell, col_w, sf_symbol(symbol), label, true);
                    }
                    SidebarEntry::AiProject { name, idx, .. } => {
                        let dot = tag_dot_image(name, *idx);
                        self.populate_sidebar_cell(mtm, &cell, col_w, Some(dot), name, false);
                    }
                    SidebarEntry::Settings => {
                        let t = Text::new(st.settings.language);
                        self.populate_sidebar_cell(mtm, &cell, col_w, sf_symbol("gearshape"), t.settings_title(), true);
                    }
                }
                Some(cell.into_super())
            }
            TAG_LIST => {
                let entry = st.columns.first()?.entries.get(r)?;
                let col_id = table_column
                    .map(|c| c.identifier().to_string())
                    .unwrap_or_default();
                let cell = NSTableCellView::initWithFrame(
                    NSTableCellView::alloc(mtm),
                    CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(col_w, 24.0)),
                );
                match col_id.as_str() {
                    "name" => {
                        let icon = macos_entry_icon(entry, 16.0);
                        let iv = make_icon_view(
                            mtm,
                            &icon,
                            CGRect::new(CGPoint::new(4.0, 4.0), CGSize::new(16.0, 16.0)),
                        );
                        let tf = make_label(mtm, &entry.name, 13.0, false, false);
                        tf.setFrame(CGRect::new(
                            CGPoint::new(26.0, 3.0),
                            CGSize::new((col_w - 32.0).max(20.0), 18.0),
                        ));
                        tf.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
                        cell.addSubview(&iv);
                        cell.addSubview(&tf);
                        unsafe {
                            cell.setImageView(Some(&iv));
                            cell.setTextField(Some(&tf));
                        }
                    }
                    "size" => {
                        let s = if entry.is_dir && !entry.is_git_project {
                            "--".to_string()
                        } else {
                            format_bytes(entry.size_bytes)
                        };
                        let tf = make_right_label(mtm, &s, 12.0, true);
                        tf.setFrame(CGRect::new(
                            CGPoint::new(4.0, 4.0),
                            CGSize::new((col_w - 10.0).max(20.0), 16.0),
                        ));
                        tf.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
                        cell.addSubview(&tf);
                        unsafe { cell.setTextField(Some(&tf)) };
                    }
                    "kind" => {
                        let tf = make_label(mtm, &entry.kind, 12.0, false, true);
                        tf.setFrame(CGRect::new(
                            CGPoint::new(4.0, 4.0),
                            CGSize::new((col_w - 10.0).max(20.0), 16.0),
                        ));
                        tf.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
                        cell.addSubview(&tf);
                        unsafe { cell.setTextField(Some(&tf)) };
                    }
                    "modified" => {
                        let d = format_finder_date(&entry.modified_at, st.settings.language);
                        let tf = make_label(mtm, &d, 12.0, false, true);
                        tf.setFrame(CGRect::new(
                            CGPoint::new(4.0, 4.0),
                            CGSize::new((col_w - 10.0).max(20.0), 16.0),
                        ));
                        tf.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
                        cell.addSubview(&tf);
                        unsafe { cell.setTextField(Some(&tf)) };
                    }
                    _ => {}
                }
                Some(cell.into_super())
            }
            t if t >= TAG_COL_BASE && t < TAG_COL_BASE + 20 => {
                let col_idx = (t - TAG_COL_BASE) as usize;
                let entry = st.columns.get(col_idx)?.entries.get(r)?;
                let cell = NSTableCellView::initWithFrame(
                    NSTableCellView::alloc(mtm),
                    CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(col_w, 22.0)),
                );
                let icon = macos_entry_icon(entry, 16.0);
                let iv = make_icon_view(
                    mtm,
                    &icon,
                    CGRect::new(CGPoint::new(4.0, 3.0), CGSize::new(16.0, 16.0)),
                );
                let tf = make_label(mtm, &entry.name, 13.0, false, false);
                let right_pad = if entry.is_dir { 22.0 } else { 8.0 };
                tf.setFrame(CGRect::new(
                    CGPoint::new(25.0, 2.0),
                    CGSize::new((col_w - 25.0 - right_pad).max(20.0), 18.0),
                ));
                tf.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
                cell.addSubview(&iv);
                cell.addSubview(&tf);
                if entry.is_dir {
                    if let Some(chev) = sf_symbol("chevron.right") {
                        let cv = make_icon_view(
                            mtm,
                            &chev,
                            CGRect::new(
                                CGPoint::new((col_w - 16.0).max(28.0), 6.0),
                                CGSize::new(10.0, 10.0),
                            ),
                        );
                        cv.setContentTintColor(Some(&NSColor::tertiaryLabelColor()));
                        cv.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
                        cell.addSubview(&cv);
                    }
                }
                unsafe {
                    cell.setImageView(Some(&iv));
                    cell.setTextField(Some(&tf));
                }
                Some(cell.into_super())
            }
            TAG_BLUEPRINT => {
                let row_data = st.virtual_tree.structure_table.get(r)?;
                let col_id = table_column
                    .map(|c| c.identifier().to_string())
                    .unwrap_or_default();
                let text = match col_id.as_str() {
                    "project" => row_data.project_group.clone(),
                    "path" => row_data.folder_path.clone(),
                    "files" => row_data.file_count.to_string(),
                    "cohesion" => format!("{:.0}%", row_data.cohesion_score),
                    "rationale" => row_data.rationale.clone(),
                    _ => String::new(),
                };
                let cell = NSTableCellView::initWithFrame(
                    NSTableCellView::alloc(mtm),
                    CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(col_w, 24.0)),
                );
                let secondary = matches!(col_id.as_str(), "rationale");
                let tf = make_label(mtm, &text, 12.5, col_id == "project", secondary);
                tf.setFrame(CGRect::new(
                    CGPoint::new(4.0, 3.0),
                    CGSize::new((col_w - 10.0).max(20.0), 18.0),
                ));
                tf.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
                cell.addSubview(&tf);
                unsafe { cell.setTextField(Some(&tf)) };
                Some(cell.into_super())
            }
            TAG_AUDIT => {
                let rt = st.audit_report.as_ref()?.roots.get(r)?;
                let col_id = table_column
                    .map(|c| c.identifier().to_string())
                    .unwrap_or_default();
                let t = Text::new(st.settings.language);
                let text = match col_id.as_str() {
                    "folder" => rt.name.clone(),
                    "top" => rt.disk_top_items.to_string(),
                    "total" => {
                        if rt.truncated {
                            format!("{}+", rt.disk_indexable_files)
                        } else {
                            rt.disk_indexable_files.to_string()
                        }
                    }
                    "git" => rt.disk_git_projects.to_string(),
                    "db" => rt.indexed_in_db.to_string(),
                    "status" => match rt.status {
                        RootAuditStatus::Ok => t.status_ok().to_string(),
                        RootAuditStatus::SyncNeeded => t.status_sync().to_string(),
                        RootAuditStatus::CapReached => t.status_cap().to_string(),
                        RootAuditStatus::PermissionBlocked => t.status_blocked().to_string(),
                        RootAuditStatus::Missing => t.status_missing().to_string(),
                        RootAuditStatus::Error => "Error".into(),
                    },
                    _ => String::new(),
                };
                let cell = NSTableCellView::initWithFrame(
                    NSTableCellView::alloc(mtm),
                    CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(col_w, 24.0)),
                );
                let tf = make_label(mtm, &text, 12.0, col_id == "folder", false);
                if col_id == "status" {
                    let col = match rt.status {
                        RootAuditStatus::Ok => NSColor::systemGreenColor(),
                        RootAuditStatus::SyncNeeded => NSColor::systemOrangeColor(),
                        RootAuditStatus::CapReached => NSColor::systemBlueColor(),
                        RootAuditStatus::PermissionBlocked | RootAuditStatus::Error => {
                            NSColor::systemRedColor()
                        }
                        RootAuditStatus::Missing => NSColor::secondaryLabelColor(),
                    };
                    tf.setTextColor(Some(&col));
                }
                tf.setFrame(CGRect::new(
                    CGPoint::new(4.0, 3.0),
                    CGSize::new((col_w - 10.0).max(20.0), 18.0),
                ));
                tf.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
                cell.addSubview(&tf);
                unsafe { cell.setTextField(Some(&tf)) };
                Some(cell.into_super())
            }
            TAG_TAXONOMY => {
                let cat = st.draft.categories.get(r)?;
                let col_id = table_column
                    .map(|c| c.identifier().to_string())
                    .unwrap_or_default();
                let text = if col_id == "folder" {
                    cat.folder.clone()
                } else {
                    cat.keywords.join(", ")
                };
                let cell = NSTableCellView::initWithFrame(
                    NSTableCellView::alloc(mtm),
                    CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(col_w, 24.0)),
                );
                let tf = make_label(mtm, &text, 12.0, col_id == "folder", col_id != "folder");
                tf.setFrame(CGRect::new(
                    CGPoint::new(4.0, 3.0),
                    CGSize::new((col_w - 10.0).max(20.0), 18.0),
                ));
                tf.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
                cell.addSubview(&tf);
                unsafe { cell.setTextField(Some(&tf)) };
                Some(cell.into_super())
            }
            TAG_RAG_RESULTS => {
                let c = st.rag_result.as_ref()?.citations.get(r)?;
                let cell = NSTableCellView::initWithFrame(
                    NSTableCellView::alloc(mtm),
                    CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(420.0, 44.0)),
                );
                let title = format!("[{}] {}  ({})", c.index, c.filename, format_bytes(c.size_bytes));
                let tf1 = make_label(mtm, &title, 12.5, true, false);
                tf1.setFrame(CGRect::new(
                    CGPoint::new(6.0, 22.0),
                    CGSize::new(400.0, 18.0),
                ));
                tf1.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
                let snippet = c
                    .matched_passages
                    .first()
                    .cloned()
                    .unwrap_or_else(|| c.folder_label.clone());
                let tf2 = make_label(mtm, &snippet, 11.0, false, true);
                tf2.setFrame(CGRect::new(
                    CGPoint::new(6.0, 4.0),
                    CGSize::new(400.0, 16.0),
                ));
                tf2.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
                cell.addSubview(&tf1);
                cell.addSubview(&tf2);
                unsafe { cell.setTextField(Some(&tf1)) };
                Some(cell.into_super())
            }
            _ => None,
        }
    }

    fn populate_sidebar_cell(
        &self,
        mtm: MainThreadMarker,
        cell: &NSTableCellView,
        col_w: f64,
        icon: Option<Retained<NSImage>>,
        label: &str,
        is_symbol: bool,
    ) {
        if let Some(img) = icon {
            let iv = make_icon_view(
                mtm,
                &img,
                CGRect::new(CGPoint::new(4.0, 5.0), CGSize::new(16.0, 16.0)),
            );
            if is_symbol {
                iv.setContentTintColor(Some(&NSColor::labelColor()));
            }
            cell.addSubview(&iv);
            unsafe { cell.setImageView(Some(&iv)) };
        }
        let tf = make_label(mtm, label, 13.0, false, false);
        tf.setFrame(CGRect::new(
            CGPoint::new(26.0, 4.0),
            CGSize::new((col_w - 32.0).max(20.0), 18.0),
        ));
        tf.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        cell.addSubview(&tf);
        unsafe { cell.setTextField(Some(&tf)) };
    }

    fn setup_app_icon_and_menus(&self) {
        let mtm = MainThreadMarker::from(self);
        let app = NSApp(mtm);

        // Set crisp graduation-cap Finder icon
        let bytes = include_bytes!("../../assets/icon.png");
        let data = NSData::with_bytes(bytes);
        if let Some(img) = NSImage::initWithData(NSImage::alloc(), &data) {
            unsafe { app.setApplicationIconImage(Some(&img)) };
        }

        // Standard macOS Menu Bar with ⌘K, ⌘,, ⌘1/2/3, ⌘Q, ⌘C/V/A
        let menubar = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns_string("Main"));

        // App menu
        let app_item = NSMenuItem::new(mtm);
        let app_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns_string("Smart Finder"));
        unsafe {
            let pref = NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &ns_string("Settings…"),
                Some(sel!(onOpenSettings:)),
                &ns_string(","),
            );
            pref.setTarget(Some(self));
            app_menu.addItem(&pref);
            app_menu.addItem(&NSMenuItem::separatorItem(mtm));
            let quit = NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &ns_string("Quit Smart Finder"),
                Some(sel!(terminate:)),
                &ns_string("q"),
            );
            app_menu.addItem(&quit);
        }
        app_item.setSubmenu(Some(&app_menu));
        menubar.addItem(&app_item);

        // Edit menu (enables ⌘C, ⌘V, ⌘X, ⌘A in search & text fields)
        let edit_item = NSMenuItem::new(mtm);
        let edit_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns_string("Edit"));
        unsafe {
            for (title, action, key) in [
                ("Cut", sel!(cut:), "x"),
                ("Copy", sel!(copy:), "c"),
                ("Paste", sel!(paste:), "v"),
                ("Select All", sel!(selectAll:), "a"),
            ] {
                let mi = NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &ns_string(title),
                    Some(action),
                    &ns_string(key),
                );
                edit_menu.addItem(&mi);
            }
            edit_menu.addItem(&NSMenuItem::separatorItem(mtm));
            let find = NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &ns_string("RAG Search"),
                Some(sel!(onFocusSearch:)),
                &ns_string("k"),
            );
            find.setTarget(Some(self));
            edit_menu.addItem(&find);
        }
        edit_item.setSubmenu(Some(&edit_menu));
        menubar.addItem(&edit_item);

        // View menu (⌘1 Icons, ⌘2 List, ⌘3 Columns)
        let view_item = NSMenuItem::new(mtm);
        let view_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns_string("View"));
        unsafe {
            for (title, action, key) in [
                ("as Icons", sel!(onSetViewIcons:), "1"),
                ("as List", sel!(onSetViewList:), "2"),
                ("as Columns", sel!(onSetViewColumns:), "3"),
            ] {
                let mi = NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &ns_string(title),
                    Some(action),
                    &ns_string(key),
                );
                mi.setTarget(Some(self));
                view_menu.addItem(&mi);
            }
        }
        view_item.setSubmenu(Some(&view_menu));
        menubar.addItem(&view_item);

        app.setMainMenu(Some(&menubar));
    }

    fn build_view_mode_menu(&self, mtm: MainThreadMarker) -> Retained<NSMenu> {
        let t = Text::new(self.ivars().state.borrow().settings.language);
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns_string("View"));
        let cur = self.ivars().state.borrow().view_mode;
        for (mode, title, sym, action, key) in [
            (ViewMode::Icons, t.view_icons(), "square.grid.2x2", sel!(onSetViewIcons:), "1"),
            (ViewMode::List, t.view_list(), "list.bullet", sel!(onSetViewList:), "2"),
            (ViewMode::Columns, t.view_columns(), "rectangle.split.3x1", sel!(onSetViewColumns:), "3"),
        ] {
            let mi = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &ns_string(title),
                    Some(action),
                    &ns_string(key),
                )
            };
            unsafe { mi.setTarget(Some(self)) };
            if let Some(img) = sf_symbol(sym) {
                mi.setImage(Some(&img));
            }
            mi.setState(if cur == mode {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            menu.addItem(&mi);
        }
        menu
    }

    fn build_actions_menu(&self, mtm: MainThreadMarker) -> Retained<NSMenu> {
        let st = self.ivars().state.borrow();
        let t = Text::new(st.settings.language);
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns_string("Actions"));
        for (title, action) in [
            (t.more_rescan(), sel!(onRescan:)),
            (t.more_evolve(), sel!(onEvolve:)),
            (t.more_add_watch(), sel!(onAddFolder:)),
        ] {
            let mi = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &ns_string(title),
                    Some(action),
                    &ns_string(""),
                )
            };
            unsafe { mi.setTarget(Some(self)) };
            menu.addItem(&mi);
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        let hid = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &ns_string(t.more_show_hidden()),
                Some(sel!(onToggleHidden:)),
                &ns_string("."),
            )
        };
        hid.setKeyEquivalentModifierMask(
            NSEventModifierFlags::Command | NSEventModifierFlags::Shift,
        );
        unsafe { hid.setTarget(Some(self)) };
        hid.setState(if st.show_hidden {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        menu.addItem(&hid);

        let set_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &ns_string(t.more_settings()),
                Some(sel!(onOpenSettings:)),
                &ns_string(","),
            )
        };
        unsafe { set_item.setTarget(Some(self)) };
        menu.addItem(&set_item);
        menu
    }

    fn build_main_window(&self) {
        let mtm = MainThreadMarker::from(self);

        let frame = NSRect::new(CGPoint::new(140.0, 120.0), CGSize::new(1120.0, 720.0));
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable
            | NSWindowStyleMask::FullSizeContentView;

        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        window.setMinSize(NSSize::new(760.0, 480.0));
        window.setToolbarStyle(NSWindowToolbarStyle::Unified);
        window.setTitleVisibility(NSWindowTitleVisibility::Visible);

        // Authentic macOS 26 NSSplitViewController (OS automatically draws floating Liquid Glass sidebar!)
        let split_vc = NSSplitViewController::init(NSSplitViewController::alloc(mtm));

        // 1) Sidebar ViewController with SourceList NSTableView
        let sb_vc = NSViewController::init(NSViewController::alloc(mtm));
        sb_vc.setPreferredContentSize(NSSize::new(210.0, 720.0));
        let sb_scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(210.0, 720.0)),
        );
        sb_scroll.setDrawsBackground(false);
        sb_scroll.setHasVerticalScroller(true);
        sb_scroll.setAutohidesScrollers(true);
        sb_scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );

        let sb_table = NSTableView::initWithFrame(
            NSTableView::alloc(mtm),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(210.0, 720.0)),
        );
        sb_table.setTag(TAG_SIDEBAR);
        sb_table.setStyle(NSTableViewStyle::SourceList);
        sb_table.setFloatsGroupRows(false);
        sb_table.setHeaderView(None);
        sb_table.setRowHeight(26.0);
        let sb_col =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns_string("sidebar"));
        sb_col.setWidth(196.0);
        sb_table.addTableColumn(&sb_col);
        unsafe {
            sb_table.setDataSource(Some(ProtocolObject::from_ref(self)));
            sb_table.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        sb_scroll.setDocumentView(Some(&sb_table));
        sb_vc.setView(&sb_scroll);

        let sb_item = NSSplitViewItem::sidebarWithViewController(&sb_vc);
        sb_item.setMinimumThickness(185.0);
        sb_item.setMaximumThickness(260.0);
        sb_item.setCanCollapse(true);
        split_vc.addSplitViewItem(&sb_item);

        // 2) Content ViewController
        let content_vc = NSViewController::init(NSViewController::alloc(mtm));
        content_vc.setPreferredContentSize(NSSize::new(910.0, 720.0));
        let content_root = NSView::initWithFrame(
            NSView::alloc(mtm),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(910.0, 720.0)),
        );
        content_root.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        content_vc.setView(&content_root);

        let content_item = NSSplitViewItem::splitViewItemWithViewController(&content_vc);
        content_item.setMinimumThickness(500.0);
        split_vc.addSplitViewItem(&content_item);

        let initial_title = self.ivars().state.borrow().current_title();
        split_vc.setTitle(Some(&ns_string(&initial_title)));

        // Mount split_vc first, then restore window size, title, and Unified Toolbar!
        window.setContentViewController(Some(&split_vc));
        window.setContentSize(NSSize::new(1120.0, 720.0));
        window.setTitle(&ns_string(&initial_title));

        // Authentic macOS 26 Tahoe Liquid Glass Unified Toolbar (attached after split_vc so sidebar separator tracks!)
        let toolbar = NSToolbar::initWithIdentifier(
            NSToolbar::alloc(mtm),
            &ns_string("com.smartfinder.main.toolbar"),
        );
        toolbar.setDelegate(Some(ProtocolObject::from_ref(self)));
        toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
        toolbar.setAllowsUserCustomization(false);
        window.setToolbar(Some(&toolbar));

        {
            let mut st = self.ivars().state.borrow_mut();
            st.window = Some(window.clone());
            st.split_vc = Some(split_vc);
            st.toolbar = Some(toolbar);
            st.sidebar_table = Some(sb_table.clone());
            st.content_container = Some(content_root);
        }

        sb_table.reloadData();
        self.sync_sidebar_selection();
        self.refresh_window_chrome();
        self.rebuild_content_view();

        window.center();
        window.makeKeyAndOrderFront(None);
        let app = NSApp(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }

    fn start_poll_timer(&self) {
        let ctrl_ptr = self as *const Self as usize;
        let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
            let ctrl = unsafe { &*(ctrl_ptr as *const SmartFinderController) };
            ctrl.poll_background_updates();
        });
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.35, true, &block)
        };
        self.ivars().state.borrow_mut().poll_timer = Some(timer);
    }

    fn poll_background_updates(&self) {
        let mut tree_updated = false;
        let mut rag_updated = false;
        let mut audit_updated = false;
        {
            let mut st = self.ivars().state.borrow_mut();
            let taken_tree = st.coordinator.latest_tree.lock().unwrap().take();
            if let Some(new_tree) = taken_tree {
                st.virtual_tree = new_tree;
                let evos = st.coordinator.latest_evolution.lock().unwrap().clone();
                st.evolution_runs = evos;
                st.rebuild_sidebar_model();
                if st.current_path.starts_with("__VIRTUAL__:") {
                    let cur = st.current_path.clone();
                    st.load_root_path(&cur, false);
                }
                tree_updated = true;
            }
            let taken_rag = st.rag_pending.lock().unwrap().take();
            if let Some(res) = taken_rag {
                st.rag_result = Some(res);
                rag_updated = true;
            }
            let taken_audit = st.audit_pending.lock().unwrap().take();
            if let Some(rep) = taken_audit {
                st.audit_report = Some(rep);
                audit_updated = true;
            }
        }

        if tree_updated {
            self.reload_sidebar();
            let screen = self.ivars().state.borrow().screen;
            if screen == Screen::Finder || screen == Screen::Blueprint {
                self.rebuild_content_view();
            }
        }
        if rag_updated {
            self.refresh_rag_popover_content();
        }
        if audit_updated {
            let st = self.ivars().state.borrow();
            if let Some(tbl) = &st.audit_table {
                tbl.reloadData();
            }
            if let (Some(lbl), Some(rep)) = (&st.audit_summary_label, &st.audit_report) {
                let msg = if rep.permission_blocked_count > 0 {
                    format!(
                        "DB: {}  ·  AI Tree: {}  ·  Limit: {}  ·  macOS Privacy blocked {} folder(s)",
                        rep.total_db_files,
                        rep.total_virtual_tree_files,
                        rep.max_indexed_files,
                        rep.permission_blocked_count
                    )
                } else {
                    format!(
                        "Indexed in DB: {}  ·  In AI Tree: {}  ·  Max Limit: {}",
                        rep.total_db_files, rep.total_virtual_tree_files, rep.max_indexed_files
                    )
                };
                lbl.setStringValue(&ns_string(&msg));
            }
        }
    }

    fn reload_sidebar(&self) {
        let sb_opt = self.ivars().state.borrow().sidebar_table.clone();
        if let Some(sb) = sb_opt {
            sb.reloadData();
        }
        self.sync_sidebar_selection();
    }

    fn sync_sidebar_selection(&self) {
        let (sb_opt, row_to_select) = {
            let st = self.ivars().state.borrow();
            let row = st.sidebar_rows.iter().position(|r| match (st.screen, r) {
                (Screen::Settings, SidebarEntry::Settings) => true,
                (Screen::Blueprint, SidebarEntry::StructureTable) => true,
                (Screen::Finder, SidebarEntry::AllAiFolders) => st.current_path == "__VIRTUAL__:",
                (Screen::Finder, SidebarEntry::Location { path, .. }) => &st.current_path == path,
                (Screen::Finder, SidebarEntry::AiProject { full_path, .. }) => {
                    st.current_path == format!("__VIRTUAL__:{full_path}")
                }
                _ => false,
            });
            (st.sidebar_table.clone(), row)
        };
        if let (Some(sb), Some(idx)) = (sb_opt, row_to_select) {
            self.ivars().state.borrow_mut().suppress_sidebar_select = true;
            let iset = NSIndexSet::indexSetWithIndex(idx);
            sb.selectRowIndexes_byExtendingSelection(&iset, false);
            self.ivars().state.borrow_mut().suppress_sidebar_select = false;
        }
    }

    fn refresh_window_chrome(&self) {
        let mtm = MainThreadMarker::from(self);
        let (title, can_back, can_fwd, view_mode, win_opt, nav_opt, vm_opt) = {
            let st = self.ivars().state.borrow();
            (
                st.current_title(),
                st.screen == Screen::Finder && st.nav_idx > 0,
                st.screen == Screen::Finder && st.nav_idx + 1 < st.nav_history.len(),
                st.view_mode,
                st.window.clone(),
                st.nav_control.clone(),
                st.view_menu_item.clone(),
            )
        };
        if let Some(w) = win_opt {
            w.setTitle(&ns_string(&title));
        }
        if let Some(nav) = nav_opt {
            nav.setEnabled_forSegment(can_back, 0);
            nav.setEnabled_forSegment(can_fwd, 1);
        }
        if let Some(vm) = vm_opt {
            let sym = match view_mode {
                ViewMode::Icons => "square.grid.2x2",
                ViewMode::List => "list.bullet",
                ViewMode::Columns => "rectangle.split.3x1",
            };
            if let Some(img) = sf_symbol(sym) {
                vm.setImage(Some(&img));
            }
            vm.setMenu(&self.build_view_mode_menu(mtm));
        }
    }

    fn set_view_mode(&self, mode: ViewMode) {
        {
            let mut st = self.ivars().state.borrow_mut();
            st.screen = Screen::Finder;
            st.view_mode = mode;
        }
        self.refresh_window_chrome();
        self.rebuild_content_view();
    }

    fn handle_sidebar_click(&self, item: SidebarEntry) {
        let mut need_audit = false;
        {
            let mut st = self.ivars().state.borrow_mut();
            match item {
                SidebarEntry::GroupHeader(_) => return,
                SidebarEntry::AllAiFolders => {
                    st.screen = Screen::Finder;
                    st.load_root_path("__VIRTUAL__:", true);
                }
                SidebarEntry::StructureTable => {
                    st.screen = Screen::Blueprint;
                }
                SidebarEntry::Location { path, .. } => {
                    st.screen = Screen::Finder;
                    st.load_root_path(&path, true);
                }
                SidebarEntry::AiProject { full_path, .. } => {
                    st.screen = Screen::Finder;
                    st.load_root_path(&format!("__VIRTUAL__:{full_path}"), true);
                }
                SidebarEntry::Settings => {
                    st.draft = st.settings.clone();
                    st.screen = Screen::Settings;
                    if st.audit_report.is_none() {
                        need_audit = true;
                    }
                }
            }
        }
        if need_audit {
            self.trigger_audit_async();
        }
        self.refresh_window_chrome();
        self.rebuild_content_view();
    }

    fn open_or_enter_entry(&self, entry: &FsEntry) {
        if entry.is_dir {
            {
                let mut st = self.ivars().state.borrow_mut();
                st.screen = Screen::Finder;
                st.load_root_path(&entry.path, true);
            }
            self.refresh_window_chrome();
            self.sync_sidebar_selection();
            self.rebuild_content_view();
        } else {
            let p = Path::new(&entry.path);
            if !is_executable_file(p) {
                let _ = Command::new("open").arg(&entry.path).spawn();
            }
        }
    }

    fn trigger_audit_async(&self) {
        let st = self.ivars().state.borrow();
        let mut l = st.audit_loading.lock().unwrap();
        if *l {
            return;
        }
        *l = true;
        let profile = st.profile.clone();
        let settings = st.draft.clone();
        let load_arc = Arc::clone(&st.audit_loading);
        let pend_arc = Arc::clone(&st.audit_pending);
        thread::spawn(move || {
            let db = ProfileDatabase::new(&profile);
            let rep = audit_counts(&settings, &db);
            *pend_arc.lock().unwrap() = Some(rep);
            *load_arc.lock().unwrap() = false;
        });
    }

    fn commit_draft_settings(&self, resync: bool) {
        {
            let mut st = self.ivars().state.borrow_mut();
            if let Some(tf) = &st.ollama_url_input {
                st.draft.ai.ollama_base_url = tf.stringValue().to_string();
            }
            if let Some(tf) = &st.ollama_model_input {
                st.draft.ai.llm_model = tf.stringValue().to_string();
            }
            st.settings = st.draft.clone();
            let db = ProfileDatabase::new(&st.profile);
            let _ = db.save_settings(&st.settings);
            if resync {
                st.coordinator
                    .trigger_sync(st.profile.clone(), "hybrid".into(), Vec::new());
            }
            st.rebuild_sidebar_model();
        }
        self.refresh_window_chrome();
        self.reload_sidebar();
    }

    fn show_rag_popover(&self, anchor_field: &NSSearchField) {
        let mtm = MainThreadMarker::from(self);
        let existing_pop = self.ivars().state.borrow().rag_popover.clone();
        let pop = if let Some(existing) = existing_pop {
            existing
        } else {
            let p = NSPopover::init(NSPopover::alloc(mtm));
            p.setBehavior(NSPopoverBehavior::Transient);
            p.setContentSize(NSSize::new(450.0, 340.0));

            let vc = NSViewController::init(NSViewController::alloc(mtm));
            let root = NSView::initWithFrame(
                NSView::alloc(mtm),
                CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(450.0, 340.0)),
            );

            let ans = NSTextField::wrappingLabelWithString(&ns_string("Searching local files…"), mtm);
            ans.setFont(Some(&NSFont::systemFontOfSize(12.5)));
            ans.setFrame(CGRect::new(
                CGPoint::new(14.0, 240.0),
                CGSize::new(422.0, 86.0),
            ));
            root.addSubview(&ans);

            let scroll = NSScrollView::initWithFrame(
                NSScrollView::alloc(mtm),
                CGRect::new(CGPoint::new(10.0, 10.0), CGSize::new(430.0, 222.0)),
            );
            scroll.setHasVerticalScroller(true);
            scroll.setAutohidesScrollers(true);

            let tbl = NSTableView::initWithFrame(
                NSTableView::alloc(mtm),
                CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(430.0, 222.0)),
            );
            tbl.setTag(TAG_RAG_RESULTS);
            tbl.setHeaderView(None);
            tbl.setRowHeight(46.0);
            tbl.setUsesAlternatingRowBackgroundColors(true);
            let col = NSTableColumn::initWithIdentifier(
                NSTableColumn::alloc(mtm),
                &ns_string("rag_cit"),
            );
            col.setWidth(415.0);
            tbl.addTableColumn(&col);
            unsafe {
                tbl.setDataSource(Some(ProtocolObject::from_ref(self)));
                tbl.setDelegate(Some(ProtocolObject::from_ref(self)));
                tbl.setTarget(Some(self));
                tbl.setDoubleAction(Some(sel!(onTableDoubleClick:)));
            }
            scroll.setDocumentView(Some(&tbl));
            root.addSubview(&scroll);

            vc.setView(&root);
            p.setContentViewController(Some(&vc));

            let mut st = self.ivars().state.borrow_mut();
            st.rag_popover = Some(p.clone());
            st.rag_answer_label = Some(ans);
            st.rag_table = Some(tbl);
            p
        };

        self.refresh_rag_popover_content();
        pop.showRelativeToRect_ofView_preferredEdge(
            anchor_field.bounds(),
            anchor_field,
            NSRectEdge::MinY,
        );
    }

    fn refresh_rag_popover_content(&self) {
        let st = self.ivars().state.borrow();
        let loading = *st.rag_loading.lock().unwrap();
        if let Some(lbl) = &st.rag_answer_label {
            if loading {
                lbl.setStringValue(&ns_string("Searching local indexed files…"));
            } else if let Some(ref res) = st.rag_result {
                lbl.setStringValue(&ns_string(&format!(
                    "{} ({} ms)",
                    res.answer, res.duration_ms
                )));
            }
        }
        if let Some(tbl) = &st.rag_table {
            tbl.reloadData();
        }
    }

    fn make_context_menu(&self, mtm: MainThreadMarker) -> Retained<NSMenu> {
        let t = Text::new(self.ivars().state.borrow().settings.language);
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns_string("Context"));
        for (title, action) in [
            (t.open(), sel!(onContextOpen:)),
            (t.reveal(), sel!(onContextReveal:)),
        ] {
            let mi = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &ns_string(title),
                    Some(action),
                    &ns_string(""),
                )
            };
            unsafe { mi.setTarget(Some(self)) };
            menu.addItem(&mi);
        }
        menu
    }

    fn rebuild_content_view(&self) {
        let mtm = MainThreadMarker::from(self);
        let Some(root) = self.ivars().state.borrow().content_container.clone() else {
            return;
        };

        // Clear previous child subviews
        let subs = root.subviews();
        for i in (0..subs.count()).rev() {
            subs.objectAtIndex(i).removeFromSuperview();
        }
        {
            let mut st = self.ivars().state.borrow_mut();
            st.list_table = None;
            st.col_tables.clear();
            st.blueprint_table = None;
            st.audit_table = None;
            st.taxonomy_table = None;
        }

        let mut bounds = root.bounds();
        if bounds.size.width < 100.0 || bounds.size.height < 100.0 {
            bounds = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(910.0, 720.0));
        }
        let (screen, view_mode, dir_error) = {
            let st = self.ivars().state.borrow();
            (st.screen, st.view_mode, st.dir_error.clone())
        };

        match screen {
            Screen::Finder => {
                if let Some(err) = dir_error {
                    self.build_error_view(mtm, &root, bounds, &err);
                    return;
                }
                match view_mode {
                    ViewMode::List => self.build_native_list_view(mtm, &root, bounds),
                    ViewMode::Columns => self.build_native_columns_view(mtm, &root, bounds),
                    ViewMode::Icons => self.build_native_icons_view(mtm, &root, bounds),
                }
            }
            Screen::Blueprint => self.build_blueprint_view(mtm, &root, bounds),
            Screen::Settings => self.build_settings_view(mtm, &root, bounds),
        }
    }

    fn build_error_view(
        &self,
        mtm: MainThreadMarker,
        root: &NSView,
        bounds: CGRect,
        err: &str,
    ) {
        let t = Text::new(self.ivars().state.borrow().settings.language);
        let lbl = NSTextField::wrappingLabelWithString(&ns_string(err), mtm);
        lbl.setAlignment(NSTextAlignment::Center);
        lbl.setTextColor(Some(&NSColor::secondaryLabelColor()));
        lbl.setFrame(CGRect::new(
            CGPoint::new(40.0, bounds.size.height * 0.52),
            CGSize::new((bounds.size.width - 80.0).max(200.0), 60.0),
        ));
        lbl.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        root.addSubview(&lbl);

        let btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_string(t.open_mac_privacy()),
                Some(self),
                Some(sel!(onOpenPrivacy:)),
                mtm,
            )
        };
        btn.setBezelStyle(NSBezelStyle::Push);
        btn.setFrame(CGRect::new(
            CGPoint::new((bounds.size.width - 220.0) * 0.5, bounds.size.height * 0.42),
            CGSize::new(220.0, 32.0),
        ));
        root.addSubview(&btn);
    }

    /// Authentic macOS 26 Finder List View (NSTableViewStyle::Inset + alternating rounded stripes + NSWorkspace icons!)
    fn build_native_list_view(&self, mtm: MainThreadMarker, root: &NSView, bounds: CGRect) {
        let t = Text::new(self.ivars().state.borrow().settings.language);
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), bounds);
        scroll.setDrawsBackground(true);
        scroll.setBackgroundColor(&NSColor::textBackgroundColor());
        scroll.setHasVerticalScroller(true);
        scroll.setHasHorizontalScroller(false);
        scroll.setAutohidesScrollers(true);
        scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );

        let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), bounds);
        table.setTag(TAG_LIST);
        table.setStyle(NSTableViewStyle::Inset);
        table.setUsesAlternatingRowBackgroundColors(true);
        table.setRowHeight(24.0);
        table.setAllowsColumnReordering(true);
        table.setAllowsColumnResizing(true);

        let name_col =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns_string("name"));
        name_col.setTitle(&ns_string(t.col_name()));
        name_col.setWidth(360.0);
        name_col.setMinWidth(180.0);

        let size_col =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns_string("size"));
        size_col.setTitle(&ns_string(t.col_size()));
        size_col.setWidth(86.0);
        size_col.setMinWidth(60.0);

        let kind_col =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns_string("kind"));
        kind_col.setTitle(&ns_string(t.col_kind()));
        kind_col.setWidth(148.0);
        kind_col.setMinWidth(90.0);

        let mod_col =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns_string("modified"));
        mod_col.setTitle(&ns_string(t.col_modified()));
        mod_col.setWidth(178.0);
        mod_col.setMinWidth(120.0);

        table.addTableColumn(&name_col);
        table.addTableColumn(&size_col);
        table.addTableColumn(&kind_col);
        table.addTableColumn(&mod_col);

        let ctx_menu = self.make_context_menu(mtm);
        unsafe { table.setMenu(Some(&ctx_menu)) };

        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
            table.setTarget(Some(self));
            table.setDoubleAction(Some(sel!(onTableDoubleClick:)));
        }

        scroll.setDocumentView(Some(&table));
        root.addSubview(&scroll);

        self.ivars().state.borrow_mut().list_table = Some(table.clone());
        table.reloadData();
    }

    /// Authentic macOS Finder Miller Columns View + Quick Look Inspector
    fn build_native_columns_view(&self, mtm: MainThreadMarker, root: &NSView, bounds: CGRect) {
        let (col_count, sel_entry) = {
            let st = self.ivars().state.borrow();
            (st.columns.len(), st.selected_entry.clone())
        };
        let top_safe = 54.0_f64;
        let view_h = (bounds.size.height - top_safe).max(200.0);
        let safe_bounds = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(bounds.size.width, view_h));

        let show_ql = sel_entry.as_ref().map(|e| !e.is_virtual_dir).unwrap_or(false);
        let col_w = 232.0_f64;
        let ql_w = if show_ql { 280.0 } else { 0.0 };
        let total_w = (col_count as f64 * col_w + ql_w).max(bounds.size.width);

        let hscroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), safe_bounds);
        hscroll.setDrawsBackground(true);
        hscroll.setBackgroundColor(&NSColor::textBackgroundColor());
        hscroll.setHasHorizontalScroller(true);
        hscroll.setHasVerticalScroller(false);
        hscroll.setAutohidesScrollers(true);
        hscroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );

        let doc = NSView::initWithFrame(
            NSView::alloc(mtm),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(total_w, view_h)),
        );
        doc.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);

        let mut new_tables = Vec::new();
        for ci in 0..col_count {
            let x = ci as f64 * col_w;
            let col_scroll = NSScrollView::initWithFrame(
                NSScrollView::alloc(mtm),
                CGRect::new(CGPoint::new(x, 0.0), CGSize::new(col_w - 1.0, view_h)),
            );
            col_scroll.setDrawsBackground(true);
            col_scroll.setBackgroundColor(&NSColor::textBackgroundColor());
            col_scroll.setHasVerticalScroller(true);
            col_scroll.setAutohidesScrollers(true);
            col_scroll.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);

            let tbl = NSTableView::initWithFrame(
                NSTableView::alloc(mtm),
                CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(col_w - 1.0, view_h)),
            );
            tbl.setTag(TAG_COL_BASE + ci as isize);
            tbl.setStyle(NSTableViewStyle::Inset);
            tbl.setHeaderView(None);
            tbl.setRowHeight(22.0);
            let col = NSTableColumn::initWithIdentifier(
                NSTableColumn::alloc(mtm),
                &ns_string("col_item"),
            );
            col.setWidth(col_w - 18.0);
            tbl.addTableColumn(&col);
            let ctx_m = self.make_context_menu(mtm);
            unsafe { tbl.setMenu(Some(&ctx_m)) };
            unsafe {
                tbl.setDataSource(Some(ProtocolObject::from_ref(self)));
                tbl.setDelegate(Some(ProtocolObject::from_ref(self)));
                tbl.setTarget(Some(self));
                tbl.setDoubleAction(Some(sel!(onTableDoubleClick:)));
            }
            col_scroll.setDocumentView(Some(&tbl));
            doc.addSubview(&col_scroll);

            // 1px native separator line
            let sep = NSBox::initWithFrame(
                NSBox::alloc(mtm),
                CGRect::new(
                    CGPoint::new(x + col_w - 1.0, 0.0),
                    CGSize::new(1.0, view_h),
                ),
            );
            sep.setBoxType(NSBoxType::Separator);
            sep.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);
            doc.addSubview(&sep);

            new_tables.push(tbl);
        }

        // Quick Look Inspector pane on right
        if let Some(sel) = sel_entry {
            if !sel.is_virtual_dir {
                let t = Text::new(self.ivars().state.borrow().settings.language);
                let qx = col_count as f64 * col_w;
                let ql = NSView::initWithFrame(
                    NSView::alloc(mtm),
                    CGRect::new(CGPoint::new(qx, 0.0), CGSize::new(ql_w, view_h)),
                );
                ql.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);

                let top_y = view_h - 150.0;
                let icon_img = if sel.is_image && Path::new(&sel.path).exists() {
                    NSImage::initWithContentsOfFile(NSImage::alloc(), &ns_string(&sel.path))
                        .unwrap_or_else(|| macos_entry_icon(&sel, 96.0))
                } else {
                    macos_entry_icon(&sel, 96.0)
                };
                let iv = make_icon_view(
                    mtm,
                    &icon_img,
                    CGRect::new(CGPoint::new(76.0, top_y.max(220.0)), CGSize::new(128.0, 128.0)),
                );
                ql.addSubview(&iv);

                let name_lbl = make_label(mtm, &sel.name, 14.0, true, false);
                name_lbl.setAlignment(NSTextAlignment::Center);
                name_lbl.setFrame(CGRect::new(
                    CGPoint::new(16.0, (top_y - 30.0).max(190.0)),
                    CGSize::new(248.0, 22.0),
                ));
                ql.addSubview(&name_lbl);

                let meta = format!(
                    "{} · {}\n{}",
                    sel.kind,
                    format_bytes(sel.size_bytes),
                    format_finder_date(&sel.modified_at, self.ivars().state.borrow().settings.language)
                );
                let meta_lbl = NSTextField::wrappingLabelWithString(&ns_string(&meta), mtm);
                meta_lbl.setAlignment(NSTextAlignment::Center);
                meta_lbl.setFont(Some(&NSFont::systemFontOfSize(11.5)));
                meta_lbl.setTextColor(Some(&NSColor::secondaryLabelColor()));
                meta_lbl.setFrame(CGRect::new(
                    CGPoint::new(16.0, (top_y - 72.0).max(148.0)),
                    CGSize::new(248.0, 36.0),
                ));
                ql.addSubview(&meta_lbl);

                if !sel.text_preview.is_empty() {
                    let prev = NSTextField::wrappingLabelWithString(&ns_string(&sel.text_preview), mtm);
                    prev.setFont(Some(&NSFont::systemFontOfSize(11.0)));
                    prev.setTextColor(Some(&NSColor::secondaryLabelColor()));
                    prev.setFrame(CGRect::new(
                        CGPoint::new(18.0, (top_y - 160.0).max(60.0)),
                        CGSize::new(244.0, 78.0),
                    ));
                    ql.addSubview(&prev);
                }

                let open_btn = unsafe {
                    NSButton::buttonWithTitle_target_action(
                        &ns_string(t.open()),
                        Some(self),
                        Some(sel!(onContextOpen:)),
                        mtm,
                    )
                };
                open_btn.setBezelStyle(NSBezelStyle::Push);
                open_btn.setFrame(CGRect::new(
                    CGPoint::new(24.0, (top_y - 200.0).max(20.0)),
                    CGSize::new(108.0, 28.0),
                ));
                ql.addSubview(&open_btn);

                let rev_btn = unsafe {
                    NSButton::buttonWithTitle_target_action(
                        &ns_string(t.reveal()),
                        Some(self),
                        Some(sel!(onContextReveal:)),
                        mtm,
                    )
                };
                rev_btn.setBezelStyle(NSBezelStyle::Push);
                rev_btn.setFrame(CGRect::new(
                    CGPoint::new(142.0, (top_y - 200.0).max(20.0)),
                    CGSize::new(118.0, 28.0),
                ));
                ql.addSubview(&rev_btn);

                doc.addSubview(&ql);
            }
        }

        hscroll.setDocumentView(Some(&doc));
        root.addSubview(&hscroll);

        self.ivars().state.borrow_mut().col_tables = new_tables.clone();
        for (ci, tbl) in new_tables.iter().enumerate() {
            tbl.reloadData();
            let sel_idx = {
                let st = self.ivars().state.borrow();
                st.columns.get(ci).and_then(|c| {
                    let sp = c.selected_path.as_deref()?;
                    c.entries.iter().position(|e| e.path == sp)
                })
            };
            if let Some(row_i) = sel_idx {
                let iset = NSIndexSet::indexSetWithIndex(row_i);
                tbl.selectRowIndexes_byExtendingSelection(&iset, false);
            }
        }
    }

    /// Native macOS Icons Grid View using real NSWorkspace file/folder icons
    fn build_native_icons_view(&self, mtm: MainThreadMarker, root: &NSView, bounds: CGRect) {
        let entries = self
            .ivars()
            .state
            .borrow()
            .columns
            .first()
            .map(|c| c.entries.clone())
            .unwrap_or_default();

        let safe_h = (bounds.size.height - 54.0).max(200.0);
        let safe_bounds = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(bounds.size.width, safe_h));
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), safe_bounds);
        scroll.setDrawsBackground(true);
        scroll.setBackgroundColor(&NSColor::textBackgroundColor());
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );

        let cell_w = 116.0_f64;
        let cell_h = 104.0_f64;
        let cols = ((bounds.size.width - 32.0) / cell_w).floor().max(2.0) as usize;
        let rows = (entries.len() + cols - 1) / cols.max(1);
        let doc_h = (rows as f64 * cell_h + 40.0).max(safe_h);

        let doc = NSView::initWithFrame(
            NSView::alloc(mtm),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(bounds.size.width, doc_h)),
        );
        doc.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);

        for (i, entry) in entries.iter().enumerate() {
            let r = i / cols;
            let c = i % cols;
            let x = 16.0 + c as f64 * cell_w;
            let y = doc_h - 24.0 - (r + 1) as f64 * cell_h;

            let icon = macos_entry_icon(entry, 56.0);
            let btn = unsafe {
                NSButton::buttonWithTitle_image_target_action(
                    &ns_string(""),
                    &icon,
                    Some(self),
                    Some(sel!(onIconItemClick:)),
                    mtm,
                )
            };
            btn.setBordered(false);
            btn.setTag(i as isize);
            btn.setFrame(CGRect::new(
                CGPoint::new(x + 24.0, y + 34.0),
                CGSize::new(64.0, 60.0),
            ));
            doc.addSubview(&btn);

            let lbl = make_label(mtm, &entry.name, 11.5, false, false);
            lbl.setAlignment(NSTextAlignment::Center);
            lbl.setFrame(CGRect::new(
                CGPoint::new(x + 4.0, y + 10.0),
                CGSize::new(cell_w - 8.0, 20.0),
            ));
            doc.addSubview(&lbl);
        }

        scroll.setDocumentView(Some(&doc));
        root.addSubview(&scroll);
    }

    /// Native AI Folder Structure Table View (Blueprint)
    fn build_blueprint_view(&self, mtm: MainThreadMarker, root: &NSView, bounds: CGRect) {
        let (t, evo_banner) = {
            let st = self.ivars().state.borrow();
            let banner = st
                .evolution_runs
                .first()
                .map(|r| format!("AI Auto-Evolution Gen {} · {}", r.generation, r.summary))
                .unwrap_or_else(|| {
                    format!(
                        "{} files · {} AI folders",
                        st.virtual_tree.total_files, st.virtual_tree.total_folders
                    )
                });
            (Text::new(st.settings.language), banner)
        };

        let top_safe = 56.0;
        let header_h = 84.0;
        let top_y = (bounds.size.height - top_safe - header_h).max(200.0);

        let sub = make_label(mtm, &evo_banner, 12.5, false, true);
        sub.setFrame(CGRect::new(
            CGPoint::new(18.0, top_y + 46.0),
            CGSize::new((bounds.size.width - 280.0).max(200.0), 20.0),
        ));
        sub.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        root.addSubview(&sub);

        let evo_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_string(t.evolve_now()),
                Some(self),
                Some(sel!(onEvolve:)),
                mtm,
            )
        };
        evo_btn.setBezelStyle(NSBezelStyle::Push);
        evo_btn.setFrame(CGRect::new(
            CGPoint::new(bounds.size.width - 122.0, top_y + 42.0),
            CGSize::new(106.0, 28.0),
        ));
        evo_btn.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        root.addSubview(&evo_btn);

        let md_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_string(t.copy_markdown()),
                Some(self),
                Some(sel!(onCopyMarkdown:)),
                mtm,
            )
        };
        md_btn.setBezelStyle(NSBezelStyle::Push);
        md_btn.setFrame(CGRect::new(
            CGPoint::new(bounds.size.width - 246.0, top_y + 42.0),
            CGSize::new(118.0, 28.0),
        ));
        md_btn.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        root.addSubview(&md_btn);

        // Inline Rename bar
        let ren_tf = NSTextField::initWithFrame(
            NSTextField::alloc(mtm),
            CGRect::new(CGPoint::new(18.0, top_y + 10.0), CGSize::new(280.0, 24.0)),
        );
        ren_tf.setPlaceholderString(Some(&ns_string("New AI folder path for selected row…")));
        ren_tf.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
        root.addSubview(&ren_tf);

        let ren_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_string(t.rename()),
                Some(self),
                Some(sel!(onRenameFolder:)),
                mtm,
            )
        };
        ren_btn.setBezelStyle(NSBezelStyle::Push);
        ren_btn.setFrame(CGRect::new(
            CGPoint::new(306.0, top_y + 8.0),
            CGSize::new(92.0, 28.0),
        ));
        ren_btn.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
        root.addSubview(&ren_btn);

        let scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(bounds.size.width, top_y)),
        );
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );

        let tbl = NSTableView::initWithFrame(
            NSTableView::alloc(mtm),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(bounds.size.width, top_y)),
        );
        tbl.setTag(TAG_BLUEPRINT);
        tbl.setStyle(NSTableViewStyle::Inset);
        tbl.setUsesAlternatingRowBackgroundColors(true);
        tbl.setRowHeight(26.0);

        for (id, title, w) in [
            ("project", t.th_project(), 130.0),
            ("path", t.th_path(), 260.0),
            ("files", t.th_files(), 64.0),
            ("cohesion", t.th_cohesion(), 80.0),
            ("rationale", t.th_rationale(), 260.0),
        ] {
            let col = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns_string(id));
            col.setTitle(&ns_string(title));
            col.setWidth(w);
            tbl.addTableColumn(&col);
        }

        unsafe {
            tbl.setDataSource(Some(ProtocolObject::from_ref(self)));
            tbl.setDelegate(Some(ProtocolObject::from_ref(self)));
            tbl.setTarget(Some(self));
            tbl.setDoubleAction(Some(sel!(onTableDoubleClick:)));
        }
        scroll.setDocumentView(Some(&tbl));
        root.addSubview(&scroll);

        {
            let mut st = self.ivars().state.borrow_mut();
            st.blueprint_table = Some(tbl.clone());
            st.rename_input = Some(ren_tf);
        }
        tbl.reloadData();
    }

    /// Native 4-Tab Settings & Tuning View (NSTabView + NSSlider + NSSegmentedControl + Audit Table)
    fn build_settings_view(&self, mtm: MainThreadMarker, root: &NSView, bounds: CGRect) {
        let draft = self.ivars().state.borrow().draft.clone();
        let t = Text::new(self.ivars().state.borrow().settings.language);

        // Bottom Save bar
        let bar_h = 48.0;
        let save_resync = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_string(t.save_resync()),
                Some(self),
                Some(sel!(onSaveResync:)),
                mtm,
            )
        };
        save_resync.setBezelStyle(NSBezelStyle::Push);
        save_resync.setKeyEquivalent(&ns_string("\r"));
        save_resync.setFrame(CGRect::new(
            CGPoint::new(bounds.size.width - 166.0, 10.0),
            CGSize::new(148.0, 28.0),
        ));
        save_resync.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        root.addSubview(&save_resync);

        let save_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_string(t.save_settings()),
                Some(self),
                Some(sel!(onSaveSettings:)),
                mtm,
            )
        };
        save_btn.setBezelStyle(NSBezelStyle::Push);
        save_btn.setFrame(CGRect::new(
            CGPoint::new(bounds.size.width - 294.0, 10.0),
            CGSize::new(120.0, 28.0),
        ));
        save_btn.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        root.addSubview(&save_btn);

        // Native macOS NSTabView (respects 54px macOS 26 Unified Toolbar safe area!)
        let top_safe = 56.0;
        let tab_rect = CGRect::new(
            CGPoint::new(16.0, bar_h),
            CGSize::new(
                (bounds.size.width - 32.0).max(400.0),
                (bounds.size.height - bar_h - top_safe - 10.0).max(300.0),
            ),
        );
        let tab_view = NSTabView::initWithFrame(NSTabView::alloc(mtm), tab_rect);
        tab_view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        let inner = CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(tab_rect.size.width - 20.0, tab_rect.size.height - 44.0),
        );

        // ---- TAB 1: Folders & File Count Audit ----
        let tab1 = unsafe { NSTabViewItem::initWithIdentifier(NSTabViewItem::alloc(), None) };
        tab1.setLabel(&ns_string(t.tab_audit()));
        let v1 = NSView::initWithFrame(NSView::alloc(mtm), inner);
        let top1 = inner.size.height - 42.0;

        let summary_lbl = make_label(mtm, "Auditing disk counts vs Smart Finder DB…", 12.5, false, true);
        summary_lbl.setFrame(CGRect::new(
            CGPoint::new(12.0, top1 + 10.0),
            CGSize::new(420.0, 20.0),
        ));
        summary_lbl.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        v1.addSubview(&summary_lbl);

        let recheck_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_string(t.recheck_counts()),
                Some(self),
                Some(sel!(onRecheckAudit:)),
                mtm,
            )
        };
        recheck_btn.setBezelStyle(NSBezelStyle::Push);
        recheck_btn.setFrame(CGRect::new(
            CGPoint::new(inner.size.width - 134.0, top1 + 6.0),
            CGSize::new(122.0, 28.0),
        ));
        recheck_btn.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        v1.addSubview(&recheck_btn);

        let add_f_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_string(t.add_folder()),
                Some(self),
                Some(sel!(onAddFolder:)),
                mtm,
            )
        };
        add_f_btn.setBezelStyle(NSBezelStyle::Push);
        add_f_btn.setFrame(CGRect::new(
            CGPoint::new(inner.size.width - 246.0, top1 + 6.0),
            CGSize::new(104.0, 28.0),
        ));
        add_f_btn.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        v1.addSubview(&add_f_btn);

        let priv_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_string(t.open_mac_privacy()),
                Some(self),
                Some(sel!(onOpenPrivacy:)),
                mtm,
            )
        };
        priv_btn.setBezelStyle(NSBezelStyle::Push);
        priv_btn.setFrame(CGRect::new(CGPoint::new(12.0, 8.0), CGSize::new(220.0, 28.0)));
        v1.addSubview(&priv_btn);

        let audit_scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            CGRect::new(
                CGPoint::new(8.0, 44.0),
                CGSize::new(inner.size.width - 16.0, (top1 - 48.0).max(120.0)),
            ),
        );
        audit_scroll.setHasVerticalScroller(true);
        audit_scroll.setAutohidesScrollers(true);
        audit_scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        let audit_tbl = NSTableView::initWithFrame(
            NSTableView::alloc(mtm),
            CGRect::new(
                CGPoint::new(0.0, 0.0),
                CGSize::new(inner.size.width - 16.0, (top1 - 48.0).max(120.0)),
            ),
        );
        audit_tbl.setTag(TAG_AUDIT);
        audit_tbl.setStyle(NSTableViewStyle::Inset);
        audit_tbl.setUsesAlternatingRowBackgroundColors(true);
        audit_tbl.setRowHeight(24.0);
        for (id, title, w) in [
            ("folder", "Folder", 160.0),
            ("top", "Disk (Top)", 90.0),
            ("total", "Disk (Total)", 100.0),
            ("git", "Git", 60.0),
            ("db", "In DB", 80.0),
            ("status", "Status", 160.0),
        ] {
            let col = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns_string(id));
            col.setTitle(&ns_string(title));
            col.setWidth(w);
            audit_tbl.addTableColumn(&col);
        }
        unsafe {
            audit_tbl.setDataSource(Some(ProtocolObject::from_ref(self)));
            audit_tbl.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        audit_scroll.setDocumentView(Some(&audit_tbl));
        v1.addSubview(&audit_scroll);
        tab1.setView(Some(&v1));
        tab_view.addTabViewItem(&tab1);

        // ---- TAB 2: AI & Clustering Tuning ----
        let tab2 = unsafe { NSTabViewItem::initWithIdentifier(NSTabViewItem::alloc(), None) };
        tab2.setLabel(&ns_string(t.tab_tuning()));
        let v2 = NSView::initWithFrame(NSView::alloc(mtm), inner);
        let mut y = inner.size.height - 44.0;

        let l1 = make_label(mtm, t.max_files_label(), 13.0, false, false);
        l1.setFrame(CGRect::new(CGPoint::new(20.0, y), CGSize::new(210.0, 20.0)));
        v2.addSubview(&l1);
        let s1 = unsafe {
            NSSlider::sliderWithValue_minValue_maxValue_target_action(
                draft.max_indexed_files as f64,
                500.0,
                20_000.0,
                Some(self),
                Some(sel!(onMaxFilesSlider:)),
                mtm,
            )
        };
        s1.setFrame(CGRect::new(CGPoint::new(240.0, y), CGSize::new(240.0, 20.0)));
        v2.addSubview(&s1);
        let v1_lbl = make_label(mtm, &format!("{}", draft.max_indexed_files), 12.5, true, false);
        v1_lbl.setFrame(CGRect::new(CGPoint::new(492.0, y), CGSize::new(80.0, 20.0)));
        v2.addSubview(&v1_lbl);
        y -= 40.0;

        let l2 = make_label(mtm, t.auto_threshold_label(), 13.0, false, false);
        l2.setFrame(CGRect::new(CGPoint::new(20.0, y), CGSize::new(210.0, 20.0)));
        v2.addSubview(&l2);
        let s2 = unsafe {
            NSSlider::sliderWithValue_minValue_maxValue_target_action(
                draft.auto_threshold as f64,
                50.0,
                95.0,
                Some(self),
                Some(sel!(onThresholdSlider:)),
                mtm,
            )
        };
        s2.setFrame(CGRect::new(CGPoint::new(240.0, y), CGSize::new(240.0, 20.0)));
        v2.addSubview(&s2);
        let v2_lbl = make_label(mtm, &format!("{:.0}", draft.auto_threshold), 12.5, true, false);
        v2_lbl.setFrame(CGRect::new(CGPoint::new(492.0, y), CGSize::new(80.0, 20.0)));
        v2.addSubview(&v2_lbl);
        y -= 40.0;

        let l3 = make_label(mtm, t.evo_interval_label(), 13.0, false, false);
        l3.setFrame(CGRect::new(CGPoint::new(20.0, y), CGSize::new(210.0, 20.0)));
        v2.addSubview(&l3);
        let s3 = unsafe {
            NSSlider::sliderWithValue_minValue_maxValue_target_action(
                draft.evolution_interval_minutes as f64,
                0.0,
                60.0,
                Some(self),
                Some(sel!(onEvoIntervalSlider:)),
                mtm,
            )
        };
        s3.setFrame(CGRect::new(CGPoint::new(240.0, y), CGSize::new(240.0, 20.0)));
        v2.addSubview(&s3);
        let v3_lbl = make_label(
            mtm,
            &format!("{} min", draft.evolution_interval_minutes),
            12.5,
            true,
            false,
        );
        v3_lbl.setFrame(CGRect::new(CGPoint::new(492.0, y), CGSize::new(80.0, 20.0)));
        v2.addSubview(&v3_lbl);
        y -= 44.0;

        let l4 = make_label(mtm, t.granularity_label(), 13.0, false, false);
        l4.setFrame(CGRect::new(CGPoint::new(20.0, y), CGSize::new(210.0, 22.0)));
        v2.addSubview(&l4);
        let glbls = NSArray::from_retained_slice(&[
            ns_string("Compact"),
            ns_string("Balanced"),
            ns_string("Detailed"),
        ]);
        let gseg = unsafe {
            NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                &glbls,
                NSSegmentSwitchTracking::SelectOne,
                Some(self),
                Some(sel!(onGranularityChanged:)),
                mtm,
            )
        };
        gseg.setSelectedSegment(match draft.cluster_granularity {
            ClusterGranularity::Compact => 0,
            ClusterGranularity::Balanced => 1,
            ClusterGranularity::Detailed => 2,
        });
        gseg.setFrame(CGRect::new(CGPoint::new(240.0, y), CGSize::new(260.0, 26.0)));
        v2.addSubview(&gseg);
        y -= 44.0;

        let git_cb = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &ns_string(t.group_git_label()),
                Some(self),
                Some(sel!(onToggleCheck:)),
                mtm,
            )
        };
        git_cb.setTag(1);
        git_cb.setState(if draft.group_git_projects {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        git_cb.setFrame(CGRect::new(CGPoint::new(20.0, y), CGSize::new(560.0, 24.0)));
        v2.addSubview(&git_cb);

        tab2.setView(Some(&v2));
        tab_view.addTabViewItem(&tab2);

        // ---- TAB 3: Project Folders Taxonomy ----
        let tab3 = unsafe { NSTabViewItem::initWithIdentifier(NSTabViewItem::alloc(), None) };
        tab3.setLabel(&ns_string(t.tab_taxonomy()));
        let v3 = NSView::initWithFrame(NSView::alloc(mtm), inner);

        let tax_scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            CGRect::new(
                CGPoint::new(8.0, 48.0),
                CGSize::new(inner.size.width - 16.0, (inner.size.height - 56.0).max(140.0)),
            ),
        );
        tax_scroll.setHasVerticalScroller(true);
        tax_scroll.setAutohidesScrollers(true);
        tax_scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        let tax_tbl = NSTableView::initWithFrame(
            NSTableView::alloc(mtm),
            CGRect::new(
                CGPoint::new(0.0, 0.0),
                CGSize::new(inner.size.width - 16.0, (inner.size.height - 56.0).max(140.0)),
            ),
        );
        tax_tbl.setTag(TAG_TAXONOMY);
        tax_tbl.setStyle(NSTableViewStyle::Inset);
        tax_tbl.setUsesAlternatingRowBackgroundColors(true);
        tax_tbl.setRowHeight(24.0);
        for (id, title, w) in [("folder", "Project Folder", 220.0), ("keywords", "Keywords", 420.0)] {
            let col = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns_string(id));
            col.setTitle(&ns_string(title));
            col.setWidth(w);
            tax_tbl.addTableColumn(&col);
        }
        unsafe {
            tax_tbl.setDataSource(Some(ProtocolObject::from_ref(self)));
            tax_tbl.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        tax_scroll.setDocumentView(Some(&tax_tbl));
        v3.addSubview(&tax_scroll);

        let cf_in = NSTextField::initWithFrame(
            NSTextField::alloc(mtm),
            CGRect::new(CGPoint::new(10.0, 12.0), CGSize::new(200.0, 24.0)),
        );
        cf_in.setPlaceholderString(Some(&ns_string("05. Research/Papers")));
        v3.addSubview(&cf_in);

        let kw_in = NSTextField::initWithFrame(
            NSTextField::alloc(mtm),
            CGRect::new(CGPoint::new(218.0, 12.0), CGSize::new(240.0, 24.0)),
        );
        kw_in.setPlaceholderString(Some(&ns_string("arxiv, paper, benchmark")));
        v3.addSubview(&kw_in);

        let add_cat = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_string("+ Add"),
                Some(self),
                Some(sel!(onAddCategory:)),
                mtm,
            )
        };
        add_cat.setBezelStyle(NSBezelStyle::Push);
        add_cat.setFrame(CGRect::new(CGPoint::new(466.0, 10.0), CGSize::new(76.0, 28.0)));
        v3.addSubview(&add_cat);

        let rem_cat = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_string("Remove Selected"),
                Some(self),
                Some(sel!(onRemoveCategory:)),
                mtm,
            )
        };
        rem_cat.setBezelStyle(NSBezelStyle::Push);
        rem_cat.setFrame(CGRect::new(CGPoint::new(548.0, 10.0), CGSize::new(132.0, 28.0)));
        v3.addSubview(&rem_cat);

        tab3.setView(Some(&v3));
        tab_view.addTabViewItem(&tab3);

        // ---- TAB 4: General · Models · Safety ----
        let tab4 = unsafe { NSTabViewItem::initWithIdentifier(NSTabViewItem::alloc(), None) };
        tab4.setLabel(&ns_string(t.tab_general()));
        let v4 = NSView::initWithFrame(NSView::alloc(mtm), inner);
        let mut gy = inner.size.height - 44.0;

        let lang_l = make_label(mtm, t.language_label(), 13.0, true, false);
        lang_l.setFrame(CGRect::new(CGPoint::new(20.0, gy), CGSize::new(180.0, 22.0)));
        v4.addSubview(&lang_l);
        let llbls = NSArray::from_retained_slice(&[ns_string("English (Default)"), ns_string("한국어")]);
        let lseg = unsafe {
            NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                &llbls,
                NSSegmentSwitchTracking::SelectOne,
                Some(self),
                Some(sel!(onLanguageChanged:)),
                mtm,
            )
        };
        lseg.setSelectedSegment(if draft.language == AppLanguage::Ko { 1 } else { 0 });
        lseg.setFrame(CGRect::new(CGPoint::new(210.0, gy), CGSize::new(230.0, 26.0)));
        v4.addSubview(&lseg);
        gy -= 48.0;

        let url_l = make_label(mtm, "Ollama URL (Local / Tailscale):", 12.5, false, false);
        url_l.setFrame(CGRect::new(CGPoint::new(20.0, gy), CGSize::new(210.0, 22.0)));
        v4.addSubview(&url_l);
        let url_tf = NSTextField::initWithFrame(
            NSTextField::alloc(mtm),
            CGRect::new(CGPoint::new(236.0, gy), CGSize::new(280.0, 24.0)),
        );
        url_tf.setStringValue(&ns_string(&draft.ai.ollama_base_url));
        v4.addSubview(&url_tf);
        gy -= 36.0;

        let mod_l = make_label(mtm, "Ollama Model:", 12.5, false, false);
        mod_l.setFrame(CGRect::new(CGPoint::new(20.0, gy), CGSize::new(210.0, 22.0)));
        v4.addSubview(&mod_l);
        let mod_tf = NSTextField::initWithFrame(
            NSTextField::alloc(mtm),
            CGRect::new(CGPoint::new(236.0, gy), CGSize::new(220.0, 24.0)),
        );
        mod_tf.setStringValue(&ns_string(&draft.ai.llm_model));
        v4.addSubview(&mod_tf);
        gy -= 46.0;

        for (tag, title, checked) in [
            (2, "Exclude .env, private keys, tokens, .ssh, .aws", draft.safety.exclude_sensitive_content),
            (3, "Never move files inside .git repositories", draft.safety.protect_git_repos),
            (4, "Treat iCloud / OneDrive / Dropbox as read-only", draft.safety.protect_sync_folders),
            (5, "Allow external non-private AI endpoints (Default: OFF)", draft.safety.allow_external_api),
        ] {
            let cb = unsafe {
                NSButton::checkboxWithTitle_target_action(
                    &ns_string(title),
                    Some(self),
                    Some(sel!(onToggleCheck:)),
                    mtm,
                )
            };
            cb.setTag(tag);
            cb.setState(if checked {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            cb.setFrame(CGRect::new(CGPoint::new(20.0, gy), CGSize::new(520.0, 22.0)));
            v4.addSubview(&cb);
            gy -= 30.0;
        }

        tab4.setView(Some(&v4));
        tab_view.addTabViewItem(&tab4);

        root.addSubview(&tab_view);

        {
            let mut st = self.ivars().state.borrow_mut();
            st.audit_table = Some(audit_tbl.clone());
            st.audit_summary_label = Some(summary_lbl);
            st.taxonomy_table = Some(tax_tbl.clone());
            st.max_files_val_label = Some(v1_lbl);
            st.threshold_val_label = Some(v2_lbl);
            st.evo_val_label = Some(v3_lbl);
            st.new_cat_folder_input = Some(cf_in);
            st.new_cat_kw_input = Some(kw_in);
            st.ollama_url_input = Some(url_tf);
            st.ollama_model_input = Some(mod_tf);
        }

        audit_tbl.reloadData();
        tax_tbl.reloadData();
        let (rep_opt, lbl_opt) = {
            let st = self.ivars().state.borrow();
            (st.audit_report.clone(), st.audit_summary_label.clone())
        };
        if let (Some(rep), Some(lbl)) = (rep_opt, lbl_opt) {
            lbl.setStringValue(&ns_string(&format!(
                "Indexed in DB: {}  ·  In AI Tree: {}  ·  Max Limit: {}",
                rep.total_db_files, rep.total_virtual_tree_files, rep.max_indexed_files
            )));
        }
    }
    fn capture_window_snapshot(&self, out_path: &str) {
        let win_opt = self.ivars().state.borrow().window.clone();
        let Some(win) = win_opt else {
            return;
        };
        let target_view: Option<Retained<NSView>> = win
            .contentView()
            .and_then(|cv| unsafe { cv.superview() }.or(Some(cv)));
        let Some(view) = target_view else {
            return;
        };
        view.layoutSubtreeIfNeeded();
        let bounds = view.bounds();
        if let Some(rep) = view.bitmapImageRepForCachingDisplayInRect(bounds) {
            view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
            let props: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::new();
            if let Some(png_data) =
                unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &props) }
            {
                let _ = std::fs::write(out_path, unsafe { png_data.as_bytes_unchecked() });
            }
        }
    }
}

pub fn run_native_app() {
    let mtm = MainThreadMarker::new().expect("Smart Finder must launch on the macOS main thread");
    // Permanently disable macOS crash-restore modal alert ("reopen windows?")
    let ud = NSUserDefaults::standardUserDefaults();
    ud.setBool_forKey(true, &ns_string("ApplePersistenceIgnoreState"));
    ud.setBool_forKey(false, &ns_string("NSQuitAlwaysKeepsWindows"));

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

    let controller = SmartFinderController::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*controller)));
    app.run();
}
