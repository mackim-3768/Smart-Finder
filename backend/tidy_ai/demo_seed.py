"""기획서 2장 & 8장 시나리오를 실제 파일(PDF/PPTX/DOCX/XLSX/PNG/ZIP)로 재현하는 샌드박스 데모 생성기."""

from __future__ import annotations

import os
import shutil
import time
import zipfile
from pathlib import Path


SANDBOX_MARKER = ".tidy_ai_demo_sandbox"


def create_demo_workspace(base_dir: Path) -> dict[str, str]:
    """실제 바이너리 문서/이미지/압축파일 + 안전장치 검증용(.git, .env) 파일셋 생성.

    안전장치: 기존에 비어 있지 않은 임의 사용자 폴더를 무단 삭제하지 않도록
    전용 마커 파일(.tidy_ai_demo_sandbox)이 있거나 비어 있는 폴더만 초기화합니다.
    """
    import pymupdf
    import openpyxl
    from docx import Document
    from PIL import Image, ImageDraw
    from pptx import Presentation

    base = base_dir.expanduser().resolve()
    downloads = base / "Downloads"
    organized = base / "Organized"
    marker = base / SANDBOX_MARKER

    if base.exists():
        has_contents = any(base.iterdir())
        if has_contents and not marker.exists():
            raise PermissionError(
                f"기존 사용자 데이터가 있는 디렉토리는 데모로 덮어쓸 수 없습니다: {base}"
            )
        shutil.rmtree(base)
    downloads.mkdir(parents=True, exist_ok=True)
    organized.mkdir(parents=True, exist_ok=True)
    marker.write_text("tidy-ai-demo-sandbox\n", encoding="utf-8")

    now = time.time()

    def _set_mtime(p: Path, hours_ago: float) -> None:
        ts = now - hours_ago * 3600
        os.utime(p, (ts, ts))

    # 1) Exynos AI Portal PPTX 버전 계보 (초판 -> rev2 -> rev3 -> rev3(1) 완전중복 -> v4 최신후보)
    def _make_pptx(path: Path, slides_content: list[tuple[str, str]], hours_ago: float) -> None:
        prs = Presentation()
        for title_txt, body_txt in slides_content:
            slide = prs.slides.add_slide(prs.slide_layouts[1])
            slide.shapes.title.text = title_txt
            slide.placeholders[1].text = body_txt
        prs.save(str(path))
        _set_mtime(path, hours_ago)

    _make_pptx(
        downloads / "Exynos_Eco_Portal_개선안.pptx",
        [
            ("Exynos AI Portal 개선안 (초안)", "삼성전자 S.LSI Exynos Eco AI Portal UX 및 아키텍처 개선 기획"),
            ("현황 분석", "ThunderSoft 포털 대시보드 응답속도 및 검색 정확도 이슈"),
        ],
        hours_ago=72,
    )
    _make_pptx(
        downloads / "Exynos_Eco_Portal_개선안_rev2.pptx",
        [
            ("Exynos AI Portal 개선안 rev2", "삼성전자 S.LSI Exynos Eco AI Portal UX 및 아키텍처 개선 기획"),
            ("현황 분석 및 지표", "ThunderSoft 포털 대시보드 응답속도 40% 개선 목표"),
            ("1차 개선 로드맵", "API 캐싱 및 UI 네비게이션 개편"),
        ],
        hours_ago=48,
    )
    rev3_path = downloads / "Exynos_Eco_Portal_개선안_rev3.pptx"
    _make_pptx(
        rev3_path,
        [
            ("Exynos AI Portal 개선안 rev3", "삼성전자 S.LSI Exynos Eco AI Portal UX 및 보안 개선 보고서"),
            ("현황 분석 및 지표", "ThunderSoft 포털 대시보드 응답속도 55% 개선 검증"),
            ("보안 정책 반영", "AWS 접근제어 및 SSO 통합 적용"),
        ],
        hours_ago=24,
    )
    # 완전 동일 중복 사본 rev3(1)
    rev3_dup = downloads / "Exynos_Eco_Portal_개선안_rev3(1).pptx"
    shutil.copy2(rev3_path, rev3_dup)
    _set_mtime(rev3_dup, 23.5)

    # 최신 후보 v4
    _make_pptx(
        downloads / "Exynos_Eco_Portal_개선안_v4.pptx",
        [
            ("Exynos AI Portal 개선안 v4 (2026-12-17)", "삼성전자 S.LSI Exynos Eco AI Portal 최종 보고서"),
            ("성능 및 보안 검증", "ThunderSoft 포털 응답속도 62% 개선, AWS IAM 보안 점검 통과"),
            ("릴리스 일정", "12월 말 스테이징 배포 및 1월 정식 오픈"),
            ("Q&A 및 후속 과제", "ASA 연동 및 AI 검색 고도화"),
        ],
        hours_ago=4,
    )

    # 2) PQC 암호자산 조사표 (XLSX — ThunderSoft / Samsung / Security)
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = "PQC_암호자산_조사"
    ws.append(["시스템명", "알고리즘", "키길이", "AWS보안점검", "담당팀", "이행현황"])
    ws.append(["Exynos AI Portal", "RSA-2048", "2048bit", "TLS 1.3 전환 필요", "삼성 보안팀", "진행중"])
    ws.append(["ASA Cloud API", "ECDSA P-256", "256bit", "AWS KMS PQC 후보 검토", "ThunderSoft Security", "검토완료"])
    ws.append(["Device Farm Gateway", "AES-256-GCM", "256bit", "양자내성 암호자산 적합", "Samsung S.LSI", "적합"])
    xlsx_path = downloads / "PQC_암호자산_조사표.xlsx"
    wb.save(str(xlsx_path))
    _set_mtime(xlsx_path, 16)

    # 3) 학교폭력 예방 AI 제안서 (PDF — YONLAB / Care-Light)
    pdf_path = downloads / "학교폭력_예방_AI_제안서_v4.pdf"
    doc_pdf = pymupdf.open()
    page = doc_pdf.new_page()
    page.insert_text(
        (50, 72),
        "YONLAB Care-Light Project Proposal v4 (2026-12-20)\n"
        "AI-based School Violence Prevention & Early Detection System\n"
        "Care-Light wearable & sensor analytics for student safety.\n"
        "Keywords: YONLAB, Care-Light, Proposal, R&D, AI Safety",
        fontsize=12,
    )
    doc_pdf.save(str(pdf_path))
    doc_pdf.close()
    _set_mtime(pdf_path, 12)

    # 4) 모호한 이름의 회의록.docx — 내부를 읽어야 삼성전자 ASA 회의록인지 판별 가능! (기획서 핵심 시나리오)
    doc_samsung = Document()
    doc_samsung.add_heading("2026-12-17 주간 기술 회의록", level=1)
    doc_samsung.add_paragraph(
        "참석자: 삼성전자 S.LSI 보안팀, ThunderSoft ASA 개발팀\n"
        "안건: 삼성전자 S.LSI ASA AWS 이관 관련 아키텍처 및 보안점검 논의\n"
        "결정사항: Device Farm 연동 테스트 및 AWS 접근제어 이행점검 체크리스트 제출"
    )
    meeting_samsung = downloads / "회의록.docx"
    doc_samsung.save(str(meeting_samsung))
    _set_mtime(meeting_samsung, 10)

    # 5) 또 다른 회의록 — 와이온랩 Care-Light 사업 회의록 (이름만 보면 회의록이지만 내용은 YONLAB!)
    doc_yonlab = Document()
    doc_yonlab.add_heading("2026-12-19 사업 기획 미팅 노트", level=1)
    doc_yonlab.add_paragraph(
        "참석자: 와이온랩(YONLAB) 사업기획팀\n"
        "안건: Care-Light 학교폭력 예방 AI 서비스 교육청 시범사업 제안서 및 정부과제 일정\n"
        "결정사항: 학생 안전 알림 시나리오 보완 및 1차 제안서 제출"
    )
    meeting_yonlab = downloads / "회의록_사업기획.docx"
    doc_yonlab.save(str(meeting_yonlab))
    _set_mtime(meeting_yonlab, 8)

    # 6) 와이온랩 워치 기술검토 문서 (Markdown)
    watch_md = downloads / "웨어러블_센서_기술검토.md"
    watch_md.write_text(
        "# YONLAB Smart Watch 기술검토\n\n"
        "와이온랩 웨어러블 워치 BLE 저전력 통신 및 심박 센서 펌웨어 배터리 최적화 검토 문서.\n",
        encoding="utf-8",
    )
    _set_mtime(watch_md, 14)

    # 7) devicefarm-cli-1.0.6.zip (ThunderSoft / Samsung / Device Farm)
    zip_path = downloads / "devicefarm-cli-1.0.6.zip"
    with zipfile.ZipFile(str(zip_path), "w") as zf:
        zf.writestr("devicefarm-cli/README.md", "Samsung Device Farm CLI SDK v1.0.6 release package")
        zf.writestr("devicefarm-cli/bin/devicefarm.py", "def run_adb_device_farm(): pass\n")
    _set_mtime(zip_path, 20)

    # 8) 스크린샷 PNG (Personal / Screenshots)
    ss_path = downloads / "스크린샷 2026-12-18 17.10.34.png"
    img_ss = Image.new("RGB", (640, 360), color=(24, 32, 52))
    draw = ImageDraw.Draw(img_ss)
    draw.rectangle((30, 30, 610, 330), outline=(99, 102, 241), width=3)
    draw.text((60, 80), "AWS Security Group Settings Screenshot", fill=(240, 244, 255))
    img_ss.save(str(ss_path))
    _set_mtime(ss_path, 6)

    # 9) 카메라 사진 JPEG (Personal / Photos)
    photo_path = downloads / "IMG_2299.jpeg"
    img_photo = Image.new("RGB", (480, 320), color=(70, 120, 175))
    draw_p = ImageDraw.Draw(img_photo)
    draw_p.ellipse((180, 90, 300, 210), fill=(250, 210, 110))
    img_photo.save(str(photo_path), format="JPEG")
    _set_mtime(photo_path, 30)

    # 10) 모호한 일반 메모 (99. Review로 보류되어 검토 필요 시연)
    misc_path = downloads / "메모_임시.txt"
    misc_path.write_text("장보기 목록: 우유, 계란, 커피원두, 건전지\n", encoding="utf-8")
    _set_mtime(misc_path, 2)

    # 11) 안전장치 실증용: 민감 파일(.env) & Git 프로젝트(sample_git_repo/.git)
    (downloads / ".env").write_text("SECRET_API_KEY=do-not-index-me\n", encoding="utf-8")
    git_proj = downloads / "sample_git_repo"
    (git_proj / ".git").mkdir(parents=True, exist_ok=True)
    (git_proj / "main.py").write_text("print('protected git repo file')\n", encoding="utf-8")

    return {
        "base_dir": str(base),
        "source_dir": str(downloads),
        "target_root": str(organized),
    }
