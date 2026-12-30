# Smart Finder — Pure Rust Technical Design (`design.md`)

> **100% Pure Rust 단일 언어 아키텍처 설계서** (`specs/constitution.md` · `specs/requirements.md` 기반)

---

## 1. 시스템 아키텍처 (Single-Binary Native macOS App)

```mermaid
flowchart LR
    subgraph App["Smart Finder.app (Single Rust Binary · arm64)"]
        UI["ui/mod.rs (eframe / egui)<br/>FinderView · Blueprint · RAG ⌘K · Settings & Audit"]
        I18N["i18n.rs<br/>en (default) / ko"]
        BG["bg_indexer.rs<br/>Background Sync + Polling Watcher + Evolution Loop"]
        Scan["scanner.rs + extractors.rs + safety.rs<br/>BFS(10,000) · Git Project Card · Large Metadata"]
        AI["embeddings.rs + classifier.rs + dedup.rs<br/>512d Hybrid · 5-Axis Scoring · K-Means · Clean Namer"]
        VT["virtual_tree.rs + evolution.rs<br/>Zero-Move Tree · Structure Table · Gen Evolution"]
        RAG["rag.rs<br/>Semantic+Keyword Retrieval + Extractive / Ollama RAG"]
        Audit["audit.rs<br/>2.2s Bounded TCC-Safe Disk vs DB Count Parity"]
        DB["db.rs (rusqlite bundled)<br/>SQLite Profile Isolation (work / personal)"]
    end

    Disk[("macOS Local Disk<br/>Downloads · Desktop · Documents · Custom Roots")]
    Ollama["Optional Local/Tailscale Ollama<br/>bge-m3 / qwen3:4b"]

    UI <--> I18N
    UI <-->|"Arc<Mutex<AppState>> / mpsc"| BG & VT & RAG & Audit & DB
    BG --> Scan --> AI --> VT --> DB
    Scan & Audit -->|"Read-Only (Zero-Move)"| Disk
    AI & RAG -.->|"Optional Local URL Only"| Ollama
```

---

## 2. 단일 Rust 프로젝트 디렉토리 구조

```text
Smart-Finder/
├── Cargo.toml
├── assets/
│   ├── icon.icns              # macOS 앱 번들 아이콘 (학사모 Finder)
│   └── icon.png               # 런타임 윈도우 아이콘
├── specs/                     # SDD 스펙 문서 세트
│   ├── constitution.md
│   ├── requirements.md
│   ├── design.md
│   └── tasks.md
├── src/
│   ├── main.rs                # 엔트리포인트 (GUI 실행 + --audit / --demo CLI)
│   ├── lib.rs                 # 라이브러리 모듈 export (cargo test 용)
│   ├── config.rs              # TidySettings, 5축 가중치, Taxonomy, 로컬 URL 검증
│   ├── models.rs              # FileRecord, VirtualTreeSnapshot, Evolution, RAG, Audit 모델
│   ├── safety.rs              # 개발자 Mac 안전장치, 민감 파일, ML 토크나이저 예외, 숨김 경로, NFC
│   ├── db.rs                  # rusqlite 프로필 격리 DB, 임베딩 BLOB, 숨김 정리, 진화 이력
│   ├── extractors.rs          # 순수 Rust PDF/DOCX/PPTX/XLSX/HWPX/ZIP/Image(dHash)/Code 추출기
│   ├── scanner.rs             # BFS(10,000), Git 프로젝트 폴더 카드, 대용량 부분 해시 메타데이터
│   ├── embeddings.rs          # 512d 다국어 하이브리드 임베딩 + 선택적 로컬 Ollama
│   ├── classifier.rs          # 5축 Hybrid Scoring, 피드백 학습, O(N) K-Means 군집화, 클린 폴더명 생성
│   ├── dedup.rs               # SHA-256 완전 중복 & 문서 버전 계보 탐지
│   ├── virtual_tree.rs        # Zero-Move 가상 폴더 트리, O(N) 응집도, 구조표 & Markdown 생성
│   ├── evolution.rs           # 지속 진화 엔진 (재배치 · 병합 · 분화 · manual_override 보존)
│   ├── rag.rs                 # 로컬 하이브리드 검색 + 근거 문단 추출 + Extractive/Ollama RAG
│   ├── audit.rs               # 루트별 디스크 vs DB/트리 파일 수 정밀 대조 (TCC 2.2s 타임아웃)
│   ├── bg_indexer.rs          # 백그라운드 자동 인덱서 + 폴링 감시 + 주기 진화 스레드
│   ├── i18n.rs                # en(기본) / ko(한국어) UI 문자열 사전
│   └── ui/
│       ├── mod.rs             # 메인 앱 프레임(188px 사이드바, 1줄 툴바, Finder/Blueprint/Settings)
│       ├── finder.rs          # Icons / List / Miller Columns + Quick Look 썸네일 + 우클릭 메뉴
│       ├── blueprint.rs       # AI 폴더 트리 구조표 + 진화 이력 + Markdown 복사 + 인라인 이름 변경
│       ├── rag_bar.rs         # 상단 ⌘K Spotlight RAG 팝오버 + 인용 클릭 점프
│       └── settings.rs        # 전용 4-탭 설정·튜닝 화면 + 실시간 파일 수 대조표 + macOS 권한 열기
└── scripts/
    └── build-mac-release.sh   # cargo build --release → Smart Finder.app + .dmg + .zip + SHA256
```

---

## 3. 핵심 설계 결정 (Key Rust Design Decisions)

1. **HTTP/IPC 제로 오버헤드**: Electron + FastAPI localhost 서버 구조를 제거하고 UI와 AI 엔진이 같은 네이티브 프로세스 안에서 직접 통신(`Arc<Mutex<...>>` + 백그라운드 `std::thread`)하므로 기동 시간 `<200ms`, 메모리 사용량 ~70% 절감, 번들 크기 ~217MB → ~15-25MB로 축소.
2. **macOS 한글/영문 네이티브 타이포그래피**: 시작 시 macOS 시스템 폰트 `/System/Library/Fonts/AppleSDGothicNeo.ttc`(폴백 `Arial Unicode.ttf`)를 `egui::FontDefinitions`에 등록해 한글·영문 모두 선명한 Retina 렌더링 보장.
3. **100% 순수 Rust 문서 추출**:
   - `DOCX`/`PPTX`/`XLSX`/`HWPX`: `zip::ZipArchive` + `quick_xml::Reader`로 XML 텍스트·슬라이드·시트·문단 직접 추출
   - `PDF`: `lopdf`로 페이지 텍스트 추출
   - `Image`: `image` 크레이트로 9×8 그레이스케일 64-bit `dHash` 계산 및 Quick Look 썸네일 텍스처 생성
   - `Git Project`: `.git/config` 자격증명 제거 + `README.*` + `Cargo.toml`/`package.json`/`pyproject.toml` 요약
4. **TCC 안전 대조(`audit.rs`)**: 각 감시 루트를 독립 스레드 + `mpsc::recv_timeout(2.2s)`로 프로브해 macOS TCC 권한이 막혀 있어도 UI가 절대 멈추지 않고 `PermissionBlocked` 상태와 `open "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders"` 원클릭 버튼을 제공.
