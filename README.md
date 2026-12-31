# Smart Finder (macOS Only · 100% Pure Rust)

> **Language**: **English** | [한국어](README.ko.md)

**Smart Finder** is a native **macOS Only** local-first AI Finder built in **100% Pure Rust** (zero Python, zero Node.js, zero Electron).
Drop files anywhere on your Mac — Smart Finder reads their actual contents locally, groups them into a **Zero-Move Self-Evolving AI Virtual Folder Tree**, manages Git repositories as single project folders, and lets you query everything with **instant `⌘K` Local RAG Search**.

---

## Why 100% Pure Rust?

- **Single Native Mach-O Binary (~6.6 MB, DMG ~5.0 MB)**: No Chromium/Electron bundle, no Python virtualenv, no OpenGL canvas emulation, no localhost HTTP server startup delay.
- **100% Authentic macOS Native AppKit Finder UI (`objc2-app-kit`)**: Rendered directly by macOS (`NSSplitViewController` floating Liquid Glass sidebar, `NSToolbar` unified pill controls, `NSTableViewStyle::Inset` rounded alternating rows, real `NSWorkspace` file/app icons, Apple SF Symbols, native `NSPopover` RAG answers, and `NSOpenPanel`).
- **Zero-Move Virtual Folders**: Your physical files stay untouched on disk. Smart Finder projects a clean AI folder hierarchy over your existing folders and never moves or deletes files automatically.
- **Self-Evolving AI Structure**: Runs continuous background evolution passes (`Rehome` / `Merge` / `Split`) while strictly preserving your manual renames and overrides (`manual_override`).
- **Git Project Folder Grouping**: Automatically detects `.git` repositories and indexes each repository as **1 single read-only Git Project folder** (stripping any embedded tokens/credentials from `.git/config`) instead of unpacking thousands of source files.
- **Real-Time Count Audit & Tuning (`Settings & Tuning`)**: Dedicated 4-tab Settings screen comparing exact disk counts vs. indexed DB counts per folder (with TCC permission diagnostics), tunable max index limit (`500 – 20,000`, default `10,000`), cluster granularity, hybrid scoring weights, taxonomy rules, and instant **English (`en`) / 한국어 (`ko`)** switching.
- **100% Local-First Security**: External cloud AI APIs are disabled by default. Built-in Rust 512-dim multilingual embeddings & extractive RAG work fully offline; optional local/Tailscale private Ollama is supported with strict private-IP enforcement.

---

## Quick Start (macOS Apple Silicon / Intel)

### Prerequisites
- macOS 13.0+ (Ventura or later)
- Rust toolchain (`rustup` / `cargo`)

### Run from Source
```bash
git clone https://github.com/mackim-3768/Smart-Finder.git
cd Smart-Finder
cargo run --release
```

### Run CLI Count Audit Smoke Check
```bash
cargo run --release -- --audit
```

### Run Full Test Suite
```bash
cargo test
```

### Build macOS `.app`, `.dmg`, and `.zip`
```bash
chmod +x scripts/build-mac-release.sh
./scripts/build-mac-release.sh Beta-1.0.1
```

Artifacts are written to `release/`:
- `release/Smart Finder.app`
- `release/Smart-Finder-Beta-1.0.1-macOS-arm64.dmg`
- `release/Smart-Finder-Beta-1.0.1-macOS-arm64.zip`
- `release/SHA256SUMS.txt`

To install to `/Applications`:
```bash
ditto "release/Smart Finder.app" "/Applications/Smart Finder.app"
xattr -cr "/Applications/Smart Finder.app"
open -a "/Applications/Smart Finder.app"
```

---

## Architecture (Pure Rust Single Language)

```
src/
├── main.rs          # Native eframe window entrypoint + --audit CLI + embedded icon
├── lib.rs           # Crate root
├── config.rs        # TidySettings, AppLanguage (en/ko), HybridWeights, local/private URL policy
├── models.rs        # FileRecord, VirtualTreeSnapshot, EvolutionRunResult, RagResponse, CountAudit
├── safety.rs        # Dev-Mac guardrails (.env, keys, .ssh, system dirs, ML tokenizer allowlist, NFC)
├── db.rs            # Bundled SQLite (rusqlite WAL) per-profile store (work / personal)
├── extractors.rs    # Pure Rust parsers: DOCX/PPTX/XLSX/HWPX/ZIP (zip+quick-xml), PDF (lopdf), Image dHash, Code
├── scanner.rs       # Depth-fair BFS scanner (up to 10,000 items), Git repo grouping, fast partial hash for large files
├── embeddings.rs    # 512d multilingual FNV-1a word+trigram embeddings (rayon parallel) + optional local Ollama
├── classifier.rs    # 5-axis Hybrid Scoring + O(N·K) cosine K-Means clustering + clean topic naming
├── dedup.rs         # SHA-256 exact duplicates + document version genealogy (_rev2, _v4, 최종)
├── virtual_tree.rs  # Zero-Move virtual tree, O(N) centroid cohesion, structure table & Markdown export
├── evolution.rs     # Continuous Rehome / Merge / Split evolution engine preserving manual_override
├── rag.rs           # Hybrid semantic + keyword local RAG with [1]/[2] citations & jump-to-file
├── audit.rs         # 2.2s timeout-bounded macOS TCC-safe disk-vs-DB count parity audit
├── bg_indexer.rs    # Pure Rust background sync & periodic evolution thread
├── i18n.rs          # Default English (en) + instant Korean (ko) dictionary
└── ui/              # 100% Native macOS AppKit UI (objc2-app-kit: Liquid Glass Sidebar, Unified Toolbar, Inset List/Columns/Icons, Blueprint, 4-tab Settings, ⌘K RAG Popover)
```

---

## Specification-Driven Development (SDD)

All product invariants, architecture decisions, and acceptance criteria are tracked in [`specs/`](specs/):
- [`specs/constitution.md`](specs/constitution.md) — Non-negotiable Pure Rust, local-first, and safety invariants
- [`specs/requirements.md`](specs/requirements.md) — User stories & acceptance criteria
- [`specs/design.md`](specs/design.md) — Single-binary Rust architecture & data schemas
- [`specs/tasks.md`](specs/tasks.md) — Implementation & migration checklist

---

## Safety Guardrails for Developer Macs

- **Zero-Move / Zero-Delete**: Never automatically moves, overwrites, or deletes physical files.
- **Git Repositories**: Indexed as 1 read-only `Git Project` folder; `.git/config` remote credentials are stripped before indexing.
- **Sensitive Files Blocked**: `.env*`, `*.pem`, `*.key`, `*.p12`, `token.json`, `credentials.json`, `.ssh`, `.aws`, `.kube`, macOS system directories (`/System`, `/Library`, `/Applications`).
- **ML Allowlist**: Benign model config files (`tokenizer.json`, `tokenizer_config.json`, `vocab.json`) are never falsely flagged as credentials.
- **macOS TCC Protection**: Protected folders (`~/Downloads`, `~/Desktop`, `~/Documents`) use a bounded timeout probe so denied permissions never freeze the UI and show a 1-click button to open **Privacy & Security → Files and Folders**.

---

## License

MIT
