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
use windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_CENTER;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use crate::editor_state::{HitRegion, PaneRect};
use crate::icons::{draw_icon, IconKind};
use crate::pdf_viewer::{render_pdf_page_pbgra, PdfAnnot, PdfTabState, PdfTool, PDF_INK_PALETTE};
use crate::screen_painter::{pt, ScreenPainter};
use crate::theme::hex;

pub const PDF_TOOLBAR_H: f32 = 44.0;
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
    let mut out = Vec::with_capacity(pdf.page_sizes.len());
    let mut y = 20.0f32;
    let base_fit_w = (pane.w - 48.0).clamp(240.0, 960.0);
    for (idx, &(w_pt, h_pt)) in pdf.page_sizes.iter().enumerate() {
        let scale = (base_fit_w / w_pt.max(1.0)) * pdf.zoom;
        let dw = (w_pt * scale).max(160.0);
        let dh = (h_pt * scale).max(160.0);
        let x = pane.x + ((pane.w - dw) * 0.5).max(16.0);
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

    let tools: [(u8, IconKind, PdfTool); 5] = [
        (0, IconKind::Hand, PdfTool::Hand),
        (1, IconKind::FountainPen, PdfTool::Pen),
        (2, IconKind::Highlighter, PdfTool::Highlight),
        (3, IconKind::Square, PdfTool::Rect),
        (4, IconKind::Eraser, PdfTool::Eraser),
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
    let mut rx = pane.x + pane.w - 10.0;
    for (w, label, ico, reg, is_accent) in [
        (68.0, "Save", Some(IconKind::SaveAs), HitRegion::PdfSaveAnnotated, true),
        (40.0, "OCR", None, HitRegion::PdfOcrPage, false),
        (24.0, "+", None, HitRegion::PdfZoomIn, false),
        (24.0, "-", None, HitRegion::PdfZoomOut, false),
        (24.0, "", Some(IconKind::ChevronRight), HitRegion::PdfNextPage, false),
    ] {
        rx -= w;
        if rx > x + 6.0 {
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
                active: false,
                accent: is_accent,
            });
        }
        rx -= 3.0;
    }
    let pill_w = 88.0;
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
    if y < pane.y || y > pane.y + PDF_TOOLBAR_H {
        return None;
    }
    for b in pdf_toolbar_buttons(pdf, pane) {
        if x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h {
            return Some(b.region);
        }
    }
    Some(HitRegion::OverlayBody)
}

/// Maps a screen DIP `(x, y)` inside the PDF view back to `(page_idx, x_pt, y_pt)`.
pub fn pdf_point_at_xy(
    x: f32,
    y: f32,
    pdf: &PdfTabState,
    pane: &PaneRect,
    scroll_y: f32,
) -> Option<(u32, f32, f32)> {
    let view_top = pane.y + PDF_TOOLBAR_H;
    if y < view_top || y > pane.y + pane.h || x < pane.x || x > pane.x + pane.w {
        return None;
    }
    let (placements, _) = pdf_page_placements(pdf, pane);
    for pl in placements {
        let py = view_top + pl.y_doc - scroll_y;
        if x >= pl.x && x <= pl.x + pl.w && y >= py && y <= py + pl.h {
            let x_pt = ((x - pl.x) / pl.w) * pl.w_pt;
            let y_pt = ((y - py) / pl.h) * pl.h_pt;
            return Some((pl.page_idx, x_pt.clamp(0.0, pl.w_pt), y_pt.clamp(0.0, pl.h_pt)));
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
    if cache.len() > 24 {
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
    ) {
        let theme = self.theme;
        // 1. Canvas backdrop
        self.fill_rect(dc, brush, pane.x, pane.y, pane.w, pane.h, theme.canvas_bg);

        // 2. Pages area (clipped below toolbar)
        let view_top = pane.y + PDF_TOOLBAR_H;
        let clip = D2D_RECT_F {
            left: pane.x,
            top: view_top,
            right: pane.x + pane.w,
            bottom: pane.y + pane.h,
        };
        dc.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);

        let (placements, _) = pdf_page_placements(pdf, pane);
        let _ = dpi_scale;
        for pl in &placements {
            let py = view_top + pl.y_doc - scroll_y;
            if py + pl.h < view_top - 40.0 || py > pane.y + pane.h + 40.0 {
                continue;
            }
            // Soft shadow + white page paper
            self.fill_rounded(dc, brush, pl.x + 2.0, py + 4.0, pl.w, pl.h, 4.0, theme.shadow);
            self.fill_rect(dc, brush, pl.x, py, pl.w, pl.h, hex(0xFFFFFF, 1.0));
            if let Some((_, bmp)) = page_bmps.iter().find(|(idx, _)| *idx == pl.page_idx) {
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
            } else if let Some(ref sfmt) = self.ui_small_fmt {
                let loading = format!("Rendering page {}…", pl.page_idx + 1);
                self.draw_ui_text(dc, brush, sfmt, &loading, pl.x, py + pl.h * 0.5 - 12.0, pl.x + pl.w, py + pl.h * 0.5 + 12.0, hex(0x64748B, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            self.stroke_rounded(dc, brush, pl.x, py, pl.w, pl.h, 2.0, theme.border, 1.0);

            // Xournal++-style vector annotation layer locked to page point coordinates
            let sx = pl.w / pl.w_pt.max(1.0);
            let sy = pl.h / pl.h_pt.max(1.0);
            let draw_one = |a: &PdfAnnot| {
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                match a {
                    PdfAnnot::Stroke {
                        color_rgb,
                        width_pt,
                        alpha,
                        points,
                    } => {
                        self.draw_ink_polyline(
                            dc,
                            brush,
                            rs,
                            points,
                            pl.x,
                            py,
                            sx,
                            sy,
                            hex(*color_rgb, *alpha),
                            (width_pt * sx).max(1.2),
                        );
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
                        let rx0 = pl.x + x0.min(*x1) * sx;
                        let ry0 = py + y0.min(*y1) * sy;
                        let rw = (x1 - x0).abs() * sx;
                        let rh = (y1 - y0).abs() * sy;
                        if *filled {
                            self.fill_rect(dc, brush, rx0, ry0, rw, rh, hex(*color_rgb, *alpha));
                        }
                        self.stroke_rounded(dc, brush, rx0, ry0, rw, rh, 2.0, hex(*color_rgb, (*alpha + 0.55).min(1.0)), 1.6);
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
        }
        dc.PopAxisAlignedClip();

        // 3. Paint-inspired top PDF toolbar
        self.fill_rect(dc, brush, pane.x, pane.y, pane.w, PDF_TOOLBAR_H, theme.drawer_bg);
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
