use slate_core::CardColor;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};

use crate::editor_state::{
    format_bytes, EditorPopupKind, HitRegion, LayoutMetrics, OverlayKind, SlashOption, TabDoc,
    UiSnapshot, SLASH_OPTIONS,
};
use crate::icons::{draw_icon, IconKind};
use crate::ink_store::{PaperStyle, INK_PALETTE};
use crate::media_store::MediaKind;
use crate::screen_painter::{pt, ScreenPainter};
use crate::theme::hex;

pub(crate) const PROP_BAR_H: f32 = 40.0;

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
        "callout" => IconKind::Callout,
        "divider" => IconKind::Divider,
        "today" => IconKind::Calendar,
        "wikilink" => IconKind::Link,
        _ => IconKind::Sparkle,
    }
}

fn prop_color_swatch(i: usize) -> CardColor {
    match i {
        0 => CardColor::None,
        1 => CardColor::Sky,
        2 => CardColor::Amber,
        3 => CardColor::Rose,
        4 => CardColor::Mint,
        _ => CardColor::Violet,
    }
}

pub(crate) fn clean_mindmap_label(s: &str) -> String {
    s.replace("[[", "").replace("]]", "")
}

/// Computes guaranteed non-overlapping pixel-space `[x, y, w, h]` rects for every Mind Map node.
pub(crate) fn compute_mindmap_rects(
    nodes: &[slate_core::MindMapNode],
    gx: f32,
    gy: f32,
    gw: f32,
    gh: f32,
) -> Vec<[f32; 4]> {
    let root_cx = gx + gw * 0.5;
    let half_span = (gw * 0.5).max(160.0);
    let root_w = (gw * 0.17).clamp(138.0, 192.0);
    let gap_1 = (gw * 0.032).clamp(24.0, 48.0);
    let d1_w = (gw * 0.150).clamp(114.0, 168.0);
    let gap_2 = (gw * 0.030).clamp(22.0, 42.0);
    let max_d2_w = (half_span - root_w * 0.5 - gap_1 - d1_w - gap_2 - 8.0).clamp(108.0, 198.0);

    let d1_offset = root_w * 0.5 + gap_1 + d1_w * 0.5;
    let d2_offset = root_w * 0.5 + gap_1 + d1_w + gap_2 + max_d2_w * 0.5;

    nodes
        .iter()
        .map(|n| {
            let label = clean_mindmap_label(&n.label);
            let cy = gy + n.y * gh;
            if n.depth == 0 {
                let nw = root_w;
                let nh = 46.0;
                [root_cx - nw * 0.5, cy - nh * 0.5, nw, nh]
            } else if n.depth == 1 {
                let dir = if n.x >= 0.5 { 1.0 } else { -1.0 };
                let nw = (label.chars().count() as f32 * 6.5 + 32.0).clamp(96.0, d1_w);
                let nh = 34.0;
                let cx = root_cx + dir * d1_offset;
                [cx - nw * 0.5, cy - nh * 0.5, nw, nh]
            } else {
                let dir = if n.x >= 0.5 { 1.0 } else { -1.0 };
                let nw = (label.chars().count() as f32 * 6.3 + if n.is_task { 42.0 } else { 26.0 }).clamp(92.0, max_d2_w);
                let nh = 31.0;
                let extra = if n.depth >= 3 { 18.0 } else { 0.0 };
                let cx = (root_cx + dir * (d2_offset + extra)).clamp(gx + nw * 0.5 + 4.0, gx + gw - nw * 0.5 - 4.0);
                [cx - nw * 0.5, cy - nh * 0.5, nw, nh]
            }
        })
        .collect()
}

#[allow(unsafe_op_in_unsafe_fn)]
impl ScreenPainter {
    /// Sleek collapsed Properties Bar shown above Markdown notes in Clean Editorial mode.
    /// Replaces raw ugly `---\npinned: true\n---` YAML visually while preserving plain YAML on disk.
    pub(crate) unsafe fn draw_properties_bar(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        tab: &TabDoc,
        ui: &UiSnapshot,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let x0 = metrics.vault_w;
        let x1 = metrics.history_x;
        let y = metrics.editor_top;
        let h = metrics.prop_bar_h;
        if h <= 1.0 || x1 <= x0 + 160.0 {
            return;
        }
        self.fill_rect(dc, brush, x0, y, x1 - x0, h, theme.canvas_bg);
        self.fill_rect(dc, brush, x0 + 16.0, y + h - 1.0, (x1 - x0 - 32.0).max(0.0), 1.0, theme.border_subtle);

        let Some(ref ui_small) = self.ui_small_fmt else { return };
        let meta = ui.vault.active_note_meta.as_ref();
        let board_label = meta
            .and_then(|m| m.board.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or("Inbox");
        let cur_color = meta.map(|m| m.color).unwrap_or(CardColor::None);
        let pinned = meta.map(|m| m.pinned).unwrap_or(false);
        let encrypted = meta.map(|m| m.encrypted).unwrap_or(false);

        let mut lx = x0 + 18.0;
        let py = y + 8.0;
        let ph = 24.0;

        // Board cycle pill
        let bw = (board_label.chars().count() as f32 * 6.5 + 34.0).clamp(64.0, 120.0);
        self.fill_rounded(dc, brush, lx, py, bw, ph, 12.0, theme.surface_bg);
        self.stroke_rounded(dc, brush, lx, py, bw, ph, 12.0, theme.surface_rim, 1.0);
        brush.SetColor(&theme.card_accent(cur_color));
        dc.FillEllipse(&D2D1_ELLIPSE { point: pt(lx + 11.0, py + 12.0), radiusX: 3.5, radiusY: 3.5 }, brush);
        self.draw_ui_text(dc, brush, ui_small, board_label, lx + 18.0, py, lx + bw - 8.0, py + ph, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING);
        lx += bw + 10.0;

        // 6 subtle pastel swatch dots
        for i in 0..6 {
            let sw = prop_color_swatch(i);
            let cx = lx + i as f32 * 18.0 + 7.0;
            let cy = py + 12.0;
            let active = sw == cur_color;
            if active {
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                brush.SetColor(&theme.text);
                dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 7.5, radiusY: 7.5 }, brush, 1.2, None);
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            }
            let dot_col = if sw == CardColor::None {
                theme.text_muted
            } else {
                theme.card_accent(sw)
            };
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            brush.SetColor(&dot_col);
            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 4.5, radiusY: 4.5 }, brush);
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        }
        lx += 6.0 * 18.0 + 10.0;

        // Pin, Lock, Format action pills
        self.fill_rounded(dc, brush, lx, py, 26.0, ph, 6.0, if pinned { theme.accent_soft } else { theme.surface_bg });
        draw_icon(dc, brush, rs, if pinned { IconKind::PinFilled } else { IconKind::Pin }, lx + 13.0, py + 12.0, 13.5, if pinned { theme.warn } else { theme.text_muted }, 1.25);
        lx += 31.0;

        self.fill_rounded(dc, brush, lx, py, 26.0, ph, 6.0, if encrypted { theme.accent_soft } else { theme.surface_bg });
        draw_icon(dc, brush, rs, if encrypted { IconKind::Lock } else { IconKind::Unlock }, lx + 13.0, py + 12.0, 13.5, if encrypted { theme.accent } else { theme.text_muted }, 1.25);
        lx += 31.0;

        if x1 - lx > 340.0 {
            self.fill_rounded(dc, brush, lx, py, 74.0, ph, 6.0, theme.surface_bg);
            self.stroke_rounded(dc, brush, lx, py, 74.0, ph, 6.0, theme.surface_rim, 1.0);
            draw_icon(dc, brush, rs, IconKind::Sparkle, lx + 13.0, py + 12.0, 12.5, theme.accent_2, 1.25);
            self.draw_ui_text(dc, brush, ui_small, "Format", lx + 23.0, py, lx + 68.0, py + ph, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING);
        }

        // Right-aligned quick studio controls: Mind Map | Voice | Export | Raw
        let mut rx = x1 - 16.0;
        let raw_w = 50.0;
        let exp_w = 28.0;
        let voice_w = if ui.vault.voice_recording { 66.0 } else { 28.0 };
        let mm_w = 96.0;

        // Raw toggle
        rx -= raw_w;
        self.fill_rounded(dc, brush, rx, py, raw_w, ph, 6.0, if !ui.clean_markdown { theme.accent_soft } else { theme.surface_bg });
        self.stroke_rounded(dc, brush, rx, py, raw_w, ph, 6.0, theme.surface_rim, 1.0);
        self.draw_ui_text(dc, brush, ui_small, if ui.clean_markdown { "Raw" } else { "Clean" }, rx, py, rx + raw_w, py + ph, if !ui.clean_markdown { theme.accent } else { theme.text_secondary }, DWRITE_TEXT_ALIGNMENT_CENTER);
        rx -= 6.0;

        // Export PNG card
        rx -= exp_w;
        self.fill_rounded(dc, brush, rx, py, exp_w, ph, 6.0, theme.surface_bg);
        draw_icon(dc, brush, rs, IconKind::Export, rx + 14.0, py + 12.0, 13.0, theme.text_secondary, 1.25);
        rx -= 6.0;

        // Voice memo record/stop
        rx -= voice_w;
        let rec_bg = if ui.vault.voice_recording { hex(0xF87171, 0.22) } else { theme.surface_bg };
        self.fill_rounded(dc, brush, rx, py, voice_w, ph, 6.0, rec_bg);
        if ui.vault.voice_recording {
            draw_icon(dc, brush, rs, IconKind::Stop, rx + 12.0, py + 12.0, 11.0, theme.danger, 1.3);
            let tstr = format!("{:02}:{:02}", ui.vault.voice_secs / 60, ui.vault.voice_secs % 60);
            self.draw_ui_text(dc, brush, ui_small, &tstr, rx + 21.0, py, rx + voice_w - 6.0, py + ph, theme.danger, DWRITE_TEXT_ALIGNMENT_CENTER);
        } else {
            draw_icon(dc, brush, rs, IconKind::Mic, rx + 14.0, py + 12.0, 13.5, theme.text_secondary, 1.25);
        }
        rx -= 6.0;

        // Mind Map view toggle
        if rx - mm_w > lx + 24.0 && tab.is_markdown {
            rx -= mm_w;
            self.fill_rounded(dc, brush, rx, py, mm_w, ph, 6.0, theme.surface_bg);
            self.stroke_rounded(dc, brush, rx, py, mm_w, ph, 6.0, theme.surface_rim, 1.0);
            draw_icon(dc, brush, rs, IconKind::MindMap, rx + 13.0, py + 12.0, 13.0, theme.accent, 1.25);
            self.draw_ui_text(dc, brush, ui_small, "Mind Map", rx + 23.0, py, rx + mm_w - 6.0, py + ph, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING);
        }
    }

    pub(crate) unsafe fn draw_mindmap_view(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        ui: &UiSnapshot,
        x0: f32,
        y0: f32,
        w: f32,
        h: f32,
    ) {
        let theme = self.theme;
        self.draw_dot_grid(dc, brush, x0, y0, w, h, 26.0);
        let Some(ref ui_title) = self.ui_title_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };
        let Some(ref ui_card) = self.ui_card_title_fmt else { return };

        self.draw_ui_text(dc, brush, ui_title, "Mind Map", x0 + 28.0, y0 + 18.0, x0 + 240.0, y0 + 48.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
        self.draw_ui_text(dc, brush, ui_small, "Live from active Markdown outline  ·  Click any node to jump to line", x0 + 28.0, y0 + 48.0, x0 + w - 28.0, y0 + 68.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

        let mm = &ui.vault.mindmap;
        if mm.nodes.is_empty() {
            self.draw_ui_text(dc, brush, ui_card, "Open a Markdown note with # Headings or - bullets to visualize its Mind Map.", x0 + 40.0, y0 + h * 0.45, x0 + w - 40.0, y0 + h * 0.55, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
            return;
        }

        let branch_colors = [
            hex(0x5B9DFF, 1.0),
            hex(0x3CD19B, 1.0),
            hex(0xF5BA4A, 1.0),
            hex(0xF47891, 1.0),
            hex(0xA689FA, 1.0),
            hex(0x38BDF8, 1.0),
        ];

        let gx = x0 + 22.0;
        let gy = y0 + 82.0;
        let gw = (w - 44.0).max(320.0);
        let gh = (h - 108.0).max(180.0);
        let rects = compute_mindmap_rects(&mm.nodes, gx, gy, gw, gh);

        // Smooth cubic Bezier edges anchored edge-to-edge between parent and child cards!
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        for e in &mm.edges {
            if let (Some(a), Some(_b), Some(&ra), Some(&rb)) =
                (mm.nodes.get(e.from), mm.nodes.get(e.to), rects.get(e.from), rects.get(e.to))
            {
                let going_right = rb[0] + rb[2] * 0.5 >= ra[0] + ra[2] * 0.5;
                let ax = if going_right { ra[0] + ra[2] } else { ra[0] };
                let ay = ra[1] + ra[3] * 0.5;
                let bx = if going_right { rb[0] } else { rb[0] + rb[2] };
                let by = rb[1] + rb[3] * 0.5;
                let ctrl_dx = ((bx - ax).abs() * 0.52).max(18.0);
                let c1x = if going_right { ax + ctrl_dx } else { ax - ctrl_dx };
                let c2x = if going_right { bx - ctrl_dx } else { bx + ctrl_dx };
                let col = branch_colors[e.branch % branch_colors.len()];
                brush.SetColor(&D2D1_COLOR_F { a: 0.72, ..col });
                if let Ok(path_geom) = self.d2d_factory.CreatePathGeometry() {
                    if let Ok(sink) = path_geom.Open() {
                        sink.BeginFigure(pt(ax, ay), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: pt(c1x, ay),
                            point2: pt(c2x, by),
                            point3: pt(bx, by),
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        let _ = sink.Close();
                        dc.DrawGeometry(&path_geom, brush, if a.depth == 0 { 2.3 } else { 1.55 }, rs);
                    }
                }
            }
        }
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);

        // Nodes
        for (i, n) in mm.nodes.iter().enumerate() {
            let [nx, ny, nw, nh] = rects[i];
            let cy = ny + nh * 0.5;
            let hot = ui.vault.mindmap_hover == Some(i);
            let col = if n.depth == 0 { theme.accent } else { branch_colors[n.branch % branch_colors.len()] };
            let rad = if n.depth == 0 { 12.0 } else { 8.0 };

            self.fill_rounded(dc, brush, nx + 1.0, ny + 4.0, nw, nh, rad, theme.shadow);
            let bg = if n.depth == 0 {
                D2D1_COLOR_F { a: 0.24, ..theme.accent }
            } else {
                theme.surface_bg
            };
            self.fill_rounded(dc, brush, nx, ny, nw, nh, rad, bg);
            if n.depth == 0 {
                self.fill_rounded(dc, brush, nx, ny, nw, nh, rad, D2D1_COLOR_F { a: 0.14, ..theme.accent_2 });
            }
            self.stroke_rounded(dc, brush, nx, ny, nw, nh, rad, if hot || n.depth == 0 { col } else { D2D1_COLOR_F { a: 0.52, ..col } }, if hot || n.depth == 0 { 1.6 } else { 1.0 });

            if n.is_task {
                draw_icon(dc, brush, rs, if n.task_done { IconKind::Check } else { IconKind::Tasks }, nx + 13.0, cy, 11.5, if n.task_done { theme.success } else { col }, 1.3);
            }
            let txt_left = nx + if n.is_task { 24.0 } else { 8.0 };
            let clean_lbl = clean_mindmap_label(&n.label);
            self.draw_ui_text(dc, brush, if n.depth == 0 { ui_card } else { ui_small }, &clean_lbl, txt_left, ny, nx + nw - 8.0, ny + nh, if n.task_done { theme.text_muted } else { theme.text }, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }

    pub(crate) unsafe fn draw_sketch_view(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        ui: &UiSnapshot,
        x0: f32,
        y0: f32,
        w: f32,
        h: f32,
    ) {
        let theme = self.theme;
        let pad = 20.0;
        let cx = x0 + pad;
        let cy = y0 + 62.0;
        let cw = (w - pad * 2.0).max(200.0);
        let ch = (h - 134.0).max(180.0);

        let Some(ref ui_title) = self.ui_title_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };
        self.draw_ui_text(dc, brush, ui_title, "Vector Sketchpad", x0 + 24.0, y0 + 16.0, x0 + 260.0, y0 + 48.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
        let paper_name = match ui.vault.ink.paper {
            PaperStyle::DotGrid => "Dot Grid",
            PaperStyle::Ruled => "Ruled",
            PaperStyle::Blank => "Blank",
        };
        let stroke_lbl = if ui.vault.ink.strokes.len() == 1 { "stroke" } else { "strokes" };
        self.draw_ui_text(dc, brush, ui_small, &format!("{} {stroke_lbl}  ·  {paper_name}  ·  Saves clean vector JSON into assets/", ui.vault.ink.strokes.len()), x0 + 24.0, y0 + 42.0, x0 + w - 24.0, y0 + 60.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

        // Tactile paper sheet
        self.fill_rounded(dc, brush, cx + 2.0, cy + 5.0, cw, ch, 12.0, theme.shadow);
        self.fill_rounded(dc, brush, cx, cy, cw, ch, 12.0, theme.sheet_bg);
        self.stroke_rounded(dc, brush, cx, cy, cw, ch, 12.0, theme.border, 1.0);

        match ui.vault.ink.paper {
            PaperStyle::DotGrid => self.draw_dot_grid(dc, brush, cx + 8.0, cy + 8.0, cw - 16.0, ch - 16.0, 24.0),
            PaperStyle::Ruled => {
                let mut ry = cy + 32.0;
                while ry < cy + ch - 16.0 {
                    self.fill_rect(dc, brush, cx + 20.0, ry, cw - 40.0, 1.0, theme.border_subtle);
                    ry += 28.0;
                }
            }
            PaperStyle::Blank => {}
        }

        dc.PushAxisAlignedClip(&D2D_RECT_F { left: cx + 2.0, top: cy + 2.0, right: cx + cw - 2.0, bottom: cy + ch - 2.0 }, D2D1_ANTIALIAS_MODE_ALIASED);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        let all_strokes = ui.vault.ink.strokes.iter().chain(ui.vault.ink.active_stroke.iter());
        for s in all_strokes {
            brush.SetColor(&hex(s.color_rgb, s.alpha));
            if s.points.len() == 1 {
                let (px, py) = s.points[0];
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx + px, cy + py), radiusX: s.width * 0.5, radiusY: s.width * 0.5 }, brush);
            } else {
                for pair in s.points.windows(2) {
                    dc.DrawLine(pt(cx + pair[0].0, cy + pair[0].1), pt(cx + pair[1].0, cy + pair[1].1), brush, s.width, rs);
                }
            }
        }
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        dc.PopAxisAlignedClip();

        // Floating glass tool dock at bottom center
        let dock_w = 500.0f32.min(w - 32.0);
        let dock_h = 44.0;
        let dx = x0 + (w - dock_w) * 0.5;
        let dy = y0 + h - dock_h - 16.0;
        self.fill_rounded(dc, brush, dx + 1.0, dy + 5.0, dock_w, dock_h, 22.0, theme.shadow);
        self.fill_rounded(dc, brush, dx, dy, dock_w, dock_h, 22.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, dx, dy, dock_w, dock_h, 22.0, theme.overlay_border, 1.0);

        let mut tx = dx + 12.0;
        for (idx, icon) in [(0u8, IconKind::Sketch), (1, IconKind::Sparkle), (2, IconKind::Eraser)] {
            let active = ui.vault.ink.tool as u8 == idx;
            self.fill_rounded(dc, brush, tx, dy + 7.0, 30.0, 30.0, 8.0, if active { theme.accent_soft } else { D2D1_COLOR_F { a: 0.0, ..theme.surface_bg } });
            draw_icon(dc, brush, rs, icon, tx + 15.0, dy + 22.0, 15.0, if active { theme.accent } else { theme.text_secondary }, 1.3);
            tx += 34.0;
        }
        self.fill_rect(dc, brush, tx + 2.0, dy + 12.0, 1.0, 20.0, theme.border);
        tx += 12.0;

        for &rgb in INK_PALETTE {
            let active = ui.vault.ink.color_rgb == rgb;
            let cx_d = tx + 10.0;
            let cy_d = dy + 22.0;
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            if active {
                brush.SetColor(&theme.text);
                dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx_d, cy_d), radiusX: 9.0, radiusY: 9.0 }, brush, 1.3, None);
            }
            brush.SetColor(&hex(rgb, 1.0));
            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx_d, cy_d), radiusX: 6.0, radiusY: 6.0 }, brush);
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            tx += 24.0;
        }
        self.fill_rect(dc, brush, tx + 2.0, dy + 12.0, 1.0, 20.0, theme.border);
        tx += 10.0;

        // Paper, Undo, Clear, Embed
        for (bw, label) in [(48.0, "Paper"), (32.0, ""), (44.0, "Clear")] {
            self.fill_rounded(dc, brush, tx, dy + 8.0, bw, 28.0, 7.0, theme.surface_bg);
            if bw == 32.0 {
                draw_icon(dc, brush, rs, IconKind::Undo, tx + 16.0, dy + 22.0, 13.5, theme.text_secondary, 1.3);
            } else {
                self.draw_ui_text(dc, brush, ui_small, label, tx, dy + 8.0, tx + bw, dy + 36.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            tx += bw + 6.0;
        }
        let emb_w = (dx + dock_w - 10.0 - tx).max(66.0);
        self.fill_rounded(dc, brush, tx, dy + 8.0, emb_w, 28.0, 14.0, theme.accent);
        self.draw_ui_text(dc, brush, ui_small, "Embed", tx, dy + 8.0, tx + emb_w, dy + 36.0, hex(0xFFFFFF, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
    }

    pub(crate) unsafe fn draw_media_view(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        ui: &UiSnapshot,
        x0: f32,
        y0: f32,
        w: f32,
        h: f32,
    ) {
        let theme = self.theme;
        let Some(ref ui_title) = self.ui_title_fmt else { return };
        let Some(ref ui_card) = self.ui_card_title_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };

        self.draw_ui_text(dc, brush, ui_title, "Media & Assets", x0 + 28.0, y0 + 18.0, x0 + 300.0, y0 + 48.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
        self.draw_ui_text(dc, brush, ui_small, &format!("{} items in assets/  ·  Click voice memo to play, sketch or image to embed", ui.vault.media.len()), x0 + 28.0, y0 + 48.0, x0 + w - 28.0, y0 + 68.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

        if ui.vault.media.is_empty() {
            let cy = y0 + h * 0.42;
            draw_icon(dc, brush, rs, IconKind::Media, x0 + w * 0.5, cy - 26.0, 34.0, theme.text_muted, 1.2);
            self.draw_ui_text(dc, brush, ui_card, "No media yet", x0 + 40.0, cy, x0 + w - 40.0, cy + 28.0, theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);
            self.draw_ui_text(dc, brush, ui_small, "Draw in Sketchpad or record a Voice Memo from the toolbar to populate your gallery.", x0 + 40.0, cy + 28.0, x0 + w - 40.0, cy + 54.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
            return;
        }

        let gap = 14.0;
        let cols = ((w - 56.0) / 190.0).floor().clamp(2.0, 5.0) as usize;
        let cw = (w - 56.0 - gap * (cols - 1) as f32) / cols as f32;
        let ch = 128.0;
        let gy = y0 + 84.0;
        for (i, item) in ui.vault.media.iter().take(20).enumerate() {
            let r = i / cols;
            let c = i % cols;
            let cx = x0 + 28.0 + c as f32 * (cw + gap);
            let cy = gy + r as f32 * (ch + gap);
            if cy + ch > y0 + h {
                break;
            }
            self.fill_rounded(dc, brush, cx + 1.0, cy + 3.0, cw, ch, 10.0, theme.shadow);
            self.fill_rounded(dc, brush, cx, cy, cw, ch, 10.0, theme.surface_bg);
            self.stroke_rounded(dc, brush, cx, cy, cw, ch, 10.0, theme.surface_rim, 1.0);
            let (icon, col, label) = match item.kind {
                MediaKind::Image => (IconKind::Image, theme.accent, "Image"),
                MediaKind::Sketch => (IconKind::Sketch, theme.accent_2, "Sketch"),
                MediaKind::Audio => (IconKind::Play, theme.success, "Voice Memo"),
            };
            self.fill_rounded(dc, brush, cx + 10.0, cy + 10.0, cw - 20.0, 68.0, 7.0, D2D1_COLOR_F { a: 0.10, ..col });
            draw_icon(dc, brush, rs, icon, cx + cw * 0.5, cy + 44.0, 26.0, col, 1.4);
            self.draw_ui_text(dc, brush, ui_small, &item.name, cx + 12.0, cy + 84.0, cx + cw - 12.0, cy + 104.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.draw_ui_text(dc, brush, ui_small, &format!("{label}  ·  {}", format_bytes(item.size_bytes)), cx + 12.0, cy + 103.0, cx + cw - 12.0, cy + 121.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
        }
    }

    pub(crate) unsafe fn draw_locked_view(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        ui: &UiSnapshot,
        x0: f32,
        y0: f32,
        w: f32,
        h: f32,
    ) {
        let theme = self.theme;
        let Some(ref ui_title) = self.ui_title_fmt else { return };
        let Some(ref ui_card) = self.ui_card_title_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };

        let cx = x0 + (w - 460.0).max(40.0) * 0.5;
        let cy = y0 + (h * 0.16).clamp(32.0, 96.0);
        let cw = 460.0f32.min(w - 48.0);
        self.fill_rounded(dc, brush, cx + 2.0, cy + 6.0, cw, 168.0, 14.0, theme.shadow);
        self.fill_rounded(dc, brush, cx, cy, cw, 168.0, 14.0, theme.surface_bg);
        self.stroke_rounded(dc, brush, cx, cy, cw, 168.0, 14.0, theme.surface_rim, 1.0);

        self.fill_rounded(dc, brush, cx + cw * 0.5 - 22.0, cy + 22.0, 44.0, 44.0, 22.0, theme.accent_soft);
        draw_icon(dc, brush, rs, IconKind::Lock, cx + cw * 0.5, cy + 44.0, 20.0, theme.accent, 1.5);
        self.draw_ui_text(dc, brush, ui_title, "Encrypted Vault", cx + 24.0, cy + 72.0, cx + cw - 24.0, cy + 102.0, theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);
        let pqc_str = if ui.vault.pqc_mlkem || ui.vault.pqc_mldsa {
            "Windows CNG  ·  AES-256-GCM + PQC (ML-KEM / ML-DSA) ready"
        } else {
            "Windows CNG  ·  AES-256-GCM + PBKDF2-SHA256"
        };
        self.draw_ui_text(dc, brush, ui_small, pqc_str, cx + 24.0, cy + 104.0, cx + cw - 24.0, cy + 126.0, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
        let sub = format!("{} locked notes  ·  Excluded from FTS5 & vector search", ui.vault.locked_notes.len());
        self.draw_ui_text(dc, brush, ui_small, &sub, cx + 24.0, cy + 128.0, cx + cw - 24.0, cy + 150.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);

        let mut ry = cy + 190.0;
        for note in ui.vault.locked_notes.iter().take(8) {
            self.fill_rounded(dc, brush, cx, ry, cw, 48.0, 10.0, theme.surface_bg);
            self.stroke_rounded(dc, brush, cx, ry, cw, 48.0, 10.0, theme.surface_rim, 1.0);
            draw_icon(dc, brush, rs, IconKind::Lock, cx + 22.0, ry + 24.0, 15.0, theme.accent, 1.35);
            self.draw_ui_text(dc, brush, ui_card, &note.title, cx + 42.0, ry, cx + cw - 90.0, ry + 48.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.fill_rounded(dc, brush, cx + cw - 78.0, ry + 12.0, 64.0, 24.0, 12.0, theme.accent_soft);
            self.draw_ui_text(dc, brush, ui_small, "Unlock", cx + cw - 78.0, ry + 12.0, cx + cw - 14.0, ry + 36.0, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
            ry += 56.0;
        }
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

        let pw = 296.0f32.min(width - 24.0);
        let row_h = 30.0;
        let ph = rows.len() as f32 * row_h + 14.0;
        let px = ui.popup.anchor_x.clamp(12.0, (width - pw - 12.0).max(12.0));
        let py = if ui.popup.anchor_y + ph + 10.0 < height - 30.0 {
            ui.popup.anchor_y + 6.0
        } else {
            (ui.popup.anchor_y - ph - 24.0).max(44.0)
        };

        self.fill_rounded(dc, brush, px + 2.0, py + 8.0, pw, ph, 11.0, theme.shadow);
        self.fill_rounded(dc, brush, px, py, pw, ph, 11.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, px, py, pw, ph, 11.0, theme.overlay_border, 1.0);

        let sel = ui.popup.selected.min(rows.len() - 1);
        for (i, (icon, label, hint)) in rows.iter().enumerate() {
            let ry = py + 7.0 + i as f32 * row_h;
            if i == sel {
                self.fill_rounded(dc, brush, px + 6.0, ry, pw - 12.0, row_h - 2.0, 7.0, theme.accent_soft);
            }
            draw_icon(dc, brush, rs, *icon, px + 20.0, ry + (row_h - 2.0) * 0.5, 13.5, if i == sel { theme.accent } else { theme.text_secondary }, 1.25);
            self.draw_ui_text(dc, brush, ui_small, label, px + 34.0, ry, px + pw - 96.0, ry + row_h - 2.0, if i == sel { theme.text } else { theme.text_secondary }, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.draw_ui_text(dc, brush, ui_small, hint, px + pw - 94.0, ry, px + pw - 14.0, ry + row_h - 2.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);
        }
    }

    pub(crate) unsafe fn draw_quick_capture(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        width: f32,
        ui: &UiSnapshot,
    ) {
        let theme = self.theme;
        let pw = 540.0f32.min(width - 40.0);
        let ph = 132.0;
        let px = (width - pw) * 0.5;
        let py = 74.0;

        self.fill_rounded(dc, brush, px + 3.0, py + 12.0, pw, ph, 14.0, theme.shadow);
        self.fill_rounded(dc, brush, px, py, pw, ph, 14.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, px, py, pw, ph, 14.0, theme.overlay_border, 1.0);
        // Subtle specular top highlight
        self.fill_rect(dc, brush, px + 14.0, py + 1.0, pw - 28.0, 1.0, theme.surface_rim);

        let Some(ref ui_card) = self.ui_card_title_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };

        let (title, hint, btn_label) = match ui.overlay {
            OverlayKind::LockNote => ("Encrypt Note  ·  AES-256-GCM", "Passphrase is never stored on disk", "Lock"),
            OverlayKind::UnlockNote => ("Unlock Encrypted Note", "Enter passphrase to decrypt in place", "Unlock"),
            _ => ("Quick Capture  ·  Daily Note", "Enter to save   ·   Esc to cancel", "Capture"),
        };
        let header_icon = match ui.overlay {
            OverlayKind::LockNote | OverlayKind::UnlockNote => IconKind::Lock,
            _ => IconKind::Capture,
        };
        draw_icon(dc, brush, rs, header_icon, px + 24.0, py + 24.0, 15.0, theme.accent, 1.4);
        self.draw_ui_text(dc, brush, ui_card, title, px + 38.0, py + 12.0, px + pw - 110.0, py + 36.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);

        if ui.overlay == OverlayKind::QuickCapture {
            let todo_on = ui.vault.quick_capture_todo;
            self.fill_rounded(dc, brush, px + pw - 96.0, py + 12.0, 80.0, 24.0, 12.0, if todo_on { theme.accent_soft } else { theme.surface_bg });
            draw_icon(dc, brush, rs, IconKind::Tasks, px + pw - 82.0, py + 24.0, 12.0, if todo_on { theme.accent } else { theme.text_muted }, 1.25);
            self.draw_ui_text(dc, brush, ui_small, "Task", px + pw - 72.0, py + 12.0, px + pw - 22.0, py + 36.0, if todo_on { theme.accent } else { theme.text_secondary }, DWRITE_TEXT_ALIGNMENT_CENTER);
        }

        self.fill_rounded(dc, brush, px + 16.0, py + 46.0, pw - 32.0, 40.0, 9.0, theme.input_bg);
        self.stroke_rounded(dc, brush, px + 16.0, py + 46.0, pw - 32.0, 40.0, 9.0, D2D1_COLOR_F { a: 0.72, ..theme.accent }, 1.2);
        let is_pw = matches!(ui.overlay, OverlayKind::LockNote | OverlayKind::UnlockNote);
        let masked: String;
        let disp = if ui.overlay_input.is_empty() {
            if is_pw { "Enter passphrase…" } else { "Write a thought, idea, or todo: task…" }
        } else if is_pw {
            masked = "•".repeat(ui.overlay_input.chars().count());
            &masked
        } else {
            &ui.overlay_input
        };
        let col = if ui.overlay_input.is_empty() { theme.text_muted } else { theme.text };
        self.draw_ui_text(dc, brush, ui_card, disp, px + 28.0, py + 46.0, px + pw - 28.0, py + 86.0, col, DWRITE_TEXT_ALIGNMENT_LEADING);

        self.draw_ui_text(dc, brush, ui_small, hint, px + 18.0, py + 94.0, px + pw - 110.0, py + 118.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
        self.fill_rounded(dc, brush, px + pw - 96.0, py + 94.0, 80.0, 26.0, 13.0, theme.accent);
        self.draw_ui_text(dc, brush, ui_small, btn_label, px + pw - 96.0, py + 94.0, px + pw - 16.0, py + 120.0, hex(0xFFFFFF, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
    }

    pub(crate) unsafe fn draw_related_popover(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        width: f32,
        height: f32,
        ui: &UiSnapshot,
    ) {
        if !ui.vault.related_open || ui.vault.related.is_empty() {
            return;
        }
        let theme = self.theme;
        let Some(ref ui_card) = self.ui_card_title_fmt else { return };
        let Some(ref ui_small) = self.ui_small_fmt else { return };

        let rows = ui.vault.related.len().min(5);
        let pw = 292.0;
        let ph = 38.0 + rows as f32 * 34.0;
        let px = (width - pw - 16.0).max(12.0);
        let py = (height - 32.0 - ph).max(46.0);

        self.fill_rounded(dc, brush, px + 2.0, py + 8.0, pw, ph, 12.0, theme.shadow);
        self.fill_rounded(dc, brush, px, py, pw, ph, 12.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, px, py, pw, ph, 12.0, theme.overlay_border, 1.0);
        draw_icon(dc, brush, rs, IconKind::Sparkle, px + 18.0, py + 20.0, 13.0, theme.accent, 1.3);
        self.draw_ui_text(dc, brush, ui_card, "Related Notes", px + 32.0, py + 8.0, px + pw - 14.0, py + 32.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
        for (i, hit) in ui.vault.related.iter().take(rows).enumerate() {
            let ry = py + 34.0 + i as f32 * 34.0;
            self.fill_rounded(dc, brush, px + 8.0, ry, pw - 16.0, 29.0, 7.0, theme.surface_bg);
            brush.SetColor(&theme.card_accent(hit.note.color));
            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(px + 20.0, ry + 14.5), radiusX: 3.5, radiusY: 3.5 }, brush);
            self.draw_ui_text(dc, brush, ui_small, &hit.note.title, px + 30.0, ry, px + pw - 16.0, ry + 29.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
        }
    }

    pub(crate) unsafe fn draw_dot_grid(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        x0: f32,
        y0: f32,
        w: f32,
        h: f32,
        step: f32,
    ) {
        brush.SetColor(&self.theme.dot_grid);
        let mut yy = y0 + step * 0.5;
        while yy < y0 + h {
            let mut xx = x0 + step * 0.5;
            while xx < x0 + w {
                dc.FillRectangle(&D2D_RECT_F { left: xx, top: yy, right: xx + 1.5, bottom: yy + 1.5 }, brush);
                xx += step;
            }
            yy += step;
        }
    }

    pub(crate) fn hit_test_properties_bar(
        &self,
        x: f32,
        y: f32,
        ui: &UiSnapshot,
    ) -> Option<HitRegion> {
        let m = self.last_metrics;
        if m.prop_bar_h <= 1.0 || y < m.editor_top || y >= m.editor_top + m.prop_bar_h {
            return None;
        }
        if x < m.vault_w || x >= m.history_x {
            return None;
        }
        let meta = ui.vault.active_note_meta.as_ref();
        let board_label = meta
            .and_then(|mm| mm.board.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or("Inbox");
        let mut lx = m.vault_w + 18.0;
        let bw = (board_label.chars().count() as f32 * 6.5 + 34.0).clamp(64.0, 120.0);
        if x >= lx && x <= lx + bw {
            return Some(HitRegion::PropBoardCycle);
        }
        lx += bw + 10.0;
        if x >= lx && x <= lx + 6.0 * 18.0 {
            let i = (((x - lx) / 18.0).floor() as usize).min(5);
            return Some(HitRegion::PropColorDot(i));
        }
        lx += 6.0 * 18.0 + 10.0;
        if x >= lx && x <= lx + 26.0 {
            return Some(HitRegion::PropPinToggle);
        }
        lx += 31.0;
        if x >= lx && x <= lx + 26.0 {
            return Some(HitRegion::PropLockToggle);
        }
        lx += 31.0;
        if m.history_x - lx > 340.0 && x >= lx && x <= lx + 74.0 {
            return Some(HitRegion::PropFormatBtn);
        }

        let mut rx = m.history_x - 16.0;
        let raw_w = 50.0;
        if x >= rx - raw_w && x <= rx {
            return Some(HitRegion::PropRawToggle);
        }
        rx -= raw_w + 6.0;
        if x >= rx - 28.0 && x <= rx {
            return Some(HitRegion::PropExportBtn);
        }
        rx -= 34.0;
        let voice_w = if ui.vault.voice_recording { 66.0 } else { 28.0 };
        if x >= rx - voice_w && x <= rx {
            return Some(HitRegion::PropVoiceBtn);
        }
        rx -= voice_w + 6.0;
        if rx - 96.0 > lx + 24.0 && x >= rx - 96.0 && x <= rx {
            return Some(HitRegion::PropMindMapBtn);
        }
        Some(HitRegion::OverlayBody)
    }

    pub(crate) fn hit_test_studio_modal(
        &self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        ui: &UiSnapshot,
    ) -> Option<HitRegion> {
        if matches!(ui.overlay, OverlayKind::QuickCapture | OverlayKind::LockNote | OverlayKind::UnlockNote) {
            let pw = 540.0f32.min(width - 40.0);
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
        if ui.vault.related_open && !ui.vault.related.is_empty() {
            let rows = ui.vault.related.len().min(5);
            let pw = 292.0;
            let ph = 38.0 + rows as f32 * 34.0;
            let px = (width - pw - 16.0).max(12.0);
            let py = (height - 32.0 - ph).max(46.0);
            if x >= px && x <= px + pw && y >= py && y <= py + ph {
                if y >= py + 34.0 {
                    let i = ((y - (py + 34.0)) / 34.0) as usize;
                    if i < rows {
                        return Some(HitRegion::RelatedPopoverItem(i));
                    }
                }
                return Some(HitRegion::OverlayBody);
            }
        }
        if ui.popup.kind != EditorPopupKind::None {
            let count = match ui.popup.kind {
                EditorPopupKind::Slash => filter_slash_options(&ui.popup.query).len().min(8),
                EditorPopupKind::WikiLink => filter_wikilinks(ui).len().min(8),
                EditorPopupKind::None => 0,
            };
            if count > 0 {
                let pw = 296.0f32.min(width - 24.0);
                let row_h = 30.0;
                let ph = count as f32 * row_h + 14.0;
                let px = ui.popup.anchor_x.clamp(12.0, (width - pw - 12.0).max(12.0));
                let py = if ui.popup.anchor_y + ph + 10.0 < height - 30.0 {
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
