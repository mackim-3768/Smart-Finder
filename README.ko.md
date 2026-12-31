# Smart Finder (macOS 전용 · 100% Pure Rust)

> **언어**: [English](README.md) | **한국어**

**Smart Finder**는 **100% 순수 Rust 단일 언어**로 제작된 **macOS 전용** 로컬 퍼스트 AI 파인더입니다. (Python, Node.js, Electron 의존성 0%)
파일을 아무 폴더에나 저장해 두어도 Smart Finder가 로컬에서 실제 내용을 이해하고 **파일을 옮기지 않는(Zero-Move) 스스로 진화하는 AI 가상 폴더 트리**로 자동 구성하며, 상단 **`⌘K` 로컬 RAG 자연어 검색**으로 즉시 파일을 찾아줍니다.

---

## 왜 100% Pure Rust인가요?

- **단일 네이티브 Mach-O 바이너리 (~6.6 MB, DMG ~5.0 MB)**: Electron/Chromium, Python 가상환경, OpenGL 캔버스 에뮬레이션, 로컬 HTTP 서버 대기 시간이 전혀 없습니다.
- **100% macOS 네이티브 AppKit Finder UI (`objc2-app-kit`)**: macOS OS가 직접 렌더링하는 플로팅 Liquid Glass 사이드바(`NSSplitViewController` + `SourceList`), 통합 알약 툴바(`NSToolbar`), 둥근 줄무늬 목록 뷰(`NSTableViewStyle::Inset`), 실제 `NSWorkspace` 파일/앱 아이콘, Apple SF Symbols, 네이티브 `NSPopover` RAG 답변창을 제공합니다.
- **Zero-Move 가상 폴더**: 원본 파일은 디스크에서 단 1바이트도 이동하거나 삭제하지 않습니다. AI 가상 폴더 트리로 프로젝트별 구조를 탐색하고 원본 파일을 바로 열 수 있습니다.
- **스스로 진화하는 AI 구조**: 백그라운드 진화 엔진(`Rehome` / `Merge` / `Split`)이 주기적으로 구조를 정교화하며, 사용자가 직접 수정한 폴더(`manual_override`)는 절대 덮어쓰지 않습니다.
- **Git 프로젝트 폴더 단위 그룹화**: `.git` 저장소는 내부 소스 파일 수천 개를 풀지 않고 **단일 읽기 전용 `Git Project` 폴더 1개**로 묶어 관리합니다(`.git/config` 내 인증 토큰 자동 제거).
- **설정 및 파일 수 감사 (`Settings & Tuning`)**:
  - **폴더 및 파일 수 감사**: 실제 디스크 파일 수 vs Smart Finder DB 인덱싱 수 1:1 비교 및 macOS 권한(TCC) 진단 + 시스템 설정 원클릭 이동
  - **AI 및 군집화 튜닝**: 최대 인덱싱 파일 수(`500 ~ 20,000`, 기본 `10,000`), 자동 분류 기준 점수, 군집 세분화, 5축 하이브리드 가중치 조절
  - **프로젝트 폴더 규칙**: 사용자 맞춤 폴더 분류 키워드 추가/삭제
  - **일반 · 모델 · 안전**: 기본 영어(`en`) / **한국어(`ko`) 즉시 전환**, 로컬/Tailscale 사설 Ollama 연동
- **100% 로컬 퍼스트 보안**: 외부 클라우드 AI API 호출 기본 차단. 내장 Rust 512차원 다국어 임베딩 및 추출형 RAG로 완전 오프라인 동작합니다.

---

## 빠른 시작 (macOS)

### 요구 사항
- macOS 13.0+ (Ventura 이상)
- Rust 툴체인 (`rustup` / `cargo`)

### 소스에서 바로 실행
```bash
git clone https://github.com/mackim-3768/Smart-Finder.git
cd Smart-Finder
cargo run --release
```

### CLI 파일 수 감사 확인
```bash
cargo run --release -- --audit
```

### 테스트 실행
```bash
cargo test
```

### macOS `.app` / `.dmg` / `.zip` 설치 파일 빌드
```bash
chmod +x scripts/build-mac-release.sh
./scripts/build-mac-release.sh Beta-1.0.1
```

생성 산출물 (`release/`):
- `release/Smart Finder.app`
- `release/Smart-Finder-Beta-1.0.1-macOS-arm64.dmg`
- `release/Smart-Finder-Beta-1.0.1-macOS-arm64.zip`
- `release/SHA256SUMS.txt`

`/Applications` 설치:
```bash
ditto "release/Smart Finder.app" "/Applications/Smart Finder.app"
xattr -cr "/Applications/Smart Finder.app"
open -a "/Applications/Smart Finder.app"
```

---

## SDD 스펙 정의서 (`specs/`)

- [`specs/constitution.md`](specs/constitution.md) — 100% Pure Rust, 로컬 퍼스트, 개발자 맥 안전 불변 규칙
- [`specs/requirements.md`](specs/requirements.md) — 사용자 스토리 및 수용 기준
- [`specs/design.md`](specs/design.md) — 단일 바이너리 Rust 아키텍처 및 데이터 스키마
- [`specs/tasks.md`](specs/tasks.md) — 구현 및 마이그레이션 체크리스트

---

## 라이선스

MIT
