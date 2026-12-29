#!/usr/bin/env bash
set -euo pipefail

if [ "$(uname -s)" != "Darwin" ]; then
  echo "Smart Finder Beta-1.0.0 release build is macOS only."
  exit 1
fi

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BACKEND_DIR="$ROOT_DIR/backend"
FRONTEND_DIR="$ROOT_DIR/frontend"
DESKTOP_DIR="$ROOT_DIR/desktop"

echo "[1/4] Building Frontend UI..."
(cd "$FRONTEND_DIR" && npm run build)

echo "[2/4] Building Standalone macOS Python Backend (PyInstaller)..."
rm -rf "$BACKEND_DIR/build" "$BACKEND_DIR/dist"
(
  cd "$BACKEND_DIR"
  .venv/bin/pyinstaller \
    --noconfirm \
    --clean \
    --onedir \
    --name smart-finder-backend \
    --hidden-import uvicorn.logging \
    --hidden-import uvicorn.loops.auto \
    --hidden-import uvicorn.loops.asyncio \
    --hidden-import uvicorn.protocols.http.auto \
    --hidden-import uvicorn.protocols.http.h11_impl \
    --hidden-import uvicorn.protocols.websockets.auto \
    --hidden-import uvicorn.lifespan.on \
    --hidden-import sklearn.utils._typedefs \
    --hidden-import sklearn.neighbors._partition_nodes \
    --hidden-import watchdog.observers.polling \
    --collect-submodules tidy_ai \
    pyinstaller_entry.py
)

echo "[3/4] Packaging macOS DMG & ZIP via electron-builder..."
rm -rf "$DESKTOP_DIR/release"
(cd "$DESKTOP_DIR" && npm run dist:mac)

echo "[4/4] Generating SHA256 checksums..."
(
  cd "$DESKTOP_DIR/release"
  shasum -a 256 Smart-Finder-Beta-1.0.0-macOS-*.dmg Smart-Finder-Beta-1.0.0-macOS-*.zip > SHA256SUMS.txt
  ls -lh Smart-Finder-Beta-1.0.0-macOS-*.dmg Smart-Finder-Beta-1.0.0-macOS-*.zip SHA256SUMS.txt
)
echo "Done! Release artifacts are in $DESKTOP_DIR/release"
