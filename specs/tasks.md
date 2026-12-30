# Smart Finder — Pure Rust Migration Tasks (`tasks.md`)

> 전체 Python / TypeScript / React / Electron 코드를 제거하고 **100% Pure Rust 단일 언어**로 마이그레이션하기 위한 SDD 실행 체크리스트.

---

## 1. 마이그레이션 태스크

- [x] `R-01` Rust 툴체인 설치 및 SDD 문서(`constitution.md`, `design.md`, `tasks.md`) Pure Rust 전환
- [x] `R-02` 앱 아이콘(`assets/icon.icns`, `assets/icon.png`) 보존 후 기존 `backend/`, `frontend/`, `desktop/` 및 레거시 스크립트 완전 제거, `Cargo.toml` 생성
- [x] `R-03` 코어 모듈 구현: `config.rs`, `models.rs`, `safety.rs`, `db.rs` (`rusqlite` bundled), `extractors.rs` (PDF/DOCX/PPTX/XLSX/HWPX/ZIP/Image dHash/Code), `scanner.rs` (BFS 10,000 + Git 프로젝트 폴더 + 대용량 부분 해시)
- [x] `R-04` AI·검색·진화·대조 모듈 구현: `embeddings.rs`, `classifier.rs`, `dedup.rs`, `virtual_tree.rs`, `evolution.rs`, `rag.rs`, `audit.rs`, `bg_indexer.rs`
- [x] `R-05` macOS 네이티브 Finder GUI 구현 (`eframe`/`egui` + `AppleSDGothicNeo` 한글 폰트 + `i18n.rs` `en`/`ko`): Miller Columns/List/Icons, Quick Look 썸네일, `⌘K` RAG 팝오버, AI 구조표, 4-탭 `Settings & Tuning` + 파일 수 대조표
- [x] `R-06` 전체 단위·통합 회귀 테스트 작성 및 `cargo test` 100% 통과 검증
- [x] `R-07` `cargo build --release` → macOS `Smart Finder.app` + `.dmg` 패키징, `/Applications/Smart Finder.app` 설치 & 실행 검증, `README.md`/`README.ko.md` 갱신 및 GitHub 푸시
