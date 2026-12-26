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

pub(crate) const ACTION_BAR_H: f32 = 44.0;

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
) -> (Vec<ActionBtn>, [f32; 4], [f32; 4], [f32; 4], [f32; 4], [f32; 4]) {
    let mut btns = Vec::with_capacity(24);
    let by = y + 7.0;
    let bh = 30.0;

    let mut right_btns = Vec::with_capacity(4);
    let mut rx = x1 - 10.0;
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
    if rx - fw > x0 + 140.0 {
        rx -= fw;
        folder_rect = [rx, by, fw, bh];
        right_btns.push(ActionBtn {
            rect: folder_rect,
            region: HitRegion::FmtFolderBtn,
            label: "",
            icon: Some(IconKind::Folder),
        });
    }

    let mut lx = x0 + 12.0;
    let limit = rx - 6.0;
    let mut text_style_rect = [0.0; 4];
    let mut table_rect = [0.0; 4];
    let mut insert_rect = [0.0; 4];
    let mut style_rect = [0.0; 4];

    let ts_w = 74.0;
    if lx + ts_w <= limit {
        text_style_rect = [lx, by, ts_w, bh];
        btns.push(ActionBtn {
            rect: text_style_rect,
            region: HitRegion::FmtTextStyleBtn,
            label: "",
            icon: Some(IconKind::Heading),
        });
        lx += ts_w + 5.0;
    }

    let fmt_items: [(&str, Option<IconKind>, f32, HitRegion); 9] = [
        ("", Some(IconKind::Bold), 24.0, HitRegion::FmtBold),
        ("", Some(IconKind::Italic), 24.0, HitRegion::FmtItalic),
        ("Hi", None, 23.0, HitRegion::FmtHighlight),
        ("", Some(IconKind::Bullet), 24.0, HitRegion::FmtBullet),
        ("", Some(IconKind::NumberedList), 24.0, HitRegion::FmtNumbered),
        ("", Some(IconKind::Tasks), 24.0, HitRegion::FmtChecklist),
        ("", Some(IconKind::Quote), 24.0, HitRegion::FmtQuote),
        ("", Some(IconKind::Table), 24.0, HitRegion::FmtTable),
        ("", Some(IconKind::Divider), 22.0, HitRegion::FmtDivider),
    ];
    for (lbl, ico, bw, reg) in fmt_items {
        if lx + bw > limit {
            break;
        }
        let r = [lx, by, bw, bh];
        if reg == HitRegion::FmtTable {
            table_rect = r;
        }
        btns.push(ActionBtn {
            rect: r,
            region: reg,
            label: lbl,
            icon: ico,
        });
        let extra_gap = if matches!(reg, HitRegion::FmtHighlight | HitRegion::FmtDivider) { 6.0 } else { 2.0 };
        lx += bw + extra_gap;
    }

    lx += 4.0;
    let ins_lbl = if voice_recording { "Stop Rec" } else { "Insert" };
    let ins_w = if voice_recording { 88.0 } else { 60.0 };
    if lx + ins_w <= limit {
        insert_rect = [lx, by, ins_w, bh];
        btns.push(ActionBtn {
            rect: insert_rect,
            region: HitRegion::FmtInsertBtn,
            label: ins_lbl,
            icon: Some(if voice_recording { IconKind::Stop } else { IconKind::Plus }),
        });
        lx += ins_w + 4.0;
    }
    let sty_w = 50.0;
    if lx + sty_w <= limit {
        style_rect = [lx, by, sty_w, bh];
        btns.push(ActionBtn {
            rect: style_rect,
            region: HitRegion::FmtNoteStyle,
            label: "Style",
            icon: None,
        });
    }

    btns.extend(right_btns);
    (btns, text_style_rect, folder_rect, table_rect, insert_rect, style_rect)
}

/// Shared anchor geometry for `TextStyleMenu`, `MoveFolder`, `TablePicker`, `InsertMenu`, and `NoteStyle` popovers.
pub(crate) fn layout_action_bar_anchors(
    x0: f32,
    x1: f32,
    y: f32,
    folder_lbl: &str,
    voice_recording: bool,
) -> ([f32; 4], [f32; 4], [f32; 4], [f32; 4], [f32; 4]) {
    let (_, ts, f, t, ins, sty) = layout_action_buttons(x0, x1, y, folder_lbl, voice_recording);
    (ts, f, t, ins, sty)
}

#[derive(Default)]
struct LineActiveFlags {
    style_idx: u8,
    bold: bool,
    italic: bool,
    highlight: bool,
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
    let tr = lt.trim_start();
    if tr.starts_with("# ") {
        f.style_idx = 0;
    } else if tr.starts_with("###### ") {
        f.style_idx = 1;
    } else if tr.starts_with("## ") {
        f.style_idx = 2;
    } else if tr.starts_with("### ") {
        f.style_idx = 3;
    } else if tr.starts_with("#### ") {
        f.style_idx = 4;
    } else if tr.starts_with("##### ") {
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
    f.bold = b;
    f.italic = i;
    f.highlight = hi;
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
        HitRegion::TitleStickyBtn => "Pop Out Desktop Sticky Note (Ctrl+Alt+D)",
        HitRegion::FmtTextStyleBtn => "Text Style (Title / Heading / Body)",
        HitRegion::FmtBold => "Bold (Ctrl+B)",
        HitRegion::FmtItalic => "Italic (Ctrl+I)",
        HitRegion::FmtHighlight => "Highlight",
        HitRegion::FmtBullet => "Bullet List",
        HitRegion::FmtNumbered => "Numbered List",
        HitRegion::FmtChecklist => "Checklist",
        HitRegion::FmtQuote => "Quote Block",
        HitRegion::FmtTable => "Insert Table…",
        HitRegion::FmtDivider => "Horizontal Line",
        HitRegion::FmtInsertBtn => "Insert (PDF, Photo, Voice, Sketch, Sticky)",
        HitRegion::FmtNoteStyle => "Note Style (Templates & Colors)",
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

        self.fill_rect(dc, brush, x0, y, x1 - x0, h, theme.sheet_bg);
        self.fill_rect(
            dc,
            brush,
            x0,
            y + h - 1.0,
            (x1 - x0).max(0.0),
            1.0,
            theme.border_subtle,
        );

        let Some(ref ui_small) = self.ui_small_fmt else { return };
        let Some(ref ui_bold) = self.ui_bold_fmt else { return };
        let folder_lbl = active_folder_label(tab, vault_root);
        let meta = ui.vault.active_note_meta.as_ref();
        let pinned = meta.map(|m| m.pinned).unwrap_or(false);
        let encrypted = meta.map(|m| m.encrypted).unwrap_or(false);

        let active_flags = current_line_active_flags(tab);
        let (btns, _, _, _, _, _) = layout_action_buttons(x0, x1, y, &folder_lbl, ui.vault.voice_recording);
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
                    self.draw_ui_text(dc, brush, ui_small, "Style", bx + 4.0, by, bx + bw - 12.0, by + bh, fg, DWRITE_TEXT_ALIGNMENT_CENTER);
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
                        HitRegion::FmtHighlight => active_flags.highlight || ui.pending_highlight,
                        HitRegion::FmtBullet => active_flags.bullet,
                        HitRegion::FmtNumbered => active_flags.numbered,
                        HitRegion::FmtChecklist => active_flags.task,
                        HitRegion::FmtQuote => active_flags.quote,
                        HitRegion::FmtTable => ui.popover == PopoverKind::TablePicker,
                        HitRegion::FmtNoteStyle => ui.page_style != "blank" || ui.popover == PopoverKind::NoteStyle,
                        _ => false,
                    };
                    if is_active {
                        self.fill_rounded(dc, brush, bx, by, bw, bh, 7.0, theme.accent_soft);
                    } else if is_hovered {
                        self.fill_rounded(dc, brush, bx, by, bw, bh, 7.0, theme.surface_hover);
                    }
                    let fg = if is_active { theme.accent } else { theme.text_secondary };
                    if let Some(ico) = b.icon {
                        draw_icon(dc, brush, rs, ico, bx + bw * 0.5, by + bh * 0.5, 14.0, fg, 1.35);
                    } else if !b.label.is_empty() {
                        let fmt = if matches!(b.region, HitRegion::FmtNoteStyle) { ui_small } else { ui_bold };
                        self.draw_ui_text(dc, brush, fmt, b.label, bx, by, bx + bw, by + bh, fg, DWRITE_TEXT_ALIGNMENT_CENTER);
                    }
                }
            }
            if matches!(b.region, HitRegion::FmtHighlight | HitRegion::FmtDivider) {
                self.fill_rect(dc, brush, bx + bw + 4.5, by + 6.0, 1.0, bh - 12.0, theme.border_subtle);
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
        if x < x0 || x > x1 {
            return None;
        }
        let folder_lbl = active_folder_label(tab, vault_root);
        let (btns, _, _, _, _, _) = layout_action_buttons(x0, x1, m.editor_top, &folder_lbl, ui.vault.voice_recording);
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
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let Some(ref ui_small) = self.ui_small_fmt else { return };
        let Some(ref ui_bold) = self.ui_bold_fmt else { return };
        let ui_micro = self.ui_micro_fmt.as_ref().unwrap_or(ui_small);

        match ui.popover {
            PopoverKind::None => {}
            PopoverKind::ShareMenu => {
                let pw = 224.0;
                let row_h = 34.0;
                let ph = 5.0 * row_h + 12.0;
                let sx = metrics.share_btn[0] + metrics.share_btn[2] - pw;
                let px = sx.clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.share_btn[1] + metrics.share_btn[3] + 6.0;

                self.fill_rounded(dc, brush, px + 2.0, py + 6.0, pw, ph, 10.0, theme.shadow);
                self.fill_rounded(dc, brush, px, py, pw, ph, 10.0, theme.overlay_bg);
                self.stroke_rounded(dc, brush, px, py, pw, ph, 10.0, theme.overlay_border, 1.0);

                let rows = [
                    (HitRegion::ShareExportPdf, IconKind::FilePdf, "Export as PDF…"),
                    (HitRegion::ShareCopyImage, IconKind::Copy, "Copy Note as Image"),
                    (HitRegion::ShareSaveImage, IconKind::Image, "Save Image As…"),
                    (HitRegion::ShareSaveDoc, IconKind::SaveAs, "Save Note As…"),
                    (HitRegion::ShareCopyText, IconKind::FileText, "Copy Plain Text"),
                ];
                for (i, (reg, ico, lbl)) in rows.iter().enumerate() {
                    let ry = py + 6.0 + i as f32 * row_h;
                    if ui.hover_region == *reg {
                        self.fill_rounded(dc, brush, px + 6.0, ry + 1.0, pw - 12.0, row_h - 2.0, 7.0, theme.overlay_hover);
                    }
                    draw_icon(dc, brush, rs, *ico, px + 20.0, ry + row_h * 0.5, 14.0, theme.accent, 1.3);
                    self.draw_ui_text(dc, brush, ui_small, lbl, px + 36.0, ry, px + pw - 12.0, ry + row_h, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                }
            }
            PopoverKind::MoveFolder => {
                let count = 1 + ui.vault.folders.len().min(9);
                let pw = 210.0;
                let row_h = 30.0;
                let ph = 28.0 + count as f32 * row_h + 8.0;
                let px = (metrics.folder_btn[0] + metrics.folder_btn[2] - pw)
                    .clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.folder_btn[1] + metrics.folder_btn[3] + 6.0;

                self.fill_rounded(dc, brush, px + 2.0, py + 6.0, pw, ph, 10.0, theme.shadow);
                self.fill_rounded(dc, brush, px, py, pw, ph, 10.0, theme.overlay_bg);
                self.stroke_rounded(dc, brush, px, py, pw, ph, 10.0, theme.overlay_border, 1.0);
                self.draw_ui_text(dc, brush, ui_bold, "Move to Folder", px + 14.0, py + 6.0, px + pw - 12.0, py + 28.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

                let ry0 = py + 30.0;
                if ui.hover_region == HitRegion::MoveFolderItem(usize::MAX) {
                    self.fill_rounded(dc, brush, px + 6.0, ry0 + 1.0, pw - 12.0, row_h - 2.0, 6.0, theme.overlay_hover);
                }
                draw_icon(dc, brush, rs, IconKind::Notes, px + 20.0, ry0 + row_h * 0.5, 13.0, theme.accent, 1.3);
                self.draw_ui_text(dc, brush, ui_small, "All Notes (Root)", px + 34.0, ry0, px + pw - 12.0, ry0 + row_h, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);

                for (i, f) in ui.vault.folders.iter().take(9).enumerate() {
                    let ry = ry0 + (i + 1) as f32 * row_h;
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

                self.fill_rounded(dc, brush, px + 2.0, py + 8.0, pw, ph, 12.0, theme.shadow);
                self.fill_rounded(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg);
                self.stroke_rounded(dc, brush, px, py, pw, ph, 12.0, theme.overlay_border, 1.0);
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
                let anchor_x = if metrics.table_btn[2] > 0.0 { metrics.table_btn[0] } else { metrics.vault_w + 260.0 };
                let px = anchor_x.clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.editor_top + metrics.action_bar_h + 4.0;

                self.fill_rounded(dc, brush, px + 2.0, py + 8.0, pw, ph, 12.0, theme.shadow);
                self.fill_rounded(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg);
                self.stroke_rounded(dc, brush, px, py, pw, ph, 12.0, theme.overlay_border, 1.0);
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
                let anchor_x = if metrics.insert_btn[2] > 0.0 { metrics.insert_btn[0] } else { metrics.vault_w + 300.0 };
                let px = anchor_x.clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.editor_top + metrics.action_bar_h + 4.0;

                self.fill_rounded(dc, brush, px + 2.0, py + 8.0, pw, ph, 12.0, theme.shadow);
                self.fill_rounded(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg);
                self.stroke_rounded(dc, brush, px, py, pw, ph, 12.0, theme.overlay_border, 1.0);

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

                self.fill_rounded(dc, brush, px + 2.0, py + 8.0, pw, ph, 12.0, theme.shadow);
                self.fill_rounded(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg);
                self.stroke_rounded(dc, brush, px, py, pw, ph, 12.0, theme.overlay_border, 1.0);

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
                // Samsung Notes–style Page Template Gallery (8 visual templates in 4x2 grid + 8 Paper Tints)
                let pw = 296.0;
                let ph = 282.0;
                let anchor_x = if metrics.style_btn[2] > 0.0 { metrics.style_btn[0] } else { metrics.vault_w + 360.0 };
                let px = anchor_x.clamp(12.0, (ui.width - pw - 12.0).max(12.0));
                let py = metrics.editor_top + metrics.action_bar_h + 4.0;

                self.fill_rounded(dc, brush, px + 2.0, py + 8.0, pw, ph, 14.0, theme.shadow);
                self.fill_rounded(dc, brush, px, py, pw, ph, 14.0, theme.overlay_bg);
                self.stroke_rounded(dc, brush, px, py, pw, ph, 14.0, theme.overlay_border, 1.0);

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
                let cw = 60.0;
                let ch = 48.0;
                let cgap = 8.0;
                let cx0 = px + 16.0;
                for (i, (id, lbl)) in tpls.iter().enumerate() {
                    let col_i = i % 4;
                    let row_i = i / 4;
                    let cx = cx0 + col_i as f32 * (cw + cgap);
                    let cy = py + 32.0 + row_i as f32 * 76.0;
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
                                let lx = cx + k as f32 * 12.0;
                                self.fill_rect(dc, brush, lx, cy + 6.0, 1.0, ch - 12.0, theme.dot_grid);
                            }
                        }
                        "dots" => {
                            brush.SetColor(&theme.dot_grid);
                            for ry in 1..4 {
                                for rx in 1..5 {
                                    let dx = cx + rx as f32 * 12.0;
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
                    self.draw_ui_text(dc, brush, ui_small, lbl, cx, cy + ch + 2.0, cx + cw, cy + ch + 20.0, if active { theme.accent } else { theme.text_secondary }, DWRITE_TEXT_ALIGNMENT_CENTER);
                }

                self.draw_ui_text(dc, brush, ui_bold, "Paper color", px + 14.0, py + 190.0, px + pw - 14.0, py + 208.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                let tints: [(&str, u32); 8] = [
                    ("default", 0xFFFFFF),
                    ("cream", 0xFFF7D6),
                    ("yellow", 0xFEF08A),
                    ("sky", 0xE7F3FF),
                    ("sage", 0xE6F7EE),
                    ("rose", 0xFDECEF),
                    ("lavender", 0xF3E8FF),
                    ("slate", 0x222630),
                ];
                let sx0 = px + 16.0;
                let sy0 = py + 220.0;
                for (i, (tid, rgb)) in tints.iter().enumerate() {
                    let cx = sx0 + i as f32 * 33.5 + 13.0;
                    let cy = sy0 + 16.0;
                    let active = ui.sheet_tint == *tid;
                    let col = if *tid == "default" { theme.sheet_bg } else { hex(*rgb, 1.0) };
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    brush.SetColor(&col);
                    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 12.0, radiusY: 12.0 }, brush);
                    brush.SetColor(&if active { theme.accent } else { theme.border });
                    dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 12.0, radiusY: 12.0 }, brush, if active { 2.0 } else { 1.0 }, None);
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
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

                self.fill_rounded(dc, brush, px + 2.0, py + 8.0, pw, ph, 12.0, theme.shadow);
                self.fill_rounded(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg);
                self.stroke_rounded(dc, brush, px, py, pw, ph, 12.0, theme.overlay_border, 1.0);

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

        self.fill_rounded(dc, brush, px + 2.0, py + 6.0, pw, ph, 10.0, theme.shadow);
        self.fill_rounded(dc, brush, px, py, pw, ph, 10.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, px, py, pw, ph, 10.0, theme.overlay_border, 1.0);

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

    pub(crate) fn sketch_modal_bounds(width: f32, height: f32) -> (f32, f32, f32, f32, f32, f32, f32, f32) {
        let mw = (width - 56.0).clamp(620.0, 1100.0);
        let mh = (height - 56.0).clamp(430.0, 720.0);
        let mx = (width - mw) * 0.5;
        let my = (height - mh) * 0.5;
        let cx = mx + 18.0;
        let cy = my + 52.0;
        let cw = mw - 36.0;
        let ch = mh - 144.0;
        (mx, my, mw, mh, cx, cy, cw, ch)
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

        let Some(ref ui_card) = self.ui_card_title_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };
        self.draw_ui_text(dc, brush, ui_card, "Sketch Studio", mx + 22.0, my + 14.0, mx + 220.0, my + 40.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
        let tool_name = match ui.vault.ink.tool {
            crate::ink_store::InkTool::Pen => "Monoline Pen",
            crate::ink_store::InkTool::Fountain => "Fountain Pen",
            crate::ink_store::InkTool::Pencil => "Pencil",
            crate::ink_store::InkTool::Brush => "Brush",
            crate::ink_store::InkTool::Highlighter => "Highlighter",
            crate::ink_store::InkTool::Eraser => "Eraser",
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
        let snap_lbl = if ui.vault.ink.auto_shape { "  •  Snap ON" } else { "" };
        let subtitle = format!("{tool_name}  •  {paper_name}{snap_lbl}  •  {} strokes", ui.vault.ink.strokes.len());
        self.draw_ui_text(dc, brush, ui_small, &subtitle, mx + mw - 380.0, my + 16.0, mx + mw - 22.0, my + 38.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);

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
        self.draw_page_template(dc, brush, ps_key, cx, cy, cw, ch);

        dc.PushAxisAlignedClip(&D2D_RECT_F { left: cx + 2.0, top: cy + 2.0, right: cx + cw - 2.0, bottom: cy + ch - 2.0 }, D2D1_ANTIALIAS_MODE_ALIASED);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        for s in ui.vault.ink.strokes.iter().chain(ui.vault.ink.active_stroke.iter()) {
            self.draw_ink_polyline(dc, brush, rs, &s.points, cx, cy, 1.0, 1.0, hex(s.color_rgb, s.alpha), s.width);
        }
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        dc.PopAxisAlignedClip();

        let dy1 = my + mh - 82.0;
        let mut tx = mx + 18.0;
        let tools = [
            (0u8, IconKind::Sketch),
            (1, IconKind::FountainPen),
            (2, IconKind::Pencil),
            (3, IconKind::PaintBrush),
            (4, IconKind::Bold),
            (5, IconKind::Eraser),
        ];
        for (idx, icon) in tools {
            let active = ui.vault.ink.tool as u8 == idx;
            self.fill_rounded(dc, brush, tx, dy1, 28.0, 28.0, 7.0, if active { theme.accent_soft } else { theme.input_bg });
            draw_icon(dc, brush, rs, icon, tx + 14.0, dy1 + 14.0, 13.5, if active { theme.accent } else { theme.text_secondary }, 1.3);
            tx += 31.0;
        }
        tx += 8.0;
        for (sid, lbl) in [(0u8, "XS"), (1, "S"), (2, "M"), (3, "L"), (4, "XL")] {
            let active = ui.vault.ink.stroke_size == sid;
            self.fill_rounded(dc, brush, tx, dy1, 24.0, 28.0, 6.0, if active { theme.accent_soft } else { theme.input_bg });
            self.draw_ui_text(dc, brush, ui_small, lbl, tx, dy1, tx + 24.0, dy1 + 28.0, if active { theme.accent } else { theme.text_secondary }, DWRITE_TEXT_ALIGNMENT_CENTER);
            tx += 26.0;
        }
        tx += 8.0;
        for &rgb in INK_PALETTE {
            let active = ui.vault.ink.color_rgb == rgb;
            let cxd = tx + 9.0;
            let cyd = dy1 + 14.0;
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            if active {
                brush.SetColor(&theme.text);
                dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cxd, cyd), radiusX: 8.5, radiusY: 8.5 }, brush, 1.4, None);
            }
            brush.SetColor(&hex(rgb, 1.0));
            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cxd, cyd), radiusX: 5.8, radiusY: 5.8 }, brush);
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            tx += 20.0;
        }

        let dy2 = my + mh - 46.0;
        let mut bx = mx + 18.0;
        let snap_bg = if ui.vault.ink.auto_shape { theme.accent_soft } else { theme.input_bg };
        let snap_fg = if ui.vault.ink.auto_shape { theme.accent } else { theme.text_secondary };
        self.fill_rounded(dc, brush, bx, dy2, 54.0, 28.0, 7.0, snap_bg);
        self.draw_ui_text(dc, brush, ui_small, "Snap", bx, dy2, bx + 54.0, dy2 + 28.0, snap_fg, DWRITE_TEXT_ALIGNMENT_CENTER);
        bx += 58.0;
        for (bw, lbl, ico) in [(66.0, "Paper", None), (30.0, "", Some(IconKind::Undo)), (42.0, "Redo", None), (46.0, "Clear", None)] {
            self.fill_rounded(dc, brush, bx, dy2, bw, 28.0, 7.0, theme.input_bg);
            if let Some(ic) = ico {
                draw_icon(dc, brush, rs, ic, bx + bw * 0.5, dy2 + 14.0, 12.5, theme.text_secondary, 1.3);
            } else {
                self.draw_ui_text(dc, brush, ui_small, lbl, bx, dy2, bx + bw, dy2 + 28.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            bx += bw + 4.0;
        }

        let ins_x = mx + mw - 102.0;
        let can_x = ins_x - 62.0;
        self.fill_rounded(dc, brush, can_x, dy2, 56.0, 28.0, 7.0, theme.input_bg);
        self.draw_ui_text(dc, brush, ui_small, "Cancel", can_x, dy2, can_x + 56.0, dy2 + 28.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_CENTER);
        self.fill_rounded(dc, brush, ins_x, dy2, 84.0, 28.0, 14.0, theme.accent);
        self.draw_ui_text(dc, brush, ui_small, "Insert", ins_x, dy2, ins_x + 84.0, dy2 + 28.0, hex(0xFFFFFF, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
    }

    pub(crate) unsafe fn draw_image_lightbox_bitmap(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        width: f32,
        height: f32,
        lightbox: Option<&(windows::Win32::Graphics::Direct2D::ID2D1Bitmap1, u32, u32)>,
    ) {
        self.fill_rect(dc, brush, 0.0, 0.0, width, height, hex(0x000000, 0.78));
        if let Some((bmp, iw, ih)) = lightbox {
            let max_w = (width - 96.0).max(160.0);
            let max_h = (height - 136.0).max(160.0);
            let scale = (max_w / *iw as f32).min(max_h / *ih as f32).min(2.0);
            let dw = *iw as f32 * scale;
            let dh = *ih as f32 * scale;
            let dx = (width - dw) * 0.5;
            let dy = (height - 48.0 - dh) * 0.5;
            dc.DrawBitmap(
                bmp,
                Some(&D2D_RECT_F { left: dx, top: dy, right: dx + dw, bottom: dy + dh }),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
        }
        let bar_w = 248.0;
        let bx = (width - bar_w) * 0.5;
        let by = height - 62.0;
        self.fill_rounded(dc, brush, bx, by, bar_w, 36.0, 18.0, self.theme.overlay_bg);
        if let Some(ref ui_small) = self.ui_small_fmt {
            self.draw_ui_text(dc, brush, ui_small, "Copy Image", bx + 8.0, by, bx + 92.0, by + 36.0, self.theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);
            self.draw_ui_text(dc, brush, ui_small, "Save As…", bx + 94.0, by, bx + 174.0, by + 36.0, self.theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);
            self.draw_ui_text(dc, brush, ui_small, "Close", bx + 176.0, by, bx + 240.0, by + 36.0, self.theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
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

        self.fill_rounded(dc, brush, px + 3.0, py + 10.0, pw, ph, 13.0, theme.shadow);
        self.fill_rounded(dc, brush, px, py, pw, ph, 13.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, px, py, pw, ph, 13.0, theme.overlay_border, 1.0);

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

        self.draw_ui_text(dc, brush, ui_small, hint, px + 18.0, py + 94.0, px + pw - 110.0, py + 118.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
        self.fill_rounded(dc, brush, px + pw - 96.0, py + 94.0, 80.0, 26.0, 13.0, theme.accent);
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

        self.fill_rounded(dc, brush, px + 2.0, py + 8.0, pw, ph, 10.0, theme.shadow);
        self.fill_rounded(dc, brush, px, py, pw, ph, 10.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, px, py, pw, ph, 10.0, theme.overlay_border, 1.0);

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
            let bar_w = 248.0;
            let bx = (width - bar_w) * 0.5;
            let by = height - 62.0;
            if y >= by && y <= by + 36.0 && x >= bx && x <= bx + bar_w {
                if x <= bx + 92.0 {
                    return Some(HitRegion::LightboxCopy);
                }
                if x <= bx + 174.0 {
                    return Some(HitRegion::LightboxSave);
                }
                return Some(HitRegion::LightboxClose);
            }
            return Some(HitRegion::LightboxClose);
        }

        if ui.overlay == OverlayKind::SketchModal {
            let (mx, my, mw, mh, cx, cy, cw, ch) = Self::sketch_modal_bounds(width, height);
            if x >= mx && x <= mx + mw && y >= my && y <= my + mh {
                let dy1 = my + mh - 82.0;
                if y >= dy1 && y <= dy1 + 30.0 {
                    let mut tx = mx + 18.0;
                    for t in 0u8..6 {
                        if x >= tx && x <= tx + 28.0 {
                            return Some(HitRegion::VaultInkTool(t));
                        }
                        tx += 31.0;
                    }
                    tx += 8.0;
                    for s in 0u8..5 {
                        if x >= tx && x <= tx + 24.0 {
                            return Some(HitRegion::VaultInkSize(s));
                        }
                        tx += 26.0;
                    }
                    tx += 8.0;
                    for ci in 0..INK_PALETTE.len() {
                        if x >= tx && x <= tx + 19.0 {
                            return Some(HitRegion::VaultInkColor(ci));
                        }
                        tx += 20.0;
                    }
                }
                let dy2 = my + mh - 46.0;
                if y >= dy2 && y <= dy2 + 30.0 {
                    let ins_x = mx + mw - 102.0;
                    let can_x = ins_x - 62.0;
                    if x >= ins_x && x <= ins_x + 84.0 {
                        return Some(HitRegion::VaultInkEmbed);
                    }
                    if x >= can_x && x <= can_x + 56.0 {
                        return Some(HitRegion::VaultInkCancel);
                    }
                    let mut bx = mx + 18.0;
                    if x >= bx && x <= bx + 54.0 {
                        return Some(HitRegion::VaultInkShapeToggle);
                    }
                    bx += 58.0;
                    if x >= bx && x <= bx + 66.0 {
                        return Some(HitRegion::VaultInkPaper);
                    }
                    bx += 70.0;
                    if x >= bx && x <= bx + 30.0 {
                        return Some(HitRegion::VaultInkUndo);
                    }
                    bx += 34.0;
                    if x >= bx && x <= bx + 42.0 {
                        return Some(HitRegion::VaultInkRedo);
                    }
                    bx += 46.0;
                    if x >= bx && x <= bx + 46.0 {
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
                if x >= px + pw - 96.0 && x <= px + pw - 16.0 {
                    if ui.overlay == OverlayKind::QuickCapture && y >= py + 12.0 && y <= py + 36.0 {
                        return Some(HitRegion::QuickCaptureTodoToggle);
                    }
                    if y >= py + 94.0 && y <= py + 120.0 {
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
                let pw = 224.0;
                let row_h = 34.0;
                let ph = 5.0 * row_h + 12.0;
                let px = (m.share_btn[0] + m.share_btn[2] - pw).clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = m.share_btn[1] + m.share_btn[3] + 6.0;
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    let slot = ((y - (py + 6.0)) / row_h).floor() as usize;
                    return Some(match slot {
                        0 => HitRegion::ShareExportPdf,
                        1 => HitRegion::ShareCopyImage,
                        2 => HitRegion::ShareSaveImage,
                        3 => HitRegion::ShareSaveDoc,
                        _ => HitRegion::ShareCopyText,
                    });
                }
            }
            PopoverKind::MoveFolder => {
                let count = 1 + ui.vault.folders.len().min(9);
                let pw = 210.0;
                let row_h = 30.0;
                let ph = 28.0 + count as f32 * row_h + 8.0;
                let px = (m.folder_btn[0] + m.folder_btn[2] - pw).clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = m.folder_btn[1] + m.folder_btn[3] + 6.0;
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    if y >= py + 30.0 {
                        let slot = ((y - (py + 30.0)) / row_h).floor() as usize;
                        if slot == 0 {
                            return Some(HitRegion::MoveFolderItem(usize::MAX));
                        }
                        if slot - 1 < ui.vault.folders.len().min(9) {
                            return Some(HitRegion::MoveFolderItem(slot - 1));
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
                let anchor_x = if m.table_btn[2] > 0.0 { m.table_btn[0] } else { m.vault_w + 260.0 };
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
                let anchor_x = if m.insert_btn[2] > 0.0 { m.insert_btn[0] } else { m.vault_w + 300.0 };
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
                let pw = 296.0;
                let ph = 282.0;
                let anchor_x = if m.style_btn[2] > 0.0 { m.style_btn[0] } else { m.vault_w + 360.0 };
                let px = anchor_x.clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = m.editor_top + m.action_bar_h + 4.0;
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    let y0 = py + 32.0;
                    if y >= y0 && y <= y0 + 150.0 {
                        let col = ((x - (px + 16.0)) / 68.0).floor() as isize;
                        let row = ((y - y0) / 76.0).floor() as isize;
                        if (0..4).contains(&col) && (0..2).contains(&row) {
                            return Some(HitRegion::StyleTemplate((row * 4 + col) as u8));
                        }
                    }
                    let sy0 = py + 220.0;
                    if y >= sy0 && y <= sy0 + 36.0 {
                        let slot = ((x - (px + 16.0)) / 33.5).floor() as isize;
                        if (0..8).contains(&slot) {
                            return Some(HitRegion::StyleTint(slot as u8));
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
