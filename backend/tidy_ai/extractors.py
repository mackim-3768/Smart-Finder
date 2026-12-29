"""파일 유형별 콘텐츠 추출 파이프라인 (PDF, PPTX, DOCX, XLSX, HWP/HWPX, 이미지 OCR+dHash, 코드, ZIP)."""

from __future__ import annotations

import hashlib
import io
import re
import tarfile
import xml.etree.ElementTree as ET
import zipfile
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from .safety import normalize_text_nfc

MAX_EXTRACTED_CHARS = 20_000
PREVIEW_CHARS = 320

CODE_AND_TEXT_EXTENSIONS: set[str] = {
    ".txt", ".md", ".markdown", ".rst", ".csv", ".tsv", ".log",
    ".py", ".js", ".ts", ".tsx", ".jsx", ".mjs", ".cjs",
    ".java", ".kt", ".go", ".rs", ".c", ".cpp", ".h", ".hpp", ".cs", ".swift",
    ".json", ".yaml", ".yml", ".toml", ".ini", ".cfg", ".conf", ".xml",
    ".html", ".htm", ".css", ".scss", ".sql", ".sh", ".bash", ".zsh", ".bat", ".ps1",
    ".dockerfile", ".makefile",
}

IMAGE_EXTENSIONS: set[str] = {".png", ".jpg", ".jpeg", ".webp", ".bmp", ".tiff", ".tif", ".gif"}
ARCHIVE_EXTENSIONS: set[str] = {".zip", ".tar", ".gz", ".tgz", ".bz2", ".xz", ".whl", ".jar"}
VIDEO_EXTENSIONS: set[str] = {".mp4", ".mov", ".mkv", ".avi", ".webm", ".wmv"}
BINARY_APP_EXTENSIONS: set[str] = {".exe", ".msi", ".dmg", ".pkg", ".deb", ".rpm", ".appimage", ".apk"}

STOPWORDS: set[str] = {
    "the", "and", "for", "with", "that", "this", "from", "are", "was", "were", "have",
    "has", "had", "not", "but", "can", "will", "all", "into", "about", "our", "your",
    "file", "document", "page", "slide", "sheet", "none", "true", "false", "null",
    "있는", "하는", "위한", "관련", "대한", "통해", "기반", "및", "등", "수", "것", "이", "그",
    "에서", "으로", "하고", "하여", "입니다", "합니다", "됩니다", "있습니다", "최종", "진짜최종",
    "복사본", "사본", "문서", "파일", "자료", "내용", "항목", "검토", "정리",
}

TOKEN_PATTERN = re.compile(r"[가-힣]{2,}|[A-Za-z][A-Za-z0-9_.\-]{1,}")


@dataclass
class ExtractionOutput:
    mime_group: str
    text: str
    preview: str
    keywords: list[str] = field(default_factory=list)
    method: str = "metadata"
    content_hash: str | None = None
    perceptual_hash: str | None = None
    slide_texts: list[str] = field(default_factory=list)
    metadata: dict[str, Any] = field(default_factory=dict)


def normalize_for_comparison(text: str) -> str:
    """서식/공백 차이를 무시한 내용 동일성 해시 계산용 정규화."""
    nfc = normalize_text_nfc(text).lower()
    collapsed = re.sub(r"\s+", " ", nfc).strip()
    return collapsed


def compute_content_hash(text: str) -> str | None:
    norm = normalize_for_comparison(text)
    if len(norm) < 24:
        return None
    return hashlib.sha256(norm.encode("utf-8")).hexdigest()


def extract_keywords(text: str, filename: str, top_k: int = 12) -> list[str]:
    """파일명 + 본문에서 핵심 키워드 추출 (한글/영문 혼합 지원)."""
    combined = f"{normalize_text_nfc(filename)} {normalize_text_nfc(filename)} {text[:8000]}"
    tokens = TOKEN_PATTERN.findall(combined)
    counts: Counter[str] = Counter()
    display_map: dict[str, str] = {}
    for tok in tokens:
        cleaned = tok.strip("._-")
        if len(cleaned) < 2 or cleaned.isdigit():
            continue
        low = cleaned.lower()
        if low in STOPWORDS:
            continue
        counts[low] += 1
        if low not in display_map or (cleaned.isupper() and len(cleaned) <= 8):
            display_map[low] = cleaned
    return [display_map[k] for k, _ in counts.most_common(top_k)]


def compute_dhash(image: Any, hash_size: int = 8) -> str:
    """64-bit Difference Hash (Perceptual Hash)로 유사 이미지 탐지."""
    from PIL import Image

    resampling = getattr(Image, "Resampling", Image).LANCZOS
    gray = image.convert("L").resize((hash_size + 1, hash_size), resampling)
    get_pixels = getattr(gray, "get_flattened_data", gray.getdata)
    pixels = list(get_pixels())
    bits = 0
    for row in range(hash_size):
        offset = row * (hash_size + 1)
        for col in range(hash_size):
            bits = (bits << 1) | (1 if pixels[offset + col] > pixels[offset + col + 1] else 0)
    return f"{bits:0{hash_size * hash_size // 4}x}"


def hamming_distance_hex(h1: str | None, h2: str | None) -> int:
    if not h1 or not h2 or len(h1) != len(h2):
        return 64
    return (int(h1, 16) ^ int(h2, 16)).bit_count()


def _run_ocr_on_pil(image: Any, ocr_languages: str = "kor+eng") -> tuple[str, str]:
    """로컬 tesseract OCR 실행 (언어팩 누락/미설치 시 안전 폴백)."""
    try:
        import pytesseract

        try:
            text = pytesseract.image_to_string(image, lang=ocr_languages, timeout=15)
            return text.strip(), f"ocr:{ocr_languages}"
        except Exception:
            text = pytesseract.image_to_string(image, lang="eng", timeout=15)
            return text.strip(), "ocr:eng"
    except Exception:
        return "", "image_metadata"


def _extract_pdf(path: Path, ocr_enabled: bool, ocr_languages: str) -> ExtractionOutput:
    import pymupdf

    pages_text: list[str] = []
    method = "pymupdf"
    meta: dict[str, Any] = {}
    with pymupdf.open(str(path)) as doc:
        meta["page_count"] = len(doc)
        if doc.metadata:
            for key in ("title", "author", "subject", "keywords"):
                if doc.metadata.get(key):
                    meta[key] = str(doc.metadata[key])
        for idx, page in enumerate(doc):
            if idx >= 40:
                break
            pages_text.append(page.get_text("text") or "")

        joined = "\n".join(pages_text).strip()
        if len(joined) < 30 and ocr_enabled and len(doc) > 0:
            # 스캔 PDF로 추정 -> 첫 3페이지 OCR 폴백
            from PIL import Image

            ocr_chunks: list[str] = []
            for idx in range(min(3, len(doc))):
                pix = doc[idx].get_pixmap(dpi=150)
                img = Image.open(io.BytesIO(pix.tobytes("png")))
                ocr_text, ocr_method = _run_ocr_on_pil(img, ocr_languages)
                if ocr_text:
                    ocr_chunks.append(ocr_text)
                    method = f"pymupdf+{ocr_method}"
            if ocr_chunks:
                joined = "\n".join(ocr_chunks)

    text = joined[:MAX_EXTRACTED_CHARS]
    return ExtractionOutput(
        mime_group="document",
        text=text,
        preview=normalize_for_comparison(text)[:PREVIEW_CHARS],
        keywords=extract_keywords(text, path.name),
        method=method,
        content_hash=compute_content_hash(text),
        metadata=meta,
    )


def _extract_pptx(path: Path) -> ExtractionOutput:
    from pptx import Presentation

    prs = Presentation(str(path))
    slide_texts: list[str] = []
    for idx, slide in enumerate(prs.slides, start=1):
        parts: list[str] = []
        for shape in slide.shapes:
            if getattr(shape, "has_text_frame", False):
                t = shape.text_frame.text.strip()
                if t:
                    parts.append(t)
            if getattr(shape, "has_table", False):
                for row in shape.table.rows:
                    row_cells = [c.text.strip() for c in row.cells if c.text.strip()]
                    if row_cells:
                        parts.append(" | ".join(row_cells))
        if slide.has_notes_slide and slide.notes_slide.notes_text_frame:
            notes = slide.notes_slide.notes_text_frame.text.strip()
            if notes:
                parts.append(f"[Note] {notes}")
        slide_texts.append(f"[Slide {idx}] " + "\n".join(parts))

    text = "\n\n".join(slide_texts)[:MAX_EXTRACTED_CHARS]
    return ExtractionOutput(
        mime_group="presentation",
        text=text,
        preview=normalize_for_comparison(text)[:PREVIEW_CHARS],
        keywords=extract_keywords(text, path.name),
        method="python-pptx",
        content_hash=compute_content_hash(text),
        slide_texts=slide_texts[:60],
        metadata={"slide_count": len(prs.slides)},
    )


def _extract_docx(path: Path) -> ExtractionOutput:
    from docx import Document

    doc = Document(str(path))
    parts: list[str] = []
    for p in doc.paragraphs:
        if p.text.strip():
            parts.append(p.text.strip())
    for table in doc.tables:
        for row in table.rows[:50]:
            cells = [c.text.strip() for c in row.cells if c.text.strip()]
            if cells:
                parts.append(" | ".join(cells))
    text = "\n".join(parts)[:MAX_EXTRACTED_CHARS]
    return ExtractionOutput(
        mime_group="document",
        text=text,
        preview=normalize_for_comparison(text)[:PREVIEW_CHARS],
        keywords=extract_keywords(text, path.name),
        method="python-docx",
        content_hash=compute_content_hash(text),
        metadata={"paragraph_count": len(doc.paragraphs), "table_count": len(doc.tables)},
    )


def _extract_xlsx(path: Path) -> ExtractionOutput:
    import openpyxl

    wb = openpyxl.load_workbook(str(path), read_only=True, data_only=True)
    parts: list[str] = []
    try:
        sheet_names = list(wb.sheetnames)
        for name in sheet_names[:10]:
            ws = wb[name]
            parts.append(f"[Sheet: {name}]")
            row_count = 0
            for row in ws.iter_rows(values_only=True):
                vals = [str(v).strip() for v in row[:15] if v is not None and str(v).strip()]
                if vals:
                    parts.append(" | ".join(vals))
                    row_count += 1
                if row_count >= 40:
                    break
    finally:
        wb.close()
    text = "\n".join(parts)[:MAX_EXTRACTED_CHARS]
    return ExtractionOutput(
        mime_group="spreadsheet",
        text=text,
        preview=normalize_for_comparison(text)[:PREVIEW_CHARS],
        keywords=extract_keywords(text, path.name),
        method="openpyxl",
        content_hash=compute_content_hash(text),
        metadata={"sheets": sheet_names},
    )


def _extract_hwpx(path: Path) -> ExtractionOutput:
    """HWPX(OOXML 기반 한글 문서) 내부 section XML 텍스트 추출."""
    texts: list[str] = []
    with zipfile.ZipFile(str(path), "r") as zf:
        section_files = sorted(
            n for n in zf.namelist() if n.lower().startswith("contents/section") and n.lower().endswith(".xml")
        )
        for sf in section_files[:20]:
            with zf.open(sf, "r") as stream:
                raw = stream.read(2 * 1024 * 1024)  # 압축 폭탄(Zip Bomb) 방지 상한 2MB
            try:
                root = ET.fromstring(raw)
                for elem in root.iter():
                    if elem.text and elem.text.strip():
                        texts.append(elem.text.strip())
            except ET.ParseError:
                continue
    text = "\n".join(texts)[:MAX_EXTRACTED_CHARS]
    return ExtractionOutput(
        mime_group="document",
        text=text,
        preview=normalize_for_comparison(text)[:PREVIEW_CHARS],
        keywords=extract_keywords(text, path.name),
        method="hwpx-xml",
        content_hash=compute_content_hash(text),
        metadata={"format": "hwpx"},
    )


def _extract_hwp(path: Path) -> ExtractionOutput:
    """구형 HWP 바이너리 문서에서 PrvText(미리보기 텍스트) 추출."""
    text = ""
    try:
        import olefile

        if olefile.isOleFile(str(path)):
            with olefile.OleFileIO(str(path)) as ole:
                if ole.exists("PrvText"):
                    raw = ole.openstream("PrvText").read()
                    text = raw.decode("utf-16le", errors="ignore").strip()
    except Exception:
        text = ""
    text = text[:MAX_EXTRACTED_CHARS]
    return ExtractionOutput(
        mime_group="document",
        text=text,
        preview=normalize_for_comparison(text)[:PREVIEW_CHARS],
        keywords=extract_keywords(text, path.name),
        method="hwp-ole" if text else "metadata",
        content_hash=compute_content_hash(text),
        metadata={"format": "hwp"},
    )


def _extract_image(path: Path, ocr_enabled: bool, ocr_languages: str) -> ExtractionOutput:
    from PIL import Image

    with Image.open(str(path)) as img:
        width, height = img.size
        fmt = img.format or path.suffix.lstrip(".").upper()
        dhash = compute_dhash(img)
        ocr_text = ""
        method = "pillow_dhash"
        if ocr_enabled:
            ocr_text, ocr_method = _run_ocr_on_pil(img, ocr_languages)
            if ocr_text:
                method = f"pillow_dhash+{ocr_method}"

    meta_text = f"Image {fmt} {width}x{height} {path.stem}"
    full_text = f"{ocr_text}\n{meta_text}".strip() if ocr_text else meta_text
    return ExtractionOutput(
        mime_group="image",
        text=full_text[:MAX_EXTRACTED_CHARS],
        preview=normalize_for_comparison(full_text)[:PREVIEW_CHARS],
        keywords=extract_keywords(full_text, path.name),
        method=method,
        content_hash=compute_content_hash(ocr_text) if ocr_text else None,
        perceptual_hash=dhash,
        metadata={"width": width, "height": height, "format": fmt, "has_ocr": bool(ocr_text)},
    )


def _extract_code_or_text(path: Path) -> ExtractionOutput:
    raw = path.read_bytes()[:200_000]
    decoded = ""
    for enc in ("utf-8", "utf-8-sig", "cp949", "euc-kr", "latin-1"):
        try:
            decoded = raw.decode(enc)
            break
        except UnicodeDecodeError:
            continue
    text = decoded[:MAX_EXTRACTED_CHARS]
    # 코드 심볼(함수/클래스) 요약 추출
    symbols = re.findall(r"(?:def|class|function|interface|type)\s+([A-Za-z_][A-Za-z0-9_]*)", text)[:25]
    ext = path.suffix.lower()
    mime_group = "code" if ext in {
        ".py", ".js", ".ts", ".tsx", ".jsx", ".java", ".kt", ".go", ".rs", ".c", ".cpp", ".sh", ".sql",
    } else "text"
    return ExtractionOutput(
        mime_group=mime_group,
        text=text,
        preview=normalize_for_comparison(text)[:PREVIEW_CHARS],
        keywords=extract_keywords(text, path.name),
        method="text_parser",
        content_hash=compute_content_hash(text),
        metadata={"symbols": symbols},
    )


def _extract_archive(path: Path) -> ExtractionOutput:
    entries: list[str] = []
    ext = path.suffix.lower()
    try:
        if ext in (".zip", ".whl", ".jar") or zipfile.is_zipfile(str(path)):
            with zipfile.ZipFile(str(path), "r") as zf:
                entries = zf.namelist()[:80]
        elif tarfile.is_tarfile(str(path)):
            with tarfile.open(str(path), "r:*") as tf:
                entries = tf.getnames()[:80]
    except Exception:
        entries = []

    text = f"Archive contents ({len(entries)} items): " + ", ".join(entries)
    return ExtractionOutput(
        mime_group="archive",
        text=text[:MAX_EXTRACTED_CHARS],
        preview=normalize_for_comparison(text)[:PREVIEW_CHARS],
        keywords=extract_keywords(text, path.name),
        method="archive_listing",
        content_hash=compute_content_hash(text) if entries else None,
        metadata={"entry_count": len(entries), "entries_sample": entries[:15]},
    )


def extract_file_content(
    path: Path,
    *,
    ocr_enabled: bool = True,
    ocr_languages: str = "kor+eng",
) -> ExtractionOutput:
    """확장자별 최적 추출기 디스패치 (실패 시 절대 중단하지 않고 메타데이터로 폴백)."""
    ext = path.suffix.lower()
    try:
        if ext == ".pdf":
            return _extract_pdf(path, ocr_enabled=ocr_enabled, ocr_languages=ocr_languages)
        if ext == ".pptx":
            return _extract_pptx(path)
        if ext == ".docx":
            return _extract_docx(path)
        if ext == ".xlsx":
            return _extract_xlsx(path)
        if ext == ".hwpx":
            return _extract_hwpx(path)
        if ext == ".hwp":
            return _extract_hwp(path)
        if ext in IMAGE_EXTENSIONS:
            return _extract_image(path, ocr_enabled=ocr_enabled, ocr_languages=ocr_languages)
        if ext in CODE_AND_TEXT_EXTENSIONS:
            return _extract_code_or_text(path)
        if ext in ARCHIVE_EXTENSIONS:
            return _extract_archive(path)
    except Exception as exc:
        fallback_text = f"{normalize_text_nfc(path.stem)} ({ext})"
        return ExtractionOutput(
            mime_group="other",
            text=fallback_text,
            preview=fallback_text,
            keywords=extract_keywords(fallback_text, path.name),
            method=f"fallback_metadata:{type(exc).__name__}",
            metadata={"extract_error": str(exc)},
        )

    mime_group = (
        "video" if ext in VIDEO_EXTENSIONS else
        "binary" if ext in BINARY_APP_EXTENSIONS else
        "other"
    )
    fallback_text = f"{normalize_text_nfc(path.stem)} {ext}"
    return ExtractionOutput(
        mime_group=mime_group,
        text=fallback_text,
        preview=fallback_text,
        keywords=extract_keywords(fallback_text, path.name),
        method="metadata",
        metadata={"extension": ext},
    )
