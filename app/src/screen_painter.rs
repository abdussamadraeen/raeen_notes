use std::cell::RefCell;
use std::collections::{hash_map::DefaultHasher, HashMap};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[inline]
pub(crate) fn parse_hex_color(s: &str) -> Option<D2D1_COLOR_F> {
    let trimmed = s.trim();
    if trimmed.len() == 7 && trimmed.starts_with('#') {
        let val = u32::from_str_radix(&trimmed[1..], 16).ok()?;
        Some(hex(val, 1.0))
    } else {
        None
    }
}

#[inline]
pub(crate) fn with_alpha(c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a }
}

use slate_core::{
    frontmatter_body_start_line, parse_media_attrs, parse_media_embed, split_align_comment,
    strip_inline_rich, table_col_alignments, MediaAlign, RichSpanStyle, SpanKind,
    StrippedRichText, TextAlign,
};
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Bitmap1, ID2D1BitmapBrush1, ID2D1Device,
    ID2D1DeviceContext, ID2D1Factory, ID2D1Factory1, ID2D1LinearGradientBrush,
    ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_BRUSH_PROPERTIES1,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_BRUSH_PROPERTIES, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_EXTEND_MODE_WRAP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_GAMMA_2_2, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_INTERPOLATION_MODE_LINEAR, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_ROUNDED_RECT,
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
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_HIT_TEST_METRICS,
    DWRITE_LINE_SPACING_METHOD_UNIFORM, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_JUSTIFIED,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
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
    ImageAction, LayoutMetrics, OverlayKind, PaneRect, PopoverKind, SplitMode, StatusAction,
    TabDoc, UiSnapshot, VaultView,
};
use crate::icons::{draw_icon, IconKind};
use crate::ink_store::{load_ink_strokes, InkStroke};
use crate::media_store::{
    decode_image_bytes_pbgra, decode_image_pbgra, is_supported_image_ext, is_table_separator,
    parse_numbered_prefix,
    resolve_note_asset,
};
use crate::note_chrome::{active_folder_label, ACTION_BAR_H};
use crate::theme::{get_theme, hex, Theme, ThemeKind};
use crate::vault_painter::{sidebar_dims, VAULT_TOGGLE_W};

pub const MAX_RENDER_LINE_BYTES: usize = 32 * 1024;
const CAPTION_BTN_W: f32 = 44.0;
const NEW_TAB_W: f32 = 28.0;
const NAV_ARROW_W: f32 = 22.0;
const TITLEBAR_H: f32 = 38.0;
const STATUSBAR_H: f32 = 24.0;
const MAX_RICH_DOC_LINES: usize = 4000;

#[inline]
pub(crate) const fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

#[derive(Clone)]
pub(crate) struct TableCellLayout {
    pub raw_start_u16: usize,
    pub raw_end_u16: usize,
    pub raw_outer_end_u16: usize,
    pub disp_u16: Vec<u16>,
    pub disp_u16_len: usize,
    pub disp_to_raw_u16: Vec<u16>,
    pub raw_to_disp_u16: Vec<u16>,
    pub highlight_ranges: Vec<(u32, u32)>,
    pub align: TextAlign,
    pub layout: Option<IDWriteTextLayout>,
}

#[derive(Clone)]
pub(crate) enum BlockKind {
    Blank,
    H1,
    H2,
    H3,
    H4,
    H5,
    H6,
    Prose,
    Bullet,
    Numbered { num: usize },
    Task { done: bool },
    Quote { callout: u8 }, // 0=quote, 1=note/tip, 2=warn/caution
    CodeLine { is_fence_delim: bool, is_opening: bool, lang: String },
    TableSep,
    TableRow { is_header: bool, cells: Vec<TableCellLayout> },
    Divider,
    Image {
        path: PathBuf,
        align: MediaAlign,
        alt: String,
        w: f32,
        h: f32,
        natural_w: u32,
        natural_h: u32,
    },
    MissingImage {
        label: String,
    },
    Sketch { path: PathBuf, h: f32 },
    Audio { path: PathBuf, label: String },
}

#[derive(Clone)]
pub(crate) struct VisualBlock {
    pub line_idx: usize,
    pub line_start_b: usize,
    pub line_end_b: usize,
    pub y_top: f32,
    pub height: f32,
    pub text_x_rel: f32,
    pub marker_x_rel: f32,
    pub align: TextAlign,
    pub kind: BlockKind,
    pub disp_u16: Vec<u16>,
    pub disp_to_raw_u16: Vec<u16>,
    pub raw_to_disp_u16: Vec<u16>,
    pub disp_u16_len: usize,
    pub highlight_ranges: Vec<(u32, u32)>,
    pub layout: Option<IDWriteTextLayout>,
}

#[derive(Clone)]
struct CachedRichLine {
    raw_text: String,
    trim_bytes: usize,
    max_w_bits: u32,
    font_bits: u32,
    kind_tag: u8,
    align: TextAlign,
    flags_mask: u8,
    theme_id: u8,
    disp_u16: Vec<u16>,
    disp_to_raw_u16: Vec<u16>,
    raw_to_disp_u16: Vec<u16>,
    disp_u16_len: usize,
    highlight_ranges: Vec<(u32, u32)>,
    words: usize,
    height: f32,
    layout: Option<IDWriteTextLayout>,
}

#[derive(Clone, PartialEq)]
struct DocCacheKey {
    doc_id: String,
    revision: u64,
    wrap_w_bits: u32,
    font_bits: u32,
    theme_id: u8,
    encrypted: bool,
}

#[derive(Clone)]
pub(crate) struct RichDocLayout {
    key: DocCacheKey,
    pub blocks: Vec<VisualBlock>,
    pub total_h: f32,
    pub encrypted: bool,
    pub word_count: usize,
}

pub(crate) enum RichHitResult {
    SelectionFmt { btn: u8 },
    TextByte { byte_pos: usize },
    TaskCheckbox { line_idx: usize },
    Image { line_idx: usize, path: PathBuf },
    ImageHandle { line_idx: usize, handle: u8 },
    ImageToolbar { line_idx: usize, action: ImageAction },
    ImageCaptionClick { line_idx: usize },
    TableAddRow { line_idx: usize },
    TableAddCol { line_idx: usize },
    CodeCopy { line_idx: usize },
    Sketch { line_idx: usize, path: PathBuf },
    Audio { path: PathBuf },
}

#[inline]
pub(crate) fn dwrite_align_for(align: TextAlign) -> DWRITE_TEXT_ALIGNMENT {
    match align {
        TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
        TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
        TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        TextAlign::Justify => DWRITE_TEXT_ALIGNMENT_JUSTIFIED,
    }
}

#[inline]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn measure_u16_ws_width(
    dwrite: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    ws_u16: &[u16],
    default_h: f32,
) -> f32 {
    if ws_u16.is_empty() {
        return 0.0;
    }
    if let Ok(tmp) = dwrite.CreateTextLayout(ws_u16, fmt, 100_000.0, default_h.max(16.0)) {
        let _ = tmp.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let _ = tmp.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let mut tm = DWRITE_TEXT_METRICS::default();
        if tmp.GetMetrics(&mut tm).is_ok() {
            return tm.widthIncludingTrailingWhitespace;
        }
    }
    ws_u16.len() as f32 * 4.5
}

/// Authoritative DirectWrite caret coordinate solver handling trailing spaces/tabs cleanly
/// across Left, Center, Right, Justify, Rich Clean, Source, and PDF text boxes.
#[allow(unsafe_op_in_unsafe_fn)]
pub(crate) unsafe fn layout_caret_metrics(
    dwrite: &IDWriteFactory,
    fmt: Option<&IDWriteTextFormat>,
    layout: &IDWriteTextLayout,
    text_u16: &[u16],
    caret_u16: usize,
    max_w: f32,
    align: DWRITE_TEXT_ALIGNMENT,
    default_h: f32,
) -> (f32, f32, f32) {
    let pos = caret_u16.min(text_u16.len());
    let mut cx = 0.0f32;
    let mut cy = 0.0f32;
    let mut hm = DWRITE_HIT_TEST_METRICS::default();
    if layout
        .HitTestTextPosition(pos as u32, false, &mut cx, &mut cy, &mut hm)
        .is_err()
    {
        return (0.0, 0.0, default_h);
    }
    let mut ch = hm.height.max(default_h.min(15.0));
    let mut non_ws_end = text_u16.len();
    while non_ws_end > 0 && matches!(text_u16[non_ws_end - 1], 0x0020 | 0x0009) {
        non_ws_end -= 1;
    }
    if pos > non_ws_end {
        let mut ax = cx;
        let mut ay = cy;
        let mut ahm = hm;
        if layout
            .HitTestTextPosition(non_ws_end as u32, false, &mut ax, &mut ay, &mut ahm)
            .is_ok()
        {
            ch = ahm.height.max(ch);
            if (cx - ax).abs() < 0.75 && align != DWRITE_TEXT_ALIGNMENT_TRAILING {
                let ws_w = if let Some(f) = fmt {
                    measure_u16_ws_width(dwrite, f, &text_u16[non_ws_end..pos], ch)
                } else {
                    (pos - non_ws_end) as f32 * 4.5
                };
                cx = ax + ws_w;
                cy = ay;
                if max_w > 0.0 && max_w < 50_000.0 {
                    cx = cx.min((max_w - 2.0).max(0.0));
                }
            }
        }
    }
    (cx, cy, ch)
}

/// Authoritative DirectWrite point hit-test handling clicks inside/after trailing whitespace.
#[allow(unsafe_op_in_unsafe_fn)]
pub(crate) unsafe fn hit_test_layout_point_with_ws(
    dwrite: &IDWriteFactory,
    fmt: Option<&IDWriteTextFormat>,
    layout: &IDWriteTextLayout,
    text_u16: &[u16],
    rel_x: f32,
    rel_y: f32,
    align: DWRITE_TEXT_ALIGNMENT,
    default_h: f32,
) -> usize {
    let mut trailing = windows::core::BOOL(0);
    let mut inside = windows::core::BOOL(0);
    let mut hm = DWRITE_HIT_TEST_METRICS::default();
    if layout
        .HitTestPoint(rel_x, rel_y, &mut trailing, &mut inside, &mut hm)
        .is_err()
    {
        return 0;
    }
    let base_pos = (hm.textPosition + if trailing.as_bool() { hm.length } else { 0 })
        .min(text_u16.len() as u32) as usize;
    let mut non_ws_end = text_u16.len();
    while non_ws_end > 0 && matches!(text_u16[non_ws_end - 1], 0x0020 | 0x0009) {
        non_ws_end -= 1;
    }
    if base_pos >= non_ws_end && non_ws_end < text_u16.len() && align != DWRITE_TEXT_ALIGNMENT_TRAILING {
        let mut ax = 0.0f32;
        let mut ay = 0.0f32;
        let mut ahm = DWRITE_HIT_TEST_METRICS::default();
        if layout
            .HitTestTextPosition(non_ws_end as u32, false, &mut ax, &mut ay, &mut ahm)
            .is_ok()
        {
            let lh = ahm.height.max(default_h.min(15.0));
            if rel_y >= ay - 4.0 && rel_y <= ay + lh + 6.0 && rel_x > ax {
                if let Some(f) = fmt {
                    let target_dx = rel_x - ax;
                    let ws_slice = &text_u16[non_ws_end..];
                    if let Ok(ws_layout) = dwrite.CreateTextLayout(ws_slice, f, 100_000.0, lh.max(12.0)) {
                        let _ = ws_layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                        let mut tr = windows::core::BOOL(0);
                        let mut inside = windows::core::BOOL(0);
                        let mut whm = DWRITE_HIT_TEST_METRICS::default();
                        if ws_layout.HitTestPoint(target_dx, lh * 0.5, &mut tr, &mut inside, &mut whm).is_ok() {
                            let step = (whm.textPosition + if tr.as_bool() { whm.length } else { 0 }) as usize;
                            return (non_ws_end + step).min(text_u16.len());
                        }
                    }
                }
                return text_u16.len();
            }
        }
    }
    base_pos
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
    md_heading_brush: ID2D1SolidColorBrush,
    md_muted_brush: ID2D1SolidColorBrush,
    md_text_brush: ID2D1SolidColorBrush,
    md_code_brush: ID2D1SolidColorBrush,
    md_link_brush: ID2D1SolidColorBrush,
    md_marker_brush: ID2D1SolidColorBrush,
    md_quote_brush: ID2D1SolidColorBrush,
    md_fence_brush: ID2D1SolidColorBrush,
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
    line_spacing: f32,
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
    md_h4_fmt: Option<IDWriteTextFormat>,
    md_h5_fmt: Option<IDWriteTextFormat>,
    md_h6_fmt: Option<IDWriteTextFormat>,
    layout_cache: HashMap<LayoutKey, (IDWriteTextLayout, Vec<u16>, bool)>,
    rich_line_cache: HashMap<u64, CachedRichLine>,
    pub(crate) rich_doc: Option<Rc<RichDocLayout>>,
    sticky_trail_cache: Option<(String, u64, usize, Vec<slate_core::OutlineHeading>)>,
    pub(crate) sticky_hits: Vec<([f32; 4], usize)>,
    pub(crate) fold_hits: Vec<([f32; 4], usize)>,
    image_cache: HashMap<PathBuf, Option<(ID2D1Bitmap1, u32, u32)>>,
    app_logo: Option<(ID2D1Bitmap1, u32, u32)>,
    sketch_cache: HashMap<PathBuf, Vec<InkStroke>>,
    pdf_page_cache: HashMap<(String, u32, u32), (ID2D1Bitmap1, u32, u32)>,
    linear_grad_cache: RefCell<HashMap<u64, ID2D1LinearGradientBrush>>,
    spectrum_bmp: RefCell<Option<ID2D1Bitmap1>>,
    hue_bmp: RefCell<Option<ID2D1Bitmap1>>,
    checker_bmp: RefCell<Option<(ID2D1Bitmap1, ID2D1BitmapBrush1)>>,
    pdf_text_fmts: RefCell<HashMap<u32, IDWriteTextFormat>>,
    pub last_metrics: LayoutMetrics,
    pub is_maximized: bool,
    pub width_px: u32,
    pub height_px: u32,
}

#[inline]
pub(crate) fn color_mix(a: D2D1_COLOR_F, b: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F {
    let t = t.clamp(0.0, 1.0);
    let u = 1.0 - t;
    D2D1_COLOR_F {
        r: a.r * u + b.r * t,
        g: a.g * u + b.g * t,
        b: a.b * u + b.b * t,
        a: a.a * u + b.a * t,
    }
}

fn evict_half_map<K: Eq + Hash + Clone, V>(map: &mut HashMap<K, V>, cap: usize) {
    if map.len() > cap {
        let mut keep = true;
        map.retain(|_, _| {
            keep = !keep;
            keep
        });
    }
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
            line_spacing: 1.0,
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
            md_h4_fmt: None,
            md_h5_fmt: None,
            md_h6_fmt: None,
            layout_cache: HashMap::new(),
            rich_line_cache: HashMap::new(),
            rich_doc: None,
            sticky_trail_cache: None,
            sticky_hits: Vec::new(),
            fold_hits: Vec::new(),
            image_cache: HashMap::new(),
            app_logo: None,
            sketch_cache: HashMap::new(),
            pdf_page_cache: HashMap::new(),
            linear_grad_cache: RefCell::new(HashMap::new()),
            spectrum_bmp: RefCell::new(None),
            hue_bmp: RefCell::new(None),
            checker_bmp: RefCell::new(None),
            pdf_text_fmts: RefCell::new(HashMap::new()),
            last_metrics: LayoutMetrics::default(),
            is_maximized: false,
            width_px: width_px.max(1),
            height_px: height_px.max(1),
        };
        painter.rebuild_formats();
        painter.ensure_gpu();
        Ok(painter)
    }

    fn reset_device_caches(&mut self) {
        self.gpu = None;
        self.image_cache.clear();
        self.app_logo = None;
        self.pdf_page_cache.clear();
        self.layout_cache.clear();
        self.rich_line_cache.clear();
        self.rich_doc = None;
        self.sticky_trail_cache = None;
        self.linear_grad_cache.borrow_mut().clear();
        *self.spectrum_bmp.borrow_mut() = None;
        *self.hue_bmp.borrow_mut() = None;
        *self.checker_bmp.borrow_mut() = None;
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
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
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
            let md_heading_brush = dc.CreateSolidColorBrush(&self.theme.md_heading, None)?;
            let md_muted_brush = dc.CreateSolidColorBrush(&self.theme.text_muted, None)?;
            let md_text_brush = dc.CreateSolidColorBrush(&self.theme.text, None)?;
            let md_code_brush = dc.CreateSolidColorBrush(&self.theme.md_code, None)?;
            let md_link_brush = dc.CreateSolidColorBrush(&self.theme.md_link, None)?;
            let md_marker_brush = dc.CreateSolidColorBrush(&self.theme.md_marker, None)?;
            let md_quote_brush = dc.CreateSolidColorBrush(&self.theme.md_quote, None)?;
            let md_fence_brush = dc.CreateSolidColorBrush(&self.theme.md_fence, None)?;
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
                md_heading_brush,
                md_muted_brush,
                md_text_brush,
                md_code_brush,
                md_link_brush,
                md_marker_brush,
                md_quote_brush,
                md_fence_brush,
                round_stroke,
            })
        }
    }

    pub fn set_theme(&mut self, kind: ThemeKind) {
        if self.theme.kind != kind {
            self.theme = get_theme(kind);
            if let Some(ref gpu) = self.gpu {
                unsafe {
                    gpu.md_heading_brush.SetColor(&self.theme.md_heading);
                    gpu.md_muted_brush.SetColor(&self.theme.text_muted);
                    gpu.md_text_brush.SetColor(&self.theme.text);
                    gpu.md_code_brush.SetColor(&self.theme.md_code);
                    gpu.md_link_brush.SetColor(&self.theme.md_link);
                    gpu.md_marker_brush.SetColor(&self.theme.md_marker);
                    gpu.md_quote_brush.SetColor(&self.theme.md_quote);
                    gpu.md_fence_brush.SetColor(&self.theme.md_fence);
                }
            }
            self.layout_cache.clear();
            self.rich_line_cache.clear();
            self.rich_doc = None;
        }
    }

    pub fn set_dpi(&mut self, dpi: f32) {
        let clamped = dpi.max(96.0);
        if (self.dpi - clamped).abs() > 0.5 {
            self.dpi = clamped;
            if let Some(ref gpu) = self.gpu {
                unsafe { gpu.dc.SetDpi(self.dpi, self.dpi); }
            }
            self.layout_cache.clear();
            self.rich_line_cache.clear();
            self.rich_doc = None;
        }
    }

    pub fn set_font_size(&mut self, size: f32) {
        let clamped = size.clamp(10.0, 36.0);
        if (self.font_size - clamped).abs() > 0.05 {
            self.font_size = clamped;
            self.rebuild_formats();
            self.layout_cache.clear();
            self.rich_line_cache.clear();
            self.rich_doc = None;
        }
    }

    pub fn invalidate_cache(&mut self) {
        // Keep `layout_cache` and `rich_line_cache` warm across tab switches (both key on revision/hash/font/theme).
        self.rich_doc = None;
        self.sticky_trail_cache = None;
    }

    pub fn invalidate_sketch_cache(&mut self, path: &Path) {
        self.sketch_cache.remove(path);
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
                    .ResizeBuffers(2, width_px, height_px, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SWAP_CHAIN_FLAG(0))
                    .is_ok()
                {
                    if let Ok(bmp) = bind_swapchain_target(&gpu.dc, &gpu.swap_chain, self.dpi) {
                        gpu.target_bmp = Some(bmp);
                        return;
                    }
                }
            }
            self.reset_device_caches();
        }
    }

    pub fn set_line_spacing(&mut self, mult: f32) {
        let clamped = mult.clamp(0.80, 1.45);
        if (self.line_spacing - clamped).abs() > 0.01 {
            self.line_spacing = clamped;
            self.layout_cache.clear();
            self.rich_line_cache.clear();
            self.rich_doc = None;
            self.rebuild_formats();
        }
    }

    fn rebuild_formats(&mut self) {
        let mono_w = to_wide_str(&self.mono_family);
        let ui_w = to_wide_str(&self.ui_family);
        let line_h = (self.font_size * 1.52 * self.line_spacing).round();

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
                let _ = f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line_h, (line_h * 0.78).round());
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

        self.ui_fmt = create_ui_fmt(&self.dwrite, &ui_w, 12.5, DWRITE_FONT_WEIGHT_NORMAL);
        self.ui_bold_fmt = create_ui_fmt(&self.dwrite, &ui_w, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        self.ui_small_fmt = create_ui_fmt(&self.dwrite, &ui_w, 11.5, DWRITE_FONT_WEIGHT_NORMAL);
        self.ui_title_fmt = create_ui_fmt(&self.dwrite, &ui_w, 22.0, DWRITE_FONT_WEIGHT_BOLD);
        self.ui_h2_fmt = create_ui_fmt(&self.dwrite, &ui_w, 16.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        self.ui_card_title_fmt = create_ui_fmt(&self.dwrite, &ui_w, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        self.ui_micro_fmt = create_ui_fmt(&self.dwrite, &ui_w, 10.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);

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
                        let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                        let _ = f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, lh, (lh * 0.78).round());
                        f
                    })
            }
        };
        self.md_prose_fmt = make_md((self.font_size * 1.03).max(12.0), DWRITE_FONT_WEIGHT_NORMAL, 1.56 * self.line_spacing);
        self.md_h1_fmt = make_md((self.font_size * 1.88).max(20.0), DWRITE_FONT_WEIGHT_BOLD, 1.24);
        self.md_h2_fmt = make_md((self.font_size * 1.48).max(16.0), DWRITE_FONT_WEIGHT_BOLD, 1.30);
        self.md_h3_fmt = make_md((self.font_size * 1.26).max(14.0), DWRITE_FONT_WEIGHT_SEMI_BOLD, 1.36);
        self.md_h4_fmt = make_md((self.font_size * 1.13).max(13.0), DWRITE_FONT_WEIGHT_SEMI_BOLD, 1.42);
        self.md_h5_fmt = make_md((self.font_size * 1.04).max(12.0), DWRITE_FONT_WEIGHT_SEMI_BOLD, 1.48);
        self.md_h6_fmt = make_md((self.font_size * 1.28).max(14.0), DWRITE_FONT_WEIGHT_NORMAL, 1.38);
    }

    pub fn line_height(&self) -> f32 {
        (self.font_size * 1.52 * self.line_spacing).round()
    }

    pub fn is_rich_clean(&self, tab: &TabDoc, ui: &UiSnapshot) -> bool {
        ui.clean_markdown
            && tab.is_markdown
            && !tab.view_source
            && tab.pdf.is_none()
            && ui.split_mode == SplitMode::None
            && tab.engine.line_count() <= MAX_RICH_DOC_LINES
            && !(ui.vault.open && ui.vault.view == VaultView::Tasks)
    }

    pub(crate) unsafe fn get_or_load_image(
        &mut self,
        dc: &ID2D1DeviceContext,
        path: &Path,
    ) -> Option<(ID2D1Bitmap1, u32, u32)> {
        if let Some(cached) = self.image_cache.get(path) {
            return cached.clone();
        }
        if self.image_cache.len() > 96 {
            evict_half_map(&mut self.image_cache, 80);
        }
        let loaded = decode_image_pbgra(path).ok().and_then(|(px, w, h)| {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS(0),
                ..Default::default()
            };
            unsafe {
                dc.CreateBitmap(
                    D2D_SIZE_U { width: w, height: h },
                    Some(px.as_ptr() as *const _),
                    w * 4,
                    &props,
                )
                .ok()
                .map(|bmp| (bmp, w, h))
            }
        });
        self.image_cache.insert(path.to_path_buf(), loaded.clone());
        loaded
    }

    fn get_or_load_sketch(&mut self, path: &Path) -> Vec<InkStroke> {
        if let Some(s) = self.sketch_cache.get(path) {
            return s.clone();
        }
        let strokes = load_ink_strokes(path);
        if self.sketch_cache.len() > 48 {
            evict_half_map(&mut self.sketch_cache, 32);
        }
        self.sketch_cache.insert(path.to_path_buf(), strokes.clone());
        strokes
    }

    pub fn compute_metrics(
        &self,
        width: f32,
        height: f32,
        tabs: &[TabDoc],
        ui: &UiSnapshot,
        vault_root: &Path,
    ) -> LayoutMetrics {
        let active = &tabs[ui.active_tab.min(tabs.len().saturating_sub(1))];
        let line_h = self.line_height();
        let (vtabs_w, folders_w, list_w, vault_w) = if ui.reading_mode {
            (0.0, 0.0, 0.0, 0.0)
        } else {
            let vw = crate::vault_painter::vtabs_layout_width(ui, width);
            let (fw, lw) = sidebar_dims(ui, (width - vw).max(200.0));
            (vw, fw, lw, vw + fw + lw)
        };

        let is_tasks_view = !ui.reading_mode && ui.vault.open && (ui.vault.view == VaultView::Tasks || ui.vault.gallery_mode);
        let is_locked_meta = ui
            .vault
            .active_note_meta
            .as_ref()
            .map(|m| m.encrypted)
            .unwrap_or(false);
        let show_status_bar = !ui.reading_mode && !is_tasks_view && (active.view_source || !active.is_markdown);
        let editor_top = TITLEBAR_H;
        let editor_bottom = (height - if show_status_bar { STATUSBAR_H } else { 0.0 }).max(editor_top + 1.0);
        let editor_h = editor_bottom - editor_top;
        let canvas_w = (width - vault_w).max(160.0);

        let is_rich = !is_tasks_view && self.is_rich_clean(active, ui);
        let action_bar_h = if !ui.reading_mode && !is_tasks_view && !is_locked_meta && active.is_markdown {
            ACTION_BAR_H
        } else {
            0.0
        };
        let visible_lines = ((editor_h - action_bar_h - 16.0) / line_h).ceil().max(1.0) as usize;

        let make_pane = |px: f32, pw: f32, tab: &TabDoc, has_bar: bool, rich: bool| -> PaneRect {
            let line_count = tab.engine.line_count().max(1);
            let digits = line_count.to_string().len().max(2);
            let char_w = self.font_size * 0.60;
            let show_gutter = !rich && (ui.line_numbers || tab.view_source);
            let gutter_w = if show_gutter {
                (digits as f32 * char_w + 30.0).max(52.0).round()
            } else {
                0.0
            };
            let scrollbar_w = if has_bar { 14.0 } else { 4.0 };
            let (text_x, text_area_w) = if rich {
                let measure = (pw - 84.0).clamp(240.0, 740.0);
                let tx = px + ((pw - measure) * 0.5).max(32.0);
                (tx, measure)
            } else {
                let tx = px + if show_gutter { gutter_w + 16.0 } else { 28.0 };
                (tx, (px + pw - tx - scrollbar_w - 8.0).max(60.0))
            };
            PaneRect {
                x: px,
                y: editor_top + action_bar_h,
                w: pw,
                h: (editor_h - action_bar_h).max(1.0),
                gutter_w,
                text_x,
                text_area_w,
            }
        };

        let (primary, secondary, splitter_x) = if ui.split_mode == SplitMode::None {
            (make_pane(vault_w, canvas_w, active, true, is_rich), None, 0.0)
        } else {
            let ratio = ui.split_ratio.clamp(0.25, 0.75);
            let sx = vault_w + (canvas_w * ratio).round();
            let sec_tab_idx = ui.split_tab.unwrap_or(ui.active_tab).min(tabs.len().saturating_sub(1));
            let sec_tab = &tabs[sec_tab_idx];
            (
                make_pane(vault_w, (sx - vault_w).max(120.0), active, false, false),
                Some(make_pane(sx + 1.0, (width - sx - 1.0).max(120.0), sec_tab, true, false)),
                sx,
            )
        };

        // Scrollbar thumb geometry (syncs cleanly to PDF pages, Rich Clean doc pixels, or source lines!)
        let (has_scrollbar, scroll_thumb_y, scroll_thumb_h) = if is_tasks_view {
            (false, 0.0, 0.0)
        } else if let Some(ref pdf) = active.pdf {
            let pdf_pane = PaneRect {
                x: vault_w,
                y: editor_top,
                w: canvas_w.max(160.0),
                h: editor_h.max(1.0),
                gutter_w: 0.0,
                text_x: vault_w,
                text_area_w: canvas_w.max(160.0),
            };
            let (_, total_pdf_h) = crate::pdf_painter::pdf_page_placements(pdf, &pdf_pane);
            let view_top = editor_top + crate::pdf_painter::PDF_TOOLBAR_H;
            let view_h = (editor_h - crate::pdf_painter::PDF_TOOLBAR_H).max(1.0);
            let max_px = (total_pdf_h - view_h).max(0.0);
            let has_sb = max_px > 2.0;
            let track_h = (view_h - 8.0).max(20.0);
            let thumb_h = if has_sb {
                ((view_h / total_pdf_h) * track_h).clamp(28.0, track_h)
            } else {
                track_h
            };
            let frac = if max_px > 0.0 {
                (active.scroll_px as f32 / max_px).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (has_sb, view_top + 4.0 + frac * (track_h - thumb_h).max(0.0), thumb_h)
        } else if is_rich {
            let total_h = self
                .rich_doc
                .as_ref()
                .map(|d| d.total_h)
                .unwrap_or(primary.h);
            let pane_h = primary.h.max(1.0);
            let max_px = (total_h - pane_h).max(0.0);
            let has_sb = max_px > 2.0;
            let track_h = (pane_h - 8.0).max(20.0);
            let thumb_h = if has_sb {
                ((pane_h / total_h) * track_h).clamp(28.0, track_h)
            } else {
                track_h
            };
            let frac = if max_px > 0.0 {
                (active.scroll_px as f32 / max_px).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (has_sb, primary.y + 4.0 + frac * (track_h - thumb_h).max(0.0), thumb_h)
        } else {
            let total_vrows = active.display.total_visual_rows(&active.engine).max(1);
            let max_scroll = total_vrows.saturating_sub(visible_lines.saturating_sub(1)) as f64;
            let has_sb = total_vrows > visible_lines && max_scroll > 0.5;
            let track_h = (primary.h - 8.0).max(20.0);
            let thumb_h = if has_sb {
                let ratio = ((visible_lines as f64) / (total_vrows as f64)).clamp(0.0, 1.0);
                (track_h as f64 * ratio).max(28.0) as f32
            } else {
                track_h
            };
            let scroll_frac = if max_scroll > 0.0 {
                (active.scroll_line / max_scroll).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            (has_sb, primary.y + 4.0 + scroll_frac * (track_h - thumb_h).max(0.0), thumb_h)
        };

        // Titlebar controls layout: Command | Split | Share | Theme | _ □ ×
        let show_tabs = !ui.vertical_tabs;
        let caption_total_w = CAPTION_BTN_W * 3.0;
        let theme_btn = [width - caption_total_w - 92.0, 7.0, 86.0, 24.0];
        let share_btn = [theme_btn[0] - 64.0, 7.0, 58.0, 24.0];
        let split_btn = [share_btn[0] - 32.0, 7.0, 28.0, 24.0];
        let cmd_pill = if width >= 1260.0 {
            [split_btn[0] - 118.0, 7.0, 112.0, 24.0]
        } else if width >= 540.0 {
            [split_btn[0] - 31.0, 7.0, 28.0, 24.0]
        } else {
            [0.0; 4]
        };

        let base_left = 8.0 + VAULT_TOGGLE_W;
        let controls_right_x = if cmd_pill[2] > 0.0 { cmd_pill[0] - 8.0 } else { split_btn[0] - 8.0 };
        let raw_avail = (controls_right_x - base_left - NEW_TAB_W - 8.0).max(60.0);
        let min_tab_w = 104.0f32;
        let need_overflow = show_tabs && (tabs.len() as f32 * min_tab_w > raw_avail);
        let tab_left_start = if need_overflow { base_left + NAV_ARROW_W } else { base_left };
        let avail_tabs_w = if need_overflow {
            (controls_right_x - base_left - NEW_TAB_W - NAV_ARROW_W * 2.0 - 14.0).max(60.0)
        } else {
            raw_avail
        };

        let mut tab_widths = [0.0f32; 64];
        let mut tab_indices = [0usize; 64];
        let mut drawn = 0usize;
        let mut x = tab_left_start;
        if show_tabs {
            let start_idx = ui.tab_scroll_idx.min(tabs.len().saturating_sub(1));
            let remaining = tabs.len() - start_idx;
            let tab_w = if remaining > 0 {
                (avail_tabs_w / remaining as f32).clamp(min_tab_w, 208.0)
            } else {
                160.0
            };
            for idx in start_idx..tabs.len() {
                if drawn >= 64 || (x + tab_w > tab_left_start + avail_tabs_w + 1.0 && drawn > 0) {
                    break;
                }
                tab_widths[drawn] = tab_w;
                tab_indices[drawn] = idx;
                x += tab_w + 2.0;
                drawn += 1;
            }
        }
        let buttons_x = if !show_tabs {
            base_left
        } else if need_overflow {
            tab_left_start + avail_tabs_w + NAV_ARROW_W + 4.0
        } else {
            x + 4.0
        };

        let find_w = (canvas_w - 20.0).clamp(260.0, 388.0);
        let find_h = if ui.overlay == OverlayKind::Replace { 84.0 } else { 44.0 };
        let find_rect = [width - find_w - 18.0, editor_top + 10.0, find_w, find_h];

        // Compute exact action-bar button anchors (fixes misaligned dropdown popovers!)
        let folder_lbl = crate::note_chrome::active_folder_label(active, vault_root);
        let (text_style_btn, text_color_btn, folder_btn, table_btn, insert_btn, style_btn, overflow_btn) = crate::note_chrome::layout_action_bar_anchors(
            vault_w,
            primary.x + primary.w,
            editor_top,
            &folder_lbl,
            ui.vault.voice_recording,
        );

        LayoutMetrics {
            line_h,
            editor_top,
            editor_bottom,
            editor_h,
            visible_lines,
            primary,
            secondary,
            splitter_x,
            scrollbar_x: width - 14.0,
            scroll_thumb_y,
            scroll_thumb_h,
            has_scrollbar,
            show_tabs,
            show_status_bar,
            tab_left_start,
            tab_overflow: need_overflow,
            tab_widths,
            tab_indices,
            tab_count_drawn: drawn,
            new_tab_x: buttons_x,
            vtabs_w,
            folders_w,
            list_w,
            vault_w,
            action_bar_h,
            cmd_pill,
            split_btn,
            share_btn,
            theme_btn,
            text_style_btn,
            text_color_btn,
            folder_btn,
            table_btn,
            insert_btn,
            style_btn,
            overflow_btn,
            find_rect,
        }
    }

    pub fn px_to_dip(&self, px: i32, py: i32) -> (f32, f32) {
        let scale = self.dpi / 96.0;
        (px as f32 / scale, py as f32 / scale)
    }

    /// Renders one continuous ink or highlighter stroke via a single `ID2D1PathGeometry`
    /// so translucent highlighter passes never leave dark overlap dots at vertices.
    pub(crate) unsafe fn draw_ink_polyline(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        points: &[(f32, f32)],
        origin_x: f32,
        origin_y: f32,
        scale_x: f32,
        scale_y: f32,
        color: D2D1_COLOR_F,
        stroke_w: f32,
    ) {
        if points.is_empty() {
            return;
        }
        brush.SetColor(&color);
        if points.len() == 1 {
            let (px, py) = points[0];
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: pt(origin_x + px * scale_x, origin_y + py * scale_y),
                    radiusX: stroke_w * 0.5,
                    radiusY: stroke_w * 0.5,
                },
                brush,
            );
            return;
        }
        if let Ok(geom) = self.d2d_factory.CreatePathGeometry() {
            if let Ok(sink) = geom.Open() {
                let p0 = pt(origin_x + points[0].0 * scale_x, origin_y + points[0].1 * scale_y);
                sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
                if points.len() >= 3 {
                    // Catmull-Rom cubic Bézier smoothing (same curve math as PdfCraft / Acrobat!)
                    let cubics = slate_core::catmull_rom_cubics(points);
                    let segs: Vec<D2D1_BEZIER_SEGMENT> = cubics
                        .into_iter()
                        .map(|[c1, c2, end]| D2D1_BEZIER_SEGMENT {
                            point1: pt(origin_x + c1.0 * scale_x, origin_y + c1.1 * scale_y),
                            point2: pt(origin_x + c2.0 * scale_x, origin_y + c2.1 * scale_y),
                            point3: pt(origin_x + end.0 * scale_x, origin_y + end.1 * scale_y),
                        })
                        .collect();
                    sink.AddBeziers(&segs);
                } else {
                    let rest: Vec<_> = points[1..]
                        .iter()
                        .map(|&(px, py)| pt(origin_x + px * scale_x, origin_y + py * scale_y))
                        .collect();
                    sink.AddLines(&rest);
                }
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                if sink.Close().is_ok() {
                    dc.DrawGeometry(&geom, brush, stroke_w, rs);
                    return;
                }
            }
        }
        for pair in points.windows(2) {
            dc.DrawLine(
                pt(origin_x + pair[0].0 * scale_x, origin_y + pair[0].1 * scale_y),
                pt(origin_x + pair[1].0 * scale_x, origin_y + pair[1].1 * scale_y),
                brush,
                stroke_w,
                rs,
            );
        }
    }

    /// Renders a stroke with authentic brush physics:
    /// - Kind 1/3 (Fountain Calligraphy & Watercolor Brush): variable-width filled polygon ribbon
    /// - Kind 2 (Graphite Pencil): textured core + deterministic charcoal tooth grains
    /// - Kind 0/4 (Monoline Pen / Highlighter) or snapped shapes: Catmull-Rom smooth polyline
    #[allow(unsafe_op_in_unsafe_fn)]
    pub(crate) unsafe fn draw_ink_stroke(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        stroke: &slate_core::InkStroke,
        origin_x: f32,
        origin_y: f32,
        scale_x: f32,
        scale_y: f32,
        selected: bool,
    ) {
        if stroke.points.is_empty() {
            return;
        }
        if selected {
            let halo_col = D2D1_COLOR_F { a: 0.36, ..self.theme.accent };
            self.draw_ink_polyline(
                dc,
                brush,
                rs,
                &stroke.points,
                origin_x,
                origin_y,
                scale_x,
                scale_y,
                halo_col,
                (stroke.width * scale_x + 7.0).max(5.5),
            );
        }
        if stroke.points.len() == 1 {
            let (px, py) = stroke.points[0];
            let r = (stroke.width * scale_x * 0.5).max(0.9);
            brush.SetColor(&hex(stroke.color_rgb, stroke.alpha));
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: pt(origin_x + px * scale_x, origin_y + py * scale_y),
                    radiusX: r,
                    radiusY: r,
                },
                brush,
            );
            return;
        }

        if stroke.kind == 2 {
            let base_w = (stroke.width * scale_x * 0.72).max(0.9);
            let core_a = (stroke.alpha * 0.48).clamp(0.08, 0.85);
            self.draw_ink_polyline(
                dc,
                brush,
                rs,
                &stroke.points,
                origin_x,
                origin_y,
                scale_x,
                scale_y,
                hex(stroke.color_rgb, core_a),
                base_w,
            );
            let spts: Vec<(f32, f32)> = stroke
                .points
                .iter()
                .map(|&(px, py)| (origin_x + px * scale_x, origin_y + py * scale_y))
                .collect();
            let sws: Vec<f32> = if stroke.widths.len() == stroke.points.len() {
                stroke.widths.iter().map(|&w| (w * scale_x).max(0.9)).collect()
            } else {
                vec![(stroke.width * scale_x).max(1.0); stroke.points.len()]
            };
            let dots = slate_core::pencil_grain_dots(&spts, &sws, stroke.color_rgb as u64);
            if !dots.is_empty() {
                for (gx, gy, gr, ga) in dots {
                    brush.SetColor(&hex(stroke.color_rgb, (stroke.alpha * ga).clamp(0.10, 0.92)));
                    dc.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(gx, gy),
                            radiusX: gr,
                            radiusY: gr,
                        },
                        brush,
                    );
                }
            }
            return;
        }

        if matches!(stroke.kind, 1 | 3)
            && stroke.widths.len() == stroke.points.len()
            && stroke.points.len() >= 2
        {
            if stroke.kind == 3 {
                let bloom_a = (stroke.alpha * 0.24).clamp(0.06, 0.35);
                self.draw_ink_polyline(
                    dc,
                    brush,
                    rs,
                    &stroke.points,
                    origin_x,
                    origin_y,
                    scale_x,
                    scale_y,
                    hex(stroke.color_rgb, bloom_a),
                    (stroke.width * scale_x * 1.45).max(2.0),
                );
            }
            let spts: Vec<(f32, f32)> = stroke
                .points
                .iter()
                .map(|&(px, py)| (origin_x + px * scale_x, origin_y + py * scale_y))
                .collect();
            let sws: Vec<f32> = stroke
                .widths
                .iter()
                .map(|&w| (w * scale_x).max(0.8))
                .collect();
            let poly = slate_core::stroke_ribbon_polygon(&spts, &sws);
            if poly.len() >= 3 {
                if let Ok(geom) = self.d2d_factory.CreatePathGeometry() {
                    if let Ok(sink) = geom.Open() {
                        sink.BeginFigure(pt(poly[0].0, poly[0].1), D2D1_FIGURE_BEGIN_FILLED);
                        let rest: Vec<_> = poly[1..].iter().map(|&(px, py)| pt(px, py)).collect();
                        sink.AddLines(&rest);
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() {
                            brush.SetColor(&hex(stroke.color_rgb, stroke.alpha));
                            dc.FillGeometry(&geom, brush, None);
                            let r0 = sws[0] * 0.5;
                            let rl = *sws.last().unwrap_or(&sws[0]) * 0.5;
                            let tail = *spts.last().unwrap_or(&spts[0]);
                            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(spts[0].0, spts[0].1), radiusX: r0, radiusY: r0 }, brush);
                            dc.FillEllipse(&D2D1_ELLIPSE { point: pt(tail.0, tail.1), radiusX: rl, radiusY: rl }, brush);
                            return;
                        }
                    }
                }
            }
        }

        self.draw_ink_polyline(
            dc,
            brush,
            rs,
            &stroke.points,
            origin_x,
            origin_y,
            scale_x,
            scale_y,
            hex(stroke.color_rgb, stroke.alpha),
            (stroke.width * scale_x).max(1.1),
        );
    }

    /// Subtle 1px frosted inner specular top rim (inspired by Artefact CleanFloatingSurface).
    #[allow(unsafe_op_in_unsafe_fn)]
    pub(crate) unsafe fn draw_top_glass_rim(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        x: f32,
        y: f32,
        w: f32,
        r: f32,
    ) {
        let inset = (r * 0.65).max(6.0);
        if w <= inset * 2.0 + 4.0 {
            return;
        }
        let a = if self.theme.kind.is_dark() { 0.11 } else { 0.42 };
        brush.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a });
        dc.DrawLine(pt(x + inset, y + 1.0), pt(x + w - inset, y + 1.0), brush, 1.0, None);
    }

    /// Tapered brush-thickness wedge slider (Saber-style trapezoid fill + active color thumb).
    #[allow(unsafe_op_in_unsafe_fn)]
    pub(crate) unsafe fn draw_tapered_size_slider(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        ratio_01: f32,
        active_rgb: u32,
        track_col: D2D1_COLOR_F,
        thumb_core_col: D2D1_COLOR_F,
    ) {
        let r = ratio_01.clamp(0.0, 1.0);
        let cy = y + h * 0.5;
        let half_min = 1.3f32;
        let half_max = (h * 0.36).clamp(3.2, 6.2);
        let thumb_x = x + 3.0 + r * (w - 6.0).max(1.0);

        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        if let Ok(bg_geom) = self.d2d_factory.CreatePathGeometry() {
            if let Ok(sink) = bg_geom.Open() {
                sink.BeginFigure(pt(x, cy - half_min), D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(&[
                    pt(x + w, cy - half_max),
                    pt(x + w, cy + half_max),
                    pt(x, cy + half_min),
                ]);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    brush.SetColor(&track_col);
                    dc.FillGeometry(&bg_geom, brush, None);
                }
            }
        }
        let active_half = half_min + (half_max - half_min) * r;
        if let Ok(fg_geom) = self.d2d_factory.CreatePathGeometry() {
            if let Ok(sink) = fg_geom.Open() {
                sink.BeginFigure(pt(x, cy - half_min), D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(&[
                    pt(thumb_x, cy - active_half),
                    pt(thumb_x, cy + active_half),
                    pt(x, cy + half_min),
                ]);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    brush.SetColor(&hex(active_rgb, 0.86));
                    dc.FillGeometry(&fg_geom, brush, None);
                }
            }
        }
        let tr = (active_half + 1.4).clamp(4.0, 6.4);
        brush.SetColor(&hex(active_rgb, 1.0));
        dc.FillEllipse(&D2D1_ELLIPSE { point: pt(thumb_x, cy), radiusX: tr, radiusY: tr }, brush);
        brush.SetColor(&thumb_core_col);
        dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(thumb_x, cy), radiusX: tr, radiusY: tr }, brush, 1.4, None);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
    }

    /// Rebuilds/returns unified exact visual layout for the active Rich Clean Markdown note.
    pub(crate) fn ensure_rich_doc_layout(
        &mut self,
        tab: &TabDoc,
        pane_text_w: f32,
        vault_root: &Path,
    ) -> Option<Rc<RichDocLayout>> {
        let key = DocCacheKey {
            doc_id: tab.doc_id.clone(),
            revision: tab.revision,
            wrap_w_bits: pane_text_w.round().to_bits(),
            font_bits: self.font_size.to_bits(),
            theme_id: self.theme.kind as u8,
            encrypted: false,
        };
        if let Some(ref cached) = self.rich_doc {
            if cached.key == key {
                return Some(Rc::clone(cached));
            }
        }

        let gpu = self.gpu.take()?;
        let dc = gpu.dc.clone();
        let md_heading_brush = gpu.md_heading_brush.clone();
        let md_muted_brush = gpu.md_muted_brush.clone();
        let md_text_brush = gpu.md_text_brush.clone();
        let md_code_brush = gpu.md_code_brush.clone();
        let md_link_brush = gpu.md_link_brush.clone();
        let sticky_ink_brush = unsafe { dc.CreateSolidColorBrush(&hex(0x2B2412, 1.0), None).ok() };
        let sticky_code_brush = unsafe { dc.CreateSolidColorBrush(&hex(0x78350F, 1.0), None).ok() };
        let sticky_link_brush = unsafe { dc.CreateSolidColorBrush(&hex(0x1D4ED8, 1.0), None).ok() };
        let mut color_brush_cache: HashMap<String, ID2D1SolidColorBrush> = HashMap::new();

        let total_lines = tab.engine.line_count().max(1);
        let head_len = tab.engine.len_bytes().min(4096);
        let head = tab.engine.slice_to_string(0, head_len);
        let is_enc = slate_core::is_encrypted_note_doc(&head);
        if is_enc {
            let doc = Rc::new(RichDocLayout {
                key,
                blocks: Vec::new(),
                total_h: 200.0,
                encrypted: true,
                word_count: 0,
            });
            self.gpu = Some(gpu);
            self.rich_doc = Some(Rc::clone(&doc));
            return Some(doc);
        }

        if self.rich_line_cache.len() > 4096 {
            evict_half_map(&mut self.rich_line_cache, 3072);
        }
        let font_bits = self.font_size.to_bits();
        let theme_id = self.theme.kind as u8;
        let fm_skip = frontmatter_body_start_line(&head);
        let mut blocks = Vec::with_capacity(total_lines.saturating_sub(fm_skip));
        let mut cur_y = 22.0f32;
        let mut in_fence = false;
        let mut active_table_aligns: Option<Vec<TextAlign>> = None;
        let mut total_words = 0usize;

        let dwrite = self.dwrite.clone();
        let mono_family_w = to_wide_str(&self.mono_family);
        let mut build_styled_layout = |stripped: &StrippedRichText,
                                   fmt: Option<&IDWriteTextFormat>,
                                   max_w: f32,
                                   align: TextAlign,
                                   bold_all: bool,
                                   strike_all: bool,
                                   italic_all: bool,
                                   on_sticky: bool|
         -> (Option<IDWriteTextLayout>, Vec<u16>, usize, f32) {
            let disp_u16: Vec<u16> = stripped.display.encode_utf16().collect();
            let disp_len = disp_u16.len();
            let mut h = 0.0f32;
            let mut d_layout = None;
            let ink_head = if on_sticky { sticky_ink_brush.as_ref().unwrap_or(&md_heading_brush) } else { &md_heading_brush };
            let ink_text = if on_sticky { sticky_ink_brush.as_ref().unwrap_or(&md_text_brush) } else { &md_text_brush };
            let ink_muted = if on_sticky { sticky_ink_brush.as_ref().unwrap_or(&md_muted_brush) } else { &md_muted_brush };
            let ink_code = if on_sticky { sticky_code_brush.as_ref().unwrap_or(&md_code_brush) } else { &md_code_brush };
            let ink_link = if on_sticky { sticky_link_brush.as_ref().unwrap_or(&md_link_brush) } else { &md_link_brush };
            if let Some(f) = fmt {
                if let Ok(l) = unsafe { dwrite.CreateTextLayout(&disp_u16, f, max_w.max(36.0), 4000.0) } {
                    unsafe {
                        let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                        let _ = l.SetTextAlignment(dwrite_align_for(align));
                        let _ = l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                        for sp in &stripped.spans {
                            if sp.len_u16 == 0 {
                                continue;
                            }
                            let range = DWRITE_TEXT_RANGE { startPosition: sp.start_u16, length: sp.len_u16 };
                            match sp.style {
                                RichSpanStyle::Bold => {
                                    let _ = l.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range);
                                    let _ = l.SetDrawingEffect(ink_head, range);
                                }
                                RichSpanStyle::Italic => {
                                    let _ = l.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range);
                                }
                                RichSpanStyle::Underline => {
                                    let _ = l.SetUnderline(true, range);
                                }
                                RichSpanStyle::Strike => {
                                    let _ = l.SetStrikethrough(true, range);
                                    let _ = l.SetDrawingEffect(ink_muted, range);
                                }
                                RichSpanStyle::Highlight => {
                                    let _ = l.SetDrawingEffect(ink_text, range);
                                }
                                RichSpanStyle::Color => {
                                    if let Some(ref hex_s) = sp.target {
                                        if let Some(col) = parse_hex_color(hex_s) {
                                            let key = hex_s.to_ascii_uppercase();
                                            let br = color_brush_cache.entry(key).or_insert_with(|| {
                                                dc.CreateSolidColorBrush(&col, None)
                                                    .unwrap_or_else(|_| md_text_brush.clone())
                                            });
                                            let _ = l.SetDrawingEffect(&*br, range);
                                        }
                                    }
                                }
                                RichSpanStyle::Code => {
                                    let _ = l.SetFontFamilyName(PCWSTR(mono_family_w.as_ptr()), range);
                                    let _ = l.SetDrawingEffect(ink_code, range);
                                }
                                RichSpanStyle::Link => {
                                    let _ = l.SetUnderline(true, range);
                                    let _ = l.SetDrawingEffect(ink_link, range);
                                }
                            }
                        }
                        if bold_all && disp_len > 0 {
                            let all = DWRITE_TEXT_RANGE { startPosition: 0, length: disp_len as u32 };
                            let _ = l.SetFontWeight(DWRITE_FONT_WEIGHT_SEMI_BOLD, all);
                            let _ = l.SetDrawingEffect(ink_head, all);
                        }
                        if strike_all && disp_len > 0 {
                            let all = DWRITE_TEXT_RANGE { startPosition: 0, length: disp_len as u32 };
                            let _ = l.SetStrikethrough(true, all);
                            let _ = l.SetDrawingEffect(ink_muted, all);
                        } else if italic_all && disp_len > 0 {
                            let all = DWRITE_TEXT_RANGE { startPosition: 0, length: disp_len as u32 };
                            let _ = l.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, all);
                        }
                    }
                    h = measure_layout_height(&l, 0.0);
                    d_layout = Some(l);
                }
            }
            (d_layout, disp_u16, disp_len, h)
        };

        for line_idx in fm_skip..total_lines {
            let line_start_b = tab.engine.line_start_byte(line_idx);
            let line_end_b = tab.engine.line_end_byte(line_idx, false);
            let bytes = tab.engine.slice_bytes(line_start_b, line_end_b);
            let raw = match String::from_utf8(bytes) {
                Ok(v) => v,
                Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
            };
            let trimmed = raw.trim();

            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                let opening = !in_fence;
                in_fence = !in_fence;
                let lang = if opening {
                    trimmed
                        .trim_start_matches('`')
                        .trim_start_matches('~')
                        .trim()
                        .to_owned()
                } else {
                    String::new()
                };
                let fh = if opening { 28.0 } else { 12.0 };
                let raw_u16_len = raw.encode_utf16().count();
                blocks.push(VisualBlock {
                    line_idx,
                    line_start_b,
                    line_end_b,
                    y_top: cur_y,
                    height: fh,
                    text_x_rel: 14.0,
                    marker_x_rel: 0.0,
                    align: TextAlign::Left,
                    kind: BlockKind::CodeLine {
                        is_fence_delim: true,
                        is_opening: opening,
                        lang,
                    },
                    disp_u16: Vec::new(),
                    disp_to_raw_u16: vec![0; raw_u16_len + 1],
                    raw_to_disp_u16: vec![0; raw_u16_len + 1],
                    disp_u16_len: 0,
                    highlight_ranges: Vec::new(),
                    layout: None,
                });
                cur_y += fh + if !opening { 8.0 } else { 0.0 };
                continue;
            }

            if in_fence {
                let u16s: Vec<u16> = raw.encode_utf16().collect();
                let mut h = (self.font_size * 1.48).round();
                let mut d_layout = None;
                if let Some(ref fmt) = self.mono_fmt {
                    if let Ok(l) = unsafe { self.dwrite.CreateTextLayout(&u16s, fmt, (pane_text_w - 28.0).max(60.0), 4000.0) } {
                        unsafe {
                            let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                            let _ = l.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                            let _ = l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                        }
                        h = measure_layout_height(&l, h);
                        d_layout = Some(l);
                    }
                }
                let raw_len = u16s.len();
                let id_map: Vec<u16> = (0..=raw_len as u16).collect();
                blocks.push(VisualBlock {
                    line_idx,
                    line_start_b,
                    line_end_b,
                    y_top: cur_y,
                    height: h,
                    text_x_rel: 14.0,
                    marker_x_rel: 0.0,
                    align: TextAlign::Left,
                    kind: BlockKind::CodeLine {
                        is_fence_delim: false,
                        is_opening: false,
                        lang: String::new(),
                    },
                    disp_u16: u16s,
                    disp_to_raw_u16: id_map.clone(),
                    raw_to_disp_u16: id_map,
                    disp_u16_len: raw_len,
                    highlight_ranges: Vec::new(),
                    layout: d_layout,
                });
                cur_y += h;
                continue;
            }

            if raw.is_empty() {
                let h = (self.font_size * 1.15).round().max(18.0);
                blocks.push(VisualBlock {
                    line_idx,
                    line_start_b,
                    line_end_b,
                    y_top: cur_y,
                    height: h,
                    text_x_rel: 0.0,
                    marker_x_rel: 0.0,
                    align: TextAlign::Left,
                    kind: BlockKind::Blank,
                    disp_u16: Vec::new(),
                    disp_to_raw_u16: vec![0],
                    raw_to_disp_u16: vec![0],
                    disp_u16_len: 0,
                    highlight_ranges: Vec::new(),
                    layout: None,
                });
                cur_y += h;
                continue;
            }

            let (vis_raw, align) = split_align_comment(&raw);
            let vis_trimmed = vis_raw.trim();

            if vis_trimmed == "---" || vis_trimmed == "***" {
                let h = 22.0f32;
                let raw_u16_len = raw.encode_utf16().count();
                blocks.push(VisualBlock {
                    line_idx,
                    line_start_b,
                    line_end_b,
                    y_top: cur_y,
                    height: h,
                    text_x_rel: 0.0,
                    marker_x_rel: 0.0,
                    align: TextAlign::Left,
                    kind: BlockKind::Divider,
                    disp_u16: Vec::new(),
                    disp_to_raw_u16: vec![0],
                    raw_to_disp_u16: vec![0; raw_u16_len + 1],
                    disp_u16_len: 0,
                    highlight_ranges: Vec::new(),
                    layout: None,
                });
                cur_y += h + 4.0;
                continue;
            }

            // Markdown Pipe Tables
            let is_tbl_line = vis_trimmed.starts_with('|') && vis_trimmed.matches('|').count() >= 2;
            if !is_tbl_line {
                active_table_aligns = None;
            }
            if is_tbl_line {
                let raw_u16_len = raw.encode_utf16().count();
                if is_table_separator(vis_trimmed) {
                    active_table_aligns = Some(table_col_alignments(vis_trimmed));
                    blocks.push(VisualBlock {
                        line_idx,
                        line_start_b,
                        line_end_b,
                        y_top: cur_y,
                        height: 2.0,
                        text_x_rel: 0.0,
                        marker_x_rel: 0.0,
                        align: TextAlign::Left,
                        kind: BlockKind::TableSep,
                        disp_u16: Vec::new(),
                        disp_to_raw_u16: vec![0; raw_u16_len + 1],
                        raw_to_disp_u16: vec![0; raw_u16_len + 1],
                        disp_u16_len: 0,
                        highlight_ranges: Vec::new(),
                        layout: None,
                    });
                    cur_y += 2.0;
                    continue;
                }
                let next_sep_aligns: Option<Vec<TextAlign>> = if line_idx + 1 < total_lines {
                    let ns = tab.engine.line_start_byte(line_idx + 1);
                    let ne = tab.engine.line_end_byte(line_idx + 1, false);
                    let nb = tab.engine.slice_bytes(ns, ne);
                    let ns_str = String::from_utf8_lossy(&nb);
                    let (n_vis, _) = split_align_comment(&ns_str);
                    let n_tr = n_vis.trim();
                    if is_table_separator(n_tr) {
                        Some(table_col_alignments(n_tr))
                    } else {
                        None
                    }
                } else {
                    None
                };
                let next_is_sep = next_sep_aligns.is_some();
                if let Some(ref aligns) = next_sep_aligns {
                    active_table_aligns = Some(aligns.clone());
                }
                let col_aligns: &[TextAlign] = if let Some(ref aligns) = next_sep_aligns {
                    aligns.as_slice()
                } else {
                    active_table_aligns.as_deref().unwrap_or(&[])
                };
                let mut pipes: Vec<usize> = vis_raw.match_indices('|').map(|(pi, _)| pi).collect();
                if !vis_raw.trim_end().ends_with('|') {
                    pipes.push(vis_raw.len());
                }
                let cell_ranges = slate_core::split_table_cell_ranges(vis_raw);
                if !cell_ranges.is_empty() {
                    let col_w = (pane_text_w / cell_ranges.len() as f32).max(24.0);
                    let mut cells = Vec::with_capacity(cell_ranges.len());
                    let mut max_ch = 20.0f32;
                    let fmt = self.md_prose_fmt.as_ref().or(self.mono_fmt.as_ref());
                    for (ci, (cs_b, ce_b)) in cell_ranges.into_iter().enumerate() {
                        let cell_align = col_aligns.get(ci).copied().unwrap_or(TextAlign::Left);
                        let rs_u16 = vis_raw[..cs_b].encode_utf16().count();
                        let re_u16 = vis_raw[..ce_b].encode_utf16().count();
                        let pipe_end_b = pipes.get(ci + 1).copied().unwrap_or(vis_raw.len());
                        let ro_u16 = vis_raw[..pipe_end_b].encode_utf16().count().max(re_u16);
                        let sub = &vis_raw[cs_b..ce_b];
                        let stripped = strip_inline_rich(sub, 0);
                        let (layout, du16, disp_len, ch) =
                            build_styled_layout(&stripped, fmt, (col_w - 20.0).max(16.0), cell_align, next_is_sep, false, false, false);
                        max_ch = max_ch.max(ch);
                        cells.push(TableCellLayout {
                            raw_start_u16: rs_u16,
                            raw_end_u16: re_u16,
                            raw_outer_end_u16: ro_u16,
                            disp_u16: du16,
                            disp_u16_len: disp_len,
                            disp_to_raw_u16: stripped.disp_to_raw_u16,
                            raw_to_disp_u16: stripped.raw_to_disp_u16,
                            highlight_ranges: stripped.highlight_ranges,
                            align: cell_align,
                            layout,
                        });
                    }
                    let row_h = (max_ch + 14.0).max(32.0);
                    let next_looks_table = if line_idx + 1 < total_lines {
                        let ns = tab.engine.line_start_byte(line_idx + 1);
                        let ne = tab.engine.line_end_byte(line_idx + 1, false);
                        let nb = tab.engine.slice_bytes(ns, ne);
                        let nt = String::from_utf8_lossy(&nb);
                        nt.trim().starts_with('|')
                    } else {
                        false
                    };
                    blocks.push(VisualBlock {
                        line_idx,
                        line_start_b,
                        line_end_b,
                        y_top: cur_y,
                        height: row_h,
                        text_x_rel: 10.0,
                        marker_x_rel: 0.0,
                        align: TextAlign::Left,
                        kind: BlockKind::TableRow {
                            is_header: next_is_sep,
                            cells,
                        },
                        disp_u16: Vec::new(),
                        disp_to_raw_u16: vec![0; raw_u16_len + 1],
                        raw_to_disp_u16: vec![0; raw_u16_len + 1],
                        disp_u16_len: 0,
                        highlight_ranges: Vec::new(),
                        layout: None,
                    });
                    cur_y += row_h + if !next_looks_table { 10.0 } else { 0.0 };
                    continue;
                }
            }

            if let Some((alt_raw, target)) = parse_media_embed(vis_trimmed) {
                let attrs = parse_media_attrs(alt_raw);
                let resolved = resolve_note_asset(tab.path.as_deref(), vault_root, &target);
                let low = target.to_ascii_lowercase();
                let raw_u16_len = raw.encode_utf16().count();
                if low.ends_with(".wav") || low.ends_with(".mp3") || low.ends_with(".m4a") {
                    let h = 50.0f32;
                    let label = if attrs.alt.trim().is_empty() || attrs.alt == "voice" {
                        "Voice Recording".to_owned()
                    } else {
                        attrs.alt
                    };
                    blocks.push(VisualBlock {
                        line_idx,
                        line_start_b,
                        line_end_b,
                        y_top: cur_y + 4.0,
                        height: h,
                        text_x_rel: 0.0,
                        marker_x_rel: 0.0,
                        align: TextAlign::Left,
                        kind: BlockKind::Audio { path: resolved, label },
                        disp_u16: Vec::new(),
                        disp_to_raw_u16: vec![0],
                        raw_to_disp_u16: vec![0; raw_u16_len + 1],
                        disp_u16_len: 0,
                        highlight_ranges: Vec::new(),
                        layout: None,
                    });
                    cur_y += h + 12.0;
                    continue;
                }
                if low.ends_with(".ink.json") {
                    let _ = self.get_or_load_sketch(&resolved);
                    let h = 196.0f32;
                    blocks.push(VisualBlock {
                        line_idx,
                        line_start_b,
                        line_end_b,
                        y_top: cur_y + 4.0,
                        height: h,
                        text_x_rel: 0.0,
                        marker_x_rel: 0.0,
                        align: TextAlign::Left,
                        kind: BlockKind::Sketch { path: resolved, h },
                        disp_u16: Vec::new(),
                        disp_to_raw_u16: vec![0],
                        raw_to_disp_u16: vec![0; raw_u16_len + 1],
                        disp_u16_len: 0,
                        highlight_ranges: Vec::new(),
                        layout: None,
                    });
                    cur_y += h + 14.0;
                    continue;
                }
                let ext = resolved.extension().and_then(|s| s.to_str()).unwrap_or("");
                if is_supported_image_ext(ext) || resolved.exists() {
                    if let Some((_bmp, iw, ih)) = unsafe { self.get_or_load_image(&dc, &resolved) } {
                        let scale = (pane_text_w / iw.max(1) as f32).min(1.0);
                        let dw = if let Some(req_w) = attrs.width_px {
                            (req_w as f32).clamp(64.0, pane_text_w)
                        } else {
                            (iw as f32 * scale).clamp(80.0, pane_text_w)
                        };
                        let dh = (dw * (ih.max(1) as f32 / iw.max(1) as f32)).clamp(48.0, 560.0);
                        let cap_txt = attrs.alt.trim().to_owned();
                        let cap_h = if cap_txt.is_empty() { 0.0 } else { 20.0 };
                        blocks.push(VisualBlock {
                            line_idx,
                            line_start_b,
                            line_end_b,
                            y_top: cur_y + 6.0,
                            height: dh + cap_h,
                            text_x_rel: 0.0,
                            marker_x_rel: 0.0,
                            align: TextAlign::Left,
                            kind: BlockKind::Image {
                                path: resolved,
                                align: attrs.align,
                                alt: cap_txt,
                                w: dw,
                                h: dh,
                                natural_w: iw,
                                natural_h: ih,
                            },
                            disp_u16: Vec::new(),
                            disp_to_raw_u16: vec![0],
                            raw_to_disp_u16: vec![0; raw_u16_len + 1],
                            disp_u16_len: 0,
                            highlight_ranges: Vec::new(),
                            layout: None,
                        });
                        cur_y += dh + cap_h + 18.0;
                        continue;
                    }
                }
                // Never leak raw `![Image](...)` markdown in Rich mode — show a clean placeholder card!
                let label = if attrs.alt.trim().is_empty() {
                    resolved.file_name().and_then(|s| s.to_str()).unwrap_or("Image").to_owned()
                } else {
                    attrs.alt
                };
                let h = 56.0f32;
                blocks.push(VisualBlock {
                    line_idx,
                    line_start_b,
                    line_end_b,
                    y_top: cur_y + 4.0,
                    height: h,
                    text_x_rel: 0.0,
                    marker_x_rel: 0.0,
                    align: TextAlign::Left,
                    kind: BlockKind::MissingImage { label },
                    disp_u16: Vec::new(),
                    disp_to_raw_u16: vec![0],
                    raw_to_disp_u16: vec![0; raw_u16_len + 1],
                    disp_u16_len: 0,
                    highlight_ranges: Vec::new(),
                    layout: None,
                });
                cur_y += h + 12.0;
                continue;
            }

            // Classify Markdown block prefix (preserve user trailing spaces after `# `, `- `, etc.)
            let leading = vis_raw.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
            let after = &vis_raw[leading..];
            let extra_indent = (leading / 2).min(4) as f32 * 14.0;

            let (kind, trim_bytes, text_x_rel, marker_x_rel, min_h, gap_after) =
                if after.starts_with("# ") {
                    (BlockKind::H1, leading + 2, 0.0, 0.0, (self.font_size * 2.25).round(), 6.0)
                } else if after.starts_with("## ") {
                    (BlockKind::H2, leading + 3, 0.0, 0.0, (self.font_size * 1.82).round(), 4.0)
                } else if after.starts_with("### ") {
                    (BlockKind::H3, leading + 4, 0.0, 0.0, (self.font_size * 1.62).round(), 3.0)
                } else if after.starts_with("#### ") {
                    (BlockKind::H4, leading + 5, 0.0, 0.0, (self.font_size * 1.56).round(), 3.0)
                } else if after.starts_with("##### ") {
                    (BlockKind::H5, leading + 6, 0.0, 0.0, (self.font_size * 1.50).round(), 2.0)
                } else if after.starts_with("###### ") {
                    (BlockKind::H6, leading + 7, 0.0, 0.0, (self.font_size * 1.62).round(), 4.0)
                } else if after.starts_with("- [ ] ") || after.starts_with("* [ ] ") {
                    (BlockKind::Task { done: false }, leading + 6, extra_indent + 26.0, extra_indent, (self.font_size * 1.62).round(), 3.0)
                } else if after.starts_with("- [x] ")
                    || after.starts_with("- [X] ")
                    || after.starts_with("* [x] ")
                    || after.starts_with("* [X] ")
                {
                    (BlockKind::Task { done: true }, leading + 6, extra_indent + 26.0, extra_indent, (self.font_size * 1.62).round(), 3.0)
                } else if after.starts_with("- ") || after.starts_with("* ") {
                    (BlockKind::Bullet, leading + 2, extra_indent + 18.0, extra_indent, (self.font_size * 1.60).round(), 2.0)
                } else if let Some((num, rest)) = parse_numbered_prefix(after) {
                    let plen = after.len() - rest.len();
                    (BlockKind::Numbered { num }, leading + plen, extra_indent + 24.0, extra_indent, (self.font_size * 1.60).round(), 3.0)
                } else if let Some(after_q) = after.strip_prefix("> ") {
                    let (qk, extra_tag) = if after_q.starts_with("[!WARNING] ") {
                        (2, 11)
                    } else if after_q.starts_with("[!CAUTION] ") {
                        (2, 11)
                    } else if after_q.starts_with("[!STICKY] ") {
                        (3, 10)
                    } else if after_q.starts_with("[!NOTE] ") {
                        (1, 8)
                    } else if after_q.starts_with("[!TIP] ") {
                        (1, 7)
                    } else {
                        (0, 0)
                    };
                    let x_sh = if qk == 3 { 18.0 } else if qk > 0 { 28.0 } else { 16.0 };
                    (BlockKind::Quote { callout: qk }, leading + 2 + extra_tag, x_sh, 0.0, (self.font_size * if qk == 3 { 2.2 } else { 1.62 }).round(), if qk == 3 { 12.0 } else { 6.0 })
                } else {
                    (BlockKind::Prose, 0, 0.0, 0.0, (self.font_size * 1.60).round(), 2.0)
                };

            let right_pad = if matches!(kind, BlockKind::Quote { .. }) { 16.0 } else { 0.0 };
            let eff_pane_w = if matches!(kind, BlockKind::Quote { callout: 3 }) {
                pane_text_w.min(480.0)
            } else {
                pane_text_w
            };
            let max_w = (eff_pane_w - text_x_rel - right_pad).max(60.0);
            let strike_all = matches!(kind, BlockKind::Task { done: true });
            let italic_all = matches!(kind, BlockKind::Quote { callout } if callout != 3);
            let on_sticky = matches!(kind, BlockKind::Quote { callout: 3 });
            let kind_tag: u8 = match kind {
                BlockKind::H1 => 1,
                BlockKind::H2 => 2,
                BlockKind::H3 => 3,
                BlockKind::H4 => 4,
                BlockKind::H5 => 5,
                BlockKind::H6 => 6,
                _ => 0,
            };
            let flags_mask = (u8::from(strike_all) << 1) | (u8::from(italic_all) << 2) | (u8::from(on_sticky) << 3);
            let max_w_bits = max_w.to_bits();
            let mut hasher = DefaultHasher::new();
            raw.hash(&mut hasher);
            trim_bytes.hash(&mut hasher);
            max_w_bits.hash(&mut hasher);
            font_bits.hash(&mut hasher);
            kind_tag.hash(&mut hasher);
            align.hash(&mut hasher);
            flags_mask.hash(&mut hasher);
            theme_id.hash(&mut hasher);
            let hkey = hasher.finish();

            let (d_layout, disp_u16, disp_to_raw_u16, raw_to_disp_u16, disp_len, highlight_ranges, words, lh) =
                if let Some(c) = self.rich_line_cache.get(&hkey).filter(|c| {
                    c.trim_bytes == trim_bytes
                        && c.max_w_bits == max_w_bits
                        && c.font_bits == font_bits
                        && c.kind_tag == kind_tag
                        && c.align == align
                        && c.flags_mask == flags_mask
                        && c.theme_id == theme_id
                        && c.raw_text == raw
                }) {
                    (
                        c.layout.clone(),
                        c.disp_u16.clone(),
                        c.disp_to_raw_u16.clone(),
                        c.raw_to_disp_u16.clone(),
                        c.disp_u16_len,
                        c.highlight_ranges.clone(),
                        c.words,
                        c.height,
                    )
                } else {
                    let stripped = strip_inline_rich(&raw, trim_bytes);
                    let wc = stripped.display.split_whitespace().count();
                    let fmt = match kind {
                        BlockKind::H1 => self.md_h1_fmt.as_ref().or(self.md_prose_fmt.as_ref()),
                        BlockKind::H2 => self.md_h2_fmt.as_ref().or(self.md_prose_fmt.as_ref()),
                        BlockKind::H3 => self.md_h3_fmt.as_ref().or(self.md_prose_fmt.as_ref()),
                        BlockKind::H4 => self.md_h4_fmt.as_ref().or(self.md_prose_fmt.as_ref()),
                        BlockKind::H5 => self.md_h5_fmt.as_ref().or(self.md_prose_fmt.as_ref()),
                        BlockKind::H6 => self.md_h6_fmt.as_ref().or(self.md_prose_fmt.as_ref()),
                        _ => self.md_prose_fmt.as_ref().or(self.mono_fmt.as_ref()),
                    };
                    let (dl, du16, dl_len, lh_val) =
                        build_styled_layout(&stripped, fmt, max_w, align, false, strike_all, italic_all, on_sticky);
                    let cached = CachedRichLine {
                        raw_text: raw,
                        trim_bytes,
                        max_w_bits,
                        font_bits,
                        kind_tag,
                        align,
                        flags_mask,
                        theme_id,
                        disp_u16: du16.clone(),
                        disp_to_raw_u16: stripped.disp_to_raw_u16.clone(),
                        raw_to_disp_u16: stripped.raw_to_disp_u16.clone(),
                        disp_u16_len: dl_len,
                        highlight_ranges: stripped.highlight_ranges.clone(),
                        words: wc,
                        height: lh_val,
                        layout: dl.clone(),
                    };
                    self.rich_line_cache.insert(hkey, cached);
                    (dl, du16, stripped.disp_to_raw_u16, stripped.raw_to_disp_u16, dl_len, stripped.highlight_ranges, wc, lh_val)
                };

            total_words += words;
            let h = lh.max(min_h);
            let pad_v = if matches!(kind, BlockKind::Quote { .. }) { 12.0 } else { 0.0 };
            let block_h = h + pad_v;
            blocks.push(VisualBlock {
                line_idx,
                line_start_b,
                line_end_b,
                y_top: cur_y,
                height: block_h,
                text_x_rel,
                marker_x_rel,
                align,
                kind,
                disp_u16,
                disp_to_raw_u16,
                raw_to_disp_u16,
                disp_u16_len: disp_len,
                highlight_ranges,
                layout: d_layout,
            });
            cur_y += block_h + gap_after;
        }

        let doc = Rc::new(RichDocLayout {
            key,
            blocks,
            total_h: cur_y + 64.0,
            encrypted: false,
            word_count: total_words,
        });
        self.gpu = Some(gpu);
        self.rich_doc = Some(Rc::clone(&doc));
        Some(doc)
    }

    pub(crate) fn image_box_rect(
        blk: &VisualBlock,
        pane: &PaneRect,
        scroll_y: f32,
        ui: &UiSnapshot,
    ) -> Option<[f32; 4]> {
        let BlockKind::Image { align, w, h, natural_w, natural_h, .. } = blk.kind else {
            return None;
        };
        let (dw, dh) = if let Some(ref drag) = ui.image_resize {
            if drag.line_idx == blk.line_idx {
                let ratio = natural_h.max(1) as f32 / natural_w.max(1) as f32;
                (drag.live_w, (drag.live_w * ratio).clamp(48.0, 560.0))
            } else {
                (w, h)
            }
        } else {
            (w, h)
        };
        let ix = match align {
            MediaAlign::Left => pane.text_x,
            MediaAlign::Center => pane.text_x + ((pane.text_area_w - dw) * 0.5).max(0.0),
            MediaAlign::Right => pane.text_x + (pane.text_area_w - dw).max(0.0),
        };
        let iy = pane.y + blk.y_top - scroll_y;
        Some([ix, iy, dw, dh])
    }

    pub(crate) fn image_handle_centers(rect: [f32; 4]) -> [(u8, f32, f32); 8] {
        let [x, y, w, h] = rect;
        [
            (0, x, y),
            (1, x + w * 0.5, y),
            (2, x + w, y),
            (3, x + w, y + h * 0.5),
            (4, x + w, y + h),
            (5, x + w * 0.5, y + h),
            (6, x, y + h),
            (7, x, y + h * 0.5),
        ]
    }

    pub(crate) fn image_toolbar_buttons(
        rect: [f32; 4],
        pane: &PaneRect,
    ) -> ([f32; 4], Vec<([f32; 4], ImageAction, &'static str)>) {
        let specs: &[(ImageAction, &str, f32)] = &[
            (ImageAction::Small, "25%", 28.0),
            (ImageAction::Medium, "50%", 28.0),
            (ImageAction::Large, "75%", 28.0),
            (ImageAction::Full, "Full", 30.0),
            (ImageAction::AlignLeft, "", 22.0),
            (ImageAction::AlignCenter, "", 22.0),
            (ImageAction::AlignRight, "", 22.0),
            (ImageAction::EditCaption, "", 22.0),
            (ImageAction::Crop, "", 22.0),
            (ImageAction::OpenFullscreen, "", 22.0),
            (ImageAction::Ocr, "OCR", 32.0),
            (ImageAction::Copy, "", 22.0),
            (ImageAction::SaveAs, "", 22.0),
            (ImageAction::Delete, "", 22.0),
        ];
        let gap = 2.0f32;
        let pad = 5.0f32;
        let inner_w: f32 = specs.iter().map(|s| s.2).sum::<f32>() + gap * (specs.len() as f32 - 1.0);
        let pill_w = inner_w + pad * 2.0;
        let pill_h = 28.0f32;
        let pill_x = (rect[0] + (rect[2] - pill_w) * 0.5)
            .clamp(pane.x + 8.0, (pane.x + pane.w - pill_w - 8.0).max(pane.x + 8.0));
        let raw_py = if rect[1] - pane.y >= 40.0 {
            rect[1] - 36.0
        } else {
            rect[1] + rect[3] + 8.0
        };
        let pill_y = raw_py.clamp(pane.y + 4.0, (pane.y + pane.h - pill_h - 4.0).max(pane.y + 4.0));
        let mut bx = pill_x + pad;
        let mut btns = Vec::with_capacity(specs.len());
        for &(act, label, bw) in specs {
            btns.push(([bx, pill_y + 3.0, bw, pill_h - 6.0], act, label));
            bx += bw + gap;
        }
        ([pill_x, pill_y, pill_w, pill_h], btns)
    }

    fn format_for_block(&self, kind: &BlockKind) -> Option<&IDWriteTextFormat> {
        match kind {
            BlockKind::H1 => self.md_h1_fmt.as_ref().or(self.md_prose_fmt.as_ref()),
            BlockKind::H2 => self.md_h2_fmt.as_ref().or(self.md_prose_fmt.as_ref()),
            BlockKind::H3 => self.md_h3_fmt.as_ref().or(self.md_prose_fmt.as_ref()),
            BlockKind::H4 => self.md_h4_fmt.as_ref().or(self.md_prose_fmt.as_ref()),
            BlockKind::H5 => self.md_h5_fmt.as_ref().or(self.md_prose_fmt.as_ref()),
            BlockKind::H6 => self.md_h6_fmt.as_ref().or(self.md_prose_fmt.as_ref()),
            BlockKind::CodeLine { .. } => self.mono_fmt.as_ref(),
            _ => self.md_prose_fmt.as_ref().or(self.mono_fmt.as_ref()),
        }
    }

    fn caret_doc_coords(
        &self,
        tab: &TabDoc,
        doc: &RichDocLayout,
        pane: &PaneRect,
        byte_pos: usize,
        default_h: f32,
    ) -> (f32, f32, f32) {
        let (line_idx, col_b) = tab.engine.byte_to_line_col(byte_pos);
        let blk = match doc.blocks.iter().find(|b| b.line_idx == line_idx) {
            Some(b) => b,
            None => return (pane.text_x, 0.0, default_h),
        };
        let ls = blk.line_start_b;
        let prefix = tab
            .engine
            .slice_bytes(ls, ls + col_b.min(blk.line_end_b.saturating_sub(ls)));
        let raw_u16 = String::from_utf8_lossy(&prefix).encode_utf16().count();

        if let BlockKind::TableRow { ref cells, .. } = blk.kind {
            if !cells.is_empty() {
                let col_w = (pane.text_area_w / cells.len() as f32).max(24.0);
                let mut ci = cells.len() - 1;
                for (idx, c) in cells.iter().enumerate() {
                    if raw_u16 <= c.raw_outer_end_u16 {
                        ci = idx;
                        break;
                    }
                }
                let cell = &cells[ci];
                let local_raw = raw_u16
                    .saturating_sub(cell.raw_start_u16)
                    .min(cell.raw_to_disp_u16.len().saturating_sub(1));
                let disp_u16 = cell
                    .raw_to_disp_u16
                    .get(local_raw)
                    .copied()
                    .unwrap_or(cell.disp_u16_len as u16) as usize;
                let cell_x = pane.text_x + ci as f32 * col_w + 10.0;
                if let Some(ref l) = cell.layout {
                    let (cx, cy, ch) = unsafe {
                        layout_caret_metrics(
                            &self.dwrite,
                            self.md_prose_fmt.as_ref().or(self.mono_fmt.as_ref()),
                            l,
                            &cell.disp_u16,
                            disp_u16,
                            (col_w - 20.0).max(16.0),
                            dwrite_align_for(cell.align),
                            blk.height.min(default_h),
                        )
                    };
                    return (cell_x + cx, blk.y_top + 7.0 + cy, ch);
                }
                return (cell_x, blk.y_top + 7.0, blk.height.min(default_h));
            }
        }

        let disp_u16 = blk
            .raw_to_disp_u16
            .get(raw_u16)
            .copied()
            .unwrap_or(blk.disp_u16_len as u16) as usize;
        let pad_top = if matches!(blk.kind, BlockKind::Quote { .. }) { 6.0 } else { 0.0 };
        let right_pad = if matches!(blk.kind, BlockKind::Quote { .. }) { 16.0 } else { 0.0 };
        let max_w = if matches!(blk.kind, BlockKind::CodeLine { .. }) {
            (pane.text_area_w - 28.0).max(60.0)
        } else {
            (pane.text_area_w - blk.text_x_rel - right_pad).max(60.0)
        };
        if let Some(ref l) = blk.layout {
            let (cx, cy, ch) = unsafe {
                layout_caret_metrics(
                    &self.dwrite,
                    self.format_for_block(&blk.kind),
                    l,
                    &blk.disp_u16,
                    disp_u16,
                    max_w,
                    dwrite_align_for(blk.align),
                    blk.height.min(default_h),
                )
            };
            return (pane.text_x + blk.text_x_rel + cx, blk.y_top + pad_top + cy, ch);
        }
        (pane.text_x + blk.text_x_rel, blk.y_top, blk.height.min(default_h))
    }

    /// Returns exact `(x_dip_in_pane, y_in_doc, caret_h)` for a buffer byte offset in Rich Clean mode.
    pub(crate) fn caret_pos_in_rich_doc(
        &mut self,
        tab: &TabDoc,
        byte_pos: usize,
        _ui: &UiSnapshot,
        vault_root: &Path,
    ) -> (f32, f32, f32) {
        let m = self.last_metrics;
        let lh = self.line_height();
        let Some(doc) = self.ensure_rich_doc_layout(tab, m.primary.text_area_w, vault_root) else {
            return (m.primary.text_x, 0.0, lh);
        };
        self.caret_doc_coords(tab, &doc, &m.primary, byte_pos, lh)
    }

    pub(crate) fn selection_toolbar_buttons(
        &self,
        tab: &TabDoc,
        doc: &RichDocLayout,
        pane: &PaneRect,
        ui: &UiSnapshot,
        line_h: f32,
    ) -> Option<([f32; 4], [([f32; 4], u8); 6])> {
        if ui.selecting
            || tab.read_only
            || ui.overlay != OverlayKind::None
            || ui.popover != PopoverKind::None
            || ui.context_menu.open
            || ui.selected_media_line.is_some()
            || pane.w < 240.0
        {
            return None;
        }
        let (sel_s, sel_e) = tab.selection_range()?;
        let (x0, y0_doc, h0) = self.caret_doc_coords(tab, doc, pane, sel_s, line_h);
        let (x1, y1_doc, _) = self.caret_doc_coords(tab, doc, pane, sel_e, line_h);
        let scroll_y = tab.scroll_px as f32;
        let sel_screen_y = pane.y + y0_doc - scroll_y;
        if sel_screen_y + h0 < pane.y - 4.0 || sel_screen_y > pane.y + pane.h - 8.0 {
            return None;
        }
        let mid_x = if (y1_doc - y0_doc).abs() < 4.0 { (x0 + x1) * 0.5 } else { x0 + 60.0 };
        let pw = 178.0f32;
        let ph = 30.0f32;
        let px = (mid_x - pw * 0.5).clamp(pane.x + 10.0, (pane.x + pane.w - pw - 10.0).max(pane.x + 10.0));
        let above_y = sel_screen_y - ph - 8.0;
        let py = if above_y >= pane.y + 8.0 {
            above_y
        } else {
            (sel_screen_y + h0 + 6.0).min(pane.y + pane.h - ph - 8.0)
        };
        let mut btns = [([0.0; 4], 0u8); 6];
        for i in 0..6u8 {
            btns[i as usize] = ([px + 5.0 + i as f32 * 28.0, py + 3.0, 26.0, 24.0], i);
        }
        Some(([px, py, pw, ph], btns))
    }

    fn hit_test_block_at_doc_xy(
        &self,
        x: f32,
        doc_y: f32,
        blk: &VisualBlock,
        pane: &PaneRect,
        tab: &TabDoc,
    ) -> usize {
        if let BlockKind::TableRow { ref cells, .. } = blk.kind {
            if !cells.is_empty() {
                let col_w = (pane.text_area_w / cells.len() as f32).max(24.0);
                let ci = (((x - pane.text_x) / col_w).floor().max(0.0) as usize).min(cells.len() - 1);
                let cell = &cells[ci];
                if let Some(ref layout) = cell.layout {
                    let rel_x = (x - (pane.text_x + ci as f32 * col_w + 10.0)).max(0.0);
                    let rel_y = (doc_y - (blk.y_top + 7.0)).max(0.0);
                    let disp_pos = unsafe {
                        hit_test_layout_point_with_ws(
                            &self.dwrite,
                            self.md_prose_fmt.as_ref().or(self.mono_fmt.as_ref()),
                            layout,
                            &cell.disp_u16,
                            rel_x,
                            rel_y,
                            dwrite_align_for(cell.align),
                            blk.height,
                        )
                    }
                    .min(cell.disp_u16_len);
                    let local_raw = cell.disp_to_raw_u16.get(disp_pos).copied().unwrap_or(0) as usize;
                    return tab
                        .engine
                        .line_utf16_to_byte(blk.line_idx, cell.raw_start_u16 + local_raw);
                }
                return tab.engine.line_utf16_to_byte(blk.line_idx, cell.raw_start_u16);
            }
        }
        let pad_top = if matches!(blk.kind, BlockKind::Quote { .. }) { 6.0 } else { 0.0 };
        if let Some(ref layout) = blk.layout {
            let rel_x = (x - (pane.text_x + blk.text_x_rel)).max(0.0);
            let rel_y = (doc_y - (blk.y_top + pad_top)).max(0.0);
            let disp_pos = unsafe {
                hit_test_layout_point_with_ws(
                    &self.dwrite,
                    self.format_for_block(&blk.kind),
                    layout,
                    &blk.disp_u16,
                    rel_x,
                    rel_y,
                    dwrite_align_for(blk.align),
                    blk.height,
                )
            }
            .min(blk.disp_u16_len);
            let raw_u16 = blk.disp_to_raw_u16.get(disp_pos).copied().unwrap_or(0) as usize;
            return tab.engine.line_utf16_to_byte(blk.line_idx, raw_u16);
        }
        blk.line_start_b
    }

    /// Moves one visible glyph left/right across Clean Markdown, skipping invisible syntax markers.
    pub(crate) fn step_caret_horizontal_rich(
        &mut self,
        tab: &TabDoc,
        byte_pos: usize,
        dir: isize,
        vault_root: &Path,
    ) -> usize {
        let m = self.last_metrics;
        let Some(doc) = self.ensure_rich_doc_layout(tab, m.primary.text_area_w, vault_root) else {
            return byte_pos;
        };
        if doc.encrypted || doc.blocks.is_empty() {
            return byte_pos;
        }
        let (line_idx, col_b) = tab.engine.byte_to_line_col(byte_pos);
        let Some(b_idx) = doc.blocks.iter().position(|b| b.line_idx == line_idx) else {
            return byte_pos;
        };
        let blk = &doc.blocks[b_idx];
        let ls = blk.line_start_b;
        let raw_u16 = {
            let prefix = tab.engine.slice_bytes(ls, ls + col_b.min(blk.line_end_b.saturating_sub(ls)));
            String::from_utf8_lossy(&prefix).encode_utf16().count()
        };

        if let BlockKind::TableRow { ref cells, .. } = blk.kind {
            if !cells.is_empty() {
                let ci = cells
                    .iter()
                    .position(|c| raw_u16 <= c.raw_outer_end_u16)
                    .unwrap_or(cells.len() - 1);
                let cell = &cells[ci];
                if dir > 0 && raw_u16 < cell.raw_end_u16 {
                    if raw_u16 < cell.raw_start_u16 {
                        return tab.engine.line_utf16_to_byte(line_idx, cell.raw_start_u16);
                    }
                    let local_raw = raw_u16 - cell.raw_start_u16;
                    let disp = cell.raw_to_disp_u16.get(local_raw).copied().unwrap_or(0) as usize;
                    if disp < cell.disp_u16_len {
                        let next_r = cell.disp_to_raw_u16[(disp + 1).min(cell.disp_u16_len)] as usize;
                        return tab.engine.line_utf16_to_byte(line_idx, cell.raw_start_u16 + next_r);
                    }
                }
                if dir < 0 && raw_u16 > cell.raw_start_u16 {
                    let local_raw = (raw_u16 - cell.raw_start_u16).min(cell.raw_to_disp_u16.len().saturating_sub(1));
                    let disp = cell.raw_to_disp_u16.get(local_raw).copied().unwrap_or(0) as usize;
                    if disp > 0 {
                        let prev_r = cell.disp_to_raw_u16[disp - 1] as usize;
                        return tab.engine.line_utf16_to_byte(line_idx, cell.raw_start_u16 + prev_r);
                    }
                }
                if dir > 0 && ci + 1 < cells.len() {
                    return tab.engine.line_utf16_to_byte(line_idx, cells[ci + 1].raw_start_u16);
                }
                if dir < 0 && ci > 0 {
                    return tab.engine.line_utf16_to_byte(line_idx, cells[ci - 1].raw_end_u16);
                }
                if dir > 0 {
                    for nb in &doc.blocks[b_idx + 1..] {
                        if !matches!(nb.kind, BlockKind::TableSep) {
                            let r0 = nb.disp_to_raw_u16.first().copied().unwrap_or(0) as usize;
                            return tab.engine.line_utf16_to_byte(nb.line_idx, r0);
                        }
                    }
                    return tab.engine.len_bytes();
                } else {
                    for pb in doc.blocks[..b_idx].iter().rev() {
                        if !matches!(pb.kind, BlockKind::TableSep) {
                            let r_end = pb.disp_to_raw_u16.get(pb.disp_u16_len).copied().unwrap_or(0) as usize;
                            return tab.engine.line_utf16_to_byte(pb.line_idx, r_end).min(pb.line_end_b);
                        }
                    }
                    return tab.engine.line_start_byte(doc.blocks[0].line_idx);
                }
            }
        }

        let disp = blk.raw_to_disp_u16.get(raw_u16).copied().unwrap_or(0) as usize;
        if dir > 0 {
            if disp < blk.disp_u16_len {
                let step = blk
                    .disp_u16
                    .get(disp)
                    .filter(|&&u| (0xD800..=0xDBFF).contains(&u) && disp + 1 < blk.disp_u16_len)
                    .map(|_| 2usize)
                    .unwrap_or(1usize);
                let next_r = blk.disp_to_raw_u16[(disp + step).min(blk.disp_u16_len)] as usize;
                let cand = tab.engine.line_utf16_to_byte(line_idx, next_r);
                if cand > byte_pos {
                    return cand;
                }
            }
            for nb in &doc.blocks[b_idx + 1..] {
                if !matches!(nb.kind, BlockKind::TableSep) {
                    let r0 = nb.disp_to_raw_u16.first().copied().unwrap_or(0) as usize;
                    return tab.engine.line_utf16_to_byte(nb.line_idx, r0);
                }
            }
            return tab.engine.len_bytes();
        } else {
            if disp > 0 {
                let step = blk
                    .disp_u16
                    .get(disp - 1)
                    .filter(|&&u| (0xDC00..=0xDFFF).contains(&u) && disp >= 2)
                    .map(|_| 2usize)
                    .unwrap_or(1usize);
                let prev_r = blk.disp_to_raw_u16[disp - step] as usize;
                let cand = tab.engine.line_utf16_to_byte(line_idx, prev_r);
                if cand < byte_pos {
                    return cand;
                }
            }
            for pb in doc.blocks[..b_idx].iter().rev() {
                if !matches!(pb.kind, BlockKind::TableSep) {
                    let r_end = pb.disp_to_raw_u16.get(pb.disp_u16_len).copied().unwrap_or(0) as usize;
                    return tab.engine.line_utf16_to_byte(pb.line_idx, r_end).min(pb.line_end_b);
                }
            }
            return tab.engine.line_start_byte(doc.blocks[0].line_idx);
        }
    }

    /// Moves visual row by visual row across wrapped paragraphs and blocks in Clean Markdown.
    pub(crate) fn move_caret_vertical_rich(
        &mut self,
        tab: &TabDoc,
        byte_pos: usize,
        delta_lines: isize,
        preferred_x: Option<f32>,
        vault_root: &Path,
    ) -> (usize, f32) {
        let m = self.last_metrics;
        let pane = m.primary;
        let lh = self.line_height();
        let Some(doc) = self.ensure_rich_doc_layout(tab, pane.text_area_w, vault_root) else {
            return (byte_pos, preferred_x.unwrap_or(pane.text_x));
        };
        if doc.encrypted || doc.blocks.is_empty() {
            return (byte_pos, preferred_x.unwrap_or(pane.text_x));
        }
        let (cx, cy, ch) = self.caret_doc_coords(tab, &doc, &pane, byte_pos, lh);
        let target_x = preferred_x.unwrap_or(cx);
        let (line_idx, _) = tab.engine.byte_to_line_col(byte_pos);
        let cur_bi = doc.blocks.iter().position(|b| b.line_idx == line_idx).unwrap_or(0);
        let cur_blk = &doc.blocks[cur_bi];

        let mut target_y = if delta_lines.abs() == 1 {
            if delta_lines > 0 {
                cy + ch + 4.0
            } else {
                cy - 4.0
            }
        } else {
            cy + delta_lines as f32 * lh
        };

        // Ensure multi-line movement crosses non-text blocks cleanly without getting trapped
        if delta_lines == 1 && target_y >= cur_blk.y_top + cur_blk.height && cur_bi + 1 < doc.blocks.len() {
            let mut ni = cur_bi + 1;
            while ni + 1 < doc.blocks.len() && matches!(doc.blocks[ni].kind, BlockKind::TableSep) {
                ni += 1;
            }
            target_y = doc.blocks[ni].y_top + (doc.blocks[ni].height * 0.5).min(lh * 0.5);
        } else if delta_lines == -1 && target_y < cur_blk.y_top && cur_bi > 0 {
            let mut pi = cur_bi - 1;
            while pi > 0 && matches!(doc.blocks[pi].kind, BlockKind::TableSep) {
                pi -= 1;
            }
            let pb = &doc.blocks[pi];
            target_y = (pb.y_top + pb.height - 6.0).max(pb.y_top + 2.0);
        }

        if target_y <= doc.blocks[0].y_top {
            let b0 = &doc.blocks[0];
            return (self.hit_test_block_at_doc_xy(target_x, b0.y_top + 2.0, b0, &pane, tab), target_x);
        }
        let last_blk = &doc.blocks[doc.blocks.len() - 1];
        if target_y >= last_blk.y_top + last_blk.height {
            return (
                self.hit_test_block_at_doc_xy(target_x, last_blk.y_top + last_blk.height - 2.0, last_blk, &pane, tab),
                target_x,
            );
        }

        let idx = match doc
            .blocks
            .binary_search_by(|b| b.y_top.partial_cmp(&target_y).unwrap_or(std::cmp::Ordering::Less))
        {
            Ok(i) => i,
            Err(0) => 0,
            Err(i) => (i - 1).min(doc.blocks.len() - 1),
        };
        let mut blk = &doc.blocks[idx];
        if matches!(blk.kind, BlockKind::TableSep) {
            let alt_i = if delta_lines >= 0 {
                (idx + 1).min(doc.blocks.len() - 1)
            } else {
                idx.saturating_sub(1)
            };
            blk = &doc.blocks[alt_i];
            target_y = blk.y_top + 4.0;
        }
        (self.hit_test_block_at_doc_xy(target_x, target_y, blk, &pane, tab), target_x)
    }

    pub(crate) fn hit_test_rich_doc(
        &mut self,
        x: f32,
        y: f32,
        tab: &TabDoc,
        ui: &UiSnapshot,
        vault_root: &Path,
    ) -> Option<RichHitResult> {
        let m = self.last_metrics;
        let pane = m.primary;
        let doc = self.ensure_rich_doc_layout(tab, pane.text_area_w, vault_root)?;
        if doc.encrypted || doc.blocks.is_empty() {
            return None;
        }
        let scroll_y = tab.scroll_px as f32;

        // Priority 0: Floating Selection Formatting Pill
        if let Some((_pill, btns)) = self.selection_toolbar_buttons(tab, &doc, &pane, ui, self.line_height()) {
            for (br, btn_id) in btns {
                if x >= br[0] && x <= br[0] + br[2] && y >= br[1] && y <= br[1] + br[3] {
                    return Some(RichHitResult::SelectionFmt { btn: btn_id });
                }
            }
        }

        // Priority 1: Active image resize handles & attached toolbar buttons (guarded inside pane viewport)
        if y >= pane.y && y <= pane.y + pane.h {
            if let Some(sel_line) = ui.selected_media_line {
                if let Some(blk) = doc.blocks.iter().find(|b| b.line_idx == sel_line) {
                    if let Some(rect) = Self::image_box_rect(blk, &pane, scroll_y, ui) {
                        let (_pill, btns) = Self::image_toolbar_buttons(rect, &pane);
                        for (br, act, _) in btns {
                            if x >= br[0] && x <= br[0] + br[2] && y >= br[1] && y <= br[1] + br[3] {
                                return Some(RichHitResult::ImageToolbar {
                                    line_idx: blk.line_idx,
                                    action: act,
                                });
                            }
                        }
                        for (hid, hx, hy) in Self::image_handle_centers(rect) {
                            if (x - hx).abs() <= 9.0 && (y - hy).abs() <= 9.0 {
                                return Some(RichHitResult::ImageHandle {
                                    line_idx: blk.line_idx,
                                    handle: hid,
                                });
                            }
                        }
                    }
                }
            }

            // Priority 1b: Active table +Col / +Row edge pills
            let (caret_line, _) = tab.engine.byte_to_line_col(tab.cursor);
            if let Some(ci) = doc.blocks.iter().position(|b| b.line_idx == caret_line) {
                if matches!(doc.blocks[ci].kind, BlockKind::TableRow { .. } | BlockKind::TableSep) {
                    let mut t_first = ci;
                    while t_first > 0 && matches!(doc.blocks[t_first - 1].kind, BlockKind::TableRow { .. } | BlockKind::TableSep) {
                        t_first -= 1;
                    }
                    let mut t_last = ci;
                    while t_last + 1 < doc.blocks.len() && matches!(doc.blocks[t_last + 1].kind, BlockKind::TableRow { .. } | BlockKind::TableSep) {
                        t_last += 1;
                    }
                    let fb = &doc.blocks[t_first];
                    let fy = pane.y + fb.y_top - scroll_y;
                    let col_x = pane.text_x + pane.text_area_w + 4.0;
                    if x >= col_x && x <= col_x + 26.0 && y >= fy + 2.0 && y <= fy + fb.height - 2.0 {
                        return Some(RichHitResult::TableAddCol { line_idx: fb.line_idx });
                    }
                    let lb = &doc.blocks[t_last];
                    let ly = pane.y + lb.y_top - scroll_y + lb.height + 2.0;
                    let rx = pane.text_x + pane.text_area_w * 0.5 - 24.0;
                    if x >= rx && x <= rx + 48.0 && y >= ly && y <= ly + 18.0 {
                        return Some(RichHitResult::TableAddRow { line_idx: lb.line_idx });
                    }
                }
            }
        }

        let doc_y = (y - pane.y + scroll_y).max(0.0);
        let idx = match doc
            .blocks
            .binary_search_by(|b| b.y_top.partial_cmp(&doc_y).unwrap_or(std::cmp::Ordering::Less))
        {
            Ok(i) => i,
            Err(0) => 0,
            Err(i) => (i - 1).min(doc.blocks.len() - 1),
        };
        let blk = &doc.blocks[idx];

        match &blk.kind {
            BlockKind::Image { path, alt, .. } => {
                if let Some([ix, iy, iw, ih]) = Self::image_box_rect(blk, &pane, scroll_y, ui) {
                    if x >= ix && x <= ix + iw && y >= iy - 2.0 && y <= iy + ih + 2.0 {
                        return Some(RichHitResult::Image {
                            line_idx: blk.line_idx,
                            path: path.clone(),
                        });
                    }
                    if !alt.is_empty() && x >= ix && x <= ix + iw && y > iy + ih + 2.0 && y <= iy + ih + 22.0 {
                        return Some(RichHitResult::ImageCaptionClick { line_idx: blk.line_idx });
                    }
                    let byte_pos = if x > ix + iw { blk.line_end_b } else { blk.line_start_b };
                    return Some(RichHitResult::TextByte { byte_pos });
                }
            }
            BlockKind::CodeLine { is_opening: true, .. } => {
                let copy_x = pane.text_x + pane.text_area_w - 64.0;
                if x >= copy_x && x <= pane.text_x + pane.text_area_w - 6.0 && doc_y <= blk.y_top + 28.0 {
                    return Some(RichHitResult::CodeCopy { line_idx: blk.line_idx });
                }
            }
            BlockKind::Sketch { path, .. } => {
                if doc_y <= blk.y_top + blk.height + 6.0 {
                    return Some(RichHitResult::Sketch {
                        line_idx: blk.line_idx,
                        path: path.clone(),
                    });
                }
            }
            BlockKind::Audio { path, .. } => {
                if doc_y <= blk.y_top + blk.height + 6.0 {
                    return Some(RichHitResult::Audio { path: path.clone() });
                }
            }
            BlockKind::Task { .. } => {
                let cb_x = pane.text_x + blk.marker_x_rel;
                if x >= cb_x - 4.0 && x <= cb_x + 22.0 {
                    return Some(RichHitResult::TaskCheckbox { line_idx: blk.line_idx });
                }
            }
            _ => {}
        }

        Some(RichHitResult::TextByte {
            byte_pos: self.hit_test_block_at_doc_xy(x, doc_y, blk, &pane, tab),
        })
    }

    pub fn render(
        &mut self,
        width_px: u32,
        height_px: u32,
        tabs: &mut [TabDoc],
        ui: &UiSnapshot,
        vault_root: &Path,
        playing_audio: Option<&Path>,
    ) {
        if width_px != self.width_px || height_px != self.height_px {
            self.resize(width_px, height_px);
        }
        if !self.ensure_gpu() {
            return;
        }
        let scale = self.dpi / 96.0;
        let width = width_px as f32 / scale;
        let height = height_px as f32 / scale;

        let active_idx = ui.active_tab.min(tabs.len().saturating_sub(1));
        {
            let vtabs_w = if ui.reading_mode { 0.0 } else { crate::vault_painter::vtabs_layout_width(ui, width) };
            let (_fw, _lw) = if ui.reading_mode { (0.0, 0.0) } else { sidebar_dims(ui, (width - vtabs_w).max(200.0)) };
            let approx_w = (width - vtabs_w - _fw - _lw - 90.0).max(120.0);
            let wrap_cols = if ui.word_wrap {
                Some(((approx_w / (self.font_size * 0.60)).floor() as usize).max(12))
            } else {
                None
            };
            let t = &mut tabs[active_idx];
            t.display.sync(&t.engine, t.revision, wrap_cols, 4);
        }

        // Pre-build Rc<RichDocLayout> BEFORE final metrics so scrollbar thumb reflects exact pixels (zero TabDoc clones!)
        let pre_metrics = self.compute_metrics(width, height, tabs, ui, vault_root);
        let rich_mode = self.is_rich_clean(&tabs[active_idx], ui);
        let rich_layout_opt = if rich_mode {
            let doc = self.ensure_rich_doc_layout(&tabs[active_idx], pre_metrics.primary.text_area_w, vault_root);
            if let Some(ref d) = doc {
                let max_px = (d.total_h - pre_metrics.primary.h).max(0.0) as f64;
                tabs[active_idx].scroll_px = tabs[active_idx].scroll_px.clamp(0.0, max_px);
                tabs[active_idx].target_scroll_px = tabs[active_idx].target_scroll_px.clamp(0.0, max_px);
            }
            doc
        } else {
            None
        };

        let metrics = self.compute_metrics(width, height, tabs, ui, vault_root);
        self.last_metrics = metrics;

        if self.layout_cache.len() > 640 {
            evict_half_map(&mut self.layout_cache, 512);
        }

        let Some(gpu) = self.gpu.take() else { return };
        let dc = &gpu.dc;
        let theme = self.theme;

        // Decode embedded 64x64 optical UI squircle logo ONCE into GPU memory (zero disk I/O).
        if self.app_logo.is_none() {
            const LOGO_PNG: &[u8] = include_bytes!("../../assets/icons/slate_ui.png");
            if let Ok((px, w, h)) = decode_image_bytes_pbgra(LOGO_PNG) {
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS(0),
                    ..Default::default()
                };
                if let Ok(bmp) = unsafe {
                    dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr() as *const _), w * 4, &props)
                } {
                    self.app_logo = Some((bmp, w, h));
                }
            }
        }

        // Preload ONLY visible images/sketches overlapping the viewport!
        let mut loaded_images: Vec<Option<(ID2D1Bitmap1, u32, u32)>> = Vec::new();
        let mut loaded_sketches: Vec<Option<Vec<InkStroke>>> = Vec::new();
        if let Some(ref doc) = rich_layout_opt {
            loaded_images.resize(doc.blocks.len(), None);
            loaded_sketches.resize(doc.blocks.len(), None);
            let scroll_y = tabs[active_idx].scroll_px as f32;
            let vis_top = scroll_y - 120.0;
            let vis_bot = scroll_y + metrics.primary.h + 120.0;
            for (i, blk) in doc.blocks.iter().enumerate() {
                if blk.y_top + blk.height < vis_top {
                    continue;
                }
                if blk.y_top > vis_bot {
                    break;
                }
                if let BlockKind::Image { ref path, .. } = blk.kind {
                    loaded_images[i] = unsafe { self.get_or_load_image(dc, path) };
                } else if let BlockKind::Sketch { ref path, .. } = blk.kind {
                    loaded_sketches[i] = Some(self.get_or_load_sketch(path));
                }
            }
        }

        // Preload ONLY visible PDF pages directly into GPU memory (ZERO PNGs on disk!)
        let mut pdf_page_bmps: Vec<(u32, ID2D1Bitmap1)> = Vec::new();
        if let Some(ref pdf) = tabs[active_idx].pdf {
            let pdf_pane = metrics.pdf_pane(width);
            let (placements, total_pdf_h) = crate::pdf_painter::pdf_page_placements(pdf, &pdf_pane);
            let view_h = (pdf_pane.h - crate::pdf_painter::PDF_TOOLBAR_H).max(1.0);
            let max_scroll = (total_pdf_h - view_h).max(0.0) as f64;
            tabs[active_idx].scroll_px = tabs[active_idx].scroll_px.clamp(0.0, max_scroll);
            tabs[active_idx].target_scroll_px = tabs[active_idx].target_scroll_px.clamp(0.0, max_scroll);
            let cur_scroll = tabs[active_idx].scroll_px as f32;
            let scale = self.dpi / 96.0;
            for pl in &placements {
                let py = crate::pdf_painter::PDF_TOOLBAR_H + pl.y_doc - cur_scroll;
                if py + pl.h < -200.0 || py > pdf_pane.h + 200.0 {
                    continue;
                }
                let desired_px = (pl.w * scale).round().max(384.0) as u32;
                if let Some((bmp, _, _)) = unsafe {
                    crate::pdf_painter::ensure_pdf_page_bitmap(
                        dc,
                        &mut self.pdf_page_cache,
                        &pdf.path,
                        &pdf.doc_hash,
                        pl.page_idx,
                        desired_px,
                    )
                } {
                    pdf_page_bmps.push((pl.page_idx, bmp));
                }
            }
            if pdf.show_thumbs {
                let (_, thumbs) = crate::pdf_painter::pdf_thumbs_strip_rects(pdf, &pdf_pane);
                for (_, pg) in thumbs {
                    if pdf_page_bmps.iter().any(|(idx, _)| *idx == pg) {
                        continue;
                    }
                    if let Some((bmp, _, _)) = unsafe {
                        crate::pdf_painter::ensure_pdf_page_bitmap(
                            dc,
                            &mut self.pdf_page_cache,
                            &pdf.path,
                            &pdf.doc_hash,
                            pg,
                            240,
                        )
                    } {
                        pdf_page_bmps.push((pg, bmp));
                    }
                }
            }
        }

        // Put GPU temporarily back if draw_vault_drawer needs `self.get_or_load_image` -> wait:
        let lightbox_bmp = ui
            .vault
            .lightbox_path
            .as_ref()
            .filter(|_| ui.overlay == OverlayKind::ImageLightbox)
            .and_then(|p| unsafe { self.get_or_load_image(dc, p) });

        // Put gpu in local binding for drawing without &mut self conflicts
        self.gpu = Some(gpu);
        let Some(g0) = self.gpu.take() else { return };
        let dc_com = g0.dc.clone();
        let brush_com = g0.brush.clone();
        let rs_com = g0.round_stroke.clone();
        self.gpu = Some(g0);
        self.sticky_hits.clear();
        self.fold_hits.clear();
        let dc = &dc_com;
        let brush = &brush_com;
        let rs = rs_com.as_ref();

        let draw_ok = unsafe {
            dc.BeginDraw();
            dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));

            // 1. Frosted Mica Titlebar
            let chrome_color = if ui.has_mica { theme.chrome_bg } else { theme.chrome_bg_opaque };
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            self.fill_rect(dc, brush, 0.0, 0.0, width, TITLEBAR_H, chrome_color);
            self.draw_titlebar(dc, brush, rs, width, tabs, ui, vault_root, &metrics);

            // 2. Atmospheric Atelier studio desk gradient & crisp titlebar divider
            let canvas_top = color_mix(
                theme.canvas_bg,
                theme.accent,
                if theme.kind.is_dark() { 0.045 } else { 0.028 },
            );
            let canvas_bot = if theme.kind.is_dark() {
                color_mix(theme.canvas_bg, hex(0x000000, 1.0), 0.22)
            } else {
                color_mix(theme.canvas_bg, hex(0x0F172A, 1.0), 0.055)
            };
            self.fill_linear_gradient_rect(
                dc,
                0.0,
                metrics.editor_top,
                width,
                metrics.editor_h,
                (0.0, metrics.editor_top),
                (width * 0.25, metrics.editor_top + metrics.editor_h),
                &[(0.0, canvas_top), (0.45, theme.canvas_bg), (1.0, canvas_bot)],
            );
            self.fill_rect(dc, brush, 0.0, TITLEBAR_H - 1.0, width, 1.0, theme.border_subtle);

            // 3. Main Workspace (Tasks OR Gallery Grid OR Live Native PDF OR Active Note Writing Page)
            if ui.vault.open && ui.vault.view == VaultView::Tasks {
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.draw_tasks_workspace(dc, brush, rs, ui, &metrics);
            } else if ui.vault.open && ui.vault.gallery_mode {
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.draw_gallery_workspace(dc, brush, rs, tabs, ui, vault_root, &metrics);
            } else if let Some(ref pdf) = tabs[active_idx].pdf {
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                let pdf_pane = metrics.pdf_pane(width);
                self.draw_pdf_workspace(
                    dc,
                    brush,
                    rs,
                    pdf,
                    &pdf_pane,
                    tabs[active_idx].scroll_px as f32,
                    &pdf_page_bmps,
                    self.dpi / 96.0,
                    ui.hover_region,
                    ui.caret_visible,
                );
            } else {
                let sheet_col = if theme.kind.is_dark() {
                    match ui.sheet_tint.as_str() {
                        "cream" => hex(0x211D17, 1.0),
                        "yellow" => hex(0x231F14, 1.0),
                        "sky" => hex(0x141F2D, 1.0),
                        "sage" => hex(0x13211B, 1.0),
                        "rose" => hex(0x25171F, 1.0),
                        "lavender" => hex(0x1C172B, 1.0),
                        "sand" => hex(0x221C16, 1.0),
                        "slate" => hex(0x1E222C, 1.0),
                        "graphite" => hex(0x161920, 1.0),
                        _ => theme.sheet_bg,
                    }
                } else {
                    match ui.sheet_tint.as_str() {
                        "cream" => hex(0xFFFDF5, 1.0),
                        "yellow" => hex(0xFEF9D9, 1.0),
                        "sky" => hex(0xF0F7FF, 1.0),
                        "sage" => hex(0xEFFBF5, 1.0),
                        "rose" => hex(0xFFF2F5, 1.0),
                        "lavender" => hex(0xF6F3FF, 1.0),
                        "sand" => hex(0xFBF3E8, 1.0),
                        "slate" => hex(0xEDF0F5, 1.0),
                        "graphite" => hex(0xEFE7DA, 1.0),
                        _ => theme.sheet_bg,
                    }
                };
                if let Some(ref doc) = rich_layout_opt {
                    let (ps_x, ps_y, ps_w, ps_h) = if metrics.primary.w > metrics.primary.text_area_w + 68.0 {
                        let sx = metrics.primary.text_x - 36.0;
                        let sw = metrics.primary.text_area_w + 72.0;
                        let sy = metrics.primary.y + 8.0;
                        let sh = (metrics.primary.h - 14.0).max(40.0);
                        self.fill_soft_shadow_rounded(dc, brush, sx, sy + 2.0, sw, sh, 16.0, 11.0);
                        self.fill_elevated_surface(dc, brush, sx, sy, sw, sh, 16.0, sheet_col, theme.border_subtle);
                        self.draw_top_glass_rim(dc, brush, sx, sy, sw, 16.0);
                        // Signature Atelier bookmark gradient hairline along top of paper sheet
                        let bm_hi = color_mix(theme.accent, hex(0xFFFFFF, 1.0), if theme.kind.is_dark() { 0.18 } else { 0.34 });
                        self.fill_linear_gradient_rounded(
                            dc,
                            sx + 24.0,
                            sy + 0.8,
                            (sw * 0.28).clamp(80.0, 180.0),
                            2.6,
                            1.3,
                            (sx + 24.0, sy),
                            (sx + 24.0 + (sw * 0.28).clamp(80.0, 180.0), sy),
                            &[(0.0, theme.accent), (0.65, bm_hi), (1.0, D2D1_COLOR_F { a: 0.0, ..theme.accent })],
                        );
                        (sx, sy, sw, sh)
                    } else {
                        self.fill_rect(dc, brush, metrics.primary.x, metrics.primary.y, metrics.primary.w, metrics.primary.h, sheet_col);
                        (metrics.primary.x, metrics.primary.y, metrics.primary.w, metrics.primary.h)
                    };
                    self.draw_page_template(dc, brush, &ui.page_style, ps_x, ps_y, ps_w, ps_h, tabs[active_idx].scroll_px as f32);
                    if metrics.action_bar_h > 1.0 && !doc.encrypted {
                        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                        self.draw_action_bar(dc, brush, rs, &tabs[active_idx], ui, vault_root, &metrics);
                    }
                    if doc.encrypted {
                        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                        self.draw_locked_note_screen(
                            dc,
                            brush,
                            rs,
                            metrics.primary.x,
                            metrics.primary.y,
                            metrics.primary.w,
                            metrics.primary.h,
                        );
                    } else {
                        let active = &tabs[active_idx];
                        let is_scrolling = (active.scroll_px - active.target_scroll_px).abs() > 0.5 || ui.dragging_scroll;
                        dc.SetTextAntialiasMode(if is_scrolling {
                            D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE
                        } else {
                            D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE
                        });
                        let rich_top_line = if active.scroll_px > 48.0 {
                            let sy = active.scroll_px as f32 + 24.0;
                            doc.blocks.iter().find(|b| b.y_top + b.height > sy).map(|b| b.line_idx).unwrap_or(0)
                        } else {
                            0
                        };
                        self.draw_rich_doc_pane(
                            dc,
                            brush,
                            rs,
                            active,
                            ui,
                            vault_root,
                            &metrics.primary,
                            doc,
                            sheet_col,
                            &loaded_images,
                            &loaded_sketches,
                            playing_audio,
                        );
                        if rich_top_line > 0 && active.is_markdown {
                            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                            self.draw_sticky_heading_bar(dc, brush, active, &metrics.primary, rich_top_line, ui);
                        }
                        if active.is_markdown && doc.word_count > 0 && ps_w >= 260.0 {
                            let words = doc.word_count;
                            let mins = (words / 200).max(1);
                            let info = if words == 1 {
                                "1 word".to_owned()
                            } else {
                                format!("{words} words · {mins} min")
                            };
                            let pw = (info.chars().count() as f32 * 6.2 + 18.0).clamp(66.0, 156.0);
                            let px = ps_x + ps_w - pw - 16.0;
                            let py = (ps_y + ps_h - 26.0).max(metrics.primary.y + 40.0);
                            if let Some(ref ufmt) = self.ui_micro_fmt {
                                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                                self.fill_soft_shadow_rounded(dc, brush, px, py + 1.0, pw, 20.0, 10.0, 3.0);
                                self.fill_rounded(dc, brush, px, py, pw, 20.0, 10.0, D2D1_COLOR_F { a: 0.84, ..theme.surface_bg });
                                self.stroke_rounded(dc, brush, px, py, pw, 20.0, 10.0, theme.border_subtle, 0.8);
                                self.draw_ui_text(dc, brush, ufmt, &info, px, py, px + pw, py + 20.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
                            }
                        }
                    }
                } else {
                    let active = &tabs[active_idx];
                    self.fill_rect(dc, brush, metrics.primary.x, metrics.editor_top, width - metrics.primary.x, metrics.editor_h, theme.sheet_bg);
                    if metrics.action_bar_h > 1.0 {
                        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                        self.draw_action_bar(dc, brush, rs, active, ui, vault_root, &metrics);
                    }
                    let is_scrolling = (active.scroll_line - active.target_scroll_line).abs() > 0.02 || ui.dragging_scroll;
                    dc.SetTextAntialiasMode(if is_scrolling {
                        D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE
                    } else {
                        D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE
                    });
                    self.draw_source_pane(
                        dc,
                        brush,
                        active,
                        ui,
                        &metrics.primary,
                        &metrics,
                        ui.focused_pane == 0 && ui.focused,
                        true,
                    );
                    if active.is_markdown && active.scroll_line >= 1.0 {
                        let (src_top, _) = active.display.visual_row_to_logical(active.scroll_line.floor().max(0.0) as usize);
                        if src_top > 0 {
                            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                            self.draw_sticky_heading_bar(dc, brush, active, &metrics.primary, src_top, ui);
                        }
                    }
                    if let Some(ref sec_rect) = metrics.secondary {
                        self.fill_rect(dc, brush, metrics.splitter_x, metrics.editor_top, 1.0, metrics.editor_h, theme.border);
                        let sec_idx = ui.split_tab.unwrap_or(active_idx).min(tabs.len() - 1);
                        let sec_tab = &tabs[sec_idx];
                        let sec_focused = ui.focused_pane == 1;
                        if metrics.action_bar_h > 1.0 {
                            let hdr_bg = color_mix(theme.drawer_bg, theme.sheet_bg, 0.45);
                            self.fill_rect(dc, brush, sec_rect.x, metrics.editor_top, sec_rect.w, metrics.action_bar_h, hdr_bg);
                            self.fill_rect(dc, brush, sec_rect.x, metrics.editor_top + metrics.action_bar_h - 1.0, sec_rect.w, 1.0, theme.border_subtle);
                            if sec_focused {
                                self.fill_rect(dc, brush, sec_rect.x, metrics.editor_top, sec_rect.w, 2.0, theme.accent);
                            }
                            if let (Some(bfmt), Some(sfmt)) = (&self.ui_small_fmt, &self.ui_micro_fmt) {
                                draw_icon(dc, brush, rs, IconKind::FileText, sec_rect.x + 18.0, metrics.editor_top + metrics.action_bar_h * 0.5, 13.0, if sec_focused { theme.accent } else { theme.text_muted }, 1.3);
                                self.draw_ui_text(dc, brush, bfmt, sec_tab.display_title(), sec_rect.x + 32.0, metrics.editor_top, sec_rect.x + sec_rect.w - 92.0, metrics.editor_top + metrics.action_bar_h, if sec_focused { theme.text } else { theme.text_secondary }, DWRITE_TEXT_ALIGNMENT_LEADING);
                                let badge = if sec_tab.is_dirty() { "Modified" } else { "Split" };
                                self.draw_ui_text(dc, brush, sfmt, badge, sec_rect.x + sec_rect.w - 92.0, metrics.editor_top, sec_rect.x + sec_rect.w - 36.0, metrics.editor_top + metrics.action_bar_h, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);
                                if ui.hover_region == HitRegion::SplitPaneClose {
                                    self.fill_rounded(dc, brush, sec_rect.x + sec_rect.w - 30.0, metrics.editor_top + 10.0, 24.0, 24.0, 6.0, theme.surface_hover);
                                }
                                self.draw_x_icon(dc, brush, sec_rect.x + sec_rect.w - 18.0, metrics.editor_top + metrics.action_bar_h * 0.5, 3.8, theme.text_muted, 1.3);
                            }
                        }
                        self.draw_source_pane(
                            dc,
                            brush,
                            sec_tab,
                            ui,
                            sec_rect,
                            &metrics,
                            sec_focused && ui.focused,
                            false,
                        );
                        let sec_vrows = sec_tab.display.total_visual_rows(&sec_tab.engine).max(1);
                        let sec_max = sec_vrows.saturating_sub(metrics.visible_lines.saturating_sub(1)) as f64;
                        if sec_vrows > metrics.visible_lines && sec_max > 0.5 {
                            let track_h = (sec_rect.h - 8.0).max(20.0);
                            let sh = ((metrics.visible_lines as f64 / sec_vrows as f64) as f32 * track_h).max(24.0);
                            let frac = (sec_tab.scroll_line / sec_max).clamp(0.0, 1.0) as f32;
                            let sy = sec_rect.y + 4.0 + frac * (track_h - sh).max(0.0);
                            self.fill_rounded(dc, brush, sec_rect.x + sec_rect.w - 7.0, sy, 4.0, sh, 2.0, theme.scroll_thumb);
                        }
                    }
                }

                // Subtle scrollbar
                if metrics.has_scrollbar {
                    let bar_w = if ui.hover_scroll || ui.dragging_scroll { 6.0 } else { 4.0 };
                    let bx = width - bar_w - 3.0;
                    let col = if ui.hover_scroll || ui.dragging_scroll { theme.scroll_thumb_hover } else { theme.scroll_thumb };
                    self.fill_rounded(dc, brush, bx, metrics.scroll_thumb_y, bar_w, metrics.scroll_thumb_h, bar_w * 0.5, col);
                }
            }

            // 4. Folders + Note List Sidebars, then Vertical Tabs Rail (above canvas when hover-expanded)
            if ui.vault.open {
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.draw_vault_drawer(dc, brush, rs, tabs, ui, vault_root, &metrics);
            }
            if ui.vertical_tabs {
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.draw_vertical_tabs_strip(dc, brush, rs, tabs, ui, &metrics);
            }

            // 5. Status Bar (only in Source / Code / plain-file mode)
            if metrics.show_status_bar {
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
                self.draw_status_bar(dc, brush, width, height, &tabs[active_idx], ui);
            }

            // 6. Floating Overlays, Popovers & Modals
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            if tabs[active_idx].disk_conflict {
                self.draw_conflict_chip(dc, brush, &metrics);
            }
            if !matches!(ui.overlay, OverlayKind::None | OverlayKind::Find | OverlayKind::Replace) {
                let scrim = if theme.kind.is_dark() {
                    hex(0x000000, 0.36)
                } else {
                    hex(0x0F172A, 0.16)
                };
                self.fill_rect(dc, brush, 0.0, 0.0, width, height, scrim);
            }
            match ui.overlay {
                OverlayKind::None => {}
                OverlayKind::Find | OverlayKind::Replace => self.draw_find_pill(dc, brush, ui, &metrics),
                OverlayKind::GoToLine => self.draw_goto_pill(dc, brush, width, ui),
                OverlayKind::Palette | OverlayKind::Outline | OverlayKind::TabSwitcher => {
                    self.draw_palette(dc, brush, width, ui, ui.overlay == OverlayKind::TabSwitcher, tabs);
                }
                OverlayKind::Shortcuts => self.draw_shortcuts_card(dc, brush, width, height),
                OverlayKind::QuickCapture
                | OverlayKind::LockNote
                | OverlayKind::UnlockNote
                | OverlayKind::NewFolder
                | OverlayKind::RenameFolder
                | OverlayKind::ImageCaption => self.draw_modal_input_card(dc, brush, rs, width, ui),
                OverlayKind::SketchModal => self.draw_sketch_modal(dc, brush, rs, width, height, ui),
                OverlayKind::ImageLightbox => {
                    self.draw_image_lightbox_bitmap(dc, brush, rs, ui, width, height, lightbox_bmp.as_ref());
                }
            }

            self.draw_popover(dc, brush, rs, ui, tabs[active_idx].pdf.as_ref(), &metrics);
            self.draw_inline_popup(dc, brush, rs, width, height, ui);

            if let Some((tip, tx, ty)) = ui.hover_tooltip {
                let allow_tip = ui.popover == PopoverKind::None
                    && !ui.context_menu.open
                    && matches!(
                        ui.overlay,
                        OverlayKind::None | OverlayKind::Find | OverlayKind::Replace | OverlayKind::SketchModal
                    );
                if allow_tip {
                    if let Some(ref sfmt) = self.ui_micro_fmt {
                        let measured = self.measure_text_width(sfmt, tip);
                        let tw = (measured + 18.0).clamp(52.0, 340.0);
                        let th = 22.0;
                        let px = (tx - tw * 0.5).clamp(8.0, (width - tw - 8.0).max(8.0));
                        let py = ty.clamp(38.0, (height - th - 8.0).max(38.0));
                        self.fill_soft_shadow_rounded(dc, brush, px, py, tw, th, 6.0, 4.0);
                        self.fill_elevated_surface(dc, brush, px, py, tw, th, 6.0, theme.overlay_bg, theme.overlay_border);
                        self.draw_ui_text(dc, brush, sfmt, tip, px + 6.0, py, px + tw - 6.0, py + th, theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);
                    }
                }
            }

            if let Some((ref msg, alpha)) = ui.toast {
                self.draw_toast(dc, brush, width, height, msg, alpha);
            }

            if !self.is_maximized {
                brush.SetColor(&theme.border);
                dc.DrawRectangle(&D2D_RECT_F { left: 0.5, top: 0.5, right: width - 0.5, bottom: height - 0.5 }, brush, 1.0, None);
            }

            let end_res = dc.EndDraw(None, None);
            let pres_ok = if let Some(g) = self.gpu.take() {
                let pr = g.swap_chain.Present(0, DXGI_PRESENT(0));
                let _ = g.dcomp.Commit();
                self.gpu = Some(g);
                pr.is_ok()
            } else {
                false
            };
            end_res.is_ok() && pres_ok
        };

        if !draw_ok {
            self.reset_device_caches();
        }
    }

    unsafe fn draw_titlebar(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        width: f32,
        tabs: &[TabDoc],
        ui: &UiSnapshot,
        vault_root: &Path,
        metrics: &LayoutMetrics,
    ) {
        let theme = self.theme;
        if let Some((ref logo_bmp, _, _)) = self.app_logo {
            dc.DrawBitmap(
                logo_bmp,
                Some(&D2D_RECT_F { left: 9.0, top: 7.0, right: 33.0, bottom: 31.0 }),
                1.0,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
        }
        self.draw_vault_toggle_button(dc, brush, rs, ui);

        if metrics.show_tabs {
            if metrics.tab_overflow {
                let ax = 8.0 + VAULT_TOGGLE_W;
                let can_left = ui.tab_scroll_idx > 0;
                if let Some(ref fmt) = self.ui_small_fmt {
                    self.draw_ui_text(dc, brush, fmt, "‹", ax, 5.0, ax + NAV_ARROW_W - 2.0, 32.0, if can_left { theme.text } else { theme.gutter_text }, DWRITE_TEXT_ALIGNMENT_CENTER);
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
                    let top_hi = color_mix(theme.tab_active_bg, hex(0xFFFFFF, 1.0), if theme.kind.is_dark() { 0.06 } else { 0.25 });
                    self.fill_linear_gradient_rounded(
                        dc,
                        x,
                        ty,
                        tw,
                        th + 2.0,
                        6.0,
                        (x, ty),
                        (x, ty + th + 2.0),
                        &[(0.0, top_hi), (1.0, theme.tab_active_bg)],
                    );
                    let accent_hi = color_mix(theme.accent, hex(0xFFFFFF, 1.0), 0.28);
                    self.fill_linear_gradient_rounded(
                        dc,
                        x + 10.0,
                        ty + 0.5,
                        tw - 20.0,
                        2.0,
                        1.0,
                        (x + 10.0, ty),
                        (x + tw - 10.0, ty),
                        &[(0.0, theme.accent), (0.5, accent_hi), (1.0, theme.accent)],
                    );
                } else if hovered {
                    self.fill_rounded(dc, brush, x, ty + 1.0, tw, th - 4.0, 6.0, theme.tab_hover_bg);
                } else if slot + 1 < metrics.tab_count_drawn && metrics.tab_indices[slot + 1] != ui.active_tab {
                    self.fill_rect(dc, brush, x + tw + 0.5, 11.0, 1.0, 16.0, theme.border_subtle);
                }
                if let Some(fmt) = if active { &self.ui_bold_fmt } else { &self.ui_fmt } {
                    self.draw_ui_text(dc, brush, fmt, tab.display_title(), x + 10.0, ty, (x + tw - 26.0).max(x + 20.0), TITLEBAR_H, if active { theme.text } else { theme.text_muted }, DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                let cx = x + tw - 14.0;
                let cy = ty + th * 0.5;
                let dirty = tab.is_dirty();
                if dirty && ui.hover_tab_close != Some(i) {
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    brush.SetColor(&theme.accent);
                    dc.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 3.1, radiusY: 3.1 }, brush);
                    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                } else if hovered || active || ui.hover_tab_close == Some(i) {
                    self.draw_x_icon(dc, brush, cx, cy, 3.8, if ui.hover_tab_close == Some(i) { theme.text } else { theme.text_muted }, 1.15);
                }
                x += tw + 2.0;
            }
            if metrics.tab_overflow {
                let rx = metrics.new_tab_x - NAV_ARROW_W - 2.0;
                let can_right = metrics.tab_count_drawn > 0 && metrics.tab_indices[metrics.tab_count_drawn - 1] + 1 < tabs.len();
                if ui.hover_region == HitRegion::TabScrollRight && can_right {
                    self.fill_rounded(dc, brush, rx, 6.0, NAV_ARROW_W - 2.0, 24.0, 5.0, theme.tab_hover_bg);
                }
                if let Some(ref fmt) = self.ui_small_fmt {
                    self.draw_ui_text(dc, brush, fmt, "›", rx, 5.0, rx + NAV_ARROW_W - 2.0, 32.0, if can_right { theme.text } else { theme.gutter_text }, DWRITE_TEXT_ALIGNMENT_CENTER);
                }
            }
            let nx = metrics.new_tab_x;
            if ui.hover_new_tab {
                self.fill_rounded(dc, brush, nx, 6.0, 26.0, 24.0, 5.0, theme.tab_hover_bg);
            }
            draw_icon(dc, brush, rs, IconKind::Plus, nx + 13.0, 18.0, 12.5, theme.text_secondary, 1.4);
        } else {
            // Calm Edge/Apple titlebar breadcrumb when Vertical Tabs owns the tab list
            let active = &tabs[ui.active_tab.min(tabs.len().saturating_sub(1))];
            let folder = active_folder_label(active, vault_root);
            let clean_name = active.display_title();
            let crumb = format!("{folder}  ›  {clean_name}");
            let r_limit = if metrics.cmd_pill[2] > 0.0 { metrics.cmd_pill[0] - 16.0 } else { metrics.split_btn[0] - 16.0 };
            if let Some(ref fmt) = self.ui_bold_fmt {
                self.draw_ui_text(dc, brush, fmt, &crumb, 76.0, 0.0, r_limit.max(96.0), TITLEBAR_H, theme.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING);
            }
        }

        // Calm borderless-by-default right titlebar controls: Search | Split | Share | Theme | _ □ ×
        let [cx_p, cy_p, cw_p, ch_p] = metrics.cmd_pill;
        if cw_p > 0.0 {
            let cmd_hov = ui.hover_region == HitRegion::TitleCommandPill;
            if cw_p <= 44.0 {
                if cmd_hov {
                    self.fill_rounded(dc, brush, cx_p, cy_p, cw_p, ch_p, 6.0, theme.tab_hover_bg);
                }
                draw_icon(dc, brush, rs, IconKind::Search, cx_p + cw_p * 0.5, cy_p + ch_p * 0.5, 13.0, if cmd_hov { theme.text } else { theme.text_secondary }, 1.35);
            } else {
                self.fill_rounded(dc, brush, cx_p, cy_p, cw_p, ch_p, 7.0, if cmd_hov { theme.surface_hover } else { theme.input_bg });
                self.stroke_rounded(dc, brush, cx_p, cy_p, cw_p, ch_p, 7.0, if cmd_hov { theme.border } else { theme.border_subtle }, 1.0);
                draw_icon(dc, brush, rs, IconKind::Search, cx_p + 12.0, cy_p + ch_p * 0.5, 12.0, theme.text_muted, 1.3);
                if let Some(ref sfmt) = self.ui_small_fmt {
                    self.draw_ui_text(dc, brush, sfmt, "Search", cx_p + 23.0, cy_p, cx_p + cw_p - 40.0, cy_p + ch_p, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                    self.draw_ui_text(dc, brush, sfmt, "Ctrl+P", cx_p + cw_p - 42.0, cy_p, cx_p + cw_p - 7.0, cy_p + ch_p, theme.gutter_text, DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
            }
        }

        let [spx, spy, spw, sph] = metrics.split_btn;
        let sp_on = ui.split_mode != SplitMode::None;
        let sp_hov = ui.hover_region == HitRegion::TitleSplitBtn;
        if sp_on {
            self.fill_rounded(dc, brush, spx, spy, spw, sph, 6.0, theme.accent_soft);
        } else if sp_hov {
            self.fill_rounded(dc, brush, spx, spy, spw, sph, 6.0, theme.tab_hover_bg);
        }
        draw_icon(dc, brush, rs, IconKind::Split, spx + spw * 0.5, spy + sph * 0.5, 13.5, if sp_on { theme.accent } else if sp_hov { theme.text } else { theme.text_secondary }, 1.35);

        let [sx, sy, sw, sh] = metrics.share_btn;
        let s_open = ui.popover == PopoverKind::ShareMenu;
        let s_hov = ui.hover_region == HitRegion::TitleShareBtn;
        self.fill_rounded(dc, brush, sx, sy, sw, sh, 7.0, if s_open { theme.accent_soft } else if s_hov { theme.surface_hover } else { theme.surface_bg });
        self.stroke_rounded(dc, brush, sx, sy, sw, sh, 7.0, if s_open { theme.accent } else { theme.border_subtle }, 1.0);
        draw_icon(dc, brush, rs, IconKind::Share, sx + 12.0, sy + sh * 0.5, 12.0, theme.accent, 1.35);
        if let Some(ref sfmt) = self.ui_small_fmt {
            self.draw_ui_text(dc, brush, sfmt, "Share", sx + 21.0, sy, sx + sw - 4.0, sy + sh, if s_open { theme.accent } else { theme.text }, DWRITE_TEXT_ALIGNMENT_LEADING);
        }

        let [tx, ty, tw, th] = metrics.theme_btn;
        let t_open = ui.popover == PopoverKind::ThemeMenu;
        let t_hov = ui.hover_region == HitRegion::TitleThemeBtn;
        self.fill_rounded(dc, brush, tx, ty, tw, th, 7.0, if t_open { theme.accent_soft } else if t_hov { theme.surface_hover } else { theme.surface_bg });
        self.stroke_rounded(dc, brush, tx, ty, tw, th, 7.0, if t_open { theme.accent } else { theme.border_subtle }, 1.0);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        brush.SetColor(&theme.sheet_bg);
        dc.FillEllipse(&D2D1_ELLIPSE { point: pt(tx + 12.0, ty + th * 0.5), radiusX: 5.5, radiusY: 5.5 }, brush);
        brush.SetColor(&theme.border);
        dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(tx + 12.0, ty + th * 0.5), radiusX: 5.5, radiusY: 5.5 }, brush, 1.0, None);
        brush.SetColor(&theme.accent);
        dc.FillEllipse(&D2D1_ELLIPSE { point: pt(tx + 12.0, ty + th * 0.5), radiusX: 2.6, radiusY: 2.6 }, brush);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        if let Some(ref sfmt) = self.ui_small_fmt {
            self.draw_ui_text(dc, brush, sfmt, theme.kind.label(), tx + 19.0, ty, tx + tw - 14.0, ty + th, if t_open { theme.accent } else { theme.text }, DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        draw_icon(dc, brush, rs, IconKind::ChevronDown, tx + tw - 9.0, ty + th * 0.5, 9.0, theme.text_muted, 1.3);

        let cap_x0 = width - CAPTION_BTN_W * 3.0 - 6.0;
        self.fill_rect(dc, brush, cap_x0, 0.0, CAPTION_BTN_W * 3.0 + 6.0, TITLEBAR_H - 1.0, theme.chrome_bg_opaque);
        let buttons = [
            (CaptionBtn::Minimize, width - CAPTION_BTN_W * 3.0),
            (CaptionBtn::Maximize, width - CAPTION_BTN_W * 2.0),
            (CaptionBtn::Close, width - CAPTION_BTN_W),
        ];
        for (btn, bx) in buttons {
            let hovered = ui.hover_caption == Some(btn);
            if hovered {
                self.fill_rect(dc, brush, bx, 0.0, CAPTION_BTN_W, TITLEBAR_H - 1.0, if btn == CaptionBtn::Close { theme.close_hover_bg } else { theme.tab_hover_bg });
            }
            let col = if hovered && btn == CaptionBtn::Close { hex(0xFFFFFF, 1.0) } else if hovered { theme.text } else { theme.text_secondary };
            let icon = match btn {
                CaptionBtn::Minimize => IconKind::Minimize,
                CaptionBtn::Maximize => if self.is_maximized { IconKind::RestoreWin } else { IconKind::Maximize },
                CaptionBtn::Close => IconKind::Close,
            };
            draw_icon(dc, brush, rs, icon, bx + CAPTION_BTN_W * 0.5, TITLEBAR_H * 0.5, 11.5, col, 1.25);
        }
    }

    unsafe fn draw_rich_doc_pane(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        rs: Option<&ID2D1StrokeStyle>,
        tab: &TabDoc,
        ui: &UiSnapshot,
        _vault_root: &Path,
        pane: &PaneRect,
        doc: &RichDocLayout,
        sheet_bg: D2D1_COLOR_F,
        loaded_images: &[Option<(ID2D1Bitmap1, u32, u32)>],
        loaded_sketches: &[Option<Vec<InkStroke>>],
        playing_audio: Option<&Path>,
    ) {
        let theme = self.theme;
        let sheet_framed = pane.w > pane.text_area_w + 68.0;
        let pane_clip = D2D_RECT_F {
            left: pane.x,
            top: pane.y + if sheet_framed { 10.0 } else { 0.0 },
            right: pane.x + pane.w,
            bottom: pane.y + pane.h - if sheet_framed { 8.0 } else { 0.0 },
        };
        dc.PushAxisAlignedClip(&pane_clip, D2D1_ANTIALIAS_MODE_ALIASED);

        let scroll_y = tab.scroll_px as f32;
        let carets = tab.all_carets();
        let (caret_line, _) = tab.engine.byte_to_line_col(tab.cursor);
        let word_hi = Self::caret_word_for_highlight(tab, ui);

        // Show compact #tag pills only when tagged (keep paper canvas calm & clutter-free)
        if let Some(tags) = ui.vault.active_note_meta.as_ref().map(|m| &m.tags).filter(|t| !t.is_empty()) {
            let meta_y = pane.y + 6.0 - scroll_y;
            if meta_y + 18.0 >= pane.y && meta_y <= pane.y + pane.h {
                if let Some(ref sfmt) = self.ui_micro_fmt {
                    let ts: Vec<String> = tags.iter().take(5).map(|t| format!("#{t}")).collect();
                    self.draw_ui_text(
                        dc,
                        brush,
                        sfmt,
                        &ts.join("  "),
                        pane.text_x,
                        meta_y,
                        pane.text_x + pane.text_area_w,
                        meta_y + 16.0,
                        theme.text_muted,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    );
                }
            }
        }

        let mut selected_img_rect: Option<[f32; 4]> = None;

        for (i, blk) in doc.blocks.iter().enumerate() {
            let y = pane.y + blk.y_top - scroll_y;
            if y + blk.height < pane.y - 40.0 {
                continue;
            }
            if y > pane.y + pane.h + 40.0 {
                break;
            }

            let text_x = pane.text_x + blk.text_x_rel;
            let selected_media = ui.selected_media_line == Some(blk.line_idx);

            match &blk.kind {
                BlockKind::Blank => {
                    if i == 0 && doc.blocks.len() == 1 && tab.engine.is_empty() {
                        if let Some(ref fmt) = self.md_prose_fmt {
                            self.draw_ui_text(
                                dc,
                                brush,
                                fmt,
                                "Title or start writing…  Type / for tables, photos, sketch, voice",
                                pane.text_x + 2.0,
                                y,
                                pane.text_x + pane.text_area_w,
                                y + blk.height,
                                theme.text_muted,
                                DWRITE_TEXT_ALIGNMENT_LEADING,
                            );
                        }
                    }
                }
                BlockKind::Divider => {
                    self.fill_rect(dc, brush, pane.text_x, y + blk.height * 0.5, pane.text_area_w, 1.0, theme.border);
                }
                BlockKind::CodeLine { is_fence_delim, is_opening, lang } => {
                    if *is_fence_delim {
                        if *is_opening {
                            self.fill_rounded(dc, brush, pane.text_x, y, pane.text_area_w, 28.0, 8.0, theme.table_header_bg);
                            self.fill_rect(dc, brush, pane.text_x, y + 18.0, pane.text_area_w, 10.0, theme.table_header_bg);
                            self.fill_rect(dc, brush, pane.text_x, y + 27.0, pane.text_area_w, 1.0, theme.border_subtle);
                            let label = if lang.is_empty() { "CODE".to_owned() } else { lang.to_ascii_uppercase() };
                            if let Some(ref sfmt) = self.ui_micro_fmt {
                                self.draw_ui_text(
                                    dc,
                                    brush,
                                    sfmt,
                                    &label,
                                    pane.text_x + 12.0,
                                    y + 2.0,
                                    pane.text_x + 180.0,
                                    y + 26.0,
                                    theme.text_muted,
                                    DWRITE_TEXT_ALIGNMENT_LEADING,
                                );
                                let cbx = pane.text_x + pane.text_area_w - 60.0;
                                self.fill_rounded(dc, brush, cbx, y + 4.0, 52.0, 20.0, 5.0, theme.surface_bg);
                                self.stroke_rounded(dc, brush, cbx, y + 4.0, 52.0, 20.0, 5.0, theme.border_subtle, 1.0);
                                draw_icon(dc, brush, rs, IconKind::Copy, cbx + 12.0, y + 14.0, 10.0, theme.text_secondary, 1.3);
                                self.draw_ui_text(
                                    dc,
                                    brush,
                                    sfmt,
                                    "Copy",
                                    cbx + 20.0,
                                    y + 4.0,
                                    cbx + 48.0,
                                    y + 24.0,
                                    theme.text_secondary,
                                    DWRITE_TEXT_ALIGNMENT_LEADING,
                                );
                            }
                        } else {
                            self.fill_rect(dc, brush, pane.text_x, y, pane.text_area_w, 6.0, theme.md_code_bg);
                            self.fill_rounded(dc, brush, pane.text_x, y, pane.text_area_w, 12.0, 8.0, theme.md_code_bg);
                        }
                    } else {
                        self.fill_rect(dc, brush, pane.text_x, y, pane.text_area_w, blk.height, theme.md_code_bg);
                        if let Some(ref l) = blk.layout {
                            if let Some((ref target_w, own_s, own_e)) = word_hi {
                                if blk.line_end_b > blk.line_start_b {
                                    let raw_bytes = tab.engine.slice_bytes(blk.line_start_b, blk.line_end_b.min(blk.line_start_b + MAX_RENDER_LINE_BYTES));
                                    if let Ok(raw_str) = std::str::from_utf8(&raw_bytes) {
                                        for (ws, we) in slate_core::find_word_occurrences_in_line(raw_str, target_w) {
                                            let abs_s = blk.line_start_b + ws;
                                            let abs_e = blk.line_start_b + we;
                                            if abs_s == own_s && abs_e == own_e { continue; }
                                            let d_s = tab.engine.byte_to_utf16(abs_s).saturating_sub(tab.engine.byte_to_utf16(blk.line_start_b)) as u32;
                                            let d_e = tab.engine.byte_to_utf16(abs_e).saturating_sub(tab.engine.byte_to_utf16(blk.line_start_b)) as u32;
                                            if d_e > d_s {
                                                self.draw_range_rects(dc, brush, l, text_x, y, d_s, d_e - d_s, theme.tab_hover_bg);
                                            }
                                        }
                                    }
                                }
                            }
                            if matches!(ui.overlay, OverlayKind::Find | OverlayKind::Replace) && !ui.find.matches.is_empty() {
                                let s_idx = ui.find.matches.partition_point(|m| m.end <= blk.line_start_b);
                                let e_idx = ui.find.matches.partition_point(|m| m.start < blk.line_end_b);
                                for mi in s_idx..e_idx {
                                    let m = ui.find.matches[mi];
                                    let d_s = tab.engine.byte_to_utf16(m.start.max(blk.line_start_b)).saturating_sub(tab.engine.byte_to_utf16(blk.line_start_b)) as u32;
                                    let d_e = tab.engine.byte_to_utf16(m.end.min(blk.line_end_b)).saturating_sub(tab.engine.byte_to_utf16(blk.line_start_b)) as u32;
                                    if d_e > d_s {
                                        self.draw_range_rects(dc, brush, l, text_x, y, d_s, d_e - d_s, if ui.find.active_match == Some(mi) { theme.find_active } else { theme.find_match });
                                    }
                                }
                            }
                            brush.SetColor(&theme.md_code);
                            dc.DrawTextLayout(pt(text_x, y), l, brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                        }
                    }
                }
                BlockKind::TableSep => {
                    self.fill_rect(dc, brush, pane.text_x, y, pane.text_area_w, 1.5, theme.border);
                }
                BlockKind::TableRow { is_header, cells } => {
                    let cols = cells.len().max(1);
                    let col_w = (pane.text_area_w / cols as f32).max(24.0);
                    if *is_header {
                        self.fill_rect(dc, brush, pane.text_x, y, pane.text_area_w, blk.height, theme.table_header_bg);
                        self.fill_rect(dc, brush, pane.text_x, y, pane.text_area_w, 1.0, theme.border_subtle);
                    } else {
                        if i % 2 == 1 {
                            self.fill_rect(dc, brush, pane.text_x, y, pane.text_area_w, blk.height, D2D1_COLOR_F { a: theme.table_header_bg.a * 0.42, ..theme.table_header_bg });
                        }
                        self.fill_rect(dc, brush, pane.text_x, y + blk.height - 1.0, pane.text_area_w, 1.0, theme.border_subtle);
                    }
                    self.fill_rect(dc, brush, pane.text_x, y, 1.0, blk.height, theme.border_subtle);
                    let line_base_u16 = tab.engine.byte_to_utf16(blk.line_start_b);
                    let caret_u16_on_row = if blk.line_idx == caret_line {
                        Some(tab.engine.byte_to_utf16(tab.cursor).saturating_sub(line_base_u16))
                    } else {
                        None
                    };
                    let active_ci = caret_u16_on_row.map(|cu| {
                        cells.iter().position(|c| cu <= c.raw_outer_end_u16).unwrap_or(cells.len() - 1)
                    });
                    for (ci, cell) in cells.iter().enumerate() {
                        let cx = pane.text_x + ci as f32 * col_w;
                        if active_ci == Some(ci) {
                            self.fill_rect(dc, brush, cx + 1.0, y + 1.0, (col_w - 2.0).max(1.0), (blk.height - 2.0).max(1.0), D2D1_COLOR_F { a: 0.08, ..theme.accent });
                            self.stroke_rounded(dc, brush, cx + 0.5, y + 0.5, (col_w - 1.0).max(1.0), (blk.height - 1.0).max(1.0), 2.0, D2D1_COLOR_F { a: 0.55, ..theme.accent }, 1.1);
                        }
                        self.fill_rect(dc, brush, cx + col_w - 1.0, y, 1.0, blk.height, theme.border_subtle);
                        if let Some(ref l) = cell.layout {
                            for &(hs, hlen) in &cell.highlight_ranges {
                                self.draw_range_rects(dc, brush, l, cx + 10.0, y + 7.0, hs, hlen, theme.md_highlight_bg);
                            }
                            let cell_start_u16 = line_base_u16 + cell.raw_start_u16;
                            let cell_end_u16 = line_base_u16 + cell.raw_end_u16;
                            if let Some((ref target_w, own_s, own_e)) = word_hi {
                                if blk.line_end_b > blk.line_start_b {
                                    let raw_bytes = tab.engine.slice_bytes(blk.line_start_b, blk.line_end_b.min(blk.line_start_b + MAX_RENDER_LINE_BYTES));
                                    if let Ok(raw_str) = std::str::from_utf8(&raw_bytes) {
                                        for (ws, we) in slate_core::find_word_occurrences_in_line(raw_str, target_w) {
                                            let abs_s = blk.line_start_b + ws;
                                            let abs_e = blk.line_start_b + we;
                                            if abs_s == own_s && abs_e == own_e { continue; }
                                            let su = tab.engine.byte_to_utf16(abs_s);
                                            let eu = tab.engine.byte_to_utf16(abs_e);
                                            if eu > cell_start_u16 && su < cell_end_u16 {
                                                let ls_u16 = su.saturating_sub(cell_start_u16);
                                                let le_u16 = eu.min(cell_end_u16).saturating_sub(cell_start_u16);
                                                let ds = cell.raw_to_disp_u16.get(ls_u16).copied().unwrap_or(0) as u32;
                                                let de = cell.raw_to_disp_u16.get(le_u16).copied().unwrap_or(cell.disp_u16_len as u16) as u32;
                                                if de > ds {
                                                    self.draw_range_rects(dc, brush, l, cx + 10.0, y + 7.0, ds, de - ds, theme.tab_hover_bg);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if matches!(ui.overlay, OverlayKind::Find | OverlayKind::Replace) && !ui.find.matches.is_empty() {
                                let s_idx = ui.find.matches.partition_point(|m| m.end <= blk.line_start_b);
                                let e_idx = ui.find.matches.partition_point(|m| m.start < blk.line_end_b);
                                for mi in s_idx..e_idx {
                                    let m = ui.find.matches[mi];
                                    let su = tab.engine.byte_to_utf16(m.start);
                                    let eu = tab.engine.byte_to_utf16(m.end);
                                    if eu > cell_start_u16 && su < cell_end_u16 {
                                        let ls_u16 = su.saturating_sub(cell_start_u16);
                                        let le_u16 = eu.min(cell_end_u16).saturating_sub(cell_start_u16);
                                        let ds = cell.raw_to_disp_u16.get(ls_u16).copied().unwrap_or(0) as u32;
                                        let de = cell.raw_to_disp_u16.get(le_u16).copied().unwrap_or(cell.disp_u16_len as u16) as u32;
                                        if de > ds {
                                            self.draw_range_rects(dc, brush, l, cx + 10.0, y + 7.0, ds, de - ds, if ui.find.active_match == Some(mi) { theme.find_active } else { theme.find_match });
                                        }
                                    }
                                }
                            }
                            for &(cc, ca) in &carets {
                                if cc == ca {
                                    continue;
                                }
                                let (ss, se) = (tab.engine.byte_to_utf16(cc.min(ca)), tab.engine.byte_to_utf16(cc.max(ca)));
                                if se > cell_start_u16 && ss < cell_end_u16 {
                                    let ls_u16 = ss.saturating_sub(cell_start_u16);
                                    let le_u16 = se.min(cell_end_u16).saturating_sub(cell_start_u16);
                                    let ds = cell.raw_to_disp_u16.get(ls_u16).copied().unwrap_or(0) as u32;
                                    let de = cell.raw_to_disp_u16.get(le_u16).copied().unwrap_or(cell.disp_u16_len as u16) as u32;
                                    if de > ds {
                                        self.draw_range_rects(dc, brush, l, cx + 10.0, y + 7.0, ds, de - ds, theme.selection);
                                    }
                                }
                            }
                            brush.SetColor(&if *is_header { theme.md_heading } else { theme.text });
                            dc.DrawTextLayout(pt(cx + 10.0, y + 7.0), l, brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                        }
                    }
                    // Subtle +Col pill at first row & +Row pill at last row when caret is inside this table
                    let caret_in_same_table = {
                        let mut same = blk.line_idx == caret_line;
                        if !same {
                            if let Some(ci_b) = doc.blocks.iter().position(|b| b.line_idx == caret_line) {
                                if matches!(doc.blocks[ci_b].kind, BlockKind::TableRow { .. } | BlockKind::TableSep) {
                                    let lo = i.min(ci_b);
                                    let hi = i.max(ci_b);
                                    same = doc.blocks[lo..=hi].iter().all(|b| matches!(b.kind, BlockKind::TableRow { .. } | BlockKind::TableSep));
                                }
                            }
                        }
                        same
                    };
                    if caret_in_same_table {
                        let prev_is_tbl = i > 0 && matches!(doc.blocks[i - 1].kind, BlockKind::TableRow { .. } | BlockKind::TableSep);
                        let next_is_tbl = i + 1 < doc.blocks.len() && matches!(doc.blocks[i + 1].kind, BlockKind::TableRow { .. } | BlockKind::TableSep);
                        if let Some(ref ufmt) = self.ui_micro_fmt {
                            if !prev_is_tbl {
                                let cx = pane.text_x + pane.text_area_w + 4.0;
                                self.fill_rounded(dc, brush, cx, y + 4.0, 24.0, (blk.height - 8.0).clamp(18.0, 24.0), 5.0, theme.accent_soft);
                                self.draw_ui_text(dc, brush, ufmt, "+C", cx, y, cx + 24.0, y + blk.height, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
                            }
                            if !next_is_tbl {
                                let ry = y + blk.height + 2.0;
                                let rx = pane.text_x + pane.text_area_w * 0.5 - 24.0;
                                self.fill_rounded(dc, brush, rx, ry, 48.0, 16.0, 8.0, theme.accent_soft);
                                self.draw_ui_text(dc, brush, ufmt, "+ Row", rx, ry, rx + 48.0, ry + 16.0, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
                            }
                        }
                    }
                }
                BlockKind::Image { alt, .. } => {
                    if let Some(rect) = Self::image_box_rect(blk, pane, scroll_y, ui) {
                        let [ix, iy, w, h] = rect;
                        if let Some(Some((bmp, _, _))) = loaded_images.get(i) {
                            self.fill_soft_shadow_rounded(dc, brush, ix, iy, w, h, 10.0, 6.0);
                            self.draw_rounded_bitmap(
                                dc,
                                bmp,
                                D2D_RECT_F { left: ix, top: iy, right: ix + w, bottom: iy + h },
                                10.0,
                            );
                            self.stroke_rounded(
                                dc,
                                brush,
                                ix,
                                iy,
                                w,
                                h,
                                10.0,
                                if selected_media { theme.accent } else { theme.border },
                                if selected_media { 2.2 } else { 1.0 },
                            );
                            if !alt.is_empty() {
                                if let Some(ref cfmt) = self.ui_micro_fmt {
                                    self.draw_ui_text(
                                        dc,
                                        brush,
                                        cfmt,
                                        alt,
                                        ix + 4.0,
                                        iy + h + 3.0,
                                        ix + w - 4.0,
                                        iy + h + 21.0,
                                        theme.text_muted,
                                        DWRITE_TEXT_ALIGNMENT_CENTER,
                                    );
                                }
                            }
                            if selected_media {
                                selected_img_rect = Some(rect);
                            }
                        }
                    }
                }
                BlockKind::MissingImage { label, .. } => {
                    let mw = pane.text_area_w.min(460.0);
                    self.fill_rounded(dc, brush, pane.text_x, y, mw, 52.0, 10.0, theme.input_bg);
                    self.stroke_rounded(
                        dc,
                        brush,
                        pane.text_x,
                        y,
                        mw,
                        52.0,
                        10.0,
                        if selected_media { theme.accent } else { theme.border },
                        if selected_media { 2.0 } else { 1.0 },
                    );
                    draw_icon(dc, brush, rs, IconKind::Image, pane.text_x + 26.0, y + 26.0, 18.0, theme.text_muted, 1.4);
                    if let Some(ref sfmt) = self.ui_small_fmt {
                        let msg = format!("Image not found: {label}");
                        self.draw_ui_text(dc, brush, sfmt, &msg, pane.text_x + 46.0, y + 6.0, pane.text_x + mw - 12.0, y + 46.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                }
                BlockKind::Sketch { h, .. } => {
                    let sw = pane.text_area_w.min(540.0);
                    let sx = pane.text_x;
                    self.fill_rounded(dc, brush, sx, y, sw, *h, 10.0, theme.surface_bg);
                    self.stroke_rounded(dc, brush, sx, y, sw, *h, 10.0, if selected_media { theme.accent } else { theme.border }, if selected_media { 2.0 } else { 1.0 });
                    if let Some(Some(strokes)) = loaded_sketches.get(i) {
                        let scale = (sw / 740.0).min((*h - 16.0) / 420.0);
                        dc.PushAxisAlignedClip(&D2D_RECT_F { left: sx + 4.0, top: y + 4.0, right: sx + sw - 4.0, bottom: y + *h - 4.0 }, D2D1_ANTIALIAS_MODE_ALIASED);
                        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                        for st in strokes {
                            self.draw_ink_stroke(dc, brush, rs, st, sx + 10.0, y + 8.0, scale, scale, false);
                        }
                        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                        dc.PopAxisAlignedClip();
                    }
                }
                BlockKind::Audio { path, label } => {
                    let aw = pane.text_area_w.min(420.0);
                    let is_playing = playing_audio == Some(path.as_path());
                    self.fill_rounded(dc, brush, pane.text_x, y, aw, 48.0, 12.0, theme.input_bg);
                    self.stroke_rounded(dc, brush, pane.text_x, y, aw, 48.0, 12.0, if is_playing { theme.accent } else { theme.border_subtle }, 1.0);
                    self.fill_rounded(dc, brush, pane.text_x + 10.0, y + 9.0, 30.0, 30.0, 15.0, theme.accent);
                    draw_icon(dc, brush, rs, if is_playing { IconKind::Stop } else { IconKind::Play }, pane.text_x + 25.0, y + 24.0, 13.0, hex(0xFFFFFF, 1.0), 1.5);
                    if let Some(ref sfmt) = self.ui_bold_fmt {
                        self.draw_ui_text(dc, brush, sfmt, label, pane.text_x + 50.0, y + 6.0, pane.text_x + 220.0, y + 42.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                    // Clean visual waveform bars
                    let bar_start = pane.text_x + 224.0;
                    let bars = ((aw - 240.0) / 6.0).floor().max(0.0) as usize;
                    for bi in 0..bars {
                        let bh = 6.0 + ((bi * 37 % 17) as f32) * 1.1;
                        self.fill_rounded(dc, brush, bar_start + bi as f32 * 6.0, y + 24.0 - bh * 0.5, 3.0, bh, 1.5, if is_playing { theme.accent } else { theme.text_muted });
                    }
                }
                _ => {
                    if let BlockKind::Quote { callout } = blk.kind {
                        if callout == 3 {
                            // Samsung Notes Sticky Note card with translucent tilted coral masking tape!
                            let sw = pane.text_area_w.min(480.0);
                            let sh = blk.height.max(48.0);
                            self.fill_rounded(dc, brush, pane.text_x + 2.0, y + 4.0, sw, sh, 6.0, theme.shadow);
                            self.fill_rounded(dc, brush, pane.text_x, y, sw, sh, 6.0, hex(0xFFEFA8, 0.97));
                            self.stroke_rounded(dc, brush, pane.text_x, y, sw, sh, 6.0, hex(0xE8CF6B, 0.85), 1.0);
                            // Bottom subtle drag/resize grip pill
                            self.fill_rounded(dc, brush, pane.text_x + sw * 0.5 - 12.0, y + sh - 5.5, 24.0, 3.0, 1.5, hex(0x9C8940, 0.45));
                            // Tilted translucent coral masking tape across top center
                            let prev_xform = {
                                let mut m = windows_numerics::Matrix3x2::identity();
                                dc.GetTransform(&mut m);
                                m
                            };
                            let tcx = pane.text_x + sw * 0.5;
                            let tcy = y;
                            let tape_xform = windows_numerics::Matrix3x2::rotation((-8.0f32).to_radians())
                                * windows_numerics::Matrix3x2::translation(tcx, tcy)
                                * prev_xform;
                            dc.SetTransform(&tape_xform);
                            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                            self.fill_rounded(dc, brush, -24.0, -6.0, 48.0, 12.0, 1.5, hex(0xE68A7E, 0.78));
                            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                            dc.SetTransform(&prev_xform);
                        } else {
                            let bar_col = if callout == 2 { theme.warn } else { theme.accent };
                            let wash = if callout == 2 {
                                D2D1_COLOR_F { a: 0.10, ..theme.warn }
                            } else if callout == 1 {
                                theme.accent_soft
                            } else {
                                theme.md_quote_bg
                            };
                            self.fill_rounded(dc, brush, pane.text_x, y, pane.text_area_w, blk.height, 8.0, wash);
                            self.fill_rounded(dc, brush, pane.text_x, y + 4.0, 3.0, blk.height - 8.0, 1.5, bar_col);
                            if callout > 0 {
                                draw_icon(dc, brush, rs, if callout == 2 { IconKind::Warn } else { IconKind::Info }, pane.text_x + 15.0, y + blk.height * 0.5, 13.0, bar_col, 1.3);
                            }
                        }
                    } else if let BlockKind::Task { done } = blk.kind {
                        let bx = pane.text_x + blk.marker_x_rel;
                        let by = y + (self.font_size * 1.62 - 16.0) * 0.5;
                        if done {
                            self.fill_rounded(dc, brush, bx, by, 16.0, 16.0, 4.5, theme.success);
                            draw_icon(dc, brush, rs, IconKind::Check, bx + 8.0, by + 8.0, 10.5, hex(0xFFFFFF, 1.0), 1.8);
                        } else {
                            self.stroke_rounded(dc, brush, bx, by, 16.0, 16.0, 4.5, theme.text_muted, 1.35);
                        }
                    } else if matches!(blk.kind, BlockKind::Bullet) {
                        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                        brush.SetColor(&theme.accent);
                        let b_level = (blk.marker_x_rel / 14.0).round() as usize;
                        let bc = pt(pane.text_x + blk.marker_x_rel + 6.0, y + self.font_size * 0.8);
                        if b_level == 0 {
                            dc.FillEllipse(&D2D1_ELLIPSE { point: bc, radiusX: 2.7, radiusY: 2.7 }, brush);
                        } else if b_level == 1 {
                            dc.DrawEllipse(&D2D1_ELLIPSE { point: bc, radiusX: 2.5, radiusY: 2.5 }, brush, 1.3, None);
                        } else {
                            dc.FillRectangle(&D2D_RECT_F { left: bc.X - 2.3, top: bc.Y - 2.3, right: bc.X + 2.3, bottom: bc.Y + 2.3 }, brush);
                        }
                        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                    } else if let BlockKind::Numbered { num } = blk.kind {
                        if let Some(ref sfmt) = self.ui_bold_fmt {
                            let n_level = (blk.marker_x_rel / 14.0).round() as usize;
                            let label = format_nested_number(num, n_level);
                            self.draw_ui_text(
                                dc,
                                brush,
                                sfmt,
                                &label,
                                pane.text_x + blk.marker_x_rel - 4.0,
                                y,
                                pane.text_x + blk.text_x_rel - 6.0,
                                y + (self.font_size * 1.60).round(),
                                theme.accent,
                                DWRITE_TEXT_ALIGNMENT_TRAILING,
                            );
                        }
                    }

                    let pad_top = if matches!(blk.kind, BlockKind::Quote { .. }) { 6.0 } else { 0.0 };
                    if let Some(ref layout) = blk.layout {
                        for &(hs, hlen) in &blk.highlight_ranges {
                            self.draw_range_rects(dc, brush, layout, text_x, y + pad_top, hs, hlen, theme.md_highlight_bg);
                        }

                        let line_full_end = tab.engine.line_end_byte(blk.line_idx, true);
                        for &(cc, ca) in &carets {
                            if cc == ca {
                                continue;
                            }
                            let (ss, se) = (cc.min(ca), cc.max(ca));
                            if se > blk.line_start_b && ss < line_full_end {
                                let rs_u16 = if ss <= blk.line_start_b {
                                    0
                                } else {
                                    tab.engine.byte_to_utf16(ss).saturating_sub(tab.engine.byte_to_utf16(blk.line_start_b))
                                };
                                let re_u16 = if se >= blk.line_end_b {
                                    blk.raw_to_disp_u16.len().saturating_sub(1)
                                } else {
                                    tab.engine.byte_to_utf16(se).saturating_sub(tab.engine.byte_to_utf16(blk.line_start_b))
                                };
                                let d_s = blk.raw_to_disp_u16.get(rs_u16).copied().unwrap_or(0) as u32;
                                let d_e = blk.raw_to_disp_u16.get(re_u16).copied().unwrap_or(blk.disp_u16_len as u16) as u32;
                                if d_e > d_s {
                                    self.draw_range_rects(dc, brush, layout, text_x, y + pad_top, d_s, d_e - d_s, theme.selection);
                                }
                            }
                        }

                        if let Some((ref target_w, own_s, own_e)) = word_hi {
                            if !matches!(blk.kind, BlockKind::TableRow { .. } | BlockKind::Divider) && blk.line_end_b > blk.line_start_b {
                                let raw_bytes = tab.engine.slice_bytes(blk.line_start_b, blk.line_end_b.min(blk.line_start_b + MAX_RENDER_LINE_BYTES));
                                if let Ok(raw_str) = std::str::from_utf8(&raw_bytes) {
                                    for (ws, we) in slate_core::find_word_occurrences_in_line(raw_str, target_w) {
                                        let abs_s = blk.line_start_b + ws;
                                        let abs_e = blk.line_start_b + we;
                                        if abs_s == own_s && abs_e == own_e {
                                            continue;
                                        }
                                        let rs_u16 = tab.engine.byte_to_utf16(abs_s).saturating_sub(tab.engine.byte_to_utf16(blk.line_start_b));
                                        let re_u16 = tab.engine.byte_to_utf16(abs_e).saturating_sub(tab.engine.byte_to_utf16(blk.line_start_b));
                                        let d_s = blk.raw_to_disp_u16.get(rs_u16).copied().unwrap_or(0) as u32;
                                        let d_e = blk.raw_to_disp_u16.get(re_u16).copied().unwrap_or(blk.disp_u16_len as u16) as u32;
                                        if d_e > d_s {
                                            self.draw_range_rects(dc, brush, layout, text_x, y + pad_top, d_s, d_e - d_s, theme.tab_hover_bg);
                                        }
                                    }
                                }
                            }
                        }

                        if matches!(ui.overlay, OverlayKind::Find | OverlayKind::Replace) && !ui.find.matches.is_empty() {
                            let s_idx = ui.find.matches.partition_point(|m| m.end <= blk.line_start_b);
                            let e_idx = ui.find.matches.partition_point(|m| m.start < blk.line_end_b);
                            for mi in s_idx..e_idx {
                                let m = ui.find.matches[mi];
                                let rs_u16 = tab.engine.byte_to_utf16(m.start.max(blk.line_start_b)).saturating_sub(tab.engine.byte_to_utf16(blk.line_start_b));
                                let re_u16 = tab.engine.byte_to_utf16(m.end.min(blk.line_end_b)).saturating_sub(tab.engine.byte_to_utf16(blk.line_start_b));
                                let d_s = blk.raw_to_disp_u16.get(rs_u16).copied().unwrap_or(0) as u32;
                                let d_e = blk.raw_to_disp_u16.get(re_u16).copied().unwrap_or(blk.disp_u16_len as u16) as u32;
                                if d_e > d_s {
                                    self.draw_range_rects(dc, brush, layout, text_x, y + pad_top, d_s, d_e - d_s, if ui.find.active_match == Some(mi) { theme.find_active } else { theme.find_match });
                                }
                            }
                        }

                        brush.SetColor(&if matches!(blk.kind, BlockKind::H1 | BlockKind::H2 | BlockKind::H3 | BlockKind::H4 | BlockKind::H5) {
                            theme.md_heading
                        } else if matches!(blk.kind, BlockKind::H6) {
                            theme.text_secondary
                        } else if matches!(blk.kind, BlockKind::Quote { callout: 3 }) {
                            hex(0x2B2412, 1.0)
                        } else {
                            theme.text
                        });
                        dc.DrawTextLayout(pt(text_x, y + pad_top), layout, brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                    }
                    if blk.disp_u16_len == 0 {
                        let hint_opt = match blk.kind {
                            BlockKind::H1 => Some(("Title", &self.md_h1_fmt)),
                            BlockKind::H2 => Some(("Heading", &self.md_h2_fmt)),
                            BlockKind::H3 => Some(("Subheading", &self.md_h3_fmt)),
                            BlockKind::H4 => Some(("Section", &self.md_h4_fmt)),
                            BlockKind::Quote { callout: 0 } => Some(("Quote", &self.md_prose_fmt)),
                            _ => None,
                        };
                        if let Some((ph, fmt_opt)) = hint_opt {
                            if let Some(hfmt) = fmt_opt {
                                self.draw_ui_text(
                                    dc,
                                    brush,
                                    hfmt,
                                    ph,
                                    text_x + 2.0,
                                    y + pad_top,
                                    pane.text_x + pane.text_area_w,
                                    y + blk.height,
                                    theme.text_muted,
                                    dwrite_align_for(blk.align),
                                );
                            }
                        }
                    }
                }
            }

            // Typora-grade Focus Mode: calmly dim blocks outside the active line/selection
            if ui.focus_mode && blk.line_idx != caret_line && !matches!(blk.kind, BlockKind::Blank | BlockKind::Divider) {
                let blk_full_end = tab.engine.line_end_byte(blk.line_idx, true);
                let sel_touches = tab.selection_range().is_some_and(|(ss, se)| se > blk.line_start_b && ss < blk_full_end);
                if !sel_touches {
                    self.fill_rect(
                        dc,
                        brush,
                        pane.text_x - 24.0,
                        y - 1.0,
                        pane.text_area_w + 48.0,
                        blk.height + 2.0,
                        D2D1_COLOR_F { a: 0.62, ..sheet_bg },
                    );
                }
            }

            // Crisp, unmistakable caret synced with exact mapped position!
            if ui.focused && ui.caret_visible && blk.line_idx == caret_line {
                if matches!(blk.kind, BlockKind::Image { .. } | BlockKind::MissingImage { .. } | BlockKind::Sketch { .. } | BlockKind::Audio { .. }) {
                    self.fill_rounded(dc, brush, pane.text_x - 8.0, y + 4.0, 3.0, (blk.height - 8.0).max(20.0), 1.5, theme.caret);
                } else if !matches!(blk.kind, BlockKind::TableSep) {
                    let (cx, cy_doc, ch) = self.caret_doc_coords(tab, doc, pane, tab.cursor, self.line_height());
                    let caret_y = pane.y + cy_doc - scroll_y;
                    let draw_h = ch.max(self.font_size * 1.25).max(18.0);
                    self.fill_rect(dc, brush, cx.round(), caret_y + 1.0, 2.2, draw_h - 2.0, theme.caret);
                }
            }
        }

        // Floating 8 resize handles + Image Context Toolbar drawn last on top of blocks
        if let Some(rect) = selected_img_rect {
            for (_hid, hx, hy) in Self::image_handle_centers(rect) {
                self.fill_rounded(dc, brush, hx - 4.0, hy - 4.0, 8.0, 8.0, 2.0, hex(0xFFFFFF, 1.0));
                self.stroke_rounded(dc, brush, hx - 4.0, hy - 4.0, 8.0, 8.0, 2.0, theme.accent, 1.5);
            }
            let (pill, btns) = Self::image_toolbar_buttons(rect, pane);
            self.fill_rounded(dc, brush, pill[0] + 1.0, pill[1] + 4.0, pill[2], pill[3], 8.0, theme.shadow);
            self.fill_rounded(dc, brush, pill[0], pill[1], pill[2], pill[3], 8.0, theme.overlay_bg);
            self.stroke_rounded(dc, brush, pill[0], pill[1], pill[2], pill[3], 8.0, theme.overlay_border, 1.0);
            self.draw_top_glass_rim(dc, brush, pill[0], pill[1], pill[2], 8.0);
            for (br, act, label) in btns {
                let col = if matches!(act, ImageAction::Delete) { theme.danger } else { theme.text_secondary };
                if !label.is_empty() {
                    if let Some(ref sfmt) = self.ui_micro_fmt {
                        self.draw_ui_text(
                            dc,
                            brush,
                            sfmt,
                            label,
                            br[0],
                            br[1],
                            br[0] + br[2],
                            br[1] + br[3],
                            col,
                            DWRITE_TEXT_ALIGNMENT_CENTER,
                        );
                    }
                } else {
                    let icon = match act {
                        ImageAction::AlignLeft => IconKind::AlignLeft,
                        ImageAction::AlignCenter => IconKind::AlignCenter,
                        ImageAction::AlignRight => IconKind::AlignRight,
                        ImageAction::EditCaption => IconKind::Edit,
                        ImageAction::Crop => IconKind::Crop,
                        ImageAction::OpenFullscreen => IconKind::ExternalLink,
                        ImageAction::Copy => IconKind::Copy,
                        ImageAction::SaveAs => IconKind::SaveAs,
                        ImageAction::Delete => IconKind::Trash,
                        _ => IconKind::Image,
                    };
                    draw_icon(dc, brush, rs, icon, br[0] + br[2] * 0.5, br[1] + br[3] * 0.5, 12.5, col, 1.35);
                }
            }
        }

        // Floating Selection Formatting Pill (Craft / Notion quick style bar)
        if let Some((pill, btns)) = self.selection_toolbar_buttons(tab, doc, pane, ui, self.line_height()) {
            self.fill_rounded(dc, brush, pill[0] + 1.0, pill[1] + 4.0, pill[2], pill[3], 9.0, theme.shadow);
            self.fill_rounded(dc, brush, pill[0], pill[1], pill[2], pill[3], 9.0, theme.overlay_bg);
            self.stroke_rounded(dc, brush, pill[0], pill[1], pill[2], pill[3], 9.0, theme.overlay_border, 1.0);
            self.draw_top_glass_rim(dc, brush, pill[0], pill[1], pill[2], 9.0);
            for (br, bid) in btns {
                let hov = ui.hover_sel_btn == Some(bid);
                if hov {
                    self.fill_rounded(dc, brush, br[0], br[1], br[2], br[3], 6.0, theme.tab_hover_bg);
                }
                let col = if hov { theme.accent } else { theme.text_secondary };
                match bid {
                    0 => draw_icon(dc, brush, rs, IconKind::Bold, br[0] + br[2] * 0.5, br[1] + br[3] * 0.5, 12.5, col, 1.45),
                    1 => draw_icon(dc, brush, rs, IconKind::Italic, br[0] + br[2] * 0.5, br[1] + br[3] * 0.5, 12.5, col, 1.45),
                    2 => {
                        self.fill_rounded(dc, brush, br[0] + 4.0, br[1] + 4.0, br[2] - 8.0, br[3] - 8.0, 4.0, theme.md_highlight_bg);
                        if let Some(ref bfmt) = self.ui_bold_fmt {
                            self.draw_ui_text(dc, brush, bfmt, "H", br[0], br[1], br[0] + br[2], br[1] + br[3], if hov { theme.accent } else { theme.text }, DWRITE_TEXT_ALIGNMENT_CENTER);
                        }
                    }
                    3 => {
                        if let Some(ref sfmt) = self.ui_small_fmt {
                            self.draw_ui_text(dc, brush, sfmt, "S", br[0], br[1], br[0] + br[2], br[1] + br[3], col, DWRITE_TEXT_ALIGNMENT_CENTER);
                        }
                        self.fill_rect(dc, brush, br[0] + 7.0, br[1] + br[3] * 0.5, br[2] - 14.0, 1.2, col);
                    }
                    4 => draw_icon(dc, brush, rs, IconKind::Code, br[0] + br[2] * 0.5, br[1] + br[3] * 0.5, 13.0, col, 1.4),
                    _ => draw_icon(dc, brush, rs, IconKind::Link, br[0] + br[2] * 0.5, br[1] + br[3] * 0.5, 12.5, col, 1.4),
                }
            }
        }

        dc.PopAxisAlignedClip();
    }

    unsafe fn draw_source_pane(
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
        let total_vrows = tab.display.total_visual_rows(&tab.engine).max(1);
        let first_vrow = (tab.scroll_line.floor().max(0.0) as usize).min(total_vrows - 1);
        let (mut line_idx, skip_sub_rows) = tab.display.visual_row_to_logical(first_vrow);
        line_idx = line_idx.min(total_lines - 1);

        let sheet_framed = pane.w > pane.text_area_w + 68.0;
        let pane_clip = D2D_RECT_F {
            left: pane.x,
            top: pane.y + if sheet_framed { 10.0 } else { 0.0 },
            right: pane.x + pane.w,
            bottom: pane.y + pane.h - if sheet_framed { 8.0 } else { 0.0 },
        };
        dc.PushAxisAlignedClip(&pane_clip, D2D1_ANTIALIAS_MODE_ALIASED);

        if pane.gutter_w > 0.0 {
            self.fill_rect(dc, brush, pane.x, pane.y, pane.gutter_w, pane.h, theme.drawer_bg);
            self.fill_rect(dc, brush, pane.x + pane.gutter_w, pane.y, 1.0, pane.h, theme.border_subtle);
        }

        let (caret_line, _) = tab.engine.byte_to_line_col(tab.cursor);
        let carets = tab.all_carets();
        let word_hi = Self::caret_word_for_highlight(tab, ui);
        let bracket_pair = if pane_focused && !tab.has_selection() {
            slate_core::find_matching_bracket(&tab.engine, tab.cursor)
        } else {
            None
        };
        let do_md = ui.markdown_tint && tab.is_markdown;
        let mut in_fence = if do_md { is_line_in_fence(&tab.engine, line_idx) } else { false };
        let show_matches = show_find_matches && matches!(ui.overlay, OverlayKind::Find | OverlayKind::Replace) && !ui.find.matches.is_empty();

        let sub_offset = (tab.scroll_line.fract() as f32 + skip_sub_rows as f32) * line_h;
        let mut y = pane.y + 12.0 - sub_offset;

        while line_idx < total_lines && y < pane.y + pane.h {
            if tab.display.is_line_hidden(line_idx) {
                line_idx += 1;
                continue;
            }
            let line_start_b = tab.engine.line_start_byte(line_idx);
            let line_end_b = tab.engine.line_end_byte(line_idx, false);
            let is_caret_line = line_idx == caret_line;

            if is_caret_line && !tab.has_selection() && pane_focused {
                let hl_x = pane.x + if pane.gutter_w > 0.0 { pane.gutter_w + 1.0 } else { 0.0 };
                self.fill_rect(dc, brush, hl_x, y, (pane.x + pane.w - hl_x).max(0.0), line_h, theme.current_line_bg);
            }

            let wrap_w = if ui.word_wrap { pane.text_area_w } else { 0.0 };
            let Some((layout, line_u16, truncated)) = self.get_or_build_source_layout(dc, tab, line_idx, wrap_w, do_md, in_fence, line_start_b, line_end_b) else {
                line_idx += 1;
                y += line_h;
                continue;
            };
            let row_h = if ui.word_wrap { measure_layout_height(&layout, line_h) } else { line_h };
            if do_md {
                let (head, _) = tab.engine.line_text_bounded(line_idx, 16);
                let t = head.trim_start();
                if t.starts_with("```") || t.starts_with("~~~") {
                    in_fence = !in_fence;
                }
            }

            if pane.gutter_w > 0.0 {
                if let Some(ref fmt) = self.mono_small_fmt {
                    let num_s = format!("{}", line_idx + 1);
                    let wnum = to_wide_str(&num_s);
                    brush.SetColor(if is_caret_line { &theme.gutter_active } else { &theme.gutter_text });
                    dc.DrawText(&wnum[..wnum.len().saturating_sub(1)], fmt, &D2D_RECT_F { left: pane.x + 8.0, top: y, right: pane.x + pane.gutter_w - 18.0, bottom: y + line_h }, brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);

                    let is_folded = tab.display.is_fold_header(line_idx);
                    let fold_end = if is_folded {
                        tab.display.folds().iter().find(|f| f.start_line == line_idx).map(|f| f.end_line)
                    } else if pane.gutter_w >= 44.0 {
                        slate_core::detect_fold_region(&tab.engine, line_idx).map(|r| r.0)
                    } else {
                        None
                    };
                    if let Some(_fe) = fold_end {
                        let gx = pane.x + pane.gutter_w - 16.0;
                        let gh_rect = [gx, y, 16.0, line_h];
                        self.fold_hits.push((gh_rect, line_idx));
                        let hov_fold = ui.hover_region == HitRegion::GutterFold(line_idx);
                        if is_folded || hov_fold {
                            self.draw_ui_text(
                                dc,
                                brush,
                                fmt,
                                if is_folded { "▸" } else { "▾" },
                                gx,
                                y,
                                gx + 15.0,
                                y + line_h,
                                if is_folded { theme.accent } else { theme.text },
                                DWRITE_TEXT_ALIGNMENT_CENTER,
                            );
                        } else if is_caret_line {
                            self.draw_ui_text(dc, brush, fmt, "▾", gx, y, gx + 15.0, y + line_h, theme.gutter_text, DWRITE_TEXT_ALIGNMENT_CENTER);
                        }
                    }
                }
            }

            let text_origin_x = pane.text_x - if ui.word_wrap { 0.0 } else { tab.scroll_x };
            let text_clip = D2D_RECT_F {
                left: pane.x + if pane.gutter_w > 0.0 { pane.gutter_w + 1.0 } else { 0.0 },
                top: pane.y,
                right: pane.x + pane.w,
                bottom: pane.y + pane.h,
            };
            dc.PushAxisAlignedClip(&text_clip, D2D1_ANTIALIAS_MODE_ALIASED);

            let line_full_end = tab.engine.line_end_byte(line_idx, true);
            for &(cc, ca) in &carets {
                if cc == ca { continue; }
                let (ss, se) = (cc.min(ca), cc.max(ca));
                if se > line_start_b && ss < line_full_end {
                    let u16_s = if ss <= line_start_b { 0u32 } else { tab.engine.byte_to_utf16(ss).saturating_sub(tab.engine.byte_to_utf16(line_start_b)) as u32 };
                    let u16_e = if se >= line_end_b { line_u16.len() as u32 } else { tab.engine.byte_to_utf16(se).saturating_sub(tab.engine.byte_to_utf16(line_start_b)) as u32 };
                    if u16_e > u16_s {
                        self.draw_range_rects(dc, brush, &layout, text_origin_x, y, u16_s, u16_e - u16_s, theme.selection);
                    }
                }
            }
            if let Some((ref target_w, own_s, own_e)) = word_hi {
                let line_bytes = tab.engine.slice_bytes(line_start_b, line_end_b.min(line_start_b + MAX_RENDER_LINE_BYTES));
                if let Ok(line_str) = std::str::from_utf8(&line_bytes) {
                    for (ws, we) in slate_core::find_word_occurrences_in_line(line_str, target_w) {
                        let abs_s = line_start_b + ws;
                        let abs_e = line_start_b + we;
                        if abs_s == own_s && abs_e == own_e {
                            continue;
                        }
                        let u16_s = tab.engine.byte_to_utf16(abs_s).saturating_sub(tab.engine.byte_to_utf16(line_start_b)) as u32;
                        let u16_e = tab.engine.byte_to_utf16(abs_e).saturating_sub(tab.engine.byte_to_utf16(line_start_b)) as u32;
                        if u16_e > u16_s {
                            self.draw_range_rects(dc, brush, &layout, text_origin_x, y, u16_s, u16_e - u16_s, theme.tab_hover_bg);
                        }
                    }
                }
            }

            // VS Code / Lapce subtle indentation guides on leading spaces
            if line_u16.len() >= 2 && line_u16[0] == b' ' as u16 {
                let lead_spaces = line_u16.iter().take_while(|&&u| u == b' ' as u16).count();
                let step = if tab.is_markdown { 2usize } else { 4usize };
                let mut g_col = step;
                while g_col < lead_spaces {
                    let mut gx = 0.0f32;
                    let mut gy = 0.0f32;
                    let mut ghm = DWRITE_HIT_TEST_METRICS::default();
                    if layout.HitTestTextPosition(g_col as u32, false, &mut gx, &mut gy, &mut ghm).is_ok() {
                        self.fill_rect(dc, brush, (text_origin_x + gx).round(), y, 1.0, row_h, theme.border_subtle);
                    }
                    g_col += step;
                }
            }

            if show_matches {
                let s_idx = ui.find.matches.partition_point(|m| m.end <= line_start_b);
                let e_idx = ui.find.matches.partition_point(|m| m.start < line_end_b);
                for mi in s_idx..e_idx {
                    let m = ui.find.matches[mi];
                    let u16_s = tab.engine.byte_to_utf16(m.start.max(line_start_b)).saturating_sub(tab.engine.byte_to_utf16(line_start_b)) as u32;
                    let u16_e = tab.engine.byte_to_utf16(m.end.min(line_end_b)).saturating_sub(tab.engine.byte_to_utf16(line_start_b)) as u32;
                    if u16_e > u16_s {
                        self.draw_range_rects(dc, brush, &layout, text_origin_x, y, u16_s, u16_e - u16_s, if ui.find.active_match == Some(mi) { theme.find_active } else { theme.find_match });
                    }
                }
            }
            if let Some((b1, b2)) = bracket_pair {
                for bp in [b1, b2] {
                    if bp >= line_start_b && bp < line_end_b {
                        let u16_b = tab.engine.byte_to_utf16(bp).saturating_sub(tab.engine.byte_to_utf16(line_start_b)) as u32;
                        if (u16_b as usize) < line_u16.len() {
                            let mut bx = 0.0f32;
                            let mut by = 0.0f32;
                            let mut bhm = DWRITE_HIT_TEST_METRICS::default();
                            if layout.HitTestTextPosition(u16_b, false, &mut bx, &mut by, &mut bhm).is_ok() {
                                let bw = bhm.width.max(7.0);
                                let bh = (bhm.height.max(line_h - 2.0)).min(line_h);
                                self.fill_rounded(dc, brush, text_origin_x + bx, y + by, bw, bh, 2.5, theme.accent_soft);
                                self.stroke_rounded(dc, brush, text_origin_x + bx, y + by, bw, bh, 2.5, theme.accent, 1.0);
                            }
                        }
                    }
                }
            }

            brush.SetColor(&theme.text);
            dc.DrawTextLayout(pt(text_origin_x, y), &layout, brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);

            if tab.display.is_fold_header(line_idx) {
                if let Some(fold) = tab.display.folds().iter().find(|f| f.start_line == line_idx) {
                    let hidden_n = fold.end_line.saturating_sub(fold.start_line);
                    let mut tm = DWRITE_TEXT_METRICS::default();
                    if layout.GetMetrics(&mut tm).is_ok() {
                        if let Some(ref sfmt) = self.ui_micro_fmt {
                            let badge = format!("··· {hidden_n} lines");
                            let bx = text_origin_x + tm.width + 10.0;
                            let bw = (badge.chars().count() as f32 * 6.4 + 14.0).clamp(52.0, 120.0);
                            if bx + bw < pane.x + pane.w - 8.0 {
                                self.fill_rounded(dc, brush, bx, y + 2.0, bw, line_h - 4.0, 4.0, theme.accent_soft);
                                self.draw_ui_text(dc, brush, sfmt, &badge, bx, y, bx + bw, y + line_h, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
                            }
                        }
                    }
                }
            }

            if truncated {
                if let Some(ref fmt) = self.ui_small_fmt {
                    self.draw_ui_text(dc, brush, fmt, "…", pane.x + pane.w - 28.0, y, pane.x + pane.w - 10.0, y + line_h, theme.warn, DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
            }

            if pane_focused && ui.caret_visible {
                let max_w = if ui.word_wrap { pane.text_area_w } else { 100_000.0 };
                for &(cc, _) in &carets {
                    if cc < line_start_b || cc > line_end_b { continue; }
                    let (cl, col_b) = tab.engine.byte_to_line_col(cc);
                    if cl != line_idx { continue; }
                    let prefix = tab.engine.slice_bytes(line_start_b, line_start_b + col_b.min(line_end_b - line_start_b));
                    let caret_u16 = String::from_utf8_lossy(&prefix).encode_utf16().count();
                    let (cx, cy, ch) = layout_caret_metrics(
                        &self.dwrite,
                        self.mono_fmt.as_ref(),
                        &layout,
                        &line_u16,
                        caret_u16,
                        max_w,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        line_h,
                    );
                    self.fill_rect(dc, brush, (text_origin_x + cx).round(), y + cy + 1.0, 2.2, ch.max(line_h) - 2.0, theme.caret);
                }
            }
            dc.PopAxisAlignedClip();
            y += row_h;
            line_idx += 1;
        }
        dc.PopAxisAlignedClip();
    }

    fn caret_word_for_highlight(tab: &TabDoc, ui: &UiSnapshot) -> Option<(String, usize, usize)> {
        if !ui.find.query.is_empty() && matches!(ui.overlay, OverlayKind::Find | OverlayKind::Replace) {
            return None;
        }
        if !tab.extra_carets.is_empty() {
            return None;
        }
        if let Some((s, e)) = tab.selection_range() {
            if e <= s || e - s > 64 {
                return None;
            }
            let (sl, _) = tab.engine.byte_to_line_col(s);
            let (el, _) = tab.engine.byte_to_line_col(e);
            if sl != el {
                return None;
            }
            let word = tab.engine.slice_to_string(s, e);
            if word.chars().count() >= 2 && word.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return Some((word, s, e));
            }
            return None;
        }
        let (l, col_b) = tab.engine.byte_to_line_col(tab.cursor);
        let ls = tab.engine.line_start_byte(l);
        let (lt, _) = tab.engine.line_text_bounded(l, 2048);
        slate_core::identifier_word_under_caret(&lt, col_b).map(|(ws, we, w)| (w, ls + ws, ls + we))
    }

    unsafe fn draw_sticky_heading_bar(
        &mut self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        tab: &TabDoc,
        pane: &PaneRect,
        top_line: usize,
        ui: &UiSnapshot,
    ) {
        let cached_matches = self
            .sticky_trail_cache
            .as_ref()
            .is_some_and(|(id, rev, ln, _)| *rev == tab.revision && *ln == top_line && *id == tab.doc_id);
        let trail = if cached_matches {
            self.sticky_trail_cache.take().unwrap().3
        } else {
            slate_core::sticky_heading_trail(&tab.engine, top_line)
        };
        if trail.is_empty() {
            self.sticky_trail_cache = Some((tab.doc_id.clone(), tab.revision, top_line, trail));
            return;
        }
        let Some(ref sfmt) = self.ui_micro_fmt else {
            self.sticky_trail_cache = Some((tab.doc_id.clone(), tab.revision, top_line, trail));
            return;
        };
        let theme = self.theme;
        let sheet_framed = pane.w > pane.text_area_w + 68.0;
        let bx0 = if sheet_framed {
            (pane.text_x - 36.0) + 1.0
        } else {
            pane.x + if pane.gutter_w > 0.0 { pane.gutter_w + 1.0 } else { 0.0 }
        };
        let bw = if sheet_framed {
            pane.text_area_w + 70.0
        } else {
            (pane.x + pane.w - bx0).max(40.0)
        };
        let by = pane.y + if sheet_framed { 9.0 } else { 0.0 };
        let bh = 24.0;
        let bg = D2D1_COLOR_F { a: 0.94, ..theme.drawer_bg };
        if sheet_framed {
            self.fill_rounded(dc, brush, bx0, by, bw, bh, 12.0, bg);
        } else {
            self.fill_rect(dc, brush, bx0, by, bw, bh, bg);
        }
        self.fill_rect(dc, brush, bx0, by + bh - 1.0, bw, 1.0, theme.border_subtle);

        let mut x = (pane.text_x).max(bx0 + 10.0);
        let max_x = bx0 + bw - 12.0;
        for (i, h) in trail.iter().enumerate() {
            if x >= max_x - 36.0 {
                break;
            }
            if i > 0 {
                self.draw_ui_text(dc, brush, sfmt, "›", x, by, x + 12.0, by + bh, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
                x += 12.0;
            }
            let title: String = h.text.chars().take(28).collect();
            let tw = (title.chars().count() as f32 * 6.5 + 14.0).clamp(32.0, (max_x - x).max(32.0));
            let rect = [x, by + 2.0, tw, bh - 4.0];
            let hov = ui.hover_region == HitRegion::StickyHeading(h.line);
            if hov {
                self.fill_rounded(dc, brush, rect[0], rect[1], rect[2], rect[3], 4.0, theme.accent_soft);
            }
            self.sticky_hits.push((rect, h.line));
            self.draw_ui_text(
                dc,
                brush,
                sfmt,
                &title,
                rect[0] + 6.0,
                by,
                rect[0] + rect[2] - 4.0,
                by + bh,
                if hov || i + 1 == trail.len() { theme.accent } else { theme.text_secondary },
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
            x += tw + 2.0;
        }
        self.sticky_trail_cache = Some((tab.doc_id.clone(), tab.revision, top_line, trail));
    }

    fn get_or_build_source_layout(
        &mut self,
        _dc: &ID2D1DeviceContext,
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
        let layout = unsafe { self.dwrite.CreateTextLayout(&utf16, fmt, max_w, self.line_height()).ok()? };
        unsafe {
            let _ = layout.SetWordWrapping(if wrap_w > 0.0 { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            let _ = layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        }
        if do_md && !utf16.is_empty() {
            if let Some(ref gpu) = self.gpu {
                for sp in md_spans_for_line(&text, in_fence) {
                    let len = sp.utf16_len.min((utf16.len() as u32).saturating_sub(sp.utf16_start));
                    if len == 0 { continue; }
                    let range = DWRITE_TEXT_RANGE { startPosition: sp.utf16_start, length: len };
                    let brush_ref = match sp.kind {
                        SpanKind::Heading | SpanKind::Bold => {
                            unsafe { let _ = layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range); }
                            &gpu.md_heading_brush
                        }
                        SpanKind::Italic => {
                            unsafe { let _ = layout.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range); }
                            &gpu.md_text_brush
                        }
                        SpanKind::Marker => &gpu.md_marker_brush,
                        SpanKind::Code => &gpu.md_code_brush,
                        SpanKind::Quote => &gpu.md_quote_brush,
                        SpanKind::Link => &gpu.md_link_brush,
                        SpanKind::Fence => &gpu.md_fence_brush,
                    };
                    unsafe { let _ = layout.SetDrawingEffect(brush_ref, range); }
                }
            }
        }
        self.layout_cache.insert(key, (layout.clone(), utf16.clone(), truncated));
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
        if count == 0 || count > 256 { return; }
        let mut hits = vec![DWRITE_HIT_TEST_METRICS::default(); count as usize];
        if layout.HitTestTextRange(start_u16, len_u16, origin_x, origin_y, Some(&mut hits), &mut count).is_ok() {
            brush.SetColor(&color);
            for h in &hits[..count as usize] {
                dc.FillRectangle(
                    &D2D_RECT_F { left: h.left, top: h.top, right: h.left + h.width.max(2.0), bottom: h.top + h.height.max(self.line_height()) },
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
        self.fill_rect(dc, brush, 0.0, top, width, 1.0, theme.border_subtle);
        let Some(ref fmt) = self.ui_small_fmt else { return };
        let (ln, col) = tab.human_line_col();
        let left_parts = format!("Ln {ln}, Col {col}");
        self.draw_ui_text(dc, brush, fmt, &left_parts, 14.0, top, 280.0, height, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);

        let zoom_pct = ((ui.font_size / 16.0) * 100.0).round() as i32;
        let mut rx = width - 10.0;
        let mode_lbl = if !tab.is_markdown {
            "Markdown"
        } else if tab.view_source {
            "Rich View"
        } else {
            "Source"
        };
        let items: [(StatusAction, String, f32, bool); 6] = [
            (StatusAction::Help, "?".to_owned(), 24.0, false),
            (StatusAction::Theme, theme.kind.label().to_owned(), 58.0, false),
            (StatusAction::CleanMd, mode_lbl.to_owned(), 68.0, tab.view_source),
            (StatusAction::Wrap, "Wrap".to_owned(), 42.0, ui.word_wrap),
            (StatusAction::Zoom, format!("{zoom_pct}%"), 42.0, false),
            (StatusAction::Eol, tab.line_ending.label().to_owned(), 38.0, false),
        ];
        for (act, label, w, active) in items {
            let x0 = rx - w;
            let hovered = ui.hover_status == Some(act);
            if active || hovered {
                self.fill_rounded(dc, brush, x0 + 2.0, top + 2.0, w - 4.0, STATUSBAR_H - 4.0, 4.0, if active { theme.accent_soft } else { theme.overlay_hover });
            }
            self.draw_ui_text(dc, brush, fmt, &label, x0, top, rx, height, if active { theme.accent } else if hovered { theme.text } else { theme.text_muted }, DWRITE_TEXT_ALIGNMENT_CENTER);
            rx = x0;
        }
        let status_summary = if let Some(ref rd) = self.rich_doc {
            if self.is_rich_clean(tab, ui) && !rd.encrypted {
                let mins = if rd.word_count == 0 { 0 } else { (rd.word_count / 200).max(1) };
                format!("{} words · {} min read", rd.word_count, mins)
            } else {
                let lines = tab.engine.line_count();
                let bytes = tab.engine.total_bytes_including_tail() as u64;
                format!("{lines} lines · {}", format_bytes(bytes))
            }
        } else {
            let lines = tab.engine.line_count();
            let bytes = tab.engine.total_bytes_including_tail() as u64;
            format!("{lines} lines · {}", format_bytes(bytes))
        };
        self.draw_ui_text(dc, brush, fmt, &status_summary, (rx - 220.0).max(200.0), top, rx - 10.0, height, theme.text_muted, DWRITE_TEXT_ALIGNMENT_TRAILING);
    }

    unsafe fn draw_find_pill(&self, dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, ui: &UiSnapshot, metrics: &LayoutMetrics) {
        let theme = self.theme;
        let [x, y, w, h] = metrics.find_rect;
        self.fill_soft_shadow_rounded(dc, brush, x, y, w, h, 8.0, 7.0);
        self.fill_elevated_surface(dc, brush, x, y, w, h, 8.0, theme.overlay_bg, theme.overlay_border);
        self.draw_top_glass_rim(dc, brush, x, y, w, 8.0);
        let Some(ref fmt) = self.ui_fmt else { return };
        let Some(ref sfmt) = self.ui_small_fmt else { return };

        let q_w = (w - 178.0).max(74.0);
        let q_x = x + 8.0;
        let q_y = y + 8.0;
        let not_found = !ui.find.query.is_empty() && ui.find.matches.is_empty();
        self.fill_rounded(dc, brush, q_x, q_y, q_w, 28.0, 5.0, theme.input_bg);
        self.stroke_rounded(
            dc,
            brush,
            q_x,
            q_y,
            q_w,
            28.0,
            5.0,
            if not_found { theme.danger } else if !ui.find.focus_replace { theme.accent } else { theme.border },
            1.1,
        );
        let count_s = if ui.find.error.is_some() { "err".to_owned() } else if ui.find.query.is_empty() { String::new() } else if ui.find.matches.is_empty() { "0".to_owned() } else { format!("{}/{}", ui.find.active_match.map(|i| i + 1).unwrap_or(0), ui.find.matches.len()) };
        let count_pad = if count_s.is_empty() { 8.0 } else { 46.0 };
        let q_disp = if ui.find.query.is_empty() { "Find" } else { &ui.find.query };
        self.draw_ui_text(dc, brush, fmt, q_disp, q_x + 8.0, q_y, (q_x + q_w - count_pad).max(q_x + 18.0), q_y + 28.0, if ui.find.query.is_empty() { theme.text_muted } else { theme.text }, DWRITE_TEXT_ALIGNMENT_LEADING);
        if !ui.find.focus_replace {
            self.draw_input_caret(dc, brush, fmt, &ui.find.query, q_x + 8.0, q_y, q_y + 28.0, (q_x + q_w - count_pad - 2.0).max(q_x + 18.0), ui.caret_visible, theme.accent);
        }

        if !count_s.is_empty() {
            self.draw_ui_text(dc, brush, sfmt, &count_s, (q_x + q_w - 46.0).max(q_x + 8.0), q_y, q_x + q_w - 6.0, q_y + 28.0, if ui.find.error.is_some() { theme.warn } else { theme.text_muted }, DWRITE_TEXT_ALIGNMENT_TRAILING);
        }

        let mut bx = q_x + q_w + 6.0;
        for (lbl, bw, active, reg) in [
            ("Aa", 26.0, ui.find.case_sensitive, HitRegion::FindCase),
            ("W", 24.0, ui.find.whole_word, HitRegion::FindWord),
            (".*", 26.0, ui.find.regex, HitRegion::FindRegex),
            ("↑", 24.0, false, HitRegion::FindPrev),
            ("↓", 24.0, false, HitRegion::FindNext),
            ("×", 24.0, false, HitRegion::FindClose),
        ] {
            let hov = ui.hover_region == reg;
            if active || hov {
                self.fill_rounded(dc, brush, bx, q_y + 2.0, bw, 24.0, 4.0, if active { theme.accent_soft } else { theme.overlay_hover });
            }
            self.draw_ui_text(dc, brush, sfmt, lbl, bx, q_y, bx + bw, q_y + 28.0, if active { theme.accent } else if hov { theme.text } else { theme.text_muted }, DWRITE_TEXT_ALIGNMENT_CENTER);
            bx += bw + 2.0;
        }

        if ui.overlay == OverlayKind::Replace {
            let r_y = y + 46.0;
            self.fill_rounded(dc, brush, q_x, r_y, q_w, 28.0, 5.0, theme.input_bg);
            self.stroke_rounded(dc, brush, q_x, r_y, q_w, 28.0, 5.0, if ui.find.focus_replace { theme.accent } else { theme.border }, 1.0);
            let r_disp = if ui.find.replace.is_empty() { "Replace" } else { &ui.find.replace };
            self.draw_ui_text(dc, brush, fmt, r_disp, q_x + 8.0, r_y, q_x + q_w - 6.0, r_y + 28.0, if ui.find.replace.is_empty() { theme.text_muted } else { theme.text }, DWRITE_TEXT_ALIGNMENT_LEADING);
            if ui.find.focus_replace {
                self.draw_input_caret(dc, brush, fmt, &ui.find.replace, q_x + 8.0, r_y, r_y + 28.0, q_x + q_w - 8.0, ui.caret_visible, theme.accent);
            }
            let ab_x = q_x + q_w + 6.0;
            let ab_hov = ui.hover_region == HitRegion::FindPreserveCase;
            if ui.find.preserve_case || ab_hov {
                self.fill_rounded(dc, brush, ab_x, r_y + 2.0, 28.0, 24.0, 4.0, if ui.find.preserve_case { theme.accent_soft } else { theme.overlay_hover });
            }
            self.draw_ui_text(dc, brush, sfmt, "AB", ab_x, r_y, ab_x + 28.0, r_y + 28.0, if ui.find.preserve_case { theme.accent } else { theme.text_muted }, DWRITE_TEXT_ALIGNMENT_CENTER);
            let one_x = ab_x + 32.0;
            self.fill_rounded(dc, brush, one_x, r_y + 2.0, 64.0, 24.0, 4.0, if ui.hover_region == HitRegion::FindReplaceOne { theme.surface_hover } else { theme.overlay_hover });
            self.draw_ui_text(dc, brush, sfmt, "Replace", one_x, r_y, one_x + 64.0, r_y + 28.0, theme.text, DWRITE_TEXT_ALIGNMENT_CENTER);
            let all_x = one_x + 68.0;
            self.fill_rounded(dc, brush, all_x, r_y + 2.0, 62.0, 24.0, 4.0, theme.accent_soft);
            self.draw_ui_text(dc, brush, sfmt, "All", all_x, r_y, all_x + 62.0, r_y + 28.0, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }

    unsafe fn draw_goto_pill(&self, dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, width: f32, ui: &UiSnapshot) {
        let theme = self.theme;
        let (w, h) = (220.0, 44.0);
        let x = (width - w) * 0.5;
        let y = TITLEBAR_H + 14.0;
        self.fill_rounded(dc, brush, x + 1.0, y + 4.0, w, h, 8.0, theme.shadow);
        self.fill_rounded(dc, brush, x, y, w, h, 8.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, x, y, w, h, 8.0, theme.overlay_border, 1.0);
        self.draw_top_glass_rim(dc, brush, x, y, w, 8.0);
        self.fill_rounded(dc, brush, x + 8.0, y + 8.0, w - 16.0, 28.0, 5.0, theme.input_bg);
        self.stroke_rounded(dc, brush, x + 8.0, y + 8.0, w - 16.0, 28.0, 5.0, theme.accent, 1.0);
        if let Some(ref fmt) = self.ui_fmt {
            let txt = if ui.overlay_input.is_empty() { "Line number" } else { &ui.overlay_input };
            self.draw_ui_text(dc, brush, fmt, txt, x + 16.0, y + 8.0, x + w - 16.0, y + 36.0, if ui.overlay_input.is_empty() { theme.text_muted } else { theme.text }, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.draw_input_caret(dc, brush, fmt, &ui.overlay_input, x + 16.0, y + 8.0, y + 36.0, x + w - 16.0, ui.caret_visible, theme.accent);
        }
    }

    unsafe fn draw_palette_label_fuzzy(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        fmt: &IDWriteTextFormat,
        text: &str,
        matched_u16: &[usize],
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        base_color: D2D1_COLOR_F,
    ) {
        if matched_u16.is_empty() {
            self.draw_ui_text(dc, brush, fmt, text, x0, y0, x1, y1, base_color, DWRITE_TEXT_ALIGNMENT_LEADING);
            return;
        }
        let w = to_wide_str(text);
        let len = w.len().saturating_sub(1);
        if let Ok(layout) = self.dwrite.CreateTextLayout(&w[..len], fmt, (x1 - x0).max(8.0), (y1 - y0).max(8.0)) {
            if let Some(ref link_b) = self.gpu.as_ref().map(|g| &g.md_link_brush) {
                for &idx in matched_u16 {
                    if idx < len {
                        let range = DWRITE_TEXT_RANGE { startPosition: idx as u32, length: 1 };
                        let _ = layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range);
                        let _ = layout.SetDrawingEffect(*link_b, range);
                    }
                }
            }
            brush.SetColor(&base_color);
            dc.DrawTextLayout(pt(x0, y0), &layout, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
        } else {
            self.draw_ui_text(dc, brush, fmt, text, x0, y0, x1, y1, base_color, DWRITE_TEXT_ALIGNMENT_LEADING);
        }
    }

    unsafe fn draw_palette(&self, dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, width: f32, ui: &UiSnapshot, tab_mode: bool, tabs: &[TabDoc]) {
        let theme = self.theme;
        let q_trim = ui.overlay_input.trim();
        let outline_mode = ui.overlay == OverlayKind::Outline || (!tab_mode && q_trim.starts_with('#'));

        struct PalRow {
            label: String,
            right: String,
            matched: Vec<usize>,
        }
        let rows: Vec<PalRow> = if tab_mode {
            let mut scored: Vec<(i32, usize, PalRow)> = tabs
                .iter()
                .enumerate()
                .filter_map(|(i, t)| {
                    slate_core::fuzzy_match_utf16(q_trim, t.display_title()).map(|(sc, matched)| {
                        (
                            sc,
                            i,
                            PalRow {
                                label: t.display_title().to_owned(),
                                right: if t.is_dirty() { "Modified" } else { "Saved" }.to_owned(),
                                matched,
                            },
                        )
                    })
                })
                .collect();
            if !q_trim.is_empty() {
                scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            }
            scored.into_iter().map(|(_, _, r)| r).collect()
        } else if outline_mode {
            let hq = q_trim.strip_prefix('#').unwrap_or(q_trim).trim();
            let active = &tabs[ui.active_tab.min(tabs.len().saturating_sub(1))];
            let headings = slate_core::extract_outline_headings(&active.engine, 250);
            headings
                .into_iter()
                .filter_map(|h| {
                    let prefix = match h.level {
                        1 => "H1  ",
                        2 => "H2    ",
                        _ => "H3      ",
                    };
                    let pref_u16 = prefix.encode_utf16().count();
                    slate_core::fuzzy_match_utf16(hq, &h.text).map(|(_sc, idxs)| PalRow {
                        label: format!("{prefix}{}", h.text),
                        right: format!("Ln {}", h.line + 1),
                        matched: idxs.into_iter().map(|p| p + pref_u16).collect(),
                    })
                })
                .collect()
        } else {
            crate::editor_state::filter_palette_scored(&ui.overlay_input)
                .into_iter()
                .map(|(item, matched)| PalRow {
                    label: item.label.to_owned(),
                    right: item.shortcut.to_owned(),
                    matched,
                })
                .collect()
        };

        let visible = rows.len().min(8);
        let w = 460.0f32.min(width - 40.0);
        let row_h = 30.0;
        let h = 48.0 + visible.max(1) as f32 * row_h + 6.0;
        let x = (width - w) * 0.5;
        let y = TITLEBAR_H + 22.0;

        self.fill_rounded(dc, brush, x + 2.0, y + 8.0, w, h, 10.0, theme.shadow);
        self.fill_rounded(dc, brush, x, y, w, h, 10.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, x, y, w, h, 10.0, theme.overlay_border, 1.0);
        self.draw_top_glass_rim(dc, brush, x, y, w, 10.0);
        self.fill_rounded(dc, brush, x + 10.0, y + 10.0, w - 20.0, 30.0, 6.0, theme.input_bg);
        self.stroke_rounded(dc, brush, x + 10.0, y + 10.0, w - 20.0, 30.0, 6.0, theme.accent, 1.0);

        if let Some(ref fmt) = self.ui_fmt {
            let ph = if tab_mode {
                "Switch tab…"
            } else if outline_mode {
                "Jump to heading…"
            } else {
                "Commands (or # to jump to heading)…"
            };
            let txt = if ui.overlay_input.is_empty() { ph } else { &ui.overlay_input };
            self.draw_ui_text(dc, brush, fmt, txt, x + 20.0, y + 10.0, x + w - 20.0, y + 40.0, if ui.overlay_input.is_empty() { theme.text_muted } else { theme.text }, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.draw_input_caret(dc, brush, fmt, &ui.overlay_input, x + 20.0, y + 10.0, y + 40.0, x + w - 20.0, ui.caret_visible, theme.accent);
        }

        if let (Some(fmt), Some(sfmt)) = (&self.ui_fmt, &self.ui_small_fmt) {
            if rows.is_empty() {
                let empty_msg = if outline_mode { "No matching headings in this note" } else { "No matching commands" };
                self.draw_ui_text(dc, brush, sfmt, empty_msg, x + 20.0, y + 48.0, x + w - 20.0, y + 48.0 + row_h, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
                return;
            }
            let start = if ui.palette_selected >= visible && visible > 0 { ui.palette_selected + 1 - visible } else { 0 };
            for slot in 0..visible {
                let real_idx = start + slot;
                let ry = y + 48.0 + slot as f32 * row_h;
                if real_idx == ui.palette_selected {
                    self.fill_rounded(dc, brush, x + 8.0, ry + 1.0, w - 16.0, row_h - 2.0, 5.0, theme.accent_soft);
                }
                let row = &rows[real_idx];
                self.draw_palette_label_fuzzy(
                    dc,
                    brush,
                    fmt,
                    &row.label,
                    &row.matched,
                    x + 20.0,
                    ry,
                    x + w - 116.0,
                    ry + row_h,
                    if real_idx == ui.palette_selected { theme.text } else { theme.text_muted },
                );
                if !row.right.is_empty() {
                    self.draw_ui_text(dc, brush, sfmt, &row.right, x + w - 116.0, ry, x + w - 18.0, ry + row_h, theme.gutter_active, DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
            }
        }
    }

    unsafe fn draw_shortcuts_card(&self, dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, width: f32, height: f32) {
        let theme = self.theme;
        let rows: [(&str, &str); 14] = [
            ("Ctrl+N", "New note"),
            ("Ctrl+Shift+O", "Jump to heading"),
            ("Ctrl+\\ / Alt+V", "Folders / V-tabs"),
            ("Ctrl+Alt+Space", "Quick note"),
            ("Alt+Up / Down", "Move line(s)"),
            ("Ctrl+B / I", "Bold / Italic"),
            ("Ctrl+Alt+M", "Toggle Source view"),
            ("Ctrl+F / H", "Find / Replace"),
            ("Ctrl+Alt+Z", "Focus mode"),
            ("Ctrl+P", "Command palette"),
            ("Ctrl+Shift+T", "Switch theme"),
            ("Ctrl+Z / Y", "Undo / Redo"),
            ("Ctrl+= / -", "Zoom in / out"),
            ("Esc", "Close overlay"),
        ];
        let (w, h) = (460.0f32.min(width - 40.0), 236.0);
        let x = (width - w) * 0.5;
        let y = (height - h) * 0.5;
        self.fill_soft_shadow_rounded(dc, brush, x, y, w, h, 10.0, 9.0);
        self.fill_elevated_surface(dc, brush, x, y, w, h, 10.0, theme.overlay_bg, theme.overlay_border);
        self.draw_top_glass_rim(dc, brush, x, y, w, 10.0);
        if let (Some(bfmt), Some(sfmt)) = (&self.ui_bold_fmt, &self.ui_small_fmt) {
            self.draw_ui_text(dc, brush, bfmt, "Keyboard Shortcuts", x + 18.0, y + 10.0, x + w - 18.0, y + 34.0, theme.text, DWRITE_TEXT_ALIGNMENT_LEADING);
            let col_w = (w - 36.0) * 0.5;
            for (i, (key, desc)) in rows.iter().enumerate() {
                let col = (i / 7) as f32;
                let row = (i % 7) as f32;
                let rx = x + 18.0 + col * (col_w + 8.0);
                let ry = y + 40.0 + row * 26.0;
                self.draw_ui_text(dc, brush, sfmt, key, rx, ry, rx + 104.0, ry + 24.0, theme.accent, DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_ui_text(dc, brush, sfmt, desc, rx + 104.0, ry, rx + col_w, ry + 24.0, theme.text_muted, DWRITE_TEXT_ALIGNMENT_LEADING);
            }
        }
    }

    unsafe fn draw_conflict_chip(&self, dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, metrics: &LayoutMetrics) {
        let theme = self.theme;
        let (cw, ch) = (236.0, 30.0);
        let cx = metrics.primary.x + metrics.primary.w - cw - 18.0;
        let cy = metrics.editor_bottom - ch - 12.0;
        self.fill_rounded(dc, brush, cx, cy, cw, ch, 6.0, theme.overlay_bg);
        self.stroke_rounded(dc, brush, cx, cy, cw, ch, 6.0, theme.warn, 1.0);
        if let Some(ref fmt) = self.ui_small_fmt {
            self.draw_ui_text(dc, brush, fmt, "Changed externally", cx + 10.0, cy, cx + 124.0, cy + ch, theme.warn, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.fill_rounded(dc, brush, cx + 126.0, cy + 5.0, 50.0, 20.0, 4.0, theme.accent_soft);
            self.draw_ui_text(dc, brush, fmt, "Reload", cx + 126.0, cy, cx + 176.0, cy + ch, theme.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
            self.fill_rounded(dc, brush, cx + 182.0, cy + 5.0, 46.0, 20.0, 4.0, theme.overlay_hover);
            self.draw_ui_text(dc, brush, fmt, "Keep", cx + 182.0, cy, cx + 228.0, cy + ch, theme.text_muted, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }

    unsafe fn draw_toast(&self, dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, width: f32, height: f32, msg: &str, alpha: f32) {
        let theme = self.theme;
        let a = alpha.clamp(0.0, 1.0);
        let w = (msg.len() as f32 * 7.8 + 28.0).clamp(84.0, 320.0);
        let h = 28.0;
        let x = (width - w) * 0.5;
        let y = height - 42.0;
        let top_c = color_mix(D2D1_COLOR_F { a: theme.overlay_bg.a * a, ..theme.overlay_bg }, D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: theme.overlay_bg.a * a }, if theme.kind.is_dark() { 0.06 } else { 0.30 });
        let bot_c = D2D1_COLOR_F { a: theme.overlay_bg.a * a, ..theme.overlay_bg };
        self.fill_rounded(dc, brush, x, y + 3.0, w, h, 14.0, D2D1_COLOR_F { a: theme.shadow.a * a * 0.7, ..theme.shadow });
        self.fill_linear_gradient_rounded(dc, x, y, w, h, 14.0, (x, y), (x, y + h), &[(0.0, top_c), (1.0, bot_c)]);
        self.stroke_rounded(dc, brush, x, y, w, h, 14.0, D2D1_COLOR_F { a, ..theme.overlay_border }, 1.0);
        brush.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: a * 0.25 });
        dc.DrawLine(pt(x + 12.0, y + 1.0), pt(x + w - 12.0, y + 1.0), brush, 1.0, None);
        if let Some(ref fmt) = self.ui_small_fmt {
            self.draw_ui_text(dc, brush, fmt, msg, x, y, x + w, y + h, D2D1_COLOR_F { a, ..theme.text }, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }

    pub fn hit_test_source_dip(&mut self, x: f32, y: f32, pane_idx: u8, tab: &TabDoc, ui: &UiSnapshot) -> usize {
        let metrics = self.last_metrics;
        let pane = if pane_idx == 1 { metrics.secondary.unwrap_or(metrics.primary) } else { metrics.primary };
        let line_h = metrics.line_h;
        let total_lines = tab.engine.line_count().max(1);
        let total_vrows = tab.display.total_visual_rows(&tab.engine).max(1);
        let first_vrow = (tab.scroll_line.floor().max(0.0) as usize).min(total_vrows - 1);
        let (mut line_idx, skip_sub) = tab.display.visual_row_to_logical(first_vrow);
        line_idx = line_idx.min(total_lines - 1);
        let sub_offset = (tab.scroll_line.fract() as f32 + skip_sub as f32) * line_h;

        let mut cur_y = pane.y + 12.0 - sub_offset;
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
                let do_md = ui.markdown_tint && tab.is_markdown;
                let in_f = crate::editor_state::is_line_in_fence(&tab.engine, line_idx);
                let h = if let Some((layout, _, _)) = self.get_or_build_source_layout(&gpu.dc, tab, line_idx, pane.text_area_w, do_md, in_f, ls, le) {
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
            if y < cur_y + row_h || line_idx + 1 >= total_lines { break; }
            cur_y += row_h;
            line_idx += 1;
        }

        let ls = tab.engine.line_start_byte(clicked_line);
        let le = tab.engine.line_end_byte(clicked_line, false);
        let text_origin_x = pane.text_x - if ui.word_wrap { 0.0 } else { tab.scroll_x };
        let rel_x = (x - text_origin_x).max(0.0);
        let rel_y = if ui.word_wrap { (y - clicked_y).max(0.0) } else { line_h * 0.5 };

        if let Some(gpu) = self.gpu.take() {
            let wrap_w = if ui.word_wrap { pane.text_area_w } else { 0.0 };
            let do_md = ui.markdown_tint && tab.is_markdown;
            let in_f = crate::editor_state::is_line_in_fence(&tab.engine, clicked_line);
            let res = self.get_or_build_source_layout(&gpu.dc, tab, clicked_line, wrap_w, do_md, in_f, ls, le);
            self.gpu = Some(gpu);
            if let Some((layout, utf16, _)) = res {
                let u16_pos = unsafe {
                    hit_test_layout_point_with_ws(
                        &self.dwrite,
                        self.mono_fmt.as_ref(),
                        &layout,
                        &utf16,
                        rel_x,
                        rel_y,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        line_h,
                    )
                };
                return tab.engine.line_utf16_to_byte(clicked_line, u16_pos);
            }
        }
        ls
    }

    pub fn hit_test_source_at_x(&mut self, tab: &TabDoc, line_idx: usize, rel_x: f32, ui: &UiSnapshot) -> usize {
        let ls = tab.engine.line_start_byte(line_idx);
        let le = tab.engine.line_end_byte(line_idx, false);
        let lh = self.line_height();
        let wrap_w = if ui.word_wrap { self.last_metrics.primary.text_area_w } else { 0.0 };
        if let Some(gpu) = self.gpu.take() {
            let res = self.get_or_build_source_layout(&gpu.dc, tab, line_idx, wrap_w, false, false, ls, le);
            self.gpu = Some(gpu);
            if let Some((layout, utf16, _)) = res {
                let u16_pos = unsafe {
                    hit_test_layout_point_with_ws(
                        &self.dwrite,
                        self.mono_fmt.as_ref(),
                        &layout,
                        &utf16,
                        rel_x.max(0.0),
                        lh * 0.5,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        lh,
                    )
                };
                return tab.engine.line_utf16_to_byte(line_idx, u16_pos);
            }
        }
        let approx_u16 = ((rel_x / (self.font_size * 0.60)).round().max(0.0)) as usize;
        tab.engine.line_utf16_to_byte(line_idx, approx_u16).clamp(ls, le)
    }

    pub fn caret_visual_x(&mut self, tab: &TabDoc, byte_pos: usize, ui: &UiSnapshot, vault_root: &Path) -> f32 {
        if self.is_rich_clean(tab, ui) {
            let (cx, _, _) = self.caret_pos_in_rich_doc(tab, byte_pos, ui, vault_root);
            return (cx - self.last_metrics.primary.text_x).max(0.0);
        }
        let (line_idx, col_b) = tab.engine.byte_to_line_col(byte_pos);
        let ls = tab.engine.line_start_byte(line_idx);
        let le = tab.engine.line_end_byte(line_idx, false);
        let prefix = tab.engine.slice_bytes(ls, ls + col_b.min(le - ls));
        let u16_pos = String::from_utf8_lossy(&prefix).encode_utf16().count();
        if let Some(gpu) = self.gpu.take() {
            let wrap_w = if ui.word_wrap { self.last_metrics.primary.text_area_w } else { 0.0 };
            let do_md = ui.markdown_tint && tab.is_markdown;
            let in_f = crate::editor_state::is_line_in_fence(&tab.engine, line_idx);
            let res = self.get_or_build_source_layout(&gpu.dc, tab, line_idx, wrap_w, do_md, in_f, ls, le);
            self.gpu = Some(gpu);
            if let Some((layout, utf16, _)) = res {
                let (cx, _, _) = unsafe {
                    layout_caret_metrics(
                        &self.dwrite,
                        self.mono_fmt.as_ref(),
                        &layout,
                        &utf16,
                        u16_pos,
                        if ui.word_wrap { self.last_metrics.primary.text_area_w } else { 100_000.0 },
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        self.line_height(),
                    )
                };
                return cx;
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
        vault_root: &Path,
    ) -> HitRegion {
        let m = self.last_metrics;

        if let Some(hit) = self.hit_test_modal_or_popover(x, y, width, height, ui) {
            return hit;
        }

        if ui.overlay == OverlayKind::Find || ui.overlay == OverlayKind::Replace {
            let [fx, fy, fw, fh] = m.find_rect;
            if x >= fx && x <= fx + fw && y >= fy && y <= fy + fh {
                let q_w = (fw - 178.0).max(74.0);
                let q_x = fx + 8.0;
                let q_y = fy + 8.0;
                if y >= q_y && y <= q_y + 28.0 {
                    if x >= q_x && x <= q_x + q_w { return HitRegion::FindQueryInput; }
                    let mut bx = q_x + q_w + 6.0;
                    for (bw, reg) in [
                        (26.0, HitRegion::FindCase),
                        (24.0, HitRegion::FindWord),
                        (26.0, HitRegion::FindRegex),
                        (24.0, HitRegion::FindPrev),
                        (24.0, HitRegion::FindNext),
                        (24.0, HitRegion::FindClose),
                    ] {
                        if x >= bx && x <= bx + bw { return reg; }
                        bx += bw + 2.0;
                    }
                }
                if ui.overlay == OverlayKind::Replace && y >= fy + 46.0 && y <= fy + 74.0 {
                    if x >= q_x && x <= q_x + q_w { return HitRegion::FindReplaceInput; }
                    let ab_x = q_x + q_w + 6.0;
                    if x >= ab_x && x <= ab_x + 28.0 { return HitRegion::FindPreserveCase; }
                    let one_x = ab_x + 32.0;
                    if x >= one_x && x <= one_x + 64.0 { return HitRegion::FindReplaceOne; }
                    let all_x = one_x + 68.0;
                    if x >= all_x && x <= all_x + 62.0 { return HitRegion::FindReplaceAll; }
                }
                return HitRegion::OverlayBody;
            }
        } else if matches!(ui.overlay, OverlayKind::Palette | OverlayKind::Outline | OverlayKind::TabSwitcher) {
            let q_trim = ui.overlay_input.trim();
            let outline_mode = ui.overlay == OverlayKind::Outline
                || (ui.overlay != OverlayKind::TabSwitcher && q_trim.starts_with('#'));
            let count = if ui.overlay == OverlayKind::TabSwitcher {
                tabs.iter().filter(|t| slate_core::fuzzy_match_utf16(q_trim, t.display_title()).is_some()).count()
            } else if outline_mode {
                let hq = q_trim.strip_prefix('#').unwrap_or(q_trim).trim();
                let active = &tabs[ui.active_tab.min(tabs.len().saturating_sub(1))];
                slate_core::extract_outline_headings(&active.engine, 250)
                    .into_iter()
                    .filter(|h| slate_core::fuzzy_match_utf16(hq, &h.text).is_some())
                    .count()
            } else {
                filter_palette(&ui.overlay_input).len()
            };
            let visible = count.min(8);
            let pw = 460.0f32.min(width - 40.0);
            let ph = 48.0 + visible.max(1) as f32 * 30.0 + 6.0;
            let px = (width - pw) * 0.5;
            let py = TITLEBAR_H + 22.0;
            if x >= px && x <= px + pw && y >= py && y <= py + ph {
                if y >= py + 48.0 && visible > 0 {
                    let slot = ((y - (py + 48.0)) / 30.0) as usize;
                    let start = if ui.palette_selected >= visible && visible > 0 { ui.palette_selected + 1 - visible } else { 0 };
                    if slot < visible { return HitRegion::PaletteRow(start + slot); }
                }
                return HitRegion::OverlayBody;
            }
        }

        if let Some(hit) = self.hit_test_vault(x, y, width, height, tabs.len(), ui) {
            return hit;
        }

        if y < TITLEBAR_H {
            if x >= width - CAPTION_BTN_W { return HitRegion::Caption(CaptionBtn::Close); }
            if x >= width - CAPTION_BTN_W * 2.0 { return HitRegion::Caption(CaptionBtn::Maximize); }
            if x >= width - CAPTION_BTN_W * 3.0 { return HitRegion::Caption(CaptionBtn::Minimize); }
            if m.show_tabs {
                if m.tab_overflow && x >= 8.0 + VAULT_TOGGLE_W && x < m.tab_left_start {
                    return HitRegion::TabScrollLeft;
                }
                let mut tx = m.tab_left_start;
                for slot in 0..m.tab_count_drawn {
                    let idx = m.tab_indices[slot];
                    let tw = m.tab_widths[slot];
                    if x >= tx && x <= tx + tw && y >= 5.0 {
                        let cx = tx + tw - 14.0;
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
                if m.tab_overflow {
                    let rx = m.new_tab_x - NAV_ARROW_W - 2.0;
                    if x >= rx && x <= rx + NAV_ARROW_W {
                        return HitRegion::TabScrollRight;
                    }
                }
            }
            return HitRegion::DragBar;
        }

        if m.show_status_bar && y >= height - STATUSBAR_H {
            if x <= 140.0 { return HitRegion::Status(StatusAction::LineCol); }
            let mut rx = width - 10.0;
            for (act, w) in [(StatusAction::Help, 24.0), (StatusAction::Theme, 58.0), (StatusAction::CleanMd, 68.0), (StatusAction::Wrap, 42.0), (StatusAction::Zoom, 42.0), (StatusAction::Eol, 38.0)] {
                let x0 = rx - w;
                if x >= x0 && x <= rx { return HitRegion::Status(act); }
                rx = x0;
            }
            return HitRegion::None;
        }

        let active = &tabs[ui.active_tab.min(tabs.len().saturating_sub(1))];
        if let Some(hit) = self.hit_test_action_bar(x, y, active, ui, vault_root) {
            return hit;
        }

        if active.disk_conflict {
            let (cw, ch) = (236.0, 30.0);
            let cx = m.primary.x + m.primary.w - cw - 18.0;
            let cy = m.editor_bottom - ch - 12.0;
            if x >= cx && x <= cx + cw && y >= cy && y <= cy + ch {
                if x >= cx + 126.0 && x <= cx + 176.0 { return HitRegion::ConflictReload; }
                if x >= cx + 182.0 && x <= cx + 228.0 { return HitRegion::ConflictKeep; }
                return HitRegion::OverlayBody;
            }
        }

        // Check centered Unlock button ONLY when active note is an encrypted note canvas
        if !ui.vault.gallery_mode
            && !(ui.vault.open && ui.vault.view == VaultView::Tasks)
            && active.pdf.is_none()
            && ui.clean_markdown
            && active.is_markdown
            && !active.view_source
        {
            if let Some(ref d) = self.rich_doc {
                if d.encrypted {
                    let cx = m.primary.x + m.primary.w * 0.5;
                    let cy = m.primary.y + m.primary.h * 0.44;
                    if x >= cx - 68.0 && x <= cx + 68.0 && y >= cy + 56.0 && y <= cy + 90.0 {
                        return HitRegion::FmtLockBtn;
                    }
                    return HitRegion::OverlayBody;
                }
            }
        }

        if m.has_scrollbar && x >= m.scrollbar_x && x <= width {
            return HitRegion::Scrollbar;
        }
        if ui.split_mode != SplitMode::None && (x - m.splitter_x).abs() <= 4.0 {
            return HitRegion::Splitter;
        }
        if let Some(sec) = m.secondary {
            if x >= sec.x {
                if m.action_bar_h > 1.0 && y >= m.editor_top && y < m.editor_top + m.action_bar_h {
                    if x >= sec.x + sec.w - 30.0 {
                        return HitRegion::SplitPaneClose;
                    }
                    return HitRegion::SplitPaneFocus;
                }
                return if sec.gutter_w > 0.0 && x <= sec.x + sec.gutter_w { HitRegion::Gutter(1) } else { HitRegion::EditorPane(1) };
            }
        }
        for &(rect, line_idx) in &self.sticky_hits {
            if x >= rect[0] && x <= rect[0] + rect[2] && y >= rect[1] && y <= rect[1] + rect[3] {
                return HitRegion::StickyHeading(line_idx);
            }
        }
        for &(rect, line_idx) in &self.fold_hits {
            if x >= rect[0] && x <= rect[0] + rect[2] && y >= rect[1] && y <= rect[1] + rect[3] {
                return HitRegion::GutterFold(line_idx);
            }
        }
        if m.primary.gutter_w > 0.0 && x >= m.primary.x && x <= m.primary.x + m.primary.gutter_w {
            return HitRegion::Gutter(0);
        }
        HitRegion::EditorPane(0)
    }

    pub(crate) unsafe fn fill_rect(&self, dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, x: f32, y: f32, w: f32, h: f32, color: D2D1_COLOR_F) {
        brush.SetColor(&color);
        dc.FillRectangle(&D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }, brush);
    }

    pub(crate) unsafe fn fill_rounded(&self, dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, x: f32, y: f32, w: f32, h: f32, r: f32, color: D2D1_COLOR_F) {
        brush.SetColor(&color);
        dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }, radiusX: r, radiusY: r }, brush);
    }

    pub(crate) unsafe fn draw_rounded_bitmap(
        &self,
        dc: &ID2D1DeviceContext,
        bmp: &ID2D1Bitmap1,
        rect: D2D_RECT_F,
        radius: f32,
    ) {
        let rw = (rect.right - rect.left).max(1.0);
        let rh = (rect.bottom - rect.top).max(1.0);
        let sz = bmp.GetSize();
        let sx = rw / sz.width.max(1.0);
        let sy = rh / sz.height.max(1.0);
        let bprops = D2D1_BITMAP_BRUSH_PROPERTIES1 {
            extendModeX: D2D1_EXTEND_MODE_CLAMP,
            extendModeY: D2D1_EXTEND_MODE_CLAMP,
            interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
        };
        let props = D2D1_BRUSH_PROPERTIES {
            opacity: 1.0,
            transform: windows_numerics::Matrix3x2::scale(sx, sy)
                * windows_numerics::Matrix3x2::translation(rect.left, rect.top),
        };
        let base_bmp: &ID2D1Bitmap = bmp;
        if let Ok(bbrush) = dc.CreateBitmapBrush(base_bmp, Some(&bprops), Some(&props)) {
            let prev_aa = dc.GetAntialiasMode();
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            dc.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius },
                &bbrush,
            );
            dc.SetAntialiasMode(prev_aa);
            return;
        }
        dc.DrawBitmap(bmp, Some(&rect), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
    }

    pub(crate) unsafe fn fill_soft_shadow_rounded(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        spread: f32,
    ) {
        let sh = self.theme.shadow;
        let outer = D2D1_COLOR_F { a: (sh.a * 0.42).clamp(0.02, 0.45), ..sh };
        let inner = D2D1_COLOR_F { a: (sh.a * 0.78).clamp(0.04, 0.65), ..sh };
        self.fill_rounded(
            dc,
            brush,
            x - spread * 0.35,
            y + spread * 0.45,
            w + spread * 0.7,
            h + spread * 0.7,
            r + spread * 0.4,
            outer,
        );
        self.fill_rounded(
            dc,
            brush,
            x + 0.5,
            y + (spread * 0.25).max(1.5),
            w,
            h,
            r,
            inner,
        );
    }

    pub(crate) unsafe fn fill_elevated_surface(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        base: D2D1_COLOR_F,
        border_col: D2D1_COLOR_F,
    ) {
        let top_sheen = if self.theme.kind.is_dark() {
            color_mix(base, hex(0xFFFFFF, base.a), 0.045)
        } else {
            color_mix(base, hex(0xFFFFFF, base.a), 0.28)
        };
        let bot_shade = if self.theme.kind.is_dark() {
            color_mix(base, hex(0x000000, base.a), 0.06)
        } else {
            color_mix(base, hex(0x0F172A, base.a), 0.015)
        };
        self.fill_linear_gradient_rounded(
            dc,
            x,
            y,
            w,
            h,
            r,
            (x, y),
            (x, y + h.max(1.0)),
            &[(0.0, top_sheen), (1.0, bot_shade)],
        );
        self.stroke_rounded(dc, brush, x, y, w, h, r, border_col, 1.0);
    }

    pub(crate) unsafe fn fill_linear_gradient_rounded(
        &self,
        dc: &ID2D1DeviceContext,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        start: (f32, f32),
        end: (f32, f32),
        stops: &[(f32, D2D1_COLOR_F)],
    ) {
        if let Some(gbrush) = self.cached_linear_gradient_brush(dc, start, end, stops) {
            dc.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
                    radiusX: r,
                    radiusY: r,
                },
                &gbrush,
            );
        } else if let Some((_, col)) = stops.first() {
            if let Ok(fb) = dc.CreateSolidColorBrush(col, None) {
                dc.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
                        radiusX: r,
                        radiusY: r,
                    },
                    &fb,
                );
            }
        }
    }

    pub(crate) unsafe fn fill_linear_gradient_rect(
        &self,
        dc: &ID2D1DeviceContext,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        start: (f32, f32),
        end: (f32, f32),
        stops: &[(f32, D2D1_COLOR_F)],
    ) {
        if let Some(gbrush) = self.cached_linear_gradient_brush(dc, start, end, stops) {
            dc.FillRectangle(
                &D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
                &gbrush,
            );
        } else if let Some((_, col)) = stops.first() {
            if let Ok(fb) = dc.CreateSolidColorBrush(col, None) {
                dc.FillRectangle(
                    &D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
                    &fb,
                );
            }
        }
    }

    unsafe fn cached_linear_gradient_brush(
        &self,
        dc: &ID2D1DeviceContext,
        start: (f32, f32),
        end: (f32, f32),
        stops: &[(f32, D2D1_COLOR_F)],
    ) -> Option<ID2D1LinearGradientBrush> {
        let mut h = DefaultHasher::new();
        stops.len().hash(&mut h);
        for &(pos, c) in stops {
            pos.to_bits().hash(&mut h);
            c.r.to_bits().hash(&mut h);
            c.g.to_bits().hash(&mut h);
            c.b.to_bits().hash(&mut h);
            c.a.to_bits().hash(&mut h);
        }
        let key = h.finish();
        if let Some(b) = self.linear_grad_cache.borrow().get(&key).cloned() {
            b.SetStartPoint(pt(start.0, start.1));
            b.SetEndPoint(pt(end.0, end.1));
            return Some(b);
        }
        let d2d_stops: Vec<D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|&(pos, color)| D2D1_GRADIENT_STOP { position: pos, color })
            .collect();
        let rt: &ID2D1RenderTarget = dc;
        let stop_coll = rt
            .CreateGradientStopCollection(&d2d_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            .ok()?;
        let gprops = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: pt(start.0, start.1),
            endPoint: pt(end.0, end.1),
        };
        let b = dc
            .CreateLinearGradientBrush(&gprops, None, &stop_coll)
            .ok()?;
        let mut cache = self.linear_grad_cache.borrow_mut();
        if cache.len() > 96 {
            cache.clear();
        }
        cache.insert(key, b.clone());
        Some(b)
    }

    pub(crate) unsafe fn draw_spectrum_bitmap(
        &self,
        dc: &ID2D1DeviceContext,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        if self.spectrum_bmp.borrow().is_none() {
            let bw = 192u32;
            let bh = 16u32;
            let mut px = vec![0u8; (bw * bh * 4) as usize];
            for r in 0..bh {
                let fy = (r as f32 + 0.5) / bh as f32;
                for c in 0..bw {
                    let fx = (c as f32 + 0.5) / bw as f32;
                    let rgb = slate_core::spectrum_bar_pick(fx, fy);
                    let idx = ((r * bw + c) * 4) as usize;
                    px[idx] = (rgb & 0xFF) as u8;
                    px[idx + 1] = ((rgb >> 8) & 0xFF) as u8;
                    px[idx + 2] = ((rgb >> 16) & 0xFF) as u8;
                    px[idx + 3] = 255;
                }
            }
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS(0),
                ..Default::default()
            };
            if let Ok(bmp) = dc.CreateBitmap(D2D_SIZE_U { width: bw, height: bh }, Some(px.as_ptr() as *const _), bw * 4, &props) {
                *self.spectrum_bmp.borrow_mut() = Some(bmp);
            }
        }
        if let Some(ref bmp) = *self.spectrum_bmp.borrow() {
            dc.DrawBitmap(
                bmp,
                Some(&D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
        }
    }

    pub(crate) unsafe fn draw_hue_bitmap(
        &self,
        dc: &ID2D1DeviceContext,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        if self.hue_bmp.borrow().is_none() {
            let bw = 2u32;
            let bh = 180u32;
            let mut px = vec![0u8; (bw * bh * 4) as usize];
            for r in 0..bh {
                let hue = ((r as f32 + 0.5) / bh as f32) * 360.0;
                let rgb = slate_core::hsv_to_rgb(hue, 1.0, 1.0);
                for c in 0..bw {
                    let idx = ((r * bw + c) * 4) as usize;
                    px[idx] = (rgb & 0xFF) as u8;
                    px[idx + 1] = ((rgb >> 8) & 0xFF) as u8;
                    px[idx + 2] = ((rgb >> 16) & 0xFF) as u8;
                    px[idx + 3] = 255;
                }
            }
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS(0),
                ..Default::default()
            };
            if let Ok(bmp) = dc.CreateBitmap(D2D_SIZE_U { width: bw, height: bh }, Some(px.as_ptr() as *const _), bw * 4, &props) {
                *self.hue_bmp.borrow_mut() = Some(bmp);
            }
        }
        if let Some(ref bmp) = *self.hue_bmp.borrow() {
            dc.DrawBitmap(
                bmp,
                Some(&D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
        }
    }

    pub(crate) unsafe fn fill_checkerboard_rect(
        &self,
        dc: &ID2D1DeviceContext,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        if self.checker_bmp.borrow().is_none() {
            let cell = 4u32;
            let sz = cell * 2;
            let mut px = vec![0u8; (sz * sz * 4) as usize];
            for r in 0..sz {
                for c in 0..sz {
                    let light = ((r / cell) + (c / cell)) % 2 == 0;
                    let rgb = if light { 0xE2E8F0u32 } else { 0x94A3B8u32 };
                    let idx = ((r * sz + c) * 4) as usize;
                    px[idx] = (rgb & 0xFF) as u8;
                    px[idx + 1] = ((rgb >> 8) & 0xFF) as u8;
                    px[idx + 2] = ((rgb >> 16) & 0xFF) as u8;
                    px[idx + 3] = 255;
                }
            }
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS(0),
                ..Default::default()
            };
            if let Ok(bmp) = dc.CreateBitmap(D2D_SIZE_U { width: sz, height: sz }, Some(px.as_ptr() as *const _), sz * 4, &props) {
                let bprops = D2D1_BITMAP_BRUSH_PROPERTIES1 {
                    extendModeX: D2D1_EXTEND_MODE_WRAP,
                    extendModeY: D2D1_EXTEND_MODE_WRAP,
                    interpolationMode: D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                };
                let base_bmp: &ID2D1Bitmap = &bmp;
                if let Ok(cb) = dc.CreateBitmapBrush(base_bmp, Some(&bprops), None) {
                    *self.checker_bmp.borrow_mut() = Some((bmp, cb));
                }
            }
        }
        if let Some((_, ref cb)) = *self.checker_bmp.borrow() {
            dc.FillRectangle(&D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }, cb);
        }
    }

    pub(crate) unsafe fn cached_pdf_text_fmt(&self, font_px: f32) -> Option<IDWriteTextFormat> {
        let key = (font_px.clamp(8.5, 56.0) * 2.0).round() as u32;
        if let Some(fmt) = self.pdf_text_fmts.borrow().get(&key).cloned() {
            return Some(fmt);
        }
        let fsize = key as f32 * 0.5;
        let fmt = unsafe {
            self.dwrite.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                fsize,
                w!(""),
            )
            .ok()?
        };
        let _ = unsafe { fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP) };
        let _ = unsafe { fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING) };
        let _ = unsafe { fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR) };
        let mut cache = self.pdf_text_fmts.borrow_mut();
        if cache.len() > 64 {
            cache.clear();
        }
        cache.insert(key, fmt.clone());
        Some(fmt)
    }

    pub(crate) unsafe fn measure_text_width(&self, fmt: &IDWriteTextFormat, text: &str) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let w = to_wide_str(text);
        let len = w.len().saturating_sub(1);
        if let Ok(layout) = self.dwrite.CreateTextLayout(&w[..len], fmt, 2000.0, 48.0) {
            let mut tm = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut tm).is_ok() {
                return tm.widthIncludingTrailingWhitespace;
            }
        }
        text.chars().count() as f32 * 6.5
    }

    pub(crate) unsafe fn stroke_rounded(&self, dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, x: f32, y: f32, w: f32, h: f32, r: f32, color: D2D1_COLOR_F, stroke: f32) {
        brush.SetColor(&color);
        dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x + 0.5, top: y + 0.5, right: x + w - 0.5, bottom: y + h - 0.5 }, radiusX: r, radiusY: r }, brush, stroke, None);
    }

    pub(crate) unsafe fn draw_x_icon(&self, dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, cx: f32, cy: f32, r: f32, color: D2D1_COLOR_F, stroke: f32) {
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
        if right <= left { return; }
        let w = to_wide_str(text);
        let prev_align = fmt.GetTextAlignment();
        let prev_palign = fmt.GetParagraphAlignment();
        let _ = fmt.SetTextAlignment(align);
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        brush.SetColor(&color);
        dc.DrawText(&w[..w.len().saturating_sub(1)], fmt, &D2D_RECT_F { left, top, right, bottom }, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        let _ = fmt.SetTextAlignment(prev_align);
        let _ = fmt.SetParagraphAlignment(prev_palign);
    }

    pub(crate) unsafe fn draw_input_caret(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        fmt: &IDWriteTextFormat,
        text: &str,
        left: f32,
        top: f32,
        bottom: f32,
        max_right: f32,
        caret_visible: bool,
        color: D2D1_COLOR_F,
    ) {
        if !caret_visible || max_right <= left + 4.0 {
            return;
        }
        let mut offset_x = 0.0f32;
        if !text.is_empty() {
            let w = to_wide_str(text);
            let len = w.len().saturating_sub(1);
            if let Ok(layout) = self.dwrite.CreateTextLayout(&w[..len], fmt, 4000.0, (bottom - top).max(16.0)) {
                let mut tm = DWRITE_TEXT_METRICS::default();
                if layout.GetMetrics(&mut tm).is_ok() {
                    offset_x = tm.widthIncludingTrailingWhitespace;
                }
            }
        }
        let cx = (left + offset_x).min(max_right - 2.0);
        let ch = ((bottom - top) * 0.56).clamp(12.0, 22.0);
        let cy = top + ((bottom - top) - ch) * 0.5;
        self.fill_rect(dc, brush, cx, cy, 1.6, ch, color);
    }

    pub(crate) unsafe fn draw_page_template(
        &self,
        dc: &ID2D1DeviceContext,
        brush: &ID2D1SolidColorBrush,
        style: &str,
        sx: f32,
        sy: f32,
        sw: f32,
        sh: f32,
        scroll_px: f32,
    ) {
        let theme = self.theme;
        dc.PushAxisAlignedClip(
            &D2D_RECT_F { left: sx + 2.0, top: sy + 4.0, right: sx + sw - 2.0, bottom: sy + sh - 4.0 },
            D2D1_ANTIALIAS_MODE_ALIASED,
        );
        match style {
            "ruled" => {
                let step = 28.0f32;
                let off = scroll_px.rem_euclid(step);
                let mut ry = sy + 40.0 - off;
                while ry < sy + sh - 12.0 {
                    if ry >= sy + 14.0 {
                        self.fill_rect(dc, brush, sx + 22.0, ry, sw - 44.0, 1.0, theme.dot_grid);
                    }
                    ry += step;
                }
            }
            "wide" => {
                self.fill_rect(dc, brush, sx + 56.0, sy + 14.0, 1.2, (sh - 28.0).max(0.0), hex(0xEF4444, 0.25));
                let step = 36.0f32;
                let off = scroll_px.rem_euclid(step);
                let mut ry = sy + 44.0 - off;
                while ry < sy + sh - 12.0 {
                    if ry >= sy + 14.0 {
                        self.fill_rect(dc, brush, sx + 22.0, ry, sw - 44.0, 1.0, theme.dot_grid);
                    }
                    ry += step;
                }
            }
            "grid" => {
                let step = 24.0f32;
                let off = scroll_px.rem_euclid(step);
                let mut ry = sy + 20.0 - off;
                while ry < sy + sh - 8.0 {
                    if ry >= sy + 8.0 {
                        self.fill_rect(dc, brush, sx + 12.0, ry, sw - 24.0, 1.0, theme.dot_grid);
                    }
                    ry += step;
                }
                let mut rx = sx + 24.0;
                while rx < sx + sw - 12.0 {
                    self.fill_rect(dc, brush, rx, sy + 12.0, 1.0, sh - 24.0, theme.dot_grid);
                    rx += step;
                }
            }
            "dots" => {
                brush.SetColor(&theme.dot_grid);
                let step = 24.0f32;
                let off = scroll_px.rem_euclid(step);
                let mut ry = sy + 24.0 - off;
                while ry < sy + sh - 10.0 {
                    if ry >= sy + 10.0 {
                        let mut rx = sx + 24.0;
                        while rx < sx + sw - 12.0 {
                            dc.FillRectangle(&D2D_RECT_F { left: rx, top: ry, right: rx + 1.8, bottom: ry + 1.8 }, brush);
                            rx += step;
                        }
                    }
                    ry += step;
                }
            }
            "cornell" => {
                self.fill_rect(dc, brush, sx + 20.0, sy + 72.0, sw - 40.0, 1.5, theme.border);
                self.fill_rect(dc, brush, sx + 132.0, sy + 72.0, 1.5, (sh - 160.0).max(20.0), theme.border);
                let step = 28.0f32;
                let off = scroll_px.rem_euclid(step);
                let mut ry = sy + 100.0 - off;
                while ry < sy + sh - 92.0 {
                    if ry >= sy + 76.0 {
                        self.fill_rect(dc, brush, sx + 22.0, ry, sw - 44.0, 1.0, theme.dot_grid);
                    }
                    ry += step;
                }
                if sh > 140.0 {
                    self.fill_rect(dc, brush, sx + 20.0, sy + sh - 84.0, sw - 40.0, 1.5, theme.border);
                }
            }
            "todo" => {
                let step = 30.0f32;
                let off = scroll_px.rem_euclid(step);
                let mut ry = sy + 42.0 - off;
                while ry < sy + sh - 12.0 {
                    if ry >= sy + 20.0 {
                        self.stroke_rounded(dc, brush, sx + 24.0, ry - 15.0, 11.0, 11.0, 2.5, theme.dot_grid, 1.0);
                        self.fill_rect(dc, brush, sx + 42.0, ry, sw - 64.0, 1.0, theme.dot_grid);
                    }
                    ry += step;
                }
            }
            "music" => {
                let step = 42.0f32;
                let off = scroll_px.rem_euclid(step);
                let mut staff_y = sy + 38.0 - off;
                while staff_y + 24.0 < sy + sh - 14.0 {
                    if staff_y >= sy + 12.0 {
                        for line in 0..5 {
                            self.fill_rect(dc, brush, sx + 22.0, staff_y + line as f32 * 5.0, sw - 44.0, 1.0, theme.dot_grid);
                        }
                    }
                    staff_y += step;
                }
            }
            _ => {}
        }
        dc.PopAxisAlignedClip();
    }
}

fn format_nested_number(num: usize, level: usize) -> String {
    match level % 3 {
        1 => {
            let idx = (num.saturating_sub(1)) % 26;
            format!("{}.", (b'a' + idx as u8) as char)
        }
        2 => {
            let rom = match num {
                1 => "i",
                2 => "ii",
                3 => "iii",
                4 => "iv",
                5 => "v",
                6 => "vi",
                7 => "vii",
                8 => "viii",
                9 => "ix",
                10 => "x",
                _ => return format!("{num}."),
            };
            format!("{rom}.")
        }
        _ => format!("{num}."),
    }
}

unsafe fn bind_swapchain_target(dc: &ID2D1DeviceContext, swap_chain: &IDXGISwapChain1, dpi: f32) -> windows::core::Result<ID2D1Bitmap1> {
    unsafe {
        let surf: IDXGISurface = swap_chain.GetBuffer(0)?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: dpi,
            dpiY: dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let bmp = dc.CreateBitmapFromDxgiSurface(&surf, Some(&props))?;
        dc.SetTarget(&bmp);
        dc.SetDpi(dpi, dpi);
        Ok(bmp)
    }
}

fn create_ui_fmt(dwrite: &IDWriteFactory, family: &[u16], size: f32, weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT) -> Option<IDWriteTextFormat> {
    unsafe {
        let f = dwrite.CreateTextFormat(PCWSTR(family.as_ptr()), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us")).ok()?;
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, None);
        Some(f)
    }
}

fn measure_layout_height(layout: &IDWriteTextLayout, min_h: f32) -> f32 {
    let mut tm = DWRITE_TEXT_METRICS::default();
    if unsafe { layout.GetMetrics(&mut tm) }.is_ok() {
        tm.height.max(min_h).ceil()
    } else {
        min_h
    }
}

fn pick_installed_font(dwrite: &IDWriteFactory, candidates: &[&str]) -> String {
    unsafe {
        let mut col: Option<IDWriteFontCollection> = None;
        if dwrite.GetSystemFontCollection(&mut col, false).is_ok() {
            if let Some(col) = col {
                for &name in candidates {
                    let w = to_wide_str(name);
                    let mut idx = 0u32;
                    let mut exists = windows::core::BOOL(0);
                    if col.FindFamilyName(PCWSTR(w.as_ptr()), &mut idx, &mut exists).is_ok() && exists.as_bool() {
                        return name.to_owned();
                    }
                }
            }
        }
    }
    candidates.last().copied().unwrap_or("Segoe UI").to_owned()
}

pub fn to_wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor_state::VaultUiState;
    use crate::storage_dir::AppPaths;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassExW, WNDCLASSEXW,
        WS_OVERLAPPEDWINDOW,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;

    unsafe extern "system" fn test_wnd_proc(
        h: HWND,
        m: u32,
        w: windows::Win32::Foundation::WPARAM,
        l: windows::Win32::Foundation::LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        unsafe { DefWindowProcW(h, m, w, l) }
    }

    #[test]
    fn rich_typing_stays_visible_near_top() {
        let hinst = unsafe { GetModuleHandleW(None) }.unwrap();
        let cls = w!("SlateDiagTest");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(test_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: cls,
            ..Default::default()
        };
        unsafe { RegisterClassExW(&wc); }
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                cls,
                w!("diag"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                1233,
                731,
                None,
                None,
                Some(hinst.into()),
                None,
            )
        }
        .unwrap();
        let mut painter = ScreenPainter::new(hwnd, 120.0, 1536, 864, ThemeKind::Midnight, 24.0).unwrap();
        let tab = TabDoc::new_empty(AppPaths::new_untitled_id(99), "Untitled".to_owned());
        let ui = UiSnapshot {
            width: 1228.8,
            height: 691.2,
            has_mica: true,
            focused: true,
            caret_visible: true,
            ime_composition: String::new(),
            word_wrap: true,
            line_numbers: true,
            markdown_tint: true,
            clean_markdown: true,
            page_style: "blank".to_owned(),
            sheet_tint: "default".to_owned(),
            line_spacing: 1.0,
            reading_mode: false,
            font_size: 24.0,
            active_tab: 0,
            vertical_tabs: false,
            vtabs_pinned: false,
            vtabs_hover: false,
            vtabs_scroll: 0.0,
            recently_closed: Vec::new(),
            split_mode: SplitMode::None,
            split_tab: None,
            split_ratio: 0.5,
            focused_pane: 0,
            tab_scroll_idx: 0,
            hover_tab: None,
            hover_tab_close: None,
            hover_new_tab: false,
            hover_tab_nav: None,
            hover_caption: None,
            hover_scroll: false,
            dragging_scroll: false,
            hover_status: None,
            overlay: OverlayKind::None,
            popover: PopoverKind::None,
            hover_region: HitRegion::None,
            table_pick: (3, 3),
            hover_tooltip: None,
            editing_caption_line: None,
            overlay_input: String::new(),
            palette_selected: 0,
            find: Default::default(),
            toast: None,
            vault: VaultUiState { open: true, ..Default::default() },
            popup: Default::default(),
            selected_media_line: None,
            image_resize: None,
            lightbox_line: None,
            lightbox_crop_mode: false,
            lightbox_crop: [0.08, 0.08, 0.92, 0.92],
            move_folder_scroll: 0,
            context_menu: Default::default(),
            pending_bold: false,
            pending_italic: false,
            pending_underline: false,
            pending_strike: false,
            pending_highlight: false,
            pending_text_color: None,
            format_painter: None,
            backlinks: Vec::new(),
            history_entries: Vec::new(),
            focus_mode: false,
            selecting: false,
            hover_sel_btn: None,
        };
        let root = std::env::temp_dir();
        let mut tabs = vec![tab];
        // Frame 0 draws blank placeholder (mutated md_prose_fmt in the bug).
        painter.render(1536, 864, &mut tabs, &ui, &root, None);
        for ch in "Hello".chars() {
            let mut b = [0u8; 4];
            let s = ch.encode_utf8(&mut b);
            let cur = tabs[0].cursor;
            tabs[0].engine.insert(cur, s);
            tabs[0].cursor += s.len();
            tabs[0].anchor = tabs[0].cursor;
            tabs[0].revision += 1;
            let _ = painter.caret_pos_in_rich_doc(&tabs[0], tabs[0].cursor, &ui, &root);
            painter.render(1536, 864, &mut tabs, &ui, &root, None);
        }
        // Render one extra frame so both flip buffers hold the latest Hello frame.
        painter.render(1536, 864, &mut tabs, &ui, &root, None);

        let doc = painter.rich_doc.as_ref().unwrap();
        let m = painter.last_metrics;
        let (_cx, cy, _ch) = painter.caret_doc_coords(&tabs[0], doc, &m.primary, 5, painter.line_height());
        assert!(cy < 80.0, "caret drifted vertically (cy={cy})");

        // Verify Space advances caret cleanly on both trailing text AND empty/whitespace lines,
        // and Alignment shifts Center / Right caret coordinates accurately.
        let (cx_before_sp, _, _) = painter.caret_pos_in_rich_doc(&tabs[0], 5, &ui, &root);
        for _ in 0..3 {
            let cur = tabs[0].cursor;
            tabs[0].engine.insert(cur, " ");
            tabs[0].cursor += 1;
            tabs[0].anchor = tabs[0].cursor;
            tabs[0].revision += 1;
        }
        let (cx_after_sp, _, _) = painter.caret_pos_in_rich_doc(&tabs[0], tabs[0].cursor, &ui, &root);
        assert!(
            cx_after_sp > cx_before_sp + 6.0,
            "trailing spaces must advance caret (before={cx_before_sp}, after={cx_after_sp})"
        );

        let cur = tabs[0].cursor;
        tabs[0].engine.insert(cur, "\n   ");
        tabs[0].cursor = tabs[0].engine.len_bytes();
        tabs[0].revision += 1;
        let (cx_ws_line, _, _) = painter.caret_pos_in_rich_doc(&tabs[0], tabs[0].cursor, &ui, &root);
        assert!(
            cx_ws_line > m.primary.text_x + 4.0,
            "spaces on blank line must advance caret (cx_ws_line={cx_ws_line}, text_x={})",
            m.primary.text_x
        );

        let cur = tabs[0].cursor;
        tabs[0].engine.insert(cur, "\nCentered <!-- align:center -->");
        tabs[0].revision += 1;
        let center_caret_pos = tabs[0].engine.len_bytes() - " <!-- align:center -->".len();
        let (cx_center, _, _) = painter.caret_pos_in_rich_doc(&tabs[0], center_caret_pos, &ui, &root);
        assert!(
            cx_center > m.primary.text_x + m.primary.text_area_w * 0.35,
            "centered paragraph caret should sit near center (cx_center={cx_center})"
        );

        let mut text_lit = 0usize;
        if let Some(ref gpu) = painter.gpu {
            if let Some(ref tbmp) = gpu.target_bmp {
                let cpu_props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 120.0,
                    dpiY: 120.0,
                    bitmapOptions: windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS_CPU_READ
                        | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    ..Default::default()
                };
                if let Ok(cpu) = unsafe {
                    gpu.dc.CreateBitmap(D2D_SIZE_U { width: 1536, height: 864 }, None, 0, &cpu_props)
                } {
                    if unsafe { cpu.CopyFromBitmap(None, tbmp, None) }.is_ok() {
                        if let Ok(mapped) = unsafe { cpu.Map(windows::Win32::Graphics::Direct2D::D2D1_MAP_OPTIONS_READ) } {
                            let y0 = ((m.primary.y + 18.0) * 1.25) as usize;
                            let y1 = ((m.primary.y + 68.0) * 1.25) as usize;
                            let x0 = ((m.primary.text_x - 2.0) * 1.25) as usize;
                            let x1 = ((m.primary.text_x + 100.0) * 1.25) as usize;
                            for py in y0..y1 {
                                let row = unsafe {
                                    std::slice::from_raw_parts(
                                        mapped.bits.add(py * mapped.pitch as usize),
                                        1536 * 4,
                                    )
                                };
                                for px in x0..x1 {
                                    if row[px * 4 + 2] > 90 || row[px * 4 + 1] > 90 || row[px * 4] > 90 {
                                        text_lit += 1;
                                    }
                                }
                            }
                            let _ = unsafe { cpu.Unmap() };
                        }
                    }
                }
            }
        }
        unsafe { let _ = DestroyWindow(hwnd); }
        assert!(text_lit > 60, "expected visible glyphs & caret pixels near line 0, got {text_lit}");
    }
}
