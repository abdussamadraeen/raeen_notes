use std::collections::HashMap;
use std::mem::ManuallyDrop;

use slate_core::{
    detect_fold_region, diff_engines, frontmatter_body_start_line, parse_media_embed, DiffKind,
    SpanKind,
};
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory, ID2D1Factory1,
    ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_DASH, D2D1_DASH_STYLE_SOLID,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_LINE_JOIN_ROUND, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_10_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_HIT_TEST_METRICS, DWRITE_LINE_METRICS,
    DWRITE_LINE_SPACING_METHOD_UNIFORM, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_RANGE,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows_numerics::Vector2;

use crate::editor_state::{
    filter_palette, format_bytes, is_line_in_fence, md_spans_for_line, CaptionBtn, HitRegion,
    LayoutMetrics, OverlayKind, PaneRect, SplitMode, StatusAction, TabDoc, UiSnapshot, VaultView,
};
use crate::icons::{draw_icon, IconKind};
use crate::studio_views::PROP_BAR_H;
use crate::theme::{get_theme, hex, Theme, ThemeKind};
use crate::vault_painter::{vault_total_w, VAULT_TOGGLE_W};

pub const MAX_RENDER_LINE_BYTES: usize = 32 * 1024;
const CAPTION_BTN_W: f32 = 46.0;
const NEW_TAB_W: f32 = 28.0;
const NEW_GHOST_W: f32 = 28.0;
const NAV_ARROW_W: f32 = 22.0;
const TITLEBAR_H: f32 = 40.0;
const STATUSBAR_H: f32 = 26.0;
const HISTORY_W: f32 = 264.0;

#[inline]
pub(crate) const fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct LayoutKey {
    tab_id_hash: u64,
    revision: u64,
    line_idx: usize,
    wrap_px_bits: u32,
    font_bits: u32,
    theme_id: u8,
    md_tint: bool,
    hide_markers: bool,
    editorial_kind: u8,
    hide_u16: u32,
    task_done: u8,
}

#[derive(Clone, Copy, Default)]
struct EditorialLineInfo {
    x_shift: f32,
    marker_x: f32,
    hide_u16: u32,
    task_done: Option<bool>,
    is_bullet: bool,
    quote_kind: u8, // 0 = none, 1 = quote, 2 = note/tip callout, 3 = warn/caution callout
}

fn editorial_line_info(raw: &str, editorial: bool, in_fence: bool, is_caret_line: bool) -> EditorialLineInfo {
    if !editorial || in_fence || is_caret_line {
        return EditorialLineInfo::default();
    }
    let leading = raw.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
    let after = &raw[leading..];
    let extra_indent = (leading / 2).min(4) as f32 * 14.0;
    let lead_u16 = raw[..leading].encode_utf16().count() as u32;

    if let Some(rest) = after
        .strip_prefix("- [ ] ")
        .or_else(|| after.strip_prefix("* [ ] "))
    {
        let prefix_len = after.len() - rest.len();
        return EditorialLineInfo {
            x_shift: extra_indent + 26.0,
            marker_x: extra_indent,
            hide_u16: lead_u16 + after[..prefix_len].encode_utf16().count() as u32,
            task_done: Some(false),
            ..Default::default()
        };
    }
    if let Some(rest) = after
        .strip_prefix("- [x] ")
        .or_else(|| after.strip_prefix("- [X] "))
        .or_else(|| after.strip_prefix("* [x] "))
        .or_else(|| after.strip_prefix("* [X] "))
    {
        let prefix_len = after.len() - rest.len();
        return EditorialLineInfo {
            x_shift: extra_indent + 26.0,
            marker_x: extra_indent,
            hide_u16: lead_u16 + after[..prefix_len].encode_utf16().count() as u32,
            task_done: Some(true),
            ..Default::default()
        };
    }
    if let Some(rest) = after.strip_prefix("- ").or_else(|| after.strip_prefix("* ")) {
        let prefix_len = after.len() - rest.len();
        return EditorialLineInfo {
            x_shift: extra_indent + 18.0,
            marker_x: extra_indent,
            hide_u16: lead_u16 + after[..prefix_len].encode_utf16().count() as u32,
            is_bullet: true,
            ..Default::default()
        };
    }
    if let Some(after_q) = after.strip_prefix("> ") {
        for (tag, qk) in [
            ("[!WARNING] ", 3u8),
            ("[!CAUTION] ", 3u8),
            ("[!NOTE] ", 2u8),
            ("[!TIP] ", 2u8),
        ] {
            if let Some(rest) = after_q.strip_prefix(tag) {
                let prefix_len = after.len() - rest.len();
                return EditorialLineInfo {
                    x_shift: 28.0,
                    marker_x: 0.0,
                    hide_u16: lead_u16 + after[..prefix_len].encode_utf16().count() as u32,
                    quote_kind: qk,
                    ..Default::default()
                };
            }
        }
        let prefix_len = after.len() - after_q.len();
        return EditorialLineInfo {
            x_shift: 16.0,
            marker_x: 0.0,
            hide_u16: lead_u16 + after[..prefix_len].encode_utf16().count() as u32,
            quote_kind: 1,
            ..Default::default()
        };
    }
    EditorialLineInfo::default()
}

struct GpuPipeline {
    _d3d: ID3D11Device,
    _d2d_device: ID2D1Device,
    dc: ID2D1DeviceContext,
    swap_chain: IDXGISwapChain1,
    dcomp: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    target_bmp: Option<ID2D1Bitmap1>,
    brush: ID2D1SolidColorBrush,
    dashed_stroke: Option<ID2D1StrokeStyle>,
    round_stroke: Option<ID2D1StrokeStyle>,
}

pub struct ScreenPainter {
    pub(crate) d2d_factory: ID2D1Factory1,
    pub(crate) dwrite: IDWriteFactory,
    gpu: Option<GpuPipeline>,
    hwnd: HWND,
    dpi: f32,
    pub(crate) theme: Theme,
    mono_family: String,
    ui_family: String,
    font_size: f32,
    mono_fmt: Option<IDWriteTextFormat>,
    mono_small_fmt: Option<IDWriteTextFormat>,
    ui_fmt: Option<IDWriteTextFormat>,
    pub(crate) ui_bold_fmt: Option<IDWriteTextFormat>,
    pub(crate) ui_small_fmt: Option<IDWriteTextFormat>,
    pub(crate) ui_title_fmt: Option<IDWriteTextFormat>,
    pub(crate) ui_h2_fmt: Option<IDWriteTextFormat>,
    pub(crate) ui_card_title_fmt: Option<IDWriteTextFormat>,
    pub(crate) ui_micro_fmt: Option<IDWriteTextFormat>,
    md_prose_fmt: Option<IDWriteTextFormat>,
    md_h1_fmt: Option<IDWriteTextFormat>,
    md_h2_fmt: Option<IDWriteTextFormat>,
    md_h3_fmt: Option<IDWriteTextFormat>,
    layout_cache: HashMap<LayoutKey, (IDWriteTextLayout, Vec<u16>, bool)>,
    pub last_metrics: LayoutMetrics,
    pub is_maximized: bool,
    pub width_px: u32,
    pub height_px: u32,
}

#[allow(unsafe_op_in_unsafe_fn)]
impl ScreenPainter {
    pub fn new(
        hwnd: HWND,
        dpi: f32,
        width_px: u32,
        height_px: u32,
        theme_kind: ThemeKind,
        font_size: f32,
    ) -> windows::core::Result<Self> {
        let d2d_factory: ID2D1Factory1 =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };

        let mono_family = pick_installed_font(
            &dwrite,
            &["Cascadia Mono", "Cascadia Code", "Consolas", "Courier New"],
        );
        let ui_family =
            pick_installed_font(&dwrite, &["Segoe UI Variable Text", "Segoe UI", "Arial"]);

        let mut painter = Self {
            d2d_factory,
            dwrite,
            gpu: None,
            hwnd,
            dpi: dpi.max(96.0),
            theme: get_theme(theme_kind),
            mono_family,
            ui_family,
            font_size,
            mono_fmt: None,
            mono_small_fmt: None,
            ui_fmt: None,
            ui_bold_fmt: None,
            ui_small_fmt: None,
            ui_title_fmt: None,
            ui_h2_fmt: None,
            ui_card_title_fmt: None,
            ui_micro_fmt: None,
            md_prose_fmt: None,
            md_h1_fmt: None,
            md_h2_fmt: None,
            md_h3_fmt: None,
            layout_cache: HashMap::new(),
            last_metrics: LayoutMetrics::default(),
            is_maximized: false,
            width_px: width_px.max(1),
            height_px: height_px.max(1),
        };
        painter.rebuild_formats();
        painter.ensure_gpu();
        Ok(painter)
    }

    fn ensure_gpu(&mut self) -> bool {
        if self.gpu.is_some() {
            return true;
        }
        let Ok(pipe) = self.init_dcomp_pipeline(self.width_px, self.height_px) else {
            return false;
        };
        self.gpu = Some(pipe);
        true
    }

    unsafe fn create_d3d_device() -> windows::core::Result<ID3D11Device> {
        let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1];
        for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            let mut dev = None;
            if D3D11CreateDevice(
                None,
                driver,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                None,
            )
            .is_ok()
            {
                if let Some(d) = dev {
                    return Ok(d);
                }
            }
        }
        Err(windows::core::Error::from_thread())
    }

    fn init_dcomp_pipeline(&self, width_px: u32, height_px: u32) -> windows::core::Result<GpuPipeline> {
        unsafe {
            let d3d = Self::create_d3d_device()?;
            let dxgi_device: IDXGIDevice = d3d.cast()?;
            let d2d_device = self.d2d_factory.CreateDevice(&dxgi_device)?;
            let dc = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let adapter = dxgi_device.GetAdapter()?;
            let factory: IDXGIFactory2 = adapter.GetParent()?;

            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width_px.max(1),
                Height: height_px.max(1),
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };
            let swap_chain = factory.CreateSwapChainForComposition(&dxgi_device, &desc, None)?;

            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dcomp_target = dcomp.CreateTargetForHwnd(self.hwnd, true)?;
            let dcomp_visual = dcomp.CreateVisual()?;
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp.Commit()?;

            let bmp = bind_swapchain_target(&dc, &swap_chain, self.dpi)?;
            let brush = dc.CreateSolidColorBrush(&self.theme.text, None)?;
            let dashed_stroke = ID2D1Factory::CreateStrokeStyle(
                &self.d2d_factory,
                &D2D1_STROKE_STYLE_PROPERTIES {
                    dashStyle: D2D1_DASH_STYLE_DASH,
                    ..Default::default()
                },
                None,
            )
            .ok();
            let round_stroke = ID2D1Factory::CreateStrokeStyle(
                &self.d2d_factory,
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    ..Default::default()
                },
                None,
            )
            .ok();

            Ok(GpuPipeline {
                _d3d: d3d,
                _d2d_device: d2d_device,
                dc,
                swap_chain,
                dcomp,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                target_bmp: Some(bmp),
                brush,
                dashed_stroke,
                round_stroke,
            })
        }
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
            if let Some(ref gpu) = self.gpu {
                unsafe {
                    gpu.dc.SetDpi(self.dpi, self.dpi);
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
        self.width_px = width_px;
        self.height_px = height_px;
        if let Some(ref mut gpu) = self.gpu {
            unsafe {
                gpu.dc.SetTarget(None);
                gpu.target_bmp = None;
                if gpu
                    .swap_chain
                    .ResizeBuffers(
                        2,
                        width_px,
                        height_px,
                        DXGI_FORMAT_B8G8R8A8_UNORM,
                        DXGI_SWAP_CHAIN_FLAG(0),
                    )
                    .is_ok()
                {
                    if let Ok(bmp) = bind_swapchain_target(&gpu.dc, &gpu.swap_chain, self.dpi) {
                        gpu.target_bmp = Some(bmp);
                        return;
                    }
                }
            }
            // Device lost or resize failed cleanly: force rebuild.
            self.gpu = None;
            self.layout_cache.clear();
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
                    DWRITE_LINE_SPACING_METHOD_UNIFORM,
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
        self.ui_title_fmt = create_ui_fmt(&self.dwrite, &ui_w, 21.0, DWRITE_FONT_WEIGHT_BOLD);
        self.ui_h2_fmt = create_ui_fmt(&self.dwrite, &ui_w, 15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        self.ui_card_title_fmt = create_ui_fmt(&self.dwrite, &ui_w, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        self.ui_micro_fmt = create_ui_fmt(&self.dwrite, &ui_w, 9.8, DWRITE_FONT_WEIGHT_SEMI_BOLD);

        let make_md = |sz: f32, weight, lh_mult: f32| -> Option<IDWriteTextFormat> {
            unsafe {
                self.dwrite
                    .CreateTextFormat(
                        PCWSTR(ui_w.as_ptr()),
                        None,
                        weight,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        sz,
                        w!("en-us"),
                    )
                    .ok()
                    .map(|f| {
                        let lh = (sz * lh_mult).round();
                        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                        let _ = f.SetLineSpacing(
                            DWRITE_LINE_SPACING_METHOD_UNIFORM,
                            lh,
                            (lh * 0.78).round(),
                        );
                        f
                    })
            }
        };
        self.md_prose_fmt = make_md((self.font_size * 1.05).max(12.0), DWRITE_FONT_WEIGHT_NORMAL, 1.56);
        self.md_h1_fmt = make_md((self.font_size * 1.72).max(18.0), DWRITE_FONT_WEIGHT_BOLD, 1.28);
        self.md_h2_fmt = make_md((self.font_size * 1.32).max(15.0), DWRITE_FONT_WEIGHT_SEMI_BOLD, 1.34);
        self.md_h3_fmt = make_md((self.font_size * 1.12).max(13.0), DWRITE_FONT_WEIGHT_SEMI_BOLD, 1.40);
    }

    pub fn line_height(&self) -> f32 {
        (self.font_size * 1.52).round()
    }

    pub fn wrap_cols_for_pane(&self, pane: &PaneRect) -> usize {
        ((pane.text_area_w / (self.font_size * 0.60)).floor() as usize).max(12)
    }

    pub fn compute_metrics(
        &self,
        width: f32,
        height: f32,
        tabs: &[TabDoc],
        ui: &UiSnapshot,
    ) -> LayoutMetrics {
        let active = &tabs[ui.active_tab.min(tabs.len().saturating_sub(1))];
        let line_h = self.line_height();
        let editor_top = TITLEBAR_H;
        let editor_bottom = (height - STATUSBAR_H).max(editor_top + 1.0);
        let editor_h = editor_bottom - editor_top;
        let vault_w = vault_total_w(ui, width);
        let rail_w = if ui.vault.open { 50.0 } else { 0.0 };
        let history_w = if ui.history_open {
            HISTORY_W.min(width * 0.42)
        } else {
            0.0
        };
        let history_x = width - history_w;
        let canvas_w = (history_x - vault_w).max(160.0);
        let show_spatial = ui.vault.open && !matches!(ui.vault.view, VaultView::Notes | VaultView::Trash);
        let is_editorial_md = ui.clean_markdown && active.is_markdown && !show_spatial && ui.split_mode == SplitMode::None;
        let prop_bar_h = if active.is_markdown && !show_spatial && !active.ephemeral {
            PROP_BAR_H
        } else {
            0.0
        };
        let visible_lines = ((editor_h - prop_bar_h - 14.0) / line_h).ceil().max(1.0) as usize;

        let make_pane = |px: f32, pw: f32, tab: &TabDoc, has_bar: bool, editorial: bool| -> PaneRect {
            let line_count = tab.engine.line_count().max(1);
            let digits = line_count.to_string().len().max(2);
            let char_w = self.font_size * 0.60;
            let show_gutter = ui.line_numbers && !editorial;
            let gutter_w = if show_gutter {
                (digits as f32 * char_w + 32.0).max(54.0).round()
            } else {
                0.0
            };
            let scrollbar_w = if has_bar { 14.0 } else { 4.0 };
            let (text_x, text_area_w) = if editorial {
                let measure = (pw - 96.0).clamp(240.0, 760.0);
                let tx = px + ((pw - measure) * 0.5).max(32.0);
                (tx, measure)
            } else {
                let tx = px + if show_gutter { gutter_w + 16.0 } else { 28.0 };
                (tx, (px + pw - tx - scrollbar_w - 6.0).max(60.0))
            };
            PaneRect {
                x: px,
                y: editor_top + prop_bar_h,
                w: pw,
                h: (editor_h - prop_bar_h).max(1.0),
                gutter_w,
                text_x,
                text_area_w,
            }
        };

        let (primary, secondary, splitter_x) = if ui.split_mode == SplitMode::None {
            (make_pane(vault_w, canvas_w, active, true, is_editorial_md), None, 0.0)
        } else {
            let ratio = ui.split_ratio.clamp(0.25, 0.75);
            let sx = vault_w + (canvas_w * ratio).round();
            let sec_tab_idx = ui
                .split_tab
                .unwrap_or(ui.active_tab)
                .min(tabs.len().saturating_sub(1));
            let sec_tab = &tabs[sec_tab_idx];
            (
                make_pane(vault_w, (sx - vault_w).max(120.0), active, false, false),
                Some(make_pane(sx + 1.0, (history_x - sx - 1.0).max(120.0), sec_tab, true, false)),
                sx,
            )
        };

        // Scrollbar geometry based on DisplayMap visual rows.
        let total_vrows = active.display.total_visual_rows(&active.engine).max(1);
        let max_scroll = total_vrows.saturating_sub(1) as f64;
        let has_scrollbar =
            total_vrows > 1 && (total_vrows as f32 * line_h > editor_h * 0.85);
        let track_h = (editor_h - 8.0).max(20.0);
        let thumb_h = if has_scrollbar {
            let ratio =
                ((visible_lines as f64) / (total_vrows as f64 + visible_lines as f64 * 0.5))
                    .clamp(0.0, 1.0);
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

        let base_left = 10.0 + VAULT_TOGGLE_W;
        let caption_total_w = CAPTION_BTN_W * 3.0 + 68.0;
        let cmd_pill = if width >= 760.0 {
            let pw = if width >= 1100.0 {
                232.0
            } else if width >= 900.0 {
                196.0
            } else {
                152.0
            };
            [width - caption_total_w - pw - 14.0, 7.0, pw, 26.0]
        } else {
            [0.0; 4]
        };
        let controls_right_w = caption_total_w + NEW_TAB_W + NEW_GHOST_W + 18.0 + if cmd_pill[2] > 0.0 { cmd_pill[2] + 18.0 } else { 0.0 };
        let raw_avail = (width - base_left - controls_right_w - 6.0).max(80.0);
        let min_tab_w = 104.0f32;
        let need_overflow = tabs.len() as f32 * min_tab_w > raw_avail;
        let tab_left_start = if need_overflow {
            base_left + NAV_ARROW_W
        } else {
            base_left
        };
        let avail_tabs_w = if need_overflow {
            (width - base_left - controls_right_w - NAV_ARROW_W * 2.0 - 10.0).max(60.0)
        } else {
            raw_avail
        };

        let mut tab_widths = [0.0f32; 64];
        let mut tab_indices = [0usize; 64];
        let mut drawn = 0usize;
        let mut x = tab_left_start;

        let start_idx = ui.tab_scroll_idx.min(tabs.len().saturating_sub(1));
        let remaining = tabs.len() - start_idx;
        let tab_w = if remaining > 0 {
            (avail_tabs_w / remaining as f32).clamp(min_tab_w, 204.0)
        } else {
            160.0
        };

        for idx in start_idx..tabs.len() {
            if drawn >= 64 {
                break;
            }
            if x + tab_w > tab_left_start + avail_tabs_w + 1.0 && drawn > 0 {
                break;
            }
            tab_widths[drawn] = tab_w;
            tab_indices[drawn] = idx;
            x += tab_w + 2.0;
            drawn += 1;
        }
        let buttons_x = if need_overflow {
            tab_left_start + avail_tabs_w + NAV_ARROW_W + 4.0
        } else {
            x + 4.0
        };

        let find_w = 356.0f32.min((canvas_w - 24.0).max(220.0));
        let find_h = if ui.overlay == OverlayKind::Replace {
            84.0
        } else {
            44.0
        };
        let find_rect = [history_x - find_w - 18.0, editor_top + 10.0, find_w, find_h];

        LayoutMetrics {
            line_h,
            editor_top,
            editor_bottom,
            editor_h,
            visible_lines,
            primary,
            secondary,
            splitter_x,
            scrollbar_x: history_x - 14.0,
            scroll_thumb_y,
            scroll_thumb_h: thumb_h,
            has_scrollbar,
            tab_left_start,
            tab_overflow: need_overflow,
            tab_widths,
            tab_indices,
            tab_count_drawn: drawn,
            new_tab_x: buttons_x,
            new_ghost_x: buttons_x + NEW_TAB_W + 2.0,
            history_x,
            history_w,
            rail_w,
            vault_w,
            prop_bar_h,
            cmd_pill,
            find_rect,
        }
    }

    pub fn px_to_dip(&self, px: i32, py: i32) -> (f32, f32) {
        let scale = self.dpi / 96.0;
        (px as f32 / scale, py as f32 / scale)
    }

    pub fn render(&mut self, width_px: u32, height_px: u32, tabs: &mut [TabDoc], ui: &UiSnapshot) {
        if width_px != self.width_px || height_px != self.height_px {
            self.resize(width_px, height_px);
        }
        if !self.ensure_gpu() {
            return;
        }
        let scale = self.dpi / 96.0;
        let width = width_px as f32 / scale;
        let height = height_px as f32 / scale;

        let vault_reserve = vault_total_w(ui, width);
        let hist_reserve = if ui.history_open { HISTORY_W } else { 0.0 };
        let approx_primary_w = if ui.split_mode == SplitMode::None {
            width - vault_reserve - hist_reserve - 90.0
        } else {
            ((width - vault_reserve - hist_reserve) * ui.split_ratio) - 90.0
        }
        .max(120.0);
        let wrap_cols = if ui.word_wrap {
            Some(((approx_primary_w / (self.font_size * 0.60)).floor() as usize).max(12))
        } else {
            None
        };
        let active_idx = ui.active_tab.min(tabs.len().saturating_sub(1));
        {
            let rev = tabs[active_idx].revision;
            let eng = tabs[active_idx].engine.clone();
            tabs[active_idx].display.sync(&eng, rev, wrap_cols, 4);
        }
        if let Some(st) = ui.split_tab {
            let st_idx = st.min(tabs.len().saturating_sub(1));
            if st_idx != active_idx {
                let rev = tabs[st_idx].revision;
                let eng = tabs[st_idx].engine.clone();
                tabs[st_idx].display.sync(&eng, rev, wrap_cols, 4);
            }
        }

        let metrics = self.compute_metrics(width, height, tabs, ui);
        self.last_metrics = metrics;

        if self.layout_cache.len() > 300 {
            self.layout_cache.clear();
        }

        let Some(gpu) = self.gpu.take() else { return };
        let dc = &gpu.dc;
        let brush = &gpu.brush;
        let theme = self.theme;
        let active = &tabs[active_idx];

        let draw_ok = unsafe {
            dc.BeginDraw();
            dc.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            // 1. Top Mica / Glass titlebar + scrollable tab strip
            let chrome_color = if ui.has_mica {
                theme.chrome_bg
            } else {
                theme.chrome_bg_opaque
            };
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            self.fill_rect(dc, brush, 0.0, 0.0, width, TITLEBAR_H, chrome_color);
            let rs = gpu.round_stroke.as_ref();
            self.draw_tab_strip(dc, brush, gpu.dashed_stroke.as_ref(), rs, width, tabs, ui, &metrics);

            // 2. Opaque canvas & hairline separator
            self.fill_rect(
                dc,
                brush,
                0.0,
                metrics.editor_top,
                width,
                metrics.editor_h,
                theme.canvas_bg,
            );
            self.fill_rect(dc, brush, 0.0, TITLEBAR_H - 1.0, width, 1.0, theme.border);
            for slot in 0..metrics.tab_count_drawn {
                if metrics.tab_indices[slot] == active_idx {
                    let mut tx = metrics.tab_left_start;
                    for s in 0..slot {
                        tx += metrics.tab_widths[s] + 2.0;
                    }
                    let tw = metrics.tab_widths[slot];
                    self.fill_rect(dc, brush, tx + 1.0, TITLEBAR_H - 1.0, tw - 2.0, 1.5, theme.canvas_bg);
                    break;
                }
            }

            // 3. Vault Spatial Workspace OR Editorial Markdown / Code Panes
            let rs = gpu.round_stroke.as_ref();
            let show_vault_workspace = ui.vault.open
                && !matches!(ui.vault.view, VaultView::Notes | VaultView::Trash);
            if show_vault_workspace {
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.draw_vault_workspace(dc, brush, rs, ui, &metrics);
            } else {
                if metrics.prop_bar_h > 1.0 {
                    dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                    self.draw_properties_bar(dc, brush, rs, active, ui, &metrics);
                }
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
                self.draw_pane(
                    dc,
                    brush,
                    active,
                    ui,
                    &metrics.primary,
                    &metrics,
                    ui.focused_pane == 0 && ui.focused,
                    true,
                );

                // 4. Optional Split / Diff Secondary Pane
                if let Some(ref sec_rect) = metrics.secondary {
                    self.fill_rect(
                        dc,
                        brush,
                        metrics.splitter_x,
                        metrics.editor_top,
                        1.0,
                        metrics.editor_h,
                        theme.border,
                    );
                    let sec_idx = ui.split_tab.unwrap_or(active_idx).min(tabs.len() - 1);
                    let sec_tab = &tabs[sec_idx];
                    if ui.split_mode == SplitMode::Diff {
                        self.draw_diff_pane(dc, brush, active, sec_tab, sec_rect, &metrics);
                    } else {
                        self.draw_pane(
                            dc,
                            brush,
                            sec_tab,
                            ui,
                            sec_rect,
                            &metrics,
                            ui.focused_pane == 1 && ui.focused,
                            false,
                        );
                    }
                }

                // 5. Scrollbar
                if metrics.has_scrollbar {
                    let bar_w = if ui.hover_scroll || ui.dragging_scroll {
                        7.0
                    } else {
                        4.0
                    };
                    let bx = metrics.history_x - bar_w - 3.0;
                    let col = if ui.hover_scroll || ui.dragging_scroll {
                        theme.scroll_thumb_hover
                    } else {
                        theme.scroll_thumb
                    };
                    self.fill_rounded(
                        dc,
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

            // 5b. Sleek Activity Rail + Collapsible Note List
            if ui.vault.open {
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.draw_vault_drawer(dc, brush, rs, tabs, ui, &metrics);
            }

            // 6. Optional History Tree drawer
            if ui.history_open {
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.draw_history_drawer(dc, brush, active, ui, &metrics);
            }

            // 7. Minimal Status Bar
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
            self.draw_status_bar(dc, brush, width, height, active, ui);

            // 8. Floating Overlays
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            if active.disk_conflict {
                self.draw_conflict_chip(dc, brush, &metrics);
            }
            match ui.overlay {
                OverlayKind::None => {}
                OverlayKind::Find | OverlayKind::Replace => {
                    self.draw_find_pill(dc, brush, ui, &metrics);
                }
                OverlayKind::GoToLine => self.draw_goto_pill(dc, brush, width, ui),
                OverlayKind::Palette => self.draw_palette(dc, brush, width, ui, false, tabs),
                OverlayKind::TabSwitcher => self.draw_palette(dc, brush, width, ui, true, tabs),
                OverlayKind::Shortcuts => self.draw_shortcuts_card(dc, brush, width, height),
                OverlayKind::QuickCapture | OverlayKind::LockNote | OverlayKind::UnlockNote => {
                    self.draw_quick_capture(dc, brush, rs, width, ui)
                }
            }
            self.draw_inline_popup(dc, brush, rs, width, height, ui);
            self.draw_related_popover(dc, brush, rs, width, height, ui);

            if let Some((ref msg, alpha)) = ui.toast {
                self.draw_toast(dc, brush, width, height, msg, alpha);
            }

            if !self.is_maximized {
                brush.SetColor(&theme.border);
                dc.DrawRectangle(
                    &D2D_RECT_F {
                        left: 0.5,
                        top: 0.5,
                        right: width - 0.5,
                        bottom: height - 0.5,
                    },
                    brush,
                    1.0,
                    None,
                );
            }

            let end_res = dc.EndDraw(None, None);
            let pres_res = gpu.swap_chain.Present(1, DXGI_PRESENT(0));
            let _ = gpu.dcomp.Commit();
            end_res.is_ok() && pres_res.is_ok()
        };

        if draw_ok {
            self.gpu = Some(gpu);
        } else {
            // Lost GPU context; drop cleanly so next frame re-initializes.
            self.layout_cache.clear();
        }
    }

    unsafe fn draw_tab_strip(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        dashed: Option<&ID2D1StrokeStyle>,
        rs: Option<&ID2D1StrokeStyle>,
        width: f32,
        tabs: &[TabDoc],
        ui: &UiSnapshot,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        self.draw_vault_toggle_button(dc, brush, rs, ui);

        // `<` scroll arrow
        if metrics.tab_overflow {
            let ax = 8.0 + VAULT_TOGGLE_W;
            let can_left = ui.tab_scroll_idx > 0;
            if ui.hover_tab_nav == Some(-1) && can_left {
                self.fill_rounded(dc, brush, ax, 6.0, NAV_ARROW_W - 2.0, 24.0, 4.0, theme.tab_hover_bg);
            }
            if let Some(ref fmt) = self.ui_small_fmt {
                self.draw_ui_text(
                    dc,
                    brush,
                    fmt,
                    "‹",
                    ax,
                    6.0,
                    ax + NAV_ARROW_W - 2.0,
                    30.0,
                    if can_left { theme.text } else { theme.gutter_text },
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                );
            }
        }

        let mut x = metrics.tab_left_start;
        for slot in 0..metrics.tab_count_drawn {
            let i = metrics.tab_indices[slot];
            let tab = &tabs[i];
            let tw = metrics.tab_widths[slot];
            let active = i == ui.active_tab;
            let hovered = ui.hover_tab == Some(i);
            let ty = 6.0;
            let th = TITLEBAR_H - ty;

            if active {
                self.fill_rounded(dc, brush, x, ty, tw, th + 2.0, 6.0, theme.tab_active_bg);
                brush.SetColor(&if tab.ephemeral { theme.ghost_tint } else { theme.border });
                dc.DrawRoundedRectangle(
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
                    if tab.ephemeral { dashed } else { None },
                );
                let accent = if tab.ephemeral { theme.ghost_tint } else { theme.accent };
                self.fill_rect(dc, brush, x + 10.0, ty + 0.5, tw - 20.0, 1.5, accent);
            } else {
                if hovered {
                    self.fill_rounded(dc, brush, x, ty + 1.0, tw, th - 4.0, 6.0, theme.tab_hover_bg);
                }
                if tab.ephemeral {
                    brush.SetColor(&D2D1_COLOR_F { a: 0.45, ..theme.ghost_tint });
                    dc.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: x + 1.0,
                                top: ty + 1.5,
                                right: x + tw - 1.0,
                                bottom: TITLEBAR_H - 3.5,
                            },
                            radiusX: 5.0,
                            radiusY: 5.0,
                        },
                        brush,
                        1.0,
                        dashed,
                    );
                }
            }

            // Tiny vector Ghost badge for ephemeral scratch tabs
            let mut text_left = x + 11.0;
            if tab.ephemeral {
                brush.SetColor(&theme.ghost_tint);
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(x + 15.0, ty + th * 0.5),
                        radiusX: 4.0,
                        radiusY: 4.0,
                    },
                    brush,
                    1.1,
                    dashed,
                );
                text_left += 13.0;
            }

            let text_col = if active { theme.text } else { theme.text_muted };
            let text_right = (x + tw - 28.0).max(text_left + 12.0);
            if let Some(fmt) = if active { &self.ui_bold_fmt } else { &self.ui_fmt } {
                self.draw_ui_text(
                    dc,
                    brush,
                    fmt,
                    tab.display_title(),
                    text_left,
                    ty,
                    text_right,
                    TITLEBAR_H,
                    text_col,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
            }

            // Dirty dot / Close ×
            let cx = x + tw - 15.0;
            let cy = ty + (th * 0.5);
            let show_close = hovered || active;
            if ui.hover_tab_close == Some(i) {
                self.fill_rounded(dc, brush, cx - 9.0, cy - 9.0, 18.0, 18.0, 4.0, theme.overlay_hover);
            }
            if tab.is_dirty() && ui.hover_tab_close != Some(i) && !hovered {
                brush.SetColor(&if tab.ephemeral { theme.ghost_tint } else { theme.accent });
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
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
                self.draw_x_icon(dc, brush, cx, cy, 4.0, col, 1.15);
            }
            x += tw + 2.0;
        }

        // `>` scroll arrow
        if metrics.tab_overflow {
            let rx = metrics.new_tab_x - NAV_ARROW_W - 4.0;
            let can_right = ui.tab_scroll_idx + metrics.tab_count_drawn < tabs.len();
            if ui.hover_tab_nav == Some(1) && can_right {
                self.fill_rounded(dc, brush, rx, 6.0, NAV_ARROW_W - 2.0, 24.0, 4.0, theme.tab_hover_bg);
            }
            if let Some(ref fmt) = self.ui_small_fmt {
                self.draw_ui_text(
                    dc,
                    brush,
                    fmt,
                    "›",
                    rx,
                    6.0,
                    rx + NAV_ARROW_W - 2.0,
                    30.0,
                    if can_right { theme.text } else { theme.gutter_text },
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                );
            }
        }

        // `+` New persistent tab button
        let nx = metrics.new_tab_x;
        let ny = 6.0;
        if ui.hover_new_tab {
            self.fill_rounded(dc, brush, nx, ny, 26.0, 24.0, 5.0, theme.tab_hover_bg);
        }
        let plus_col = if ui.hover_new_tab { theme.text } else { theme.text_muted };
        brush.SetColor(&plus_col);
        dc.DrawLine(pt(nx + 8.0, ny + 12.0), pt(nx + 18.0, ny + 12.0), brush, 1.25, None);
        dc.DrawLine(pt(nx + 13.0, ny + 7.0), pt(nx + 13.0, ny + 17.0), brush, 1.25, None);

        // Dashed Ghost New Tab button (Ephemeral one-time scratch)
        let gx = metrics.new_ghost_x;
        if ui.hover_new_ghost {
            self.fill_rounded(dc, brush, gx, ny, 26.0, 24.0, 5.0, theme.tab_hover_bg);
        }
        let g_col = if ui.hover_new_ghost {
            theme.ghost_tint
        } else {
            theme.text_muted
        };
        brush.SetColor(&g_col);
        dc.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: gx + 6.5,
                    top: ny + 6.0,
                    right: gx + 19.5,
                    bottom: ny + 18.0,
                },
                radiusX: 3.5,
                radiusY: 3.5,
            },
            brush,
            1.1,
            dashed,
        );
        dc.DrawLine(pt(gx + 10.5, ny + 12.0), pt(gx + 15.5, ny + 12.0), brush, 1.1, None);
        dc.DrawLine(pt(gx + 13.0, ny + 9.5), pt(gx + 13.0, ny + 14.5), brush, 1.1, None);

        // Center/Right frosted Command Pill + Capture + Theme + crisp vector caption controls
        let [cx_p, cy_p, cw_p, ch_p] = metrics.cmd_pill;
        if cw_p > 0.0 {
            self.fill_rounded(dc, brush, cx_p, cy_p, cw_p, ch_p, 8.0, theme.input_bg);
            self.stroke_rounded(dc, brush, cx_p, cy_p, cw_p, ch_p, 8.0, theme.border_subtle, 1.0);
            draw_icon(dc, brush, rs, IconKind::Search, cx_p + 14.0, cy_p + ch_p * 0.5, 12.5, theme.text_muted, 1.3);
            if let Some(ref sfmt) = self.ui_small_fmt {
                self.draw_ui_text(dc, brush, sfmt, "Search or command…", cx_p + 27.0, cy_p, cx_p + cw_p - 46.0, cy_p + ch_p, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_ui_text(dc, brush, sfmt, "Ctrl+P", cx_p + cw_p - 46.0, cy_p, cx_p + cw_p - 9.0, cy_p + ch_p, theme.gutter_text, DWRITE_TEXT_ALIGNMENT_TRAILING);
            }
        }
        let cap_left = width - CAPTION_BTN_W * 3.0;
        draw_icon(dc, brush, rs, IconKind::Capture, cap_left - 51.0, TITLEBAR_H * 0.5, 14.5, theme.text_secondary, 1.35);
        draw_icon(dc, brush, rs, if theme.kind.is_dark() { IconKind::Sun } else { IconKind::Moon }, cap_left - 19.0, TITLEBAR_H * 0.5, 14.5, theme.text_secondary, 1.35);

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
                self.fill_rect(dc, brush, bx, 0.0, CAPTION_BTN_W, TITLEBAR_H - 1.0, bg);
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
            let icon = match btn {
                CaptionBtn::Minimize => IconKind::Minimize,
                CaptionBtn::Maximize => if self.is_maximized { IconKind::RestoreWin } else { IconKind::Maximize },
                CaptionBtn::Close => IconKind::Close,
            };
            draw_icon(dc, brush, rs, icon, cx, cy, 12.0, col, 1.15);
        }
    }

    unsafe fn draw_pane(
        &mut self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        tab: &TabDoc,
        ui: &UiSnapshot,
        pane: &PaneRect,
        metrics: &LayoutMetrics,
        pane_focused: bool,
        show_find_matches: bool,
    ) {
        let theme = self.theme;
        let line_h = metrics.line_h;
        let total_lines = tab.engine.line_count().max(1);
        let editorial_mode = ui.clean_markdown && tab.is_markdown && ui.split_mode == SplitMode::None;
        let fm_skip = if editorial_mode {
            let head_len = tab.engine.len_bytes().min(2048);
            let head = tab.engine.slice_to_string(0, head_len);
            frontmatter_body_start_line(&head)
        } else {
            0
        };
        let total_vrows = tab.display.total_visual_rows(&tab.engine).max(1);
        let first_vrow = (tab.scroll_line.floor().max(0.0) as usize).min(total_vrows - 1);
        let (mut line_idx, skip_sub_rows) = tab.display.visual_row_to_logical(first_vrow);
        if line_idx < fm_skip {
            line_idx = fm_skip;
        }
        line_idx = line_idx.min(total_lines - 1);

        let pane_clip = D2D_RECT_F {
            left: pane.x,
            top: pane.y,
            right: pane.x + pane.w,
            bottom: pane.y + pane.h,
        };
        dc.PushAxisAlignedClip(&pane_clip, D2D1_ANTIALIAS_MODE_ALIASED);

        if editorial_mode && pane.w > pane.text_area_w + 80.0 {
            let sx = pane.text_x - 36.0;
            let sw = pane.text_area_w + 72.0;
            self.fill_rect(dc, brush, sx, pane.y, sw, pane.h, theme.sheet_bg);
            self.fill_rect(dc, brush, sx, pane.y, sw, 120.0, D2D1_COLOR_F { a: theme.ambient_glow.a.min(0.06), ..theme.ambient_glow });
            self.fill_rect(dc, brush, sx, pane.y, 1.0, pane.h, theme.border_subtle);
            self.fill_rect(dc, brush, sx + sw - 1.0, pane.y, 1.0, pane.h, theme.border_subtle);
        }

        if ui.split_mode != SplitMode::None && pane_focused {
            self.fill_rect(dc, brush, pane.x, pane.y, pane.w, 1.5, theme.accent);
        }

        if ui.line_numbers && pane.gutter_w > 0.0 {
            self.fill_rect(dc, brush, pane.x, pane.y, pane.gutter_w, pane.h, theme.canvas_bg);
            self.fill_rect(
                dc,
                brush,
                pane.x + pane.gutter_w,
                pane.y,
                1.0,
                pane.h,
                D2D1_COLOR_F { a: 0.45, ..theme.border },
            );
        }

        let (caret_line, _) = tab.engine.byte_to_line_col(tab.cursor);
        let carets = tab.all_carets();
        let do_md = ui.markdown_tint && tab.is_markdown;
        let mut in_fence = if do_md {
            is_line_in_fence(&tab.engine, line_idx)
        } else {
            false
        };

        let show_matches = show_find_matches
            && matches!(ui.overlay, OverlayKind::Find | OverlayKind::Replace)
            && !ui.find.matches.is_empty();

        let sub_offset = (tab.scroll_line.fract() as f32 + skip_sub_rows as f32) * line_h;
        let mut y = pane.y + if editorial_mode { 28.0 } else { 10.0 } - sub_offset;

        while line_idx < total_lines && y < pane.y + pane.h {
            if tab.display.is_line_hidden(line_idx) {
                line_idx += 1;
                continue;
            }

            let line_start_b = tab.engine.line_start_byte(line_idx);
            let line_end_b = tab.engine.line_end_byte(line_idx, false);
            let is_caret_line = line_idx == caret_line;
            let hide_markers = ui.clean_markdown && !is_caret_line;
            let (raw_head, _) = if editorial_mode {
                tab.engine.line_text_bounded(line_idx, 240)
            } else {
                (String::new(), false)
            };
            let trimmed_head = raw_head.trim();

            let is_divider = editorial_mode && !in_fence && (trimmed_head == "---" || trimmed_head == "***") && !is_caret_line;
            let editorial_kind: u8 = if !editorial_mode || in_fence || trimmed_head.starts_with("```") {
                0
            } else if trimmed_head.starts_with("### ") {
                4
            } else if trimmed_head.starts_with("## ") {
                3
            } else if trimmed_head.starts_with("# ") {
                2
            } else {
                1
            };
            let min_line_h = match editorial_kind {
                2 => (self.font_size * 2.25).round(),
                3 => (self.font_size * 1.80).round(),
                4 => (self.font_size * 1.56).round(),
                1 => (self.font_size * 1.62).round(),
                _ => line_h,
            };

            let el_info = editorial_line_info(&raw_head, editorial_mode, in_fence, is_caret_line);
            let is_quote_visual = editorial_mode && !in_fence && trimmed_head.starts_with('>');
            let wrap_w = if ui.word_wrap {
                (pane.text_area_w - el_info.x_shift).max(60.0)
            } else {
                0.0
            };
            let layout_res = self.get_or_build_layout(
                dc,
                tab,
                line_idx,
                wrap_w,
                do_md,
                in_fence,
                hide_markers,
                editorial_kind,
                el_info.hide_u16,
                el_info.task_done,
                line_start_b,
                line_end_b,
            );
            let (layout, line_u16, truncated) = match layout_res {
                Some(v) => v,
                None => {
                    line_idx += 1;
                    y += min_line_h;
                    continue;
                }
            };
            let row_h = if ui.word_wrap {
                measure_layout_height(&layout, min_line_h)
            } else {
                min_line_h
            };

            if is_caret_line && !tab.has_selection() && pane_focused {
                let hl_x = if editorial_mode {
                    pane.text_x - 10.0
                } else {
                    pane.x + if ui.line_numbers && pane.gutter_w > 0.0 { pane.gutter_w + 1.0 } else { 0.0 }
                };
                let hl_w = if editorial_mode { pane.text_area_w + 20.0 } else { (pane.x + pane.w - hl_x).max(0.0) };
                self.fill_rounded(dc, brush, hl_x, y, hl_w, row_h, if editorial_mode { 6.0 } else { 0.0 }, theme.current_line_bg);
            }

            if editorial_mode && (in_fence || trimmed_head.starts_with("```")) {
                self.fill_rect(dc, brush, pane.text_x - 12.0, y, pane.text_area_w + 24.0, row_h, theme.md_code_bg);
            }

            if is_quote_visual {
                let is_warn = el_info.quote_kind == 3 || trimmed_head.contains("[!WARNING]") || trimmed_head.contains("[!CAUTION]");
                let is_note = el_info.quote_kind == 2 || trimmed_head.contains("[!NOTE]") || trimmed_head.contains("[!TIP]");
                let bar_col = if is_warn { theme.warn } else { theme.accent };
                let wash = if is_warn {
                    D2D1_COLOR_F { a: 0.10, ..theme.warn }
                } else if is_note {
                    theme.accent_soft
                } else {
                    theme.md_quote_bg
                };
                self.fill_rounded(dc, brush, pane.text_x - 10.0, y + 1.0, pane.text_area_w + 20.0, row_h - 2.0, 6.0, wash);
                self.fill_rounded(dc, brush, pane.text_x - 10.0, y + 4.0, 3.0, row_h - 8.0, 1.5, bar_col);
                if (is_note || is_warn) && !is_caret_line {
                    draw_icon(dc, brush, None, if is_warn { IconKind::Warn } else { IconKind::Info }, pane.text_x + 9.0, y + min_line_h * 0.5, 13.0, bar_col, 1.3);
                }
            }

            if do_md {
                let (head, _) = tab.engine.line_text_bounded(line_idx, 32);
                let t = head.trim_start();
                if t.starts_with("```") || t.starts_with("~~~") {
                    in_fence = !in_fence;
                }
            }

            if is_divider {
                self.fill_rect(dc, brush, pane.text_x, y + row_h * 0.5, pane.text_area_w, 1.0, theme.border);
                line_idx += 1;
                y += row_h;
                continue;
            }

            if editorial_mode && !in_fence && !is_caret_line {
                if let Some((alt, target)) = parse_media_embed(trimmed_head) {
                    let low = target.to_ascii_lowercase();
                    let is_audio = low.ends_with(".wav") || low.ends_with(".mp3") || low.ends_with(".m4a");
                    let is_ink = low.ends_with(".ink.json");
                    let card_h = if is_ink { 92.0 } else { 44.0 };
                    self.fill_rounded(dc, brush, pane.text_x, y + 2.0, pane.text_area_w.min(460.0), card_h, 9.0, theme.surface_bg);
                    self.stroke_rounded(dc, brush, pane.text_x, y + 2.0, pane.text_area_w.min(460.0), card_h, 9.0, theme.surface_rim, 1.0);
                    let (icon, col, kind_lbl) = if is_audio {
                        (IconKind::Play, theme.success, "Voice Memo")
                    } else if is_ink {
                        (IconKind::Sketch, theme.accent_2, "Vector Sketch")
                    } else {
                        (IconKind::Image, theme.accent, "Image Asset")
                    };
                    draw_icon(dc, brush, None, icon, pane.text_x + 22.0, y + 24.0, 16.0, col, 1.4);
                    if let Some(ref sfmt) = self.ui_small_fmt {
                        self.draw_ui_text(dc, brush, sfmt, &format!("{kind_lbl}  ·  {alt}  ({target})"), pane.text_x + 38.0, y + 4.0, pane.text_x + pane.text_area_w.min(450.0) - 10.0, y + 44.0, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                    line_idx += 1;
                    y += card_h + 10.0;
                    continue;
                }
            }

            if ui.line_numbers && pane.gutter_w > 0.0 {
                if tab.display.is_bookmarked(line_idx) {
                    brush.SetColor(&theme.bookmark);
                    dc.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(pane.x + 8.0, y + line_h * 0.5),
                            radiusX: 3.0,
                            radiusY: 3.0,
                        },
                        brush,
                    );
                }

                if let Some(ref fmt) = self.mono_small_fmt {
                    let num_s = format!("{}", line_idx + 1);
                    let wnum = to_wide_str(&num_s);
                    brush.SetColor(if is_caret_line {
                        &theme.gutter_active
                    } else {
                        &theme.gutter_text
                    });
                    dc.DrawText(
                        &wnum[..wnum.len().saturating_sub(1)],
                        fmt,
                        &D2D_RECT_F {
                            left: pane.x + 12.0,
                            top: y,
                            right: pane.x + pane.gutter_w - 14.0,
                            bottom: y + line_h,
                        },
                        brush,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }

                // Fold chevron if folded OR foldable
                let is_folded = tab.display.is_fold_header(line_idx);
                let foldable = is_folded || detect_fold_region(&tab.engine, line_idx).is_some();
                if foldable {
                    let cx = pane.x + pane.gutter_w - 7.5;
                    let cy = y + line_h * 0.5;
                    brush.SetColor(if is_folded {
                        &theme.accent
                    } else {
                        &theme.gutter_text
                    });
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    if is_folded {
                        // Right-pointing chevron `▸`
                        dc.DrawLine(pt(cx - 2.0, cy - 3.5), pt(cx + 2.0, cy), brush, 1.2, None);
                        dc.DrawLine(pt(cx + 2.0, cy), pt(cx - 2.0, cy + 3.5), brush, 1.2, None);
                    } else {
                        // Down-pointing chevron `▾`
                        dc.DrawLine(pt(cx - 3.5, cy - 1.5), pt(cx, cy + 2.0), brush, 1.1, None);
                        dc.DrawLine(pt(cx, cy + 2.0), pt(cx + 3.5, cy - 1.5), brush, 1.1, None);
                    }
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                }
            }

            let base_origin_x = pane.text_x - if ui.word_wrap { 0.0 } else { tab.scroll_x };
            let text_origin_x = base_origin_x + el_info.x_shift;
            let text_clip = D2D_RECT_F {
                left: if editorial_mode { pane.text_x - 16.0 } else { pane.x + if ui.line_numbers && pane.gutter_w > 0.0 { pane.gutter_w + 1.0 } else { 0.0 } },
                top: pane.y,
                right: pane.x + pane.w,
                bottom: pane.y + pane.h,
            };
            dc.PushAxisAlignedClip(&text_clip, D2D1_ANTIALIAS_MODE_ALIASED);

            if let Some(done) = el_info.task_done {
                let bx = base_origin_x + el_info.marker_x;
                let by = y + (min_line_h - 16.0) * 0.5;
                if done {
                    self.fill_rounded(dc, brush, bx, by, 16.0, 16.0, 4.5, theme.success);
                    draw_icon(dc, brush, None, IconKind::Check, bx + 8.0, by + 8.0, 10.5, hex(0xFFFFFF, 1.0), 1.8);
                } else {
                    self.stroke_rounded(dc, brush, bx, by, 16.0, 16.0, 4.5, theme.text_muted, 1.35);
                }
            } else if el_info.is_bullet {
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                brush.SetColor(&theme.accent);
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(base_origin_x + el_info.marker_x + 5.0, y + min_line_h * 0.5), radiusX: 2.8, radiusY: 2.8 }, brush);
                dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            }

            // Multi-caret selections overlapping this line
            let line_full_end = tab.engine.line_end_byte(line_idx, true);
            for &(cc, ca) in &carets {
                if cc == ca {
                    continue;
                }
                let (ss, se) = (cc.min(ca), cc.max(ca));
                if se > line_start_b && ss < line_full_end {
                    let u16_s = if ss <= line_start_b {
                        0u32
                    } else {
                        tab.engine
                            .byte_to_utf16(ss)
                            .saturating_sub(tab.engine.byte_to_utf16(line_start_b)) as u32
                    };
                    let u16_e = if se >= line_end_b {
                        line_u16.len() as u32
                    } else {
                        tab.engine
                            .byte_to_utf16(se)
                            .saturating_sub(tab.engine.byte_to_utf16(line_start_b)) as u32
                    };
                    if u16_e > u16_s {
                        self.draw_range_rects(
                            dc,
                            brush,
                            &layout,
                            text_origin_x,
                            y,
                            u16_s,
                            u16_e - u16_s,
                            theme.selection,
                        );
                    }
                    if se > line_end_b {
                        let mut mx = 0.0f32;
                        let mut my = 0.0f32;
                        let mut hm = DWRITE_HIT_TEST_METRICS::default();
                        if layout
                            .HitTestTextPosition(
                                line_u16.len() as u32,
                                false,
                                &mut mx,
                                &mut my,
                                &mut hm,
                            )
                            .is_ok()
                        {
                            self.fill_rect(
                                dc,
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

            // Find highlights
            if show_matches {
                let s_idx = ui.find.matches.partition_point(|m| m.end <= line_start_b);
                let e_idx = ui.find.matches.partition_point(|m| m.start < line_end_b);
                for mi in s_idx..e_idx {
                    let m = ui.find.matches[mi];
                    let u16_s = tab
                        .engine
                        .byte_to_utf16(m.start.max(line_start_b))
                        .saturating_sub(tab.engine.byte_to_utf16(line_start_b))
                        as u32;
                    let u16_e = tab
                        .engine
                        .byte_to_utf16(m.end.min(line_end_b))
                        .saturating_sub(tab.engine.byte_to_utf16(line_start_b))
                        as u32;
                    if u16_e > u16_s {
                        let col = if ui.find.active_match == Some(mi) {
                            theme.find_active
                        } else {
                            theme.find_match
                        };
                        self.draw_range_rects(
                            dc,
                            brush,
                            &layout,
                            text_origin_x,
                            y,
                            u16_s,
                            u16_e - u16_s,
                            col,
                        );
                    }
                }
            }

            // Line text
            brush.SetColor(&theme.text);
            dc.DrawTextLayout(
                pt(text_origin_x, y),
                &layout,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );

            // Folded badge `···` at end of collapsed header
            if let Some(fold) = tab.display.folds().iter().find(|f| f.start_line == line_idx) {
                let mut mx = 0.0f32;
                let mut my = 0.0f32;
                let mut hm = DWRITE_HIT_TEST_METRICS::default();
                if layout
                    .HitTestTextPosition(line_u16.len() as u32, false, &mut mx, &mut my, &mut hm)
                    .is_ok()
                {
                    let bx = text_origin_x + mx + 8.0;
                    let by = y + my + 3.0;
                    let hidden_cnt = fold.end_line - fold.start_line;
                    let badge = format!("+{hidden_cnt} ln");
                    let bw = (badge.len() as f32 * 6.5 + 12.0).max(40.0);
                    self.fill_rounded(dc, brush, bx, by, bw, line_h - 6.0, 4.0, theme.accent_soft);
                    if let Some(ref sfmt) = self.ui_small_fmt {
                        self.draw_ui_text(
                            dc,
                            brush,
                            sfmt,
                            &badge,
                            bx,
                            y + my,
                            bx + bw,
                            y + my + line_h,
                            theme.accent,
                            DWRITE_TEXT_ALIGNMENT_CENTER,
                        );
                    }
                }
            }

            if truncated {
                if let Some(ref fmt) = self.ui_small_fmt {
                    self.draw_ui_text(
                        dc,
                        brush,
                        fmt,
                        "…",
                        pane.x + pane.w - 28.0,
                        y,
                        pane.x + pane.w - 10.0,
                        y + line_h,
                        theme.warn,
                        DWRITE_TEXT_ALIGNMENT_TRAILING,
                    );
                }
            }

            // Draw all blinking carets residing on this line!
            if pane_focused && ui.caret_visible {
                for (ci, &(cc, _)) in carets.iter().enumerate() {
                    if cc < line_start_b || cc > line_end_b {
                        continue;
                    }
                    // Disambiguate line-end vs next-line-start cleanly.
                    let (cl, col_b) = tab.engine.byte_to_line_col(cc);
                    if cl != line_idx {
                        continue;
                    }
                    let prefix = tab
                        .engine
                        .slice_bytes(line_start_b, line_start_b + col_b.min(line_end_b - line_start_b));
                    let caret_u16 = String::from_utf8_lossy(&prefix).encode_utf16().count() as u32;
                    let mut cx = 0.0f32;
                    let mut cy = 0.0f32;
                    let mut hm = DWRITE_HIT_TEST_METRICS::default();
                    if layout
                        .HitTestTextPosition(
                            caret_u16.min(line_u16.len() as u32),
                            false,
                            &mut cx,
                            &mut cy,
                            &mut hm,
                        )
                        .is_ok()
                    {
                        let px = (text_origin_x + cx).round();
                        let ch = hm.height.max(14.0).min(row_h);
                        self.fill_rect(dc, brush, px, y + cy + 2.0, 1.5, (ch - 4.0).max(12.0), theme.caret);
                        if ci == 0 && !ui.ime_composition.is_empty() {
                            if let Some(ref fmt) = self.mono_fmt {
                                let wcomp = to_wide_str(&ui.ime_composition);
                                let comp_w = (ui.ime_composition.chars().count() as f32
                                    * self.font_size
                                    * 0.72)
                                    .max(20.0);
                                self.fill_rect(dc, brush, px, y + cy + 1.0, comp_w, line_h - 2.0, theme.accent_soft);
                                brush.SetColor(&theme.text);
                                dc.DrawText(
                                    &wcomp[..wcomp.len().saturating_sub(1)],
                                    fmt,
                                    &D2D_RECT_F {
                                        left: px,
                                        top: y + cy,
                                        right: px + comp_w + 40.0,
                                        bottom: y + cy + line_h,
                                    },
                                    brush,
                                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                                    DWRITE_MEASURING_MODE_NATURAL,
                                );
                            }
                        }
                    }
                }
            }

            dc.PopAxisAlignedClip();
            y += row_h;
            line_idx += 1;
        }

        dc.PopAxisAlignedClip();
    }

    unsafe fn draw_diff_pane(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        left_tab: &TabDoc,
        right_tab: &TabDoc,
        pane: &PaneRect,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let line_h = metrics.line_h;
        let pane_clip = D2D_RECT_F {
            left: pane.x,
            top: pane.y,
            right: pane.x + pane.w,
            bottom: pane.y + pane.h,
        };
        dc.PushAxisAlignedClip(&pane_clip, D2D1_ANTIALIAS_MODE_ALIASED);

        // Compare active tab against right_tab (or against its own saved snapshot if same tab).
        let right_eng = if left_tab.doc_id == right_tab.doc_id {
            if let Some(sid) = left_tab.history.saved_id() {
                left_tab
                    .history
                    .get(sid)
                    .map(|n| n.snapshot.clone())
                    .unwrap_or_else(|| right_tab.engine.clone())
            } else {
                right_tab.engine.clone()
            }
        } else {
            right_tab.engine.clone()
        };

        let rows = diff_engines(&right_eng, &left_tab.engine);
        let first_row = (left_tab.scroll_line.floor().max(0.0) as usize).min(rows.len().saturating_sub(1));
        let mut y = pane.y + 10.0;
        let (Some(mono), Some(small)) = (&self.mono_fmt, &self.mono_small_fmt) else {
            dc.PopAxisAlignedClip();
            return;
        };

        for row in rows.iter().skip(first_row) {
            if y >= pane.y + pane.h {
                break;
            }
            let num = row
                .right_line
                .or(row.left_line)
                .map(|n| format!("{}", n + 1))
                .unwrap_or_default();
            let prefix = match row.kind {
                DiffKind::Insert => "+",
                DiffKind::Delete => "-",
                DiffKind::Equal => " ",
            };
            let line_txt = format!("{prefix} {}", row.text);
            let u16: Vec<u16> = line_txt.encode_utf16().collect();
            let wrap_w = (pane.w - 64.0).max(80.0);
            if let Ok(layout) = self.dwrite.CreateTextLayout(&u16, mono, wrap_w, line_h) {
                let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                let row_h = measure_layout_height(&layout, line_h);
                match row.kind {
                    DiffKind::Insert => {
                        self.fill_rect(dc, brush, pane.x, y, pane.w, row_h, theme.diff_add_bg);
                        self.fill_rect(dc, brush, pane.x, y, 3.0, row_h, theme.diff_add_bar);
                    }
                    DiffKind::Delete => {
                        self.fill_rect(dc, brush, pane.x, y, pane.w, row_h, theme.diff_del_bg);
                        self.fill_rect(dc, brush, pane.x, y, 3.0, row_h, theme.diff_del_bar);
                    }
                    DiffKind::Equal => {}
                }
                if !num.is_empty() {
                    let wnum = to_wide_str(&num);
                    brush.SetColor(&theme.gutter_text);
                    dc.DrawText(
                        &wnum[..wnum.len().saturating_sub(1)],
                        small,
                        &D2D_RECT_F {
                            left: pane.x + 6.0,
                            top: y,
                            right: pane.x + 44.0,
                            bottom: y + line_h,
                        },
                        brush,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                brush.SetColor(&theme.text);
                dc.DrawTextLayout(
                    pt(pane.x + 54.0, y),
                    &layout,
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
                y += row_h;
            } else {
                y += line_h;
            }
        }
        dc.PopAxisAlignedClip();
    }

    fn get_or_build_layout(
        &mut self,
        dc: &ID2D1DeviceContext,
        tab: &TabDoc,
        line_idx: usize,
        wrap_w: f32,
        do_md: bool,
        in_fence: bool,
        hide_markers: bool,
        editorial_kind: u8,
        hide_u16: u32,
        task_done: Option<bool>,
        line_start_b: usize,
        line_end_b: usize,
    ) -> Option<(IDWriteTextLayout, Vec<u16>, bool)> {
        let task_done_k = match task_done {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        };
        let key = LayoutKey {
            tab_id_hash: u64::from_str_radix(&slate_core::path_hash_hex(&tab.doc_id), 16)
                .unwrap_or(0)
                ^ (line_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
            revision: tab.revision,
            line_idx,
            wrap_px_bits: wrap_w.round().to_bits(),
            font_bits: self.font_size.to_bits(),
            theme_id: self.theme.kind as u8,
            md_tint: do_md && !in_fence,
            hide_markers,
            editorial_kind,
            hide_u16,
            task_done: task_done_k,
        };
        if let Some(hit) = self.layout_cache.get(&key) {
            return Some(hit.clone());
        }
        let fmt = match editorial_kind {
            2 => self.md_h1_fmt.as_ref().or(self.mono_fmt.as_ref())?,
            3 => self.md_h2_fmt.as_ref().or(self.mono_fmt.as_ref())?,
            4 => self.md_h3_fmt.as_ref().or(self.mono_fmt.as_ref())?,
            1 => self.md_prose_fmt.as_ref().or(self.mono_fmt.as_ref())?,
            _ => self.mono_fmt.as_ref()?,
        };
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

        if do_md && !utf16.is_empty() {
            let spans = md_spans_for_line(&text, in_fence);
            if !spans.is_empty() {
                let theme = self.theme;
                for sp in spans {
                    let mut start = sp.utf16_start;
                    let mut len = sp
                        .utf16_len
                        .min((utf16.len() as u32).saturating_sub(start));
                    if len == 0 {
                        continue;
                    }
                    // In Clean Markdown mode, also hide the single space right after `#` heading markers.
                    if hide_markers && sp.kind == SpanKind::Marker {
                        let end_pos = (start + len) as usize;
                        if utf16.get(end_pos) == Some(&(b' ' as u16))
                            && text.trim_start().starts_with('#')
                        {
                            len += 1;
                        }
                    }
                    let range = DWRITE_TEXT_RANGE {
                        startPosition: start,
                        length: len,
                    };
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
                        SpanKind::Marker => {
                            if hide_markers {
                                unsafe {
                                    let _ = layout.SetFontSize(0.01, range);
                                }
                                D2D1_COLOR_F {
                                    a: 0.0,
                                    ..theme.md_marker
                                }
                            } else {
                                theme.md_marker
                            }
                        }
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
                    let _ = &mut start;
                    if let Ok(b) = unsafe { dc.CreateSolidColorBrush(&color, None) } {
                        unsafe {
                            let _ = layout.SetDrawingEffect(&b, range);
                        }
                    }
                }
            }
        }

        if editorial_kind == 1 && hide_markers {
            if hide_u16 > 0 {
                let len = hide_u16.min(utf16.len() as u32);
                let r = DWRITE_TEXT_RANGE { startPosition: 0, length: len };
                unsafe { let _ = layout.SetFontSize(0.01, r); }
                if let Ok(b) = unsafe { dc.CreateSolidColorBrush(&D2D1_COLOR_F { a: 0.0, ..self.theme.text }, None) } {
                    unsafe { let _ = layout.SetDrawingEffect(&b, r); }
                }
                if task_done == Some(true) && (utf16.len() as u32) > len {
                    let rest = DWRITE_TEXT_RANGE { startPosition: len, length: utf16.len() as u32 - len };
                    unsafe { let _ = layout.SetStrikethrough(true, rest); }
                    if let Ok(b) = unsafe { dc.CreateSolidColorBrush(&self.theme.text_muted, None) } {
                        unsafe { let _ = layout.SetDrawingEffect(&b, rest); }
                    }
                }
            }
            // Highlight [[WikiLinks]] smoothly in accent color
            let mut search_from = 0usize;
            while let Some(rel_o) = text[search_from..].find("[[") {
                let o = search_from + rel_o;
                if let Some(rel_c) = text[o + 2..].find("]]") {
                    let c = o + 2 + rel_c + 2;
                    let u_s = text[..o].encode_utf16().count() as u32;
                    let u_e = text[..c].encode_utf16().count() as u32;
                    let wr = DWRITE_TEXT_RANGE { startPosition: u_s, length: u_e.saturating_sub(u_s) };
                    unsafe { let _ = layout.SetUnderline(true, wr); }
                    if let Ok(b) = unsafe { dc.CreateSolidColorBrush(&self.theme.md_link, None) } {
                        unsafe { let _ = layout.SetDrawingEffect(&b, wr); }
                    }
                    search_from = c;
                } else {
                    break;
                }
            }
        }
        self.layout_cache
            .insert(key, (layout.clone(), utf16.clone(), truncated));
        Some((layout, utf16, truncated))
    }

    unsafe fn draw_range_rects(
        &self,
        dc: &ID2D1DeviceContext,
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
        if layout
            .HitTestTextRange(start_u16, len_u16, origin_x, origin_y, Some(&mut hits), &mut count)
            .is_ok()
        {
            brush.SetColor(&color);
            for h in &hits[..count as usize] {
                dc.FillRectangle(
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
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        width: f32,
        height: f32,
        tab: &TabDoc,
        ui: &UiSnapshot,
    ) {
        let theme = self.theme;
        let top = height - STATUSBAR_H;
        self.fill_rect(dc, brush, 0.0, top, width, STATUSBAR_H, theme.status_bg);
        self.fill_rect(dc, brush, 0.0, top, width, 1.0, theme.border);

        let Some(ref fmt) = self.ui_small_fmt else { return };
        let (ln, col) = tab.human_line_col();
        let mut left_parts = format!("Ln {ln}, Col {col}");
        if tab.caret_count() > 1 {
            left_parts.push_str(&format!("  ·  {} carets", tab.caret_count()));
        } else if let Some((ss, se)) = tab.selection_range() {
            left_parts.push_str(&format!("  ·  {} sel", se - ss));
        }
        if tab.ephemeral {
            left_parts.push_str("  ·  Ghost");
        }
        if ui.vault.voice_recording {
            left_parts.push_str(&format!("  ·  REC {:02}:{:02}", ui.vault.voice_secs / 60, ui.vault.voice_secs % 60));
        }
        if let Some(ref m) = ui.vault.active_note_meta {
            if tab.is_markdown && m.word_count > 0 {
                left_parts.push_str(&format!("  ·  {} words · {} min", m.word_count, m.reading_mins));
            }
        }
        if ui.macro_recording {
            left_parts.push_str("  ·  REC");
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
        self.draw_ui_text(
            dc,
            brush,
            fmt,
            &left_parts,
            14.0,
            top,
            420.0,
            height,
            if ui.macro_recording {
                theme.diff_del_bar
            } else if tab.ephemeral {
                theme.ghost_tint
            } else {
                theme.text_muted
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );

        let lines = tab.engine.line_count();
        let bytes = tab.engine.total_bytes_including_tail() as u64;
        let zoom_pct = ((ui.font_size / 14.0) * 100.0).round() as i32;

        let mut rx = width - 10.0;
        let mut items: Vec<(StatusAction, String, f32, bool)> = vec![
            (StatusAction::Help, "?".to_owned(), 24.0, false),
            (StatusAction::Theme, theme.kind.label().to_owned(), 58.0, false),
            (StatusAction::History, "History".to_owned(), 50.0, ui.history_open),
            (
                StatusAction::Split,
                match ui.split_mode {
                    SplitMode::Diff => "Diff".to_owned(),
                    _ => "Split".to_owned(),
                },
                42.0,
                ui.split_mode != SplitMode::None,
            ),
            (StatusAction::CleanMd, "Clean".to_owned(), 44.0, ui.clean_markdown),
            (StatusAction::Wrap, "Wrap".to_owned(), 42.0, ui.word_wrap),
            (StatusAction::Zoom, format!("{zoom_pct}%"), 42.0, false),
            (StatusAction::Eol, tab.line_ending.label().to_owned(), 38.0, false),
        ];
        if !ui.vault.related.is_empty() {
            items.push((
                StatusAction::RelatedChip,
                format!("Sprout · {}", ui.vault.related.len()),
                74.0,
                ui.vault.related_open,
            ));
        }
        for (act, label, w, active) in items {
            let x0 = rx - w;
            let hovered = ui.hover_status == Some(act);
            if active || hovered {
                self.fill_rounded(
                    dc,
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
            self.draw_ui_text(dc, brush, fmt, &label, x0, top, rx, height, col_t, DWRITE_TEXT_ALIGNMENT_CENTER);
            rx = x0;
        }

        let enc = if tab.has_bom { "UTF-8 BOM" } else { "UTF-8" };
        let stats = format!("{lines} ln  ·  {}  ·  {enc}", format_bytes(bytes));
        self.draw_ui_text(
            dc,
            brush,
            fmt,
            &stats,
            (rx - 220.0).max(200.0),
            top,
            rx - 10.0,
            height,
            theme.text_muted,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
        );
    }

    unsafe fn draw_history_drawer(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        tab: &TabDoc,
        ui: &UiSnapshot,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let x0 = metrics.history_x;
        let w = metrics.history_w;
        self.fill_rect(dc, brush, x0, metrics.editor_top, w, metrics.editor_h, theme.status_bg);
        self.fill_rect(dc, brush, x0, metrics.editor_top, 1.0, metrics.editor_h, theme.border);

        if let Some(ref fmt) = self.ui_bold_fmt {
            self.draw_ui_text(
                dc,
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
        dc.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
        if let Some(ref fmt) = self.ui_small_fmt {
            for (idx, e) in entries.iter().enumerate() {
                let ry = list_top + idx as f32 * row_h - ui.history_scroll;
                if ry + row_h < list_top || ry > metrics.editor_bottom {
                    continue;
                }
                let hovered = ui.history_hover == Some(e.id);
                if e.is_current || hovered {
                    self.fill_rounded(
                        dc,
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
                    dc.DrawLine(pt(dot_x - 8.0, dot_y), pt(dot_x, dot_y), brush, 1.0, None);
                }
                brush.SetColor(if e.is_current {
                    &theme.accent
                } else if e.saved {
                    &theme.md_code
                } else {
                    &theme.text_muted
                });
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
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
                    dc,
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
                    dc,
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
        dc.PopAxisAlignedClip();
    }

    unsafe fn draw_find_pill(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        ui: &UiSnapshot,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let [x, y, w, h] = metrics.find_rect;
        self.fill_rounded(dc, brush, x + 1.0, y + 4.0, w, h, 8.0, D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.28 });
        self.fill_rounded(dc, brush, x, y, w, h, 8.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, x, y, w, h, 8.0, theme.overlay_border, 1.0);

        let Some(ref fmt) = self.ui_fmt else { return };
        let Some(ref sfmt) = self.ui_small_fmt else { return };

        let q_w = w - 148.0;
        let q_x = x + 8.0;
        let q_y = y + 8.0;
        self.fill_rounded(dc, brush, q_x, q_y, q_w, 28.0, 5.0, theme.input_bg);
        self.stroke_rounded(
            dc,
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
        self.draw_ui_text(dc, brush, fmt, q_disp, q_x + 8.0, q_y, q_x + q_w - 50.0, q_y + 28.0, q_col, DWRITE_TEXT_ALIGNMENT_LEADING);

        let count_s = if ui.find.error.is_some() {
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
            self.draw_ui_text(dc, brush, sfmt, &count_s, q_x + q_w - 52.0, q_y, q_x + q_w - 6.0, q_y + 28.0, cc, DWRITE_TEXT_ALIGNMENT_TRAILING);
        }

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
                self.fill_rounded(dc, brush, bx, q_y + 2.0, bw, 24.0, 4.0, theme.accent_soft);
            }
            self.draw_ui_text(
                dc,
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
            self.fill_rounded(dc, brush, q_x, r_y, q_w, 28.0, 5.0, theme.input_bg);
            self.stroke_rounded(
                dc,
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
            self.draw_ui_text(dc, brush, fmt, r_disp, q_x + 8.0, r_y, q_x + q_w - 6.0, r_y + 28.0, r_col, DWRITE_TEXT_ALIGNMENT_LEADING);

            let one_x = q_x + q_w + 6.0;
            self.fill_rounded(dc, brush, one_x, r_y + 2.0, 62.0, 24.0, 4.0, theme.overlay_hover);
            self.draw_ui_text(dc, brush, sfmt, "Replace", one_x, r_y, one_x + 62.0, r_y + 28.0, theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);

            let all_x = one_x + 68.0;
            self.fill_rounded(dc, brush, all_x, r_y + 2.0, 60.0, 24.0, 4.0, theme.accent_soft);
            self.draw_ui_text(dc, brush, sfmt, "All", all_x, r_y, all_x + 60.0, r_y + 28.0, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }

    unsafe fn draw_goto_pill(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        width: f32,
        ui: &UiSnapshot,
    ) {
        let theme = self.theme;
        let w = 220.0;
        let h = 44.0;
        let x = (width - w) * 0.5;
        let y = TITLEBAR_H + 14.0;
        self.fill_rounded(dc, brush, x + 1.0, y + 4.0, w, h, 8.0, D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.28 });
        self.fill_rounded(dc, brush, x, y, w, h, 8.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, x, y, w, h, 8.0, theme.overlay_border, 1.0);
        self.fill_rounded(dc, brush, x + 8.0, y + 8.0, w - 16.0, 28.0, 5.0, theme.input_bg);
        self.stroke_rounded(dc, brush, x + 8.0, y + 8.0, w - 16.0, 28.0, 5.0, theme.accent, 1.0);
        if let Some(ref fmt) = self.ui_fmt {
            let txt = if ui.overlay_input.is_empty() { "Line number" } else { &ui.overlay_input };
            let col = if ui.overlay_input.is_empty() { theme.text_muted } else { theme.text };
            self.draw_ui_text(dc, brush, fmt, txt, x + 16.0, y + 8.0, x + w - 16.0, y + 36.0, col, DWRITE_TEXT_ALIGNMENT_LEADING);
        }
    }

    unsafe fn draw_palette(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        width: f32,
        ui: &UiSnapshot,
        tab_mode: bool,
        tabs: &[TabDoc],
    ) {
        let theme = self.theme;
        let q_low = ui.overlay_input.trim().to_ascii_lowercase();
        let tab_rows: Vec<(usize, String, String)> = if tab_mode {
            tabs.iter()
                .enumerate()
                .filter(|(_, t)| {
                    q_low.is_empty() || t.title.to_ascii_lowercase().contains(&q_low)
                })
                .map(|(i, t)| {
                    let tag = if t.ephemeral {
                        "Ghost"
                    } else if t.is_dirty() {
                        "Modified"
                    } else {
                        "Saved"
                    };
                    (i, t.title.clone(), tag.to_owned())
                })
                .collect()
        } else {
            Vec::new()
        };
        let cmd_items = if tab_mode {
            Vec::new()
        } else {
            filter_palette(&ui.overlay_input)
        };
        let total = if tab_mode { tab_rows.len() } else { cmd_items.len() };
        let visible = total.min(8);
        let w = 460.0f32.min(width - 40.0);
        let row_h = 30.0;
        let h = 48.0 + visible as f32 * row_h + 6.0;
        let x = (width - w) * 0.5;
        let y = TITLEBAR_H + 22.0;

        self.fill_rounded(dc, brush, x + 2.0, y + 8.0, w, h, 10.0, D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.36 });
        self.fill_rounded(dc, brush, x, y, w, h, 10.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, x, y, w, h, 10.0, theme.overlay_border, 1.0);

        self.fill_rounded(dc, brush, x + 10.0, y + 10.0, w - 20.0, 30.0, 6.0, theme.input_bg);
        self.stroke_rounded(dc, brush, x + 10.0, y + 10.0, w - 20.0, 30.0, 6.0, theme.accent, 1.0);

        if let Some(ref fmt) = self.ui_fmt {
            let ph = if tab_mode { "Switch tab…" } else { "Command…" };
            let txt = if ui.overlay_input.is_empty() { ph } else { &ui.overlay_input };
            let col = if ui.overlay_input.is_empty() { theme.text_muted } else { theme.text };
            self.draw_ui_text(dc, brush, fmt, txt, x + 20.0, y + 10.0, x + w - 20.0, y + 40.0, col, DWRITE_TEXT_ALIGNMENT_LEADING);
        }

        let start = if ui.palette_selected >= visible && visible > 0 {
            ui.palette_selected + 1 - visible
        } else {
            0
        };
        if let (Some(fmt), Some(sfmt)) = (&self.ui_fmt, &self.ui_small_fmt) {
            for slot in 0..visible {
                let real_idx = start + slot;
                let ry = y + 48.0 + slot as f32 * row_h;
                if real_idx == ui.palette_selected {
                    self.fill_rounded(dc, brush, x + 8.0, ry + 1.0, w - 16.0, row_h - 2.0, 5.0, theme.accent_soft);
                }
                let (label, right_hint): (&str, &str) = if tab_mode {
                    (&tab_rows[real_idx].1, &tab_rows[real_idx].2)
                } else {
                    (cmd_items[real_idx].label, cmd_items[real_idx].shortcut)
                };
                self.draw_ui_text(
                    dc,
                    brush,
                    fmt,
                    label,
                    x + 20.0,
                    ry,
                    x + w - 120.0,
                    ry + row_h,
                    if real_idx == ui.palette_selected { theme.text } else { theme.text_muted },
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                if !right_hint.is_empty() {
                    self.draw_ui_text(
                        dc,
                        brush,
                        sfmt,
                        right_hint,
                        x + w - 120.0,
                        ry,
                        x + w - 18.0,
                        ry + row_h,
                        theme.gutter_active,
                        DWRITE_TEXT_ALIGNMENT_TRAILING,
                    );
                }
            }
        }
    }

    unsafe fn draw_shortcuts_card(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        width: f32,
        height: f32,
    ) {
        let theme = self.theme;
        let rows: [(&str, &str); 18] = [
            ("Ctrl+N / Shift+N", "New / Ghost tab"),
            ("Ctrl+O / S", "Open / Save"),
            ("Ctrl+W / Shift+A", "Close / Switch tab"),
            ("Ctrl+\\ / Alt+D", "Split / Diff split"),
            ("Ctrl+F / H", "Find / Replace"),
            ("Ctrl+D / Alt+Click", "Multi-cursor"),
            ("Alt+Shift+↑ / ↓", "Column cursors"),
            ("Ctrl+Shift+[ / ]", "Fold / Unfold"),
            ("Ctrl+F2 / F2", "Bookmark"),
            ("Ctrl+Shift+R", "Record / Stop macro"),
            ("Ctrl+Alt+R", "Play macro"),
            ("Ctrl+Alt+M", "Clean Markdown"),
            ("Ctrl+P / G", "Palette / Go line"),
            ("Ctrl+Alt+H", "History tree"),
            ("Alt+Z / Shift+T", "Wrap / Theme"),
            ("Ctrl+Z / Y", "Undo / Redo"),
            ("Ctrl+= / - / 0", "Zoom"),
            ("slate mcp", "MCP 2026-07-28"),
        ];
        let w = 520.0f32.min(width - 40.0);
        let h = 290.0;
        let x = (width - w) * 0.5;
        let y = (height - h) * 0.5;
        self.fill_rounded(dc, brush, x + 2.0, y + 8.0, w, h, 10.0, D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.40 });
        self.fill_rounded(dc, brush, x, y, w, h, 10.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, x, y, w, h, 10.0, theme.overlay_border, 1.0);

        if let (Some(bfmt), Some(sfmt)) = (&self.ui_bold_fmt, &self.ui_small_fmt) {
            self.draw_ui_text(dc, brush, bfmt, "Shortcuts", x + 18.0, y + 10.0, x + w - 18.0, y + 34.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
            let col_w = (w - 36.0) * 0.5;
            for (i, (key, desc)) in rows.iter().enumerate() {
                let col = (i / 9) as f32;
                let row = (i % 9) as f32;
                let rx = x + 18.0 + col * (col_w + 8.0);
                let ry = y + 40.0 + row * 26.0;
                self.draw_ui_text(dc, brush, sfmt, key, rx, ry, rx + 114.0, ry + 24.0, theme.accent, DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_ui_text(dc, brush, sfmt, desc, rx + 114.0, ry, rx + col_w, ry + 24.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
            }
        }
    }

    unsafe fn draw_conflict_chip(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        let w = 236.0;
        let h = 30.0;
        let x = metrics.history_x - w - 18.0;
        let y = metrics.editor_bottom - h - 12.0;
        self.fill_rounded(dc, brush, x, y, w, h, 6.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, x, y, w, h, 6.0, theme.warn, 1.0);
        if let Some(ref fmt) = self.ui_small_fmt {
            self.draw_ui_text(dc, brush, fmt, "Changed on disk", x + 10.0, y, x + 120.0, y + h, theme.warn, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.fill_rounded(dc, brush, x + 124.0, y + 5.0, 52.0, 20.0, 4.0, theme.accent_soft);
            self.draw_ui_text(dc, brush, fmt, "Reload", x + 124.0, y, x + 176.0, y + h, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
            self.fill_rounded(dc, brush, x + 182.0, y + 5.0, 46.0, 20.0, 4.0, theme.overlay_hover);
            self.draw_ui_text(dc, brush, fmt, "Keep", x + 182.0, y, x + 228.0, y + h, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }

    unsafe fn draw_toast(
        &self,
        dc: &ID2D1DeviceContext,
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
        self.fill_rounded(dc, brush, x, y, w, h, 14.0, D2D1_COLOR_F { a: theme.overlay_bg.a * a, ..theme.overlay_bg });
        self.stroke_rounded(dc, brush, x, y, w, h, 14.0, D2D1_COLOR_F { a, ..theme.overlay_border }, 1.0);
        if let Some(ref fmt) = self.ui_small_fmt {
            self.draw_ui_text(dc, brush, fmt, msg, x, y, x + w, y + h, D2D1_COLOR_F { a, ..theme.text }, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }

    pub fn hit_test_editor_dip(
        &mut self,
        x: f32,
        y: f32,
        pane_idx: u8,
        tab: &TabDoc,
        ui: &UiSnapshot,
    ) -> usize {
        let metrics = self.last_metrics;
        let pane = if pane_idx == 1 {
            metrics.secondary.unwrap_or(metrics.primary)
        } else {
            metrics.primary
        };
        let line_h = metrics.line_h;
        let total_lines = tab.engine.line_count().max(1);
        let editorial_mode = pane_idx == 0 && ui.clean_markdown && tab.is_markdown && ui.split_mode == SplitMode::None;
        let fm_skip = if editorial_mode {
            let head_len = tab.engine.len_bytes().min(2048);
            let head = tab.engine.slice_to_string(0, head_len);
            frontmatter_body_start_line(&head)
        } else {
            0
        };
        let total_vrows = tab.display.total_visual_rows(&tab.engine).max(1);
        let first_vrow = (tab.scroll_line.floor().max(0.0) as usize).min(total_vrows - 1);
        let (mut line_idx, skip_sub) = tab.display.visual_row_to_logical(first_vrow);
        if line_idx < fm_skip {
            line_idx = fm_skip;
        }
        line_idx = line_idx.min(total_lines - 1);
        let sub_offset = (tab.scroll_line.fract() as f32 + skip_sub as f32) * line_h;

        let mut cur_y = pane.y + if editorial_mode { 28.0 } else { 10.0 } - sub_offset;
        let mut clicked_line = line_idx;
        let mut clicked_y = cur_y;

        while line_idx < total_lines {
            if tab.display.is_line_hidden(line_idx) {
                line_idx += 1;
                continue;
            }
            let row_h = if !ui.word_wrap {
                line_h
            } else if let Some(gpu) = self.gpu.take() {
                let ls = tab.engine.line_start_byte(line_idx);
                let le = tab.engine.line_end_byte(line_idx, false);
                let (caret_l, _) = tab.engine.byte_to_line_col(tab.cursor);
                let hide = ui.clean_markdown && line_idx != caret_l;
                let h = if let Some((layout, _, _)) = self.get_or_build_layout(
                    &gpu.dc,
                    tab,
                    line_idx,
                    pane.text_area_w,
                    false,
                    false,
                    hide,
                    0,
                    0,
                    None,
                    ls,
                    le,
                ) {
                    measure_layout_height(&layout, line_h)
                } else {
                    line_h
                };
                self.gpu = Some(gpu);
                h
            } else {
                line_h
            };
            clicked_line = line_idx;
            clicked_y = cur_y;
            if y < cur_y + row_h || line_idx + 1 >= total_lines {
                break;
            }
            cur_y += row_h;
            line_idx += 1;
        }

        let ls = tab.engine.line_start_byte(clicked_line);
        let le = tab.engine.line_end_byte(clicked_line, false);
        let text_origin_x = pane.text_x - if ui.word_wrap { 0.0 } else { tab.scroll_x };
        let rel_x = (x - text_origin_x).max(0.0);
        let rel_y = if ui.word_wrap {
            (y - clicked_y).max(0.0)
        } else {
            line_h * 0.5
        };

        if let Some(gpu) = self.gpu.take() {
            let wrap_w = if ui.word_wrap { pane.text_area_w } else { 0.0 };
            let (caret_l, _) = tab.engine.byte_to_line_col(tab.cursor);
            let hide = ui.clean_markdown && clicked_line != caret_l;
            let res = self.get_or_build_layout(&gpu.dc, tab, clicked_line, wrap_w, false, false, hide, 0, 0, None, ls, le);
            self.gpu = Some(gpu);
            if let Some((layout, utf16, _)) = res {
                let mut trailing = windows::core::BOOL(0);
                let mut inside = windows::core::BOOL(0);
                let mut hm = DWRITE_HIT_TEST_METRICS::default();
                if unsafe { layout.HitTestPoint(rel_x, rel_y, &mut trailing, &mut inside, &mut hm) }.is_ok() {
                    let u16_pos = (hm.textPosition + if trailing.as_bool() { hm.length } else { 0 }).min(utf16.len() as u32);
                    return tab.engine.line_utf16_to_byte(clicked_line, u16_pos as usize);
                }
            }
        }
        ls
    }

    pub fn caret_visual_x(&mut self, tab: &TabDoc, byte_pos: usize, ui: &UiSnapshot) -> f32 {
        let (line_idx, col_b) = tab.engine.byte_to_line_col(byte_pos);
        let ls = tab.engine.line_start_byte(line_idx);
        let le = tab.engine.line_end_byte(line_idx, false);
        let prefix = tab
            .engine
            .slice_bytes(ls, ls + col_b.min(le - ls));
        let u16_pos = String::from_utf8_lossy(&prefix).encode_utf16().count() as u32;
        if let Some(gpu) = self.gpu.take() {
            let wrap_w = if ui.word_wrap {
                self.last_metrics.primary.text_area_w
            } else {
                0.0
            };
            let res = self.get_or_build_layout(&gpu.dc, tab, line_idx, wrap_w, false, false, false, 0, 0, None, ls, le);
            self.gpu = Some(gpu);
            if let Some((layout, utf16, _)) = res {
                let mut cx = 0.0f32;
                let mut cy = 0.0f32;
                let mut hm = DWRITE_HIT_TEST_METRICS::default();
                if unsafe {
                    layout.HitTestTextPosition(
                        u16_pos.min(utf16.len() as u32),
                        false,
                        &mut cx,
                        &mut cy,
                        &mut hm,
                    )
                }
                .is_ok()
                {
                    return cx;
                }
            }
        }
        col_b as f32 * self.font_size * 0.6
    }

    pub fn hit_test_chrome(
        &self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        tabs: &[TabDoc],
        ui: &UiSnapshot,
    ) -> HitRegion {
        let m = self.last_metrics;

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
                    for (bw, reg) in [
                        (26.0, HitRegion::FindCase),
                        (26.0, HitRegion::FindRegex),
                        (24.0, HitRegion::FindPrev),
                        (24.0, HitRegion::FindNext),
                        (24.0, HitRegion::FindClose),
                    ] {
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
        } else if matches!(ui.overlay, OverlayKind::Palette | OverlayKind::TabSwitcher) {
            let q_low = ui.overlay_input.trim().to_ascii_lowercase();
            let count = if ui.overlay == OverlayKind::TabSwitcher {
                tabs.iter()
                    .filter(|t| q_low.is_empty() || t.title.to_ascii_lowercase().contains(&q_low))
                    .count()
            } else {
                filter_palette(&ui.overlay_input).len()
            };
            let visible = count.min(8);
            let pw = 460.0f32.min(width - 40.0);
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

        if let Some(hit) = self.hit_test_vault(x, y, width, height, ui) {
            return hit;
        }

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
            if m.tab_overflow && x >= 8.0 + VAULT_TOGGLE_W && x < m.tab_left_start {
                return HitRegion::TabScrollLeft;
            }
            if m.tab_overflow {
                let rx = m.new_tab_x - NAV_ARROW_W - 4.0;
                if x >= rx && x < rx + NAV_ARROW_W {
                    return HitRegion::TabScrollRight;
                }
            }
            let mut tx = m.tab_left_start;
            for slot in 0..m.tab_count_drawn {
                let idx = m.tab_indices[slot];
                let tw = m.tab_widths[slot];
                if x >= tx && x <= tx + tw && y >= 5.0 {
                    let cx = tx + tw - 15.0;
                    if (x - cx).abs() <= 10.0 && (y - 21.0).abs() <= 10.0 {
                        return HitRegion::TabClose(idx);
                    }
                    return HitRegion::Tab(idx);
                }
                tx += tw + 2.0;
            }
            if x >= m.new_tab_x && x <= m.new_tab_x + 26.0 && y >= 6.0 && y <= 30.0 {
                return HitRegion::NewTab;
            }
            if x >= m.new_ghost_x && x <= m.new_ghost_x + 26.0 && y >= 6.0 && y <= 30.0 {
                return HitRegion::NewGhostTab;
            }
            return HitRegion::DragBar;
        }

        if y >= height - STATUSBAR_H {
            if x <= 140.0 {
                return HitRegion::Status(StatusAction::LineCol);
            }
            let mut rx = width - 10.0;
            let mut status_hits: Vec<(StatusAction, f32)> = vec![
                (StatusAction::Help, 24.0),
                (StatusAction::Theme, 58.0),
                (StatusAction::History, 50.0),
                (StatusAction::Split, 42.0),
                (StatusAction::CleanMd, 44.0),
                (StatusAction::Wrap, 42.0),
                (StatusAction::Zoom, 42.0),
                (StatusAction::Eol, 38.0),
            ];
            if !ui.vault.related.is_empty() {
                status_hits.push((StatusAction::RelatedChip, 74.0));
            }
            for (act, w) in status_hits {
                let x0 = rx - w;
                if x >= x0 && x <= rx {
                    return HitRegion::Status(act);
                }
                rx = x0;
            }
            return HitRegion::None;
        }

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

        if m.has_scrollbar && x >= m.scrollbar_x && x <= m.history_x {
            return HitRegion::Scrollbar;
        }

        if ui.split_mode != SplitMode::None && (x - m.splitter_x).abs() <= 4.0 {
            return HitRegion::Splitter;
        }

        if let Some(sec) = m.secondary {
            if x >= sec.x {
                if ui.line_numbers && x <= sec.x + sec.gutter_w {
                    return HitRegion::Gutter(1);
                }
                return HitRegion::EditorPane(1);
            }
        }

        if ui.line_numbers && m.primary.gutter_w > 0.0 && x >= m.primary.x && x <= m.primary.x + m.primary.gutter_w {
            // Check fold chevron hit on primary pane.
            if x >= m.primary.x + m.primary.gutter_w - 15.0 {
                let line_h = m.line_h;
                let total_v = active.display.total_visual_rows(&active.engine).max(1);
                let first_v = (active.scroll_line.floor().max(0.0) as usize).min(total_v - 1);
                let (l0, skip) = active.display.visual_row_to_logical(first_v);
                let sub = (active.scroll_line.fract() as f32 + skip as f32) * line_h;
                let vrow_offset = ((y - (m.primary.y + 10.0 - sub)) / line_h).floor().max(0.0) as usize;
                let (line_hit, _) = active.display.visual_row_to_logical(first_v + vrow_offset);
                let _ = l0;
                return HitRegion::GutterFold(0, line_hit);
            }
            return HitRegion::Gutter(0);
        }

        HitRegion::EditorPane(0)
    }

    pub(crate) unsafe fn fill_rect(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: D2D1_COLOR_F,
    ) {
        brush.SetColor(&color);
        dc.FillRectangle(&D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }, brush);
    }

    pub(crate) unsafe fn fill_rounded(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        color: D2D1_COLOR_F,
    ) {
        brush.SetColor(&color);
        dc.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
                radiusX: r,
                radiusY: r,
            },
            brush,
        );
    }

    pub(crate) unsafe fn stroke_rounded(
        &self,
        dc: &ID2D1DeviceContext,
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
        dc.DrawRoundedRectangle(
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

    pub(crate) unsafe fn draw_x_icon(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        cx: f32,
        cy: f32,
        r: f32,
        color: D2D1_COLOR_F,
        stroke: f32,
    ) {
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        brush.SetColor(&color);
        dc.DrawLine(pt(cx - r, cy - r), pt(cx + r, cy + r), brush, stroke, None);
        dc.DrawLine(pt(cx + r, cy - r), pt(cx - r, cy + r), brush, stroke, None);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
    }

    pub(crate) unsafe fn draw_ui_text(
        &self,
        dc: &ID2D1DeviceContext,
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
        dc.DrawText(
            &w[..w.len().saturating_sub(1)],
            fmt,
            &D2D_RECT_F { left, top, right, bottom },
            brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

unsafe fn bind_swapchain_target(
    dc: &ID2D1DeviceContext,
    swap_chain: &IDXGISwapChain1,
    dpi: f32,
) -> windows::core::Result<ID2D1Bitmap1> {
    unsafe {
        let surf: IDXGISurface = swap_chain.GetBuffer(0)?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: ManuallyDrop::new(None),
        };
        let bmp = dc.CreateBitmapFromDxgiSurface(&surf, Some(&props))?;
        dc.SetTarget(&bmp);
        dc.SetDpi(dpi, dpi);
        Ok(bmp)
    }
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
                let ellipsis = dwrite.CreateEllipsisTrimmingSign(&f).ok();
                let _ = f.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    },
                    ellipsis.as_ref(),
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
