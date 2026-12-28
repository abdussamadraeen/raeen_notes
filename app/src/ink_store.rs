use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub use slate_core::{
    compute_velocity_widths, decode_ink_json, encode_ink_json, erase_stroke_split, hsv_to_rgb,
    lasso_select_indices, optimize_stroke_with_widths, rgb_to_hsv, spectrum_bar_pick,
    streamline_point, InkStroke, InkTool, PaperStyle, INK_PALETTE_RGB as INK_PALETTE,
};

use crate::vault_store::local_now_parts;

#[derive(Clone, Debug)]
pub struct InkCanvasState {
    pub strokes: Vec<InkStroke>,
    pub undo_stack: Vec<Vec<InkStroke>>,
    pub redo_stack: Vec<Vec<InkStroke>>,
    pub active_stroke: Option<InkStroke>,
    pub active_raw_pts: Vec<(f32, f32)>,
    pub active_times_ms: Vec<f64>,
    pub stroke_started_at: Instant,
    pub tool: InkTool,
    pub color_rgb: u32,
    pub hsv_h: f32,
    pub hsv_s: f32,
    pub hsv_v: f32,
    pub recent_colors: Vec<u32>,
    /// Continuous nib base thickness in logical DIPs (`1.0..=28.0`).
    pub size_px: f32,
    /// Continuous stroke opacity multiplier (`0.15..=1.0`).
    pub alpha_mul: f32,
    /// Xournal++ / Samsung Notes–style automatic line/circle/rect/triangle snapping.
    pub auto_shape: bool,
    pub paper: PaperStyle,
    pub drawing: bool,
    pub last_erase_pt: Option<(f32, f32)>,
    pub erased_in_drag: bool,
    pub selected_strokes: Vec<usize>,
    pub lasso_poly: Vec<(f32, f32)>,
    pub lasso_drag: Option<(f32, f32)>,
    pub show_color_studio: bool,
    pub recolor_snapshotted: bool,
}

impl Default for InkCanvasState {
    fn default() -> Self {
        let rgb = 0x2563EB;
        let (h, s, v) = rgb_to_hsv(rgb);
        Self {
            strokes: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            active_stroke: None,
            active_raw_pts: Vec::new(),
            active_times_ms: Vec::new(),
            stroke_started_at: Instant::now(),
            tool: InkTool::Pen,
            color_rgb: rgb,
            hsv_h: h,
            hsv_s: s,
            hsv_v: v,
            recent_colors: vec![0x2563EB, 0xDC2626, 0x16A34A, 0xF59E0B, 0x7C3AED, 0x18181B],
            size_px: 3.2,
            alpha_mul: 1.0,
            auto_shape: true,
            paper: PaperStyle::DotGrid,
            drawing: false,
            last_erase_pt: None,
            erased_in_drag: false,
            selected_strokes: Vec::new(),
            lasso_poly: Vec::new(),
            lasso_drag: None,
            show_color_studio: false,
            recolor_snapshotted: false,
        }
    }
}

impl InkCanvasState {
    pub fn load_fresh(&mut self, strokes: Vec<InkStroke>, paper: PaperStyle) {
        self.drawing = false;
        self.active_stroke = None;
        self.active_raw_pts.clear();
        self.active_times_ms.clear();
        self.lasso_drag = None;
        self.last_erase_pt = None;
        self.erased_in_drag = false;
        self.recolor_snapshotted = false;
        self.lasso_poly.clear();
        self.selected_strokes.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.strokes = strokes;
        self.paper = paper;
    }

    pub fn end_recolor_drag(&mut self) {
        self.recolor_snapshotted = false;
    }
    fn snapshot_undo(&mut self) {
        self.redo_stack.clear();
        if self.undo_stack.len() >= 48 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.strokes.clone());
    }

    pub fn set_color_rgb(&mut self, rgb: u32) {
        self.color_rgb = rgb & 0x00FF_FFFF;
        let (h, s, v) = rgb_to_hsv(self.color_rgb);
        if s > 0.02 && v > 0.02 {
            self.hsv_h = h;
        }
        self.hsv_s = s;
        self.hsv_v = v;
        self.record_recent_color(self.color_rgb);
        if !self.selected_strokes.is_empty() {
            if !self.recolor_snapshotted {
                self.recolor_selected(self.color_rgb);
            } else {
                for &idx in &self.selected_strokes {
                    if let Some(st) = self.strokes.get_mut(idx) {
                        st.color_rgb = self.color_rgb;
                    }
                }
            }
        }
    }

    pub fn set_hsv(&mut self, h: f32, s: f32, v: f32) {
        if !h.is_finite() || !s.is_finite() || !v.is_finite() {
            return;
        }
        self.hsv_h = h.rem_euclid(360.0);
        self.hsv_s = s.clamp(0.0, 1.0);
        self.hsv_v = v.clamp(0.0, 1.0);
        self.color_rgb = hsv_to_rgb(self.hsv_h, self.hsv_s, self.hsv_v);
        if !self.selected_strokes.is_empty() {
            if !self.recolor_snapshotted {
                self.recolor_selected(self.color_rgb);
                self.recolor_snapshotted = true;
            } else {
                for &idx in &self.selected_strokes {
                    if let Some(st) = self.strokes.get_mut(idx) {
                        st.color_rgb = self.color_rgb;
                    }
                }
            }
        }
    }

    pub fn record_recent_color(&mut self, rgb: u32) {
        self.recent_colors.retain(|&c| c != rgb);
        self.recent_colors.insert(0, rgb);
        self.recent_colors.truncate(6);
    }

    pub fn effective_width_and_alpha(&self) -> (f32, f32) {
        let s = self.size_px.clamp(1.0, 28.0);
        let a = self.alpha_mul.clamp(0.15, 1.0);
        match self.tool {
            InkTool::Pen => (s, a),
            InkTool::Fountain => ((s * 1.45).clamp(1.8, 34.0), (0.96 * a).clamp(0.12, 1.0)),
            InkTool::Pencil => ((s * 0.92).clamp(1.1, 22.0), (0.68 * a).clamp(0.12, 0.92)),
            InkTool::Brush => ((s * 2.25).clamp(3.0, 44.0), (0.78 * a).clamp(0.12, 0.95)),
            InkTool::Highlighter => ((s * 3.8).clamp(8.0, 48.0), (0.30 * a).clamp(0.10, 0.65)),
            InkTool::Eraser | InkTool::Lasso => (s, a),
        }
    }

    pub fn selection_bounds(&self) -> Option<[f32; 4]> {
        if self.selected_strokes.is_empty() {
            return None;
        }
        let (mut minx, mut miny, mut maxx, mut maxy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut any = false;
        for &idx in &self.selected_strokes {
            if let Some(st) = self.strokes.get(idx) {
                let pad = st.width * 0.5 + 4.0;
                for &(px, py) in &st.points {
                    minx = minx.min(px - pad);
                    miny = miny.min(py - pad);
                    maxx = maxx.max(px + pad);
                    maxy = maxy.max(py + pad);
                    any = true;
                }
            }
        }
        any.then_some([minx, miny, (maxx - minx).max(12.0), (maxy - miny).max(12.0)])
    }

    pub fn begin_stroke(&mut self, nx: f32, ny: f32) {
        self.drawing = true;
        if self.tool == InkTool::Eraser {
            self.last_erase_pt = Some((nx, ny));
            self.erased_in_drag = false;
            self.erase_segment(nx, ny, nx, ny);
            return;
        }
        if self.tool == InkTool::Lasso {
            if let Some([bx, by, bw, bh]) = self.selection_bounds() {
                if nx >= bx && nx <= bx + bw && ny >= by && ny <= by + bh {
                    self.snapshot_undo();
                    self.lasso_drag = Some((nx, ny));
                    return;
                }
            }
            self.selected_strokes.clear();
            self.lasso_drag = None;
            self.lasso_poly.clear();
            self.lasso_poly.push((nx, ny));
            return;
        }

        self.selected_strokes.clear();
        self.record_recent_color(self.color_rgb);
        let (width, alpha) = self.effective_width_and_alpha();
        self.stroke_started_at = Instant::now();
        self.active_raw_pts.clear();
        self.active_raw_pts.push((nx, ny));
        self.active_times_ms.clear();
        self.active_times_ms.push(0.0);
        let widths = compute_velocity_widths(&[(nx, ny)], &[0.0], width, self.tool);
        self.active_stroke = Some(InkStroke {
            color_rgb: self.color_rgb,
            width,
            alpha,
            points: vec![(nx, ny)],
            kind: self.tool.as_u8(),
            widths,
        });
    }

    pub fn push_point(&mut self, nx: f32, ny: f32) {
        if !self.drawing || !nx.is_finite() || !ny.is_finite() {
            return;
        }
        if self.tool == InkTool::Eraser {
            let (ax, ay) = self.last_erase_pt.unwrap_or((nx, ny));
            self.erase_segment(ax, ay, nx, ny);
            self.last_erase_pt = Some((nx, ny));
            return;
        }
        if self.tool == InkTool::Lasso {
            if let Some((lx, ly)) = self.lasso_drag {
                let dx = nx - lx;
                let dy = ny - ly;
                for &idx in &self.selected_strokes {
                    if let Some(st) = self.strokes.get_mut(idx) {
                        for p in &mut st.points {
                            p.0 += dx;
                            p.1 += dy;
                        }
                    }
                }
                self.lasso_drag = Some((nx, ny));
            } else if let Some(&(lx, ly)) = self.lasso_poly.last() {
                if (nx - lx).hypot(ny - ly) >= 3.0 {
                    self.lasso_poly.push((nx, ny));
                }
            }
            return;
        }

        let stabilize = match self.tool {
            InkTool::Highlighter => 0.62,
            InkTool::Fountain => 0.42,
            InkTool::Brush => 0.40,
            InkTool::Pen => 0.28,
            _ => 0.16,
        };
        let elapsed = self.stroke_started_at.elapsed().as_secs_f64() * 1000.0;
        let tool = self.tool;
        if let Some(ref mut s) = self.active_stroke {
            let prev = s.points.last().copied().unwrap_or((nx, ny));
            let sp = streamline_point(prev, (nx, ny), stabilize);
            let d2 = (sp.0 - prev.0) * (sp.0 - prev.0) + (sp.1 - prev.1) * (sp.1 - prev.1);
            if d2 < 2.0 * 2.0 {
                return;
            }
            s.points.push(sp);
            self.active_raw_pts.push((nx, ny));
            self.active_times_ms.push(elapsed);
            s.widths = compute_velocity_widths(&s.points, &self.active_times_ms, s.width, tool);
        }
    }

    pub fn end_stroke(&mut self) {
        self.drawing = false;
        self.last_erase_pt = None;
        self.erased_in_drag = false;
        if self.tool == InkTool::Lasso {
            if self.lasso_drag.take().is_none() && self.lasso_poly.len() >= 3 {
                self.selected_strokes = lasso_select_indices(&self.strokes, &self.lasso_poly);
            }
            self.lasso_poly.clear();
            return;
        }

        if let Some(mut s) = self.active_stroke.take() {
            if !s.points.is_empty() {
                if s.points.len() >= 8 {
                    let (opt_pts, opt_w) = optimize_stroke_with_widths(&s.points, &s.widths, 2.4, 0.65);
                    s.points = opt_pts;
                    s.widths = opt_w;
                }
                if matches!(self.tool, InkTool::Pen | InkTool::Fountain)
                    && self.auto_shape
                    && s.points.len() >= 5
                {
                    if let Some(snapped) = slate_core::recognize_and_snap_shape(&s.points) {
                        s.points = snapped;
                        s.widths.clear();
                        s.kind = 0;
                    }
                }
                self.snapshot_undo();
                self.strokes.push(s);
            }
        }
        self.active_raw_pts.clear();
        self.active_times_ms.clear();
    }

    fn erase_segment(&mut self, ax: f32, ay: f32, bx: f32, by: f32) {
        let radius = (self.size_px * 1.8).clamp(8.0, 28.0);
        if let Some(next) = erase_stroke_split(&self.strokes, ax, ay, bx, by, radius) {
            if !self.erased_in_drag {
                self.snapshot_undo();
                self.erased_in_drag = true;
            }
            self.strokes = next;
        }
    }

    pub fn recolor_selected(&mut self, rgb: u32) {
        if self.selected_strokes.is_empty() {
            return;
        }
        self.snapshot_undo();
        for &idx in &self.selected_strokes {
            if let Some(st) = self.strokes.get_mut(idx) {
                st.color_rgb = rgb;
            }
        }
    }

    pub fn delete_selected(&mut self) {
        if self.selected_strokes.is_empty() {
            return;
        }
        self.snapshot_undo();
        let mut keep = vec![true; self.strokes.len()];
        for &idx in &self.selected_strokes {
            if let Some(slot) = keep.get_mut(idx) {
                *slot = false;
            }
        }
        let mut idx = 0usize;
        self.strokes.retain(|_| {
            let k = keep[idx];
            idx += 1;
            k
        });
        self.selected_strokes.clear();
    }

    pub fn undo(&mut self) {
        self.drawing = false;
        self.active_stroke = None;
        self.lasso_drag = None;
        self.last_erase_pt = None;
        self.selected_strokes.clear();
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.strokes.clone());
            self.strokes = prev;
        }
    }

    pub fn redo(&mut self) {
        self.drawing = false;
        self.active_stroke = None;
        self.lasso_drag = None;
        self.last_erase_pt = None;
        self.selected_strokes.clear();
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.strokes.clone());
            self.strokes = next;
        }
    }

    pub fn clear(&mut self) {
        self.drawing = false;
        self.lasso_drag = None;
        self.last_erase_pt = None;
        if !self.strokes.is_empty() {
            self.snapshot_undo();
            self.strokes.clear();
        }
        self.selected_strokes.clear();
        self.lasso_poly.clear();
        self.active_stroke = None;
    }

    pub fn save_to_vault_assets(&self, vault_root: &Path) -> Result<(PathBuf, String), String> {
        let assets = vault_root.join("assets");
        fs::create_dir_all(&assets).map_err(|e| format!("create assets dir failed: {e}"))?;
        let (y, m, d, hh, mm) = local_now_parts();
        let ts = slate_core::history_tree::now_ms() % 100_000;
        let mut fname = format!("sketch-{y:04}{m:02}{d:02}-{hh:02}{mm:02}-{ts:05}.ink.json");
        let mut path = assets.join(&fname);
        let mut seq = 2usize;
        while path.exists() {
            fname = format!("sketch-{y:04}{m:02}{d:02}-{hh:02}{mm:02}-{ts:05}-{seq}.ink.json");
            path = assets.join(&fname);
            seq += 1;
        }
        fs::write(&path, encode_ink_json(&self.strokes).as_bytes())
            .map_err(|e| format!("write sketch failed: {e}"))?;
        Ok((path, format!("assets/{fname}")))
    }
}

#[allow(dead_code)]
pub fn load_ink_strokes(path: &Path) -> Vec<InkStroke> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    decode_ink_json(&raw)
}
