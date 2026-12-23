use slate_core::CardColor;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeKind {
    Graphite,
    Paper,
    Oled,
    Sepia,
}

impl ThemeKind {
    pub fn from_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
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
    pub surface_rim: D2D1_COLOR_F,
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
    pub accent_2: D2D1_COLOR_F,
    pub accent_soft: D2D1_COLOR_F,
    pub ambient_glow: D2D1_COLOR_F,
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
    // Refined Markdown & editorial tokens
    pub md_heading: D2D1_COLOR_F,
    pub md_marker: D2D1_COLOR_F,
    pub md_code: D2D1_COLOR_F,
    pub md_code_bg: D2D1_COLOR_F,
    pub md_quote: D2D1_COLOR_F,
    pub md_quote_bg: D2D1_COLOR_F,
    pub md_link: D2D1_COLOR_F,
    pub md_fence: D2D1_COLOR_F,
    pub diff_add_bg: D2D1_COLOR_F,
    pub diff_del_bg: D2D1_COLOR_F,
    pub diff_add_bar: D2D1_COLOR_F,
    pub diff_del_bar: D2D1_COLOR_F,
    pub ghost_tint: D2D1_COLOR_F,
    pub bookmark: D2D1_COLOR_F,
    pub dot_grid: D2D1_COLOR_F,
}

#[inline]
pub const fn hex(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a,
    }
}

pub fn get_theme(kind: ThemeKind) -> Theme {
    match kind {
        ThemeKind::Graphite => Theme {
            kind,
            chrome_bg: hex(0x0C0F14, 0.88),
            chrome_bg_opaque: hex(0x0C0F14, 1.0),
            rail_bg: hex(0x0A0C11, 1.0),
            drawer_bg: hex(0x0F1219, 1.0),
            canvas_bg: hex(0x131720, 1.0),
            sheet_bg: hex(0x171B25, 1.0),
            surface_bg: hex(0x1A1F2B, 0.94),
            surface_hover: hex(0x212736, 0.98),
            surface_rim: hex(0xFFFFFF, 0.07),
            shadow: hex(0x000000, 0.42),
            tab_active_bg: hex(0x131720, 1.0),
            tab_hover_bg: hex(0x1B202C, 0.90),
            border: hex(0x262C3A, 1.0),
            border_subtle: hex(0xFFFFFF, 0.06),
            status_bg: hex(0x0D1016, 1.0),
            current_line_bg: hex(0x1B202C, 0.80),
            gutter_text: hex(0x4D5566, 1.0),
            gutter_active: hex(0xB4BCCB, 1.0),
            text: hex(0xEDF0F7, 1.0),
            text_secondary: hex(0x9BA5B8, 1.0),
            text_muted: hex(0x636D82, 1.0),
            accent: hex(0x5B9DFF, 1.0),
            accent_2: hex(0x937BFF, 1.0),
            accent_soft: hex(0x5B9DFF, 0.14),
            ambient_glow: hex(0x5B9DFF, 0.055),
            selection: hex(0x264B7A, 0.72),
            find_match: hex(0x634E18, 0.75),
            find_active: hex(0xA67F1E, 0.90),
            caret: hex(0x7AB2FF, 1.0),
            scroll_thumb: hex(0x8893A8, 0.24),
            scroll_thumb_hover: hex(0xA5B0C6, 0.52),
            overlay_bg: hex(0x181C26, 0.98),
            overlay_border: hex(0x2F3647, 1.0),
            overlay_hover: hex(0x232938, 1.0),
            input_bg: hex(0x0E1117, 1.0),
            close_hover_bg: hex(0xD4382C, 0.95),
            warn: hex(0xF0B45A, 1.0),
            danger: hex(0xF87171, 1.0),
            success: hex(0x34D399, 1.0),
            md_heading: hex(0xF5F7FC, 1.0),
            md_marker: hex(0x535C70, 1.0),
            md_code: hex(0x8AD9B3, 1.0),
            md_code_bg: hex(0xFFFFFF, 0.065),
            md_quote: hex(0x9FAAC0, 1.0),
            md_quote_bg: hex(0xFFFFFF, 0.03),
            md_link: hex(0x76AEFF, 1.0),
            md_fence: hex(0x586175, 1.0),
            diff_add_bg: hex(0x173B28, 0.52),
            diff_del_bg: hex(0x4A1D24, 0.52),
            diff_add_bar: hex(0x34D399, 0.90),
            diff_del_bar: hex(0xF87171, 0.90),
            ghost_tint: hex(0xA78BFA, 0.92),
            bookmark: hex(0x60A5FA, 0.95),
            dot_grid: hex(0xFFFFFF, 0.055),
        },
        ThemeKind::Paper => Theme {
            kind,
            chrome_bg: hex(0xEBEAE5, 0.90),
            chrome_bg_opaque: hex(0xEBEAE5, 1.0),
            rail_bg: hex(0xEAE8E2, 1.0),
            drawer_bg: hex(0xF3F1EC, 1.0),
            canvas_bg: hex(0xFAF8F4, 1.0),
            sheet_bg: hex(0xFFFFFF, 1.0),
            surface_bg: hex(0xFFFFFF, 0.98),
            surface_hover: hex(0xF5F3EE, 1.0),
            surface_rim: hex(0x000000, 0.045),
            shadow: hex(0x181C24, 0.11),
            tab_active_bg: hex(0xFAF8F4, 1.0),
            tab_hover_bg: hex(0xE1DFD8, 0.90),
            border: hex(0xDDDAD2, 1.0),
            border_subtle: hex(0x181C24, 0.065),
            status_bg: hex(0xF1EFEA, 1.0),
            current_line_bg: hex(0xF2EFE8, 0.85),
            gutter_text: hex(0xA1A6B0, 1.0),
            gutter_active: hex(0x3F4552, 1.0),
            text: hex(0x1C1F26, 1.0),
            text_secondary: hex(0x525866, 1.0),
            text_muted: hex(0x818896, 1.0),
            accent: hex(0x2B63E5, 1.0),
            accent_2: hex(0x6D52E5, 1.0),
            accent_soft: hex(0x2B63E5, 0.10),
            ambient_glow: hex(0x2B63E5, 0.03),
            selection: hex(0xC9DFFF, 0.90),
            find_match: hex(0xFCE694, 0.88),
            find_active: hex(0xF4BA40, 0.95),
            caret: hex(0x2B63E5, 1.0),
            scroll_thumb: hex(0x646B78, 0.22),
            scroll_thumb_hover: hex(0x646B78, 0.45),
            overlay_bg: hex(0xFFFFFF, 0.99),
            overlay_border: hex(0xD2D5DD, 1.0),
            overlay_hover: hex(0xF2F4F8, 1.0),
            input_bg: hex(0xF4F3EF, 1.0),
            close_hover_bg: hex(0xD4382C, 0.95),
            warn: hex(0xC26B09, 1.0),
            danger: hex(0xDC2626, 1.0),
            success: hex(0x059669, 1.0),
            md_heading: hex(0x10131A, 1.0),
            md_marker: hex(0xA8AEBA, 1.0),
            md_code: hex(0x166547, 1.0),
            md_code_bg: hex(0x181C24, 0.055),
            md_quote: hex(0x525B6B, 1.0),
            md_quote_bg: hex(0x181C24, 0.028),
            md_link: hex(0x2456CE, 1.0),
            md_fence: hex(0x8C93A0, 1.0),
            diff_add_bg: hex(0xDCFCE7, 0.92),
            diff_del_bg: hex(0xFEE2E2, 0.92),
            diff_add_bar: hex(0x16A34A, 0.90),
            diff_del_bar: hex(0xDC2626, 0.90),
            ghost_tint: hex(0x6D28D9, 0.88),
            bookmark: hex(0x2563EB, 0.92),
            dot_grid: hex(0x181C24, 0.06),
        },
        ThemeKind::Sepia => Theme {
            kind,
            chrome_bg: hex(0xEADFCB, 0.92),
            chrome_bg_opaque: hex(0xEADFCB, 1.0),
            rail_bg: hex(0xE6DAC4, 1.0),
            drawer_bg: hex(0xF1E8D7, 1.0),
            canvas_bg: hex(0xFAF3E6, 1.0),
            sheet_bg: hex(0xFFFBF2, 1.0),
            surface_bg: hex(0xFFFDF8, 0.96),
            surface_hover: hex(0xF5ECDC, 1.0),
            surface_rim: hex(0x4B3621, 0.06),
            shadow: hex(0x3D2A14, 0.12),
            tab_active_bg: hex(0xFAF3E6, 1.0),
            tab_hover_bg: hex(0xE0D4BE, 0.90),
            border: hex(0xD8CCB6, 1.0),
            border_subtle: hex(0x4B3621, 0.08),
            status_bg: hex(0xEFE6D4, 1.0),
            current_line_bg: hex(0xF2E8D5, 0.85),
            gutter_text: hex(0xA4937D, 1.0),
            gutter_active: hex(0x523E2B, 1.0),
            text: hex(0x35291E, 1.0),
            text_secondary: hex(0x6A5847, 1.0),
            text_muted: hex(0x94826E, 1.0),
            accent: hex(0xB95826, 1.0),
            accent_2: hex(0x8D4B7A, 1.0),
            accent_soft: hex(0xB95826, 0.12),
            ambient_glow: hex(0xB95826, 0.035),
            selection: hex(0xE8D2B0, 0.90),
            find_match: hex(0xF5D98E, 0.88),
            find_active: hex(0xE5A73B, 0.92),
            caret: hex(0xB95826, 1.0),
            scroll_thumb: hex(0x7A654D, 0.24),
            scroll_thumb_hover: hex(0x7A654D, 0.48),
            overlay_bg: hex(0xFFFDF8, 0.99),
            overlay_border: hex(0xD2C4AB, 1.0),
            overlay_hover: hex(0xF2E8D6, 1.0),
            input_bg: hex(0xF2E9D9, 1.0),
            close_hover_bg: hex(0xC9382B, 0.95),
            warn: hex(0xB4620A, 1.0),
            danger: hex(0xB91C1C, 1.0),
            success: hex(0x1E7C56, 1.0),
            md_heading: hex(0x261B12, 1.0),
            md_marker: hex(0xAA9984, 1.0),
            md_code: hex(0x216A4C, 1.0),
            md_code_bg: hex(0x4B3621, 0.065),
            md_quote: hex(0x6D5A47, 1.0),
            md_quote_bg: hex(0x4B3621, 0.035),
            md_link: hex(0xA64B1C, 1.0),
            md_fence: hex(0x9A8974, 1.0),
            diff_add_bg: hex(0xDCEFD9, 0.90),
            diff_del_bg: hex(0xF8DCD6, 0.90),
            diff_add_bar: hex(0x22864B, 0.88),
            diff_del_bar: hex(0xC83A2B, 0.88),
            ghost_tint: hex(0x7B4E9A, 0.88),
            bookmark: hex(0xB95826, 0.90),
            dot_grid: hex(0x4B3621, 0.07),
        },
        ThemeKind::Oled => Theme {
            kind,
            chrome_bg: hex(0x040507, 0.95),
            chrome_bg_opaque: hex(0x040507, 1.0),
            rail_bg: hex(0x000000, 1.0),
            drawer_bg: hex(0x05070A, 1.0),
            canvas_bg: hex(0x000000, 1.0),
            sheet_bg: hex(0x080A0E, 1.0),
            surface_bg: hex(0x0E1117, 0.96),
            surface_hover: hex(0x161A23, 0.98),
            surface_rim: hex(0xFFFFFF, 0.065),
            shadow: hex(0x000000, 0.65),
            tab_active_bg: hex(0x000000, 1.0),
            tab_hover_bg: hex(0x12151C, 0.95),
            border: hex(0x1B1F28, 1.0),
            border_subtle: hex(0xFFFFFF, 0.055),
            status_bg: hex(0x030406, 1.0),
            current_line_bg: hex(0x0C0F14, 1.0),
            gutter_text: hex(0x404754, 1.0),
            gutter_active: hex(0xA4AEBF, 1.0),
            text: hex(0xDCE0EA, 1.0),
            text_secondary: hex(0x8E97A8, 1.0),
            text_muted: hex(0x5A6272, 1.0),
            accent: hex(0x64A4FF, 1.0),
            accent_2: hex(0x9E84FF, 1.0),
            accent_soft: hex(0x64A4FF, 0.16),
            ambient_glow: hex(0x64A4FF, 0.04),
            selection: hex(0x1E426B, 0.80),
            find_match: hex(0x4B3D12, 0.82),
            find_active: hex(0x937016, 0.92),
            caret: hex(0x7CB3FF, 1.0),
            scroll_thumb: hex(0x6E788A, 0.28),
            scroll_thumb_hover: hex(0x959FB2, 0.56),
            overlay_bg: hex(0x0D1016, 0.99),
            overlay_border: hex(0x262C3A, 1.0),
            overlay_hover: hex(0x181D27, 1.0),
            input_bg: hex(0x05070A, 1.0),
            close_hover_bg: hex(0xD4382C, 0.95),
            warn: hex(0xE8B25E, 1.0),
            danger: hex(0xF87171, 1.0),
            success: hex(0x34D399, 1.0),
            md_heading: hex(0xF0F3F9, 1.0),
            md_marker: hex(0x4B5363, 1.0),
            md_code: hex(0x7ED1A6, 1.0),
            md_code_bg: hex(0xFFFFFF, 0.06),
            md_quote: hex(0x8891A3, 1.0),
            md_quote_bg: hex(0xFFFFFF, 0.025),
            md_link: hex(0x72ACFF, 1.0),
            md_fence: hex(0x525B6B, 1.0),
            diff_add_bg: hex(0x133822, 0.62),
            diff_del_bg: hex(0x47171C, 0.62),
            diff_add_bar: hex(0x34D399, 0.90),
            diff_del_bar: hex(0xF87171, 0.90),
            ghost_tint: hex(0xA78BFA, 0.95),
            bookmark: hex(0x60A5FA, 0.95),
            dot_grid: hex(0xFFFFFF, 0.05),
        },
    }
}

impl Theme {
    pub fn card_tint(&self, color: CardColor) -> D2D1_COLOR_F {
        match self.kind {
            ThemeKind::Graphite => match color {
                CardColor::None => hex(0x1A1F2B, 0.94),
                CardColor::Sky => hex(0x162438, 0.92),
                CardColor::Amber => hex(0x2D2415, 0.92),
                CardColor::Rose => hex(0x311B24, 0.92),
                CardColor::Mint => hex(0x142922, 0.92),
                CardColor::Violet => hex(0x231C36, 0.92),
            },
            ThemeKind::Oled => match color {
                CardColor::None => hex(0x0E1117, 0.96),
                CardColor::Sky => hex(0x0E1B2B, 0.96),
                CardColor::Amber => hex(0x1F180D, 0.96),
                CardColor::Rose => hex(0x241219, 0.96),
                CardColor::Mint => hex(0x0D1F19, 0.96),
                CardColor::Violet => hex(0x181228, 0.96),
            },
            ThemeKind::Paper => match color {
                CardColor::None => hex(0xFFFFFF, 0.98),
                CardColor::Sky => hex(0xECF6FE, 0.98),
                CardColor::Amber => hex(0xFEF8E7, 0.98),
                CardColor::Rose => hex(0xFEF0F2, 0.98),
                CardColor::Mint => hex(0xECFAF2, 0.98),
                CardColor::Violet => hex(0xF5F0FE, 0.98),
            },
            ThemeKind::Sepia => match color {
                CardColor::None => hex(0xFFFDF8, 0.96),
                CardColor::Sky => hex(0xEEF3F3, 0.96),
                CardColor::Amber => hex(0xFBF0D9, 0.96),
                CardColor::Rose => hex(0xF9EAE6, 0.96),
                CardColor::Mint => hex(0xECF3EA, 0.96),
                CardColor::Violet => hex(0xF2ECF4, 0.96),
            },
        }
    }

    pub fn card_accent(&self, color: CardColor) -> D2D1_COLOR_F {
        if self.kind.is_dark() {
            match color {
                CardColor::None => self.accent,
                CardColor::Sky => hex(0x4CB3FF, 1.0),
                CardColor::Amber => hex(0xF5BA4A, 1.0),
                CardColor::Rose => hex(0xF47891, 1.0),
                CardColor::Mint => hex(0x3CD19B, 1.0),
                CardColor::Violet => hex(0xA689FA, 1.0),
            }
        } else {
            match color {
                CardColor::None => self.accent,
                CardColor::Sky => hex(0x2B82D9, 1.0),
                CardColor::Amber => hex(0xD48914, 1.0),
                CardColor::Rose => hex(0xD94B68, 1.0),
                CardColor::Mint => hex(0x169B6E, 1.0),
                CardColor::Violet => hex(0x7C54E0, 1.0),
            }
        }
    }

    pub fn graph_edge(&self) -> D2D1_COLOR_F {
        if self.kind.is_dark() {
            hex(0x8896B0, 0.28)
        } else {
            hex(0x64748B, 0.28)
        }
    }

    pub fn card_border(&self, color: CardColor, active: bool) -> D2D1_COLOR_F {
        if active {
            return D2D1_COLOR_F {
                a: if self.kind.is_dark() { 0.65 } else { 0.55 },
                ..self.card_accent(color)
            };
        }
        if color == CardColor::None {
            return self.surface_rim;
        }
        D2D1_COLOR_F {
            a: if self.kind.is_dark() { 0.24 } else { 0.30 },
            ..self.card_accent(color)
        }
    }
}
