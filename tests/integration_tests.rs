use smart_finder::audit::audit_counts;
use smart_finder::config::{is_local_or_private_url, AppLanguage, TidySettings};
use smart_finder::db::ProfileDatabase;
use smart_finder::dedup::extract_base_title;
use smart_finder::evolution::run_evolution_pass;
use smart_finder::extractors::extract_file_content;
use smart_finder::models::RootAuditStatus;
use smart_finder::rag::rag_query;
use smart_finder::safety::{
    check_file_exclusion, is_executable_file, is_hidden_cache_path, is_sensitive_file,
    normalize_text_nfc, sanitize_relative_folder,
};
use smart_finder::scanner::scan_directory;
use smart_finder::virtual_tree::{
    build_virtual_tree, list_virtual_folder, rename_virtual_folder,
};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn make_test_db(tmp: &TempDir) -> ProfileDatabase {
    ProfileDatabase::open_at(tmp.path().join("_db").join("smart_finder.db"), "test")
}

fn create_zip_fixture(path: &Path, entries: &[(&str, &str)]) {
    let f = File::create(path).unwrap();
    let mut zw = ZipWriter::new(f);
    let opts = SimpleFileOptions::default();
    for (name, body) in entries {
        zw.start_file(*name, opts).unwrap();
        zw.write_all(body.as_bytes()).unwrap();
    }
    zw.finish().unwrap();
}

#[test]
fn test_safety_guardrails_and_ml_allowlist() {
    let tmp = TempDir::new().unwrap();
    let settings = TidySettings::default_for_profile("work");

    let env_file = tmp.path().join(".env");
    fs::write(&env_file, "SECRET=123").unwrap();
    assert!(is_sensitive_file(&env_file));

    let pem_file = tmp.path().join("prod.pem");
    fs::write(&pem_file, "-----BEGIN PRIVATE KEY-----").unwrap();
    assert!(is_sensitive_file(&pem_file));

    let token_file = tmp.path().join("token.json");
    fs::write(&token_file, "{\"access_token\":\"abc\"}").unwrap();
    assert!(is_sensitive_file(&token_file));

    // ML tokenizer files must NOT be false-positive blocked
    let tok_ml = tmp.path().join("tokenizer.json");
    fs::write(&tok_ml, "{\"model\":{\"vocab\":{}}}").unwrap();
    assert!(!is_sensitive_file(&tok_ml));
    assert!(check_file_exclusion(&tok_ml, &settings.safety, false).is_none());

    let tok_cfg = tmp.path().join("tokenizer_config.json");
    fs::write(&tok_cfg, "{\"model_max_length\":512}").unwrap();
    assert!(!is_sensitive_file(&tok_cfg));

    // Local / private network URL enforcement
    assert!(is_local_or_private_url("http://127.0.0.1:11434"));
    assert!(is_local_or_private_url("http://localhost:11434"));
    assert!(is_local_or_private_url("http://100.64.0.10:11434"));
    assert!(is_local_or_private_url("http://my-rtx.tailnet.ts.net:11434"));
    assert!(!is_local_or_private_url("http://0.0.0.0:11434"));
    assert!(!is_local_or_private_url("https://api.openai.com/v1"));
    assert!(!is_local_or_private_url("http://8.8.8.8:11434"));

    // Executable blocking
    let sh_file = tmp.path().join("deploy.sh");
    fs::write(&sh_file, "#!/bin/sh\necho hi\n").unwrap();
    assert!(is_executable_file(&sh_file));

    let txt_file = tmp.path().join("notes.txt");
    fs::write(&txt_file, "hello").unwrap();
    assert!(!is_executable_file(&txt_file));

    // Hidden cache path detection
    assert!(is_hidden_cache_path(Path::new(
        "/Users/admin/.agent-browser/cache/test.png"
    )));
    assert!(is_hidden_cache_path(Path::new(
        "/Users/admin/.android/adbkey"
    )));
    assert!(!is_hidden_cache_path(Path::new(
        "/Users/admin/Documents/report.pdf"
    )));

    // NFC normalization & relative folder sanitization
    let nfd = "\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af}";
    assert_eq!(normalize_text_nfc(nfd), "한글");
    assert_eq!(
        sanitize_relative_folder("../../ThunderSoft//AI Portal/../Meetings"),
        "ThunderSoft/AI Portal/Meetings"
    );
}

#[test]
fn test_pure_rust_extractors_docx_pptx_xlsx_hwpx_image() {
    let tmp = TempDir::new().unwrap();

    // DOCX
    let docx = tmp.path().join("meeting.docx");
    create_zip_fixture(
        &docx,
        &[(
            "word/document.xml",
            r#"<?xml version="1.0"?><w:document><w:body><w:p><w:r><w:t>Samsung S.LSI ASA AWS Migration Plan</w:t></w:r></w:p></w:body></w:document>"#,
        )],
    );
    let ex_docx = extract_file_content(&docx);
    assert_eq!(ex_docx.method, "rust-docx-xml");
    assert!(ex_docx.text.contains("Samsung S.LSI ASA AWS Migration Plan"));

    // PPTX
    let pptx = tmp.path().join("portal.pptx");
    create_zip_fixture(
        &pptx,
        &[(
            "ppt/slides/slide1.xml",
            r#"<?xml version="1.0"?><p:sld><a:t>Exynos AI Portal Roadmap</a:t></p:sld>"#,
        )],
    );
    let ex_pptx = extract_file_content(&pptx);
    assert_eq!(ex_pptx.method, "rust-pptx-xml");
    assert!(ex_pptx.text.contains("Exynos AI Portal Roadmap"));

    // XLSX
    let xlsx = tmp.path().join("pqc.xlsx");
    create_zip_fixture(
        &xlsx,
        &[
            (
                "xl/workbook.xml",
                r#"<workbook><sheets><sheet name="PQC_Inventory" sheetId="1"/></sheets></workbook>"#,
            ),
            (
                "xl/sharedStrings.xml",
                r#"<sst><si><t>Post-Quantum Cryptography Asset Audit</t></si></sst>"#,
            ),
        ],
    );
    let ex_xlsx = extract_file_content(&xlsx);
    assert_eq!(ex_xlsx.method, "rust-xlsx-xml");
    assert!(ex_xlsx.text.contains("PQC_Inventory"));
    assert!(ex_xlsx.text.contains("Post-Quantum Cryptography"));

    // HWPX
    let hwpx = tmp.path().join("proposal.hwpx");
    create_zip_fixture(
        &hwpx,
        &[(
            "Contents/section0.xml",
            r#"<hs:sec><hp:t>와이온랩 케어라이트 학교폭력 예방 AI 제안서</hp:t></hs:sec>"#,
        )],
    );
    let ex_hwpx = extract_file_content(&hwpx);
    assert_eq!(ex_hwpx.method, "rust-hwpx-xml");
    assert!(ex_hwpx.text.contains("와이온랩"));

    // PNG + 64-bit dHash
    let png = tmp.path().join("sample.png");
    let mut img = image::RgbImage::new(32, 32);
    for (x, y, px) in img.enumerate_pixels_mut() {
        *px = image::Rgb([(x * 8) as u8, (y * 8) as u8, 128]);
    }
    img.save(&png).unwrap();
    let ex_img = extract_file_content(&png);
    assert_eq!(ex_img.mime_group, "image");
    assert!(ex_img.perceptual_hash.is_some());
    assert_eq!(ex_img.perceptual_hash.as_ref().unwrap().len(), 16);
}

#[test]
fn test_bfs_scanner_git_project_grouping_large_files_and_hidden_exclusion() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("workspace");
    fs::create_dir_all(&root).unwrap();

    // 1) Git project with 12 source files and embedded token in .git/config
    let repo = root.join("devicefarm-cli");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::write(
        repo.join(".git").join("config"),
        "[remote \"origin\"]\n\turl = https://user:ghp_SUPERSECRETTOKEN999@github.com/org/devicefarm-cli.git\n",
    )
    .unwrap();
    fs::write(
        repo.join("README.md"),
        "# DeviceFarm CLI\nSamsung Exynos Device Farm release tool\n",
    )
    .unwrap();
    for i in 0..12 {
        fs::write(repo.join(format!("mod_{i}.py")), format!("def fn_{i}(): pass\n")).unwrap();
    }

    // 2) Hidden dot-directory cache (must be excluded)
    let hidden_cache = root.join(".agent-browser").join("cache");
    fs::create_dir_all(&hidden_cache).unwrap();
    fs::write(hidden_cache.join("junk.txt"), "cached browser artifact").unwrap();

    // 3) Large file (> max_file_size_mb = 1 MB for test)
    let big_file = root.join("sdk-bundle.bin");
    fs::write(&big_file, vec![0xABu8; 1_200_000]).unwrap();

    // 4) Normal document
    fs::write(
        root.join("notes.md"),
        "Samsung ASA AWS migration checklist and security review",
    )
    .unwrap();

    let db = make_test_db(&tmp);
    let mut settings = TidySettings::default_for_profile("test");
    settings.safety.max_file_size_mb = 1;
    settings.group_git_projects = true;
    settings.watched_source_dirs = vec![root.to_string_lossy().to_string()];

    let (records, summary) = scan_directory(&root, &settings, &db, true, 500, true);

    // Must contain: 1 git_project + 1 large file + 1 normal md = 3 records
    // Must NOT unpack mod_0.py..mod_11.py, must NOT include .agent-browser/cache/junk.txt
    assert_eq!(records.len(), 3, "records: {:?}", records.iter().map(|r| &r.filename).collect::<Vec<_>>());
    assert_eq!(summary.total_indexed, 3);

    let git_rec = records
        .iter()
        .find(|r| r.mime_group == "git_project")
        .expect("git project record missing");
    assert!(git_rec.is_readonly_source);
    assert!(git_rec.extracted_text.contains("org/devicefarm-cli"));
    assert!(
        !git_rec.extracted_text.contains("ghp_SUPERSECRETTOKEN999"),
        "Git remote credentials leaked!"
    );
    assert!(records.iter().all(|r| !r.filename.starts_with("mod_")));
    assert!(records.iter().all(|r| !r.path.contains(".agent-browser")));

    let big_rec = records
        .iter()
        .find(|r| r.filename == "sdk-bundle.bin")
        .expect("large file should be metadata indexed");
    assert_eq!(big_rec.extraction_method, "large_file_metadata");

    // Count audit parity verification
    let audit = audit_counts(&settings, &db);
    assert_eq!(audit.roots.len(), 1);
    assert_eq!(audit.roots[0].status, RootAuditStatus::Ok);
    assert_eq!(audit.roots[0].disk_git_projects, 1);
    assert_eq!(audit.roots[0].disk_indexable_files, 3); // 2 regular/large files + 1 git project = 3 total indexed
    assert_eq!(audit.roots[0].indexed_in_db, 3);
}

#[test]
fn test_virtual_tree_classification_dedup_versions_evolution_and_rag() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("downloads");
    fs::create_dir_all(&root).unwrap();

    // Two similarly named meeting notes with completely different content
    fs::write(
        root.join("회의록_A.txt"),
        "삼성전자 S.LSI ASA AWS 이관 및 Device Farm 보안점검 회의록입니다.",
    )
    .unwrap();
    fs::write(
        root.join("회의록_B.txt"),
        "와이온랩 Care-Light 학교폭력 예방 AI 제안서 및 돌봄 사업기획 회의록입니다.",
    )
    .unwrap();

    // Versioned files + exact duplicate
    let v1_body = "Exynos AI Portal Architecture Improvement Proposal Version 1";
    let v2_body = "Exynos AI Portal Architecture Improvement Proposal Version 2 Updated Slides";
    fs::write(root.join("Portal_개선안.txt"), v1_body).unwrap();
    fs::write(root.join("Portal_개선안_v2.txt"), v2_body).unwrap();
    fs::write(root.join("Portal_개선안_v2(1).txt"), v2_body).unwrap(); // exact duplicate

    // Git project folder
    let repo = root.join("smart-tool");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::write(repo.join("README.md"), "# Smart Tool\nCLI SDK development utility").unwrap();

    // Ambiguous files to test clustering/review & evolution
    fs::write(
        root.join("quantum_note_1.txt"),
        "Quantum lattice benchmark measurements for embedded chip evaluation",
    )
    .unwrap();
    fs::write(
        root.join("quantum_note_2.txt"),
        "Quantum lattice benchmark results and latency evaluation report",
    )
    .unwrap();

    let db = make_test_db(&tmp);
    let mut settings = TidySettings::default_for_profile("test");
    settings.watched_source_dirs = vec![root.to_string_lossy().to_string()];
    settings.language = AppLanguage::En;
    db.save_settings(&settings).unwrap();
    let loaded_settings = db.load_settings();
    assert_eq!(loaded_settings.language, AppLanguage::En);
    assert_eq!(loaded_settings.max_indexed_files, 10_000);

    let snap = build_virtual_tree(&settings, &db, Some(&[root.clone()]), "hybrid", None);
    assert_eq!(snap.total_files, 8);
    assert!(snap.tree_markdown.contains("AI Virtual Folder Tree Structure"));

    // Strictly 3 clean top-level roots only (MacKim / ThunderSoft / YOnLab) — zero Auto Clusters or Review
    for root_node in &snap.tree_nodes {
        assert!(
            matches!(root_node.name.as_str(), "MacKim" | "ThunderSoft" | "YOnLab"),
            "Unexpected top-level root folder: {}",
            root_node.name
        );
        assert!(!root_node.name.contains("Auto Clusters"));
        assert!(!root_node.name.contains("Review"));
    }

    // Content-based separation of 회의록_A vs 회의록_B
    let m_a = snap.mappings.iter().find(|m| m.filename == "회의록_A.txt").unwrap();
    let m_b = snap.mappings.iter().find(|m| m.filename == "회의록_B.txt").unwrap();
    assert!(
        m_a.virtual_folder.starts_with("ThunderSoft"),
        "expected ThunderSoft, got {}",
        m_a.virtual_folder
    );
    assert!(
        m_b.virtual_folder.starts_with("YOnLab"),
        "expected YOnLab, got {}",
        m_b.virtual_folder
    );

    // Exact duplicate separated into {ProjectRoot}/Duplicates
    let dup_count = snap.mappings.iter().filter(|m| m.is_duplicate).count();
    assert_eq!(dup_count, 1);
    let dup_item = snap.mappings.iter().find(|m| m.is_duplicate).unwrap();
    assert!(dup_item.virtual_folder.ends_with("/Duplicates"));

    // Version base title extraction (underscores normalized to spaces)
    assert_eq!(extract_base_title("Portal_개선안_v2(1).pptx"), "Portal 개선안");
    assert_eq!(extract_base_title("제안서_최종_진짜최종.pptx"), "제안서");

    // Git project appears as directory in virtual folder listing
    let git_mapping = snap
        .mappings
        .iter()
        .find(|m| m.mime_group == "git_project")
        .unwrap();
    let entries = list_virtual_folder(&snap, &git_mapping.virtual_folder);
    let git_entry = entries.iter().find(|e| e.name == "smart-tool").unwrap();
    assert!(git_entry.is_dir);
    assert!(git_entry.is_git_project);
    assert_eq!(git_entry.kind, "Git Project");

    // Rename virtual folder -> sets manual_override = true
    let renamed = rename_virtual_folder(&settings, &db, &m_b.virtual_folder, "YOnLab/CareLight-Custom");
    let m_b_after = renamed
        .mappings
        .iter()
        .find(|m| m.filename == "회의록_B.txt")
        .unwrap();
    assert_eq!(m_b_after.virtual_folder, "YOnLab/CareLight-Custom");
    assert!(m_b_after.manual_override);

    // Evolution pass preserves manual_override and records generation history
    let (evo, post_evo_snap) = run_evolution_pass(&settings, &db, 40);
    assert_eq!(evo.generation, 1);
    let runs = db.list_evolution_runs(5);
    assert_eq!(runs.len(), 1);
    let m_b_post = post_evo_snap
        .mappings
        .iter()
        .find(|m| m.filename == "회의록_B.txt")
        .unwrap();
    assert_eq!(
        m_b_post.virtual_folder, "YOnLab/CareLight-Custom",
        "Evolution must never overwrite manual_override!"
    );

    // Local RAG search with Korean & English queries
    let rag_kr = rag_query("삼성 ASA AWS 이관 회의록", &settings, &db, 5, None);
    assert!(!rag_kr.citations.is_empty());
    assert!(rag_kr.answer.contains("[1]"));
    assert_eq!(rag_kr.citations[0].filename, "회의록_A.txt");

    let rag_en = rag_query("Exynos AI Portal Architecture", &settings, &db, 5, None);
    assert!(!rag_en.citations.is_empty());
    assert!(rag_en.citations[0].filename.starts_with("Portal_개선안"));
}

#[test]
fn test_i18n_en_default_and_ko_switch() {
    use smart_finder::i18n::Text;
    let en = Text::new(AppLanguage::En);
    let ko = Text::new(AppLanguage::Ko);
    assert!(en.more_settings().contains("Settings"));
    assert!(ko.more_settings().contains("설정"));
    assert_ne!(en.ai_folders(), ko.ai_folders());
    assert_ne!(en.tab_audit(), ko.tab_audit());
}

#[test]
fn test_settings_persistence_and_hidden_prune() {
    let tmp = TempDir::new().unwrap();
    let db = make_test_db(&tmp);
    let mut s = db.load_settings();
    assert_eq!(s.language, AppLanguage::En);
    assert_eq!(s.max_indexed_files, 10_000);
    s.language = AppLanguage::Ko;
    s.max_indexed_files = 12_500;
    s.group_git_projects = false;
    db.save_settings(&s).unwrap();

    let reloaded = db.load_settings();
    assert_eq!(reloaded.language, AppLanguage::Ko);
    assert_eq!(reloaded.max_indexed_files, 12_500);
    assert!(!reloaded.group_git_projects);

    // Legacy 5-root taxonomy auto-migrates cleanly to MacKim / ThunderSoft / YOnLab
    let mut legacy = reloaded.clone();
    legacy.review_folder = "99. Review".into();
    legacy.categories[0].folder = "01. ThunderSoft/Samsung/AI Portal".into();
    db.save_settings(&legacy).unwrap();
    let migrated = db.load_settings();
    assert_eq!(migrated.review_folder, "MacKim/Documents");
    assert!(migrated
        .categories
        .iter()
        .all(|c| c.folder.starts_with("ThunderSoft/")
            || c.folder.starts_with("YOnLab/")
            || c.folder.starts_with("MacKim/")));
    assert_eq!(migrated.language, AppLanguage::Ko);
    assert_eq!(migrated.max_indexed_files, 12_500);
}
