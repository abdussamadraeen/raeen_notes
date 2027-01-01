use std::path::PathBuf;

use slate_core::{
    highlight_markdown_line, DisplayMap, HistoryTree, LineEnding, MatchRange, StyleSpan,
    TextEngine,
};

use crate::ink_store::InkCanvasState;
use crate::vault_store::{VaultFolder, VaultNoteSummary, VaultTaskEntry};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    None,
    Find,
    Replace,
    GoToLine,
    Palette,
    Outline,
    Shortcuts,
    TabSwitcher,
    QuickCapture,
    LockNote,
    UnlockNote,
    NewFolder,
    RenameFolder,
    ImageCaption,
    SketchModal,
    ImageLightbox,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PopoverKind {
    #[default]
    None,
    ShareMenu,
    MoveFolder,
    ThemeMenu,
    TablePicker,
    InsertMenu,
    NoteStyle,
    TextStyleMenu,
    ActionOverflow,
    TextColorMenu,
    TemplateMenu,
    BacklinksMenu,
    HistoryMenu,
    VertTabsMenu,
    PdfColorPicker,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatPainterStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub highlight: bool,
    pub text_color: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VaultView {
    #[default]
    AllNotes,
    Folder,
    Pinned,
    Tasks,
    Locked,
    Trash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EditorPopupKind {
    #[default]
    None,
    Slash,
    WikiLink,
}

pub use slate_core::{
    clean_markdown_text, SlashOptionSpec as SlashOption, SLASH_COMMANDS as SLASH_OPTIONS,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageAction {
    EditCaption,
    Small,
    Medium,
    Large,
    Full,
    AlignLeft,
    AlignCenter,
    AlignRight,
    Crop,
    OpenFullscreen,
    Copy,
    Ocr,
    SaveAs,
    Delete,
}

#[derive(Clone, Debug)]
pub struct ImageDragState {
    pub line_idx: usize,
    pub handle: u8,
    pub start_x: f32,
    pub start_y: f32,
    pub start_w: f32,
    pub start_h: f32,
    pub live_w: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextMenuKind {
    None,
    NoteCard(usize),
    FolderRow(usize),
    Editor,
    ImageLine(usize),
    SketchLine(usize, PathBuf),
    TableLine(usize, usize),
    TitleBar(Option<usize>),
}

impl Default for ContextMenuKind {
    fn default() -> Self {
        Self::None
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ContextMenuItem {
    pub label: &'static str,
    pub shortcut: &'static str,
    pub action_id: &'static str,
    pub danger: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ContextMenuState {
    pub open: bool,
    pub x: f32,
    pub y: f32,
    pub kind: ContextMenuKind,
    pub items: Vec<ContextMenuItem>,
}

#[derive(Clone, Debug, Default)]
pub struct VaultUiState {
    pub open: bool,
    pub gallery_mode: bool,
    pub view: VaultView,
    pub active_folder: Option<String>,
    pub folders: Vec<VaultFolder>,
    pub rename_target_folder: Option<String>,
    pub search_query: String,
    pub search_focused: bool,
    pub search_in_folder: bool,
    pub templates: Vec<(String, PathBuf)>,
    pub task_input: String,
    pub task_input_focused: bool,
    pub tag_filter: Option<String>,
    pub folders_scroll: f32,
    pub drawer_scroll: f32,
    pub workspace_scroll: f32,
    pub hover_card: Option<usize>,
    pub hover_folder: Option<usize>,
    pub hover_nav: Option<VaultView>,
    pub notes: Vec<VaultNoteSummary>,
    pub locked_notes: Vec<VaultNoteSummary>,
    pub tags: Vec<(String, usize)>,
    pub tasks: Vec<VaultTaskEntry>,
    pub ink: InkCanvasState,
    pub editing_sketch_path: Option<PathBuf>,
    pub quick_capture_todo: bool,
    pub pending_unlock_path: Option<PathBuf>,
    pub voice_recording: bool,
    pub voice_secs: u64,
    pub active_note_meta: Option<slate_core::ParsedNote>,
    pub lightbox_path: Option<PathBuf>,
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
}

#[derive(Clone, Debug)]
pub struct PaletteItem {
    pub id: &'static str,
    pub label: &'static str,
    pub shortcut: &'static str,
}

pub const TEXT_COLOR_PALETTE: &[(&str, &str)] = &[
    ("Red", "#DC2626"),
    ("Orange", "#EA580C"),
    ("Amber", "#D97706"),
    ("Green", "#16A34A"),
    ("Teal", "#0D9488"),
    ("Blue", "#2563EB"),
    ("Purple", "#7C3AED"),
    ("Slate", "#64748B"),
];

pub const PALETTE_COMMANDS: &[PaletteItem] = &[
    PaletteItem { id: "new_tab", label: "New Standalone Tab", shortcut: "Ctrl+N" },
    PaletteItem { id: "vault_new", label: "New Note", shortcut: "Ctrl+Alt+N" },
    PaletteItem { id: "new_private", label: "New Private Note (Not Saved)", shortcut: "" },
    PaletteItem { id: "quick_capture", label: "Quick Note", shortcut: "Ctrl+Shift+N" },
    PaletteItem { id: "new_folder", label: "New Folder", shortcut: "Ctrl+Shift+F" },
    PaletteItem { id: "vault_toggle", label: "Show / Hide Folders Sidebar", shortcut: "Ctrl+\\" },
    PaletteItem { id: "focus_mode", label: "Focus Mode (Dim Unfocused)", shortcut: "Ctrl+Alt+Z" },
    PaletteItem { id: "toggle_link", label: "Insert / Edit Link", shortcut: "Ctrl+K" },
    PaletteItem { id: "align_left", label: "Align Left", shortcut: "Ctrl+L" },
    PaletteItem { id: "align_center", label: "Align Center", shortcut: "Ctrl+E" },
    PaletteItem { id: "align_right", label: "Align Right", shortcut: "Ctrl+R" },
    PaletteItem { id: "align_justify", label: "Justify Paragraph", shortcut: "Ctrl+Shift+J" },
    PaletteItem { id: "undo", label: "Undo", shortcut: "Ctrl+Z" },
    PaletteItem { id: "redo", label: "Redo", shortcut: "Ctrl+Y" },
    PaletteItem { id: "toggle_underline", label: "Underline", shortcut: "Ctrl+U" },
    PaletteItem { id: "toggle_strike", label: "Strikethrough", shortcut: "Ctrl+Shift+X" },
    PaletteItem { id: "text_color", label: "Text Color…", shortcut: "" },
    PaletteItem { id: "indent", label: "Indent Line / List", shortcut: "Tab" },
    PaletteItem { id: "outdent", label: "Outdent Line / List", shortcut: "Shift+Tab" },
    PaletteItem { id: "clear_format", label: "Clear Inline Formatting", shortcut: "" },
    PaletteItem { id: "smart_format", label: "Smart Format Note", shortcut: "Alt+Shift+F" },
    PaletteItem { id: "daily_note", label: "Open Today's Daily Note", shortcut: "Ctrl+Alt+T" },
    PaletteItem { id: "rollover_tasks", label: "Rollover Unfinished Tasks to Today", shortcut: "" },
    PaletteItem { id: "new_from_template", label: "New Note from Template…", shortcut: "" },
    PaletteItem { id: "ocr_image", label: "Extract Text from Selected Image (OCR)", shortcut: "" },
    PaletteItem { id: "format_painter", label: "Format Painter (Copy / Apply Style)", shortcut: "Alt+Shift+C" },
    PaletteItem { id: "paste_as_table", label: "Paste Spreadsheet / CSV as Table", shortcut: "" },
    PaletteItem { id: "copy_action_items", label: "Copy Meeting Action Items Summary", shortcut: "" },
    PaletteItem { id: "backlinks", label: "Show Backlinks (Notes Linking Here)", shortcut: "Ctrl+Shift+B" },
    PaletteItem { id: "history_timeline", label: "Version History Timeline", shortcut: "Alt+H" },
    PaletteItem { id: "print_note", label: "Print Note…", shortcut: "Ctrl+Shift+P" },
    PaletteItem { id: "reading_mode", label: "Toggle Reading Mode", shortcut: "F11" },
    PaletteItem { id: "line_spacing_cycle", label: "Cycle Line Spacing (Compact / Normal / Relaxed)", shortcut: "" },
    PaletteItem { id: "insert_image", label: "Insert Photo…", shortcut: "" },
    PaletteItem { id: "import_pdf", label: "Import PDF as Note…", shortcut: "" },
    PaletteItem { id: "insert_table", label: "Insert Table (3×3)", shortcut: "" },
    PaletteItem { id: "sticky_note", label: "Insert Sticky Note", shortcut: "" },
    PaletteItem { id: "page_style", label: "Note Style: Blank / Ruled / Grid / Dots", shortcut: "" },
    PaletteItem { id: "tpl_meeting", label: "Template: Meeting Notes", shortcut: "" },
    PaletteItem { id: "tpl_brief", label: "Template: Project Brief", shortcut: "" },
    PaletteItem { id: "open_sketch", label: "Draw Sketch", shortcut: "" },
    PaletteItem { id: "voice_toggle", label: "Start / Stop Voice Recording", shortcut: "" },
    PaletteItem { id: "export_pdf", label: "Export as PDF…", shortcut: "" },
    PaletteItem { id: "share_menu", label: "Share / Export Note", shortcut: "" },
    PaletteItem { id: "lock_note", label: "Lock / Unlock Note", shortcut: "" },
    PaletteItem { id: "clean_md", label: "Toggle Rich Clean / Markdown Source", shortcut: "Ctrl+Alt+M" },
    PaletteItem { id: "outline", label: "Go to Heading / Outline", shortcut: "Ctrl+Shift+O" },
    PaletteItem { id: "comment", label: "Toggle Line / Block Comment", shortcut: "Ctrl+/" },
    PaletteItem { id: "join_lines", label: "Join Selected Lines", shortcut: "Ctrl+J" },
    PaletteItem { id: "expand_sel", label: "Expand Selection", shortcut: "Alt+Shift+E" },
    PaletteItem { id: "toggle_fold", label: "Fold / Unfold Section", shortcut: "Ctrl+Shift+[" },
    PaletteItem { id: "unfold_all", label: "Unfold All Sections", shortcut: "" },
    PaletteItem { id: "sort_asc", label: "Sort Lines Ascending (A-Z)", shortcut: "" },
    PaletteItem { id: "sort_desc", label: "Sort Lines Descending (Z-A)", shortcut: "" },
    PaletteItem { id: "dedup_lines", label: "Remove Duplicate Lines", shortcut: "" },
    PaletteItem { id: "trim_ws", label: "Trim Trailing Whitespace", shortcut: "" },
    PaletteItem { id: "case_upper", label: "Transform to UPPERCASE", shortcut: "" },
    PaletteItem { id: "case_lower", label: "Transform to lowercase", shortcut: "" },
    PaletteItem { id: "case_title", label: "Transform to Title Case", shortcut: "" },
    PaletteItem { id: "find", label: "Find in Note", shortcut: "Ctrl+F" },
    PaletteItem { id: "replace", label: "Find & Replace", shortcut: "Ctrl+H" },
    PaletteItem { id: "vault_tasks", label: "View Tasks", shortcut: "" },
    PaletteItem { id: "open", label: "Open File from Disk…", shortcut: "Ctrl+O" },
    PaletteItem { id: "save", label: "Save", shortcut: "Ctrl+S" },
    PaletteItem { id: "save_as", label: "Save As…", shortcut: "Ctrl+Shift+S" },
    PaletteItem { id: "toggle_split", label: "Toggle Split View", shortcut: "Ctrl+Alt+S" },
    PaletteItem { id: "vertical_tabs", label: "Toggle Vertical Tabs", shortcut: "Ctrl+Alt+V" },
    PaletteItem { id: "reopen_closed", label: "Reopen Recently Closed Tab", shortcut: "" },
    PaletteItem { id: "switch_tab", label: "Switch Open Tabs", shortcut: "Ctrl+Shift+A" },
    PaletteItem { id: "close_tab", label: "Close Tab", shortcut: "Ctrl+W" },
    PaletteItem { id: "theme_paper", label: "Theme: Paper", shortcut: "" },
    PaletteItem { id: "theme_sepia", label: "Theme: Sepia", shortcut: "" },
    PaletteItem { id: "theme_mint", label: "Theme: Mint", shortcut: "" },
    PaletteItem { id: "theme_blush", label: "Theme: Sakura", shortcut: "" },
    PaletteItem { id: "theme_sandstone", label: "Theme: Sand", shortcut: "" },
    PaletteItem { id: "theme_graphite", label: "Theme: Graphite", shortcut: "" },
    PaletteItem { id: "theme_midnight", label: "Theme: Midnight", shortcut: "" },
    PaletteItem { id: "theme_everforest", label: "Theme: Forest", shortcut: "" },
    PaletteItem { id: "theme_rosepine", label: "Theme: Rose", shortcut: "" },
    PaletteItem { id: "theme_oled", label: "Theme: OLED", shortcut: "" },
    PaletteItem { id: "theme_cycle", label: "Switch Theme", shortcut: "Ctrl+Shift+T" },
    PaletteItem { id: "wrap", label: "Toggle Word Wrap", shortcut: "Alt+Z" },
    PaletteItem { id: "line_nums", label: "Toggle Line Numbers", shortcut: "Ctrl+Alt+L" },
    PaletteItem { id: "zoom_in", label: "Zoom In", shortcut: "Ctrl+=" },
    PaletteItem { id: "zoom_out", label: "Zoom Out", shortcut: "Ctrl+-" },
    PaletteItem { id: "zoom_reset", label: "Reset Zoom", shortcut: "Ctrl+0" },
    PaletteItem { id: "shortcuts", label: "Keyboard Shortcuts", shortcut: "F1" },
    PaletteItem { id: "exit_app", label: "Exit Raeen Notes", shortcut: "" },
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
    pub extra_carets: Vec<(usize, usize)>,
    pub cursor_undo_stack: Vec<(usize, usize)>,
    pub preferred_x: Option<f32>,
    /// Legacy/source row scroll + smooth pixel scroll for exact layout synchronization.
    pub scroll_line: f64,
    pub target_scroll_line: f64,
    pub scroll_px: f64,
    pub target_scroll_px: f64,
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
    pub view_source: bool,
    pub pdf: Option<crate::pdf_viewer::PdfTabState>,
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
            cursor_undo_stack: Vec::new(),
            preferred_x: None,
            scroll_line: 0.0,
            target_scroll_line: 0.0,
            scroll_px: 0.0,
            target_scroll_px: 0.0,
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
            view_source: false,
            pdf: None,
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
        if self.pdf.as_ref().is_some_and(|p| p.has_unsaved_edits()) {
            return true;
        }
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
            self.is_markdown = matches!(ext.as_str(), "md" | "markdown" | "mdx" | "")
                || (self.is_markdown && ext == "txt");
        }
    }

    pub fn human_line_col(&self) -> (usize, usize) {
        let (line, col_bytes) = self.engine.byte_to_line_col(self.cursor);
        let line_start = self.engine.line_start_byte(line);
        let prefix = self.engine.slice_bytes(line_start, line_start + col_bytes);
        let chars = String::from_utf8_lossy(&prefix).chars().count();
        (line + 1, chars + 1)
    }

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
    pub whole_word: bool,
    pub regex: bool,
    pub preserve_case: bool,
    pub find_origin: Option<usize>,
    pub matches: Vec<MatchRange>,
    pub active_match: Option<usize>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ClosedTabEntry {
    pub title: String,
    pub path: Option<PathBuf>,
    pub text: Option<String>,
    pub closed_ms: u64,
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
    pub page_style: String,
    pub sheet_tint: String,
    pub line_spacing: f32,
    pub reading_mode: bool,
    pub font_size: f32,
    pub active_tab: usize,
    pub vertical_tabs: bool,
    pub vtabs_pinned: bool,
    pub vtabs_hover: bool,
    pub vtabs_scroll: f32,
    pub recently_closed: Vec<ClosedTabEntry>,
    pub split_mode: SplitMode,
    pub split_tab: Option<usize>,
    pub split_ratio: f32,
    pub focused_pane: u8,
    pub tab_scroll_idx: usize,
    pub hover_tab: Option<usize>,
    pub hover_tab_close: Option<usize>,
    pub hover_new_tab: bool,
    pub hover_tab_nav: Option<i8>,
    pub hover_caption: Option<CaptionBtn>,
    pub hover_scroll: bool,
    pub dragging_scroll: bool,
    pub hover_status: Option<StatusAction>,
    pub overlay: OverlayKind,
    pub popover: PopoverKind,
    pub hover_region: HitRegion,
    pub table_pick: (usize, usize),
    pub hover_tooltip: Option<(&'static str, f32, f32)>,
    pub editing_caption_line: Option<usize>,
    pub overlay_input: String,
    pub palette_selected: usize,
    pub find: FindState,
    pub toast: Option<(String, f32)>,
    pub vault: VaultUiState,
    pub popup: InlinePopupState,
    pub selected_media_line: Option<usize>,
    pub image_resize: Option<ImageDragState>,
    pub lightbox_line: Option<usize>,
    pub lightbox_crop_mode: bool,
    pub lightbox_crop: [f32; 4],
    pub move_folder_scroll: usize,
    pub context_menu: ContextMenuState,
    pub pending_bold: bool,
    pub pending_italic: bool,
    pub pending_underline: bool,
    pub pending_strike: bool,
    pub pending_highlight: bool,
    pub pending_text_color: Option<String>,
    pub format_painter: Option<FormatPainterStyle>,
    pub backlinks: Vec<crate::vault_store::VaultBacklink>,
    pub history_entries: Vec<slate_core::HistoryEntry>,
    pub focus_mode: bool,
    pub selecting: bool,
    pub hover_sel_btn: Option<u8>,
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
    Theme,
    Help,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitRegion {
    None,
    DragBar,
    Caption(CaptionBtn),
    VaultToggleBtn,
    TitleCommandPill,
    TitleSplitBtn,
    TitleShareBtn,
    TitleThemeBtn,
    TabScrollLeft,
    TabScrollRight,
    VertTabsMenuBtn,
    VertTabsPin,
    VertTabsTurnOff,
    VertTabsSearch,
    ReopenClosedTab(usize),
    VertTabsBg,
    Tab(usize),
    TabClose(usize),
    NewTab,
    EditorPane(u8),
    Gutter(u8),
    GutterFold(usize),
    StickyHeading(usize),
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
    FindWord,
    FindRegex,
    FindPreserveCase,
    FindClose,
    FindReplaceOne,
    FindReplaceAll,
    PaletteRow(usize),
    OverlayBody,
    // Pane 1: Folders & Navigation
    VaultDailyNote,
    VaultNavView(VaultView),
    VaultGalleryToggle,
    VaultImportPdf,
    VaultFolderRow(usize),
    VaultFolderNew,
    VaultFolderRename(usize),
    VaultFolderDelete(usize),
    VaultTagChip(usize),
    VaultEmptyTrash,
    // Pane 2: Note List
    VaultNewNote,
    VaultSearchBox,
    VaultSearchClear,
    VaultSearchScopeToggle,
    VaultCard(usize),
    VaultCardPin(usize),
    VaultCardTrash(usize),
    // Tasks view
    VaultTaskInput,
    VaultTaskToggle(usize),
    VaultTaskOpen(usize),
    // Clean Formatting & Action Toolbar
    FmtUndo,
    FmtRedo,
    FmtTextStyleBtn,
    TextStyleOption(u8),
    FmtBold,
    FmtItalic,
    FmtUnderline,
    FmtStrike,
    FmtHighlight,
    FmtTextColor,
    FmtClearFormat,
    FmtFormatPainter,
    FmtAlignLeft,
    FmtAlignCenter,
    FmtAlignRight,
    FmtAlignJustify,
    FmtBullet,
    FmtNumbered,
    FmtChecklist,
    FmtOutdent,
    FmtIndent,
    FmtQuote,
    FmtTable,
    FmtDivider,
    FmtSmartFormat,
    FmtInsertBtn,
    ActionOverflowBtn,
    ActionOverflowItem(u8),
    TextColorOption(usize),
    TemplateOption(usize),
    BacklinkOption(usize),
    HistoryOption(u64),
    NoteFontDown,
    NoteFontUp,
    NoteLineSpacing(u8),
    SharePrint,
    ShareBacklinks,
    ShareHistory,
    InsertOption(u8),
    StyleTemplate(u8),
    StyleTint(u8),
    FmtNoteStyle,
    FmtFolderBtn,
    FmtPinBtn,
    FmtLockBtn,
    FmtSourceBtn,
    // Popovers, Context Menu & Modals
    ThemeOption(usize),
    TableGridPick(usize, usize),
    ShareExportPdf,
    ShareCopyImage,
    ShareSaveImage,
    ShareSaveDoc,
    ShareCopyText,
    ContextMenuRow(usize),
    MoveFolderItem(usize), // usize::MAX = Root (All Notes)
    VaultInkCanvas,
    VaultInkTool(u8),
    VaultInkColor(usize),
    VaultInkRecentColor(usize),
    VaultInkColorToggle,
    VaultInkSvSquare,
    VaultInkHueBar,
    VaultInkSizeSlider,
    VaultInkOpacitySlider,
    VaultInkShapeToggle,
    VaultInkPaper,
    VaultInkSpectrum,
    VaultInkSelectionDelete,
    VaultInkUndo,
    VaultInkRedo,
    VaultInkClear,
    VaultInkCancel,
    VaultInkEmbed,
    LightboxCopy,
    LightboxSave,
    LightboxCropToggle,
    LightboxCropApply,
    LightboxCropReset,
    LightboxClose,
    ModalCancel,
    SplitPaneClose,
    SplitPaneFocus,
    PopupRow(usize),
    QuickCaptureSubmit,
    QuickCaptureTodoToggle,
    // Native Live PDF Toolbar & Canvas (zero PNGs!)
    PdfTool(u8),
    PdfColor(usize),
    PdfRecentColor(usize),
    PdfCustomColor,
    PdfSvSquare,
    PdfHueBar,
    PdfOpacityBar,
    PdfPickerSwatch(usize),
    PdfSizeSlider,
    PdfShapeToggle,
    PdfUndo,
    PdfRedo,
    PdfClearPage,
    PdfPrevPage,
    PdfNextPage,
    PdfZoomOut,
    PdfZoomIn,
    PdfOcrPage,
    PdfSaveAnnotated,
    PdfRotatePage,
    PdfThumbToggle,
    PdfThumbPage(u32),
    PdfSearchToggle,
    PdfSearchInput,
    PdfSearchPrev,
    PdfSearchNext,
    PdfSearchClose,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PaneRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub gutter_w: f32,
    pub text_x: f32,
    pub text_area_w: f32,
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
    pub show_tabs: bool,
    pub show_status_bar: bool,
    pub tab_left_start: f32,
    pub tab_overflow: bool,
    pub tab_widths: [f32; 64],
    pub tab_indices: [usize; 64],
    pub tab_count_drawn: usize,
    pub new_tab_x: f32,
    pub vtabs_w: f32,
    pub folders_w: f32,
    pub list_w: f32,
    pub vault_w: f32,
    pub action_bar_h: f32,
    pub cmd_pill: [f32; 4],
    pub split_btn: [f32; 4],
    pub share_btn: [f32; 4],
    pub theme_btn: [f32; 4],
    pub text_style_btn: [f32; 4],
    pub text_color_btn: [f32; 4],
    pub folder_btn: [f32; 4],
    pub table_btn: [f32; 4],
    pub insert_btn: [f32; 4],
    pub style_btn: [f32; 4],
    pub overflow_btn: [f32; 4],
    pub find_rect: [f32; 4],
}

impl LayoutMetrics {
    #[inline]
    pub fn pdf_pane(&self, width: f32) -> PaneRect {
        PaneRect {
            x: self.primary.x,
            y: self.editor_top,
            w: (width - self.primary.x).max(120.0),
            h: self.editor_h,
            gutter_w: 0.0,
            text_x: self.primary.x,
            text_area_w: (width - self.primary.x).max(120.0),
        }
    }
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
            scrollbar_x: 0.0,
            scroll_thumb_y: 0.0,
            scroll_thumb_h: 40.0,
            has_scrollbar: false,
            show_tabs: false,
            show_status_bar: false,
            tab_left_start: 44.0,
            tab_overflow: false,
            tab_widths: [0.0; 64],
            tab_indices: [0; 64],
            tab_count_drawn: 0,
            new_tab_x: 220.0,
            vtabs_w: 0.0,
            folders_w: 196.0,
            list_w: 258.0,
            vault_w: 0.0,
            action_bar_h: 38.0,
            cmd_pill: [0.0; 4],
            split_btn: [0.0; 4],
            share_btn: [0.0; 4],
            theme_btn: [0.0; 4],
            text_style_btn: [0.0; 4],
            text_color_btn: [0.0; 4],
            folder_btn: [0.0; 4],
            table_btn: [0.0; 4],
            insert_btn: [0.0; 4],
            style_btn: [0.0; 4],
            overflow_btn: [0.0; 4],
            find_rect: [0.0; 4],
        }
    }
}

pub fn filter_palette_scored(query: &str) -> Vec<(&'static PaletteItem, Vec<usize>)> {
    let q = query.trim();
    if q.is_empty() {
        return PALETTE_COMMANDS.iter().map(|item| (item, Vec::new())).collect();
    }
    let mut scored: Vec<(i32, usize, &'static PaletteItem, Vec<usize>)> = PALETTE_COMMANDS
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            slate_core::fuzzy_match_utf16(q, item.label).map(|(sc, idxs)| (sc, idx, item, idxs))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, item, idxs)| (item, idxs)).collect()
}

pub fn filter_palette(query: &str) -> Vec<&'static PaletteItem> {
    filter_palette_scored(query).into_iter().map(|(item, _)| item).collect()
}

pub fn is_line_in_fence(engine: &TextEngine, target_line: usize) -> bool {
    let mut fence = false;
    let check_from = target_line.saturating_sub(256);
    for l in check_from..target_line {
        let (head, _) = engine.line_text_bounded(l, 16);
        let t = head.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = !fence;
        }
    }
    fence
}

pub fn md_spans_for_line(line: &str, in_fence: bool) -> Vec<StyleSpan> {
    highlight_markdown_line(line, in_fence)
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untitled_tab_preserves_title_and_palette_has_sticky_and_split() {
        let mut t = TabDoc::new_empty("tab-123".to_owned(), "Untitled".to_owned());
        assert!(!t.ephemeral);
        assert!(t.recovery_needs_rewrite);
        assert_eq!(t.display_title(), "Untitled");
        t.refresh_title();
        assert_eq!(t.display_title(), "Untitled");
        assert!(filter_palette("new tab").iter().any(|p| p.id == "new_tab"));
        assert!(filter_palette("split").iter().any(|p| p.id == "toggle_split"));
        assert!(filter_palette("sticky").iter().any(|p| p.id == "sticky_note"));
        assert!(!PALETTE_COMMANDS.iter().any(|p| p.id == "sticky_desktop"));
        assert!(filter_palette("align center").iter().any(|p| p.id == "align_center"));
        assert_eq!(TEXT_COLOR_PALETTE.len(), 8);
        for req in [
            "undo",
            "redo",
            "toggle_underline",
            "toggle_strike",
            "text_color",
            "indent",
            "outdent",
            "smart_format",
            "daily_note",
            "rollover_tasks",
            "new_from_template",
            "ocr_image",
            "format_painter",
            "paste_as_table",
            "copy_action_items",
            "backlinks",
            "history_timeline",
            "print_note",
            "reading_mode",
            "line_spacing_cycle",
        ] {
            assert!(
                PALETTE_COMMANDS.iter().any(|p| p.id == req),
                "missing app palette command: {req}"
            );
        }
    }

    #[test]
    fn palette_ink_and_session_regressions() {
        use crate::ink_store::{InkCanvasState, PaperStyle};
        use crate::storage_dir::{SessionState, SessionTab};

        // Temp/scratch removal & unique palette command IDs
        assert!(!PALETTE_COMMANDS.iter().any(|p| p.id == "new_scratch"));
        let mut ids = std::collections::BTreeSet::new();
        for p in PALETTE_COMMANDS {
            assert!(ids.insert(p.id), "duplicate palette id: {}", p.id);
        }

        // Ink recolor drag should snapshot undo only once until end_recolor_drag()
        let mut ink = InkCanvasState::default();
        ink.begin_stroke(10.0, 10.0);
        ink.push_point(32.0, 18.0);
        ink.push_point(56.0, 26.0);
        ink.end_stroke();
        assert_eq!(ink.strokes.len(), 1);
        let base_undo = ink.undo_stack.len();

        ink.selected_strokes = vec![0];
        ink.set_hsv(120.0, 0.85, 0.90);
        ink.set_hsv(140.0, 0.85, 0.90);
        ink.set_hsv(160.0, 0.85, 0.90);
        assert!(ink.recolor_snapshotted);
        assert_eq!(ink.undo_stack.len(), base_undo + 1);
        ink.end_recolor_drag();
        assert!(!ink.recolor_snapshotted);

        // Switching/reloading notes clears stale ink undo/redo/selection state
        ink.load_fresh(Vec::new(), PaperStyle::Blank);
        assert!(ink.strokes.is_empty());
        assert!(ink.undo_stack.is_empty());
        assert!(ink.redo_stack.is_empty());
        assert!(ink.selected_strokes.is_empty());
        assert!(!ink.recolor_snapshotted);

        // SessionState roundtrip preserves scroll_px, view_source, and split pane metadata
        let dir = std::env::temp_dir().join(format!("slate_session_reg_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("session.json");
        let saved = SessionState {
            active_index: 1,
            split_mode: 2,
            split_tab: Some(0),
            split_ratio: 0.38,
            tabs: vec![
                SessionTab {
                    doc_id: "doc-a".to_owned(),
                    path: Some("C:\\Notes\\a.md".to_owned()),
                    cursor: 12,
                    scroll_line: 3.0,
                    scroll_px: 142.5,
                    view_source: true,
                    dirty: false,
                },
                SessionTab {
                    doc_id: "doc-b".to_owned(),
                    path: None,
                    cursor: 0,
                    scroll_line: 0.0,
                    scroll_px: 0.0,
                    view_source: false,
                    dirty: true,
                },
            ],
        };
        saved.save(&file);
        let loaded = SessionState::load(&file);
        assert_eq!(loaded.active_index, 1);
        assert_eq!(loaded.split_mode, 2);
        assert_eq!(loaded.split_tab, Some(0));
        assert!((loaded.split_ratio - 0.38).abs() < 0.001);
        assert_eq!(loaded.tabs.len(), 2);
        assert!((loaded.tabs[0].scroll_px - 142.5).abs() < 0.01);
        assert!(loaded.tabs[0].view_source);
        assert!(!loaded.tabs[1].view_source);
        let _ = std::fs::remove_dir_all(&dir);

        // New HitRegion / Popover / ImageAction variants are wired
        let _ = (
            ImageAction::AlignRight,
            ImageAction::Crop,
            PopoverKind::ActionOverflow,
            ContextMenuKind::SketchLine,
            HitRegion::ModalCancel,
            HitRegion::SplitPaneClose,
        );
    }
}
