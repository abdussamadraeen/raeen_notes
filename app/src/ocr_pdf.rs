use std::path::Path;

use windows::core::HSTRING;
use windows::Data::Pdf::PdfDocument;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapDecoder, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::{FileAccessMode, StorageFile};

/// Extracts text from an image file using Windows' free, built-in, offline OCR engine.
/// Uses the user's installed profile languages first, then falls back to `en-US` / `en-GB`
/// or the first available installed recognizer language.
pub fn ocr_image_file(path: &Path) -> Result<String, String> {
    let abs = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let clean = abs.to_string_lossy();
    let clean = clean.strip_prefix(r"\\?\").unwrap_or(&clean);

    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(clean))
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
        .GetSoftwareBitmapAsync()
        .map_err(|e| format!("bitmap extract failed: {e}"))?
        .join()
        .map_err(|e| format!("bitmap wait failed: {e}"))?;

    ocr_software_bitmap(&bmp)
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
    let clean = abs.to_string_lossy();
    let clean = clean.strip_prefix(r"\\?\").unwrap_or(&clean);
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(clean))
        .map_err(|e| format!("open PDF failed: {e}"))?
        .join()
        .map_err(|e| format!("load PDF file failed: {e}"))?;
    let doc = PdfDocument::LoadFromFileAsync(&file)
        .map_err(|e| format!("parse PDF failed: {e}"))?
        .join()
        .map_err(|e| format!("parse PDF wait failed: {e}"))?;
    doc.PageCount().map_err(|e| format!("PDF page count failed: {e}"))
}
