use crate::json_mini::Json;

/// Platform-independent vector ink stroke model shared identically across
/// Windows Direct2D and Android Canvas (`.ink.json` format v1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InkTool {
    #[default]
    Pen,
    Fountain,
    Pencil,
    Brush,
    Highlighter,
    Eraser,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaperStyle {
    #[default]
    DotGrid,
    Ruled,
    WideRuled,
    Grid,
    Cornell,
    Todo,
    Music,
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
    0x18181B, // Jet charcoal
    0x64748B, // Cool slate gray
    0xF8FAFC, // Chalk white
    0x1E3A8A, // Deep navy
    0x2563EB, // Cobalt blue
    0x0EA5E9, // Sky blue
    0x06B6D4, // Cyan
    0x0D9488, // Teal
    0x16A34A, // Emerald
    0x84CC16, // Lime leaf
    0xFACC15, // Sun yellow
    0xF59E0B, // Amber gold
    0xF97316, // Warm orange
    0xFB7185, // Coral pink
    0xDC2626, // Crimson red
    0xEC4899, // Magenta rose
    0x7C3AED, // Violet
    0x581C87, // Deep plum
];

/// Converts HSV (`h_deg` in `[0, 360)`, `s, v` in `[0, 1]`) into 24-bit `0xRRGGBB`.
pub fn hsv_to_rgb(h_deg: f32, s: f32, v: f32) -> u32 {
    let h = h_deg.rem_euclid(360.0) / 60.0;
    let sat = s.clamp(0.0, 1.0);
    let val = v.clamp(0.0, 1.0);
    let c = val * sat;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let m = val - c;
    let (r1, g1, b1) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let r = ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    let g = ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    let b = ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | b
}

/// Samples a unified continuous grayscale + full-hue Material color spectrum bar (`frac_x, frac_y` in `0..=1`).
/// Left 12% picks pure white -> charcoal -> black; remaining 88% spans the full 360° rainbow from pastel to vivid to rich deep shade.
pub fn spectrum_bar_pick(frac_x: f32, frac_y: f32) -> u32 {
    let fx = frac_x.clamp(0.0, 1.0);
    let fy = frac_y.clamp(0.0, 1.0);
    if fx < 0.12 {
        let lum = (1.0 - fy).clamp(0.04, 1.0);
        return hsv_to_rgb(0.0, 0.0, lum);
    }
    let hue = ((fx - 0.12) / 0.88).clamp(0.0, 0.999) * 360.0;
    let (sat, val) = if fy < 0.5 {
        let t = fy * 2.0;
        (0.22 + 0.78 * t, 1.0)
    } else {
        let t = (fy - 0.5) * 2.0;
        (1.0, (1.0 - 0.65 * t).max(0.28))
    };
    hsv_to_rgb(hue, sat, val)
}

/// Catmull-Rom to cubic Bézier segments (ported from `pdfcraft/crates/annot/src/appearance.rs::smooth_segments`).
/// Returns `(c1, c2, end)` triples starting after `pts[0]`.
pub fn catmull_rom_cubics(pts: &[(f32, f32)]) -> Vec<[(f32, f32); 3]> {
    let Some(&last) = pts.last() else {
        return Vec::new();
    };
    if pts.len() < 2 {
        return Vec::new();
    }
    let at = |i: usize| pts.get(i).copied().unwrap_or(last);
    (0..pts.len() - 1)
        .map(|i| {
            let p0 = at(i.saturating_sub(1));
            let p1 = at(i);
            let p2 = at(i + 1);
            let p3 = at(i + 2);
            [
                (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0),
                (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0),
                p2,
            ]
        })
        .collect()
}

/// Squared shortest distance from point `p` to line segment `(a, b)`.
pub fn point_to_segment_dist_sq(
    px: f32,
    py: f32,
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let len2 = vx * vx + vy * vy;
    if len2 <= 1e-6 {
        return wx * wx + wy * wy;
    }
    let t = ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0);
    let proj_x = ax + t * vx;
    let proj_y = ay + t * vy;
    let dx = px - proj_x;
    let dy = py - proj_y;
    dx * dx + dy * dy
}

/// Segment-level eraser hit test (modeled after Xournal++ `EraseHandler.cpp`),
/// so fast pen strokes never jump over the eraser between sampled vertices.
pub fn stroke_hits_point(points: &[(f32, f32)], px: f32, py: f32, radius: f32) -> bool {
    let r2 = radius * radius;
    if points.is_empty() {
        return false;
    }
    if points.len() == 1 {
        let (ax, ay) = points[0];
        return (px - ax) * (px - ax) + (py - ay) * (py - ay) <= r2;
    }
    points
        .windows(2)
        .any(|w| point_to_segment_dist_sq(px, py, w[0].0, w[0].1, w[1].0, w[1].1) <= r2)
}

/// Length-weighted stroke inertia tensor (ported from Xournal++ `Inertia.cpp`).
#[derive(Clone, Copy, Debug, Default)]
pub struct StrokeInertia {
    pub mass: f64,
    sx: f64,
    sy: f64,
    sxx: f64,
    syy: f64,
    sxy: f64,
}

impl StrokeInertia {
    pub fn calc(points: &[(f32, f32)]) -> Self {
        let mut s = Self::default();
        for w in points.windows(2) {
            let x1 = w[0].0 as f64;
            let y1 = w[0].1 as f64;
            let x2 = w[1].0 as f64;
            let y2 = w[1].1 as f64;
            let dm = (x2 - x1).hypot(y2 - y1);
            s.mass += dm;
            s.sx += dm * x1;
            s.sy += dm * y1;
            s.sxx += dm * x1 * x1;
            s.syy += dm * y1 * y1;
            s.sxy += dm * x1 * y1;
        }
        s
    }

    pub fn center(&self) -> (f64, f64) {
        if self.mass <= 1e-6 {
            (0.0, 0.0)
        } else {
            (self.sx / self.mass, self.sy / self.mass)
        }
    }

    fn xx(&self) -> f64 {
        if self.mass <= 1e-6 { 0.0 } else { (self.sxx - self.sx * self.sx / self.mass) / self.mass }
    }

    fn yy(&self) -> f64 {
        if self.mass <= 1e-6 { 0.0 } else { (self.syy - self.sy * self.sy / self.mass) / self.mass }
    }

    fn xy(&self) -> f64 {
        if self.mass <= 1e-6 { 0.0 } else { (self.sxy - self.sx * self.sy / self.mass) / self.mass }
    }

    pub fn rad(&self) -> f64 {
        let sum = self.xx() + self.yy();
        if sum <= 0.0 { 0.0 } else { sum.sqrt() }
    }

    /// 0.0 = ideal line, 1.0 = ideal circle (Xournal++ `Inertia::det()`).
    pub fn det(&self) -> f64 {
        if self.mass <= 1e-6 {
            return 0.0;
        }
        let ixx = self.xx();
        let iyy = self.yy();
        let ixy = self.xy();
        let sum = ixx + iyy;
        if sum <= 1e-9 {
            return 0.0;
        }
        4.0 * (ixx * iyy - ixy * ixy) / (sum * sum)
    }
}

/// Xournal++ / Samsung Notes–style freehand shape recognition:
/// - **Straight Line** (with ±6° horizontal/vertical slant snapping)
/// - **Circle** (`Inertia::det() > 0.88` & normalized radial error `< 0.14`)
/// - **Rectangle** (closed stroke matching its axis-aligned bounding perimeter)
///
/// Returns `Some(snapped_points)` when a geometric shape is confidently detected.
pub fn recognize_and_snap_shape(points: &[(f32, f32)]) -> Option<Vec<(f32, f32)>> {
    if points.len() < 5 {
        return None;
    }
    let inertia = StrokeInertia::calc(points);
    if inertia.mass < 24.0 {
        return None;
    }

    let first = points[0];
    let last = *points.last()?;
    let end_gap = (last.0 - first.0).hypot(last.1 - first.1);

    // 1. Straight line check (Xournal++ LINE_MAX_DET + endpoint deviation check)
    let chord_len = end_gap;
    if chord_len >= 22.0 && inertia.det() < 0.032 {
        let max_dev = points
            .iter()
            .map(|&(px, py)| point_to_segment_dist_sq(px, py, first.0, first.1, last.0, last.1).sqrt())
            .fold(0.0f32, f32::max);
        if max_dev <= (chord_len * 0.08).max(4.5) && inertia.mass <= (chord_len * 1.25) as f64 {
            let mut x1 = first.0;
            let mut y1 = first.1;
            let mut x2 = last.0;
            let mut y2 = last.1;
            let dx = (x2 - x1).abs();
            let dy = (y2 - y1).abs();
            let slant_tan = (6.0f32.to_radians()).tan();
            if dy <= dx * slant_tan {
                let mid = (y1 + y2) * 0.5;
                y1 = mid;
                y2 = mid;
            } else if dx <= dy * slant_tan {
                let mid = (x1 + x2) * 0.5;
                x1 = mid;
                x2 = mid;
            }
            return Some(vec![(x1, y1), (x2, y2)]);
        }
    }

    // Closed-shape checks require start and end to meet roughly
    let (mut minx, mut miny, mut maxx, mut maxy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(x, y) in points {
        minx = minx.min(x);
        miny = miny.min(y);
        maxx = maxx.max(x);
        maxy = maxy.max(y);
    }
    let bw = maxx - minx;
    let bh = maxy - miny;
    let diag = bw.hypot(bh);
    if diag < 26.0 || end_gap > (diag * 0.30).max(18.0) {
        return None;
    }

    // 2. Axis-aligned rectangle check FIRST (a square/rect also has high Inertia::det(),
    // whereas a circle only kisses the 4 midpoints of its bounding box!).
    if bw >= 18.0 && bh >= 18.0 {
        let perim = 2.0 * (bw + bh) as f64;
        if inertia.mass >= perim * 0.72 && inertia.mass <= perim * 1.32 {
            let edge_tol = (bw.min(bh) * 0.12).clamp(4.0, 18.0);
            let corner_tol = (bw.min(bh) * 0.14).clamp(5.0, 22.0);
            let corners = [(minx, miny), (maxx, miny), (maxx, maxy), (minx, maxy)];
            let all_4_corners = corners.iter().all(|&(cx, cy)| {
                points
                    .iter()
                    .any(|&(x, y)| (x - cx).hypot(y - cy) <= corner_tol)
            });
            let near_edge_count = points
                .iter()
                .filter(|&&(x, y)| {
                    let d = (x - minx)
                        .abs()
                        .min((maxx - x).abs())
                        .min((y - miny).abs())
                        .min((maxy - y).abs());
                    d <= edge_tol
                })
                .count();
            if all_4_corners && near_edge_count * 10 >= points.len() * 8 {
                return Some(vec![
                    (minx, miny),
                    (maxx, miny),
                    (maxx, maxy),
                    (minx, maxy),
                    (minx, miny),
                ]);
            }
        }
    }

    // 3. Circle check (ported directly from Xournal++ `CircleRecognizer.cpp`)
    let det = inertia.det();
    let r0 = inertia.rad();
    if det > 0.88 && r0 >= 10.0 {
        let (cx, cy) = inertia.center();
        let divisor = inertia.mass * r0;
        let err_sum: f64 = points
            .windows(2)
            .map(|w| {
                let dm = ((w[1].0 - w[0].0) as f64).hypot((w[1].1 - w[0].1) as f64);
                let dr = ((w[0].0 as f64 - cx).hypot(w[0].1 as f64 - cy) - r0).abs();
                dm * dr
            })
            .sum();
        let score = err_sum / divisor;
        if score < 0.14 {
            let npts = 48usize;
            let mut circle = Vec::with_capacity(npts + 1);
            for i in 0..=npts {
                let ang = std::f64::consts::TAU * (i as f64) / (npts as f64);
                circle.push((
                    (cx + r0 * ang.cos()) as f32,
                    (cy + r0 * ang.sin()) as f32,
                ));
            }
            return Some(circle);
        }
    }

    None
}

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
