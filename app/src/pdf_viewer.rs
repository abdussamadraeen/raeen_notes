use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use slate_core::Json;
use windows::core::HSTRING;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, SoftwareBitmap,
};
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
use windows::Storage::StorageFile;

use crate::crypto_lock::sha256_hex;

/// Normalized PDF annotation tool — Xournal++-style vector layer over untouched PDF pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PdfTool {
    #[default]
    Hand,
    Pen,
    Highlight,
    Rect,
    Eraser,
}

pub const PDF_INK_PALETTE: &[u32] = &[
    0x1F2937, // charcoal
    0x2563EB, // royal blue
    0xDC2626, // crimson
    0x16A34A, // emerald
    0xF59E0B, // amber highlight
    0x9333EA, // violet
];

#[derive(Clone, Debug)]
pub enum PdfAnnot {
    Stroke {
        color_rgb: u32,
        width_pt: f32,
        alpha: f32,
        /// Normalized coordinates in page point space `[0..w_pt, 0..h_pt]`.
        points: Vec<(f32, f32)>,
    },
    Rect {
        color_rgb: u32,
        alpha: f32,
        filled: bool,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
    },
}

#[derive(Clone, Debug)]
pub struct PdfTabState {
    pub path: PathBuf,
    pub doc_hash: String,
    pub page_count: u32,
    /// `(width_pt, height_pt)` per page (72 pt = 1 inch).
    pub page_sizes: Vec<(f32, f32)>,
    pub zoom: f32,
    pub tool: PdfTool,
    pub color_rgb: u32,
    /// 0 = Fine, 1 = Medium, 2 = Thick (Samsung Notes / Paint-style stroke weight).
    pub stroke_size: u8,
    /// Vector annotation layer indexed by 0-based page number.
    pub annots: HashMap<u32, Vec<PdfAnnot>>,
    pub active_annot: Option<(u32, PdfAnnot)>,
    pub current_page: u32,
    pub dirty_annots: bool,
}

impl PdfTabState {
    pub fn open(path: &Path) -> Result<Self, String> {
        let abs = path
            .canonicalize()
            .unwrap_or_else(|_| path.to_path_buf());
        let bytes = fs::read(&abs).map_err(|e| format!("read PDF failed: {e}"))?;
        let doc_hash = sha256_hex(&bytes)[..16].to_owned();

        let doc = load_winrt_pdf(&abs)?;
        let count = doc
            .PageCount()
            .map_err(|e| format!("PDF page count failed: {e}"))?;
        if count == 0 {
            return Err("PDF has 0 pages".to_owned());
        }
        let mut page_sizes = Vec::with_capacity(count as usize);
        for i in 0..count {
            let sz = doc
                .GetPage(i)
                .and_then(|p| p.Size())
                .map(|s| ((s.Width).max(100.0), (s.Height).max(100.0)))
                .unwrap_or((612.0, 792.0));
            page_sizes.push(sz);
        }

        let mut st = Self {
            path: abs,
            doc_hash,
            page_count: count,
            page_sizes,
            zoom: 1.15,
            tool: PdfTool::Hand,
            color_rgb: 0xDC2626,
            stroke_size: 1,
            annots: HashMap::new(),
            active_annot: None,
            current_page: 0,
            dirty_annots: false,
        };
        st.load_sidecar_annots();
        Ok(st)
    }

    pub fn annot_store_path(&self) -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join("Slate").join("pdf-annots");
        let _ = fs::create_dir_all(&dir);
        dir.join(format!("{}.json", self.doc_hash))
    }

    pub fn save_sidecar_annots(&mut self) {
        let mut root = Json::obj();
        for (&pg, items) in &self.annots {
            if items.is_empty() {
                continue;
            }
            let arr: Vec<Json> = items
                .iter()
                .map(|a| {
                    let mut o = Json::obj();
                    match a {
                        PdfAnnot::Stroke {
                            color_rgb,
                            width_pt,
                            alpha,
                            points,
                        } => {
                            o.insert("t".into(), Json::Str("s".into()));
                            o.insert("c".into(), Json::Int(*color_rgb as i64));
                            o.insert("w".into(), Json::Num(*width_pt as f64));
                            o.insert("a".into(), Json::Num(*alpha as f64));
                            let pts: Vec<Json> = points
                                .iter()
                                .map(|&(x, y)| {
                                    Json::Arr(vec![Json::Num(x as f64), Json::Num(y as f64)])
                                })
                                .collect();
                            o.insert("p".into(), Json::Arr(pts));
                        }
                        PdfAnnot::Rect {
                            color_rgb,
                            alpha,
                            filled,
                            x0,
                            y0,
                            x1,
                            y1,
                        } => {
                            o.insert("t".into(), Json::Str("r".into()));
                            o.insert("c".into(), Json::Int(*color_rgb as i64));
                            o.insert("a".into(), Json::Num(*alpha as f64));
                            o.insert("f".into(), Json::Bool(*filled));
                            o.insert("x0".into(), Json::Num(*x0 as f64));
                            o.insert("y0".into(), Json::Num(*y0 as f64));
                            o.insert("x1".into(), Json::Num(*x1 as f64));
                            o.insert("y1".into(), Json::Num(*y1 as f64));
                        }
                    }
                    Json::Obj(o)
                })
                .collect();
            root.insert(pg.to_string(), Json::Arr(arr));
        }
        let _ = fs::write(
            self.annot_store_path(),
            Json::Obj(root).to_json_string().as_bytes(),
        );
        self.dirty_annots = false;
    }

    pub fn load_sidecar_annots(&mut self) {
        let Ok(raw) = fs::read_to_string(self.annot_store_path()) else {
            return;
        };
        let Ok(Json::Obj(map)) = Json::parse(&raw) else {
            return;
        };
        for (k, v) in map {
            let Ok(pg) = k.parse::<u32>() else { continue };
            let Json::Arr(arr) = v else { continue };
            let mut list = Vec::new();
            for item in arr {
                let Some(t) = item.get("t").and_then(|x| x.as_str()) else {
                    continue;
                };
                let c = item.get("c").and_then(|x| x.as_i64()).unwrap_or(0xDC2626) as u32;
                let a = item.get("a").and_then(json_num).unwrap_or(1.0);
                if t == "s" {
                    let w = item.get("w").and_then(json_num).unwrap_or(2.2);
                    let mut pts = Vec::new();
                    if let Some(Json::Arr(pa)) = item.get("p") {
                        for pair in pa {
                            if let Json::Arr(xy) = pair {
                                if xy.len() >= 2 {
                                    if let (Some(x), Some(y)) = (json_num(&xy[0]), json_num(&xy[1])) {
                                        pts.push((x, y));
                                    }
                                }
                            }
                        }
                    }
                    if !pts.is_empty() {
                        list.push(PdfAnnot::Stroke {
                            color_rgb: c,
                            width_pt: w,
                            alpha: a,
                            points: pts,
                        });
                    }
                } else if t == "r" {
                    let filled = item.get("f").and_then(|x| x.as_bool()).unwrap_or(false);
                    let x0 = item.get("x0").and_then(json_num).unwrap_or(0.0);
                    let y0 = item.get("y0").and_then(json_num).unwrap_or(0.0);
                    let x1 = item.get("x1").and_then(json_num).unwrap_or(0.0);
                    let y1 = item.get("y1").and_then(json_num).unwrap_or(0.0);
                    list.push(PdfAnnot::Rect {
                        color_rgb: c,
                        alpha: a,
                        filled,
                        x0,
                        y0,
                        x1,
                        y1,
                    });
                }
            }
            if !list.is_empty() {
                self.annots.insert(pg, list);
            }
        }
    }

    pub fn begin_draw(&mut self, page_idx: u32, px_pt: f32, py_pt: f32) {
        self.current_page = page_idx;
        match self.tool {
            PdfTool::Hand => {}
            PdfTool::Eraser => {
                self.erase_near(page_idx, px_pt, py_pt);
            }
            PdfTool::Pen => {
                let w = match self.stroke_size { 0 => 1.4, 2 => 4.8, _ => 2.5 };
                self.active_annot = Some((
                    page_idx,
                    PdfAnnot::Stroke {
                        color_rgb: self.color_rgb,
                        width_pt: w,
                        alpha: 1.0,
                        points: vec![(px_pt, py_pt)],
                    },
                ));
            }
            PdfTool::Highlight => {
                let w = match self.stroke_size { 0 => 10.0, 2 => 24.0, _ => 15.0 };
                self.active_annot = Some((
                    page_idx,
                    PdfAnnot::Stroke {
                        color_rgb: self.color_rgb,
                        width_pt: w,
                        alpha: 0.30,
                        points: vec![(px_pt, py_pt)],
                    },
                ));
            }
            PdfTool::Rect => {
                self.active_annot = Some((
                    page_idx,
                    PdfAnnot::Rect {
                        color_rgb: self.color_rgb,
                        alpha: 0.25,
                        filled: true,
                        x0: px_pt,
                        y0: py_pt,
                        x1: px_pt,
                        y1: py_pt,
                    },
                ));
            }
        }
    }

    pub fn move_draw(&mut self, page_idx: u32, px_pt: f32, py_pt: f32) {
        if self.tool == PdfTool::Eraser {
            self.erase_near(page_idx, px_pt, py_pt);
            return;
        }
        if let Some((ap, ref mut annot)) = self.active_annot {
            if ap != page_idx {
                return;
            }
            match annot {
                PdfAnnot::Stroke { points, .. } => {
                    if let Some(&(lx, ly)) = points.last() {
                        let d2 = (px_pt - lx) * (px_pt - lx) + (py_pt - ly) * (py_pt - ly);
                        if d2 < 2.2 * 2.2 {
                            return;
                        }
                    }
                    points.push((px_pt, py_pt));
                }
                PdfAnnot::Rect { x1, y1, .. } => {
                    *x1 = px_pt;
                    *y1 = py_pt;
                }
            }
        }
    }

    pub fn end_draw(&mut self) {
        if let Some((pg, annot)) = self.active_annot.take() {
            let valid = match &annot {
                PdfAnnot::Stroke { points, .. } => !points.is_empty(),
                PdfAnnot::Rect { x0, y0, x1, y1, .. } => {
                    (x1 - x0).abs() > 3.0 || (y1 - y0).abs() > 3.0
                }
            };
            if valid {
                self.annots.entry(pg).or_default().push(annot);
                self.dirty_annots = true;
                self.save_sidecar_annots();
            }
        }
    }

    fn erase_near(&mut self, page_idx: u32, px_pt: f32, py_pt: f32) {
        if let Some(list) = self.annots.get_mut(&page_idx) {
            let r2 = 14.0 * 14.0;
            let before = list.len();
            list.retain(|a| match a {
                PdfAnnot::Stroke { points, .. } => !points
                    .iter()
                    .any(|&(x, y)| (x - px_pt).powi(2) + (y - py_pt).powi(2) <= r2),
                PdfAnnot::Rect { x0, y0, x1, y1, .. } => {
                    let (minx, maxx) = (x0.min(*x1) - 6.0, x0.max(*x1) + 6.0);
                    let (miny, maxy) = (y0.min(*y1) - 6.0, y0.max(*y1) + 6.0);
                    !(px_pt >= minx && px_pt <= maxx && py_pt >= miny && py_pt <= maxy)
                }
            });
            if list.len() != before {
                self.dirty_annots = true;
                self.save_sidecar_annots();
            }
        }
    }

    pub fn undo_page(&mut self, page_idx: u32) {
        if let Some(list) = self.annots.get_mut(&page_idx) {
            if list.pop().is_some() {
                self.dirty_annots = true;
                self.save_sidecar_annots();
            }
        }
    }

    pub fn clear_page(&mut self, page_idx: u32) {
        if self.annots.remove(&page_idx).is_some() {
            self.dirty_annots = true;
            self.save_sidecar_annots();
        }
    }
}

pub fn load_winrt_pdf(pdf_path: &Path) -> Result<PdfDocument, String> {
    let abs = pdf_path
        .canonicalize()
        .unwrap_or_else(|_| pdf_path.to_path_buf());
    let clean = abs.to_string_lossy();
    let clean = clean.strip_prefix(r"\\?\").unwrap_or(&clean);
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(clean))
        .map_err(|e| format!("open PDF failed: {e}"))?
        .join()
        .map_err(|e| format!("load PDF failed: {e}"))?;
    PdfDocument::LoadFromFileAsync(&file)
        .map_err(|e| format!("parse PDF failed: {e}"))?
        .join()
        .map_err(|e| format!("parse PDF wait failed: {e}"))
}

/// Renders one PDF page completely **in memory** to premultiplied BGRA pixels (`zero PNGs on disk!`).
pub fn render_pdf_page_pbgra(
    pdf_path: &Path,
    page_idx: u32,
    target_width_px: u32,
) -> Result<(Vec<u8>, u32, u32), String> {
    let doc = load_winrt_pdf(pdf_path)?;
    let page = doc
        .GetPage(page_idx)
        .map_err(|e| format!("PDF page {page_idx} failed: {e}"))?;
    let sz = page.Size().map_err(|e| format!("page size failed: {e}"))?;
    let w_px = target_width_px.clamp(160, 2400);
    let h_px = ((sz.Height.max(1.0) / sz.Width.max(1.0)) * w_px as f32)
        .round()
        .clamp(160.0, 3200.0) as u32;

    let opts = PdfPageRenderOptions::new().map_err(|e| format!("render opts: {e}"))?;
    let _ = opts.SetDestinationWidth(w_px);
    let _ = opts.SetDestinationHeight(h_px);

    let stream = InMemoryRandomAccessStream::new().map_err(|e| format!("mem stream: {e}"))?;
    page.RenderWithOptionsToStreamAsync(&stream, &opts)
        .map_err(|e| format!("render async: {e}"))?
        .join()
        .map_err(|e| format!("render wait: {e}"))?;

    stream.Seek(0).map_err(|e| format!("seek: {e}"))?;
    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|e| format!("decode stream: {e}"))?
        .join()
        .map_err(|e| format!("decode wait: {e}"))?;
    let bmp: SoftwareBitmap = decoder
        .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)
        .map_err(|e| format!("convert bmp: {e}"))?
        .join()
        .map_err(|e| format!("convert wait: {e}"))?;

    let bw = bmp.PixelWidth().map_err(|e| format!("pw: {e}"))? as u32;
    let bh = bmp.PixelHeight().map_err(|e| format!("ph: {e}"))? as u32;
    let buf = windows::Storage::Streams::Buffer::Create(bw * bh * 4)
        .map_err(|e| format!("buffer: {e}"))?;
    bmp.CopyToBuffer(&buf).map_err(|e| format!("copy buf: {e}"))?;

    let reader = DataReader::FromBuffer(&buf).map_err(|e| format!("DataReader: {e}"))?;
    let mut pixels = vec![0u8; (bw * bh * 4) as usize];
    reader
        .ReadBytes(&mut pixels)
        .map_err(|e| format!("read pixels: {e}"))?;
    Ok((pixels, bw, bh))
}

/// Runs free offline Windows OCR directly on an **in-memory** rendered PDF page (no PNG written!).
pub fn ocr_pdf_page_in_memory(pdf_path: &Path, page_idx: u32) -> Result<String, String> {
    let doc = load_winrt_pdf(pdf_path)?;
    let page = doc
        .GetPage(page_idx)
        .map_err(|e| format!("PDF page {page_idx} failed: {e}"))?;
    let sz = page.Size().map_err(|e| format!("page size failed: {e}"))?;
    let w_px = 1400u32;
    let h_px = ((sz.Height.max(1.0) / sz.Width.max(1.0)) * w_px as f32)
        .round()
        .clamp(400.0, 2600.0) as u32;
    let opts = PdfPageRenderOptions::new().map_err(|e| format!("render opts: {e}"))?;
    let _ = opts.SetDestinationWidth(w_px);
    let _ = opts.SetDestinationHeight(h_px);

    let stream = InMemoryRandomAccessStream::new().map_err(|e| format!("mem stream: {e}"))?;
    page.RenderWithOptionsToStreamAsync(&stream, &opts)
        .map_err(|e| format!("render async: {e}"))?
        .join()
        .map_err(|e| format!("render wait: {e}"))?;
    stream.Seek(0).map_err(|e| format!("seek: {e}"))?;
    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|e| format!("decode stream: {e}"))?
        .join()
        .map_err(|e| format!("decode wait: {e}"))?;
    let bmp = decoder
        .GetSoftwareBitmapAsync()
        .map_err(|e| format!("bitmap: {e}"))?
        .join()
        .map_err(|e| format!("bitmap wait: {e}"))?;
    crate::ocr_pdf::ocr_software_bitmap(&bmp)
}

/// PdfCraft-inspired pure-Rust **ISO 32000 incremental PDF update** writer!
/// Appends real `/Ink` and `/Square` annotation dictionaries + updated page `/Annots`
/// right after the original PDF bytes (`original_bytes[..]` stays 100% untouched!).
/// Edge, Chrome, Adobe Acrobat, and mobile PDF viewers display them natively.
pub fn save_annotated_pdf_incremental(
    src_pdf: &Path,
    dst_pdf: &Path,
    page_sizes: &[(f32, f32)],
    annots_by_page: &HashMap<u32, Vec<PdfAnnot>>,
) -> Result<usize, String> {
    let orig = fs::read(src_pdf).map_err(|e| format!("read source PDF failed: {e}"))?;
    let text = String::from_utf8_lossy(&orig);

    // Locate previous startxref + classic trailer /Size & /Root
    let prev_xref = find_last_startxref(&text)
        .ok_or("PDF uses an unsupported xref layout; annotations remain safely saved in Slate.")?;
    let trailer_pos = text
        .rfind("trailer")
        .ok_or("PDF uses PDF 1.5+ xref streams; annotations remain safely saved in Slate.")?;
    let trailer_slice = &text[trailer_pos..];
    let orig_size = parse_dict_int(trailer_slice, "/Size")
        .ok_or("Could not read PDF /Size")? as u32;
    let root_ref = parse_dict_ref(trailer_slice, "/Root")
        .ok_or("Could not read PDF /Root")?;

    // Collect page object references via classic `/Pages` `/Kids [...]` walk.
    let page_refs = collect_classic_page_refs(&text, root_ref.0)?;
    if page_refs.is_empty() {
        return Err("No editable page objects found; annotations remain safely saved in Slate.".to_owned());
    }

    let mut out = orig.clone();
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }

    let mut next_id = orig_size.max(1);
    let mut new_objs: Vec<(u32, usize)> = Vec::new();
    let mut total_written = 0usize;

    let mut sorted_pages: Vec<u32> = annots_by_page.keys().copied().collect();
    sorted_pages.sort_unstable();

    for pg_idx in sorted_pages {
        let Some(items) = annots_by_page.get(&pg_idx) else {
            continue;
        };
        if items.is_empty() {
            continue;
        }
        let Some(&(page_obj_id, page_obj_gen)) = page_refs.get(pg_idx as usize) else {
            continue;
        };
        let &(_pw, ph) = page_sizes.get(pg_idx as usize).unwrap_or(&(612.0, 792.0));

        let Some(orig_page_dict) = extract_obj_dict(&text, page_obj_id) else {
            continue;
        };
        let mut annot_refs_str = extract_existing_annots(&orig_page_dict);

        for a in items {
            let aid = next_id;
            next_id += 1;
            let offset = out.len();
            let obj_str = match a {
                PdfAnnot::Stroke {
                    color_rgb,
                    width_pt,
                    alpha,
                    points,
                } => {
                    let (mut minx, mut miny, mut maxx, mut maxy) =
                        (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                    let mut list = String::new();
                    for &(x, y_top) in points {
                        let y = (ph - y_top).clamp(0.0, ph);
                        minx = minx.min(x);
                        maxx = maxx.max(x);
                        miny = miny.min(y);
                        maxy = maxy.max(y);
                        list.push_str(&format!("{x:.2} {y:.2} "));
                    }
                    let pad = width_pt * 0.6 + 2.0;
                    let (r, g, b) = rgb_f32(*color_rgb);
                    format!(
                        "{aid} 0 obj\n<< /Type /Annot /Subtype /Ink /Rect [{:.2} {:.2} {:.2} {:.2}] /InkList [[{}]] /C [{r:.3} {g:.3} {b:.3}] /CA {alpha:.2} /BS << /W {width_pt:.2} /S /S >> /F 4 >>\nendobj\n",
                        (minx - pad).max(0.0),
                        (miny - pad).max(0.0),
                        maxx + pad,
                        maxy + pad,
                        list.trim_end()
                    )
                }
                PdfAnnot::Rect {
                    color_rgb,
                    alpha,
                    filled,
                    x0,
                    y0,
                    x1,
                    y1,
                } => {
                    let lx = x0.min(*x1);
                    let rx = x0.max(*x1);
                    let by = (ph - y0.max(*y1)).clamp(0.0, ph);
                    let ty = (ph - y0.min(*y1)).clamp(0.0, ph);
                    let (r, g, b) = rgb_f32(*color_rgb);
                    let ic = if *filled {
                        format!(" /IC [{r:.3} {g:.3} {b:.3}]")
                    } else {
                        String::new()
                    };
                    format!(
                        "{aid} 0 obj\n<< /Type /Annot /Subtype /Square /Rect [{lx:.2} {by:.2} {rx:.2} {ty:.2}] /C [{r:.3} {g:.3} {b:.3}]{ic} /CA {alpha:.2} /BS << /W 1.5 /S /S >> /F 4 >>\nendobj\n"
                    )
                }
            };
            out.extend_from_slice(obj_str.as_bytes());
            new_objs.push((aid, offset));
            annot_refs_str.push(format!("{aid} 0 R"));
            total_written += 1;
        }

        // Write updated page dictionary with appended /Annots (incremental override!)
        let patched_dict = replace_or_insert_annots(&orig_page_dict, &annot_refs_str.join(" "));
        let p_offset = out.len();
        out.extend_from_slice(
            format!("{page_obj_id} {page_obj_gen} obj\n{patched_dict}\nendobj\n").as_bytes(),
        );
        new_objs.push((page_obj_id, p_offset));
    }

    if new_objs.is_empty() {
        return Ok(0);
    }

    // Write incremental xref table (1 subsection per object id for simplicity & strict ISO 32000 validity).
    let xref_offset = out.len();
    out.extend_from_slice(b"xref\n");
    for &(id, off) in &new_objs {
        out.extend_from_slice(format!("{id} 1\n{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {next_id} /Root {} {} R /Prev {prev_xref} >>\nstartxref\n{xref_offset}\n%%EOF\n",
            root_ref.0, root_ref.1
        )
        .as_bytes(),
    );

    let tmp = dst_pdf.with_extension("pdf.tmp");
    fs::write(&tmp, &out).map_err(|e| format!("write temp PDF failed: {e}"))?;
    fs::rename(&tmp, dst_pdf).map_err(|e| format!("finalize PDF failed: {e}"))?;
    Ok(total_written)
}

fn json_num(j: &Json) -> Option<f32> {
    match j {
        Json::Num(n) => Some(*n as f32),
        Json::Int(i) => Some(*i as f32),
        _ => None,
    }
}

fn rgb_f32(rgb: u32) -> (f32, f32, f32) {
    (
        ((rgb >> 16) & 0xFF) as f32 / 255.0,
        ((rgb >> 8) & 0xFF) as f32 / 255.0,
        (rgb & 0xFF) as f32 / 255.0,
    )
}

fn find_last_startxref(text: &str) -> Option<usize> {
    let idx = text.rfind("startxref")?;
    let rest = &text[idx + "startxref".len()..];
    rest.split_whitespace().next()?.parse::<usize>().ok()
}

fn parse_dict_int(s: &str, key: &str) -> Option<i64> {
    let i = s.find(key)?;
    s[i + key.len()..].split_whitespace().next()?.parse().ok()
}

fn parse_dict_ref(s: &str, key: &str) -> Option<(u32, u32)> {
    let i = s.find(key)?;
    let mut it = s[i + key.len()..].split_whitespace();
    let id = it.next()?.parse::<u32>().ok()?;
    let gen_num = it.next()?.parse::<u32>().ok()?;
    if it.next()? == "R" {
        Some((id, gen_num))
    } else {
        None
    }
}

fn extract_obj_dict(text: &str, obj_id: u32) -> Option<String> {
    let needle = format!("{obj_id} 0 obj");
    let mut search_from = 0usize;
    let mut found = None;
    while let Some(pos) = text[search_from..].find(&needle) {
        let abs = search_from + pos;
        let ok_prev = abs == 0
            || matches!(
                text.as_bytes()[abs - 1],
                b'\n' | b'\r' | b' ' | b'\t'
            );
        if ok_prev {
            found = Some(abs);
        }
        search_from = abs + needle.len();
    }
    let start = found?;
    let body = &text[start + needle.len()..];
    let end = body.find("endobj")?;
    let inner = body[..end].trim();
    let ds = inner.find("<<")?;
    let mut depth = 0i32;
    let b = inner.as_bytes();
    let mut i = ds;
    while i + 1 < b.len() {
        if b[i] == b'<' && b[i + 1] == b'<' {
            depth += 1;
            i += 2;
        } else if b[i] == b'>' && b[i + 1] == b'>' {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return Some(inner[ds..i].to_owned());
            }
        } else {
            i += 1;
        }
    }
    None
}

fn collect_classic_page_refs(text: &str, root_id: u32) -> Result<Vec<(u32, u32)>, String> {
    let root_dict = extract_obj_dict(text, root_id).ok_or("Missing catalog dict")?;
    let pages_ref = parse_dict_ref(&root_dict, "/Pages").ok_or("Missing /Pages ref")?;
    let mut out = Vec::new();
    walk_pages_node(text, pages_ref.0, &mut out, 0);
    Ok(out)
}

fn walk_pages_node(text: &str, node_id: u32, out: &mut Vec<(u32, u32)>, depth: u32) {
    if depth > 16 {
        return;
    }
    let Some(dict) = extract_obj_dict(text, node_id) else {
        return;
    };
    if let Some(ks) = dict.find("/Kids") {
        if let Some(lb) = dict[ks..].find('[') {
            if let Some(rb) = dict[ks + lb..].find(']') {
                let kids_s = &dict[ks + lb + 1..ks + lb + rb];
                let toks: Vec<&str> = kids_s.split_whitespace().collect();
                let mut i = 0;
                while i + 2 < toks.len() {
                    if toks[i + 2] == "R" {
                        if let (Ok(id), Ok(gen_num)) =
                            (toks[i].parse::<u32>(), toks[i + 1].parse::<u32>())
                        {
                            if let Some(child) = extract_obj_dict(text, id) {
                                if child.contains("/Kids") && child.contains("/Type /Pages") {
                                    walk_pages_node(text, id, out, depth + 1);
                                } else {
                                    out.push((id, gen_num));
                                }
                            }
                        }
                        i += 3;
                    } else {
                        i += 1;
                    }
                }
            }
        }
    }
}

fn extract_existing_annots(page_dict: &str) -> Vec<String> {
    let mut refs = Vec::new();
    if let Some(pos) = page_dict.find("/Annots") {
        if let Some(lb) = page_dict[pos..].find('[') {
            if let Some(rb) = page_dict[pos + lb..].find(']') {
                let inner = &page_dict[pos + lb + 1..pos + lb + rb];
                let toks: Vec<&str> = inner.split_whitespace().collect();
                let mut i = 0;
                while i + 2 < toks.len() {
                    if toks[i + 2] == "R" {
                        refs.push(format!("{} {} R", toks[i], toks[i + 1]));
                        i += 3;
                    } else {
                        i += 1;
                    }
                }
            }
        }
    }
    refs
}

fn replace_or_insert_annots(page_dict: &str, refs_joined: &str) -> String {
    if let Some(pos) = page_dict.find("/Annots") {
        if let Some(lb) = page_dict[pos..].find('[') {
            if let Some(rb) = page_dict[pos + lb..].find(']') {
                let mut s = String::new();
                s.push_str(&page_dict[..pos]);
                s.push_str(&format!("/Annots [{refs_joined}]"));
                s.push_str(&page_dict[pos + lb + rb + 1..]);
                return s;
            }
        }
    }
    if let Some(end) = page_dict.rfind(">>") {
        let mut s = String::new();
        s.push_str(&page_dict[..end]);
        s.push_str(&format!(" /Annots [{refs_joined}] >>"));
        return s;
    }
    page_dict.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_pdf_save_preserves_original_bytes() {
        let base_pdf = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>\nendobj\nxref\n0 4\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \n0000000115 00000 n \ntrailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n190\n%%EOF\n";
        let dir = std::env::temp_dir().join(format!("slate_pdf_inc_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let src = dir.join("orig.pdf");
        let dst = dir.join("out.pdf");
        fs::write(&src, base_pdf).unwrap();

        let mut annots = HashMap::new();
        annots.insert(
            0u32,
            vec![PdfAnnot::Stroke {
                color_rgb: 0xDC2626,
                width_pt: 2.5,
                alpha: 1.0,
                points: vec![(100.0, 100.0), (220.0, 140.0)],
            }],
        );
        let n = save_annotated_pdf_incremental(&src, &dst, &[(612.0, 792.0)], &annots).unwrap();
        assert_eq!(n, 1);

        let saved = fs::read(&dst).unwrap();
        assert!(saved.starts_with(base_pdf), "original bytes must be untouched");
        let saved_s = String::from_utf8_lossy(&saved);
        assert!(saved_s.contains("/Subtype /Ink"));
        assert!(saved_s.contains("/Prev 190"));
        assert!(saved_s.contains("/Annots [4 0 R]"));
        let _ = fs::remove_dir_all(&dir);
    }
}
