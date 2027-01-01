use std::path::Path;

use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};

use crate::editor_state::{HitRegion, LayoutMetrics, PopoverKind, TabDoc, UiSnapshot, VaultView};
use crate::icons::{draw_icon, IconKind};
use crate::media_store::resolve_note_asset;
use crate::screen_painter::ScreenPainter;
use crate::theme::hex;
use crate::vault_store::{local_now_parts, VaultNoteSummary};

pub(crate) const FOLDERS_W: f32 = 160.0;
pub(crate) const LIST_W: f32 = 216.0;
/// Reserves room for the 22px Raeen Notes logo + Folders Sidebar toggle.
pub(crate) const VAULT_TOGGLE_W: f32 = 70.0;
pub(crate) const VTAB_COLLAPSED_W: f32 = 48.0;

pub(crate) fn vtabs_layout_width(ui: &UiSnapshot, width: f32) -> f32 {
    if !ui.vertical_tabs {
        return 0.0;
    }
    if ui.vtabs_pinned {
        (if ui.vault.open { 172.0f32 } else { 204.0f32 }).min((width * 0.24).max(148.0))
    } else {
        VTAB_COLLAPSED_W
    }
}

pub(crate) fn vtabs_draw_width(ui: &UiSnapshot, width: f32) -> f32 {
    if !ui.vertical_tabs {
        return 0.0;
    }
    if ui.vtabs_pinned || ui.vtabs_hover || ui.popover == PopoverKind::VertTabsMenu {
        (if ui.vault.open { 184.0f32 } else { 204.0f32 }).min((width * 0.26).max(164.0))
    } else {
        VTAB_COLLAPSED_W
    }
}

pub(crate) fn clean_preview_text(raw: &str) -> String {
    crate::editor_state::clean_markdown_text(raw, true)
}

pub(crate) fn sidebar_dims(ui: &UiSnapshot, width: f32) -> (f32, f32) {
    if !ui.vault.open {
        return (0.0, 0.0);
    }
    let min_for_folders = if ui.vertical_tabs { 920.0 } else { 740.0 };
    let fw = if width >= min_for_folders { FOLDERS_W.min(width * 0.21) } else { 0.0 };
    let lw = if ui.vault.view == VaultView::Tasks || ui.vault.gallery_mode {
        0.0
    } else {
        LIST_W.min((width - fw) * 0.40).max(186.0)
    };
    (fw, lw)
}

fn vtabs_inline_new_tab_y(top: f32, bottom: f32, tab_count: usize, scroll: f32) -> (f32, bool) {
    let list_top = top + 38.0;
    let footer_y = bottom - 36.0;
    let inline_y = list_top + tab_count as f32 * 35.0 + 4.0 - scroll;
    if inline_y + 32.0 <= footer_y + 2.0 {
        (inline_y.max(list_top), true)
    } else {
        (footer_y, false)
    }
}

fn local_day_from_epoch_ms(ms: i64) -> i64 {
    // Shift UTC epoch ms by current local wall-clock offset so Today / Yesterday matches OS clock.
    let now_utc_s = (slate_core::history_tree::now_ms() / 1000) as i64;
    let (_, _, _, hh, mm) = local_now_parts();
    let approx_utc_hh = (now_utc_s.div_euclid(3600)) % 24;
    let approx_utc_mm = (now_utc_s.div_euclid(60)) % 60;
    let mut diff_mins = (hh as i64 * 60 + mm as i64) - (approx_utc_hh * 60 + approx_utc_mm);
    if diff_mins > 720 { diff_mins -= 1440; }
    if diff_mins < -720 { diff_mins += 1440; }
    (ms.div_euclid(1000) + diff_mins * 60).div_euclid(86_400)
}

fn note_date_bucket(mtime_ms: i64, now_day: i64) -> (&'static str, &'static str) {
    if mtime_ms <= 0 {
        return ("EARLIER", "");
    }
    let note_day = local_day_from_epoch_ms(mtime_ms);
    let diff = now_day - note_day;
    if diff <= 0 {
        ("TODAY", "Today")
    } else if diff == 1 {
        ("YESTERDAY", "Yesterday")
    } else if diff <= 7 {
        ("PREVIOUS 7 DAYS", "This week")
    } else {
        ("EARLIER", "Earlier")
    }
}

fn current_local_day() -> i64 {
    local_day_from_epoch_ms(slate_core::history_tree::now_ms() as i64)
}

fn nav_items(ui: &UiSnapshot) -> Vec<(VaultView, IconKind, &'static str, usize)> {
    let open_tasks = ui.vault.tasks.iter().filter(|t| !t.done).count();
    let mut items = vec![
        (VaultView::AllNotes, IconKind::Notes, "All Notes", 0),
        (VaultView::Pinned, IconKind::Pin, "Pinned", 0),
        (VaultView::Tasks, IconKind::Tasks, "Tasks", open_tasks),
    ];
    if !ui.vault.locked_notes.is_empty() {
        items.push((
            VaultView::Locked,
            IconKind::Lock,
            "Locked",
            ui.vault.locked_notes.len(),
        ));
    }
    items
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
        let (x, y, w, h) = (38.0, 6.0, 26.0, 26.0);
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

    pub(crate) unsafe fn draw_vertical_tabs_strip(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        tabs: &[TabDoc],
        ui: &UiSnapshot,
        metrics: &LayoutMetrics,
    ) {
        let vw = vtabs_draw_width(ui, ui.width);
        if vw <= 20.0 {
            return;
        }
        let expanded = vw > 72.0;
        let is_overlay = ui.vertical_tabs && !ui.vtabs_pinned && expanded;
        let theme = self.theme;
        let top = metrics.editor_top;
        let bottom = metrics.editor_bottom;
        let h = metrics.editor_h;

        if is_overlay {
            self.fill_rect(dc, brush, vw, top, 8.0, h, D2D1_COLOR_F { a: 0.06, ..theme.shadow });
            self.fill_rect(dc, brush, vw, top, 4.0, h, D2D1_COLOR_F { a: 0.14, ..theme.shadow });
        }
        self.fill_rect(dc, brush, 0.0, top, vw, h, theme.rail_bg);
        self.fill_rect(
            dc,
            brush,
            vw - 1.0,
            top,
            1.0,
            h,
            if is_overlay { theme.border } else { theme.border_subtle },
        );

        let Some(ref ui_micro) = self.ui_micro_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };
        let ui_bold = self.ui_bold_fmt.as_ref().unwrap_or(ui_small);

        if expanded {
            let menu_open = ui.popover == PopoverKind::VertTabsMenu;
            let menu_hov = ui.hover_region == HitRegion::VertTabsMenuBtn;
            if menu_open {
                self.fill_rounded(dc, brush, 8.0, top + 6.0, 26.0, 26.0, 7.0, theme.accent_soft);
            } else if menu_hov {
                self.fill_rounded(dc, brush, 8.0, top + 6.0, 26.0, 26.0, 7.0, theme.surface_hover);
            }
            draw_icon(
                dc,
                brush,
                rs,
                IconKind::ChevronDown,
                21.0,
                top + 19.0,
                12.5,
                if menu_open { theme.accent } else { theme.text_secondary },
                1.45,
            );

            self.draw_ui_text(
                dc,
                brush,
                ui_micro,
                &format!("TABS  ·  {}", tabs.len()),
                38.0,
                top + 8.0,
                vw - 38.0,
                top + 32.0,
                theme.text_muted,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            );

            let px = vw - 34.0;
            let py = top + 6.0;
            if ui.vtabs_pinned {
                self.fill_rounded(dc, brush, px, py, 26.0, 26.0, 7.0, theme.accent_soft);
            } else if ui.hover_region == HitRegion::VertTabsPin {
                self.fill_rounded(dc, brush, px, py, 26.0, 26.0, 7.0, theme.surface_hover);
            }
            draw_icon(
                dc,
                brush,
                rs,
                if ui.vtabs_pinned { IconKind::PinFilled } else { IconKind::Pin },
                px + 13.0,
                py + 13.0,
                13.5,
                if ui.vtabs_pinned { theme.accent } else { theme.text_secondary },
                1.35,
            );
        } else {
            if ui.hover_region == HitRegion::VertTabsMenuBtn {
                self.fill_rounded(dc, brush, 8.0, top + 6.0, vw - 16.0, 26.0, 7.0, theme.surface_hover);
            }
            draw_icon(dc, brush, rs, IconKind::ChevronDown, vw * 0.5, top + 19.0, 12.5, theme.text_secondary, 1.45);
        }

        let list_top = top + 38.0;
        let (nt_y, is_inline) = vtabs_inline_new_tab_y(top, bottom, tabs.len(), ui.vtabs_scroll);
        let clip_bottom = if is_inline { bottom - 8.0 } else { bottom - 38.0 };
        dc.PushAxisAlignedClip(
            &D2D_RECT_F { left: 0.0, top: list_top, right: vw - 1.0, bottom: clip_bottom },
            D2D1_ANTIALIAS_MODE_ALIASED,
        );

        let mut ry = list_top - ui.vtabs_scroll;
        let row_h = 31.0;
        let step = 35.0;
        for (idx, tab) in tabs.iter().enumerate() {
            if ry + row_h >= list_top - 4.0 && ry <= clip_bottom {
                let active = idx == ui.active_tab;
                let hovered = ui.hover_tab == Some(idx);
                if active {
                    self.fill_rounded(dc, brush, 8.0, ry, vw - 16.0, row_h, 8.0, theme.tab_active_bg);
                    self.stroke_rounded(dc, brush, 8.0, ry, vw - 16.0, row_h, 8.0, theme.border, 1.0);
                    self.fill_rounded(dc, brush, 10.0, ry + 7.0, 3.0, row_h - 14.0, 1.5, theme.accent);
                } else if hovered {
                    self.fill_rounded(dc, brush, 8.0, ry, vw - 16.0, row_h, 8.0, theme.surface_hover);
                }
                let ico = if tab.pdf.is_some() {
                    IconKind::FilePdf
                } else if tab.ephemeral {
                    IconKind::Ghost
                } else {
                    IconKind::FileText
                };
                if expanded {
                    draw_icon(
                        dc,
                        brush,
                        rs,
                        ico,
                        22.0,
                        ry + row_h * 0.5,
                        12.5,
                        if active { theme.accent } else { theme.text_secondary },
                        1.3,
                    );
                    let fmt = if active { ui_bold } else { ui_small };
                    self.draw_ui_text(
                        dc,
                        brush,
                        fmt,
                        tab.display_title(),
                        33.0,
                        ry,
                        vw - 30.0,
                        ry + row_h,
                        if active { theme.text } else { theme.text_secondary },
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    );
                    let cx = vw - 19.0;
                    let cy = ry + row_h * 0.5;
                    let dirty = tab.is_dirty();
                    if dirty && ui.hover_tab_close != Some(idx) {
                        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                        brush.SetColor(&theme.accent);
                        dc.FillEllipse(&windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE { point: crate::screen_painter::pt(cx, cy), radiusX: 3.0, radiusY: 3.0 }, brush);
                        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                    } else if hovered || active || ui.hover_tab_close == Some(idx) {
                        let close_col = if ui.hover_tab_close == Some(idx) { theme.text } else { theme.text_muted };
                        self.draw_x_icon(dc, brush, cx, cy, 3.6, close_col, 1.2);
                    }
                } else {
                    draw_icon(
                        dc,
                        brush,
                        rs,
                        ico,
                        vw * 0.5 + 1.0,
                        ry + row_h * 0.5,
                        14.0,
                        if active { theme.accent } else { theme.text_secondary },
                        1.35,
                    );
                    if tab.is_dirty() {
                        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                        brush.SetColor(&theme.accent);
                        dc.FillEllipse(&windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE { point: crate::screen_painter::pt(vw - 13.0, ry + 8.0), radiusX: 2.5, radiusY: 2.5 }, brush);
                        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                    }
                }
            }
            ry += step;
        }
        dc.PopAxisAlignedClip();

        // Edge-style "+ New tab   Ctrl+N" placed directly below the last tab (or anchored if overflow)
        self.fill_rect(dc, brush, 10.0, nt_y - 3.0, vw - 20.0, 1.0, theme.border_subtle);
        if ui.hover_new_tab {
            self.fill_rounded(dc, brush, 8.0, nt_y + 1.0, vw - 16.0, 29.0, 8.0, theme.surface_hover);
        }
        if expanded {
            draw_icon(dc, brush, rs, IconKind::Plus, 22.0, nt_y + 15.5, 13.0, theme.text_secondary, 1.4);
            self.draw_ui_text(dc, brush, ui_small, "New tab", 34.0, nt_y + 1.0, vw - 52.0, nt_y + 30.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.draw_ui_text(dc, brush, ui_micro, "Ctrl+N", vw - 52.0, nt_y + 1.0, vw - 14.0, nt_y + 30.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);
        } else {
            draw_icon(dc, brush, rs, IconKind::Plus, vw * 0.5, nt_y + 15.5, 14.0, theme.text_secondary, 1.4);
        }
    }

    pub(crate) unsafe fn draw_vault_drawer(
        &mut self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        tabs: &[TabDoc],
        ui: &UiSnapshot,
        vault_root: &Path,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let top = metrics.editor_top;
        let bottom = metrics.editor_bottom;
        let h = metrics.editor_h;

        // 1. Folders Sidebar (Pane 1)
        let vx = metrics.vtabs_w;
        if metrics.folders_w > 20.0 {
            let fw = metrics.folders_w;
            self.fill_rect(dc, brush, vx, top, fw, h, theme.rail_bg);
            self.fill_rect(dc, brush, vx + fw - 1.0, top, 1.0, h, theme.border_subtle);

            if let (Some(ui_small), Some(ui_micro)) = (&self.ui_small_fmt.clone(), &self.ui_micro_fmt.clone()) {
                let mut iy = top + 12.0;
                // Quick-jump Today's Daily Note
                if ui.hover_region == HitRegion::VaultDailyNote {
                    self.fill_rounded(dc, brush, vx + 8.0, iy, fw - 16.0, 28.0, 7.0, theme.surface_hover);
                }
                draw_icon(dc, brush, rs, IconKind::Calendar, vx + 22.0, iy + 14.0, 14.0, theme.accent, 1.35);
                self.draw_ui_text(
                    dc,
                    brush,
                    ui_small,
                    "Today",
                    vx + 35.0,
                    iy,
                    vx + fw - 14.0,
                    iy + 28.0,
                    theme.text,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                iy += 31.0;

                for (view, icon, label, count) in nav_items(ui) {
                    let active = ui.vault.view == view && (view != VaultView::Folder);
                    let hovered = ui.vault.hover_nav == Some(view);
                    if active {
                        self.fill_rounded(dc, brush, vx + 8.0, iy, fw - 16.0, 28.0, 7.0, theme.accent_soft);
                        let bar_hi = crate::screen_painter::color_mix(theme.accent, hex(0xFFFFFF, 1.0), 0.25);
                        self.fill_linear_gradient_rounded(
                            dc,
                            vx + 9.0,
                            iy + 7.0,
                            3.0,
                            14.0,
                            1.5,
                            (vx + 9.0, iy + 7.0),
                            (vx + 9.0, iy + 21.0),
                            &[(0.0, bar_hi), (1.0, theme.accent)],
                        );
                    } else if hovered {
                        self.fill_rounded(dc, brush, vx + 8.0, iy, fw - 16.0, 28.0, 7.0, theme.surface_hover);
                    }
                    let col = if active { theme.accent } else { theme.text_secondary };
                    draw_icon(dc, brush, rs, icon, vx + 22.0, iy + 14.0, 14.0, col, 1.35);
                    self.draw_ui_text(
                        dc,
                        brush,
                        ui_small,
                        label,
                        vx + 35.0,
                        iy,
                        vx + fw - 36.0,
                        iy + 28.0,
                        if active { theme.accent } else { theme.text },
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    );
                    if count > 0 {
                        self.draw_ui_text(
                            dc,
                            brush,
                            ui_small,
                            &format!("{count}"),
                            vx + fw - 36.0,
                            iy,
                            vx + fw - 14.0,
                            iy + 28.0,
                            theme.text_muted,
                            DWRITE_TEXT_ALIGNMENT_TRAILING,
                        );
                    }
                    iy += 31.0;
                }

                // FOLDERS Header + New Folder "+" button
                iy += 10.0;
                self.draw_ui_text(dc, brush, ui_micro, "FOLDERS", vx + 14.0, iy, vx + fw - 38.0, iy + 20.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                draw_icon(dc, brush, rs, IconKind::FolderPlus, vx + fw - 22.0, iy + 10.0, 14.0, theme.accent, 1.35);
                iy += 24.0;

                let trash_footer_h = 44.0;
                let scroll_bottom = bottom - trash_footer_h;
                dc.PushAxisAlignedClip(
                    &D2D_RECT_F { left: vx, top: iy, right: vx + fw - 1.0, bottom: scroll_bottom },
                    D2D1_ANTIALIAS_MODE_ALIASED,
                );
                let mut fy = iy - ui.vault.folders_scroll;
                for (idx, f) in ui.vault.folders.iter().enumerate() {
                    if fy + 28.0 >= iy && fy <= scroll_bottom {
                        let active = ui.vault.view == VaultView::Folder
                            && ui.vault.active_folder.as_deref() == Some(f.rel_path.as_str());
                        let hovered = ui.vault.hover_folder == Some(idx);
                        if active {
                            self.fill_rounded(dc, brush, vx + 8.0, fy, fw - 16.0, 27.0, 7.0, theme.accent_soft);
                            let bar_hi = crate::screen_painter::color_mix(theme.accent, hex(0xFFFFFF, 1.0), 0.25);
                            self.fill_linear_gradient_rounded(
                                dc,
                                vx + 9.0,
                                fy + 6.5,
                                3.0,
                                14.0,
                                1.5,
                                (vx + 9.0, fy + 6.5),
                                (vx + 9.0, fy + 20.5),
                                &[(0.0, bar_hi), (1.0, theme.accent)],
                            );
                        } else if hovered {
                            self.fill_rounded(dc, brush, vx + 8.0, fy, fw - 16.0, 27.0, 7.0, theme.surface_hover);
                        }
                        let indent = (f.depth.min(3) as f32) * 12.0;
                        let ico_col = if active { theme.accent } else { theme.text_secondary };
                        draw_icon(dc, brush, rs, IconKind::Folder, vx + 22.0 + indent, fy + 13.5, 13.5, ico_col, 1.3);
                        let name_r = if hovered { vx + fw - 48.0 } else { vx + fw - 34.0 };
                        self.draw_ui_text(
                            dc,
                            brush,
                            ui_small,
                            &f.name,
                            vx + 35.0 + indent,
                            fy,
                            name_r,
                            fy + 27.0,
                            if active { theme.accent } else { theme.text },
                            DWRITE_TEXT_ALIGNMENT_LEADING,
                        );
                        if hovered {
                            draw_icon(dc, brush, rs, IconKind::Edit, vx + fw - 36.0, fy + 13.5, 11.0, theme.text_muted, 1.25);
                            draw_icon(dc, brush, rs, IconKind::Trash, vx + fw - 18.0, fy + 13.5, 11.0, theme.text_muted, 1.25);
                        } else if f.note_count > 0 {
                            self.draw_ui_text(dc, brush, ui_small, &format!("{}", f.note_count), vx + fw - 34.0, fy, vx + fw - 14.0, fy + 27.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);
                        }
                    }
                    fy += 29.0;
                }

                // Compact Tags list below folders when tags exist
                if !ui.vault.tags.is_empty() {
                    fy += 10.0;
                    if fy + 20.0 >= iy && fy <= scroll_bottom {
                        self.draw_ui_text(dc, brush, ui_micro, "TAGS", vx + 14.0, fy, vx + fw - 14.0, fy + 18.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                    fy += 22.0;
                    for (t, cnt) in ui.vault.tags.iter().take(12) {
                        if fy + 24.0 > scroll_bottom {
                            break;
                        }
                        if fy + 24.0 >= iy {
                            let active = ui.vault.tag_filter.as_deref() == Some(t.as_str());
                            if active {
                                self.fill_rounded(dc, brush, vx + 8.0, fy, fw - 16.0, 24.0, 6.0, theme.accent_soft);
                            }
                            draw_icon(dc, brush, rs, IconKind::Tag, vx + 22.0, fy + 12.0, 12.0, if active { theme.accent } else { theme.text_muted }, 1.25);
                            self.draw_ui_text(dc, brush, ui_small, &format!("#{t}"), vx + 34.0, fy, vx + fw - 34.0, fy + 24.0, if active { theme.accent } else { theme.text_secondary }, DWRITE_TEXT_ALIGNMENT_LEADING);
                            self.draw_ui_text(dc, brush, ui_small, &format!("{cnt}"), vx + fw - 34.0, fy, vx + fw - 14.0, fy + 24.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);
                        }
                        fy += 25.0;
                    }
                }
                dc.PopAxisAlignedClip();

                // Bottom-pinned Recently Deleted (Trash)
                let ty = bottom - 38.0;
                self.fill_rect(dc, brush, vx + 10.0, ty - 4.0, fw - 20.0, 1.0, theme.border_subtle);
                let t_active = ui.vault.view == VaultView::Trash;
                if t_active {
                    self.fill_rounded(dc, brush, vx + 8.0, ty, fw - 16.0, 28.0, 7.0, theme.accent_soft);
                }
                draw_icon(dc, brush, rs, IconKind::Trash, vx + 22.0, ty + 14.0, 13.5, if t_active { theme.accent } else { theme.text_muted }, 1.3);
                self.draw_ui_text(dc, brush, ui_small, "Trash", vx + 35.0, ty, vx + fw - 54.0, ty + 28.0, if t_active { theme.accent } else { theme.text_secondary }, DWRITE_TEXT_ALIGNMENT_LEADING);
                if t_active && !ui.vault.notes.is_empty() {
                    self.draw_ui_text(dc, brush, ui_small, "Empty", vx + fw - 54.0, ty, vx + fw - 12.0, ty + 28.0, theme.danger, DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
            }
        }

        // 2. Note List Panel (Pane 2)
        if metrics.list_w <= 20.0 {
            return;
        }
        let lx = vx + metrics.folders_w;
        let lw = metrics.list_w;
        self.fill_rect(dc, brush, lx, top, lw, h, theme.drawer_bg);
        self.fill_rect(dc, brush, lx + lw - 1.0, top, 1.0, h, theme.border_subtle);

        let Some(ref ui_h2) = self.ui_h2_fmt.clone() else { return };
        let Some(ref ui_small) = self.ui_small_fmt.clone() else { return };
        let Some(ref ui_micro) = self.ui_micro_fmt.clone() else { return };
        let Some(ref ui_card) = self.ui_card_title_fmt.clone() else { return };

        let heading = match ui.vault.view {
            VaultView::Trash => "Recently Deleted".to_owned(),
            VaultView::Pinned => "Pinned".to_owned(),
            VaultView::Locked => "Locked Notes".to_owned(),
            VaultView::Folder => ui
                .vault
                .active_folder
                .as_deref()
                .and_then(|s| s.rsplit('/').next())
                .unwrap_or("Folder")
                .to_owned(),
            _ => "All Notes".to_owned(),
        };
        let sub = format!("{} notes", ui.vault.notes.len());
        self.draw_ui_text(dc, brush, ui_h2, &heading, lx + 14.0, top + 10.0, lx + lw - 78.0, top + 34.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
        self.draw_ui_text(dc, brush, ui_small, &sub, lx + 14.0, top + 31.0, lx + lw - 78.0, top + 48.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

        // Gallery Grid toggle button (left of "+")
        let gbx = lx + lw - 72.0;
        let gby = top + 15.0;
        if ui.hover_region == HitRegion::VaultGalleryToggle {
            self.fill_rounded(dc, brush, gbx, gby, 26.0, 26.0, 6.0, theme.surface_hover);
        }
        draw_icon(dc, brush, rs, IconKind::GridView, gbx + 13.0, gby + 13.0, 14.0, theme.text_secondary, 1.35);

        // Clean "+" New Note button
        let nbx = lx + lw - 40.0;
        let nby = top + 14.0;
        self.fill_rounded(dc, brush, nbx, nby, 28.0, 28.0, 14.0, theme.accent);
        draw_icon(dc, brush, rs, IconKind::Plus, nbx + 14.0, nby + 14.0, 14.0, hex(0xFFFFFF, 1.0), 1.8);

        // Search Bar
        let sx = lx + 12.0;
        let sy = top + 54.0;
        let sw = lw - 24.0;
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
        let has_scope = ui.vault.view == VaultView::Folder && ui.vault.active_folder.is_some();
        let scope_w = if has_scope { 46.0 } else { 0.0 };
        let clear_w = if !ui.vault.search_query.is_empty() { 22.0 } else { 8.0 };
        let right_pad = clear_w + scope_w + if has_scope { 4.0 } else { 0.0 };
        let search_txt = if ui.vault.search_query.is_empty() { "Search" } else { &ui.vault.search_query };
        self.draw_ui_text(
            dc,
            brush,
            ui_small,
            search_txt,
            sx + 28.0,
            sy,
            sx + sw - right_pad,
            sy + sh,
            if ui.vault.search_query.is_empty() { theme.text_muted } else { theme.text },
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        if ui.vault.search_focused {
            self.draw_input_caret(dc, brush, ui_small, &ui.vault.search_query, sx + 28.0, sy, sy + sh, sx + sw - right_pad, ui.caret_visible, theme.accent);
        }
        if !ui.vault.search_query.is_empty() {
            draw_icon(dc, brush, rs, IconKind::Close, sx + sw - scope_w - if has_scope { 16.0 } else { 14.0 }, sy + sh * 0.5, 11.0, theme.text_muted, 1.4);
        }
        if has_scope {
            let px = sx + sw - scope_w - 3.0;
            let py = sy + 4.0;
            let ph = sh - 8.0;
            let scoped = ui.vault.search_in_folder;
            let bg = if scoped { theme.accent_soft } else { theme.surface_hover };
            let fg = if scoped { theme.accent } else { theme.text_muted };
            self.fill_rounded(dc, brush, px, py, scope_w, ph, 5.0, bg);
            self.draw_ui_text(dc, brush, ui_small, if scoped { "Folder" } else { "All" }, px, py, px + scope_w, py + ph, fg, DWRITE_TEXT_ALIGNMENT_CENTER);
        }

        let list_top = sy + sh + 10.0;
        dc.PushAxisAlignedClip(
            &D2D_RECT_F { left: lx, top: list_top, right: lx + lw - 1.0, bottom },
            D2D1_ANTIALIAS_MODE_ALIASED,
        );

        let active_path = tabs.get(ui.active_tab).and_then(|t| t.path.as_ref());
        if ui.vault.notes.is_empty() {
            let cy = list_top + 60.0;
            draw_icon(dc, brush, rs, IconKind::Notes, lx + lw * 0.5, cy, 24.0, theme.text_muted, 1.2);
            self.draw_ui_text(dc, brush, ui_card, "No notes", lx + 16.0, cy + 20.0, lx + lw - 16.0, cy + 42.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_CENTER);
            self.draw_ui_text(dc, brush, ui_small, "Click + to create a note", lx + 16.0, cy + 42.0, lx + lw - 16.0, cy + 62.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
        } else {
            let mut cy = list_top - ui.vault.drawer_scroll;
            let now_day = current_local_day();
            let mut last_bucket = "";
            let mut printed_pinned = false;
            let card_h = 68.0;
            let gap = 6.0;

            for (idx, note) in ui.vault.notes.iter().enumerate() {
                if ui.vault.view != VaultView::Trash {
                    if note.pinned && !printed_pinned {
                        printed_pinned = true;
                        last_bucket = "PINNED";
                        if cy + 20.0 >= list_top && cy <= bottom {
                            self.draw_ui_text(dc, brush, ui_micro, "PINNED", lx + 16.0, cy, lx + lw - 14.0, cy + 18.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                        }
                        cy += 20.0;
                    } else if !note.pinned {
                        let (bucket, _) = note_date_bucket(note.mtime_ms, now_day);
                        if bucket != last_bucket {
                            last_bucket = bucket;
                            if cy + 22.0 >= list_top && cy <= bottom {
                                self.draw_ui_text(dc, brush, ui_micro, bucket, lx + 16.0, cy + 2.0, lx + lw - 14.0, cy + 18.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                            }
                            cy += 22.0;
                        }
                    }
                }
                if cy + card_h >= list_top - 6.0 && cy <= bottom {
                    let is_open = active_path == Some(&note.abs_path);
                    let hovered = ui.vault.hover_card == Some(idx);
                    let (_, date_lbl) = note_date_bucket(note.mtime_ms, now_day);
                    self.draw_note_list_item(
                        dc,
                        brush,
                        rs,
                        note,
                        vault_root,
                        date_lbl,
                        lx + 10.0,
                        cy,
                        lw - 20.0,
                        card_h,
                        is_open,
                        hovered,
                        ui_card,
                        ui_small,
                    );
                }
                cy += card_h + gap;
            }
        }

        dc.PopAxisAlignedClip();
    }

    unsafe fn draw_note_list_item(
        &mut self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        note: &VaultNoteSummary,
        vault_root: &Path,
        date_lbl: &str,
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
        let bg = if is_open {
            theme.accent_soft
        } else if hovered {
            theme.surface_hover
        } else {
            theme.surface_bg
        };
        self.fill_rounded(dc, brush, x, y, w, h, 9.0, bg);
        if is_open {
            self.fill_rounded(dc, brush, x + 2.0, y + 10.0, 3.0, h - 20.0, 1.5, theme.accent);
        }
        self.stroke_rounded(
            dc,
            brush,
            x,
            y,
            w,
            h,
            9.0,
            if is_open {
                D2D1_COLOR_F { a: 0.40, ..theme.accent }
            } else {
                theme.border_subtle
            },
            1.0,
        );

        let thumb_path = note
            .first_image
            .as_deref()
            .filter(|_| !note.encrypted)
            .map(|t| resolve_note_asset(Some(&note.abs_path), vault_root, t));
        let has_thumb = thumb_path.as_ref().map(|p| p.exists()).unwrap_or(false);
        let right_reserve = if has_thumb && hovered {
            104.0
        } else if has_thumb || hovered {
            58.0
        } else {
            12.0
        };

        let mut tx = x + 12.0;
        if note.encrypted {
            draw_icon(dc, brush, rs, IconKind::Lock, tx + 5.0, y + 18.0, 11.5, theme.accent, 1.3);
            tx += 15.0;
        } else if note.pinned {
            draw_icon(dc, brush, rs, IconKind::PinFilled, tx + 5.0, y + 18.0, 10.5, theme.warn, 1.2);
            tx += 14.0;
        }

        self.draw_ui_text(
            dc,
            brush,
            ui_card,
            &note.title,
            tx,
            y + 7.0,
            x + w - right_reserve,
            y + 27.0,
            theme.text,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );

        // Date + Folder + clean preview
        let folder_short = if note.folder_rel.is_empty() {
            String::new()
        } else {
            format!(" · {}", note.folder_rel.rsplit('/').next().unwrap_or(&note.folder_rel))
        };
        let preview_raw = if note.encrypted {
            "Locked Note".to_owned()
        } else {
            clean_preview_text(&note.excerpt)
        };
        let line2 = if preview_raw.is_empty() {
            format!("{date_lbl}{folder_short}")
        } else {
            format!("{date_lbl}  {preview_raw}")
        };
        self.draw_ui_text(
            dc,
            brush,
            ui_small,
            &line2,
            x + 12.0,
            y + 30.0,
            x + w - right_reserve,
            y + 54.0,
            theme.text_secondary,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );

        // Real Photo Thumbnail on right (clipped smoothly with rounded corners)
        if let Some(ref tp) = thumb_path {
            if let Some((bmp, _iw, _ih)) = self.get_or_load_image(dc, tp) {
                let tx_i = x + w - 52.0;
                let ty_i = y + 13.0;
                let sz = 42.0;
                self.draw_rounded_bitmap(
                    dc,
                    &bmp,
                    D2D_RECT_F { left: tx_i, top: ty_i, right: tx_i + sz, bottom: ty_i + sz },
                    7.0,
                );
                self.stroke_rounded(dc, brush, tx_i, ty_i, sz, sz, 7.0, theme.border, 1.0);
            }
        }

        if hovered {
            let bx = if has_thumb {
                x + w - 100.0
            } else {
                x + w - 48.0
            };
            let by = if has_thumb { y + 24.0 } else { y + 8.0 };
            self.fill_rounded(dc, brush, bx, by, 20.0, 20.0, 5.0, theme.overlay_bg);
            draw_icon(dc, brush, rs, if note.pinned { IconKind::PinFilled } else { IconKind::Pin }, bx + 10.0, by + 10.0, 11.0, if note.pinned { theme.warn } else { theme.text_muted }, 1.25);
            self.fill_rounded(dc, brush, bx + 22.0, by, 20.0, 20.0, 5.0, theme.overlay_bg);
            draw_icon(dc, brush, rs, if note.trashed { IconKind::Restore } else { IconKind::Trash }, bx + 32.0, by + 10.0, 11.0, if note.trashed { theme.accent } else { theme.text_muted }, 1.25);
        }
    }

    pub(crate) fn gallery_header_rects(
        x0: f32,
        w: f32,
        hy: f32,
    ) -> ([f32; 4], Option<[f32; 4]>, Option<[f32; 4]>, Option<[f32; 4]>, f32) {
        let hx = x0 + 28.0;
        let rx_end = x0 + w - 28.0;
        let sw = 170.0f32.min((w * 0.25).max(110.0));
        let rx = (rx_end - sw).max(hx + 90.0);
        let search_rect = [rx, hy + 2.0, (rx_end - rx).max(80.0), 30.0];
        let vbx = rx - 66.0;
        let list_btn = if vbx > hx + 160.0 { Some([vbx, hy + 2.0, 56.0, 30.0]) } else { None };
        let ipx = vbx - 102.0;
        let pdf_btn = if ipx > hx + 160.0 { Some([ipx, hy + 2.0, 94.0, 30.0]) } else { None };
        let cnx = ipx - 106.0;
        let create_btn = if cnx > hx + 140.0 { Some([cnx, hy + 2.0, 98.0, 30.0]) } else { None };
        let title_r = create_btn
            .or(pdf_btn)
            .or(list_btn)
            .map(|r| r[0] - 12.0)
            .unwrap_or(search_rect[0] - 12.0)
            .max(hx + 72.0);
        (search_rect, list_btn, pdf_btn, create_btn, title_r)
    }

    pub(crate) unsafe fn draw_gallery_workspace(
        &mut self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        tabs: &[TabDoc],
        ui: &UiSnapshot,
        vault_root: &Path,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let x0 = metrics.vault_w;
        let w = (metrics.primary.x + metrics.primary.w - x0).max(200.0);
        let top = metrics.editor_top;
        let h = metrics.editor_h;

        self.fill_rect(dc, brush, x0, top, w, h, theme.canvas_bg);

        let Some(ref ui_title) = self.ui_title_fmt.clone() else { return };
        let Some(ref ui_small) = self.ui_small_fmt.clone() else { return };
        let Some(ref ui_card) = self.ui_card_title_fmt.clone() else { return };

        let heading = match ui.vault.view {
            VaultView::Trash => "Recently Deleted".to_owned(),
            VaultView::Pinned => "Pinned".to_owned(),
            VaultView::Locked => "Locked Notes".to_owned(),
            VaultView::Folder => ui
                .vault
                .active_folder
                .as_deref()
                .and_then(|s| s.rsplit('/').next())
                .unwrap_or("Folder")
                .to_owned(),
            _ => "Folders".to_owned(),
        };
        let hx = x0 + 28.0;
        let hy = top + 18.0;
        let (search_r, list_opt, pdf_opt, create_opt, title_r) = Self::gallery_header_rects(x0, w, hy);
        self.draw_ui_text(dc, brush, ui_title, &heading, hx, hy, title_r, hy + 34.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);

        // Top action pills (Samsung Notes Folder Gallery style: Create note | Import PDF | List View | Search)
        let [rx, sry, sw, srh] = search_r;
        self.fill_rounded(dc, brush, rx, sry, sw, srh, 15.0, theme.input_bg);
        self.stroke_rounded(dc, brush, rx, sry, sw, srh, 15.0, if ui.vault.search_focused { theme.accent } else { theme.border_subtle }, 1.1);
        draw_icon(dc, brush, rs, IconKind::Search, rx + 14.0, sry + 15.0, 12.5, theme.text_muted, 1.35);
        let g_has_scope = ui.vault.view == VaultView::Folder && ui.vault.active_folder.is_some();
        let g_scope_w = if g_has_scope { 48.0 } else { 0.0 };
        let clear_pad = if !ui.vault.search_query.is_empty() { 26.0 } else { 12.0 } + g_scope_w;
        let sq = if ui.vault.search_query.is_empty() { "Search" } else { &ui.vault.search_query };
        self.draw_ui_text(dc, brush, ui_small, sq, rx + 28.0, sry, rx + sw - clear_pad, sry + srh, if ui.vault.search_query.is_empty() { theme.text_muted } else { theme.text }, DWRITE_TEXT_ALIGNMENT_LEADING);
        if ui.vault.search_focused {
            self.draw_input_caret(dc, brush, ui_small, &ui.vault.search_query, rx + 28.0, sry, sry + srh, rx + sw - clear_pad, ui.caret_visible, theme.accent);
        }
        if !ui.vault.search_query.is_empty() {
            let cx = rx + sw - g_scope_w - if g_has_scope { 18.0 } else { 14.0 };
            self.draw_x_icon(dc, brush, cx, sry + 15.0, 3.6, if ui.hover_region == HitRegion::VaultSearchClear { theme.text } else { theme.text_muted }, 1.25);
        }
        if g_has_scope {
            let px = rx + sw - g_scope_w - 4.0;
            let py = sry + 4.0;
            let ph = srh - 8.0;
            let scoped = ui.vault.search_in_folder;
            self.fill_rounded(dc, brush, px, py, g_scope_w, ph, 11.0, if scoped { theme.accent_soft } else { theme.surface_hover });
            self.draw_ui_text(dc, brush, ui_small, if scoped { "Folder" } else { "All" }, px, py, px + g_scope_w, py + ph, if scoped { theme.accent } else { theme.text_muted }, DWRITE_TEXT_ALIGNMENT_CENTER);
        }

        if let Some([vbx, _, vbw, vbh]) = list_opt {
            self.fill_rounded(dc, brush, vbx, sry, vbw, vbh, 7.0, if ui.hover_region == HitRegion::VaultGalleryToggle { theme.surface_hover } else { theme.input_bg });
            draw_icon(dc, brush, rs, IconKind::Notes, vbx + 14.0, sry + 15.0, 13.0, theme.text_secondary, 1.3);
            self.draw_ui_text(dc, brush, ui_small, "List", vbx + 24.0, sry, vbx + vbw - 4.0, sry + vbh, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        if let Some([ipx, _, ipw, iph]) = pdf_opt {
            self.fill_rounded(dc, brush, ipx, sry, ipw, iph, 7.0, if ui.hover_region == HitRegion::VaultImportPdf { theme.surface_hover } else { theme.input_bg });
            draw_icon(dc, brush, rs, IconKind::FilePdf, ipx + 14.0, sry + 15.0, 13.0, theme.text_secondary, 1.3);
            self.draw_ui_text(dc, brush, ui_small, "Import PDF", ipx + 24.0, sry, ipx + ipw - 4.0, sry + iph, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        if let Some([cnx, _, cnw, cnh]) = create_opt {
            let cta_hi = crate::screen_painter::color_mix(theme.accent, hex(0xFFFFFF, 1.0), 0.16);
            self.fill_soft_shadow_rounded(dc, brush, cnx, sry, cnw, cnh, 15.0, 5.0);
            self.fill_linear_gradient_rounded(
                dc,
                cnx,
                sry,
                cnw,
                cnh,
                15.0,
                (cnx, sry),
                (cnx + cnw, sry + cnh),
                &[(0.0, cta_hi), (1.0, theme.accent)],
            );
            draw_icon(dc, brush, rs, IconKind::Plus, cnx + 15.0, sry + 15.0, 13.0, hex(0xFFFFFF, 1.0), 1.6);
            self.draw_ui_text(dc, brush, ui_small, "Create note", cnx + 24.0, sry, cnx + cnw - 4.0, sry + cnh, hex(0xFFFFFF, 1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
        }

        let grid_top = top + 68.0;
        dc.PushAxisAlignedClip(&D2D_RECT_F { left: x0, top: grid_top, right: x0 + w, bottom: top + h }, D2D1_ANTIALIAS_MODE_ALIASED);

        let card_w = 172.0f32;
        let thumb_h = 152.0f32;
        let row_h = 216.0f32;
        let gap = 20.0f32;
        let usable_w = (w - 56.0).max(card_w);
        let cols = ((usable_w + gap) / (card_w + gap)).floor().max(1.0) as usize;
        let gx0 = hx;
        let now_day = current_local_day();
        let active_path = tabs.get(ui.active_tab).and_then(|t| t.path.as_ref());
        let notes_snap = &ui.vault.notes;
        if notes_snap.is_empty() {
            let empty_msg = if !ui.vault.search_query.is_empty() {
                "No notes match your search"
            } else if ui.vault.view == VaultView::Trash {
                "Recently Deleted is empty"
            } else {
                "No notes here yet — press Ctrl+N or click Create note"
            };
            self.draw_ui_text(dc, brush, ui_small, empty_msg, hx, grid_top + 40.0, x0 + w - 28.0, grid_top + 72.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
        }

        for (idx, note) in notes_snap.iter().enumerate() {
            let col = idx % cols;
            let row = idx / cols;
            let cx = gx0 + col as f32 * (card_w + gap);
            let cy = grid_top + 10.0 + row as f32 * (row_h + gap) - ui.vault.workspace_scroll;
            if cy + row_h < grid_top || cy > top + h {
                continue;
            }
            let hovered = ui.vault.hover_card == Some(idx);
            let is_open = active_path == Some(&note.abs_path);

            // Tactile layered paper-folio stack silhouette behind each card!
            let back_col = crate::screen_painter::color_mix(
                theme.sheet_bg,
                theme.canvas_bg,
                if theme.kind.is_dark() { 0.45 } else { 0.38 },
            );
            self.fill_rounded(dc, brush, cx + 4.0, cy + 4.0, card_w, thumb_h, 14.0, back_col);
            self.stroke_rounded(dc, brush, cx + 4.0, cy + 4.0, card_w, thumb_h, 14.0, theme.border_subtle, 0.8);

            self.fill_soft_shadow_rounded(dc, brush, cx, cy, card_w, thumb_h, 14.0, if hovered { 8.0 } else { 5.5 });
            self.fill_elevated_surface(
                dc,
                brush,
                cx,
                cy,
                card_w,
                thumb_h,
                14.0,
                theme.sheet_bg,
                if is_open || hovered { theme.accent } else { theme.border_subtle },
            );
            if is_open || hovered {
                self.stroke_rounded(dc, brush, cx, cy, card_w, thumb_h, 14.0, theme.accent, 1.6);
            }
            if is_open {
                let hi = crate::screen_painter::color_mix(theme.accent, hex(0xFFFFFF, 1.0), 0.30);
                self.fill_linear_gradient_rounded(
                    dc,
                    cx + 16.0,
                    cy + 1.0,
                    card_w - 32.0,
                    3.0,
                    1.5,
                    (cx + 16.0, cy),
                    (cx + card_w - 16.0, cy),
                    &[(0.0, theme.accent), (0.6, hi), (1.0, D2D1_COLOR_F { a: 0.0, ..theme.accent })],
                );
            }

            let thumb_path = note
                .first_image
                .as_deref()
                .filter(|_| !note.encrypted)
                .map(|t| resolve_note_asset(Some(&note.abs_path), vault_root, t));
            let has_img = if let Some(ref tp) = thumb_path {
                if let Some((bmp, _, _)) = self.get_or_load_image(dc, tp) {
                    self.draw_rounded_bitmap(
                        dc,
                        &bmp,
                        D2D_RECT_F { left: cx + 2.0, top: cy + 2.0, right: cx + card_w - 2.0, bottom: cy + thumb_h - 2.0 },
                        12.0,
                    );
                    true
                } else {
                    false
                }
            } else {
                false
            };

            if note.encrypted {
                draw_icon(dc, brush, rs, IconKind::Lock, cx + card_w * 0.5, cy + thumb_h * 0.5, 28.0, theme.accent, 1.5);
            } else if !has_img {
                for r in 1..6 {
                    let ly = cy + r as f32 * 24.0;
                    self.fill_rect(dc, brush, cx + 14.0, ly, card_w - 28.0, 1.0, theme.dot_grid);
                }
                let prev = clean_preview_text(&note.excerpt);
                self.draw_ui_text(dc, brush, ui_small, if prev.is_empty() { "Empty note" } else { &prev }, cx + 14.0, cy + 16.0, cx + card_w - 14.0, cy + thumb_h - 14.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING);
            }

            if note.pinned && !hovered {
                draw_icon(dc, brush, rs, IconKind::PinFilled, cx + 16.0, cy + 16.0, 12.0, theme.warn, 1.2);
            }
            if hovered {
                let bx = cx + card_w - 50.0;
                self.fill_rounded(dc, brush, bx, cy + 8.0, 20.0, 20.0, 5.0, theme.overlay_bg);
                draw_icon(dc, brush, rs, if note.pinned { IconKind::PinFilled } else { IconKind::Pin }, bx + 10.0, cy + 18.0, 11.0, if note.pinned { theme.warn } else { theme.text_muted }, 1.25);
                self.fill_rounded(dc, brush, bx + 22.0, cy + 8.0, 20.0, 20.0, 5.0, theme.overlay_bg);
                draw_icon(dc, brush, rs, if note.trashed { IconKind::Restore } else { IconKind::Trash }, bx + 32.0, cy + 18.0, 11.0, if note.trashed { theme.accent } else { theme.text_muted }, 1.25);
            }

            let (_, dlbl) = note_date_bucket(note.mtime_ms, now_day);
            self.draw_ui_text(dc, brush, ui_card, &note.title, cx + 4.0, cy + thumb_h + 6.0, cx + card_w - 4.0, cy + thumb_h + 30.0, theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);
            self.draw_ui_text(dc, brush, ui_small, dlbl, cx + 4.0, cy + thumb_h + 30.0, cx + card_w - 4.0, cy + row_h, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
        }

        dc.PopAxisAlignedClip();
    }

    pub(crate) unsafe fn draw_tasks_workspace(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        ui: &UiSnapshot,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let x0 = metrics.vault_w;
        let w = (metrics.primary.x + metrics.primary.w - x0).max(200.0);
        let top = metrics.editor_top;
        let h = metrics.editor_h;

        self.fill_rect(dc, brush, x0, top, w, h, theme.canvas_bg);
        dc.PushAxisAlignedClip(&D2D_RECT_F { left: x0, top, right: x0 + w, bottom: top + h }, D2D1_ANTIALIAS_MODE_ALIASED);

        if let (Some(ui_title), Some(_ui_micro), Some(ui_small), Some(ui_card)) = (
            &self.ui_title_fmt,
            &self.ui_micro_fmt,
            &self.ui_small_fmt,
            &self.ui_card_title_fmt,
        ) {
            let col_w = (w - 64.0).clamp(300.0, 720.0);
            let cx = x0 + (w - col_w) * 0.5;
            let done_cnt = ui.vault.tasks.iter().filter(|t| t.done).count();
            let total = ui.vault.tasks.len();

            self.draw_ui_text(dc, brush, ui_title, "Tasks", cx, top + 20.0, cx + 200.0, top + 50.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.draw_ui_text(dc, brush, ui_small, &format!("{done_cnt} of {total} completed"), cx + col_w - 180.0, top + 24.0, cx + col_w, top + 44.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);

            let frac = if total > 0 { done_cnt as f32 / total as f32 } else { 0.0 };
            self.fill_rounded(dc, brush, cx, top + 56.0, col_w, 4.0, 2.0, theme.border_subtle);
            if frac > 0.0 {
                let pw = (col_w * frac).max(8.0);
                let ok_hi = crate::screen_painter::color_mix(theme.success, hex(0xFFFFFF, 1.0), 0.24);
                self.fill_linear_gradient_rounded(
                    dc,
                    cx,
                    top + 56.0,
                    pw,
                    4.0,
                    2.0,
                    (cx, top + 56.0),
                    (cx + pw, top + 56.0),
                    &[(0.0, theme.success), (1.0, ok_hi)],
                );
            }

            let iy = top + 72.0;
            self.fill_rounded(dc, brush, cx, iy, col_w, 40.0, 10.0, theme.input_bg);
            self.stroke_rounded(dc, brush, cx, iy, col_w, 40.0, 10.0, if ui.vault.task_input_focused { theme.accent } else { theme.border }, 1.0);
            draw_icon(dc, brush, rs, IconKind::Plus, cx + 20.0, iy + 20.0, 14.0, theme.accent, 1.6);
            let tin = if ui.vault.task_input.is_empty() { "New task…" } else { &ui.vault.task_input };
            self.draw_ui_text(dc, brush, ui_card, tin, cx + 38.0, iy, cx + col_w - 16.0, iy + 40.0, if ui.vault.task_input.is_empty() { theme.text_muted } else { theme.text }, DWRITE_TEXT_ALIGNMENT_LEADING);
            if ui.vault.task_input_focused {
                self.draw_input_caret(dc, brush, ui_card, &ui.vault.task_input, cx + 38.0, iy, iy + 40.0, cx + col_w - 16.0, ui.caret_visible, theme.accent);
            }

        }
        let list_top = top + 126.0;
        dc.PopAxisAlignedClip();
        dc.PushAxisAlignedClip(&D2D_RECT_F { left: x0, top: list_top, right: x0 + w, bottom: top + h }, D2D1_ANTIALIAS_MODE_ALIASED);
        if let (Some(ui_micro), Some(ui_small), Some(ui_card)) = (
            &self.ui_micro_fmt,
            &self.ui_small_fmt,
            &self.ui_card_title_fmt,
        ) {
            let col_w = (w - 64.0).clamp(300.0, 720.0);
            let cx = x0 + (w - col_w) * 0.5;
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
                    self.fill_rounded(dc, brush, cx, ry, col_w, 40.0, 9.0, theme.surface_bg);
                    self.stroke_rounded(dc, brush, cx, ry, col_w, 40.0, 9.0, theme.border_subtle, 1.0);
                    let bx = cx + 13.0;
                    let by = ry + 11.0;
                    if t.done {
                        self.fill_rounded(dc, brush, bx, by, 18.0, 18.0, 5.0, theme.success);
                        draw_icon(dc, brush, rs, IconKind::Check, bx + 9.0, by + 9.0, 11.5, hex(0xFFFFFF, 1.0), 1.8);
                    } else {
                        self.stroke_rounded(dc, brush, bx, by, 18.0, 18.0, 5.0, theme.text_muted, 1.4);
                    }
                    let clean_txt = clean_preview_text(&t.text);
                    self.draw_ui_text(dc, brush, ui_card, &clean_txt, bx + 28.0, ry, cx + col_w - 170.0, ry + 40.0, if t.done { theme.text_muted } else { theme.text }, DWRITE_TEXT_ALIGNMENT_LEADING);
                    let pill_x = cx + col_w - 158.0;
                    self.fill_rounded(dc, brush, pill_x, ry + 8.0, 146.0, 24.0, 12.0, theme.accent_soft);
                    self.draw_ui_text(dc, brush, ui_small, &t.note_title, pill_x + 8.0, ry + 8.0, pill_x + 138.0, ry + 32.0, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                ry += 46.0;
            }
        }
        dc.PopAxisAlignedClip();
    }

    pub(crate) fn hit_test_vault(
        &self,
        x: f32,
        y: f32,
        width: f32,
        _height: f32,
        tab_count: usize,
        ui: &UiSnapshot,
    ) -> Option<HitRegion> {
        let m = self.last_metrics;
        if y < m.editor_top {
            if x >= 36.0 && x < 66.0 {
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
            if m.split_btn[2] > 0.0
                && x >= m.split_btn[0]
                && x <= m.split_btn[0] + m.split_btn[2]
                && y >= m.split_btn[1]
                && y <= m.split_btn[1] + m.split_btn[3]
            {
                return Some(HitRegion::TitleSplitBtn);
            }
            if m.share_btn[2] > 0.0
                && x >= m.share_btn[0]
                && x <= m.share_btn[0] + m.share_btn[2]
                && y >= m.share_btn[1]
                && y <= m.share_btn[1] + m.share_btn[3]
            {
                return Some(HitRegion::TitleShareBtn);
            }
            if m.theme_btn[2] > 0.0
                && x >= m.theme_btn[0]
                && x <= m.theme_btn[0] + m.theme_btn[2]
                && y >= m.theme_btn[1]
                && y <= m.theme_btn[1] + m.theme_btn[3]
            {
                return Some(HitRegion::TitleThemeBtn);
            }
            return None;
        }
        if y >= m.editor_bottom {
            return None;
        }

        // Pane 0: Edge-style Vertical Tabs Rail (hover-to-expand overlay or pinned)
        let draw_vw = vtabs_draw_width(ui, width);
        if draw_vw > 20.0 && x < draw_vw {
            let expanded = draw_vw > 72.0;
            if y >= m.editor_top + 4.0 && y <= m.editor_top + 35.0 {
                if expanded {
                    if x <= 38.0 {
                        return Some(HitRegion::VertTabsMenuBtn);
                    }
                    if x >= draw_vw - 38.0 {
                        return Some(HitRegion::VertTabsPin);
                    }
                    return Some(HitRegion::VertTabsBg);
                }
                return Some(HitRegion::VertTabsMenuBtn);
            }
            let (nt_y, is_inline) = vtabs_inline_new_tab_y(m.editor_top, m.editor_bottom, tab_count, ui.vtabs_scroll);
            if y >= nt_y && y <= nt_y + 32.0 {
                return Some(HitRegion::NewTab);
            }
            let list_top = m.editor_top + 38.0;
            let list_end = if is_inline { nt_y } else { m.editor_bottom - 38.0 };
            if y >= list_top && y < list_end {
                let ry_off = y - list_top + ui.vtabs_scroll;
                let idx = (ry_off / 35.0).floor() as isize;
                if idx >= 0 && (idx as usize) < tab_count && (ry_off % 35.0) <= 32.0 {
                    let ti = idx as usize;
                    if expanded && x >= draw_vw - 30.0 {
                        return Some(HitRegion::TabClose(ti));
                    }
                    return Some(HitRegion::Tab(ti));
                }
            }
            return Some(HitRegion::VertTabsBg);
        }

        if !ui.vault.open {
            return None;
        }

        let vx = m.vtabs_w;

        // Pane 1: Folders Sidebar
        if m.folders_w > 20.0 && x >= vx && x < vx + m.folders_w {
            let lx_rel = x - vx;
            let fw = m.folders_w;
            let ty = m.editor_bottom - 38.0;
            if y >= ty && y <= ty + 28.0 {
                if ui.vault.view == VaultView::Trash && !ui.vault.notes.is_empty() && lx_rel >= fw - 54.0 {
                    return Some(HitRegion::VaultEmptyTrash);
                }
                return Some(HitRegion::VaultNavView(VaultView::Trash));
            }

            let mut iy = m.editor_top + 12.0;
            if y >= iy && y <= iy + 28.0 {
                return Some(HitRegion::VaultDailyNote);
            }
            iy += 31.0;
            for (view, _, _, _) in nav_items(ui) {
                if y >= iy && y <= iy + 28.0 {
                    return Some(HitRegion::VaultNavView(view));
                }
                iy += 31.0;
            }
            iy += 10.0;
            if y >= iy && y <= iy + 22.0 && lx_rel >= fw - 38.0 {
                return Some(HitRegion::VaultFolderNew);
            }
            iy += 24.0;
            if y >= iy && y < ty {
                let fy_off = y - iy + ui.vault.folders_scroll;
                let idx = (fy_off / 29.0).floor() as isize;
                if idx >= 0 && (idx as usize) < ui.vault.folders.len() {
                    let i = idx as usize;
                    if lx_rel >= fw - 44.0 && lx_rel < fw - 26.0 {
                        return Some(HitRegion::VaultFolderRename(i));
                    }
                    if lx_rel >= fw - 26.0 {
                        return Some(HitRegion::VaultFolderDelete(i));
                    }
                    return Some(HitRegion::VaultFolderRow(i));
                }
                // Check tags area below folders
                let folders_h = ui.vault.folders.len() as f32 * 29.0;
                if !ui.vault.tags.is_empty() && fy_off >= folders_h + 32.0 {
                    let t_idx = ((fy_off - folders_h - 32.0) / 25.0).floor() as usize;
                    if t_idx < ui.vault.tags.len().min(12) {
                        return Some(HitRegion::VaultTagChip(t_idx));
                    }
                }
            }
            return Some(HitRegion::OverlayBody);
        }

        // Pane 2: Note List
        let list_x0 = vx + m.folders_w;
        if m.list_w > 20.0 && x >= list_x0 && x < list_x0 + m.list_w {
            let lx = list_x0;
            let lw = m.list_w;
            let gbx = lx + lw - 72.0;
            let gby = m.editor_top + 15.0;
            if x >= gbx - 2.0 && x <= gbx + 28.0 && y >= gby - 2.0 && y <= gby + 28.0 {
                return Some(HitRegion::VaultGalleryToggle);
            }
            let nbx = lx + lw - 40.0;
            let nby = m.editor_top + 14.0;
            if x >= nbx - 4.0 && x <= nbx + 32.0 && y >= nby - 4.0 && y <= nby + 32.0 {
                return Some(HitRegion::VaultNewNote);
            }
            let sx = lx + 12.0;
            let sy = m.editor_top + 54.0;
            let sw = lw - 24.0;
            if x >= sx && x <= sx + sw && y >= sy && y <= sy + 30.0 {
                let has_scope = ui.vault.view == VaultView::Folder && ui.vault.active_folder.is_some();
                let scope_w = if has_scope { 46.0 } else { 0.0 };
                if has_scope && x >= sx + sw - scope_w - 4.0 {
                    return Some(HitRegion::VaultSearchScopeToggle);
                }
                if !ui.vault.search_query.is_empty() && x >= sx + sw - scope_w - if has_scope { 26.0 } else { 24.0 } {
                    return Some(HitRegion::VaultSearchClear);
                }
                return Some(HitRegion::VaultSearchBox);
            }
            let list_top = sy + 40.0;
            if y >= list_top {
                let now_day = current_local_day();
                let mut cy = list_top - ui.vault.drawer_scroll;
                let mut last_bucket = "";
                let mut printed_pinned = false;
                let card_h = 68.0;
                let gap = 6.0;
                for (idx, note) in ui.vault.notes.iter().enumerate() {
                    if ui.vault.view != VaultView::Trash {
                        if note.pinned && !printed_pinned {
                            printed_pinned = true;
                            last_bucket = "PINNED";
                            cy += 20.0;
                        } else if !note.pinned {
                            let (bucket, _) = note_date_bucket(note.mtime_ms, now_day);
                            if bucket != last_bucket {
                                last_bucket = bucket;
                                cy += 22.0;
                            }
                        }
                    }
                    if y >= cy && y <= cy + card_h {
                        let bx0 = if note.first_image.as_ref().is_some_and(|_| !note.encrypted) {
                            lx + lw - 104.0
                        } else {
                            lx + lw - 58.0
                        };
                        let split_x = if note.first_image.as_ref().is_some_and(|_| !note.encrypted) {
                            lx + lw - 80.0
                        } else {
                            lx + lw - 34.0
                        };
                        let by0 = if note.first_image.as_ref().is_some_and(|_| !note.encrypted) { cy + 20.0 } else { cy + 8.0 };
                        if y >= by0 && y <= by0 + 24.0 && x >= bx0 && x <= bx0 + 48.0 {
                            if x < split_x {
                                return Some(HitRegion::VaultCardPin(idx));
                            }
                            return Some(HitRegion::VaultCardTrash(idx));
                        }
                        return Some(HitRegion::VaultCard(idx));
                    }
                    cy += card_h + gap;
                }
            }
            return Some(HitRegion::OverlayBody);
        }

        // Gallery Grid Full Canvas (Samsung Notes Folders view)
        if ui.vault.gallery_mode && ui.vault.view != VaultView::Tasks && x >= m.vault_w {
            let x0 = m.vault_w;
            let w = (m.primary.x + m.primary.w - x0).max(200.0);
            let hy = m.editor_top + 18.0;
            let (search_r, list_opt, pdf_opt, create_opt, _) = Self::gallery_header_rects(x0, w, hy);
            if y >= search_r[1] && y <= search_r[1] + search_r[3] {
                if x >= search_r[0] && x <= search_r[0] + search_r[2] {
                    let g_has_scope = ui.vault.view == VaultView::Folder && ui.vault.active_folder.is_some();
                    let g_scope_w = if g_has_scope { 48.0 } else { 0.0 };
                    if g_has_scope && x >= search_r[0] + search_r[2] - g_scope_w - 4.0 {
                        return Some(HitRegion::VaultSearchScopeToggle);
                    }
                    if !ui.vault.search_query.is_empty() && x >= search_r[0] + search_r[2] - g_scope_w - if g_has_scope { 28.0 } else { 24.0 } {
                        return Some(HitRegion::VaultSearchClear);
                    }
                    return Some(HitRegion::VaultSearchBox);
                }
                if let Some(r) = list_opt {
                    if x >= r[0] && x <= r[0] + r[2] { return Some(HitRegion::VaultGalleryToggle); }
                }
                if let Some(r) = pdf_opt {
                    if x >= r[0] && x <= r[0] + r[2] { return Some(HitRegion::VaultImportPdf); }
                }
                if let Some(r) = create_opt {
                    if x >= r[0] && x <= r[0] + r[2] { return Some(HitRegion::VaultNewNote); }
                }
            }
            let grid_top = m.editor_top + 68.0;
            if y >= grid_top {
                let card_w = 172.0f32;
                let row_h = 216.0f32;
                let gap = 20.0f32;
                let usable_w = (w - 56.0).max(card_w);
                let cols = ((usable_w + gap) / (card_w + gap)).floor().max(1.0) as usize;
                let gx0 = x0 + 28.0;
                for idx in 0..ui.vault.notes.len() {
                    let col = idx % cols;
                    let row = idx / cols;
                    let cx = gx0 + col as f32 * (card_w + gap);
                    let cy = grid_top + 10.0 + row as f32 * (row_h + gap) - ui.vault.workspace_scroll;
                    if x >= cx && x <= cx + card_w && y >= cy && y <= cy + row_h {
                        if y >= cy + 6.0 && y <= cy + 30.0 && x >= cx + card_w - 52.0 {
                            if x < cx + card_w - 28.0 {
                                return Some(HitRegion::VaultCardPin(idx));
                            }
                            return Some(HitRegion::VaultCardTrash(idx));
                        }
                        return Some(HitRegion::VaultCard(idx));
                    }
                }
            }
            return Some(HitRegion::OverlayBody);
        }

        // Tasks Full Canvas
        if ui.vault.view == VaultView::Tasks && x >= m.vault_w {
            let x0 = m.vault_w;
            let w = (width - x0).max(200.0);
            let col_w = (w - 64.0).clamp(300.0, 720.0);
            let cx = x0 + (w - col_w) * 0.5;
            if x >= cx && x <= cx + col_w {
                let iy = m.editor_top + 72.0;
                if y >= iy && y <= iy + 40.0 {
                    return Some(HitRegion::VaultTaskInput);
                }
                let list_top = m.editor_top + 126.0;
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
                        if y >= ry && y <= ry + 40.0 {
                            if x >= cx + col_w - 162.0 {
                                return Some(HitRegion::VaultTaskOpen(i));
                            }
                            return Some(HitRegion::VaultTaskToggle(i));
                        }
                        ry += 46.0;
                    }
                }
            }
            return Some(HitRegion::OverlayBody);
        }

        let _ = local_now_parts;
        None
    }
}
