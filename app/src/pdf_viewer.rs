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
    Text,
    Eraser,
}

/// One recognized word hit inside a PDF page for in-memory Ctrl+F search.
#[derive(Clone, Debug)]
pub struct PdfSearchHit {
    pub page_idx: u32,
    pub x_pt: f32,
    pub y_pt: f32,
    pub w_pt: f32,
    pub h_pt: f32,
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
        /// Normalized coordinates in unrotated page point space `[0..w_pt, 0..h_pt]`.
        points: Vec<(f32, f32)>,
        /// Optional per-point calligraphic widths; empty uses uniform `width_pt`.
        widths: Vec<f32>,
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
    Text {
        color_rgb: u32,
        font_pt: f32,
        alpha: f32,
        x_pt: f32,
        y_pt: f32,
        w_pt: f32,
        text: String,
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
    pub undo_snapshots: HashMap<u32, Vec<Vec<PdfAnnot>>>,
    pub redo_snapshots: HashMap<u32, Vec<Vec<PdfAnnot>>>,
    pub erased_in_drag: bool,
    pub active_annot: Option<(u32, PdfAnnot)>,
    pub active_stroke_started: std::time::Instant,
    pub active_times_ms: Vec<f64>,
    pub last_erase_pt: Option<(u32, f32, f32)>,
    pub current_page: u32,
    pub dirty_annots: bool,
    /// Per-page clockwise rotation override (`0`, `90`, `180`, `270`).
    pub page_rotations: HashMap<u32, u16>,
    /// In-place editable PDF text box `(page_idx, x_pt, y_pt, font_pt, text)`.
    pub active_text_box: Option<(u32, f32, f32, f32, String)>,
    /// Whether the left miniature page thumbnail rail is visible.
    pub show_thumbs: bool,
    pub thumb_scroll_y: f32,
    /// Inline PDF text search bar state (powered by in-memory Windows OCR word boxes).
    pub search_open: bool,
    pub search_query: String,
    pub search_hits: Vec<PdfSearchHit>,
    pub active_search_hit: Option<usize>,
    pub page_ocr_cache: HashMap<u32, Vec<crate::ocr_pdf::OcrWordBox>>,
}

impl PdfTabState {
    pub fn has_unsaved_edits(&self) -> bool {
        self.dirty_annots || !self.page_rotations.is_empty()
    }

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
            undo_snapshots: HashMap::new(),
            redo_snapshots: HashMap::new(),
            erased_in_drag: false,
            active_annot: None,
            active_stroke_started: std::time::Instant::now(),
            active_times_ms: Vec::new(),
            last_erase_pt: None,
            current_page: 0,
            dirty_annots: false,
            page_rotations: HashMap::new(),
            active_text_box: None,
            show_thumbs: false,
            thumb_scroll_y: 0.0,
            search_open: false,
            search_query: String::new(),
            search_hits: Vec::new(),
            active_search_hit: None,
            page_ocr_cache: HashMap::new(),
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
                            widths,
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
                            if !widths.is_empty() {
                                let ws: Vec<Json> =
                                    widths.iter().map(|&w| Json::Num(w as f64)).collect();
                                o.insert("ws".into(), Json::Arr(ws));
                            }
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
                        PdfAnnot::Text {
                            color_rgb,
                            font_pt,
                            alpha,
                            x_pt,
                            y_pt,
                            w_pt,
                            text,
                        } => {
                            o.insert("t".into(), Json::Str("x".into()));
                            o.insert("c".into(), Json::Int(*color_rgb as i64));
                            o.insert("fs".into(), Json::Num(*font_pt as f64));
                            o.insert("a".into(), Json::Num(*alpha as f64));
                            o.insert("x".into(), Json::Num(*x_pt as f64));
                            o.insert("y".into(), Json::Num(*y_pt as f64));
                            o.insert("w".into(), Json::Num(*w_pt as f64));
                            o.insert("s".into(), Json::Str(text.clone()));
                        }
                    }
                    Json::Obj(o)
                })
                .collect();
            root.insert(pg.to_string(), Json::Arr(arr));
        }
        if !self.page_rotations.is_empty() {
            let mut rots = Json::obj();
            for (&pg, &rot) in &self.page_rotations {
                let r = rot % 360;
                if r != 0 {
                    rots.insert(pg.to_string(), Json::Int(r as i64));
                }
            }
            if !rots.is_empty() {
                root.insert("_rot".into(), Json::Obj(rots));
            }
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
            if k == "_rot" {
                if let Json::Obj(rmap) = v {
                    for (rk, rv) in rmap {
                        if let (Ok(pg), Some(deg)) = (rk.parse::<u32>(), rv.as_i64()) {
                            let d = (deg.rem_euclid(360)) as u16;
                            if d == 90 || d == 180 || d == 270 {
                                self.page_rotations.insert(pg, d);
                            }
                        }
                    }
                }
                continue;
            }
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
                    let mut ws = Vec::new();
                    if let Some(Json::Arr(wa)) = item.get("ws") {
                        ws.extend(wa.iter().filter_map(json_num));
                    }
                    if ws.len() != pts.len() {
                        ws.clear();
                    }
                    if !pts.is_empty() {
                        list.push(PdfAnnot::Stroke {
                            color_rgb: c,
                            width_pt: w,
                            alpha: a,
                            points: pts,
                            widths: ws,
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
                } else if t == "x" {
                    let fs = item.get("fs").and_then(json_num).unwrap_or(13.0);
                    let x_pt = item.get("x").and_then(json_num).unwrap_or(36.0);
                    let y_pt = item.get("y").and_then(json_num).unwrap_or(36.0);
                    let w_pt = item.get("w").and_then(json_num).unwrap_or(220.0);
                    let text = item.get("s").and_then(|x| x.as_str()).unwrap_or("").to_owned();
                    if !text.trim().is_empty() {
                        list.push(PdfAnnot::Text {
                            color_rgb: c,
                            font_pt: fs,
                            alpha: a,
                            x_pt,
                            y_pt,
                            w_pt,
                            text,
                        });
                    }
                }
            }
            if !list.is_empty() {
                self.annots.insert(pg, list);
            }
        }
    }

    fn snapshot_page_undo(&mut self, page_idx: u32) {
        self.redo_snapshots.remove(&page_idx);
        let snap = self.annots.get(&page_idx).cloned().unwrap_or_default();
        let stack = self.undo_snapshots.entry(page_idx).or_default();
        if stack.len() >= 48 {
            stack.remove(0);
        }
        stack.push(snap);
    }

    pub fn begin_draw(&mut self, page_idx: u32, px_pt: f32, py_pt: f32) {
        self.current_page = page_idx;
        let w_base = self.size_pt.clamp(1.0, 18.0);
        let op = self.opacity.clamp(0.15, 1.0);
        match self.tool {
            PdfTool::Hand => {}
            PdfTool::Eraser => {
                self.erased_in_drag = false;
                self.last_erase_pt = Some((page_idx, px_pt, py_pt));
                self.erase_segment(page_idx, px_pt, py_pt, px_pt, py_pt);
            }
            PdfTool::Pen => {
                self.set_color_rgb(self.color_rgb);
                self.active_stroke_started = std::time::Instant::now();
                self.active_times_ms.clear();
                self.active_times_ms.push(0.0);
                self.active_annot = Some((
                    page_idx,
                    PdfAnnot::Stroke {
                        color_rgb: self.color_rgb,
                        width_pt: w_base,
                        alpha: op,
                        points: vec![(px_pt, py_pt)],
                        widths: vec![w_base],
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
                        widths: Vec::new(),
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
            PdfTool::Text => {
                self.commit_active_text_box();
                let font_pt = (self.size_pt * 4.8).clamp(10.0, 32.0);
                self.active_text_box = Some((page_idx, px_pt, py_pt, font_pt, String::new()));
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
                PdfAnnot::Stroke {
                    points,
                    widths,
                    width_pt,
                    ..
                } => {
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
                    if !widths.is_empty() {
                        self.active_times_ms
                            .push(self.active_stroke_started.elapsed().as_secs_f64() * 1000.0);
                        *widths = slate_core::compute_velocity_widths(
                            points,
                            &self.active_times_ms,
                            *width_pt,
                            slate_core::InkTool::Fountain,
                        );
                    }
                }
                PdfAnnot::Rect { x1, y1, .. } => {
                    *x1 = px_pt;
                    *y1 = py_pt;
                }
                PdfAnnot::Text { .. } => {}
            }
        }
    }

    pub fn end_draw(&mut self) {
        self.last_erase_pt = None;
        self.erased_in_drag = false;
        if let Some((pg, mut annot)) = self.active_annot.take() {
            if let PdfAnnot::Stroke {
                ref mut points,
                ref mut widths,
                ..
            } = annot
            {
                if self.tool == PdfTool::Pen && self.auto_shape && points.len() >= 5 {
                    if let Some(snapped) = slate_core::recognize_and_snap_shape(points) {
                        *points = snapped;
                        widths.clear();
                    }
                }
            }
            let valid = match &annot {
                PdfAnnot::Stroke { points, .. } => !points.is_empty(),
                PdfAnnot::Rect { x0, y0, x1, y1, .. } => {
                    (x1 - x0).abs() > 3.0 || (y1 - y0).abs() > 3.0
                }
                PdfAnnot::Text { text, .. } => !text.trim().is_empty(),
            };
            if valid {
                self.snapshot_page_undo(pg);
                self.annots.entry(pg).or_default().push(annot);
                self.dirty_annots = true;
                self.save_sidecar_annots();
            }
        }
    }

    pub fn commit_active_text_box(&mut self) {
        let Some((pg, x_pt, y_pt, font_pt, text)) = self.active_text_box.take() else {
            return;
        };
        let trimmed = text.trim_end().to_owned();
        if trimmed.is_empty() {
            return;
        }
        let (pw, _ph) = self.page_sizes.get(pg as usize).copied().unwrap_or((612.0, 792.0));
        let w_pt = (pw - x_pt - 18.0).clamp(140.0, 260.0);
        self.snapshot_page_undo(pg);
        self.annots.entry(pg).or_default().push(PdfAnnot::Text {
            color_rgb: self.color_rgb,
            font_pt,
            alpha: self.opacity.clamp(0.15, 1.0),
            x_pt,
            y_pt,
            w_pt,
            text: trimmed,
        });
        self.dirty_annots = true;
        self.save_sidecar_annots();
    }

    pub fn page_rotation(&self, page_idx: u32) -> u16 {
        self.page_rotations.get(&page_idx).copied().unwrap_or(0) % 360
    }

    pub fn displayed_page_size(&self, page_idx: u32) -> (f32, f32) {
        let (w, h) = self.page_sizes.get(page_idx as usize).copied().unwrap_or((612.0, 792.0));
        let rot = self.page_rotation(page_idx);
        if rot == 90 || rot == 270 { (h, w) } else { (w, h) }
    }

    pub fn rotate_current_page(&mut self) {
        let pg = self.current_page;
        let next = (self.page_rotation(pg) + 90) % 360;
        if next == 0 {
            self.page_rotations.remove(&pg);
        } else {
            self.page_rotations.insert(pg, next);
        }
        self.dirty_annots = true;
        self.save_sidecar_annots();
    }

    pub fn run_search(&mut self) {
        let q = self.search_query.trim().to_ascii_lowercase();
        self.search_hits.clear();
        self.active_search_hit = None;
        if q.is_empty() {
            return;
        }
        let tokens: Vec<&str> = q.split_whitespace().collect();
        if tokens.is_empty() {
            return;
        }

        // Index current page first and lazily OCR uncached pages (capped at 20 uncached pages per pass).
        let mut order: Vec<u32> = Vec::with_capacity(self.page_count as usize);
        if self.current_page < self.page_count {
            order.push(self.current_page);
        }
        for pg in 0..self.page_count {
            if pg != self.current_page {
                order.push(pg);
            }
        }
        let mut uncached_used = 0usize;
        for pg in order {
            if !self.page_ocr_cache.contains_key(&pg) {
                if uncached_used >= 20 {
                    continue;
                }
                uncached_used += 1;
                if let Ok(words) = ocr_pdf_page_words_in_memory(&self.path, pg) {
                    self.page_ocr_cache.insert(pg, words);
                }
            }
        }

        for pg in 0..self.page_count {
            let Some(words) = self.page_ocr_cache.get(&pg) else {
                continue;
            };
            let (pw, ph) = self.page_sizes.get(pg as usize).copied().unwrap_or((612.0, 792.0));
            if tokens.len() == 1 {
                let needle = tokens[0];
                for w in words {
                    if w.text.to_ascii_lowercase().contains(needle) {
                        self.search_hits.push(PdfSearchHit {
                            page_idx: pg,
                            x_pt: w.x_norm * pw,
                            y_pt: w.y_norm * ph,
                            w_pt: (w.w_norm * pw).max(6.0),
                            h_pt: (w.h_norm * ph).max(6.0),
                        });
                    }
                }
            } else if words.len() >= tokens.len() {
                for win in words.windows(tokens.len()) {
                    let ok = win.iter().enumerate().all(|(i, w)| {
                        let t = w.text.to_ascii_lowercase();
                        if i == 0 || i + 1 == tokens.len() {
                            t.contains(tokens[i])
                        } else {
                            t == tokens[i]
                        }
                    });
                    if ok {
                        let mut x0 = f32::MAX;
                        let mut y0 = f32::MAX;
                        let mut x1 = f32::MIN;
                        let mut y1 = f32::MIN;
                        for w in win {
                            x0 = x0.min(w.x_norm * pw);
                            y0 = y0.min(w.y_norm * ph);
                            x1 = x1.max((w.x_norm + w.w_norm) * pw);
                            y1 = y1.max((w.y_norm + w.h_norm) * ph);
                        }
                        self.search_hits.push(PdfSearchHit {
                            page_idx: pg,
                            x_pt: x0,
                            y_pt: y0,
                            w_pt: (x1 - x0).max(8.0),
                            h_pt: (y1 - y0).max(8.0),
                        });
                    }
                }
            }
        }
        if !self.search_hits.is_empty() {
            let first = self
                .search_hits
                .iter()
                .position(|h| h.page_idx >= self.current_page)
                .unwrap_or(0);
            self.active_search_hit = Some(first);
            self.current_page = self.search_hits[first].page_idx;
        }
    }

    pub fn step_search(&mut self, delta: isize) {
        let len = self.search_hits.len();
        if len == 0 {
            self.active_search_hit = None;
            return;
        }
        let cur = self.active_search_hit.unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(len as isize) as usize;
        self.active_search_hit = Some(next);
        self.current_page = self.search_hits[next].page_idx;
    }

    fn erase_segment(&mut self, page_idx: u32, ax: f32, ay: f32, bx: f32, by: f32) {
        let base_r = (self.size_pt * 2.0).clamp(8.0, 24.0);
        let Some(orig_list) = self.annots.get(&page_idx) else {
            return;
        };
        let mut changed = false;
        let mut next = Vec::with_capacity(orig_list.len());
        for a in orig_list {
            match a {
                PdfAnnot::Stroke { color_rgb, width_pt, alpha, points, widths } => {
                    let r = base_r + width_pt * 0.45;
                    if let Some(frags) = slate_core::split_polyline_by_eraser(points, widths, ax, ay, bx, by, r) {
                        changed = true;
                        for (pts, ws) in frags {
                            next.push(PdfAnnot::Stroke { color_rgb: *color_rgb, width_pt: *width_pt, alpha: *alpha, points: pts, widths: ws });
                        }
                    } else if slate_core::stroke_hits_point(points, bx, by, r) {
                        changed = true;
                    } else {
                        next.push(a.clone());
                    }
                }
                PdfAnnot::Rect { x0, y0, x1, y1, .. } => {
                    let (minx, maxx) = (x0.min(*x1) - 6.0, x0.max(*x1) + 6.0);
                    let (miny, maxy) = (y0.min(*y1) - 6.0, y0.max(*y1) + 6.0);
                    if bx >= minx && bx <= maxx && by >= miny && by <= maxy {
                        changed = true;
                    } else {
                        next.push(a.clone());
                    }
                }
                PdfAnnot::Text { font_pt, x_pt, y_pt, w_pt, text, .. } => {
                    let lines = text.lines().count().max(1) as f32;
                    let h = lines * font_pt * 1.42 + 8.0;
                    if bx >= x_pt - 6.0 && bx <= x_pt + w_pt + 6.0 && by >= y_pt - 6.0 && by <= y_pt + h {
                        changed = true;
                    } else {
                        next.push(a.clone());
                    }
                }
            }
        }
        if changed {
            if !self.erased_in_drag {
                self.snapshot_page_undo(page_idx);
                self.erased_in_drag = true;
            }
            if next.is_empty() {
                self.annots.remove(&page_idx);
            } else {
                self.annots.insert(page_idx, next);
            }
            self.dirty_annots = true;
            self.save_sidecar_annots();
        }
    }

    pub fn undo_page(&mut self, page_idx: u32) {
        if let Some(prev) = self.undo_snapshots.get_mut(&page_idx).and_then(|s| s.pop()) {
            let cur = self.annots.get(&page_idx).cloned().unwrap_or_default();
            self.redo_snapshots.entry(page_idx).or_default().push(cur);
            if prev.is_empty() {
                self.annots.remove(&page_idx);
            } else {
                self.annots.insert(page_idx, prev);
            }
            self.dirty_annots = true;
            self.save_sidecar_annots();
        }
    }

    pub fn redo_page(&mut self, page_idx: u32) {
        if let Some(next) = self.redo_snapshots.get_mut(&page_idx).and_then(|s| s.pop()) {
            let cur = self.annots.get(&page_idx).cloned().unwrap_or_default();
            self.undo_snapshots.entry(page_idx).or_default().push(cur);
            if next.is_empty() {
                self.annots.remove(&page_idx);
            } else {
                self.annots.insert(page_idx, next);
            }
            self.dirty_annots = true;
            self.save_sidecar_annots();
        }
    }

    pub fn clear_page(&mut self, page_idx: u32) {
        if self.annots.get(&page_idx).is_some_and(|v| !v.is_empty()) {
            self.snapshot_page_undo(page_idx);
            self.annots.remove(&page_idx);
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
    let owned_clean: String = if let Some(unc) = clean.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(local) = clean.strip_prefix(r"\\?\") {
        local.to_owned()
    } else {
        clean.into_owned()
    };
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(owned_clean.as_str()))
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

/// Maps an unrotated PDF page point `(x, y)` in `[0..w0, 0..h0]` to displayed rotated page space.
pub fn unrot_to_disp_pt(x: f32, y: f32, w0: f32, h0: f32, rot: u16) -> (f32, f32) {
    match rot % 360 {
        90 => (h0 - y, x),
        180 => (w0 - x, h0 - y),
        270 => (y, w0 - x),
        _ => (x, y),
    }
}

/// Inverse of `unrot_to_disp_pt`: maps displayed rotated page point back to unrotated PDF space `[0..w0, 0..h0]`.
pub fn disp_to_unrot_pt(dx: f32, dy: f32, w0: f32, h0: f32, rot: u16) -> (f32, f32) {
    match rot % 360 {
        90 => (dy, h0 - dx),
        180 => (w0 - dx, h0 - dy),
        270 => (w0 - dy, dx),
        _ => (dx, dy),
    }
}

fn render_pdf_page_software_bitmap(
    pdf_path: &Path,
    page_idx: u32,
) -> Result<windows::Graphics::Imaging::SoftwareBitmap, String> {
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
    decoder
        .GetSoftwareBitmapAsync()
        .map_err(|e| format!("bitmap: {e}"))?
        .join()
        .map_err(|e| format!("bitmap wait: {e}"))
}

/// Runs free offline Windows OCR directly on an **in-memory** rendered PDF page (no PNG written!).
pub fn ocr_pdf_page_in_memory(pdf_path: &Path, page_idx: u32) -> Result<String, String> {
    let bmp = render_pdf_page_software_bitmap(pdf_path, page_idx)?;
    crate::ocr_pdf::ocr_software_bitmap(&bmp)
}

/// Runs free offline Windows OCR on an in-memory rendered PDF page and returns normalized word bounding boxes.
pub fn ocr_pdf_page_words_in_memory(
    pdf_path: &Path,
    page_idx: u32,
) -> Result<Vec<crate::ocr_pdf::OcrWordBox>, String> {
    let bmp = render_pdf_page_software_bitmap(pdf_path, page_idx)?;
    crate::ocr_pdf::ocr_software_bitmap_words(&bmp)
}

/// PdfCraft-inspired pure-Rust **ISO 32000 incremental PDF update** writer!
/// Appends real `/Ink`, `/Square`, `/FreeText` annotation dictionaries + page `/Annots` / `/Rotate`
/// right after the original PDF bytes (`original_bytes[..]` stays 100% untouched!).
/// Edge, Chrome, Adobe Acrobat, and mobile PDF viewers display them natively.
pub fn save_annotated_pdf_incremental(
    src_pdf: &Path,
    dst_pdf: &Path,
    page_sizes: &[(f32, f32)],
    annots_by_page: &HashMap<u32, Vec<PdfAnnot>>,
    rotations: &HashMap<u32, u16>,
) -> Result<usize, String> {
    let orig = fs::read(src_pdf).map_err(|e| format!("read source PDF failed: {e}"))?;
    // Map every raw byte 1:1 to a single ASCII byte so binary streams before startxref
    // never expand to 3-byte U+FFFD replacement sequences and shift startxref byte offsets.
    let scan_bytes: Vec<u8> = orig
        .iter()
        .map(|&b| if b < 0x80 { b } else { b'?' })
        .collect();
    let text = String::from_utf8(scan_bytes).unwrap_or_default();

    // Locate previous startxref + verify classic xref table (reject PDF 1.5+ /XRef streams!).
    let prev_xref = find_last_startxref(&text)
        .ok_or("PDF uses an unsupported xref layout; annotations remain safely saved in Slate.")?;
    if !text.get(prev_xref..).map(|s| s.trim_start().starts_with("xref")).unwrap_or(false) {
        return Err("PDF uses PDF 1.5+ xref streams; annotations remain safely saved in Slate.".to_owned());
    }
    let trailer_pos = text
        .rfind("trailer")
        .ok_or("PDF uses PDF 1.5+ xref streams; annotations remain safely saved in Slate.")?;
    let trailer_slice = &text[trailer_pos..];
    if find_pdf_key(trailer_slice, "/Encrypt").is_some() {
        return Err("Encrypted PDF cannot be saved incrementally; annotations remain safely saved in Slate.".to_owned());
    }
    let id_entry = find_pdf_key(trailer_slice, "/ID").and_then(|pos| {
        let rest = &trailer_slice[pos + 3..];
        let ws = rest.len() - rest.trim_start().len();
        if rest[ws..].starts_with('[') {
            find_matching_bracket(rest, ws).map(|rb| format!(" /ID {}", &rest[ws..=rb]))
        } else {
            None
        }
    }).unwrap_or_default();
    let orig_size_i64 = parse_dict_int(trailer_slice, "/Size")
        .ok_or("Could not read PDF /Size")?;
    if orig_size_i64 <= 0 || orig_size_i64 > 10_000_000 {
        return Err("Unsupported PDF /Size in trailer.".to_owned());
    }
    let orig_size = orig_size_i64 as u32;
    let root_ref = parse_dict_ref(trailer_slice, "/Root")
        .ok_or("Could not read PDF /Root")?;

    // Collect page object references via classic `/Pages` `/Kids [...]` walk.
    let page_refs = collect_classic_page_refs(&text, root_ref.0, root_ref.1)?;
    if page_refs.is_empty() {
        return Err("No editable page objects found; annotations remain safely saved in Slate.".to_owned());
    }

    let mut out = orig.clone();
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }

    let mut next_id = orig_size.max(1);
    let mut new_objs: Vec<(u32, u32, usize)> = Vec::new();
    let mut total_written = 0usize;

    let mut sorted_pages: Vec<u32> = annots_by_page
        .keys()
        .chain(rotations.keys())
        .copied()
        .collect();
    sorted_pages.sort_unstable();
    sorted_pages.dedup();

    let has_text_annots = annots_by_page
        .values()
        .flatten()
        .any(|a| matches!(a, PdfAnnot::Text { .. }));
    let font_id = if has_text_annots {
        let fid = next_id;
        next_id += 1;
        let off = out.len();
        out.extend_from_slice(
            format!(
                "{fid} 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>\nendobj\n"
            )
            .as_bytes(),
        );
        new_objs.push((fid, 0, off));
        Some(fid)
    } else {
        None
    };

    for pg_idx in sorted_pages {
        let items: &[PdfAnnot] = annots_by_page.get(&pg_idx).map(|v| v.as_slice()).unwrap_or(&[]);
        let rot = rotations.get(&pg_idx).copied().unwrap_or(0) % 360;
        if items.is_empty() && rot == 0 {
            continue;
        }
        let Some(&(page_obj_id, page_obj_gen)) = page_refs.get(pg_idx as usize) else {
            continue;
        };
        let &(_pw, ph) = page_sizes.get(pg_idx as usize).unwrap_or(&(612.0, 792.0));

        let Some(orig_page_dict) = extract_obj_dict_gen(&text, page_obj_id, page_obj_gen) else {
            continue;
        };
        let mut annot_refs_str = extract_existing_annots(&text, &orig_page_dict);

        for a in items {
            let (annot_obj_str, ap_stream_obj) = match a {
                PdfAnnot::Stroke {
                    color_rgb,
                    width_pt,
                    alpha,
                    points,
                    ..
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
                PdfAnnot::Text {
                    color_rgb,
                    font_pt,
                    alpha,
                    x_pt,
                    y_pt,
                    w_pt,
                    text: body,
                } => {
                    let fid = font_id.unwrap_or(1);
                    let wrapped = wrap_pdf_text_lines(body, *w_pt, *font_pt);
                    let line_h = font_pt * 1.32;
                    let box_h = (wrapped.len().max(1) as f32) * line_h + 6.0;
                    let top_y = (ph - *y_pt).clamp(10.0, ph);
                    let bot_y = (top_y - box_h).max(0.0);
                    let rect = [x_pt.max(0.0), bot_y, x_pt.max(0.0) + w_pt.max(40.0), top_y];
                    let (r, g, b) = rgb_f32(*color_rgb);

                    let mut stream = String::new();
                    stream.push_str(&format!(
                        "q /GS0 gs BT /F1 {font_pt:.2} Tf {r:.3} {g:.3} {b:.3} rg\n"
                    ));
                    for (li, line) in wrapped.iter().enumerate() {
                        let baseline_y = top_y - 3.0 - font_pt - (li as f32) * line_h;
                        let escaped = pdf_escape_winansi(line);
                        stream.push_str(&format!(
                            "1 0 0 1 {:.2} {:.2} Tm ({escaped}) Tj\n",
                            rect[0] + 2.0,
                            baseline_y
                        ));
                    }
                    stream.push_str("ET Q\n");

                    let ap_id = next_id;
                    next_id += 1;
                    let ap_obj = format!(
                        "{ap_id} 0 obj\n<< /Type /XObject /Subtype /Form /FormType 1 /BBox [{:.2} {:.2} {:.2} {:.2}] /Resources << /Font << /F1 {fid} 0 R >> /ExtGState << /GS0 << /Type /ExtGState /CA {alpha:.2} /ca {alpha:.2} >> >> >> /Length {} >>\nstream\n{stream}endstream\nendobj\n",
                        rect[0], rect[1], rect[2], rect[3], stream.len()
                    );
                    let full_esc = pdf_escape_winansi(body);
                    let aid = next_id;
                    next_id += 1;
                    let annot_obj = format!(
                        "{aid} 0 obj\n<< /Type /Annot /Subtype /FreeText /Rect [{:.2} {:.2} {:.2} {:.2}] /Contents ({full_esc}) /DA (/F1 {font_pt:.2} Tf {r:.3} {g:.3} {b:.3} rg) /C [{r:.3} {g:.3} {b:.3}] /CA {alpha:.2} /BS << /W 0 >> /AP << /N {ap_id} 0 R >> /F 4 >>\nendobj\n",
                        rect[0], rect[1], rect[2], rect[3]
                    );
                    ((aid, annot_obj), (ap_id, ap_obj))
                }
            };
            let ap_off = out.len();
            out.extend_from_slice(ap_stream_obj.1.as_bytes());
            new_objs.push((ap_stream_obj.0, 0, ap_off));

            let a_off = out.len();
            out.extend_from_slice(annot_obj_str.1.as_bytes());
            new_objs.push((annot_obj_str.0, 0, a_off));
            annot_refs_str.push(format!("{} 0 R", annot_obj_str.0));
            total_written += 1;
        }

        // Write updated page dictionary with appended /Annots and/or /Rotate (incremental override!)
        let mut patched_dict = if !items.is_empty() {
            replace_or_insert_annots(&orig_page_dict, &annot_refs_str.join(" "))
        } else {
            orig_page_dict.clone()
        };
        if rot > 0 {
            patched_dict = replace_or_insert_rotate(&patched_dict, rot);
            if items.is_empty() {
                total_written += 1;
            }
        }
        let p_offset = out.len();
        out.extend_from_slice(
            format!("{page_obj_id} {page_obj_gen} obj\n{patched_dict}\nendobj\n").as_bytes(),
        );
        new_objs.push((page_obj_id, page_obj_gen, p_offset));
    }

    if new_objs.is_empty() {
        return Ok(0);
    }

    // Write incremental xref table (1 subsection per object id for simplicity & strict ISO 32000 validity).
    let xref_offset = out.len();
    out.extend_from_slice(b"xref\n");
    for &(id, gen_num, off) in &new_objs {
        out.extend_from_slice(format!("{id} 1\n{off:010} {gen_num:05} n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {next_id} /Root {} {} R /Prev {prev_xref}{id_entry} >>\nstartxref\n{xref_offset}\n%%EOF\n",
            root_ref.0, root_ref.1
        )
        .as_bytes(),
    );

    let tmp = dst_pdf.with_extension("pdf.tmp");
    if let Err(e) = fs::write(&tmp, &out) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("write temp PDF failed: {e}"));
    }
    fs::rename(&tmp, dst_pdf).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("finalize PDF failed: {e}")
    })?;
    Ok(total_written)
}

fn json_num(j: &Json) -> Option<f32> {
    match j {
        Json::Num(n) => {
            let v = *n as f32;
            v.is_finite().then_some(v)
        }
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

fn is_pdf_delim_or_ws(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(b, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

/// Finds `key` (e.g. `"/Rotate"`, `"/Annots"`) at PDF dictionary token boundary, skipping literal strings.
fn find_pdf_key(s: &str, key: &str) -> Option<usize> {
    let b = s.as_bytes();
    let kb = key.as_bytes();
    let mut i = 0usize;
    let mut paren_depth = 0usize;
    while i < b.len() {
        if b[i] == b'\\' && paren_depth > 0 {
            i = (i + 2).min(b.len());
            continue;
        }
        if b[i] == b'(' {
            paren_depth += 1;
            i += 1;
            continue;
        }
        if b[i] == b')' && paren_depth > 0 {
            paren_depth -= 1;
            i += 1;
            continue;
        }
        if paren_depth == 0 && b[i..].starts_with(kb) {
            let after_ok = i + kb.len() == b.len() || is_pdf_delim_or_ws(b[i + kb.len()]);
            if after_ok {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn find_matching_bracket(s: &str, open_idx: usize) -> Option<usize> {
    let b = s.as_bytes();
    if b.get(open_idx) != Some(&b'[') {
        return None;
    }
    let mut depth = 0usize;
    let mut paren_depth = 0usize;
    let mut i = open_idx;
    while i < b.len() {
        if b[i] == b'\\' && paren_depth > 0 {
            i = (i + 2).min(b.len());
            continue;
        }
        if b[i] == b'(' {
            paren_depth += 1;
        } else if b[i] == b')' && paren_depth > 0 {
            paren_depth -= 1;
        } else if paren_depth == 0 {
            if b[i] == b'[' {
                depth += 1;
            } else if b[i] == b']' {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

fn parse_dict_int(s: &str, key: &str) -> Option<i64> {
    let i = find_pdf_key(s, key)?;
    s[i + key.len()..].split_whitespace().next()?.parse().ok()
}

fn parse_dict_ref(s: &str, key: &str) -> Option<(u32, u32)> {
    let i = find_pdf_key(s, key)?;
    let mut it = s[i + key.len()..].split_whitespace();
    let id = it.next()?.parse::<u32>().ok()?;
    let gen_num = it.next()?.parse::<u32>().ok()?;
    if it.next()? == "R" {
        Some((id, gen_num))
    } else {
        None
    }
}

fn extract_obj_dict_gen(text: &str, obj_id: u32, obj_gen: u32) -> Option<String> {
    let needle = format!("{obj_id} {obj_gen} obj");
    let mut search_from = 0usize;
    let mut found = None;
    while let Some(pos) = text[search_from..].find(&needle) {
        let abs = search_from + pos;
        let after = abs + needle.len();
        let ok_prev = abs == 0
            || matches!(
                text.as_bytes()[abs - 1],
                b'\n' | b'\r' | b' ' | b'\t'
            );
        let ok_next = after >= text.len()
            || is_pdf_delim_or_ws(text.as_bytes()[after]);
        if ok_prev && ok_next {
            found = Some(abs);
        }
        search_from = after;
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

fn collect_classic_page_refs(text: &str, root_id: u32, root_gen: u32) -> Result<Vec<(u32, u32)>, String> {
    let root_dict = extract_obj_dict_gen(text, root_id, root_gen).ok_or("Missing catalog dict")?;
    let pages_ref = parse_dict_ref(&root_dict, "/Pages").ok_or("Missing /Pages ref")?;
    let mut out = Vec::new();
    walk_pages_node(text, pages_ref.0, pages_ref.1, &mut out, 0);
    Ok(out)
}

fn walk_pages_node(text: &str, node_id: u32, node_gen: u32, out: &mut Vec<(u32, u32)>, depth: u32) {
    if depth > 16 {
        return;
    }
    let Some(dict) = extract_obj_dict_gen(text, node_id, node_gen) else {
        return;
    };
    if let Some(ks) = find_pdf_key(&dict, "/Kids") {
        if let Some(lb_rel) = dict[ks + 5..].find('[') {
            let lb = ks + 5 + lb_rel;
            if let Some(rb) = find_matching_bracket(&dict, lb) {
                let kids_s = &dict[lb + 1..rb];
                let toks: Vec<&str> = kids_s.split_whitespace().collect();
                let mut i = 0;
                while i + 2 < toks.len() {
                    if toks[i + 2] == "R" {
                        if let (Ok(id), Ok(gen_num)) =
                            (toks[i].parse::<u32>(), toks[i + 1].parse::<u32>())
                        {
                            if let Some(child) = extract_obj_dict_gen(text, id, gen_num) {
                                if find_pdf_key(&child, "/Kids").is_some()
                                    && (child.contains("/Type /Pages") || child.contains("/Type/Pages"))
                                {
                                    walk_pages_node(text, id, gen_num, out, depth + 1);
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

fn extract_obj_body_gen(text: &str, obj_id: u32, obj_gen: u32) -> Option<String> {
    let needle = format!("{obj_id} {obj_gen} obj");
    let mut search_from = 0usize;
    let mut found = None;
    while let Some(pos) = text[search_from..].find(&needle) {
        let abs = search_from + pos;
        let ok_prev = abs == 0
            || matches!(
                text.as_bytes()[abs - 1],
                b'\n' | b'\r' | b' ' | b'\t'
            );
        let after = abs + needle.len();
        let ok_next = after == text.len() || is_pdf_delim_or_ws(text.as_bytes()[after]);
        if ok_prev && ok_next {
            found = Some(abs);
        }
        search_from = abs + needle.len();
    }
    let start = found?;
    let body = &text[start + needle.len()..];
    let end = body.find("endobj")?;
    Some(body[..end].trim().to_owned())
}

fn parse_indirect_ref_end(rest: &str) -> Option<(u32, u32, usize)> {
    let bytes = rest.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() { i += 1; }
    let id_s = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() { i += 1; }
    let id = rest[id_s..i].parse::<u32>().ok()?;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() { i += 1; }
    let gen_s = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() { i += 1; }
    let gen_num = rest[gen_s..i].parse::<u32>().ok()?;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() { i += 1; }
    if bytes.get(i) == Some(&b'R') && (i + 1 == bytes.len() || is_pdf_delim_or_ws(bytes[i + 1])) {
        Some((id, gen_num, i + 1))
    } else {
        None
    }
}

fn extract_existing_annots(text: &str, page_dict: &str) -> Vec<String> {
    let mut refs = Vec::new();
    let Some(pos) = find_pdf_key(page_dict, "/Annots") else {
        return refs;
    };
    let rest = &page_dict[pos + 7..];
    let trimmed = rest.trim_start();
    let array_body = if let Some(lb_rel) = trimmed.starts_with('[').then_some(0) {
        find_matching_bracket(trimmed, lb_rel).map(|rb| trimmed[1..rb].to_owned())
    } else if let Some((id, gen_num, _)) = parse_indirect_ref_end(rest) {
        extract_obj_body_gen(text, id, gen_num).and_then(|body| {
            let b = body.trim();
            find_matching_bracket(b, 0).map(|rb| b[1..rb].to_owned())
        })
    } else {
        None
    };
    if let Some(inner) = array_body {
        // Walk top-level items tracking <<...>>, [...], and (...) so inline annotation dicts
        // are preserved verbatim instead of dropping them or hoisting nested `X Y R` refs.
        let b = inner.as_bytes();
        let mut i = 0usize;
        while i < b.len() {
            while i < b.len() && b[i].is_ascii_whitespace() { i += 1; }
            if i >= b.len() { break; }
            if i + 1 < b.len() && b[i] == b'<' && b[i + 1] == b'<' {
                let start = i;
                let mut depth = 0i32;
                let mut paren = 0i32;
                while i < b.len() {
                    if paren == 0 && i + 1 < b.len() && b[i] == b'<' && b[i + 1] == b'<' {
                        depth += 1;
                        i += 2;
                    } else if paren == 0 && i + 1 < b.len() && b[i] == b'>' && b[i + 1] == b'>' {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            refs.push(inner[start..i].to_owned());
                            break;
                        }
                    } else if b[i] == b'\\' && paren > 0 {
                        i = (i + 2).min(b.len());
                    } else if b[i] == b'(' {
                        paren += 1;
                        i += 1;
                    } else if b[i] == b')' && paren > 0 {
                        paren -= 1;
                        i += 1;
                    } else {
                        i += 1;
                    }
                }
                continue;
            }
            if let Some((id, gen_num, consumed)) = parse_indirect_ref_end(&inner[i..]) {
                refs.push(format!("{id} {gen_num} R"));
                i += consumed;
                continue;
            }
            i += 1;
        }
    }
    refs
}

fn replace_or_insert_annots(page_dict: &str, refs_joined: &str) -> String {
    if let Some(pos) = find_pdf_key(page_dict, "/Annots") {
        let rest = &page_dict[pos + 7..];
        let ws = rest.len() - rest.trim_start().len();
        if rest[ws..].starts_with('[') {
            if let Some(rb) = find_matching_bracket(page_dict, pos + 7 + ws) {
                let mut s = String::new();
                s.push_str(&page_dict[..pos]);
                s.push_str(&format!("/Annots [{refs_joined}]"));
                s.push_str(&page_dict[rb + 1..]);
                return s;
            }
        } else if let Some((_, _, end_rel)) = parse_indirect_ref_end(rest) {
            let mut s = String::new();
            s.push_str(&page_dict[..pos]);
            s.push_str(&format!("/Annots [{refs_joined}]"));
            s.push_str(&page_dict[pos + 7 + end_rel..]);
            return s;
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

fn replace_or_insert_rotate(page_dict: &str, rot: u16) -> String {
    if let Some(pos) = find_pdf_key(page_dict, "/Rotate") {
        let rest = &page_dict[pos + 7..];
        let bytes = rest.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let num_s = i;
        while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'-') {
            i += 1;
        }
        if i > num_s {
            let orig_deg = rest[num_s..i].parse::<i32>().unwrap_or(0);
            let combined = (orig_deg + rot as i32).rem_euclid(360);
            let end = pos + 7 + i;
            let mut s = String::new();
            s.push_str(&page_dict[..pos]);
            s.push_str(&format!("/Rotate {combined}"));
            s.push_str(&page_dict[end..]);
            return s;
        }
    }
    if let Some(end) = page_dict.rfind(">>") {
        let mut s = String::new();
        s.push_str(&page_dict[..end]);
        s.push_str(&format!(" /Rotate {rot} >>"));
        return s;
    }
    page_dict.to_owned()
}

fn pdf_escape_winansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\r' => {}
            '\n' => out.push_str("\\n"),
            '\u{20AC}' => out.push_str("\\200"), // Euro
            '\u{2013}' => out.push_str("\\226"), // en-dash
            '\u{2014}' => out.push_str("\\227"), // em-dash
            '\u{2018}' => out.push_str("\\221"),
            '\u{2019}' => out.push_str("\\222"),
            '\u{201C}' => out.push_str("\\223"),
            '\u{201D}' => out.push_str("\\224"),
            '\u{2022}' => out.push_str("\\225"), // bullet
            '\u{2026}' => out.push_str("\\205"), // ellipsis
            c if (' '..='~').contains(&c) => out.push(c),
            c if (0xA0..=0xFF).contains(&(c as u32)) => out.push_str(&format!("\\{:03o}", c as u32)),
            _ => out.push('?'),
        }
    }
    out
}

fn wrap_pdf_text_lines(text: &str, w_pt: f32, font_pt: f32) -> Vec<String> {
    let max_chars = ((w_pt / (font_pt * 0.54)).floor() as usize).max(10);
    let mut lines = Vec::new();
    for raw in text.lines() {
        if raw.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for word in raw.split_whitespace() {
            let need = if cur.is_empty() { word.len() } else { cur.len() + 1 + word.len() };
            if !cur.is_empty() && need > max_chars {
                lines.push(std::mem::take(&mut cur));
            }
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(word);
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_pdf_save_preserves_original_bytes() {
        let base_pdf = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>\nendobj\nxref\n0 4\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \n0000000115 00000 n \ntrailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n186\n%%EOF\n";
        let dir = std::env::temp_dir().join(format!("slate_pdf_inc_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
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
                    widths: vec![2.3, 2.5, 2.4],
                },
                PdfAnnot::Stroke {
                    color_rgb: 0xF59E0B,
                    width_pt: 14.0,
                    alpha: 0.30,
                    points: vec![(80.0, 200.0), (180.0, 200.0), (260.0, 204.0)],
                    widths: Vec::new(),
                },
            ],
        );
        let n = save_annotated_pdf_incremental(&src, &dst, &[(612.0, 792.0)], &annots, &HashMap::new()).unwrap();
        assert_eq!(n, 2);

        let saved = fs::read(&dst).unwrap();
        assert!(saved.starts_with(base_pdf), "original bytes must be untouched");
        let saved_s = String::from_utf8_lossy(&saved);
        assert!(saved_s.contains("/Subtype /Ink"));
        assert!(saved_s.contains("/AP << /N "));
        assert!(saved_s.contains("/BM /Multiply"));
        assert!(saved_s.contains("/IT /HighlightInk"));
        assert!(saved_s.contains(" c\n"), "smooth Catmull-Rom cubic Bezier operator missing");
        assert!(saved_s.contains("/Prev 186"));
        assert!(saved_s.contains("/Annots [5 0 R 7 0 R]"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn incremental_pdf_save_writes_freetext_and_rotate() {
        let base_pdf = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>\nendobj\nxref\n0 4\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \n0000000115 00000 n \ntrailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n186\n%%EOF\n";
        let dir = std::env::temp_dir().join(format!("slate_pdf_ft_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let src = dir.join("orig.pdf");
        let dst = dir.join("out.pdf");
        fs::write(&src, base_pdf).unwrap();

        let mut annots = HashMap::new();
        annots.insert(
            0u32,
            vec![PdfAnnot::Text {
                color_rgb: 0x2563EB,
                font_pt: 14.0,
                alpha: 1.0,
                x_pt: 72.0,
                y_pt: 120.0,
                w_pt: 200.0,
                text: "Hello Raeen PDF!".to_owned(),
            }],
        );
        let mut rots = HashMap::new();
        rots.insert(0u32, 90u16);
        let n = save_annotated_pdf_incremental(&src, &dst, &[(612.0, 792.0)], &annots, &rots).unwrap();
        assert_eq!(n, 1);

        let saved_s = String::from_utf8(fs::read(&dst).unwrap()).unwrap();
        assert!(saved_s.contains("/BaseFont /Helvetica"));
        assert!(saved_s.contains("/Subtype /FreeText"));
        assert!(saved_s.contains("(Hello Raeen PDF!) Tj"));
        assert!(saved_s.contains("/Rotate 90"));

        // Verify rotation round-trips identically for all 4 quadrants.
        for rot in [0u16, 90, 180, 270] {
            let (dx, dy) = unrot_to_disp_pt(123.5, 456.25, 612.0, 792.0, rot);
            let (rx, ry) = disp_to_unrot_pt(dx, dy, 612.0, 792.0, rot);
            assert!((rx - 123.5).abs() < 0.001 && (ry - 456.25).abs() < 0.001);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn incremental_pdf_save_preserves_indirect_annots_mediabox_and_rotates() {
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let objs = [
            "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
            "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n",
            "3 0 obj\n<< /Type/Page /Parent 2 0 R /Annots 4 0 R /MediaBox [0 0 612 792] /Rotate 90 >>\nendobj\n",
            "4 0 obj\n[99 0 R]\nendobj\n",
        ];
        let mut offsets = Vec::new();
        for o in objs {
            offsets.push(pdf.len());
            pdf.extend_from_slice(o.as_bytes());
        }
        let xref_off = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
        for off in offsets {
            pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_off}\n%%EOF\n", objs.len() + 1).as_bytes());

        let dir = std::env::temp_dir().join(format!("slate_pdf_ind_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let src = dir.join("orig.pdf");
        let dst = dir.join("out.pdf");
        fs::write(&src, &pdf).unwrap();

        let mut annots = HashMap::new();
        annots.insert(
            0u32,
            vec![PdfAnnot::Text {
                color_rgb: 0x111111,
                font_pt: 12.0,
                alpha: 1.0,
                x_pt: 50.0,
                y_pt: 50.0,
                w_pt: 150.0,
                text: "Note \u{2014} \u{20AC}100".to_owned(),
            }],
        );
        let mut rots = HashMap::new();
        rots.insert(0u32, 90u16);
        let n = save_annotated_pdf_incremental(&src, &dst, &[(612.0, 792.0)], &annots, &rots).unwrap();
        assert_eq!(n, 1);

        let saved = fs::read_to_string(&dst).unwrap();
        assert!(saved.contains("/MediaBox [0 0 612 792]"), "indirect /Annots must not corrupt /MediaBox");
        assert!(saved.contains("/Annots [99 0 R "), "existing indirect /Annots ref must be preserved");
        assert!(saved.contains("/Rotate 180"), "90 + 90 should compose to /Rotate 180");

        // Nested inline dict inside /Annots must be preserved verbatim (not hoisting nested /AP /N ref).
        let nested_dict = "<< /Type /Page /Annots [<< /Subtype /Text /AP << /N 7 0 R >> >> 9 0 R] /MediaBox [0 0 612 792] >>";
        let extracted = extract_existing_annots("", nested_dict);
        assert_eq!(extracted, vec!["<< /Subtype /Text /AP << /N 7 0 R >> >>", "9 0 R"]);
        let replaced = replace_or_insert_annots(nested_dict, "10 0 R");
        assert!(replaced.contains("/MediaBox [0 0 612 792]"));
        assert!(replaced.contains("/Annots [10 0 R]"));

        // Reject encrypted PDF trailers cleanly instead of dropping /Encrypt.
        let enc_pdf = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>\nendobj\nxref\n0 4\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \n0000000115 00000 n \ntrailer\n<< /Size 4 /Root 1 0 R /Encrypt 9 0 R >>\nstartxref\n186\n%%EOF\n";
        let esrc = dir.join("enc.pdf");
        fs::write(&esrc, enc_pdf).unwrap();
        let enc_err = save_annotated_pdf_incremental(&esrc, &dst, &[(612.0, 792.0)], &annots, &HashMap::new()).unwrap_err();
        assert!(enc_err.to_lowercase().contains("encrypt"), "expected encrypt rejection, got: {enc_err}");

        // Reject PDF 1.5+ /XRef object cleanly instead of writing malformed xref.
        let xref_stream_pdf = b"%PDF-1.5\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n10 0 obj\n<< /Type /XRef /Size 11 >>\nstream\n\nendstream\nendobj\nstartxref\n56\n%%EOF\n";
        let xsrc = dir.join("xref_stream.pdf");
        fs::write(&xsrc, xref_stream_pdf).unwrap();
        assert!(save_annotated_pdf_incremental(&xsrc, &dst, &[(612.0, 792.0)], &annots, &HashMap::new()).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
