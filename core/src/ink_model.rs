use crate::json_mini::Json;

/// Platform-independent vector ink stroke model shared identically across
/// Windows Direct2D and Android Canvas (`.ink.json` format v1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InkTool {
    #[default]
    Pen,
    Highlighter,
    Eraser,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaperStyle {
    #[default]
    DotGrid,
    Ruled,
    Blank,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InkStroke {
    pub color_rgb: u32,
    pub width: f32,
    pub alpha: f32,
    pub points: Vec<(f32, f32)>,
}

pub const INK_PALETTE_RGB: &[u32] = &[
    0xEDF0F7, // Crisp ink white
    0x5B9DFF, // Cobalt blue
    0x3CD19B, // Mint green
    0xF5BA4A, // Amber gold
    0xF47891, // Coral rose
    0xA689FA, // Soft violet
];

pub fn encode_ink_json(strokes: &[InkStroke]) -> String {
    let mut arr = Vec::with_capacity(strokes.len());
    for s in strokes {
        let mut obj = Json::obj();
        obj.insert("color".to_owned(), Json::Int(s.color_rgb as i64));
        obj.insert("width".to_owned(), Json::Num(s.width as f64));
        obj.insert("alpha".to_owned(), Json::Num(s.alpha as f64));
        let pts: Vec<Json> = s
            .points
            .iter()
            .map(|&(x, y)| Json::Arr(vec![Json::Num(x as f64), Json::Num(y as f64)]))
            .collect();
        obj.insert("pts".to_owned(), Json::Arr(pts));
        arr.push(Json::Obj(obj));
    }
    let mut root = Json::obj();
    root.insert("version".to_owned(), Json::Int(1));
    root.insert("strokes".to_owned(), Json::Arr(arr));
    Json::Obj(root).to_json_string()
}

pub fn decode_ink_json(raw: &str) -> Vec<InkStroke> {
    let Ok(v) = Json::parse(raw) else {
        return Vec::new();
    };
    let Some(Json::Arr(items)) = v.get("strokes") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let color_rgb = item.get("color").and_then(|x| x.as_u64()).unwrap_or(0x5B9DFF) as u32;
        let width = item
            .get("width")
            .and_then(|x| match x {
                Json::Num(f) => Some(*f as f32),
                Json::Int(n) => Some(*n as f32),
                _ => None,
            })
            .unwrap_or(2.4);
        let alpha = item
            .get("alpha")
            .and_then(|x| match x {
                Json::Num(f) => Some(*f as f32),
                Json::Int(n) => Some(*n as f32),
                _ => None,
            })
            .unwrap_or(1.0);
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
            out.push(InkStroke {
                color_rgb,
                width,
                alpha,
                points,
            });
        }
    }
    out
}
