use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1Factory, ID2D1GeometrySink, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE,
    D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_ROUNDED_RECT,
};

use crate::screen_painter::pt;

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IconKind {
    Sidebar,
    VerticalTabs,
    GridView,
    Notes,
    Folder,
    FolderPlus,
    Tasks,
    Lock,
    Unlock,
    Trash,
    Restore,
    Plus,
    Ghost,
    Search,
    Pin,
    PinFilled,
    Close,
    Check,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    Bold,
    Italic,
    Underline,
    Strikethrough,
    TextColor,
    ClearFormat,
    Indent,
    Outdent,
    Sparkle,
    Calendar,
    Bullet,
    Heading,
    Code,
    Quote,
    Divider,
    Image,
    Sketch,
    Mic,
    Share,
    Sun,
    Moon,
    Palette,
    Eraser,
    Undo,
    Play,
    Stop,
    Info,
    Warn,
    Copy,
    SaveAs,
    Minimize,
    Maximize,
    RestoreWin,
    Link,
    Tag,
    MoveFolder,
    FileText,
    Edit,
    Table,
    NumberedList,
    FilePdf,
    AlignLeft,
    AlignCenter,
    AlignRight,
    AlignJustify,
    Crop,
    MoreDots,
    ExternalLink,
    Split,
    Zap,
    FountainPen,
    Pencil,
    PaintBrush,
    Highlighter,
    Hand,
    Square,
    Redo,
    Lasso,
    TextBox,
    RotateRight,
    PageThumbs,
}

#[inline]
fn alpha_mul(c: D2D1_COLOR_F, factor: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: (c.a * factor).clamp(0.0, 1.0),
    }
}

/// Tiny zero-allocation Direct2D path builder operating in the 16x16 icon grid.
struct IconPath<'a> {
    sink: &'a ID2D1GeometrySink,
    cx: f32,
    cy: f32,
    s: f32,
}

#[allow(unsafe_op_in_unsafe_fn)]
impl<'a> IconPath<'a> {
    #[inline]
    fn p(&self, x: f32, y: f32) -> windows_numerics::Vector2 {
        pt(self.cx + (x - 8.0) * self.s, self.cy + (y - 8.0) * self.s)
    }

    #[inline]
    unsafe fn begin(&self, x: f32, y: f32, filled: bool) {
        self.sink.BeginFigure(
            self.p(x, y),
            if filled {
                D2D1_FIGURE_BEGIN_FILLED
            } else {
                D2D1_FIGURE_BEGIN_HOLLOW
            },
        );
    }

    #[inline]
    unsafe fn line(&self, x: f32, y: f32) {
        self.sink.AddLine(self.p(x, y));
    }

    #[inline]
    unsafe fn cubic(&self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, ex: f32, ey: f32) {
        self.sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: self.p(c1x, c1y),
            point2: self.p(c2x, c2y),
            point3: self.p(ex, ey),
        });
    }

    #[inline]
    unsafe fn quad(&self, cpx: f32, cpy: f32, ex: f32, ey: f32) {
        self.sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
            point1: self.p(cpx, cpy),
            point2: self.p(ex, ey),
        });
    }

    #[inline]
    unsafe fn end(&self, closed: bool) {
        self.sink.EndFigure(if closed {
            D2D1_FIGURE_END_CLOSED
        } else {
            D2D1_FIGURE_END_OPEN
        });
    }
}

#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn build_and_paint(
    factory: Option<&ID2D1Factory>,
    dc: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    rs: Option<&ID2D1StrokeStyle>,
    cx: f32,
    cy: f32,
    s: f32,
    color: D2D1_COLOR_F,
    fill_alpha: f32,
    stroke_w: f32,
    build: impl FnOnce(&IconPath<'_>),
) {
    let Some(f) = factory else { return };
    let Ok(geom) = f.CreatePathGeometry() else { return };
    let Ok(sink) = geom.Open() else { return };
    let ip = IconPath { sink: &sink, cx, cy, s };
    build(&ip);
    if sink.Close().is_err() {
        return;
    }
    if fill_alpha > 0.001 {
        brush.SetColor(&alpha_mul(color, fill_alpha));
        dc.FillGeometry(&geom, brush, None);
    }
    if stroke_w > 0.001 {
        brush.SetColor(&color);
        dc.DrawGeometry(&geom, brush, stroke_w, rs);
    }
}

/// Bespoke anti-aliased Direct2D vector icons with smooth cubic Bezier curves
/// and subtle duotone interior washes snapped to a 16x16 coordinate box.
#[allow(unsafe_op_in_unsafe_fn)]
pub(crate) unsafe fn draw_icon(
    dc: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    round_stroke: Option<&ID2D1StrokeStyle>,
    kind: IconKind,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    stroke_w: f32,
) {
    let s = size / 16.0;
    let sw = stroke_w.max(0.85);
    let wash = if size >= 11.5 { 0.16 } else { 0.0 };
    let factory = dc.GetFactory().ok();
    let fref = factory.as_ref();

    let p = |x: f32, y: f32| pt(cx + (x - 8.0) * s, cy + (y - 8.0) * s);
    let rrect = |x: f32, y: f32, w: f32, h: f32, rad: f32| D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx + (x - 8.0) * s,
            top: cy + (y - 8.0) * s,
            right: cx + (x + w - 8.0) * s,
            bottom: cy + (y + h - 8.0) * s,
        },
        radiusX: rad * s,
        radiusY: rad * s,
    };
    let line = |x1: f32, y1: f32, x2: f32, y2: f32| {
        brush.SetColor(&color);
        dc.DrawLine(p(x1, y1), p(x2, y2), brush, sw, round_stroke);
    };
    let circ = |x: f32, y: f32, r: f32| D2D1_ELLIPSE {
        point: p(x, y),
        radiusX: r * s,
        radiusY: r * s,
    };

    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

    match kind {
        IconKind::Sidebar => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash));
                dc.FillRoundedRectangle(&rrect(2.0, 2.5, 4.2, 11.0, 1.8), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(1.9, 2.4, 12.2, 11.2, 2.6), brush, sw, round_stroke);
            line(6.1, 2.8, 6.1, 13.2);
            line(3.6, 5.8, 4.5, 5.8);
            line(3.6, 8.2, 4.5, 8.2);
            line(3.6, 10.6, 4.2, 10.6);
        }
        IconKind::VerticalTabs => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash * 1.25));
                dc.FillRoundedRectangle(&rrect(1.8, 2.2, 12.4, 3.0, 1.4), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(1.8, 2.2, 12.4, 3.0, 1.4), brush, sw, round_stroke);
            dc.DrawRoundedRectangle(&rrect(1.8, 6.6, 9.2, 2.8, 1.3), brush, sw, round_stroke);
            dc.DrawRoundedRectangle(&rrect(1.8, 10.8, 11.0, 2.8, 1.3), brush, sw, round_stroke);
        }
        IconKind::GridView => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash));
                dc.FillRoundedRectangle(&rrect(2.2, 2.2, 4.9, 4.9, 1.5), brush);
                dc.FillRoundedRectangle(&rrect(8.9, 8.9, 4.9, 4.9, 1.5), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(2.2, 2.2, 4.9, 4.9, 1.5), brush, sw, round_stroke);
            dc.DrawRoundedRectangle(&rrect(8.9, 2.2, 4.9, 4.9, 1.5), brush, sw, round_stroke);
            dc.DrawRoundedRectangle(&rrect(2.2, 8.9, 4.9, 4.9, 1.5), brush, sw, round_stroke);
            dc.DrawRoundedRectangle(&rrect(8.9, 8.9, 4.9, 4.9, 1.5), brush, sw, round_stroke);
        }
        IconKind::Notes | IconKind::FileText => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 0.85, sw, |b| {
                b.begin(4.8, 1.9, true);
                b.line(9.4, 1.9);
                b.cubic(9.9, 1.9, 10.3, 2.1, 10.6, 2.4);
                b.line(12.6, 4.4);
                b.cubic(12.9, 4.7, 13.1, 5.1, 13.1, 5.6);
                b.line(13.1, 12.3);
                b.cubic(13.1, 13.3, 12.3, 14.1, 11.3, 14.1);
                b.line(4.8, 14.1);
                b.cubic(3.8, 14.1, 2.9, 13.3, 2.9, 12.3);
                b.line(2.9, 3.7);
                b.cubic(2.9, 2.7, 3.8, 1.9, 4.8, 1.9);
                b.end(true);
            });
            // Subtle folded corner dog-ear
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 0.85, |b| {
                b.begin(9.6, 2.1, false);
                b.line(9.6, 4.6);
                b.cubic(9.6, 5.1, 10.0, 5.4, 10.5, 5.4);
                b.line(12.9, 5.4);
                b.end(false);
            });
            line(5.3, 7.6, 10.6, 7.6);
            line(5.3, 10.0, 10.6, 10.0);
            line(5.3, 12.2, 8.2, 12.2);
        }
        IconKind::Folder | IconKind::MoveFolder => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash, sw, |b| {
                b.begin(3.6, 3.4, true);
                b.line(5.7, 3.4);
                b.cubic(6.4, 3.4, 6.8, 3.8, 7.2, 4.5);
                b.cubic(7.6, 5.2, 8.0, 5.4, 8.7, 5.4);
                b.line(12.4, 5.4);
                b.cubic(13.4, 5.4, 14.2, 6.2, 14.2, 7.2);
                b.line(14.2, 11.4);
                b.cubic(14.2, 12.4, 13.4, 13.2, 12.4, 13.2);
                b.line(3.6, 13.2);
                b.cubic(2.6, 13.2, 1.8, 12.4, 1.8, 11.4);
                b.line(1.8, 5.2);
                b.cubic(1.8, 4.2, 2.6, 3.4, 3.6, 3.4);
                b.end(true);
            });
        }
        IconKind::FolderPlus => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash, sw, |b| {
                b.begin(3.6, 3.4, true);
                b.line(5.7, 3.4);
                b.cubic(6.4, 3.4, 6.8, 3.8, 7.2, 4.5);
                b.cubic(7.6, 5.2, 8.0, 5.4, 8.7, 5.4);
                b.line(12.4, 5.4);
                b.cubic(13.4, 5.4, 14.2, 6.2, 14.2, 7.2);
                b.line(14.2, 11.4);
                b.cubic(14.2, 12.4, 13.4, 13.2, 12.4, 13.2);
                b.line(3.6, 13.2);
                b.cubic(2.6, 13.2, 1.8, 12.4, 1.8, 11.4);
                b.line(1.8, 5.2);
                b.cubic(1.8, 4.2, 2.6, 3.4, 3.6, 3.4);
                b.end(true);
            });
            line(8.0, 7.4, 8.0, 11.1);
            line(6.2, 9.25, 9.8, 9.25);
        }
        IconKind::Tasks => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash));
                dc.FillRoundedRectangle(&rrect(2.3, 2.3, 11.4, 11.4, 3.0), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(2.3, 2.3, 11.4, 11.4, 3.0), brush, sw, round_stroke);
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.05, |b| {
                b.begin(5.0, 8.3, false);
                b.quad(6.4, 9.6, 7.1, 10.4);
                b.quad(8.7, 8.0, 11.2, 5.5);
                b.end(false);
            });
        }
        IconKind::Lock => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash));
                dc.FillRoundedRectangle(&rrect(2.9, 7.0, 10.2, 7.1, 2.4), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(2.9, 7.0, 10.2, 7.1, 2.4), brush, sw, round_stroke);
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw, |b| {
                b.begin(5.1, 7.0, false);
                b.line(5.1, 5.0);
                b.cubic(5.1, 3.2, 6.4, 2.0, 8.0, 2.0);
                b.cubic(9.6, 2.0, 10.9, 3.2, 10.9, 5.0);
                b.line(10.9, 7.0);
                b.end(false);
            });
            brush.SetColor(&color);
            dc.FillEllipse(&circ(8.0, 10.0, 1.0), brush);
            line(8.0, 10.5, 8.0, 12.1);
        }
        IconKind::Unlock => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash));
                dc.FillRoundedRectangle(&rrect(2.9, 7.0, 10.2, 7.1, 2.4), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(2.9, 7.0, 10.2, 7.1, 2.4), brush, sw, round_stroke);
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw, |b| {
                b.begin(5.1, 7.0, false);
                b.line(5.1, 4.9);
                b.cubic(5.1, 3.1, 6.4, 1.9, 8.0, 1.9);
                b.cubic(9.3, 1.9, 10.4, 2.6, 10.8, 3.8);
                b.end(false);
            });
            brush.SetColor(&color);
            dc.FillEllipse(&circ(8.0, 10.2, 1.0), brush);
            line(8.0, 10.6, 8.0, 12.1);
        }
        IconKind::Trash => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash, sw, |b| {
                b.begin(4.1, 4.6, true);
                b.line(4.7, 12.1);
                b.cubic(4.8, 13.1, 5.6, 13.8, 6.6, 13.8);
                b.line(9.4, 13.8);
                b.cubic(10.4, 13.8, 11.2, 13.1, 11.3, 12.1);
                b.line(11.9, 4.6);
                b.end(true);
            });
            line(2.6, 4.6, 13.4, 4.6);
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw, |b| {
                b.begin(5.9, 4.6, false);
                b.line(6.2, 3.2);
                b.cubic(6.4, 2.5, 6.9, 2.1, 7.6, 2.1);
                b.line(8.4, 2.1);
                b.cubic(9.1, 2.1, 9.6, 2.5, 9.8, 3.2);
                b.line(10.1, 4.6);
                b.end(false);
            });
            line(6.8, 7.3, 6.9, 11.1);
            line(9.2, 7.3, 9.1, 11.1);
        }
        IconKind::Restore => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw, |b| {
                b.begin(4.2, 5.2, false);
                b.cubic(5.2, 3.3, 7.5, 2.5, 9.7, 3.2);
                b.cubic(12.2, 4.0, 13.5, 6.8, 12.7, 9.4);
                b.cubic(11.9, 12.0, 9.2, 13.4, 6.5, 12.7);
                b.cubic(4.6, 12.2, 3.2, 10.6, 2.9, 8.6);
                b.end(false);
            });
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw, |b| {
                b.begin(3.6, 2.7, false);
                b.line(3.8, 5.6);
                b.line(6.6, 5.4);
                b.end(false);
            });
        }
        IconKind::Plus => {
            line(8.0, 3.0, 8.0, 13.0);
            line(3.0, 8.0, 13.0, 8.0);
        }
        IconKind::Ghost => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 1.1, sw, |b| {
                b.begin(3.1, 8.0, true);
                b.cubic(3.1, 4.4, 5.3, 2.1, 8.0, 2.1);
                b.cubic(10.7, 2.1, 12.9, 4.4, 12.9, 8.0);
                b.line(12.9, 12.9);
                b.quad(11.7, 13.8, 10.7, 12.5);
                b.quad(9.6, 11.4, 8.6, 12.7);
                b.quad(8.0, 13.5, 7.4, 12.7);
                b.quad(6.4, 11.4, 5.3, 12.5);
                b.quad(4.3, 13.8, 3.1, 12.9);
                b.end(true);
            });
            brush.SetColor(&color);
            dc.FillEllipse(&circ(6.3, 7.3, 0.9), brush);
            dc.FillEllipse(&circ(9.7, 7.3, 0.9), brush);
        }
        IconKind::Search => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash));
                dc.FillEllipse(&circ(7.1, 7.1, 4.4), brush);
            }
            brush.SetColor(&color);
            dc.DrawEllipse(&circ(7.1, 7.1, 4.4), brush, sw, round_stroke);
            line(10.4, 10.4, 13.6, 13.6);
        }
        IconKind::Pin => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 0.8, sw, |b| {
                b.begin(9.6, 2.4, true);
                b.line(13.6, 6.4);
                b.quad(12.2, 6.5, 11.4, 7.2);
                b.line(9.6, 9.2);
                b.quad(9.9, 10.4, 9.1, 11.5);
                b.line(4.5, 6.9);
                b.quad(5.6, 6.1, 6.8, 6.4);
                b.line(8.8, 4.6);
                b.quad(9.5, 3.8, 9.6, 2.4);
                b.end(true);
            });
            line(6.7, 9.3, 2.7, 13.3);
        }
        IconKind::PinFilled => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.95, sw * 0.6, |b| {
                b.begin(9.6, 2.4, true);
                b.line(13.6, 6.4);
                b.quad(12.2, 6.5, 11.4, 7.2);
                b.line(9.6, 9.2);
                b.quad(9.9, 10.4, 9.1, 11.5);
                b.line(4.5, 6.9);
                b.quad(5.6, 6.1, 6.8, 6.4);
                b.line(8.8, 4.6);
                b.quad(9.5, 3.8, 9.6, 2.4);
                b.end(true);
            });
            line(6.7, 9.3, 2.7, 13.3);
        }
        IconKind::Close => {
            line(4.0, 4.0, 12.0, 12.0);
            line(12.0, 4.0, 4.0, 12.0);
        }
        IconKind::Check => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.15, |b| {
                b.begin(2.9, 8.4, false);
                b.quad(5.1, 10.5, 6.4, 12.0);
                b.quad(9.2, 8.0, 13.1, 4.2);
                b.end(false);
            });
        }
        IconKind::ChevronLeft => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.05, |b| {
                b.begin(10.0, 3.2, false);
                b.line(5.4, 8.0);
                b.line(10.0, 12.8);
                b.end(false);
            });
        }
        IconKind::ChevronRight => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.05, |b| {
                b.begin(6.0, 3.2, false);
                b.line(10.6, 8.0);
                b.line(6.0, 12.8);
                b.end(false);
            });
        }
        IconKind::ChevronDown => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.05, |b| {
                b.begin(3.6, 5.8, false);
                b.line(8.0, 10.4);
                b.line(12.4, 5.8);
                b.end(false);
            });
        }
        IconKind::Bold => {
            // True calligraphic double-bowl B via smooth cubic Beziers!
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.38, |b| {
                b.begin(4.3, 2.8, false);
                b.line(4.3, 13.2);
                b.end(false);
                b.begin(4.3, 2.8, false);
                b.line(8.3, 2.8);
                b.cubic(10.4, 2.8, 11.4, 3.9, 11.4, 5.3);
                b.cubic(11.4, 6.8, 10.3, 7.8, 8.3, 7.8);
                b.line(4.3, 7.8);
                b.end(false);
                b.begin(4.3, 7.8, false);
                b.line(8.8, 7.8);
                b.cubic(11.1, 7.8, 12.2, 8.9, 12.2, 10.5);
                b.cubic(12.2, 12.1, 11.0, 13.2, 8.8, 13.2);
                b.line(4.3, 13.2);
                b.end(false);
            });
        }
        IconKind::Italic => {
            line(6.7, 3.1, 11.5, 3.1);
            line(4.5, 12.9, 9.3, 12.9);
            line(9.1, 3.1, 6.9, 12.9);
        }
        IconKind::Underline => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.12, |b| {
                b.begin(4.4, 2.7, false);
                b.line(4.4, 7.3);
                b.cubic(4.4, 9.8, 6.0, 11.1, 8.0, 11.1);
                b.cubic(10.0, 11.1, 11.6, 9.8, 11.6, 7.3);
                b.line(11.6, 2.7);
                b.end(false);
            });
            line(3.2, 13.4, 12.8, 13.4);
        }
        IconKind::Strikethrough => {
            // Silky flowing S curve crossed by bold strike bar!
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.05, |b| {
                b.begin(11.0, 4.4, false);
                b.cubic(10.6, 2.8, 8.6, 2.3, 6.7, 2.8);
                b.cubic(4.8, 3.3, 4.5, 5.2, 5.8, 6.4);
                b.end(false);
                b.begin(10.4, 9.4, false);
                b.cubic(11.8, 10.6, 11.3, 12.8, 9.0, 13.2);
                b.cubic(7.0, 13.5, 5.1, 12.8, 4.7, 11.2);
                b.end(false);
            });
            line(2.3, 8.0, 13.7, 8.0);
        }
        IconKind::TextColor => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.15, |b| {
                b.begin(4.1, 11.4, false);
                b.line(7.8, 2.5);
                b.quad(8.0, 2.1, 8.2, 2.5);
                b.line(11.9, 11.4);
                b.end(false);
            });
            line(5.4, 8.3, 10.6, 8.3);
        }
        IconKind::ClearFormat => {
            line(3.8, 3.2, 12.0, 3.2);
            line(8.2, 3.2, 6.0, 12.8);
            line(3.8, 12.8, 8.2, 12.8);
            line(10.6, 8.9, 13.6, 11.9);
            line(13.6, 8.9, 10.6, 11.9);
        }
        IconKind::Bullet => {
            brush.SetColor(&color);
            dc.FillEllipse(&circ(3.6, 4.4, 1.15), brush);
            dc.FillEllipse(&circ(3.6, 8.0, 1.15), brush);
            dc.FillEllipse(&circ(3.6, 11.6, 1.15), brush);
            line(6.8, 4.4, 13.2, 4.4);
            line(6.8, 8.0, 13.2, 8.0);
            line(6.8, 11.6, 11.4, 11.6);
        }
        IconKind::Heading => {
            line(3.7, 3.0, 3.7, 13.0);
            line(12.3, 3.0, 12.3, 13.0);
            line(3.7, 8.0, 12.3, 8.0);
        }
        IconKind::Code => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.05, |b| {
                b.begin(5.3, 4.6, false);
                b.line(2.2, 8.0);
                b.line(5.3, 11.4);
                b.end(false);
                b.begin(10.7, 4.6, false);
                b.line(13.8, 8.0);
                b.line(10.7, 11.4);
                b.end(false);
            });
            line(9.1, 3.6, 6.9, 12.4);
        }
        IconKind::Quote => {
            // Artistic twin comma quotation marks!
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.88, 0.0, |b| {
                b.begin(5.2, 6.2, true);
                b.cubic(3.6, 6.2, 2.7, 7.3, 2.7, 8.8);
                b.cubic(2.7, 10.6, 3.9, 11.6, 5.4, 11.5);
                b.cubic(6.8, 11.4, 7.6, 10.3, 7.5, 8.8);
                b.cubic(7.4, 6.6, 6.5, 4.7, 4.4, 3.6);
                b.cubic(4.8, 4.9, 5.1, 5.6, 5.2, 6.2);
                b.end(true);
                b.begin(11.1, 6.2, true);
                b.cubic(9.5, 6.2, 8.6, 7.3, 8.6, 8.8);
                b.cubic(8.6, 10.6, 9.8, 11.6, 11.3, 11.5);
                b.cubic(12.7, 11.4, 13.5, 10.3, 13.4, 8.8);
                b.cubic(13.3, 6.6, 12.4, 4.7, 10.3, 3.6);
                b.cubic(10.7, 4.9, 11.0, 5.6, 11.1, 6.2);
                b.end(true);
            });
        }
        IconKind::Divider => {
            line(2.0, 8.0, 5.8, 8.0);
            line(10.2, 8.0, 14.0, 8.0);
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.85, 0.0, |b| {
                b.begin(8.0, 6.4, true);
                b.line(9.6, 8.0);
                b.line(8.0, 9.6);
                b.line(6.4, 8.0);
                b.end(true);
            });
        }
        IconKind::Image => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash * 0.7));
                dc.FillRoundedRectangle(&rrect(2.0, 2.8, 12.0, 10.4, 2.4), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(2.0, 2.8, 12.0, 10.4, 2.4), brush, sw, round_stroke);
            dc.FillEllipse(&circ(5.5, 6.2, 1.15), brush);
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 1.1, sw, |b| {
                b.begin(2.8, 12.3, true);
                b.cubic(4.6, 9.6, 5.8, 8.3, 6.9, 8.4);
                b.cubic(8.0, 8.5, 8.9, 9.8, 10.1, 9.4);
                b.cubic(11.1, 9.0, 11.9, 7.6, 13.4, 10.8);
                b.line(13.4, 12.4);
                b.end(true);
            });
        }
        IconKind::Sketch | IconKind::Edit => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash, sw, |b| {
                b.begin(3.6, 11.8, true);
                b.line(4.5, 8.7);
                b.line(10.5, 2.7);
                b.cubic(11.2, 2.0, 12.2, 2.0, 12.9, 2.7);
                b.line(13.3, 3.1);
                b.cubic(14.0, 3.8, 14.0, 4.8, 13.3, 5.5);
                b.line(7.3, 11.5);
                b.end(true);
            });
            line(9.5, 3.8, 12.2, 6.5);
            // Sweeping calligraphic signature flourish
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw, |b| {
                b.begin(2.5, 13.6, false);
                b.cubic(5.5, 12.6, 8.8, 14.4, 13.5, 13.1);
                b.end(false);
            });
        }
        IconKind::Mic => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash * 1.1));
                dc.FillRoundedRectangle(&rrect(5.5, 1.9, 5.0, 7.8, 2.5), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(5.5, 1.9, 5.0, 7.8, 2.5), brush, sw, round_stroke);
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw, |b| {
                b.begin(3.5, 7.4, false);
                b.cubic(3.5, 10.3, 5.4, 11.9, 8.0, 11.9);
                b.cubic(10.6, 11.9, 12.5, 10.3, 12.5, 7.4);
                b.end(false);
            });
            line(8.0, 11.9, 8.0, 13.9);
            line(5.4, 13.9, 10.6, 13.9);
        }
        IconKind::Share => {
            line(8.0, 9.8, 8.0, 2.4);
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.05, |b| {
                b.begin(4.9, 5.4, false);
                b.line(8.0, 2.3);
                b.line(11.1, 5.4);
                b.end(false);
                b.begin(2.8, 8.8, false);
                b.line(2.8, 11.7);
                b.cubic(2.8, 12.8, 3.6, 13.6, 4.7, 13.6);
                b.line(11.3, 13.6);
                b.cubic(12.4, 13.6, 13.2, 12.8, 13.2, 11.7);
                b.line(13.2, 8.8);
                b.end(false);
            });
        }
        IconKind::Sun => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash * 1.3));
                dc.FillEllipse(&circ(8.0, 8.0, 3.2), brush);
            }
            brush.SetColor(&color);
            dc.DrawEllipse(&circ(8.0, 8.0, 3.2), brush, sw, round_stroke);
            for (x1, y1, x2, y2) in [
                (8.0, 1.6, 8.0, 3.0),
                (8.0, 13.0, 8.0, 14.4),
                (1.6, 8.0, 3.0, 8.0),
                (13.0, 8.0, 14.4, 8.0),
                (3.5, 3.5, 4.5, 4.5),
                (11.5, 11.5, 12.5, 12.5),
                (12.5, 3.5, 11.5, 4.5),
                (4.5, 11.5, 3.5, 12.5),
            ] {
                line(x1, y1, x2, y2);
            }
        }
        IconKind::Moon => {
            // True sculpted crescent moon!
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 1.35, sw, |b| {
                b.begin(11.7, 9.7, true);
                b.cubic(10.6, 12.3, 7.6, 13.7, 4.9, 12.5);
                b.cubic(2.3, 11.4, 1.4, 8.3, 2.7, 5.7);
                b.cubic(3.6, 3.8, 5.5, 2.6, 7.6, 2.6);
                b.cubic(6.4, 4.5, 6.4, 7.2, 8.1, 8.8);
                b.cubic(9.2, 9.8, 10.5, 10.0, 11.7, 9.7);
                b.end(true);
            });
            // Subtle twinkling star accent
            brush.SetColor(&alpha_mul(color, 0.85));
            dc.FillEllipse(&circ(11.8, 4.6, 0.75), brush);
        }
        IconKind::Palette => {
            // Organic artist kidney palette!
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash, sw, |b| {
                b.begin(8.2, 2.2, true);
                b.cubic(11.8, 2.2, 14.1, 4.6, 14.1, 7.4);
                b.cubic(14.1, 9.1, 13.1, 10.0, 11.4, 10.0);
                b.cubic(10.2, 10.0, 9.8, 10.6, 9.9, 11.6);
                b.cubic(10.1, 13.0, 9.0, 13.9, 7.6, 13.8);
                b.cubic(4.1, 13.5, 1.9, 10.9, 1.9, 7.9);
                b.cubic(1.9, 4.6, 4.7, 2.2, 8.2, 2.2);
                b.end(true);
            });
            brush.SetColor(&color);
            dc.FillEllipse(&circ(5.1, 7.4, 0.9), brush);
            dc.FillEllipse(&circ(6.8, 4.8, 0.9), brush);
            dc.FillEllipse(&circ(10.2, 5.1, 0.9), brush);
            dc.FillEllipse(&circ(11.5, 7.5, 0.85), brush);
        }
        IconKind::Eraser => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash, sw, |b| {
                b.begin(3.6, 10.1, true);
                b.line(8.9, 4.3);
                b.cubic(9.6, 3.5, 10.8, 3.5, 11.5, 4.2);
                b.line(13.2, 5.8);
                b.cubic(13.9, 6.5, 13.9, 7.6, 13.2, 8.4);
                b.line(8.6, 13.0);
                b.line(5.2, 13.0);
                b.line(3.5, 11.4);
                b.cubic(3.0, 11.0, 3.1, 10.6, 3.6, 10.1);
                b.end(true);
            });
            line(6.3, 7.4, 10.2, 11.1);
            line(3.2, 13.2, 13.6, 13.2);
        }
        IconKind::Undo => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.08, |b| {
                b.begin(3.4, 6.2, false);
                b.line(9.3, 6.2);
                b.cubic(11.9, 6.2, 13.3, 7.7, 13.3, 9.7);
                b.cubic(13.3, 11.8, 11.9, 13.1, 9.5, 13.1);
                b.line(6.8, 13.1);
                b.end(false);
                b.begin(6.3, 3.2, false);
                b.line(3.1, 6.2);
                b.line(6.3, 9.2);
                b.end(false);
            });
        }
        IconKind::Redo => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.08, |b| {
                b.begin(12.6, 6.2, false);
                b.line(6.7, 6.2);
                b.cubic(4.1, 6.2, 2.7, 7.7, 2.7, 9.7);
                b.cubic(2.7, 11.8, 4.1, 13.1, 6.5, 13.1);
                b.line(9.2, 13.1);
                b.end(false);
                b.begin(9.7, 3.2, false);
                b.line(12.9, 6.2);
                b.line(9.7, 9.2);
                b.end(false);
            });
        }
        IconKind::Play => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 1.35, sw, |b| {
                b.begin(4.8, 3.8, true);
                b.cubic(4.8, 2.8, 5.8, 2.2, 6.7, 2.8);
                b.line(12.6, 6.8);
                b.cubic(13.4, 7.3, 13.4, 8.7, 12.6, 9.2);
                b.line(6.7, 13.2);
                b.cubic(5.8, 13.8, 4.8, 13.2, 4.8, 12.2);
                b.end(true);
            });
        }
        IconKind::Stop => {
            brush.SetColor(&color);
            dc.FillRoundedRectangle(&rrect(3.6, 3.6, 8.8, 8.8, 2.0), brush);
        }
        IconKind::Info => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash));
                dc.FillEllipse(&circ(8.0, 8.0, 5.5), brush);
            }
            brush.SetColor(&color);
            dc.DrawEllipse(&circ(8.0, 8.0, 5.5), brush, sw, round_stroke);
            line(8.0, 7.2, 8.0, 11.2);
            dc.FillEllipse(&circ(8.0, 5.0, 0.85), brush);
        }
        IconKind::Warn => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash, sw, |b| {
                b.begin(6.9, 3.1, true);
                b.cubic(7.4, 2.2, 8.6, 2.2, 9.1, 3.1);
                b.line(13.5, 11.4);
                b.cubic(14.0, 12.3, 13.3, 13.3, 12.3, 13.3);
                b.line(3.7, 13.3);
                b.cubic(2.7, 13.3, 2.0, 12.3, 2.5, 11.4);
                b.end(true);
            });
            line(8.0, 6.2, 8.0, 9.4);
            brush.SetColor(&color);
            dc.FillEllipse(&circ(8.0, 11.2, 0.8), brush);
        }
        IconKind::Copy => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw, |b| {
                b.begin(3.2, 10.7, false);
                b.line(3.2, 4.1);
                b.cubic(3.2, 3.0, 4.0, 2.2, 5.1, 2.2);
                b.line(10.0, 2.2);
                b.end(false);
            });
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash));
                dc.FillRoundedRectangle(&rrect(5.4, 4.8, 7.8, 9.0, 2.0), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(5.4, 4.8, 7.8, 9.0, 2.0), brush, sw, round_stroke);
        }
        IconKind::SaveAs => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 0.85, sw, |b| {
                b.begin(4.1, 2.3, true);
                b.line(10.4, 2.3);
                b.line(13.7, 5.6);
                b.line(13.7, 11.9);
                b.cubic(13.7, 12.9, 12.9, 13.7, 11.9, 13.7);
                b.line(4.1, 13.7);
                b.cubic(3.1, 13.7, 2.3, 12.9, 2.3, 11.9);
                b.line(2.3, 4.1);
                b.cubic(2.3, 3.1, 3.1, 2.3, 4.1, 2.3);
                b.end(true);
            });
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(4.9, 2.3, 5.2, 3.8, 0.9), brush, sw * 0.85, round_stroke);
            dc.DrawRoundedRectangle(&rrect(4.8, 9.0, 6.4, 4.7, 1.0), brush, sw * 0.85, round_stroke);
        }
        IconKind::Minimize => {
            line(3.2, 8.2, 12.8, 8.2);
        }
        IconKind::Maximize => {
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(3.3, 3.3, 9.4, 9.4, 1.6), brush, sw, round_stroke);
        }
        IconKind::RestoreWin => {
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(2.9, 5.3, 7.6, 7.6, 1.3), brush, sw, round_stroke);
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw, |b| {
                b.begin(5.4, 5.1, false);
                b.line(5.4, 4.3);
                b.cubic(5.4, 3.5, 6.0, 2.9, 6.8, 2.9);
                b.line(11.7, 2.9);
                b.cubic(12.5, 2.9, 13.1, 3.5, 13.1, 4.3);
                b.line(13.1, 9.2);
                b.cubic(13.1, 10.0, 12.5, 10.6, 11.7, 10.6);
                b.line(10.8, 10.6);
                b.end(false);
            });
        }
        IconKind::Link => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.05, |b| {
                b.begin(6.5, 9.5, false);
                b.line(9.5, 6.5);
                b.end(false);
                b.begin(8.2, 10.6, false);
                b.line(6.7, 12.1);
                b.cubic(5.4, 13.4, 3.4, 13.4, 2.4, 12.3);
                b.cubic(1.3, 11.2, 1.4, 9.2, 2.7, 7.9);
                b.line(4.4, 6.2);
                b.cubic(5.6, 5.0, 7.3, 5.0, 8.3, 6.0);
                b.end(false);
                b.begin(7.8, 5.4, false);
                b.line(9.3, 3.9);
                b.cubic(10.6, 2.6, 12.6, 2.6, 13.6, 3.7);
                b.cubic(14.7, 4.8, 14.6, 6.8, 13.3, 8.1);
                b.line(11.6, 9.8);
                b.cubic(10.4, 11.0, 8.7, 11.0, 7.7, 10.0);
                b.end(false);
            });
        }
        IconKind::Tag => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash, sw, |b| {
                b.begin(2.6, 8.2, true);
                b.cubic(2.0, 7.6, 2.0, 6.6, 2.6, 6.0);
                b.line(6.5, 2.5);
                b.cubic(6.9, 2.1, 7.4, 2.0, 8.0, 2.0);
                b.line(11.9, 2.0);
                b.cubic(13.0, 2.0, 13.8, 2.8, 13.8, 3.9);
                b.line(13.8, 7.8);
                b.cubic(13.8, 8.4, 13.6, 8.9, 13.2, 9.3);
                b.line(9.5, 13.1);
                b.cubic(8.8, 13.8, 7.7, 13.8, 7.0, 13.1);
                b.end(true);
            });
            brush.SetColor(&color);
            dc.FillEllipse(&circ(10.9, 5.1, 0.95), brush);
        }
        IconKind::Table => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash * 1.15));
                dc.FillRoundedRectangle(&rrect(2.2, 2.8, 11.6, 3.6, 1.4), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(2.2, 2.8, 11.6, 10.4, 2.0), brush, sw, round_stroke);
            line(2.4, 6.4, 13.6, 6.4);
            line(2.4, 9.8, 13.6, 9.8);
            line(6.3, 3.0, 6.3, 13.0);
            line(10.0, 3.0, 10.0, 13.0);
        }
        IconKind::NumberedList => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 0.95, |b| {
                b.begin(2.6, 4.1, false);
                b.line(3.8, 3.2);
                b.line(3.8, 6.3);
                b.end(false);
                b.begin(2.5, 9.6, false);
                b.cubic(2.6, 8.6, 4.6, 8.6, 4.6, 9.8);
                b.cubic(4.6, 10.7, 2.6, 11.2, 2.5, 12.6);
                b.line(4.7, 12.6);
                b.end(false);
            });
            line(7.0, 4.7, 13.4, 4.7);
            line(7.0, 8.3, 13.4, 8.3);
            line(7.0, 11.9, 11.6, 11.9);
        }
        IconKind::FilePdf => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 0.9, sw, |b| {
                b.begin(4.8, 1.9, true);
                b.line(9.4, 1.9);
                b.line(13.1, 5.6);
                b.line(13.1, 12.3);
                b.cubic(13.1, 13.3, 12.3, 14.1, 11.3, 14.1);
                b.line(4.8, 14.1);
                b.cubic(3.8, 14.1, 2.9, 13.3, 2.9, 12.3);
                b.line(2.9, 3.7);
                b.cubic(2.9, 2.7, 3.8, 1.9, 4.8, 1.9);
                b.end(true);
            });
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 0.85, |b| {
                b.begin(9.5, 2.1, false);
                b.line(9.5, 5.4);
                b.line(12.9, 5.4);
                b.end(false);
                // Fluid PDF signature ribbon curve
                b.begin(5.3, 11.4, false);
                b.cubic(6.4, 9.8, 7.6, 7.4, 7.8, 7.4);
                b.cubic(8.0, 7.4, 8.4, 9.7, 10.6, 10.7);
                b.cubic(8.9, 10.6, 6.7, 10.6, 5.3, 11.4);
                b.end(false);
            });
        }
        IconKind::AlignLeft => {
            line(2.4, 3.8, 13.6, 3.8);
            line(2.4, 6.6, 9.8, 6.6);
            line(2.4, 9.4, 12.6, 9.4);
            line(2.4, 12.2, 8.4, 12.2);
        }
        IconKind::AlignCenter => {
            line(2.4, 3.8, 13.6, 3.8);
            line(4.4, 6.6, 11.6, 6.6);
            line(3.0, 9.4, 13.0, 9.4);
            line(5.2, 12.2, 10.8, 12.2);
        }
        IconKind::AlignRight => {
            line(2.4, 3.8, 13.6, 3.8);
            line(6.2, 6.6, 13.6, 6.6);
            line(3.4, 9.4, 13.6, 9.4);
            line(7.6, 12.2, 13.6, 12.2);
        }
        IconKind::AlignJustify => {
            line(2.4, 3.8, 13.6, 3.8);
            line(2.4, 6.6, 13.6, 6.6);
            line(2.4, 9.4, 13.6, 9.4);
            line(2.4, 12.2, 13.6, 12.2);
        }
        IconKind::Crop => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw, |b| {
                b.begin(4.4, 2.0, false);
                b.line(4.4, 10.2);
                b.cubic(4.4, 11.1, 5.1, 11.6, 5.9, 11.6);
                b.line(14.0, 11.6);
                b.end(false);
                b.begin(2.0, 4.4, false);
                b.line(10.2, 4.4);
                b.cubic(11.1, 4.4, 11.6, 5.1, 11.6, 5.9);
                b.line(11.6, 14.0);
                b.end(false);
            });
        }
        IconKind::MoreDots => {
            brush.SetColor(&color);
            dc.FillEllipse(&circ(3.5, 8.0, 1.3), brush);
            dc.FillEllipse(&circ(8.0, 8.0, 1.3), brush);
            dc.FillEllipse(&circ(12.5, 8.0, 1.3), brush);
        }
        IconKind::ExternalLink => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw, |b| {
                b.begin(9.2, 2.6, false);
                b.line(13.4, 2.6);
                b.line(13.4, 6.8);
                b.end(false);
                b.begin(7.6, 8.4, false);
                b.line(13.4, 2.6);
                b.end(false);
                b.begin(11.7, 9.0, false);
                b.line(11.7, 11.6);
                b.cubic(11.7, 12.6, 10.9, 13.4, 9.9, 13.4);
                b.line(4.4, 13.4);
                b.cubic(3.4, 13.4, 2.6, 12.6, 2.6, 11.6);
                b.line(2.6, 6.1);
                b.cubic(2.6, 5.1, 3.4, 4.3, 4.4, 4.3);
                b.line(7.0, 4.3);
                b.end(false);
            });
        }
        IconKind::Split => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash));
                dc.FillRoundedRectangle(&rrect(2.1, 2.8, 5.9, 10.4, 1.8), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(2.1, 2.8, 11.8, 10.4, 2.4), brush, sw, round_stroke);
            line(8.0, 3.0, 8.0, 13.0);
            line(4.0, 6.4, 6.1, 6.4);
            line(4.0, 9.3, 6.1, 9.3);
        }
        IconKind::Zap => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 1.25, sw, |b| {
                b.begin(9.5, 2.0, true);
                b.line(3.8, 8.8);
                b.line(7.9, 8.8);
                b.line(6.5, 14.0);
                b.line(12.2, 7.2);
                b.line(8.1, 7.2);
                b.end(true);
            });
        }
        IconKind::FountainPen => {
            // Classic graceful tapered fountain pen nib!
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 1.1, sw, |b| {
                b.begin(8.0, 1.9, true);
                b.cubic(6.4, 4.6, 4.6, 6.9, 4.2, 8.7);
                b.cubic(4.0, 9.7, 4.8, 11.3, 5.6, 12.6);
                b.line(10.4, 12.6);
                b.cubic(11.2, 11.3, 12.0, 9.7, 11.8, 8.7);
                b.cubic(11.4, 6.9, 9.6, 4.6, 8.0, 1.9);
                b.end(true);
            });
            line(8.0, 2.2, 8.0, 7.4);
            brush.SetColor(&color);
            dc.FillEllipse(&circ(8.0, 8.1, 1.05), brush);
            line(5.0, 13.8, 11.0, 13.8);
        }
        IconKind::Pencil => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash, sw, |b| {
                b.begin(11.1, 2.7, true);
                b.cubic(11.7, 2.1, 12.7, 2.1, 13.3, 2.7);
                b.cubic(13.9, 3.3, 13.9, 4.3, 13.3, 4.9);
                b.line(6.3, 11.9);
                b.line(2.8, 13.2);
                b.line(4.1, 9.7);
                b.end(true);
            });
            line(9.4, 4.4, 11.6, 6.6);
            line(4.4, 9.6, 6.4, 11.6);
        }
        IconKind::PaintBrush => {
            // Sweeping calligraphic bristle teardrop + tapered handle!
            line(13.2, 2.6, 8.2, 7.6);
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 1.35, sw, |b| {
                b.begin(8.2, 7.6, true);
                b.cubic(6.8, 6.9, 4.6, 7.9, 4.1, 9.8);
                b.cubic(3.7, 11.3, 2.7, 12.2, 2.3, 13.0);
                b.cubic(4.1, 13.4, 6.4, 13.1, 7.8, 11.9);
                b.cubic(9.1, 10.7, 9.2, 8.6, 8.2, 7.6);
                b.end(true);
            });
            line(6.6, 7.5, 8.7, 9.6);
        }
        IconKind::Highlighter => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash, sw, |b| {
                b.begin(9.8, 2.2, true);
                b.cubic(10.3, 1.7, 11.0, 1.7, 11.5, 2.2);
                b.line(13.5, 4.2);
                b.cubic(14.0, 4.7, 14.0, 5.4, 13.5, 5.9);
                b.line(7.4, 11.6);
                b.line(4.1, 8.3);
                b.end(true);
            });
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 1.2, sw, |b| {
                b.begin(4.1, 8.4, true);
                b.line(2.4, 11.7);
                b.line(6.0, 11.7);
                b.line(7.2, 11.3);
                b.end(true);
            });
            line(2.4, 13.7, 13.6, 13.7);
        }
        IconKind::Hand => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 0.85, sw, |b| {
                b.begin(4.8, 8.2, true);
                b.line(4.8, 4.0);
                b.cubic(4.8, 3.0, 6.2, 3.0, 6.2, 4.0);
                b.line(6.2, 6.8);
                b.line(6.5, 2.8);
                b.cubic(6.5, 1.9, 8.1, 1.9, 8.1, 2.8);
                b.line(8.2, 6.8);
                b.line(8.6, 3.3);
                b.cubic(8.6, 2.4, 10.1, 2.4, 10.1, 3.3);
                b.line(10.0, 7.2);
                b.line(10.5, 4.9);
                b.cubic(10.5, 4.0, 11.9, 4.0, 11.9, 4.9);
                b.line(11.8, 9.7);
                b.cubic(11.8, 12.2, 10.1, 13.7, 7.8, 13.7);
                b.cubic(5.5, 13.7, 4.1, 12.2, 3.2, 10.3);
                b.line(2.2, 8.4);
                b.cubic(1.8, 7.5, 2.9, 6.8, 3.6, 7.4);
                b.end(true);
            });
        }
        IconKind::Square => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash));
                dc.FillRoundedRectangle(&rrect(2.8, 2.8, 10.4, 10.4, 2.6), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(2.8, 2.8, 10.4, 10.4, 2.6), brush, sw, round_stroke);
        }
        IconKind::TextBox => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash * 0.7));
                dc.FillRoundedRectangle(&rrect(2.2, 2.7, 11.6, 10.6, 2.4), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(2.2, 2.7, 11.6, 10.6, 2.4), brush, sw, round_stroke);
            line(5.0, 5.5, 11.0, 5.5);
            line(8.0, 5.5, 8.0, 11.2);
        }
        IconKind::RotateRight => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw * 1.05, |b| {
                b.begin(11.9, 5.3, false);
                b.cubic(10.8, 3.4, 8.5, 2.5, 6.3, 3.2);
                b.cubic(3.8, 4.0, 2.5, 6.7, 3.2, 9.3);
                b.cubic(3.9, 11.9, 6.6, 13.4, 9.3, 12.7);
                b.cubic(10.8, 12.3, 12.1, 11.2, 12.7, 9.8);
                b.end(false);
                b.begin(12.2, 2.7, false);
                b.line(12.0, 5.6);
                b.line(9.1, 5.5);
                b.end(false);
            });
        }
        IconKind::PageThumbs => {
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(1.9, 2.5, 12.2, 11.0, 2.2), brush, sw, round_stroke);
            line(6.3, 2.8, 6.3, 13.2);
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash * 1.2));
                dc.FillRoundedRectangle(&rrect(3.1, 4.3, 2.1, 2.9, 0.6), brush);
                dc.FillRoundedRectangle(&rrect(3.1, 8.7, 2.1, 2.9, 0.6), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(3.1, 4.3, 2.1, 2.9, 0.6), brush, sw * 0.85, round_stroke);
            dc.DrawRoundedRectangle(&rrect(3.1, 8.7, 2.1, 2.9, 0.6), brush, sw * 0.85, round_stroke);
        }
        IconKind::Lasso => {
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 0.8, sw, |b| {
                b.begin(8.0, 3.0, true);
                b.cubic(11.6, 3.0, 13.6, 4.8, 13.3, 7.2);
                b.cubic(13.0, 9.6, 10.2, 11.0, 7.0, 10.7);
                b.cubic(3.7, 10.4, 2.1, 8.6, 2.6, 6.2);
                b.cubic(3.0, 4.0, 5.2, 3.0, 8.0, 3.0);
                b.end(true);
            });
            brush.SetColor(&color);
            dc.FillEllipse(&circ(10.0, 10.4, 1.3), brush);
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.0, sw, |b| {
                b.begin(10.3, 10.9, false);
                b.cubic(11.0, 12.1, 12.3, 13.1, 13.5, 13.4);
                b.end(false);
            });
        }
        IconKind::Indent => {
            line(2.4, 3.6, 13.6, 3.6);
            line(7.4, 6.6, 13.6, 6.6);
            line(7.4, 9.6, 13.6, 9.6);
            line(2.4, 12.6, 13.6, 12.6);
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.9, 0.0, |b| {
                b.begin(2.4, 5.9, true);
                b.line(5.4, 8.1);
                b.line(2.4, 10.3);
                b.end(true);
            });
        }
        IconKind::Outdent => {
            line(2.4, 3.6, 13.6, 3.6);
            line(7.4, 6.6, 13.6, 6.6);
            line(7.4, 9.6, 13.6, 9.6);
            line(2.4, 12.6, 13.6, 12.6);
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.9, 0.0, |b| {
                b.begin(5.4, 5.9, true);
                b.line(2.4, 8.1);
                b.line(5.4, 10.3);
                b.end(true);
            });
        }
        IconKind::Sparkle => {
            // Signature concave 4-point artistic star + companion twinkle!
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, wash * 1.4, sw * 0.95, |b| {
                b.begin(7.6, 1.8, true);
                b.quad(8.2, 6.7, 13.4, 7.6);
                b.quad(8.2, 8.5, 7.6, 13.4);
                b.quad(7.0, 8.5, 1.8, 7.6);
                b.quad(7.0, 6.7, 7.6, 1.8);
                b.end(true);
            });
            // Tiny secondary sparkle top-right
            build_and_paint(fref, dc, brush, round_stroke, cx, cy, s, color, 0.85, 0.0, |b| {
                b.begin(12.6, 1.8, true);
                b.quad(12.9, 3.3, 14.3, 3.6);
                b.quad(12.9, 3.9, 12.6, 5.4);
                b.quad(12.3, 3.9, 10.9, 3.6);
                b.quad(12.3, 3.3, 12.6, 1.8);
                b.end(true);
            });
        }
        IconKind::Calendar => {
            if wash > 0.0 {
                brush.SetColor(&alpha_mul(color, wash * 1.15));
                dc.FillRoundedRectangle(&rrect(2.2, 3.4, 11.6, 3.6, 1.8), brush);
            }
            brush.SetColor(&color);
            dc.DrawRoundedRectangle(&rrect(2.2, 3.4, 11.6, 10.5, 2.4), brush, sw, round_stroke);
            line(2.5, 7.0, 13.5, 7.0);
            line(5.4, 1.9, 5.4, 4.7);
            line(10.6, 1.9, 10.6, 4.7);
            dc.FillEllipse(&circ(5.6, 9.7, 0.85), brush);
            dc.FillEllipse(&circ(8.0, 9.7, 0.85), brush);
            dc.FillEllipse(&circ(10.4, 9.7, 0.85), brush);
            dc.FillEllipse(&circ(5.6, 11.9, 0.85), brush);
            dc.FillEllipse(&circ(8.0, 11.9, 0.85), brush);
        }
    }

    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
}
