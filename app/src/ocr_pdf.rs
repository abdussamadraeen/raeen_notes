use std::path::Path;

use windows::core::HSTRING;
use windows::Data::Pdf::PdfDocument;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::{FileAccessMode, StorageFile};

fn strip_win_verbatim_path(abs: &Path) -> String {
    let clean = abs.to_string_lossy();
    if let Some(unc) = clean.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = clean.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        clean.into_owned()
    }
}

/// Extracts text from an image file using Windows' free, built-in, offline OCR engine.
/// Uses the user's installed profile languages first, then falls back to `en-US` / `en-GB`
/// or the first available installed recognizer language.
pub fn ocr_image_file(path: &Path) -> Result<String, String> {
    let abs = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let clean = strip_win_verbatim_path(&abs);

    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(clean.as_str()))
        .map_err(|e| format!("open image for OCR failed: {e}"))?
        .join()
        .map_err(|e| format!("load image for OCR failed: {e}"))?;
    let stream = file
        .OpenAsync(FileAccessMode::Read)
        .map_err(|e| format!("open stream failed: {e}"))?
        .join()
        .map_err(|e| format!("read stream failed: {e}"))?;
    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|e| format!("image decode failed: {e}"))?
        .join()
        .map_err(|e| format!("image decode wait failed: {e}"))?;
    let bmp = decoder
        .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)
        .map_err(|e| format!("bitmap extract failed: {e}"))?
        .join()
        .map_err(|e| format!("bitmap wait failed: {e}"))?;

    ocr_software_bitmap(&bmp)
}

/// One recognized OCR word with normalized `[0.0, 1.0]` coordinates relative to the bitmap.
#[derive(Clone, Debug, PartialEq)]
pub struct OcrWordBox {
    pub text: String,
    pub x_norm: f32,
    pub y_norm: f32,
    pub w_norm: f32,
    pub h_norm: f32,
}

/// Runs free offline Windows OCR on an in-memory `SoftwareBitmap` and returns positioned word boxes.
pub fn ocr_software_bitmap_words(bmp: &SoftwareBitmap) -> Result<Vec<OcrWordBox>, String> {
    let bw = bmp.PixelWidth().map_err(|e| format!("OCR bitmap width failed: {e}"))? as f32;
    let bh = bmp.PixelHeight().map_err(|e| format!("OCR bitmap height failed: {e}"))? as f32;
    if bw <= 0.0 || bh <= 0.0 {
        return Ok(Vec::new());
    }
    let engine = create_best_ocr_engine()?;
    let result = engine
        .RecognizeAsync(bmp)
        .map_err(|e| format!("OCR recognize failed: {e}"))?
        .join()
        .map_err(|e| format!("OCR wait failed: {e}"))?;

    let lines = result.Lines().map_err(|e| format!("OCR lines failed: {e}"))?;
    let mut out = Vec::new();
    for line in lines {
        let Ok(words) = line.Words() else { continue };
        for word in words {
            let Ok(text) = word.Text() else { continue };
            let text_str = text.to_string();
            if text_str.is_empty() {
                continue;
            }
            let Ok(rc) = word.BoundingRect() else { continue };
            out.push(OcrWordBox {
                text: text_str,
                x_norm: (rc.X / bw).clamp(0.0, 1.0),
                y_norm: (rc.Y / bh).clamp(0.0, 1.0),
                w_norm: (rc.Width / bw).clamp(0.0, 1.0),
                h_norm: (rc.Height / bh).clamp(0.0, 1.0),
            });
        }
    }
    Ok(out)
}

/// Runs free offline Windows OCR directly on an in-memory `SoftwareBitmap` (zero temp files!).
pub fn ocr_software_bitmap(bmp: &SoftwareBitmap) -> Result<String, String> {
    let engine = create_best_ocr_engine()?;
    let result = engine
        .RecognizeAsync(bmp)
        .map_err(|e| format!("OCR recognize failed: {e}"))?
        .join()
        .map_err(|e| format!("OCR wait failed: {e}"))?;

    let lines = result.Lines().map_err(|e| format!("OCR lines failed: {e}"))?;
    let count = lines.Size().unwrap_or(0);
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count {
        if let Ok(line) = lines.GetAt(i) {
            if let Ok(text) = line.Text() {
                let s = text.to_string();
                if !s.trim().is_empty() {
                    out.push(s);
                }
            }
        }
    }
    if out.is_empty() {
        let full = result.Text().map(|t| t.to_string()).unwrap_or_default();
        return Ok(full.trim().to_owned());
    }
    Ok(out.join("\n"))
}

fn create_best_ocr_engine() -> Result<OcrEngine, String> {
    if let Ok(eng) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(eng);
    }
    for tag in ["en-US", "en-GB"] {
        if let Ok(lang) = Language::CreateLanguage(&HSTRING::from(tag)) {
            if let Ok(eng) = OcrEngine::TryCreateFromLanguage(&lang) {
                return Ok(eng);
            }
        }
    }
    if let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() {
        if langs.Size().unwrap_or(0) > 0 {
            if let Ok(lang) = langs.GetAt(0) {
                if let Ok(eng) = OcrEngine::TryCreateFromLanguage(&lang) {
                    return Ok(eng);
                }
            }
        }
    }
    Err("No Windows OCR language pack installed (install English in Windows Settings -> Time & language -> Language).".to_owned())
}

/// Opens a PDF with Windows' built-in `Windows.Data.Pdf` engine and returns its page count.
pub fn pdf_page_count(pdf_path: &Path) -> Result<u32, String> {
    let abs = pdf_path
        .canonicalize()
        .unwrap_or_else(|_| pdf_path.to_path_buf());
    let clean = strip_win_verbatim_path(&abs);
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(clean.as_str()))
        .map_err(|e| format!("open PDF failed: {e}"))?
        .join()
        .map_err(|e| format!("load PDF file failed: {e}"))?;
    let doc = PdfDocument::LoadFromFileAsync(&file)
        .map_err(|e| format!("parse PDF failed: {e}"))?
        .join()
        .map_err(|e| format!("parse PDF wait failed: {e}"))?;
    doc.PageCount().map_err(|e| format!("PDF page count failed: {e}"))
}
