"""TIDY AI 크로스 플랫폼 CLI (serve / plan / apply / undo / search / watch / demo)."""

from __future__ import annotations

import argparse
import json
import sys
import time
import webbrowser
from pathlib import Path

import uvicorn

from .config import get_data_root
from .db import ProfileDatabase
from .demo_seed import create_demo_workspace
from .file_ops import apply_plan, rollback_batch
from .planner import build_organization_plan
from .search import semantic_search
from .watcher import FolderWatcherManager


def cmd_serve(args: argparse.Namespace) -> int:
    url = f"http://{args.host}:{args.port}"
    print(f"[TIDY AI] 로컬 서버 시작: {url} (종료: Ctrl+C)")
    if args.open_browser:
        webbrowser.open(url)
    uvicorn.run("tidy_ai.server:app", host=args.host, port=args.port, reload=args.reload)
    return 0


def cmd_demo(args: argparse.Namespace) -> int:
    base = Path(args.dir).expanduser() if args.dir else (get_data_root() / "demo_sandbox")
    paths = create_demo_workspace(base)
    print(json.dumps(paths, ensure_ascii=False, indent=2))
    return 0


def cmd_plan(args: argparse.Namespace) -> int:
    db = ProfileDatabase(args.profile)
    settings = db.load_settings()
    plan, summary = build_organization_plan(
        source_dir=Path(args.source),
        target_root=Path(args.target),
        settings=settings,
        db=db,
        mode=args.mode,
        threshold=args.threshold,
    )
    print(f"Plan ID: {plan.plan_id} (Dry Run — 원본 파일 변경 없음)")
    print(
        f"스캔: {summary.total_scanned}개 | 인덱싱: {summary.total_indexed}개 | "
        f"안전 제외: {summary.total_excluded}개 | 추천: {plan.recommended_count}개 | "
        f"검토: {plan.review_count}개 | 중복: {plan.duplicate_count}개"
    )
    print("-" * 78)
    for item in plan.items:
        mark = "✓" if item.selected else "·"
        print(f" [{mark}] {item.score:5.1f}점 | {item.status:11s} | {item.filename}  ->  {item.target_folder}/{item.target_filename}")
    return 0


def cmd_apply(args: argparse.Namespace) -> int:
    db = ProfileDatabase(args.profile)
    settings = db.load_settings()
    plan = db.get_plan(args.plan_id) if args.plan_id else db.get_latest_plan()
    if plan is None:
        print("적용할 정리 계획이 없습니다. 먼저 `tidy-ai plan`을 실행하세요.", file=sys.stderr)
        return 1
    batch, _ = apply_plan(plan, settings, db)
    print(f"Batch ID: {batch.batch_id} | 이동 완료: {batch.moved_count}개 | 실패: {batch.failed_count}개")
    print(f"원상복구 명령: tidy-ai undo --profile {args.profile} --batch-id {batch.batch_id}")
    return 0


def cmd_undo(args: argparse.Namespace) -> int:
    db = ProfileDatabase(args.profile)
    batch_id = args.batch_id
    if not batch_id:
        batches = [b for b in db.list_batches(limit=10) if b.status != "rolled_back"]
        if not batches:
            print("원상복구할 작업 이력이 없습니다.", file=sys.stderr)
            return 1
        batch_id = batches[0].batch_id
    batch = rollback_batch(batch_id, db)
    print(f"원상복구 완료: {batch.batch_id} (상태: {batch.status})")
    return 0


def cmd_search(args: argparse.Namespace) -> int:
    db = ProfileDatabase(args.profile)
    settings = db.load_settings()
    results = semantic_search(args.query, settings, db, top_k=args.top_k)
    if not results:
        print("일치하는 파일이 없습니다.")
        return 0
    for r in results:
        print(f"[{r.score:5.1f}점] {r.filename} ({r.folder_label})")
        print(f"   경로: {r.path}")
        print(f"   발췌: {r.snippet}")
    return 0


def cmd_watch(args: argparse.Namespace) -> int:
    mgr = FolderWatcherManager()
    mgr.start(
        profile=args.profile,
        watch_dir=Path(args.source),
        target_root=Path(args.target),
        auto_move=args.auto_move,
    )
    print(f"[TIDY AI Watcher] 감시 시작: {args.source} -> {args.target} (auto_move={args.auto_move})")
    try:
        while True:
            time.sleep(1.0)
    except KeyboardInterrupt:
        mgr.stop()
        print("\n[TIDY AI Watcher] 감시 종료")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="tidy-ai", description="TIDY AI — Local AI File Organizer")
    sub = parser.add_subparsers(dest="command")

    p_serve = sub.add_parser("serve", help="로컬 AI 웹/데스크톱 UI 서버 실행")
    p_serve.add_argument("--host", default="127.0.0.1")
    p_serve.add_argument("--port", type=int, default=8742)
    p_serve.add_argument("--reload", action="store_true")
    p_serve.add_argument("--open", dest="open_browser", action="store_true")
    p_serve.set_defaults(func=cmd_serve)

    p_demo = sub.add_parser("demo", help="기획서 시나리오 체험용 샘플 파일셋 생성")
    p_demo.add_argument("--dir", default=None)
    p_demo.set_defaults(func=cmd_demo)

    p_plan = sub.add_parser("plan", help="Dry Run 정리 미리보기 계획 생성")
    p_plan.add_argument("--source", required=True)
    p_plan.add_argument("--target", required=True)
    p_plan.add_argument("--profile", default="work")
    p_plan.add_argument("--mode", choices=["existing", "auto_cluster", "hybrid"], default="hybrid")
    p_plan.add_argument("--threshold", type=float, default=None)
    p_plan.set_defaults(func=cmd_plan)

    p_apply = sub.add_parser("apply", help="생성된 정리 계획 실제 실행")
    p_apply.add_argument("--plan-id", default=None)
    p_apply.add_argument("--profile", default="work")
    p_apply.set_defaults(func=cmd_apply)

    p_undo = sub.add_parser("undo", help="배치 단위 전체 원상복구")
    p_undo.add_argument("--batch-id", default=None)
    p_undo.add_argument("--profile", default="work")
    p_undo.set_defaults(func=cmd_undo)

    p_search = sub.add_parser("search", help="자연어 시맨틱 파일 검색")
    p_search.add_argument("query")
    p_search.add_argument("--profile", default="work")
    p_search.add_argument("--top-k", type=int, default=10)
    p_search.set_defaults(func=cmd_search)

    p_watch = sub.add_parser("watch", help="폴더 실시간 감시 데몬 실행")
    p_watch.add_argument("--source", required=True)
    p_watch.add_argument("--target", required=True)
    p_watch.add_argument("--profile", default="work")
    p_watch.add_argument("--auto-move", action="store_true")
    p_watch.set_defaults(func=cmd_watch)

    args = parser.parse_args(argv)
    if not hasattr(args, "func"):
        parser.print_help()
        return 0
    return int(args.func(args))


if __name__ == "__main__":
    raise SystemExit(main())
