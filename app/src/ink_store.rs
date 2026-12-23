use std::fs;
use std::path::{Path, PathBuf};

use slate_core::Json;

use crate::vault_store::local_now_parts;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InkTool {
    Pen,
    Highlighter,
    Eraser,
}

impl Default for InkTool {
    fn default() -> Self {
        Self::Pen
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaperStyle {
    DotGrid,
    Ruled,
    Blank,
}

impl Default for PaperStyle {
    fn default() -> Self {
        Self::DotGrid
    }
}

#[derive(Clone, Debug)]
pub struct InkStroke {
    pub color_rgb: u32,
    pub width: f32,
    pub alpha: f32,
    pub points: Vec<(f32, f32)>,
}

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

pub const INK_PALETTE: &[u32] = &[
    0xEDF0F7, // Crisp ink white
    0x5B9DFF, // Cobalt blue
    0x3CD19B, // Mint green
    0xF5BA4A, // Amber gold
    0xF47891, // Coral rose
    0xA689FA, // Soft violet
];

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

        let mut arr = Vec::with_capacity(self.strokes.len());
        for s in &self.strokes {
            let mut m_obj = Json::obj();
            m_obj.insert("color".into(), Json::Int(s.color_rgb as i64));
            m_obj.insert("width".into(), Json::Num(s.width as f64));
            m_obj.insert("alpha".into(), Json::Num(s.alpha as f64));
            let pts: Vec<Json> = s
                .points
                .iter()
                .map(|&(x, y)| Json::Arr(vec![Json::Num(x as f64), Json::Num(y as f64)]))
                .collect();
            m_obj.insert("pts".into(), Json::Arr(pts));
            arr.push(Json::Obj(m_obj));
        }
        let mut root = Json::obj();
        root.insert("version".into(), Json::Int(1));
        root.insert("strokes".into(), Json::Arr(arr));
        fs::write(&path, Json::Obj(root).to_json_string().as_bytes())
            .map_err(|e| format!("write sketch failed: {e}"))?;
        Ok((path, format!("assets/{fname}")))
    }
}

#[allow(dead_code)]
pub fn load_ink_strokes(path: &Path) -> Vec<InkStroke> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(v) = Json::parse(&raw) else {
        return Vec::new();
    };
    let Some(Json::Arr(items)) = v.get("strokes") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let color_rgb = item.get("color").and_then(|x| x.as_u64()).unwrap_or(0x5B9DFF) as u32;
        let width = item.get("width").and_then(|x| match x {
            Json::Num(f) => Some(*f as f32),
            Json::Int(n) => Some(*n as f32),
            _ => None,
        }).unwrap_or(2.4);
        let alpha = item.get("alpha").and_then(|x| match x {
            Json::Num(f) => Some(*f as f32),
            Json::Int(n) => Some(*n as f32),
            _ => None,
        }).unwrap_or(1.0);
        let mut points = Vec::new();
        if let Some(Json::Arr(pts)) = item.get("pts") {
            for p in pts {
                if let Json::Arr(pair) = p {
                    if pair.len() >= 2 {
                        let x = match &pair[0] {
                            Json::Num(f) => *f as f32,
                            Json::Int(n) => *n as f32,
                            _ => 0.0,
                        };
                        let y = match &pair[1] {
                            Json::Num(f) => *f as f32,
                            Json::Int(n) => *n as f32,
                            _ => 0.0,
                        };
                        points.push((x, y));
                    }
                }
            }
        }
        if !points.is_empty() {
            out.push(InkStroke { color_rgb, width, alpha, points });
        }
    }
    out
}
