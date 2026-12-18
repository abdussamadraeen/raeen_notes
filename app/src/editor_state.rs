use std::path::PathBuf;

use slate_core::{
    highlight_markdown_line, HistoryTree, LineEnding, MatchRange, StyleSpan, TextEngine,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    None,
    Find,
    Replace,
    GoToLine,
    Palette,
    Shortcuts,
}

#[derive(Clone, Debug)]
pub struct PaletteItem {
    pub id: &'static str,
    pub label: &'static str,
    pub shortcut: &'static str,
}

pub const PALETTE_COMMANDS: &[PaletteItem] = &[
    PaletteItem { id: "new_tab", label: "New Tab", shortcut: "Ctrl+N" },
    PaletteItem { id: "open", label: "Open File", shortcut: "Ctrl+O" },
    PaletteItem { id: "save", label: "Save", shortcut: "Ctrl+S" },
    PaletteItem { id: "save_as", label: "Save As", shortcut: "Ctrl+Shift+S" },
    PaletteItem { id: "close_tab", label: "Close Tab", shortcut: "Ctrl+W" },
    PaletteItem { id: "find", label: "Find", shortcut: "Ctrl+F" },
    PaletteItem { id: "replace", label: "Replace", shortcut: "Ctrl+H" },
    PaletteItem { id: "goto", label: "Go to Line", shortcut: "Ctrl+G" },
    PaletteItem { id: "history", label: "History Tree", shortcut: "Ctrl+Alt+H" },
    PaletteItem { id: "wrap", label: "Toggle Word Wrap", shortcut: "Alt+Z" },
    PaletteItem { id: "line_nums", label: "Toggle Line Numbers", shortcut: "Ctrl+Alt+L" },
    PaletteItem { id: "markdown", label: "Toggle Markdown Tint", shortcut: "" },
    PaletteItem { id: "eol", label: "Switch LF / CRLF", shortcut: "" },
    PaletteItem { id: "theme_graphite", label: "Theme: Graphite", shortcut: "" },
    PaletteItem { id: "theme_paper", label: "Theme: Paper", shortcut: "" },
    PaletteItem { id: "theme_oled", label: "Theme: OLED", shortcut: "" },
    PaletteItem { id: "theme_cycle", label: "Next Theme", shortcut: "Ctrl+Shift+T" },
    PaletteItem { id: "readonly", label: "Toggle Read-Only", shortcut: "" },
    PaletteItem { id: "reload", label: "Reload from Disk", shortcut: "F5" },
    PaletteItem { id: "zoom_in", label: "Zoom In", shortcut: "Ctrl+=" },
    PaletteItem { id: "zoom_out", label: "Zoom Out", shortcut: "Ctrl+-" },
    PaletteItem { id: "zoom_reset", label: "Reset Zoom", shortcut: "Ctrl+0" },
    PaletteItem { id: "duplicate", label: "Duplicate Line", shortcut: "Ctrl+D" },
    PaletteItem { id: "shortcuts", label: "Shortcuts", shortcut: "F1" },
];

#[derive(Clone, Debug)]
pub struct TabDoc {
    pub doc_id: String,
    pub path: Option<PathBuf>,
    pub title: String,
    pub engine: TextEngine,
    pub history: HistoryTree,
    pub cursor: usize,
    pub anchor: usize,
    pub preferred_x: Option<f32>,
    pub scroll_line: f64,
    pub target_scroll_line: f64,
    pub scroll_x: f32,
    pub line_ending: LineEnding,
    pub has_bom: bool,
    pub read_only: bool,
    pub used_mmap: bool,
    pub disk_stamp: Option<(u64, u64)>,
    pub disk_conflict: bool,
    pub revision: u64,
    pub is_markdown: bool,
    pub log_dirty_pending: bool,
    pub recovery_needs_rewrite: bool,
}

impl TabDoc {
    pub fn new_empty(doc_id: String, title: String) -> Self {
        let engine = TextEngine::new();
        let history = HistoryTree::new(engine.clone(), 0);
        Self {
            doc_id,
            path: None,
            title,
            engine,
            history,
            cursor: 0,
            anchor: 0,
            preferred_x: None,
            scroll_line: 0.0,
            target_scroll_line: 0.0,
            scroll_x: 0.0,
            line_ending: LineEnding::Lf,
            has_bom: false,
            read_only: false,
            used_mmap: false,
            disk_stamp: None,
            disk_conflict: false,
            revision: 1,
            is_markdown: true,
            log_dirty_pending: false,
            recovery_needs_rewrite: true,
        }
    }

    #[inline]
    pub fn is_dirty(&self) -> bool {
        self.history.is_dirty()
    }

    #[inline]
    pub fn selection_range(&self) -> Option<(usize, usize)> {
        if self.cursor == self.anchor {
            None
        } else {
            Some((self.cursor.min(self.anchor), self.cursor.max(self.anchor)))
        }
    }

    #[inline]
    pub fn has_selection(&self) -> bool {
        self.cursor != self.anchor
    }

    pub fn display_title(&self) -> &str {
        &self.title
    }

    pub fn refresh_title(&mut self) {
        if let Some(p) = &self.path {
            self.title = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Untitled")
                .to_owned();
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            self.is_markdown = matches!(ext.as_str(), "md" | "markdown" | "txt" | "mdown" | "");
        }
    }

    pub fn human_line_col(&self) -> (usize, usize) {
        let (line, col_bytes) = self.engine.byte_to_line_col(self.cursor);
        let line_start = self.engine.line_start_byte(line);
        let prefix = self.engine.slice_bytes(line_start, line_start + col_bytes);
        let chars = String::from_utf8_lossy(&prefix).chars().count();
        (line + 1, chars + 1)
    }
}

#[derive(Clone, Debug, Default)]
pub struct FindState {
    pub query: String,
    pub replace: String,
    pub focus_replace: bool,
    pub case_sensitive: bool,
    pub regex: bool,
    pub matches: Vec<MatchRange>,
    pub active_match: Option<usize>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct UiSnapshot {
    pub width: f32,
    pub height: f32,
    pub has_mica: bool,
    pub focused: bool,
    pub caret_visible: bool,
    pub ime_composition: String,
    pub word_wrap: bool,
    pub line_numbers: bool,
    pub markdown_tint: bool,
    pub font_size: f32,
    pub active_tab: usize,
    pub hover_tab: Option<usize>,
    pub hover_tab_close: Option<usize>,
    pub hover_new_tab: bool,
    pub hover_caption: Option<CaptionBtn>,
    pub hover_scroll: bool,
    pub dragging_scroll: bool,
    pub hover_status: Option<StatusAction>,
    pub overlay: OverlayKind,
    pub overlay_input: String,
    pub palette_selected: usize,
    pub history_open: bool,
    pub history_scroll: f32,
    pub history_hover: Option<u64>,
    pub find: FindState,
    pub toast: Option<(String, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptionBtn {
    Minimize,
    Maximize,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusAction {
    LineCol,
    Eol,
    Zoom,
    Wrap,
    History,
    Theme,
    Help,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitRegion {
    None,
    DragBar,
    Caption(CaptionBtn),
    Tab(usize),
    TabClose(usize),
    NewTab,
    Editor,
    Gutter,
    Scrollbar,
    Status(StatusAction),
    ConflictReload,
    ConflictKeep,
    FindQueryInput,
    FindReplaceInput,
    FindPrev,
    FindNext,
    FindCase,
    FindRegex,
    FindClose,
    FindReplaceOne,
    FindReplaceAll,
    PaletteRow(usize),
    HistoryNode(u64),
    OverlayBody,
}

#[derive(Clone, Copy, Debug)]
pub struct LayoutMetrics {
    pub line_h: f32,
    pub gutter_w: f32,
    pub text_x: f32,
    pub text_top: f32,
    pub editor_top: f32,
    pub editor_bottom: f32,
    pub editor_h: f32,
    pub text_area_w: f32,
    pub visible_lines: usize,
    pub scrollbar_x: f32,
    pub scroll_thumb_y: f32,
    pub scroll_thumb_h: f32,
    pub has_scrollbar: bool,
    pub tab_widths: [f32; 32],
    pub tab_count_drawn: usize,
    pub new_tab_x: f32,
    pub history_x: f32,
    pub history_w: f32,
    pub find_rect: [f32; 4], // x, y, w, h
}

impl Default for LayoutMetrics {
    fn default() -> Self {
        Self {
            line_h: 21.0,
            gutter_w: 52.0,
            text_x: 68.0,
            text_top: 46.0,
            editor_top: 36.0,
            editor_bottom: 700.0,
            editor_h: 664.0,
            text_area_w: 800.0,
            visible_lines: 30,
            scrollbar_x: 1000.0,
            scroll_thumb_y: 36.0,
            scroll_thumb_h: 60.0,
            has_scrollbar: false,
            tab_widths: [0.0; 32],
            tab_count_drawn: 0,
            new_tab_x: 200.0,
            history_x: 800.0,
            history_w: 0.0,
            find_rect: [0.0; 4],
        }
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

/// Checks whether `line_idx` starts inside a fenced ``` code block by scanning
/// at most the preceding 512 lines (fast & bounded even on huge files).
pub fn is_line_in_fence(engine: &TextEngine, line_idx: usize) -> bool {
    let start = line_idx.saturating_sub(512);
    let mut in_fence = false;
    for l in start..line_idx {
        let (txt, _) = engine.line_text_bounded(l, 64);
        let t = txt.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_fence = !in_fence;
        }
    }
    in_fence
}

pub fn md_spans_for_line(line: &str, in_fence: bool) -> Vec<StyleSpan> {
    highlight_markdown_line(line, in_fence)
}

pub fn filter_palette(query: &str) -> Vec<&'static PaletteItem> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return PALETTE_COMMANDS.iter().collect();
    }
    let mut scored: Vec<(i32, &'static PaletteItem)> = Vec::new();
    for item in PALETTE_COMMANDS {
        let label = item.label.to_ascii_lowercase();
        if let Some(pos) = label.find(&q) {
            scored.push((pos as i32, item));
            continue;
        }
        // Simple subsequence fuzzy match.
        let mut qi = q.bytes().peekable();
        let mut score = 100;
        for (idx, b) in label.bytes().enumerate() {
            if qi.peek() == Some(&b) {
                qi.next();
                score += idx as i32;
            }
        }
        if qi.peek().is_none() {
            scored.push((score, item));
        }
    }
    scored.sort_by_key(|(s, _)| *s);
    scored.into_iter().map(|(_, item)| item).collect()
}
