use std::fs;
use std::path::{Path, PathBuf};

use slate_core::{parse_media_attrs, parse_media_embed, parse_note_metadata, MediaAlign};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Factory1, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_TEXT_METRICS,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Gdi::{BITMAPFILEHEADER, BITMAPINFOHEADER, BI_BITFIELDS, BI_RGB};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_ContainerFormatPng,
    GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource,
    IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapEncoderNoCache,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

use crate::crypto_lock::sha256_hex;
use crate::editor_state::clean_markdown_text;
use crate::theme::{get_theme, hex, ThemeKind};

#[inline]
pub fn is_supported_image_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif"
    )
}

pub fn resolve_note_asset(note_path: Option<&Path>, vault_root: &Path, target: &str) -> PathBuf {
    slate_core::resolve_note_asset(note_path, vault_root, target)
}

/// Content-addressed copy of an image file into `<vault>/assets/<sha256_16>.<ext>`.
pub fn import_image_dedup(vault_root: &Path, src: &Path) -> Result<(PathBuf, String), String> {
    let data = fs::read(src).map_err(|e| format!("read image failed: {e}"))?;
    let ext = src
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| is_supported_image_ext(s))
        .unwrap_or_else(|| "png".to_owned());
    import_image_bytes_dedup(vault_root, &data, &ext)
}

/// Content-addressed store of raw encoded image bytes into `<vault>/assets/<sha256_16>.<ext>`.
pub fn import_image_bytes_dedup(
    vault_root: &Path,
    data: &[u8],
    ext: &str,
) -> Result<(PathBuf, String), String> {
    if data.is_empty() {
        return Err("empty image data".to_owned());
    }
    let hash = &sha256_hex(data)[..16];
    let clean_ext = if is_supported_image_ext(ext) {
        ext.to_ascii_lowercase()
    } else {
        "png".to_owned()
    };
    let assets = vault_root.join("assets");
    fs::create_dir_all(&assets).map_err(|e| format!("create assets dir failed: {e}"))?;
    let fname = format!("{hash}.{clean_ext}");
    let dst = assets.join(&fname);
    if !dst.exists() {
        fs::write(&dst, data).map_err(|e| format!("save asset failed: {e}"))?;
    }
    Ok((dst, format!("assets/{fname}")))
}

pub(crate) unsafe fn wic_factory() -> Result<IWICImagingFactory, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("WIC init failed: {e}"))
    }
}

unsafe fn global_alloc_copy(bytes: &[u8]) -> Result<HGLOBAL, String> {
    if bytes.is_empty() {
        return Err("empty clipboard buffer".to_owned());
    }
    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| format!("{e}"))?;
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(Some(hmem));
            return Err("GlobalLock failed".to_owned());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(hmem);
        Ok(hmem)
    }
}

unsafe fn encode_wic_source_with_format(
    wic: &IWICImagingFactory,
    src: &IWICBitmapSource,
    container: &windows::core::GUID,
    target_px_fmt: &windows::core::GUID,
) -> Result<Vec<u8>, String> {
    unsafe {
        let converted = windows::Win32::Graphics::Imaging::WICConvertBitmapSource(target_px_fmt, src)
            .map_err(|e| format!("WICConvertBitmapSource failed: {e}"))?;
        let mut w = 0u32;
        let mut h = 0u32;
        converted.GetSize(&mut w, &mut h).map_err(|e| format!("{e}"))?;
        let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true).map_err(|e| format!("{e}"))?;
        let encoder = wic
            .CreateEncoder(container, std::ptr::null())
            .map_err(|e| format!("{e}"))?;
        encoder
            .Initialize(&stream, WICBitmapEncoderNoCache)
            .map_err(|e| format!("{e}"))?;
        let mut frame = None;
        encoder
            .CreateNewFrame(&mut frame, std::ptr::null_mut())
            .map_err(|e| format!("{e}"))?;
        let frame = frame.ok_or("null image frame")?;
        frame.Initialize(None).map_err(|e| format!("{e}"))?;
        frame.SetSize(w, h).map_err(|e| format!("{e}"))?;
        let mut fmt = *target_px_fmt;
        frame.SetPixelFormat(&mut fmt).map_err(|e| format!("{e}"))?;
        frame.WriteSource(&converted, std::ptr::null()).map_err(|e| format!("{e}"))?;
        frame.Commit().map_err(|e| format!("{e}"))?;
        encoder.Commit().map_err(|e| format!("{e}"))?;
        let hmem = GetHGlobalFromStream(&stream).map_err(|e| format!("{e}"))?;
        let sz = GlobalSize(hmem);
        let ptr = GlobalLock(hmem) as *const u8;
        if ptr.is_null() || sz == 0 {
            if !ptr.is_null() {
                let _ = GlobalUnlock(hmem);
            }
            return Err("empty encoded image output".to_owned());
        }
        let vec = std::slice::from_raw_parts(ptr, sz).to_vec();
        let _ = GlobalUnlock(hmem);
        Ok(vec)
    }
}

pub(crate) unsafe fn encode_wic_source_to_png(wic: &IWICImagingFactory, src: &IWICBitmapSource) -> Result<Vec<u8>, String> {
    unsafe { encode_wic_source_with_format(wic, src, &GUID_ContainerFormatPng, &GUID_WICPixelFormat32bppPBGRA) }
}

pub(crate) unsafe fn encode_wic_source_to_jpeg(wic: &IWICImagingFactory, src: &IWICBitmapSource) -> Result<Vec<u8>, String> {
    unsafe { encode_wic_source_with_format(wic, src, &GUID_ContainerFormatJpeg, &GUID_WICPixelFormat24bppBGR) }
}

unsafe fn wic_decode_source_pbgra_impl(
    wic: &IWICImagingFactory,
    src: &IWICBitmapSource,
    max_dim: Option<u32>,
) -> Result<(Vec<u8>, u32, u32), String> {
    unsafe {
        let mut sw = 0u32;
        let mut sh = 0u32;
        src.GetSize(&mut sw, &mut sh).map_err(|e| format!("{e}"))?;
        if sw == 0 || sh == 0 || sw > 16384 || sh > 16384 {
            return Err("invalid image dimensions".to_owned());
        }
        let scaled_src: IWICBitmapSource = if let Some(limit) = max_dim {
            if sw > limit || sh > limit {
                let scale = (limit as f64 / sw.max(sh) as f64).min(1.0);
                let nw = (sw as f64 * scale).round().max(1.0) as u32;
                let nh = (sh as f64 * scale).round().max(1.0) as u32;
                let scaler = wic
                    .CreateBitmapScaler()
                    .map_err(|e| format!("CreateBitmapScaler failed: {e}"))?;
                scaler
                    .Initialize(
                        src,
                        nw,
                        nh,
                        windows::Win32::Graphics::Imaging::WICBitmapInterpolationModeFant,
                    )
                    .map_err(|e| format!("BitmapScaler Initialize failed: {e}"))?;
                windows::core::Interface::cast(&scaler).map_err(|e| format!("{e}"))?
            } else {
                src.clone()
            }
        } else {
            src.clone()
        };
        let converter = windows::Win32::Graphics::Imaging::WICConvertBitmapSource(
            &GUID_WICPixelFormat32bppPBGRA,
            &scaled_src,
        )
        .map_err(|e| format!("WICConvertBitmapSource failed: {e}"))?;
        let mut w = 0u32;
        let mut h = 0u32;
        converter.GetSize(&mut w, &mut h).map_err(|e| format!("{e}"))?;
        if w == 0 || h == 0 || w > 16384 || h > 16384 {
            return Err("invalid image dimensions".to_owned());
        }
        let stride = (w as usize).checked_mul(4).ok_or("stride overflow")?;
        let buf_len = stride.checked_mul(h as usize).ok_or("pixel buffer overflow")?;
        if buf_len > 256 * 1024 * 1024 {
            return Err("image pixel buffer exceeds safety limit".to_owned());
        }
        let mut buf = vec![0u8; buf_len];
        converter
            .CopyPixels(std::ptr::null(), stride as u32, &mut buf)
            .map_err(|e| format!("CopyPixels failed: {e}"))?;
        Ok((buf, w, h))
    }
}

unsafe fn wic_decode_source_pbgra(
    wic: &IWICImagingFactory,
    src: &IWICBitmapSource,
) -> Result<(Vec<u8>, u32, u32), String> {
    unsafe { wic_decode_source_pbgra_impl(wic, src, Some(2048)) }
}

unsafe fn wic_decode_source_pbgra_full(
    wic: &IWICImagingFactory,
    src: &IWICBitmapSource,
) -> Result<(Vec<u8>, u32, u32), String> {
    unsafe { wic_decode_source_pbgra_impl(wic, src, None) }
}

fn decode_image_pbgra_full(path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    unsafe {
        let wic = wic_factory()?;
        let wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
        let decoder = wic
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .map_err(|e| format!("decode image failed: {e}"))?;
        let frame = decoder.GetFrame(0).map_err(|e| format!("{e}"))?;
        let src: IWICBitmapSource = windows::core::Interface::cast(&frame).map_err(|e| format!("{e}"))?;
        wic_decode_source_pbgra_full(&wic, &src)
    }
}

/// Decodes any WIC-supported image file (`.png`, `.jpg`, `.webp`, `.bmp`, `.gif`) into premultiplied 32bpp BGRA.
pub fn decode_image_pbgra(path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    unsafe {
        let wic = wic_factory()?;
        let wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
        let decoder = wic
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .map_err(|e| format!("decode image failed: {e}"))?;
        let frame = decoder.GetFrame(0).map_err(|e| format!("{e}"))?;
        let src: IWICBitmapSource = windows::core::Interface::cast(&frame).map_err(|e| format!("{e}"))?;
        wic_decode_source_pbgra(&wic, &src)
    }
}

/// Decodes an embedded PNG/JPEG byte slice completely in memory into premultiplied 32bpp BGRA
/// (used for the embedded Raeen Notes titlebar logo with zero disk I/O).
pub fn decode_image_bytes_pbgra(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    unsafe {
        let wic = wic_factory()?;
        let stream = wic.CreateStream().map_err(|e| format!("create WIC stream: {e}"))?;
        stream
            .InitializeFromMemory(bytes)
            .map_err(|e| format!("init WIC stream: {e}"))?;
        let istream: windows::Win32::System::Com::IStream =
            windows::core::Interface::cast(&stream).map_err(|e| format!("{e}"))?;
        let decoder = wic
            .CreateDecoderFromStream(&istream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .map_err(|e| format!("decode embedded image: {e}"))?;
        let frame = decoder.GetFrame(0).map_err(|e| format!("{e}"))?;
        let src: IWICBitmapSource = windows::core::Interface::cast(&frame).map_err(|e| format!("{e}"))?;
        wic_decode_source_pbgra(&wic, &src)
    }
}

/// Saves any WIC-decoded image asset (`src`) cleanly as a real PNG file at `dst`.
pub fn save_image_as_png(src: &Path, dst: &Path) -> Result<(), String> {
    let src_ext = src.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    let dst_ext = dst.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    if src_ext == "png" && (dst_ext.is_empty() || dst_ext == "png") {
        fs::copy(src, dst).map_err(|e| format!("copy PNG failed: {e}"))?;
        return Ok(());
    }
    let (pbgra, w, h) = decode_image_pbgra_full(src)?;
    unsafe {
        let wic = wic_factory()?;
        let mem_bmp = wic
            .CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &pbgra)
            .map_err(|e| format!("{e}"))?;
        let mem_src: IWICBitmapSource =
            windows::core::Interface::cast(&mem_bmp).map_err(|e| format!("{e}"))?;
        let png = encode_wic_source_to_png(&wic, &mem_src)?;
        fs::write(dst, &png).map_err(|e| format!("write PNG failed: {e}"))
    }
}

/// Crops `src` using normalized `[x0, y0, x1, y1]` bounds (`0.0..=1.0`) and stores a new deduped PNG asset.
pub fn crop_image_file_dedup(
    vault_root: &Path,
    src: &Path,
    rect01: [f32; 4],
) -> Result<(PathBuf, String), String> {
    let (pbgra, w, h) = decode_image_pbgra_full(src)?;
    let x0 = ((rect01[0].min(rect01[2])).clamp(0.0, 0.98) * w as f32).floor() as u32;
    let y0 = ((rect01[1].min(rect01[3])).clamp(0.0, 0.98) * h as f32).floor() as u32;
    let x1 = ((rect01[0].max(rect01[2])).clamp(0.02, 1.0) * w as f32).ceil() as u32;
    let y1 = ((rect01[1].max(rect01[3])).clamp(0.02, 1.0) * h as f32).ceil() as u32;
    let cw = x1.saturating_sub(x0).max(8).min(w.saturating_sub(x0));
    let ch = y1.saturating_sub(y0).max(8).min(h.saturating_sub(y0));
    if cw == 0 || ch == 0 {
        return Err("crop region is empty".to_owned());
    }
    let src_stride = (w * 4) as usize;
    let dst_stride = (cw * 4) as usize;
    let mut cropped = vec![0u8; dst_stride * ch as usize];
    for row in 0..ch as usize {
        let s_off = (y0 as usize + row) * src_stride + (x0 as usize) * 4;
        let d_off = row * dst_stride;
        cropped[d_off..d_off + dst_stride].copy_from_slice(&pbgra[s_off..s_off + dst_stride]);
    }
    let png = unsafe {
        let wic = wic_factory()?;
        let mem_bmp = wic
            .CreateBitmapFromMemory(cw, ch, &GUID_WICPixelFormat32bppPBGRA, dst_stride as u32, &cropped)
            .map_err(|e| format!("{e}"))?;
        let mem_src: IWICBitmapSource =
            windows::core::Interface::cast(&mem_bmp).map_err(|e| format!("{e}"))?;
        encode_wic_source_to_png(&wic, &mem_src)?
    };
    import_image_bytes_dedup(vault_root, &png, "png")
}

unsafe fn read_dib_to_png_bytes(dib: &[u8]) -> Result<Vec<u8>, String> {
    const MAX_DIB_BYTES: usize = 64 * 1024 * 1024;
    const BI_ALPHABITFIELDS: u32 = 6;
    if dib.len() < 12 || dib.len() > MAX_DIB_BYTES {
        return Err("invalid DIB size".to_owned());
    }
    let header_sz = u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]) as usize;
    let offset = if header_sz == 12 {
        // OS/2 BITMAPCOREHEADER: 12-byte header, 3-byte RGBTRIPLE palette entries
        let bpp = u16::from_le_bytes([dib[10], dib[11]]);
        let pal_entries = if bpp <= 8 && bpp > 0 { 1usize << bpp } else { 0 };
        let avail_pal = dib.len().saturating_sub(12) / 3;
        14 + 12 + pal_entries.min(avail_pal) * 3
    } else {
        if dib.len() < std::mem::size_of::<BITMAPINFOHEADER>() || header_sz < 40 || header_sz > dib.len() {
            return Err("invalid DIB header size".to_owned());
        }
        let bih = unsafe { std::ptr::read_unaligned(dib.as_ptr() as *const BITMAPINFOHEADER) };
        let colors_used = if bih.biClrUsed != 0 {
            bih.biClrUsed as usize
        } else if bih.biBitCount > 0 && bih.biBitCount <= 8 {
            1usize << bih.biBitCount
        } else {
            0
        };
        let bitfields_bytes = if header_sz == 40 {
            if bih.biCompression == BI_BITFIELDS.0 {
                12
            } else if bih.biCompression == BI_ALPHABITFIELDS {
                16
            } else {
                0
            }
        } else {
            0
        };
        let max_pal = dib.len().saturating_sub(header_sz + bitfields_bytes) / 4;
        14 + header_sz + bitfields_bytes + colors_used.min(max_pal) * 4
    };
    let total_sz = 14usize.checked_add(dib.len()).ok_or("DIB size overflow")?;
    let total_u32 = u32::try_from(total_sz).map_err(|_| "DIB exceeds 4 GB")?;
    let bfh = BITMAPFILEHEADER {
        bfType: 0x4D42, // 'BM'
        bfSize: total_u32,
        bfReserved1: 0,
        bfReserved2: 0,
        bfOffBits: offset.min(total_sz) as u32,
    };
    let mut bmp_bytes = Vec::with_capacity(total_sz);
    let bfh_slice = unsafe {
        std::slice::from_raw_parts(
            (&bfh as *const BITMAPFILEHEADER) as *const u8,
            std::mem::size_of::<BITMAPFILEHEADER>(),
        )
    };
    bmp_bytes.extend_from_slice(bfh_slice);
    bmp_bytes.extend_from_slice(dib);

    unsafe {
        let wic = wic_factory()?;
        let hmem = global_alloc_copy(&bmp_bytes)?;
        let stream = match CreateStreamOnHGlobal(hmem, true) {
            Ok(s) => s,
            Err(e) => {
                let _ = GlobalFree(Some(hmem));
                return Err(format!("{e}"));
            }
        };
        let decoder = wic
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .map_err(|e| format!("{e}"))?;
        let frame = decoder.GetFrame(0).map_err(|e| format!("{e}"))?;
        let src: IWICBitmapSource = windows::core::Interface::cast(&frame).map_err(|e| format!("{e}"))?;
        let (pbgra, w, h) = wic_decode_source_pbgra(&wic, &src)?;
        let mem_bmp = wic
            .CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &pbgra)
            .map_err(|e| format!("{e}"))?;
        let mem_src: IWICBitmapSource = windows::core::Interface::cast(&mem_bmp).map_err(|e| format!("{e}"))?;
        encode_wic_source_to_png(&wic, &mem_src)
    }
}

/// Pastes an image from Windows Clipboard (`PNG`, `CF_DIBV5`/`CF_DIB`, or `CF_HDROP` image file)
/// directly into `<vault_root>/assets/<sha256_16>.<ext>` just like Word / Apple Notes.
pub fn clipboard_paste_image_to_vault(hwnd: HWND, vault_root: &Path) -> Option<(PathBuf, String)> {
    const CF_DIB: u32 = 8;
    const CF_HDROP: u32 = 15;
    const CF_DIBV5: u32 = 17;

    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return None;
        }
        let mut result: Option<(PathBuf, String)> = None;

        const MAX_CLIP_BYTES: usize = 64 * 1024 * 1024;
        // 1. Registered "PNG" format (browsers, Snipping Tool Win+Shift+S, etc.)
        let cf_png = RegisterClipboardFormatW(w!("PNG"));
        if cf_png != 0 {
            if let Ok(h) = GetClipboardData(cf_png) {
                let hmem = HGLOBAL(h.0);
                let sz = GlobalSize(hmem);
                let ptr = GlobalLock(hmem) as *const u8;
                if !ptr.is_null() && sz >= 8 && sz <= MAX_CLIP_BYTES {
                    let bytes = std::slice::from_raw_parts(ptr, sz).to_vec();
                    let _ = GlobalUnlock(hmem);
                    if let Ok(saved) = import_image_bytes_dedup(vault_root, &bytes, "png") {
                        result = Some(saved);
                    }
                } else if !ptr.is_null() {
                    let _ = GlobalUnlock(hmem);
                }
            }
        }

        // 2. CF_DIBV5 / CF_DIB bitmap
        if result.is_none() {
            for fmt in [CF_DIBV5, CF_DIB] {
                if let Ok(h) = GetClipboardData(fmt) {
                    let hmem = HGLOBAL(h.0);
                    let sz = GlobalSize(hmem);
                    let ptr = GlobalLock(hmem) as *const u8;
                    if !ptr.is_null() && sz >= 40 && sz <= MAX_CLIP_BYTES {
                        let dib = std::slice::from_raw_parts(ptr, sz).to_vec();
                        let _ = GlobalUnlock(hmem);
                        if let Ok(png) = read_dib_to_png_bytes(&dib) {
                            if let Ok(saved) = import_image_bytes_dedup(vault_root, &png, "png") {
                                result = Some(saved);
                                break;
                            }
                        }
                    } else if !ptr.is_null() {
                        let _ = GlobalUnlock(hmem);
                    }
                }
            }
        }

        // 3. Copied image file(s) from Windows Explorer (`CF_HDROP`)
        if result.is_none() {
            if let Ok(h) = GetClipboardData(CF_HDROP) {
                let hdrop = HDROP(h.0);
                let count = DragQueryFileW(hdrop, u32::MAX, None);
                if count > 0 {
                    let mut buf = vec![0u16; 1024];
                    let len = DragQueryFileW(hdrop, 0, Some(&mut buf));
                    if len > 0 {
                        let p = PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
                        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
                        if is_supported_image_ext(ext) {
                            if let Ok(saved) = import_image_dedup(vault_root, &p) {
                                result = Some(saved);
                            }
                        }
                    }
                }
            }
        }

        let _ = CloseClipboard();
        result
    }
}

/// Writes BOTH `PNG` and `CF_DIB` formats onto the Windows Clipboard so any app
/// (Word, WhatsApp, Paint, Discord, Slack, Chrome) pastes cleanly.
pub fn clipboard_write_pbgra_and_png(
    hwnd: HWND,
    pbgra: &[u8],
    w: u32,
    h: u32,
    png_bytes: &[u8],
) -> Result<(), String> {
    const CF_DIB: u32 = 8;
    if w == 0 || h == 0 || w > i32::MAX as u32 || h > i32::MAX as u32 {
        return Err("invalid image dimensions".to_owned());
    }
    let row_bytes = (w as usize).checked_mul(4).ok_or("row overflow")?;
    let pixel_bytes = row_bytes.checked_mul(h as usize).ok_or("image buffer overflow")?;
    let img_sz_u32 = u32::try_from(pixel_bytes).map_err(|_| "DIB exceeds 4 GB")?;
    if pbgra.len() < pixel_bytes {
        return Err("invalid pixel buffer".to_owned());
    }
    let bih = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: h as i32, // bottom-up positive height
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: img_sz_u32,
        ..Default::default()
    };
    let mut dib = Vec::with_capacity(40usize.saturating_add(pixel_bytes));
    let bih_slice = unsafe {
        std::slice::from_raw_parts((&bih as *const BITMAPINFOHEADER) as *const u8, 40)
    };
    dib.extend_from_slice(bih_slice);
    for y in (0..h as usize).rev() {
        let row = &pbgra[y * row_bytes..(y + 1) * row_bytes];
        for px in row.chunks_exact(4) {
            dib.push(px[0]);
            dib.push(px[1]);
            dib.push(px[2]);
            dib.push(255);
        }
    }

    unsafe {
        OpenClipboard(Some(hwnd)).map_err(|_| "Could not open clipboard".to_owned())?;
        let _ = EmptyClipboard();
        let cf_png = RegisterClipboardFormatW(w!("PNG"));
        if cf_png != 0 && !png_bytes.is_empty() {
            if let Ok(hmem) = global_alloc_copy(png_bytes) {
                if SetClipboardData(cf_png, Some(HANDLE(hmem.0))).is_err() {
                    let _ = GlobalFree(Some(hmem));
                }
            }
        }
        if let Ok(hdib) = global_alloc_copy(&dib) {
            if SetClipboardData(CF_DIB, Some(HANDLE(hdib.0))).is_err() {
                let _ = GlobalFree(Some(hdib));
            }
        }
        let _ = CloseClipboard();
    }
    Ok(())
}

pub fn clipboard_copy_image_file(hwnd: HWND, path: &Path) -> Result<(), String> {
    let (pbgra, w, h) = decode_image_pbgra(path)?;
    let png = unsafe {
        let wic = wic_factory()?;
        let mem = wic
            .CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &pbgra)
            .map_err(|e| format!("{e}"))?;
        let src: IWICBitmapSource = windows::core::Interface::cast(&mem).map_err(|e| format!("{e}"))?;
        encode_wic_source_to_png(&wic, &src)?
    };
    clipboard_write_pbgra_and_png(hwnd, &pbgra, w, h, &png)
}

#[derive(Clone)]
pub(crate) enum CardBlock {
    Gap(f32),
    Divider,
    Heading { text: String, level: usize },
    Bullet(String),
    Numbered(usize, String),
    Task { done: bool, text: String },
    Callout { is_warn: bool, text: String },
    Code(Vec<String>),
    Table(Vec<Vec<String>>),
    Image { path: PathBuf, width_opt: Option<u32>, align: MediaAlign },
    Paragraph(String),
}

pub(crate) fn parse_numbered_prefix(t: &str) -> Option<(usize, &str)> {
    let digits = t.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 || digits > 4 {
        return None;
    }
    let after = &t[digits..];
    let rest = after.strip_prefix(". ").or_else(|| after.strip_prefix(") "))?;
    let num = t[..digits].parse::<usize>().ok()?;
    Some((num, rest))
}

pub(crate) fn parse_table_cells(t: &str) -> Option<Vec<String>> {
    if !t.starts_with('|') {
        return None;
    }
    let inner = t.trim().trim_start_matches('|').trim_end_matches('|');
    let cells: Vec<String> = inner.split('|').map(|c| clean_markdown_text(c.trim(), false)).collect();
    if cells.is_empty() {
        None
    } else {
        Some(cells)
    }
}

pub(crate) fn is_table_separator(t: &str) -> bool {
    if !t.starts_with('|') {
        return false;
    }
    let inner = t.trim().trim_matches('|');
    !inner.is_empty()
        && inner.split('|').all(|c| {
            let ct = c.trim();
            !ct.is_empty() && ct.chars().all(|ch| ch == '-' || ch == ':' || ch == ' ') && ct.contains('-')
        })
}

pub(crate) fn parse_card_blocks(
    body: &str,
    title: &str,
    note_path: Option<&Path>,
    vault_root: &Path,
) -> Vec<CardBlock> {
    let lines: Vec<&str> = body.lines().collect();
    let mut blocks = Vec::new();
    let mut in_fence = false;
    let mut code_lines: Vec<String> = Vec::new();
    let mut skipped_title = false;
    let mut i = 0usize;
    while i < lines.len() {
        let raw = lines[i];
        i += 1;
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
            code_lines.push(raw.to_owned());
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
        if t.starts_with('|') && i < lines.len() && is_table_separator(lines[i].trim()) {
            let mut rows = Vec::new();
            if let Some(hdr) = parse_table_cells(t) {
                rows.push(hdr);
            }
            i += 1; // skip separator
            while i < lines.len() {
                let rt = lines[i].trim();
                if let Some(row) = parse_table_cells(rt) {
                    rows.push(row);
                    i += 1;
                } else {
                    break;
                }
            }
            if !rows.is_empty() {
                blocks.push(CardBlock::Table(rows));
                continue;
            }
        }
        if let Some((alt_raw, target)) = parse_media_embed(t) {
            let low = target.to_ascii_lowercase();
            let resolved = resolve_note_asset(note_path, vault_root, &target);
            if !low.ends_with(".wav") && !low.ends_with(".ink.json") && resolved.exists() {
                let attrs = parse_media_attrs(alt_raw);
                blocks.push(CardBlock::Image {
                    path: resolved,
                    width_opt: attrs.width_px,
                    align: attrs.align,
                });
                continue;
            }
        }
        if t.starts_with('#') {
            let lvl = t.bytes().take_while(|&b| b == b'#').count().min(4);
            let txt = clean_markdown_text(t[lvl..].trim(), false);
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
            blocks.push(CardBlock::Callout { is_warn, text: clean_markdown_text(clean, false) });
            continue;
        }
        if let Some(rest) = t.strip_prefix("- [x] ").or_else(|| t.strip_prefix("- [X] ")) {
            blocks.push(CardBlock::Task { done: true, text: clean_markdown_text(rest, false) });
            continue;
        }
        if let Some(rest) = t.strip_prefix("- [ ] ") {
            blocks.push(CardBlock::Task { done: false, text: clean_markdown_text(rest, false) });
            continue;
        }
        if let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            blocks.push(CardBlock::Bullet(clean_markdown_text(rest, false)));
            continue;
        }
        if let Some((num, rest)) = parse_numbered_prefix(t) {
            blocks.push(CardBlock::Numbered(num, clean_markdown_text(rest, false)));
            continue;
        }
        blocks.push(CardBlock::Paragraph(clean_markdown_text(t, false)));
    }
    if !code_lines.is_empty() {
        blocks.push(CardBlock::Code(code_lines));
    }
    blocks
}

pub(crate) unsafe fn measure_wrapped_h(
    dwrite: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    text: &str,
    max_w: f32,
) -> f32 {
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

/// Renders a clean shareable long image of a note (including inline photos) returning
/// `(pbgra_pixels, png_bytes, width, height)` for Clipboard copy OR File Save.
pub fn render_note_to_card_buffers(
    d2d: &ID2D1Factory1,
    dwrite: &IDWriteFactory,
    markdown: &str,
    fallback_title: &str,
    note_path: Option<&Path>,
    vault_root: &Path,
    theme_kind: ThemeKind,
) -> Result<(Vec<u8>, Vec<u8>, u32, u32), String> {
    let parsed = parse_note_metadata(markdown, fallback_title);
    let theme = get_theme(theme_kind);
    let width = 1080u32;
    let content_x = 96.0f32;
    let content_w = width as f32 - content_x * 2.0;

    let blocks = parse_card_blocks(&parsed.body, &parsed.title, note_path, vault_root);
    let mut decoded_imgs: Vec<Option<(Vec<u8>, u32, u32)>> = vec![None; blocks.len()];
    for (i, blk) in blocks.iter().enumerate() {
        if let CardBlock::Image { path, .. } = blk {
            decoded_imgs[i] = decode_image_pbgra(path).ok();
        }
    }

    unsafe {
        let title_fmt = dwrite
            .CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 44.0, w!("en-us"))
            .map_err(|e| format!("{e}"))?;
        let h2_fmt = dwrite
            .CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 29.0, w!("en-us"))
            .map_err(|e| format!("{e}"))?;
        let body_fmt = dwrite
            .CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 23.5, w!("en-us"))
            .map_err(|e| format!("{e}"))?;
        let italic_fmt = dwrite
            .CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_ITALIC, DWRITE_FONT_STRETCH_NORMAL, 22.5, w!("en-us"))
            .map_err(|e| format!("{e}"))?;
        let code_fmt = dwrite
            .CreateTextFormat(w!("Cascadia Mono"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 20.5, w!("en-us"))
            .map_err(|e| format!("{e}"))?;
        let meta_fmt = dwrite
            .CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 17.5, w!("en-us"))
            .map_err(|e| format!("{e}"))?;
        for f in [&title_fmt, &h2_fmt, &body_fmt, &italic_fmt, &code_fmt] {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        }

        let title_h = measure_wrapped_h(dwrite, &title_fmt, &parsed.title, content_w);
        let mut cursor_y = 98.0 + title_h + 10.0 + 36.0 + 28.0;
        let mut block_heights: Vec<f32> = Vec::with_capacity(blocks.len());
        for (i, blk) in blocks.iter().enumerate() {
            let bh = match blk {
                CardBlock::Gap(g) => *g,
                CardBlock::Divider => 30.0,
                CardBlock::Heading { text, level } => {
                    let f = if *level <= 2 { &h2_fmt } else { &body_fmt };
                    measure_wrapped_h(dwrite, f, text, content_w) + 12.0
                }
                CardBlock::Bullet(t) => measure_wrapped_h(dwrite, &body_fmt, t, content_w - 28.0) + 10.0,
                CardBlock::Numbered(_, t) => measure_wrapped_h(dwrite, &body_fmt, t, content_w - 36.0) + 10.0,
                CardBlock::Task { text, .. } => measure_wrapped_h(dwrite, &body_fmt, text, content_w - 40.0) + 12.0,
                CardBlock::Callout { text, .. } => measure_wrapped_h(dwrite, &italic_fmt, text, content_w - 48.0) + 32.0,
                CardBlock::Code(lines) => {
                    let joined = lines.join("\n");
                    measure_wrapped_h(dwrite, &code_fmt, &joined, content_w - 44.0) + 38.0
                }
                CardBlock::Table(rows) => rows.len() as f32 * 44.0 + 18.0,
                CardBlock::Image { width_opt, .. } => {
                    if let Some((_, iw, ih)) = &decoded_imgs[i] {
                        let max_dw = width_opt.map(|w| (w as f32 * 1.45).min(content_w)).unwrap_or(content_w);
                        let scale = (max_dw / *iw as f32).min(1.3);
                        let dh = (*ih as f32 * scale).clamp(80.0, 680.0);
                        dh + 24.0
                    } else {
                        0.0
                    }
                }
                CardBlock::Paragraph(t) => measure_wrapped_h(dwrite, &body_fmt, t, content_w) + 10.0,
            };
            block_heights.push(bh);
            cursor_y += bh;
        }
        let est_h = (cursor_y + 120.0).ceil().clamp(480.0, 7200.0) as u32;

        let wic = wic_factory()?;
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
        let brush = rt.CreateSolidColorBrush(&theme.text, None).map_err(|e| format!("{e}"))?;

        rt.BeginDraw();
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        rt.Clear(Some(&theme.rail_bg));

        let card_rect = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: 44.0, top: 44.0, right: width as f32 - 44.0, bottom: est_h as f32 - 44.0 },
            radiusX: 22.0,
            radiusY: 22.0,
        };
        brush.SetColor(&theme.sheet_bg);
        rt.FillRoundedRectangle(&card_rect, &brush);
        brush.SetColor(&theme.border);
        rt.DrawRoundedRectangle(&card_rect, &brush, 1.5, None);

        let tw: Vec<u16> = parsed.title.encode_utf16().collect();
        brush.SetColor(&theme.md_heading);
        rt.DrawText(
            &tw,
            &title_fmt,
            &D2D_RECT_F { left: content_x, top: 94.0, right: content_x + content_w, bottom: 94.0 + title_h + 12.0 },
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        let meta_y = 94.0 + title_h + 10.0;
        let words_str = if parsed.tags.is_empty() {
            format!("{} words", parsed.word_count)
        } else {
            let tg = parsed.tags.iter().take(5).map(|t| format!("#{t}")).collect::<Vec<_>>().join("  ");
            format!("{tg}   ·   {} words", parsed.word_count)
        };
        let mw: Vec<u16> = words_str.encode_utf16().collect();
        brush.SetColor(&theme.text_muted);
        rt.DrawText(
            &mw,
            &meta_fmt,
            &D2D_RECT_F { left: content_x, top: meta_y, right: content_x + content_w, bottom: meta_y + 30.0 },
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );

        let mut y = meta_y + 56.0;
        for (i, (blk, &bh)) in blocks.iter().zip(block_heights.iter()).enumerate() {
            if y > est_h as f32 - 110.0 {
                break;
            }
            match blk {
                CardBlock::Gap(_) => {}
                CardBlock::Divider => {
                    brush.SetColor(&theme.border);
                    rt.FillRectangle(&D2D_RECT_F { left: content_x, top: y + bh * 0.5, right: content_x + content_w, bottom: y + bh * 0.5 + 1.5 }, &brush);
                }
                CardBlock::Heading { text, level } => {
                    let f = if *level <= 2 { &h2_fmt } else { &body_fmt };
                    let lw: Vec<u16> = text.encode_utf16().collect();
                    brush.SetColor(&theme.md_heading);
                    rt.DrawText(&lw, f, &D2D_RECT_F { left: content_x, top: y + 4.0, right: content_x + content_w, bottom: y + bh + 6.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                }
                CardBlock::Bullet(text) => {
                    rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    brush.SetColor(&theme.accent);
                    rt.FillEllipse(&D2D1_ELLIPSE { point: crate::screen_painter::pt(content_x + 8.0, y + 17.0), radiusX: 4.5, radiusY: 4.5 }, &brush);
                    rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                    let lw: Vec<u16> = text.encode_utf16().collect();
                    brush.SetColor(&theme.text);
                    rt.DrawText(&lw, &body_fmt, &D2D_RECT_F { left: content_x + 28.0, top: y, right: content_x + content_w, bottom: y + bh + 4.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                }
                CardBlock::Numbered(num, text) => {
                    let nw: Vec<u16> = format!("{num}.").encode_utf16().collect();
                    brush.SetColor(&theme.accent);
                    rt.DrawText(&nw, &meta_fmt, &D2D_RECT_F { left: content_x, top: y + 3.0, right: content_x + 30.0, bottom: y + bh }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                    let lw: Vec<u16> = text.encode_utf16().collect();
                    brush.SetColor(&theme.text);
                    rt.DrawText(&lw, &body_fmt, &D2D_RECT_F { left: content_x + 34.0, top: y, right: content_x + content_w, bottom: y + bh + 4.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                }
                CardBlock::Task { done, text } => {
                    let bx = content_x;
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
                    rt.DrawText(&lw, &body_fmt, &D2D_RECT_F { left: content_x + 40.0, top: y, right: content_x + content_w, bottom: y + bh + 4.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                }
                CardBlock::Callout { is_warn, text } => {
                    let bar_col = if *is_warn { theme.warn } else { theme.accent };
                    let bg_col = if *is_warn { D2D1_COLOR_F { a: 0.12, ..theme.warn } } else { theme.accent_soft };
                    brush.SetColor(&bg_col);
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: content_x, top: y + 2.0, right: content_x + content_w, bottom: y + bh - 6.0 }, radiusX: 10.0, radiusY: 10.0 }, &brush);
                    brush.SetColor(&bar_col);
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: content_x, top: y + 8.0, right: content_x + 4.5, bottom: y + bh - 12.0 }, radiusX: 2.2, radiusY: 2.2 }, &brush);
                    let lw: Vec<u16> = text.encode_utf16().collect();
                    brush.SetColor(&theme.text);
                    rt.DrawText(&lw, &italic_fmt, &D2D_RECT_F { left: content_x + 24.0, top: y + 14.0, right: content_x + content_w - 20.0, bottom: y + bh - 8.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                }
                CardBlock::Code(lines) => {
                    brush.SetColor(&theme.md_code_bg);
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: content_x, top: y + 2.0, right: content_x + content_w, bottom: y + bh - 6.0 }, radiusX: 10.0, radiusY: 10.0 }, &brush);
                    let joined = lines.join("\n");
                    let lw: Vec<u16> = joined.encode_utf16().collect();
                    brush.SetColor(&theme.md_code);
                    rt.DrawText(&lw, &code_fmt, &D2D_RECT_F { left: content_x + 20.0, top: y + 16.0, right: content_x + content_w - 20.0, bottom: y + bh - 8.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                }
                CardBlock::Table(rows) => {
                    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
                    let cw = content_w / cols as f32;
                    let rh = 44.0f32;
                    for (ri, row) in rows.iter().enumerate() {
                        let ry = y + ri as f32 * rh;
                        if ri == 0 {
                            brush.SetColor(&theme.table_header_bg);
                            rt.FillRectangle(&D2D_RECT_F { left: content_x, top: ry, right: content_x + content_w, bottom: ry + rh }, &brush);
                        }
                        brush.SetColor(&theme.border);
                        rt.DrawRectangle(&D2D_RECT_F { left: content_x, top: ry, right: content_x + content_w, bottom: ry + rh }, &brush, 1.0, None);
                        for (ci, cell) in row.iter().take(cols).enumerate() {
                            let cx = content_x + ci as f32 * cw;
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
                    if let Some((px, iw, ih)) = &decoded_imgs[i] {
                        let max_dw = width_opt.map(|w| (w as f32 * 1.45).min(content_w)).unwrap_or(content_w);
                        let scale = (max_dw / *iw as f32).min(1.3);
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
                        if let Ok(d2d_bmp) = rt.CreateBitmap(
                            windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U { width: *iw, height: *ih },
                            Some(px.as_ptr() as *const _),
                            *iw * 4,
                            &bprops,
                        ) {
                            let dx = match align {
                                MediaAlign::Left => content_x,
                                MediaAlign::Center => content_x + (content_w - dw) * 0.5,
                                MediaAlign::Right => content_x + content_w - dw,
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
                    rt.DrawText(&lw, &body_fmt, &D2D_RECT_F { left: content_x, top: y, right: content_x + content_w, bottom: y + bh + 4.0 }, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                }
            }
            y += bh;
        }

        rt.EndDraw(None, None)
            .map_err(|e| format!("PNG render EndDraw failed: {e}"))?;

        let src: IWICBitmapSource = windows::core::Interface::cast(&bmp).map_err(|e| format!("{e}"))?;
        let png_bytes = encode_wic_source_to_png(&wic, &src)?;
        let (pbgra, out_w, out_h) = wic_decode_source_pbgra_full(&wic, &src)?;
        Ok((pbgra, png_bytes, out_w, out_h))
    }
}

pub fn export_note_to_png_card(
    d2d: &ID2D1Factory1,
    dwrite: &IDWriteFactory,
    markdown: &str,
    fallback_title: &str,
    note_path: Option<&Path>,
    vault_root: &Path,
    theme_kind: ThemeKind,
    out_path: &Path,
) -> Result<PathBuf, String> {
    let (_pbgra, png_bytes, _w, _h) = render_note_to_card_buffers(
        d2d,
        dwrite,
        markdown,
        fallback_title,
        note_path,
        vault_root,
        theme_kind,
    )?;
    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(out_path, &png_bytes).map_err(|e| format!("write PNG failed: {e}"))?;
    Ok(out_path.to_path_buf())
}
