use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};

use crate::editor_state::{HitRegion, LayoutMetrics, TabDoc, UiSnapshot, VaultView};
use crate::icons::{draw_icon, IconKind};
use crate::ink_store::INK_PALETTE;
use crate::screen_painter::{pt, ScreenPainter};
use crate::theme::hex;
use crate::vault_store::{days_in_month, local_now_parts, weekday_of_first, VaultNoteSummary};

pub(crate) const RAIL_W: f32 = 50.0;
pub(crate) const LIST_PANEL_W: f32 = 266.0;
pub(crate) const VAULT_TOGGLE_W: f32 = 34.0;

pub(crate) const RAIL_TOP_ITEMS: &[(VaultView, IconKind)] = &[
    (VaultView::Notes, IconKind::Notes),
    (VaultView::Tasks, IconKind::Tasks),
    (VaultView::Boards, IconKind::Boards),
    (VaultView::Calendar, IconKind::Calendar),
    (VaultView::Graph, IconKind::Graph),
    (VaultView::MindMap, IconKind::MindMap),
    (VaultView::Sketch, IconKind::Sketch),
    (VaultView::Media, IconKind::Media),
    (VaultView::Locked, IconKind::Lock),
];

pub(crate) fn vault_total_w(ui: &UiSnapshot, width: f32) -> f32 {
    if !ui.vault.open {
        return 0.0;
    }
    if matches!(ui.vault.view, VaultView::Notes | VaultView::Trash) {
        (RAIL_W + LIST_PANEL_W).min(width * 0.44)
    } else {
        RAIL_W
    }
}

fn tag_chip_widths(tags: &[(String, usize)]) -> Vec<(usize, String, f32)> {
    let mut out = Vec::new();
    out.push((usize::MAX, "All".to_owned(), 36.0));
    for (i, (t, _cnt)) in tags.iter().take(12).enumerate() {
        let label = format!("#{t}");
        let w = (label.chars().count() as f32 * 6.2 + 16.0).clamp(38.0, 94.0);
        out.push((i, label, w));
    }
    out
}

fn board_col_geometry(x0: f32, x1: f32, y0: f32, count: usize) -> (f32, f32, f32, f32, usize) {
    let wx = x0 + 24.0;
    let ww = (x1 - x0 - 48.0).max(280.0);
    let wy = y0 + 70.0;
    let gap = 14.0;
    let n = count.max(1).min(4);
    let col_w = ((ww - gap * (n.saturating_sub(1) as f32)) / n as f32).clamp(200.0, 360.0);
    (wx, wy, col_w, gap, n)
}

#[allow(unsafe_op_in_unsafe_fn)]
impl ScreenPainter {
    pub(crate) unsafe fn draw_vault_toggle_button(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        ui: &UiSnapshot,
    ) {
        let theme = self.theme;
        let x = 8.0;
        let y = 7.0;
        let w = 26.0;
        let h = 26.0;
        if ui.vault.open {
            self.fill_rounded(dc, brush, x, y, w, h, 6.0, theme.accent_soft);
        } else if ui.hover_tab_nav == Some(-2) {
            self.fill_rounded(dc, brush, x, y, w, h, 6.0, theme.tab_hover_bg);
        }
        draw_icon(
            dc,
            brush,
            rs,
            IconKind::Sidebar,
            x + w * 0.5,
            y + h * 0.5,
            15.0,
            if ui.vault.open { theme.accent } else { theme.text_secondary },
            1.35,
        );
    }

    pub(crate) unsafe fn draw_vault_drawer(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        tabs: &[TabDoc],
        ui: &UiSnapshot,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let top = metrics.editor_top;
        let bottom = metrics.editor_bottom;
        let h = metrics.editor_h;

        // 1. Sleek 50px Left Activity Rail
        self.fill_rect(dc, brush, 0.0, top, RAIL_W, h, theme.rail_bg);
        self.fill_rect(dc, brush, RAIL_W - 1.0, top, 1.0, h, theme.border_subtle);

        for (i, &(v, icon)) in RAIL_TOP_ITEMS.iter().enumerate() {
            let iy = top + 12.0 + i as f32 * 40.0;
            if iy + 34.0 > bottom - 96.0 {
                break;
            }
            let active = ui.vault.view == v;
            let hovered = ui.vault.hover_rail == Some(v);
            if active {
                self.fill_rounded(dc, brush, 8.0, iy, 34.0, 34.0, 9.0, theme.accent_soft);
                self.fill_rounded(dc, brush, 1.5, iy + 8.0, 3.0, 18.0, 1.5, theme.accent);
            } else if hovered {
                self.fill_rounded(dc, brush, 8.0, iy, 34.0, 34.0, 9.0, theme.surface_hover);
            }
            let col = if active {
                theme.accent
            } else if hovered {
                theme.text
            } else {
                theme.text_muted
            };
            draw_icon(dc, brush, rs, icon, 25.0, iy + 17.0, 16.5, col, 1.4);
        }

        // Bottom-pinned Trash & Voice Memo buttons
        let voice_y = bottom - 84.0;
        let trash_y = bottom - 44.0;
        if ui.vault.voice_recording {
            self.fill_rounded(dc, brush, 8.0, voice_y, 34.0, 34.0, 9.0, hex(0xF87171, 0.22));
            draw_icon(dc, brush, rs, IconKind::Stop, 25.0, voice_y + 17.0, 14.0, theme.danger, 1.4);
        } else {
            draw_icon(dc, brush, rs, IconKind::Mic, 25.0, voice_y + 17.0, 16.0, theme.text_muted, 1.35);
        }
        let trash_active = ui.vault.view == VaultView::Trash;
        if trash_active {
            self.fill_rounded(dc, brush, 8.0, trash_y, 34.0, 34.0, 9.0, theme.accent_soft);
            self.fill_rounded(dc, brush, 1.5, trash_y + 8.0, 3.0, 18.0, 1.5, theme.accent);
        }
        draw_icon(
            dc,
            brush,
            rs,
            IconKind::Trash,
            25.0,
            trash_y + 17.0,
            16.0,
            if trash_active { theme.accent } else { theme.text_muted },
            1.35,
        );

        // 2. Collapsible Note List Panel (only shown in Notes / Trash mode so spatial views stay huge!)
        let list_w = metrics.vault_w - RAIL_W;
        if list_w <= 20.0 {
            return;
        }
        let lx = RAIL_W;
        self.fill_rect(dc, brush, lx, top, list_w, h, theme.drawer_bg);
        self.fill_rect(dc, brush, lx + list_w - 1.0, top, 1.0, h, theme.border_subtle);

        let Some(ref ui_h2) = self.ui_h2_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };
        let Some(ref ui_micro) = self.ui_micro_fmt else { return };
        let Some(ref ui_card) = self.ui_card_title_fmt else { return };

        // Panel Header + circular gradient "+" New Note button
        let title = if ui.vault.view == VaultView::Trash {
            "Trash"
        } else {
            "All Notes"
        };
        let open_tasks_total: usize = ui.vault.notes.iter().map(|n| n.open_tasks).sum();
        let subtitle = if ui.vault.view == VaultView::Trash {
            format!("{} deleted", ui.vault.notes.len())
        } else if open_tasks_total > 0 {
            format!("{} notes  ·  {} open tasks", ui.vault.notes.len(), open_tasks_total)
        } else {
            format!("{} notes", ui.vault.notes.len())
        };
        self.draw_ui_text(dc, brush, ui_h2, title, lx + 14.0, top + 10.0, lx + list_w - 50.0, top + 34.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
        self.draw_ui_text(dc, brush, ui_small, &subtitle, lx + 14.0, top + 31.0, lx + list_w - 50.0, top + 48.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

        // Elevated circular gradient-like New Note pill
        let nbx = lx + list_w - 42.0;
        let nby = top + 14.0;
        self.fill_rounded(dc, brush, nbx, nby + 2.0, 28.0, 28.0, 14.0, theme.shadow);
        self.fill_rounded(dc, brush, nbx, nby, 28.0, 28.0, 14.0, theme.accent);
        draw_icon(dc, brush, rs, IconKind::Plus, nbx + 14.0, nby + 14.0, 14.0, hex(0xFFFFFF, 1.0), 1.8);

        // Sleek Search Pill
        let sx = lx + 12.0;
        let sy = top + 56.0;
        let sw = list_w - 24.0;
        let sh = 30.0;
        self.fill_rounded(dc, brush, sx, sy, sw, sh, 8.0, theme.input_bg);
        self.stroke_rounded(
            dc,
            brush,
            sx,
            sy,
            sw,
            sh,
            8.0,
            if ui.vault.search_focused { theme.accent } else { theme.border_subtle },
            1.1,
        );
        draw_icon(dc, brush, rs, IconKind::Search, sx + 14.0, sy + sh * 0.5, 13.0, if ui.vault.search_focused { theme.accent } else { theme.text_muted }, 1.35);
        let search_txt = if ui.vault.search_query.is_empty() { "Search notes, #tags…" } else { &ui.vault.search_query };
        self.draw_ui_text(
            dc,
            brush,
            ui_small,
            search_txt,
            sx + 28.0,
            sy,
            sx + sw - 24.0,
            sy + sh,
            if ui.vault.search_query.is_empty() { theme.text_muted } else { theme.text },
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        if !ui.vault.search_query.is_empty() {
            draw_icon(dc, brush, rs, IconKind::Close, sx + sw - 14.0, sy + sh * 0.5, 11.0, theme.text_muted, 1.4);
        }

        // Tag chips strip
        let mut list_top = sy + sh + 10.0;
        if ui.vault.view != VaultView::Trash && !ui.vault.tags.is_empty() {
            let chips = tag_chip_widths(&ui.vault.tags);
            let mut cx = lx + 12.0;
            for (tag_idx, label, cw) in chips {
                if cx + cw > lx + list_w - 8.0 {
                    break;
                }
                let selected = if tag_idx == usize::MAX {
                    ui.vault.tag_filter.is_none()
                } else {
                    ui.vault.tags.get(tag_idx).map(|x| x.0.as_str()) == ui.vault.tag_filter.as_deref()
                };
                self.fill_rounded(dc, brush, cx, list_top, cw, 22.0, 11.0, if selected { theme.accent_soft } else { theme.surface_bg });
                self.stroke_rounded(dc, brush, cx, list_top, cw, 22.0, 11.0, if selected { D2D1_COLOR_F { a: 0.45, ..theme.accent } } else { theme.border_subtle }, 1.0);
                self.draw_ui_text(dc, brush, ui_small, &label, cx, list_top, cx + cw, list_top + 22.0, if selected { theme.accent } else { theme.text_secondary }, DWRITE_TEXT_ALIGNMENT_CENTER);
                cx += cw + 5.0;
            }
            list_top += 30.0;
        }

        dc.PushAxisAlignedClip(
            &D2D_RECT_F { left: lx, top: list_top, right: lx + list_w - 1.0, bottom },
            D2D1_ANTIALIAS_MODE_ALIASED,
        );

        let active_path = tabs.get(ui.active_tab).and_then(|t| t.path.as_ref());
        if ui.vault.notes.is_empty() {
            let cy = list_top + 56.0;
            draw_icon(dc, brush, rs, if ui.vault.view == VaultView::Trash { IconKind::Trash } else { IconKind::Notes }, lx + list_w * 0.5, cy, 26.0, theme.text_muted, 1.2);
            self.draw_ui_text(dc, brush, ui_card, if ui.vault.view == VaultView::Trash { "Trash is empty" } else { "No notes yet" }, lx + 20.0, cy + 20.0, lx + list_w - 20.0, cy + 44.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_CENTER);
            self.draw_ui_text(dc, brush, ui_small, "Click + or press Ctrl+Alt+Space", lx + 20.0, cy + 44.0, lx + list_w - 20.0, cy + 64.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
        } else {
            let mut cy = list_top - ui.vault.drawer_scroll;
            let mut printed_pinned = false;
            let mut printed_rest = false;
            let card_h = 80.0;
            let gap = 8.0;

            for (idx, note) in ui.vault.notes.iter().enumerate() {
                if ui.vault.view != VaultView::Trash {
                    if note.pinned && !printed_pinned {
                        printed_pinned = true;
                        if cy + 20.0 >= list_top && cy <= bottom {
                            self.draw_ui_text(dc, brush, ui_micro, "PINNED", lx + 14.0, cy, lx + list_w - 14.0, cy + 18.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                        }
                        cy += 20.0;
                    } else if !note.pinned && !printed_rest {
                        printed_rest = true;
                        let lbl = if printed_pinned { "RECENT NOTES" } else { "ALL NOTES" };
                        if cy + 20.0 >= list_top && cy <= bottom {
                            self.draw_ui_text(dc, brush, ui_micro, lbl, lx + 14.0, cy + 2.0, lx + list_w - 14.0, cy + 18.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                        }
                        cy += 22.0;
                    }
                }
                if cy + card_h >= list_top - 6.0 && cy <= bottom {
                    let is_open = active_path == Some(&note.abs_path);
                    let hovered = ui.vault.hover_card == Some(idx);
                    self.draw_vault_card(dc, brush, rs, note, lx + 12.0, cy, list_w - 24.0, card_h, is_open, hovered, ui_card, ui_small);
                }
                cy += card_h + gap;
            }
        }

        dc.PopAxisAlignedClip();
    }

    unsafe fn draw_vault_card(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        note: &VaultNoteSummary,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        is_open: bool,
        hovered: bool,
        ui_card: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
        ui_small: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    ) {
        let theme = self.theme;
        let bg = theme.card_tint(note.color);
        let accent = theme.card_accent(note.color);

        // Soft elevation drop shadow + frosted tinted surface + crisp top rim
        self.fill_rounded(dc, brush, x + 0.5, y + if is_open || hovered { 3.5 } else { 2.0 }, w, h, 10.0, theme.shadow);
        self.fill_rounded(dc, brush, x, y, w, h, 10.0, bg);
        self.fill_rounded(dc, brush, x + 4.0, y + 12.0, 2.8, h - 24.0, 1.4, accent);
        self.stroke_rounded(dc, brush, x, y, w, h, 10.0, theme.card_border(note.color, is_open || hovered), if is_open { 1.3 } else { 1.0 });

        let mut tx = x + 14.0;
        if note.encrypted {
            draw_icon(dc, brush, rs, IconKind::Lock, tx + 5.0, y + 16.5, 11.5, theme.accent, 1.3);
            tx += 15.0;
        } else if note.pinned {
            draw_icon(dc, brush, rs, IconKind::PinFilled, tx + 5.0, y + 16.5, 11.0, theme.warn, 1.2);
            tx += 14.0;
        }
        let title_right = if hovered { x + w - 74.0 } else { x + w - 12.0 };
        self.draw_ui_text(dc, brush, ui_card, &note.title, tx, y + 6.0, title_right, y + 27.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);

        // Hover quick action micro-toolbar with crisp vector icons
        if hovered {
            let bx = x + w - 72.0;
            for (slot, icon, col) in [
                (0, if note.pinned { IconKind::PinFilled } else { IconKind::Pin }, if note.pinned { theme.warn } else { theme.text_muted }),
                (1, IconKind::Palette, accent),
                (2, if note.trashed { IconKind::Restore } else { IconKind::Trash }, if note.trashed { theme.accent } else { theme.text_muted }),
            ] {
                let px = bx + slot as f32 * 22.0;
                self.fill_rounded(dc, brush, px, y + 7.0, 20.0, 20.0, 5.0, theme.overlay_bg);
                draw_icon(dc, brush, rs, icon, px + 10.0, y + 17.0, 11.5, col, 1.25);
            }
        }

        let preview = if note.excerpt.is_empty() { note.rel_path.as_str() } else { note.excerpt.as_str() };
        self.draw_ui_text(dc, brush, ui_small, preview, x + 14.0, y + 28.0, x + w - 12.0, y + 51.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING);

        // Bottom row: subtle tag pills + thin task progress bar
        let total_tasks = note.open_tasks + note.done_tasks;
        let mut tag_x = x + 14.0;
        for t in note.tags.iter().take(2) {
            let label = format!("#{t}");
            let tw = (label.chars().count() as f32 * 5.8 + 10.0).clamp(28.0, 74.0);
            if tag_x + tw > x + w - if total_tasks > 0 { 66.0 } else { 12.0 } {
                break;
            }
            self.fill_rounded(dc, brush, tag_x, y + 55.0, tw, 17.0, 8.5, D2D1_COLOR_F { a: 0.12, ..accent });
            self.draw_ui_text(dc, brush, ui_small, &label, tag_x, y + 55.0, tag_x + tw, y + 72.0, accent, DWRITE_TEXT_ALIGNMENT_CENTER);
            tag_x += tw + 4.0;
        }
        if total_tasks > 0 {
            let bar_x = x + w - 60.0;
            let bar_w = 28.0;
            let frac = (note.done_tasks as f32 / total_tasks as f32).clamp(0.0, 1.0);
            self.fill_rounded(dc, brush, bar_x, y + 61.5, bar_w, 4.0, 2.0, theme.border);
            if frac > 0.0 {
                self.fill_rounded(dc, brush, bar_x, y + 61.5, (bar_w * frac).max(4.0), 4.0, 2.0, theme.success);
            }
            self.draw_ui_text(dc, brush, ui_small, &format!("{}/{}", note.done_tasks, total_tasks), bar_x + bar_w + 4.0, y + 55.0, x + w - 8.0, y + 72.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);
        }
    }

    pub(crate) unsafe fn draw_vault_workspace(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        ui: &UiSnapshot,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let x0 = metrics.vault_w;
        let x1 = metrics.history_x;
        let w = (x1 - x0).max(120.0);
        let top = metrics.editor_top;
        let bottom = metrics.editor_bottom;
        let h = metrics.editor_h;

        self.fill_rect(dc, brush, x0, top, w, h, theme.canvas_bg);
        dc.PushAxisAlignedClip(&D2D_RECT_F { left: x0, top, right: x1, bottom }, D2D1_ANTIALIAS_MODE_ALIASED);

        match ui.vault.view {
            VaultView::Tasks => self.draw_tasks_view(dc, brush, rs, ui, x0, top, w, h),
            VaultView::Boards => self.draw_boards_view(dc, brush, rs, ui, x0, x1, top, bottom),
            VaultView::Calendar => self.draw_calendar_view(dc, brush, rs, ui, x0, x1, top, bottom),
            VaultView::Graph => self.draw_graph_view(dc, brush, ui, x0, top, w, h),
            VaultView::MindMap => self.draw_mindmap_view(dc, brush, rs, ui, x0, top, w, h),
            VaultView::Sketch => self.draw_sketch_view(dc, brush, rs, ui, x0, top, w, h),
            VaultView::Media => self.draw_media_view(dc, brush, rs, ui, x0, top, w, h),
            VaultView::Locked => self.draw_locked_view(dc, brush, rs, ui, x0, top, w, h),
            _ => {}
        }

        dc.PopAxisAlignedClip();
    }

    unsafe fn draw_tasks_view(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        ui: &UiSnapshot,
        x0: f32,
        top: f32,
        w: f32,
        h: f32,
    ) {
        let theme = self.theme;
        let Some(ref ui_title) = self.ui_title_fmt else { return };
        let Some(ref ui_micro) = self.ui_micro_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };
        let Some(ref ui_card) = self.ui_card_title_fmt else { return };

        let col_w = (w - 64.0).clamp(300.0, 780.0);
        let cx = x0 + (w - col_w) * 0.5;
        let done_cnt = ui.vault.tasks.iter().filter(|t| t.done).count();
        let total = ui.vault.tasks.len();

        self.draw_ui_text(dc, brush, ui_title, "Tasks", cx, top + 20.0, cx + 220.0, top + 50.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
        let stats = format!("{done_cnt} of {total} completed");
        self.draw_ui_text(dc, brush, ui_small, &stats, cx + col_w - 180.0, top + 24.0, cx + col_w, top + 44.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);

        // Progress bar
        let frac = if total > 0 { done_cnt as f32 / total as f32 } else { 0.0 };
        self.fill_rounded(dc, brush, cx, top + 56.0, col_w, 5.0, 2.5, theme.border);
        if frac > 0.0 {
            self.fill_rounded(dc, brush, cx, top + 56.0, (col_w * frac).max(8.0), 5.0, 2.5, theme.success);
        }

        // Inline "+ Add task..." quick input bar
        let iy = top + 72.0;
        self.fill_rounded(dc, brush, cx, iy, col_w, 40.0, 10.0, theme.input_bg);
        self.stroke_rounded(dc, brush, cx, iy, col_w, 40.0, 10.0, if ui.vault.task_input_focused { theme.accent } else { theme.border }, 1.1);
        draw_icon(dc, brush, rs, IconKind::Plus, cx + 20.0, iy + 20.0, 14.0, theme.accent, 1.6);
        let tin = if ui.vault.task_input.is_empty() { "Add a task to today's Daily Note and press Enter…" } else { &ui.vault.task_input };
        self.draw_ui_text(dc, brush, ui_card, tin, cx + 38.0, iy, cx + col_w - 16.0, iy + 40.0, if ui.vault.task_input.is_empty() { theme.text_muted } else { theme.text }, DWRITE_TEXT_ALIGNMENT_LEADING);

        let list_top = top + 126.0;
        dc.PushAxisAlignedClip(&D2D_RECT_F { left: cx - 4.0, top: list_top, right: cx + col_w + 4.0, bottom: top + h }, D2D1_ANTIALIAS_MODE_ALIASED);

        let mut ry = list_top - ui.vault.workspace_scroll;
        let mut printed_done_hdr = false;
        if ui.vault.tasks.iter().any(|t| !t.done) {
            self.draw_ui_text(dc, brush, ui_micro, "OPEN", cx + 4.0, ry, cx + 140.0, ry + 18.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
            ry += 22.0;
        }

        for t in &ui.vault.tasks {
            if t.done && !printed_done_hdr {
                printed_done_hdr = true;
                ry += 8.0;
                self.draw_ui_text(dc, brush, ui_micro, "COMPLETED", cx + 4.0, ry, cx + 140.0, ry + 18.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                ry += 22.0;
            }
            if ry + 42.0 >= list_top - 4.0 && ry <= top + h {
                self.fill_rounded(dc, brush, cx + 0.5, ry + 2.0, col_w, 40.0, 9.0, theme.shadow);
                self.fill_rounded(dc, brush, cx, ry, col_w, 40.0, 9.0, theme.surface_bg);
                self.stroke_rounded(dc, brush, cx, ry, col_w, 40.0, 9.0, theme.surface_rim, 1.0);

                // Crisp vector checkbox
                let bx = cx + 13.0;
                let by = ry + 11.0;
                if t.done {
                    self.fill_rounded(dc, brush, bx, by, 18.0, 18.0, 5.0, theme.success);
                    draw_icon(dc, brush, rs, IconKind::Check, bx + 9.0, by + 9.0, 11.5, hex(0xFFFFFF, 1.0), 1.8);
                } else {
                    self.stroke_rounded(dc, brush, bx, by, 18.0, 18.0, 5.0, theme.text_muted, 1.4);
                }
                self.draw_ui_text(dc, brush, ui_card, &crate::studio_views::clean_mindmap_label(&t.text), bx + 28.0, ry, cx + col_w - 200.0, ry + 40.0, if t.done { theme.text_muted } else { theme.text }, DWRITE_TEXT_ALIGNMENT_LEADING);

                // Source note badge
                let pill_x = cx + col_w - 188.0;
                self.fill_rounded(dc, brush, pill_x, ry + 8.0, 176.0, 24.0, 12.0, theme.accent_soft);
                self.draw_ui_text(dc, brush, ui_small, &t.note_title, pill_x + 10.0, ry + 8.0, pill_x + 166.0, ry + 32.0, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            ry += 46.0;
        }
        dc.PopAxisAlignedClip();
    }

    unsafe fn draw_boards_view(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        ui: &UiSnapshot,
        x0: f32,
        x1: f32,
        top: f32,
        bottom: f32,
    ) {
        let theme = self.theme;
        let Some(ref ui_title) = self.ui_title_fmt else { return };
        let Some(ref ui_card) = self.ui_card_title_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };

        self.draw_ui_text(dc, brush, ui_title, "Boards", x0 + 28.0, top + 20.0, x0 + 240.0, top + 50.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
        self.draw_ui_text(dc, brush, ui_small, "Click card to edit  ·  Use arrows to move across columns  ·  + to add card", x0 + 28.0, top + 46.0, x1 - 28.0, top + 64.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

        let cols = &ui.vault.boards;
        let (wx, wy, col_w, gap, n) = board_col_geometry(x0, x1, top, cols.len());
        let col_dots = [theme.warn, theme.accent, theme.success, theme.accent_2];

        for (ci, col) in cols.iter().take(n).enumerate() {
            let cx = wx + ci as f32 * (col_w + gap);
            let col_h = (bottom - wy - 18.0).max(160.0);
            self.fill_rounded(dc, brush, cx, wy, col_w, col_h, 12.0, theme.drawer_bg);
            self.stroke_rounded(dc, brush, cx, wy, col_w, col_h, 12.0, theme.border_subtle, 1.0);

            // Column Header with status dot, count badge, and "+" add card button
            brush.SetColor(&col_dots[ci % col_dots.len()]);
            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx + 18.0, wy + 22.0), radiusX: 4.5, radiusY: 4.5 }, brush);
            self.draw_ui_text(dc, brush, ui_card, &col.name, cx + 29.0, wy + 10.0, cx + col_w - 64.0, wy + 34.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.fill_rounded(dc, brush, cx + col_w - 62.0, wy + 12.0, 24.0, 20.0, 10.0, theme.surface_bg);
            self.draw_ui_text(dc, brush, ui_small, &format!("{}", col.notes.len()), cx + col_w - 62.0, wy + 12.0, cx + col_w - 38.0, wy + 32.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_CENTER);
            self.fill_rounded(dc, brush, cx + col_w - 32.0, wy + 11.0, 22.0, 22.0, 6.0, theme.surface_bg);
            draw_icon(dc, brush, rs, IconKind::Plus, cx + col_w - 21.0, wy + 22.0, 12.0, theme.text_secondary, 1.5);

            let mut cy = wy + 44.0;
            for card in col.notes.iter().take(12) {
                let ch = 92.0;
                if cy + ch > bottom - 26.0 {
                    break;
                }
                let bg = theme.card_tint(card.color);
                let accent = theme.card_accent(card.color);
                self.fill_rounded(dc, brush, cx + 10.0, cy + 3.0, col_w - 20.0, ch, 10.0, theme.shadow);
                self.fill_rounded(dc, brush, cx + 9.0, cy, col_w - 18.0, ch, 10.0, bg);
                self.stroke_rounded(dc, brush, cx + 9.0, cy, col_w - 18.0, ch, 10.0, theme.card_border(card.color, false), 1.0);
                self.fill_rounded(dc, brush, cx + 13.0, cy + 12.0, 2.8, ch - 24.0, 1.4, accent);

                self.draw_ui_text(dc, brush, ui_card, &card.title, cx + 23.0, cy + 8.0, cx + col_w - 18.0, cy + 30.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_ui_text(dc, brush, ui_small, &card.excerpt, cx + 23.0, cy + 31.0, cx + col_w - 18.0, cy + 56.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING);

                // Bottom row: progress bar + move arrows
                let tot = card.open_tasks + card.done_tasks;
                if tot > 0 {
                    let frac = (card.done_tasks as f32 / tot as f32).clamp(0.0, 1.0);
                    self.fill_rounded(dc, brush, cx + 23.0, cy + 72.0, 42.0, 4.0, 2.0, theme.border);
                    if frac > 0.0 {
                        self.fill_rounded(dc, brush, cx + 23.0, cy + 72.0, (42.0 * frac).max(4.0), 4.0, 2.0, theme.success);
                    }
                    self.draw_ui_text(dc, brush, ui_small, &format!("{}/{}", card.done_tasks, tot), cx + 70.0, cy + 64.0, cx + 110.0, cy + 84.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                if ci > 0 {
                    self.fill_rounded(dc, brush, cx + col_w - 58.0, cy + 63.0, 22.0, 21.0, 6.0, theme.overlay_bg);
                    draw_icon(dc, brush, rs, IconKind::ChevronLeft, cx + col_w - 47.0, cy + 73.5, 11.0, theme.text_secondary, 1.4);
                }
                if ci + 1 < cols.len() {
                    self.fill_rounded(dc, brush, cx + col_w - 32.0, cy + 63.0, 22.0, 21.0, 6.0, theme.overlay_bg);
                    draw_icon(dc, brush, rs, IconKind::ChevronRight, cx + col_w - 21.0, cy + 73.5, 11.0, theme.text_secondary, 1.4);
                }
                cy += ch + 10.0;
            }
        }
    }

    unsafe fn draw_calendar_view(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        ui: &UiSnapshot,
        x0: f32,
        x1: f32,
        top: f32,
        bottom: f32,
    ) {
        let theme = self.theme;
        let Some(ref ui_title) = self.ui_title_fmt else { return };
        let Some(ref ui_h2) = self.ui_h2_fmt else { return };
        let Some(ref ui_card) = self.ui_card_title_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };

        let w = (x1 - x0).max(400.0);
        let agenda_w = (w * 0.31).clamp(240.0, 320.0);
        let cal_w = w - agenda_w - 44.0;
        let gx = x0 + 24.0;
        let title = format!("{} {:04}", month_name(ui.vault.cal_month), ui.vault.cal_year);
        self.draw_ui_text(dc, brush, ui_title, &title, gx, top + 20.0, gx + cal_w - 150.0, top + 50.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);

        let nav_x = gx + cal_w - 134.0;
        self.fill_rounded(dc, brush, nav_x, top + 22.0, 28.0, 26.0, 7.0, theme.surface_bg);
        draw_icon(dc, brush, rs, IconKind::ChevronLeft, nav_x + 14.0, top + 35.0, 12.0, theme.text_secondary, 1.4);
        self.fill_rounded(dc, brush, nav_x + 34.0, top + 22.0, 62.0, 26.0, 7.0, theme.surface_bg);
        self.draw_ui_text(dc, brush, ui_small, "Today", nav_x + 34.0, top + 22.0, nav_x + 96.0, top + 48.0, theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);
        self.fill_rounded(dc, brush, nav_x + 102.0, top + 22.0, 28.0, 26.0, 7.0, theme.surface_bg);
        draw_icon(dc, brush, rs, IconKind::ChevronRight, nav_x + 116.0, top + 35.0, 12.0, theme.text_secondary, 1.4);

        let cell_w = cal_w / 7.0;
        let dow_y = top + 62.0;
        for (i, d) in ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"].iter().enumerate() {
            self.draw_ui_text(dc, brush, ui_small, d, gx + i as f32 * cell_w, dow_y, gx + (i + 1) as f32 * cell_w, dow_y + 20.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        let grid_y = dow_y + 24.0;
        let grid_h = (bottom - grid_y - 24.0).clamp(280.0, 520.0);
        let cell_h = grid_h / 6.0;
        let first_dow = weekday_of_first(ui.vault.cal_year, ui.vault.cal_month);
        let dim = days_in_month(ui.vault.cal_year, ui.vault.cal_month);
        let (ty, tm, td, _, _) = local_now_parts();

        for day in 1..=dim {
            let slot = first_dow + (day - 1);
            let row = slot / 7;
            let col = slot % 7;
            let cx = gx + col as f32 * cell_w + 3.0;
            let cy = grid_y + row as f32 * cell_h + 3.0;
            let cw = cell_w - 6.0;
            let ch = cell_h - 6.0;
            let is_today = ty == ui.vault.cal_year && tm == ui.vault.cal_month && td == day;
            let is_sel = ui.vault.cal_selected_day == Some(day);

            self.fill_rounded(dc, brush, cx, cy, cw, ch, 9.0, if is_sel { theme.accent_soft } else { theme.drawer_bg });
            self.stroke_rounded(dc, brush, cx, cy, cw, ch, 9.0, if is_today || is_sel { theme.accent } else { theme.border_subtle }, if is_today { 1.5 } else { 1.0 });

            if is_today {
                brush.SetColor(&theme.accent);
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx + 16.0, cy + 16.0), radiusX: 11.0, radiusY: 11.0 }, brush);
                self.draw_ui_text(dc, brush, ui_small, &format!("{day}"), cx + 5.0, cy + 5.0, cx + 27.0, cy + 27.0, hex(0xFFFFFF, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
            } else {
                self.draw_ui_text(dc, brush, ui_card, &format!("{day}"), cx + 8.0, cy + 5.0, cx + 32.0, cy + 24.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            if let Some(info) = ui.vault.cal_days.get((day - 1) as usize) {
                if info.note_count > 0 {
                    for dot in 0..info.note_count.min(4) {
                        brush.SetColor(&[theme.accent, theme.success, theme.warn, theme.accent_2][dot]);
                        dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx + 12.0 + dot as f32 * 9.0, cy + ch - 12.0), radiusX: 3.0, radiusY: 3.0 }, brush);
                    }
                    self.draw_ui_text(dc, brush, ui_small, &format!("{}", info.note_count), cx + cw - 24.0, cy + 5.0, cx + cw - 8.0, cy + 23.0, theme.accent, DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
            }
        }

        // Right Day One Journal Agenda Panel
        let ax = x1 - agenda_w - 16.0;
        let ay = top + 20.0;
        let ah = (bottom - ay - 18.0).max(200.0);
        self.fill_rounded(dc, brush, ax, ay, agenda_w, ah, 12.0, theme.drawer_bg);
        self.stroke_rounded(dc, brush, ax, ay, agenda_w, ah, 12.0, theme.border_subtle, 1.0);
        let sel_d = ui.vault.cal_selected_day.unwrap_or(td);
        let agenda_title = format!("{} {sel_d}", month_name(ui.vault.cal_month));
        self.draw_ui_text(dc, brush, ui_h2, &agenda_title, ax + 16.0, ay + 14.0, ax + agenda_w - 16.0, ay + 38.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);

        // "+ Write Entry" CTA pill
        self.fill_rounded(dc, brush, ax + 14.0, ay + 46.0, agenda_w - 28.0, 34.0, 9.0, theme.accent);
        self.draw_ui_text(dc, brush, ui_card, "+ Write Daily Entry", ax + 14.0, ay + 46.0, ax + agenda_w - 14.0, ay + 80.0, hex(0xFFFFFF, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);

        let mut ny = ay + 94.0;
        for n in ui.vault.cal_notes.iter().take(6) {
            if ny + 68.0 > ay + ah - 12.0 {
                break;
            }
            self.fill_rounded(dc, brush, ax + 14.0, ny, agenda_w - 28.0, 62.0, 9.0, theme.card_tint(n.color));
            self.stroke_rounded(dc, brush, ax + 14.0, ny, agenda_w - 28.0, 62.0, 9.0, theme.card_border(n.color, false), 1.0);
            self.fill_rounded(dc, brush, ax + 18.0, ny + 10.0, 2.8, 42.0, 1.4, theme.card_accent(n.color));
            self.draw_ui_text(dc, brush, ui_card, &n.title, ax + 28.0, ny + 8.0, ax + agenda_w - 22.0, ny + 30.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.draw_ui_text(dc, brush, ui_small, &n.excerpt, ax + 28.0, ny + 31.0, ax + agenda_w - 22.0, ny + 54.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING);
            ny += 70.0;
        }
    }

    unsafe fn draw_graph_view(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        ui: &UiSnapshot,
        x0: f32,
        top: f32,
        w: f32,
        h: f32,
    ) {
        let theme = self.theme;
        self.draw_dot_grid(dc, brush, x0, top, w, h, 26.0);
        let Some(ref ui_title) = self.ui_title_fmt else { return };
        let Some(ref ui_card) = self.ui_card_title_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };

        self.draw_ui_text(dc, brush, ui_title, "Knowledge Graph", x0 + 28.0, top + 18.0, x0 + 300.0, top + 48.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
        let sub = format!("{} notes  ·  {} connections  ·  Click any node to open", ui.vault.graph.nodes.len(), ui.vault.graph.edges.len());
        self.draw_ui_text(dc, brush, ui_small, &sub, x0 + 28.0, top + 46.0, x0 + w - 28.0, top + 66.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

        let gx = x0 + 28.0;
        let gy = top + 72.0;
        let gw = (w - 56.0).max(160.0);
        let gh = (h - 96.0).max(160.0);

        let nodes = &ui.vault.graph.nodes;
        let hovered = ui.vault.graph_hover;
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        for e in &ui.vault.graph.edges {
            if let (Some(a), Some(b)) = (nodes.get(e.from_idx), nodes.get(e.to_idx)) {
                let is_adj = hovered.map(|hv| e.from_idx == hv || e.to_idx == hv).unwrap_or(false);
                let col = if is_adj {
                    theme.accent
                } else if hovered.is_some() {
                    D2D1_COLOR_F { a: 0.10, ..theme.text_muted }
                } else {
                    theme.graph_edge()
                };
                brush.SetColor(&col);
                dc.DrawLine(
                    pt(gx + a.x * gw + ui.vault.graph_pan_x, gy + a.y * gh + ui.vault.graph_pan_y),
                    pt(gx + b.x * gw + ui.vault.graph_pan_x, gy + b.y * gh + ui.vault.graph_pan_y),
                    brush,
                    if is_adj { 2.0 } else { 1.1 },
                    None,
                );
            }
        }
        for (i, n) in nodes.iter().enumerate() {
            let nx = gx + n.x * gw + ui.vault.graph_pan_x;
            let ny = gy + n.y * gh + ui.vault.graph_pan_y;
            let r = 7.5 + (n.degree as f32 * 1.6).min(10.0);
            let hot = hovered == Some(i);
            let accent = theme.card_accent(n.color);

            // Soft ambient halo glow
            brush.SetColor(&D2D1_COLOR_F { a: if hot { 0.28 } else { 0.11 }, ..accent });
            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(nx, ny), radiusX: r + if hot { 11.0 } else { 6.0 }, radiusY: r + if hot { 11.0 } else { 6.0 } }, brush);

            if n.pinned {
                brush.SetColor(&theme.warn);
                dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(nx, ny), radiusX: r + 3.5, radiusY: r + 3.5 }, brush, 1.3, None);
            }
            let dim = hovered.is_some() && !hot && !ui.vault.graph.edges.iter().any(|e| {
                let hv = hovered.unwrap();
                (e.from_idx == hv && e.to_idx == i) || (e.to_idx == hv && e.from_idx == i)
            });
            brush.SetColor(&D2D1_COLOR_F { a: if dim { 0.35 } else { 1.0 }, ..accent });
            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(nx, ny), radiusX: r, radiusY: r }, brush);

            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            let lx0 = (nx - 92.0).max(gx + 2.0);
            let lx1 = (nx + 92.0).min(gx + gw - 2.0);
            self.draw_ui_text(
                dc,
                brush,
                if hot { ui_card } else { ui_small },
                &n.title,
                lx0,
                ny + r + 5.0,
                lx1,
                ny + r + 24.0,
                if hot { theme.text } else if dim { theme.text_muted } else { theme.text_secondary },
                DWRITE_TEXT_ALIGNMENT_CENTER,
            );
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);

        // Floating inspector card on hover
        if let Some(hi) = hovered {
            if let Some(hn) = nodes.get(hi) {
                let ix = x0 + 24.0;
                let iy = top + h - 72.0;
                self.fill_rounded(dc, brush, ix + 1.0, iy + 4.0, 260.0, 50.0, 10.0, theme.shadow);
                self.fill_rounded(dc, brush, ix, iy, 260.0, 50.0, 10.0, theme.overlay_bg);
                self.stroke_rounded(dc, brush, ix, iy, 260.0, 50.0, 10.0, theme.overlay_border, 1.0);
                brush.SetColor(&theme.card_accent(hn.color));
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(ix + 18.0, iy + 25.0), radiusX: 5.0, radiusY: 5.0 }, brush);
                self.draw_ui_text(dc, brush, ui_card, &hn.title, ix + 30.0, iy + 6.0, ix + 248.0, iy + 28.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_ui_text(dc, brush, ui_small, &format!("{} connections  ·  Click to open", hn.degree), ix + 30.0, iy + 26.0, ix + 248.0, iy + 44.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
            }
        }
    }

    pub(crate) fn hit_test_vault(
        &self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        ui: &UiSnapshot,
    ) -> Option<HitRegion> {
        let m = self.last_metrics;

        // Top-left sidebar toggle + right titlebar capture/theme buttons
        if y < m.editor_top {
            if x >= 8.0 && x <= 34.0 {
                return Some(HitRegion::VaultToggleBtn);
            }
            if m.cmd_pill[2] > 0.0
                && x >= m.cmd_pill[0]
                && x <= m.cmd_pill[0] + m.cmd_pill[2]
                && y >= m.cmd_pill[1]
                && y <= m.cmd_pill[1] + m.cmd_pill[3]
            {
                return Some(HitRegion::TitleCommandPill);
            }
            let cap_left = width - 46.0 * 3.0;
            if x >= cap_left - 34.0 && x < cap_left - 4.0 {
                return Some(HitRegion::TitleThemeBtn);
            }
            if x >= cap_left - 66.0 && x < cap_left - 36.0 {
                return Some(HitRegion::TitleCaptureBtn);
            }
            return None;
        }

        if let Some(hit) = self.hit_test_studio_modal(x, y, width, height, ui) {
            return Some(hit);
        }

        if let Some(hit) = self.hit_test_properties_bar(x, y, ui) {
            return Some(hit);
        }

        if !ui.vault.open || y < m.editor_top || y >= m.editor_bottom {
            return None;
        }

        // 1. Left Activity Rail
        if x < RAIL_W {
            for (i, &(v, _)) in RAIL_TOP_ITEMS.iter().enumerate() {
                let iy = m.editor_top + 12.0 + i as f32 * 40.0;
                if iy + 34.0 > m.editor_bottom - 96.0 {
                    break;
                }
                if y >= iy && y <= iy + 34.0 {
                    return Some(HitRegion::VaultViewTab(v));
                }
            }
            if y >= m.editor_bottom - 84.0 && y <= m.editor_bottom - 50.0 {
                return Some(HitRegion::VaultVoiceToggle);
            }
            if y >= m.editor_bottom - 44.0 && y <= m.editor_bottom - 10.0 {
                return Some(HitRegion::VaultViewTab(VaultView::Trash));
            }
            return Some(HitRegion::OverlayBody);
        }

        // 2. Collapsible Note List Panel
        let list_w = m.vault_w - RAIL_W;
        if list_w > 20.0 && x < m.vault_w {
            let lx = RAIL_W;
            let top = m.editor_top;
            if x >= lx + list_w - 44.0 && x <= lx + list_w - 10.0 && y >= top + 12.0 && y <= top + 44.0 {
                return Some(HitRegion::VaultNewNote);
            }
            let sy = top + 56.0;
            let sh = 30.0;
            if y >= sy && y <= sy + sh && x >= lx + 12.0 && x <= lx + list_w - 12.0 {
                if !ui.vault.search_query.is_empty() && x >= lx + list_w - 36.0 {
                    return Some(HitRegion::VaultSearchClear);
                }
                return Some(HitRegion::VaultSearchBox);
            }
            let mut list_top = sy + sh + 10.0;
            if ui.vault.view != VaultView::Trash && !ui.vault.tags.is_empty() {
                if y >= list_top && y <= list_top + 22.0 {
                    let chips = tag_chip_widths(&ui.vault.tags);
                    let mut cx = lx + 12.0;
                    for (tag_idx, _lbl, cw) in chips {
                        if cx + cw > lx + list_w - 8.0 {
                            break;
                        }
                        if x >= cx && x <= cx + cw {
                            return Some(HitRegion::VaultTagChip(tag_idx));
                        }
                        cx += cw + 5.0;
                    }
                }
                list_top += 30.0;
            }
            if y >= list_top {
                let mut cy = list_top - ui.vault.drawer_scroll;
                let mut printed_pinned = false;
                let mut printed_rest = false;
                for (idx, note) in ui.vault.notes.iter().enumerate() {
                    if ui.vault.view != VaultView::Trash {
                        if note.pinned && !printed_pinned {
                            printed_pinned = true;
                            cy += 20.0;
                        } else if !note.pinned && !printed_rest {
                            printed_rest = true;
                            cy += 22.0;
                        }
                    }
                    if y >= cy && y <= cy + 80.0 && x >= lx + 12.0 && x <= lx + list_w - 12.0 {
                        let right = lx + list_w - 12.0;
                        if y >= cy + 7.0 && y <= cy + 27.0 && x >= right - 72.0 {
                            let slot = ((x - (right - 72.0)) / 22.0).floor() as usize;
                            return Some(match slot {
                                0 => HitRegion::VaultCardPin(idx),
                                1 => HitRegion::VaultCardColor(idx),
                                _ => HitRegion::VaultCardTrash(idx),
                            });
                        }
                        return Some(HitRegion::VaultCard(idx));
                    }
                    cy += 88.0;
                }
            }
            return Some(HitRegion::OverlayBody);
        }

        // 3. Full Spatial Workspace Hit Testing
        if x >= m.vault_w && x < m.history_x && !matches!(ui.vault.view, VaultView::Notes | VaultView::Trash) {
            let x0 = m.vault_w;
            let x1 = m.history_x;
            let w = (x1 - x0).max(120.0);
            let top = m.editor_top;
            let h = m.editor_h;

            match ui.vault.view {
                VaultView::Tasks => {
                    let col_w = (w - 64.0).clamp(300.0, 780.0);
                    let cx = x0 + (w - col_w) * 0.5;
                    if y >= top + 72.0 && y <= top + 112.0 && x >= cx && x <= cx + col_w {
                        return Some(HitRegion::VaultTaskInput);
                    }
                    let list_top = top + 126.0;
                    if y >= list_top {
                        let mut ry = list_top - ui.vault.workspace_scroll;
                        if ui.vault.tasks.iter().any(|t| !t.done) {
                            ry += 22.0;
                        }
                        let mut printed_done = false;
                        for (i, t) in ui.vault.tasks.iter().enumerate() {
                            if t.done && !printed_done {
                                printed_done = true;
                                ry += 30.0;
                            }
                            if y >= ry && y <= ry + 40.0 && x >= cx && x <= cx + col_w {
                                if x >= cx + col_w - 190.0 {
                                    return Some(HitRegion::VaultTaskOpen(i));
                                }
                                return Some(HitRegion::VaultTaskToggle(i));
                            }
                            ry += 46.0;
                        }
                    }
                }
                VaultView::Boards => {
                    let cols = &ui.vault.boards;
                    let (wx, wy, col_w, gap, n) = board_col_geometry(x0, x1, top, cols.len());
                    for (ci, col) in cols.iter().take(n).enumerate() {
                        let cx = wx + ci as f32 * (col_w + gap);
                        if x >= cx && x <= cx + col_w {
                            if y >= wy + 10.0 && y <= wy + 34.0 && x >= cx + col_w - 34.0 && x <= cx + col_w - 8.0 {
                                return Some(HitRegion::VaultBoardAdd(ci));
                            }
                            let mut cy = wy + 44.0;
                            for (card_i, _) in col.notes.iter().take(12).enumerate() {
                                if y >= cy && y <= cy + 92.0 {
                                    if y >= cy + 62.0 && y <= cy + 86.0 {
                                        if ci > 0 && x >= cx + col_w - 58.0 && x <= cx + col_w - 36.0 {
                                            return Some(HitRegion::VaultBoardMove(ci, card_i, -1));
                                        }
                                        if ci + 1 < cols.len() && x >= cx + col_w - 32.0 && x <= cx + col_w - 10.0 {
                                            return Some(HitRegion::VaultBoardMove(ci, card_i, 1));
                                        }
                                    }
                                    return Some(HitRegion::VaultBoardCard(ci, card_i));
                                }
                                cy += 102.0;
                            }
                        }
                    }
                }
                VaultView::Calendar => {
                    let agenda_w = (w * 0.31).clamp(240.0, 320.0);
                    let cal_w = w - agenda_w - 44.0;
                    let gx = x0 + 24.0;
                    let nav_x = gx + cal_w - 134.0;
                    if y >= top + 22.0 && y <= top + 48.0 {
                        if x >= nav_x && x <= nav_x + 28.0 { return Some(HitRegion::VaultCalPrev); }
                        if x >= nav_x + 34.0 && x <= nav_x + 96.0 { return Some(HitRegion::VaultCalToday); }
                        if x >= nav_x + 102.0 && x <= nav_x + 130.0 { return Some(HitRegion::VaultCalNext); }
                    }
                    let cell_w = cal_w / 7.0;
                    let grid_y = top + 86.0;
                    let grid_h = (m.editor_bottom - grid_y - 24.0).clamp(280.0, 520.0);
                    let cell_h = grid_h / 6.0;
                    if x >= gx && x <= gx + cal_w && y >= grid_y && y <= grid_y + grid_h {
                        let c = ((x - gx) / cell_w).floor() as u32;
                        let r = ((y - grid_y) / cell_h).floor() as u32;
                        let slot = r * 7 + c;
                        let first_dow = weekday_of_first(ui.vault.cal_year, ui.vault.cal_month);
                        let dim = days_in_month(ui.vault.cal_year, ui.vault.cal_month);
                        if slot >= first_dow {
                            let day = slot - first_dow + 1;
                            if day >= 1 && day <= dim {
                                return Some(HitRegion::VaultCalDay(day));
                            }
                        }
                    }
                    let ax = x1 - agenda_w - 16.0;
                    let ay = top + 20.0;
                    if x >= ax + 14.0 && x <= ax + agenda_w - 14.0 {
                        if y >= ay + 46.0 && y <= ay + 80.0 {
                            return Some(HitRegion::VaultCalNewEntry);
                        }
                        if y >= ay + 94.0 {
                            let i = ((y - (ay + 94.0)) / 70.0).floor() as usize;
                            if i < ui.vault.cal_notes.len().min(6) {
                                return Some(HitRegion::VaultCalNote(i));
                            }
                        }
                    }
                }
                VaultView::Graph => {
                    let gx = x0 + 28.0;
                    let gy = top + 72.0;
                    let gw = (w - 56.0).max(160.0);
                    let gh = (h - 96.0).max(160.0);
                    for (i, n) in ui.vault.graph.nodes.iter().enumerate() {
                        let nx = gx + n.x * gw + ui.vault.graph_pan_x;
                        let ny = gy + n.y * gh + ui.vault.graph_pan_y;
                        let r = 10.0 + (n.degree as f32 * 1.6).min(10.0);
                        let dx = x - nx;
                        let dy = y - ny;
                        if dx * dx + dy * dy <= (r + 6.0) * (r + 6.0) {
                            return Some(HitRegion::VaultGraphNode(i));
                        }
                    }
                    return Some(HitRegion::VaultGraphBg);
                }
                VaultView::MindMap => {
                    let gx = x0 + 22.0;
                    let gy = top + 82.0;
                    let gw = (w - 44.0).max(320.0);
                    let gh = (h - 108.0).max(180.0);
                    let rects = crate::studio_views::compute_mindmap_rects(&ui.vault.mindmap.nodes, gx, gy, gw, gh);
                    for (i, &[nx, ny, nw, nh]) in rects.iter().enumerate() {
                        if x >= nx && x <= nx + nw && y >= ny && y <= ny + nh {
                            return Some(HitRegion::VaultMindMapNode(i));
                        }
                    }
                }
                VaultView::Sketch => {
                    let dock_w = 500.0f32.min(w - 32.0);
                    let dock_h = 44.0;
                    let dx = x0 + (w - dock_w) * 0.5;
                    let dy = top + h - dock_h - 16.0;
                    if y >= dy && y <= dy + dock_h && x >= dx && x <= dx + dock_w {
                        let mut tx = dx + 12.0;
                        for tool_i in 0u8..3 {
                            if x >= tx && x <= tx + 30.0 {
                                return Some(HitRegion::VaultInkTool(tool_i));
                            }
                            tx += 34.0;
                        }
                        tx += 12.0;
                        for ci in 0..INK_PALETTE.len() {
                            if x >= tx && x <= tx + 22.0 {
                                return Some(HitRegion::VaultInkColor(ci));
                            }
                            tx += 24.0;
                        }
                        tx += 10.0;
                        if x >= tx && x <= tx + 48.0 { return Some(HitRegion::VaultInkPaper); }
                        tx += 54.0;
                        if x >= tx && x <= tx + 32.0 { return Some(HitRegion::VaultInkUndo); }
                        tx += 38.0;
                        if x >= tx && x <= tx + 44.0 { return Some(HitRegion::VaultInkClear); }
                        tx += 50.0;
                        if x >= tx && x <= dx + dock_w - 10.0 { return Some(HitRegion::VaultInkEmbed); }
                        return Some(HitRegion::OverlayBody);
                    }
                    let pad = 20.0;
                    if x >= x0 + pad && x <= x0 + w - pad && y >= top + 62.0 && y <= top + h - 72.0 {
                        return Some(HitRegion::VaultInkCanvas);
                    }
                }
                VaultView::Media => {
                    let gap = 14.0;
                    let cols = ((w - 56.0) / 190.0).floor().clamp(2.0, 5.0) as usize;
                    let cw = (w - 56.0 - gap * (cols - 1) as f32) / cols as f32;
                    let ch = 128.0;
                    let gy = top + 84.0;
                    if y >= gy {
                        let r = ((y - gy) / (ch + gap)).floor() as usize;
                        let c = ((x - (x0 + 28.0)) / (cw + gap)).floor() as usize;
                        if c < cols {
                            let idx = r * cols + c;
                            if idx < ui.vault.media.len().min(20) {
                                return Some(HitRegion::VaultMediaItem(idx));
                            }
                        }
                    }
                }
                VaultView::Locked => {
                    let cw = 460.0f32.min(w - 48.0);
                    let cx = x0 + (w - 460.0).max(40.0) * 0.5;
                    let ry0 = top + (h * 0.16).clamp(32.0, 96.0) + 190.0;
                    if x >= cx && x <= cx + cw && y >= ry0 {
                        let i = ((y - ry0) / 56.0).floor() as usize;
                        if i < ui.vault.locked_notes.len().min(8) {
                            return Some(HitRegion::VaultLockedCard(i));
                        }
                    }
                }
                _ => {}
            }
            return Some(HitRegion::OverlayBody);
        }

        None
    }
}

fn month_name(m: u32) -> &'static str {
    match m {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Month",
    }
}
