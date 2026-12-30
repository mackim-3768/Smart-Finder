# Smart Finder — Project Constitution (`constitution.md`)

> **SDD (Spec-Driven Development) 최상위 헌법**  
> 이 문서는 Smart Finder 저장소에서 사람과 AI 코딩 에이전트가 절대 위반해서는 안 되는 불변 원칙(Non-Negotiable Invariants), 플랫폼 제약, 보안 경계, UX 철학을 정의한다. 모든 스펙(`requirements.md`), 설계(`design.md`), 구현(`tasks.md`)은 이 헌법에 종속된다.

---

## 1. 제품 정체성 (Product Identity)

- **제품명**: **Smart Finder** (`com.smartfinder.desktop`)
- **타깃 플랫폼**: **macOS Only** (Apple Silicon `arm64`, macOS 12+)
- **핵심 가치**: 사용자가 파일을 디스크 어디에 던져 두더라도 원본 파일을 1바이트도 옮기지 않고(**Zero-Move**), 파일 내부 콘텐츠를 로컬 AI로 분석해 프로젝트·작업 연관성 기반의 **지속 진화형 가상 폴더 트리**와 **통합 Local RAG 검색(`⌘K`)**을 제공하는 네이티브 macOS Finder UX.

---

## 2. 절대 불변 원칙 (Non-Negotiable Invariants)

### C-01. Zero-Move & Non-Destructive First
- 기본 탐색 및 AI 가상 폴더 기능은 **원본 디스크 파일을 절대 이동·수정·삭제하지 않는다**.
- 원본 파일 자동 삭제(`allow_auto_delete`)는 시스템 전역에서 영구 비활성화한다.
- 물리적 파일 이동 API를 사용하는 경우에도 **파일 덮어쓰기 금지**, **이동 전후 SHA-256 무결성 검증**, **배치 단위 전체 Rollback(Undo)**이 보장되어야 한다.

### C-02. Local-First & Privacy Boundary
- 외부 클라우드 AI API 호출(`allow_external_api`)은 기본 비활성화한다.
- LLM/임베딩 연동은 `localhost`, `127.0.0.1`, `::1`, 사설망(RFC 1918), Tailscale CGNAT(`100.64.0.0/10`), `.local`, `.ts.net` 주소만 허용한다.
- `work`(회사)와 `personal`(개인) 프로필은 SQLite DB·임베딩·가상 트리·설정을 물리 디렉토리 단위로 완전 분리한다(`~/.tidy_ai/profiles/<profile>/`).

### C-03. Developer Mac Safety Guardrails
- `.git` 저장소 내부 파일은 물리 이동을 영구 차단한다. Zero-Move 가상 폴더에서는 소스 파일을 낱개로 풀지 않고 **단일 Git 프로젝트 폴더 1건(읽기 전용)**으로만 요약 관리한다.
- `.git/config` 등에서 원격 저장소 라벨을 추출할 때 `user:token@` 자격증명은 반드시 제거하며, 평문 비밀값을 DB·로그·UI에 남기지 않는다.
- 민감 경로(`.ssh`, `.aws`, `.gnupg`, `.kube`), 민감 파일(`.env*`, `*.pem`, `*.key`, `token.json`, `credentials.json`, `*.tfstate`), OS 시스템 경로(`/System`, `/Library`, `/Applications`, `/private/etc` 등), 심볼릭 링크 탈출은 스캔·열람·실행 API 전 계층에서 차단한다.
- 단, ML 모델 메타 파일(`tokenizer.json`, `tokenizer_config.json`, `special_tokens_map.json`, `added_tokens.json`, `vocab.json`)은 민감 토큰으로 오탐 차단하지 않는다.

### C-04. Pure macOS Finder Minimalism
- 기본 UI는 **순백 라이트 테마 macOS Finder 1:1 미니멀리즘**을 유지한다: 1줄 툴바(52px, 트래픽 라이트 비중첩), 얇은 좌측 사이드바(188px), 기본 **컬럼 보기(Miller Columns)**, macOS 파란 폴더 아이콘, `#0063E1` 선택 바.
- 어두운 대시보드 카드·다중 툴바를 메인 Finder 화면에 노출하지 않는다. 고급·튜닝 기능은 좌측 하단 **전용 `Settings & Tuning` 탭**과 우측 상단 `···` 메뉴로 분리한다.
- 기본 UI 언어는 **English (`en`)**이며, 설정에서 **한국어 (`ko`)**로 즉시 전환 가능해야 한다.

### C-05. Pure Rust Single-Language Native macOS Runtime
- **단일 언어 원칙**: 프로젝트 전체 소스 코드는 **100% Pure Rust**로 작성한다(Python, JavaScript, TypeScript, HTML, CSS, Electron 런타임 없음).
- 백그라운드 인덱서, macOS TCC 폴더 검사, AI 군집화·진화는 모두 별도 스레드(`std::thread`)에서 실행되며 UI 메인 스레드(60fps `eframe`/`egui`)를 절대 블로킹하지 않는다.
- macOS에서는 FSEvents C 바인딩 대신 순수 Rust 폴링 감시 스레드를 사용해 TCC 권한 대기 시 교착을 원천 차단한다.
- `10,000`개 규모 인덱싱·군집화·응집도·진화 연산에서 O(N²) 메모리/시간 폭발이 발생하지 않도록 O(N) / Mini-Batch K-Means / 병렬(`rayon`) 경로를 유지한다.
- 패키징된 `Smart Finder.app`은 단일 Rust 네이티브 Mach-O 바이너리(`arm64`)와 앱 아이콘(`icon.icns`), macOS TCC 권한 설명(`Info.plist`)만으로 구성되어 외부 런타임 없이 즉시 기동(`<200ms`)된다.

---

## 3. 기술 스택 제약 (Technology Constraints — Pure Rust Only)

| 계층 | 허용 기술 (100% Rust Crates) | 비고 |
|---|---|---|
| Native Desktop UI | `eframe` + `egui` + `egui_extras` | 순백 macOS Finder 라이트 테마, macOS 시스템 한글 폰트(`AppleSDGothicNeo.ttc`) 동적 로드, Retina HiDPI |
| Database | `rusqlite` (`bundled`) | SQLite 정적 내장, 프로필별 DB 분리 (`~/.tidy_ai/profiles/<profile>/smart_finder.db`) |
| Content Extractors | `zip` + `quick-xml` (DOCX/PPTX/XLSX/HWPX/ZIP), `lopdf` (PDF), `image` (썸네일 + `dHash`), 순수 Rust 코드/텍스트 파서 | 대용량(>200MB) 고속 부분 SHA-256 + 메타데이터 |
| AI / ML / Search | 순수 Rust 512d 다국어 하이브리드 임베딩 + 5축 Hybrid Scoring + 코사인/K-Means 군집화 + 지속 진화 + Extractive RAG + `ureq`(선택적 로컬 Ollama) | 외부 모델 없이 오프라인 즉시 동작 |
| Concurrency & Crypto | `rayon`, `sha2`, `unicode-normalization`, `serde`, `serde_json`, `chrono`, `uuid` | macOS NFD→NFC 정규화, 멀티코어 병렬 인덱싱 |

---

## 4. 변경 거버넌스 (SDD Change Gate)

1. 새로운 기능 추가·동작 변경·버그 수정 전 반드시 `specs/requirements.md`와 `specs/design.md`를 먼저 갱신한다.
2. 모든 기능 요구사항은 **EARS 구문**(`WHEN` / `WHILE` / `IF` / `WHERE` + `SHALL`)과 검증 가능한 수용 기준(Acceptance Criteria)을 가진다.
3. 코드 변경 후에는 `cargo test`와 `cargo build --release`를 모두 통과해야 완료로 인정한다.
