<p align="center">
  <img src="desktop/assets/icon.png" alt="Smart Finder Icon" width="140" />
</p>

<h1 align="center">Smart Finder</h1>

<p align="center">
  <strong>Local-First AI Finder — Zero-Move Self-Evolving Virtual Folders &amp; RAG Search</strong><br/>
  Cross-platform desktop app for macOS, Ubuntu Linux, and Windows<br/><br/>
  <strong>English</strong> | <a href="README.ko.md">한국어</a>
</p>

---

**Smart Finder** is a local-first AI desktop file explorer designed so you never have to manually sort files into folders again. Drop your files anywhere (`Downloads`, `Desktop`, `Documents`, etc.) — Smart Finder reads the **actual contents** inside documents, slides, spreadsheets, images, code, and archives in the background, automatically constructs a **zero-move virtual folder tree** grouped by project and task relevance, and **continuously evolves** that structure over time (rehoming, merging, and splitting folders as your work grows).

## Key Features

- **Clean Native macOS Finder UX (Cross-Platform Electron Desktop App)**
  - Icons, List, and **Miller Columns** views with instant Quick Look preview and AI content summary
  - Native macOS titlebar, `/Applications/Smart Finder.app` bundle + Dock pinning script, and standalone desktop windows on Windows & Ubuntu
  - **Bilingual UI (`en` default, switchable to `ko` in Settings)**
- **Zero-Move AI Virtual Folder Tree & Structure Table**
  - **Zero bytes moved on disk.** Your original files stay right where you saved them.
  - Builds a hierarchical virtual folder tree using **5-axis Hybrid Scoring + HDBSCAN clustering**, complete with an inspectable **AI Structure Table** (task cohesion %, AI rationale, and one-click Markdown export).
  - Double-clicking any file inside a virtual folder opens the real file directly in its default OS app.
- **Self-Evolving Background Indexer (`Continuous Evolution`)**
  - Starts indexing key folders automatically on launch and watches for new/modified files in real time via `Watchdog`.
  - Periodically re-evaluates the entire virtual tree across generations (Gen 1, Gen 2, …):
    - **Rehome**: rescues uncategorized files from `99. Review` as stronger project context emerges
    - **Merge**: consolidates redundant auto-generated clusters
    - **Split**: subdivides oversized or low-cohesion folders into cleaner subtopics
  - Manual folder overrides are strictly preserved and learned as user feedback.
- **Integrated Top-Bar Local RAG Search (`⌘K` / `Ctrl+K`)**
  - Ask natural-language questions about your files even when you forget the filename.
  - Returns grounded local answers with clickable `[1]`, `[2]` citations that jump straight to the file inside Smart Finder.
- **Multi-Format Content Extraction & Developer PC Guardrails**
  - Extracts text and metadata from **PDF** (PyMuPDF + OCR fallback), **PPTX** (slides, tables, notes), **DOCX**, **XLSX**, **HWPX/HWP**, **Images** (Pillow `dHash` + OCR), **Source Code / Text**, and **ZIP/TAR** manifests.
  - Automatically protects `.git` repositories, `node_modules`, `.venv`, `.ssh`, `.aws`, `.gnupg`, `.env`/private keys, OS system directories, and symlinks.
  - External cloud AI APIs are **disabled by default**; `work` and `personal` profiles use completely separate SQLite indexes.

---

## Quick Start (macOS / Ubuntu / Windows)

### Desktop App (Recommended)

**macOS / Ubuntu Linux:**
```bash
./scripts/start-desktop.sh
```

**macOS — Install `/Applications/Smart Finder.app` & Pin to Dock:**
```bash
./scripts/install-mac-app.sh
```

**Windows (CMD / PowerShell):**
```bat
scripts\start-desktop.bat
```
```powershell
.\scripts\start-desktop.ps1
```

### Browser Mode
```bash
# macOS / Ubuntu
./scripts/start.sh

# Windows
scripts\start.bat
```

---

## Language & Settings

Smart Finder defaults to **English (`en`)**.  
To switch to **Korean (`ko`)** or configure local Ollama models and classification weights:
1. Click the **`···`** button in the top-right toolbar.
2. Open **`Settings (Language · Ollama · Rules)...`**.
3. Choose **`English (en)`** or **`한국어 (ko)`** and click **`Save Settings`**.

---

## Optional: Local Ollama / GPU Server Integration

Smart Finder runs **100% offline out of the box** using its built-in multilingual 512d hybrid embedding engine and local extractive RAG.  
If you run **Ollama** (`bge-m3`, `qwen3:4b`, etc.) locally or on a private LAN / Tailscale GPU server, enter your Ollama URL in **`···` → `Settings`** to upgrade embeddings and LLM folder naming/RAG generation.

---

## Running Tests

```bash
cd backend
.venv/bin/pytest -v
```

## Project Structure

```text
Smart-Finder/
├── desktop/                 # Cross-platform Electron app + icons (PNG/ICNS/ICO)
├── frontend/                # React + TypeScript + Vite + Tailwind (macOS Finder UI + en/ko i18n)
├── backend/
│   ├── pyproject.toml
│   ├── tidy_ai/
│   │   ├── bg_indexer.py    # Background auto-indexer + multi-folder Watchdog
│   │   ├── evolution.py     # Continuous evolution engine (rehome · merge · split · gen log)
│   │   ├── virtual_tree.py  # Zero-Move AI virtual folder tree & structure table
│   │   ├── rag.py           # Local-first RAG Q&A engine
│   │   ├── classifier.py    # 5-axis Hybrid Scoring + HDBSCAN clustering
│   │   ├── extractors.py    # PDF/PPTX/DOCX/XLSX/HWPX/OCR+dHash/Code/ZIP extractors
│   │   ├── dedup.py         # SHA-256 / normalized text / dHash dedup & version genealogy
│   │   ├── safety.py        # Developer PC safety guardrails & cross-platform path security
│   │   └── server.py        # FastAPI REST API + SPA static hosting
│   └── tests/
│       └── test_tidy_ai.py  # Unit, integration, security & evolution regression tests (15 suites)
└── scripts/                 # macOS / Ubuntu / Windows launchers + macOS Dock installer
```
