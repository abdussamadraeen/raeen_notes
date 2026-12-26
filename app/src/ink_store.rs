use std::fs;
use std::path::{Path, PathBuf};

pub use slate_core::{
    decode_ink_json, encode_ink_json, spectrum_bar_pick, InkStroke, InkTool, PaperStyle,
    INK_PALETTE_RGB as INK_PALETTE,
};

use crate::vault_store::local_now_parts;

#[derive(Clone, Debug)]
pub struct InkCanvasState {
    pub strokes: Vec<InkStroke>,
    pub redo_stack: Vec<InkStroke>,
    pub active_stroke: Option<InkStroke>,
    pub tool: InkTool,
    pub color_rgb: u32,
    /// 0 = XS, 1 = S, 2 = M, 3 = L, 4 = XL.
    pub stroke_size: u8,
    /// Xournal++ / Samsung Notes–style automatic line/circle/rect snapping on pen release.
    pub auto_shape: bool,
    pub paper: PaperStyle,
    pub drawing: bool,
}

impl Default for InkCanvasState {
    fn default() -> Self {
        Self {
            strokes: Vec::new(),
            redo_stack: Vec::new(),
            active_stroke: None,
            tool: InkTool::Pen,
            color_rgb: 0x2563EB,
            stroke_size: 1,
            auto_shape: true,
            paper: PaperStyle::DotGrid,
            drawing: false,
        }
    }
}

impl InkCanvasState {
    pub fn begin_stroke(&mut self, nx: f32, ny: f32) {
        if self.tool == InkTool::Eraser {
            self.erase_near(nx, ny);
            self.drawing = true;
            return;
        }
        let (width, alpha) = match self.tool {
            InkTool::Pen => (
                match self.stroke_size { 0 => 1.2, 1 => 2.2, 2 => 3.4, 3 => 5.0, _ => 7.2 },
                1.0,
            ),
            InkTool::Fountain => (
                match self.stroke_size { 0 => 2.0, 1 => 3.6, 2 => 5.4, 3 => 7.6, _ => 10.2 },
                0.96,
            ),
            InkTool::Pencil => (
                match self.stroke_size { 0 => 1.1, 1 => 1.8, 2 => 2.8, 3 => 4.2, _ => 6.0 },
                0.56,
            ),
            InkTool::Brush => (
                match self.stroke_size { 0 => 4.5, 1 => 8.0, 2 => 13.0, 3 => 20.0, _ => 28.0 },
                0.68,
            ),
            InkTool::Highlighter => (
                match self.stroke_size { 0 => 8.0, 1 => 12.0, 2 => 16.0, 3 => 22.0, _ => 30.0 },
                0.28,
            ),
            InkTool::Eraser => (2.0, 1.0),
        };
        self.active_stroke = Some(InkStroke {
            color_rgb: self.color_rgb,
            width,
            alpha,
            points: vec![(nx, ny)],
        });
        self.drawing = true;
    }

    pub fn push_point(&mut self, nx: f32, ny: f32) {
        if !self.drawing {
            return;
        }
        if self.tool == InkTool::Eraser {
            self.erase_near(nx, ny);
            return;
        }
        if let Some(ref mut s) = self.active_stroke {
            if let Some(&(lx, ly)) = s.points.last() {
                let d2 = (nx - lx) * (nx - lx) + (ny - ly) * (ny - ly);
                if d2 < 2.2 * 2.2 {
                    return;
                }
            }
            s.points.push((nx, ny));
        }
    }

    pub fn end_stroke(&mut self) {
        self.drawing = false;
        if let Some(mut s) = self.active_stroke.take() {
            if !s.points.is_empty() {
                if matches!(self.tool, InkTool::Pen | InkTool::Fountain)
                    && self.auto_shape
                    && s.points.len() >= 5
                {
                    if let Some(snapped) = slate_core::recognize_and_snap_shape(&s.points) {
                        s.points = snapped;
                    }
                }
                self.redo_stack.clear();
                self.strokes.push(s);
            }
        }
    }

    fn erase_near(&mut self, nx: f32, ny: f32) {
        // Segment-level distance test (modeled after Xournal++ EraseHandler.cpp)
        self.strokes
            .retain(|s| !slate_core::stroke_hits_point(&s.points, nx, ny, 16.0));
    }

    pub fn undo(&mut self) {
        if let Some(s) = self.strokes.pop() {
            self.redo_stack.push(s);
        }
    }

    pub fn redo(&mut self) {
        if let Some(s) = self.redo_stack.pop() {
            self.strokes.push(s);
        }
    }

    pub fn clear(&mut self) {
        self.strokes.clear();
        self.redo_stack.clear();
        self.active_stroke = None;
    }

    pub fn save_to_vault_assets(&self, vault_root: &Path) -> Result<(PathBuf, String), String> {
        let assets = vault_root.join("assets");
        fs::create_dir_all(&assets).map_err(|e| format!("create assets dir failed: {e}"))?;
        let (y, m, d, hh, mm) = local_now_parts();
        let ts = slate_core::history_tree::now_ms() % 1000;
        let fname = format!("sketch-{y:04}{m:02}{d:02}-{hh:02}{mm:02}-{ts:03}.ink.json");
        let path = assets.join(&fname);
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
