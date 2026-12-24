use slate_core::{theme_tokens, Rgba, ThemeId};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

pub type ThemeKind = ThemeId;

#[inline]
pub const fn hex(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let c = Rgba::hex(rgb, a);
    to_d2d(c)
}

#[inline]
const fn to_d2d(c: Rgba) -> D2D1_COLOR_F {
    let (r, g, b, a) = c.to_f32_rgba();
    D2D1_COLOR_F { r, g, b, a }
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub kind: ThemeKind,
    pub chrome_bg: D2D1_COLOR_F,
    pub chrome_bg_opaque: D2D1_COLOR_F,
    pub rail_bg: D2D1_COLOR_F,
    pub drawer_bg: D2D1_COLOR_F,
    pub canvas_bg: D2D1_COLOR_F,
    pub sheet_bg: D2D1_COLOR_F,
    pub surface_bg: D2D1_COLOR_F,
    pub surface_hover: D2D1_COLOR_F,
    pub shadow: D2D1_COLOR_F,
    pub tab_active_bg: D2D1_COLOR_F,
    pub tab_hover_bg: D2D1_COLOR_F,
    pub border: D2D1_COLOR_F,
    pub border_subtle: D2D1_COLOR_F,
    pub status_bg: D2D1_COLOR_F,
    pub current_line_bg: D2D1_COLOR_F,
    pub gutter_text: D2D1_COLOR_F,
    pub gutter_active: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
    pub text_secondary: D2D1_COLOR_F,
    pub text_muted: D2D1_COLOR_F,
    pub accent: D2D1_COLOR_F,
    pub accent_soft: D2D1_COLOR_F,
    pub selection: D2D1_COLOR_F,
    pub find_match: D2D1_COLOR_F,
    pub find_active: D2D1_COLOR_F,
    pub caret: D2D1_COLOR_F,
    pub scroll_thumb: D2D1_COLOR_F,
    pub scroll_thumb_hover: D2D1_COLOR_F,
    pub overlay_bg: D2D1_COLOR_F,
    pub overlay_border: D2D1_COLOR_F,
    pub overlay_hover: D2D1_COLOR_F,
    pub input_bg: D2D1_COLOR_F,
    pub close_hover_bg: D2D1_COLOR_F,
    pub warn: D2D1_COLOR_F,
    pub danger: D2D1_COLOR_F,
    pub success: D2D1_COLOR_F,
    pub md_heading: D2D1_COLOR_F,
    pub md_marker: D2D1_COLOR_F,
    pub md_code: D2D1_COLOR_F,
    pub md_code_bg: D2D1_COLOR_F,
    pub md_quote: D2D1_COLOR_F,
    pub md_quote_bg: D2D1_COLOR_F,
    pub md_link: D2D1_COLOR_F,
    pub md_fence: D2D1_COLOR_F,
    pub md_highlight_bg: D2D1_COLOR_F,
    pub table_header_bg: D2D1_COLOR_F,
    pub dot_grid: D2D1_COLOR_F,
}

/// Maps shared `slate_core::theme_tokens` directly into Direct2D colors so Windows
/// and Android stay 100% visually synchronized from a single source of truth.
pub fn get_theme(kind: ThemeKind) -> Theme {
    let t = theme_tokens(kind);
    Theme {
        kind: t.id,
        chrome_bg: to_d2d(t.chrome_bg),
        chrome_bg_opaque: to_d2d(t.chrome_bg_opaque),
        rail_bg: to_d2d(t.rail_bg),
        drawer_bg: to_d2d(t.drawer_bg),
        canvas_bg: to_d2d(t.canvas_bg),
        sheet_bg: to_d2d(t.sheet_bg),
        surface_bg: to_d2d(t.surface_bg),
        surface_hover: to_d2d(t.surface_hover),
        shadow: to_d2d(t.shadow),
        tab_active_bg: to_d2d(t.tab_active_bg),
        tab_hover_bg: to_d2d(t.tab_hover_bg),
        border: to_d2d(t.border),
        border_subtle: to_d2d(t.border_subtle),
        status_bg: to_d2d(t.status_bg),
        current_line_bg: to_d2d(t.current_line_bg),
        gutter_text: to_d2d(t.gutter_text),
        gutter_active: to_d2d(t.gutter_active),
        text: to_d2d(t.text),
        text_secondary: to_d2d(t.text_secondary),
        text_muted: to_d2d(t.text_muted),
        accent: to_d2d(t.accent),
        accent_soft: to_d2d(t.accent_soft),
        selection: to_d2d(t.selection),
        find_match: to_d2d(t.find_match),
        find_active: to_d2d(t.find_active),
        caret: to_d2d(t.caret),
        scroll_thumb: to_d2d(t.scroll_thumb),
        scroll_thumb_hover: to_d2d(t.scroll_thumb_hover),
        overlay_bg: to_d2d(t.overlay_bg),
        overlay_border: to_d2d(t.overlay_border),
        overlay_hover: to_d2d(t.overlay_hover),
        input_bg: to_d2d(t.input_bg),
        close_hover_bg: to_d2d(t.close_hover_bg),
        warn: to_d2d(t.warn),
        danger: to_d2d(t.danger),
        success: to_d2d(t.success),
        md_heading: to_d2d(t.md_heading),
        md_marker: to_d2d(t.md_marker),
        md_code: to_d2d(t.md_code),
        md_code_bg: to_d2d(t.md_code_bg),
        md_quote: to_d2d(t.md_quote),
        md_quote_bg: to_d2d(t.md_quote_bg),
        md_link: to_d2d(t.md_link),
        md_fence: to_d2d(t.md_fence),
        md_highlight_bg: to_d2d(t.md_highlight_bg),
        table_header_bg: to_d2d(t.table_header_bg),
        dot_grid: to_d2d(t.dot_grid),
    }
}
