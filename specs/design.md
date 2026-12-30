# Smart Finder — Technical Design Document (`design.md`)

> `specs/constitution.md`와 `specs/requirements.md`를 실제 코드베이스에 매핑한 아키텍처·데이터 모델·API 계약·핵심 알고리즘 설계서.

---

## 1. 시스템 아키텍처 (System Architecture)

```mermaid
flowchart LR
    subgraph Desktop["Smart Finder.app (Electron 33 · macOS arm64)"]
        Main["desktop/main.cjs<br/>Single-Instance Lock · Menu · IPC"]
        Preload["desktop/preload.cjs<br/>window.tidyDesktop Bridge"]
        UI["React + Vite + Tailwind UI<br/>FinderView · Blueprint · RagSearchBar · SettingsView"]
    end

    subgraph Backend["Bundled Local Backend (FastAPI · 127.0.0.1:8742)"]
        API["server.py<br/>REST API + SPA Static Server"]
        BG["bg_indexer.py<br/>Delayed Startup + PollingObserver(macOS)"]
        Scan["scanner.py + extractors.py + safety.py<br/>BFS(10,000) · Git Project Card · Large Metadata"]
        AI["embeddings.py + classifier.py + llm.py<br/>512d Hybrid · HDBSCAN/MiniBatchKMeans · Clean Namer"]
        VT["virtual_tree.py + evolution.py<br/>Zero-Move Tree · Structure Table · Gen Evolution"]
        RAG["search.py + rag.py<br/>Semantic+Keyword Retrieval + Extractive/Ollama RAG"]
        Audit["/api/audit/counts<br/>Bounded 2.2s Thread Probe (TCC Safe)"]
    end

    subgraph Storage["Local Storage (~/.tidy_ai/profiles/<profile>/)"]
        SQLite[("tidy_ai.db<br/>files · embeddings · settings · virtual_tree · evolution")]
        Disk[("macOS Local Disk<br/>Downloads · Desktop · Documents · Custom Roots")]
    end

    Main -->|"spawn (packaged binary or .venv)"| API
    UI <-->|"HTTP JSON (same origin)"| API
    UI <-->|"IPC (⌘K, macOS Privacy)"| Preload
    Preload <--> Main
    API --> BG & VT & RAG & Audit
    BG --> Scan --> AI --> VT
    Scan & Audit -->|"Read-Only (Zero-Move)"| Disk
    VT & RAG & Scan <--> SQLite
```

---

## 2. 모듈 매핑 (Codebase Ownership Map)

| 레이어 | 파일 경로 | 책임 |
|---|---|---|
| **Desktop Shell** | `desktop/main.cjs`, `desktop/preload.cjs`, `desktop/package.json` | 단일 인스턴스 락, 패키징된 PyInstaller 백엔드 자동 기동, macOS 메뉴/아이콘/TCC `Info.plist`, `openMacPrivacySettings` IPC |
| **Frontend Core** | `frontend/src/App.tsx`, `frontend/src/i18n.tsx`, `frontend/src/api.ts`, `frontend/src/types.ts` | 사이드바·1줄 툴바·화면 라우팅(`finder`/`blueprint`/`settings`), `en`/`ko` i18n 컨텍스트, API 클라이언트 |
| **Finder & RAG UI** | `frontend/src/components/FinderView.tsx`, `RagSearchBar.tsx`, `VirtualTreeBlueprintView.tsx` | Icons/List/Miller Columns 탐색, Quick Look, `⌘K` Spotlight RAG 팝오버, AI 구조표 & 진화 로그 |
| **Settings & Audit UI** | `frontend/src/components/SettingsView.tsx`, `FolderPickerModal.tsx` | 4개 탭 설정 화면(감시 폴더·파일 수 대조표, AI·군집 튜닝, 프로젝트 폴더 규칙, 언어·모델·보안) |
| **Config & Safety** | `backend/tidy_ai/config.py`, `backend/tidy_ai/safety.py` | `TidySettings` 스키마, 로컬/사설망 URL 검증, 민감 파일·시스템 경로·숨김 경로·ML 토크나이저 예외 처리 |
| **Scanner & Extractors** | `backend/tidy_ai/scanner.py`, `backend/tidy_ai/extractors.py` | BFS(최대 10,000), `scan_git_project_folder()`, 대용량 고속 부분 해시 메타데이터, 문서/이미지/코드/ZIP 추출 |
| **AI & Virtual Tree** | `backend/tidy_ai/embeddings.py`, `classifier.py`, `llm.py`, `virtual_tree.py`, `evolution.py` | 512d 다국어 임베딩, 5축 Hybrid Scoring, `HDBSCAN`/`MiniBatchKMeans`, 노이즈 제거 폴더명 생성, 지속 진화 |
| **Background & Search** | `backend/tidy_ai/bg_indexer.py`, `search.py`, `rag.py`, `db.py`, `server.py` | 1.2초 지연 백그라운드 인덱서 + macOS `PollingObserver`, RAG 질의응답, SQLite 영속화, `/api/audit/counts` |
| **Packaging & Scripts** | `backend/pyinstaller_entry.py`, `scripts/build-mac-release.sh`, `scripts/install-mac-app.sh` | 독립 macOS 백엔드 바이너리 빌드, `.dmg`/`.zip`/`SHA256SUMS.txt` 생성, `/Applications` + Dock 고정 |

---

## 3. 핵심 데이터 계약 (Data Models & Settings Contract)

### 3.1 `TidySettings` (`backend/tidy_ai/config.py`)
```json
{
  "profile": "work",
  "language": "en",
  "auto_threshold": 85.0,
  "review_folder": "99. Review",
  "enable_filename_standardization": false,
  "auto_sync_enabled": true,
  "max_indexed_files": 10000,
  "cluster_granularity": "balanced",
  "min_cluster_size": 3,
  "group_git_projects": true,
  "evolution_interval_minutes": 3,
  "watched_source_dirs": [],
  "weights": { "content": 0.6, "filename": 0.2, "path": 0.1, "filetype": 0.05, "recency": 0.05 }
}
```

### 3.2 `FileRecord` 특수 레코드 규격
- **일반 파일**: `mime_group` ∈ `{document, presentation, spreadsheet, image, code, archive, text, other}`, `is_readonly_source = false`
- **Git 프로젝트 폴더**: `mime_group = "git_project"`, `extraction_method = "git_project"`, `extension = ""`, `is_readonly_source = true`, `metadata.is_git_project = true`
- **대용량(> `max_file_size_mb`) 파일**: `extraction_method = "large_file_metadata"`, `sha256 = compute_fast_large_hash(path, size)`, `metadata.large_file_metadata_only = true`

---

## 4. REST API & Electron IPC 계약

### 4.1 주요 REST API (`127.0.0.1:8742`)

| Method & Path | 목적 | 주요 응답/규약 |
|---|---|---|
| `GET /api/health` | 서버 상태·프로필·인덱스 파일 수 조회 | `status: "ok"`, `local_only: true`, `indexed_files_count` |
| `GET / PUT /api/settings` | 프로필별 설정 및 튜닝 파라미터 조회/저장 | `TidySettings` JSON (`language`, `max_indexed_files`, `cluster_granularity` 등) |
| `GET /api/fs/favorites`, `GET /api/fs/list`, `GET /api/fs/detail` | 실제 디스크 Finder 탐색 & Quick Look 상세 | 숨김/시스템/`.ssh`/심볼릭 링크 보호 |
| `POST /api/fs/open`, `POST /api/fs/reveal`, `POST /api/fs/rename`, `POST /api/fs/index` | OS 기본 앱 열기, Finder 표시, 이름 변경, 폴더 RAG 인덱싱 | 실행파일(`os.X_OK`/35개 실행 확장자) 차단 |
| `GET /api/virtual-tree`, `POST /api/virtual-tree/rebuild` | Zero-Move AI 가상 폴더 트리 & 구조표 조회/재구축 | `VirtualTreeSnapshot` (`tree_nodes`, `structure_table`, `tree_markdown`, `mappings`) |
| `GET /api/virtual-tree/folder` | 특정 가상 폴더 하위 목록 (Finder 규격) | `git_project`는 `is_dir: true`, `kind: "Git Project"` 반환 |
| `POST /api/virtual-tree/rename-folder`, `POST /api/virtual-tree/move-file` | 가상 폴더명 변경 및 파일 수동 재배치 | `manual_override = true` 보존 + 피드백 학습 |
| `GET /api/auto-sync/status`, `POST /api/auto-sync/trigger` | 백그라운드 인덱서 상태 조회 및 재스캔 트리거 | `extra_dirs`는 `watched_source_dirs`에 영구 저장 |
| `GET /api/evolution/history`, `POST /api/evolution/run` | 세대별 진화 이력 조회 및 즉시 진화 실행 | `rehomed_count`, `merged_count`, `split_count`, `avg_cohesion` |
| `POST /api/rag/query` | 상단 `⌘K` Local RAG 자연어 검색 | `answer`, `citations[]`, `duration_ms`, `llm_backend_used` |
| `GET /api/audit/counts` | 실제 감시 루트 디스크 vs Smart Finder 파일 수 대조 | 루트별 `disk_top_items`, `disk_indexable_files`, `disk_git_projects`, `indexed_in_db`, `in_virtual_tree`, `status` (`ok`/`sync_needed`/`cap_reached`/`permission_blocked`) |

### 4.2 Electron Preload IPC (`window.tidyDesktop`)
- `onFocusSearch(cb)`: 메뉴/단축키 `⌘K` → 프론트엔드 RAG 검색창 포커스
- `openMacPrivacySettings()`: `ipcRenderer.invoke('open-mac-privacy-settings')` → `x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders` 오픈

---

## 5. 핵심 알고리즘 & 확장성 설계 (10,000-Item Scale)

1. **BFS 스캔 우선순위**: `collections.deque` 기반 너비 우선 탐색으로 루트 직속 파일·폴더를 먼저 수집하고, `.git` 디렉토리는 하강하지 않고 단일 프로젝트 카드로 등록한다.
2. **군집화 O(N) 전환**: 미분류 파일 수가 `<= 600`이면 `HDBSCAN`(폴백 `AgglomerativeClustering`), `> 600`이면 `MiniBatchKMeans(n_clusters=k)`로 전환한다(`compact`: `N//85`, `balanced`: `N//45`, `detailed`: `N//22`).
3. **응집도 O(N) 전환**: 폴더 내 파일이 `<= 80`개이면 페어와이즈 코사인 평균, `> 80`개이면 정규화 중심 벡터(Centroid) 대비 평균 코사인 유사도로 계산한다.
4. **진화 패스 벡터화**: 폴더당 최대 64개 정규화 대표 벡터 행렬(`sample_mat`)에 대해 BLAS 행렬곱(`sample_mat @ funit`)으로 Top-3 KNN 유사도를 계산하고, 진화 시 DB 파일 목록을 단일 배치 조회로 적재한다.
5. **macOS TCC 논블로킹 설계**:
   - FastAPI `_lifespan`은 `threading.Timer(1.2)`로 백그라운드 인덱서를 지연 기동한다.
   - macOS 감시기는 `_watchdog_fsevents` C 확장 대신 순수 Python `PollingObserver(timeout=3.0)`를 사용해 GIL 교착을 원천 차단한다.
   - `/api/audit/counts`는 루트별 2.2초 타임아웃 프로브를 적용해 TCC 차단 폴더를 행(Hang) 없이 `permission_blocked`로 보고한다.
