use chrono::{DateTime, Local, NaiveDate};
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadOnly};
use objc2_app_kit::{
    NSBezierPath, NSColor, NSFont, NSImage, NSImageScaling, NSImageView, NSLineBreakMode,
    NSTextAlignment, NSTextField, NSWorkspace,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{MainThreadMarker, NSSize, NSString};
use std::path::Path;

use crate::config::AppLanguage;
use crate::models::FsEntry;

pub fn ns_string(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

pub fn sf_symbol(name: &str) -> Option<Retained<NSImage>> {
    let n = ns_string(name);
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&n, None)
}

/// Real macOS Finder file/app icon directly from NSWorkspace.iconForFile (Excel, PowerPoint, PDF, ZIP, etc.)
pub fn macos_entry_icon(entry: &FsEntry, size: f64) -> Retained<NSImage> {
    let ws = NSWorkspace::sharedWorkspace();
    let img = if entry.is_virtual_dir {
        ws.iconForFile(&ns_string("/private/tmp"))
    } else if Path::new(&entry.path).exists() {
        ws.iconForFile(&ns_string(&entry.path))
    } else if entry.is_dir {
        ws.iconForFile(&ns_string("/private/tmp"))
    } else {
        let ext = entry.extension.trim_start_matches('.');
        if ext.is_empty() {
            ws.iconForFile(&ns_string("/private/etc/hosts"))
        } else {
            #[allow(deprecated)]
            ws.iconForFileType(&ns_string(ext))
        }
    };
    img.setSize(NSSize::new(size, size));
    img
}

/// Authentic macOS Finder colored circular tag dot NSImage (Red/Orange/Yellow/Green/Blue/Purple/Gray)
pub fn tag_dot_image(name: &str, idx: usize) -> Retained<NSImage> {
    let low = name.to_lowercase();
    let color = if low.contains("review") || low.contains("99.") {
        NSColor::systemRedColor()
    } else if low.contains("development") || low.contains("04.") {
        NSColor::systemOrangeColor()
    } else if low.contains("cluster") || low.contains("05.") {
        NSColor::systemYellowColor()
    } else if low.contains("personal") || low.contains("03.") {
        NSColor::systemGreenColor()
    } else if low.contains("thundersoft") || low.contains("01.") {
        NSColor::systemBlueColor()
    } else if low.contains("yonlab") || low.contains("02.") {
        NSColor::systemPurpleColor()
    } else {
        match idx % 7 {
            0 => NSColor::systemBlueColor(),
            1 => NSColor::systemPurpleColor(),
            2 => NSColor::systemGreenColor(),
            3 => NSColor::systemOrangeColor(),
            4 => NSColor::systemYellowColor(),
            5 => NSColor::systemRedColor(),
            _ => NSColor::systemGrayColor(),
        }
    };

    let size = NSSize::new(14.0, 14.0);
    let img = NSImage::initWithSize(NSImage::alloc(), size);
    #[allow(deprecated)]
    {
        img.lockFocus();
        color.setFill();
        let circle = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
            CGPoint::new(2.0, 2.0),
            CGSize::new(10.0, 10.0),
        ));
        circle.fill();
        img.unlockFocus();
    }
    img
}

pub fn make_label(
    mtm: MainThreadMarker,
    text: &str,
    font_size: f64,
    bold: bool,
    secondary: bool,
) -> Retained<NSTextField> {
    let tf = NSTextField::labelWithString(&ns_string(text), mtm);
    let font = if bold {
        NSFont::boldSystemFontOfSize(font_size)
    } else {
        NSFont::systemFontOfSize(font_size)
    };
    tf.setFont(Some(&font));
    tf.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    if secondary {
        tf.setTextColor(Some(&NSColor::secondaryLabelColor()));
    } else {
        tf.setTextColor(Some(&NSColor::labelColor()));
    }
    tf
}

pub fn make_right_label(
    mtm: MainThreadMarker,
    text: &str,
    font_size: f64,
    secondary: bool,
) -> Retained<NSTextField> {
    let tf = make_label(mtm, text, font_size, false, secondary);
    tf.setAlignment(NSTextAlignment::Right);
    tf.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    tf
}

pub fn make_icon_view(
    mtm: MainThreadMarker,
    img: &NSImage,
    frame: CGRect,
) -> Retained<NSImageView> {
    let iv = NSImageView::initWithFrame(NSImageView::alloc(mtm), frame);
    iv.setImage(Some(img));
    iv.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    iv
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{}KB", (bytes as f64 / 1024.0).round() as u64)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1}MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2}GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

/// Format ISO timestamp identically to macOS Finder ("오늘 14:27", "어제 10:39", "2026년 12월 28일 23:04")
pub fn format_finder_date(iso: &str, lang: AppLanguage) -> String {
    let Ok(dt) = DateTime::parse_from_rfc3339(iso) else {
        if iso.len() >= 16 {
            return format!("{} {}", &iso[5..10], &iso[11..16]);
        }
        return iso.to_string();
    };
    let local_dt = dt.with_timezone(&Local);
    let today: NaiveDate = Local::now().date_naive();
    let d: NaiveDate = local_dt.date_naive();
    let diff = today.signed_duration_since(d).num_days();
    let hm = local_dt.format("%H:%M").to_string();

    match lang {
        AppLanguage::Ko => match diff {
            0 => format!("오늘 {hm}"),
            1 => format!("어제 {hm}"),
            2 => format!("그저께 {hm}"),
            _ => local_dt.format("%Y년 %-m월 %-d일 %H:%M").to_string(),
        },
        AppLanguage::En => match diff {
            0 => format!("Today, {hm}"),
            1 => format!("Yesterday, {hm}"),
            _ => local_dt.format("%b %-d, %Y at %H:%M").to_string(),
        },
    }
}
