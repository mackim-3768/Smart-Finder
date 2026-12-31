use smart_finder::audit::audit_counts;
use smart_finder::db::ProfileDatabase;
use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|a| a == "--audit") {
        let db = ProfileDatabase::new("work");
        let settings = db.load_settings();
        let rep = audit_counts(&settings, &db);
        println!(
            "{}",
            serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into())
        );
        return;
    }

    smart_finder::ui::run_native_app();
}
