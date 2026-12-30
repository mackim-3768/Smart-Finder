"""TIDY AI 포괄 단위/통합 테스트 스위트."""

from __future__ import annotations

import os
import time
import unicodedata
import zipfile
from pathlib import Path

import pytest
from fastapi.testclient import TestClient

from tidy_ai.config import SafetyConfig, is_local_or_private_url
from tidy_ai.db import ProfileDatabase
from tidy_ai.demo_seed import create_demo_workspace
from tidy_ai.extractors import extract_file_content
from tidy_ai.file_ops import apply_plan, rollback_batch
from tidy_ai.planner import build_organization_plan, update_plan_item_override
from tidy_ai.safety import (
    ensure_within_root,
    is_sensitive_file,
    normalize_text_nfc,
    sanitize_filename,
    sanitize_relative_folder,
)
from tidy_ai.search import semantic_search
from tidy_ai.watcher import FolderWatcherManager


@pytest.fixture()
def isolated_data_dir(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    data_dir = tmp_path / "tidy_data"
    monkeypatch.setenv("TIDY_AI_DATA_DIR", str(data_dir))
    monkeypatch.setenv("TIDY_AI_DISABLE_AUTO_SYNC", "1")
    return data_dir


def test_safety_guards(tmp_path: Path) -> None:
    # 민감 파일 판별
    assert is_sensitive_file(Path(".env"))
    assert is_sensitive_file(Path(".env.production"))
    assert is_sensitive_file(Path("server.key"))
    assert is_sensitive_file(Path("cert.pem"))
    assert is_sensitive_file(Path("id_rsa"))
    assert not is_sensitive_file(Path("회의록.docx"))

    # 외부 API 차단 vs 로컬/Tailscale 허용
    assert is_local_or_private_url("http://127.0.0.1:11434")
    assert is_local_or_private_url("http://localhost:11434")
    assert is_local_or_private_url("http://192.168.0.50:11434")
    assert is_local_or_private_url("http://100.64.0.10:11434")
    assert not is_local_or_private_url("https://api.openai.com/v1")

    # Path traversal 차단 및 크로스 플랫폼 파일명 살균
    assert sanitize_relative_folder("../../etc/passwd") == "etc/passwd"
    assert sanitize_filename("CON.txt").startswith("_CON")
    nfd = unicodedata.normalize("NFD", "회의록_최종.docx")
    assert normalize_text_nfc(nfd) == unicodedata.normalize("NFC", "회의록_최종.docx")

    root = tmp_path / "organized"
    root.mkdir()
    with pytest.raises(ValueError):
        ensure_within_root(tmp_path / "outside.txt", root)


def test_extractors_hwpx_and_code(tmp_path: Path) -> None:
    # HWPX XML 추출 테스트
    hwpx = tmp_path / "제안서.hwpx"
    with zipfile.ZipFile(hwpx, "w") as zf:
        zf.writestr(
            "Contents/section0.xml",
            '<?xml version="1.0" encoding="UTF-8"?><sec><p><t>와이온랩 Care-Light 학교폭력 예방 사업계획서</t></p></sec>',
        )
    out = extract_file_content(hwpx, ocr_enabled=False)
    assert out.method == "hwpx-xml"
    assert "와이온랩" in out.text
    assert "Care-Light" in out.text

    # 코드 파일 심볼 추출 테스트
    py_file = tmp_path / "deploy_aws.py"
    py_file.write_text("def audit_aws_security():\n    return True\n", encoding="utf-8")
    out_py = extract_file_content(py_file, ocr_enabled=False)
    assert out_py.mime_group == "code"
    assert "audit_aws_security" in out_py.metadata.get("symbols", [])


def test_demo_scenario_classification_and_versions(tmp_path: Path, isolated_data_dir: Path) -> None:
    paths = create_demo_workspace(tmp_path / "demo")
    src = Path(paths["source_dir"])
    dst = Path(paths["target_root"])

    # 심볼릭 링크 추가하여 제외 정책도 함께 확인
    if os.name == "posix":
        (src / "symlink_test.txt").symlink_to(src / "메모_임시.txt")

    db = ProfileDatabase("work")
    settings = db.load_settings()
    settings.ai.ocr_enabled = False  # 단위 테스트 속도 최적화

    plan, summary = build_organization_plan(src, dst, settings, db, mode="hybrid", threshold=70.0)

    # 안전장치 검증: .env(민감), sample_git_repo(.git), symlink 제외 확인
    assert summary.excluded_breakdown.get("sensitive", 0) >= 1
    assert summary.excluded_breakdown.get("git_project", 0) >= 1
    indexed_names = {i.filename for i in plan.items}
    assert ".env" not in indexed_names
    assert "main.py" not in indexed_names

    # 핵심 시나리오 검증: 파일명이 비슷한 두 회의록이 본문 내용으로 서로 다른 프로젝트로 분류되는지!
    by_name = {i.filename: i for i in plan.items}
    assert "ThunderSoft/Samsung" in by_name["회의록.docx"].target_folder
    assert "YONLAB/Care-Light" in by_name["회의록_사업기획.docx"].target_folder
    assert "Security" in by_name["PQC_암호자산_조사표.xlsx"].target_folder
    assert "YONLAB/Care-Light" in by_name["학교폭력_예방_AI_제안서_v4.pdf"].target_folder
    assert "Device Farm" in by_name["devicefarm-cli-1.0.6.zip"].target_folder
    assert "YONLAB/Watch" in by_name["웨어러블_센서_기술검토.md"].target_folder

    # 중복 및 버전 계보 검증 (Exynos Portal 5개 파일)
    assert len(plan.version_groups) >= 1
    portal_vg = next(vg for vg in plan.version_groups if "Exynos" in vg.base_title)
    assert len(portal_vg.members) == 5
    statuses = {m.filename: m.status for m in portal_vg.members}
    assert statuses["Exynos_Eco_Portal_개선안_v4.pptx"] == "latest_candidate"
    assert statuses["Exynos_Eco_Portal_개선안_rev3(1).pptx"] == "exact_duplicate"
    assert portal_vg.recommended_split["Current"] == 1
    assert portal_vg.recommended_split["Duplicates"] == 1
    assert portal_vg.recommended_split["History"] == 3

    # 완전 중복 사본은 삭제되지 않고 Duplicates 폴더로 안전 분리
    assert by_name["Exynos_Eco_Portal_개선안_rev3(1).pptx"].status == "duplicate"
    assert "Duplicates" in by_name["Exynos_Eco_Portal_개선안_rev3(1).pptx"].target_folder

    # 일반 메모는 검토 보류(review)
    assert by_name["메모_임시.txt"].status == "review"


def test_auto_cluster_mode_b(tmp_path: Path, isolated_data_dir: Path) -> None:
    src = tmp_path / "unsorted"
    dst = tmp_path / "clustered"
    src.mkdir()
    (src / "kubernetes_ingress_guide.md").write_text(
        "Kubernetes cluster Helm chart ingress controller deployment guide", encoding="utf-8"
    )
    (src / "helm_autoscaler_notes.md").write_text(
        "Kubernetes pod autoscaler Helm chart cluster deployment notes", encoding="utf-8"
    )
    (src / "recipe_pasta.txt").write_text("토마토 파스타 요리 레시피 올리브오일 마늘 바질", encoding="utf-8")

    db = ProfileDatabase("work")
    settings = db.load_settings()
    settings.ai.ocr_enabled = False
    plan, _ = build_organization_plan(src, dst, settings, db, mode="auto_cluster", threshold=60.0)

    clustered = [i for i in plan.items if i.cluster_id is not None]
    assert len(clustered) == 2
    assert len({i.cluster_label for i in clustered}) == 1
    assert len({i.target_folder for i in clustered}) == 1
    pasta = next(i for i in plan.items if i.filename == "recipe_pasta.txt")
    assert pasta.cluster_id is None
    assert pasta.status == "review"


def test_apply_integrity_collision_and_full_undo(tmp_path: Path, isolated_data_dir: Path) -> None:
    paths = create_demo_workspace(tmp_path / "demo_apply")
    src = Path(paths["source_dir"])
    dst = Path(paths["target_root"])

    db = ProfileDatabase("work")
    settings = db.load_settings()
    settings.ai.ocr_enabled = False

    plan, _ = build_organization_plan(src, dst, settings, db, mode="hybrid", threshold=70.0)
    selected_before = [i for i in plan.items if i.selected]
    assert len(selected_before) >= 5

    # 충돌 방지(덮어쓰기 금지) 검증을 위해 첫 대상 경로에 미리 더미 파일 생성
    first_item = selected_before[0]
    collision_path = Path(first_item.target_path)
    collision_path.parent.mkdir(parents=True, exist_ok=True)
    collision_path.write_text("existing-do-not-overwrite", encoding="utf-8")

    batch, updated_plan = apply_plan(plan, settings, db)
    assert batch.moved_count == len(selected_before)
    assert batch.failed_count == 0
    assert all(op.verified for op in batch.operations if op.status == "moved")
    # 기존 파일이 덮어쓰기되지 않고 보존됨
    assert collision_path.read_text(encoding="utf-8") == "existing-do-not-overwrite"
    # 이동된 파일은 새 경로에 존재하고 원본은 이동됨
    moved_first = next(op for op in batch.operations if op.file_id == first_item.file_id)
    assert moved_first.target_path != str(collision_path)
    assert Path(moved_first.target_path).exists()
    assert not Path(moved_first.source_path).exists()
    assert updated_plan.applied_count == len(selected_before)

    # 전체 원상복구(Undo)
    rolled = rollback_batch(batch.batch_id, db)
    assert rolled.status == "rolled_back"
    for op in rolled.operations:
        assert op.status == "undone"
        assert Path(op.source_path).exists()
        assert not Path(op.target_path).exists()


def test_user_feedback_learning_and_semantic_search(tmp_path: Path, isolated_data_dir: Path) -> None:
    paths = create_demo_workspace(tmp_path / "demo_fb")
    src = Path(paths["source_dir"])
    dst = Path(paths["target_root"])

    db = ProfileDatabase("work")
    settings = db.load_settings()
    settings.ai.ocr_enabled = False

    plan, _ = build_organization_plan(src, dst, settings, db, mode="hybrid", threshold=75.0)

    # 1) 자연어 검색 검증
    hits = semantic_search("삼성 보안팀에 제출했던 AWS 점검 자료 찾아줘", settings, db, top_k=5)
    assert len(hits) >= 1
    top_names = [h.filename for h in hits[:3]]
    assert any(name in top_names for name in ("PQC_암호자산_조사표.xlsx", "회의록.docx"))

    # 2) 사용자 수동 폴더 변경 → 피드백 학습 저장 → 재분석 시 피드백 부스트 확인
    memo_item = next(i for i in plan.items if i.filename == "메모_임시.txt")
    update_plan_item_override(
        plan,
        memo_item.item_id,
        db,
        target_folder="03. Personal/ShoppingNotes",
        record_user_feedback=True,
    )
    assert len(db.list_feedback()) == 1

    # 유사한 신규 파일 추가 후 재계획 시 학습된 폴더가 추천 후보에 반영되는지 확인
    (src / "메모_주말장보기.txt").write_text("장보기 목록: 우유, 계란, 커피원두 추가 구매", encoding="utf-8")
    plan2, _ = build_organization_plan(src, dst, settings, db, mode="hybrid", threshold=75.0)
    new_item = next(i for i in plan2.items if i.filename == "메모_주말장보기.txt")
    assert new_item.target_folder == "03. Personal/ShoppingNotes"
    assert new_item.breakdown.feedback_boost > 0


def test_realtime_watcher_detect_and_approve(tmp_path: Path, isolated_data_dir: Path) -> None:
    watch_dir = tmp_path / "watch_in"
    target_root = tmp_path / "watch_out"
    watch_dir.mkdir()
    target_root.mkdir()

    mgr = FolderWatcherManager()
    mgr.start(profile="work", watch_dir=watch_dir, target_root=target_root, auto_move=False)
    try:
        incoming = watch_dir / "PQC_보안점검_신규.txt"
        incoming.write_text("삼성전자 보안팀 AWS PQC 암호자산 보안점검 체크리스트", encoding="utf-8")

        db = ProfileDatabase("work")
        events = []
        for _ in range(30):
            events = db.list_watcher_events()
            if events:
                break
            time.sleep(0.2)

        assert len(events) >= 1
        evt = events[0]
        assert evt.filename == "PQC_보안점검_신규.txt"
        assert "Security" in evt.suggested_folder

        # 승인 시 무결성 검증 이동 + 배치 기록
        res = mgr.approve_event(evt.event_id, "work")
        assert res["event"]["status"] == "approved"
        assert res["batch"]["moved_count"] == 1
        assert not incoming.exists()
        assert Path(res["batch"]["operations"][0]["target_path"]).exists()
    finally:
        mgr.stop()


def test_fastapi_endpoints_and_profile_isolation(tmp_path: Path, isolated_data_dir: Path) -> None:
    from tidy_ai.server import app

    client = TestClient(app)

    h = client.get("/api/health?profile=work")
    assert h.status_code == 200
    assert h.json()["local_only"] is True

    # API 데모 생성은 TIDY AI 데이터 루트 하위로 제한되므로 isolated_data_dir 하위 경로 사용
    demo = client.post("/api/demo/create", json={"base_dir": str(isolated_data_dir / "api_demo")})
    assert demo.status_code == 200
    djson = demo.json()

    # Work 프로필로 분석
    plan_res = client.post(
        "/api/plan",
        json={
            "profile": "work",
            "source_dir": djson["source_dir"],
            "target_root": djson["target_root"],
            "mode": "hybrid",
            "threshold": 70.0,
        },
    )
    assert plan_res.status_code == 200
    plan_id = plan_res.json()["plan"]["plan_id"]

    # 프로필 분리 검증: personal 프로필에는 work 인덱스가 노출되지 않아야 함!
    personal_search = client.get("/api/search?profile=personal&q=삼성+보안")
    assert personal_search.status_code == 200
    assert personal_search.json()["count"] == 0

    work_search = client.get("/api/search?profile=work&q=삼성+보안")
    assert work_search.status_code == 200
    assert work_search.json()["count"] >= 1

    # 기준 점수 슬라이더 변경
    patch_th = client.patch(
        f"/api/plans/{plan_id}/threshold?profile=work", json={"threshold": 80.0}
    )
    assert patch_th.status_code == 200
    assert patch_th.json()["plan"]["threshold"] == 80.0

    # 실제 정리 실행 + Undo
    apply_res = client.post(f"/api/plans/{plan_id}/apply?profile=work", json={})
    assert apply_res.status_code == 200
    batch_id = apply_res.json()["batch"]["batch_id"]
    assert apply_res.json()["batch"]["moved_count"] >= 1

    undo_res = client.post(f"/api/batches/{batch_id}/rollback?profile=work")
    assert undo_res.status_code == 200
    assert undo_res.json()["batch"]["status"] == "rolled_back"


def test_security_spa_traversal_and_demo_sandbox_protection(tmp_path: Path, isolated_data_dir: Path) -> None:
    from tidy_ai.server import app

    client = TestClient(app)

    # 1) SPA 정적 서빙 Path Traversal & 절대경로 인젝션 차단
    r1 = client.get("/..%2fpackage.json")
    assert "tidy-ai-ui" not in r1.text
    r2 = client.get("/%2fetc%2fpasswd")
    assert "root:" not in r2.text

    # 2) 임의 사용자 디렉토리에 대한 /api/demo/create 무단 rmtree 차단
    victim = tmp_path / "victim_dir"
    victim.mkdir()
    precious = victim / "important_user_data.txt"
    precious.write_text("DO NOT DELETE", encoding="utf-8")

    resp = client.post("/api/demo/create", json={"base_dir": str(victim)})
    assert resp.status_code == 403
    assert precious.exists() and precious.read_text(encoding="utf-8") == "DO NOT DELETE"

    # 데이터 루트 하위라도 마커 없는 기존 사용자 데이터 폴더는 삭제 거부
    non_sandbox = isolated_data_dir / "custom_user_folder"
    non_sandbox.mkdir(parents=True)
    (non_sandbox / "keep.txt").write_text("keep", encoding="utf-8")
    resp2 = client.post("/api/demo/create", json={"base_dir": str(non_sandbox)})
    assert resp2.status_code == 403
    assert (non_sandbox / "keep.txt").exists()


def test_safety_hardening_and_edge_cases(tmp_path: Path, isolated_data_dir: Path) -> None:
    from tidy_ai.dedup import detect_duplicates, detect_version_groups, extract_base_title
    from tidy_ai.embeddings import builtin_embed_text
    from tidy_ai.models import FileRecord
    from tidy_ai.planner import bulk_update_plan_items, update_plan_threshold
    from tidy_ai.safety import is_system_path

    # Windows 이중 확장자 예약어 & 180자 확장자 보존
    assert sanitize_filename("CON.tar.gz").startswith("_CON")
    long_name = sanitize_filename("a" * 200 + ".pdf")
    assert long_name.endswith(".pdf") and len(long_name) <= 180
    assert not is_local_or_private_url("http://0.0.0.0:11434")
    assert is_system_path(Path("/root/secret"))
    assert is_sensitive_file(Path("/home/u/.ssh/config"))
    assert is_sensitive_file(Path("terraform.tfstate"))

    # extract_base_title 과도 매칭 방지
    assert extract_base_title("server1.txt") == "server1"
    assert extract_base_title("chapter1.pdf") == "chapter1"
    assert extract_base_title("Exynos_Portal_rev3(1).pptx") == "Exynos Portal"

    # source_dir 자체가 .app 번들이나 Git 프로젝트일 때 안전 차단
    app_bundle = tmp_path / "MyApp.app"
    (app_bundle / "Contents").mkdir(parents=True)
    (app_bundle / "Contents" / "Info.txt").write_text("bundle info", encoding="utf-8")
    db = ProfileDatabase("work")
    settings = db.load_settings()
    settings.ai.ocr_enabled = False
    plan_b, sum_b = build_organization_plan(app_bundle, tmp_path / "out_b", settings, db)
    assert plan_b.total_files == 0
    assert sum_b.total_excluded >= 1

    # DB 캐시가 있어도 민감 파일 정책 활성화 시 즉시 제외
    env_dir = tmp_path / "env_case"
    env_dir.mkdir()
    (env_dir / ".env").write_text("TOKEN=abc", encoding="utf-8")
    settings.safety.exclude_sensitive_content = False
    p_open, _ = build_organization_plan(env_dir, tmp_path / "out_e", settings, db)
    assert any(i.filename == ".env" for i in p_open.items)
    settings.safety.exclude_sensitive_content = True
    p_closed, _ = build_organization_plan(env_dir, tmp_path / "out_e", settings, db)
    assert not any(i.filename == ".env" for i in p_closed.items)

    # 동기화 폴더 target_root 차단
    normal_src = tmp_path / "normal_src"
    normal_src.mkdir()
    (normal_src / "PQC_암호자산_조사표.txt").write_text("삼성 보안팀 AWS PQC 암호자산 보안점검", encoding="utf-8")
    sync_dst = tmp_path / "OneDrive" / "Organized"
    plan_sync, _ = build_organization_plan(normal_src, sync_dst, settings, db, threshold=50.0)
    with pytest.raises(PermissionError):
        apply_plan(plan_sync, settings, db, allow_sync_write=False)

    # stale DB UNIQUE 충돌 방지 + 깨진 심볼릭 링크 덮어쓰기 방지 + 수동 지정 보존 + applied 수정 차단
    dst_clean = tmp_path / "out_clean"
    plan_c, _ = build_organization_plan(normal_src, dst_clean, settings, db, threshold=99.0)
    it = plan_c.items[0]
    # 수동 지정 후 임계치 변경해도 보존
    plan_c = bulk_update_plan_items(plan_c, db, item_ids=[it.item_id], target_folder="01. ThunderSoft/Samsung/Security")
    plan_c = update_plan_threshold(plan_c, 98.0, db)
    assert plan_c.items[0].status == "recommended" and plan_c.items[0].manual_override is True

    # 대상 경로에 stale DB 레코드 및 깨진 심볼릭 링크 삽입
    stale_target = Path(plan_c.items[0].target_path)
    stale_target.parent.mkdir(parents=True, exist_ok=True)
    db.upsert_file(
        FileRecord(
            id="stale-old-id",
            profile="work",
            path=str(stale_target),
            filename=stale_target.name,
            extension=".txt",
            parent_dir=str(stale_target.parent),
            size_bytes=5,
            created_at="2026-01-01T00:00:00+00:00",
            modified_at="2026-01-01T00:00:00+00:00",
            sha256="deadbeef",
        )
    )
    if os.name == "posix":
        stale_target.symlink_to(tmp_path / "nonexistent_target_for_broken_symlink")

    batch_c, plan_c = apply_plan(plan_c, settings, db)
    assert batch_c.moved_count == 1 and batch_c.failed_count == 0
    if os.name == "posix":
        assert stale_target.is_symlink()  # 깨진 심볼릭 링크를 덮어쓰지 않고 보존!
    # applied 항목 수정 차단
    with pytest.raises(ValueError):
        update_plan_item_override(plan_c, plan_c.items[0].item_id, db, target_folder="99. Review")

    # 최신 버전이 중복본(v4(1))을 가져도 latest_candidate=1 보장
    r_v1 = FileRecord(id="v1", profile="work", path="/x/Doc_v1.txt", filename="Doc_v1.txt", extension=".txt", parent_dir="/x", size_bytes=10, created_at="2026-01-01T00:00:00Z", modified_at="2026-01-01T00:00:00Z", sha256="h1", mime_group="text", extracted_text="hello world doc v1")
    r_v4 = FileRecord(id="v4", profile="work", path="/x/Doc_v4.txt", filename="Doc_v4.txt", extension=".txt", parent_dir="/x", size_bytes=12, created_at="2026-01-02T00:00:00Z", modified_at="2026-01-02T00:00:00Z", sha256="h4", mime_group="text", extracted_text="hello world doc v4")
    r_v4_dup = FileRecord(id="v4d", profile="work", path="/x/Doc_v4(1).txt", filename="Doc_v4(1).txt", extension=".txt", parent_dir="/x", size_bytes=12, created_at="2026-01-03T00:00:00Z", modified_at="2026-01-03T00:00:00Z", sha256="h4", mime_group="text", extracted_text="hello world doc v4")
    vecs = {r.id: builtin_embed_text(r.extracted_text) for r in (r_v1, r_v4, r_v4_dup)}
    vgroups = detect_version_groups([r_v1, r_v4, r_v4_dup], vecs, {"v1": "A", "v4": "A", "v4d": "A"})
    assert len(vgroups) == 1
    st_map = {m.file_id: m.status for m in vgroups[0].members}
    assert st_map["v4"] == "latest_candidate"
    assert st_map["v4d"] == "exact_duplicate"
    assert st_map["v1"] == "initial"

    # SHA-256 primary가 있어도 공백만 다른 content_duplicate가 누락되지 않음
    r_a = FileRecord(id="a", profile="work", path="/x/a.txt", filename="a.txt", extension=".txt", parent_dir="/x", size_bytes=30, created_at="2026-01-01", modified_at="2026-01-01", sha256="sa", content_hash="ch1", mime_group="text")
    r_a2 = FileRecord(id="a2", profile="work", path="/x/a(1).txt", filename="a(1).txt", extension=".txt", parent_dir="/x", size_bytes=30, created_at="2026-01-01", modified_at="2026-01-01", sha256="sa", content_hash="ch1", mime_group="text")
    r_b = FileRecord(id="b", profile="work", path="/x/b.txt", filename="b.txt", extension=".txt", parent_dir="/x", size_bytes=32, created_at="2026-01-02", modified_at="2026-01-02", sha256="sb", content_hash="ch1", mime_group="text")
    dgroups = detect_duplicates([r_a, r_a2, r_b])
    kinds = {g.kind for g in dgroups}
    assert "exact_sha256" in kinds and "normalized_text" in kinds


def test_same_path_noop_and_demo_root_protection(tmp_path: Path, isolated_data_dir: Path) -> None:
    from tidy_ai.file_ops import move_single_file_as_batch
    from tidy_ai.server import app

    client = TestClient(app)

    # 1) /api/demo/create 에 data_root 자체 또는 profiles/ 하위 지정 시 403 차단
    assert client.post("/api/demo/create", json={"base_dir": str(isolated_data_dir)}).status_code == 403
    assert client.post("/api/demo/create", json={"base_dir": str(isolated_data_dir / "profiles")}).status_code == 403
    assert client.post("/api/demo/create", json={"base_dir": str(isolated_data_dir / "profiles" / "work")}).status_code == 403

    # 2) 동일 경로 이동(apply_plan 및 move_single_file_as_batch) 시 _1 강제 개명 없이 no-op 처리
    root = tmp_path / "same_root"
    sub = root / "01. ThunderSoft" / "Samsung" / "Security"
    sub.mkdir(parents=True)
    doc = sub / "PQC_암호자산_조사표.txt"
    doc.write_text("삼성 보안팀 AWS PQC 암호자산 보안점검 체크리스트", encoding="utf-8")

    db = ProfileDatabase("work")
    settings = db.load_settings()
    settings.ai.ocr_enabled = False

    b_single = move_single_file_as_batch(
        file_id="f-same-1",
        source_path=doc,
        target_root=root,
        target_folder="01. ThunderSoft/Samsung/Security",
        target_filename=doc.name,
        settings=settings,
        db=db,
    )
    assert b_single.moved_count == 0
    assert doc.exists()
    assert not (sub / "PQC_암호자산_조사표_1.txt").exists()

    plan, _ = build_organization_plan(sub, root, settings, db, threshold=50.0)
    plan = update_plan_item_override(
        plan,
        plan.items[0].item_id,
        db,
        target_folder="01. ThunderSoft/Samsung/Security",
        record_user_feedback=False,
    )
    batch, _ = apply_plan(plan, settings, db)
    assert batch.moved_count == 0 and batch.failed_count == 0
    assert doc.exists()
    assert not (sub / "PQC_암호자산_조사표_1.txt").exists()


def test_finder_fs_and_rag_query(tmp_path: Path, isolated_data_dir: Path) -> None:
    from tidy_ai.server import app

    client = TestClient(app)
    demo = client.post("/api/demo/create", json={"base_dir": str(isolated_data_dir / "finder_demo")}).json()
    src = demo["source_dir"]

    # 1) Finder 즐겨찾기 & 디렉토리 리스팅
    fav = client.get("/api/fs/favorites")
    assert fav.status_code == 200 and len(fav.json()["favorites"]) >= 4

    ls_res = client.get("/api/fs/list", params={"path": src, "profile": "work"})
    assert ls_res.status_code == 200
    entries = ls_res.json()["entries"]
    names = {e["name"] for e in entries}
    assert "회의록.docx" in names
    assert "PQC_암호자산_조사표.xlsx" in names

    # 2) 민감 파일(.env) Quick Look 본문 차단 확인
    detail_env = client.get("/api/fs/detail", params={"path": str(Path(src) / ".env"), "profile": "work"})
    assert detail_env.status_code == 200
    assert detail_env.json()["is_sensitive"] is True
    assert "do-not-index-me" not in detail_env.json()["extracted_text"]

    # 3) 현재 폴더 RAG 인덱싱 후 상단 RAG 검색창 질의응답 테스트
    idx_res = client.post("/api/fs/index", json={"profile": "work", "path": src, "recursive": True})
    assert idx_res.status_code == 200
    assert idx_res.json()["indexed_files_count"] >= 10

    rag_res = client.post(
        "/api/rag/query",
        json={
            "profile": "work",
            "query": "삼성 보안팀에 제출했던 AWS PQC 암호자산 점검 내용 요약해줘",
            "top_k": 5,
        },
    )
    assert rag_res.status_code == 200
    rjson = rag_res.json()
    assert len(rjson["citations"]) >= 1
    assert "[1]" in rjson["answer"]
    top_files = [c["filename"] for c in rjson["citations"][:3]]
    assert any(f in top_files for f in ("PQC_암호자산_조사표.xlsx", "회의록.docx"))

    # 4) Finder 새 폴더 생성 & 이름 변경 & 중복 차단 & 실행파일 열기 차단
    mk = client.post("/api/fs/mkdir", json={"parent_path": src, "name": "새_프로젝트_폴더"})
    assert mk.status_code == 200
    created_folder = mk.json()["path"]
    assert Path(created_folder).is_dir()

    rn = client.post("/api/fs/rename", json={"path": created_folder, "new_name": "이름바뀐_폴더", "profile": "work"})
    assert rn.status_code == 200
    assert Path(rn.json()["path"]).is_dir()

    sh_file = Path(src) / "danger.sh"
    sh_file.write_text("echo hi", encoding="utf-8")
    open_blocked = client.post("/api/fs/open", json={"path": str(sh_file)})
    assert open_blocked.status_code == 403


def test_finder_security_hardening(tmp_path: Path, isolated_data_dir: Path) -> None:
    from tidy_ai.server import app

    client = TestClient(app)
    ws = tmp_path / "ws"
    ws.mkdir()

    # 1) .env 민감 파일 rename 우회 차단
    env_file = ws / ".env"
    env_file.write_text("TOP_SECRET=12345", encoding="utf-8")
    assert client.post("/api/fs/rename", json={"path": str(env_file), "new_name": "env.txt", "profile": "work"}).status_code == 403
    assert env_file.exists()

    # 2) 심볼릭 링크 rename 탈출 차단
    outside = tmp_path / "outside"
    outside.mkdir()
    precious = outside / "precious.txt"
    precious.write_text("do-not-rename", encoding="utf-8")
    if os.name == "posix":
        link = ws / "link_to_precious.txt"
        link.symlink_to(precious)
        assert client.post("/api/fs/rename", json={"path": str(link), "new_name": "hijacked.txt", "profile": "work"}).status_code == 403
        assert precious.exists()
        assert not (outside / "hijacked.txt").exists()

        # 3) 실행 비트 있는 파일 및 확장 실행파일 open 차단
        exec_bin = ws / "run_me"
        exec_bin.write_text("#!/bin/sh\necho hi\n", encoding="utf-8")
        os.chmod(exec_bin, 0o755)
        assert client.post("/api/fs/open", json={"path": str(exec_bin)}).status_code == 403
    for bad_ext in ("evil.lnk", "evil.jar", "evil.hta", "evil.applescript", "evil.desktop"):
        bf = ws / bad_ext
        bf.write_text("payload", encoding="utf-8")
        assert client.post("/api/fs/open", json={"path": str(bf)}).status_code == 403
    assert client.post("/api/fs/open", json={"path": str(env_file)}).status_code == 403

    # 4) .ssh 민감 디렉토리 list 차단, OneDrive / .app / ".." mkdir 차단
    ssh_dir = tmp_path / ".ssh"
    ssh_dir.mkdir()
    (ssh_dir / "id_rsa").write_text("PRIVATE", encoding="utf-8")
    assert client.get("/api/fs/list", params={"path": str(ssh_dir), "show_hidden": "true"}).status_code == 403

    onedrive = tmp_path / "OneDrive"
    onedrive.mkdir()
    assert client.post("/api/fs/mkdir", json={"parent_path": str(onedrive), "name": "sub", "profile": "work"}).status_code == 403
    assert client.post("/api/fs/rename", json={"path": str(onedrive), "new_name": "OneDriveRenamed", "profile": "work"}).status_code == 403

    app_dir = tmp_path / "MyApp.app" / "Contents"
    app_dir.mkdir(parents=True)
    assert client.post("/api/fs/mkdir", json={"parent_path": str(app_dir), "name": "hacked", "profile": "work"}).status_code == 403
    assert client.post("/api/fs/mkdir", json={"parent_path": str(ws), "name": "..", "profile": "work"}).status_code == 400

    # 5) 대소문자만 변경(foo.txt -> Foo.txt) 허용 + 디렉토리 rename 시 DB 하위 경로 갱신으로 RAG 일관성 유지
    case_f = ws / "foo.txt"
    case_f.write_text("case test", encoding="utf-8")
    r_case = client.post("/api/fs/rename", json={"path": str(case_f), "new_name": "Foo.txt", "profile": "work"})
    assert r_case.status_code == 200

    old_dir = ws / "OldProject"
    old_dir.mkdir()
    rep = old_dir / "samsung_pqc_report.txt"
    rep.write_text("삼성전자 보안팀 AWS PQC 암호자산 점검 보고서", encoding="utf-8")
    assert client.post("/api/fs/index", json={"profile": "work", "path": str(old_dir)}).status_code == 200
    r_dir = client.post("/api/fs/rename", json={"path": str(old_dir), "new_name": "NewProject", "profile": "work"})
    assert r_dir.status_code == 200
    rag = client.post("/api/rag/query", json={"profile": "work", "query": "삼성 PQC 암호자산 보고서"}).json()
    assert len(rag["citations"]) >= 1
    assert all(Path(c["path"]).exists() for c in rag["citations"])
    assert any("NewProject" in c["path"] for c in rag["citations"])


def test_zero_move_virtual_ai_folder_tree_and_structure_table(tmp_path: Path, isolated_data_dir: Path) -> None:
    from tidy_ai.server import app

    client = TestClient(app)
    demo = client.post("/api/demo/create", json={"base_dir": str(isolated_data_dir / "vtree_demo")}).json()
    src = Path(demo["source_dir"])
    files_before = sorted(p.name for p in src.iterdir())

    # 1) Zero-Move AI 가상 폴더 트리 & 구조표 구축 (원본 파일 절대 이동 안 됨!)
    res = client.post(
        "/api/virtual-tree/rebuild",
        json={"profile": "work", "scan_dirs": [str(src)], "mode": "hybrid"},
    )
    assert res.status_code == 200
    snap = res.json()
    assert snap["total_files"] >= 10
    assert snap["total_folders"] >= 5
    assert len(snap["tree_nodes"]) >= 3
    assert len(snap["structure_table"]) >= 5
    assert "AI Virtual Workspace/" in snap["tree_markdown"]
    # 원본 디스크 파일들이 1개도 이동되지 않았는지 확인!
    assert sorted(p.name for p in src.iterdir()) == files_before

    # 2) 순수 AI 자율 군집 모드(auto_cluster)로도 트리 구조표 설계 확인
    res_auto = client.post(
        "/api/virtual-tree/rebuild",
        json={"profile": "work", "mode": "auto_cluster"},
    )
    assert res_auto.status_code == 200
    assert res_auto.json()["total_files"] == snap["total_files"]

    # 다시 hybrid로 복원 후 가상 폴더를 Finder처럼 탐색
    client.post("/api/virtual-tree/rebuild", json={"profile": "work", "mode": "hybrid"})
    root_list = client.get("/api/virtual-tree/folder", params={"profile": "work", "folder": ""})
    assert root_list.status_code == 200
    assert root_list.json()["is_virtual"] is True
    assert any(e["is_dir"] and "ThunderSoft" in e["name"] for e in root_list.json()["entries"])

    sec_list = client.get(
        "/api/virtual-tree/folder",
        params={"profile": "work", "folder": "01. ThunderSoft/Samsung/Security"},
    )
    assert sec_list.status_code == 200
    sec_names = {e["name"] for e in sec_list.json()["entries"]}
    assert "PQC_암호자산_조사표.xlsx" in sec_names

    # 3) 가상 폴더 이름 변경도 원본 파일을 건드리지 않고 트리 구조표만 즉시 갱신
    ren = client.post(
        "/api/virtual-tree/rename-folder",
        json={
            "profile": "work",
            "old_folder": "01. ThunderSoft/Samsung/Security",
            "new_folder": "01. ThunderSoft/Samsung/Security_PQC",
        },
    )
    assert ren.status_code == 200
    assert any(r["folder_path"] == "01. ThunderSoft/Samsung/Security_PQC" for r in ren.json()["structure_table"])
    assert sorted(p.name for p in src.iterdir()) == files_before


def test_continuous_folder_evolution(tmp_path: Path, isolated_data_dir: Path) -> None:
    from tidy_ai.embeddings import builtin_embed_text
    from tidy_ai.evolution import list_evolution_history, run_evolution_pass
    from tidy_ai.models import FileRecord
    from tidy_ai.virtual_tree import (
        VirtualFileMapping,
        VirtualTreeSnapshot,
        build_tree_and_table_from_mappings,
    )

    db = ProfileDatabase("work")
    settings = db.load_settings()

    # 시나리오:
    # 1) Review에 보류돼 있던 삼성 보안 문서 1건이 동료 문서가 있는 Security 폴더로 자동 재배치(rehome)
    # 2) 사용자가 manual_override=True로 고정한 파일은 절대 이동되지 않음
    # 3) 유사한 두 Auto Clusters 폴더가 하나로 자동 병합(merge)
    samples = [
        ("f1", "PQC_암호자산_1.txt", "삼성전자 보안팀 AWS PQC 암호자산 보안점검", "01. ThunderSoft/Samsung/Security", 92.0, False),
        ("f2", "PQC_암호자산_2.txt", "삼성전자 보안팀 AWS PQC 암호자산 취약점 점검", "01. ThunderSoft/Samsung/Security", 91.0, False),
        ("f3", "미분류_보안메모.txt", "삼성전자 보안팀 AWS PQC 암호자산 점검 항목 정리", "99. Review", 45.0, False),
        ("f4", "수동고정_보안.txt", "삼성전자 보안팀 AWS PQC 암호자산 수동 고정", "99. Review", 45.0, True),
        ("f5", "k8s_helm_1.md", "Kubernetes Helm chart ingress cluster deployment guide", "05. Auto Clusters/K8S_A", 78.0, False),
        ("f6", "k8s_helm_2.md", "Kubernetes Helm chart ingress cluster deployment notes", "05. Auto Clusters/K8S_B", 78.0, False),
    ]
    mappings = []
    vecs = {}
    for fid, fname, text, vfolder, score, manual in samples:
        p = tmp_path / fname
        p.write_text(text, encoding="utf-8")
        rec = FileRecord(
            id=fid,
            profile="work",
            path=str(p),
            filename=fname,
            extension=p.suffix,
            parent_dir=str(tmp_path),
            size_bytes=len(text.encode("utf-8")),
            created_at="2026-12-20T00:00:00+00:00",
            modified_at="2026-12-20T00:00:00+00:00",
            sha256=f"sha-{fid}",
            extracted_text=text,
            text_preview=text,
            keywords=["삼성전자", "보안팀", "AWS", "PQC", "암호자산"] if "보안" in text else ["Kubernetes", "Helm", "ingress", "deployment"],
        )
        db.upsert_file(rec)
        v = builtin_embed_text(f"{fname} {text}")
        db.upsert_embedding(fid, v, "builtin:multilingual-hybrid-512")
        vecs[fid] = v
        mappings.append(
            VirtualFileMapping(
                file_id=fid,
                filename=fname,
                source_path=str(p),
                parent_dir=str(tmp_path),
                virtual_folder=vfolder,
                score=score,
                size_bytes=rec.size_bytes,
                modified_at=rec.modified_at,
                extension=rec.extension,
                keywords=rec.keywords,
                text_preview=text,
                manual_override=manual,
            )
        )

    nodes, table, md = build_tree_and_table_from_mappings(mappings, vecs)
    init_snap = VirtualTreeSnapshot(
        profile="work",
        mode="hybrid",
        generated_at="2026-12-20T00:00:00+00:00",
        total_files=len(mappings),
        total_folders=len(table),
        tree_nodes=nodes,
        structure_table=table,
        tree_markdown=md,
        mappings=mappings,
    )
    db.save_virtual_tree(init_snap.model_dump_json())

    evo_res, new_snap = run_evolution_pass(settings, db)
    assert evo_res.changes_count >= 2
    assert evo_res.rehomed_count >= 1
    assert evo_res.merged_count >= 1

    by_id = {m.file_id: m for m in new_snap.mappings}
    # f3은 Review에서 Security로 자동 진화!
    assert by_id["f3"].virtual_folder == "01. ThunderSoft/Samsung/Security"
    # f4는 사용자 수동 지정(manual_override=True)이므로 절대 건드리지 않음!
    assert by_id["f4"].virtual_folder == "99. Review"
    # f5와 f6는 하나의 폴더로 병합됨!
    assert by_id["f5"].virtual_folder == by_id["f6"].virtual_folder
    # 진화 이력이 DB에 기록됨
    hist = list_evolution_history(db)
    assert len(hist) == 1 and hist[0].generation == 1


def test_git_project_folder_large_file_hidden_and_tokenizer(
    tmp_path: Path, isolated_data_dir: Path
) -> None:
    """Git 저장소 폴더 단위 그룹화, 대용량 메타데이터 인덱싱, 숨김 캐시 정리, tokenizer.json 오탐 방지 검증."""
    from tidy_ai.safety import is_sensitive_file
    from tidy_ai.scanner import scan_directory
    from tidy_ai.virtual_tree import build_virtual_tree

    root = tmp_path / "workspace"
    root.mkdir()

    # 1) Git 프로젝트 폴더 (내부에 소스 파일 10개 + README + 원격 URL 자격증명)
    repo = root / "Exynos-Validator"
    (repo / ".git").mkdir(parents=True)
    (repo / ".git" / "config").write_text(
        '[remote "origin"]\n\turl = https://alice:supersecret_token@github.com/org/Exynos-Validator.git\n',
        encoding="utf-8",
    )
    (repo / "README.md").write_text(
        "# Exynos Validator\nSamsung Exynos AI Portal SDK validation suite.\n",
        encoding="utf-8",
    )
    src_dir = repo / "src"
    src_dir.mkdir()
    for i in range(10):
        (src_dir / f"mod_{i}.py").write_text(f"def fn_{i}(): return {i}\n", encoding="utf-8")

    # 2) 숨김 캐시 디렉토리 (스캔에서 완전 제외되어야 함)
    hidden_cache = root / ".agent-browser"
    hidden_cache.mkdir()
    (hidden_cache / "cache.json").write_text('{"x": 1}', encoding="utf-8")

    # 3) AI 모델 tokenizer.json (민감 파일 오탐 X) vs token.json (민감 파일 O)
    (root / "tokenizer.json").write_text('{"model": "bpe"}', encoding="utf-8")
    (root / "token.json").write_text('{"access_token": "abc"}', encoding="utf-8")
    assert not is_sensitive_file(root / "tokenizer.json")
    assert is_sensitive_file(root / "token.json")

    # 4) 대용량 파일 (설정 max_file_size_mb=1 초과 -> 메타데이터로 인덱싱되어야 함)
    big_dmg = root / "Exynos_SDK_Installer.dmg"
    big_dmg.write_bytes(b"0" * (1024 * 1024 + 4096))

    db = ProfileDatabase("work")
    settings = db.load_settings()
    settings.ai.ocr_enabled = False
    settings.safety.max_file_size_mb = 1

    # Zero-Move 스캔 (include_git_projects=True)
    records, _ = scan_directory(root, settings, db, recursive=True, include_git_projects=True)
    by_name = {r.filename: r for r in records}

    # Git 저장소는 내부 mod_0.py 등을 풀지 않고 폴더 1건으로만 등록!
    assert "Exynos-Validator" in by_name
    assert by_name["Exynos-Validator"].mime_group == "git_project"
    assert by_name["Exynos-Validator"].is_readonly_source is True
    assert "supersecret_token" not in by_name["Exynos-Validator"].extracted_text
    assert "mod_0.py" not in by_name

    # 숨김 캐시 폴더 및 token.json은 제외, tokenizer.json과 대용량 .dmg는 포함!
    assert "cache.json" not in by_name
    assert "token.json" not in by_name
    assert "tokenizer.json" in by_name
    assert "Exynos_SDK_Installer.dmg" in by_name
    assert by_name["Exynos_SDK_Installer.dmg"].extraction_method == "large_file_metadata"

    # 가상 폴더 트리 및 Finder API에서 Git 프로젝트가 is_dir=True, kind="Git Project"로 노출되는지 검증
    from tidy_ai.server import app

    snap = build_virtual_tree(settings, db, mode="hybrid", max_files=10000)
    proj_map = next(m for m in snap.mappings if m.filename == "Exynos-Validator")
    client = TestClient(app)
    resp = client.get(
        "/api/virtual-tree/folder",
        params={"profile": "work", "folder": proj_map.virtual_folder},
    )
    assert resp.status_code == 200
    entries = {e["name"]: e for e in resp.json()["entries"]}
    assert entries["Exynos-Validator"]["is_dir"] is True
    assert entries["Exynos-Validator"]["kind"] == "Git Project"

    # /api/audit/counts 대조 API 검증 (실제 루트 파일 수 vs Smart Finder 인덱싱 수)
    settings.watched_source_dirs = [str(root)]
    settings.max_indexed_files = 10000
    settings.cluster_granularity = "compact"
    settings.min_cluster_size = 3
    db.save_settings(settings)

    audit_resp = client.get("/api/audit/counts", params={"profile": "work"})
    assert audit_resp.status_code == 200
    audit_data = audit_resp.json()
    assert audit_data["max_indexed_files"] == 10000
    assert len(audit_data["roots"]) == 1
    root_rep = audit_data["roots"][0]
    assert root_rep["disk_git_projects"] == 1
    assert root_rep["disk_indexable_files"] == 3  # Exynos-Validator(1) + tokenizer.json(1) + big_dmg(1)
    assert root_rep["indexed_in_db"] == 3
    assert root_rep["status"] == "ok"


