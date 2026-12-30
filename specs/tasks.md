# Smart Finder — Implementation Tasks & Verification Matrix (`tasks.md`)

> SDD 실행 체크리스트 및 요구사항(`requirements.md`) ↔ 자동화 테스트(`backend/tests/test_tidy_ai.py`) 추적 매트릭스.

---

## 1. 완료된 구현 태스크 (Beta-1.0.0 + Post-Beta Hardening)

### Phase 1 — Core Local AI Engine & Safety
- [x] `T-01` 크로스 포맷 콘텐츠 추출기(PDF/PPTX/DOCX/XLSX/HWPX/Image dHash+OCR/Code/ZIP) (`extractors.py`)
- [x] `T-02` 512d 다국어 내장 임베딩 + Ollama 어댑터 + 5축 Hybrid Scoring 분류기 (`embeddings.py`, `classifier.py`)
- [x] `T-03` 중복(SHA-256/정규화 텍스트/dHash) & PPTX 슬라이드 Diff 버전 계보 (`dedup.py`)
- [x] `T-04` 개발자 PC 안전장치 & 경로/심볼릭링크/실행파일/SPA Traversal 보안 강화 (`safety.py`, `file_ops.py`, `server.py`)

### Phase 2 — macOS Finder UX, Zero-Move Virtual Tree & RAG
- [x] `T-05` 순백 macOS Finder 1:1 미니멀 UI(Icons/List/Miller Columns, 52px 트래픽 라이트 여백, Quick Look) (`App.tsx`, `FinderView.tsx`)
- [x] `T-06` Zero-Move AI 가상 폴더 트리 & 구조표 + Markdown 복사 (`virtual_tree.py`, `VirtualTreeBlueprintView.tsx`)
- [x] `T-07` 상단 통합 `⌘K` Local RAG 검색 & 인용 점프 (`rag.py`, `search.py`, `RagSearchBar.tsx`)
- [x] `T-08` 지속 진화형 백그라운드 인덱서(재배치 · 병합 · 분화 · 세대 로그) (`bg_indexer.py`, `evolution.py`)

### Phase 3 — macOS Only Packaging, Branding & i18n
- [x] `T-09` 학사모 Finder 아이콘(PNG/ICNS) 생성, `Smart Finder` 앱명/Dock 고정, macOS Only 전환 (`desktop/`, `scripts/install-mac-app.sh`)
- [x] `T-10` 기본 영어(`en`) + 설정 한국어(`ko`) 전환 i18n 및 영문 `README.md` / `README.ko.md` (`frontend/src/i18n.tsx`)
- [x] `T-11` PyInstaller 독립 백엔드 + `electron-builder` macOS `arm64` `.dmg`/`.zip` 빌드 및 GitHub Release `Beta-1.0.0` 발행 (`scripts/build-mac-release.sh`)

### Phase 4 — 10,000-Item Scale, Git Project Grouping & Settings/Audit Tab
- [x] `T-12` macOS `_watchdog_fsevents` TCC GIL 교착 수정 (`PollingObserver` + 지연 기동)
- [x] `T-13` 인덱싱 상한 10,000개 BFS 탐색 + `MiniBatchKMeans`/O(N) 응집도/벡터화 진화 최적화
- [x] `T-14` Git 저장소 프로젝트 폴더 단위 요약 인덱싱(`is_dir=True`, `kind="Git Project"`), 숨김 캐시 정리, 대용량 메타데이터, `tokenizer.json` 오탐 수정
- [x] `T-15` 전용 `Settings & Tuning` 4-탭 화면, `/api/audit/counts` 실제 루트 vs Smart Finder 대조표, macOS TCC `Info.plist` 권한 설명 & 원클릭 개인정보 설정 이동

---

## 2. 다음 릴리즈 백로그 (Beta-1.0.1 / v1.0.0)

- [ ] `T-16` **Beta-1.0.1 GitHub Release 발행**: Phase 4 변경사항(10,000 상한, Git 프로젝트 폴더, 전용 설정·튜닝 탭, 파일 수 대조표, TCC `Info.plist`)을 `Smart-Finder-Beta-1.0.1-macOS-arm64.dmg`로 패키징 및 릴리즈
- [ ] `T-17` **기본 스크린샷·다운로드 분류 규칙 고도화**: macOS 한글/영문 스크린샷(`스크린샷 YYYY-MM-DD`, `Screenshot YYYY-MM-DD`)을 `03. Personal/Screenshots`로 정확히 분류하도록 기본 Taxonomy 키워드/규칙 보강
- [ ] `T-18` **온보딩 macOS 권한 체크 위저드**: 최초 실행 시 `permission_blocked_count > 0`이면 Finder 진입 직후 1회 권한 허용 가이드 배너 노출
- [ ] `T-19` **Apple Developer ID 서명 및 Notarization (v1.0.0)**: `xattr -cr` 없이 macOS Gatekeeper를 바로 통과하는 정식 서명 `.dmg` 빌드 파이프라인 구성
- [ ] `T-20` **Universal Binary (`arm64` + `x64`) 또는 자동 업데이트(`electron-updater`) 검토**

---

## 3. 요구사항 ↔ 검증 매트릭스 (Traceability Matrix)

| 요구사항 ID | 자동화 테스트 (`backend/tests/test_tidy_ai.py`) / 검증 수단 | 상태 |
|---|---|---|
| `FR-01`, `NFR-05` | `test_finder_fs_and_rag_query`, Playwright 시각 검증, `lsappinfo` 확인 | PASS |
| `FR-02`, `FR-03` | `test_safety_guards`, `test_git_project_folder_large_file_hidden_and_tokenizer` | PASS |
| `FR-04` | `test_demo_scenario_classification_and_versions`, `test_auto_cluster_mode_b`, `test_zero_move_virtual_ai_folder_tree_and_structure_table` | PASS |
| `FR-05` | `test_continuous_folder_evolution`, `test_realtime_watcher_detect_and_approve` | PASS |
| `FR-06` | `test_user_feedback_learning_and_semantic_search`, `test_finder_fs_and_rag_query` | PASS |
| `FR-07` | `test_git_project_folder_large_file_hidden_and_tokenizer` (`/api/audit/counts` + 튜닝 설정 검증), `npm run build` | PASS |
| `FR-08`, `NFR-01` | `scripts/build-mac-release.sh` + `.dmg` 마운트 → `/Applications/Smart Finder.app` 단독 실행 검증 | PASS |
| `NFR-03`, `NFR-04` | `test_security_spa_traversal_and_demo_sandbox_protection`, `test_safety_hardening_and_edge_cases`, `test_finder_security_hardening`, `test_apply_integrity_collision_and_full_undo` | PASS |

### 검증 명령어
```bash
# 1) 프론트엔드 타입체크 & 프로덕션 빌드
cd frontend && npm run build

# 2) 백엔드 16개 전체 단위·통합·보안·진화·대조 테스트
cd backend && .venv/bin/pytest -v

# 3) 데스크탑 스크립트 구문 검증
cd desktop && node --check main.cjs && node --check preload.cjs
```
