use slate_core::CardColor;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};

use crate::editor_state::{
    EditorPopupKind, HitRegion, LayoutMetrics, SlashOption, TabDoc, UiSnapshot, VaultView,
    SLASH_OPTIONS,
};
use crate::screen_painter::{pt, ScreenPainter};
use crate::vault_store::{days_in_month, local_now_parts, weekday_of_first, VaultNoteSummary};

pub(crate) const VAULT_DRAWER_W: f32 = 272.0;
pub(crate) const VAULT_TOGGLE_W: f32 = 32.0;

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

fn tag_chip_widths(tags: &[(String, usize)]) -> Vec<(usize, String, f32)> {
    let mut out = Vec::new();
    out.push((usize::MAX, "All".to_owned(), 32.0));
    for (i, (t, _cnt)) in tags.iter().take(12).enumerate() {
        let label = format!("#{t}");
        let w = (label.chars().count() as f32 * 6.2 + 14.0).clamp(36.0, 92.0);
        out.push((i, label, w));
    }
    out
}

fn board_col_geometry(metrics: &LayoutMetrics, count: usize) -> (f32, f32, f32, f32, usize) {
    let wx = metrics.vault_w + 16.0;
    let ww = (metrics.history_x - metrics.vault_w - 32.0).max(240.0);
    let wy = metrics.editor_top + 48.0;
    let gap = 12.0;
    let n = count.max(1).min(4);
    let col_w = ((ww - gap * (n.saturating_sub(1) as f32)) / n as f32).clamp(180.0, 320.0);
    (wx, wy, col_w, gap, n)
}

#[allow(unsafe_op_in_unsafe_fn)]
impl ScreenPainter {
    pub(crate) unsafe fn draw_vault_toggle_button(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        ui: &UiSnapshot,
    ) {
        let theme = self.theme;
        let x = 6.0;
        let y = 6.0;
        let w = 26.0;
        let h = 24.0;
        if ui.vault.open {
            self.fill_rounded(dc, brush, x, y, w, h, 5.0, theme.accent_soft);
        } else if ui.hover_tab_nav == Some(-2) {
            self.fill_rounded(dc, brush, x, y, w, h, 5.0, theme.tab_hover_bg);
        }
        let col = if ui.vault.open {
            theme.accent
        } else {
            theme.text_muted
        };
        // Minimal sidebar drawer + 3 lines icon
        self.stroke_rounded(dc, brush, x + 5.0, y + 5.0, 16.0, 14.0, 2.5, col, 1.15);
        self.fill_rect(dc, brush, x + 10.0, y + 6.0, 1.15, 12.0, col);
        self.fill_rect(dc, brush, x + 7.0, y + 8.5, 2.0, 1.5, col);
        self.fill_rect(dc, brush, x + 7.0, y + 11.5, 2.0, 1.5, col);
        self.fill_rect(dc, brush, x + 7.0, y + 14.5, 2.0, 1.5, col);
    }

    pub(crate) unsafe fn draw_vault_drawer(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        tabs: &[TabDoc],
        ui: &UiSnapshot,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let vw = metrics.vault_w;
        if vw <= 1.0 {
            return;
        }
        let top = metrics.editor_top;
        let bottom = metrics.editor_bottom;
        self.fill_rect(dc, brush, 0.0, top, vw, metrics.editor_h, theme.status_bg);
        self.fill_rect(dc, brush, vw - 1.0, top, 1.0, metrics.editor_h, theme.border);

        let Some(ref ui_small) = self.ui_small_fmt else { return };
        let Some(ref ui_bold) = self.ui_bold_fmt else { return };

        // Header + New Note pill
        let title = match ui.vault.view {
            VaultView::Trash => "Trash",
            _ => "Vault",
        };
        self.draw_ui_text(
            dc,
            brush,
            ui_bold,
            title,
            12.0,
            top + 6.0,
            vw - 74.0,
            top + 30.0,
            theme.text,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        self.fill_rounded(
            dc,
            brush,
            vw - 64.0,
            top + 8.0,
            54.0,
            22.0,
            5.0,
            theme.accent_soft,
        );
        self.draw_ui_text(
            dc,
            brush,
            ui_small,
            "+ Note",
            vw - 64.0,
            top + 8.0,
            vw - 10.0,
            top + 30.0,
            theme.accent,
            DWRITE_TEXT_ALIGNMENT_CENTER,
        );

        // 6 View Switcher Tabs
        let views: [(VaultView, &str); 6] = [
            (VaultView::Notes, "Notes"),
            (VaultView::Tasks, "Tasks"),
            (VaultView::Boards, "Board"),
            (VaultView::Calendar, "Cal"),
            (VaultView::Graph, "Graph"),
            (VaultView::Trash, "Trash"),
        ];
        let tab_w = (vw - 16.0) / views.len() as f32;
        for (i, (v, label)) in views.iter().enumerate() {
            let tx = 8.0 + i as f32 * tab_w;
            let active = ui.vault.view == *v;
            if active {
                self.fill_rounded(
                    dc,
                    brush,
                    tx + 1.0,
                    top + 36.0,
                    tab_w - 2.0,
                    22.0,
                    4.5,
                    theme.accent_soft,
                );
            }
            self.draw_ui_text(
                dc,
                brush,
                ui_small,
                label,
                tx,
                top + 36.0,
                tx + tab_w,
                top + 58.0,
                if active { theme.accent } else { theme.text_muted },
                DWRITE_TEXT_ALIGNMENT_CENTER,
            );
        }

        // Search input box
        let sx = 10.0;
        let sy = top + 64.0;
        let sw = vw - 20.0;
        let sh = 26.0;
        self.fill_rounded(dc, brush, sx, sy, sw, sh, 6.0, theme.input_bg);
        self.stroke_rounded(
            dc,
            brush,
            sx,
            sy,
            sw,
            sh,
            6.0,
            if ui.vault.search_focused {
                theme.accent
            } else {
                theme.border
            },
            1.0,
        );
        let search_txt = if ui.vault.search_query.is_empty() {
            "Search notes, #tags..."
        } else {
            &ui.vault.search_query
        };
        let search_col = if ui.vault.search_query.is_empty() {
            theme.text_muted
        } else {
            theme.text
        };
        self.draw_ui_text(
            dc,
            brush,
            ui_small,
            search_txt,
            sx + 8.0,
            sy,
            sx + sw - 22.0,
            sy + sh,
            search_col,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        if !ui.vault.search_query.is_empty() {
            self.draw_x_icon(dc, brush, sx + sw - 12.0, sy + sh * 0.5, 3.2, theme.text_muted, 1.2);
        }

        // Tag Chips Strip
        let mut list_top = sy + sh + 8.0;
        if ui.vault.view != VaultView::Trash && !ui.vault.tags.is_empty() {
            let chips = tag_chip_widths(&ui.vault.tags);
            let mut cx = 10.0;
            for (tag_idx, label, cw) in chips {
                if cx + cw > vw - 8.0 {
                    break;
                }
                let selected = if tag_idx == usize::MAX {
                    ui.vault.tag_filter.is_none()
                } else {
                    ui.vault.tags.get(tag_idx).map(|x| x.0.as_str())
                        == ui.vault.tag_filter.as_deref()
                };
                self.fill_rounded(
                    dc,
                    brush,
                    cx,
                    list_top,
                    cw,
                    20.0,
                    10.0,
                    if selected { theme.accent_soft } else { theme.overlay_hover },
                );
                self.draw_ui_text(
                    dc,
                    brush,
                    ui_small,
                    &label,
                    cx,
                    list_top,
                    cx + cw,
                    list_top + 20.0,
                    if selected { theme.accent } else { theme.text_muted },
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                );
                cx += cw + 5.0;
            }
            list_top += 26.0;
        }

        // Clip cards list area
        dc.PushAxisAlignedClip(
            &D2D_RECT_F {
                left: 0.0,
                top: list_top,
                right: vw - 1.0,
                bottom,
            },
            D2D1_ANTIALIAS_MODE_ALIASED,
        );

        let active_path = tabs
            .get(ui.active_tab)
            .and_then(|t| t.path.as_ref());

        if ui.vault.notes.is_empty() {
            let empty_msg = if ui.vault.view == VaultView::Trash {
                "Trash is empty"
            } else {
                "No notes yet.\nClick + Note or Ctrl+Alt+Space."
            };
            self.draw_ui_text(
                dc,
                brush,
                ui_small,
                empty_msg,
                16.0,
                list_top + 18.0,
                vw - 16.0,
                list_top + 70.0,
                theme.text_muted,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            );
        } else {
            let card_h = 72.0;
            let gap = 6.0;
            let mut cy = list_top - ui.vault.drawer_scroll;
            for (idx, note) in ui.vault.notes.iter().enumerate() {
                if cy + card_h >= list_top - 4.0 && cy <= bottom {
                    let is_open = active_path == Some(&note.abs_path);
                    let hovered = ui.vault.hover_card == Some(idx);
                    self.draw_vault_card(dc, brush, note, 10.0, cy, vw - 20.0, card_h, is_open, hovered, ui_bold, ui_small);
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
        note: &VaultNoteSummary,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        is_open: bool,
        hovered: bool,
        ui_bold: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
        ui_small: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    ) {
        let theme = self.theme;
        let bg = theme.card_tint(note.color);
        let accent = theme.card_accent(note.color);
        self.fill_rounded(dc, brush, x, y, w, h, 7.0, bg);
        self.fill_rounded(dc, brush, x + 3.0, y + 9.0, 3.0, h - 18.0, 1.5, accent);

        if is_open || hovered {
            self.stroke_rounded(
                dc,
                brush,
                x,
                y,
                w,
                h,
                7.0,
                if is_open { theme.accent } else { theme.overlay_border },
                if is_open { 1.3 } else { 1.0 },
            );
        }

        let title_prefix = if note.pinned { "★ " } else { "" };
        let title_str = format!("{title_prefix}{}", note.title);
        let title_right = if hovered { x + w - 66.0 } else { x + w - 42.0 };
        self.draw_ui_text(
            dc,
            brush,
            ui_bold,
            &title_str,
            x + 12.0,
            y + 5.0,
            title_right,
            y + 25.0,
            theme.text,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );

        let total_tasks = note.open_tasks + note.done_tasks;
        if total_tasks > 0 && !hovered {
            let badge = format!("{}/{}", note.done_tasks, total_tasks);
            self.draw_ui_text(
                dc,
                brush,
                ui_small,
                &badge,
                x + w - 42.0,
                y + 6.0,
                x + w - 8.0,
                y + 24.0,
                theme.text_muted,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            );
        }

        if hovered {
            // Subtle hover quick buttons: Pin (20x18), Color (20x18), Trash/Restore (20x18)
            let bx = x + w - 68.0;
            for (slot, label, col) in [
                (0, if note.pinned { "★" } else { "☆" }, if note.pinned { theme.warn } else { theme.text_muted }),
                (1, "●", accent),
                (2, if note.trashed { "↺" } else { "×" }, if note.trashed { theme.accent } else { theme.text_muted }),
            ] {
                let px = bx + slot as f32 * 21.0;
                self.fill_rounded(dc, brush, px, y + 6.0, 19.0, 18.0, 4.0, theme.overlay_bg);
                self.draw_ui_text(dc, brush, ui_small, label, px, y + 6.0, px + 19.0, y + 24.0, col, DWRITE_TEXT_ALIGNMENT_CENTER);
            }
        }

        let preview = if note.excerpt.is_empty() {
            note.rel_path.as_str()
        } else {
            note.excerpt.as_str()
        };
        self.draw_ui_text(
            dc,
            brush,
            ui_small,
            preview,
            x + 12.0,
            y + 26.0,
            x + w - 10.0,
            y + 49.0,
            theme.text_muted,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );

        if !note.tags.is_empty() || note.color != CardColor::None {
            let tag_str = note
                .tags
                .iter()
                .take(3)
                .map(|t| format!("#{t}"))
                .collect::<Vec<_>>()
                .join(" ");
            self.draw_ui_text(
                dc,
                brush,
                ui_small,
                &tag_str,
                x + 12.0,
                y + 49.0,
                x + w - 10.0,
                y + 67.0,
                accent,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
        }
    }

    pub(crate) unsafe fn draw_vault_workspace(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        ui: &UiSnapshot,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let x0 = metrics.vault_w;
        let x1 = metrics.history_x;
        let w = (x1 - x0).max(120.0);
        let top = metrics.editor_top;
        let bottom = metrics.editor_bottom;
        let Some(ref ui_small) = self.ui_small_fmt else { return };
        let Some(ref ui_bold) = self.ui_bold_fmt else { return };

        self.fill_rect(dc, brush, x0, top, w, metrics.editor_h, theme.canvas_bg);

        dc.PushAxisAlignedClip(
            &D2D_RECT_F { left: x0, top, right: x1, bottom },
            D2D1_ANTIALIAS_MODE_ALIASED,
        );

        let heading = match ui.vault.view {
            VaultView::Tasks => format!("Tasks Checklist  ·  {} items", ui.vault.tasks.len()),
            VaultView::Boards => "Boards".to_owned(),
            VaultView::Calendar => format!("Calendar  ·  {} {:04}", month_name(ui.vault.cal_month), ui.vault.cal_year),
            VaultView::Graph => format!(
                "Knowledge Graph  ·  {} notes, {} links",
                ui.vault.graph.nodes.len(),
                ui.vault.graph.edges.len()
            ),
            _ => String::new(),
        };
        self.draw_ui_text(
            dc,
            brush,
            ui_bold,
            &heading,
            x0 + 22.0,
            top + 10.0,
            x1 - 180.0,
            top + 38.0,
            theme.text,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        self.fill_rect(dc, brush, x0 + 16.0, top + 40.0, w - 32.0, 1.0, theme.border);

        match ui.vault.view {
            VaultView::Tasks => {
                let col_w = (w - 48.0).clamp(240.0, 760.0);
                let cx = x0 + ((w - col_w) * 0.5).max(20.0);
                let mut ry = top + 52.0 - ui.vault.workspace_scroll;
                if ui.vault.tasks.is_empty() {
                    self.draw_ui_text(
                        dc,
                        brush,
                        ui_small,
                        "No tasks found. Write `- [ ] Task` in any note or quick-capture with `todo: ...`.",
                        cx,
                        ry + 12.0,
                        cx + col_w,
                        ry + 48.0,
                        theme.text_muted,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    );
                } else {
                    for (i, t) in ui.vault.tasks.iter().enumerate() {
                        if ry + 36.0 >= top + 42.0 && ry <= bottom {
                            self.fill_rounded(dc, brush, cx, ry, col_w, 34.0, 6.0, theme.tab_hover_bg);
                            // Checkbox 18x18
                            let bx = cx + 10.0;
                            let by = ry + 8.0;
                            self.stroke_rounded(
                                dc,
                                brush,
                                bx,
                                by,
                                18.0,
                                18.0,
                                4.0,
                                if t.done { theme.accent } else { theme.text_muted },
                                1.4,
                            );
                            if t.done {
                                self.fill_rounded(dc, brush, bx + 3.0, by + 3.0, 12.0, 12.0, 2.5, theme.accent);
                                self.draw_ui_text(dc, brush, ui_small, "✓", bx, by, bx + 18.0, by + 18.0, theme.canvas_bg, DWRITE_TEXT_ALIGNMENT_CENTER);
                            }
                            self.draw_ui_text(
                                dc,
                                brush,
                                ui_small,
                                &t.text,
                                bx + 28.0,
                                ry,
                                cx + col_w - 196.0,
                                ry + 34.0,
                                if t.done { theme.text_muted } else { theme.text },
                                DWRITE_TEXT_ALIGNMENT_LEADING,
                            );
                            let note_pill_x = cx + col_w - 186.0;
                            self.fill_rounded(dc, brush, note_pill_x, ry + 6.0, 176.0, 22.0, 5.0, theme.accent_soft);
                            self.draw_ui_text(
                                dc,
                                brush,
                                ui_small,
                                &t.note_title,
                                note_pill_x + 8.0,
                                ry + 6.0,
                                note_pill_x + 168.0,
                                ry + 28.0,
                                theme.accent,
                                DWRITE_TEXT_ALIGNMENT_CENTER,
                            );
                        }
                        ry += 40.0;
                        let _ = i;
                    }
                }
            }
            VaultView::Boards => {
                let cols = &ui.vault.boards;
                let (wx, wy, col_w, gap, n) = board_col_geometry(metrics, cols.len());
                for (ci, col) in cols.iter().take(n).enumerate() {
                    let cx = wx + ci as f32 * (col_w + gap);
                    let col_h = (bottom - wy - 14.0).max(120.0);
                    self.fill_rounded(dc, brush, cx, wy, col_w, col_h, 8.0, theme.status_bg);
                    self.stroke_rounded(dc, brush, cx, wy, col_w, col_h, 8.0, theme.border, 1.0);
                    let header = format!("{}  ({})", col.name, col.notes.len());
                    self.draw_ui_text(dc, brush, ui_bold, &header, cx + 12.0, wy + 8.0, cx + col_w - 12.0, wy + 30.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);

                    let mut cy = wy + 38.0;
                    for card in col.notes.iter().take(12) {
                        let ch = 76.0;
                        if cy + ch > bottom - 18.0 {
                            break;
                        }
                        self.fill_rounded(dc, brush, cx + 8.0, cy, col_w - 16.0, ch, 7.0, theme.card_tint(card.color));
                        self.fill_rounded(dc, brush, cx + 11.0, cy + 8.0, 3.0, ch - 16.0, 1.5, theme.card_accent(card.color));
                        self.draw_ui_text(dc, brush, ui_bold, &card.title, cx + 20.0, cy + 6.0, cx + col_w - 14.0, cy + 26.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                        self.draw_ui_text(dc, brush, ui_small, &card.excerpt, cx + 20.0, cy + 28.0, cx + col_w - 14.0, cy + 50.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

                        // Move column buttons < and >
                        if ci > 0 {
                            self.fill_rounded(dc, brush, cx + col_w - 56.0, cy + 52.0, 20.0, 18.0, 4.0, theme.overlay_bg);
                            self.draw_ui_text(dc, brush, ui_small, "‹", cx + col_w - 56.0, cy + 52.0, cx + col_w - 36.0, cy + 70.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
                        }
                        if ci + 1 < cols.len() {
                            self.fill_rounded(dc, brush, cx + col_w - 32.0, cy + 52.0, 20.0, 18.0, 4.0, theme.overlay_bg);
                            self.draw_ui_text(dc, brush, ui_small, "›", cx + col_w - 32.0, cy + 52.0, cx + col_w - 12.0, cy + 70.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
                        }
                        cy += ch + 8.0;
                    }
                }
            }
            VaultView::Calendar => {
                // Prev / Today / Next buttons
                for (bx, bw, label) in [
                    (x1 - 134.0, 28.0, "‹"),
                    (x1 - 100.0, 56.0, "Today"),
                    (x1 - 38.0, 28.0, "›"),
                ] {
                    self.fill_rounded(dc, brush, bx, top + 10.0, bw, 24.0, 5.0, theme.overlay_hover);
                    self.draw_ui_text(dc, brush, ui_small, label, bx, top + 10.0, bx + bw, top + 34.0, theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);
                }

                let gx = x0 + 20.0;
                let gy = top + 50.0;
                let gw = (w - 40.0).max(280.0);
                let cell_w = gw / 7.0;
                let dows = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
                for (i, d) in dows.iter().enumerate() {
                    self.draw_ui_text(dc, brush, ui_small, d, gx + i as f32 * cell_w, gy, gx + (i + 1) as f32 * cell_w, gy + 20.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
                }

                let grid_y = gy + 22.0;
                let grid_h = ((bottom - grid_y) * 0.68).clamp(180.0, 390.0);
                let cell_h = grid_h / 6.0;
                let first_dow = weekday_of_first(ui.vault.cal_year, ui.vault.cal_month);
                let dim = days_in_month(ui.vault.cal_year, ui.vault.cal_month);
                let (ty, tm, td, _, _) = local_now_parts();

                for day in 1..=dim {
                    let slot = first_dow + (day - 1);
                    let row = slot / 7;
                    let col = slot % 7;
                    let cx = gx + col as f32 * cell_w + 2.0;
                    let cy = grid_y + row as f32 * cell_h + 2.0;
                    let cw = cell_w - 4.0;
                    let ch = cell_h - 4.0;
                    let is_today = ty == ui.vault.cal_year && tm == ui.vault.cal_month && td == day;
                    let is_sel = ui.vault.cal_selected_day == Some(day);
                    self.fill_rounded(
                        dc,
                        brush,
                        cx,
                        cy,
                        cw,
                        ch,
                        6.0,
                        if is_sel { theme.accent_soft } else { theme.status_bg },
                    );
                    if is_today || is_sel {
                        self.stroke_rounded(dc, brush, cx, cy, cw, ch, 6.0, theme.accent, if is_today { 1.4 } else { 1.0 });
                    }
                    let d_label = format!("{day}");
                    self.draw_ui_text(dc, brush, ui_bold, &d_label, cx + 6.0, cy + 3.0, cx + 30.0, cy + 20.0, if is_today { theme.accent } else { theme.text }, DWRITE_TEXT_ALIGNMENT_LEADING);

                    if let Some(info) = ui.vault.cal_days.get((day - 1) as usize) {
                        if info.note_count > 0 {
                            let badge = format!("{}", info.note_count);
                            self.fill_rounded(dc, brush, cx + cw - 24.0, cy + 4.0, 18.0, 15.0, 7.5, theme.accent_soft);
                            self.draw_ui_text(dc, brush, ui_small, &badge, cx + cw - 24.0, cy + 4.0, cx + cw - 6.0, cy + 19.0, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
                            if !info.top_title.is_empty() && ch >= 42.0 {
                                self.draw_ui_text(dc, brush, ui_small, &info.top_title, cx + 6.0, cy + 22.0, cx + cw - 6.0, cy + ch - 4.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                            }
                        }
                    }
                }

                // Bottom list of notes in month / selected day
                let notes_y = grid_y + grid_h + 12.0;
                let mut nx = gx;
                for n in ui.vault.cal_notes.iter().take(6) {
                    if nx + 150.0 > x1 - 16.0 {
                        break;
                    }
                    self.fill_rounded(dc, brush, nx, notes_y, 146.0, 44.0, 6.0, theme.card_tint(n.color));
                    self.fill_rounded(dc, brush, nx + 3.0, notes_y + 7.0, 3.0, 30.0, 1.5, theme.card_accent(n.color));
                    self.draw_ui_text(dc, brush, ui_bold, &n.title, nx + 12.0, notes_y + 4.0, nx + 138.0, notes_y + 24.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                    let sub_owned;
                    let sub: &str = if !n.due.is_empty() {
                        &n.due
                    } else if !n.created.is_empty() {
                        &n.created
                    } else if !n.tags.is_empty() {
                        sub_owned = n.tags.iter().take(2).map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ");
                        &sub_owned
                    } else {
                        "Updated today"
                    };
                    self.draw_ui_text(dc, brush, ui_small, sub, nx + 12.0, notes_y + 24.0, nx + 138.0, notes_y + 40.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                    nx += 154.0;
                }
            }
            VaultView::Graph => {
                let gx = x0 + 24.0;
                let gy = top + 52.0;
                let gw = (w - 48.0).max(160.0);
                let gh = (bottom - gy - 20.0).max(140.0);

                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                let nodes = &ui.vault.graph.nodes;
                let edge_col = theme.graph_edge();
                for e in &ui.vault.graph.edges {
                    if let (Some(a), Some(b)) = (nodes.get(e.from_idx), nodes.get(e.to_idx)) {
                        let hot = ui.vault.graph_hover == Some(e.from_idx)
                            || ui.vault.graph_hover == Some(e.to_idx);
                        brush.SetColor(&if hot { theme.accent } else { edge_col });
                        let ax = gx + a.x * gw + ui.vault.graph_pan_x;
                        let ay = gy + a.y * gh + ui.vault.graph_pan_y;
                        let bx = gx + b.x * gw + ui.vault.graph_pan_x;
                        let by = gy + b.y * gh + ui.vault.graph_pan_y;
                        dc.DrawLine(pt(ax, ay), pt(bx, by), brush, if hot { 1.6 } else { 1.0 }, None);
                    }
                }
                for (i, n) in nodes.iter().enumerate() {
                    let nx = gx + n.x * gw + ui.vault.graph_pan_x;
                    let ny = gy + n.y * gh + ui.vault.graph_pan_y;
                    let r = 6.0 + (n.degree as f32 * 1.4).min(9.0);
                    let hot = ui.vault.graph_hover == Some(i);
                    if hot || n.pinned {
                        brush.SetColor(&if hot { theme.accent_soft } else { theme.warn });
                        let halo_r = r + if hot { 6.0 } else { 3.0 };
                        if hot {
                            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(nx, ny), radiusX: halo_r, radiusY: halo_r }, brush);
                        } else {
                            dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(nx, ny), radiusX: halo_r, radiusY: halo_r }, brush, 1.1, None);
                        }
                    }
                    brush.SetColor(&theme.card_accent(n.color));
                    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(nx, ny), radiusX: r, radiusY: r }, brush);
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                    let lx0 = (nx - 88.0).max(gx + 2.0);
                    let lx1 = (nx + 88.0).min(gx + gw - 2.0);
                    self.draw_ui_text(
                        dc,
                        brush,
                        ui_small,
                        &n.title,
                        lx0,
                        ny + r + 2.0,
                        lx1,
                        ny + r + 20.0,
                        if hot { theme.text } else { theme.text_muted },
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                    );
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            }
            _ => {}
        }

        dc.PopAxisAlignedClip();
    }

    pub(crate) unsafe fn draw_inline_popup(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        width: f32,
        height: f32,
        ui: &UiSnapshot,
    ) {
        if ui.popup.kind == EditorPopupKind::None {
            return;
        }
        let theme = self.theme;
        let Some(ref ui_small) = self.ui_small_fmt else { return };

        let rows: Vec<(String, String)> = match ui.popup.kind {
            EditorPopupKind::Slash => filter_slash_options(&ui.popup.query)
                .into_iter()
                .take(8)
                .map(|(_, o)| (o.label.to_owned(), o.hint.to_owned()))
                .collect(),
            EditorPopupKind::WikiLink => filter_wikilinks(ui)
                .into_iter()
                .map(|(t, rel)| (t, rel))
                .collect(),
            EditorPopupKind::None => Vec::new(),
        };
        if rows.is_empty() {
            return;
        }

        let pw = 276.0f32.min(width - 24.0);
        let row_h = 26.0;
        let ph = rows.len() as f32 * row_h + 12.0;
        let px = ui.popup.anchor_x.clamp(8.0, (width - pw - 8.0).max(8.0));
        let py = if ui.popup.anchor_y + ph + 8.0 < height - 28.0 {
            ui.popup.anchor_y + 4.0
        } else {
            (ui.popup.anchor_y - ph - 24.0).max(40.0)
        };

        self.fill_rounded(dc, brush, px + 2.0, py + 4.0, pw, ph, 8.0, D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.35 });
        self.fill_rounded(dc, brush, px, py, pw, ph, 8.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, px, py, pw, ph, 8.0, theme.overlay_border, 1.0);

        let sel = ui.popup.selected.min(rows.len() - 1);
        for (i, (label, hint)) in rows.iter().enumerate() {
            let ry = py + 6.0 + i as f32 * row_h;
            if i == sel {
                self.fill_rounded(dc, brush, px + 5.0, ry, pw - 10.0, row_h - 2.0, 5.0, theme.accent_soft);
            }
            self.draw_ui_text(
                dc,
                brush,
                ui_small,
                label,
                px + 12.0,
                ry,
                px + pw - 96.0,
                ry + row_h - 2.0,
                if i == sel { theme.accent } else { theme.text },
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
            self.draw_ui_text(
                dc,
                brush,
                ui_small,
                hint,
                px + pw - 94.0,
                ry,
                px + pw - 12.0,
                ry + row_h - 2.0,
                theme.text_muted,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            );
        }
    }

    pub(crate) unsafe fn draw_quick_capture(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        width: f32,
        ui: &UiSnapshot,
    ) {
        let theme = self.theme;
        let pw = 500.0f32.min(width - 40.0);
        let ph = 114.0;
        let px = (width - pw) * 0.5;
        let py = 64.0;
        self.fill_rounded(dc, brush, px + 2.0, py + 6.0, pw, ph, 10.0, D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.42 });
        self.fill_rounded(dc, brush, px, py, pw, ph, 10.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, px, py, pw, ph, 10.0, theme.overlay_border, 1.0);

        let Some(ref ui_bold) = self.ui_bold_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };

        self.draw_ui_text(
            dc,
            brush,
            ui_bold,
            "Quick Capture  ·  Daily Note",
            px + 16.0,
            py + 10.0,
            px + pw - 104.0,
            py + 32.0,
            theme.text,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );

        let todo_on = ui.vault.quick_capture_todo;
        self.fill_rounded(
            dc,
            brush,
            px + pw - 96.0,
            py + 10.0,
            80.0,
            22.0,
            5.0,
            if todo_on { theme.accent_soft } else { theme.overlay_hover },
        );
        self.draw_ui_text(
            dc,
            brush,
            ui_small,
            if todo_on { "[x] Task" } else { "[ ] Task" },
            px + pw - 96.0,
            py + 10.0,
            px + pw - 16.0,
            py + 32.0,
            if todo_on { theme.accent } else { theme.text_muted },
            DWRITE_TEXT_ALIGNMENT_CENTER,
        );

        self.fill_rounded(dc, brush, px + 14.0, py + 40.0, pw - 28.0, 34.0, 6.0, theme.input_bg);
        self.stroke_rounded(dc, brush, px + 14.0, py + 40.0, pw - 28.0, 34.0, 6.0, theme.accent, 1.0);
        let disp = if ui.overlay_input.is_empty() {
            "Jot a thought, idea, or `todo: task`..."
        } else {
            &ui.overlay_input
        };
        let col = if ui.overlay_input.is_empty() { theme.text_muted } else { theme.text };
        self.draw_ui_text(dc, brush, ui_small, disp, px + 24.0, py + 40.0, px + pw - 24.0, py + 74.0, col, DWRITE_TEXT_ALIGNMENT_LEADING);

        self.draw_ui_text(
            dc,
            brush,
            ui_small,
            "Enter to save to Daily   ·   Esc to cancel",
            px + 16.0,
            py + 82.0,
            px + pw - 102.0,
            py + 104.0,
            theme.text_muted,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        self.fill_rounded(dc, brush, px + pw - 96.0, py + 82.0, 80.0, 22.0, 5.0, theme.accent_soft);
        self.draw_ui_text(dc, brush, ui_small, "Capture ↵", px + pw - 96.0, py + 82.0, px + pw - 16.0, py + 104.0, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
    }

    pub(crate) unsafe fn draw_related_popover(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        width: f32,
        height: f32,
        ui: &UiSnapshot,
    ) {
        if !ui.vault.related_open || ui.vault.related.is_empty() {
            return;
        }
        let theme = self.theme;
        let Some(ref ui_bold) = self.ui_bold_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };

        let rows = ui.vault.related.len().min(5);
        let pw = 280.0;
        let ph = 34.0 + rows as f32 * 30.0;
        let px = (width - pw - 14.0).max(12.0);
        let py = (height - 28.0 - ph).max(40.0);

        self.fill_rounded(dc, brush, px, py, pw, ph, 8.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, px, py, pw, ph, 8.0, theme.overlay_border, 1.0);
        self.draw_ui_text(dc, brush, ui_bold, "Sprouting · Related Notes", px + 12.0, py + 6.0, px + pw - 12.0, py + 26.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
        for (i, hit) in ui.vault.related.iter().take(rows).enumerate() {
            let ry = py + 30.0 + i as f32 * 30.0;
            self.fill_rounded(dc, brush, px + 6.0, ry, pw - 12.0, 26.0, 5.0, theme.tab_hover_bg);
            self.draw_ui_text(dc, brush, ui_small, &hit.note.title, px + 12.0, ry, px + pw - 48.0, ry + 26.0, theme.accent, DWRITE_TEXT_ALIGNMENT_LEADING);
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

        // Top-left Vault toggle button
        if y < 36.0 && x >= 6.0 && x <= 32.0 {
            return Some(HitRegion::VaultToggleBtn);
        }

        // Quick Capture overlay
        if ui.overlay == crate::editor_state::OverlayKind::QuickCapture {
            let pw = 500.0f32.min(width - 40.0);
            let ph = 114.0;
            let px = (width - pw) * 0.5;
            let py = 64.0;
            if x >= px && x <= px + pw && y >= py && y <= py + ph {
                if x >= px + pw - 96.0 && x <= px + pw - 16.0 {
                    if y >= py + 10.0 && y <= py + 32.0 {
                        return Some(HitRegion::QuickCaptureTodoToggle);
                    }
                    if y >= py + 82.0 && y <= py + 104.0 {
                        return Some(HitRegion::QuickCaptureSubmit);
                    }
                }
                return Some(HitRegion::OverlayBody);
            }
        }

        // Sprouting related popover
        if ui.vault.related_open && !ui.vault.related.is_empty() {
            let rows = ui.vault.related.len().min(5);
            let pw = 280.0;
            let ph = 34.0 + rows as f32 * 30.0;
            let px = (width - pw - 14.0).max(12.0);
            let py = (height - 28.0 - ph).max(40.0);
            if x >= px && x <= px + pw && y >= py && y <= py + ph {
                if y >= py + 30.0 {
                    let i = ((y - (py + 30.0)) / 30.0) as usize;
                    if i < rows {
                        return Some(HitRegion::RelatedPopoverItem(i));
                    }
                }
                return Some(HitRegion::OverlayBody);
            }
        }

        // Inline Slash / WikiLink popup
        if ui.popup.kind != EditorPopupKind::None {
            let count = match ui.popup.kind {
                EditorPopupKind::Slash => filter_slash_options(&ui.popup.query).len().min(8),
                EditorPopupKind::WikiLink => filter_wikilinks(ui).len().min(8),
                EditorPopupKind::None => 0,
            };
            if count > 0 {
                let pw = 276.0f32.min(width - 24.0);
                let row_h = 26.0;
                let ph = count as f32 * row_h + 12.0;
                let px = ui.popup.anchor_x.clamp(8.0, (width - pw - 8.0).max(8.0));
                let py = if ui.popup.anchor_y + ph + 8.0 < height - 28.0 {
                    ui.popup.anchor_y + 4.0
                } else {
                    (ui.popup.anchor_y - ph - 24.0).max(40.0)
                };
                if x >= px && x <= px + pw && y >= py && y <= py + ph {
                    if y >= py + 6.0 {
                        let slot = ((y - (py + 6.0)) / row_h) as usize;
                        if slot < count {
                            return Some(HitRegion::PopupRow(slot));
                        }
                    }
                    return Some(HitRegion::OverlayBody);
                }
            }
        }

        if !ui.vault.open || y < m.editor_top || y >= m.editor_bottom {
            return None;
        }

        // Left Vault drawer hit testing
        if x < m.vault_w {
            let vw = m.vault_w;
            let top = m.editor_top;
            if y >= top + 8.0 && y <= top + 30.0 && x >= vw - 64.0 && x <= vw - 10.0 {
                return Some(HitRegion::VaultNewNote);
            }
            if y >= top + 36.0 && y <= top + 58.0 && x >= 8.0 && x <= vw - 8.0 {
                let views = [
                    VaultView::Notes,
                    VaultView::Tasks,
                    VaultView::Boards,
                    VaultView::Calendar,
                    VaultView::Graph,
                    VaultView::Trash,
                ];
                let tab_w = (vw - 16.0) / views.len() as f32;
                let idx = (((x - 8.0) / tab_w).floor() as usize).min(views.len() - 1);
                return Some(HitRegion::VaultViewTab(views[idx]));
            }
            let sy = top + 64.0;
            let sh = 26.0;
            if y >= sy && y <= sy + sh && x >= 10.0 && x <= vw - 10.0 {
                if !ui.vault.search_query.is_empty() && x >= vw - 30.0 {
                    return Some(HitRegion::VaultSearchClear);
                }
                return Some(HitRegion::VaultSearchBox);
            }

            let mut list_top = sy + sh + 8.0;
            if ui.vault.view != VaultView::Trash && !ui.vault.tags.is_empty() {
                if y >= list_top && y <= list_top + 20.0 {
                    let chips = tag_chip_widths(&ui.vault.tags);
                    let mut cx = 10.0;
                    for (tag_idx, _label, cw) in chips {
                        if cx + cw > vw - 8.0 {
                            break;
                        }
                        if x >= cx && x <= cx + cw {
                            return Some(HitRegion::VaultTagChip(tag_idx));
                        }
                        cx += cw + 5.0;
                    }
                }
                list_top += 26.0;
            }

            if y >= list_top {
                let stride = 78.0;
                let rel_y = y - list_top + ui.vault.drawer_scroll;
                let idx = (rel_y / stride).floor() as usize;
                let within_y = rel_y - idx as f32 * stride;
                if idx < ui.vault.notes.len() && within_y <= 72.0 && x >= 10.0 && x <= vw - 10.0 {
                    let card_right = vw - 10.0;
                    if within_y >= 6.0 && within_y <= 24.0 && x >= card_right - 68.0 {
                        let bx = card_right - 68.0;
                        let slot = ((x - bx) / 21.0).floor() as usize;
                        return Some(match slot {
                            0 => HitRegion::VaultCardPin(idx),
                            1 => HitRegion::VaultCardColor(idx),
                            _ => HitRegion::VaultCardTrash(idx),
                        });
                    }
                    return Some(HitRegion::VaultCard(idx));
                }
            }
            return Some(HitRegion::OverlayBody);
        }

        // Main Workspace Canvas hit testing (Tasks / Boards / Calendar / Graph)
        if x >= m.vault_w && x < m.history_x && !matches!(ui.vault.view, VaultView::Notes | VaultView::Trash) {
            let x0 = m.vault_w;
            let x1 = m.history_x;
            let w = (x1 - x0).max(120.0);
            let top = m.editor_top;

            match ui.vault.view {
                VaultView::Tasks => {
                    let col_w = (w - 48.0).clamp(240.0, 760.0);
                    let cx = x0 + ((w - col_w) * 0.5).max(20.0);
                    let rel_y = y - (top + 52.0 - ui.vault.workspace_scroll);
                    if rel_y >= 0.0 {
                        let idx = (rel_y / 40.0).floor() as usize;
                        let within = rel_y - idx as f32 * 40.0;
                        if idx < ui.vault.tasks.len() && within <= 34.0 && x >= cx && x <= cx + col_w {
                            if x >= cx + col_w - 190.0 {
                                return Some(HitRegion::VaultTaskOpen(idx));
                            }
                            return Some(HitRegion::VaultTaskToggle(idx));
                        }
                    }
                }
                VaultView::Boards => {
                    let cols = &ui.vault.boards;
                    let (wx, wy, col_w, gap, n) = board_col_geometry(&m, cols.len());
                    if y >= wy + 38.0 {
                        for (ci, col) in cols.iter().take(n).enumerate() {
                            let cx = wx + ci as f32 * (col_w + gap);
                            if x >= cx && x <= cx + col_w {
                                let rel_y = y - (wy + 38.0);
                                let card_idx = (rel_y / 84.0).floor() as usize;
                                let within = rel_y - card_idx as f32 * 84.0;
                                if card_idx < col.notes.len() && card_idx < 12 && within <= 76.0 {
                                    if within >= 52.0 && within <= 70.0 {
                                        if ci > 0 && x >= cx + col_w - 56.0 && x <= cx + col_w - 36.0 {
                                            return Some(HitRegion::VaultBoardMove(ci, card_idx, -1));
                                        }
                                        if ci + 1 < cols.len() && x >= cx + col_w - 32.0 && x <= cx + col_w - 12.0 {
                                            return Some(HitRegion::VaultBoardMove(ci, card_idx, 1));
                                        }
                                    }
                                    return Some(HitRegion::VaultBoardCard(ci, card_idx));
                                }
                            }
                        }
                    }
                }
                VaultView::Calendar => {
                    if y >= top + 10.0 && y <= top + 34.0 {
                        if x >= x1 - 134.0 && x <= x1 - 106.0 {
                            return Some(HitRegion::VaultCalPrev);
                        }
                        if x >= x1 - 100.0 && x <= x1 - 44.0 {
                            return Some(HitRegion::VaultCalToday);
                        }
                        if x >= x1 - 38.0 && x <= x1 - 10.0 {
                            return Some(HitRegion::VaultCalNext);
                        }
                    }
                    let gx = x0 + 20.0;
                    let gw = (w - 40.0).max(280.0);
                    let cell_w = gw / 7.0;
                    let grid_y = top + 72.0;
                    let grid_h = ((m.editor_bottom - grid_y) * 0.68).clamp(180.0, 390.0);
                    let cell_h = grid_h / 6.0;
                    if y >= grid_y && y <= grid_y + grid_h && x >= gx && x <= gx + gw {
                        let col = ((x - gx) / cell_w).floor() as u32;
                        let row = ((y - grid_y) / cell_h).floor() as u32;
                        let slot = row * 7 + col;
                        let first_dow = weekday_of_first(ui.vault.cal_year, ui.vault.cal_month);
                        let dim = days_in_month(ui.vault.cal_year, ui.vault.cal_month);
                        if slot >= first_dow {
                            let day = slot - first_dow + 1;
                            if day >= 1 && day <= dim {
                                return Some(HitRegion::VaultCalDay(day));
                            }
                        }
                    }
                    let notes_y = grid_y + grid_h + 12.0;
                    if y >= notes_y && y <= notes_y + 44.0 && x >= gx {
                        let idx = ((x - gx) / 154.0).floor() as usize;
                        if idx < ui.vault.cal_notes.len().min(6) {
                            return Some(HitRegion::VaultCalNote(idx));
                        }
                    }
                }
                VaultView::Graph => {
                    let gx = x0 + 24.0;
                    let gy = top + 52.0;
                    let gw = (w - 48.0).max(160.0);
                    let gh = (m.editor_bottom - gy - 20.0).max(140.0);
                    for (i, n) in ui.vault.graph.nodes.iter().enumerate() {
                        let nx = gx + n.x * gw + ui.vault.graph_pan_x;
                        let ny = gy + n.y * gh + ui.vault.graph_pan_y;
                        let r = 8.0 + (n.degree as f32 * 1.4).min(9.0);
                        let dx = x - nx;
                        let dy = y - ny;
                        if dx * dx + dy * dy <= (r + 5.0) * (r + 5.0) {
                            return Some(HitRegion::VaultGraphNode(i));
                        }
                    }
                    return Some(HitRegion::VaultGraphBg);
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
