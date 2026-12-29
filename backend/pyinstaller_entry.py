"""PyInstaller standalone entrypoint for Smart Finder macOS desktop app."""

from __future__ import annotations

import argparse
import multiprocessing

import uvicorn

from tidy_ai.server import app


def main() -> int:
    multiprocessing.freeze_support()
    parser = argparse.ArgumentParser(prog="smart-finder-backend")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8742)
    args = parser.parse_args()
    uvicorn.run(app, host=args.host, port=args.port, log_level="warning")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
