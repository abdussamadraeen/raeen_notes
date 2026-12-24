use crate::json_mini::Json;

/// Platform-independent RGBA color (0..=255 per channel).
/// Single source of truth consumed by both Windows (`Direct2D`) and Android (`Canvas`/`Color`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    #[inline]
    pub const fn hex(rgb: u32, alpha: f32) -> Self {
        let a_i = (alpha * 255.0 + 0.5) as i32;
        let a_clamped = if a_i < 0 { 0 } else if a_i > 255 { 255 } else { a_i };
        Self {
            r: ((rgb >> 16) & 0xFF) as u8,
            g: ((rgb >> 8) & 0xFF) as u8,
            b: (rgb & 0xFF) as u8,
            a: a_clamped as u8,
        }
    }

    #[inline]
    pub const fn to_argb_u32(self) -> u32 {
        ((self.a as u32) << 24)
            | ((self.r as u32) << 16)
            | ((self.g as u32) << 8)
            | (self.b as u32)
    }

    #[inline]
    pub const fn to_f32_rgba(self) -> (f32, f32, f32, f32) {
        (
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeId {
    Graphite,
    #[default]
    Paper,
    Oled,
    Sepia,
}

impl ThemeId {
    pub const ALL: &'static [ThemeId] = &[
        ThemeId::Paper,
        ThemeId::Sepia,
        ThemeId::Graphite,
        ThemeId::Oled,
    ];

    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "paper" | "light" => Self::Paper,
            "oled" | "black" => Self::Oled,
            "sepia" | "warm" => Self::Sepia,
            _ => Self::Graphite,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Graphite => "graphite",
            Self::Paper => "paper",
            Self::Oled => "oled",
            Self::Sepia => "sepia",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Graphite => "Graphite",
            Self::Paper => "Paper",
            Self::Oled => "OLED",
            Self::Sepia => "Sepia",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Graphite => Self::Paper,
            Self::Paper => Self::Sepia,
            Self::Sepia => Self::Oled,
            Self::Oled => Self::Graphite,
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(self, Self::Graphite | Self::Oled)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ThemeTokens {
    pub id: ThemeId,
    pub chrome_bg: Rgba,
    pub chrome_bg_opaque: Rgba,
    pub rail_bg: Rgba,
    pub drawer_bg: Rgba,
    pub canvas_bg: Rgba,
    pub sheet_bg: Rgba,
    pub surface_bg: Rgba,
    pub surface_hover: Rgba,
    pub shadow: Rgba,
    pub tab_active_bg: Rgba,
    pub tab_hover_bg: Rgba,
    pub border: Rgba,
    pub border_subtle: Rgba,
    pub status_bg: Rgba,
    pub current_line_bg: Rgba,
    pub gutter_text: Rgba,
    pub gutter_active: Rgba,
    pub text: Rgba,
    pub text_secondary: Rgba,
    pub text_muted: Rgba,
    pub accent: Rgba,
    pub accent_soft: Rgba,
    pub selection: Rgba,
    pub find_match: Rgba,
    pub find_active: Rgba,
    pub caret: Rgba,
    pub scroll_thumb: Rgba,
    pub scroll_thumb_hover: Rgba,
    pub overlay_bg: Rgba,
    pub overlay_border: Rgba,
    pub overlay_hover: Rgba,
    pub input_bg: Rgba,
    pub close_hover_bg: Rgba,
    pub warn: Rgba,
    pub danger: Rgba,
    pub success: Rgba,
    pub md_heading: Rgba,
    pub md_marker: Rgba,
    pub md_code: Rgba,
    pub md_code_bg: Rgba,
    pub md_quote: Rgba,
    pub md_quote_bg: Rgba,
    pub md_link: Rgba,
    pub md_fence: Rgba,
    pub md_highlight_bg: Rgba,
    pub table_header_bg: Rgba,
    pub dot_grid: Rgba,
}

pub const fn theme_tokens(id: ThemeId) -> ThemeTokens {
    match id {
        ThemeId::Graphite => ThemeTokens {
            id,
            chrome_bg: Rgba::hex(0x0C0F14, 0.88),
            chrome_bg_opaque: Rgba::hex(0x0C0F14, 1.0),
            rail_bg: Rgba::hex(0x0A0C11, 1.0),
            drawer_bg: Rgba::hex(0x0F1219, 1.0),
            canvas_bg: Rgba::hex(0x11151E, 1.0),
            sheet_bg: Rgba::hex(0x171B25, 1.0),
            surface_bg: Rgba::hex(0x1A1F2B, 0.94),
            surface_hover: Rgba::hex(0x212736, 0.98),
            shadow: Rgba::hex(0x000000, 0.42),
            tab_active_bg: Rgba::hex(0x131720, 1.0),
            tab_hover_bg: Rgba::hex(0x1B202C, 0.90),
            border: Rgba::hex(0x262C3A, 1.0),
            border_subtle: Rgba::hex(0xFFFFFF, 0.06),
            status_bg: Rgba::hex(0x0D1016, 1.0),
            current_line_bg: Rgba::hex(0x1B202C, 0.80),
            gutter_text: Rgba::hex(0x4D5566, 1.0),
            gutter_active: Rgba::hex(0xB4BCCB, 1.0),
            text: Rgba::hex(0xEDF0F7, 1.0),
            text_secondary: Rgba::hex(0x9BA5B8, 1.0),
            text_muted: Rgba::hex(0x636D82, 1.0),
            accent: Rgba::hex(0x5B9DFF, 1.0),
            accent_soft: Rgba::hex(0x5B9DFF, 0.14),
            selection: Rgba::hex(0x264B7A, 0.72),
            find_match: Rgba::hex(0x634E18, 0.75),
            find_active: Rgba::hex(0xA67F1E, 0.90),
            caret: Rgba::hex(0x7AB2FF, 1.0),
            scroll_thumb: Rgba::hex(0x8893A8, 0.24),
            scroll_thumb_hover: Rgba::hex(0xA5B0C6, 0.52),
            overlay_bg: Rgba::hex(0x181C26, 0.98),
            overlay_border: Rgba::hex(0x2F3647, 1.0),
            overlay_hover: Rgba::hex(0x232938, 1.0),
            input_bg: Rgba::hex(0x0E1117, 1.0),
            close_hover_bg: Rgba::hex(0xD4382C, 0.95),
            warn: Rgba::hex(0xF0B45A, 1.0),
            danger: Rgba::hex(0xF87171, 1.0),
            success: Rgba::hex(0x34D399, 1.0),
            md_heading: Rgba::hex(0xF5F7FC, 1.0),
            md_marker: Rgba::hex(0x535C70, 1.0),
            md_code: Rgba::hex(0x8AD9B3, 1.0),
            md_code_bg: Rgba::hex(0xFFFFFF, 0.065),
            md_quote: Rgba::hex(0x9FAAC0, 1.0),
            md_quote_bg: Rgba::hex(0xFFFFFF, 0.03),
            md_link: Rgba::hex(0x76AEFF, 1.0),
            md_fence: Rgba::hex(0x586175, 1.0),
            md_highlight_bg: Rgba::hex(0xEAB308, 0.24),
            table_header_bg: Rgba::hex(0xFFFFFF, 0.055),
            dot_grid: Rgba::hex(0xFFFFFF, 0.055),
        },
        ThemeId::Paper => ThemeTokens {
            id,
            chrome_bg: Rgba::hex(0xEBEAE5, 0.90),
            chrome_bg_opaque: Rgba::hex(0xEBEAE5, 1.0),
            rail_bg: Rgba::hex(0xEAE8E2, 1.0),
            drawer_bg: Rgba::hex(0xF3F1EC, 1.0),
            canvas_bg: Rgba::hex(0xF5F4EF, 1.0),
            sheet_bg: Rgba::hex(0xFFFFFF, 1.0),
            surface_bg: Rgba::hex(0xFFFFFF, 0.98),
            surface_hover: Rgba::hex(0xF5F3EE, 1.0),
            shadow: Rgba::hex(0x181C24, 0.11),
            tab_active_bg: Rgba::hex(0xFAF8F4, 1.0),
            tab_hover_bg: Rgba::hex(0xE1DFD8, 0.90),
            border: Rgba::hex(0xDDDAD2, 1.0),
            border_subtle: Rgba::hex(0x181C24, 0.065),
            status_bg: Rgba::hex(0xF1EFEA, 1.0),
            current_line_bg: Rgba::hex(0xF2EFE8, 0.85),
            gutter_text: Rgba::hex(0xA1A6B0, 1.0),
            gutter_active: Rgba::hex(0x3F4552, 1.0),
            text: Rgba::hex(0x1C1F26, 1.0),
            text_secondary: Rgba::hex(0x525866, 1.0),
            text_muted: Rgba::hex(0x818896, 1.0),
            accent: Rgba::hex(0x2B63E5, 1.0),
            accent_soft: Rgba::hex(0x2B63E5, 0.10),
            selection: Rgba::hex(0xC9DFFF, 0.90),
            find_match: Rgba::hex(0xFCE694, 0.88),
            find_active: Rgba::hex(0xF4BA40, 0.95),
            caret: Rgba::hex(0x2B63E5, 1.0),
            scroll_thumb: Rgba::hex(0x646B78, 0.22),
            scroll_thumb_hover: Rgba::hex(0x646B78, 0.45),
            overlay_bg: Rgba::hex(0xFFFFFF, 0.99),
            overlay_border: Rgba::hex(0xD2D5DD, 1.0),
            overlay_hover: Rgba::hex(0xF2F4F8, 1.0),
            input_bg: Rgba::hex(0xF4F3EF, 1.0),
            close_hover_bg: Rgba::hex(0xD4382C, 0.95),
            warn: Rgba::hex(0xC26B09, 1.0),
            danger: Rgba::hex(0xDC2626, 1.0),
            success: Rgba::hex(0x059669, 1.0),
            md_heading: Rgba::hex(0x10131A, 1.0),
            md_marker: Rgba::hex(0xA8AEBA, 1.0),
            md_code: Rgba::hex(0x166547, 1.0),
            md_code_bg: Rgba::hex(0x181C24, 0.055),
            md_quote: Rgba::hex(0x525B6B, 1.0),
            md_quote_bg: Rgba::hex(0x181C24, 0.028),
            md_link: Rgba::hex(0x2456CE, 1.0),
            md_fence: Rgba::hex(0x8C93A0, 1.0),
            md_highlight_bg: Rgba::hex(0xFEF08A, 0.85),
            table_header_bg: Rgba::hex(0xF4F3EE, 1.0),
            dot_grid: Rgba::hex(0x181C24, 0.06),
        },
        ThemeId::Sepia => ThemeTokens {
            id,
            chrome_bg: Rgba::hex(0xEADFCB, 0.92),
            chrome_bg_opaque: Rgba::hex(0xEADFCB, 1.0),
            rail_bg: Rgba::hex(0xE6DAC4, 1.0),
            drawer_bg: Rgba::hex(0xF1E8D7, 1.0),
            canvas_bg: Rgba::hex(0xF5ECD9, 1.0),
            sheet_bg: Rgba::hex(0xFFFBF2, 1.0),
            surface_bg: Rgba::hex(0xFFFDF8, 0.96),
            surface_hover: Rgba::hex(0xF5ECDC, 1.0),
            shadow: Rgba::hex(0x3D2A14, 0.12),
            tab_active_bg: Rgba::hex(0xFAF3E6, 1.0),
            tab_hover_bg: Rgba::hex(0xE0D4BE, 0.90),
            border: Rgba::hex(0xD8CCB6, 1.0),
            border_subtle: Rgba::hex(0x4B3621, 0.08),
            status_bg: Rgba::hex(0xEFE6D4, 1.0),
            current_line_bg: Rgba::hex(0xF2E8D5, 0.85),
            gutter_text: Rgba::hex(0xA4937D, 1.0),
            gutter_active: Rgba::hex(0x523E2B, 1.0),
            text: Rgba::hex(0x35291E, 1.0),
            text_secondary: Rgba::hex(0x6A5847, 1.0),
            text_muted: Rgba::hex(0x94826E, 1.0),
            accent: Rgba::hex(0xB95826, 1.0),
            accent_soft: Rgba::hex(0xB95826, 0.12),
            selection: Rgba::hex(0xE8D2B0, 0.90),
            find_match: Rgba::hex(0xF5D98E, 0.88),
            find_active: Rgba::hex(0xE5A73B, 0.92),
            caret: Rgba::hex(0xB95826, 1.0),
            scroll_thumb: Rgba::hex(0x7A654D, 0.24),
            scroll_thumb_hover: Rgba::hex(0x7A654D, 0.48),
            overlay_bg: Rgba::hex(0xFFFDF8, 0.99),
            overlay_border: Rgba::hex(0xD2C4AB, 1.0),
            overlay_hover: Rgba::hex(0xF2E8D6, 1.0),
            input_bg: Rgba::hex(0xF2E9D9, 1.0),
            close_hover_bg: Rgba::hex(0xC9382B, 0.95),
            warn: Rgba::hex(0xB4620A, 1.0),
            danger: Rgba::hex(0xB91C1C, 1.0),
            success: Rgba::hex(0x1E7C56, 1.0),
            md_heading: Rgba::hex(0x261B12, 1.0),
            md_marker: Rgba::hex(0xAA9984, 1.0),
            md_code: Rgba::hex(0x216A4C, 1.0),
            md_code_bg: Rgba::hex(0x4B3621, 0.065),
            md_quote: Rgba::hex(0x6D5A47, 1.0),
            md_quote_bg: Rgba::hex(0x4B3621, 0.035),
            md_link: Rgba::hex(0xA64B1C, 1.0),
            md_fence: Rgba::hex(0x9A8974, 1.0),
            md_highlight_bg: Rgba::hex(0xFDE68A, 0.78),
            table_header_bg: Rgba::hex(0xF1E8D7, 1.0),
            dot_grid: Rgba::hex(0x4B3621, 0.07),
        },
        ThemeId::Oled => ThemeTokens {
            id,
            chrome_bg: Rgba::hex(0x040507, 0.95),
            chrome_bg_opaque: Rgba::hex(0x040507, 1.0),
            rail_bg: Rgba::hex(0x000000, 1.0),
            drawer_bg: Rgba::hex(0x05070A, 1.0),
            canvas_bg: Rgba::hex(0x000000, 1.0),
            sheet_bg: Rgba::hex(0x080A0E, 1.0),
            surface_bg: Rgba::hex(0x0E1117, 0.96),
            surface_hover: Rgba::hex(0x161A23, 0.98),
            shadow: Rgba::hex(0x000000, 0.65),
            tab_active_bg: Rgba::hex(0x000000, 1.0),
            tab_hover_bg: Rgba::hex(0x12151C, 0.95),
            border: Rgba::hex(0x1B1F28, 1.0),
            border_subtle: Rgba::hex(0xFFFFFF, 0.055),
            status_bg: Rgba::hex(0x030406, 1.0),
            current_line_bg: Rgba::hex(0x0C0F14, 1.0),
            gutter_text: Rgba::hex(0x404754, 1.0),
            gutter_active: Rgba::hex(0xA4AEBF, 1.0),
            text: Rgba::hex(0xDCE0EA, 1.0),
            text_secondary: Rgba::hex(0x8E97A8, 1.0),
            text_muted: Rgba::hex(0x5A6272, 1.0),
            accent: Rgba::hex(0x64A4FF, 1.0),
            accent_soft: Rgba::hex(0x64A4FF, 0.16),
            selection: Rgba::hex(0x1E426B, 0.80),
            find_match: Rgba::hex(0x4B3D12, 0.82),
            find_active: Rgba::hex(0x937016, 0.92),
            caret: Rgba::hex(0x7CB3FF, 1.0),
            scroll_thumb: Rgba::hex(0x6E788A, 0.28),
            scroll_thumb_hover: Rgba::hex(0x959FB2, 0.56),
            overlay_bg: Rgba::hex(0x0D1016, 0.99),
            overlay_border: Rgba::hex(0x262C3A, 1.0),
            overlay_hover: Rgba::hex(0x181D27, 1.0),
            input_bg: Rgba::hex(0x05070A, 1.0),
            close_hover_bg: Rgba::hex(0xD4382C, 0.95),
            warn: Rgba::hex(0xE8B25E, 1.0),
            danger: Rgba::hex(0xF87171, 1.0),
            success: Rgba::hex(0x34D399, 1.0),
            md_heading: Rgba::hex(0xF0F3F9, 1.0),
            md_marker: Rgba::hex(0x4B5363, 1.0),
            md_code: Rgba::hex(0x7ED1A6, 1.0),
            md_code_bg: Rgba::hex(0xFFFFFF, 0.06),
            md_quote: Rgba::hex(0x8891A3, 1.0),
            md_quote_bg: Rgba::hex(0xFFFFFF, 0.025),
            md_link: Rgba::hex(0x72ACFF, 1.0),
            md_fence: Rgba::hex(0x525B6B, 1.0),
            md_highlight_bg: Rgba::hex(0xEAB308, 0.28),
            table_header_bg: Rgba::hex(0xFFFFFF, 0.055),
            dot_grid: Rgba::hex(0xFFFFFF, 0.05),
        },
    }
}

impl ThemeTokens {
    pub fn to_json(self) -> String {
        let mut o = Json::obj();
        let put = |m: &mut std::collections::BTreeMap<String, Json>, k: &str, c: Rgba| {
            m.insert(k.to_owned(), Json::Int(c.to_argb_u32() as i64));
        };
        o.insert("id".to_owned(), Json::Str(self.id.name().to_owned()));
        o.insert("label".to_owned(), Json::Str(self.id.label().to_owned()));
        o.insert("isDark".to_owned(), Json::Bool(self.id.is_dark()));
        put(&mut o, "chromeBg", self.chrome_bg);
        put(&mut o, "chromeBgOpaque", self.chrome_bg_opaque);
        put(&mut o, "railBg", self.rail_bg);
        put(&mut o, "drawerBg", self.drawer_bg);
        put(&mut o, "canvasBg", self.canvas_bg);
        put(&mut o, "sheetBg", self.sheet_bg);
        put(&mut o, "surfaceBg", self.surface_bg);
        put(&mut o, "surfaceHover", self.surface_hover);
        put(&mut o, "shadow", self.shadow);
        put(&mut o, "tabActiveBg", self.tab_active_bg);
        put(&mut o, "tabHoverBg", self.tab_hover_bg);
        put(&mut o, "border", self.border);
        put(&mut o, "borderSubtle", self.border_subtle);
        put(&mut o, "statusBg", self.status_bg);
        put(&mut o, "currentLineBg", self.current_line_bg);
        put(&mut o, "gutterText", self.gutter_text);
        put(&mut o, "gutterActive", self.gutter_active);
        put(&mut o, "text", self.text);
        put(&mut o, "textSecondary", self.text_secondary);
        put(&mut o, "textMuted", self.text_muted);
        put(&mut o, "accent", self.accent);
        put(&mut o, "accentSoft", self.accent_soft);
        put(&mut o, "selection", self.selection);
        put(&mut o, "findMatch", self.find_match);
        put(&mut o, "findActive", self.find_active);
        put(&mut o, "caret", self.caret);
        put(&mut o, "scrollThumb", self.scroll_thumb);
        put(&mut o, "scrollThumbHover", self.scroll_thumb_hover);
        put(&mut o, "overlayBg", self.overlay_bg);
        put(&mut o, "overlayBorder", self.overlay_border);
        put(&mut o, "overlayHover", self.overlay_hover);
        put(&mut o, "inputBg", self.input_bg);
        put(&mut o, "closeHoverBg", self.close_hover_bg);
        put(&mut o, "warn", self.warn);
        put(&mut o, "danger", self.danger);
        put(&mut o, "success", self.success);
        put(&mut o, "mdHeading", self.md_heading);
        put(&mut o, "mdMarker", self.md_marker);
        put(&mut o, "mdCode", self.md_code);
        put(&mut o, "mdCodeBg", self.md_code_bg);
        put(&mut o, "mdQuote", self.md_quote);
        put(&mut o, "mdQuoteBg", self.md_quote_bg);
        put(&mut o, "mdLink", self.md_link);
        put(&mut o, "mdFence", self.md_fence);
        put(&mut o, "mdHighlightBg", self.md_highlight_bg);
        put(&mut o, "tableHeaderBg", self.table_header_bg);
        put(&mut o, "dotGrid", self.dot_grid);
        Json::Obj(o).to_json_string()
    }
}
