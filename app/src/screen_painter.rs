use std::collections::HashMap;

use slate_core::SpanKind;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows_numerics::Vector2;

#[inline]
const fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_DRAW_TEXT_OPTIONS_NONE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_HIT_TEST_METRICS, DWRITE_LINE_METRICS,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_RANGE, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use crate::editor_state::{
    filter_palette, format_bytes, is_line_in_fence, md_spans_for_line, CaptionBtn, HitRegion,
    LayoutMetrics, OverlayKind, StatusAction, TabDoc, UiSnapshot,
};
use crate::theme::{get_theme, Theme, ThemeKind};

/// Max UTF-8 bytes sent to DirectWrite for a single visible line (protects
/// against 100 MB minified single-line files freezing the GPU).
pub const MAX_RENDER_LINE_BYTES: usize = 32 * 1024;
const CAPTION_BTN_W: f32 = 46.0;
const NEW_TAB_W: f32 = 34.0;
const TITLEBAR_H: f32 = 36.0;
const STATUSBAR_H: f32 = 24.0;
const HISTORY_W: f32 = 264.0;

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct LayoutKey {
    tab_id_hash: u64,
    revision: u64,
    line_idx: usize,
    wrap_px_bits: u32,
    font_bits: u32,
    theme_id: u8,
    md_tint: bool,
}

pub struct ScreenPainter {
    d2d_factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    hwnd: HWND,
    dpi: f32,
    theme: Theme,
    mono_family: String,
    ui_family: String,
    font_size: f32,
    mono_fmt: Option<IDWriteTextFormat>,
    mono_small_fmt: Option<IDWriteTextFormat>,
    ui_fmt: Option<IDWriteTextFormat>,
    ui_bold_fmt: Option<IDWriteTextFormat>,
    ui_small_fmt: Option<IDWriteTextFormat>,
    brush: Option<ID2D1SolidColorBrush>,
    layout_cache: HashMap<LayoutKey, (IDWriteTextLayout, Vec<u16>, bool)>,
    pub last_metrics: LayoutMetrics,
    pub is_maximized: bool,
}

#[allow(unsafe_op_in_unsafe_fn)]
impl ScreenPainter {
    pub fn new(hwnd: HWND, dpi: f32, theme_kind: ThemeKind, font_size: f32) -> windows::core::Result<Self> {
        let d2d_factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let dwrite: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };

        let mono_family = pick_installed_font(&dwrite, &["Cascadia Mono", "Cascadia Code", "Consolas", "Courier New"]);
        let ui_family = pick_installed_font(&dwrite, &["Segoe UI Variable Text", "Segoe UI", "Arial"]);

        let mut painter = Self {
            d2d_factory,
            dwrite,
            rt: None,
            hwnd,
            dpi,
            theme: get_theme(theme_kind),
            mono_family,
            ui_family,
            font_size,
            mono_fmt: None,
            mono_small_fmt: None,
            ui_fmt: None,
            ui_bold_fmt: None,
            ui_small_fmt: None,
            brush: None,
            layout_cache: HashMap::new(),
            last_metrics: LayoutMetrics::default(),
            is_maximized: false,
        };
        painter.rebuild_formats();
        Ok(painter)
    }

    pub fn set_theme(&mut self, kind: ThemeKind) {
        if self.theme.kind != kind {
            self.theme = get_theme(kind);
            self.layout_cache.clear();
        }
    }

    pub fn set_dpi(&mut self, dpi: f32) {
        let clamped = dpi.max(96.0);
        if (self.dpi - clamped).abs() > 0.5 {
            self.dpi = clamped;
            if let Some(rt) = &self.rt {
                unsafe {
                    rt.SetDpi(self.dpi, self.dpi);
                }
            }
            self.layout_cache.clear();
        }
    }

    pub fn set_font_size(&mut self, size: f32) {
        let clamped = size.clamp(9.0, 42.0);
        if (self.font_size - clamped).abs() > 0.05 {
            self.font_size = clamped;
            self.rebuild_formats();
            self.layout_cache.clear();
        }
    }

    pub fn invalidate_cache(&mut self) {
        self.layout_cache.clear();
    }

    pub fn resize(&mut self, width_px: u32, height_px: u32) {
        if width_px == 0 || height_px == 0 {
            return;
        }
        if let Some(rt) = &self.rt {
            let size = D2D_SIZE_U {
                width: width_px,
                height: height_px,
            };
            unsafe {
                let _ = rt.Resize(&size);
            }
        }
    }

    fn ensure_rt(&mut self, width_px: u32, height_px: u32) -> bool {
        if self.rt.is_some() {
            return true;
        }
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: self.dpi,
            dpiY: self.dpi,
            ..Default::default()
        };
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd: self.hwnd,
            pixelSize: D2D_SIZE_U {
                width: width_px.max(1),
                height: height_px.max(1),
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        match unsafe { self.d2d_factory.CreateHwndRenderTarget(&rt_props, &hwnd_props) } {
            Ok(rt) => {
                let brush = unsafe { rt.CreateSolidColorBrush(&self.theme.text, None) }.ok();
                self.rt = Some(rt);
                self.brush = brush;
                true
            }
            Err(_) => false,
        }
    }

    fn rebuild_formats(&mut self) {
        let mono_w = to_wide_str(&self.mono_family);
        let ui_w = to_wide_str(&self.ui_family);
        let line_h = (self.font_size * 1.52).round();

        self.mono_fmt = unsafe {
            self.dwrite.CreateTextFormat(
                PCWSTR(mono_w.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                self.font_size,
                w!("en-us"),
            )
        }
        .ok()
        .map(|f| {
            unsafe {
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = f.SetLineSpacing(
                    windows::Win32::Graphics::DirectWrite::DWRITE_LINE_SPACING_METHOD_UNIFORM,
                    line_h,
                    (line_h * 0.78).round(),
                );
                let _ = f.SetIncrementalTabStop(self.font_size * 2.4);
            }
            f
        });

        self.mono_small_fmt = unsafe {
            self.dwrite.CreateTextFormat(
                PCWSTR(mono_w.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                (self.font_size * 0.84).max(10.0),
                w!("en-us"),
            )
        }
        .ok()
        .map(|f| {
            unsafe {
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            }
            f
        });

        self.ui_fmt = create_ui_fmt(&self.dwrite, &ui_w, 12.0, DWRITE_FONT_WEIGHT_NORMAL);
        self.ui_bold_fmt = create_ui_fmt(&self.dwrite, &ui_w, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        self.ui_small_fmt = create_ui_fmt(&self.dwrite, &ui_w, 11.0, DWRITE_FONT_WEIGHT_NORMAL);
    }

    pub fn line_height(&self) -> f32 {
        (self.font_size * 1.52).round()
    }

    pub fn compute_metrics(&self, width: f32, height: f32, tabs: &[TabDoc], ui: &UiSnapshot) -> LayoutMetrics {
        let active = &tabs[ui.active_tab.min(tabs.len().saturating_sub(1))];
        let line_h = self.line_height();
        let line_count = active.engine.line_count().max(1);
        let digits = line_count.to_string().len().max(2);
        let char_w = self.font_size * 0.60;
        let gutter_w = if ui.line_numbers {
            (digits as f32 * char_w + 26.0).max(48.0).round()
        } else {
            0.0
        };
        let editor_top = TITLEBAR_H;
        let editor_bottom = (height - STATUSBAR_H).max(editor_top + 1.0);
        let editor_h = editor_bottom - editor_top;
        let history_w = if ui.history_open { HISTORY_W.min(width * 0.42) } else { 0.0 };
        let history_x = width - history_w;
        let right_edge = history_x;
        let text_x = if ui.line_numbers {
            gutter_w + 18.0
        } else {
            32.0
        };
        let text_top = editor_top + 10.0;
        let scrollbar_w = 12.0;
        let text_area_w = (right_edge - text_x - scrollbar_w - 8.0).max(80.0);
        let visible_lines = ((editor_h - 10.0) / line_h).ceil().max(1.0) as usize;

        let max_scroll = line_count.saturating_sub(1) as f64;
        let has_scrollbar = line_count > 1 && (line_count as f32 * line_h > editor_h * 0.85);
        let track_h = (editor_h - 8.0).max(20.0);
        let thumb_h = if has_scrollbar {
            let ratio = ((visible_lines as f64) / (line_count as f64 + visible_lines as f64 * 0.5)).clamp(0.0, 1.0);
            (track_h as f64 * ratio).max(28.0) as f32
        } else {
            track_h
        };
        let scroll_frac = if max_scroll > 0.0 {
            (active.scroll_line / max_scroll).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let scroll_thumb_y = editor_top + 4.0 + scroll_frac * (track_h - thumb_h).max(0.0);

        // Tab widths
        let caption_total_w = CAPTION_BTN_W * 3.0;
        let avail_tabs_w = (width - caption_total_w - NEW_TAB_W - 14.0).max(60.0);
        let n_tabs = tabs.len().min(32);
        let target_w = if n_tabs > 0 {
            (avail_tabs_w / n_tabs as f32).clamp(86.0, 210.0)
        } else {
            160.0
        };
        let mut tab_widths = [0.0f32; 32];
        let mut x = 8.0f32;
        let mut drawn = 0;
        for (i, _) in tabs.iter().take(32).enumerate() {
            let w = target_w;
            if x + w > width - caption_total_w - NEW_TAB_W && i > 0 {
                break;
            }
            tab_widths[i] = w;
            x += w + 2.0;
            drawn += 1;
        }

        let find_w = 356.0f32.min((right_edge - 24.0).max(220.0));
        let find_h = if ui.overlay == OverlayKind::Replace { 84.0 } else { 44.0 };
        let find_rect = [right_edge - find_w - 18.0, editor_top + 10.0, find_w, find_h];

        LayoutMetrics {
            line_h,
            gutter_w,
            text_x,
            text_top,
            editor_top,
            editor_bottom,
            editor_h,
            text_area_w,
            visible_lines,
            scrollbar_x: right_edge - scrollbar_w,
            scroll_thumb_y,
            scroll_thumb_h: thumb_h,
            has_scrollbar,
            tab_widths,
            tab_count_drawn: drawn,
            new_tab_x: x + 2.0,
            history_x,
            history_w,
            find_rect,
        }
    }

    /// Maps a client pixel `(px, py)` (in physical pixels) to a logical DIP point.
    pub fn px_to_dip(&self, px: i32, py: i32) -> (f32, f32) {
        let scale = self.dpi / 96.0;
        (px as f32 / scale, py as f32 / scale)
    }

    /// Renders a complete frame to the GPU via Direct2D/DirectWrite.
    pub fn render(&mut self, width_px: u32, height_px: u32, tabs: &[TabDoc], ui: &UiSnapshot) {
        if !self.ensure_rt(width_px, height_px) {
            return;
        }
        let scale = self.dpi / 96.0;
        let width = width_px as f32 / scale;
        let height = height_px as f32 / scale;
        let metrics = self.compute_metrics(width, height, tabs, ui);
        self.last_metrics = metrics;

        if self.layout_cache.len() > 260 {
            self.layout_cache.clear();
        }

        let Some(rt) = self.rt.clone() else { return };
        let Some(brush) = self.brush.clone() else { return };
        let theme = self.theme;
        let active = &tabs[ui.active_tab.min(tabs.len().saturating_sub(1))];

        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            // 1. Top titlebar / integrated tab strip (uses Mica translucency when active).
            let chrome_color = if ui.has_mica {
                theme.chrome_bg
            } else {
                theme.chrome_bg_opaque
            };
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            self.fill_rect(&rt, &brush, 0.0, 0.0, width, TITLEBAR_H, chrome_color);
            self.draw_tab_strip(&rt, &brush, width, tabs, ui, &metrics);

            // 2. Opaque editor canvas & status bar (enables razor-sharp ClearType text!).
            self.fill_rect(
                &rt,
                &brush,
                0.0,
                metrics.editor_top,
                width,
                metrics.editor_h,
                theme.canvas_bg,
            );
            // Hairline separator below titlebar (broken cleanly under the active tab).
            self.fill_rect(&rt, &brush, 0.0, TITLEBAR_H - 1.0, width, 1.0, theme.border);
            if ui.active_tab < metrics.tab_count_drawn {
                let mut tx = 8.0;
                for i in 0..ui.active_tab {
                    tx += metrics.tab_widths[i] + 2.0;
                }
                let tw = metrics.tab_widths[ui.active_tab];
                self.fill_rect(&rt, &brush, tx + 1.0, TITLEBAR_H - 1.0, tw - 2.0, 1.5, theme.canvas_bg);
            }

            // 3. Editor content (visible lines only!).
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
            let clip = D2D_RECT_F {
                left: 0.0,
                top: metrics.editor_top,
                right: metrics.history_x,
                bottom: metrics.editor_bottom,
            };
            rt.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
            self.draw_editor(&rt, &brush, active, ui, &metrics);
            rt.PopAxisAlignedClip();

            // 4. Optional History Tree drawer
            if ui.history_open {
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.draw_history_drawer(&rt, &brush, active, ui, &metrics);
            }

            // 5. Minimal status bar
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
            self.draw_status_bar(&rt, &brush, width, height, active, ui, &metrics);

            // 6. Floating pills & overlays (drawn only when open)
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            if active.disk_conflict {
                self.draw_conflict_chip(&rt, &brush, &metrics);
            }
            match ui.overlay {
                OverlayKind::None => {}
                OverlayKind::Find | OverlayKind::Replace => {
                    self.draw_find_pill(&rt, &brush, ui, &metrics);
                }
                OverlayKind::GoToLine => {
                    self.draw_goto_pill(&rt, &brush, width, ui);
                }
                OverlayKind::Palette => {
                    self.draw_palette(&rt, &brush, width, height, ui);
                }
                OverlayKind::Shortcuts => {
                    self.draw_shortcuts_card(&rt, &brush, width, height);
                }
            }

            // 7. Subtle toast
            if let Some((ref msg, alpha)) = ui.toast {
                self.draw_toast(&rt, &brush, width, height, msg, alpha);
            }

            // 8. Outer 1px crisp border when windowed
            if !self.is_maximized {
                brush.SetColor(&theme.border);
                rt.DrawRectangle(
                    &D2D_RECT_F {
                        left: 0.5,
                        top: 0.5,
                        right: width - 0.5,
                        bottom: height - 0.5,
                    },
                    &brush,
                    1.0,
                    None,
                );
            }

            let res = rt.EndDraw(None, None);
            if res.is_err() {
                // Device lost (e.g. GPU reset or monitor change): recreate cleanly next frame.
                self.rt = None;
                self.brush = None;
                self.layout_cache.clear();
            }
        }
    }

    unsafe fn draw_tab_strip(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        width: f32,
        tabs: &[TabDoc],
        ui: &UiSnapshot,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let mut x = 8.0f32;
        for i in 0..metrics.tab_count_drawn {
            let tab = &tabs[i];
            let tw = metrics.tab_widths[i];
            let active = i == ui.active_tab;
            let hovered = ui.hover_tab == Some(i);
            let ty = 6.0;
            let th = TITLEBAR_H - ty;

            if active {
                self.fill_rounded(rt, brush, x, ty, tw, th + 2.0, 6.0, theme.tab_active_bg);
                // Crisp subtle border around active tab top & sides.
                brush.SetColor(&theme.border);
                rt.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x + 0.5,
                            top: ty + 0.5,
                            right: x + tw - 0.5,
                            bottom: TITLEBAR_H + 6.0,
                        },
                        radiusX: 6.0,
                        radiusY: 6.0,
                    },
                    brush,
                    1.0,
                    None,
                );
                // Tiny top accent hairline (very subtle).
                self.fill_rect(rt, brush, x + 10.0, ty + 0.5, tw - 20.0, 1.5, theme.accent);
            } else if hovered {
                self.fill_rounded(rt, brush, x, ty + 1.0, tw, th - 4.0, 6.0, theme.tab_hover_bg);
            }

            // Tab title
            let label = tab.display_title();
            let text_col = if active { theme.text } else { theme.text_muted };
            let text_right = x + tw - 28.0;
            if let Some(fmt) = if active { &self.ui_bold_fmt } else { &self.ui_fmt } {
                let wlabel = to_wide_str(label);
                let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                brush.SetColor(&text_col);
                rt.DrawText(
                    &wlabel[..wlabel.len().saturating_sub(1)],
                    fmt,
                    &D2D_RECT_F {
                        left: x + 12.0,
                        top: ty,
                        right: text_right.max(x + 20.0),
                        bottom: TITLEBAR_H,
                    },
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            // Dirty dot or Close × button on the right side of the tab.
            let cx = x + tw - 15.0;
            let cy = ty + (th / 2.0);
            let show_close = hovered || active;
            if ui.hover_tab_close == Some(i) {
                self.fill_rounded(rt, brush, cx - 9.0, cy - 9.0, 18.0, 18.0, 4.0, theme.overlay_hover);
            }
            if tab.is_dirty() && ui.hover_tab_close != Some(i) && !hovered {
                brush.SetColor(&theme.accent);
                rt.FillEllipse(
                    &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                        point: pt(cx, cy),
                        radiusX: 3.2,
                        radiusY: 3.2,
                    },
                    brush,
                );
            } else if show_close {
                let col = if ui.hover_tab_close == Some(i) {
                    theme.text
                } else {
                    theme.text_muted
                };
                self.draw_x_icon(rt, brush, cx, cy, 4.0, col, 1.15);
            }

            x += tw + 2.0;
        }

        // `+` New tab button
        let nx = metrics.new_tab_x;
        let ny = 6.0;
        if ui.hover_new_tab {
            self.fill_rounded(rt, brush, nx, ny, 28.0, 24.0, 5.0, theme.tab_hover_bg);
        }
        let plus_col = if ui.hover_new_tab { theme.text } else { theme.text_muted };
        brush.SetColor(&plus_col);
        rt.DrawLine(
            pt(nx + 9.0, ny + 12.0),
            pt(nx + 19.0, ny + 12.0),
            brush,
            1.25,
            None,
        );
        rt.DrawLine(
            pt(nx + 14.0, ny + 7.0),
            pt(nx + 14.0, ny + 17.0),
            brush,
            1.25,
            None,
        );

        // Windows 11 vector caption buttons (Minimize, Maximize/Restore, Close).
        let buttons = [
            (CaptionBtn::Minimize, width - CAPTION_BTN_W * 3.0),
            (CaptionBtn::Maximize, width - CAPTION_BTN_W * 2.0),
            (CaptionBtn::Close, width - CAPTION_BTN_W),
        ];
        for (btn, bx) in buttons {
            let hovered = ui.hover_caption == Some(btn);
            if hovered {
                let bg = if btn == CaptionBtn::Close {
                    theme.close_hover_bg
                } else {
                    theme.tab_hover_bg
                };
                self.fill_rect(rt, brush, bx, 0.0, CAPTION_BTN_W, TITLEBAR_H - 1.0, bg);
            }
            let col = if hovered && btn == CaptionBtn::Close {
                D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }
            } else if hovered {
                theme.text
            } else {
                theme.text_muted
            };
            let cx = bx + CAPTION_BTN_W * 0.5;
            let cy = TITLEBAR_H * 0.5;
            brush.SetColor(&col);
            match btn {
                CaptionBtn::Minimize => {
                    rt.DrawLine(
                        pt(cx - 5.0, cy + 0.5),
                        pt(cx + 5.0, cy + 0.5),
                        brush,
                        1.0,
                        None,
                    );
                }
                CaptionBtn::Maximize => {
                    if self.is_maximized {
                        rt.DrawRectangle(
                            &D2D_RECT_F { left: cx - 3.0, top: cy - 5.5, right: cx + 5.0, bottom: cy + 2.5 },
                            brush,
                            1.0,
                            None,
                        );
                        self.fill_rect(rt, brush, cx - 5.0, cy - 3.5, 8.0, 8.0, if hovered { theme.tab_hover_bg } else { chrome_bg_opaque_of(theme) });
                        brush.SetColor(&col);
                        rt.DrawRectangle(
                            &D2D_RECT_F { left: cx - 5.0, top: cy - 3.5, right: cx + 3.0, bottom: cy + 4.5 },
                            brush,
                            1.0,
                            None,
                        );
                    } else {
                        rt.DrawRectangle(
                            &D2D_RECT_F { left: cx - 4.5, top: cy - 4.5, right: cx + 4.5, bottom: cy + 4.5 },
                            brush,
                            1.0,
                            None,
                        );
                    }
                }
                CaptionBtn::Close => {
                    self.draw_x_icon(rt, brush, cx, cy, 4.5, col, 1.0);
                }
            }
        }
    }

    unsafe fn draw_editor(
        &mut self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        tab: &TabDoc,
        ui: &UiSnapshot,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let line_h = metrics.line_h;
        let total_lines = tab.engine.line_count().max(1);
        let first_line = (tab.scroll_line.floor().max(0.0) as usize).min(total_lines - 1);
        let sub_offset = (tab.scroll_line.fract() as f32) * line_h;

        let (caret_line, caret_col_b) = tab.engine.byte_to_line_col(tab.cursor);
        let sel = tab.selection_range();

        // Gutter background & subtle vertical divider
        if ui.line_numbers {
            self.fill_rect(
                rt,
                brush,
                0.0,
                metrics.editor_top,
                metrics.gutter_w,
                metrics.editor_h,
                theme.canvas_bg,
            );
            self.fill_rect(
                rt,
                brush,
                metrics.gutter_w,
                metrics.editor_top,
                1.0,
                metrics.editor_h,
                D2D1_COLOR_F {
                    a: 0.45,
                    ..theme.border
                },
            );
        }

        // Compute initial markdown fence state only if markdown tint is active.
        let do_md = ui.markdown_tint && tab.is_markdown;
        let mut in_fence = if do_md {
            is_line_in_fence(&tab.engine, first_line)
        } else {
            false
        };

        // Pre-filter find matches for the visible byte range (fast binary search).
        let show_matches = matches!(ui.overlay, OverlayKind::Find | OverlayKind::Replace) && !ui.find.matches.is_empty();
        let vis_last_line = (first_line + metrics.visible_lines + 1).min(total_lines);
        let vis_start_b = tab.engine.line_start_byte(first_line);
        let vis_end_b = tab.engine.line_end_byte(vis_last_line.saturating_sub(1), true);
        let match_slice = if show_matches {
            let start_idx = ui.find.matches.partition_point(|m| m.end <= vis_start_b);
            let end_idx = ui.find.matches.partition_point(|m| m.start < vis_end_b);
            start_idx..end_idx
        } else {
            0..0
        };

        let mut y = metrics.text_top - sub_offset;
        let mut line_idx = first_line;
        while line_idx < total_lines && y < metrics.editor_bottom {
            let line_start_b = tab.engine.line_start_byte(line_idx);
            let line_end_b = tab.engine.line_end_byte(line_idx, false);
            let is_caret_line = line_idx == caret_line;

            // Current line subtle highlight
            if is_caret_line && sel.is_none() && ui.focused {
                self.fill_rect(
                    rt,
                    brush,
                    if ui.line_numbers { metrics.gutter_w + 1.0 } else { 0.0 },
                    y,
                    metrics.history_x - if ui.line_numbers { metrics.gutter_w + 1.0 } else { 0.0 },
                    line_h,
                    theme.current_line_bg,
                );
            }

            // Prepare cached DirectWrite layout for this line.
            let wrap_w = if ui.word_wrap {
                metrics.text_area_w
            } else {
                0.0
            };
            let layout_res = self.get_or_build_layout(
                rt,
                tab,
                line_idx,
                wrap_w,
                do_md,
                in_fence,
                line_start_b,
                line_end_b,
            );
            let (layout, line_u16, truncated) = match layout_res {
                Some(v) => v,
                None => {
                    line_idx += 1;
                    y += line_h;
                    continue;
                }
            };

            let row_h = if ui.word_wrap {
                measure_layout_height(&layout, line_h)
            } else {
                line_h
            };

            // Track fence toggle for subsequent lines.
            if do_md {
                let (head, _) = tab.engine.line_text_bounded(line_idx, 32);
                let t = head.trim_start();
                if t.starts_with("```") || t.starts_with("~~~") {
                    in_fence = !in_fence;
                }
            }

            // Draw line number in gutter (aligned to first visual line).
            if ui.line_numbers {
                if let Some(ref fmt) = self.mono_small_fmt {
                    let num_s = format!("{}", line_idx + 1);
                    let wnum = to_wide_str(&num_s);
                    let num_col = if is_caret_line {
                        theme.gutter_active
                    } else {
                        theme.gutter_text
                    };
                    brush.SetColor(&num_col);
                    rt.DrawText(
                        &wnum[..wnum.len().saturating_sub(1)],
                        fmt,
                        &D2D_RECT_F {
                            left: 4.0,
                            top: y,
                            right: metrics.gutter_w - 10.0,
                            bottom: y + line_h,
                        },
                        brush,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }

            // Clip text column area so horizontal scroll doesn't spill into gutter!
            let text_origin_x = metrics.text_x - if ui.word_wrap { 0.0 } else { tab.scroll_x };
            let text_clip = D2D_RECT_F {
                left: if ui.line_numbers { metrics.gutter_w + 1.0 } else { 0.0 },
                top: metrics.editor_top,
                right: metrics.history_x,
                bottom: metrics.editor_bottom,
            };
            rt.PushAxisAlignedClip(&text_clip, D2D1_ANTIALIAS_MODE_ALIASED);

            // Selection highlight on this line.
            if let Some((ss, se)) = sel {
                let line_full_end = tab.engine.line_end_byte(line_idx, true);
                if se > line_start_b && ss < line_full_end {
                    let u16_s = if ss <= line_start_b {
                        0u32
                    } else {
                        tab.engine.byte_to_utf16(ss).saturating_sub(tab.engine.byte_to_utf16(line_start_b)) as u32
                    };
                    let u16_e = if se >= line_end_b {
                        line_u16.len() as u32
                    } else {
                        tab.engine.byte_to_utf16(se).saturating_sub(tab.engine.byte_to_utf16(line_start_b)) as u32
                    };
                    if u16_e > u16_s {
                        self.draw_range_rects(
                            rt,
                            brush,
                            &layout,
                            text_origin_x,
                            y,
                            u16_s,
                            u16_e - u16_s,
                            theme.selection,
                        );
                    }
                    // Highlight a small trailing ribbon when selection extends past newline.
                    if se > line_end_b {
                        let mut mx = 0.0f32;
                        let mut my = 0.0f32;
                        let mut hm = DWRITE_HIT_TEST_METRICS::default();
                        if layout.HitTestTextPosition(line_u16.len() as u32, false, &mut mx, &mut my, &mut hm).is_ok() {
                            self.fill_rect(
                                rt,
                                brush,
                                text_origin_x + mx,
                                y + my,
                                (self.font_size * 0.55).max(7.0),
                                line_h,
                                theme.selection,
                            );
                        }
                    }
                }
            }

            // Find match highlights on this line.
            if show_matches {
                for mi in match_slice.clone() {
                    let m = ui.find.matches[mi];
                    if m.end <= line_start_b || m.start >= line_end_b {
                        continue;
                    }
                    let u16_s = tab.engine.byte_to_utf16(m.start.max(line_start_b))
                        .saturating_sub(tab.engine.byte_to_utf16(line_start_b)) as u32;
                    let u16_e = tab.engine.byte_to_utf16(m.end.min(line_end_b))
                        .saturating_sub(tab.engine.byte_to_utf16(line_start_b)) as u32;
                    if u16_e > u16_s {
                        let col = if ui.find.active_match == Some(mi) {
                            theme.find_active
                        } else {
                            theme.find_match
                        };
                        self.draw_range_rects(rt, brush, &layout, text_origin_x, y, u16_s, u16_e - u16_s, col);
                    }
                }
            }

            // Draw the actual line text (color emojis + ClearType + complex script shaping!).
            brush.SetColor(&theme.text);
            rt.DrawTextLayout(
                pt(text_origin_x, y),
                &layout,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );

            // Subtle ellipsis indicator if a single line exceeded 32 KB.
            if truncated {
                if let Some(ref fmt) = self.ui_small_fmt {
                    let pill = w!("…");
                    brush.SetColor(&theme.warn);
                    rt.DrawText(
                        pill.as_wide(),
                        fmt,
                        &D2D_RECT_F {
                            left: metrics.history_x - 28.0,
                            top: y,
                            right: metrics.history_x - 10.0,
                            bottom: y + line_h,
                        },
                        brush,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }

            // Crisp blinking caret
            if is_caret_line && ui.focused && ui.caret_visible {
                let prefix = tab.engine.slice_bytes(line_start_b, line_start_b + caret_col_b.min(line_end_b - line_start_b));
                let caret_u16 = String::from_utf8_lossy(&prefix).encode_utf16().count() as u32;
                let mut cx = 0.0f32;
                let mut cy = 0.0f32;
                let mut hm = DWRITE_HIT_TEST_METRICS::default();
                if layout.HitTestTextPosition(caret_u16.min(line_u16.len() as u32), false, &mut cx, &mut cy, &mut hm).is_ok() {
                    let px = (text_origin_x + cx).round();
                    self.fill_rect(rt, brush, px, y + cy + 2.0, 1.5, line_h - 4.0, theme.caret);

                    // Subtle inline IME composition preview if user is composing (Hindi/CJK/etc.).
                    if !ui.ime_composition.is_empty() {
                        if let Some(ref fmt) = self.mono_fmt {
                            let wcomp = to_wide_str(&ui.ime_composition);
                            let comp_w = (ui.ime_composition.chars().count() as f32 * self.font_size * 0.72).max(20.0);
                            self.fill_rect(rt, brush, px, y + cy + 1.0, comp_w, line_h - 2.0, theme.accent_soft);
                            brush.SetColor(&theme.text);
                            rt.DrawText(
                                &wcomp[..wcomp.len().saturating_sub(1)],
                                fmt,
                                &D2D_RECT_F { left: px, top: y + cy, right: px + comp_w + 40.0, bottom: y + cy + line_h },
                                brush,
                                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                    }
                }
            }

            rt.PopAxisAlignedClip();

            y += row_h;
            line_idx += 1;
        }

        // Ultra-thin rounded scrollbar
        if metrics.has_scrollbar {
            let bar_w = if ui.hover_scroll || ui.dragging_scroll { 8.0 } else { 4.0 };
            let bx = metrics.history_x - bar_w - 3.0;
            let col = if ui.hover_scroll || ui.dragging_scroll {
                theme.scroll_thumb_hover
            } else {
                theme.scroll_thumb
            };
            self.fill_rounded(
                rt,
                brush,
                bx,
                metrics.scroll_thumb_y,
                bar_w,
                metrics.scroll_thumb_h,
                bar_w * 0.5,
                col,
            );
        }
    }

    fn get_or_build_layout(
        &mut self,
        rt: &ID2D1HwndRenderTarget,
        tab: &TabDoc,
        line_idx: usize,
        wrap_w: f32,
        do_md: bool,
        in_fence: bool,
        line_start_b: usize,
        line_end_b: usize,
    ) -> Option<(IDWriteTextLayout, Vec<u16>, bool)> {
        let key = LayoutKey {
            tab_id_hash: u64::from_str_radix(&slate_core::path_hash_hex(&tab.doc_id), 16).unwrap_or(0)
                ^ (line_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
            revision: tab.revision,
            line_idx,
            wrap_px_bits: wrap_w.round().to_bits(),
            font_bits: self.font_size.to_bits(),
            theme_id: self.theme.kind as u8,
            md_tint: do_md && !in_fence,
        };
        if let Some(hit) = self.layout_cache.get(&key) {
            return Some(hit.clone());
        }
        let fmt = self.mono_fmt.as_ref()?;
        let line_len = line_end_b.saturating_sub(line_start_b);
        let truncated = line_len > MAX_RENDER_LINE_BYTES;
        let (text, _) = if truncated {
            tab.engine.line_text_bounded(line_idx, MAX_RENDER_LINE_BYTES)
        } else {
            let bytes = tab.engine.slice_bytes(line_start_b, line_end_b);
            let s = match String::from_utf8(bytes) {
                Ok(v) => v,
                Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
            };
            (s, false)
        };
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let max_w = if wrap_w > 0.0 { wrap_w } else { 100_000.0 };
        let layout = unsafe {
            self.dwrite
                .CreateTextLayout(&utf16, fmt, max_w, self.line_height())
                .ok()?
        };
        unsafe {
            let _ = layout.SetWordWrapping(if wrap_w > 0.0 {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
        }

        // Apply subtle Markdown drawing effects using fresh D2D brushes per tint.
        if do_md && !utf16.is_empty() {
            let spans = md_spans_for_line(&text, in_fence);
            if !spans.is_empty() {
                let theme = self.theme;
                for sp in spans {
                    let range = DWRITE_TEXT_RANGE {
                        startPosition: sp.utf16_start,
                        length: sp.utf16_len.min((utf16.len() as u32).saturating_sub(sp.utf16_start)),
                    };
                    if range.length == 0 {
                        continue;
                    }
                    let color = match sp.kind {
                        SpanKind::Heading => {
                            unsafe {
                                let _ = layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range);
                            }
                            theme.md_heading
                        }
                        SpanKind::Bold => {
                            unsafe {
                                let _ = layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range);
                            }
                            theme.md_heading
                        }
                        SpanKind::Italic => {
                            unsafe {
                                let _ = layout.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range);
                            }
                            theme.text
                        }
                        SpanKind::Marker => theme.md_marker,
                        SpanKind::Code => theme.md_code,
                        SpanKind::Quote => {
                            unsafe {
                                let _ = layout.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range);
                            }
                            theme.md_quote
                        }
                        SpanKind::Link => theme.md_link,
                        SpanKind::Fence => theme.md_fence,
                    };
                    if let Ok(b) = unsafe { rt.CreateSolidColorBrush(&color, None) } {
                        unsafe {
                            let _ = layout.SetDrawingEffect(&b, range);
                        }
                    }
                }
            }
        }

        self.layout_cache.insert(key, (layout.clone(), utf16.clone(), truncated));
        Some((layout, utf16, truncated))
    }

    unsafe fn draw_range_rects(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        layout: &IDWriteTextLayout,
        origin_x: f32,
        origin_y: f32,
        start_u16: u32,
        len_u16: u32,
        color: D2D1_COLOR_F,
    ) {
        let mut count = 0u32;
        let _ = layout.HitTestTextRange(start_u16, len_u16, origin_x, origin_y, None, &mut count);
        if count == 0 || count > 256 {
            return;
        }
        let mut hits = vec![DWRITE_HIT_TEST_METRICS::default(); count as usize];
        if layout.HitTestTextRange(start_u16, len_u16, origin_x, origin_y, Some(&mut hits), &mut count).is_ok() {
            brush.SetColor(&color);
            for h in &hits[..count as usize] {
                rt.FillRectangle(
                    &D2D_RECT_F {
                        left: h.left,
                        top: h.top,
                        right: h.left + h.width.max(2.0),
                        bottom: h.top + h.height.max(self.line_height()),
                    },
                    brush,
                );
            }
        }
    }

    unsafe fn draw_status_bar(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        width: f32,
        height: f32,
        tab: &TabDoc,
        ui: &UiSnapshot,
        _metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let top = height - STATUSBAR_H;
        self.fill_rect(rt, brush, 0.0, top, width, STATUSBAR_H, theme.status_bg);
        self.fill_rect(rt, brush, 0.0, top, width, 1.0, theme.border);

        let Some(ref fmt) = self.ui_small_fmt else { return };
        let (ln, col) = tab.human_line_col();
        let mut left_parts = format!("Ln {ln}, Col {col}");
        if let Some((ss, se)) = tab.selection_range() {
            left_parts.push_str(&format!("  ·  {} sel", se - ss));
        }
        if tab.read_only {
            left_parts.push_str("  ·  RO");
        }
        if !tab.engine.is_fully_indexed() {
            left_parts.push_str("  ·  indexing…");
        }
        if tab.used_mmap {
            left_parts.push_str("  ·  mmap");
        }
        self.draw_ui_text(rt, brush, fmt, &left_parts, 14.0, top, 360.0, height, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

        // Compact right-side facts + icon toggles
        let lines = tab.engine.line_count();
        let bytes = tab.engine.total_bytes_including_tail() as u64;
        let zoom_pct = ((ui.font_size / 14.0) * 100.0).round() as i32;

        // Right-aligned clickable segments: Help (?) | Theme | History | Wrap | Zoom | EOL | Encoding | Size | Lines
        let mut rx = width - 10.0;
        let items: [(StatusAction, String, f32, bool); 6] = [
            (StatusAction::Help, "?".to_owned(), 24.0, false),
            (StatusAction::Theme, theme.kind.label().to_owned(), 58.0, false),
            (StatusAction::History, "History".to_owned(), 52.0, ui.history_open),
            (StatusAction::Wrap, "Wrap".to_owned(), 42.0, ui.word_wrap),
            (StatusAction::Zoom, format!("{zoom_pct}%"), 42.0, false),
            (StatusAction::Eol, tab.line_ending.label().to_owned(), 40.0, false),
        ];
        for (act, label, w, active) in items {
            let x0 = rx - w;
            let hovered = ui.hover_status == Some(act);
            if active || hovered {
                self.fill_rounded(
                    rt,
                    brush,
                    x0 + 2.0,
                    top + 3.0,
                    w - 4.0,
                    STATUSBAR_H - 6.0,
                    4.0,
                    if active { theme.accent_soft } else { theme.overlay_hover },
                );
            }
            let col_t = if active {
                theme.accent
            } else if hovered {
                theme.text
            } else {
                theme.text_muted
            };
            self.draw_ui_text(rt, brush, fmt, &label, x0, top, rx, height, col_t, DWRITE_TEXT_ALIGNMENT_CENTER);
            rx = x0;
        }

        let enc = if tab.has_bom { "UTF-8 BOM" } else { "UTF-8" };
        let stats = format!("{lines} ln  ·  {}  ·  {enc}", format_bytes(bytes));
        self.draw_ui_text(rt, brush, fmt, &stats, (rx - 220.0).max(200.0), top, rx - 10.0, height, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);
    }

    unsafe fn draw_history_drawer(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        tab: &TabDoc,
        ui: &UiSnapshot,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let x0 = metrics.history_x;
        let w = metrics.history_w;
        self.fill_rect(rt, brush, x0, metrics.editor_top, w, metrics.editor_h, theme.status_bg);
        self.fill_rect(rt, brush, x0, metrics.editor_top, 1.0, metrics.editor_h, theme.border);

        if let Some(ref fmt) = self.ui_bold_fmt {
            self.draw_ui_text(
                rt,
                brush,
                fmt,
                "History",
                x0 + 14.0,
                metrics.editor_top + 6.0,
                x0 + w - 12.0,
                metrics.editor_top + 30.0,
                theme.text,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
        }

        let entries = tab.history.outline();
        let row_h = 28.0;
        let list_top = metrics.editor_top + 34.0;
        let clip = D2D_RECT_F {
            left: x0 + 1.0,
            top: list_top,
            right: x0 + w,
            bottom: metrics.editor_bottom,
        };
        rt.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
        if let Some(ref fmt) = self.ui_small_fmt {
            for (idx, e) in entries.iter().enumerate() {
                let ry = list_top + idx as f32 * row_h - ui.history_scroll;
                if ry + row_h < list_top || ry > metrics.editor_bottom {
                    continue;
                }
                let hovered = ui.history_hover == Some(e.id);
                if e.is_current || hovered {
                    self.fill_rounded(
                        rt,
                        brush,
                        x0 + 6.0,
                        ry + 2.0,
                        w - 12.0,
                        row_h - 4.0,
                        5.0,
                        if e.is_current { theme.accent_soft } else { theme.overlay_hover },
                    );
                }
                let indent = (e.depth.min(6) as f32) * 10.0;
                let dot_x = x0 + 16.0 + indent;
                let dot_y = ry + row_h * 0.5;
                if e.depth > 0 {
                    brush.SetColor(&theme.border);
                    rt.DrawLine(
                        pt(dot_x - 8.0, dot_y),
                        pt(dot_x, dot_y),
                        brush,
                        1.0,
                        None,
                    );
                }
                brush.SetColor(if e.is_current {
                    &theme.accent
                } else if e.saved {
                    &theme.md_code
                } else {
                    &theme.text_muted
                });
                rt.FillEllipse(
                    &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                        point: pt(dot_x, dot_y),
                        radiusX: if e.is_current { 3.5 } else { 2.5 },
                        radiusY: if e.is_current { 3.5 } else { 2.5 },
                    },
                    brush,
                );
                let title = if e.saved {
                    format!("{} *", e.label)
                } else {
                    e.label.clone()
                };
                self.draw_ui_text(
                    rt,
                    brush,
                    fmt,
                    &title,
                    dot_x + 10.0,
                    ry,
                    x0 + w - 58.0,
                    ry + row_h,
                    if e.is_current { theme.text } else { theme.text_muted },
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                self.draw_ui_text(
                    rt,
                    brush,
                    fmt,
                    &format_bytes(e.bytes as u64),
                    x0 + w - 62.0,
                    ry,
                    x0 + w - 12.0,
                    ry + row_h,
                    theme.gutter_text,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                );
            }
        }
        rt.PopAxisAlignedClip();
    }

    unsafe fn draw_find_pill(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        ui: &UiSnapshot,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let [x, y, w, h] = metrics.find_rect;
        // Soft drop shadow
        self.fill_rounded(
            rt,
            brush,
            x + 1.0,
            y + 4.0,
            w,
            h,
            8.0,
            D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.28 },
        );
        self.fill_rounded(rt, brush, x, y, w, h, 8.0, theme.overlay_bg);
        self.stroke_rounded(rt, brush, x, y, w, h, 8.0, theme.overlay_border, 1.0);

        let Some(ref fmt) = self.ui_fmt else { return };
        let Some(ref sfmt) = self.ui_small_fmt else { return };

        // Query input box
        let q_w = w - 148.0;
        let q_x = x + 8.0;
        let q_y = y + 8.0;
        self.fill_rounded(rt, brush, q_x, q_y, q_w, 28.0, 5.0, theme.input_bg);
        self.stroke_rounded(
            rt,
            brush,
            q_x,
            q_y,
            q_w,
            28.0,
            5.0,
            if !ui.find.focus_replace { theme.accent } else { theme.border },
            1.0,
        );
        let q_disp = if ui.find.query.is_empty() { "Find" } else { &ui.find.query };
        let q_col = if ui.find.query.is_empty() { theme.text_muted } else { theme.text };
        self.draw_ui_text(rt, brush, fmt, q_disp, q_x + 8.0, q_y, q_x + q_w - 50.0, q_y + 28.0, q_col, DWRITE_TEXT_ALIGNMENT_LEADING);

        // Live match count inside right edge of input
        let count_s = if let Some(ref _e) = ui.find.error {
            "err".to_owned()
        } else if ui.find.query.is_empty() {
            String::new()
        } else if ui.find.matches.is_empty() {
            "0".to_owned()
        } else {
            let cur = ui.find.active_match.map(|i| i + 1).unwrap_or(0);
            format!("{cur}/{}", ui.find.matches.len())
        };
        if !count_s.is_empty() {
            let cc = if ui.find.error.is_some() { theme.warn } else { theme.text_muted };
            self.draw_ui_text(rt, brush, sfmt, &count_s, q_x + q_w - 52.0, q_y, q_x + q_w - 6.0, q_y + 28.0, cc, DWRITE_TEXT_ALIGNMENT_TRAILING);
        }

        // Toggle & nav pills: Aa, .*, ↑, ↓, ×
        let mut bx = q_x + q_w + 6.0;
        let btns = [
            ("Aa", 26.0, ui.find.case_sensitive),
            (".*", 26.0, ui.find.regex),
            ("↑", 24.0, false),
            ("↓", 24.0, false),
            ("×", 24.0, false),
        ];
        for (lbl, bw, active) in btns {
            if active {
                self.fill_rounded(rt, brush, bx, q_y + 2.0, bw, 24.0, 4.0, theme.accent_soft);
            }
            self.draw_ui_text(
                rt,
                brush,
                sfmt,
                lbl,
                bx,
                q_y,
                bx + bw,
                q_y + 28.0,
                if active { theme.accent } else { theme.text_muted },
                DWRITE_TEXT_ALIGNMENT_CENTER,
            );
            bx += bw + 2.0;
        }

        if ui.overlay == OverlayKind::Replace {
            let r_y = y + 46.0;
            self.fill_rounded(rt, brush, q_x, r_y, q_w, 28.0, 5.0, theme.input_bg);
            self.stroke_rounded(
                rt,
                brush,
                q_x,
                r_y,
                q_w,
                28.0,
                5.0,
                if ui.find.focus_replace { theme.accent } else { theme.border },
                1.0,
            );
            let r_disp = if ui.find.replace.is_empty() { "Replace" } else { &ui.find.replace };
            let r_col = if ui.find.replace.is_empty() { theme.text_muted } else { theme.text };
            self.draw_ui_text(rt, brush, fmt, r_disp, q_x + 8.0, r_y, q_x + q_w - 6.0, r_y + 28.0, r_col, DWRITE_TEXT_ALIGNMENT_LEADING);

            let one_x = q_x + q_w + 6.0;
            self.fill_rounded(rt, brush, one_x, r_y + 2.0, 62.0, 24.0, 4.0, theme.overlay_hover);
            self.draw_ui_text(rt, brush, sfmt, "Replace", one_x, r_y, one_x + 62.0, r_y + 28.0, theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);

            let all_x = one_x + 68.0;
            self.fill_rounded(rt, brush, all_x, r_y + 2.0, 60.0, 24.0, 4.0, theme.accent_soft);
            self.draw_ui_text(rt, brush, sfmt, "All", all_x, r_y, all_x + 60.0, r_y + 28.0, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }

    unsafe fn draw_goto_pill(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        width: f32,
        ui: &UiSnapshot,
    ) {
        let theme = self.theme;
        let w = 220.0;
        let h = 44.0;
        let x = (width - w) * 0.5;
        let y = TITLEBAR_H + 14.0;
        self.fill_rounded(rt, brush, x + 1.0, y + 4.0, w, h, 8.0, D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.28 });
        self.fill_rounded(rt, brush, x, y, w, h, 8.0, theme.overlay_bg);
        self.stroke_rounded(rt, brush, x, y, w, h, 8.0, theme.overlay_border, 1.0);
        self.fill_rounded(rt, brush, x + 8.0, y + 8.0, w - 16.0, 28.0, 5.0, theme.input_bg);
        self.stroke_rounded(rt, brush, x + 8.0, y + 8.0, w - 16.0, 28.0, 5.0, theme.accent, 1.0);
        if let Some(ref fmt) = self.ui_fmt {
            let txt = if ui.overlay_input.is_empty() { "Line number" } else { &ui.overlay_input };
            let col = if ui.overlay_input.is_empty() { theme.text_muted } else { theme.text };
            self.draw_ui_text(rt, brush, fmt, txt, x + 16.0, y + 8.0, x + w - 16.0, y + 36.0, col, DWRITE_TEXT_ALIGNMENT_LEADING);
        }
    }

    unsafe fn draw_palette(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        width: f32,
        _height: f32,
        ui: &UiSnapshot,
    ) {
        let theme = self.theme;
        let items = filter_palette(&ui.overlay_input);
        let visible = items.len().min(8);
        let w = 440.0f32.min(width - 40.0);
        let row_h = 30.0;
        let h = 48.0 + visible as f32 * row_h + 6.0;
        let x = (width - w) * 0.5;
        let y = TITLEBAR_H + 22.0;

        self.fill_rounded(rt, brush, x + 2.0, y + 8.0, w, h, 10.0, D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.36 });
        self.fill_rounded(rt, brush, x, y, w, h, 10.0, theme.overlay_bg);
        self.stroke_rounded(rt, brush, x, y, w, h, 10.0, theme.overlay_border, 1.0);

        self.fill_rounded(rt, brush, x + 10.0, y + 10.0, w - 20.0, 30.0, 6.0, theme.input_bg);
        self.stroke_rounded(rt, brush, x + 10.0, y + 10.0, w - 20.0, 30.0, 6.0, theme.accent, 1.0);

        if let Some(ref fmt) = self.ui_fmt {
            let txt = if ui.overlay_input.is_empty() { "Command…" } else { &ui.overlay_input };
            let col = if ui.overlay_input.is_empty() { theme.text_muted } else { theme.text };
            self.draw_ui_text(rt, brush, fmt, txt, x + 20.0, y + 10.0, x + w - 20.0, y + 40.0, col, DWRITE_TEXT_ALIGNMENT_LEADING);
        }

        let start = if ui.palette_selected >= visible && visible > 0 {
            ui.palette_selected + 1 - visible
        } else {
            0
        };
        if let (Some(fmt), Some(sfmt)) = (&self.ui_fmt, &self.ui_small_fmt) {
            for (slot, item) in items.iter().skip(start).take(visible).enumerate() {
                let real_idx = start + slot;
                let ry = y + 48.0 + slot as f32 * row_h;
                if real_idx == ui.palette_selected {
                    self.fill_rounded(rt, brush, x + 8.0, ry + 1.0, w - 16.0, row_h - 2.0, 5.0, theme.accent_soft);
                }
                self.draw_ui_text(
                    rt,
                    brush,
                    fmt,
                    item.label,
                    x + 20.0,
                    ry,
                    x + w - 120.0,
                    ry + row_h,
                    if real_idx == ui.palette_selected { theme.text } else { theme.text_muted },
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                if !item.shortcut.is_empty() {
                    self.draw_ui_text(rt, brush, sfmt, item.shortcut, x + w - 120.0, ry, x + w - 18.0, ry + row_h, theme.gutter_active, DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
            }
        }
    }

    unsafe fn draw_shortcuts_card(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        width: f32,
        height: f32,
    ) {
        let theme = self.theme;
        let rows: [(&str, &str); 14] = [
            ("Ctrl+N / W", "New / Close tab"),
            ("Ctrl+O / S", "Open / Save"),
            ("Ctrl+F / H", "Find / Replace"),
            ("Ctrl+G", "Go to line"),
            ("Ctrl+P", "Command palette"),
            ("Ctrl+Alt+H", "History tree"),
            ("Ctrl+Z / Y", "Undo / Redo"),
            ("Ctrl+D", "Duplicate line"),
            ("Alt+↑ / ↓", "Move line"),
            ("Alt+Z", "Word wrap"),
            ("Ctrl+Alt+L", "Line numbers"),
            ("Ctrl+Shift+T", "Next theme"),
            ("Ctrl+= / - / 0", "Zoom"),
            ("slate live", "CLI / AI IPC"),
        ];
        let w = 470.0f32.min(width - 40.0);
        let h = 236.0;
        let x = (width - w) * 0.5;
        let y = (height - h) * 0.5;
        self.fill_rounded(rt, brush, x + 2.0, y + 8.0, w, h, 10.0, D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.40 });
        self.fill_rounded(rt, brush, x, y, w, h, 10.0, theme.overlay_bg);
        self.stroke_rounded(rt, brush, x, y, w, h, 10.0, theme.overlay_border, 1.0);

        if let (Some(bfmt), Some(sfmt)) = (&self.ui_bold_fmt, &self.ui_small_fmt) {
            self.draw_ui_text(rt, brush, bfmt, "Shortcuts", x + 18.0, y + 10.0, x + w - 18.0, y + 34.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
            let col_w = (w - 36.0) * 0.5;
            for (i, (key, desc)) in rows.iter().enumerate() {
                let col = (i / 7) as f32;
                let row = (i % 7) as f32;
                let rx = x + 18.0 + col * (col_w + 8.0);
                let ry = y + 40.0 + row * 26.0;
                self.draw_ui_text(rt, brush, sfmt, key, rx, ry, rx + 98.0, ry + 24.0, theme.accent, DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_ui_text(rt, brush, sfmt, desc, rx + 98.0, ry, rx + col_w, ry + 24.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
            }
        }
    }

    unsafe fn draw_conflict_chip(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let w = 236.0;
        let h = 30.0;
        let x = metrics.history_x - w - 18.0;
        let y = metrics.editor_bottom - h - 12.0;
        self.fill_rounded(rt, brush, x, y, w, h, 6.0, theme.overlay_bg);
        self.stroke_rounded(rt, brush, x, y, w, h, 6.0, theme.warn, 1.0);
        if let Some(ref fmt) = self.ui_small_fmt {
            self.draw_ui_text(rt, brush, fmt, "Changed on disk", x + 10.0, y, x + 120.0, y + h, theme.warn, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.fill_rounded(rt, brush, x + 124.0, y + 5.0, 52.0, 20.0, 4.0, theme.accent_soft);
            self.draw_ui_text(rt, brush, fmt, "Reload", x + 124.0, y, x + 176.0, y + h, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
            self.fill_rounded(rt, brush, x + 182.0, y + 5.0, 46.0, 20.0, 4.0, theme.overlay_hover);
            self.draw_ui_text(rt, brush, fmt, "Keep", x + 182.0, y, x + 228.0, y + h, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }

    unsafe fn draw_toast(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        width: f32,
        height: f32,
        msg: &str,
        alpha: f32,
    ) {
        let theme = self.theme;
        let a = alpha.clamp(0.0, 1.0);
        let w = (msg.len() as f32 * 7.8 + 28.0).clamp(82.0, 320.0);
        let h = 28.0;
        let x = (width - w) * 0.5;
        let y = height - STATUSBAR_H - h - 14.0;
        self.fill_rounded(rt, brush, x, y, w, h, 14.0, D2D1_COLOR_F { a: theme.overlay_bg.a * a, ..theme.overlay_bg });
        self.stroke_rounded(rt, brush, x, y, w, h, 14.0, D2D1_COLOR_F { a: a, ..theme.overlay_border }, 1.0);
        if let Some(ref fmt) = self.ui_small_fmt {
            self.draw_ui_text(rt, brush, fmt, msg, x, y, x + w, y + h, D2D1_COLOR_F { a, ..theme.text }, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }

    /// Maps a point in DIPs to a document byte offset inside the editor canvas.
    pub fn hit_test_editor_dip(&mut self, x: f32, y: f32, tab: &TabDoc, ui: &UiSnapshot) -> usize {
        let metrics = self.last_metrics;
        let line_h = metrics.line_h;
        let total_lines = tab.engine.line_count().max(1);
        let first_line = (tab.scroll_line.floor().max(0.0) as usize).min(total_lines - 1);
        let sub_offset = (tab.scroll_line.fract() as f32) * line_h;

        let local_y = y - (metrics.text_top - sub_offset);
        let mut line_y = metrics.text_top - sub_offset;
        let mut line_idx = if local_y < 0.0 {
            first_line
        } else if !ui.word_wrap {
            let idx = (first_line + (local_y / line_h).floor() as usize).min(total_lines - 1);
            line_y += (idx - first_line) as f32 * line_h;
            idx
        } else {
            // Walk visible wrapped lines to find the clicked line and its exact y origin.
            let mut cur_y = metrics.text_top - sub_offset;
            let mut idx = first_line;
            while idx + 1 < total_lines {
                let ls = tab.engine.line_start_byte(idx);
                let le = tab.engine.line_end_byte(idx, false);
                let row_h = if let Some(rt) = self.rt.clone() {
                    if let Some((layout, _, _)) = self.get_or_build_layout(&rt, tab, idx, metrics.text_area_w, false, false, ls, le) {
                        measure_layout_height(&layout, line_h)
                    } else {
                        line_h
                    }
                } else {
                    line_h
                };
                if y < cur_y + row_h {
                    break;
                }
                cur_y += row_h;
                idx += 1;
            }
            line_y = cur_y;
            idx
        };
        line_idx = line_idx.min(total_lines - 1);

        let ls = tab.engine.line_start_byte(line_idx);
        let le = tab.engine.line_end_byte(line_idx, false);
        let text_origin_x = metrics.text_x - if ui.word_wrap { 0.0 } else { tab.scroll_x };
        let rel_x = (x - text_origin_x).max(0.0);
        let rel_y = if ui.word_wrap {
            (y - line_y).max(0.0)
        } else {
            line_h * 0.5
        };

        if let Some(rt) = self.rt.clone() {
            if let Some((layout, utf16, _)) = self.get_or_build_layout(&rt, tab, line_idx, if ui.word_wrap { metrics.text_area_w } else { 0.0 }, false, false, ls, le) {
                let mut trailing = windows::core::BOOL(0);
                let mut inside = windows::core::BOOL(0);
                let mut hm = DWRITE_HIT_TEST_METRICS::default();
                if unsafe { layout.HitTestPoint(rel_x, rel_y, &mut trailing, &mut inside, &mut hm) }.is_ok() {
                    let u16_pos = (hm.textPosition + if trailing.as_bool() { hm.length } else { 0 }).min(utf16.len() as u32);
                    return tab.engine.line_utf16_to_byte(line_idx, u16_pos as usize);
                }
            }
        }
        ls
    }

    /// Returns visual `(x, y)` in text-layout space for a byte position on its line.
    pub fn caret_visual_x(&mut self, tab: &TabDoc, byte_pos: usize, ui: &UiSnapshot) -> f32 {
        let (line_idx, col_b) = tab.engine.byte_to_line_col(byte_pos);
        let ls = tab.engine.line_start_byte(line_idx);
        let le = tab.engine.line_end_byte(line_idx, false);
        let prefix = tab.engine.slice_bytes(ls, ls + col_b.min(le - ls));
        let u16_pos = String::from_utf8_lossy(&prefix).encode_utf16().count() as u32;
        if let Some(rt) = self.rt.clone() {
            if let Some((layout, utf16, _)) = self.get_or_build_layout(
                &rt,
                tab,
                line_idx,
                if ui.word_wrap { self.last_metrics.text_area_w } else { 0.0 },
                false,
                false,
                ls,
                le,
            ) {
                let mut cx = 0.0f32;
                let mut cy = 0.0f32;
                let mut hm = DWRITE_HIT_TEST_METRICS::default();
                if unsafe { layout.HitTestTextPosition(u16_pos.min(utf16.len() as u32), false, &mut cx, &mut cy, &mut hm) }.is_ok() {
                    return cx;
                }
            }
        }
        col_b as f32 * self.font_size * 0.6
    }

    pub fn hit_test_chrome(&self, x: f32, y: f32, width: f32, height: f32, tabs: &[TabDoc], ui: &UiSnapshot) -> HitRegion {
        let m = self.last_metrics;

        // Floating overlays take priority.
        if ui.overlay == OverlayKind::Find || ui.overlay == OverlayKind::Replace {
            let [fx, fy, fw, fh] = m.find_rect;
            if x >= fx && x <= fx + fw && y >= fy && y <= fy + fh {
                let q_w = fw - 148.0;
                let q_x = fx + 8.0;
                let q_y = fy + 8.0;
                if y >= q_y && y <= q_y + 28.0 {
                    if x >= q_x && x <= q_x + q_w {
                        return HitRegion::FindQueryInput;
                    }
                    let mut bx = q_x + q_w + 6.0;
                    let map = [
                        (26.0, HitRegion::FindCase),
                        (26.0, HitRegion::FindRegex),
                        (24.0, HitRegion::FindPrev),
                        (24.0, HitRegion::FindNext),
                        (24.0, HitRegion::FindClose),
                    ];
                    for (bw, reg) in map {
                        if x >= bx && x <= bx + bw {
                            return reg;
                        }
                        bx += bw + 2.0;
                    }
                }
                if ui.overlay == OverlayKind::Replace && y >= fy + 46.0 && y <= fy + 74.0 {
                    if x >= q_x && x <= q_x + q_w {
                        return HitRegion::FindReplaceInput;
                    }
                    let one_x = q_x + q_w + 6.0;
                    if x >= one_x && x <= one_x + 62.0 {
                        return HitRegion::FindReplaceOne;
                    }
                    let all_x = one_x + 68.0;
                    if x >= all_x && x <= all_x + 60.0 {
                        return HitRegion::FindReplaceAll;
                    }
                }
                return HitRegion::OverlayBody;
            }
        } else if ui.overlay == OverlayKind::Palette {
            let items = filter_palette(&ui.overlay_input);
            let visible = items.len().min(8);
            let pw = 440.0f32.min(width - 40.0);
            let ph = 48.0 + visible as f32 * 30.0 + 6.0;
            let px = (width - pw) * 0.5;
            let py = TITLEBAR_H + 22.0;
            if x >= px && x <= px + pw && y >= py && y <= py + ph {
                if y >= py + 48.0 {
                    let slot = ((y - (py + 48.0)) / 30.0) as usize;
                    let start = if ui.palette_selected >= visible && visible > 0 {
                        ui.palette_selected + 1 - visible
                    } else {
                        0
                    };
                    if slot < visible {
                        return HitRegion::PaletteRow(start + slot);
                    }
                }
                return HitRegion::OverlayBody;
            }
        }

        // Titlebar caption buttons & tabs
        if y < TITLEBAR_H {
            if x >= width - CAPTION_BTN_W {
                return HitRegion::Caption(CaptionBtn::Close);
            }
            if x >= width - CAPTION_BTN_W * 2.0 {
                return HitRegion::Caption(CaptionBtn::Maximize);
            }
            if x >= width - CAPTION_BTN_W * 3.0 {
                return HitRegion::Caption(CaptionBtn::Minimize);
            }
            let mut tx = 8.0;
            for i in 0..m.tab_count_drawn {
                let tw = m.tab_widths[i];
                if x >= tx && x <= tx + tw && y >= 5.0 {
                    let cx = tx + tw - 15.0;
                    if (x - cx).abs() <= 10.0 && (y - 21.0).abs() <= 10.0 {
                        return HitRegion::TabClose(i);
                    }
                    return HitRegion::Tab(i);
                }
                tx += tw + 2.0;
            }
            if x >= m.new_tab_x && x <= m.new_tab_x + 28.0 && y >= 6.0 && y <= 30.0 {
                return HitRegion::NewTab;
            }
            return HitRegion::DragBar;
        }

        // Status bar
        if y >= height - STATUSBAR_H {
            if x <= 140.0 {
                return HitRegion::Status(StatusAction::LineCol);
            }
            let mut rx = width - 10.0;
            let items = [
                (StatusAction::Help, 24.0),
                (StatusAction::Theme, 58.0),
                (StatusAction::History, 52.0),
                (StatusAction::Wrap, 42.0),
                (StatusAction::Zoom, 42.0),
                (StatusAction::Eol, 40.0),
            ];
            for (act, w) in items {
                let x0 = rx - w;
                if x >= x0 && x <= rx {
                    return HitRegion::Status(act);
                }
                rx = x0;
            }
            return HitRegion::None;
        }

        // Disk conflict chip
        let active = &tabs[ui.active_tab.min(tabs.len().saturating_sub(1))];
        if active.disk_conflict {
            let cw = 236.0;
            let ch = 30.0;
            let cx = m.history_x - cw - 18.0;
            let cy = m.editor_bottom - ch - 12.0;
            if x >= cx && x <= cx + cw && y >= cy && y <= cy + ch {
                if x >= cx + 124.0 && x <= cx + 176.0 {
                    return HitRegion::ConflictReload;
                }
                if x >= cx + 182.0 && x <= cx + 228.0 {
                    return HitRegion::ConflictKeep;
                }
                return HitRegion::OverlayBody;
            }
        }

        // History drawer
        if ui.history_open && x >= m.history_x {
            let list_top = m.editor_top + 34.0;
            if y >= list_top {
                let idx = ((y - list_top + ui.history_scroll) / 28.0).floor() as usize;
                let entries = active.history.outline();
                if let Some(e) = entries.get(idx) {
                    return HitRegion::HistoryNode(e.id);
                }
            }
            return HitRegion::OverlayBody;
        }

        // Scrollbar
        if m.has_scrollbar && x >= m.scrollbar_x && x <= m.history_x {
            return HitRegion::Scrollbar;
        }

        if ui.line_numbers && x <= m.gutter_w {
            return HitRegion::Gutter;
        }

        HitRegion::Editor
    }

    unsafe fn fill_rect(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: D2D1_COLOR_F,
    ) {
        brush.SetColor(&color);
        rt.FillRectangle(
            &D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
            brush,
        );
    }

    unsafe fn fill_rounded(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        color: D2D1_COLOR_F,
    ) {
        brush.SetColor(&color);
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
                radiusX: r,
                radiusY: r,
            },
            brush,
        );
    }

    unsafe fn stroke_rounded(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        color: D2D1_COLOR_F,
        stroke: f32,
    ) {
        brush.SetColor(&color);
        rt.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: x + 0.5, top: y + 0.5, right: x + w - 0.5, bottom: y + h - 0.5 },
                radiusX: r,
                radiusY: r,
            },
            brush,
            stroke,
            None,
        );
    }

    unsafe fn draw_x_icon(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        cx: f32,
        cy: f32,
        r: f32,
        color: D2D1_COLOR_F,
        stroke: f32,
    ) {
        rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        brush.SetColor(&color);
        rt.DrawLine(pt(cx - r, cy - r), pt(cx + r, cy + r), brush, stroke, None);
        rt.DrawLine(pt(cx + r, cy - r), pt(cx - r, cy + r), brush, stroke, None);
        rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
    }

    unsafe fn draw_ui_text(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        fmt: &IDWriteTextFormat,
        text: &str,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        color: D2D1_COLOR_F,
        align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
    ) {
        if right <= left {
            return;
        }
        let w = to_wide_str(text);
        let _ = fmt.SetTextAlignment(align);
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        brush.SetColor(&color);
        rt.DrawText(
            &w[..w.len().saturating_sub(1)],
            fmt,
            &D2D_RECT_F { left, top, right, bottom },
            brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

fn chrome_bg_opaque_of(theme: Theme) -> D2D1_COLOR_F {
    theme.chrome_bg_opaque
}

fn measure_layout_height(layout: &IDWriteTextLayout, min_h: f32) -> f32 {
    let mut line_count = 0u32;
    let _ = unsafe { layout.GetLineMetrics(None, &mut line_count) };
    if line_count <= 1 {
        return min_h;
    }
    let mut metrics = vec![DWRITE_LINE_METRICS::default(); line_count as usize];
    if unsafe { layout.GetLineMetrics(Some(&mut metrics), &mut line_count) }.is_ok() {
        let total: f32 = metrics[..line_count as usize].iter().map(|m| m.height).sum();
        total.max(min_h)
    } else {
        min_h
    }
}

fn create_ui_fmt(
    dwrite: &IDWriteFactory,
    family_w: &[u16],
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
) -> Option<IDWriteTextFormat> {
    unsafe {
        dwrite
            .CreateTextFormat(
                PCWSTR(family_w.as_ptr()),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )
            .ok()
            .map(|f| {
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = f.SetTrimming(
                    &windows::Win32::Graphics::DirectWrite::DWRITE_TRIMMING {
                        granularity: windows::Win32::Graphics::DirectWrite::DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    },
                    None,
                );
                f
            })
    }
}

fn pick_installed_font(dwrite: &IDWriteFactory, candidates: &[&str]) -> String {
    let mut coll = None;
    if unsafe { dwrite.GetSystemFontCollection(&mut coll, false) }.is_ok() {
        if let Some(c) = coll {
            for &name in candidates {
                let w = to_wide_str(name);
                let mut idx = 0u32;
                let mut exists = windows::core::BOOL(0);
                if unsafe { c.FindFamilyName(PCWSTR(w.as_ptr()), &mut idx, &mut exists) }.is_ok()
                    && exists.as_bool()
                {
                    return name.to_owned();
                }
            }
        }
    }
    candidates.last().copied().unwrap_or("Consolas").to_owned()
}

fn to_wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
