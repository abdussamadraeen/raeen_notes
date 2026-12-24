use std::fs;
use std::path::{Path, PathBuf};

use slate_core::{parse_note_metadata, MediaAlign};
use windows::core::w;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Factory1, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad};

use crate::media_store::{
    decode_image_pbgra, encode_wic_source_to_jpeg, measure_wrapped_h, parse_card_blocks,
    wic_factory, CardBlock,
};
use crate::theme::{get_theme, hex, ThemeKind};

const PAGE_PX_W: u32 = 1224;
const PAGE_PX_H: u32 = 1584;
const PDF_PT_W: f32 = 612.0;
const PDF_PT_H: f32 = 792.0;

/// Renders an entire note across clean paginated US Letter pages (`2×` 144 DPI Direct2D + WIC JPEG)
/// packaged into a standard, zero-dependency multi-page PDF 1.4 byte vector.
pub fn export_note_to_pdf_bytes(
    d2d: &ID2D1Factory1,
    dwrite: &IDWriteFactory,
    markdown: &str,
    fallback_title: &str,
    note_path: Option<&Path>,
    vault_root: &Path,
) -> Result<Vec<u8>, String> {
    let parsed = parse_note_metadata(markdown, fallback_title);
    let theme = get_theme(ThemeKind::Paper);
    let margin_x = 104.0f32;
    let content_w = PAGE_PX_W as f32 - margin_x * 2.0;
    let top_y = 92.0f32;
    let bottom_limit = PAGE_PX_H as f32 - 110.0;

    let blocks = parse_card_blocks(&parsed.body, &parsed.title, note_path, vault_root);
    let mut decoded_imgs: Vec<Option<(Vec<u8>, u32, u32)>> = vec![None; blocks.len()];
    for (i, blk) in blocks.iter().enumerate() {
        if let CardBlock::Image { path, .. } = blk {
            decoded_imgs[i] = decode_image_pbgra(path).ok();
        }
    }

    unsafe {
        let title_fmt = dwrite
            .CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 46.0, w!("en-us"))
            .map_err(|e| format!("{e}"))?;
        let h2_fmt = dwrite
            .CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 30.0, w!("en-us"))
            .map_err(|e| format!("{e}"))?;
        let body_fmt = dwrite
            .CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 23.0, w!("en-us"))
            .map_err(|e| format!("{e}"))?;
        let italic_fmt = dwrite
            .CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_ITALIC, DWRITE_FONT_STRETCH_NORMAL, 22.0, w!("en-us"))
            .map_err(|e| format!("{e}"))?;
        let code_fmt = dwrite
            .CreateTextFormat(w!("Cascadia Mono"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 20.0, w!("en-us"))
            .map_err(|e| format!("{e}"))?;
        let meta_fmt = dwrite
            .CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 17.0, w!("en-us"))
            .map_err(|e| format!("{e}"))?;
        for f in [&title_fmt, &h2_fmt, &body_fmt, &italic_fmt, &code_fmt] {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        }

        let title_h = measure_wrapped_h(dwrite, &title_fmt, &parsed.title, content_w);
        let mut block_heights = Vec::with_capacity(blocks.len());
        for (i, blk) in blocks.iter().enumerate() {
            let bh = match blk {
                CardBlock::Gap(g) => *g,
                CardBlock::Divider => 28.0,
                CardBlock::Heading { text, level } => {
                    measure_wrapped_h(dwrite, if *level <= 2 { &h2_fmt } else { &body_fmt }, text, content_w) + 12.0
                }
                CardBlock::Bullet(t) => measure_wrapped_h(dwrite, &body_fmt, t, content_w - 28.0) + 10.0,
                CardBlock::Numbered(_, t) => measure_wrapped_h(dwrite, &body_fmt, t, content_w - 36.0) + 10.0,
                CardBlock::Task { text, .. } => measure_wrapped_h(dwrite, &body_fmt, text, content_w - 40.0) + 12.0,
                CardBlock::Callout { text, .. } => measure_wrapped_h(dwrite, &italic_fmt, text, content_w - 48.0) + 32.0,
                CardBlock::Code(lines) => {
                    let joined = lines.join("\n");
                    measure_wrapped_h(dwrite, &code_fmt, &joined, content_w - 44.0) + 36.0
                }
                CardBlock::Table(rows) => rows.len() as f32 * 44.0 + 18.0,
                CardBlock::Image { width_opt, .. } => {
                    if let Some((_, iw, ih)) = &decoded_imgs[i] {
                        let max_dw = width_opt.map(|w| (w as f32 * 1.5).min(content_w)).unwrap_or(content_w);
                        let scale = (max_dw / *iw as f32).min(1.4);
                        let dh = (*ih as f32 * scale).clamp(80.0, 680.0);
                        dh + 24.0
                    } else {
                        0.0
                    }
                }
                CardBlock::Paragraph(t) => measure_wrapped_h(dwrite, &body_fmt, t, content_w) + 10.0,
            };
            block_heights.push(bh);
        }

        // Partition blocks cleanly into pages
        let mut pages: Vec<Vec<usize>> = Vec::new();
        let mut cur_page: Vec<usize> = Vec::new();
        let mut y_cursor = top_y + title_h + 62.0;
        for (i, &bh) in block_heights.iter().enumerate() {
            if !cur_page.is_empty() && y_cursor + bh > bottom_limit {
                pages.push(std::mem::take(&mut cur_page));
                y_cursor = top_y;
            }
            cur_page.push(i);
            y_cursor += bh;
        }
        if !cur_page.is_empty() || pages.is_empty() {
            pages.push(cur_page);
        }

        let total_pages = pages.len();
        let wic = wic_factory()?;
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

        let mut jpeg_pages: Vec<Vec<u8>> = Vec::with_capacity(total_pages);
        for (pi, block_idxs) in pages.iter().enumerate() {
            let bmp = wic
                .CreateBitmap(PAGE_PX_W, PAGE_PX_H, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)
                .map_err(|e| format!("{e}"))?;
            let rt = d2d.CreateWicBitmapRenderTarget(&bmp, &rt_props).map_err(|e| format!("{e}"))?;
            let brush = rt.CreateSolidColorBrush(&theme.text, None).map_err(|e| format!("{e}"))?;

            rt.BeginDraw();
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.Clear(Some(&hex(0xFFFFFF, 1.0)));

            let mut y = top_y;
            if pi == 0 {
                let tw: Vec<u16> = parsed.title.encode_utf16().collect();
                brush.SetColor(&theme.md_heading);
                rt.DrawText(&tw, &title_fmt, &D2D_RECT_F { left: margin_x, top: y, right: margin_x + content_w, bottom: y + title_h + 12.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                y += title_h + 10.0;
                let meta_str = if parsed.tags.is_empty() {
                    format!("{} words", parsed.word_count)
                } else {
                    let tg = parsed.tags.iter().take(6).map(|t| format!("#{t}")).collect::<Vec<_>>().join("  ");
                    format!("{tg}   ·   {} words", parsed.word_count)
                };
                let mw: Vec<u16> = meta_str.encode_utf16().collect();
                brush.SetColor(&theme.text_muted);
                rt.DrawText(&mw, &meta_fmt, &D2D_RECT_F { left: margin_x, top: y, right: margin_x + content_w, bottom: y + 28.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                y += 42.0;
            }

            for &bi in block_idxs {
                let bh = block_heights[bi];
                match &blocks[bi] {
                    CardBlock::Gap(_) => {}
                    CardBlock::Divider => {
                        brush.SetColor(&theme.border);
                        rt.FillRectangle(&D2D_RECT_F { left: margin_x, top: y + bh * 0.5, right: margin_x + content_w, bottom: y + bh * 0.5 + 1.5 }, &brush);
                    }
                    CardBlock::Heading { text, level } => {
                        let f = if *level <= 2 { &h2_fmt } else { &body_fmt };
                        let lw: Vec<u16> = text.encode_utf16().collect();
                        brush.SetColor(&theme.md_heading);
                        rt.DrawText(&lw, f, &D2D_RECT_F { left: margin_x, top: y + 4.0, right: margin_x + content_w, bottom: y + bh + 6.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                    }
                    CardBlock::Bullet(text) => {
                        rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                        brush.SetColor(&theme.accent);
                        rt.FillEllipse(&D2D1_ELLIPSE { point: crate::screen_painter::pt(margin_x + 8.0, y + 17.0), radiusX: 4.5, radiusY: 4.5 }, &brush);
                        rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                        let lw: Vec<u16> = text.encode_utf16().collect();
                        brush.SetColor(&theme.text);
                        rt.DrawText(&lw, &body_fmt, &D2D_RECT_F { left: margin_x + 28.0, top: y, right: margin_x + content_w, bottom: y + bh + 4.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                    }
                    CardBlock::Numbered(num, text) => {
                        let nw: Vec<u16> = format!("{num}.").encode_utf16().collect();
                        brush.SetColor(&theme.accent);
                        rt.DrawText(&nw, &meta_fmt, &D2D_RECT_F { left: margin_x, top: y + 3.0, right: margin_x + 30.0, bottom: y + bh }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                        let lw: Vec<u16> = text.encode_utf16().collect();
                        brush.SetColor(&theme.text);
                        rt.DrawText(&lw, &body_fmt, &D2D_RECT_F { left: margin_x + 34.0, top: y, right: margin_x + content_w, bottom: y + bh + 4.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                    }
                    CardBlock::Task { done, text } => {
                        let bx = margin_x;
                        let by = y + 4.0;
                        let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: bx, top: by, right: bx + 24.0, bottom: by + 24.0 }, radiusX: 6.5, radiusY: 6.5 };
                        rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                        if *done {
                            brush.SetColor(&theme.success);
                            rt.FillRoundedRectangle(&rr, &brush);
                            brush.SetColor(&hex(0xFFFFFF, 1.0));
                            rt.DrawLine(crate::screen_painter::pt(bx + 6.0, by + 12.5), crate::screen_painter::pt(bx + 10.2, by + 16.8), &brush, 2.6, None);
                            rt.DrawLine(crate::screen_painter::pt(bx + 10.2, by + 16.8), crate::screen_painter::pt(bx + 18.2, by + 7.5), &brush, 2.6, None);
                        } else {
                            brush.SetColor(&theme.text_muted);
                            rt.DrawRoundedRectangle(&rr, &brush, 2.0, None);
                        }
                        rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                        let lw: Vec<u16> = text.encode_utf16().collect();
                        brush.SetColor(&if *done { theme.text_muted } else { theme.text });
                        rt.DrawText(&lw, &body_fmt, &D2D_RECT_F { left: margin_x + 40.0, top: y, right: margin_x + content_w, bottom: y + bh + 4.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                    }
                    CardBlock::Callout { is_warn, text } => {
                        let bar_col = if *is_warn { theme.warn } else { theme.accent };
                        let bg_col = if *is_warn { D2D1_COLOR_F { a: 0.12, ..theme.warn } } else { theme.accent_soft };
                        brush.SetColor(&bg_col);
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: margin_x, top: y + 2.0, right: margin_x + content_w, bottom: y + bh - 6.0 }, radiusX: 10.0, radiusY: 10.0 }, &brush);
                        brush.SetColor(&bar_col);
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: margin_x, top: y + 8.0, right: margin_x + 4.5, bottom: y + bh - 12.0 }, radiusX: 2.2, radiusY: 2.2 }, &brush);
                        let lw: Vec<u16> = text.encode_utf16().collect();
                        brush.SetColor(&theme.text);
                        rt.DrawText(&lw, &italic_fmt, &D2D_RECT_F { left: margin_x + 24.0, top: y + 14.0, right: margin_x + content_w - 20.0, bottom: y + bh - 8.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                    }
                    CardBlock::Code(lines) => {
                        brush.SetColor(&theme.md_code_bg);
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: margin_x, top: y + 2.0, right: margin_x + content_w, bottom: y + bh - 6.0 }, radiusX: 10.0, radiusY: 10.0 }, &brush);
                        let joined = lines.join("\n");
                        let lw: Vec<u16> = joined.encode_utf16().collect();
                        brush.SetColor(&theme.md_code);
                        rt.DrawText(&lw, &code_fmt, &D2D_RECT_F { left: margin_x + 20.0, top: y + 16.0, right: margin_x + content_w - 20.0, bottom: y + bh - 8.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                    }
                    CardBlock::Table(rows) => {
                        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
                        let cw = content_w / cols as f32;
                        let rh = 44.0f32;
                        for (ri, row) in rows.iter().enumerate() {
                            let ry = y + ri as f32 * rh;
                            if ri == 0 {
                                brush.SetColor(&theme.table_header_bg);
                                rt.FillRectangle(&D2D_RECT_F { left: margin_x, top: ry, right: margin_x + content_w, bottom: ry + rh }, &brush);
                            }
                            brush.SetColor(&theme.border);
                            rt.DrawRectangle(&D2D_RECT_F { left: margin_x, top: ry, right: margin_x + content_w, bottom: ry + rh }, &brush, 1.0, None);
                            for (ci, cell) in row.iter().take(cols).enumerate() {
                                let cx = margin_x + ci as f32 * cw;
                                if ci > 0 {
                                    rt.DrawLine(crate::screen_painter::pt(cx, ry), crate::screen_painter::pt(cx, ry + rh), &brush, 1.0, None);
                                }
                                let cw_u16: Vec<u16> = cell.encode_utf16().collect();
                                brush.SetColor(&if ri == 0 { theme.md_heading } else { theme.text });
                                rt.DrawText(&cw_u16, if ri == 0 { &meta_fmt } else { &body_fmt }, &D2D_RECT_F { left: cx + 12.0, top: ry + 8.0, right: cx + cw - 12.0, bottom: ry + rh - 6.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                            }
                        }
                    }
                    CardBlock::Image { width_opt, align, .. } => {
                        if let Some((px, iw, ih)) = &decoded_imgs[bi] {
                            let max_dw = width_opt.map(|w| (w as f32 * 1.5).min(content_w)).unwrap_or(content_w);
                            let scale = (max_dw / *iw as f32).min(1.4);
                            let dw = (*iw as f32 * scale).clamp(60.0, content_w);
                            let dh = (*ih as f32 * scale).clamp(80.0, 680.0);
                            let bprops = D2D1_BITMAP_PROPERTIES {
                                pixelFormat: D2D1_PIXEL_FORMAT {
                                    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
                                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                                },
                                dpiX: 96.0,
                                dpiY: 96.0,
                            };
                            if let Ok(d2d_bmp) = rt.CreateBitmap(D2D_SIZE_U { width: *iw, height: *ih }, Some(px.as_ptr() as *const _), *iw * 4, &bprops) {
                                let dx = match align {
                                    MediaAlign::Left => margin_x,
                                    MediaAlign::Center => margin_x + (content_w - dw) * 0.5,
                                    MediaAlign::Right => margin_x + content_w - dw,
                                };
                                rt.DrawBitmap(
                                    &d2d_bmp,
                                    Some(&D2D_RECT_F { left: dx, top: y + 6.0, right: dx + dw, bottom: y + 6.0 + dh }),
                                    1.0,
                                    windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                                    None,
                                );
                            }
                        }
                    }
                    CardBlock::Paragraph(text) => {
                        let lw: Vec<u16> = text.encode_utf16().collect();
                        brush.SetColor(&theme.text);
                        rt.DrawText(&lw, &body_fmt, &D2D_RECT_F { left: margin_x, top: y, right: margin_x + content_w, bottom: y + bh + 4.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                    }
                }
                y += bh;
            }

            // Quiet Enterprise Page Footer
            let foot_y = PAGE_PX_H as f32 - 66.0;
            brush.SetColor(&theme.border_subtle);
            rt.FillRectangle(&D2D_RECT_F { left: margin_x, top: foot_y - 10.0, right: margin_x + content_w, bottom: foot_y - 9.0 }, &brush);
            let _ = meta_fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let lw: Vec<u16> = parsed.title.encode_utf16().collect();
            brush.SetColor(&theme.text_muted);
            rt.DrawText(&lw, &meta_fmt, &D2D_RECT_F { left: margin_x, top: foot_y, right: margin_x + content_w * 0.7, bottom: foot_y + 24.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            let _ = meta_fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
            let pg_lbl: Vec<u16> = format!("Page {} of {total_pages}", pi + 1).encode_utf16().collect();
            rt.DrawText(&pg_lbl, &meta_fmt, &D2D_RECT_F { left: margin_x + content_w * 0.7, top: foot_y, right: margin_x + content_w, bottom: foot_y + 24.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            let _ = meta_fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);

            rt.EndDraw(None, None).map_err(|e| format!("{e}"))?;
            let src: windows::Win32::Graphics::Imaging::IWICBitmapSource = windows::core::Interface::cast(&bmp).map_err(|e| format!("{e}"))?;
            jpeg_pages.push(encode_wic_source_to_jpeg(&wic, &src)?);
        }

        // Assemble minimal standard PDF 1.4 byte stream
        let mut pdf = Vec::with_capacity(64 * 1024);
        pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
        let mut offsets: Vec<usize> = vec![0]; // obj 0 free

        // Object numbering: 1=Catalog, 2=Pages; each page i -> 3 + 3*i (Page), 4 + 3*i (Content), 5 + 3*i (Image)
        let write_obj = |buf: &mut Vec<u8>, offs: &mut Vec<usize>, id: usize, body: &[u8]| {
            offs.push(buf.len());
            buf.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
            buf.extend_from_slice(body);
            buf.extend_from_slice(b"\nendobj\n");
        };

        write_obj(&mut pdf, &mut offsets, 1, b"<< /Type /Catalog /Pages 2 0 R >>");
        let kids: String = (0..total_pages).map(|i| format!("{} 0 R ", 3 + i * 3)).collect();
        write_obj(
            &mut pdf,
            &mut offsets,
            2,
            format!("<< /Type /Pages /Count {total_pages} /Kids [ {kids}] >>").as_bytes(),
        );

        for (i, jpg) in jpeg_pages.iter().enumerate() {
            let page_id = 3 + i * 3;
            let cont_id = page_id + 1;
            let img_id = page_id + 2;

            write_obj(
                &mut pdf,
                &mut offsets,
                page_id,
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PDF_PT_W} {PDF_PT_H}] /Resources << /XObject << /Im0 {img_id} 0 R >> >> /Contents {cont_id} 0 R >>"
                ).as_bytes(),
            );
            let stream_cmd = format!("q\n{PDF_PT_W} 0 0 {PDF_PT_H} 0 0 cm\n/Im0 Do\nQ\n");
            write_obj(
                &mut pdf,
                &mut offsets,
                cont_id,
                format!("<< /Length {} >>\nstream\n{stream_cmd}endstream", stream_cmd.len()).as_bytes(),
            );

            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{img_id} 0 obj\n<< /Type /XObject /Subtype /Image /Width {PAGE_PX_W} /Height {PAGE_PX_H} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n", jpg.len()).as_bytes());
            pdf.extend_from_slice(jpg);
            pdf.extend_from_slice(b"\nendstream\nendobj\n");
        }

        let xref_pos = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
        for off in &offsets[1..] {
            pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n", offsets.len()).as_bytes(),
        );
        Ok(pdf)
    }
}

pub fn export_note_to_pdf(
    d2d: &ID2D1Factory1,
    dwrite: &IDWriteFactory,
    markdown: &str,
    fallback_title: &str,
    note_path: Option<&Path>,
    vault_root: &Path,
    out_path: &Path,
) -> Result<PathBuf, String> {
    let bytes = export_note_to_pdf_bytes(d2d, dwrite, markdown, fallback_title, note_path, vault_root)?;
    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(out_path, &bytes).map_err(|e| format!("write PDF failed: {e}"))?;
    Ok(out_path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct2D::{D2D1CreateFactory, D2D1_FACTORY_TYPE_SINGLE_THREADED};
    use windows::Win32::Graphics::DirectWrite::{DWriteCreateFactory, DWRITE_FACTORY_TYPE_SHARED};

    #[test]
    fn multipage_pdf_export_valid_structure() {
        unsafe {
            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
            let mut md = String::from("# Quarterly Architecture Review\n\n| Metric | Value | Status |\n| --- | --- | --- |\n| Latency | 1.2ms | Optimal |\n\n");
            for i in 1..=65 {
                md.push_str(&format!("{i}. Enterprise deliverable verification item number {i} for pagination testing.\n"));
            }
            let tmp = std::env::temp_dir().join("slate_pdf_unit_vault");
            let bytes = export_note_to_pdf_bytes(&d2d, &dwrite, &md, "Quarterly Review", None, &tmp).unwrap();
            assert!(bytes.starts_with(b"%PDF-1.4\n"));
            let txt = String::from_utf8_lossy(&bytes);
            assert!(txt.contains("/Type /Catalog"));
            let count_pos = txt.find("/Type /Pages /Count ").expect("missing Pages Count");
            let rest = &txt[count_pos + "/Type /Pages /Count ".len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            let page_count: usize = digits.parse().expect("valid page count");
            assert!(page_count >= 2, "expected >=2 PDF pages, got {page_count}");
            assert!(txt.contains("/Filter /DCTDecode"));
            assert!(txt.contains("%%EOF"));
        }
    }
}
