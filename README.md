<p align="center">
  <img src="desktop/assets/icon.png" alt="Smart Finder Icon" width="140" />
</p>

<h1 align="center">Smart Finder</h1>

<p align="center">
  <strong>Local-First AI Finder for macOS — Zero-Move Self-Evolving Virtual Folders &amp; RAG Search</strong><br/>
  macOS Only (Apple Silicon <code>arm64</code> · macOS 12+)<br/><br/>
  <strong>English</strong> | <a href="README.ko.md">한국어</a>
</p>

---

**Smart Finder** is a local-first AI desktop file explorer built specifically for **macOS**. Drop your files anywhere (`Downloads`, `Desktop`, `Documents`, etc.) — Smart Finder reads the **actual contents** inside documents, slides, spreadsheets, images, code, and archives in the background, automatically constructs a **zero-move virtual folder tree** grouped by project and task relevance, and **continuously evolves** that structure over time (rehoming, merging, and splitting folders as your work grows).

## Download (macOS Installer — Beta-1.0.0)

Download the latest standalone `.dmg` installer (Python & AI engine bundled — no setup required) from [**GitHub Releases (`Beta-1.0.0`)**](https://github.com/mackim-3768/Smart-Finder/releases/tag/Beta-1.0.0):

1. Download **`Smart-Finder-Beta-1.0.0-macOS-arm64.dmg`**.
2. Open the `.dmg` and drag **Smart Finder** into **Applications**.
3. First launch (unsigned Beta build): if macOS Gatekeeper warns that the app is from an unidentified developer, run once in Terminal or use **Right-Click → Open**:
   ```bash
   xattr -cr "/Applications/Smart Finder.app"
   ```

---

## Key Features

- **Clean Native macOS Finder UX**
  - Icons, List, and **Miller Columns** views with instant Quick Look preview and AI content summary
  - Native macOS hidden-inset titlebar, custom Finder graduation-cap icon, and Dock pinning support
  - **Bilingual UI (`en` default, switchable to `ko` in Settings)**
- **Zero-Move AI Virtual Folder Tree & Structure Table**
  - **Zero bytes moved on disk.** Your original files stay right where you saved them.
  - Builds a hierarchical virtual folder tree using **5-axis Hybrid Scoring + HDBSCAN clustering**, complete with an inspectable **AI Structure Table** (task cohesion %, AI rationale, and one-click Markdown export).
  - Double-clicking any file inside a virtual folder opens the real file directly in its default macOS app.
- **Self-Evolving Background Indexer (`Continuous Evolution`)**
  - Starts indexing `Downloads`, `Desktop`, and `Documents` automatically on launch and watches for new/modified files in real time.
  - Periodically re-evaluates the entire virtual tree across generations (Gen 1, Gen 2, …):
    - **Rehome**: rescues uncategorized files from `99. Review` as stronger project context emerges
    - **Merge**: consolidates redundant auto-generated clusters
    - **Split**: subdivides oversized or low-cohesion folders into cleaner subtopics
  - Manual folder overrides are strictly preserved and learned as user feedback.
- **Integrated Top-Bar Local RAG Search (`⌘K`)**
  - Ask natural-language questions about your files even when you forget the filename.
  - Returns grounded local answers with clickable `[1]`, `[2]` citations that jump straight to the file inside Smart Finder.
- **Multi-Format Content Extraction & Developer Mac Guardrails**
  - Extracts text and metadata from **PDF** (PyMuPDF + OCR fallback), **PPTX** (slides, tables, notes), **DOCX**, **XLSX**, **HWPX/HWP**, **Images** (Pillow `dHash` + OCR), **Source Code / Text**, and **ZIP/TAR** manifests.
  - Automatically protects `.git` repositories, `node_modules`, `.venv`, `.ssh`, `.aws`, `.gnupg`, `.env`/private keys, macOS system folders, and symlinks.
  - External cloud AI APIs are **disabled by default**; `work` and `personal` profiles use completely separate SQLite indexes.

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

## Build from Source (macOS Developers)

```bash
# Run desktop app in development mode
./scripts/start-desktop.sh

# Build standalone macOS .dmg & .zip installer (desktop/release/)
./scripts/build-mac-release.sh

# Run backend test suite
cd backend && .venv/bin/pytest -v
```

## Project Structure

```text
Smart-Finder/
├── desktop/                 # macOS Electron app + electron-builder DMG config + icons
├── frontend/                # React + TypeScript + Vite + Tailwind (macOS Finder UI + en/ko i18n)
├── backend/
│   ├── pyproject.toml
│   ├── pyinstaller_entry.py # Standalone macOS backend binary entrypoint
│   ├── tidy_ai/
│   │   ├── bg_indexer.py    # Background auto-indexer + real-time watcher
│   │   ├── evolution.py     # Continuous evolution engine (rehome · merge · split · gen log)
│   │   ├── virtual_tree.py  # Zero-Move AI virtual folder tree & structure table
│   │   ├── rag.py           # Local-first RAG Q&A engine
│   │   ├── classifier.py    # 5-axis Hybrid Scoring + HDBSCAN clustering
│   │   ├── extractors.py    # PDF/PPTX/DOCX/XLSX/HWPX/OCR+dHash/Code/ZIP extractors
│   │   ├── dedup.py         # SHA-256 / normalized text / dHash dedup & version genealogy
│   │   ├── safety.py        # Developer Mac safety guardrails & path security
│   │   └── server.py        # FastAPI REST API + SPA static hosting
│   └── tests/
│       └── test_tidy_ai.py  # Unit, integration, security & evolution regression tests (15 suites)
└── scripts/                 # macOS dev launcher, Dock installer & DMG release builder
```
