use std::collections::HashMap;
use std::path::Path;

use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap1, ID2D1DeviceContext, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS,
    D2D1_BITMAP_PROPERTIES1, D2D1_ELLIPSE,
};
use windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_HIT_TEST_METRICS, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use crate::editor_state::{HitRegion, PaneRect};
use crate::icons::{draw_icon, IconKind};
use crate::pdf_viewer::{render_pdf_page_pbgra, PdfAnnot, PdfTabState, PdfTool, PDF_INK_PALETTE};
use crate::screen_painter::{pt, ScreenPainter};
use crate::theme::hex;

pub const PDF_TOOLBAR_H: f32 = 44.0;
pub const PDF_THUMBS_W: f32 = 112.0;

pub fn pdf_content_rect(pdf: &PdfTabState, pane: &PaneRect) -> PaneRect {
    if pdf.show_thumbs && pane.w > 340.0 {
        PaneRect {
            x: pane.x + PDF_THUMBS_W,
            w: (pane.w - PDF_THUMBS_W).max(160.0),
            ..*pane
        }
    } else {
        *pane
    }
}

pub fn pdf_search_bar_rects(pane: &PaneRect) -> ([f32; 4], [f32; 4], [f32; 4], [f32; 4], [f32; 4]) {
    let pw = 296.0f32.min((pane.w - 28.0).max(200.0));
    let ph = 34.0f32;
    let px = (pane.x + pane.w - pw - 18.0).max(pane.x + 12.0);
    let py = pane.y + PDF_TOOLBAR_H + 8.0;
    let panel = [px, py, pw, ph];
    let close = [px + pw - 28.0, py + 5.0, 22.0, 24.0];
    let next = [close[0] - 24.0, py + 5.0, 22.0, 24.0];
    let prev = [next[0] - 24.0, py + 5.0, 22.0, 24.0];
    let input = [px + 8.0, py + 4.0, (prev[0] - px - 12.0).max(80.0), 26.0];
    (panel, input, prev, next, close)
}

pub fn pdf_thumbs_strip_rects(pdf: &PdfTabState, pane: &PaneRect) -> (PaneRect, Vec<([f32; 4], u32)>) {
    let strip = PaneRect {
        x: pane.x,
        y: pane.y + PDF_TOOLBAR_H,
        w: PDF_THUMBS_W,
        h: (pane.h - PDF_TOOLBAR_H).max(0.0),
        ..*pane
    };
    if !pdf.show_thumbs || pane.w <= 340.0 || strip.h <= 20.0 {
        return (strip, Vec::new());
    }
    let tw = 74.0f32;
    let tx = pane.x + (PDF_THUMBS_W - tw) * 0.5;
    let mut ys = Vec::with_capacity(pdf.page_count as usize);
    let mut cur_y = 12.0f32;
    for pg in 0..pdf.page_count {
        let (w, h) = pdf.displayed_page_size(pg);
        let th = (tw * (h / w.max(1.0))).clamp(48.0, 124.0);
        ys.push((cur_y, th));
        cur_y += th + 28.0;
    }
    let total_h = cur_y + 8.0;
    let max_scroll = (total_h - strip.h).max(0.0);
    let rail_scroll = if pdf.thumb_scroll_y >= 0.0 {
        pdf.thumb_scroll_y.clamp(0.0, max_scroll)
    } else if let Some(&(cy, ch)) = ys.get(pdf.current_page as usize) {
        (cy + ch * 0.5 - strip.h * 0.5).clamp(0.0, max_scroll)
    } else {
        0.0
    };
    let mut out = Vec::new();
    for (i, &(y0, th)) in ys.iter().enumerate() {
        let sy = strip.y + y0 - rail_scroll;
        if sy + th + 22.0 < strip.y - 10.0 || sy > strip.y + strip.h + 10.0 {
            continue;
        }
        out.push(([tx, sy, tw, th], i as u32));
    }
    (strip, out)
}
const PAGE_GAP: f32 = 20.0;

#[derive(Clone, Copy, Debug)]
pub struct PdfPagePlacement {
    pub page_idx: u32,
    pub x: f32,
    pub y_doc: f32,
    pub w: f32,
    pub h: f32,
    pub w_pt: f32,
    pub h_pt: f32,
}

/// Shared single source of truth for PDF page positions (drawing & mouse hit-testing).
pub fn pdf_page_placements(pdf: &PdfTabState, pane: &PaneRect) -> (Vec<PdfPagePlacement>, f32) {
    let c_pane = pdf_content_rect(pdf, pane);
    let mut out = Vec::with_capacity(pdf.page_sizes.len());
    let mut y = 20.0f32;
    let base_fit_w = (c_pane.w - 48.0).clamp(240.0, 960.0);
    for idx in 0..pdf.page_sizes.len() {
        let (w_pt, h_pt) = pdf.displayed_page_size(idx as u32);
        let scale = (base_fit_w / w_pt.max(1.0)) * pdf.zoom;
        let dw = (w_pt * scale).max(160.0);
        let dh = (h_pt * scale).max(160.0);
        let x = c_pane.x + ((c_pane.w - dw) * 0.5).max(16.0);
        out.push(PdfPagePlacement {
            page_idx: idx as u32,
            x,
            y_doc: y,
            w: dw,
            h: dh,
            w_pt,
            h_pt,
        });
        y += dh + PAGE_GAP;
    }
    (out, y + 24.0)
}

#[derive(Clone, Copy, Debug)]
pub struct PdfToolbarBtn {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub region: HitRegion,
    pub label: &'static str,
    pub icon: Option<IconKind>,
    pub size_ratio: Option<f32>,
    pub custom_spectrum: bool,
    pub swatch_rgb: Option<u32>,
    pub active: bool,
    pub accent: bool,
}

pub fn pdf_toolbar_buttons(pdf: &PdfTabState, pane: &PaneRect) -> Vec<PdfToolbarBtn> {
    let mut btns = Vec::with_capacity(28);
    let by = pane.y + 7.0;
    let bh = 30.0;
    let mut x = pane.x + 12.0;

    let tools: [(u8, IconKind, PdfTool); 6] = [
        (0, IconKind::Hand, PdfTool::Hand),
        (1, IconKind::FountainPen, PdfTool::Pen),
        (2, IconKind::Highlighter, PdfTool::Highlight),
        (3, IconKind::Square, PdfTool::Rect),
        (4, IconKind::TextBox, PdfTool::Text),
        (5, IconKind::Eraser, PdfTool::Eraser),
    ];
    for (id, ico, t) in tools {
        let w = 30.0;
        btns.push(PdfToolbarBtn {
            x,
            y: by,
            w,
            h: bh,
            region: HitRegion::PdfTool(id),
            label: "",
            icon: Some(ico),
            size_ratio: None,
            custom_spectrum: false,
            swatch_rgb: None,
            active: pdf.tool == t,
            accent: false,
        });
        x += w + 3.0;
    }

    x += 6.0;
    // Continuous Saber-style tapered brush-thickness wedge slider
    btns.push(PdfToolbarBtn {
        x,
        y: by,
        w: 84.0,
        h: bh,
        region: HitRegion::PdfSizeSlider,
        label: "",
        icon: None,
        size_ratio: Some(((pdf.size_pt - 1.0) / 17.0).clamp(0.0, 1.0)),
        custom_spectrum: false,
        swatch_rgb: None,
        active: false,
        accent: false,
    });
    x += 88.0;

    let max_swatches = if pane.w < 860.0 { 5 } else { PDF_INK_PALETTE.len().min(7) };
    for (ci, &rgb) in PDF_INK_PALETTE.iter().take(max_swatches).enumerate() {
        btns.push(PdfToolbarBtn {
            x,
            y: by + 4.0,
            w: 21.0,
            h: 22.0,
            region: HitRegion::PdfColor(ci),
            label: "",
            icon: None,
            size_ratio: None,
            custom_spectrum: false,
            swatch_rgb: Some(rgb),
            active: pdf.color_rgb == rgb,
            accent: false,
        });
        x += 22.0;
    }

    // Unlimited full-spectrum custom color wheel trigger
    btns.push(PdfToolbarBtn {
        x: x + 2.0,
        y: by + 4.0,
        w: 22.0,
        h: 22.0,
        region: HitRegion::PdfCustomColor,
        label: "",
        icon: None,
        size_ratio: None,
        custom_spectrum: true,
        swatch_rgb: Some(pdf.color_rgb),
        active: !PDF_INK_PALETTE.contains(&pdf.color_rgb),
        accent: false,
    });
    x += 30.0;

    btns.push(PdfToolbarBtn {
        x,
        y: by,
        w: 42.0,
        h: bh,
        region: HitRegion::PdfShapeToggle,
        label: "Snap",
        icon: None,
        size_ratio: None,
        custom_spectrum: false,
        swatch_rgb: None,
        active: pdf.auto_shape,
        accent: false,
    });
    x += 46.0;

    for (ico, reg) in [
        (IconKind::Undo, HitRegion::PdfUndo),
        (IconKind::Redo, HitRegion::PdfRedo),
        (IconKind::Trash, HitRegion::PdfClearPage),
    ] {
        btns.push(PdfToolbarBtn {
            x,
            y: by,
            w: 28.0,
            h: bh,
            region: reg,
            label: "",
            icon: Some(ico),
            size_ratio: None,
            custom_spectrum: false,
            swatch_rgb: None,
            active: false,
            accent: false,
        });
        x += 31.0;
    }

    // Right-aligned navigation, page/zoom status pill, OCR & Save PDF
    let mut rx = pane.x + pane.w - if pane.w > 220.0 { 18.0 } else { 10.0 };
    let compact = pane.w < 980.0;
    let nav_items: [(f32, &str, Option<IconKind>, HitRegion, bool); 8] = [
        (60.0, "Save", Some(IconKind::SaveAs), HitRegion::PdfSaveAnnotated, true),
        (36.0, "OCR", None, HitRegion::PdfOcrPage, false),
        (24.0, "", Some(IconKind::Search), HitRegion::PdfSearchToggle, false),
        (24.0, "", Some(IconKind::RotateRight), HitRegion::PdfRotatePage, false),
        (24.0, "", Some(IconKind::PageThumbs), HitRegion::PdfThumbToggle, false),
        (24.0, "+", None, HitRegion::PdfZoomIn, false),
        (24.0, "-", None, HitRegion::PdfZoomOut, false),
        (24.0, "", Some(IconKind::ChevronRight), HitRegion::PdfNextPage, false),
    ];
    // Reserve space for mandatory `<  page/total  >` before laying out optional secondary controls on compact windows.
    let pill_w = if compact { 68.0 } else { 88.0 };
    let min_nav_reserve = pill_w + 56.0;
    for (w, label, ico, reg, is_accent) in nav_items {
        let is_nav = matches!(reg, HitRegion::PdfNextPage);
        let is_optional_compact = compact && matches!(reg, HitRegion::PdfRotatePage | HitRegion::PdfOcrPage);
        if is_optional_compact {
            continue;
        }
        let needed_left = x + if is_nav { 6.0 } else { min_nav_reserve };
        rx -= w;
        if rx > needed_left {
            let is_active = match reg {
                HitRegion::PdfSearchToggle => pdf.search_open,
                HitRegion::PdfThumbToggle => pdf.show_thumbs,
                HitRegion::PdfRotatePage => pdf.page_rotation(pdf.current_page) != 0,
                _ => false,
            };
            btns.push(PdfToolbarBtn {
                x: rx,
                y: by,
                w,
                h: bh,
                region: reg,
                label,
                icon: ico,
                size_ratio: None,
                custom_spectrum: false,
                swatch_rgb: None,
                active: is_active,
                accent: is_accent,
            });
        }
        rx -= 3.0;
    }
    if rx - pill_w - 28.0 > x + 4.0 {
        rx -= pill_w + 3.0;
        let prev_x = rx - 27.0;
        btns.push(PdfToolbarBtn {
            x: prev_x,
            y: by,
            w: 24.0,
            h: bh,
            region: HitRegion::PdfPrevPage,
            label: "",
            icon: Some(IconKind::ChevronLeft),
            size_ratio: None,
            custom_spectrum: false,
            swatch_rgb: None,
            active: false,
            accent: false,
        });
    }
    btns
}

pub fn hit_test_pdf_toolbar(x: f32, y: f32, pdf: &PdfTabState, pane: &PaneRect) -> Option<HitRegion> {
    if y >= pane.y && y <= pane.y + PDF_TOOLBAR_H {
        for b in pdf_toolbar_buttons(pdf, pane) {
            if x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h {
                return Some(b.region);
            }
        }
        return Some(HitRegion::OverlayBody);
    }
    if pdf.search_open {
        let c_pane = pdf_content_rect(pdf, pane);
        let (panel, input, prev, next, close) = pdf_search_bar_rects(&c_pane);
        let in_r = |r: [f32; 4]| x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3];
        if in_r(panel) {
            if in_r(close) { return Some(HitRegion::PdfSearchClose); }
            if in_r(next) { return Some(HitRegion::PdfSearchNext); }
            if in_r(prev) { return Some(HitRegion::PdfSearchPrev); }
            if in_r(input) { return Some(HitRegion::PdfSearchInput); }
            return Some(HitRegion::OverlayBody);
        }
    }
    if pdf.show_thumbs && pane.w > 340.0 && x >= pane.x && x <= pane.x + PDF_THUMBS_W && y > pane.y + PDF_TOOLBAR_H && y <= pane.y + pane.h {
        let (_strip, thumbs) = pdf_thumbs_strip_rects(pdf, pane);
        for (r, pg) in thumbs {
            if x >= r[0] - 8.0 && x <= r[0] + r[2] + 8.0 && y >= r[1] - 4.0 && y <= r[1] + r[3] + 20.0 {
                return Some(HitRegion::PdfThumbPage(pg));
            }
        }
        return Some(HitRegion::OverlayBody);
    }
    None
}

/// Maps a screen DIP `(x, y)` inside the PDF view back to unrotated PDF page points `(page_idx, x_pt, y_pt)`.
pub fn pdf_point_at_xy(
    x: f32,
    y: f32,
    pdf: &PdfTabState,
    pane: &PaneRect,
    scroll_y: f32,
) -> Option<(u32, f32, f32)> {
    if hit_test_pdf_toolbar(x, y, pdf, pane).is_some() {
        return None;
    }
    let c_pane = pdf_content_rect(pdf, pane);
    let view_top = c_pane.y + PDF_TOOLBAR_H;
    if y < view_top || y > c_pane.y + c_pane.h || x < c_pane.x || x > c_pane.x + c_pane.w {
        return None;
    }
    let (placements, _) = pdf_page_placements(pdf, pane);
    for pl in placements {
        let py = view_top + pl.y_doc - scroll_y;
        if x >= pl.x && x <= pl.x + pl.w && y >= py && y <= py + pl.h {
            let dx_pt = ((x - pl.x) / pl.w) * pl.w_pt;
            let dy_pt = ((y - py) / pl.h) * pl.h_pt;
            let (w0, h0) = pdf.page_sizes.get(pl.page_idx as usize).copied().unwrap_or((612.0, 792.0));
            let rot = pdf.page_rotation(pl.page_idx);
            let (ux, uy) = crate::pdf_viewer::disp_to_unrot_pt(dx_pt, dy_pt, w0, h0, rot);
            return Some((pl.page_idx, ux.clamp(0.0, w0), uy.clamp(0.0, h0)));
        }
    }
    None
}

pub unsafe fn ensure_pdf_page_bitmap(
    dc: &ID2D1DeviceContext,
    cache: &mut HashMap<(String, u32, u32), (ID2D1Bitmap1, u32, u32)>,
    pdf_path: &Path,
    doc_hash: &str,
    page_idx: u32,
    desired_w_px: u32,
) -> Option<(ID2D1Bitmap1, u32, u32)> {
    let bucket = ((desired_w_px + 127) / 128 * 128).clamp(384, 2048);
    let key = (doc_hash.to_owned(), page_idx, bucket);
    if let Some(hit) = cache.get(&key) {
        return Some(hit.clone());
    }
    if cache.len() > 48 {
        cache.clear();
    }
    let (px, w, h) = render_pdf_page_pbgra(pdf_path, page_idx, bucket).ok()?;
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS(0),
        ..Default::default()
    };
    let bmp = unsafe {
        dc.CreateBitmap(
            D2D_SIZE_U { width: w, height: h },
            Some(px.as_ptr() as *const _),
            w * 4,
            &props,
        )
        .ok()?
    };
    let val = (bmp, w, h);
    cache.insert(key, val.clone());
    Some(val)
}

#[allow(unsafe_op_in_unsafe_fn)]
impl ScreenPainter {
    unsafe fn draw_pdf_text_annot(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        tx: f32,
        ty: f32,
        max_w_px: f32,
        font_px: f32,
        color_rgb: u32,
        alpha: f32,
        text: &str,
        editing: bool,
        caret_visible: bool,
    ) {
        let fsize = font_px.clamp(8.5, 56.0);
        let Some(fmt) = self.cached_pdf_text_fmt(fsize) else {
            return;
        };

        let box_w = max_w_px.clamp(96.0, 460.0);
        let u16s: Vec<u16> = text.encode_utf16().collect();
        let Ok(layout) = self.dwrite.CreateTextLayout(&u16s, &fmt, (box_w - 8.0).max(40.0), 2000.0) else {
            return;
        };
        let mut tm = DWRITE_TEXT_METRICS::default();
        let _ = layout.GetMetrics(&mut tm);
        let bw = if editing { box_w } else { (tm.width + 10.0).clamp(28.0, box_w) };
        let bh = tm.height.max(fsize * 1.35) + 8.0;

        if editing {
            let r = ((color_rgb >> 16) & 0xFF) as f32;
            let g = ((color_rgb >> 8) & 0xFF) as f32;
            let b = (color_rgb & 0xFF) as f32;
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            let edit_bg = if luma > 180.0 { hex(0x0F172A, 0.90) } else { hex(0xFFFFFF, 0.94) };
            let ph_col = if luma > 180.0 { hex(0x94A3B8, 0.85) } else { hex(0x64748B, 0.72) };
            self.fill_rounded(dc, brush, tx - 4.0, ty - 3.0, bw, bh, 5.0, edit_bg);
            self.stroke_rounded(dc, brush, tx - 4.0, ty - 3.0, bw, bh, 5.0, self.theme.accent, 1.4);
            if u16s.is_empty() {
                let ph: Vec<u16> = "Type text…".encode_utf16().collect();
                if let Ok(ph_l) = self.dwrite.CreateTextLayout(&ph, &fmt, (box_w - 8.0).max(40.0), 400.0) {
                    brush.SetColor(&ph_col);
                    dc.DrawTextLayout(pt(tx, ty), &ph_l, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                }
            }
        }
        if !u16s.is_empty() {
            brush.SetColor(&hex(color_rgb, alpha));
            dc.DrawTextLayout(pt(tx, ty), &layout, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
        if editing && caret_visible {
            let mut hx = 0.0f32;
            let mut hy = 0.0f32;
            let mut htm = DWRITE_HIT_TEST_METRICS::default();
            if layout
                .HitTestTextPosition(u16s.len() as u32, false, &mut hx, &mut hy, &mut htm)
                .is_ok()
            {
                let ch = htm.height.max(fsize * 1.15);
                self.fill_rect(dc, brush, tx + hx, ty + hy, 1.8, ch, hex(color_rgb, 0.95));
            } else {
                self.fill_rect(dc, brush, tx, ty, 1.8, fsize * 1.15, hex(color_rgb, 0.95));
            }
        }
    }

    pub(crate) unsafe fn draw_pdf_workspace(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        pdf: &PdfTabState,
        pane: &PaneRect,
        scroll_y: f32,
        page_bmps: &[(u32, ID2D1Bitmap1)],
        dpi_scale: f32,
        hover_region: HitRegion,
        caret_visible: bool,
    ) {
        let theme = self.theme;
        let c_pane = pdf_content_rect(pdf, pane);
        // 1. Canvas backdrop
        self.fill_rect(dc, brush, pane.x, pane.y, pane.w, pane.h, theme.canvas_bg);

        // 2. Pages area (clipped below toolbar & right of thumbnail rail)
        let view_top = c_pane.y + PDF_TOOLBAR_H;
        let clip = D2D_RECT_F {
            left: c_pane.x,
            top: view_top,
            right: c_pane.x + c_pane.w,
            bottom: c_pane.y + c_pane.h,
        };
        dc.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);

        let (placements, _) = pdf_page_placements(pdf, pane);
        let _ = dpi_scale;
        for pl in &placements {
            let py = view_top + pl.y_doc - scroll_y;
            if py + pl.h < view_top - 40.0 || py > c_pane.y + c_pane.h + 40.0 {
                continue;
            }
            let rot = pdf.page_rotation(pl.page_idx);
            let (w0, h0) = pdf.page_sizes.get(pl.page_idx as usize).copied().unwrap_or((612.0, 792.0));

            // Soft shadow + white page paper
            self.fill_soft_shadow_rounded(dc, brush, pl.x, py, pl.w, pl.h, 4.0, 6.0);
            self.fill_rect(dc, brush, pl.x, py, pl.w, pl.h, hex(0xFFFFFF, 1.0));
            if let Some((_, bmp)) = page_bmps.iter().find(|(idx, _)| *idx == pl.page_idx) {
                if rot == 0 {
                    let dst = D2D_RECT_F {
                        left: pl.x,
                        top: py,
                        right: pl.x + pl.w,
                        bottom: py + pl.h,
                    };
                    dc.DrawBitmap(
                        bmp,
                        Some(&dst),
                        1.0,
                        windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR,
                        None,
                        None,
                    );
                } else {
                    let mut prev_xf = windows_numerics::Matrix3x2::identity();
                    dc.GetTransform(&mut prev_xf);
                    let (dst_w, dst_h) = if rot == 90 || rot == 270 {
                        (pl.h, pl.w)
                    } else {
                        (pl.w, pl.h)
                    };
                    let cx = pl.x + pl.w * 0.5;
                    let cy = py + pl.h * 0.5;
                    let xf = windows_numerics::Matrix3x2::rotation((rot as f32).to_radians())
                        * windows_numerics::Matrix3x2::translation(cx, cy)
                        * prev_xf;
                    dc.SetTransform(&xf);
                    let dst = D2D_RECT_F {
                        left: -dst_w * 0.5,
                        top: -dst_h * 0.5,
                        right: dst_w * 0.5,
                        bottom: dst_h * 0.5,
                    };
                    dc.DrawBitmap(
                        bmp,
                        Some(&dst),
                        1.0,
                        windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR,
                        None,
                        None,
                    );
                    dc.SetTransform(&prev_xf);
                }
            } else if let Some(ref sfmt) = self.ui_small_fmt {
                let loading = format!("Rendering page {}…", pl.page_idx + 1);
                self.draw_ui_text(dc, brush, sfmt, &loading, pl.x, py + pl.h * 0.5 - 12.0, pl.x + pl.w, py + pl.h * 0.5 + 12.0, hex(0x64748B, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            self.stroke_rounded(dc, brush, pl.x, py, pl.w, pl.h, 2.0, theme.border, 1.0);

            // Search hit highlights (OCR word bounding boxes, rotated to displayed space)
            let sx = pl.w / pl.w_pt.max(1.0);
            let sy = pl.h / pl.h_pt.max(1.0);
            for (hi, h) in pdf.search_hits.iter().enumerate() {
                if h.page_idx != pl.page_idx {
                    continue;
                }
                let (ax, ay) = crate::pdf_viewer::unrot_to_disp_pt(h.x_pt, h.y_pt, w0, h0, rot);
                let (bx, by) = crate::pdf_viewer::unrot_to_disp_pt(h.x_pt + h.w_pt, h.y_pt + h.h_pt, w0, h0, rot);
                let hx = pl.x + ax.min(bx) * sx - 1.5;
                let hy = py + ay.min(by) * sy - 1.0;
                let hw = ((ax - bx).abs() * sx + 3.0).max(6.0);
                let hh = ((ay - by).abs() * sy + 2.0).max(6.0);
                let is_cur = pdf.active_search_hit == Some(hi);
                self.fill_rounded(
                    dc,
                    brush,
                    hx,
                    hy,
                    hw,
                    hh,
                    2.5,
                    if is_cur { hex(0xF59E0B, 0.44) } else { hex(0xFACC15, 0.30) },
                );
                if is_cur {
                    self.stroke_rounded(dc, brush, hx, hy, hw, hh, 2.5, hex(0xD97706, 0.92), 1.4);
                }
            }

            // Xournal++-style vector annotation layer locked to PDF page points
            let draw_one = |a: &PdfAnnot| {
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                match a {
                    PdfAnnot::Stroke {
                        color_rgb,
                        width_pt,
                        alpha,
                        points,
                        widths,
                    } => {
                        let mapped: Vec<(f32, f32)>;
                        let pts_ref: &[(f32, f32)] = if rot == 0 {
                            points
                        } else {
                            mapped = points
                                .iter()
                                .map(|&(px, py_pt)| {
                                    crate::pdf_viewer::unrot_to_disp_pt(px, py_pt, w0, h0, rot)
                                })
                                .collect();
                            &mapped
                        };
                        if widths.len() == pts_ref.len() && !widths.is_empty() {
                            let ink = slate_core::InkStroke {
                                color_rgb: *color_rgb,
                                width: *width_pt,
                                alpha: *alpha,
                                points: pts_ref.to_vec(),
                                kind: 0,
                                widths: widths.clone(),
                            };
                            self.draw_ink_stroke(dc, brush, rs, &ink, pl.x, py, sx, sy, false);
                        } else {
                            self.draw_ink_polyline(
                                dc,
                                brush,
                                rs,
                                pts_ref,
                                pl.x,
                                py,
                                sx,
                                sy,
                                hex(*color_rgb, *alpha),
                                (width_pt * sx).max(1.2),
                            );
                        }
                    }
                    PdfAnnot::Rect {
                        color_rgb,
                        alpha,
                        filled,
                        x0,
                        y0,
                        x1,
                        y1,
                    } => {
                        let (ax, ay) = crate::pdf_viewer::unrot_to_disp_pt(*x0, *y0, w0, h0, rot);
                        let (bx, by) = crate::pdf_viewer::unrot_to_disp_pt(*x1, *y1, w0, h0, rot);
                        let rx0 = pl.x + ax.min(bx) * sx;
                        let ry0 = py + ay.min(by) * sy;
                        let rw = (ax - bx).abs() * sx;
                        let rh = (ay - by).abs() * sy;
                        if *filled {
                            self.fill_rect(dc, brush, rx0, ry0, rw, rh, hex(*color_rgb, *alpha));
                        }
                        self.stroke_rounded(dc, brush, rx0, ry0, rw, rh, 2.0, hex(*color_rgb, (*alpha + 0.55).min(1.0)), 1.6);
                    }
                    PdfAnnot::Text {
                        color_rgb,
                        font_pt,
                        alpha,
                        x_pt,
                        y_pt,
                        w_pt,
                        text,
                    } => {
                        let (dx, dy) = crate::pdf_viewer::unrot_to_disp_pt(*x_pt, *y_pt, w0, h0, rot);
                        self.draw_pdf_text_annot(
                            dc,
                            brush,
                            pl.x + dx * sx,
                            py + dy * sy,
                            w_pt * sx,
                            font_pt * sx,
                            *color_rgb,
                            *alpha,
                            text,
                            false,
                            false,
                        );
                    }
                }
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            };
            if let Some(list) = pdf.annots.get(&pl.page_idx) {
                for a in list {
                    draw_one(a);
                }
            }
            if let Some((ap, ref a)) = pdf.active_annot {
                if ap == pl.page_idx {
                    draw_one(a);
                }
            }
            if let Some((tpg, tx_pt, ty_pt, font_pt, ref body)) = pdf.active_text_box {
                if tpg == pl.page_idx {
                    let (dx, dy) = crate::pdf_viewer::unrot_to_disp_pt(tx_pt, ty_pt, w0, h0, rot);
                    let w_px = ((pl.w_pt - dx - 18.0).clamp(140.0, 260.0)) * sx;
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    self.draw_pdf_text_annot(
                        dc,
                        brush,
                        pl.x + dx * sx,
                        py + dy * sy,
                        w_px,
                        font_pt * sx,
                        pdf.color_rgb,
                        pdf.opacity.clamp(0.15, 1.0),
                        body,
                        true,
                        caret_visible,
                    );
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                }
            }
        }
        dc.PopAxisAlignedClip();

        // 2b. Left miniature page thumbnail rail (when toggled open)
        if pdf.show_thumbs && pane.w > 340.0 {
            let (strip, thumbs) = pdf_thumbs_strip_rects(pdf, pane);
            self.fill_rect(dc, brush, strip.x, strip.y, strip.w, strip.h, theme.drawer_bg);
            self.fill_rect(dc, brush, strip.x + strip.w - 1.0, strip.y, 1.0, strip.h, theme.border_subtle);
            let t_clip = D2D_RECT_F {
                left: strip.x,
                top: strip.y,
                right: strip.x + strip.w - 1.0,
                bottom: strip.y + strip.h,
            };
            dc.PushAxisAlignedClip(&t_clip, D2D1_ANTIALIAS_MODE_ALIASED);
            for (r, pg) in thumbs {
                let active = pg == pdf.current_page;
                let hov = hover_region == HitRegion::PdfThumbPage(pg);
                if active {
                    self.fill_rounded(dc, brush, r[0] - 5.0, r[1] - 4.0, r[2] + 10.0, r[3] + 22.0, 6.0, theme.accent_soft);
                } else if hov {
                    self.fill_rounded(dc, brush, r[0] - 5.0, r[1] - 4.0, r[2] + 10.0, r[3] + 22.0, 6.0, theme.surface_hover);
                }
                self.fill_rect(dc, brush, r[0], r[1], r[2], r[3], hex(0xFFFFFF, 1.0));
                if let Some((_, bmp)) = page_bmps.iter().find(|(idx, _)| *idx == pg) {
                    let rot = pdf.page_rotation(pg);
                    if rot == 0 {
                        let dst = D2D_RECT_F { left: r[0], top: r[1], right: r[0] + r[2], bottom: r[1] + r[3] };
                        dc.DrawBitmap(bmp, Some(&dst), 1.0, windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR, None, None);
                    } else {
                        let mut prev_xf = windows_numerics::Matrix3x2::identity();
                        dc.GetTransform(&mut prev_xf);
                        let (dw, dh) = if rot == 90 || rot == 270 { (r[3], r[2]) } else { (r[2], r[3]) };
                        let xf = windows_numerics::Matrix3x2::rotation((rot as f32).to_radians())
                            * windows_numerics::Matrix3x2::translation(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)
                            * prev_xf;
                        dc.SetTransform(&xf);
                        let dst = D2D_RECT_F { left: -dw * 0.5, top: -dh * 0.5, right: dw * 0.5, bottom: dh * 0.5 };
                        dc.DrawBitmap(bmp, Some(&dst), 1.0, windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR, None, None);
                        dc.SetTransform(&prev_xf);
                    }
                }
                self.stroke_rounded(
                    dc,
                    brush,
                    r[0],
                    r[1],
                    r[2],
                    r[3],
                    2.0,
                    if active { theme.accent } else { theme.border },
                    if active { 1.8 } else { 1.0 },
                );
                if let Some(ref sfmt) = self.ui_micro_fmt {
                    let num = format!("{}", pg + 1);
                    self.draw_ui_text(
                        dc,
                        brush,
                        sfmt,
                        &num,
                        r[0],
                        r[1] + r[3] + 1.0,
                        r[0] + r[2],
                        r[1] + r[3] + 18.0,
                        if active { theme.accent } else { theme.text_muted },
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                    );
                }
            }
            dc.PopAxisAlignedClip();
        }

        // 2c. Floating PDF Find bar (top-right below toolbar)
        if pdf.search_open {
            let (panel, input, prev, next, close) = pdf_search_bar_rects(&c_pane);
            self.fill_soft_shadow_rounded(dc, brush, panel[0], panel[1], panel[2], panel[3], 8.0, 6.0);
            self.fill_elevated_surface(dc, brush, panel[0], panel[1], panel[2], panel[3], 8.0, theme.drawer_bg, theme.overlay_border);
            self.draw_top_glass_rim(dc, brush, panel[0], panel[1], panel[2], 8.0);

            self.fill_rounded(dc, brush, input[0], input[1], input[2], input[3], 6.0, theme.input_bg);
            self.stroke_rounded(dc, brush, input[0], input[1], input[2], input[3], 6.0, theme.accent, 1.1);
            if let Some(ref sfmt) = self.ui_small_fmt {
                let txt = if pdf.search_query.is_empty() { "Find in PDF…" } else { pdf.search_query.as_str() };
                let col = if pdf.search_query.is_empty() { theme.text_muted } else { theme.text };
                self.draw_ui_text(dc, brush, sfmt, txt, input[0] + 8.0, input[1], input[0] + input[2] - 42.0, input[1] + input[3], col, DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_input_caret(dc, brush, sfmt, &pdf.search_query, input[0] + 8.0, input[1], input[1] + input[3], input[0] + input[2] - 44.0, caret_visible, theme.caret);
            }
            if !pdf.search_query.is_empty() {
                if let Some(ref mfmt) = self.ui_micro_fmt {
                    let count_lbl = if pdf.search_hits.is_empty() {
                        "0/0".to_owned()
                    } else {
                        let cur = pdf.active_search_hit.map(|i| i + 1).unwrap_or(1);
                        format!("{cur}/{}", pdf.search_hits.len())
                    };
                    self.draw_ui_text(dc, brush, mfmt, &count_lbl, input[0] + input[2] - 44.0, input[1], input[0] + input[2] - 6.0, input[1] + input[3], theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
            }
            for (r, reg, lbl) in [
                (prev, HitRegion::PdfSearchPrev, "<"),
                (next, HitRegion::PdfSearchNext, ">"),
            ] {
                let hov = hover_region == reg;
                self.fill_rounded(dc, brush, r[0], r[1], r[2], r[3], 5.0, if hov { theme.surface_hover } else { theme.input_bg });
                if let Some(ref mfmt) = self.ui_micro_fmt {
                    self.draw_ui_text(dc, brush, mfmt, lbl, r[0], r[1], r[0] + r[2], r[1] + r[3], theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);
                }
            }
            let close_hov = hover_region == HitRegion::PdfSearchClose;
            if close_hov {
                self.fill_rounded(dc, brush, close[0], close[1], close[2], close[3], 5.0, theme.surface_hover);
            }
            self.draw_x_icon(dc, brush, close[0] + close[2] * 0.5, close[1] + close[3] * 0.5, 4.0, theme.text_secondary, 1.3);
        }

        // 3. Paint-inspired top PDF toolbar
        let tb_top = crate::screen_painter::color_mix(theme.drawer_bg, hex(0xFFFFFF, 1.0), if theme.kind.is_dark() { 0.03 } else { 0.25 });
        self.fill_linear_gradient_rect(dc, pane.x, pane.y, pane.w, PDF_TOOLBAR_H, (pane.x, pane.y), (pane.x, pane.y + PDF_TOOLBAR_H), &[(0.0, tb_top), (1.0, theme.drawer_bg)]);
        self.fill_rect(dc, brush, pane.x, pane.y + PDF_TOOLBAR_H - 1.0, pane.w, 1.0, theme.border_subtle);

        let btns = pdf_toolbar_buttons(pdf, pane);
        let mut next_btn_x = None;
        let mut prev_btn_x1 = None;
        for b in &btns {
            if b.region == HitRegion::PdfNextPage { next_btn_x = Some(b.x); }
            if b.region == HitRegion::PdfPrevPage { prev_btn_x1 = Some(b.x + b.w); }
            let is_hov = hover_region == b.region;
            if b.custom_spectrum {
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                let cx = b.x + b.w * 0.5;
                let cy = b.y + b.h * 0.5;
                for seg in 0..6u32 {
                    let ang = (seg as f32) * std::f32::consts::TAU / 6.0;
                    let rgb = slate_core::hsv_to_rgb((seg as f32) * 60.0, 0.9, 0.98);
                    let px = cx + ang.cos() * 5.8;
                    let py = cy + ang.sin() * 5.8;
                    brush.SetColor(&hex(rgb, 0.95));
                    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(px, py), radiusX: 3.1, radiusY: 3.1 }, brush);
                }
                brush.SetColor(&hex(pdf.color_rgb, 1.0));
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 4.5, radiusY: 4.5 }, brush);
                brush.SetColor(&if b.active || is_hov { theme.text } else { theme.overlay_border });
                dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 9.2, radiusY: 9.2 }, brush, if b.active { 1.6 } else { 1.0 }, None);
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            } else if let Some(rgb) = b.swatch_rgb {
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                let cx = b.x + b.w * 0.5;
                let cy = b.y + b.h * 0.5;
                if b.active || is_hov {
                    brush.SetColor(&if b.active { theme.text } else { theme.text_muted });
                    dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 9.0, radiusY: 9.0 }, brush, 1.5, None);
                }
                brush.SetColor(&hex(rgb, 1.0));
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 6.4, radiusY: 6.4 }, brush);
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            } else {
                let bg = if b.accent {
                    theme.accent
                } else if b.active {
                    theme.accent_soft
                } else if is_hov {
                    theme.surface_hover
                } else {
                    theme.input_bg
                };
                let fg = if b.accent {
                    hex(0xFFFFFF, 1.0)
                } else if b.active {
                    theme.accent
                } else if is_hov {
                    theme.text
                } else {
                    theme.text_secondary
                };
                self.fill_rounded(dc, brush, b.x, b.y, b.w, b.h, 7.0, bg);
                if b.active && !b.accent {
                    self.stroke_rounded(dc, brush, b.x, b.y, b.w, b.h, 7.0, theme.accent, 1.2);
                }
                if let Some(ratio) = b.size_ratio {
                    self.draw_tapered_size_slider(
                        dc,
                        brush,
                        b.x + 8.0,
                        b.y + 4.0,
                        b.w - 16.0,
                        b.h - 8.0,
                        ratio,
                        pdf.color_rgb,
                        theme.border,
                        hex(0xFFFFFF, 1.0),
                    );
                } else if let Some(ico) = b.icon {
                    if b.label.is_empty() {
                        draw_icon(dc, brush, rs, ico, b.x + b.w * 0.5, b.y + b.h * 0.5, 13.5, fg, 1.4);
                    } else {
                        draw_icon(dc, brush, rs, ico, b.x + 15.0, b.y + b.h * 0.5, 12.0, fg, 1.4);
                        if let Some(ref sfmt) = self.ui_micro_fmt {
                            self.draw_ui_text(dc, brush, sfmt, b.label, b.x + 22.0, b.y, b.x + b.w - 4.0, b.y + b.h, fg, DWRITE_TEXT_ALIGNMENT_CENTER);
                        }
                    }
                } else if let Some(ref sfmt) = self.ui_micro_fmt {
                    self.draw_ui_text(dc, brush, sfmt, b.label, b.x, b.y, b.x + b.w, b.y + b.h, fg, DWRITE_TEXT_ALIGNMENT_CENTER);
                }
            }
        }

        // Non-overlapping Page / Zoom status pill cleanly placed between < and >
        if let (Some(lx), Some(rx), Some(sfmt)) = (prev_btn_x1, next_btn_x, self.ui_micro_fmt.as_ref()) {
            if rx > lx + 40.0 {
                let status = format!("{}/{} · {}%", pdf.current_page + 1, pdf.page_count, (pdf.zoom * 100.0).round() as i32);
                self.draw_ui_text(
                    dc,
                    brush,
                    sfmt,
                    &status,
                    lx + 2.0,
                    pane.y + 7.0,
                    rx - 2.0,
                    pane.y + 37.0,
                    theme.text_muted,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                );
            }
        }
    }
}

pub fn pdf_size_slider_rect(pdf: &PdfTabState, pane: &PaneRect) -> Option<[f32; 4]> {
    pdf_toolbar_buttons(pdf, pane)
        .into_iter()
        .find(|b| b.region == HitRegion::PdfSizeSlider)
        .map(|b| [b.x + 8.0, b.y + 4.0, (b.w - 16.0).max(1.0), b.h - 8.0])
}
