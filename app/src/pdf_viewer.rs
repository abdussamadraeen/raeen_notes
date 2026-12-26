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
    0x18181B, // charcoal
    0x64748B, // slate
    0x2563EB, // royal blue
    0x0EA5E9, // sky
    0x16A34A, // emerald
    0xFACC15, // sun highlight
    0xF59E0B, // amber
    0xDC2626, // crimson
    0xEC4899, // magenta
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
    pub hsv_h: f32,
    pub hsv_s: f32,
    pub hsv_v: f32,
    pub recent_colors: Vec<u32>,
    /// Continuous nib thickness in PDF points (`1.0..=18.0`).
    pub size_pt: f32,
    /// Continuous stroke/rect opacity multiplier (`0.15..=1.0`).
    pub opacity: f32,
    /// Xournal++ freehand shape snapping (lines, circles, rectangles, triangles).
    pub auto_shape: bool,
    /// Vector annotation layer indexed by 0-based page number.
    pub annots: HashMap<u32, Vec<PdfAnnot>>,
    pub redo_stack: HashMap<u32, Vec<PdfAnnot>>,
    pub active_annot: Option<(u32, PdfAnnot)>,
    pub last_erase_pt: Option<(u32, f32, f32)>,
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

        let col = 0xDC2626;
        let (h, s, v) = slate_core::rgb_to_hsv(col);
        let mut st = Self {
            path: abs,
            doc_hash,
            page_count: count,
            page_sizes,
            zoom: 1.15,
            tool: PdfTool::Hand,
            color_rgb: col,
            hsv_h: h,
            hsv_s: s,
            hsv_v: v,
            recent_colors: vec![0xDC2626, 0x2563EB, 0x16A34A, 0xF59E0B, 0x9333EA, 0x18181B],
            size_pt: 2.6,
            opacity: 1.0,
            auto_shape: true,
            annots: HashMap::new(),
            redo_stack: HashMap::new(),
            active_annot: None,
            last_erase_pt: None,
            current_page: 0,
            dirty_annots: false,
        };
        st.load_sidecar_annots();
        Ok(st)
    }

    pub fn set_color_rgb(&mut self, rgb: u32) {
        self.color_rgb = rgb & 0x00FF_FFFF;
        let (h, s, v) = slate_core::rgb_to_hsv(self.color_rgb);
        if s > 0.02 && v > 0.02 {
            self.hsv_h = h;
        }
        self.hsv_s = s;
        self.hsv_v = v;
        self.recent_colors.retain(|&c| c != self.color_rgb);
        self.recent_colors.insert(0, self.color_rgb);
        self.recent_colors.truncate(6);
    }

    pub fn set_hsv(&mut self, h: f32, s: f32, v: f32) {
        self.hsv_h = h.rem_euclid(360.0);
        self.hsv_s = s.clamp(0.0, 1.0);
        self.hsv_v = v.clamp(0.0, 1.0);
        self.color_rgb = slate_core::hsv_to_rgb(self.hsv_h, self.hsv_s, self.hsv_v);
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
        let w_base = self.size_pt.clamp(1.0, 18.0);
        let op = self.opacity.clamp(0.15, 1.0);
        match self.tool {
            PdfTool::Hand => {}
            PdfTool::Eraser => {
                self.last_erase_pt = Some((page_idx, px_pt, py_pt));
                self.erase_segment(page_idx, px_pt, py_pt, px_pt, py_pt);
            }
            PdfTool::Pen => {
                self.set_color_rgb(self.color_rgb);
                self.active_annot = Some((
                    page_idx,
                    PdfAnnot::Stroke {
                        color_rgb: self.color_rgb,
                        width_pt: w_base,
                        alpha: op,
                        points: vec![(px_pt, py_pt)],
                    },
                ));
            }
            PdfTool::Highlight => {
                self.set_color_rgb(self.color_rgb);
                self.active_annot = Some((
                    page_idx,
                    PdfAnnot::Stroke {
                        color_rgb: self.color_rgb,
                        width_pt: (w_base * 4.5).clamp(8.0, 36.0),
                        alpha: (0.30 * op).clamp(0.10, 0.70),
                        points: vec![(px_pt, py_pt)],
                    },
                ));
            }
            PdfTool::Rect => {
                self.set_color_rgb(self.color_rgb);
                self.active_annot = Some((
                    page_idx,
                    PdfAnnot::Rect {
                        color_rgb: self.color_rgb,
                        alpha: (0.25 * op).clamp(0.08, 0.70),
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
            let (ax, ay) = self
                .last_erase_pt
                .filter(|&(p, _, _)| p == page_idx)
                .map(|(_, x, y)| (x, y))
                .unwrap_or((px_pt, py_pt));
            self.erase_segment(page_idx, ax, ay, px_pt, py_pt);
            self.last_erase_pt = Some((page_idx, px_pt, py_pt));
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
                        if d2 < 2.0 * 2.0 {
                            return;
                        }
                    }
                    let stabilized = if let Some(&prev) = points.last() {
                        slate_core::streamline_point(prev, (px_pt, py_pt), 0.35)
                    } else {
                        (px_pt, py_pt)
                    };
                    points.push(stabilized);
                }
                PdfAnnot::Rect { x1, y1, .. } => {
                    *x1 = px_pt;
                    *y1 = py_pt;
                }
            }
        }
    }

    pub fn end_draw(&mut self) {
        self.last_erase_pt = None;
        if let Some((pg, mut annot)) = self.active_annot.take() {
            if let PdfAnnot::Stroke { ref mut points, .. } = annot {
                if self.tool == PdfTool::Pen && self.auto_shape && points.len() >= 5 {
                    if let Some(snapped) = slate_core::recognize_and_snap_shape(points) {
                        *points = snapped;
                    }
                }
            }
            let valid = match &annot {
                PdfAnnot::Stroke { points, .. } => !points.is_empty(),
                PdfAnnot::Rect { x0, y0, x1, y1, .. } => {
                    (x1 - x0).abs() > 3.0 || (y1 - y0).abs() > 3.0
                }
            };
            if valid {
                self.redo_stack.remove(&pg);
                self.annots.entry(pg).or_default().push(annot);
                self.dirty_annots = true;
                self.save_sidecar_annots();
            }
        }
    }

    fn erase_segment(&mut self, page_idx: u32, ax: f32, ay: f32, bx: f32, by: f32) {
        let base_r = (self.size_pt * 2.0).clamp(8.0, 24.0);
        if let Some(list) = self.annots.get_mut(&page_idx) {
            let mut changed = false;
            let mut next = Vec::with_capacity(list.len());
            for a in list.drain(..) {
                match a {
                    PdfAnnot::Stroke { color_rgb, width_pt, alpha, points } => {
                        let r = base_r + width_pt * 0.45;
                        if let Some(frags) = slate_core::split_polyline_by_eraser(&points, &[], ax, ay, bx, by, r) {
                            changed = true;
                            for (pts, _) in frags {
                                next.push(PdfAnnot::Stroke { color_rgb, width_pt, alpha, points: pts });
                            }
                        } else if slate_core::stroke_hits_point(&points, bx, by, r) {
                            changed = true;
                        } else {
                            next.push(PdfAnnot::Stroke { color_rgb, width_pt, alpha, points });
                        }
                    }
                    PdfAnnot::Rect { color_rgb, alpha, filled, x0, y0, x1, y1 } => {
                        let (minx, maxx) = (x0.min(x1) - 6.0, x0.max(x1) + 6.0);
                        let (miny, maxy) = (y0.min(y1) - 6.0, y0.max(y1) + 6.0);
                        if bx >= minx && bx <= maxx && by >= miny && by <= maxy {
                            changed = true;
                        } else {
                            next.push(PdfAnnot::Rect { color_rgb, alpha, filled, x0, y0, x1, y1 });
                        }
                    }
                }
            }
            *list = next;
            if changed {
                self.dirty_annots = true;
                self.save_sidecar_annots();
            }
        }
    }

    pub fn undo_page(&mut self, page_idx: u32) {
        if let Some(list) = self.annots.get_mut(&page_idx) {
            if let Some(popped) = list.pop() {
                self.redo_stack.entry(page_idx).or_default().push(popped);
                self.dirty_annots = true;
                self.save_sidecar_annots();
            }
        }
    }

    pub fn redo_page(&mut self, page_idx: u32) {
        if let Some(stack) = self.redo_stack.get_mut(&page_idx) {
            if let Some(item) = stack.pop() {
                self.annots.entry(page_idx).or_default().push(item);
                self.dirty_annots = true;
                self.save_sidecar_annots();
            }
        }
    }

    pub fn clear_page(&mut self, page_idx: u32) {
        self.redo_stack.remove(&page_idx);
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
            let (annot_obj_str, ap_stream_obj) = match a {
                PdfAnnot::Stroke {
                    color_rgb,
                    width_pt,
                    alpha,
                    points,
                } => {
                    // Convert points to PDF bottom-left user space & include Catmull-Rom
                    // cubic control points in tight `/Rect` (modeled after PdfCraft `ink_bounds`).
                    let pdf_pts: Vec<(f32, f32)> = points
                        .iter()
                        .map(|&(x, y_top)| (x, (ph - y_top).clamp(0.0, ph)))
                        .collect();
                    let cubics = if pdf_pts.len() >= 3 {
                        slate_core::catmull_rom_cubics(&pdf_pts)
                    } else {
                        Vec::new()
                    };
                    let (mut minx, mut miny, mut maxx, mut maxy) =
                        (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                    let mut list = String::new();
                    for &(x, y) in &pdf_pts {
                        minx = minx.min(x);
                        maxx = maxx.max(x);
                        miny = miny.min(y);
                        maxy = maxy.max(y);
                        list.push_str(&format!("{x:.2} {y:.2} "));
                    }
                    for [c1, c2, end] in &cubics {
                        for &(x, y) in &[*c1, *c2, *end] {
                            minx = minx.min(x);
                            maxx = maxx.max(x);
                            miny = miny.min(y);
                            maxy = maxy.max(y);
                        }
                    }
                    let pad = width_pt * 0.6 + 2.0;
                    let rect = [
                        (minx - pad).max(0.0),
                        (miny - pad).max(0.0),
                        maxx + pad,
                        maxy + pad,
                    ];
                    let (r, g, b) = rgb_f32(*color_rgb);
                    let is_hi = *alpha < 0.99;

                    // PdfCraft-style Form XObject appearance stream `/AP /N` with smooth `c` Béziers
                    // and `/ExtGState /GS0` (`BM /Multiply` for highlighters so text stays crisp!).
                    let mut stream = String::new();
                    if is_hi {
                        stream.push_str("q /GS0 gs ");
                    } else {
                        stream.push_str("q ");
                    }
                    stream.push_str(&format!("{r:.3} {g:.3} {b:.3} RG {width_pt:.2} w 1 J 1 j\n"));
                    if let Some(&(fx, fy)) = pdf_pts.first() {
                        stream.push_str(&format!("{fx:.2} {fy:.2} m\n"));
                        match pdf_pts.as_slice() {
                            [_] => stream.push_str(&format!("{:.2} {fy:.2} l\n", fx + 0.01)),
                            [_, (ex, ey)] => stream.push_str(&format!("{ex:.2} {ey:.2} l\n")),
                            _ => {
                                for [c1, c2, end] in &cubics {
                                    stream.push_str(&format!(
                                        "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c\n",
                                        c1.0, c1.1, c2.0, c2.1, end.0, end.1
                                    ));
                                }
                            }
                        }
                        stream.push_str("S\nQ\n");
                    }
                    let ap_id = next_id;
                    next_id += 1;
                    let resources = if is_hi {
                        format!(
                            "<< /ExtGState << /GS0 << /Type /ExtGState /BM /Multiply /CA {alpha:.2} /ca {alpha:.2} >> >> >>"
                        )
                    } else {
                        "<< >>".to_owned()
                    };
                    let ap_obj = format!(
                        "{ap_id} 0 obj\n<< /Type /XObject /Subtype /Form /FormType 1 /BBox [{:.2} {:.2} {:.2} {:.2}] /Resources {resources} /Length {} >>\nstream\n{stream}endstream\nendobj\n",
                        rect[0],
                        rect[1],
                        rect[2],
                        rect[3],
                        stream.len()
                    );
                    let intent = if is_hi { " /IT /HighlightInk" } else { "" };
                    let aid = next_id;
                    next_id += 1;
                    let annot_obj = format!(
                        "{aid} 0 obj\n<< /Type /Annot /Subtype /Ink{intent} /Rect [{:.2} {:.2} {:.2} {:.2}] /InkList [[{}]] /C [{r:.3} {g:.3} {b:.3}] /CA {alpha:.2} /BS << /W {width_pt:.2} /S /S >> /AP << /N {ap_id} 0 R >> /F 4 >>\nendobj\n",
                        rect[0],
                        rect[1],
                        rect[2],
                        rect[3],
                        list.trim_end()
                    );
                    ((aid, annot_obj), (ap_id, ap_obj))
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
                    let rw = (rx - lx).max(1.0);
                    let rh = (ty - by).max(1.0);
                    let (r, g, b) = rgb_f32(*color_rgb);
                    let pad = 2.0;
                    let rect = [(lx - pad).max(0.0), (by - pad).max(0.0), rx + pad, ty + pad];

                    let op = if *filled { "B" } else { "S" };
                    let stream = format!(
                        "q /GS0 gs {r:.3} {g:.3} {b:.3} RG {r:.3} {g:.3} {b:.3} rg 1.5 w {lx:.2} {by:.2} {rw:.2} {rh:.2} re {op}\nQ\n"
                    );
                    let ap_id = next_id;
                    next_id += 1;
                    let stroke_ca = (*alpha + 0.55).min(1.0);
                    let ap_obj = format!(
                        "{ap_id} 0 obj\n<< /Type /XObject /Subtype /Form /FormType 1 /BBox [{:.2} {:.2} {:.2} {:.2}] /Resources << /ExtGState << /GS0 << /Type /ExtGState /CA {stroke_ca:.2} /ca {alpha:.2} >> >> >> /Length {} >>\nstream\n{stream}endstream\nendobj\n",
                        rect[0],
                        rect[1],
                        rect[2],
                        rect[3],
                        stream.len()
                    );
                    let ic = if *filled {
                        format!(" /IC [{r:.3} {g:.3} {b:.3}]")
                    } else {
                        String::new()
                    };
                    let aid = next_id;
                    next_id += 1;
                    let annot_obj = format!(
                        "{aid} 0 obj\n<< /Type /Annot /Subtype /Square /Rect [{:.2} {:.2} {:.2} {:.2}] /C [{r:.3} {g:.3} {b:.3}]{ic} /CA {stroke_ca:.2} /BS << /W 1.5 /S /S >> /AP << /N {ap_id} 0 R >> /F 4 >>\nendobj\n",
                        rect[0], rect[1], rect[2], rect[3]
                    );
                    ((aid, annot_obj), (ap_id, ap_obj))
                }
            };
            let ap_off = out.len();
            out.extend_from_slice(ap_stream_obj.1.as_bytes());
            new_objs.push((ap_stream_obj.0, ap_off));

            let a_off = out.len();
            out.extend_from_slice(annot_obj_str.1.as_bytes());
            new_objs.push((annot_obj_str.0, a_off));
            annot_refs_str.push(format!("{} 0 R", annot_obj_str.0));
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
            vec![
                PdfAnnot::Stroke {
                    color_rgb: 0xDC2626,
                    width_pt: 2.5,
                    alpha: 1.0,
                    points: vec![(100.0, 100.0), (160.0, 118.0), (220.0, 140.0)],
                },
                PdfAnnot::Stroke {
                    color_rgb: 0xF59E0B,
                    width_pt: 14.0,
                    alpha: 0.30,
                    points: vec![(80.0, 200.0), (180.0, 200.0), (260.0, 204.0)],
                },
            ],
        );
        let n = save_annotated_pdf_incremental(&src, &dst, &[(612.0, 792.0)], &annots).unwrap();
        assert_eq!(n, 2);

        let saved = fs::read(&dst).unwrap();
        assert!(saved.starts_with(base_pdf), "original bytes must be untouched");
        let saved_s = String::from_utf8_lossy(&saved);
        assert!(saved_s.contains("/Subtype /Ink"));
        assert!(saved_s.contains("/AP << /N "));
        assert!(saved_s.contains("/BM /Multiply"));
        assert!(saved_s.contains("/IT /HighlightInk"));
        assert!(saved_s.contains(" c\n"), "smooth Catmull-Rom cubic Bezier operator missing");
        assert!(saved_s.contains("/Prev 190"));
        assert!(saved_s.contains("/Annots [5 0 R 7 0 R]"));
        let _ = fs::remove_dir_all(&dir);
    }
}
