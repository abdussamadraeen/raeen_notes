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
    Lasso,
}

impl InkTool {
    pub fn as_u8(self) -> u8 {
        match self {
            InkTool::Pen => 0,
            InkTool::Fountain => 1,
            InkTool::Pencil => 2,
            InkTool::Brush => 3,
            InkTool::Highlighter => 4,
            InkTool::Eraser => 5,
            InkTool::Lasso => 6,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => InkTool::Fountain,
            2 => InkTool::Pencil,
            3 => InkTool::Brush,
            4 => InkTool::Highlighter,
            5 => InkTool::Eraser,
            6 => InkTool::Lasso,
            _ => InkTool::Pen,
        }
    }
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
    pub kind: u8,
    pub widths: Vec<f32>,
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

/// Converts 24-bit `0xRRGGBB` into `(hue_deg 0..360, sat 0..1, val 0..1)`.
pub fn rgb_to_hsv(rgb: u32) -> (f32, f32, f32) {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= 1e-6 {
        0.0
    } else if (max - r).abs() <= 1e-6 {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if (max - g).abs() <= 1e-6 {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max > 1e-6 { d / max } else { 0.0 };
    (h.rem_euclid(360.0), s, max)
}

/// Picks a 24-bit color inside a 2D Saturation (`fx: 0..1`) × Value (`fy: 0 top .. 1 bottom`) plane at `hue_deg`.
pub fn sv_square_pick(hue_deg: f32, fx: f32, fy: f32) -> u32 {
    hsv_to_rgb(hue_deg, fx.clamp(0.0, 1.0), (1.0 - fy.clamp(0.0, 1.0)).clamp(0.0, 1.0))
}

/// Critically-damped spring curve ported from ProCraft `motion.rs` (`seconds` to settle, `damping` in `0.2..=1.0`).
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    seconds: f32,
    damping: f32,
    omega: f32,
}

impl Spring {
    pub fn new(seconds: f32, damping: f32) -> Self {
        let seconds = if seconds.is_finite() { seconds.max(1e-3) } else { 0.25 };
        let damping = if damping.is_finite() { damping.clamp(0.2, 1.0) } else { 1.0 };
        let env = |w: f64, z: f64, t: f64| -> f64 {
            if z < 1.0 {
                let wd = w * (1.0 - z * z).sqrt();
                let c = z * w / wd;
                (1.0 + c * c).sqrt() * (-z * w * t).exp()
            } else {
                (1.0 + w * t) * (-w * t).exp()
            }
        };
        let (mut lo, mut hi) = (0.01_f64, 2000.0_f64);
        for _ in 0..48 {
            let mid = (lo + hi) * 0.5;
            if env(mid, f64::from(damping), f64::from(seconds)) > 1e-3 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Self { seconds, damping, omega: hi as f32 }
    }

    pub fn at(&self, t: f32) -> f32 {
        if !t.is_finite() || t >= self.seconds {
            return 1.0;
        }
        if t <= 0.0 {
            return 0.0;
        }
        let (t, z, w) = (f64::from(t), f64::from(self.damping), f64::from(self.omega));
        let off = if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            (-z * w * t).exp() * (-(wd * t).cos() - z * w / wd * (wd * t).sin())
        } else {
            (-1.0 - w * t) * (-w * t).exp()
        };
        (1.0 + off).clamp(0.0, 1.15) as f32
    }
}

/// Exponential streamline stabilizer (`factor` in `0..0.85`): higher filters tremor smoothly.
pub fn streamline_point(prev: (f32, f32), raw: (f32, f32), factor: f32) -> (f32, f32) {
    let k = (1.0 - factor.clamp(0.0, 0.85)).clamp(0.15, 1.0);
    (prev.0 + (raw.0 - prev.0) * k, prev.1 + (raw.1 - prev.1) * k)
}

/// Distance + turn-angle stroke optimizer ported from Lorien's `BrushStrokeOptimizer.gd`.
/// Eliminates redundant near-collinear points on fast draws while preserving sharp bends and endpoints.
pub fn optimize_stroke_with_widths(
    points: &[(f32, f32)],
    widths: &[f32],
    min_dist: f32,
    angle_deg: f32,
) -> (Vec<(f32, f32)>, Vec<f32>) {
    if points.len() < 8 {
        return (points.to_vec(), widths.to_vec());
    }
    let has_w = widths.len() == points.len();
    let mut out_pts = Vec::with_capacity(points.len());
    let mut out_w = Vec::with_capacity(if has_w { points.len() } else { 0 });
    out_pts.push(points[0]);
    if has_w {
        out_w.push(widths[0]);
    }
    let mut prev_angle = 0.0f32;
    for i in 1..points.len() - 1 {
        let p0 = points[i - 1];
        let p1 = points[i];
        let dx = p1.0 - p0.0;
        let dy = p1.1 - p0.1;
        let dist = dx.hypot(dy);
        let ang = dy.atan2(dx).to_degrees();
        let ang_diff = (ang.abs() - prev_angle.abs()).abs();
        prev_angle = ang;
        if dist > min_dist || ang_diff >= angle_deg {
            out_pts.push(p1);
            if has_w {
                out_w.push(widths[i]);
            }
        }
    }
    let last = points[points.len() - 1];
    if let Some(&tail) = out_pts.last() {
        if (tail.0 - last.0).abs() > 0.01 || (tail.1 - last.1).abs() > 0.01 {
            out_pts.push(last);
            if has_w {
                out_w.push(widths[points.len() - 1]);
            }
        }
    }
    (out_pts, out_w)
}

/// Velocity + end-taper width calculation inspired by `inklus` & `procraft-engine/stroke.rs`.
pub fn compute_velocity_widths(
    points: &[(f32, f32)],
    times_ms: &[f64],
    base_w: f32,
    tool: InkTool,
) -> Vec<f32> {
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }
    let (thinning, taper_pts) = match tool {
        InkTool::Fountain => (0.48f32, 4.0f32),
        InkTool::Brush => (0.42, 5.0),
        InkTool::Pencil => (0.28, 3.0),
        InkTool::Pen => (0.12, 2.0),
        _ => return Vec::new(),
    };
    let mut raw = Vec::with_capacity(n);
    let mut smooth_vel = 0.25f32;
    for i in 0..n {
        let mut target_w = base_w;
        if i > 0 {
            let dist = (points[i].0 - points[i - 1].0).hypot(points[i].1 - points[i - 1].1);
            let dt = if i < times_ms.len() {
                (times_ms[i] - times_ms[i - 1]).max(1.0) as f32
            } else {
                8.0
            };
            let vel = (dist / dt).clamp(0.0, 2.5);
            smooth_vel = smooth_vel * 0.65 + vel * 0.35;
            let mult = (1.14 - smooth_vel * 0.38 * thinning).clamp(1.0 - thinning * 0.85, 1.18);
            target_w = base_w * mult;
        }
        // Subtle entry & exit calligraphy taper
        let start_t = ((i + 1) as f32 / taper_pts).min(1.0);
        let end_t = if n > 4 { ((n - i) as f32 / taper_pts).min(1.0) } else { 1.0 };
        let taper = (0.42 + 0.58 * start_t.min(end_t)).clamp(0.42, 1.0);
        raw.push((target_w * taper).max(0.55));
    }
    // Single-pass smoothing so widths never step abruptly
    for i in 1..n {
        raw[i] = raw[i - 1] * 0.35 + raw[i] * 0.65;
    }
    raw
}

/// Builds a closed variable-width outline polygon `(left edge forward + tail cap + right edge backward)`
/// so variable-width Fountain/Brush/Pencil strokes render as crisp smooth filled vector ribbons.
pub fn stroke_ribbon_polygon(points: &[(f32, f32)], widths: &[f32]) -> Vec<(f32, f32)> {
    let n = points.len();
    if n < 2 || widths.len() != n {
        return Vec::new();
    }
    let mut left = Vec::with_capacity(n);
    let mut right = Vec::with_capacity(n);
    for i in 0..n {
        let p = points[i];
        let (dx, dy) = if i == 0 {
            (points[1].0 - p.0, points[1].1 - p.1)
        } else if i == n - 1 {
            (p.0 - points[n - 2].0, p.1 - points[n - 2].1)
        } else {
            (points[i + 1].0 - points[i - 1].0, points[i + 1].1 - points[i - 1].1)
        };
        let len = dx.hypot(dy).max(1e-4);
        let nx = -dy / len;
        let ny = dx / len;
        let r = (widths[i] * 0.5).max(0.35);
        left.push((p.0 + nx * r, p.1 + ny * r));
        right.push((p.0 - nx * r, p.1 - ny * r));
    }
    let mut poly = Vec::with_capacity(n * 2 + 2);
    poly.extend_from_slice(&left);
    for pt in right.into_iter().rev() {
        poly.push(pt);
    }
    poly
}

/// Deterministic Rnote-inspired graphite grain dots (`(cx, cy, rx, ry)`) scattered along textured pencil segments.
pub fn pencil_grain_dots(points: &[(f32, f32)], widths: &[f32], color_seed: u64) -> Vec<(f32, f32, f32, f32)> {
    if points.len() < 2 {
        return Vec::new();
    }
    let mut seed = color_seed ^ (points.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut next_u01 = || -> f32 {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        ((z >> 40) as f32) / ((1u64 << 24) as f32)
    };
    let mut dots = Vec::with_capacity(points.len() * 4);
    for i in 0..points.len() - 1 {
        let a = points[i];
        let b = points[i + 1];
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let seg_len = dx.hypot(dy);
        if seg_len < 0.5 {
            continue;
        }
        let w = widths.get(i).copied().unwrap_or(2.2).max(1.2);
        let nx = -dy / seg_len;
        let ny = dx / seg_len;
        let n_dots = ((seg_len * w * 0.22).round() as usize).clamp(1, 18);
        for _ in 0..n_dots {
            let t = next_u01();
            // Center-biased triangular noise so graphite concentrates toward the nib core
            let lateral = (next_u01() + next_u01() - 1.0) * w * 0.58;
            let cx = a.0 + dx * t + nx * lateral;
            let cy = a.1 + dy * t + ny * lateral;
            let rx = (w * (0.14 + 0.16 * next_u01())).clamp(0.45, 2.2);
            let ry = (rx * (0.75 + 0.5 * next_u01())).clamp(0.45, 2.2);
            dots.push((cx, cy, rx, ry));
        }
    }
    dots
}

/// Segment-splitting partial eraser ported from `inklus/eraser.dart`:
/// instead of deleting an entire stroke, removes vertices touched by segment `(ax,ay)->(bx,by)`
/// and splits remaining runs into valid fragments (`>= 2` pts) preserving brush metadata.
pub fn split_polyline_by_eraser(
    points: &[(f32, f32)],
    widths: &[f32],
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    radius: f32,
) -> Option<Vec<(Vec<(f32, f32)>, Vec<f32>)>> {
    if points.is_empty() {
        return None;
    }
    let r2 = radius * radius;
    let has_w = widths.len() == points.len();
    let mut kept_indices = Vec::with_capacity(points.len());
    for (i, &(px, py)) in points.iter().enumerate() {
        if point_to_segment_dist_sq(px, py, ax, ay, bx, by) > r2 {
            kept_indices.push(i);
        }
    }
    if kept_indices.len() == points.len() {
        return None; // untouched
    }
    let mut out = Vec::new();
    let mut run_s = 0usize;
    while run_s < kept_indices.len() {
        let mut run_e = run_s + 1;
        while run_e < kept_indices.len() && kept_indices[run_e] == kept_indices[run_e - 1] + 1 {
            run_e += 1;
        }
        if run_e - run_s >= 2 {
            let pts: Vec<(f32, f32)> = (run_s..run_e).map(|k| points[kept_indices[k]]).collect();
            let ws: Vec<f32> = if has_w {
                (run_s..run_e).map(|k| widths[kept_indices[k]]).collect()
            } else {
                Vec::new()
            };
            out.push((pts, ws));
        }
        run_s = run_e;
    }
    Some(out)
}

/// Applies split erasure to `strokes`, returning `Some(new_strokes)` if any stroke changed.
pub fn erase_stroke_split(
    strokes: &[InkStroke],
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    radius: f32,
) -> Option<Vec<InkStroke>> {
    let mut changed = false;
    let mut out = Vec::with_capacity(strokes.len());
    for s in strokes {
        let eff_r = radius + s.width * 0.45;
        if !stroke_hits_point(&s.points, ax, ay, eff_r) && !stroke_hits_point(&s.points, bx, by, eff_r) {
            // Also check swept segment if needed via full vertex check
            if let Some(frags) = split_polyline_by_eraser(&s.points, &s.widths, ax, ay, bx, by, eff_r) {
                changed = true;
                for (pts, ws) in frags {
                    out.push(InkStroke {
                        color_rgb: s.color_rgb,
                        width: s.width,
                        alpha: s.alpha,
                        points: pts,
                        kind: s.kind,
                        widths: ws,
                    });
                }
            } else {
                out.push(s.clone());
            }
        } else if let Some(frags) = split_polyline_by_eraser(&s.points, &s.widths, ax, ay, bx, by, eff_r) {
            changed = true;
            for (pts, ws) in frags {
                out.push(InkStroke {
                    color_rgb: s.color_rgb,
                    width: s.width,
                    alpha: s.alpha,
                    points: pts,
                    kind: s.kind,
                    widths: ws,
                });
            }
        } else {
            // Short 2-point line whose midpoint/segment crossed the eraser between vertices
            changed = true;
        }
    }
    changed.then_some(out)
}

fn point_in_poly(px: f32, py: f32, poly: &[(f32, f32)]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let intersect = ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / ((yj - yi).abs().max(1e-6) * (yj - yi).signum()) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Length-weighted lasso hit test ported from `inklus/lasso.dart`:
/// selects strokes with >= 50% arc-length inside the polygon (fallback > 0% if none hit >= 50%).
pub fn lasso_select_indices(strokes: &[InkStroke], polygon: &[(f32, f32)]) -> Vec<usize> {
    if polygon.len() < 3 {
        return Vec::new();
    }
    let mut scores = Vec::with_capacity(strokes.len());
    for (idx, s) in strokes.iter().enumerate() {
        if s.points.is_empty() {
            continue;
        }
        if s.points.len() == 1 {
            if point_in_poly(s.points[0].0, s.points[0].1, polygon) {
                scores.push((idx, 1.0f32));
            }
            continue;
        }
        let mut total_len = 0.0f32;
        for w in s.points.windows(2) {
            total_len += (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        }
        if total_len < 1.0 {
            if point_in_poly(s.points[0].0, s.points[0].1, polygon) {
                scores.push((idx, 1.0));
            }
            continue;
        }
        const SAMPLES: usize = 24;
        let mut inside_cnt = 0usize;
        let mut i = 1usize;
        let mut walked = 0.0f32;
        for k in 0..SAMPLES {
            let target = total_len * (k as f32 + 0.5) / SAMPLES as f32;
            let mut seg = (s.points[i].0 - s.points[i - 1].0).hypot(s.points[i].1 - s.points[i - 1].1);
            while walked + seg < target && i + 1 < s.points.len() {
                walked += seg;
                i += 1;
                seg = (s.points[i].0 - s.points[i - 1].0).hypot(s.points[i].1 - s.points[i - 1].1);
            }
            let t = if seg <= 1e-5 { 0.0 } else { ((target - walked) / seg).clamp(0.0, 1.0) };
            let sx = s.points[i - 1].0 + (s.points[i].0 - s.points[i - 1].0) * t;
            let sy = s.points[i - 1].1 + (s.points[i].1 - s.points[i - 1].1) * t;
            if point_in_poly(sx, sy, polygon) {
                inside_cnt += 1;
            }
        }
        let ratio = inside_cnt as f32 / SAMPLES as f32;
        if ratio > 0.0 {
            scores.push((idx, ratio));
        }
    }
    let strong: Vec<usize> = scores.iter().filter(|&&(_, r)| r >= 0.5).map(|&(i, _)| i).collect();
    if !strong.is_empty() {
        strong
    } else {
        scores.into_iter().map(|(i, _)| i).collect()
    }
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

    // 4. Triangle check (three distinct distant vertices whose summed edge lengths match mass)
    if det >= 0.18 && det <= 0.86 && diag >= 26.0 {
        let v0 = points[0];
        let mut far1 = v0;
        let mut d1 = 0.0f32;
        for &p in points {
            let d = (p.0 - v0.0).hypot(p.1 - v0.1);
            if d > d1 {
                d1 = d;
                far1 = p;
            }
        }
        let mut far2 = v0;
        let mut d2 = 0.0f32;
        for &p in points {
            let area2 = ((far1.0 - v0.0) * (p.1 - v0.1) - (far1.1 - v0.1) * (p.0 - v0.0)).abs();
            if area2 > d2 {
                d2 = area2;
                far2 = p;
            }
        }
        let e0 = (far1.0 - v0.0).hypot(far1.1 - v0.1);
        let e1 = (far2.0 - far1.0).hypot(far2.1 - far1.1);
        let e2 = (v0.0 - far2.0).hypot(v0.1 - far2.1);
        let tri_perim = (e0 + e1 + e2) as f64;
        if e0 > 16.0 && e1 > 16.0 && e2 > 16.0 && inertia.mass >= tri_perim * 0.78 && inertia.mass <= tri_perim * 1.28 {
            let seg_tol = (diag * 0.09).clamp(4.5, 16.0);
            let near_tri = points.iter().filter(|&&(x, y)| {
                point_to_segment_dist_sq(x, y, v0.0, v0.1, far1.0, far1.1)
                    .min(point_to_segment_dist_sq(x, y, far1.0, far1.1, far2.0, far2.1))
                    .min(point_to_segment_dist_sq(x, y, far2.0, far2.1, v0.0, v0.1))
                    .sqrt() <= seg_tol
            }).count();
            if near_tri * 10 >= points.len() * 8 {
                return Some(vec![v0, far1, far2, v0]);
            }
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
        if s.kind != 0 {
            obj.insert("kind".to_owned(), Json::Int(s.kind as i64));
        }
        let pts: Vec<Json> = s
            .points
            .iter()
            .map(|&(x, y)| Json::Arr(vec![Json::Num(x as f64), Json::Num(y as f64)]))
            .collect();
        obj.insert("pts".to_owned(), Json::Arr(pts));
        if s.widths.len() == s.points.len() && !s.widths.is_empty() {
            let ws: Vec<Json> = s.widths.iter().map(|&w| Json::Num(w as f64)).collect();
            obj.insert("w".to_owned(), Json::Arr(ws));
        }
        arr.push(Json::Obj(obj));
    }
    let mut root = Json::obj();
    root.insert("version".to_owned(), Json::Int(2));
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
        let kind = item.get("kind").and_then(|x| x.as_u64()).unwrap_or(0) as u8;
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
        let mut widths = Vec::new();
        if let Some(Json::Arr(ws)) = item.get("w") {
            for x in ws {
                let f = match x {
                    Json::Num(n) => *n as f32,
                    Json::Int(n) => *n as f32,
                    _ => width,
                };
                widths.push(f);
            }
        }
        if !points.is_empty() {
            out.push(InkStroke {
                color_rgb,
                width,
                alpha,
                points,
                kind,
                widths,
            });
        }
    }
    out
}
