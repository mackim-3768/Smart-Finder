#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BACKEND_DIR="$ROOT_DIR/backend"
FRONTEND_DIR="$ROOT_DIR/frontend"
DESKTOP_DIR="$ROOT_DIR/desktop"

echo "=== Smart Finder — Local AI Finder Desktop App (macOS / Ubuntu) ==="

if [ ! -d "$BACKEND_DIR/.venv" ]; then
  echo "[1/3] Python 백엔드 가상환경 설치..."
  if command -v uv >/dev/null 2>&1; then
    (cd "$BACKEND_DIR" && uv venv .venv && uv pip install --python .venv/bin/python -e ".[hwp]")
  else
    python3 -m venv "$BACKEND_DIR/.venv"
    "$BACKEND_DIR/.venv/bin/pip" install --upgrade pip
    "$BACKEND_DIR/.venv/bin/pip" install -e "$BACKEND_DIR[hwp]"
  fi
fi

if [ ! -f "$FRONTEND_DIR/dist/index.html" ]; then
  echo "[2/3] 프론트엔드 UI 빌드..."
  (cd "$FRONTEND_DIR" && npm install && npm run build)
fi

if [ ! -d "$DESKTOP_DIR/node_modules/electron" ]; then
  echo "[3/3] Electron 데스크탑 런타임 설치..."
  (cd "$DESKTOP_DIR" && npm install)
fi

echo "Smart Finder 데스크탑 앱 실행..."
exec npm --prefix "$DESKTOP_DIR" start
