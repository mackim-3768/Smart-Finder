# Smart Finder — Feature & Non-Functional Specification (`requirements.md`)

> **표기 규칙**: 모든 요구사항은 SDD 표준 **EARS (Easy Approach to Requirements Syntax)** 문법(`Ubiquitous` / `WHEN` / `WHILE` / `IF` / `WHERE` + `SHALL`)으로 작성한다.

---

## 1. 배경 및 범위 (Context & Scope)

### 해결하려는 문제
- 업무 문서(PPTX, DOCX, XLSX, PDF, HWPX), 스크린샷, 압축 파일, 코드 저장소가 `Downloads`·`Desktop`·`Documents` 등에 뒤섞여 있어 파일명만으로는 원하는 자료를 빠르게 찾기 어렵다.
- 실제 파일을 물리적으로 이동하는 정리 도구는 프로젝트 경로 깨짐·버전 혼선·복구 부담 때문에 상시 사용하기 어렵다.

### 목표 (Goals)
- 원본 파일은 그대로 둔 채(Zero-Move) 내용 기반으로 자동 분류·진화하는 **AI 가상 폴더 트리 + 구조표** 제공
- 실제 macOS Finder와 동일한 탐색 경험 + 상단 **`⌘K` Local RAG 자연어 검색** 통합
- 실제 디스크 파일 수와 Smart Finder 인덱싱 수를 투명하게 대조하고 튜닝할 수 있는 **전용 설정·튜닝 탭** 제공
- Python/Node 설치 없이 실행 가능한 **macOS 전용 독립 `.dmg` 설치 파일** 배포

### 비목표 (Non-Goals — Beta-1.0.x 기준)
- Windows / Linux 데스크탑 설치 파일 빌드 (macOS Only)
- 클라우드 SaaS 동기화 또는 외부 유료 LLM API 기본 연동
- 파일 내용 자동 삭제 또는 사용자 승인 없는 물리 이동

---

## 2. 기능 요구사항 (Functional Requirements — EARS)

### FR-01. 네이티브 macOS Finder 탐색 UI
- **FR-01.1 (Ubiquitous)**: The Smart Finder UI SHALL provide Icons, List, and Miller Columns views with Miller Columns as the default view mode.
- **FR-01.2 (Event)**: WHEN a user selects a file in Miller Columns view, the UI SHALL display a Quick Look preview column containing thumbnail/icon, file metadata, actual path actions (`Open`, `Reveal File`), and extracted AI content summary.
- **FR-01.3 (Event)**: WHEN a user double-clicks a file inside either a physical folder or an AI virtual folder, the system SHALL open the actual file on disk using the macOS default application (blocking direct execution of executable binaries/scripts).
- **FR-01.4 (Ubiquitous)**: The macOS window layout SHALL reserve 52px top clearance for native traffic-light buttons so no UI element overlaps window controls.

### FR-02. BFS 스캐너, 10,000개 상한 및 대용량/숨김 처리
- **FR-02.1 (Ubiquitous)**: The directory scanner SHALL traverse watched root folders in Breadth-First Search (BFS) order up to `settings.max_indexed_files` (default `10,000`, tunable `500–20,000`) so top-level files and folders are always indexed before deep subtrees.
- **FR-02.2 (Ubiquitous)**: The scanner SHALL exclude hidden directories (`.agent-browser`, `.android`, `.cache`, etc.), build/dependency directories (`node_modules`, `.venv`, `__pycache__`), macOS app bundles (`.app`, `.framework`, `.photoslibrary`), symlinks, and temporary Office lock files (`~$*`), and SHALL automatically prune stale hidden-path records from SQLite via `prune_hidden_files()`.
- **FR-02.3 (Event)**: WHEN a file exceeds `safety.max_file_size_mb` (default `200 MB`), the scanner SHALL NOT drop the file; instead it SHALL index the file using a fast partial SHA-256 hash (first 64KB + last 64KB + size) and filename/path metadata (`extraction_method="large_file_metadata"`).
- **FR-02.4 (Ubiquitous)**: The sensitive-file detector SHALL block `.env*`, private keys/certificates, and credential/token files while explicitly allowing ML tokenizer files (`tokenizer.json`, `tokenizer_config.json`, `special_tokens_map.json`, `added_tokens.json`, `vocab.json`).

### FR-03. Git 저장소 프로젝트 폴더 단위 관리
- **FR-03.1 (Optional)**: WHERE `settings.group_git_projects` is enabled during Zero-Move scanning (`include_git_projects=True`), WHEN the scanner encounters a directory containing `.git`, the scanner SHALL NOT descend into individual source files and SHALL create exactly one read-only `FileRecord` (`mime_group="git_project"`, `is_readonly_source=True`) summarized from `README.*`, `package.json`/`pyproject.toml`/`Cargo.toml`/`go.mod`, top-level entries, and sanitized `.git/config` remote name.
- **FR-03.2 (Event)**: WHEN `/api/virtual-tree/folder` returns a `git_project` mapping, the backend SHALL set `is_dir=true` and `kind="Git Project"` so clicking the project folder in Miller Columns directly browses its real filesystem contents.
- **FR-03.3 (Unwanted)**: IF a physical move plan (`build_organization_plan`) or file-move operation targets a `.git` repository or any file with a `.git` ancestor, the system SHALL reject or exclude it (`category="git_project"`).

### FR-04. Zero-Move AI 가상 폴더 트리 & 구조표
- **FR-04.1 (Ubiquitous)**: The virtual tree engine SHALL classify indexed files using 5-axis Hybrid Scoring (`content`, `filename`, `path`, `filetype`, `recency`) + user feedback boost + clustering (`HDBSCAN` / `MiniBatchKMeans` / `AgglomerativeClustering`) without moving any file on disk.
- **FR-04.2 (Event)**: WHEN a user opens the **Structure Table (`구조표`)** view, the UI SHALL render the hierarchical folder tree, per-folder cohesion score (0–100%), file count, size, classification method, AI rationale, expandable member list with real paths, inline virtual folder rename, and Markdown export.
- **FR-04.3 (Ubiquitous)**: The built-in cluster namer SHALL filter out noisy machine/programming tokens (`bool`, `int`, `bin`, hex hashes, long underscore+digit identifiers) before generating `05. Auto Clusters` folder names.
- **FR-04.4 (Ubiquitous)**: Exact SHA-256 duplicates SHALL be virtually separated into `99. Review/Duplicates` and earlier document revisions into `<Project>/History` without deleting or modifying originals.

### FR-05. 지속 진화형 백그라운드 인덱서 (Continuous Evolution)
- **FR-05.1 (Event)**: WHEN the backend starts, the server SHALL bind TCP port `127.0.0.1:8742` first and start background auto-indexing asynchronously after a short delay (1.2s) so startup never blocks HTTP availability.
- **FR-05.2 (State)**: WHILE background indexing or evolution is running, the left sidebar SHALL display a single-line non-intrusive status indicator (`Analyzing...` / `Building AI folders...` / `Evolving AI folders...`) and automatically refresh the virtual tree upon completion.
- **FR-05.3 (Event)**: WHEN an evolution pass runs (automatically every `evolution_interval_minutes` or manually via `Evolve Now`), the evolution engine SHALL:
  1. **Rehome** `99. Review` or low-confidence (`<82`) items when a better folder improves score by hysteresis margin;
  2. **Merge** redundant `05. Auto Clusters` folders with centroid similarity `>= 0.74`;
  3. **Split** oversized (`>=10` files) low-cohesion (`<=64%`) folders into 2–3 cleaner subtopics;
  4. **Preserve** all `manual_override=True` user placements and persist generation history in SQLite.

### FR-06. 상단 통합 Local RAG 자연어 검색 (`⌘K`)
- **FR-06.1 (Event)**: WHEN a user presses `⌘K` (or clicks the top search bar) and submits a natural-language query, the backend SHALL run local hybrid semantic+keyword retrieval across up to `10,000` indexed files, extract relevant passages, and return a grounded answer with numbered citations (`[1]`, `[2]`, …).
- **FR-06.2 (Event)**: WHEN a user clicks a citation in the RAG popover, Smart Finder SHALL navigate directly to the file's parent directory and highlight that file.
- **FR-06.3 (Optional)**: WHERE a local/private Ollama server is reachable and configured, the RAG engine SHALL generate answers via the configured local LLM; otherwise it SHALL fall back instantaneously to the built-in extractive RAG synthesizer.

### FR-07. 전용 설정·튜닝 탭 & 실제 파일 수 대조 (`Settings & Tuning`)
- **FR-07.1 (Ubiquitous)**: The UI SHALL provide a dedicated **`Settings & Tuning`** screen accessible from the bottom of the sidebar and `···` menu, organized into 4 tabs:
  1. `Folders & File Audit` (`감시 폴더 · 파일 수 대조`)
  2. `AI & Clustering Tuning` (`AI · 군집 튜닝`)
  3. `Project Folders` (`프로젝트 폴더 규칙`)
  4. `General · Models · Safety` (`일반 · 모델 · 보안`)
- **FR-07.2 (Event)**: WHEN a user opens `Folders & File Audit` (or clicks `Recheck Counts`), `GET /api/audit/counts` SHALL compare every watched root folder's actual disk items (`disk_top_items`, `disk_indexable_files`, `disk_git_projects`, `excluded_breakdown`) against SQLite (`indexed_in_db`) and Virtual Tree (`in_virtual_tree`) counts.
- **FR-07.3 (Unwanted)**: IF macOS TCC blocks or stalls reading a watched root folder (>2.2s timeout or `PermissionError`), the audit API SHALL report `status="permission_blocked"` without hanging the HTTP server, and the UI SHALL display an alert banner with a 1-click **`Open macOS Privacy Settings`** button.
- **FR-07.4 (Event)**: WHEN a user adjusts tuning controls (`max_indexed_files`, `auto_threshold`, `cluster_granularity`, `min_cluster_size`, `group_git_projects`, `max_file_size_mb`, `evolution_interval_minutes`, Hybrid Scoring weights) and clicks `Save & Re-index`, the backend SHALL persist settings and trigger an immediate background re-index.

### FR-08. 다국어 (`en` 기본 / `ko` 전환) 및 macOS 배포
- **FR-08.1 (Ubiquitous)**: Smart Finder SHALL default to **English (`en`)** in both UI and `README.md` (`README.ko.md` provided separately) and SHALL allow instant switching to **Korean (`ko`)** in Settings with persistence in both `localStorage` and backend `TidySettings.language`.
- **FR-08.2 (Ubiquitous)**: The macOS release build (`scripts/build-mac-release.sh`) SHALL produce standalone Apple Silicon (`arm64`) `.dmg` and `.zip` artifacts with bundled PyInstaller backend, React static assets, custom graduation-cap icon (`icon.icns`), `LSDisplayName="Smart Finder"`, single-instance lock, and macOS TCC `Info.plist` usage descriptions.

---

## 3. 비기능 요구사항 (Non-Functional Requirements)

| ID | 영역 | 기준 (Target / Constraint) |
|---|---|---|
| **NFR-01** | 기동 응답성 | 앱 실행 후 `127.0.0.1:8742/api/health` 응답 `< 4초` (TCC 팝업 대기 중에도 HTTP 서버 논블로킹) |
| **NFR-02** | 대규모 확장성 | `10,000`개 인덱싱 상태에서 군집화 `O(N·K)`(`MiniBatchKMeans`), 응집도 `O(N)`, 진화 KNN 벡터화(`<=64` 샘플 행렬)로 OOM/프리징 방지 |
| **NFR-03** | 보안 경계 | SPA Path Traversal 차단, `will-navigate` / `setWindowOpenHandler` 외부 URL 탈취 차단, `.env`/`.ssh`/실행파일 보호, 외부 인터넷 API 기본 차단 |
| **NFR-04** | 데이터 무결성 | Zero-Move 기본, 물리 이동 시 SHA-256 검증 + 충돌 회피(덮어쓰기 금지) + 전체 Undo |
| **NFR-05** | macOS 네이티브 품질 | Dock 단일 아이콘(중복 아이콘 없음), `LSDisplayName="Smart Finder"`, `CFBundleIdentifier="com.smartfinder.desktop"` |
