<p align="center">
  <img src="desktop/assets/icon.png" alt="Smart Finder Icon" width="140" />
</p>

<h1 align="center">Smart Finder</h1>

<p align="center">
  <strong>Local-First AI Finder — Zero-Move Self-Evolving Virtual Folders &amp; RAG Search</strong><br/>
  macOS / Ubuntu Linux / Windows 크로스 플랫폼 지원
</p>

---

**Smart Finder**는 파일을 직접 폴더마다 정리해 옮길 필요 없이, 아무 곳에나 저장해 둔 로컬 파일들의 **실제 내부 콘텐츠**를 AI가 백그라운드에서 읽고 분석해 **프로젝트·작업 연관성 기반의 가상 폴더 트리**를 자동으로 구성하고, 시간이 지날수록 스스로 폴더 구조를 **지속 진화(재배치 · 병합 · 분화)**시키는 로컬 AI 데스크탑 파일 탐색기입니다.

## 핵심 특징

- **macOS Finder 그대로의 깔끔한 UX (Electron 데스크탑 앱)**
  - 아이콘 보기 · 목록 보기 · **계층(Miller Columns) 보기** 3종 뷰 및 파일 선택 시 자연스러운 미리보기
  - macOS 네이티브 타이틀바 & 학사모 Finder Dock 아이콘, Windows/Ubuntu 독립 데스크탑 창 지원
- **Zero-Move AI 가상 폴더 트리 & 구조표**
  - **원본 파일은 1바이트도 이동하지 않습니다.** (`Downloads` · `Desktop` · `Documents` 등 아무 데나 저장해도 OK)
  - AI가 프로젝트·작업 연관성(Hybrid Scoring + HDBSCAN 군집)으로 가상 폴더 트리와 **AI 폴더 트리 구조표(작업 응집도 %, 설계 근거, Markdown 내보내기)**를 자동 생성
  - 가상 폴더에서 파일을 더블클릭하면 실제 디스크의 원본 파일이 바로 열립니다.
- **지속 진화형 백그라운드 인덱서 (`Continuous Evolution`)**
  - 앱 실행 시 백그라운드 자동 인덱싱 + `Watchdog` 실시간 감시 시작
  - 주기적으로 전체 구조를 재점검하며 **미분류(`99. Review`) 파일 자동 구제 재배치**, **유사 군집 자동 병합**, **비대·혼합 폴더 자동 분화**를 세대별(1세대, 2세대…)로 기록하며 진화
  - 사용자가 수동 지정한 폴더는 절대 덮어쓰지 않고 피드백으로 학습
- **상단 통합 Local RAG 검색 (`⌘K` / `Ctrl+K`)**
  - 파일 이름이 기억나지 않아도 자연어로 질문하면 로컬 문서 근거(`[1]`, `[2]` 인용) 기반 답변과 근거 파일을 즉시 반환하고, 클릭 시 Finder가 해당 파일 위치로 점프
- **멀티포맷 콘텐츠 추출 & 개발자 PC 안전장치**
  - PDF(PyMuPDF + OCR 폴백), PPTX(슬라이드·표·노트), DOCX, XLSX, HWPX/HWP, 이미지(Pillow `dHash` + OCR), 코드·텍스트, ZIP/TAR 내부 목록
  - `.git` 프로젝트, `node_modules`, `.venv`, `.ssh`, `.aws`, `.env`/인증키, OS 시스템 폴더, 심볼릭 링크 자동 보호 · 외부 인터넷 AI API 기본 차단 · 회사(`work`)/개인(`personal`) SQLite 인덱스 분리

---

## 빠른 실행 (macOS / Ubuntu / Windows)

### 데스크탑 앱 실행 (추천)

macOS / Ubuntu Linux:
```bash
./scripts/start-desktop.sh
```

Windows (CMD / PowerShell):
```bat
scripts\start-desktop.bat
```
```powershell
.\scripts\start-desktop.ps1
```

### 웹 브라우저 모드 실행
```bash
# macOS / Ubuntu
./scripts/start.sh

# Windows
scripts\start.bat
```

---

## 로컬 Ollama / RTX GPU 서버 연동 (선택)

외부 모델 다운로드 없이 내장 다국어 하이브리드 임베딩 & 로컬 Extractive RAG로 오프라인에서 즉시 동작합니다.  
로컬 PC 또는 사설망/Tailscale AI 서버에 **Ollama (`bge-m3`, `qwen3:4b`)**가 실행 중이라면 우측 상단 **`···` → `설정`**에서 Ollama 주소를 입력해 LLM·임베딩을 즉시 업그레이드할 수 있습니다.

---

## 테스트 실행

```bash
cd backend
.venv/bin/pytest -v
```

## 프로젝트 구조

```text
Smart-Finder/
├── desktop/                 # Electron 크로스 플랫폼 데스크탑 앱 + 아이콘 (PNG/ICNS/ICO)
├── frontend/                # React + TypeScript + Vite + Tailwind (macOS Finder UI)
├── backend/
│   ├── pyproject.toml
│   ├── tidy_ai/
│   │   ├── bg_indexer.py    # 백그라운드 자동 인덱서 + 멀티 폴더 실시간 Watchdog
│   │   ├── evolution.py     # 지속 진화 엔진 (재배치 · 병합 · 분화 · 세대 로그)
│   │   ├── virtual_tree.py  # Zero-Move AI 가상 폴더 트리 & 구조표 엔진
│   │   ├── rag.py           # Local-First RAG 질의응답 엔진
│   │   ├── classifier.py    # 5축 Hybrid Scoring + HDBSCAN 군집화
│   │   ├── extractors.py    # PDF/PPTX/DOCX/XLSX/HWPX/OCR+dHash/Code/ZIP 추출기
│   │   ├── dedup.py         # SHA-256 / 정규화 텍스트 / dHash 중복 & 버전 계보
│   │   ├── safety.py        # 개발자 PC 안전장치 & 크로스 플랫폼 경로 보안
│   │   └── server.py        # FastAPI REST API + SPA 정적 서빙
│   └── tests/
│       └── test_tidy_ai.py  # 단위·통합·보안·진화 회귀 테스트 (15 suites)
└── scripts/                 # macOS / Ubuntu / Windows 실행 스크립트
```
