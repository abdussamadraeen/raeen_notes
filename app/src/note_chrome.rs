use std::path::Path;

use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_LINEAR,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};

use crate::editor_state::{
    EditorPopupKind, HitRegion, LayoutMetrics, OverlayKind, PopoverKind, SlashOption, TabDoc,
    UiSnapshot, SLASH_OPTIONS,
};
use crate::icons::{draw_icon, IconKind};
use crate::ink_store::{PaperStyle, INK_PALETTE};
use crate::screen_painter::{pt, ScreenPainter};
use crate::theme::hex;

pub(crate) const ACTION_BAR_H: f32 = 50.0;

pub(crate) const ACTION_OVERFLOW_ITEMS: &[(IconKind, &str)] = &[
    (IconKind::Sparkle, "Smart Format (Alt+Shift+F)"),
    (IconKind::PaintBrush, "Format Painter (Alt+Shift+C)"),
    (IconKind::FileText, "New from Template…"),
    (IconKind::Link, "Backlinks… (Ctrl+Shift+B)"),
    (IconKind::Undo, "Version History… (Alt+H)"),
    (IconKind::TextColor, "Text Color…"),
    (IconKind::ClearFormat, "Clear Inline Formatting"),
    (IconKind::AlignLeft, "Align Left (Ctrl+L)"),
    (IconKind::AlignCenter, "Align Center (Ctrl+E)"),
    (IconKind::AlignRight, "Align Right (Ctrl+R)"),
    (IconKind::AlignJustify, "Justify (Ctrl+Shift+J)"),
    (IconKind::Bullet, "Bullet List"),
    (IconKind::NumberedList, "Numbered List"),
    (IconKind::Tasks, "Checklist Item"),
    (IconKind::Outdent, "Outdent (Shift+Tab)"),
    (IconKind::Indent, "Indent (Tab)"),
    (IconKind::Quote, "Quote Block"),
    (IconKind::Divider, "Horizontal Line"),
    (IconKind::Table, "Insert Table…"),
    (IconKind::Plus, "Insert Photo / Sketch / PDF…"),
    (IconKind::Palette, "Note Style & Line Spacing…"),
    (IconKind::Folder, "Move to Folder…"),
];

pub(crate) fn filter_slash_options(query: &str) -> Vec<(usize, &'static SlashOption)> {
    let q = query.trim().to_ascii_lowercase();
    SLASH_OPTIONS
        .iter()
        .enumerate()
        .filter(|(_, o)| {
            q.is_empty()
                || o.label.to_ascii_lowercase().contains(&q)
                || o.id.contains(&q)
                || o.hint.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

pub(crate) fn filter_wikilinks(ui: &UiSnapshot) -> Vec<(String, String)> {
    let q = ui.popup.query.trim().to_ascii_lowercase();
    ui.popup
        .links
        .iter()
        .filter(|(title, rel)| {
            q.is_empty()
                || title.to_ascii_lowercase().contains(&q)
                || rel.to_ascii_lowercase().contains(&q)
        })
        .take(8)
        .cloned()
        .collect()
}

fn slash_icon(id: &str) -> IconKind {
    match id {
        "h1" | "h2" => IconKind::Heading,
        "task" => IconKind::Tasks,
        "bullet" => IconKind::Bullet,
        "quote" => IconKind::Quote,
        "code" => IconKind::Code,
        "divider" => IconKind::Divider,
        "image" => IconKind::Image,
        "sketch" => IconKind::Sketch,
        "wikilink" => IconKind::Link,
        _ => IconKind::FileText,
    }
}

pub(crate) fn active_folder_label(tab: &TabDoc, vault_root: &Path) -> String {
    let Some(ref p) = tab.path else {
        return "Notes".to_owned();
    };
    let Ok(rel) = p.strip_prefix(vault_root) else {
        return "File".to_owned();
    };
    let s = rel.to_string_lossy().replace('\\', "/");
    match s.rsplit_once('/') {
        Some((dir, _)) if !dir.is_empty() => dir.rsplit('/').next().unwrap_or(dir).to_owned(),
        _ => "All Notes".to_owned(),
    }
}

#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn draw_spectrum_bar(
    painter: &ScreenPainter,
    dc: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    border: D2D1_COLOR_F,
) {
    painter.draw_spectrum_bitmap(dc, x, y, w, h);
    brush.SetColor(&border);
    dc.DrawRectangle(&D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }, brush, 1.0, None);
}

#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn draw_opacity_slider(
    painter: &ScreenPainter,
    dc: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    rect: [f32; 4],
    rgb: u32,
    opacity: f32,
    border: D2D1_COLOR_F,
    vertical: bool,
) {
    let [x, y, w, h] = rect;
    painter.fill_checkerboard_rect(dc, x, y, w, h);

    let c_low = hex(rgb, 0.15);
    let c_high = hex(rgb, 1.0);
    if vertical {
        painter.fill_linear_gradient_rect(
            dc,
            x,
            y,
            w,
            h,
            (x, y),
            (x, y + h),
            &[(0.0, c_high), (1.0, c_low)],
        );
        painter.stroke_rounded(dc, brush, x, y, w, h, 4.0, border, 1.0);
        let t = ((opacity.clamp(0.15, 1.0) - 0.15) / 0.85).clamp(0.0, 1.0);
        let ty = y + (1.0 - t) * h;
        painter.fill_rounded(dc, brush, x - 2.0, ty - 2.5, w + 4.0, 5.0, 2.5, hex(0xFFFFFF, 0.96));
        painter.stroke_rounded(dc, brush, x - 2.0, ty - 2.5, w + 4.0, 5.0, 2.5, hex(0x0F172A, 0.8), 1.0);
    } else {
        painter.fill_linear_gradient_rect(
            dc,
            x,
            y,
            w,
            h,
            (x, y),
            (x + w, y),
            &[(0.0, c_low), (1.0, c_high)],
        );
        painter.stroke_rounded(dc, brush, x, y, w, h, 4.0, border, 1.0);
        let t = ((opacity.clamp(0.15, 1.0) - 0.15) / 0.85).clamp(0.0, 1.0);
        let tx = x + 3.0 + t * (w - 6.0).max(1.0);
        painter.fill_rounded(dc, brush, tx - 2.5, y - 1.5, 5.0, h + 3.0, 2.5, hex(0xFFFFFF, 0.96));
        painter.stroke_rounded(dc, brush, tx - 2.5, y - 1.5, 5.0, h + 3.0, 2.5, hex(0x0F172A, 0.8), 1.0);
    }
}

#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn draw_hsv_color_plane(
    painter: &ScreenPainter,
    dc: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    sv_rect: [f32; 4],
    hue_rect: [f32; 4],
    hsv_h: f32,
    hsv_s: f32,
    hsv_v: f32,
    border: D2D1_COLOR_F,
) {
    let [sx, sy, sw, sh] = sv_rect;
    let pure_hue = hex(slate_core::hsv_to_rgb(hsv_h, 1.0, 1.0), 1.0);
    painter.fill_linear_gradient_rect(
        dc,
        sx,
        sy,
        sw,
        sh,
        (sx, sy),
        (sx + sw, sy),
        &[(0.0, hex(0xFFFFFF, 1.0)), (1.0, pure_hue)],
    );
    painter.fill_linear_gradient_rect(
        dc,
        sx,
        sy,
        sw,
        sh,
        (sx, sy),
        (sx, sy + sh),
        &[(0.0, hex(0x000000, 0.0)), (1.0, hex(0x000000, 1.0))],
    );
    painter.stroke_rounded(dc, brush, sx, sy, sw, sh, 4.0, border, 1.0);

    let [hx, hy, hw, hh] = hue_rect;
    painter.draw_hue_bitmap(dc, hx, hy, hw, hh);
    painter.stroke_rounded(dc, brush, hx, hy, hw, hh, 4.0, border, 1.0);

    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    let tx = sx + hsv_s.clamp(0.0, 1.0) * sw;
    let ty = sy + (1.0 - hsv_v.clamp(0.0, 1.0)) * sh;
    brush.SetColor(&hex(0x0F172A, 0.72));
    dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(tx, ty), radiusX: 6.2, radiusY: 6.2 }, brush, 2.2, None);
    brush.SetColor(&hex(0xFFFFFF, 0.98));
    dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(tx, ty), radiusX: 5.5, radiusY: 5.5 }, brush, 1.6, None);

    let hty = hy + (hsv_h.rem_euclid(360.0) / 360.0) * hh;
    painter.fill_rounded(dc, brush, hx - 2.0, hty - 2.5, hw + 4.0, 5.0, 2.5, hex(0xFFFFFF, 0.96));
    painter.stroke_rounded(dc, brush, hx - 2.0, hty - 2.5, hw + 4.0, 5.0, 2.5, hex(0x0F172A, 0.8), 1.0);
    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
}

#[inline]
pub(crate) fn hit_in(x: f32, y: f32, r: [f32; 4]) -> bool {
    x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SketchDockLayout {
    pub dy1: f32,
    pub dy2: f32,
    pub color_toggle: [f32; 4],
    pub recent_x0: f32,
    pub recent_count: usize,
    pub swatch_x0: f32,
    pub swatch_count: usize,
    pub spec_rect: [f32; 4],
    pub tool_x0: f32,
    pub tool_w: f32,
    pub tool_step: f32,
    pub size_slider: [f32; 4],
    pub opacity_slider: [f32; 4],
    pub snap_rect: [f32; 4],
    pub paper_rect: [f32; 4],
    pub undo_rect: [f32; 4],
    pub redo_rect: [f32; 4],
    pub del_sel_rect: Option<[f32; 4]>,
    pub clear_rect: [f32; 4],
    pub cancel_rect: [f32; 4],
    pub insert_rect: [f32; 4],
}

struct ActionBtn {
    rect: [f32; 4],
    region: HitRegion,
    label: &'static str,
    icon: Option<IconKind>,
}

fn layout_action_buttons(
    x0: f32,
    x1: f32,
    y: f32,
    folder_lbl: &str,
    voice_recording: bool,
) -> (Vec<ActionBtn>, [f32; 4], [f32; 4], [f32; 4], [f32; 4], [f32; 4], [f32; 4], [f32; 4]) {
    let mut btns = Vec::with_capacity(28);
    let by = y + 10.0;
    let bh = 30.0;

    let mut right_btns = Vec::with_capacity(4);
    let mut rx = x1 - 22.0;
    let src_w = 60.0;
    rx -= src_w;
    right_btns.push(ActionBtn {
        rect: [rx, by, src_w, bh],
        region: HitRegion::FmtSourceBtn,
        label: "Source",
        icon: Some(IconKind::Code),
    });
    rx -= 4.0;

    rx -= 26.0;
    right_btns.push(ActionBtn {
        rect: [rx, by, 26.0, bh],
        region: HitRegion::FmtLockBtn,
        label: "",
        icon: Some(IconKind::Lock),
    });
    rx -= 3.0;

    rx -= 26.0;
    right_btns.push(ActionBtn {
        rect: [rx, by, 26.0, bh],
        region: HitRegion::FmtPinBtn,
        label: "",
        icon: Some(IconKind::Pin),
    });
    rx -= 4.0;

    let fw = (folder_lbl.chars().count() as f32 * 6.8 + 40.0).clamp(68.0, 126.0);
    let mut folder_rect = [0.0; 4];
    if rx - fw > x0 + 170.0 {
        rx -= fw;
        folder_rect = [rx, by, fw, bh];
        right_btns.push(ActionBtn {
            rect: folder_rect,
            region: HitRegion::FmtFolderBtn,
            label: "",
            icon: Some(IconKind::Folder),
        });
    }

    let mut lx = x0 + 22.0;
    let limit = rx - 14.0;
    let mut text_style_rect = [0.0; 4];
    let mut text_color_rect = [0.0; 4];
    let mut table_rect = [0.0; 4];
    let mut insert_rect = [0.0; 4];
    let mut style_rect = [0.0; 4];
    let mut overflow_rect = [0.0; 4];
    let mut dropped_any = folder_rect[2] <= 0.0;

    // Undo / Redo first (Word / Google Docs / Samsung Notes standard)
    for (ico, reg, extra) in [
        (IconKind::Undo, HitRegion::FmtUndo, 1.0f32),
        (IconKind::Redo, HitRegion::FmtRedo, 6.0f32),
    ] {
        let bw = 22.0;
        if lx + bw <= limit {
            btns.push(ActionBtn {
                rect: [lx, by, bw, bh],
                region: reg,
                label: "",
                icon: Some(ico),
            });
            lx += bw + extra;
        } else {
            dropped_any = true;
        }
    }

    let ts_w = 68.0;
    if lx + ts_w <= limit {
        text_style_rect = [lx, by, ts_w, bh];
        btns.push(ActionBtn {
            rect: text_style_rect,
            region: HitRegion::FmtTextStyleBtn,
            label: "",
            icon: Some(IconKind::Heading),
        });
        lx += ts_w + 5.0;
    } else {
        dropped_any = true;
    }

    let fmt_items: [(&str, Option<IconKind>, f32, HitRegion); 21] = [
        ("", Some(IconKind::Bold), 22.0, HitRegion::FmtBold),
        ("", Some(IconKind::Italic), 22.0, HitRegion::FmtItalic),
        ("", Some(IconKind::Underline), 22.0, HitRegion::FmtUnderline),
        ("", Some(IconKind::Strikethrough), 22.0, HitRegion::FmtStrike),
        ("", Some(IconKind::Highlighter), 23.0, HitRegion::FmtHighlight),
        ("", Some(IconKind::TextColor), 23.0, HitRegion::FmtTextColor),
        ("", Some(IconKind::ClearFormat), 22.0, HitRegion::FmtClearFormat),
        ("", Some(IconKind::PaintBrush), 22.0, HitRegion::FmtFormatPainter),
        ("", Some(IconKind::AlignLeft), 21.0, HitRegion::FmtAlignLeft),
        ("", Some(IconKind::AlignCenter), 21.0, HitRegion::FmtAlignCenter),
        ("", Some(IconKind::AlignRight), 21.0, HitRegion::FmtAlignRight),
        ("", Some(IconKind::AlignJustify), 21.0, HitRegion::FmtAlignJustify),
        ("", Some(IconKind::Bullet), 22.0, HitRegion::FmtBullet),
        ("", Some(IconKind::NumberedList), 22.0, HitRegion::FmtNumbered),
        ("", Some(IconKind::Tasks), 22.0, HitRegion::FmtChecklist),
        ("", Some(IconKind::Outdent), 21.0, HitRegion::FmtOutdent),
        ("", Some(IconKind::Indent), 21.0, HitRegion::FmtIndent),
        ("", Some(IconKind::Quote), 22.0, HitRegion::FmtQuote),
        ("", Some(IconKind::Table), 22.0, HitRegion::FmtTable),
        ("", Some(IconKind::Divider), 21.0, HitRegion::FmtDivider),
        ("", Some(IconKind::Sparkle), 22.0, HitRegion::FmtSmartFormat),
    ];
    for (lbl, ico, bw, reg) in fmt_items {
        if lx + bw > limit {
            dropped_any = true;
            break;
        }
        let r = [lx, by, bw, bh];
        if reg == HitRegion::FmtTable {
            table_rect = r;
        } else if reg == HitRegion::FmtTextColor {
            text_color_rect = r;
        }
        btns.push(ActionBtn {
            rect: r,
            region: reg,
            label: lbl,
            icon: ico,
        });
        let extra_gap = if matches!(reg, HitRegion::FmtFormatPainter | HitRegion::FmtAlignJustify | HitRegion::FmtSmartFormat) { 6.0 } else { 1.5 };
        lx += bw + extra_gap;
    }

    lx += 3.0;
    let ins_lbl = if voice_recording { "Stop Rec" } else { "Insert" };
    let ins_w = if voice_recording { 84.0 } else { 58.0 };
    if lx + ins_w <= limit {
        insert_rect = [lx, by, ins_w, bh];
        btns.push(ActionBtn {
            rect: insert_rect,
            region: HitRegion::FmtInsertBtn,
            label: ins_lbl,
            icon: Some(if voice_recording { IconKind::Stop } else { IconKind::Plus }),
        });
        lx += ins_w + 3.0;
    } else {
        dropped_any = true;
    }
    let sty_w = 56.0;
    if lx + sty_w <= limit {
        style_rect = [lx, by, sty_w, bh];
        btns.push(ActionBtn {
            rect: style_rect,
            region: HitRegion::FmtNoteStyle,
            label: "Style",
            icon: Some(IconKind::Palette),
        });
        lx += sty_w + 3.0;
    } else {
        dropped_any = true;
    }

    if dropped_any {
        let ow = 26.0;
        while let Some(b) = btns.last() {
            if b.rect[0] + b.rect[2] + ow + 2.0 > limit && !matches!(b.region, HitRegion::FmtTextStyleBtn | HitRegion::FmtUndo) {
                let popped = btns.pop().unwrap();
                match popped.region {
                    HitRegion::FmtTable => table_rect = [0.0; 4],
                    HitRegion::FmtTextColor => text_color_rect = [0.0; 4],
                    HitRegion::FmtInsertBtn => insert_rect = [0.0; 4],
                    HitRegion::FmtNoteStyle => style_rect = [0.0; 4],
                    HitRegion::FmtTextStyleBtn => text_style_rect = [0.0; 4],
                    _ => {}
                }
                lx = popped.rect[0];
            } else {
                break;
            }
        }
        let ox = lx.min((limit - ow).max(x0 + 20.0));
        if ox + ow <= rx - 8.0 {
            overflow_rect = [ox, by, ow, bh];
            btns.push(ActionBtn {
                rect: overflow_rect,
                region: HitRegion::ActionOverflowBtn,
                label: "",
                icon: Some(IconKind::MoreDots),
            });
        }
    }

    btns.extend(right_btns);
    (btns, text_style_rect, text_color_rect, folder_rect, table_rect, insert_rect, style_rect, overflow_rect)
}

/// Shared anchor geometry for `TextStyleMenu`, `TextColorMenu`, `MoveFolder`, `TablePicker`, `InsertMenu`, `NoteStyle`, and `ActionOverflow` popovers.
pub(crate) fn layout_action_bar_anchors(
    x0: f32,
    x1: f32,
    y: f32,
    folder_lbl: &str,
    voice_recording: bool,
) -> ([f32; 4], [f32; 4], [f32; 4], [f32; 4], [f32; 4], [f32; 4], [f32; 4]) {
    let (_, ts, tc, f, t, ins, sty, ov) = layout_action_buttons(x0, x1, y, folder_lbl, voice_recording);
    (ts, tc, f, t, ins, sty, ov)
}

#[derive(Default)]
struct LineActiveFlags {
    style_idx: u8,
    align: slate_core::TextAlign,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    highlight: bool,
    text_color: Option<String>,
    bullet: bool,
    numbered: bool,
    task: bool,
    quote: bool,
    sticky: bool,
}

fn current_line_active_flags(tab: &TabDoc) -> LineActiveFlags {
    let mut f = LineActiveFlags { style_idx: 6, ..Default::default() };
    if tab.view_source || tab.pdf.is_some() {
        return f;
    }
    let (l, col_b) = tab.engine.byte_to_line_col(tab.cursor);
    let lt = tab.engine.line_text(l);
    let (vis_lt, align) = slate_core::split_align_comment(&lt);
    f.align = align;
    let tr = vis_lt.trim_start();
    if let Some((alt_raw, _)) = slate_core::parse_media_embed(tr.trim()) {
        f.align = match slate_core::parse_media_attrs(alt_raw).align {
            slate_core::MediaAlign::Center => slate_core::TextAlign::Center,
            slate_core::MediaAlign::Right => slate_core::TextAlign::Right,
            slate_core::MediaAlign::Left => slate_core::TextAlign::Left,
        };
    } else if tr.starts_with('|') && tr.matches('|').count() >= 2 && !crate::media_store::is_table_separator(tr) {
        let mut t0 = l;
        while t0 > 0 && tab.engine.line_text(t0 - 1).trim_start().starts_with('|') {
            t0 -= 1;
        }
        if t0 + 1 < tab.engine.line_count() {
            let sep = tab.engine.line_text(t0 + 1);
            if crate::media_store::is_table_separator(&sep) {
                let pipes: Vec<usize> = lt.match_indices('|').map(|(i, _)| i).collect();
                let ci = pipes.windows(2).position(|w| col_b <= w[1]).unwrap_or(0);
                if let Some(&ca) = slate_core::table_col_alignments(&sep).get(ci) {
                    f.align = ca;
                }
            }
        }
    }
    if tr.starts_with("# ") {
        f.style_idx = 0;
    } else if tr.starts_with("### ") {
        f.style_idx = 1;
    } else if tr.starts_with("## ") {
        f.style_idx = 2;
    } else if tr.starts_with("#### ") {
        f.style_idx = 3;
    } else if tr.starts_with("##### ") {
        f.style_idx = 4;
    } else if tr.starts_with("###### ") {
        f.style_idx = 5;
    } else if tr.starts_with("- [ ] ") || tr.starts_with("- [x] ") || tr.starts_with("- [X] ") {
        f.task = true;
    } else if tr.starts_with("- ") || tr.starts_with("* ") {
        f.bullet = true;
    } else if slate_core::parse_numbered_prefix(tr).is_some() {
        f.numbered = true;
    } else if tr.starts_with("> [!STICKY] ") {
        f.sticky = true;
    } else if tr.starts_with("> ") {
        f.quote = true;
    }
    let (b, i, hi) = slate_core::inline_styles_at_cursor(&lt, col_b);
    let (ul, st, col) = slate_core::inline_extra_styles_at_cursor(&lt, col_b);
    f.bold = b;
    f.italic = i;
    f.highlight = hi;
    f.underline = ul;
    f.strike = st;
    f.text_color = col;
    f
}

pub(crate) fn chrome_tooltip(reg: HitRegion) -> Option<&'static str> {
    Some(match reg {
        HitRegion::VaultToggleBtn => "Folders (Ctrl+\\)",
        HitRegion::TitleCommandPill => "Search Commands & Notes (Ctrl+P)",
        HitRegion::VertTabsMenuBtn => "Tab actions & recently closed",
        HitRegion::VertTabsPin => "Pin / Unpin Vertical Tabs",
        HitRegion::TabScrollLeft => "Previous Tabs",
        HitRegion::TabScrollRight => "Next Tabs",
        HitRegion::TitleSplitBtn => "Split View (Ctrl+Alt+S)",
        HitRegion::FmtUndo => "Undo (Ctrl+Z)",
        HitRegion::FmtRedo => "Redo (Ctrl+Y)",
        HitRegion::FmtTextStyleBtn => "Text Style (Title / Heading / Body)",
        HitRegion::FmtBold => "Bold (Ctrl+B)",
        HitRegion::FmtItalic => "Italic (Ctrl+I)",
        HitRegion::FmtUnderline => "Underline (Ctrl+U)",
        HitRegion::FmtStrike => "Strikethrough (Ctrl+Shift+X)",
        HitRegion::FmtHighlight => "Highlight (Ctrl+Shift+H)",
        HitRegion::FmtTextColor => "Text Color",
        HitRegion::FmtClearFormat => "Clear Formatting",
        HitRegion::FmtFormatPainter => "Format Painter (Alt+Shift+C)",
        HitRegion::FmtAlignLeft => "Align Left (Ctrl+L)",
        HitRegion::FmtAlignCenter => "Align Center (Ctrl+E)",
        HitRegion::FmtAlignRight => "Align Right (Ctrl+R)",
        HitRegion::FmtAlignJustify => "Justify Paragraph (Ctrl+Shift+J)",
        HitRegion::FmtBullet => "Bullet List",
        HitRegion::FmtNumbered => "Numbered List",
        HitRegion::FmtChecklist => "Checklist",
        HitRegion::FmtOutdent => "Outdent (Shift+Tab)",
        HitRegion::FmtIndent => "Indent (Tab)",
        HitRegion::FmtQuote => "Quote Block",
        HitRegion::FmtTable => "Insert Table…",
        HitRegion::FmtDivider => "Horizontal Line",
        HitRegion::FmtSmartFormat => "Smart Format Note (Alt+Shift+F)",
        HitRegion::VaultDailyNote => "Today's Daily Note (Ctrl+Alt+T)",
        HitRegion::VaultSearchScopeToggle => "Toggle Search Scope (This Folder / All Notes)",
        HitRegion::FmtInsertBtn => "Insert (PDF, Photo, Voice, Sketch, Sticky)",
        HitRegion::ActionOverflowBtn => "More Formatting & Actions",
        HitRegion::FmtNoteStyle => "Note Style (Templates & Colors)",
        HitRegion::SplitPaneClose => "Close Split View",
        HitRegion::ModalCancel => "Cancel (Esc)",
        HitRegion::LightboxCropToggle => "Crop Image",
        HitRegion::LightboxCropApply => "Apply Crop to Image",
        HitRegion::LightboxCropReset => "Reset Crop Box",
        HitRegion::FmtPinBtn => "Pin Note",
        HitRegion::FmtLockBtn => "Lock / Unlock",
        HitRegion::FmtFolderBtn => "Move to Folder",
        HitRegion::FmtSourceBtn => "Clean / Source (Ctrl+Alt+M)",
        HitRegion::TitleShareBtn => "Share / Export",
        HitRegion::TitleThemeBtn => "Switch Theme",
        HitRegion::VaultGalleryToggle => "Toggle List / Gallery Grid",
        HitRegion::FindCase => "Match Case (Alt+C)",
        HitRegion::FindWord => "Whole Word (Alt+W)",
        HitRegion::FindRegex => "Regular Expression (Alt+R)",
        HitRegion::FindPreserveCase => "Preserve Case (Alt+P)",
        HitRegion::FindPrev => "Previous Match (Shift+Enter)",
        HitRegion::FindNext => "Next Match (Enter)",
        HitRegion::FindClose => "Close Find (Esc)",
        HitRegion::StickyHeading(_) => "Jump to Section Heading",
        HitRegion::GutterFold(_) => "Fold / Unfold Section (Ctrl+Shift+[)",
        HitRegion::PdfTool(0) => "Hand Pan Tool",
        HitRegion::PdfTool(1) => "Pen Annotation",
        HitRegion::PdfTool(2) => "Highlighter Marker",
        HitRegion::PdfTool(3) => "Rectangle Highlight",
        HitRegion::PdfTool(4) => "Text Box Annotation",
        HitRegion::PdfTool(5) => "Erase Annotations",
        HitRegion::PdfSizeSlider => "Brush Thickness Slider",
        HitRegion::PdfCustomColor => "HSV Color & Opacity Studio",
        HitRegion::PdfShapeToggle => "Auto-Snap Shapes",
        HitRegion::PdfUndo => "Undo Page Annotation",
        HitRegion::PdfRedo => "Redo Page Annotation",
        HitRegion::PdfClearPage => "Clear Page Annotations",
        HitRegion::PdfPrevPage => "Previous Page",
        HitRegion::PdfNextPage => "Next Page",
        HitRegion::PdfZoomOut => "Zoom Out",
        HitRegion::PdfZoomIn => "Zoom In",
        HitRegion::PdfOcrPage => "Extract Text (OCR)",
        HitRegion::PdfSaveAnnotated => "Save PDF with Annotations",
        HitRegion::PdfRotatePage => "Rotate Page 90° Clockwise",
        HitRegion::PdfThumbToggle => "Toggle Page Thumbnails",
        HitRegion::PdfThumbPage(_) => "Jump to Page",
        HitRegion::PdfSearchToggle => "Find Text in PDF (Ctrl+F)",
        HitRegion::PdfSearchInput => "PDF Search Query",
        HitRegion::PdfSearchPrev => "Previous Search Match",
        HitRegion::PdfSearchNext => "Next Search Match",
        HitRegion::PdfSearchClose => "Close PDF Search",
        HitRegion::VaultInkTool(0) => "Monoline Pen",
        HitRegion::VaultInkTool(1) => "Fountain Calligraphy",
        HitRegion::VaultInkTool(2) => "Graphite Pencil",
        HitRegion::VaultInkTool(3) => "Watercolor Brush",
        HitRegion::VaultInkTool(4) => "Highlighter",
        HitRegion::VaultInkTool(5) => "Stroke Eraser (Splits Segments)",
        HitRegion::VaultInkTool(6) => "Lasso Select & Move",
        HitRegion::VaultInkSizeSlider => "Continuous Brush Size",
        HitRegion::VaultInkOpacitySlider => "Stroke Opacity",
        HitRegion::VaultInkColorToggle => "Open HSV Color Square",
        HitRegion::VaultInkSelectionDelete => "Delete Selected Strokes (Del)",
        HitRegion::VaultInkSpectrum => "Click or drag to pick any color",
        _ => return None,
    })
}

#[allow(unsafe_op_in_unsafe_fn)]
impl ScreenPainter {
    pub(crate) unsafe fn draw_action_bar(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        tab: &TabDoc,
        ui: &UiSnapshot,
        vault_root: &Path,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let x0 = metrics.vault_w;
        let x1 = metrics.primary.x + metrics.primary.w;
        let y = metrics.editor_top;
        let h = metrics.action_bar_h;
        if h <= 1.0 || x1 <= x0 + 160.0 {
            return;
        }

        // Sculpted floating Atelier glass pill dock (transparent outside so the studio desk breathes!)
        let dock_x = x0 + 14.0;
        let dock_y = y + 5.0;
        let dock_w = (x1 - x0 - 28.0).max(120.0);
        let dock_h = (h - 10.0).max(34.0);
        let dock_bg = D2D1_COLOR_F {
            a: if theme.kind.is_dark() { 0.88 } else { 0.92 },
            ..crate::screen_painter::color_mix(
                theme.surface_bg,
                theme.sheet_bg,
                if theme.kind.is_dark() { 0.30 } else { 0.55 },
            )
        };
        let dock_hi = crate::screen_painter::color_mix(
            dock_bg,
            hex(0xFFFFFF, 1.0),
            if theme.kind.is_dark() { 0.05 } else { 0.45 },
        );
        self.fill_soft_shadow_rounded(dc, brush, dock_x, dock_y + 1.0, dock_w, dock_h, 14.0, 6.0);
        self.fill_linear_gradient_rounded(
            dc,
            dock_x,
            dock_y,
            dock_w,
            dock_h,
            14.0,
            (dock_x, dock_y),
            (dock_x, dock_y + dock_h),
            &[(0.0, dock_hi), (1.0, dock_bg)],
        );
        self.stroke_rounded(
            dc,
            brush,
            dock_x,
            dock_y,
            dock_w,
            dock_h,
            14.0,
            theme.border_subtle,
            1.0,
        );
        self.draw_top_glass_rim(dc, brush, dock_x, dock_y, dock_w, 14.0);

        let Some(ref ui_small) = self.ui_small_fmt else { return };
        let Some(ref ui_bold) = self.ui_bold_fmt else { return };
        let folder_lbl = active_folder_label(tab, vault_root);
        let meta = ui.vault.active_note_meta.as_ref();
        let pinned = meta.map(|m| m.pinned).unwrap_or(false);
        let encrypted = meta.map(|m| m.encrypted).unwrap_or(false);

        let active_flags = current_line_active_flags(tab);
        let can_undo = tab.history.current().parent.is_some();
        let can_redo = !tab.history.current().children.is_empty();
        let (btns, _, _, _, _, _, _, _) = layout_action_buttons(x0, x1, y, &folder_lbl, ui.vault.voice_recording);
        // Subtle translucent well behind right utility cluster (Folder / Pin / Lock / Source)
        let right_min_x = btns
            .iter()
            .filter(|b| matches!(b.region, HitRegion::FmtFolderBtn | HitRegion::FmtPinBtn | HitRegion::FmtLockBtn | HitRegion::FmtSourceBtn))
            .map(|b| b.rect[0])
            .fold(f32::MAX, f32::min);
        if right_min_x < x1 - 24.0 && right_min_x > x0 + 60.0 {
            self.fill_rect(dc, brush, right_min_x - 8.0, dock_y + 9.0, 1.0, dock_h - 18.0, theme.border_subtle);
        }
        for b in btns {
            let [bx, by, bw, bh] = b.rect;
            let is_hovered = ui.hover_region == b.region;
            match b.region {
                HitRegion::FmtTextStyleBtn => {
                    let labels = ["Title", "Subtitle", "Heading", "Subhead", "Section", "Subsec", "Body"];
                    let lbl = labels.get(active_flags.style_idx as usize).copied().unwrap_or("Body");
                    let active = ui.popover == PopoverKind::TextStyleMenu || active_flags.style_idx < 6;
                    if active {
                        self.fill_rounded(dc, brush, bx, by, bw, bh, 7.0, theme.accent_soft);
                    } else if is_hovered {
                        self.fill_rounded(dc, brush, bx, by, bw, bh, 7.0, theme.surface_hover);
                    }
                    self.draw_ui_text(dc, brush, ui_small, lbl, bx + 9.0, by, bx + bw - 18.0, by + bh, if active { theme.accent } else { theme.text_secondary }, DWRITE_TEXT_ALIGNMENT_LEADING);
                    draw_icon(dc, brush, rs, IconKind::ChevronDown, bx + bw - 11.0, by + bh * 0.5 + 0.5, 9.5, theme.text_muted, 1.3);
                }
                HitRegion::FmtPinBtn => {
                    if pinned {
                        self.fill_rounded(dc, brush, bx, by, bw, bh, 6.0, theme.accent_soft);
                    } else if is_hovered {
                        self.fill_rounded(dc, brush, bx, by, bw, bh, 6.0, theme.surface_hover);
                    }
                    draw_icon(
                        dc,
                        brush,
                        rs,
                        if pinned { IconKind::PinFilled } else { IconKind::Pin },
                        bx + bw * 0.5,
                        by + bh * 0.5,
                        13.5,
                        if pinned { theme.warn } else { theme.text_secondary },
                        1.3,
                    );
                }
                HitRegion::FmtLockBtn => {
                    if encrypted {
                        self.fill_rounded(dc, brush, bx, by, bw, bh, 6.0, theme.accent_soft);
                    } else if is_hovered {
                        self.fill_rounded(dc, brush, bx, by, bw, bh, 6.0, theme.surface_hover);
                    }
                    draw_icon(
                        dc,
                        brush,
                        rs,
                        if encrypted { IconKind::Lock } else { IconKind::Unlock },
                        bx + bw * 0.5,
                        by + bh * 0.5,
                        13.5,
                        if encrypted { theme.accent } else { theme.text_secondary },
                        1.3,
                    );
                }
                HitRegion::FmtInsertBtn => {
                    let open = ui.popover == PopoverKind::InsertMenu;
                    let bg = if ui.vault.voice_recording {
                        D2D1_COLOR_F { a: 0.16, ..theme.danger }
                    } else if open {
                        theme.accent_soft
                    } else if is_hovered {
                        theme.surface_hover
                    } else {
                        theme.input_bg
                    };
                    let fg = if ui.vault.voice_recording {
                        theme.danger
                    } else if open {
                        theme.accent
                    } else {
                        theme.text_secondary
                    };
                    let rec_txt;
                    let lbl_draw = if ui.vault.voice_recording {
                        rec_txt = format!("Rec {}:{:02}", ui.vault.voice_secs / 60, ui.vault.voice_secs % 60);
                        rec_txt.as_str()
                    } else {
                        b.label
                    };
                    self.fill_rounded(dc, brush, bx, by, bw, bh, 6.0, bg);
                    draw_icon(dc, brush, rs, if ui.vault.voice_recording { IconKind::Stop } else { IconKind::Plus }, bx + 11.0, by + bh * 0.5, 11.5, fg, 1.5);
                    self.draw_ui_text(dc, brush, ui_small, lbl_draw, bx + 18.0, by, bx + bw - 14.0, by + bh, fg, DWRITE_TEXT_ALIGNMENT_CENTER);
                    draw_icon(dc, brush, rs, IconKind::ChevronDown, bx + bw - 9.0, by + bh * 0.5 + 0.5, 9.0, theme.text_muted, 1.3);
                }
                HitRegion::FmtNoteStyle => {
                    let open = ui.popover == PopoverKind::NoteStyle;
                    let active = open || ui.page_style != "blank" || ui.sheet_tint != "default";
                    let bg = if active {
                        theme.accent_soft
                    } else if is_hovered {
                        theme.surface_hover
                    } else {
                        theme.input_bg
                    };
                    let fg = if active { theme.accent } else { theme.text_secondary };
                    self.fill_rounded(dc, brush, bx, by, bw, bh, 6.0, bg);
                    draw_icon(dc, brush, rs, IconKind::Palette, bx + 11.0, by + bh * 0.5, 11.5, fg, 1.4);
                    self.draw_ui_text(dc, brush, ui_small, "Style", bx + 17.0, by, bx + bw - 12.0, by + bh, fg, DWRITE_TEXT_ALIGNMENT_CENTER);
                    draw_icon(dc, brush, rs, IconKind::ChevronDown, bx + bw - 8.0, by + bh * 0.5 + 0.5, 9.0, theme.text_muted, 1.3);
                }
                HitRegion::FmtSourceBtn => {
                    let active = tab.view_source;
                    self.fill_rounded(
                        dc,
                        brush,
                        bx,
                        by,
                        bw,
                        bh,
                        6.0,
                        if active { theme.accent_soft } else if is_hovered { theme.surface_hover } else { theme.input_bg },
                    );
                    draw_icon(
                        dc,
                        brush,
                        rs,
                        IconKind::Code,
                        bx + 12.0,
                        by + bh * 0.5,
                        12.5,
                        if active { theme.accent } else { theme.text_secondary },
                        1.3,
                    );
                    self.draw_ui_text(
                        dc,
                        brush,
                        ui_small,
                        if active { "Clean" } else { "Source" },
                        bx + 21.0,
                        by,
                        bx + bw - 4.0,
                        by + bh,
                        if active { theme.accent } else { theme.text_secondary },
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    );
                }
                HitRegion::FmtFolderBtn => {
                    let open = ui.popover == PopoverKind::MoveFolder;
                    self.fill_rounded(
                        dc,
                        brush,
                        bx,
                        by,
                        bw,
                        bh,
                        6.0,
                        if open { theme.accent_soft } else if is_hovered { theme.surface_hover } else { theme.input_bg },
                    );
                    draw_icon(
                        dc,
                        brush,
                        rs,
                        IconKind::Folder,
                        bx + 13.0,
                        by + bh * 0.5,
                        13.0,
                        theme.text_secondary,
                        1.25,
                    );
                    self.draw_ui_text(
                        dc,
                        brush,
                        ui_small,
                        &folder_lbl,
                        bx + 23.0,
                        by,
                        bx + bw - 16.0,
                        by + bh,
                        theme.text_secondary,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    );
                    draw_icon(
                        dc,
                        brush,
                        rs,
                        IconKind::ChevronDown,
                        bx + bw - 10.0,
                        by + bh * 0.5 + 0.5,
                        10.0,
                        theme.text_muted,
                        1.3,
                    );
                }
                _ => {
                    let is_active = match b.region {
                        HitRegion::FmtBold => active_flags.bold || ui.pending_bold,
                        HitRegion::FmtItalic => active_flags.italic || ui.pending_italic,
                        HitRegion::FmtUnderline => active_flags.underline || ui.pending_underline,
                        HitRegion::FmtStrike => active_flags.strike || ui.pending_strike,
                        HitRegion::FmtHighlight => active_flags.highlight || ui.pending_highlight,
                        HitRegion::FmtTextColor => {
                            active_flags.text_color.is_some()
                                || ui.pending_text_color.is_some()
                                || ui.popover == PopoverKind::TextColorMenu
                        }
                        HitRegion::FmtFormatPainter => ui.format_painter.is_some(),
                        HitRegion::FmtAlignLeft => active_flags.align == slate_core::TextAlign::Left,
                        HitRegion::FmtAlignCenter => active_flags.align == slate_core::TextAlign::Center,
                        HitRegion::FmtAlignRight => active_flags.align == slate_core::TextAlign::Right,
                        HitRegion::FmtAlignJustify => active_flags.align == slate_core::TextAlign::Justify,
                        HitRegion::FmtBullet => active_flags.bullet,
                        HitRegion::FmtNumbered => active_flags.numbered,
                        HitRegion::FmtChecklist => active_flags.task,
                        HitRegion::FmtQuote => active_flags.quote,
                        HitRegion::FmtTable => ui.popover == PopoverKind::TablePicker,
                        HitRegion::FmtNoteStyle => ui.page_style != "blank" || ui.popover == PopoverKind::NoteStyle,
                        HitRegion::ActionOverflowBtn => ui.popover == PopoverKind::ActionOverflow,
                        _ => false,
                    };
                    let disabled = (b.region == HitRegion::FmtUndo && !can_undo)
                        || (b.region == HitRegion::FmtRedo && !can_redo);
                    if is_active {
                        self.fill_rounded(dc, brush, bx, by, bw, bh, 7.0, theme.accent_soft);
                        self.stroke_rounded(
                            dc,
                            brush,
                            bx,
                            by,
                            bw,
                            bh,
                            7.0,
                            D2D1_COLOR_F { a: 0.28, ..theme.accent },
                            0.9,
                        );
                    } else if is_hovered && !disabled {
                        self.fill_rounded(dc, brush, bx, by, bw, bh, 7.0, theme.surface_hover);
                    }
                    let fg = if disabled {
                        crate::screen_painter::with_alpha(theme.text_muted, 0.42)
                    } else if is_active {
                        theme.accent
                    } else {
                        theme.text_secondary
                    };
                    if b.region == HitRegion::FmtHighlight {
                        draw_icon(dc, brush, rs, IconKind::Highlighter, bx + bw * 0.5, by + bh * 0.5 - 1.5, 13.0, fg, 1.35);
                        self.fill_rounded(dc, brush, bx + 5.0, by + bh - 5.5, bw - 10.0, 2.5, 1.2, hex(0xF59E0B, if is_active { 1.0 } else { 0.72 }));
                    } else if b.region == HitRegion::FmtTextColor {
                        let bar_hex = active_flags
                            .text_color
                            .as_deref()
                            .or(ui.pending_text_color.as_deref())
                            .and_then(crate::screen_painter::parse_hex_color)
                            .unwrap_or(theme.accent);
                        draw_icon(dc, brush, rs, IconKind::TextColor, bx + bw * 0.5, by + bh * 0.5 - 1.5, 13.0, fg, 1.35);
                        self.fill_rounded(dc, brush, bx + 5.0, by + bh - 5.5, bw - 10.0, 2.8, 1.2, bar_hex);
                    } else if let Some(ico) = b.icon {
                        draw_icon(dc, brush, rs, ico, bx + bw * 0.5, by + bh * 0.5, 13.5, fg, 1.35);
                    } else if !b.label.is_empty() {
                        let fmt = if matches!(b.region, HitRegion::FmtNoteStyle) { ui_small } else { ui_bold };
                        self.draw_ui_text(dc, brush, fmt, b.label, bx, by, bx + bw, by + bh, fg, DWRITE_TEXT_ALIGNMENT_CENTER);
                    }
                }
            }
            if matches!(b.region, HitRegion::FmtRedo | HitRegion::FmtFormatPainter | HitRegion::FmtAlignJustify | HitRegion::FmtSmartFormat) {
                self.fill_rect(dc, brush, bx + bw + 3.5, by + 6.0, 1.0, bh - 12.0, theme.border_subtle);
            }
        }
    }

    pub(crate) fn hit_test_action_bar(
        &self,
        x: f32,
        y: f32,
        tab: &TabDoc,
        ui: &UiSnapshot,
        vault_root: &Path,
    ) -> Option<HitRegion> {
        let m = self.last_metrics;
        if m.action_bar_h <= 1.0 || y < m.editor_top || y >= m.editor_top + m.action_bar_h {
            return None;
        }
        let x0 = m.vault_w;
        let x1 = m.primary.x + m.primary.w;
        if x1 <= x0 + 160.0 || x < x0 || x > x1 {
            return None;
        }
        let folder_lbl = active_folder_label(tab, vault_root);
        let (btns, _, _, _, _, _, _, _) = layout_action_buttons(x0, x1, m.editor_top, &folder_lbl, ui.vault.voice_recording);
        for b in btns {
            let [bx, by, bw, bh] = b.rect;
            if x >= bx && x <= bx + bw && y >= by && y <= by + bh {
                return Some(b.region);
            }
        }
        Some(HitRegion::OverlayBody)
    }

    pub(crate) unsafe fn draw_locked_note_screen(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        x0: f32,
        y0: f32,
        w: f32,
        h: f32,
    ) {
        let theme = self.theme;
        self.fill_rect(dc, brush, x0, y0, w, h, theme.sheet_bg);
        let Some(ref ui_title) = self.ui_h2_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };
        let Some(ref ui_bold) = self.ui_bold_fmt else { return };

        let cx = x0 + w * 0.5;
        let cy = y0 + h * 0.44;
        self.fill_rounded(dc, brush, cx - 24.0, cy - 66.0, 48.0, 48.0, 24.0, theme.accent_soft);
        draw_icon(dc, brush, rs, IconKind::Lock, cx, cy - 42.0, 22.0, theme.accent, 1.5);
        self.draw_ui_text(dc, brush, ui_title, "Locked Note", x0 + 24.0, cy - 10.0, x0 + w - 24.0, cy + 20.0, theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);
        self.draw_ui_text(dc, brush, ui_small, "Enter your password to view and edit this note.", x0 + 24.0, cy + 22.0, x0 + w - 24.0, cy + 44.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
        self.fill_rounded(dc, brush, cx - 68.0, cy + 56.0, 136.0, 34.0, 17.0, theme.accent);
        self.draw_ui_text(dc, brush, ui_bold, "Unlock Note", cx - 68.0, cy + 56.0, cx + 68.0, cy + 90.0, hex(0xFFFFFF, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
    }

    pub(crate) unsafe fn draw_popover(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        ui: &UiSnapshot,
        pdf: Option<&crate::pdf_viewer::PdfTabState>,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let Some(ref ui_small) = self.ui_small_fmt else { return };
        let Some(ref ui_bold) = self.ui_bold_fmt else { return };
        let ui_micro = self.ui_micro_fmt.as_ref().unwrap_or(ui_small);

        match ui.popover {
            PopoverKind::None => {}
            PopoverKind::ShareMenu => {
                let pw = 236.0;
                let row_h = 32.0;
                let ph = 8.0 * row_h + 12.0;
                let sx = metrics.share_btn[0] + metrics.share_btn[2] - pw;
                let px = sx.clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.share_btn[1] + metrics.share_btn[3] + 6.0;

                self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 10.0, 8.0);
                self.fill_elevated_surface(dc, brush, px, py, pw, ph, 10.0, theme.overlay_bg, theme.overlay_border);
                self.draw_top_glass_rim(dc, brush, px, py, pw, 10.0);

                let rows = [
                    (HitRegion::SharePrint, IconKind::FilePdf, "Print Note…"),
                    (HitRegion::ShareExportPdf, IconKind::FilePdf, "Export as PDF…"),
                    (HitRegion::ShareCopyImage, IconKind::Copy, "Copy Note as Image"),
                    (HitRegion::ShareSaveImage, IconKind::Image, "Save Image As…"),
                    (HitRegion::ShareSaveDoc, IconKind::SaveAs, "Save Note As…"),
                    (HitRegion::ShareCopyText, IconKind::FileText, "Copy Plain Text"),
                    (HitRegion::ShareBacklinks, IconKind::Link, "Backlinks…"),
                    (HitRegion::ShareHistory, IconKind::Undo, "Version History…"),
                ];
                for (i, (reg, ico, lbl)) in rows.iter().enumerate() {
                    let ry = py + 6.0 + i as f32 * row_h;
                    if ui.hover_region == *reg {
                        self.fill_rounded(dc, brush, px + 6.0, ry + 1.0, pw - 12.0, row_h - 2.0, 7.0, theme.overlay_hover);
                    }
                    draw_icon(dc, brush, rs, *ico, px + 20.0, ry + row_h * 0.5, 13.5, theme.accent, 1.3);
                    self.draw_ui_text(dc, brush, ui_small, lbl, px + 36.0, ry, px + pw - 12.0, ry + row_h, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                }
            }
            PopoverKind::MoveFolder => {
                let total_f = ui.vault.folders.len();
                let visible_f = total_f.min(11);
                let scroll_start = ui.move_folder_scroll.min(total_f.saturating_sub(visible_f));
                let count = 1 + visible_f;
                let pw = 220.0;
                let row_h = 30.0;
                let ph = 28.0 + count as f32 * row_h + 8.0;
                let anchor_r = if metrics.folder_btn[2] > 0.0 {
                    metrics.folder_btn[0] + metrics.folder_btn[2] - pw
                } else {
                    metrics.vault_w + metrics.primary.w - pw - 16.0
                };
                let px = anchor_r.clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = if metrics.folder_btn[2] > 0.0 {
                    metrics.folder_btn[1] + metrics.folder_btn[3] + 6.0
                } else {
                    metrics.editor_top + metrics.action_bar_h + 6.0
                };

                self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 10.0, 8.0);
                self.fill_elevated_surface(dc, brush, px, py, pw, ph, 10.0, theme.overlay_bg, theme.overlay_border);
                self.draw_top_glass_rim(dc, brush, px, py, pw, 10.0);
                let hdr_title = if total_f > visible_f {
                    format!("Move to Folder ({}-{} / {})", scroll_start + 1, scroll_start + visible_f, total_f)
                } else {
                    "Move to Folder".to_owned()
                };
                self.draw_ui_text(dc, brush, ui_bold, &hdr_title, px + 14.0, py + 6.0, px + pw - 12.0, py + 28.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

                let ry0 = py + 30.0;
                if ui.hover_region == HitRegion::MoveFolderItem(usize::MAX) {
                    self.fill_rounded(dc, brush, px + 6.0, ry0 + 1.0, pw - 12.0, row_h - 2.0, 6.0, theme.overlay_hover);
                }
                draw_icon(dc, brush, rs, IconKind::Notes, px + 20.0, ry0 + row_h * 0.5, 13.0, theme.accent, 1.3);
                self.draw_ui_text(dc, brush, ui_small, "All Notes (Root)", px + 34.0, ry0, px + pw - 12.0, ry0 + row_h, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);

                for (slot, (i, f)) in ui.vault.folders.iter().enumerate().skip(scroll_start).take(visible_f).enumerate() {
                    let ry = ry0 + (slot + 1) as f32 * row_h;
                    if ui.hover_region == HitRegion::MoveFolderItem(i) {
                        self.fill_rounded(dc, brush, px + 6.0, ry + 1.0, pw - 12.0, row_h - 2.0, 6.0, theme.overlay_hover);
                    }
                    let ind = (f.depth.min(3) as f32) * 10.0;
                    draw_icon(dc, brush, rs, IconKind::Folder, px + 20.0 + ind, ry + row_h * 0.5, 13.0, theme.text_secondary, 1.3);
                    self.draw_ui_text(dc, brush, ui_small, &f.name, px + 34.0 + ind, ry, px + pw - 12.0, ry + row_h, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                }
            }
            PopoverKind::ThemeMenu => {
                let themes = slate_core::ThemeId::ALL;
                let pw = 192.0;
                let row_h = 28.0;
                let ph = 30.0 + themes.len() as f32 * row_h + 8.0;
                let px = (metrics.theme_btn[0] + metrics.theme_btn[2] - pw)
                    .clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.theme_btn[1] + metrics.theme_btn[3] + 6.0;

                self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 12.0, 8.0);
                self.fill_elevated_surface(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg, theme.overlay_border);
                self.draw_top_glass_rim(dc, brush, px, py, pw, 12.0);
                self.draw_ui_text(dc, brush, ui_bold, "Themes", px + 14.0, py + 5.0, px + pw - 14.0, py + 27.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

                for (i, &tid) in themes.iter().enumerate() {
                    let ry = py + 30.0 + i as f32 * row_h;
                    let active = tid == theme.kind;
                    if active {
                        self.fill_rounded(dc, brush, px + 7.0, ry + 1.0, pw - 14.0, row_h - 2.0, 7.0, theme.accent_soft);
                    } else if ui.hover_region == HitRegion::ThemeOption(i) {
                        self.fill_rounded(dc, brush, px + 7.0, ry + 1.0, pw - 14.0, row_h - 2.0, 7.0, theme.overlay_hover);
                    }
                    let tok = crate::theme::get_theme(tid);
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    brush.SetColor(&tok.sheet_bg);
                    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(px + 21.0, ry + row_h * 0.5), radiusX: 6.5, radiusY: 6.5 }, brush);
                    brush.SetColor(&tok.border);
                    dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(px + 21.0, ry + row_h * 0.5), radiusX: 6.5, radiusY: 6.5 }, brush, 1.0, None);
                    brush.SetColor(&tok.accent);
                    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(px + 33.0, ry + row_h * 0.5), radiusX: 5.0, radiusY: 5.0 }, brush);
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);

                    self.draw_ui_text(
                        dc,
                        brush,
                        ui_small,
                        tid.label(),
                        px + 45.0,
                        ry,
                        px + pw - 32.0,
                        ry + row_h,
                        if active { theme.accent } else { theme.text },
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    );
                    if active {
                        draw_icon(dc, brush, rs, IconKind::Check, px + pw - 20.0, ry + row_h * 0.5, 11.5, theme.accent, 1.7);
                    }
                }
            }
            PopoverKind::TablePicker => {
                // MS Word–style interactive N×M table grid picker anchored right under FmtTable!
                let (sel_c, sel_r) = (ui.table_pick.0.clamp(1, 8), ui.table_pick.1.clamp(1, 6));
                let cell = 22.0;
                let gap = 4.0;
                let pw = 24.0 + 8.0 * cell + 7.0 * gap;
                let ph = 38.0 + 6.0 * cell + 5.0 * gap + 14.0;
                let anchor_x = if metrics.table_btn[2] > 0.0 {
                    metrics.table_btn[0]
                } else if metrics.overflow_btn[2] > 0.0 {
                    metrics.overflow_btn[0]
                } else {
                    metrics.vault_w + 14.0
                };
                let px = anchor_x.clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.editor_top + metrics.action_bar_h + 4.0;

                self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 12.0, 8.0);
                self.fill_elevated_surface(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg, theme.overlay_border);
                self.draw_top_glass_rim(dc, brush, px, py, pw, 12.0);
                let title = format!("{sel_c}×{sel_r} Table");
                self.draw_ui_text(dc, brush, ui_bold, &title, px + 12.0, py + 8.0, px + pw - 12.0, py + 28.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);

                let gx0 = px + 12.0;
                let gy0 = py + 34.0;
                for r in 1..=6usize {
                    for c in 1..=8usize {
                        let cx = gx0 + (c - 1) as f32 * (cell + gap);
                        let cy = gy0 + (r - 1) as f32 * (cell + gap);
                        let lit = c <= sel_c && r <= sel_r;
                        if lit {
                            self.fill_rounded(dc, brush, cx, cy, cell, cell, 3.0, theme.accent_soft);
                            self.stroke_rounded(dc, brush, cx, cy, cell, cell, 3.0, theme.accent, 1.4);
                        } else {
                            self.fill_rounded(dc, brush, cx, cy, cell, cell, 3.0, theme.input_bg);
                            self.stroke_rounded(dc, brush, cx, cy, cell, cell, 3.0, theme.border, 0.9);
                        }
                    }
                }
            }
            PopoverKind::InsertMenu => {
                // Samsung Notes + Insert menu!
                let pw = 212.0;
                let row_h = 33.0;
                let ph = 6.0 * row_h + 18.0;
                let anchor_x = if metrics.insert_btn[2] > 0.0 {
                    metrics.insert_btn[0]
                } else if metrics.overflow_btn[2] > 0.0 {
                    metrics.overflow_btn[0]
                } else {
                    metrics.vault_w + 14.0
                };
                let px = anchor_x.clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.editor_top + metrics.action_bar_h + 4.0;

                self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 12.0, 8.0);
                self.fill_elevated_surface(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg, theme.overlay_border);
                self.draw_top_glass_rim(dc, brush, px, py, pw, 12.0);

                let rows = [
                    (0u8, IconKind::FilePdf, "PDF"),
                    (1, if ui.vault.voice_recording { IconKind::Stop } else { IconKind::Mic }, if ui.vault.voice_recording { "Stop Recording" } else { "Voice recording" }),
                    (2, IconKind::Image, "Image"),
                    (3, IconKind::Sketch, "Drawing"),
                    (4, IconKind::Tag, "Sticky note"),
                    (5, IconKind::Table, "Table…"),
                ];
                let mut ry = py + 6.0;
                for (i, ico, lbl) in rows {
                    if i == 2 {
                        self.fill_rect(dc, brush, px + 14.0, ry + 2.0, pw - 28.0, 1.0, theme.border_subtle);
                        ry += 6.0;
                    }
                    if ui.hover_region == HitRegion::InsertOption(i) {
                        self.fill_rounded(dc, brush, px + 6.0, ry + 1.0, pw - 12.0, row_h - 2.0, 7.0, theme.overlay_hover);
                    }
                    let col = if i == 1 && ui.vault.voice_recording { theme.danger } else { theme.text_secondary };
                    draw_icon(dc, brush, rs, ico, px + 22.0, ry + row_h * 0.5, 14.5, col, 1.35);
                    self.draw_ui_text(dc, brush, ui_small, lbl, px + 40.0, ry, px + pw - 14.0, ry + row_h, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                    ry += row_h;
                }
            }
            PopoverKind::TextStyleMenu => {
                let styles = [
                    (0u8, "Title", true),
                    (1, "Subtitle", false),
                    (2, "Heading", true),
                    (3, "Subheading", true),
                    (4, "Section", true),
                    (5, "Subsection", true),
                    (6, "Body", false),
                ];
                let pw = 186.0;
                let row_h = 31.0;
                let ph = styles.len() as f32 * row_h + 12.0;
                let anchor_x = if metrics.text_style_btn[2] > 0.0 { metrics.text_style_btn[0] } else { metrics.vault_w + 14.0 };
                let px = anchor_x.clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.editor_top + metrics.action_bar_h + 4.0;

                self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 12.0, 8.0);
                self.fill_elevated_surface(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg, theme.overlay_border);
                self.draw_top_glass_rim(dc, brush, px, py, pw, 12.0);

                for (idx, lbl, is_bold) in styles {
                    let ry = py + 6.0 + idx as f32 * row_h;
                    if ui.hover_region == HitRegion::TextStyleOption(idx) {
                        self.fill_rounded(dc, brush, px + 6.0, ry + 1.0, pw - 12.0, row_h - 2.0, 7.0, theme.overlay_hover);
                    }
                    let fmt = if is_bold { ui_bold } else { ui_small };
                    self.draw_ui_text(
                        dc,
                        brush,
                        fmt,
                        lbl,
                        px + 16.0,
                        ry,
                        px + pw - 16.0,
                        ry + row_h,
                        if idx == 1 { theme.text_secondary } else { theme.text },
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    );
                }
            }
            PopoverKind::NoteStyle => {
                // Samsung Notes / Material Paper Studio (8 templates + 10 tactile named paper materials)
                let pw = 308.0;
                let ph = 376.0;
                let anchor_x = if metrics.style_btn[2] > 0.0 {
                    metrics.style_btn[0]
                } else if metrics.overflow_btn[2] > 0.0 {
                    metrics.overflow_btn[0]
                } else {
                    metrics.vault_w + 14.0
                };
                let px = anchor_x.clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.editor_top + metrics.action_bar_h + 4.0;

                self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 14.0, 9.0);
                self.fill_elevated_surface(dc, brush, px, py, pw, ph, 14.0, theme.overlay_bg, theme.overlay_border);
                self.draw_top_glass_rim(dc, brush, px, py, pw, 14.0);

                self.draw_ui_text(dc, brush, ui_bold, "Page Templates", px + 14.0, py + 8.0, px + pw - 14.0, py + 26.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                let tpls = [
                    ("blank", "Blank"),
                    ("ruled", "Ruled"),
                    ("wide", "Wide"),
                    ("grid", "Grid"),
                    ("dots", "Dots"),
                    ("cornell", "Cornell"),
                    ("todo", "To-Do"),
                    ("music", "Music"),
                ];
                let cw = 63.0;
                let ch = 48.0;
                let cgap = 8.0;
                let cx0 = px + 16.0;
                for (i, (id, lbl)) in tpls.iter().enumerate() {
                    let col_i = i % 4;
                    let row_i = i / 4;
                    let cx = cx0 + col_i as f32 * (cw + cgap);
                    let cy = py + 32.0 + row_i as f32 * 74.0;
                    let active = ui.page_style == *id;
                    self.fill_rounded(dc, brush, cx, cy, cw, ch, 8.0, theme.sheet_bg);
                    self.stroke_rounded(dc, brush, cx, cy, cw, ch, 8.0, if active { theme.accent } else { theme.border }, if active { 1.8 } else { 1.0 });
                    match *id {
                        "ruled" | "wide" => {
                            if *id == "wide" {
                                self.fill_rect(dc, brush, cx + 12.0, cy + 4.0, 1.0, ch - 8.0, hex(0xEF4444, 0.35));
                            }
                            let step = if *id == "wide" { 14.0 } else { 10.0 };
                            let mut ly = cy + 12.0;
                            while ly < cy + ch - 6.0 {
                                self.fill_rect(dc, brush, cx + 6.0, ly, cw - 12.0, 1.0, theme.dot_grid);
                                ly += step;
                            }
                        }
                        "grid" => {
                            for k in 1..4 {
                                let ly = cy + k as f32 * 12.0;
                                self.fill_rect(dc, brush, cx + 6.0, ly, cw - 12.0, 1.0, theme.dot_grid);
                            }
                            for k in 1..5 {
                                let lx = cx + k as f32 * 12.5;
                                self.fill_rect(dc, brush, lx, cy + 6.0, 1.0, ch - 12.0, theme.dot_grid);
                            }
                        }
                        "dots" => {
                            brush.SetColor(&theme.dot_grid);
                            for ry in 1..4 {
                                for rx in 1..5 {
                                    let dx = cx + rx as f32 * 12.5;
                                    let dy = cy + ry as f32 * 12.0;
                                    dc.FillRectangle(&D2D_RECT_F { left: dx, top: dy, right: dx + 2.0, bottom: dy + 2.0 }, brush);
                                }
                            }
                        }
                        "cornell" => {
                            self.fill_rect(dc, brush, cx + 6.0, cy + 13.0, cw - 12.0, 1.0, theme.border);
                            self.fill_rect(dc, brush, cx + 22.0, cy + 13.0, 1.0, ch - 23.0, theme.border);
                            self.fill_rect(dc, brush, cx + 6.0, cy + ch - 10.0, cw - 12.0, 1.0, theme.border);
                        }
                        "todo" => {
                            for k in 1..4 {
                                let ly = cy + k as f32 * 12.0;
                                self.stroke_rounded(dc, brush, cx + 7.0, ly - 4.0, 6.0, 6.0, 1.5, theme.dot_grid, 1.0);
                                self.fill_rect(dc, brush, cx + 16.0, ly, cw - 23.0, 1.0, theme.dot_grid);
                            }
                        }
                        "music" => {
                            for staff in 0..2 {
                                let sy = cy + 11.0 + staff as f32 * 20.0;
                                for l in 0..4 {
                                    self.fill_rect(dc, brush, cx + 7.0, sy + l as f32 * 3.0, cw - 14.0, 0.8, theme.dot_grid);
                                }
                            }
                        }
                        _ => {}
                    }
                    self.draw_ui_text(dc, brush, ui_small, lbl, cx, cy + ch + 2.0, cx + cw, cy + ch + 18.0, if active { theme.accent } else { theme.text_secondary }, DWRITE_TEXT_ALIGNMENT_CENTER);
                }

                self.draw_ui_text(dc, brush, ui_bold, "Paper Material", px + 14.0, py + 186.0, px + pw - 14.0, py + 204.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                let tints: [(&str, &str, u32); 10] = if theme.kind.is_dark() {
                    [
                        ("default", "Paper", 0x1A1D24),
                        ("cream", "Umber", 0x211D17),
                        ("yellow", "Amber", 0x231F14),
                        ("sky", "Night", 0x141F2D),
                        ("sage", "Pine", 0x13211B),
                        ("rose", "Wine", 0x25171F),
                        ("lavender", "Plum", 0x1C172B),
                        ("sand", "Espresso", 0x221C16),
                        ("slate", "Slate", 0x1E222C),
                        ("graphite", "Obsidian", 0x161920),
                    ]
                } else {
                    [
                        ("default", "Paper", 0xFFFFFF),
                        ("cream", "Warm", 0xFFFDF5),
                        ("yellow", "Butter", 0xFEF9D9),
                        ("sky", "Mist", 0xF0F7FF),
                        ("sage", "Sage", 0xEFFBF5),
                        ("rose", "Rose", 0xFFF2F5),
                        ("lavender", "Lilac", 0xF6F3FF),
                        ("sand", "Sand", 0xFBF3E8),
                        ("slate", "Stone", 0xEDF0F5),
                        ("graphite", "Linen", 0xEFE7DA),
                    ]
                };
                let sx0 = px + 16.0;
                let sy0 = py + 210.0;
                let sw = 50.0;
                let sh = 28.0;
                let sgap = 6.0;
                for (i, (tid, name, rgb)) in tints.iter().enumerate() {
                    let col_i = i % 5;
                    let row_i = i / 5;
                    let tx = sx0 + col_i as f32 * (sw + sgap);
                    let ty = sy0 + row_i as f32 * 52.0;
                    let active = ui.sheet_tint == *tid;
                    let hov = ui.hover_region == HitRegion::StyleTint(i as u8);
                    let col = if *tid == "default" { theme.sheet_bg } else { hex(*rgb, 1.0) };
                    self.fill_rounded(dc, brush, tx, ty, sw, sh, 7.0, col);
                    self.stroke_rounded(
                        dc,
                        brush,
                        tx,
                        ty,
                        sw,
                        sh,
                        7.0,
                        if active { theme.accent } else if hov { theme.text_secondary } else { theme.border },
                        if active { 2.0 } else { 1.0 },
                    );
                    if active {
                        let chk_col = if theme.kind.is_dark() { hex(0xFFFFFF, 0.95) } else { theme.accent };
                        draw_icon(dc, brush, rs, IconKind::Check, tx + sw * 0.5, ty + sh * 0.5, 11.5, chk_col, 1.8);
                    }
                    self.draw_ui_text(dc, brush, ui_micro, name, tx - 2.0, ty + sh + 2.0, tx + sw + 2.0, ty + sh + 16.0, if active { theme.accent } else { theme.text_muted }, DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                // Font Size A- / A+ and Line Spacing row (professional Word/Docs reading comfort)
                let ry = py + 324.0;
                self.fill_rect(dc, brush, px + 14.0, ry - 6.0, pw - 28.0, 1.0, theme.border_subtle);
                let sz_down = [px + 16.0, ry + 4.0, 32.0, 28.0];
                let sz_up = [px + 52.0, ry + 4.0, 32.0, 28.0];
                self.fill_rounded(dc, brush, sz_down[0], sz_down[1], sz_down[2], sz_down[3], 6.0, if ui.hover_region == HitRegion::NoteFontDown { theme.overlay_hover } else { theme.input_bg });
                self.draw_ui_text(dc, brush, ui_bold, "A-", sz_down[0], sz_down[1], sz_down[0] + sz_down[2], sz_down[1] + sz_down[3], theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);
                self.fill_rounded(dc, brush, sz_up[0], sz_up[1], sz_up[2], sz_up[3], 6.0, if ui.hover_region == HitRegion::NoteFontUp { theme.overlay_hover } else { theme.input_bg });
                self.draw_ui_text(dc, brush, ui_bold, "A+", sz_up[0], sz_up[1], sz_up[0] + sz_up[2], sz_up[1] + sz_up[3], theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);
                let spacings = [(0u8, "Tight", 0.85f32), (1, "Normal", 1.0), (2, "Relaxed", 1.22)];
                for (si, lbl, mult) in spacings {
                    let bx = px + 96.0 + si as f32 * 66.0;
                    let bw = 62.0;
                    let active = (ui.line_spacing - mult).abs() < 0.06;
                    let hov = ui.hover_region == HitRegion::NoteLineSpacing(si);
                    self.fill_rounded(dc, brush, bx, ry + 4.0, bw, 28.0, 6.0, if active { theme.accent_soft } else if hov { theme.overlay_hover } else { theme.input_bg });
                    self.draw_ui_text(dc, brush, ui_micro, lbl, bx, ry + 4.0, bx + bw, ry + 32.0, if active { theme.accent } else { theme.text_secondary }, DWRITE_TEXT_ALIGNMENT_CENTER);
                }
            }
            PopoverKind::PdfColorPicker => {
                let active_pdf = pdf;
                let color_rgb = active_pdf.map(|p| p.color_rgb).unwrap_or(0xDC2626);
                let hsv_h = active_pdf.map(|p| p.hsv_h).unwrap_or(0.0);
                let hsv_s = active_pdf.map(|p| p.hsv_s).unwrap_or(0.85);
                let hsv_v = active_pdf.map(|p| p.hsv_v).unwrap_or(0.86);
                let opacity = active_pdf.map(|p| p.opacity).unwrap_or(1.0);
                let recents = active_pdf.map(|p| p.recent_colors.as_slice()).unwrap_or(&[]);

                let ([px, py, pw, ph], sv_rect, hue_rect, op_rect) =
                    Self::pdf_picker_plane_rects(metrics, ui.width);
                self.fill_rounded(dc, brush, px + 2.0, py + 8.0, pw, ph, 13.0, theme.shadow);
                self.fill_rounded(dc, brush, px, py, pw, ph, 13.0, theme.overlay_bg);
                self.stroke_rounded(dc, brush, px, py, pw, ph, 13.0, theme.overlay_border, 1.0);
                self.draw_top_glass_rim(dc, brush, px, py, pw, 13.0);

                self.draw_ui_text(dc, brush, ui_bold, "Color & Opacity", px + 14.0, py + 8.0, px + pw - 96.0, py + 28.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                let readout = format!("#{:06X}  {}%", color_rgb, (opacity * 100.0).round() as i32);
                self.draw_ui_text(dc, brush, ui_micro, &readout, px + pw - 108.0, py + 8.0, px + pw - 34.0, py + 28.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                brush.SetColor(&hex(color_rgb, opacity));
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(px + pw - 20.0, py + 18.0), radiusX: 8.5, radiusY: 8.5 }, brush);
                brush.SetColor(&theme.border);
                dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(px + pw - 20.0, py + 18.0), radiusX: 8.5, radiusY: 8.5 }, brush, 0.9, None);
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);

                draw_hsv_color_plane(self, dc, brush, sv_rect, hue_rect, hsv_h, hsv_s, hsv_v, theme.border);
                draw_opacity_slider(self, dc, brush, op_rect, color_rgb, opacity, theme.border, true);

                self.draw_ui_text(dc, brush, ui_micro, "Recent", px + 14.0, py + 153.0, px + pw - 14.0, py + 167.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                for (i, &rgb) in recents.iter().take(6).enumerate() {
                    let cx = px + 24.0 + i as f32 * 38.0;
                    let cy = py + 178.0;
                    let hov = ui.hover_region == HitRegion::PdfRecentColor(i);
                    let active = color_rgb == rgb;
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    if active || hov {
                        brush.SetColor(&if active { theme.text } else { theme.text_muted });
                        dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 10.2, radiusY: 10.2 }, brush, 1.4, None);
                    }
                    brush.SetColor(&hex(rgb, 1.0));
                    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 7.5, radiusY: 7.5 }, brush);
                    brush.SetColor(&theme.border);
                    dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 7.5, radiusY: 7.5 }, brush, 0.7, None);
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                }

                self.draw_ui_text(dc, brush, ui_micro, "Quick Swatches", px + 14.0, py + 194.0, px + pw - 14.0, py + 208.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                for (i, &rgb) in INK_PALETTE.iter().take(6).enumerate() {
                    let cx = px + 24.0 + i as f32 * 38.0;
                    let cy = py + 220.0;
                    let hov = ui.hover_region == HitRegion::PdfPickerSwatch(i);
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    if hov || color_rgb == rgb {
                        brush.SetColor(&theme.text);
                        dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 10.2, radiusY: 10.2 }, brush, 1.4, None);
                    }
                    brush.SetColor(&hex(rgb, 1.0));
                    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 7.5, radiusY: 7.5 }, brush);
                    brush.SetColor(&theme.border);
                    dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 7.5, radiusY: 7.5 }, brush, 0.7, None);
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                }
            }
            PopoverKind::ActionOverflow => {
                let pw = 258.0;
                let row_h = 24.0;
                let ph = ACTION_OVERFLOW_ITEMS.len() as f32 * row_h + 12.0;
                let anchor_x = if metrics.overflow_btn[2] > 0.0 { metrics.overflow_btn[0] } else { metrics.vault_w + 14.0 };
                let px = anchor_x.clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = (metrics.editor_top + metrics.action_bar_h + 4.0)
                    .min((ui.height - ph - 8.0).max(metrics.editor_top + 4.0));
                self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 12.0, 8.0);
                self.fill_elevated_surface(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg, theme.overlay_border);
                self.draw_top_glass_rim(dc, brush, px, py, pw, 12.0);
                for (slot, &(ico, lbl)) in ACTION_OVERFLOW_ITEMS.iter().enumerate() {
                    let ry = py + 6.0 + slot as f32 * row_h;
                    if ui.hover_region == HitRegion::ActionOverflowItem(slot as u8) {
                        self.fill_rounded(dc, brush, px + 6.0, ry + 1.0, pw - 12.0, row_h - 2.0, 6.0, theme.overlay_hover);
                    }
                    draw_icon(dc, brush, rs, ico, px + 20.0, ry + row_h * 0.5, 12.5, theme.accent, 1.3);
                    self.draw_ui_text(dc, brush, ui_small, lbl, px + 36.0, ry, px + pw - 12.0, ry + row_h, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                }
            }
            PopoverKind::BacklinksMenu => {
                let rows = ui.backlinks.len().min(10);
                let pw = 320.0;
                let row_h = 46.0;
                let ph = 34.0 + rows.max(1) as f32 * row_h + 10.0;
                let px = (metrics.share_btn[0] + metrics.share_btn[2] - pw).clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.editor_top + metrics.action_bar_h + 4.0;
                self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 12.0, 8.0);
                self.fill_elevated_surface(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg, theme.overlay_border);
                self.draw_top_glass_rim(dc, brush, px, py, pw, 12.0);
                self.draw_ui_text(dc, brush, ui_micro, &format!("BACKLINKS ({})", ui.backlinks.len()), px + 14.0, py + 8.0, px + pw - 12.0, py + 28.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                if ui.backlinks.is_empty() {
                    self.draw_ui_text(dc, brush, ui_small, "No notes link to this note yet via [[Title]]", px + 14.0, py + 34.0, px + pw - 14.0, py + 76.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
                } else {
                    for (i, bl) in ui.backlinks.iter().take(10).enumerate() {
                        let ry = py + 32.0 + i as f32 * row_h;
                        if ui.hover_region == HitRegion::BacklinkOption(i) {
                            self.fill_rounded(dc, brush, px + 6.0, ry + 1.0, pw - 12.0, row_h - 2.0, 7.0, theme.overlay_hover);
                        }
                        self.draw_ui_text(dc, brush, ui_bold, &bl.title, px + 14.0, ry + 4.0, px + pw - 14.0, ry + 22.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                        self.draw_ui_text(dc, brush, ui_micro, &bl.snippet, px + 14.0, ry + 22.0, px + pw - 14.0, ry + 42.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                }
            }
            PopoverKind::HistoryMenu => {
                let rows = ui.history_entries.len().min(12);
                let pw = 300.0;
                let row_h = 34.0;
                let ph = 34.0 + rows.max(1) as f32 * row_h + 10.0;
                let px = (metrics.share_btn[0] + metrics.share_btn[2] - pw).clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.editor_top + metrics.action_bar_h + 4.0;
                self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 12.0, 8.0);
                self.fill_elevated_surface(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg, theme.overlay_border);
                self.draw_top_glass_rim(dc, brush, px, py, pw, 12.0);
                self.draw_ui_text(dc, brush, ui_micro, "VERSION HISTORY (NON-DESTRUCTIVE)", px + 14.0, py + 8.0, px + pw - 12.0, py + 28.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                for (i, entry) in ui.history_entries.iter().take(12).enumerate() {
                    let ry = py + 32.0 + i as f32 * row_h;
                    let active = entry.is_current;
                    if active {
                        self.fill_rounded(dc, brush, px + 6.0, ry + 2.0, pw - 12.0, row_h - 4.0, 7.0, theme.accent_soft);
                    } else if ui.hover_region == HitRegion::HistoryOption(entry.id) {
                        self.fill_rounded(dc, brush, px + 6.0, ry + 2.0, pw - 12.0, row_h - 4.0, 7.0, theme.overlay_hover);
                    }
                    let lbl = if active { format!("{} (current)", entry.label) } else { entry.label.clone() };
                    self.draw_ui_text(dc, brush, ui_small, &lbl, px + 14.0, ry, px + pw - 58.0, ry + row_h, if active { theme.accent } else { theme.text }, DWRITE_TEXT_ALIGNMENT_LEADING);
                    let ago = format!("#{}", entry.id);
                    self.draw_ui_text(dc, brush, ui_micro, &ago, px + pw - 56.0, ry, px + pw - 14.0, ry + row_h, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
            }
            PopoverKind::TextColorMenu => {
                let palette = crate::editor_state::TEXT_COLOR_PALETTE;
                let pw = 186.0;
                let row_h = 28.0;
                let ph = 28.0 + (palette.len() + 1) as f32 * row_h + 12.0;
                let anchor_x = if metrics.text_color_btn[2] > 0.0 {
                    metrics.text_color_btn[0]
                } else if metrics.overflow_btn[2] > 0.0 {
                    metrics.overflow_btn[0]
                } else {
                    metrics.vault_w + 180.0
                };
                let px = anchor_x.clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.editor_top + metrics.action_bar_h + 4.0;
                self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 12.0, 8.0);
                self.fill_elevated_surface(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg, theme.overlay_border);
                self.draw_top_glass_rim(dc, brush, px, py, pw, 12.0);
                if let Some(ref micro) = self.ui_micro_fmt {
                    self.draw_ui_text(dc, brush, micro, "TEXT COLOR", px + 14.0, py + 6.0, px + pw - 12.0, py + 26.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                let active_col = ui.pending_text_color.as_deref().unwrap_or("");
                for (i, &(name, hex_s)) in palette.iter().enumerate() {
                    let ry = py + 28.0 + i as f32 * row_h;
                    if ui.hover_region == HitRegion::TextColorOption(i) {
                        self.fill_rounded(dc, brush, px + 6.0, ry + 1.0, pw - 12.0, row_h - 2.0, 7.0, theme.overlay_hover);
                    }
                    if let Some(sw) = crate::screen_painter::parse_hex_color(hex_s) {
                        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                        brush.SetColor(&sw);
                        dc.FillEllipse(&D2D1_ELLIPSE { point: pt(px + 22.0, ry + row_h * 0.5), radiusX: 7.0, radiusY: 7.0 }, brush);
                        brush.SetColor(&theme.border_subtle);
                        dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(px + 22.0, ry + row_h * 0.5), radiusX: 7.0, radiusY: 7.0 }, brush, 0.7, None);
                        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                    }
                    self.draw_ui_text(dc, brush, ui_small, name, px + 38.0, ry, px + pw - 28.0, ry + row_h, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                    if active_col.eq_ignore_ascii_case(hex_s) {
                        draw_icon(dc, brush, rs, IconKind::Check, px + pw - 18.0, ry + row_h * 0.5, 12.0, theme.accent, 1.6);
                    }
                }
                let reset_y = py + 28.0 + palette.len() as f32 * row_h + 4.0;
                self.fill_rect(dc, brush, px + 14.0, reset_y - 2.0, pw - 28.0, 1.0, theme.border_subtle);
                if ui.hover_region == HitRegion::TextColorOption(palette.len()) {
                    self.fill_rounded(dc, brush, px + 6.0, reset_y + 1.0, pw - 12.0, row_h - 2.0, 7.0, theme.overlay_hover);
                }
                draw_icon(dc, brush, rs, IconKind::ClearFormat, px + 22.0, reset_y + row_h * 0.5, 12.5, theme.text_secondary, 1.3);
                self.draw_ui_text(dc, brush, ui_small, "Default / Reset", px + 38.0, reset_y, px + pw - 12.0, reset_y + row_h, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            PopoverKind::TemplateMenu => {
                let builtin = [
                    (0usize, IconKind::Calendar, "Today's Daily Note"),
                    (1, IconKind::Notes, "Meeting Notes"),
                    (2, IconKind::FileText, "Project Brief"),
                ];
                let custom_n = ui.vault.templates.len().min(12);
                let total_rows = builtin.len() + custom_n;
                let extra_sep = if custom_n > 0 { 8.0 } else { 0.0 };
                let pw = 236.0;
                let row_h = 30.0;
                let ph = 28.0 + total_rows as f32 * row_h + extra_sep + 8.0;
                let anchor_x = if metrics.insert_btn[2] > 0.0 {
                    metrics.insert_btn[0]
                } else {
                    metrics.vault_w + 18.0
                };
                let px = anchor_x.clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.editor_top + metrics.action_bar_h + 4.0;
                self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 12.0, 8.0);
                self.fill_elevated_surface(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg, theme.overlay_border);
                self.draw_top_glass_rim(dc, brush, px, py, pw, 12.0);
                if let Some(ref micro) = self.ui_micro_fmt {
                    self.draw_ui_text(dc, brush, micro, "TEMPLATES", px + 14.0, py + 6.0, px + pw - 12.0, py + 26.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                let mut ry = py + 28.0;
                for (slot, ico, lbl) in builtin {
                    if ui.hover_region == HitRegion::TemplateOption(slot) {
                        self.fill_rounded(dc, brush, px + 6.0, ry + 1.0, pw - 12.0, row_h - 2.0, 7.0, theme.overlay_hover);
                    }
                    draw_icon(dc, brush, rs, ico, px + 21.0, ry + row_h * 0.5, 13.0, theme.accent, 1.3);
                    self.draw_ui_text(dc, brush, ui_small, lbl, px + 38.0, ry, px + pw - 12.0, ry + row_h, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                    ry += row_h;
                }
                if custom_n > 0 {
                    self.fill_rect(dc, brush, px + 14.0, ry + 3.0, pw - 28.0, 1.0, theme.border_subtle);
                    ry += 8.0;
                    for (i, (name, _)) in ui.vault.templates.iter().take(12).enumerate() {
                        let slot = builtin.len() + i;
                        if ui.hover_region == HitRegion::TemplateOption(slot) {
                            self.fill_rounded(dc, brush, px + 6.0, ry + 1.0, pw - 12.0, row_h - 2.0, 7.0, theme.overlay_hover);
                        }
                        draw_icon(dc, brush, rs, IconKind::FileText, px + 21.0, ry + row_h * 0.5, 13.0, theme.text_secondary, 1.3);
                        self.draw_ui_text(dc, brush, ui_small, name, px + 38.0, ry, px + pw - 12.0, ry + row_h, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                        ry += row_h;
                    }
                }
            }
            PopoverKind::VertTabsMenu => {
                // Edge-style v menu: Turn off vertical tabs, Search Tabs, Recently Closed
                let rec_count = ui.recently_closed.len().min(6);
                let rec_rows_h = if rec_count == 0 { 28.0 } else { rec_count as f32 * 34.0 };
                let pw = 258.0;
                let ph = 118.0 + rec_rows_h;
                let px = 8.0f32.clamp(8.0, (ui.width - pw - 8.0).max(8.0));
                let py = metrics.editor_top + 36.0;

                self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 12.0, 8.0);
                self.fill_elevated_surface(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg, theme.overlay_border);
                self.draw_top_glass_rim(dc, brush, px, py, pw, 12.0);

                // Row 1: Turn off vertical tabs
                let ry1 = py + 8.0;
                if ui.hover_region == HitRegion::VertTabsTurnOff {
                    self.fill_rounded(dc, brush, px + 6.0, ry1, pw - 12.0, 32.0, 7.0, theme.overlay_hover);
                }
                draw_icon(dc, brush, rs, IconKind::VerticalTabs, px + 21.0, ry1 + 16.0, 14.0, theme.text_secondary, 1.35);
                self.draw_ui_text(dc, brush, ui_small, "Turn off vertical tabs", px + 36.0, ry1, px + pw - 58.0, ry1 + 32.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_ui_text(dc, brush, ui_micro, "Ctrl+Alt+V", px + pw - 66.0, ry1, px + pw - 12.0, ry1 + 32.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);

                self.fill_rect(dc, brush, px + 10.0, ry1 + 36.0, pw - 20.0, 1.0, theme.border_subtle);

                // Search Tabs pill (Edge blue focus outline look)
                let sy = ry1 + 43.0;
                let s_hov = ui.hover_region == HitRegion::VertTabsSearch;
                self.fill_rounded(dc, brush, px + 10.0, sy, pw - 20.0, 32.0, 8.0, if s_hov { theme.surface_hover } else { theme.input_bg });
                self.stroke_rounded(dc, brush, px + 10.0, sy, pw - 20.0, 32.0, 8.0, theme.accent, 1.35);
                draw_icon(dc, brush, rs, IconKind::Search, px + 24.0, sy + 16.0, 13.0, theme.text_secondary, 1.35);
                self.draw_ui_text(dc, brush, ui_small, "Search Tabs", px + 38.0, sy, px + pw - 80.0, sy + 32.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_ui_text(dc, brush, ui_micro, "Ctrl+Shift+A", px + pw - 86.0, sy, px + pw - 18.0, sy + 32.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);

                let hy = sy + 40.0;
                self.draw_ui_text(dc, brush, ui_bold, "Recently Closed", px + 14.0, hy, px + pw - 14.0, hy + 22.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);

                let list_y = hy + 24.0;
                if rec_count == 0 {
                    self.draw_ui_text(dc, brush, ui_micro, "No recently closed tabs", px + 14.0, list_y, px + pw - 14.0, list_y + 24.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                } else {
                    let now = slate_core::history_tree::now_ms();
                    for (i, entry) in ui.recently_closed.iter().take(6).enumerate() {
                        let ry = list_y + i as f32 * 34.0;
                        if ui.hover_region == HitRegion::ReopenClosedTab(i) {
                            self.fill_rounded(dc, brush, px + 6.0, ry, pw - 12.0, 32.0, 7.0, theme.overlay_hover);
                        }
                        self.fill_rounded(dc, brush, px + 12.0, ry + 4.0, 24.0, 24.0, 6.0, theme.input_bg);
                        draw_icon(dc, brush, rs, IconKind::FileText, px + 24.0, ry + 16.0, 12.5, theme.text_secondary, 1.3);
                        self.draw_ui_text(dc, brush, ui_small, &entry.title, px + 43.0, ry + 1.0, px + pw - 58.0, ry + 20.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                        let secs = now.saturating_sub(entry.closed_ms) / 1000;
                        let age = if secs < 60 { "Just now".to_owned() } else if secs < 3600 { format!("{}m ago", secs / 60) } else { format!("{}h ago", secs / 3600) };
                        let sub = if entry.path.is_some() { format!("Saved  ·  {age}") } else { format!("Draft  ·  {age}") };
                        self.draw_ui_text(dc, brush, ui_micro, &sub, px + 43.0, ry + 16.0, px + pw - 12.0, ry + 31.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                }
            }
        }
        if ui.context_menu.open && !ui.context_menu.items.is_empty() {
            self.draw_context_menu(dc, brush, ui);
        }
    }

    pub(crate) fn context_menu_bounds(ui: &UiSnapshot, width: f32, height: f32) -> (f32, f32, f32, f32, Vec<(f32, f32)>) {
        let pw = 248.0f32;
        let row_h = 30.0f32;
        let sep_h = 9.0f32;
        let mut y_acc = 6.0f32;
        let mut rows = Vec::with_capacity(ui.context_menu.items.len());
        for item in &ui.context_menu.items {
            let h = if item.action_id == "---" { sep_h } else { row_h };
            rows.push((y_acc, h));
            y_acc += h;
        }
        let ph = y_acc + 6.0;
        let px = ui.context_menu.x.clamp(8.0, (width - pw - 8.0).max(8.0));
        let py = ui.context_menu.y.clamp(42.0, (height - ph - 8.0).max(42.0));
        (px, py, pw, ph, rows)
    }

    pub(crate) unsafe fn draw_context_menu(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        ui: &UiSnapshot,
    ) {
        let theme = self.theme;
        let Some(ref ui_small) = self.ui_small_fmt else { return };
        let Some(ref ui_micro) = self.ui_micro_fmt else { return };
        let (px, py, pw, ph, rows) = Self::context_menu_bounds(ui, ui.width, ui.height);

        self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 10.0, 8.0);
        self.fill_elevated_surface(dc, brush, px, py, pw, ph, 10.0, theme.overlay_bg, theme.overlay_border);
        self.draw_top_glass_rim(dc, brush, px, py, pw, 10.0);

        for (i, item) in ui.context_menu.items.iter().enumerate() {
            let (dy, rh) = rows[i];
            let ry = py + dy;
            if item.action_id == "---" {
                self.fill_rect(dc, brush, px + 10.0, ry + 4.0, pw - 20.0, 1.0, theme.border_subtle);
                continue;
            }
            if ui.hover_region == HitRegion::ContextMenuRow(i) {
                self.fill_rounded(dc, brush, px + 6.0, ry + 1.0, pw - 12.0, rh - 2.0, 6.0, theme.overlay_hover);
            }
            let txt_col = if item.danger { theme.danger } else { theme.text };
            self.draw_ui_text(dc, brush, ui_small, item.label, px + 14.0, ry, px + pw - 74.0, ry + rh, txt_col, DWRITE_TEXT_ALIGNMENT_LEADING);
            if !item.shortcut.is_empty() {
                self.draw_ui_text(dc, brush, ui_micro, item.shortcut, px + pw - 74.0, ry, px + pw - 12.0, ry + rh, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);
            }
        }
    }

    pub(crate) fn pdf_color_picker_bounds(metrics: &LayoutMetrics, width: f32) -> [f32; 4] {
        let pw = 256.0;
        let ph = 248.0;
        let px = (metrics.primary.x + 280.0).clamp(12.0, (width - pw - 12.0).max(12.0));
        let py = metrics.editor_top + 46.0;
        [px, py, pw, ph]
    }

    pub(crate) fn pdf_picker_plane_rects(metrics: &LayoutMetrics, width: f32) -> ([f32; 4], [f32; 4], [f32; 4], [f32; 4]) {
        let panel = Self::pdf_color_picker_bounds(metrics, width);
        let [px, py, _, _] = panel;
        let sv_rect = [px + 14.0, py + 34.0, 170.0, 114.0];
        let hue_rect = [px + 192.0, py + 34.0, 20.0, 114.0];
        let op_rect = [px + 220.0, py + 34.0, 20.0, 114.0];
        (panel, sv_rect, hue_rect, op_rect)
    }

    pub(crate) fn sketch_modal_bounds(width: f32, height: f32) -> (f32, f32, f32, f32, f32, f32, f32, f32) {
        let mw = (width - 40.0).clamp(640.0, 1120.0);
        let mh = (height - 44.0).clamp(460.0, 740.0);
        let mx = (width - mw) * 0.5;
        let my = (height - mh) * 0.5;
        let cx = mx + 18.0;
        let cy = my + 54.0;
        let cw = mw - 36.0;
        let ch = mh - 156.0;
        (mx, my, mw, mh, cx, cy, cw, ch)
    }

    pub(crate) fn sketch_color_studio_rects(mx: f32, my: f32, mh: f32) -> ([f32; 4], [f32; 4], [f32; 4]) {
        let dy1 = my + mh - 92.0;
        let panel = [mx + 18.0, dy1 - 144.0, 224.0, 136.0];
        let sv = [panel[0] + 12.0, panel[1] + 28.0, 172.0, 96.0];
        let hue = [panel[0] + 192.0, panel[1] + 28.0, 20.0, 96.0];
        (panel, sv, hue)
    }

    /// Single shared dock layout for Sketch Studio rendering, hit-testing, and slider drag math.
    pub(crate) fn sketch_dock_geometry(
        mx: f32,
        mw: f32,
        my: f32,
        mh: f32,
        recent_len: usize,
        has_selection: bool,
    ) -> SketchDockLayout {
        let dy1 = my + mh - 92.0;
        let dy2 = my + mh - 48.0;
        let color_toggle = [mx + 18.0, dy1 + 2.0, 26.0, 26.0];
        let spec_w = (mw * 0.30).clamp(150.0, 240.0);
        let spec_rect = [mx + mw - 18.0 - spec_w, dy1 + 2.0, spec_w, 26.0];
        let recent_x0 = mx + 52.0;
        let avail_dots_w = (spec_rect[0] - 10.0 - recent_x0).max(0.0);
        let total_slots = (avail_dots_w / 22.0).floor() as usize;
        let recent_count = recent_len.min(6).min(total_slots);
        let swatch_x0 = recent_x0 + recent_count as f32 * 22.0 + if recent_count > 0 { 8.0 } else { 0.0 };
        let rem_dots_w = (spec_rect[0] - 8.0 - swatch_x0).max(0.0);
        let swatch_count = ((rem_dots_w / 22.0).floor() as usize).min(INK_PALETTE.len());

        let compact = mw < 780.0;
        let tool_x0 = mx + 18.0;
        let tool_w = if compact { 24.0 } else { 27.0 };
        let tool_step = if compact { 26.0 } else { 30.0 };
        let mut bx = tool_x0 + 7.0 * tool_step + if compact { 4.0 } else { 6.0 };
        let size_w = if compact { 60.0 } else { 88.0 };
        let size_slider = [bx, dy2, size_w, 28.0];
        bx += size_w + if compact { 4.0 } else { 6.0 };
        let op_w = if compact { 40.0 } else { 54.0 };
        let opacity_slider = [bx, dy2, op_w, 28.0];
        bx += op_w + if compact { 5.0 } else { 8.0 };
        let snap_w = if compact { 38.0 } else { 46.0 };
        let snap_rect = [bx, dy2, snap_w, 28.0];
        bx += snap_w + 4.0;
        let paper_w = if compact { 42.0 } else { 52.0 };
        let paper_rect = [bx, dy2, paper_w, 28.0];
        bx += paper_w + 5.0;
        let act_w = if compact { 22.0 } else { 28.0 };
        let undo_rect = [bx, dy2, act_w, 28.0];
        bx += act_w + 3.0;
        let redo_rect = [bx, dy2, act_w, 28.0];
        bx += act_w + 3.0;
        let del_sel_rect = if has_selection {
            let r = [bx, dy2, act_w, 28.0];
            bx += act_w + 3.0;
            Some(r)
        } else {
            None
        };
        let clear_rect = [bx, dy2, act_w, 28.0];

        let ins_w = if compact { 66.0 } else { 82.0 };
        let can_w = if compact { 48.0 } else { 56.0 };
        let insert_rect = [mx + mw - 18.0 - ins_w, dy2, ins_w, 28.0];
        let cancel_rect = [insert_rect[0] - 6.0 - can_w, dy2, can_w, 28.0];

        SketchDockLayout {
            dy1,
            dy2,
            color_toggle,
            recent_x0,
            recent_count,
            swatch_x0,
            swatch_count,
            spec_rect,
            tool_x0,
            tool_w,
            tool_step,
            size_slider,
            opacity_slider,
            snap_rect,
            paper_rect,
            undo_rect,
            redo_rect,
            del_sel_rect,
            clear_rect,
            cancel_rect,
            insert_rect,
        }
    }

    pub(crate) unsafe fn draw_sketch_modal(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        width: f32,
        height: f32,
        ui: &UiSnapshot,
    ) {
        let theme = self.theme;
        self.fill_rect(dc, brush, 0.0, 0.0, width, height, hex(0x000000, 0.44));

        let (mx, my, mw, mh, cx, cy, cw, ch) = Self::sketch_modal_bounds(width, height);

        self.fill_rounded(dc, brush, mx + 2.0, my + 8.0, mw, mh, 16.0, theme.shadow);
        self.fill_rounded(dc, brush, mx, my, mw, mh, 16.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, mx, my, mw, mh, 16.0, theme.overlay_border, 1.0);
        self.draw_top_glass_rim(dc, brush, mx, my, mw, 16.0);

        let Some(ref ui_card) = self.ui_card_title_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };
        let ui_micro = self.ui_micro_fmt.as_ref().unwrap_or(ui_small);
        self.draw_ui_text(dc, brush, ui_card, "Sketch Studio", mx + 22.0, my + 14.0, mx + 190.0, my + 42.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);

        let tool_name = match ui.vault.ink.tool {
            crate::ink_store::InkTool::Pen => "Monoline Pen",
            crate::ink_store::InkTool::Fountain => "Fountain Pen",
            crate::ink_store::InkTool::Pencil => "Graphite Pencil",
            crate::ink_store::InkTool::Brush => "Watercolor Brush",
            crate::ink_store::InkTool::Highlighter => "Highlighter",
            crate::ink_store::InkTool::Eraser => "Stroke Eraser",
            crate::ink_store::InkTool::Lasso => "Lasso Select",
        };
        let paper_name = match ui.vault.ink.paper {
            PaperStyle::DotGrid => "Dot Grid",
            PaperStyle::Ruled => "Ruled",
            PaperStyle::WideRuled => "Wide",
            PaperStyle::Grid => "Grid",
            PaperStyle::Cornell => "Cornell",
            PaperStyle::Todo => "To-Do",
            PaperStyle::Music => "Music",
            PaperStyle::Blank => "Blank",
        };

        // Live Brush Stroke Preview Capsule in Header
        let prev_x = mx + 186.0;
        let prev_y = my + 13.0;
        let prev_w = 114.0;
        let prev_h = 28.0;
        self.fill_rounded(dc, brush, prev_x, prev_y, prev_w, prev_h, 14.0, theme.sheet_bg);
        self.stroke_rounded(dc, brush, prev_x, prev_y, prev_w, prev_h, 14.0, theme.border_subtle, 1.0);
        if ui.vault.ink.tool == crate::ink_store::InkTool::Eraser {
            draw_icon(dc, brush, rs, IconKind::Eraser, prev_x + 18.0, prev_y + 14.0, 13.0, theme.text_muted, 1.4);
            self.draw_ui_text(dc, brush, ui_micro, "Eraser", prev_x + 30.0, prev_y, prev_x + prev_w - 8.0, prev_y + prev_h, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
        } else if ui.vault.ink.tool == crate::ink_store::InkTool::Lasso {
            draw_icon(dc, brush, rs, IconKind::Lasso, prev_x + 18.0, prev_y + 14.0, 13.0, theme.accent, 1.4);
            self.draw_ui_text(dc, brush, ui_micro, "Select", prev_x + 30.0, prev_y, prev_x + prev_w - 8.0, prev_y + prev_h, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
        } else {
            let (pw, pa) = ui.vault.ink.effective_width_and_alpha();
            let pts = [
                (prev_x + 14.0, prev_y + 17.0),
                (prev_x + 36.0, prev_y + 9.0),
                (prev_x + 62.0, prev_y + 19.0),
                (prev_x + 88.0, prev_y + 11.0),
                (prev_x + 100.0, prev_y + 15.0),
            ];
            let preview_stroke = slate_core::InkStroke {
                color_rgb: ui.vault.ink.color_rgb,
                width: pw.clamp(1.0, 12.0),
                alpha: pa,
                points: pts.to_vec(),
                kind: ui.vault.ink.tool.as_u8(),
                widths: vec![pw * 0.45, pw * 0.85, pw, pw * 0.72, pw * 0.3],
            };
            dc.PushAxisAlignedClip(&D2D_RECT_F { left: prev_x + 4.0, top: prev_y + 2.0, right: prev_x + prev_w - 4.0, bottom: prev_y + prev_h - 2.0 }, D2D1_ANTIALIAS_MODE_ALIASED);
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            self.draw_ink_stroke(dc, brush, rs, &preview_stroke, 0.0, 0.0, 1.0, 1.0, false);
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            dc.PopAxisAlignedClip();
        }

        let sel_info = if ui.vault.ink.selected_strokes.is_empty() {
            String::new()
        } else {
            format!("  •  {} selected", ui.vault.ink.selected_strokes.len())
        };
        let subtitle = format!(
            "{tool_name}  •  #{:06X} ({:.1}px, {}%)  •  {paper_name}  •  {} strokes{sel_info}",
            ui.vault.ink.color_rgb,
            ui.vault.ink.size_px,
            (ui.vault.ink.alpha_mul * 100.0).round() as i32,
            ui.vault.ink.strokes.len(),
        );
        self.draw_ui_text(dc, brush, ui_small, &subtitle, prev_x + prev_w + 10.0, my + 16.0, mx + mw - 22.0, my + 38.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);

        self.fill_rounded(dc, brush, cx + 1.0, cy + 2.0, cw, ch, 10.0, theme.shadow);
        self.fill_rounded(dc, brush, cx, cy, cw, ch, 10.0, theme.sheet_bg);
        self.stroke_rounded(dc, brush, cx, cy, cw, ch, 10.0, theme.border, 1.0);

        let ps_key = match ui.vault.ink.paper {
            PaperStyle::DotGrid => "dots",
            PaperStyle::Ruled => "ruled",
            PaperStyle::WideRuled => "wide",
            PaperStyle::Grid => "grid",
            PaperStyle::Cornell => "cornell",
            PaperStyle::Todo => "todo",
            PaperStyle::Music => "music",
            PaperStyle::Blank => "blank",
        };
        self.draw_page_template(dc, brush, ps_key, cx, cy, cw, ch, 0.0);

        dc.PushAxisAlignedClip(&D2D_RECT_F { left: cx + 2.0, top: cy + 2.0, right: cx + cw - 2.0, bottom: cy + ch - 2.0 }, D2D1_ANTIALIAS_MODE_ALIASED);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        for (i, s) in ui.vault.ink.strokes.iter().enumerate() {
            let selected = ui.vault.ink.selected_strokes.contains(&i);
            self.draw_ink_stroke(dc, brush, rs, s, cx, cy, 1.0, 1.0, selected);
        }
        if let Some(ref s) = ui.vault.ink.active_stroke {
            self.draw_ink_stroke(dc, brush, rs, s, cx, cy, 1.0, 1.0, false);
        }
        if ui.vault.ink.lasso_poly.len() >= 2 {
            let lasso_col = D2D1_COLOR_F { a: 0.72, ..theme.accent };
            self.draw_ink_polyline(dc, brush, rs, &ui.vault.ink.lasso_poly, cx, cy, 1.0, 1.0, lasso_col, 1.6);
        }
        if let Some([bx, by, bw, bh]) = ui.vault.ink.selection_bounds() {
            self.stroke_rounded(dc, brush, cx + bx, cy + by, bw, bh, 8.0, theme.accent, 1.5);
        }
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        dc.PopAxisAlignedClip();

        let has_sel = !ui.vault.ink.selected_strokes.is_empty();
        let dock = Self::sketch_dock_geometry(mx, mw, my, mh, ui.vault.ink.recent_colors.len(), has_sel);

        // Row 1: Rainbow Color Studio Orb + Recent Colors + Curated Swatches + Full Spectrum Strip
        let [tx, ty, tw, th] = dock.color_toggle;
        let orb_active = ui.vault.ink.show_color_studio || ui.hover_region == HitRegion::VaultInkColorToggle;
        self.fill_rounded(dc, brush, tx, ty, tw, th, 7.0, if ui.vault.ink.show_color_studio { theme.accent_soft } else { theme.input_bg });
        if orb_active {
            self.stroke_rounded(dc, brush, tx, ty, tw, th, 7.0, theme.accent, 1.1);
        }
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        let ocx = tx + tw * 0.5;
        let ocy = ty + th * 0.5;
        for seg in 0..6u32 {
            let ang = (seg as f32) * std::f32::consts::TAU / 6.0;
            let rgb = slate_core::hsv_to_rgb((seg as f32) * 60.0, 0.9, 0.98);
            brush.SetColor(&hex(rgb, 0.95));
            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(ocx + ang.cos() * 6.0, ocy + ang.sin() * 6.0), radiusX: 3.1, radiusY: 3.1 }, brush);
        }
        brush.SetColor(&hex(ui.vault.ink.color_rgb, 1.0));
        dc.FillEllipse(&D2D1_ELLIPSE { point: pt(ocx, ocy), radiusX: 4.5, radiusY: 4.5 }, brush);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);

        for (i, &rgb) in ui.vault.ink.recent_colors.iter().take(dock.recent_count).enumerate() {
            let cxd = dock.recent_x0 + i as f32 * 22.0 + 10.0;
            let cyd = dock.dy1 + 15.0;
            let active = ui.vault.ink.color_rgb == rgb;
            let hov = ui.hover_region == HitRegion::VaultInkRecentColor(i);
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            if active || hov {
                brush.SetColor(&theme.text);
                dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cxd, cyd), radiusX: 9.2, radiusY: 9.2 }, brush, 1.5, None);
            }
            brush.SetColor(&hex(rgb, 1.0));
            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cxd, cyd), radiusX: 6.4, radiusY: 6.4 }, brush);
            brush.SetColor(&theme.border);
            dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cxd, cyd), radiusX: 6.4, radiusY: 6.4 }, brush, 0.7, None);
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        }
        if dock.recent_count > 0 && dock.swatch_count > 0 {
            self.fill_rect(dc, brush, dock.swatch_x0 - 4.5, dock.dy1 + 6.0, 1.0, 18.0, theme.border_subtle);
        }
        for (i, &rgb) in INK_PALETTE.iter().take(dock.swatch_count).enumerate() {
            let cxd = dock.swatch_x0 + i as f32 * 22.0 + 10.0;
            let cyd = dock.dy1 + 15.0;
            let active = ui.vault.ink.color_rgb == rgb;
            let hov = ui.hover_region == HitRegion::VaultInkColor(i);
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            if active || hov {
                brush.SetColor(&theme.text);
                dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cxd, cyd), radiusX: 9.2, radiusY: 9.2 }, brush, 1.5, None);
            }
            brush.SetColor(&hex(rgb, 1.0));
            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cxd, cyd), radiusX: 6.4, radiusY: 6.4 }, brush);
            brush.SetColor(&theme.border);
            dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cxd, cyd), radiusX: 6.4, radiusY: 6.4 }, brush, 0.7, None);
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        }
        draw_spectrum_bar(self, dc, brush, dock.spec_rect[0], dock.spec_rect[1], dock.spec_rect[2], dock.spec_rect[3], theme.border);

        // Row 2: 7 Tools (Pen, Fountain, Pencil, Brush, Highlighter, Eraser, Lasso) + Tapered Size Wedge + Opacity + Snap + Paper + History + Actions
        let tools = [
            (0u8, IconKind::Sketch),
            (1, IconKind::FountainPen),
            (2, IconKind::Pencil),
            (3, IconKind::PaintBrush),
            (4, IconKind::Highlighter),
            (5, IconKind::Eraser),
            (6, IconKind::Lasso),
        ];
        for (idx, icon) in tools {
            let tx = dock.tool_x0 + idx as f32 * dock.tool_step;
            let active = ui.vault.ink.tool as u8 == idx;
            let hov = ui.hover_region == HitRegion::VaultInkTool(idx);
            self.fill_rounded(dc, brush, tx, dock.dy2, dock.tool_w, 28.0, 7.0, if active { theme.accent_soft } else if hov { theme.surface_hover } else { theme.input_bg });
            if active {
                self.stroke_rounded(dc, brush, tx, dock.dy2, dock.tool_w, 28.0, 7.0, theme.accent, 1.1);
            }
            draw_icon(dc, brush, rs, icon, tx + dock.tool_w * 0.5, dock.dy2 + 14.0, 13.0, if active { theme.accent } else { theme.text_secondary }, 1.35);
        }

        // Tapered Size Wedge Slider
        self.fill_rounded(dc, brush, dock.size_slider[0], dock.size_slider[1], dock.size_slider[2], dock.size_slider[3], 7.0, theme.input_bg);
        let size_ratio = ((ui.vault.ink.size_px - 1.0) / 27.0).clamp(0.0, 1.0);
        self.draw_tapered_size_slider(
            dc,
            brush,
            dock.size_slider[0] + 7.0,
            dock.size_slider[1] + 4.0,
            dock.size_slider[2] - 14.0,
            dock.size_slider[3] - 8.0,
            size_ratio,
            ui.vault.ink.color_rgb,
            theme.border,
            hex(0xFFFFFF, 1.0),
        );

        // Opacity Bar Slider
        self.fill_rounded(dc, brush, dock.opacity_slider[0], dock.opacity_slider[1], dock.opacity_slider[2], dock.opacity_slider[3], 7.0, theme.input_bg);
        draw_opacity_slider(
            self,
            dc,
            brush,
            [
                dock.opacity_slider[0] + 5.0,
                dock.opacity_slider[1] + 6.0,
                dock.opacity_slider[2] - 10.0,
                dock.opacity_slider[3] - 12.0,
            ],
            ui.vault.ink.color_rgb,
            ui.vault.ink.alpha_mul,
            theme.border,
            false,
        );

        let snap_bg = if ui.vault.ink.auto_shape { theme.accent_soft } else { theme.input_bg };
        let snap_fg = if ui.vault.ink.auto_shape { theme.accent } else { theme.text_secondary };
        self.fill_rounded(dc, brush, dock.snap_rect[0], dock.snap_rect[1], dock.snap_rect[2], dock.snap_rect[3], 7.0, snap_bg);
        self.draw_ui_text(dc, brush, ui_small, "Snap", dock.snap_rect[0], dock.snap_rect[1], dock.snap_rect[0] + dock.snap_rect[2], dock.snap_rect[1] + 28.0, snap_fg, DWRITE_TEXT_ALIGNMENT_CENTER);

        self.fill_rounded(dc, brush, dock.paper_rect[0], dock.paper_rect[1], dock.paper_rect[2], dock.paper_rect[3], 7.0, theme.input_bg);
        self.draw_ui_text(dc, brush, ui_small, "Paper", dock.paper_rect[0], dock.paper_rect[1], dock.paper_rect[0] + dock.paper_rect[2], dock.paper_rect[1] + 28.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_CENTER);

        for (rect, ico, col) in [
            (dock.undo_rect, IconKind::Undo, theme.text_secondary),
            (dock.redo_rect, IconKind::Redo, theme.text_secondary),
            (dock.clear_rect, IconKind::Trash, theme.text_secondary),
        ] {
            self.fill_rounded(dc, brush, rect[0], rect[1], rect[2], rect[3], 7.0, theme.input_bg);
            draw_icon(dc, brush, rs, ico, rect[0] + rect[2] * 0.5, rect[1] + 14.0, 12.0, col, 1.35);
        }
        if let Some(drect) = dock.del_sel_rect {
            self.fill_rounded(dc, brush, drect[0], drect[1], drect[2], drect[3], 7.0, D2D1_COLOR_F { a: 0.14, ..theme.danger });
            self.stroke_rounded(dc, brush, drect[0], drect[1], drect[2], drect[3], 7.0, theme.danger, 1.0);
            draw_icon(dc, brush, rs, IconKind::Close, drect[0] + drect[2] * 0.5, drect[1] + 14.0, 11.5, theme.danger, 1.5);
        }

        self.fill_rounded(dc, brush, dock.cancel_rect[0], dock.cancel_rect[1], dock.cancel_rect[2], dock.cancel_rect[3], 7.0, theme.input_bg);
        self.draw_ui_text(dc, brush, ui_small, "Cancel", dock.cancel_rect[0], dock.cancel_rect[1], dock.cancel_rect[0] + dock.cancel_rect[2], dock.cancel_rect[1] + 28.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_CENTER);
        let cta_hi = crate::screen_painter::color_mix(theme.accent, hex(0xFFFFFF, 1.0), 0.16);
        self.fill_linear_gradient_rounded(
            dc,
            dock.insert_rect[0],
            dock.insert_rect[1],
            dock.insert_rect[2],
            dock.insert_rect[3],
            14.0,
            (dock.insert_rect[0], dock.insert_rect[1]),
            (dock.insert_rect[0] + dock.insert_rect[2], dock.insert_rect[1] + 28.0),
            &[(0.0, cta_hi), (1.0, theme.accent)],
        );
        self.draw_ui_text(dc, brush, ui_small, "Insert", dock.insert_rect[0], dock.insert_rect[1], dock.insert_rect[0] + dock.insert_rect[2], dock.insert_rect[1] + 28.0, hex(0xFFFFFF, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);

        // Floating SV + Hue Color Studio Popover above Dock when toggled
        if ui.vault.ink.show_color_studio {
            let (panel, sv_rect, hue_rect) = Self::sketch_color_studio_rects(mx, my, mh);
            self.fill_rounded(dc, brush, panel[0] + 2.0, panel[1] + 6.0, panel[2], panel[3], 12.0, theme.shadow);
            self.fill_rounded(dc, brush, panel[0], panel[1], panel[2], panel[3], 12.0, theme.overlay_bg);
            self.stroke_rounded(dc, brush, panel[0], panel[1], panel[2], panel[3], 12.0, theme.overlay_border, 1.0);
            self.draw_top_glass_rim(dc, brush, panel[0], panel[1], panel[2], 12.0);
            let readout = format!("Custom Color  •  #{:06X}", ui.vault.ink.color_rgb);
            self.draw_ui_text(dc, brush, ui_micro, &readout, panel[0] + 12.0, panel[1] + 6.0, panel[0] + panel[2] - 12.0, panel[1] + 24.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
            draw_hsv_color_plane(self, dc, brush, sv_rect, hue_rect, ui.vault.ink.hsv_h, ui.vault.ink.hsv_s, ui.vault.ink.hsv_v, theme.border);
        }
    }

    pub(crate) fn lightbox_image_rect(iw: u32, ih: u32, width: f32, height: f32) -> [f32; 4] {
        let max_w = (width - 96.0).max(160.0);
        let max_h = (height - 136.0).max(160.0);
        let scale = (max_w / iw.max(1) as f32).min(max_h / ih.max(1) as f32).min(2.0);
        let dw = iw.max(1) as f32 * scale;
        let dh = ih.max(1) as f32 * scale;
        let dx = (width - dw) * 0.5;
        let dy = (height - 48.0 - dh) * 0.5;
        [dx, dy, dw, dh]
    }

    pub(crate) unsafe fn draw_image_lightbox_bitmap(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        ui: &UiSnapshot,
        width: f32,
        height: f32,
        lightbox: Option<&(windows::Win32::Graphics::Direct2D::ID2D1Bitmap1, u32, u32)>,
    ) {
        let hover = ui.hover_region;
        self.fill_rect(dc, brush, 0.0, 0.0, width, height, hex(0x000000, 0.78));
        if let Some((bmp, iw, ih)) = lightbox {
            let [dx, dy, dw, dh] = Self::lightbox_image_rect(*iw, *ih, width, height);
            dc.DrawBitmap(
                bmp,
                Some(&D2D_RECT_F { left: dx, top: dy, right: dx + dw, bottom: dy + dh }),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
            if ui.lightbox_crop_mode {
                let x0 = dx + ui.lightbox_crop[0].min(ui.lightbox_crop[2]).clamp(0.0, 0.96) * dw;
                let y0 = dy + ui.lightbox_crop[1].min(ui.lightbox_crop[3]).clamp(0.0, 0.96) * dh;
                let x1 = dx + ui.lightbox_crop[0].max(ui.lightbox_crop[2]).clamp(0.04, 1.0) * dw;
                let y1 = dy + ui.lightbox_crop[1].max(ui.lightbox_crop[3]).clamp(0.04, 1.0) * dh;
                let mask = hex(0x000000, 0.56);
                self.fill_rect(dc, brush, dx, dy, dw, (y0 - dy).max(0.0), mask);
                self.fill_rect(dc, brush, dx, y1, dw, (dy + dh - y1).max(0.0), mask);
                self.fill_rect(dc, brush, dx, y0, (x0 - dx).max(0.0), (y1 - y0).max(0.0), mask);
                self.fill_rect(dc, brush, x1, y0, (dx + dw - x1).max(0.0), (y1 - y0).max(0.0), mask);
                self.stroke_rounded(dc, brush, x0, y0, (x1 - x0).max(8.0), (y1 - y0).max(8.0), 2.0, hex(0xFFFFFF, 0.95), 2.0);
                if let Some(ref sfmt) = self.ui_micro_fmt {
                    self.draw_ui_text(dc, brush, sfmt, "Drag across photo to crop", dx, (dy - 24.0).max(40.0), dx + dw, (dy - 4.0).max(60.0), hex(0xFFFFFF, 0.92), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
            }
        }
        let by = height - 64.0;
        let bar_w = if ui.lightbox_crop_mode { 446.0 } else { 354.0 };
        let bx = (width - bar_w) * 0.5;
        self.fill_soft_shadow_rounded(dc, brush, bx, by, bar_w, 38.0, 19.0, 8.0);
        self.fill_elevated_surface(dc, brush, bx, by, bar_w, 38.0, 19.0, self.theme.overlay_bg, self.theme.overlay_border);
        self.draw_top_glass_rim(dc, brush, bx, by, bar_w, 19.0);
        if let Some(ref ui_small) = self.ui_small_fmt {
            let btns: Vec<(HitRegion, IconKind, &str, f32, f32, bool)> = if ui.lightbox_crop_mode {
                vec![
                    (HitRegion::LightboxCopy, IconKind::Copy, "Copy", bx + 6.0, 84.0, false),
                    (HitRegion::LightboxSave, IconKind::SaveAs, "Save As", bx + 92.0, 88.0, false),
                    (HitRegion::LightboxCropApply, IconKind::Check, "Apply Crop", bx + 182.0, 108.0, true),
                    (HitRegion::LightboxCropReset, IconKind::Undo, "Reset", bx + 292.0, 74.0, false),
                    (HitRegion::LightboxClose, IconKind::Close, "Done", bx + 368.0, 72.0, false),
                ]
            } else {
                vec![
                    (HitRegion::LightboxCopy, IconKind::Copy, "Copy", bx + 6.0, 86.0, false),
                    (HitRegion::LightboxSave, IconKind::SaveAs, "Save As", bx + 94.0, 90.0, false),
                    (HitRegion::LightboxCropToggle, IconKind::Crop, "Crop", bx + 186.0, 82.0, false),
                    (HitRegion::LightboxClose, IconKind::Close, "Close", bx + 270.0, 78.0, true),
                ]
            };
            for (reg, ico, lbl, x0, bw, accent) in btns {
                if hover == reg {
                    self.fill_rounded(dc, brush, x0, by + 4.0, bw, 30.0, 15.0, self.theme.overlay_hover);
                }
                let col = if accent { self.theme.accent } else { self.theme.text };
                draw_icon(dc, brush, rs, ico, x0 + 18.0, by + 19.0, 12.0, col, 1.35);
                self.draw_ui_text(dc, brush, ui_small, lbl, x0 + 26.0, by, x0 + bw - 6.0, by + 38.0, col, DWRITE_TEXT_ALIGNMENT_CENTER);
            }
        }
    }

    pub(crate) unsafe fn draw_modal_input_card(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        width: f32,
        ui: &UiSnapshot,
    ) {
        let theme = self.theme;
        let pw = 480.0f32.min(width - 40.0);
        let ph = 132.0;
        let px = (width - pw) * 0.5;
        let py = 74.0;

        self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 13.0, 10.0);
        self.fill_elevated_surface(dc, brush, px, py, pw, ph, 13.0, theme.overlay_bg, theme.overlay_border);
        self.draw_top_glass_rim(dc, brush, px, py, pw, 13.0);

        let Some(ref ui_card) = self.ui_card_title_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };

        let (ico, title, placeholder, hint, btn_label, is_pw) = match ui.overlay {
            OverlayKind::LockNote => (
                IconKind::Lock,
                "Lock Note",
                "Enter password…",
                "Enter a password to protect this note",
                "Lock",
                true,
            ),
            OverlayKind::UnlockNote => (
                IconKind::Lock,
                "Unlock Note",
                "Enter password…",
                "Enter your password to open",
                "Unlock",
                true,
            ),
            OverlayKind::NewFolder => (
                IconKind::FolderPlus,
                "New Folder",
                "Folder name…",
                "Creates a folder in your Notes library",
                "Create",
                false,
            ),
            OverlayKind::RenameFolder => (
                IconKind::Folder,
                "Rename Folder",
                "New folder name…",
                "Press Enter to rename folder",
                "Rename",
                false,
            ),
            OverlayKind::ImageCaption => (
                IconKind::Image,
                "Image Caption",
                "Describe or title this image…",
                "Shown cleanly with your image in notes & PDFs",
                "Save",
                false,
            ),
            _ => (
                IconKind::FileText,
                "Quick Note",
                "Write a quick note or reminder…",
                "Saves directly to your Notes",
                "Save",
                false,
            ),
        };

        draw_icon(dc, brush, rs, ico, px + 24.0, py + 24.0, 15.0, theme.accent, 1.4);
        self.draw_ui_text(dc, brush, ui_card, title, px + 38.0, py + 12.0, px + pw - 110.0, py + 36.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);

        if ui.overlay == OverlayKind::QuickCapture {
            let todo_on = ui.vault.quick_capture_todo;
            self.fill_rounded(dc, brush, px + pw - 96.0, py + 12.0, 80.0, 24.0, 12.0, if todo_on { theme.accent_soft } else { theme.input_bg });
            draw_icon(dc, brush, rs, IconKind::Tasks, px + pw - 82.0, py + 24.0, 12.0, if todo_on { theme.accent } else { theme.text_muted }, 1.25);
            self.draw_ui_text(dc, brush, ui_small, "Task", px + pw - 72.0, py + 12.0, px + pw - 22.0, py + 36.0, if todo_on { theme.accent } else { theme.text_secondary }, DWRITE_TEXT_ALIGNMENT_CENTER);
        }

        self.fill_rounded(dc, brush, px + 16.0, py + 46.0, pw - 32.0, 40.0, 8.0, theme.input_bg);
        self.stroke_rounded(dc, brush, px + 16.0, py + 46.0, pw - 32.0, 40.0, 8.0, D2D1_COLOR_F { a: 0.75, ..theme.accent }, 1.2);
        let masked: String;
        let disp = if ui.overlay_input.is_empty() {
            placeholder
        } else if is_pw {
            masked = "•".repeat(ui.overlay_input.chars().count());
            &masked
        } else {
            &ui.overlay_input
        };
        let col = if ui.overlay_input.is_empty() { theme.text_muted } else { theme.text };
        self.draw_ui_text(dc, brush, ui_card, disp, px + 28.0, py + 46.0, px + pw - 28.0, py + 86.0, col, DWRITE_TEXT_ALIGNMENT_LEADING);
        let caret_str = if is_pw { disp } else { ui.overlay_input.as_str() };
        self.draw_input_caret(dc, brush, ui_card, caret_str, px + 28.0, py + 46.0, py + 86.0, px + pw - 28.0, ui.caret_visible, theme.accent);

        self.draw_ui_text(dc, brush, ui_small, hint, px + 18.0, py + 94.0, px + pw - 186.0, py + 118.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
        let cancel_bg = if ui.hover_region == HitRegion::ModalCancel { theme.surface_hover } else { theme.input_bg };
        self.fill_rounded(dc, brush, px + pw - 178.0, py + 94.0, 74.0, 26.0, 13.0, cancel_bg);
        self.draw_ui_text(dc, brush, ui_small, "Cancel", px + pw - 178.0, py + 94.0, px + pw - 104.0, py + 120.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_CENTER);
        let cta_hi = crate::screen_painter::color_mix(theme.accent, hex(0xFFFFFF, 1.0), 0.16);
        self.fill_linear_gradient_rounded(
            dc,
            px + pw - 96.0,
            py + 94.0,
            80.0,
            26.0,
            13.0,
            (px + pw - 96.0, py + 94.0),
            (px + pw - 16.0, py + 120.0),
            &[(0.0, cta_hi), (1.0, theme.accent)],
        );
        self.draw_ui_text(dc, brush, ui_small, btn_label, px + pw - 96.0, py + 94.0, px + pw - 16.0, py + 120.0, hex(0xFFFFFF, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
    }

    pub(crate) unsafe fn draw_inline_popup(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        width: f32,
        height: f32,
        ui: &UiSnapshot,
    ) {
        if ui.popup.kind == EditorPopupKind::None {
            return;
        }
        let theme = self.theme;
        let Some(ref ui_small) = self.ui_small_fmt else { return };

        let rows: Vec<(IconKind, String, String)> = match ui.popup.kind {
            EditorPopupKind::Slash => filter_slash_options(&ui.popup.query)
                .into_iter()
                .take(8)
                .map(|(_, o)| (slash_icon(o.id), o.label.to_owned(), o.hint.to_owned()))
                .collect(),
            EditorPopupKind::WikiLink => filter_wikilinks(ui)
                .into_iter()
                .map(|(t, rel)| (IconKind::Notes, t, rel))
                .collect(),
            EditorPopupKind::None => Vec::new(),
        };
        if rows.is_empty() {
            return;
        }

        let pw = 286.0f32.min(width - 24.0);
        let row_h = 30.0;
        let ph = rows.len() as f32 * row_h + 14.0;
        let px = ui.popup.anchor_x.clamp(12.0, (width - pw - 12.0).max(12.0));
        let py = if ui.popup.anchor_y + ph + 10.0 < height - 24.0 {
            ui.popup.anchor_y + 6.0
        } else {
            (ui.popup.anchor_y - ph - 24.0).max(44.0)
        };

        self.fill_soft_shadow_rounded(dc, brush, px, py, pw, ph, 10.0, 8.0);
        self.fill_elevated_surface(dc, brush, px, py, pw, ph, 10.0, theme.overlay_bg, theme.overlay_border);
        self.draw_top_glass_rim(dc, brush, px, py, pw, 10.0);

        let sel = ui.popup.selected.min(rows.len() - 1);
        for (i, (icon, label, hint)) in rows.iter().enumerate() {
            let ry = py + 7.0 + i as f32 * row_h;
            if i == sel {
                self.fill_rounded(dc, brush, px + 6.0, ry, pw - 12.0, row_h - 2.0, 6.0, theme.accent_soft);
            }
            draw_icon(dc, brush, rs, *icon, px + 20.0, ry + (row_h - 2.0) * 0.5, 13.5, if i == sel { theme.accent } else { theme.text_secondary }, 1.25);
            self.draw_ui_text(dc, brush, ui_small, label, px + 34.0, ry, px + pw - 86.0, ry + row_h - 2.0, if i == sel { theme.text } else { theme.text_secondary }, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.draw_ui_text(dc, brush, ui_small, hint, px + pw - 84.0, ry, px + pw - 14.0, ry + row_h - 2.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);
        }
    }

    pub(crate) fn hit_test_modal_or_popover(
        &self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        ui: &UiSnapshot,
    ) -> Option<HitRegion> {
        let m = self.last_metrics;

        if ui.overlay == OverlayKind::ImageLightbox {
            let by = height - 64.0;
            if ui.lightbox_crop_mode {
                let bar_w = 446.0;
                let bx = (width - bar_w) * 0.5;
                if y >= by && y <= by + 38.0 && x >= bx && x <= bx + bar_w {
                    if x <= bx + 90.0 { return Some(HitRegion::LightboxCopy); }
                    if x <= bx + 180.0 { return Some(HitRegion::LightboxSave); }
                    if x <= bx + 290.0 { return Some(HitRegion::LightboxCropApply); }
                    if x <= bx + 366.0 { return Some(HitRegion::LightboxCropReset); }
                    return Some(HitRegion::LightboxClose);
                }
                if y < by - 8.0 && y > 48.0 && x >= 32.0 && x <= width - 32.0 {
                    return Some(HitRegion::OverlayBody);
                }
                return Some(HitRegion::LightboxClose);
            } else {
                let bar_w = 354.0;
                let bx = (width - bar_w) * 0.5;
                if y >= by && y <= by + 38.0 && x >= bx && x <= bx + bar_w {
                    if x <= bx + 92.0 { return Some(HitRegion::LightboxCopy); }
                    if x <= bx + 184.0 { return Some(HitRegion::LightboxSave); }
                    if x <= bx + 268.0 { return Some(HitRegion::LightboxCropToggle); }
                    return Some(HitRegion::LightboxClose);
                }
                return Some(HitRegion::LightboxClose);
            }
        }

        if ui.overlay == OverlayKind::SketchModal {
            let (mx, my, mw, mh, cx, cy, cw, ch) = Self::sketch_modal_bounds(width, height);
            if ui.vault.ink.show_color_studio {
                let (panel, sv_rect, hue_rect) = Self::sketch_color_studio_rects(mx, my, mh);
                if hit_in(x, y, panel) {
                    if hit_in(x, y, sv_rect) {
                        return Some(HitRegion::VaultInkSvSquare);
                    }
                    if hit_in(x, y, hue_rect) {
                        return Some(HitRegion::VaultInkHueBar);
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
            if x >= mx && x <= mx + mw && y >= my && y <= my + mh {
                let has_sel = !ui.vault.ink.selected_strokes.is_empty();
                let dock = Self::sketch_dock_geometry(mx, mw, my, mh, ui.vault.ink.recent_colors.len(), has_sel);
                if y >= dock.dy1 && y <= dock.dy1 + 30.0 {
                    if hit_in(x, y, dock.color_toggle) {
                        return Some(HitRegion::VaultInkColorToggle);
                    }
                    for ri in 0..dock.recent_count {
                        let sx = dock.recent_x0 + ri as f32 * 22.0;
                        if x >= sx && x <= sx + 21.0 {
                            return Some(HitRegion::VaultInkRecentColor(ri));
                        }
                    }
                    for ci in 0..dock.swatch_count {
                        let sx = dock.swatch_x0 + ci as f32 * 22.0;
                        if x >= sx && x <= sx + 21.0 {
                            return Some(HitRegion::VaultInkColor(ci));
                        }
                    }
                    if x >= dock.spec_rect[0] && x <= dock.spec_rect[0] + dock.spec_rect[2] && y >= dock.spec_rect[1] - 2.0 && y <= dock.spec_rect[1] + dock.spec_rect[3] + 2.0 {
                        return Some(HitRegion::VaultInkSpectrum);
                    }
                }
                if y >= dock.dy2 && y <= dock.dy2 + 30.0 {
                    if hit_in(x, y, dock.insert_rect) {
                        return Some(HitRegion::VaultInkEmbed);
                    }
                    if hit_in(x, y, dock.cancel_rect) {
                        return Some(HitRegion::VaultInkCancel);
                    }
                    for t in 0u8..7 {
                        let tx = dock.tool_x0 + t as f32 * dock.tool_step;
                        if x >= tx && x <= tx + dock.tool_w {
                            return Some(HitRegion::VaultInkTool(t));
                        }
                    }
                    if hit_in(x, y, dock.size_slider) {
                        return Some(HitRegion::VaultInkSizeSlider);
                    }
                    if hit_in(x, y, dock.opacity_slider) {
                        return Some(HitRegion::VaultInkOpacitySlider);
                    }
                    if hit_in(x, y, dock.snap_rect) {
                        return Some(HitRegion::VaultInkShapeToggle);
                    }
                    if hit_in(x, y, dock.paper_rect) {
                        return Some(HitRegion::VaultInkPaper);
                    }
                    if hit_in(x, y, dock.undo_rect) {
                        return Some(HitRegion::VaultInkUndo);
                    }
                    if hit_in(x, y, dock.redo_rect) {
                        return Some(HitRegion::VaultInkRedo);
                    }
                    if let Some(dr) = dock.del_sel_rect {
                        if hit_in(x, y, dr) {
                            return Some(HitRegion::VaultInkSelectionDelete);
                        }
                    }
                    if hit_in(x, y, dock.clear_rect) {
                        return Some(HitRegion::VaultInkClear);
                    }
                }
                if x >= cx && x <= cx + cw && y >= cy && y <= cy + ch {
                    return Some(HitRegion::VaultInkCanvas);
                }
                return Some(HitRegion::OverlayBody);
            }
            return Some(HitRegion::VaultInkCancel);
        }

        if matches!(
            ui.overlay,
            OverlayKind::QuickCapture
                | OverlayKind::LockNote
                | OverlayKind::UnlockNote
                | OverlayKind::NewFolder
                | OverlayKind::RenameFolder
                | OverlayKind::ImageCaption
        ) {
            let pw = 480.0f32.min(width - 40.0);
            let ph = 132.0;
            let px = (width - pw) * 0.5;
            let py = 74.0;
            if x >= px && x <= px + pw && y >= py && y <= py + ph {
                if ui.overlay == OverlayKind::QuickCapture && x >= px + pw - 96.0 && x <= px + pw - 16.0 && y >= py + 12.0 && y <= py + 36.0 {
                    return Some(HitRegion::QuickCaptureTodoToggle);
                }
                if y >= py + 94.0 && y <= py + 120.0 {
                    if x >= px + pw - 178.0 && x <= px + pw - 104.0 {
                        return Some(HitRegion::ModalCancel);
                    }
                    if x >= px + pw - 96.0 && x <= px + pw - 16.0 {
                        return Some(HitRegion::QuickCaptureSubmit);
                    }
                }
                return Some(HitRegion::OverlayBody);
            }
        }

        if ui.context_menu.open && !ui.context_menu.items.is_empty() {
            let (px, py, pw, ph, rows) = Self::context_menu_bounds(ui, width, height);
            if x >= px && x <= px + pw && y >= py && y <= py + ph {
                for (slot, (dy, rh)) in rows.iter().enumerate() {
                    if y >= py + dy && y < py + dy + rh {
                        if ui.context_menu.items[slot].action_id == "---" {
                            return Some(HitRegion::OverlayBody);
                        }
                        return Some(HitRegion::ContextMenuRow(slot));
                    }
                }
                return Some(HitRegion::OverlayBody);
            }
        }

        match ui.popover {
            PopoverKind::ShareMenu => {
                let pw = 236.0;
                let row_h = 32.0;
                let ph = 8.0 * row_h + 12.0;
                let px = (m.share_btn[0] + m.share_btn[2] - pw).clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = m.share_btn[1] + m.share_btn[3] + 6.0;
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    let slot = ((y - (py + 6.0)) / row_h).floor() as usize;
                    return Some(match slot {
                        0 => HitRegion::SharePrint,
                        1 => HitRegion::ShareExportPdf,
                        2 => HitRegion::ShareCopyImage,
                        3 => HitRegion::ShareSaveImage,
                        4 => HitRegion::ShareSaveDoc,
                        5 => HitRegion::ShareCopyText,
                        6 => HitRegion::ShareBacklinks,
                        _ => HitRegion::ShareHistory,
                    });
                }
            }
            PopoverKind::MoveFolder => {
                let total_f = ui.vault.folders.len();
                let visible_f = total_f.min(11);
                let scroll_start = ui.move_folder_scroll.min(total_f.saturating_sub(visible_f));
                let count = 1 + visible_f;
                let pw = 220.0;
                let row_h = 30.0;
                let ph = 28.0 + count as f32 * row_h + 8.0;
                let anchor_r = if m.folder_btn[2] > 0.0 {
                    m.folder_btn[0] + m.folder_btn[2] - pw
                } else {
                    m.vault_w + m.primary.w - pw - 16.0
                };
                let px = anchor_r.clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = if m.folder_btn[2] > 0.0 {
                    m.folder_btn[1] + m.folder_btn[3] + 6.0
                } else {
                    m.editor_top + m.action_bar_h + 6.0
                };
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    if y >= py + 30.0 {
                        let slot = ((y - (py + 30.0)) / row_h).floor() as usize;
                        if slot == 0 {
                            return Some(HitRegion::MoveFolderItem(usize::MAX));
                        }
                        let f_idx = scroll_start + slot - 1;
                        if slot - 1 < visible_f && f_idx < total_f {
                            return Some(HitRegion::MoveFolderItem(f_idx));
                        }
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
            PopoverKind::ActionOverflow => {
                let pw = 258.0;
                let row_h = 24.0;
                let count = ACTION_OVERFLOW_ITEMS.len();
                let ph = count as f32 * row_h + 12.0;
                let anchor_x = if m.overflow_btn[2] > 0.0 { m.overflow_btn[0] } else { m.vault_w + 14.0 };
                let px = anchor_x.clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = (m.editor_top + m.action_bar_h + 4.0)
                    .min((height - ph - 8.0).max(m.editor_top + 4.0));
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    if y >= py + 6.0 {
                        let slot = ((y - (py + 6.0)) / row_h).floor() as usize;
                        if slot < count {
                            return Some(HitRegion::ActionOverflowItem(slot as u8));
                        }
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
            PopoverKind::TextColorMenu => {
                let count = crate::editor_state::TEXT_COLOR_PALETTE.len();
                let pw = 186.0;
                let row_h = 28.0;
                let ph = 28.0 + (count + 1) as f32 * row_h + 12.0;
                let anchor_x = if m.text_color_btn[2] > 0.0 {
                    m.text_color_btn[0]
                } else if m.overflow_btn[2] > 0.0 {
                    m.overflow_btn[0]
                } else {
                    m.vault_w + 180.0
                };
                let px = anchor_x.clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = m.editor_top + m.action_bar_h + 4.0;
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    if y >= py + 28.0 {
                        let reset_y = py + 28.0 + count as f32 * row_h + 4.0;
                        if y >= reset_y && y < reset_y + row_h {
                            return Some(HitRegion::TextColorOption(count));
                        }
                        let slot = ((y - (py + 28.0)) / row_h).floor() as usize;
                        if slot < count {
                            return Some(HitRegion::TextColorOption(slot));
                        }
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
            PopoverKind::TemplateMenu => {
                let custom_n = ui.vault.templates.len().min(12);
                let total_rows = 3 + custom_n;
                let extra_sep = if custom_n > 0 { 8.0 } else { 0.0 };
                let pw = 236.0;
                let row_h = 30.0;
                let ph = 28.0 + total_rows as f32 * row_h + extra_sep + 8.0;
                let anchor_x = if m.insert_btn[2] > 0.0 {
                    m.insert_btn[0]
                } else if m.overflow_btn[2] > 0.0 {
                    m.overflow_btn[0]
                } else {
                    m.vault_w + 14.0
                };
                let px = anchor_x.clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = m.editor_top + m.action_bar_h + 4.0;
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    let mut ry = py + 28.0;
                    for slot in 0..3 {
                        if y >= ry && y < ry + row_h {
                            return Some(HitRegion::TemplateOption(slot));
                        }
                        ry += row_h;
                    }
                    if custom_n > 0 {
                        ry += 8.0;
                        for i in 0..custom_n {
                            if y >= ry && y < ry + row_h {
                                return Some(HitRegion::TemplateOption(3 + i));
                            }
                            ry += row_h;
                        }
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
            PopoverKind::BacklinksMenu => {
                let rows = ui.backlinks.len().min(10);
                let pw = 320.0;
                let row_h = 46.0;
                let ph = 34.0 + rows.max(1) as f32 * row_h + 10.0;
                let px = (m.share_btn[0] + m.share_btn[2] - pw).clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = m.editor_top + m.action_bar_h + 4.0;
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    if !ui.backlinks.is_empty() && y >= py + 32.0 {
                        let slot = ((y - (py + 32.0)) / row_h).floor() as usize;
                        if slot < rows {
                            return Some(HitRegion::BacklinkOption(slot));
                        }
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
            PopoverKind::HistoryMenu => {
                let rows = ui.history_entries.len().min(12);
                let pw = 300.0;
                let row_h = 34.0;
                let ph = 34.0 + rows.max(1) as f32 * row_h + 10.0;
                let px = (m.share_btn[0] + m.share_btn[2] - pw).clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = m.editor_top + m.action_bar_h + 4.0;
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    if y >= py + 32.0 {
                        let slot = ((y - (py + 32.0)) / row_h).floor() as usize;
                        if let Some(entry) = ui.history_entries.get(slot) {
                            return Some(HitRegion::HistoryOption(entry.id));
                        }
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
            PopoverKind::ThemeMenu => {
                let themes = slate_core::ThemeId::ALL;
                let pw = 192.0;
                let row_h = 28.0;
                let ph = 30.0 + themes.len() as f32 * row_h + 8.0;
                let px = (m.theme_btn[0] + m.theme_btn[2] - pw).clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = m.theme_btn[1] + m.theme_btn[3] + 6.0;
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    if y >= py + 30.0 {
                        let slot = ((y - (py + 30.0)) / row_h).floor() as usize;
                        if slot < themes.len() {
                            return Some(HitRegion::ThemeOption(slot));
                        }
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
            PopoverKind::TablePicker => {
                let cell = 22.0;
                let gap = 4.0;
                let pw = 24.0 + 8.0 * cell + 7.0 * gap;
                let ph = 38.0 + 6.0 * cell + 5.0 * gap + 14.0;
                let anchor_x = if m.table_btn[2] > 0.0 {
                    m.table_btn[0]
                } else if m.overflow_btn[2] > 0.0 {
                    m.overflow_btn[0]
                } else {
                    m.vault_w + 14.0
                };
                let px = anchor_x.clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = m.editor_top + m.action_bar_h + 4.0;
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    let gx0 = px + 12.0;
                    let gy0 = py + 34.0;
                    if x >= gx0 && y >= gy0 {
                        let c = ((x - gx0) / (cell + gap)).floor() as usize + 1;
                        let r = ((y - gy0) / (cell + gap)).floor() as usize + 1;
                        if (1..=8).contains(&c) && (1..=6).contains(&r) {
                            return Some(HitRegion::TableGridPick(c, r));
                        }
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
            PopoverKind::InsertMenu => {
                let pw = 212.0;
                let row_h = 33.0;
                let ph = 6.0 * row_h + 18.0;
                let anchor_x = if m.insert_btn[2] > 0.0 {
                    m.insert_btn[0]
                } else if m.overflow_btn[2] > 0.0 {
                    m.overflow_btn[0]
                } else {
                    m.vault_w + 14.0
                };
                let px = anchor_x.clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = m.editor_top + m.action_bar_h + 4.0;
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    let mut ry = py + 6.0;
                    for i in 0u8..6 {
                        if i == 2 { ry += 6.0; }
                        if y >= ry && y < ry + row_h {
                            return Some(HitRegion::InsertOption(i));
                        }
                        ry += row_h;
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
            PopoverKind::TextStyleMenu => {
                let styles = 7usize;
                let pw = 186.0;
                let row_h = 31.0;
                let ph = styles as f32 * row_h + 12.0;
                let anchor_x = if m.text_style_btn[2] > 0.0 { m.text_style_btn[0] } else { m.vault_w + 14.0 };
                let px = anchor_x.clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = m.editor_top + m.action_bar_h + 4.0;
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    if y >= py + 6.0 {
                        let slot = ((y - (py + 6.0)) / row_h).floor() as usize;
                        if slot < styles {
                            return Some(HitRegion::TextStyleOption(slot as u8));
                        }
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
            PopoverKind::NoteStyle => {
                let pw = 308.0;
                let ph = 376.0;
                let anchor_x = if m.style_btn[2] > 0.0 {
                    m.style_btn[0]
                } else if m.overflow_btn[2] > 0.0 {
                    m.overflow_btn[0]
                } else {
                    m.vault_w + 14.0
                };
                let px = anchor_x.clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = m.editor_top + m.action_bar_h + 4.0;
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    let ry = py + 324.0;
                    if y >= ry + 4.0 && y <= ry + 32.0 {
                        if x >= px + 16.0 && x <= px + 48.0 {
                            return Some(HitRegion::NoteFontDown);
                        }
                        if x >= px + 52.0 && x <= px + 84.0 {
                            return Some(HitRegion::NoteFontUp);
                        }
                        for si in 0u8..3 {
                            let bx = px + 96.0 + si as f32 * 66.0;
                            if x >= bx && x <= bx + 62.0 {
                                return Some(HitRegion::NoteLineSpacing(si));
                            }
                        }
                    }
                    let y0 = py + 32.0;
                    if y >= y0 && y <= y0 + 148.0 {
                        let col = ((x - (px + 16.0)) / 71.0).floor() as isize;
                        let row = ((y - y0) / 74.0).floor() as isize;
                        if (0..4).contains(&col) && (0..2).contains(&row) {
                            return Some(HitRegion::StyleTemplate((row * 4 + col) as u8));
                        }
                    }
                    let sy0 = py + 210.0;
                    if y >= sy0 && y <= sy0 + 100.0 {
                        let col = ((x - (px + 16.0)) / 56.0).floor() as isize;
                        let row = ((y - sy0) / 52.0).floor() as isize;
                        if (0..5).contains(&col) && (0..2).contains(&row) {
                            let idx = row * 5 + col;
                            if (0..10).contains(&idx) {
                                return Some(HitRegion::StyleTint(idx as u8));
                            }
                        }
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
            PopoverKind::PdfColorPicker => {
                let ([px, py, pw, ph], sv_rect, hue_rect, op_rect) =
                    Self::pdf_picker_plane_rects(&m, width);
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    if hit_in(x, y, sv_rect) {
                        return Some(HitRegion::PdfSvSquare);
                    }
                    if hit_in(x, y, hue_rect) {
                        return Some(HitRegion::PdfHueBar);
                    }
                    if hit_in(x, y, op_rect) {
                        return Some(HitRegion::PdfOpacityBar);
                    }
                    if y >= py + 166.0 && y <= py + 190.0 {
                        for i in 0..6 {
                            let cx = px + 24.0 + i as f32 * 38.0;
                            if (x - cx).abs() <= 13.0 {
                                return Some(HitRegion::PdfRecentColor(i));
                            }
                        }
                    }
                    if y >= py + 208.0 && y <= py + 234.0 {
                        for i in 0..6 {
                            let cx = px + 24.0 + i as f32 * 38.0;
                            if (x - cx).abs() <= 13.0 {
                                return Some(HitRegion::PdfPickerSwatch(i));
                            }
                        }
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
            PopoverKind::VertTabsMenu => {
                let rec_count = ui.recently_closed.len().min(6);
                let rec_rows_h = if rec_count == 0 { 28.0 } else { rec_count as f32 * 34.0 };
                let pw = 258.0;
                let ph = 118.0 + rec_rows_h;
                let px = 8.0f32.clamp(8.0, (width - pw - 8.0).max(8.0));
                let py = m.editor_top + 36.0;
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    let ry1 = py + 8.0;
                    if y >= ry1 && y <= ry1 + 32.0 {
                        return Some(HitRegion::VertTabsTurnOff);
                    }
                    let sy = ry1 + 43.0;
                    if y >= sy && y <= sy + 32.0 {
                        return Some(HitRegion::VertTabsSearch);
                    }
                    let list_y = sy + 64.0;
                    if rec_count > 0 && y >= list_y {
                        let slot = ((y - list_y) / 34.0).floor() as usize;
                        if slot < rec_count {
                            return Some(HitRegion::ReopenClosedTab(slot));
                        }
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
            PopoverKind::None => {}
        }

        if ui.popup.kind != EditorPopupKind::None {
            let count = match ui.popup.kind {
                EditorPopupKind::Slash => filter_slash_options(&ui.popup.query).len().min(8),
                EditorPopupKind::WikiLink => filter_wikilinks(ui).len().min(8),
                EditorPopupKind::None => 0,
            };
            if count > 0 {
                let pw = 286.0f32.min(width - 24.0);
                let row_h = 30.0;
                let ph = count as f32 * row_h + 14.0;
                let px = ui.popup.anchor_x.clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = if ui.popup.anchor_y + ph + 10.0 < height - 24.0 {
                    ui.popup.anchor_y + 6.0
                } else {
                    (ui.popup.anchor_y - ph - 24.0).max(44.0)
                };
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    if y >= py + 7.0 {
                        let slot = ((y - (py + 7.0)) / row_h) as usize;
                        if slot < count {
                            return Some(HitRegion::PopupRow(slot));
                        }
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
        }
        None
    }
}
