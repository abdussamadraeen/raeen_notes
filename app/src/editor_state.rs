use std::path::PathBuf;

use slate_core::{
    highlight_markdown_line, DisplayMap, HistoryTree, LineEnding, MatchRange, StyleSpan, TextEngine,
};

use crate::ink_store::InkCanvasState;
use crate::media_store::MediaGalleryItem;
use crate::vault_store::{
    BoardColumn, CalendarDayInfo, VaultGraph, VaultNoteSummary, VaultSearchHit, VaultTaskEntry,
};
use slate_core::MindMapLayout;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    None,
    Find,
    Replace,
    GoToLine,
    Palette,
    Shortcuts,
    TabSwitcher,
    QuickCapture,
    LockNote,
    UnlockNote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultView {
    Notes,
    Tasks,
    Boards,
    Calendar,
    Graph,
    MindMap,
    Sketch,
    Media,
    Locked,
    Trash,
}

impl Default for VaultView {
    fn default() -> Self {
        Self::Notes
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorPopupKind {
    None,
    Slash,
    WikiLink,
}

impl Default for EditorPopupKind {
    fn default() -> Self {
        Self::None
    }
}

#[derive(Clone, Debug)]
pub struct SlashOption {
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
}

pub const SLASH_OPTIONS: &[SlashOption] = &[
    SlashOption { id: "h1", label: "Heading 1", hint: "# Title" },
    SlashOption { id: "h2", label: "Heading 2", hint: "## Section" },
    SlashOption { id: "task", label: "Task Checkbox", hint: "- [ ] Item" },
    SlashOption { id: "bullet", label: "Bullet List", hint: "- Item" },
    SlashOption { id: "quote", label: "Quote Block", hint: "> Quote" },
    SlashOption { id: "code", label: "Code Fence", hint: "```" },
    SlashOption { id: "callout", label: "Note Callout", hint: "> [!NOTE]" },
    SlashOption { id: "divider", label: "Divider", hint: "---" },
    SlashOption { id: "today", label: "Today's Date", hint: "YYYY-MM-DD" },
    SlashOption { id: "wikilink", label: "Link Note [[...]]", hint: "[[Note]]" },
];

#[derive(Clone, Debug, Default)]
pub struct VaultUiState {
    pub open: bool,
    pub view: VaultView,
    pub search_query: String,
    pub search_focused: bool,
    pub task_input: String,
    pub task_input_focused: bool,
    pub tag_filter: Option<String>,
    pub drawer_scroll: f32,
    pub workspace_scroll: f32,
    pub hover_card: Option<usize>,
    pub hover_rail: Option<VaultView>,
    pub notes: Vec<VaultNoteSummary>,
    pub locked_notes: Vec<VaultNoteSummary>,
    pub tags: Vec<(String, usize)>,
    pub tasks: Vec<VaultTaskEntry>,
    pub boards: Vec<BoardColumn>,
    pub cal_year: i32,
    pub cal_month: u32,
    pub cal_days: Vec<CalendarDayInfo>,
    pub cal_notes: Vec<VaultNoteSummary>,
    pub cal_selected_day: Option<u32>,
    pub graph: VaultGraph,
    pub graph_hover: Option<usize>,
    pub graph_pan_x: f32,
    pub graph_pan_y: f32,
    pub mindmap: MindMapLayout,
    pub mindmap_hover: Option<usize>,
    pub ink: InkCanvasState,
    pub media: Vec<MediaGalleryItem>,
    pub quick_capture_todo: bool,
    pub related_open: bool,
    pub related: Vec<VaultSearchHit>,
    pub pending_unlock_path: Option<PathBuf>,
    pub pqc_mlkem: bool,
    pub pqc_mldsa: bool,
    pub voice_recording: bool,
    pub voice_secs: u64,
    pub active_note_meta: Option<slate_core::ParsedNote>,
}

#[derive(Clone, Debug, Default)]
pub struct InlinePopupState {
    pub kind: EditorPopupKind,
    pub trigger_byte: usize,
    pub query: String,
    pub selected: usize,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub links: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitMode {
    None,
    SideBySide,
    Diff,
}

#[derive(Clone, Debug)]
pub struct PaletteItem {
    pub id: &'static str,
    pub label: &'static str,
    pub shortcut: &'static str,
}

pub const PALETTE_COMMANDS: &[PaletteItem] = &[
    PaletteItem { id: "vault_toggle", label: "Toggle Vault Studio Sidebar", shortcut: "Ctrl+B" },
    PaletteItem { id: "vault_new", label: "New Vault Note", shortcut: "Ctrl+Alt+N" },
    PaletteItem { id: "quick_capture", label: "Quick Capture to Daily", shortcut: "Ctrl+Alt+Space" },
    PaletteItem { id: "ai_format", label: "Smart Format Markdown", shortcut: "Ctrl+Shift+F" },
    PaletteItem { id: "export_png", label: "Export Note as PNG Card", shortcut: "" },
    PaletteItem { id: "lock_note", label: "Encrypt / Lock Active Note (AES-256-GCM)", shortcut: "" },
    PaletteItem { id: "voice_toggle", label: "Start / Stop Voice Memo", shortcut: "" },
    PaletteItem { id: "vault_tasks", label: "Studio: Tasks Checklist", shortcut: "" },
    PaletteItem { id: "vault_boards", label: "Studio: Boards (Kanban)", shortcut: "" },
    PaletteItem { id: "vault_calendar", label: "Studio: Calendar & Journal", shortcut: "" },
    PaletteItem { id: "vault_graph", label: "Studio: Knowledge Graph", shortcut: "" },
    PaletteItem { id: "vault_mindmap", label: "Studio: Mind Map from Outline", shortcut: "" },
    PaletteItem { id: "vault_sketch", label: "Studio: Vector Ink Sketchpad", shortcut: "" },
    PaletteItem { id: "vault_media", label: "Studio: Media & Sketches Gallery", shortcut: "" },
    PaletteItem { id: "vault_locked", label: "Studio: Locked Notes Vault", shortcut: "" },
    PaletteItem { id: "new_tab", label: "New Tab", shortcut: "Ctrl+N" },
    PaletteItem { id: "new_ghost", label: "New Ephemeral Ghost Tab", shortcut: "Ctrl+Shift+N" },
    PaletteItem { id: "keep_ghost", label: "Save / Keep Ephemeral Tab", shortcut: "Ctrl+S" },
    PaletteItem { id: "open", label: "Open File", shortcut: "Ctrl+O" },
    PaletteItem { id: "save", label: "Save", shortcut: "Ctrl+S" },
    PaletteItem { id: "save_as", label: "Save As", shortcut: "Ctrl+Shift+S" },
    PaletteItem { id: "close_tab", label: "Close Tab", shortcut: "Ctrl+W" },
    PaletteItem { id: "switch_tab", label: "Switch Tab", shortcut: "Ctrl+Shift+A" },
    PaletteItem { id: "split_toggle", label: "Toggle Split View", shortcut: "Ctrl+\\" },
    PaletteItem { id: "diff_toggle", label: "Toggle Compare Diff Split", shortcut: "Alt+D" },
    PaletteItem { id: "find", label: "Find", shortcut: "Ctrl+F" },
    PaletteItem { id: "replace", label: "Replace", shortcut: "Ctrl+H" },
    PaletteItem { id: "goto", label: "Go to Line", shortcut: "Ctrl+G" },
    PaletteItem { id: "history", label: "History Tree", shortcut: "Ctrl+Alt+H" },
    PaletteItem { id: "wrap", label: "Toggle Word Wrap", shortcut: "Alt+Z" },
    PaletteItem { id: "line_nums", label: "Toggle Line Numbers", shortcut: "Ctrl+Alt+L" },
    PaletteItem { id: "clean_md", label: "Toggle Clean Markdown (Hide Markers)", shortcut: "Ctrl+Alt+M" },
    PaletteItem { id: "fold_toggle", label: "Fold / Unfold Block", shortcut: "Ctrl+Shift+[" },
    PaletteItem { id: "fold_all", label: "Fold All Blocks", shortcut: "" },
    PaletteItem { id: "unfold_all", label: "Unfold All Blocks", shortcut: "Ctrl+Shift+]" },
    PaletteItem { id: "bookmark_toggle", label: "Toggle Bookmark", shortcut: "Ctrl+F2" },
    PaletteItem { id: "bookmark_next", label: "Next Bookmark", shortcut: "F2" },
    PaletteItem { id: "macro_record", label: "Record / Stop Macro", shortcut: "Ctrl+Shift+R" },
    PaletteItem { id: "macro_play", label: "Play Macro", shortcut: "Ctrl+Alt+R" },
    PaletteItem { id: "add_cursor_next", label: "Add Next Match Cursor", shortcut: "Ctrl+D" },
    PaletteItem { id: "eol", label: "Switch LF / CRLF", shortcut: "" },
    PaletteItem { id: "theme_graphite", label: "Theme: Graphite", shortcut: "" },
    PaletteItem { id: "theme_paper", label: "Theme: Paper", shortcut: "" },
    PaletteItem { id: "theme_sepia", label: "Theme: Sepia", shortcut: "" },
    PaletteItem { id: "theme_oled", label: "Theme: OLED", shortcut: "" },
    PaletteItem { id: "theme_cycle", label: "Next Theme", shortcut: "Ctrl+Shift+T" },
    PaletteItem { id: "readonly", label: "Toggle Read-Only", shortcut: "" },
    PaletteItem { id: "reload", label: "Reload from Disk", shortcut: "F5" },
    PaletteItem { id: "zoom_in", label: "Zoom In", shortcut: "Ctrl+=" },
    PaletteItem { id: "zoom_out", label: "Zoom Out", shortcut: "Ctrl+-" },
    PaletteItem { id: "zoom_reset", label: "Reset Zoom", shortcut: "Ctrl+0" },
    PaletteItem { id: "shortcuts", label: "Shortcuts", shortcut: "F1" },
];

#[derive(Clone, Debug)]
pub struct TabDoc {
    pub doc_id: String,
    pub path: Option<PathBuf>,
    pub title: String,
    pub engine: TextEngine,
    pub history: HistoryTree,
    pub display: DisplayMap,
    pub cursor: usize,
    pub anchor: usize,
    /// Additional carets `(cursor, anchor)` for multi-cursor & column editing.
    pub extra_carets: Vec<(usize, usize)>,
    pub preferred_x: Option<f32>,
    /// Visual row offset (display rows when DisplayMap is active).
    pub scroll_line: f64,
    pub target_scroll_line: f64,
    pub scroll_x: f32,
    pub line_ending: LineEnding,
    pub has_bom: bool,
    pub read_only: bool,
    pub ephemeral: bool,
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
            display: DisplayMap::new(),
            cursor: 0,
            anchor: 0,
            extra_carets: Vec::new(),
            preferred_x: None,
            scroll_line: 0.0,
            target_scroll_line: 0.0,
            scroll_x: 0.0,
            line_ending: LineEnding::Lf,
            has_bom: false,
            read_only: false,
            ephemeral: false,
            used_mmap: false,
            disk_stamp: None,
            disk_conflict: false,
            revision: 1,
            is_markdown: true,
            log_dirty_pending: false,
            recovery_needs_rewrite: true,
        }
    }

    pub fn new_ephemeral(doc_id: String, title: String) -> Self {
        let mut t = Self::new_empty(doc_id, title);
        t.ephemeral = true;
        t.recovery_needs_rewrite = false;
        t
    }

    #[inline]
    pub fn is_dirty(&self) -> bool {
        if self.ephemeral {
            return !self.engine.is_empty();
        }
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
        self.cursor != self.anchor || self.extra_carets.iter().any(|(c, a)| c != a)
    }

    #[inline]
    pub fn caret_count(&self) -> usize {
        1 + self.extra_carets.len()
    }

    pub fn all_carets(&self) -> Vec<(usize, usize)> {
        let mut all = Vec::with_capacity(1 + self.extra_carets.len());
        all.push((self.cursor, self.anchor));
        all.extend_from_slice(&self.extra_carets);
        all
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

    /// Overwrites in-memory text buffers when closing an ephemeral ghost tab.
    pub fn wipe_ephemeral(&mut self) {
        if self.ephemeral {
            self.engine = TextEngine::new();
            self.history = HistoryTree::new(TextEngine::new(), 0);
            self.extra_carets.clear();
            self.cursor = 0;
            self.anchor = 0;
        }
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
    pub clean_markdown: bool,
    pub macro_recording: bool,
    pub font_size: f32,
    pub active_tab: usize,
    pub split_mode: SplitMode,
    pub split_tab: Option<usize>,
    pub split_ratio: f32,
    pub focused_pane: u8, // 0 = left/primary, 1 = right/split
    pub tab_scroll_idx: usize,
    pub hover_tab: Option<usize>,
    pub hover_tab_close: Option<usize>,
    pub hover_new_tab: bool,
    pub hover_new_ghost: bool,
    pub hover_tab_nav: Option<i8>, // -1 = left arrow, +1 = right arrow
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
    pub vault: VaultUiState,
    pub popup: InlinePopupState,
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
    CleanMd,
    Split,
    History,
    Theme,
    Help,
    RelatedChip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitRegion {
    None,
    DragBar,
    Caption(CaptionBtn),
    VaultToggleBtn,
    TitleCommandPill,
    TitleCaptureBtn,
    TitleThemeBtn,
    TabScrollLeft,
    TabScrollRight,
    Tab(usize),
    TabClose(usize),
    NewTab,
    NewGhostTab,
    EditorPane(u8),
    GutterFold(u8, usize),
    Gutter(u8),
    Splitter,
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
    VaultViewTab(VaultView),
    VaultNewNote,
    VaultSearchBox,
    VaultSearchClear,
    VaultTagChip(usize),
    VaultCard(usize),
    VaultCardPin(usize),
    VaultCardColor(usize),
    VaultCardTrash(usize),
    VaultTaskInput,
    VaultTaskToggle(usize),
    VaultTaskOpen(usize),
    VaultBoardCard(usize, usize),
    VaultBoardMove(usize, usize, i8),
    VaultBoardAdd(usize),
    VaultCalPrev,
    VaultCalNext,
    VaultCalToday,
    VaultCalDay(u32),
    VaultCalNote(usize),
    VaultCalNewEntry,
    VaultGraphNode(usize),
    VaultGraphBg,
    VaultMindMapNode(usize),
    VaultInkCanvas,
    VaultInkTool(u8),
    VaultInkColor(usize),
    VaultInkPaper,
    VaultInkUndo,
    VaultInkClear,
    VaultInkEmbed,
    VaultMediaItem(usize),
    VaultLockedCard(usize),
    VaultVoiceToggle,
    PropBoardCycle,
    PropColorDot(usize),
    PropPinToggle,
    PropLockToggle,
    PropFormatBtn,
    PropMindMapBtn,
    PropVoiceBtn,
    PropExportBtn,
    PropRawToggle,
    PopupRow(usize),
    QuickCaptureTodoToggle,
    QuickCaptureSubmit,
    RelatedPopoverItem(usize),
}

#[derive(Clone, Copy, Debug)]
pub struct PaneRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub gutter_w: f32,
    pub text_x: f32,
    pub text_area_w: f32,
}

impl Default for PaneRect {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 36.0,
            w: 1120.0,
            h: 680.0,
            gutter_w: 54.0,
            text_x: 72.0,
            text_area_w: 1020.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LayoutMetrics {
    pub line_h: f32,
    pub editor_top: f32,
    pub editor_bottom: f32,
    pub editor_h: f32,
    pub visible_lines: usize,
    pub primary: PaneRect,
    pub secondary: Option<PaneRect>,
    pub splitter_x: f32,
    pub scrollbar_x: f32,
    pub scroll_thumb_y: f32,
    pub scroll_thumb_h: f32,
    pub has_scrollbar: bool,
    pub tab_left_start: f32,
    pub tab_overflow: bool,
    pub tab_widths: [f32; 64],
    pub tab_indices: [usize; 64],
    pub tab_count_drawn: usize,
    pub new_tab_x: f32,
    pub new_ghost_x: f32,
    pub history_x: f32,
    pub history_w: f32,
    #[allow(dead_code)]
    pub rail_w: f32,
    pub vault_w: f32,
    pub prop_bar_h: f32,
    pub cmd_pill: [f32; 4],
    pub find_rect: [f32; 4],
}

impl Default for LayoutMetrics {
    fn default() -> Self {
        Self {
            line_h: 21.0,
            editor_top: 40.0,
            editor_bottom: 700.0,
            editor_h: 660.0,
            visible_lines: 30,
            primary: PaneRect::default(),
            secondary: None,
            splitter_x: 0.0,
            scrollbar_x: 1000.0,
            scroll_thumb_y: 40.0,
            scroll_thumb_h: 60.0,
            has_scrollbar: false,
            tab_left_start: 42.0,
            tab_overflow: false,
            tab_widths: [0.0; 64],
            tab_indices: [0; 64],
            tab_count_drawn: 0,
            new_tab_x: 200.0,
            new_ghost_x: 230.0,
            history_x: 800.0,
            history_w: 0.0,
            rail_w: 0.0,
            vault_w: 0.0,
            prop_bar_h: 0.0,
            cmd_pill: [0.0; 4],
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
