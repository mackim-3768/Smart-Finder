use smart_finder::audit::audit_counts;
use smart_finder::db::ProfileDatabase;
use smart_finder::ui::SmartFinderApp;
use std::env;

fn load_app_icon() -> Option<egui::IconData> {
    let icon_bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(icon_bytes).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|a| a == "--audit") {
        let db = ProfileDatabase::new("work");
        let settings = db.load_settings();
        let rep = audit_counts(&settings, &db);
        println!(
            "{}",
            serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into())
        );
        return Ok(());
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Smart Finder")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([860.0, 520.0])
        .with_fullsize_content_view(true)
        .with_title_shown(false)
        .with_titlebar_shown(false);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Smart Finder",
        native_options,
        Box::new(|cc| Ok(Box::new(SmartFinderApp::new(cc)))),
    )
}
