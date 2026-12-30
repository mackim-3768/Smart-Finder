use crate::config::AppLanguage;

pub struct Text {
    pub lang: AppLanguage,
}

impl Text {
    pub fn new(lang: AppLanguage) -> Self {
        Self { lang }
    }
    fn pick<'a>(&self, en: &'a str, ko: &'a str) -> &'a str {
        match self.lang {
            AppLanguage::En => en,
            AppLanguage::Ko => ko,
        }
    }

    pub fn ai_folders(&self) -> &'static str { self.pick("AI Folders", "AI 폴더") }
    pub fn structure_table(&self) -> &'static str { self.pick("Structure Table", "구조표") }
    pub fn all_ai_folders(&self) -> &'static str { self.pick("All AI Folders", "전체 AI 폴더") }
    pub fn locations(&self) -> &'static str { self.pick("Locations", "위치") }
    pub fn fav_home(&self) -> &'static str { self.pick("Home", "홈") }
    pub fn fav_desktop(&self) -> &'static str { self.pick("Desktop", "데스크탑") }
    pub fn fav_downloads(&self) -> &'static str { self.pick("Downloads", "다운로드") }
    pub fn fav_documents(&self) -> &'static str { self.pick("Documents", "문서") }
    pub fn sidebar_settings(&self) -> &'static str { self.pick("Settings & Tuning", "설정 · 튜닝") }
    pub fn settings_title(&self) -> &'static str { self.pick("Settings & Tuning", "설정 및 튜닝") }
    pub fn blueprint_title(&self) -> &'static str { self.pick("AI Folder Structure Table", "AI 폴더 트리 구조표") }

    pub fn view_icons(&self) -> &'static str { self.pick("Icons", "아이콘") }
    pub fn view_list(&self) -> &'static str { self.pick("List", "목록") }
    pub fn view_columns(&self) -> &'static str { self.pick("Columns", "컬럼") }
    pub fn more_evolve(&self) -> &'static str { self.pick("Evolve AI Folders Now", "AI 폴더 지금 진화시키기") }
    pub fn more_rescan(&self) -> &'static str { self.pick("Re-analyze PC Folders Now", "지금 내 PC 폴더 전체 재분석") }
    pub fn more_add_watch(&self) -> &'static str { self.pick("Add Folder to Auto-Watch...", "폴더 추가해서 자동 감시...") }
    pub fn more_switch_mode_auto(&self) -> &'static str { self.pick("Redesign with Pure AI Auto-Cluster", "순수 AI 자율 군집으로 재설계") }
    pub fn more_switch_mode_hybrid(&self) -> &'static str { self.pick("Switch to Hybrid Tree Mode", "Hybrid 트리 모드로 전환") }
    pub fn more_show_hidden(&self) -> &'static str { self.pick("Show Hidden Files", "숨김 파일 보기") }
    pub fn more_hide_hidden(&self) -> &'static str { self.pick("Hide Hidden Files", "숨김 파일 가리기") }
    pub fn more_settings(&self) -> &'static str { self.pick("Settings (Language · Tuning · Rules)...", "설정 (언어 · 튜닝 · 규칙)...") }

    pub fn rag_placeholder(&self) -> &'static str { self.pick("RAG Search (⌘K)", "RAG 검색 (⌘K)") }
    pub fn rag_answer(&self) -> &'static str { self.pick("RAG Answer", "RAG 답변") }
    pub fn rag_close(&self) -> &'static str { self.pick("Close", "닫기") }
    pub fn rag_search_btn(&self) -> &'static str { self.pick("Search", "검색") }
    pub fn rag_no_matches(&self) -> &'static str { self.pick("No matching documents found.", "일치하는 문서가 없습니다.") }

    pub fn empty(&self) -> &'static str { self.pick("Empty", "비어 있음") }
    pub fn open(&self) -> &'static str { self.pick("Open", "열기") }
    pub fn reveal(&self) -> &'static str { self.pick("Reveal in Finder", "실제 위치 보기") }
    pub fn ai_summary(&self) -> &'static str { self.pick("AI Content Summary", "AI 내용 요약") }
    pub fn col_name(&self) -> &'static str { self.pick("Name", "이름") }
    pub fn col_modified(&self) -> &'static str { self.pick("Modified", "수정일") }
    pub fn col_size(&self) -> &'static str { self.pick("Size", "크기") }
    pub fn col_kind(&self) -> &'static str { self.pick("Kind", "종류") }

    pub fn blueprint_subtitle(&self) -> &'static str {
        self.pick(
            "Zero files moved on disk — AI groups scattered files into a virtual project tree.",
            "원본 파일은 옮기지 않고, 흩어진 파일들을 AI가 프로젝트·작업 연관성으로 묶어 만든 가상 폴더 구조입니다.",
        )
    }
    pub fn mode_hybrid(&self) -> &'static str { self.pick("Project + Cluster", "프로젝트 + 군집") }
    pub fn mode_auto(&self) -> &'static str { self.pick("Pure AI Auto-Cluster", "순수 AI 자율 군집") }
    pub fn evolve_now(&self) -> &'static str { self.pick("Evolve Now", "지금 진화") }
    pub fn add_folder(&self) -> &'static str { self.pick("Add Folder", "폴더 추가") }
    pub fn copy_markdown(&self) -> &'static str { self.pick("Copy Markdown", "구조표 복사") }
    pub fn th_project(&self) -> &'static str { self.pick("Project", "프로젝트") }
    pub fn th_path(&self) -> &'static str { self.pick("AI Folder Path", "AI 폴더 경로") }
    pub fn th_files(&self) -> &'static str { self.pick("Files", "파일 수") }
    pub fn th_cohesion(&self) -> &'static str { self.pick("Cohesion", "작업 연관성") }
    pub fn th_rationale(&self) -> &'static str { self.pick("AI Rationale", "AI 설계 근거") }

    pub fn tab_audit(&self) -> &'static str { self.pick("Folders & File Audit", "감시 폴더 · 파일 수 대조") }
    pub fn tab_tuning(&self) -> &'static str { self.pick("AI & Clustering Tuning", "AI · 군집 튜닝") }
    pub fn tab_taxonomy(&self) -> &'static str { self.pick("Project Folders", "프로젝트 폴더 규칙") }
    pub fn tab_general(&self) -> &'static str { self.pick("General · Models · Safety", "일반 · 모델 · 보안") }
    pub fn save_settings(&self) -> &'static str { self.pick("Save Settings", "설정 저장") }
    pub fn save_resync(&self) -> &'static str { self.pick("Save & Re-index", "저장 후 재인덱싱") }
    pub fn recheck_counts(&self) -> &'static str { self.pick("Recheck Counts", "파일 수 다시 대조") }
    pub fn open_mac_privacy(&self) -> &'static str { self.pick("Open macOS Privacy Settings", "macOS 개인정보 설정 열기") }
    pub fn perm_banner(&self) -> &'static str {
        self.pick(
            "macOS Privacy (TCC) blocked access to one or more folders (Downloads / Desktop / Documents). Grant Files & Folders (or Full Disk Access) to Smart Finder, then click Save & Re-index.",
            "macOS 개인정보 보호(TCC)가 Downloads / Desktop / Documents 접근을 막고 있습니다. macOS 시스템 설정에서 Smart Finder 권한을 허용한 뒤 [저장 후 재인덱싱]을 눌러주세요.",
        )
    }

    pub fn status_ok(&self) -> &'static str { self.pick("Matched", "일치") }
    pub fn status_sync(&self) -> &'static str { self.pick("Sync Needed", "재스캔 필요") }
    pub fn status_cap(&self) -> &'static str { self.pick("Cap Reached", "상한 도달") }
    pub fn status_blocked(&self) -> &'static str { self.pick("macOS Permission Needed", "macOS 권한 필요") }
    pub fn status_missing(&self) -> &'static str { self.pick("Missing", "폴더 없음") }

    pub fn empty_ai_folders(&self) -> &'static str {
        self.pick(
            "Building AI virtual folders from your local files...",
            "로컬 파일을 분석해 AI 가상 폴더를 구성하는 중입니다...",
        )
    }
    pub fn evolution_log(&self) -> &'static str { self.pick("Evolution Log", "진화 이력") }
    pub fn rename(&self) -> &'static str { self.pick("Rename", "이름 변경") }
    pub fn audit_heading(&self) -> &'static str { self.pick("Disk vs Smart Finder File Count Audit", "실제 디스크 vs Smart Finder 파일 수 대조") }
    pub fn max_files_label(&self) -> &'static str { self.pick("Max Indexed Files:", "최대 인덱싱 파일 수:") }
    pub fn auto_threshold_label(&self) -> &'static str { self.pick("Auto-Classify Threshold:", "자동 분류 기준 점수:") }
    pub fn granularity_label(&self) -> &'static str { self.pick("Cluster Granularity:", "군집 세분화:") }
    pub fn evo_interval_label(&self) -> &'static str { self.pick("Auto-Evolution Interval:", "자동 진화 주기:") }
    pub fn group_git_label(&self) -> &'static str { self.pick("Group .git repositories as single read-only Git Project folders", ".git 저장소를 단일 읽기 전용 Git 프로젝트 폴더로 묶기") }
    pub fn language_label(&self) -> &'static str { self.pick("Display Language:", "표시 언어:") }
}
