use std::fs;
use std::path::{Path, PathBuf};

use slate_core::parse_note_metadata;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Factory1, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_TEXT_METRICS,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppPBGRA,
    IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};

use crate::crypto_lock::sha256_hex;
use crate::theme::{get_theme, ThemeKind};

#[derive(Clone, Debug)]
pub struct MediaGalleryItem {
    pub kind: MediaKind,
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub name: String,
    pub size_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Sketch,
    Audio,
}

/// Scans `<vault>/assets/` for images, vector sketches, and voice memos.
pub fn scan_vault_media(vault_root: &Path) -> Vec<MediaGalleryItem> {
    let assets = vault_root.join("assets");
    let Ok(rd) = fs::read_dir(&assets) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let low = name.to_ascii_lowercase();
        let kind = if low.ends_with(".ink.json") {
            MediaKind::Sketch
        } else if low.ends_with(".wav") || low.ends_with(".mp3") || low.ends_with(".m4a") {
            MediaKind::Audio
        } else if low.ends_with(".png")
            || low.ends_with(".jpg")
            || low.ends_with(".jpeg")
            || low.ends_with(".webp")
            || low.ends_with(".bmp")
        {
            MediaKind::Image
        } else {
            continue;
        };
        items.push(MediaGalleryItem {
            kind,
            rel_path: format!("assets/{name}"),
            abs_path: p,
            name,
            size_bytes: meta.len(),
        });
    }
    items.sort_by(|a, b| b.name.cmp(&a.name));
    items
}

/// Content-addressed copy of an image file into `<vault>/assets/<sha256_16>.<ext>`.
pub fn import_image_dedup(vault_root: &Path, src: &Path) -> Result<(PathBuf, String), String> {
    let data = fs::read(src).map_err(|e| format!("read image failed: {e}"))?;
    let hash = &sha256_hex(&data)[..16];
    let ext = src
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp"))
        .unwrap_or_else(|| "png".to_owned());
    let assets = vault_root.join("assets");
    fs::create_dir_all(&assets).map_err(|e| format!("create assets dir failed: {e}"))?;
    let fname = format!("{hash}.{ext}");
    let dst = assets.join(&fname);
    if !dst.exists() {
        fs::write(&dst, &data).map_err(|e| format!("save asset failed: {e}"))?;
    }
    Ok((dst, format!("assets/{fname}")))
}

#[derive(Clone)]
enum CardBlock<'a> {
    Gap(f32),
    Divider,
    Heading { text: &'a str, level: usize },
    Bullet(&'a str),
    Task { done: bool, text: &'a str },
    Callout { is_warn: bool, text: &'a str },
    Code(Vec<&'a str>),
    Paragraph(&'a str),
}

fn parse_card_blocks<'a>(body: &'a str, title: &str) -> Vec<CardBlock<'a>> {
    let mut blocks = Vec::new();
    let mut in_fence = false;
    let mut code_lines: Vec<&'a str> = Vec::new();
    let mut skipped_title = false;
    for raw in body.lines() {
        let t = raw.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            if in_fence {
                if !code_lines.is_empty() {
                    blocks.push(CardBlock::Code(std::mem::take(&mut code_lines)));
                }
                in_fence = false;
            } else {
                in_fence = true;
            }
            continue;
        }
        if in_fence {
            code_lines.push(raw);
            continue;
        }
        if t.is_empty() {
            if !matches!(blocks.last(), Some(CardBlock::Gap(_)) | None) {
                blocks.push(CardBlock::Gap(14.0));
            }
            continue;
        }
        if t == "---" || t == "***" {
            blocks.push(CardBlock::Divider);
            continue;
        }
        if t.starts_with('#') {
            let lvl = t.bytes().take_while(|&b| b == b'#').count().min(4);
            let txt = t[lvl..].trim();
            if !txt.is_empty() {
                if !skipped_title && lvl == 1 && txt.eq_ignore_ascii_case(title.trim()) {
                    skipped_title = true;
                    continue;
                }
                skipped_title = true;
                blocks.push(CardBlock::Heading { text: txt, level: lvl });
            }
            continue;
        }
        if let Some(after) = t.strip_prefix("> ") {
            let is_warn = after.contains("[!WARNING]") || after.contains("[!CAUTION]");
            let clean = after
                .strip_prefix("[!NOTE] ")
                .or_else(|| after.strip_prefix("[!TIP] "))
                .or_else(|| after.strip_prefix("[!WARNING] "))
                .or_else(|| after.strip_prefix("[!CAUTION] "))
                .unwrap_or(after);
            blocks.push(CardBlock::Callout { is_warn, text: clean });
            continue;
        }
        if let Some(rest) = t.strip_prefix("- [x] ").or_else(|| t.strip_prefix("- [X] ")) {
            blocks.push(CardBlock::Task { done: true, text: rest });
            continue;
        }
        if let Some(rest) = t.strip_prefix("- [ ] ") {
            blocks.push(CardBlock::Task { done: false, text: rest });
            continue;
        }
        if let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            blocks.push(CardBlock::Bullet(rest));
            continue;
        }
        blocks.push(CardBlock::Paragraph(t));
    }
    if !code_lines.is_empty() {
        blocks.push(CardBlock::Code(code_lines));
    }
    blocks
}

unsafe fn measure_wrapped_h(dwrite: &IDWriteFactory, fmt: &IDWriteTextFormat, text: &str, max_w: f32) -> f32 {
    let u16s: Vec<u16> = text.encode_utf16().collect();
    if u16s.is_empty() {
        return 26.0;
    }
    let Ok(layout) = (unsafe { dwrite.CreateTextLayout(&u16s, fmt, max_w.max(40.0), 4000.0) }) else {
        return 32.0;
    };
    let mut m = DWRITE_TEXT_METRICS::default();
    if unsafe { layout.GetMetrics(&mut m) }.is_ok() {
        m.height.max(24.0)
    } else {
        32.0
    }
}

/// Smartisan / Xiaomi style **Long Shareable PNG Card Export** rendered cleanly
/// offscreen with Direct2D + DirectWrite + WIC (`0 KB` third-party image libraries!).
pub fn export_note_to_png_card(
    d2d: &ID2D1Factory1,
    dwrite: &IDWriteFactory,
    markdown: &str,
    fallback_title: &str,
    theme_kind: ThemeKind,
    out_path: &Path,
) -> Result<PathBuf, String> {
    let parsed = parse_note_metadata(markdown, fallback_title);
    let theme = get_theme(theme_kind);
    let width = 1080u32;
    let content_x = 96.0f32;
    let content_w = width as f32 - content_x * 2.0;

    let blocks = parse_card_blocks(&parsed.body, &parsed.title);

    unsafe {
        let title_fmt = dwrite
            .CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                44.0,
                w!("en-us"),
            )
            .map_err(|e| format!("{e}"))?;
        let h2_fmt = dwrite
            .CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                29.0,
                w!("en-us"),
            )
            .map_err(|e| format!("{e}"))?;
        let body_fmt = dwrite
            .CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                23.5,
                w!("en-us"),
            )
            .map_err(|e| format!("{e}"))?;
        let italic_fmt = dwrite
            .CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_ITALIC,
                DWRITE_FONT_STRETCH_NORMAL,
                22.5,
                w!("en-us"),
            )
            .map_err(|e| format!("{e}"))?;
        let code_fmt = dwrite
            .CreateTextFormat(
                w!("Cascadia Mono"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                20.5,
                w!("en-us"),
            )
            .map_err(|e| format!("{e}"))?;
        let meta_fmt = dwrite
            .CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                17.5,
                w!("en-us"),
            )
            .map_err(|e| format!("{e}"))?;
        for f in [&title_fmt, &h2_fmt, &body_fmt, &italic_fmt, &code_fmt] {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        }

        // Pass 1: measure true dynamic height so zero lines clip or overflow!
        let title_h = measure_wrapped_h(dwrite, &title_fmt, &parsed.title, content_w);
        let mut cursor_y = 98.0 + title_h + 10.0 + 36.0 + 28.0;
        let mut block_heights: Vec<f32> = Vec::with_capacity(blocks.len());
        for blk in &blocks {
            let bh = match blk {
                CardBlock::Gap(g) => *g,
                CardBlock::Divider => 30.0,
                CardBlock::Heading { text, level } => {
                    let f = if *level <= 2 { &h2_fmt } else { &body_fmt };
                    measure_wrapped_h(dwrite, f, text, content_w) + 12.0
                }
                CardBlock::Bullet(t) => measure_wrapped_h(dwrite, &body_fmt, t, content_w - 28.0) + 10.0,
                CardBlock::Task { text, .. } => {
                    measure_wrapped_h(dwrite, &body_fmt, text, content_w - 40.0) + 12.0
                }
                CardBlock::Callout { text, .. } => {
                    measure_wrapped_h(dwrite, &italic_fmt, text, content_w - 48.0) + 32.0
                }
                CardBlock::Code(lines) => {
                    let joined = lines.join("\n");
                    measure_wrapped_h(dwrite, &code_fmt, &joined, content_w - 44.0) + 38.0
                }
                CardBlock::Paragraph(t) => {
                    measure_wrapped_h(dwrite, &body_fmt, t, content_w) + 10.0
                }
            };
            block_heights.push(bh);
            cursor_y += bh;
        }
        let est_h = (cursor_y + 124.0).ceil().clamp(520.0, 6400.0) as u32;

        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("WIC init failed: {e}"))?;
        let bmp = wic
            .CreateBitmap(width, est_h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)
            .map_err(|e| format!("CreateBitmap failed: {e}"))?;

        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let rt = d2d
            .CreateWicBitmapRenderTarget(&bmp, &rt_props)
            .map_err(|e| format!("CreateWicBitmapRenderTarget failed: {e}"))?;
        let brush = rt
            .CreateSolidColorBrush(&theme.text, None)
            .map_err(|e| format!("brush failed: {e}"))?;

        rt.BeginDraw();
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        rt.Clear(Some(&theme.rail_bg));

        // Editorial card frame with inset rounded top accent bar (zero corner bleed)
        let card_rect = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 48.0,
                top: 48.0,
                right: width as f32 - 48.0,
                bottom: est_h as f32 - 48.0,
            },
            radiusX: 24.0,
            radiusY: 24.0,
        };
        brush.SetColor(&theme.sheet_bg);
        rt.FillRoundedRectangle(&card_rect, &brush);
        brush.SetColor(&theme.border);
        rt.DrawRoundedRectangle(&card_rect, &brush, 1.5, None);
        brush.SetColor(&theme.card_accent(parsed.color));
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 88.0,
                    top: 48.0,
                    right: width as f32 - 88.0,
                    bottom: 53.0,
                },
                radiusX: 2.5,
                radiusY: 2.5,
            },
            &brush,
        );

        // Title
        let tw: Vec<u16> = parsed.title.encode_utf16().collect();
        brush.SetColor(&theme.md_heading);
        rt.DrawText(
            &tw,
            &title_fmt,
            &D2D_RECT_F {
                left: content_x,
                top: 98.0,
                right: content_x + content_w,
                bottom: 98.0 + title_h + 12.0,
            },
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        // Tags & reading metadata
        let meta_y = 98.0 + title_h + 10.0;
        let tag_str = if parsed.tags.is_empty() {
            format!("{} words  ·  {} min read", parsed.word_count, parsed.reading_mins)
        } else {
            let tg = parsed
                .tags
                .iter()
                .take(5)
                .map(|t| format!("#{t}"))
                .collect::<Vec<_>>()
                .join("  ");
            format!("{tg}   ·   {} words", parsed.word_count)
        };
        let mw: Vec<u16> = tag_str.encode_utf16().collect();
        brush.SetColor(&theme.card_accent(parsed.color));
        rt.DrawText(
            &mw,
            &meta_fmt,
            &D2D_RECT_F {
                left: content_x,
                top: meta_y,
                right: content_x + content_w,
                bottom: meta_y + 32.0,
            },
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        // Body blocks
        let mut y = meta_y + 64.0;
        for (blk, &bh) in blocks.iter().zip(block_heights.iter()) {
            if y > est_h as f32 - 120.0 {
                break;
            }
            match blk {
                CardBlock::Gap(_) => {}
                CardBlock::Divider => {
                    brush.SetColor(&theme.border);
                    rt.FillRectangle(
                        &D2D_RECT_F {
                            left: content_x,
                            top: y + bh * 0.5 - 0.75,
                            right: content_x + content_w,
                            bottom: y + bh * 0.5 + 0.75,
                        },
                        &brush,
                    );
                }
                CardBlock::Heading { text, level } => {
                    let f = if *level <= 2 { &h2_fmt } else { &body_fmt };
                    let lw: Vec<u16> = text.encode_utf16().collect();
                    brush.SetColor(&theme.md_heading);
                    rt.DrawText(
                        &lw,
                        f,
                        &D2D_RECT_F { left: content_x, top: y + 4.0, right: content_x + content_w, bottom: y + bh + 6.0 },
                        &brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                CardBlock::Bullet(text) => {
                    rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    brush.SetColor(&theme.card_accent(parsed.color));
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: crate::screen_painter::pt(content_x + 8.0, y + 17.0),
                            radiusX: 4.5,
                            radiusY: 4.5,
                        },
                        &brush,
                    );
                    rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                    let lw: Vec<u16> = text.encode_utf16().collect();
                    brush.SetColor(&D2D1_COLOR_F { ..theme.text });
                    rt.DrawText(
                        &lw,
                        &body_fmt,
                        &D2D_RECT_F { left: content_x + 28.0, top: y, right: content_x + content_w, bottom: y + bh + 4.0 },
                        &brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                CardBlock::Task { done, text } => {
                    let bx = content_x;
                    let by = y + 4.0;
                    let rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F { left: bx, top: by, right: bx + 24.0, bottom: by + 24.0 },
                        radiusX: 6.5,
                        radiusY: 6.5,
                    };
                    rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    if *done {
                        brush.SetColor(&theme.success);
                        rt.FillRoundedRectangle(&rr, &brush);
                        brush.SetColor(&crate::theme::hex(0xFFFFFF, 1.0));
                        rt.DrawLine(crate::screen_painter::pt(bx + 6.0, by + 12.5), crate::screen_painter::pt(bx + 10.2, by + 16.8), &brush, 2.6, None);
                        rt.DrawLine(crate::screen_painter::pt(bx + 10.2, by + 16.8), crate::screen_painter::pt(bx + 18.2, by + 7.5), &brush, 2.6, None);
                    } else {
                        brush.SetColor(&theme.text_muted);
                        rt.DrawRoundedRectangle(&rr, &brush, 2.0, None);
                    }
                    rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                    let lw: Vec<u16> = text.encode_utf16().collect();
                    brush.SetColor(&if *done { theme.text_muted } else { theme.text });
                    rt.DrawText(
                        &lw,
                        &body_fmt,
                        &D2D_RECT_F { left: content_x + 40.0, top: y, right: content_x + content_w, bottom: y + bh + 4.0 },
                        &brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                CardBlock::Callout { is_warn, text } => {
                    let bar_col = if *is_warn { theme.warn } else { theme.card_accent(parsed.color) };
                    let bg_col = if *is_warn {
                        D2D1_COLOR_F { a: 0.12, ..theme.warn }
                    } else {
                        theme.accent_soft
                    };
                    brush.SetColor(&bg_col);
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F { left: content_x, top: y + 2.0, right: content_x + content_w, bottom: y + bh - 6.0 },
                            radiusX: 12.0,
                            radiusY: 12.0,
                        },
                        &brush,
                    );
                    brush.SetColor(&bar_col);
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F { left: content_x, top: y + 8.0, right: content_x + 5.0, bottom: y + bh - 12.0 },
                            radiusX: 2.5,
                            radiusY: 2.5,
                        },
                        &brush,
                    );
                    let lw: Vec<u16> = text.encode_utf16().collect();
                    brush.SetColor(&theme.text);
                    rt.DrawText(
                        &lw,
                        &italic_fmt,
                        &D2D_RECT_F { left: content_x + 26.0, top: y + 14.0, right: content_x + content_w - 22.0, bottom: y + bh - 8.0 },
                        &brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                CardBlock::Code(lines) => {
                    brush.SetColor(&theme.md_code_bg);
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F { left: content_x, top: y + 2.0, right: content_x + content_w, bottom: y + bh - 6.0 },
                            radiusX: 12.0,
                            radiusY: 12.0,
                        },
                        &brush,
                    );
                    brush.SetColor(&theme.border);
                    rt.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F { left: content_x, top: y + 2.0, right: content_x + content_w, bottom: y + bh - 6.0 },
                            radiusX: 12.0,
                            radiusY: 12.0,
                        },
                        &brush,
                        1.0,
                        None,
                    );
                    let joined = lines.join("\n");
                    let lw: Vec<u16> = joined.encode_utf16().collect();
                    brush.SetColor(&theme.md_code);
                    rt.DrawText(
                        &lw,
                        &code_fmt,
                        &D2D_RECT_F { left: content_x + 22.0, top: y + 16.0, right: content_x + content_w - 22.0, bottom: y + bh - 8.0 },
                        &brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                CardBlock::Paragraph(text) => {
                    let lw: Vec<u16> = text.encode_utf16().collect();
                    brush.SetColor(&D2D1_COLOR_F { ..theme.text });
                    rt.DrawText(
                        &lw,
                        &body_fmt,
                        &D2D_RECT_F { left: content_x, top: y, right: content_x + content_w, bottom: y + bh + 4.0 },
                        &brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
            y += bh;
        }

        // Subtle footer stamp
        let foot: Vec<u16> = "Created with Slate".encode_utf16().collect();
        brush.SetColor(&theme.text_muted);
        rt.DrawText(
            &foot,
            &meta_fmt,
            &D2D_RECT_F {
                left: content_x,
                top: est_h as f32 - 96.0,
                right: content_x + content_w,
                bottom: est_h as f32 - 60.0,
            },
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        rt.EndDraw(None, None)
            .map_err(|e| format!("PNG render EndDraw failed: {e}"))?;

        if let Some(parent) = out_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let stream = wic
            .CreateStream()
            .map_err(|e| format!("CreateStream failed: {e}"))?;
        let out_w: Vec<u16> = out_path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        stream
            .InitializeFromFilename(PCWSTR(out_w.as_ptr()), GENERIC_WRITE.0)
            .map_err(|e| format!("stream file failed: {e}"))?;
        let encoder = wic
            .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
            .map_err(|e| format!("CreateEncoder failed: {e}"))?;
        encoder
            .Initialize(&stream, WICBitmapEncoderNoCache)
            .map_err(|e| format!("encoder init failed: {e}"))?;
        let mut frame = None;
        encoder
            .CreateNewFrame(&mut frame, std::ptr::null_mut())
            .map_err(|e| format!("CreateNewFrame failed: {e}"))?;
        let frame = frame.ok_or("null PNG frame")?;
        frame
            .Initialize(None)
            .map_err(|e| format!("frame init failed: {e}"))?;
        frame
            .SetSize(width, est_h)
            .map_err(|e| format!("frame SetSize failed: {e}"))?;
        let mut fmt = GUID_WICPixelFormat32bppPBGRA;
        frame
            .SetPixelFormat(&mut fmt)
            .map_err(|e| format!("SetPixelFormat failed: {e}"))?;
        frame
            .WriteSource(&bmp, std::ptr::null())
            .map_err(|e| format!("WriteSource failed: {e}"))?;
        frame.Commit().map_err(|e| format!("frame Commit failed: {e}"))?;
        encoder
            .Commit()
            .map_err(|e| format!("encoder Commit failed: {e}"))?;
    }

    Ok(out_path.to_path_buf())
}
