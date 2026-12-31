use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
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

/// Crisp anti-aliased Direct2D vector icons snapped to a 16x16 coordinate box
/// centered at `(cx, cy)` scaled to `size` DIPs.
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
        dc.DrawLine(p(x1, y1), p(x2, y2), brush, stroke_w, round_stroke);
    };
    let circ = |x: f32, y: f32, r: f32| D2D1_ELLIPSE {
        point: p(x, y),
        radiusX: r * s,
        radiusY: r * s,
    };

    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    brush.SetColor(&color);

    match kind {
        IconKind::Sidebar => {
            dc.DrawRoundedRectangle(&rrect(2.0, 2.5, 12.0, 11.0, 2.2), brush, stroke_w, round_stroke);
            line(6.0, 2.8, 6.0, 13.2);
            line(3.8, 5.8, 4.4, 5.8);
            line(3.8, 8.2, 4.4, 8.2);
        }
        IconKind::VerticalTabs => {
            // Distinct Edge-style stacked vertical tab pills icon (clearly different from Sidebar).
            dc.DrawRoundedRectangle(&rrect(1.8, 2.2, 12.4, 3.0, 1.2), brush, stroke_w, round_stroke);
            dc.DrawRoundedRectangle(&rrect(1.8, 6.5, 9.6, 3.0, 1.2), brush, stroke_w, round_stroke);
            dc.DrawRoundedRectangle(&rrect(1.8, 10.8, 11.2, 3.0, 1.2), brush, stroke_w, round_stroke);
        }
        IconKind::GridView => {
            dc.DrawRoundedRectangle(&rrect(2.2, 2.2, 4.8, 4.8, 1.2), brush, stroke_w, round_stroke);
            dc.DrawRoundedRectangle(&rrect(9.0, 2.2, 4.8, 4.8, 1.2), brush, stroke_w, round_stroke);
            dc.DrawRoundedRectangle(&rrect(2.2, 9.0, 4.8, 4.8, 1.2), brush, stroke_w, round_stroke);
            dc.DrawRoundedRectangle(&rrect(9.0, 9.0, 4.8, 4.8, 1.2), brush, stroke_w, round_stroke);
        }
        IconKind::Notes | IconKind::FileText => {
            dc.DrawRoundedRectangle(&rrect(3.0, 2.0, 10.0, 12.0, 2.0), brush, stroke_w, round_stroke);
            line(5.5, 5.5, 10.5, 5.5);
            line(5.5, 8.0, 10.5, 8.0);
            line(5.5, 10.5, 8.5, 10.5);
        }
        IconKind::Folder | IconKind::MoveFolder => {
            line(2.0, 4.0, 6.2, 4.0);
            line(6.2, 4.0, 7.6, 5.6);
            line(7.6, 5.6, 14.0, 5.6);
            line(14.0, 5.6, 14.0, 12.5);
            line(14.0, 12.5, 2.0, 12.5);
            line(2.0, 12.5, 2.0, 4.0);
        }
        IconKind::FolderPlus => {
            line(2.0, 4.0, 6.2, 4.0);
            line(6.2, 4.0, 7.6, 5.6);
            line(7.6, 5.6, 14.0, 5.6);
            line(14.0, 5.6, 14.0, 12.5);
            line(14.0, 12.5, 2.0, 12.5);
            line(2.0, 12.5, 2.0, 4.0);
            line(8.0, 7.4, 8.0, 10.8);
            line(6.3, 9.1, 9.7, 9.1);
        }
        IconKind::Tasks => {
            dc.DrawRoundedRectangle(&rrect(2.5, 2.5, 11.0, 11.0, 2.6), brush, stroke_w, round_stroke);
            line(5.2, 8.2, 7.2, 10.2);
            line(7.2, 10.2, 11.0, 5.8);
        }
        IconKind::Lock => {
            dc.DrawRoundedRectangle(&rrect(3.0, 7.0, 10.0, 7.0, 1.8), brush, stroke_w, round_stroke);
            line(5.2, 7.0, 5.2, 4.8);
            line(10.8, 7.0, 10.8, 4.8);
            line(5.2, 4.8, 6.4, 3.0);
            line(6.4, 3.0, 9.6, 3.0);
            line(9.6, 3.0, 10.8, 4.8);
            dc.FillEllipse(&circ(8.0, 10.5, 0.9), brush);
        }
        IconKind::Unlock => {
            dc.DrawRoundedRectangle(&rrect(3.0, 7.0, 10.0, 7.0, 1.8), brush, stroke_w, round_stroke);
            line(5.2, 7.0, 5.2, 4.5);
            line(5.2, 4.5, 6.4, 2.8);
            line(6.4, 2.8, 9.6, 2.8);
            line(9.6, 2.8, 10.8, 4.2);
            dc.FillEllipse(&circ(8.0, 10.5, 0.9), brush);
        }
        IconKind::Trash => {
            line(2.8, 4.5, 13.2, 4.5);
            line(6.0, 4.5, 6.5, 2.6);
            line(6.5, 2.6, 9.5, 2.6);
            line(9.5, 2.6, 10.0, 4.5);
            line(4.2, 4.5, 4.8, 13.2);
            line(4.8, 13.2, 11.2, 13.2);
            line(11.2, 13.2, 11.8, 4.5);
            line(6.8, 7.2, 6.8, 10.8);
            line(9.2, 7.2, 9.2, 10.8);
        }
        IconKind::Restore => {
            dc.DrawEllipse(&circ(8.0, 8.2, 4.6), brush, stroke_w, round_stroke);
            line(4.5, 4.0, 3.2, 6.8);
            line(3.2, 6.8, 6.0, 6.2);
        }
        IconKind::Plus => {
            line(8.0, 3.2, 8.0, 12.8);
            line(3.2, 8.0, 12.8, 8.0);
        }
        IconKind::Ghost => {
            dc.DrawRoundedRectangle(&rrect(3.0, 2.4, 10.0, 10.8, 4.8), brush, stroke_w, round_stroke);
            dc.FillEllipse(&circ(6.2, 7.2, 0.95), brush);
            dc.FillEllipse(&circ(9.8, 7.2, 0.95), brush);
        }
        IconKind::Search => {
            dc.DrawEllipse(&circ(7.0, 7.0, 4.2), brush, stroke_w, round_stroke);
            line(10.1, 10.1, 13.4, 13.4);
        }
        IconKind::Pin => {
            line(5.2, 3.2, 10.8, 3.2);
            line(6.4, 3.2, 5.4, 8.2);
            line(9.6, 3.2, 10.6, 8.2);
            line(4.0, 8.2, 12.0, 8.2);
            line(8.0, 8.2, 8.0, 13.5);
        }
        IconKind::PinFilled => {
            dc.FillRoundedRectangle(&rrect(4.8, 2.8, 6.4, 5.2, 1.4), brush);
            line(3.8, 8.2, 12.2, 8.2);
            line(8.0, 8.2, 8.0, 13.5);
        }
        IconKind::Close => {
            line(4.2, 4.2, 11.8, 11.8);
            line(11.8, 4.2, 4.2, 11.8);
        }
        IconKind::Check => {
            line(3.2, 8.2, 6.5, 11.6);
            line(6.5, 11.6, 12.8, 4.6);
        }
        IconKind::ChevronLeft => {
            line(10.0, 3.5, 5.5, 8.0);
            line(5.5, 8.0, 10.0, 12.5);
        }
        IconKind::ChevronRight => {
            line(6.0, 3.5, 10.5, 8.0);
            line(10.5, 8.0, 6.0, 12.5);
        }
        IconKind::ChevronDown => {
            line(3.8, 6.0, 8.0, 10.2);
            line(8.0, 10.2, 12.2, 6.0);
        }
        IconKind::Bold => {
            line(4.5, 3.2, 4.5, 12.8);
            line(4.5, 3.2, 9.2, 3.2);
            line(9.2, 3.2, 10.8, 5.2);
            line(10.8, 5.2, 9.2, 7.6);
            line(4.5, 7.6, 10.0, 7.6);
            line(10.0, 7.6, 11.5, 10.2);
            line(11.5, 10.2, 9.8, 12.8);
            line(9.8, 12.8, 4.5, 12.8);
        }
        IconKind::Italic => {
            line(6.6, 3.4, 11.4, 3.4);
            line(4.6, 12.6, 9.4, 12.6);
            line(9.2, 3.4, 6.8, 12.6);
        }
        IconKind::Bullet => {
            dc.FillEllipse(&circ(3.8, 5.0, 1.0), brush);
            dc.FillEllipse(&circ(3.8, 8.0, 1.0), brush);
            dc.FillEllipse(&circ(3.8, 11.0, 1.0), brush);
            line(6.8, 5.0, 13.0, 5.0);
            line(6.8, 8.0, 13.0, 8.0);
            line(6.8, 11.0, 13.0, 11.0);
        }
        IconKind::Heading => {
            line(4.0, 3.5, 4.0, 12.5);
            line(11.8, 3.5, 11.8, 12.5);
            line(4.0, 8.0, 11.8, 8.0);
        }
        IconKind::Code => {
            line(5.8, 4.5, 2.6, 8.0);
            line(2.6, 8.0, 5.8, 11.5);
            line(10.2, 4.5, 13.4, 8.0);
            line(13.4, 8.0, 10.2, 11.5);
        }
        IconKind::Quote => {
            line(3.2, 4.0, 3.2, 12.2);
            line(6.4, 5.6, 12.8, 5.6);
            line(6.4, 8.6, 11.2, 8.6);
            line(6.4, 11.4, 9.6, 11.4);
        }
        IconKind::Divider => {
            line(2.2, 8.0, 13.8, 8.0);
        }
        IconKind::Image => {
            dc.DrawRoundedRectangle(&rrect(2.0, 3.0, 12.0, 10.0, 1.8), brush, stroke_w, round_stroke);
            dc.FillEllipse(&circ(5.5, 6.2, 1.0), brush);
            line(3.5, 11.2, 7.2, 7.8);
            line(7.2, 7.8, 12.5, 11.8);
        }
        IconKind::Sketch | IconKind::Edit => {
            line(3.2, 12.8, 11.8, 4.2);
            line(10.2, 2.8, 13.2, 5.8);
            line(3.2, 12.8, 6.2, 11.8);
            line(3.2, 12.8, 4.2, 9.8);
            line(3.0, 13.6, 12.8, 13.6);
        }
        IconKind::Mic => {
            dc.DrawRoundedRectangle(&rrect(5.8, 2.0, 4.4, 7.6, 2.2), brush, stroke_w, round_stroke);
            line(3.8, 7.8, 3.8, 9.2);
            line(3.8, 9.2, 6.0, 11.4);
            line(6.0, 11.4, 10.0, 11.4);
            line(10.0, 11.4, 12.2, 9.2);
            line(12.2, 9.2, 12.2, 7.8);
            line(8.0, 11.4, 8.0, 13.8);
            line(5.6, 13.8, 10.4, 13.8);
        }
        IconKind::Share => {
            line(8.0, 10.2, 8.0, 2.6);
            line(5.0, 5.4, 8.0, 2.4);
            line(11.0, 5.4, 8.0, 2.4);
            line(3.0, 9.2, 3.0, 13.0);
            line(3.0, 13.0, 13.0, 13.0);
            line(13.0, 13.0, 13.0, 9.2);
        }
        IconKind::Sun => {
            dc.DrawEllipse(&circ(8.0, 8.0, 3.1), brush, stroke_w, round_stroke);
            for (x1, y1, x2, y2) in [
                (8.0, 1.8, 8.0, 3.3),
                (8.0, 12.7, 8.0, 14.2),
                (1.8, 8.0, 3.3, 8.0),
                (12.7, 8.0, 14.2, 8.0),
                (3.6, 3.6, 4.7, 4.7),
                (11.3, 11.3, 12.4, 12.4),
                (12.4, 3.6, 11.3, 4.7),
                (4.7, 11.3, 3.6, 12.4),
            ] {
                line(x1, y1, x2, y2);
            }
        }
        IconKind::Moon => {
            dc.DrawEllipse(&circ(8.0, 8.0, 4.6), brush, stroke_w, round_stroke);
            dc.FillEllipse(&circ(9.9, 6.3, 2.5), brush);
        }
        IconKind::Palette => {
            dc.DrawEllipse(&circ(8.0, 8.0, 5.2), brush, stroke_w, round_stroke);
            dc.FillEllipse(&circ(6.0, 6.2, 0.9), brush);
            dc.FillEllipse(&circ(9.8, 6.0, 0.9), brush);
            dc.FillEllipse(&circ(10.6, 9.2, 0.9), brush);
            dc.FillEllipse(&circ(6.2, 9.8, 0.9), brush);
        }
        IconKind::Eraser => {
            line(3.0, 11.6, 9.8, 4.8);
            line(9.8, 4.8, 13.0, 8.0);
            line(13.0, 8.0, 8.2, 12.8);
            line(3.0, 11.6, 4.2, 12.8);
            line(4.2, 12.8, 13.2, 12.8);
        }
        IconKind::Undo => {
            line(3.5, 6.5, 6.5, 3.5);
            line(3.5, 6.5, 6.5, 9.5);
            line(3.8, 6.5, 10.5, 6.5);
            line(10.5, 6.5, 12.6, 8.6);
            line(12.6, 8.6, 12.6, 10.8);
            line(12.6, 10.8, 10.5, 12.6);
            line(10.5, 12.6, 6.5, 12.6);
        }
        IconKind::Play => {
            line(5.2, 3.4, 12.2, 8.0);
            line(12.2, 8.0, 5.2, 12.6);
            line(5.2, 12.6, 5.2, 3.4);
        }
        IconKind::Stop => {
            dc.FillRoundedRectangle(&rrect(4.0, 4.0, 8.0, 8.0, 1.5), brush);
        }
        IconKind::Info => {
            dc.DrawEllipse(&circ(8.0, 8.0, 5.2), brush, stroke_w, round_stroke);
            line(8.0, 7.2, 8.0, 11.0);
            dc.FillEllipse(&circ(8.0, 5.2, 0.8), brush);
        }
        IconKind::Warn => {
            line(8.0, 2.8, 13.4, 12.8);
            line(13.4, 12.8, 2.6, 12.8);
            line(2.6, 12.8, 8.0, 2.8);
            line(8.0, 6.4, 8.0, 9.5);
            dc.FillEllipse(&circ(8.0, 11.1, 0.75), brush);
        }
        IconKind::Copy => {
            dc.DrawRoundedRectangle(&rrect(5.0, 5.0, 8.0, 8.5, 1.4), brush, stroke_w, round_stroke);
            line(3.2, 10.8, 3.2, 3.2);
            line(3.2, 3.2, 10.2, 3.2);
        }
        IconKind::SaveAs => {
            dc.DrawRoundedRectangle(&rrect(2.5, 2.5, 11.0, 11.0, 1.8), brush, stroke_w, round_stroke);
            line(5.2, 2.8, 5.2, 6.4);
            line(5.2, 6.4, 10.4, 6.4);
            line(10.4, 6.4, 10.4, 2.8);
            line(5.0, 13.2, 5.0, 9.4);
            line(5.0, 9.4, 11.0, 9.4);
            line(11.0, 9.4, 11.0, 13.2);
        }
        IconKind::Minimize => {
            line(3.4, 8.0, 12.6, 8.0);
        }
        IconKind::Maximize => {
            dc.DrawRoundedRectangle(&rrect(3.5, 3.5, 9.0, 9.0, 1.0), brush, stroke_w, round_stroke);
        }
        IconKind::RestoreWin => {
            dc.DrawRoundedRectangle(&rrect(3.2, 5.2, 7.4, 7.4, 0.8), brush, stroke_w, round_stroke);
            line(5.6, 5.0, 5.6, 3.2);
            line(5.6, 3.2, 12.8, 3.2);
            line(12.8, 3.2, 12.8, 10.4);
            line(12.8, 10.4, 10.8, 10.4);
        }
        IconKind::Link => {
            line(6.5, 9.5, 9.5, 6.5);
            dc.DrawRoundedRectangle(&rrect(2.2, 6.6, 5.6, 5.0, 2.4), brush, stroke_w, round_stroke);
            dc.DrawRoundedRectangle(&rrect(8.2, 4.4, 5.6, 5.0, 2.4), brush, stroke_w, round_stroke);
        }
        IconKind::Tag => {
            line(2.8, 7.6, 8.4, 2.4);
            line(8.4, 2.4, 13.2, 2.4);
            line(13.2, 2.4, 13.2, 7.2);
            line(13.2, 7.2, 7.6, 12.8);
            line(7.6, 12.8, 2.8, 7.6);
            dc.FillEllipse(&circ(10.6, 5.0, 0.85), brush);
        }
        IconKind::Table => {
            dc.DrawRoundedRectangle(&rrect(2.4, 3.0, 11.2, 10.0, 1.4), brush, stroke_w, round_stroke);
            line(2.6, 6.4, 13.4, 6.4);
            line(2.6, 9.7, 13.4, 9.7);
            line(6.4, 3.2, 6.4, 12.8);
            line(10.0, 3.2, 10.0, 12.8);
        }
        IconKind::NumberedList => {
            line(3.2, 4.0, 4.2, 3.5);
            line(4.2, 3.5, 4.2, 6.0);
            line(6.5, 4.8, 13.2, 4.8);
            line(2.8, 9.6, 4.5, 9.6);
            line(2.8, 12.0, 4.5, 12.0);
            line(6.5, 8.6, 13.2, 8.6);
            line(6.5, 12.0, 13.2, 12.0);
        }
        IconKind::FilePdf => {
            line(3.5, 2.2, 9.8, 2.2);
            line(9.8, 2.2, 12.8, 5.2);
            line(12.8, 5.2, 12.8, 13.8);
            line(12.8, 13.8, 3.5, 13.8);
            line(3.5, 13.8, 3.5, 2.2);
            line(5.4, 8.5, 10.8, 8.5);
            line(5.4, 11.0, 9.4, 11.0);
        }
        IconKind::AlignLeft => {
            line(2.5, 4.0, 13.5, 4.0);
            line(2.5, 8.0, 9.5, 8.0);
            line(2.5, 12.0, 11.5, 12.0);
        }
        IconKind::AlignCenter => {
            line(2.5, 4.0, 13.5, 4.0);
            line(4.5, 8.0, 11.5, 8.0);
            line(3.5, 12.0, 12.5, 12.0);
        }
        IconKind::AlignRight => {
            line(2.5, 4.0, 13.5, 4.0);
            line(6.5, 8.0, 13.5, 8.0);
            line(4.5, 12.0, 13.5, 12.0);
        }
        IconKind::AlignJustify => {
            line(2.5, 4.0, 13.5, 4.0);
            line(2.5, 7.2, 13.5, 7.2);
            line(2.5, 10.4, 13.5, 10.4);
            line(2.5, 13.2, 13.5, 13.2);
        }
        IconKind::Crop => {
            line(4.5, 2.2, 4.5, 11.5);
            line(4.5, 11.5, 13.8, 11.5);
            line(2.2, 4.5, 11.5, 4.5);
            line(11.5, 4.5, 11.5, 13.8);
        }
        IconKind::MoreDots => {
            dc.FillEllipse(&circ(3.6, 8.0, 1.3), brush);
            dc.FillEllipse(&circ(8.0, 8.0, 1.3), brush);
            dc.FillEllipse(&circ(12.4, 8.0, 1.3), brush);
        }
        IconKind::ExternalLink => {
            line(9.2, 2.8, 13.2, 2.8);
            line(13.2, 2.8, 13.2, 6.8);
            line(7.4, 8.6, 13.2, 2.8);
            line(11.6, 9.2, 11.6, 13.0);
            line(11.6, 13.0, 3.0, 13.0);
            line(3.0, 13.0, 3.0, 4.4);
            line(3.0, 4.4, 6.8, 4.4);
        }
        IconKind::Split => {
            dc.DrawRoundedRectangle(&rrect(2.2, 3.0, 11.6, 10.0, 1.8), brush, stroke_w, round_stroke);
            line(8.0, 3.2, 8.0, 12.8);
            line(4.1, 6.2, 6.2, 6.2);
            line(4.1, 9.0, 6.2, 9.0);
        }
        IconKind::Zap => {
            line(9.6, 2.2, 4.4, 8.6);
            line(4.4, 8.6, 8.1, 8.6);
            line(8.1, 8.6, 6.4, 13.8);
            line(6.4, 13.8, 11.6, 7.4);
            line(11.6, 7.4, 7.9, 7.4);
            line(7.9, 7.4, 9.6, 2.2);
        }
        IconKind::FountainPen => {
            line(8.0, 2.2, 4.5, 8.2);
            line(4.5, 8.2, 6.2, 12.8);
            line(6.2, 12.8, 9.8, 12.8);
            line(9.8, 12.8, 11.5, 8.2);
            line(11.5, 8.2, 8.0, 2.2);
            line(8.0, 2.2, 8.0, 7.2);
            dc.FillEllipse(&circ(8.0, 7.5, 1.0), brush);
        }
        IconKind::Pencil => {
            line(11.8, 2.8, 13.2, 4.2);
            line(13.2, 4.2, 5.8, 11.6);
            line(5.8, 11.6, 2.8, 13.2);
            line(2.8, 13.2, 4.4, 10.2);
            line(4.4, 10.2, 11.8, 2.8);
        }
        IconKind::PaintBrush => {
            line(12.2, 2.6, 6.8, 8.0);
            dc.DrawRoundedRectangle(&rrect(2.8, 8.2, 5.2, 5.0, 2.2), brush, stroke_w, round_stroke);
            line(6.2, 7.4, 8.6, 9.8);
        }
        IconKind::Highlighter => {
            line(9.8, 2.4, 13.0, 5.6);
            line(13.0, 5.6, 7.2, 11.4);
            line(7.2, 11.4, 4.0, 8.2);
            line(4.0, 8.2, 9.8, 2.4);
            line(3.8, 8.4, 2.6, 11.8);
            line(2.6, 11.8, 5.8, 12.2);
            line(2.6, 13.8, 13.4, 13.8);
        }
        IconKind::Hand => {
            dc.DrawRoundedRectangle(&rrect(4.4, 6.8, 7.2, 6.2, 2.8), brush, stroke_w, round_stroke);
            line(5.2, 6.8, 5.2, 3.6);
            line(7.2, 6.8, 7.2, 2.6);
            line(9.2, 6.8, 9.2, 3.2);
            line(11.0, 7.4, 11.0, 4.6);
            line(4.4, 9.6, 2.6, 7.8);
        }
        IconKind::Square => {
            dc.DrawRoundedRectangle(&rrect(3.0, 3.0, 10.0, 10.0, 1.8), brush, stroke_w, round_stroke);
        }
        IconKind::Redo => {
            line(12.5, 6.5, 9.5, 3.5);
            line(12.5, 6.5, 9.5, 9.5);
            line(12.2, 6.5, 5.5, 6.5);
            line(5.5, 6.5, 3.4, 8.6);
            line(3.4, 8.6, 3.4, 10.8);
            line(3.4, 10.8, 5.5, 12.6);
            line(5.5, 12.6, 9.5, 12.6);
        }
        IconKind::TextBox => {
            dc.DrawRoundedRectangle(&rrect(2.4, 2.8, 11.2, 10.4, 2.0), brush, stroke_w, round_stroke);
            line(5.2, 5.6, 10.8, 5.6);
            line(8.0, 5.6, 8.0, 11.0);
        }
        IconKind::RotateRight => {
            let pts = [
                (11.8, 6.2),
                (9.8, 4.0),
                (6.6, 3.8),
                (4.0, 5.6),
                (3.6, 8.8),
                (5.2, 11.6),
                (8.2, 12.6),
                (11.2, 11.4),
            ];
            for w in pts.windows(2) {
                line(w[0].0, w[0].1, w[1].0, w[1].1);
            }
            line(12.2, 3.4, 12.0, 6.4);
            line(9.2, 6.2, 12.0, 6.4);
        }
        IconKind::PageThumbs => {
            dc.DrawRoundedRectangle(&rrect(2.0, 2.6, 12.0, 10.8, 1.8), brush, stroke_w, round_stroke);
            line(6.2, 2.8, 6.2, 13.2);
            dc.DrawRoundedRectangle(&rrect(3.1, 4.4, 2.1, 2.8, 0.5), brush, stroke_w * 0.85, round_stroke);
            dc.DrawRoundedRectangle(&rrect(3.1, 8.6, 2.1, 2.8, 0.5), brush, stroke_w * 0.85, round_stroke);
        }
        IconKind::Lasso => {
            dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(8.0, 7.2), radiusX: 4.8, radiusY: 3.6 }, brush, stroke_w, round_stroke);
            line(10.6, 10.2, 13.0, 13.2);
            dc.FillEllipse(&circ(10.2, 10.2, 1.25), brush);
        }
        IconKind::Underline => {
            line(4.5, 3.0, 4.5, 7.8);
            line(11.5, 3.0, 11.5, 7.8);
            let arc = [(4.5, 7.8), (5.0, 9.7), (6.5, 10.8), (8.0, 11.1), (9.5, 10.8), (11.0, 9.7), (11.5, 7.8)];
            for w in arc.windows(2) {
                line(w[0].0, w[0].1, w[1].0, w[1].1);
            }
            line(3.5, 13.2, 12.5, 13.2);
        }
        IconKind::Strikethrough => {
            line(10.8, 4.2, 9.2, 3.1);
            line(9.2, 3.1, 6.2, 3.1);
            line(6.2, 3.1, 4.9, 4.5);
            line(4.9, 4.5, 5.2, 6.2);
            line(5.2, 6.2, 6.8, 7.2);
            line(2.5, 8.0, 13.5, 8.0);
            line(9.4, 8.9, 10.9, 10.0);
            line(10.9, 10.0, 11.0, 11.7);
            line(11.0, 11.7, 9.3, 12.9);
            line(9.3, 12.9, 6.2, 12.9);
            line(6.2, 12.9, 4.6, 11.6);
        }
        IconKind::TextColor => {
            line(8.0, 2.6, 4.2, 11.2);
            line(8.0, 2.6, 11.8, 11.2);
            line(5.6, 8.4, 10.4, 8.4);
        }
        IconKind::ClearFormat => {
            line(4.2, 3.5, 12.2, 3.5);
            line(8.8, 3.5, 6.8, 9.6);
            line(3.6, 12.6, 9.4, 12.6);
            line(10.6, 8.8, 13.6, 11.8);
            line(13.6, 8.8, 10.6, 11.8);
        }
        IconKind::Indent => {
            line(2.6, 3.5, 13.4, 3.5);
            line(7.4, 6.5, 13.4, 6.5);
            line(7.4, 9.5, 13.4, 9.5);
            line(2.6, 12.5, 13.4, 12.5);
            line(2.6, 6.0, 5.2, 8.0);
            line(5.2, 8.0, 2.6, 10.0);
        }
        IconKind::Outdent => {
            line(2.6, 3.5, 13.4, 3.5);
            line(7.4, 6.5, 13.4, 6.5);
            line(7.4, 9.5, 13.4, 9.5);
            line(2.6, 12.5, 13.4, 12.5);
            line(5.2, 6.0, 2.6, 8.0);
            line(2.6, 8.0, 5.2, 10.0);
        }
        IconKind::Sparkle => {
            line(8.0, 2.0, 9.5, 6.5);
            line(9.5, 6.5, 14.0, 8.0);
            line(14.0, 8.0, 9.5, 9.5);
            line(9.5, 9.5, 8.0, 14.0);
            line(8.0, 14.0, 6.5, 9.5);
            line(6.5, 9.5, 2.0, 8.0);
            line(2.0, 8.0, 6.5, 6.5);
            line(6.5, 6.5, 8.0, 2.0);
        }
        IconKind::Calendar => {
            dc.DrawRoundedRectangle(&rrect(2.4, 3.4, 11.2, 10.2, 2.0), brush, stroke_w, round_stroke);
            line(2.4, 6.6, 13.6, 6.6);
            line(5.4, 2.0, 5.4, 4.4);
            line(10.6, 2.0, 10.6, 4.4);
            dc.FillEllipse(&circ(6.0, 9.6, 1.0), brush);
            dc.FillEllipse(&circ(10.0, 9.6, 1.0), brush);
        }
    }

    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
}
