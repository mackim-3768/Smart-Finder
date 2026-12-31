use eframe::egui::{self, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarIconKind {
    Sparkles,
    Table,
    Home,
    Desktop,
    Downloads,
    Documents,
    Gear,
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarIconKind {
    ChevronLeft,
    ChevronRight,
    SmallChevronRight,
    ViewIcons,
    ViewList,
    ViewColumns,
    MoreDots,
    Search,
}

/// Draw a crisp macOS Tahoe/Sequoia sky-blue folder icon (clean, minimal, matches real Finder).
pub fn draw_macos_folder(
    painter: &Painter,
    rect: Rect,
    is_git_project: bool,
    is_ai_folder: bool,
) {
    let w = rect.width();
    let h = rect.height();
    let x0 = rect.left();
    let y0 = rect.top();

    // Subtle ground shadow for larger icons (Icons / Quick Look)
    if w >= 28.0 {
        let shadow_rect = Rect::from_min_max(
            Pos2::new(x0 + w * 0.06, y0 + h * 0.88),
            Pos2::new(x0 + w * 0.94, y0 + h * 0.97),
        );
        painter.rect_filled(
            shadow_rect,
            CornerRadius::same((h * 0.12).max(2.0) as u8),
            Color32::from_rgba_unmultiplied(0, 45, 95, 18),
        );
    }

    // Back folder tab (upper-left)
    let tab_r = (w * 0.09).clamp(1.5, 4.0) as u8;
    let tab_rect = Rect::from_min_max(
        Pos2::new(x0 + w * 0.04, y0 + h * 0.08),
        Pos2::new(x0 + w * 0.44, y0 + h * 0.34),
    );
    painter.rect_filled(
        tab_rect,
        CornerRadius::same(tab_r),
        Color32::from_rgb(0x4E, 0xA8, 0xF0),
    );

    // Back folder shoulder
    let back_rect = Rect::from_min_max(
        Pos2::new(x0 + w * 0.04, y0 + h * 0.18),
        Pos2::new(x0 + w * 0.96, y0 + h * 0.46),
    );
    painter.rect_filled(
        back_rect,
        CornerRadius::same(tab_r),
        Color32::from_rgb(0x4E, 0xA8, 0xF0),
    );

    // Front folder body (authentic macOS Finder sky blue #67C4FF -> #49A8F4)
    let body_r = (w * 0.10).clamp(2.0, 5.0) as u8;
    let body_rect = Rect::from_min_max(
        Pos2::new(x0 + w * 0.04, y0 + h * 0.24),
        Pos2::new(x0 + w * 0.96, y0 + h * 0.92),
    );
    painter.rect_filled(
        body_rect,
        CornerRadius::same(body_r),
        Color32::from_rgb(0x63, 0xC0, 0xFF),
    );

    // Top soft highlight
    let gloss_rect = Rect::from_min_max(
        Pos2::new(x0 + w * 0.06, y0 + h * 0.25),
        Pos2::new(x0 + w * 0.94, y0 + h * 0.34),
    );
    painter.rect_filled(
        gloss_rect,
        CornerRadius::same((body_r / 2).max(1)),
        Color32::from_rgba_unmultiplied(255, 255, 255, 65),
    );

    // Bottom slight depth gradient band
    let band_rect = Rect::from_min_max(
        Pos2::new(x0 + w * 0.04, y0 + h * 0.72),
        Pos2::new(x0 + w * 0.96, y0 + h * 0.92),
    );
    painter.rect_filled(
        band_rect,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: body_r,
            se: body_r,
        },
        Color32::from_rgb(0x48, 0xA6, 0xF2),
    );

    // Subtle crisp border
    painter.rect_stroke(
        body_rect,
        CornerRadius::same(body_r),
        Stroke::new(0.6_f32, Color32::from_rgba_unmultiplied(0x28, 0x82, 0xCC, 90)),
        egui::StrokeKind::Inside,
    );

    // Only draw subtle sparkle watermark on large AI folders (keep small column icons ultra-clean like real Finder)
    if is_ai_folder && w >= 28.0 {
        let c = Pos2::new(body_rect.center().x, body_rect.center().y + h * 0.02);
        let r = (w * 0.16).clamp(3.0, 8.5);
        let inner = r * 0.34;
        let pts = vec![
            Pos2::new(c.x, c.y - r),
            Pos2::new(c.x + inner, c.y - inner),
            Pos2::new(c.x + r, c.y),
            Pos2::new(c.x + inner, c.y + inner),
            Pos2::new(c.x, c.y + r),
            Pos2::new(c.x - inner, c.y + inner),
            Pos2::new(c.x - r, c.y),
            Pos2::new(c.x - inner, c.y - inner),
        ];
        painter.add(Shape::convex_polygon(
            pts,
            Color32::from_rgba_unmultiplied(255, 255, 255, 190),
            Stroke::NONE,
        ));
    }

    // Git Project compact indigo badge
    if is_git_project {
        let badge_r = (w * 0.19).clamp(3.0, 10.0);
        let bc = Pos2::new(
            body_rect.right() - badge_r * 0.75,
            body_rect.bottom() - badge_r * 0.75,
        );
        painter.circle_filled(bc, badge_r, Color32::from_rgb(0x58, 0x56, 0xD6));
        painter.circle_stroke(bc, badge_r, Stroke::new(0.9_f32, Color32::WHITE));
    }
}

/// Extension color + short label for macOS document badges
pub fn extension_badge(ext: &str) -> (Color32, &'static str) {
    match ext.to_lowercase().as_str() {
        ".pdf" => (Color32::from_rgb(0xE5, 0x39, 0x35), "PDF"),
        ".pptx" | ".ppt" | ".key" => (Color32::from_rgb(0xF5, 0x7C, 0x00), "PPT"),
        ".docx" | ".doc" | ".pages" | ".hwpx" | ".hwp" => {
            (Color32::from_rgb(0x00, 0x7A, 0xFF), "DOC")
        }
        ".xlsx" | ".xls" | ".csv" | ".numbers" => (Color32::from_rgb(0x2E, 0x7D, 0x32), "XLS"),
        ".png" | ".jpg" | ".jpeg" | ".webp" | ".gif" | ".heic" | ".svg" => {
            (Color32::from_rgb(0xAF, 0x52, 0xDE), "IMG")
        }
        ".zip" | ".tar" | ".gz" | ".tgz" | ".dmg" | ".pkg" => {
            (Color32::from_rgb(0x63, 0x63, 0x66), "ZIP")
        }
        ".rs" | ".py" | ".ts" | ".tsx" | ".js" | ".go" | ".c" | ".cpp" | ".swift" => {
            (Color32::from_rgb(0x58, 0x56, 0xD6), "CODE")
        }
        ".md" | ".txt" | ".json" | ".yaml" | ".yml" | ".toml" => {
            (Color32::from_rgb(0x00, 0x97, 0xA7), "TXT")
        }
        ".mp4" | ".mov" | ".mkv" => (Color32::from_rgb(0xFF, 0x2D, 0x55), "VID"),
        _ => (Color32::from_rgb(0x8E, 0x8E, 0x93), "FILE"),
    }
}

/// Draw a crisp macOS-style document sheet icon matching real Finder.
pub fn draw_macos_file(painter: &Painter, rect: Rect, ext: &str) {
    let w = rect.width();
    let h = rect.height();
    let x0 = rect.left() + w * 0.14;
    let x1 = rect.right() - w * 0.14;
    let y0 = rect.top() + h * 0.04;
    let y1 = rect.bottom() - h * 0.04;
    let fold = (x1 - x0) * 0.28;

    let sheet_rect = Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1));

    if w >= 28.0 {
        let sh = sheet_rect.translate(Vec2::new(0.0, 1.5));
        painter.rect_filled(
            sh,
            CornerRadius::same(3),
            Color32::from_rgba_unmultiplied(0, 0, 0, 16),
        );
    }

    let page_pts = vec![
        Pos2::new(x0, y0),
        Pos2::new(x1 - fold, y0),
        Pos2::new(x1, y0 + fold),
        Pos2::new(x1, y1),
        Pos2::new(x0, y1),
    ];
    painter.add(Shape::convex_polygon(
        page_pts,
        Color32::WHITE,
        Stroke::new(0.85_f32, Color32::from_rgb(0xC7, 0xC7, 0xCC)),
    ));

    let flap_pts = vec![
        Pos2::new(x1 - fold, y0),
        Pos2::new(x1 - fold, y0 + fold),
        Pos2::new(x1, y0 + fold),
    ];
    painter.add(Shape::convex_polygon(
        flap_pts,
        Color32::from_rgb(0xEA, 0xEA, 0xEF),
        Stroke::new(0.7_f32, Color32::from_rgb(0xC7, 0xC7, 0xCC)),
    ));

    let (badge_col, badge_txt) = extension_badge(ext);

    if w >= 32.0 {
        let lx0 = x0 + (x1 - x0) * 0.16;
        let lx1 = x1 - (x1 - x0) * 0.22;
        for row in 0..3 {
            let ly = y0 + (y1 - y0) * (0.30 + row as f32 * 0.11);
            let rx = if row == 2 {
                lx0 + (lx1 - lx0) * 0.65
            } else {
                lx1
            };
            painter.line_segment(
                [Pos2::new(lx0, ly), Pos2::new(rx, ly)],
                Stroke::new(1.4_f32, Color32::from_rgb(0xE2, 0xE2, 0xE7)),
            );
        }

        let pill = Rect::from_min_max(
            Pos2::new(x0 + (x1 - x0) * 0.10, y1 - (y1 - y0) * 0.30),
            Pos2::new(x1 - (x1 - x0) * 0.10, y1 - (y1 - y0) * 0.08),
        );
        painter.rect_filled(pill, CornerRadius::same(3), badge_col);
        painter.text(
            pill.center(),
            egui::Align2::CENTER_CENTER,
            badge_txt,
            egui::FontId::proportional((w * 0.16).clamp(7.5, 10.5)),
            Color32::WHITE,
        );
    } else {
        // Subtle tiny gray content lines just like macOS Finder small file icons
        let lx0 = x0 + (x1 - x0) * 0.22;
        let lx1 = x1 - (x1 - x0) * 0.22;
        for row in 0..3 {
            let ly = y0 + (y1 - y0) * (0.42 + row as f32 * 0.18);
            painter.line_segment(
                [Pos2::new(lx0, ly), Pos2::new(lx1, ly)],
                Stroke::new(0.9_f32, Color32::from_rgb(0xC2, 0xC2, 0xC9)),
            );
        }
    }
}

/// Draw SF-Symbol monochrome charcoal sidebar icons matching macOS Tahoe Finder.
pub fn draw_sidebar_icon(painter: &Painter, center: Pos2, kind: SidebarIconKind, color: Color32) {
    let s = Stroke::new(1.35_f32, color);
    let r = 5.8;
    match kind {
        SidebarIconKind::Sparkles => {
            let pts = vec![
                Pos2::new(center.x, center.y - r),
                Pos2::new(center.x + 1.6, center.y - 1.6),
                Pos2::new(center.x + r, center.y),
                Pos2::new(center.x + 1.6, center.y + 1.6),
                Pos2::new(center.x, center.y + r),
                Pos2::new(center.x - 1.6, center.y + 1.6),
                Pos2::new(center.x - r, center.y),
                Pos2::new(center.x - 1.6, center.y - 1.6),
            ];
            painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        SidebarIconKind::Table => {
            let rect = Rect::from_center_size(center, Vec2::new(12.0, 10.0));
            painter.rect_stroke(rect, CornerRadius::same(2), s, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    Pos2::new(rect.left(), rect.top() + 3.4),
                    Pos2::new(rect.right(), rect.top() + 3.4),
                ],
                Stroke::new(1.1_f32, color),
            );
            painter.line_segment(
                [
                    Pos2::new(rect.left() + 4.4, rect.top() + 3.4),
                    Pos2::new(rect.left() + 4.4, rect.bottom()),
                ],
                Stroke::new(1.1_f32, color),
            );
        }
        SidebarIconKind::Home => {
            painter.line_segment(
                [
                    Pos2::new(center.x - 6.0, center.y - 0.4),
                    Pos2::new(center.x, center.y - 5.6),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x, center.y - 5.6),
                    Pos2::new(center.x + 6.0, center.y - 0.4),
                ],
                s,
            );
            let base = Rect::from_min_max(
                Pos2::new(center.x - 4.2, center.y - 0.8),
                Pos2::new(center.x + 4.2, center.y + 5.5),
            );
            painter.rect_stroke(base, CornerRadius::same(1), s, egui::StrokeKind::Middle);
        }
        SidebarIconKind::Desktop => {
            let mon = Rect::from_min_max(
                Pos2::new(center.x - 6.0, center.y - 5.0),
                Pos2::new(center.x + 6.0, center.y + 2.5),
            );
            painter.rect_stroke(mon, CornerRadius::same(2), s, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    Pos2::new(center.x, center.y + 2.5),
                    Pos2::new(center.x, center.y + 5.0),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - 3.2, center.y + 5.2),
                    Pos2::new(center.x + 3.2, center.y + 5.2),
                ],
                s,
            );
        }
        SidebarIconKind::Downloads => {
            painter.circle_stroke(center, 5.8, s);
            painter.line_segment(
                [
                    Pos2::new(center.x, center.y - 3.0),
                    Pos2::new(center.x, center.y + 2.8),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - 2.5, center.y + 0.4),
                    Pos2::new(center.x, center.y + 3.0),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x + 2.5, center.y + 0.4),
                    Pos2::new(center.x, center.y + 3.0),
                ],
                s,
            );
        }
        SidebarIconKind::Documents => {
            let doc = Rect::from_center_size(center, Vec2::new(9.5, 11.5));
            painter.rect_stroke(doc, CornerRadius::same(1), s, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    Pos2::new(doc.left() + 2.2, center.y - 2.0),
                    Pos2::new(doc.right() - 2.2, center.y - 2.0),
                ],
                Stroke::new(1.1_f32, color),
            );
            painter.line_segment(
                [
                    Pos2::new(doc.left() + 2.2, center.y + 0.8),
                    Pos2::new(doc.right() - 2.2, center.y + 0.8),
                ],
                Stroke::new(1.1_f32, color),
            );
            painter.line_segment(
                [
                    Pos2::new(doc.left() + 2.2, center.y + 3.4),
                    Pos2::new(doc.right() - 4.0, center.y + 3.4),
                ],
                Stroke::new(1.1_f32, color),
            );
        }
        SidebarIconKind::Gear => {
            painter.circle_stroke(center, 3.4, s);
            painter.circle_filled(center, 1.2, color);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let p0 = Pos2::new(center.x + ang.cos() * 4.0, center.y + ang.sin() * 4.0);
                let p1 = Pos2::new(center.x + ang.cos() * 5.8, center.y + ang.sin() * 5.8);
                painter.line_segment([p0, p1], Stroke::new(1.4_f32, color));
            }
        }
        SidebarIconKind::Search => {
            let c = Pos2::new(center.x - 1.2, center.y - 1.2);
            painter.circle_stroke(c, 4.4, s);
            painter.line_segment(
                [
                    Pos2::new(c.x + 3.2, c.y + 3.2),
                    Pos2::new(center.x + 5.8, center.y + 5.8),
                ],
                Stroke::new(1.6_f32, color),
            );
        }
    }
}

/// Draw crisp macOS Finder toolbar icons.
pub fn draw_toolbar_icon(painter: &Painter, center: Pos2, kind: ToolbarIconKind, color: Color32) {
    let s = Stroke::new(1.45_f32, color);
    match kind {
        ToolbarIconKind::ChevronLeft => {
            painter.line_segment(
                [
                    Pos2::new(center.x + 2.2, center.y - 4.8),
                    Pos2::new(center.x - 2.6, center.y),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - 2.6, center.y),
                    Pos2::new(center.x + 2.2, center.y + 4.8),
                ],
                s,
            );
        }
        ToolbarIconKind::ChevronRight => {
            painter.line_segment(
                [
                    Pos2::new(center.x - 2.2, center.y - 4.8),
                    Pos2::new(center.x + 2.6, center.y),
                ],
                s,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x + 2.6, center.y),
                    Pos2::new(center.x - 2.2, center.y + 4.8),
                ],
                s,
            );
        }
        ToolbarIconKind::SmallChevronRight => {
            let ss = Stroke::new(1.15_f32, color);
            painter.line_segment(
                [
                    Pos2::new(center.x - 1.4, center.y - 3.0),
                    Pos2::new(center.x + 1.6, center.y),
                ],
                ss,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x + 1.6, center.y),
                    Pos2::new(center.x - 1.4, center.y + 3.0),
                ],
                ss,
            );
        }
        ToolbarIconKind::ViewIcons => {
            let sz = 4.4;
            let gap = 2.0;
            for r in 0..2 {
                for c in 0..2 {
                    let x = center.x - sz - gap * 0.5 + c as f32 * (sz + gap);
                    let y = center.y - sz - gap * 0.5 + r as f32 * (sz + gap);
                    let sq = Rect::from_min_size(Pos2::new(x, y), Vec2::splat(sz));
                    painter.rect_stroke(
                        sq,
                        CornerRadius::same(1),
                        Stroke::new(1.15_f32, color),
                        egui::StrokeKind::Middle,
                    );
                }
            }
        }
        ToolbarIconKind::ViewList => {
            for i in -1..=1 {
                let y = center.y + i as f32 * 3.8;
                painter.circle_filled(Pos2::new(center.x - 5.0, y), 1.0, color);
                painter.line_segment(
                    [Pos2::new(center.x - 2.3, y), Pos2::new(center.x + 5.5, y)],
                    Stroke::new(1.25_f32, color),
                );
            }
        }
        ToolbarIconKind::ViewColumns => {
            let box_r = Rect::from_center_size(center, Vec2::new(13.0, 10.5));
            painter.rect_stroke(
                box_r,
                CornerRadius::same(2),
                Stroke::new(1.2_f32, color),
                egui::StrokeKind::Middle,
            );
            painter.line_segment(
                [
                    Pos2::new(box_r.left() + 4.3, box_r.top()),
                    Pos2::new(box_r.left() + 4.3, box_r.bottom()),
                ],
                Stroke::new(1.05_f32, color),
            );
            painter.line_segment(
                [
                    Pos2::new(box_r.left() + 8.6, box_r.top()),
                    Pos2::new(box_r.left() + 8.6, box_r.bottom()),
                ],
                Stroke::new(1.05_f32, color),
            );
        }
        ToolbarIconKind::MoreDots => {
            for i in -1..=1 {
                painter.circle_filled(Pos2::new(center.x + i as f32 * 4.2, center.y), 1.3, color);
            }
        }
        ToolbarIconKind::Search => {
            draw_sidebar_icon(painter, center, SidebarIconKind::Search, color);
        }
    }
}
