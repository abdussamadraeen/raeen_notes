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
    Shortcuts,
    TabSwitcher,
    QuickCapture,
    LockNote,
    UnlockNote,
    NewFolder,
    RenameFolder,
    SketchModal,
    ImageLightbox,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PopoverKind {
    #[default]
    None,
    ShareMenu,
    MoveFolder,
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

#[derive(Clone, Debug)]
pub struct SlashOption {
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
}

pub const SLASH_OPTIONS: &[SlashOption] = &[
    SlashOption { id: "h1", label: "Title Heading", hint: "Large" },
    SlashOption { id: "h2", label: "Section Heading", hint: "Medium" },
    SlashOption { id: "task", label: "Checklist Item", hint: "To-do" },
    SlashOption { id: "bullet", label: "Bullet List", hint: "List" },
    SlashOption { id: "num", label: "Numbered List", hint: "1. 2. 3." },
    SlashOption { id: "table", label: "Table (3×3)", hint: "Grid" },
    SlashOption { id: "quote", label: "Quote", hint: "Indent" },
    SlashOption { id: "code", label: "Code Block", hint: "Monospace" },
    SlashOption { id: "callout", label: "Callout Box", hint: "Highlight" },
    SlashOption { id: "divider", label: "Divider Line", hint: "Separator" },
    SlashOption { id: "image", label: "Insert Photo…", hint: "Image" },
    SlashOption { id: "sketch", label: "Draw Sketch", hint: "Freehand" },
    SlashOption { id: "meeting", label: "Meeting Notes Template", hint: "Template" },
    SlashOption { id: "brief", label: "Project Brief Template", hint: "Template" },
    SlashOption { id: "today", label: "Today's Date", hint: "Date" },
    SlashOption { id: "wikilink", label: "Link to Note", hint: "[[Note]]" },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageAction {
    Small,
    Medium,
    Large,
    Full,
    AlignLeft,
    AlignCenter,
    Copy,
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
    pub view: VaultView,
    pub active_folder: Option<String>,
    pub folders: Vec<VaultFolder>,
    pub rename_target_folder: Option<String>,
    pub search_query: String,
    pub search_focused: bool,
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

pub const PALETTE_COMMANDS: &[PaletteItem] = &[
    PaletteItem { id: "vault_new", label: "New Note", shortcut: "Ctrl+N" },
    PaletteItem { id: "new_folder", label: "New Folder", shortcut: "Ctrl+Shift+F" },
    PaletteItem { id: "vault_toggle", label: "Show / Hide Folders Sidebar", shortcut: "Ctrl+\\" },
    PaletteItem { id: "quick_capture", label: "Quick Note", shortcut: "Ctrl+Alt+Space" },
    PaletteItem { id: "insert_image", label: "Insert Photo…", shortcut: "" },
    PaletteItem { id: "insert_table", label: "Insert Table (3×3)", shortcut: "" },
    PaletteItem { id: "tpl_meeting", label: "Template: Meeting Notes", shortcut: "" },
    PaletteItem { id: "tpl_brief", label: "Template: Project Brief", shortcut: "" },
    PaletteItem { id: "open_sketch", label: "Draw Sketch", shortcut: "" },
    PaletteItem { id: "voice_toggle", label: "Start / Stop Voice Recording", shortcut: "" },
    PaletteItem { id: "export_pdf", label: "Export as PDF…", shortcut: "" },
    PaletteItem { id: "share_menu", label: "Share / Export Note", shortcut: "" },
    PaletteItem { id: "lock_note", label: "Lock / Unlock Note", shortcut: "" },
    PaletteItem { id: "clean_md", label: "Toggle Rich Clean / Markdown Source", shortcut: "Ctrl+Alt+M" },
    PaletteItem { id: "find", label: "Find in Note", shortcut: "Ctrl+F" },
    PaletteItem { id: "replace", label: "Find & Replace", shortcut: "Ctrl+H" },
    PaletteItem { id: "vault_tasks", label: "View Tasks", shortcut: "" },
    PaletteItem { id: "open", label: "Open File from Disk…", shortcut: "Ctrl+O" },
    PaletteItem { id: "save", label: "Save", shortcut: "Ctrl+S" },
    PaletteItem { id: "save_as", label: "Save As…", shortcut: "Ctrl+Shift+S" },
    PaletteItem { id: "new_tab", label: "New Standalone Tab", shortcut: "" },
    PaletteItem { id: "switch_tab", label: "Switch Open Tabs", shortcut: "Ctrl+Shift+A" },
    PaletteItem { id: "close_tab", label: "Close Tab", shortcut: "Ctrl+W" },
    PaletteItem { id: "theme_paper", label: "Light Theme (Paper)", shortcut: "" },
    PaletteItem { id: "theme_sepia", label: "Warm Theme (Sepia)", shortcut: "" },
    PaletteItem { id: "theme_graphite", label: "Dark Theme (Graphite)", shortcut: "" },
    PaletteItem { id: "theme_oled", label: "Black Theme (OLED)", shortcut: "" },
    PaletteItem { id: "theme_cycle", label: "Switch Theme", shortcut: "Ctrl+Shift+T" },
    PaletteItem { id: "wrap", label: "Toggle Word Wrap", shortcut: "Alt+Z" },
    PaletteItem { id: "line_nums", label: "Toggle Line Numbers", shortcut: "Ctrl+Alt+L" },
    PaletteItem { id: "zoom_in", label: "Zoom In", shortcut: "Ctrl+=" },
    PaletteItem { id: "zoom_out", label: "Zoom Out", shortcut: "Ctrl+-" },
    PaletteItem { id: "zoom_reset", label: "Reset Zoom", shortcut: "Ctrl+0" },
    PaletteItem { id: "shortcuts", label: "Keyboard Shortcuts", shortcut: "F1" },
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
            self.is_markdown = matches!(ext.as_str(), "md" | "markdown" | "");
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
    pub font_size: f32,
    pub active_tab: usize,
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
    pub overlay_input: String,
    pub palette_selected: usize,
    pub find: FindState,
    pub toast: Option<(String, f32)>,
    pub vault: VaultUiState,
    pub popup: InlinePopupState,
    pub selected_media_line: Option<usize>,
    pub image_resize: Option<ImageDragState>,
    pub context_menu: ContextMenuState,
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
    TitleShareBtn,
    TitleThemeBtn,
    TabScrollLeft,
    Tab(usize),
    TabClose(usize),
    NewTab,
    EditorPane(u8),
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
    OverlayBody,
    // Pane 1: Folders & Navigation
    VaultNavView(VaultView),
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
    VaultCard(usize),
    VaultCardPin(usize),
    VaultCardTrash(usize),
    // Tasks view
    VaultTaskInput,
    VaultTaskToggle(usize),
    VaultTaskOpen(usize),
    // Clean Formatting & Action Toolbar
    FmtH1,
    FmtH2,
    FmtBold,
    FmtItalic,
    FmtBullet,
    FmtNumbered,
    FmtChecklist,
    FmtQuote,
    FmtTable,
    FmtDivider,
    FmtPhoto,
    FmtSketch,
    FmtVoice,
    FmtFolderBtn,
    FmtPinBtn,
    FmtLockBtn,
    FmtSourceBtn,
    // Popovers, Context Menu & Modals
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
    VaultInkPaper,
    VaultInkUndo,
    VaultInkClear,
    VaultInkCancel,
    VaultInkEmbed,
    LightboxCopy,
    LightboxSave,
    LightboxClose,
    PopupRow(usize),
    QuickCaptureSubmit,
    QuickCaptureTodoToggle,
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
    pub folders_w: f32,
    pub list_w: f32,
    pub vault_w: f32,
    pub action_bar_h: f32,
    pub cmd_pill: [f32; 4],
    pub share_btn: [f32; 4],
    pub theme_btn: [f32; 4],
    pub folder_btn: [f32; 4],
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
            folders_w: 196.0,
            list_w: 258.0,
            vault_w: 0.0,
            action_bar_h: 38.0,
            cmd_pill: [0.0; 4],
            share_btn: [0.0; 4],
            theme_btn: [0.0; 4],
            folder_btn: [0.0; 4],
            find_rect: [0.0; 4],
        }
    }
}

pub fn filter_palette(query: &str) -> Vec<&'static PaletteItem> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return PALETTE_COMMANDS.iter().collect();
    }
    let mut scored: Vec<(i32, &'static PaletteItem)> = PALETTE_COMMANDS
        .iter()
        .filter_map(|item| {
            let low = item.label.to_ascii_lowercase();
            if low.starts_with(&q) {
                Some((0, item))
            } else if low.contains(&q) {
                Some((1, item))
            } else {
                None
            }
        })
        .collect();
    scored.sort_by_key(|x| x.0);
    scored.into_iter().map(|x| x.1).collect()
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

/// Strips inline Markdown tokens (`**bold**`, `*italic*`, `` `code` ``, `[label](url)`,
/// `[[note]]`) into crisp human-readable text for previews, tasks, and share cards.
pub fn clean_markdown_text(raw: &str, strip_leading_markers: bool) -> String {
    let mut s = raw.trim().to_owned();
    if strip_leading_markers {
        loop {
            let trimmed = s.trim_start();
            if let Some(rest) = trimmed
                .strip_prefix("- [x] ")
                .or_else(|| trimmed.strip_prefix("- [X] "))
                .or_else(|| trimmed.strip_prefix("- [ ] "))
                .or_else(|| trimmed.strip_prefix("> [!NOTE] "))
                .or_else(|| trimmed.strip_prefix("> [!TIP] "))
                .or_else(|| trimmed.strip_prefix("> [!WARNING] "))
                .or_else(|| trimmed.strip_prefix("> [!CAUTION] "))
                .or_else(|| trimmed.strip_prefix("- "))
                .or_else(|| trimmed.strip_prefix("* "))
                .or_else(|| trimmed.strip_prefix("> "))
            {
                s = rest.to_owned();
                continue;
            }
            if trimmed.starts_with('#') {
                let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
                if hashes > 0 && trimmed.as_bytes().get(hashes) == Some(&b' ') {
                    s = trimmed[hashes + 1..].to_owned();
                    continue;
                }
            }
            break;
        }
    }

    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"![") {
            if let Some(mid) = s[i + 2..].find("](") {
                if let Some(end) = s[i + 4 + mid..].find(')') {
                    i += 4 + mid + end + 1;
                    continue;
                }
            }
        }
        if bytes[i..].starts_with(b"[[") {
            if let Some(end) = s[i + 2..].find("]]") {
                out.push_str(&s[i + 2..i + 2 + end]);
                i += 4 + end;
                continue;
            }
        }
        if bytes[i] == b'[' {
            if let Some(mid) = s[i + 1..].find("](") {
                let url_start = i + 1 + mid + 2;
                if let Some(end) = s[url_start..].find(')') {
                    out.push_str(&s[i + 1..i + 1 + mid]);
                    i = url_start + end + 1;
                    continue;
                }
            }
        }
        if bytes[i..].starts_with(b"**")
            || bytes[i..].starts_with(b"__")
            || bytes[i..].starts_with(b"==")
            || bytes[i..].starts_with(b"~~")
        {
            i += 2;
            continue;
        }
        if bytes[i] == b'`' {
            i += 1;
            continue;
        }
        if bytes[i] == b'*'
            && bytes.get(i + 1).copied().map(|b| b != b' ' && b != b'*').unwrap_or(false)
        {
            if let Some(end) = s[i + 1..].find('*') {
                out.push_str(&s[i + 1..i + 1 + end]);
                i += 2 + end;
                continue;
            }
        }
        if let Some(ch) = s[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
