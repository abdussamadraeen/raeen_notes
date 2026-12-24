use std::fs;
use std::path::Path;

use windows::core::HSTRING;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Globalization::Language;
use windows::Graphics::Imaging::BitmapDecoder;
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
use windows::Storage::{FileAccessMode, StorageFile};

use crate::crypto_lock::sha256_hex;

/// Extracts text from an image file using Windows' free, built-in, offline OCR engine.
/// Uses the user's installed profile languages first, then falls back to `en-US` / `en-GB`
/// or the first available installed recognizer language.
pub fn ocr_image_file(path: &Path) -> Result<String, String> {
    let abs = path
        .canonicalize()
        .unwrap_or_else(|_| path.to_path_buf());
    // Strip Windows extended verbatim prefix (`\\?\`) because StorageFile expects a normal path.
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

    let engine = create_best_ocr_engine()?;
    let result = engine
        .RecognizeAsync(&bmp)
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
    let doc = load_pdf_doc(pdf_path)?;
    doc.PageCount().map_err(|e| format!("PDF page count failed: {e}"))
}

fn load_pdf_doc(pdf_path: &Path) -> Result<PdfDocument, String> {
    let abs = pdf_path
        .canonicalize()
        .unwrap_or_else(|_| pdf_path.to_path_buf());
    let clean = abs.to_string_lossy();
    let clean = clean.strip_prefix(r"\\?\").unwrap_or(&clean);
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(clean))
        .map_err(|e| format!("open PDF failed: {e}"))?
        .join()
        .map_err(|e| format!("load PDF file failed: {e}"))?;
    PdfDocument::LoadFromFileAsync(&file)
        .map_err(|e| format!("parse PDF failed: {e}"))?
        .join()
        .map_err(|e| format!("parse PDF wait failed: {e}"))
}

/// Imports a PDF into the vault by saving its original copy in `<vault>/assets/`
/// and rendering crisp PNG page images via `Windows.Data.Pdf` (cached by content hash).
/// Returns `(note_markdown, rendered_pages, total_pages)`.
pub fn import_pdf_to_markdown(
    vault_root: &Path,
    pdf_path: &Path,
    max_pages: u32,
) -> Result<(String, u32, u32), String> {
    let pdf_bytes = fs::read(pdf_path).map_err(|e| format!("read PDF failed: {e}"))?;
    let hash = &sha256_hex(&pdf_bytes)[..12];
    let assets_dir = vault_root.join("assets");
    fs::create_dir_all(&assets_dir).map_err(|e| format!("create assets dir failed: {e}"))?;

    let pdf_copy = assets_dir.join(format!("doc_{hash}.pdf"));
    if !pdf_copy.exists() {
        fs::write(&pdf_copy, &pdf_bytes).map_err(|e| format!("copy PDF failed: {e}"))?;
    }

    let doc = load_pdf_doc(&pdf_copy)?;
    let total = doc.PageCount().map_err(|e| format!("PDF page count failed: {e}"))?;
    let count = total.min(max_pages.max(1));

    let title = pdf_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("PDF Document");

    let mut md = format!("# {title}\n\n");
    md.push_str(&format!(
        "> [!NOTE] Imported PDF ({count} of {total} pages). Right-click any page → **Copy Text (OCR)** to extract text offline.\n\n"
    ));

    for page_idx in 0..count {
        let out_name = format!("pdf_{hash}_p{:03}.png", page_idx + 1);
        let out_path = assets_dir.join(&out_name);
        if !out_path.exists() {
            let page = doc
                .GetPage(page_idx)
                .map_err(|e| format!("PDF page {} failed: {e}", page_idx + 1))?;
            let size = page.Size().map_err(|e| format!("page size failed: {e}"))?;
            let target_w = 1400u32;
            let scale = if size.Width > 1.0 {
                (target_w as f32 / size.Width).clamp(1.0, 2.5)
            } else {
                1.5
            };
            let opts = PdfPageRenderOptions::new()
                .map_err(|e| format!("PDF render opts failed: {e}"))?;
            let _ = opts.SetDestinationWidth((size.Width * scale).round().max(600.0) as u32);
            let _ = opts.SetDestinationHeight((size.Height * scale).round().max(600.0) as u32);

            let stream = InMemoryRandomAccessStream::new()
                .map_err(|e| format!("PDF mem stream failed: {e}"))?;
            page.RenderWithOptionsToStreamAsync(&stream, &opts)
                .map_err(|e| format!("PDF render failed: {e}"))?
                .join()
                .map_err(|e| format!("PDF render wait failed: {e}"))?;

            let byte_len = stream.Size().map_err(|e| format!("stream size failed: {e}"))? as u32;
            if byte_len > 0 {
                stream.Seek(0).map_err(|e| format!("stream seek failed: {e}"))?;
                let reader = DataReader::CreateDataReader(&stream)
                    .map_err(|e| format!("DataReader failed: {e}"))?;
                reader
                    .LoadAsync(byte_len)
                    .map_err(|e| format!("stream load failed: {e}"))?
                    .join()
                    .map_err(|e| format!("stream load wait failed: {e}"))?;
                let mut buf = vec![0u8; byte_len as usize];
                reader
                    .ReadBytes(&mut buf)
                    .map_err(|e| format!("ReadBytes failed: {e}"))?;
                fs::write(&out_path, &buf).map_err(|e| format!("write page PNG failed: {e}"))?;
            }
        }
        md.push_str(&format!(
            "![Page {}|w=700|center](assets/{out_name})\n\n",
            page_idx + 1
        ));
    }

    if total > count {
        md.push_str(&format!(
            "---\n*Showing first {count} of {total} pages.*\n"
        ));
    }

    Ok((md, count, total))
}
