use slate_core::CardColor;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeKind {
    Graphite,
    Paper,
    Oled,
}

impl ThemeKind {
    pub fn from_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "paper" | "light" => Self::Paper,
            "oled" | "black" => Self::Oled,
            _ => Self::Graphite,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Graphite => "graphite",
            Self::Paper => "paper",
            Self::Oled => "oled",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Graphite => "Graphite",
            Self::Paper => "Paper",
            Self::Oled => "OLED",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Graphite => Self::Paper,
            Self::Paper => Self::Oled,
            Self::Oled => Self::Graphite,
        }
    }

    pub fn is_dark(self) -> bool {
        self != Self::Paper
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub kind: ThemeKind,
    pub chrome_bg: D2D1_COLOR_F,
    pub chrome_bg_opaque: D2D1_COLOR_F,
    pub canvas_bg: D2D1_COLOR_F,
    pub tab_active_bg: D2D1_COLOR_F,
    pub tab_hover_bg: D2D1_COLOR_F,
    pub border: D2D1_COLOR_F,
    pub status_bg: D2D1_COLOR_F,
    pub current_line_bg: D2D1_COLOR_F,
    pub gutter_text: D2D1_COLOR_F,
    pub gutter_active: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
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
    // Subtle Markdown tones
    pub md_heading: D2D1_COLOR_F,
    pub md_marker: D2D1_COLOR_F,
    pub md_code: D2D1_COLOR_F,
    pub md_quote: D2D1_COLOR_F,
    pub md_link: D2D1_COLOR_F,
    pub md_fence: D2D1_COLOR_F,
    pub diff_add_bg: D2D1_COLOR_F,
    pub diff_del_bg: D2D1_COLOR_F,
    pub diff_add_bar: D2D1_COLOR_F,
    pub diff_del_bar: D2D1_COLOR_F,
    pub ghost_tint: D2D1_COLOR_F,
    pub bookmark: D2D1_COLOR_F,
}

#[inline]
const fn hex(rgb: u32, a: f32) -> D2D1_COLOR_F {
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
            chrome_bg: hex(0x131518, 0.86),
            chrome_bg_opaque: hex(0x131518, 1.0),
            canvas_bg: hex(0x1A1C21, 1.0),
            tab_active_bg: hex(0x1A1C21, 1.0),
            tab_hover_bg: hex(0x23262D, 0.85),
            border: hex(0x2B2F37, 1.0),
            status_bg: hex(0x15171B, 1.0),
            current_line_bg: hex(0x21242B, 1.0),
            gutter_text: hex(0x555C69, 1.0),
            gutter_active: hex(0xAEB6C4, 1.0),
            text: hex(0xE3E6EC, 1.0),
            text_muted: hex(0x88909E, 1.0),
            accent: hex(0x6BA6FF, 1.0),
            accent_soft: hex(0x6BA6FF, 0.16),
            selection: hex(0x2A5282, 0.72),
            find_match: hex(0x5E4E1E, 0.72),
            find_active: hex(0x9E7A20, 0.85),
            caret: hex(0x7DB4FF, 1.0),
            scroll_thumb: hex(0x6D7584, 0.34),
            scroll_thumb_hover: hex(0x8C95A6, 0.62),
            overlay_bg: hex(0x1F2229, 0.98),
            overlay_border: hex(0x363B46, 1.0),
            overlay_hover: hex(0x2C313B, 1.0),
            input_bg: hex(0x14161A, 1.0),
            close_hover_bg: hex(0xC42B1C, 0.95),
            warn: hex(0xE5B567, 1.0),
            md_heading: hex(0xF0F3F8, 1.0),
            md_marker: hex(0x5E6778, 1.0),
            md_code: hex(0x94CFAA, 1.0),
            md_quote: hex(0x939BA9, 1.0),
            md_link: hex(0x7DB4FF, 1.0),
            md_fence: hex(0x626B7C, 1.0),
            diff_add_bg: hex(0x1E462F, 0.48),
            diff_del_bg: hex(0x522126, 0.48),
            diff_add_bar: hex(0x4ADE80, 0.85),
            diff_del_bar: hex(0xF87171, 0.85),
            ghost_tint: hex(0xA78BFA, 0.90),
            bookmark: hex(0x60A5FA, 0.95),
        },
        ThemeKind::Paper => Theme {
            kind,
            chrome_bg: hex(0xECEEF2, 0.88),
            chrome_bg_opaque: hex(0xECEEF2, 1.0),
            canvas_bg: hex(0xFAF9F6, 1.0),
            tab_active_bg: hex(0xFAF9F6, 1.0),
            tab_hover_bg: hex(0xE1E4EA, 0.85),
            border: hex(0xDCE0E6, 1.0),
            status_bg: hex(0xF2F3F5, 1.0),
            current_line_bg: hex(0xF1F0EC, 1.0),
            gutter_text: hex(0x9EA4B0, 1.0),
            gutter_active: hex(0x464C57, 1.0),
            text: hex(0x1E2026, 1.0),
            text_muted: hex(0x6B7280, 1.0),
            accent: hex(0x2563EB, 1.0),
            accent_soft: hex(0x2563EB, 0.12),
            selection: hex(0xC7DEFF, 0.88),
            find_match: hex(0xFCE588, 0.85),
            find_active: hex(0xF5B942, 0.92),
            caret: hex(0x2563EB, 1.0),
            scroll_thumb: hex(0x646B78, 0.25),
            scroll_thumb_hover: hex(0x646B78, 0.50),
            overlay_bg: hex(0xFFFFFF, 0.98),
            overlay_border: hex(0xCFD5DF, 1.0),
            overlay_hover: hex(0xEEF2F7, 1.0),
            input_bg: hex(0xF6F7F9, 1.0),
            close_hover_bg: hex(0xC42B1C, 0.95),
            warn: hex(0xB45309, 1.0),
            md_heading: hex(0x111318, 1.0),
            md_marker: hex(0xA0A6B2, 1.0),
            md_code: hex(0x1B6B46, 1.0),
            md_quote: hex(0x5B6270, 1.0),
            md_link: hex(0x1D5ED7, 1.0),
            md_fence: hex(0x8D94A1, 1.0),
            diff_add_bg: hex(0xDCFCE7, 0.92),
            diff_del_bg: hex(0xFEE2E2, 0.92),
            diff_add_bar: hex(0x16A34A, 0.85),
            diff_del_bar: hex(0xDC2626, 0.85),
            ghost_tint: hex(0x6D28D9, 0.85),
            bookmark: hex(0x2563EB, 0.90),
        },
        ThemeKind::Oled => Theme {
            kind,
            chrome_bg: hex(0x050507, 0.95),
            chrome_bg_opaque: hex(0x050507, 1.0),
            canvas_bg: hex(0x000000, 1.0),
            tab_active_bg: hex(0x000000, 1.0),
            tab_hover_bg: hex(0x14161A, 0.95),
            border: hex(0x1B1D22, 1.0),
            status_bg: hex(0x040406, 1.0),
            current_line_bg: hex(0x0E1014, 1.0),
            gutter_text: hex(0x454B57, 1.0),
            gutter_active: hex(0x9DA6B5, 1.0),
            text: hex(0xD8DCE4, 1.0),
            text_muted: hex(0x737B89, 1.0),
            accent: hex(0x6BA6FF, 1.0),
            accent_soft: hex(0x6BA6FF, 0.18),
            selection: hex(0x1F446E, 0.80),
            find_match: hex(0x4B3D12, 0.80),
            find_active: hex(0x8F6D14, 0.90),
            caret: hex(0x7DB4FF, 1.0),
            scroll_thumb: hex(0x666E7C, 0.30),
            scroll_thumb_hover: hex(0x8E97A6, 0.58),
            overlay_bg: hex(0x0E1014, 0.98),
            overlay_border: hex(0x282C34, 1.0),
            overlay_hover: hex(0x1B1F27, 1.0),
            input_bg: hex(0x050608, 1.0),
            close_hover_bg: hex(0xC42B1C, 0.95),
            warn: hex(0xE0AE5E, 1.0),
            md_heading: hex(0xECEFF5, 1.0),
            md_marker: hex(0x4E5563, 1.0),
            md_code: hex(0x84C79D, 1.0),
            md_quote: hex(0x828A98, 1.0),
            md_link: hex(0x75AEFF, 1.0),
            md_fence: hex(0x525A68, 1.0),
            diff_add_bg: hex(0x133822, 0.62),
            diff_del_bg: hex(0x47171C, 0.62),
            diff_add_bar: hex(0x4ADE80, 0.90),
            diff_del_bar: hex(0xF87171, 0.90),
            ghost_tint: hex(0xA78BFA, 0.95),
            bookmark: hex(0x60A5FA, 0.95),
        },
    }
}

impl Theme {
    pub fn card_tint(&self, color: CardColor) -> D2D1_COLOR_F {
        if self.kind.is_dark() {
            match color {
                CardColor::None => hex(0x21242D, 0.78),
                CardColor::Sky => hex(0x162C46, 0.68),
                CardColor::Amber => hex(0x3D2D12, 0.68),
                CardColor::Rose => hex(0x411A28, 0.68),
                CardColor::Mint => hex(0x13382C, 0.68),
                CardColor::Violet => hex(0x2B1E49, 0.68),
            }
        } else {
            match color {
                CardColor::None => hex(0xFFFFFF, 0.88),
                CardColor::Sky => hex(0xE0F2FE, 0.92),
                CardColor::Amber => hex(0xFEF3C7, 0.92),
                CardColor::Rose => hex(0xFFE4E6, 0.92),
                CardColor::Mint => hex(0xDCFCE7, 0.92),
                CardColor::Violet => hex(0xF3E8FF, 0.92),
            }
        }
    }

    pub fn card_accent(&self, color: CardColor) -> D2D1_COLOR_F {
        match color {
            CardColor::None => self.accent,
            CardColor::Sky => hex(0x38BDF8, 1.0),
            CardColor::Amber => hex(0xFBBF24, 1.0),
            CardColor::Rose => hex(0xFB7185, 1.0),
            CardColor::Mint => hex(0x34D399, 1.0),
            CardColor::Violet => hex(0xA78BFA, 1.0),
        }
    }

    pub fn graph_edge(&self) -> D2D1_COLOR_F {
        if self.kind.is_dark() {
            hex(0x6B7280, 0.34)
        } else {
            hex(0x64748B, 0.32)
        }
    }
}
