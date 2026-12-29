#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BACKEND_DIR="$ROOT_DIR/backend"
FRONTEND_DIR="$ROOT_DIR/frontend"

echo "=== Smart Finder — Local AI File Organizer (macOS / Ubuntu) ==="

# 1. Python 가상환경 준비
if [ ! -d "$BACKEND_DIR/.venv" ]; then
  echo "[1/3] Python 가상환경 생성 및 백엔드 설치..."
  if command -v uv >/dev/null 2>&1; then
    (cd "$BACKEND_DIR" && uv venv .venv && uv pip install --python .venv/bin/python -e ".[hwp]")
  else
    python3 -m venv "$BACKEND_DIR/.venv"
    "$BACKEND_DIR/.venv/bin/pip" install --upgrade pip
    "$BACKEND_DIR/.venv/bin/pip" install -e "$BACKEND_DIR[hwp]"
  fi
fi

# 2. 프론트엔드 빌드 확인
if [ ! -f "$FRONTEND_DIR/dist/index.html" ]; then
  echo "[2/3] 프론트엔드 UI 빌드..."
  (cd "$FRONTEND_DIR" && npm install && npm run build)
fi

# 3. 서버 실행 및 브라우저 자동 열기
HOST="${TIDY_AI_HOST:-127.0.0.1}"
PORT="${TIDY_AI_PORT:-8742}"
echo "[3/3] 서버 실행: http://$HOST:$PORT"
exec "$BACKEND_DIR/.venv/bin/tidy-ai" serve --host "$HOST" --port "$PORT" --open
