use std::fs;
use std::path::{Path, PathBuf};

pub use slate_core::{
    decode_ink_json, encode_ink_json, InkStroke, InkTool, PaperStyle, INK_PALETTE_RGB as INK_PALETTE,
};

use crate::vault_store::local_now_parts;

#[derive(Clone, Debug)]
pub struct InkCanvasState {
    pub strokes: Vec<InkStroke>,
    pub active_stroke: Option<InkStroke>,
    pub tool: InkTool,
    pub color_rgb: u32,
    pub paper: PaperStyle,
    pub drawing: bool,
}

impl Default for InkCanvasState {
    fn default() -> Self {
        Self {
            strokes: Vec::new(),
            active_stroke: None,
            tool: InkTool::Pen,
            color_rgb: 0x5B9DFF,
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
            InkTool::Pen => (2.6, 1.0),
            InkTool::Highlighter => (14.0, 0.28),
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
                if d2 < 2.5 * 2.5 {
                    return;
                }
            }
            s.points.push((nx, ny));
        }
    }

    pub fn end_stroke(&mut self) {
        self.drawing = false;
        if let Some(s) = self.active_stroke.take() {
            if !s.points.is_empty() {
                self.strokes.push(s);
            }
        }
    }

    fn erase_near(&mut self, nx: f32, ny: f32) {
        let r2 = 22.0 * 22.0;
        self.strokes.retain(|s| {
            !s.points
                .iter()
                .any(|&(px, py)| (px - nx) * (px - nx) + (py - ny) * (py - ny) <= r2)
        });
    }

    pub fn undo(&mut self) {
        self.strokes.pop();
    }

    pub fn clear(&mut self) {
        self.strokes.clear();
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
