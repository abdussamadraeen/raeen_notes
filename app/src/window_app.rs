use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use slate_core::{
    auto_detect_indent_unit, auto_pair_action, comment_token_for_path,
    delete_duplicate_lines_smart, detect_fold_region, expand_selection_range,
    extract_outline_headings, find_all, find_all_with_word, format_media_embed, fuzzy_match_utf16,
    join_lines_smart, next_grapheme, next_word, parse_media_attrs, parse_media_embed,
    parse_note_metadata, parse_task_prefix, preserve_case_replacement, prev_grapheme, prev_word,
    replace_all_with_options, rich_link_at_line_byte, set_frontmatter_field,
    should_delete_empty_pair, smart_code_newline_plan, sort_lines_smart, toggle_comments_lines,
    toggle_task_line, transform_text_case, trim_trailing_ws_lines, word_range_at,
    AutoPairOutcome, CardColor,
    CaseTransform, CoalesceKind, DisplayMap, HistoryTree, Json, LineEnding, MediaAlign, SafetyLog,
    SearchOptions, TextAlign, TextEngine,
};
use windows::core::{s, w, PCWSTR};
use windows::Win32::Foundation::{HGLOBAL, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, EnumDisplaySettingsW, GetMonitorInfoW, InvalidateRect,
    MonitorFromWindow, ScreenToClient, DEVMODEW, ENUM_CURRENT_SETTINGS, HBRUSH, MONITORINFOEXW,
    MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::Ime::{
    ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow,
    COMPOSITIONFORM, GCS_COMPSTR, GCS_RESULTSTR,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, RegisterHotKey, ReleaseCapture, SetCapture, TrackMouseEvent, UnregisterHotKey,
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, TME_LEAVE, TRACKMOUSEEVENT, VIRTUAL_KEY, VK_BACK,
    VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F3, VK_F5, VK_HOME, VK_LEFT,
    VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, ShellExecuteW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowPlacement, IsIconic, IsZoomed, KillTimer,
    LoadCursorW, LoadImageW, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW,
    SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowTextW, ShowWindow,
    TranslateMessage, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HICON, HTBOTTOM,
    HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTMAXBUTTON, HTRIGHT, HTTOP,
    HTTOPLEFT, HTTOPRIGHT, IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE,
    IDC_SIZEWE, IDNO, IDYES, IMAGE_ICON, LR_SHARED, MB_ICONQUESTION, MB_YESNOCANCEL, MSG,
    NCCALCSIZE_PARAMS, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SM_CXICON, SM_CXPADDEDBORDER,
    SM_CXSIZEFRAME, SM_CXSMICON, SM_CYSIZEFRAME, SW_MAXIMIZE, SW_RESTORE, SW_SHOW,
    SW_SHOWMAXIMIZED, SW_SHOWNORMAL, WINDOWPLACEMENT, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE,
    WM_DESTROY, WM_DPICHANGED, WM_DROPFILES, WM_ERASEBKGND, WM_HOTKEY, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KILLFOCUS,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
    WM_NCMOUSELEAVE, WM_NCRBUTTONUP, WM_PAINT, WM_RBUTTONUP, WM_SETFOCUS, WM_SIZE, WM_SYSCOMMAND,
    WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW, WS_EX_ACCEPTFILES, WS_EX_NOREDIRECTIONBITMAP,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_OVERLAPPEDWINDOW, WS_SYSMENU, WS_THICKFRAME,
};

use crate::crypto_lock::{decrypt_note_markdown, encrypt_note_markdown};
use crate::editor_state::{
    filter_palette, is_line_in_fence, CaptionBtn, ContextMenuItem, ContextMenuKind, ContextMenuState,
    EditorPopupKind, HitRegion, ImageAction, ImageDragState, InlinePopupState, OverlayKind,
    PopoverKind, SplitMode, StatusAction, TabDoc, UiSnapshot, VaultUiState, VaultView,
};
use crate::file_reader::{file_stamp, load_file, save_atomic};
use crate::ink_store::{load_ink_strokes, InkTool, PaperStyle, INK_PALETTE};
use crate::live_bridge::{start_server, IpcRequest, WM_APP_INDEX_CHUNK, WM_APP_IPC};
use crate::media_store::{
    clipboard_copy_image_file, clipboard_paste_image_to_vault, clipboard_write_pbgra_and_png,
    import_image_dedup, is_supported_image_ext, parse_numbered_prefix, render_note_to_card_buffers,
    resolve_note_asset, save_image_as_png,
};
use crate::note_chrome::{filter_slash_options, filter_wikilinks};
use crate::pdf_export::export_note_to_pdf;
use crate::screen_painter::{BlockKind, RichHitResult, ScreenPainter};
use crate::storage_dir::{AppPaths, AppSettings, SessionState, SessionTab};
use crate::theme::ThemeKind;
use crate::vault_store::{local_now_parts, VaultStore};
use crate::voice_memo::VoiceMemo;

const TIMER_CARET: usize = 1;
const TIMER_ANIM: usize = 2;
const HOTKEY_QUICK_CAPTURE: i32 = 1;
const TIMER_WATCH: usize = 3;
const TIMER_WAL: usize = 4;
const TIMER_VTABS_HOVER: usize = 5;

const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const CFS_POINT: u32 = 0x0002;
const CF_UNICODETEXT_U32: u32 = 13;

/// Query active monitor refresh cadence so animations step natively (capycanvas tactic).
fn monitor_timer_ms(hwnd: HWND) -> u32 {
    unsafe {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if !mon.0.is_null() {
            let mut mi = MONITORINFOEXW::default();
            mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(mon, &mut mi.monitorInfo).as_bool() {
                let mut dm = DEVMODEW::default();
                dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
                if EnumDisplaySettingsW(
                    PCWSTR(mi.szDevice.as_ptr()),
                    ENUM_CURRENT_SETTINGS,
                    &mut dm,
                )
                .as_bool()
                    && dm.dmDisplayFrequency > 20
                    && dm.dmDisplayFrequency <= 360
                {
                    return (1000 / dm.dmDisplayFrequency).clamp(4, 16);
                }
            }
        }
    }
    12
}

struct IndexDoneMsg {
    doc_id: String,
    chunks: Vec<slate_core::TextChunk>,
    new_end: usize,
}

struct WindowState {
    hwnd: HWND,
    paths: AppPaths,
    settings: AppSettings,
    painter: ScreenPainter,
    tabs: Vec<TabDoc>,
    ui: UiSnapshot,
    untitled_seq: u64,
    dragging_sel: bool,
    dragging_splitter: bool,
    dragging_scroll_offset: f32,
    ink_drag_mode: u8,
    pdf_drag_mode: u8,
    dragging_pdf_pan: Option<(f32, f64)>,
    tracking_mouse: bool,
    last_click_time: Instant,
    click_count: u8,
    last_click_pos: (f32, f32),
    toast_started: Option<Instant>,
    anim_running: bool,
    anim_period_ms: u32,
    anim_last_at: Option<Instant>,
    wal_timer_armed: bool,
    vtabs_hover_pending: bool,
    lightbox_crop_drag: Option<(f32, f32, f32, f32, f32, f32)>,
    last_hover_pos: (f32, f32),
    ipc_rx: mpsc::Receiver<IpcRequest>,
    index_rx: mpsc::Receiver<IndexDoneMsg>,
    index_tx: mpsc::Sender<IndexDoneMsg>,
    index_in_flight: bool,
    width_px: u32,
    height_px: u32,
    theme_kind: ThemeKind,
    vault: VaultStore,
    voice: VoiceMemo,
}

pub fn run_gui(initial_files: Vec<PathBuf>) -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let paths = AppPaths::resolve();
    let settings = AppSettings::load(&paths.settings_file);
    let theme_kind = ThemeKind::from_name(&settings.theme);

    let hinst: HMODULE = unsafe { GetModuleHandleW(None) }.map_err(|e| format!("{e}"))?;
    let class_name = w!("SlateWindowClass");
    let big_sz = unsafe { GetSystemMetrics(SM_CXICON) }.max(32);
    let icon_big = unsafe {
        LoadImageW(
            Some(hinst.into()),
            PCWSTR(1usize as *const u16),
            IMAGE_ICON,
            big_sz,
            big_sz,
            LR_SHARED,
        )
        .ok()
        .map(|h| HICON(h.0))
        .unwrap_or_default()
    };
    let sm_sz = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let icon_sm = unsafe {
        LoadImageW(
            Some(hinst.into()),
            PCWSTR(1usize as *const u16),
            IMAGE_ICON,
            sm_sz,
            sm_sz,
            LR_SHARED,
        )
        .ok()
        .map(|h| HICON(h.0))
        .unwrap_or_default()
    };
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinst.into(),
        hIcon: icon_big,
        hIconSm: icon_sm,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        hbrBackground: HBRUSH(std::ptr::null_mut()),
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc); }

    let x = settings.win_x.unwrap_or(120);
    let y = settings.win_y.unwrap_or(70);
    let style = WS_OVERLAPPEDWINDOW | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_ACCEPTFILES | WS_EX_NOREDIRECTIONBITMAP,
            class_name,
            w!("Raeen Notes"),
            style,
            x,
            y,
            settings.win_width,
            settings.win_height,
            None,
            None,
            Some(hinst.into()),
            None,
        )
    }
    .map_err(|e| format!("create window failed: {e}"))?;

    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32;
    let has_mica = apply_dwm_style(hwnd, theme_kind);

    let mut rect = RECT::default();
    unsafe { let _ = GetClientRect(hwnd, &mut rect); }
    let width_px = (rect.right - rect.left).max(1) as u32;
    let height_px = (rect.bottom - rect.top).max(1) as u32;
    let scale = dpi / 96.0;

    let mut painter = ScreenPainter::new(hwnd, dpi, width_px, height_px, theme_kind, settings.font_size)
        .map_err(|e| format!("DirectComposition init failed: {e}"))?;
    painter.set_line_spacing(settings.line_spacing);

    let (ipc_tx, ipc_rx) = mpsc::channel();
    let (index_tx, index_rx) = mpsc::channel();

    let ui = UiSnapshot {
        width: width_px as f32 / scale,
        height: height_px as f32 / scale,
        has_mica,
        focused: true,
        caret_visible: true,
        ime_composition: String::new(),
        word_wrap: settings.word_wrap,
        line_numbers: settings.line_numbers,
        markdown_tint: settings.markdown_tint,
        clean_markdown: settings.clean_markdown,
        page_style: settings.page_style.clone(),
        sheet_tint: settings.sheet_tint.clone(),
        line_spacing: settings.line_spacing,
        reading_mode: false,
        font_size: settings.font_size,
        active_tab: 0,
        vertical_tabs: settings.vertical_tabs,
        vtabs_pinned: settings.vtabs_pinned,
        vtabs_hover: false,
        vtabs_scroll: 0.0,
        recently_closed: Vec::new(),
        split_mode: SplitMode::None,
        split_tab: None,
        split_ratio: 0.5,
        focused_pane: 0,
        tab_scroll_idx: 0,
        hover_tab: None,
        hover_tab_close: None,
        hover_new_tab: false,
        hover_tab_nav: None,
        hover_caption: None,
        hover_scroll: false,
        dragging_scroll: false,
        hover_status: None,
        overlay: OverlayKind::None,
        popover: PopoverKind::None,
        hover_region: HitRegion::None,
        table_pick: (3, 3),
        hover_tooltip: None,
        editing_caption_line: None,
        overlay_input: String::new(),
        palette_selected: 0,
        find: Default::default(),
        toast: None,
        vault: VaultUiState {
            open: settings.vault_open,
            ..Default::default()
        },
        popup: InlinePopupState::default(),
        selected_media_line: None,
        image_resize: None,
        lightbox_line: None,
        lightbox_crop_mode: false,
        lightbox_crop: [0.08, 0.08, 0.92, 0.92],
        move_folder_scroll: 0,
        context_menu: ContextMenuState::default(),
        pending_bold: false,
        pending_italic: false,
        pending_underline: false,
        pending_strike: false,
        pending_highlight: false,
        pending_text_color: None,
        format_painter: None,
        backlinks: Vec::new(),
        history_entries: Vec::new(),
        focus_mode: false,
        selecting: false,
        hover_sel_btn: None,
    };

    let vault_root = paths.resolve_vault_dir(&settings);
    let _ = slate_core::seed_welcome_vault(&vault_root);
    let vault = VaultStore::open(&paths.vault_db_file, vault_root);

    let mut state = Box::new(WindowState {
        hwnd,
        paths,
        settings,
        painter,
        tabs: Vec::new(),
        ui,
        untitled_seq: 1,
        dragging_sel: false,
        dragging_splitter: false,
        dragging_scroll_offset: 0.0,
        ink_drag_mode: 0,
        pdf_drag_mode: 0,
        dragging_pdf_pan: None,
        tracking_mouse: false,
        last_click_time: Instant::now(),
        click_count: 0,
        last_click_pos: (0.0, 0.0),
        toast_started: None,
        anim_running: false,
        anim_period_ms: monitor_timer_ms(hwnd),
        anim_last_at: None,
        wal_timer_armed: false,
        vtabs_hover_pending: false,
        lightbox_crop_drag: None,
        last_hover_pos: (-1000.0, -1000.0),
        ipc_rx,
        index_rx,
        index_tx,
        index_in_flight: false,
        width_px,
        height_px,
        theme_kind,
        vault,
        voice: VoiceMemo::new(),
    });

    let had_cli_files = !initial_files.is_empty();
    state.restore_session();
    for path in initial_files {
        state.open_path(&path, true, None);
    }
    if state.ui.vault.open {
        let _ = state.refresh_vault(false);
        if state.tabs.is_empty() && !had_cli_files {
            if let Some(first) = state.ui.vault.notes.first().cloned() {
                state.open_path(&first.abs_path, true, None);
            }
        }
    }
    if state.tabs.is_empty() {
        let id = AppPaths::new_untitled_id(state.untitled_seq);
        state.untitled_seq += 1;
        state.tabs.push(TabDoc::new_empty(id, "Untitled".to_owned()));
    }
    state.refresh_active_note_meta();

    let maximized = state.settings.maximized;
    let raw_ptr = Box::into_raw(state);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr as isize);
        DragAcceptFiles(hwnd, true);
        let st = &mut *raw_ptr;
        st.sync_window_title();
        st.render_now();
        let _ = ShowWindow(hwnd, if maximized { SW_MAXIMIZE } else { SW_SHOW });
        let _ = SetForegroundWindow(hwnd);
        let _ = RegisterHotKey(
            Some(hwnd),
            HOTKEY_QUICK_CAPTURE,
            MOD_ALT | MOD_CONTROL | MOD_NOREPEAT,
            VK_SPACE.0 as u32,
        );
        SetTimer(Some(hwnd), TIMER_CARET, 530, None);
        SetTimer(Some(hwnd), TIMER_WATCH, 2000, None);
        st.kick_lazy_indexer_if_needed();
    }

    start_server(hwnd.0 as isize, ipc_tx);

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;
        if !ptr.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
        }
    }
    Ok(())
}

fn apply_dwm_style(hwnd: HWND, theme: ThemeKind) -> bool {
    let dark: i32 = if theme.is_dark() { 1 } else { 0 };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let round: i32 = 2;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let backdrop: i32 = if theme == ThemeKind::Oled { 1 } else { 2 };
        let res = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
        res.is_ok() && theme != ThemeKind::Oled
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut WindowState;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *ptr };

    match msg {
        WM_NCCALCSIZE => {
            if wparam.0 != 0 {
                if unsafe { IsZoomed(hwnd) }.as_bool() {
                    let params = unsafe { &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS) };
                    let pad = unsafe { GetSystemMetrics(SM_CXPADDEDBORDER) };
                    let fx = unsafe { GetSystemMetrics(SM_CXSIZEFRAME) } + pad;
                    let fy = unsafe { GetSystemMetrics(SM_CYSIZEFRAME) } + pad;
                    params.rgrc[0].left += fx;
                    params.rgrc[0].top += fy;
                    params.rgrc[0].right -= fx;
                    params.rgrc[0].bottom -= fy;
                }
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_NCHITTEST => {
            let x_scr = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_scr = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT { x: x_scr, y: y_scr };
            unsafe { let _ = ScreenToClient(hwnd, &mut pt); }
            let (xd, yd) = st.painter.px_to_dip(pt.x, pt.y);
            if !unsafe { IsZoomed(hwnd) }.as_bool() {
                let b = 6.0;
                let w = st.ui.width;
                let h = st.ui.height;
                let left = xd < b;
                let right = xd >= w - b;
                let top = yd < b;
                let bottom = yd >= h - b;
                if top && left { return LRESULT(HTTOPLEFT as isize); }
                if top && right { return LRESULT(HTTOPRIGHT as isize); }
                if bottom && left { return LRESULT(HTBOTTOMLEFT as isize); }
                if bottom && right { return LRESULT(HTBOTTOMRIGHT as isize); }
                if left { return LRESULT(HTLEFT as isize); }
                if right { return LRESULT(HTRIGHT as isize); }
                if top { return LRESULT(HTTOP as isize); }
                if bottom { return LRESULT(HTBOTTOM as isize); }
            }
            let hit = st.painter.hit_test_chrome(xd, yd, st.ui.width, st.ui.height, &st.tabs, &st.ui, &st.vault.vault_root);
            match hit {
                HitRegion::DragBar => LRESULT(HTCAPTION as isize),
                HitRegion::Caption(CaptionBtn::Maximize) => {
                    if st.ui.hover_caption != Some(CaptionBtn::Maximize) {
                        st.ui.hover_caption = Some(CaptionBtn::Maximize);
                        st.request_redraw();
                    }
                    LRESULT(HTMAXBUTTON as isize)
                }
                _ => LRESULT(HTCLIENT as isize),
            }
        }
        WM_NCLBUTTONDOWN => {
            if wparam.0 as u32 == HTMAXBUTTON { return LRESULT(0); }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_NCLBUTTONUP => {
            if wparam.0 as u32 == HTMAXBUTTON {
                st.toggle_maximize();
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_NCMOUSELEAVE => {
            if st.ui.hover_caption == Some(CaptionBtn::Maximize) {
                st.ui.hover_caption = None;
                st.request_redraw();
            }
            LRESULT(0)
        }
        WM_NCACTIVATE => LRESULT(1),
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            let w = (lparam.0 & 0xFFFF) as u32;
            let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
            if w > 0 && h > 0 {
                st.width_px = w;
                st.height_px = h;
                let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32;
                let scale = dpi / 96.0;
                st.ui.width = w as f32 / scale;
                st.ui.height = h as f32 / scale;
                st.painter.is_maximized = unsafe { IsZoomed(hwnd) }.as_bool();
                st.painter.resize(w, h);
                st.render_now();
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as f32;
            st.painter.set_dpi(new_dpi);
            st.anim_period_ms = monitor_timer_ms(hwnd);
            let scale = new_dpi / 96.0;
            st.ui.width = st.width_px as f32 / scale;
            st.ui.height = st.height_px as f32 / scale;
            st.render_now();
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe { let _ = BeginPaint(hwnd, &mut ps); }
            st.render_now();
            unsafe { let _ = EndPaint(hwnd, &mut ps); }
            LRESULT(0)
        }
        WM_SETFOCUS => {
            st.ui.focused = true;
            st.ui.caret_visible = true;
            unsafe { SetTimer(Some(hwnd), TIMER_CARET, 530, None); }
            st.check_active_disk_change();
            st.request_redraw();
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            st.ui.focused = false;
            unsafe { let _ = KillTimer(Some(hwnd), TIMER_CARET); }
            st.request_redraw();
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if let Some(ref mut pdf) = st.active_tab_mut().pdf {
                if pdf.active_annot.is_some() {
                    pdf.end_draw();
                }
            }
            if st.ui.vault.ink.drawing {
                st.ui.vault.ink.end_stroke();
            }
            st.ui.vault.ink.end_recolor_drag();
            st.dragging_sel = false;
            st.ui.selecting = false;
            st.ui.dragging_scroll = false;
            st.dragging_splitter = false;
            st.ink_drag_mode = 0;
            st.pdf_drag_mode = 0;
            st.dragging_pdf_pan = None;
            st.ui.image_resize = None;
            st.request_redraw();
            LRESULT(0)
        }
        WM_TIMER => {
            match wparam.0 {
                TIMER_CARET => {
                    if st.voice.recording {
                        st.ui.vault.voice_secs = st.voice.elapsed_secs();
                        st.request_redraw();
                    }
                    if st.ui.focused {
                        st.ui.caret_visible = !st.ui.caret_visible;
                        st.request_redraw();
                    }
                }
                TIMER_ANIM => st.step_animation(),
                TIMER_WATCH => {
                    if st.ui.focused { st.check_active_disk_change(); }
                }
                TIMER_WAL => {
                    unsafe { let _ = KillTimer(Some(hwnd), TIMER_WAL); }
                    st.wal_timer_armed = false;
                    st.flush_recovery_logs();
                    st.refresh_active_note_meta();
                }
                TIMER_VTABS_HOVER => {
                    unsafe { let _ = KillTimer(Some(hwnd), TIMER_VTABS_HOVER); }
                    if st.ui.vertical_tabs && !st.ui.vtabs_pinned && st.vtabs_hover_pending {
                        st.vtabs_hover_pending = false;
                        st.ui.vtabs_hover = true;
                        st.request_redraw();
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_QUICK_CAPTURE {
                st.open_quick_capture_from_hotkey();
            }
            LRESULT(0)
        }
        WM_APP_IPC => { st.drain_ipc(); LRESULT(0) }
        WM_APP_INDEX_CHUNK => { st.drain_index_chunks(); LRESULT(0) }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
            for i in 0..count {
                let len = unsafe { DragQueryFileW(hdrop, i, None) };
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)); }
                    let path_str = String::from_utf16_lossy(&buf[..len as usize]);
                    let dropped = Path::new(&path_str);
                    let ext = dropped.extension().and_then(|e| e.to_str()).unwrap_or("");
                    if is_supported_image_ext(ext) {
                        if !st.active_tab().read_only && st.active_tab().pdf.is_none() {
                            if let Ok((_dst, rel)) = import_image_dedup(&st.vault.vault_root, dropped) {
                                let alt = dropped.file_stem().and_then(|s| s.to_str()).unwrap_or("Photo");
                                st.insert_media_markdown(&format!("![{alt}]({rel})"));
                                st.show_toast("Photo added");
                            }
                        } else {
                            st.show_toast("Cannot insert image into read-only or PDF tab");
                        }
                    } else if ext.eq_ignore_ascii_case("pdf") {
                        st.import_pdf_file(dropped);
                    } else {
                        st.open_path(dropped, true, None);
                    }
                }
            }
            unsafe { DragFinish(hdrop); }
            st.request_redraw();
            LRESULT(0)
        }
        WM_IME_STARTCOMPOSITION => {
            st.update_ime_window();
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_IME_COMPOSITION => {
            let flags = lparam.0 as u32;
            let himc = unsafe { ImmGetContext(hwnd) };
            if !himc.0.is_null() {
                if (flags & GCS_COMPSTR.0) != 0 {
                    let bytes = unsafe { ImmGetCompositionStringW(himc, GCS_COMPSTR, None, 0) };
                    if bytes > 0 {
                        let mut buf = vec![0u16; (bytes as usize) / 2];
                        unsafe { ImmGetCompositionStringW(himc, GCS_COMPSTR, Some(buf.as_mut_ptr() as *mut _), bytes as u32); }
                        st.ui.ime_composition = String::from_utf16_lossy(&buf);
                    } else {
                        st.ui.ime_composition.clear();
                    }
                    st.request_redraw();
                }
                if (flags & GCS_RESULTSTR.0) != 0 {
                    let bytes = unsafe { ImmGetCompositionStringW(himc, GCS_RESULTSTR, None, 0) };
                    if bytes > 0 {
                        let mut buf = vec![0u16; (bytes as usize) / 2];
                        unsafe { ImmGetCompositionStringW(himc, GCS_RESULTSTR, Some(buf.as_mut_ptr() as *mut _), bytes as u32); }
                        let text = String::from_utf16_lossy(&buf);
                        st.ui.ime_composition.clear();
                        if st.ui.overlay == OverlayKind::None
                            && !st.ui.vault.search_focused
                            && !st.ui.vault.task_input_focused
                            && st.active_tab().pdf.is_none()
                        {
                            st.insert_user_text(&text);
                        }
                    }
                }
                unsafe { let _ = ImmReleaseContext(hwnd, himc); }
            }
            if (flags & GCS_RESULTSTR.0) != 0 { return LRESULT(0); }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_IME_ENDCOMPOSITION => {
            st.ui.ime_composition.clear();
            st.request_redraw();
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEMOVE => {
            if !st.tracking_mouse {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe { let _ = TrackMouseEvent(&mut tme); }
                st.tracking_mouse = true;
            }
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (xd, yd) = st.painter.px_to_dip(x, y);
            st.on_mouse_move(xd, yd);
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            st.tracking_mouse = false;
            st.last_hover_pos = (-1000.0, -1000.0);
            st.ui.hover_sel_btn = None;
            if st.dragging_sel || st.ui.dragging_scroll || st.dragging_splitter {
                st.dragging_sel = false;
                st.ui.selecting = false;
                st.ui.dragging_scroll = false;
                st.dragging_splitter = false;
                unsafe { let _ = ReleaseCapture(); }
                st.request_redraw();
            }
            st.ui.hover_tooltip = None;
            st.ui.hover_region = HitRegion::None;
            st.ui.hover_sel_btn = None;
            st.vtabs_hover_pending = false;
            unsafe { let _ = KillTimer(Some(hwnd), TIMER_VTABS_HOVER); }
            st.ui.vtabs_hover = false;
            st.ui.hover_tab = None;
            st.ui.hover_tab_close = None;
            st.ui.hover_new_tab = false;
            st.ui.hover_tab_nav = None;
            st.ui.hover_caption = None;
            st.ui.hover_scroll = false;
            st.ui.hover_status = None;
            st.ui.vault.hover_card = None;
            st.ui.vault.hover_folder = None;
            st.ui.vault.hover_nav = None;
            st.request_redraw();
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (xd, yd) = st.painter.px_to_dip(x, y);
            if msg == WM_LBUTTONDBLCLK {
                let hit = st.painter.hit_test_chrome(xd, yd, st.ui.width, st.ui.height, &st.tabs, &st.ui, &st.vault.vault_root);
                if hit == HitRegion::VertTabsBg {
                    st.new_tab(false);
                    return LRESULT(0);
                }
            }
            st.on_left_down(xd, yd, shift_down(), alt_down());
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some(drag) = st.ui.image_resize.take() {
                unsafe { let _ = ReleaseCapture(); }
                if (drag.live_w - drag.start_w).abs() >= 1.5 {
                    st.commit_image_attrs(drag.line_idx, Some(drag.live_w.round() as u32), None);
                } else {
                    st.request_redraw();
                }
            }
            if let Some(ref mut pdf) = st.active_tab_mut().pdf {
                if pdf.active_annot.is_some() {
                    pdf.end_draw();
                    unsafe { let _ = ReleaseCapture(); }
                    st.request_redraw();
                }
            }
            if st.ui.vault.ink.drawing {
                st.ui.vault.ink.end_stroke();
                unsafe { let _ = ReleaseCapture(); }
                st.request_redraw();
            }
            if st.ink_drag_mode != 0 || st.pdf_drag_mode != 0 || st.dragging_pdf_pan.is_some() || st.lightbox_crop_drag.is_some() {
                st.lightbox_crop_drag = None;
                if st.ink_drag_mode != 0 {
                    st.ui.vault.ink.end_recolor_drag();
                }
                if matches!(st.ink_drag_mode, 3..=5) {
                    let c = st.ui.vault.ink.color_rgb;
                    st.ui.vault.ink.record_recent_color(c);
                }
                if matches!(st.pdf_drag_mode, 2 | 3) {
                    if let Some(ref mut pdf) = st.active_tab_mut().pdf {
                        let c = pdf.color_rgb;
                        pdf.set_color_rgb(c);
                    }
                }
                st.ink_drag_mode = 0;
                st.pdf_drag_mode = 0;
                st.dragging_pdf_pan = None;
                unsafe { let _ = ReleaseCapture(); }
                st.request_redraw();
            }
            if st.dragging_sel || st.ui.dragging_scroll || st.dragging_splitter {
                st.dragging_sel = false;
                st.ui.selecting = false;
                st.ui.dragging_scroll = false;
                st.dragging_splitter = false;
                unsafe { let _ = ReleaseCapture(); }
                st.request_redraw();
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (xd, yd) = st.painter.px_to_dip(x, y);
            st.on_right_up(xd, yd);
            LRESULT(0)
        }
        WM_NCRBUTTONUP => {
            if wparam.0 as u32 == HTCAPTION {
                let mut pt = POINT {
                    x: (lparam.0 & 0xFFFF) as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
                };
                unsafe { let _ = ScreenToClient(hwnd, &mut pt); }
                let (xd, yd) = st.painter.px_to_dip(pt.x, pt.y);
                st.on_right_up(xd, yd);
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (xd, yd) = st.painter.px_to_dip(x, y);
            if let HitRegion::Tab(i) | HitRegion::TabClose(i) =
                st.painter.hit_test_chrome(xd, yd, st.ui.width, st.ui.height, &st.tabs, &st.ui, &st.vault.vault_root)
            {
                st.close_tab(i);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let lines_delta = -(delta / 120.0) * 3.0;
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            unsafe { let _ = ScreenToClient(hwnd, &mut pt); }
            let (xd, yd) = st.painter.px_to_dip(pt.x, pt.y);
            let m = st.painter.last_metrics;
            if yd < 38.0 {
                if ctrl_down() && st.tabs.len() > 1 {
                    if delta < 0.0 {
                        st.ui.active_tab = (st.ui.active_tab + 1) % st.tabs.len();
                    } else {
                        st.ui.active_tab = (st.ui.active_tab + st.tabs.len() - 1) % st.tabs.len();
                    }
                    st.ensure_tab_visible_in_strip(st.ui.active_tab);
                    st.painter.invalidate_cache();
                    st.refresh_active_note_meta();
                    st.sync_window_title();
                    st.request_redraw();
                } else if m.show_tabs {
                    if delta < 0.0 && st.ui.tab_scroll_idx + 1 < st.tabs.len() {
                        st.ui.tab_scroll_idx += 1;
                    } else if delta > 0.0 && st.ui.tab_scroll_idx > 0 {
                        st.ui.tab_scroll_idx -= 1;
                    }
                    st.request_redraw();
                }
            } else if ctrl_down() {
                let idx = st.editing_tab_idx();
                if st.tabs[idx].pdf.is_some() {
                    let mut zoom_ratio = None;
                    if let Some(ref mut pdf) = st.tabs[idx].pdf {
                        let old_z = pdf.zoom.max(0.1);
                        let step = if delta > 0.0 { 0.15 } else { -0.15 };
                        pdf.zoom = (pdf.zoom + step).clamp(0.45, 3.0);
                        zoom_ratio = Some((pdf.zoom / old_z) as f64);
                    }
                    if let Some(zr) = zoom_ratio {
                        st.tabs[idx].scroll_px *= zr;
                        st.tabs[idx].target_scroll_px *= zr;
                    }
                    st.request_redraw();
                } else if delta > 0.0 { st.zoom_by(1.0); } else { st.zoom_by(-1.0); }
            } else if shift_down() {
                let idx = st.editing_tab_idx();
                st.tabs[idx].scroll_x = (st.tabs[idx].scroll_x + lines_delta * 24.0).max(0.0);
                st.request_redraw();
            } else if st.ui.popover == PopoverKind::MoveFolder {
                let total_f = st.ui.vault.folders.len();
                let max_off = total_f.saturating_sub(11);
                if delta < 0.0 && st.ui.move_folder_scroll < max_off {
                    st.ui.move_folder_scroll += 1;
                } else if delta > 0.0 && st.ui.move_folder_scroll > 0 {
                    st.ui.move_folder_scroll -= 1;
                }
                st.request_redraw();
            } else if st.ui.vertical_tabs && xd < crate::vault_painter::vtabs_draw_width(&st.ui, st.ui.width) {
                let max_vt = (st.tabs.len() as f32 * 35.0 - 200.0).max(0.0);
                st.ui.vtabs_scroll = (st.ui.vtabs_scroll + lines_delta * 35.0).clamp(0.0, max_vt);
                st.request_redraw();
            } else if st.ui.vault.open && xd < m.vtabs_w + m.folders_w {
                let max_f = ((st.ui.vault.folders.len() + st.ui.vault.tags.len()) as f32 * 28.0 - 200.0).max(0.0);
                st.ui.vault.folders_scroll = (st.ui.vault.folders_scroll + lines_delta * 28.0).clamp(0.0, max_f);
                st.request_redraw();
            } else if st.ui.vault.open && xd < m.vault_w {
                let max_scroll = (st.ui.vault.notes.len() as f32 * 76.0 - 200.0).max(0.0);
                st.ui.vault.drawer_scroll = (st.ui.vault.drawer_scroll + lines_delta * 38.0).clamp(0.0, max_scroll);
                st.request_redraw();
            } else if st.ui.vault.open && (st.ui.vault.view == VaultView::Tasks || st.ui.vault.gallery_mode) {
                let max_scroll = if st.ui.vault.gallery_mode {
                    (st.ui.vault.notes.len() as f32 * 120.0).max(0.0)
                } else {
                    (st.ui.vault.tasks.len() as f32 * 46.0 - 200.0).max(0.0)
                };
                st.ui.vault.workspace_scroll = (st.ui.vault.workspace_scroll + lines_delta * 38.0).clamp(0.0, max_scroll);
                st.request_redraw();
            } else if st.active_tab().pdf.as_ref().is_some_and(|p| p.show_thumbs)
                && xd >= m.primary.x
                && xd < m.primary.x + crate::pdf_painter::PDF_THUMBS_W
                && yd >= m.editor_top + crate::pdf_painter::PDF_TOOLBAR_H
            {
                let win_w = st.ui.width;
                if let Some(ref mut pdf) = st.active_tab_mut().pdf {
                    let pdf_pane = m.pdf_pane(win_w);
                    let total_h: f32 = (0..pdf.page_count).map(|pg| {
                        let (w, h) = pdf.displayed_page_size(pg);
                        (74.0 * (h / w.max(1.0))).clamp(48.0, 124.0) + 28.0
                    }).sum::<f32>() + 20.0;
                    let strip_h = (pdf_pane.h - crate::pdf_painter::PDF_TOOLBAR_H).max(1.0);
                    let max_t = (total_h - strip_h).max(0.0);
                    if pdf.thumb_scroll_y < 0.0 {
                        pdf.thumb_scroll_y = (pdf.current_page as f32 * 110.0).clamp(0.0, max_t);
                    }
                    pdf.thumb_scroll_y = (pdf.thumb_scroll_y + lines_delta * 42.0).clamp(0.0, max_t);
                }
                st.request_redraw();
            } else if st.active_tab().pdf.is_some() {
                let idx = st.editing_tab_idx();
                let cur_scroll = st.tabs[idx].target_scroll_px;
                let max_h = {
                    let pdf_pane = m.pdf_pane(st.ui.width);
                    st.tabs[idx]
                        .pdf
                        .as_ref()
                        .map(|pdf| {
                            let (_, total_pdf_h) = crate::pdf_painter::pdf_page_placements(pdf, &pdf_pane);
                            (total_pdf_h - (pdf_pane.h - crate::pdf_painter::PDF_TOOLBAR_H).max(1.0)).max(0.0) as f64
                        })
                        .unwrap_or(100_000.0)
                };
                let new_tgt = (cur_scroll + (lines_delta as f64) * 38.0).clamp(0.0, max_h);
                st.tabs[idx].target_scroll_px = new_tgt;
                st.sync_pdf_current_page();
                st.ensure_anim_timer();
                st.request_redraw();
            } else {
                st.scroll_by(lines_delta as f64);
            }
            LRESULT(0)
        }
        WM_MOUSEHWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
            if !st.ui.word_wrap {
                let idx = st.editing_tab_idx();
                st.tabs[idx].scroll_x = (st.tabs[idx].scroll_x + (delta / 120.0) * 48.0).max(0.0);
                st.request_redraw();
            }
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = VIRTUAL_KEY(wparam.0 as u16);
            if st.on_key_down(vk) { LRESULT(0) } else { unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) } }
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) { st.on_char(ch); }
            LRESULT(0)
        }
        WM_CLOSE => {
            st.exit_entire_app();
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                let _ = UnregisterHotKey(Some(hwnd), HOTKEY_QUICK_CAPTURE);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

impl WindowState {
    #[inline]
    fn editing_tab_idx(&self) -> usize {
        let max_idx = self.tabs.len().saturating_sub(1);
        if self.ui.split_mode == SplitMode::SideBySide && self.ui.focused_pane == 1 {
            self.ui.split_tab.unwrap_or(self.ui.active_tab).min(max_idx)
        } else {
            self.ui.active_tab.min(max_idx)
        }
    }

    fn active_tab(&self) -> &TabDoc {
        &self.tabs[self.editing_tab_idx()]
    }

    fn active_tab_mut(&mut self) -> &mut TabDoc {
        let idx = self.editing_tab_idx();
        &mut self.tabs[idx]
    }

    fn is_rich_active(&self) -> bool {
        let tab = self.active_tab();
        self.painter.is_rich_clean(tab, &self.ui)
    }

    fn render_now(&mut self) {
        self.painter.is_maximized = unsafe { IsZoomed(self.hwnd) }.as_bool();
        self.painter.render(
            self.width_px,
            self.height_px,
            &mut self.tabs,
            &self.ui,
            &self.vault.vault_root,
            self.voice.playing_file.as_deref(),
        );
    }

    fn request_redraw(&self) {
        unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
    }

    fn sync_window_title(&self) {
        let tab = &self.tabs[self.ui.active_tab.min(self.tabs.len().saturating_sub(1))];
        let dot = if tab.is_dirty() { "• " } else { "" };
        let clean_name = tab.title.trim_end_matches(".md");
        let title = format!("{dot}{clean_name} — Raeen Notes");
        let w = to_wide_str(&title);
        unsafe { let _ = SetWindowTextW(self.hwnd, PCWSTR(w.as_ptr())); }
    }

    fn ensure_tab_visible_in_strip(&mut self, idx: usize) {
        if self.ui.vertical_tabs {
            let view_h = (self.ui.height - 84.0).max(100.0);
            let row_top = idx as f32 * 34.0;
            let row_bot = row_top + 32.0;
            if row_top < self.ui.vtabs_scroll {
                self.ui.vtabs_scroll = row_top;
            } else if row_bot > self.ui.vtabs_scroll + view_h {
                self.ui.vtabs_scroll = (row_bot - view_h).max(0.0);
            }
            return;
        }
        if idx < self.ui.tab_scroll_idx {
            self.ui.tab_scroll_idx = idx;
            return;
        }
        for _ in 0..self.tabs.len() {
            let m = self.painter.compute_metrics(self.ui.width, self.ui.height, &self.tabs, &self.ui, &self.vault.vault_root);
            let drawn = m.tab_count_drawn.max(1);
            let last_drawn = self.ui.tab_scroll_idx + drawn - 1;
            if idx <= last_drawn || self.ui.tab_scroll_idx + 1 >= self.tabs.len() { break; }
            self.ui.tab_scroll_idx += 1;
        }
    }

    fn reset_caret_blink(&mut self) {
        self.ui.caret_visible = true;
        if self.ui.focused {
            unsafe { SetTimer(Some(self.hwnd), TIMER_CARET, 530, None); }
        }
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.ui.toast = Some((msg.into(), 1.0));
        self.toast_started = Some(Instant::now());
        self.ensure_anim_timer();
        self.request_redraw();
    }

    fn ensure_anim_timer(&mut self) {
        if !self.anim_running {
            self.anim_running = true;
            set_winmm_timer_period(true);
            self.anim_last_at = Some(Instant::now());
            unsafe { SetTimer(Some(self.hwnd), TIMER_ANIM, self.anim_period_ms, None); }
        }
    }

    fn arm_wal_timer_for(&mut self, tab_idx: usize) {
        if let Some(tab) = self.tabs.get_mut(tab_idx) {
            if tab.ephemeral { return; }
            tab.log_dirty_pending = true;
        } else {
            return;
        }
        if !self.wal_timer_armed {
            self.wal_timer_armed = true;
            unsafe { SetTimer(Some(self.hwnd), TIMER_WAL, 800, None); }
        }
    }

    fn arm_wal_timer(&mut self) {
        let idx = self.editing_tab_idx();
        self.arm_wal_timer_for(idx);
    }

    fn step_animation(&mut self) {
        let now = Instant::now();
        let dt = self
            .anim_last_at
            .map(|p| now.duration_since(p).as_secs_f32())
            .unwrap_or(0.012)
            .clamp(0.001, 0.05);
        self.anim_last_at = Some(now);
        let alpha = (1.0 - (-22.0 * dt).exp()).clamp(0.06, 1.0) as f64;

        let mut keep_going = false;
        let mut changed = false;
        let mut anim_indices = Vec::with_capacity(2);
        let a_idx = self.ui.active_tab.min(self.tabs.len().saturating_sub(1));
        anim_indices.push(a_idx);
        if self.ui.split_mode == SplitMode::SideBySide {
            if let Some(s_idx) = self.ui.split_tab {
                if s_idx < self.tabs.len() && s_idx != a_idx {
                    anim_indices.push(s_idx);
                }
            }
        }
        let clean_md = self.ui.clean_markdown;
        for tidx in anim_indices {
            let tab = &mut self.tabs[tidx];
            let smooth_px = (clean_md && tab.is_markdown && !tab.view_source && tab.pdf.is_none()) || tab.pdf.is_some();
            if smooth_px {
                let diff = tab.target_scroll_px - tab.scroll_px;
                if diff.abs() > 0.25 {
                    tab.scroll_px += diff * alpha;
                    keep_going = true;
                    changed = true;
                } else if diff != 0.0 {
                    tab.scroll_px = tab.target_scroll_px;
                    changed = true;
                }
            } else {
                let diff = tab.target_scroll_line - tab.scroll_line;
                if diff.abs() > 0.005 {
                    tab.scroll_line += diff * alpha;
                    keep_going = true;
                    changed = true;
                } else if diff != 0.0 {
                    tab.scroll_line = tab.target_scroll_line;
                    changed = true;
                }
            }
        }

        if let Some(started) = self.toast_started {
            let secs = started.elapsed().as_secs_f32();
            if secs < 0.95 {
                keep_going = true;
            } else if secs < 1.35 {
                let a = 1.0 - (secs - 0.95) / 0.40;
                if let Some((_, ref mut alpha)) = self.ui.toast { *alpha = a.clamp(0.0, 1.0); }
                keep_going = true;
                changed = true;
            } else {
                self.ui.toast = None;
                self.toast_started = None;
                changed = true;
            }
        }

        if !keep_going {
            if self.anim_running {
                self.anim_running = false;
                set_winmm_timer_period(false);
            }
            self.anim_last_at = None;
            unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_ANIM); }
        }
        if changed {
            self.request_redraw();
        }
    }

    fn scroll_by(&mut self, rows_delta: f64) {
        if self.is_rich_active() {
            let m = self.painter.last_metrics;
            let idx = self.editing_tab_idx();
            let total_h = self
                .painter
                .ensure_rich_doc_layout(&self.tabs[idx], m.primary.text_area_w, &self.vault.vault_root)
                .map(|d| d.total_h)
                .unwrap_or(m.primary.h);
            let max_px = (total_h - m.primary.h).max(0.0) as f64;
            let tab = &mut self.tabs[idx];
            tab.target_scroll_px = (tab.target_scroll_px + rows_delta * 24.0).clamp(0.0, max_px);
        } else {
            let tab = self.active_tab_mut();
            let max_vrow = tab.display.total_visual_rows(&tab.engine).saturating_sub(1) as f64;
            tab.target_scroll_line = (tab.target_scroll_line + rows_delta).clamp(0.0, max_vrow);
        }
        self.ensure_anim_timer();
    }

    fn ensure_caret_visible(&mut self) {
        let m = self.painter.last_metrics;
        if self.is_rich_active() {
            let idx = self.editing_tab_idx();
            let cursor = self.tabs[idx].cursor;
            let (_, caret_y, caret_h) = self.painter.caret_pos_in_rich_doc(&self.tabs[idx], cursor, &self.ui, &self.vault.vault_root);
            let total_h = self.painter.rich_doc.as_ref().map(|d| d.total_h).unwrap_or(m.primary.h);
            let pane_h = m.primary.h.max(60.0);
            let max_px = (total_h - pane_h).max(0.0);
            let tab = self.active_tab_mut();
            let top_edge = tab.scroll_px as f32;
            if caret_y < top_edge + 30.0 {
                let tgt = (caret_y - 32.0).clamp(0.0, max_px) as f64;
                tab.scroll_px = tgt;
                tab.target_scroll_px = tgt;
            } else if caret_y + caret_h > top_edge + pane_h - 24.0 {
                let tgt = (caret_y + caret_h - pane_h + 32.0).clamp(0.0, max_px) as f64;
                tab.scroll_px = tgt;
                tab.target_scroll_px = tgt;
            }
            return;
        }

        let vis = m.visible_lines.max(1);
        let cursor = self.active_tab().cursor;
        let caret_line = self.active_tab().engine.byte_to_line_col(cursor).0;
        let caret_vrow = self.active_tab().display.logical_to_visual_row(caret_line) as f64;
        let total_vrows = self.active_tab().display.total_visual_rows(&self.active_tab().engine);
        let max_vrow = total_vrows.saturating_sub(vis.saturating_sub(1)) as f64;
        {
            let tab = self.active_tab_mut();
            if caret_vrow < tab.target_scroll_line {
                tab.target_scroll_line = caret_vrow;
                tab.scroll_line = caret_vrow;
            } else if caret_vrow >= tab.target_scroll_line + (vis.saturating_sub(1)) as f64 {
                let tgt = (caret_vrow - (vis.saturating_sub(2)) as f64).clamp(0.0, max_vrow);
                tab.target_scroll_line = tgt;
                tab.scroll_line = tgt;
            } else if tab.target_scroll_line > max_vrow {
                tab.target_scroll_line = max_vrow;
                tab.scroll_line = max_vrow;
            }
        }
        if !self.ui.word_wrap {
            let idx = self.editing_tab_idx();
            let cx = self.painter.caret_visual_x(&self.tabs[idx], cursor, &self.ui, &self.vault.vault_root);
            let avail = (self.painter.last_metrics.primary.text_area_w - 28.0).max(80.0);
            let tab = &mut self.tabs[idx];
            if cx < tab.scroll_x {
                tab.scroll_x = (cx - 24.0).max(0.0);
            } else if cx > tab.scroll_x + avail {
                tab.scroll_x = cx - avail + 24.0;
            }
        }
    }

    fn toggle_maximize(&mut self) {
        unsafe {
            if IsZoomed(self.hwnd).as_bool() {
                let _ = PostMessageW(Some(self.hwnd), WM_SYSCOMMAND, WPARAM(SC_RESTORE as usize), LPARAM(0));
            } else {
                let _ = PostMessageW(Some(self.hwnd), WM_SYSCOMMAND, WPARAM(SC_MAXIMIZE as usize), LPARAM(0));
            }
        }
    }

    fn on_mouse_move(&mut self, x: f32, y: f32) {
        if let Some((sx0, sy0, dx, dy, dw, dh)) = self.lightbox_crop_drag {
            if self.ui.overlay == OverlayKind::ImageLightbox && self.ui.lightbox_crop_mode {
                let nx0 = ((sx0 - dx) / dw.max(1.0)).clamp(0.0, 1.0);
                let ny0 = ((sy0 - dy) / dh.max(1.0)).clamp(0.0, 1.0);
                let nx1 = ((x - dx) / dw.max(1.0)).clamp(0.0, 1.0);
                let ny1 = ((y - dy) / dh.max(1.0)).clamp(0.0, 1.0);
                if (nx1 - nx0).abs() >= 0.02 && (ny1 - ny0).abs() >= 0.02 {
                    self.ui.lightbox_crop = [nx0.min(nx1), ny0.min(ny1), nx0.max(nx1), ny0.max(ny1)];
                    self.request_redraw();
                }
                return;
            }
        }
        if self.ui.vault.ink.drawing && self.ui.overlay == OverlayKind::SketchModal {
            let (_, _, _, _, cx, cy, cw, ch) = ScreenPainter::sketch_modal_bounds(self.ui.width, self.ui.height);
            self.ui.vault.ink.push_point((x - cx).clamp(0.0, cw), (y - cy).clamp(0.0, ch));
            self.request_redraw();
            return;
        }
        if self.ink_drag_mode != 0 && self.ui.overlay == OverlayKind::SketchModal {
            self.update_sketch_drag(x, y);
            return;
        }
        if self.pdf_drag_mode != 0
            && (self.pdf_drag_mode == 1 || self.ui.popover == PopoverKind::PdfColorPicker)
        {
            self.update_pdf_drag(x, y);
            return;
        }
        if let Some((start_y, base_scroll)) = self.dragging_pdf_pan {
            let m = self.painter.last_metrics;
            let pdf_pane = m.pdf_pane(self.ui.width);
            let idx = self.editing_tab_idx();
            let max_h = self.tabs[idx]
                .pdf
                .as_ref()
                .map(|pdf| {
                    let (_, total_pdf_h) = crate::pdf_painter::pdf_page_placements(pdf, &pdf_pane);
                    (total_pdf_h - (pdf_pane.h - crate::pdf_painter::PDF_TOOLBAR_H).max(1.0)).max(0.0) as f64
                })
                .unwrap_or(0.0);
            let new_scroll = (base_scroll + (start_y - y) as f64).clamp(0.0, max_h);
            self.tabs[idx].scroll_px = new_scroll;
            self.tabs[idx].target_scroll_px = new_scroll;
            self.sync_pdf_current_page();
            self.request_redraw();
            return;
        }
        if self.active_tab().pdf.as_ref().and_then(|p| p.active_annot.as_ref()).is_some() {
            let m = self.painter.last_metrics;
            let pdf_pane = m.pdf_pane(self.ui.width);
            let scroll = self.active_tab().scroll_px as f32;
            if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                if let Some((pg, x_pt, y_pt)) = crate::pdf_painter::pdf_point_at_xy(x, y, pdf, &pdf_pane, scroll) {
                    pdf.move_draw(pg, x_pt, y_pt);
                    self.request_redraw();
                }
            }
            return;
        }
        if let Some(mut drag) = self.ui.image_resize.take() {
            let dx = x - drag.start_x;
            let dy = y - drag.start_y;
            let inv_ratio = drag.start_w.max(1.0) / drag.start_h.max(1.0);
            let dw_delta = match drag.handle {
                2 | 3 | 4 => dx,
                0 | 6 | 7 => -dx,
                5 => dy * inv_ratio,
                1 => -dy * inv_ratio,
                _ => dx,
            };
            let max_w = self.painter.last_metrics.primary.text_area_w.max(120.0);
            drag.live_w = (drag.start_w + dw_delta).clamp(64.0, max_w).round();
            let h_id = drag.handle;
            self.ui.image_resize = Some(drag);
            let cid = match h_id {
                0 | 4 => IDC_SIZENWSE,
                2 | 6 => IDC_SIZENESW,
                3 | 7 => IDC_SIZEWE,
                _ => IDC_SIZENS,
            };
            unsafe { if let Ok(c) = LoadCursorW(None, cid) { SetCursor(Some(c)); } }
            self.request_redraw();
            return;
        }
        if self.dragging_splitter {
            self.ui.split_ratio = (x / self.ui.width.max(200.0)).clamp(0.25, 0.75);
            self.painter.invalidate_cache();
            self.request_redraw();
            return;
        }
        if self.ui.dragging_scroll {
            self.apply_scrollbar_drag_y(y);
            return;
        }
        if self.dragging_sel {
            let pane = self.ui.focused_pane;
            let rich = pane == 0 && self.is_rich_active();
            let idx = self.editing_tab_idx();
            let pos = if rich {
                match self.painter.hit_test_rich_doc(x, y, &self.tabs[idx], &self.ui, &self.vault.vault_root) {
                    Some(RichHitResult::TextByte { byte_pos }) => byte_pos,
                    _ => self.tabs[idx].cursor,
                }
            } else {
                self.painter.hit_test_source_dip(x, y, pane, &self.tabs[idx], &self.ui)
            };
            let t = &mut self.tabs[idx];
            t.cursor = pos;
            t.preferred_x = None;
            self.reset_caret_blink();
            self.request_redraw();
            return;
        }

        let hit = self.painter.hit_test_chrome(x, y, self.ui.width, self.ui.height, &self.tabs, &self.ui, &self.vault.vault_root);
        let prev_vtabs_hover = self.ui.vtabs_hover;
        let in_vtabs = self.ui.vertical_tabs
            && (self.ui.popover == PopoverKind::VertTabsMenu
                || (y >= self.painter.last_metrics.editor_top
                    && y < self.painter.last_metrics.editor_bottom
                    && x < crate::vault_painter::vtabs_draw_width(&self.ui, self.ui.width)));
        let new_vtabs_hover = if !self.ui.vertical_tabs {
            self.vtabs_hover_pending = false;
            false
        } else if self.ui.vtabs_pinned || self.ui.popover == PopoverKind::VertTabsMenu {
            self.vtabs_hover_pending = false;
            in_vtabs
        } else if !in_vtabs {
            if self.vtabs_hover_pending {
                self.vtabs_hover_pending = false;
                unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_VTABS_HOVER); }
            }
            false
        } else if self.ui.vtabs_hover {
            true
        } else {
            if !self.vtabs_hover_pending {
                self.vtabs_hover_pending = true;
                unsafe { SetTimer(Some(self.hwnd), TIMER_VTABS_HOVER, 140, None); }
            }
            false
        };
        self.ui.vtabs_hover = new_vtabs_hover;
        let prev_sel_btn = self.ui.hover_sel_btn;
        let prev = (
            (self.ui.hover_tab, self.ui.hover_tab_close, self.ui.hover_new_tab, self.ui.hover_tab_nav, self.ui.hover_caption, self.ui.hover_scroll),
            (self.ui.hover_status, self.ui.vault.hover_card, self.ui.vault.hover_folder, self.ui.vault.hover_nav),
            (self.ui.table_pick, self.ui.hover_tooltip.map(|t| t.0), self.ui.hover_region),
        );
        self.ui.hover_sel_btn = None;
        self.ui.hover_tab = None;
        self.ui.hover_tab_close = None;
        self.ui.hover_new_tab = false;
        self.ui.hover_tab_nav = None;
        self.ui.hover_caption = None;
        self.ui.hover_scroll = false;
        self.ui.hover_status = None;
        self.ui.vault.hover_card = None;
        self.ui.vault.hover_folder = None;
        self.ui.vault.hover_nav = None;
        let effective_hit = if matches!(hit, HitRegion::EditorPane(_)) && self.active_tab().pdf.is_some() {
            let pdf_pane = self.painter.last_metrics.pdf_pane(self.ui.width);
            self.active_tab()
                .pdf
                .as_ref()
                .and_then(|p| crate::pdf_painter::hit_test_pdf_toolbar(x, y, p, &pdf_pane))
                .unwrap_or(hit)
        } else {
            hit
        };
        self.ui.hover_region = effective_hit;
        self.ui.hover_tooltip = crate::note_chrome::chrome_tooltip(effective_hit)
            .map(|lbl| (lbl, x, if y < 40.0 { 44.0 } else { y + 20.0 }));

        let cursor_id = match effective_hit {
            HitRegion::TableGridPick(c, r) => {
                self.ui.table_pick = (c, r);
                IDC_HAND
            }
            HitRegion::Tab(i) => { self.ui.hover_tab = Some(i); IDC_ARROW }
            HitRegion::TabClose(i) => { self.ui.hover_tab = Some(i); self.ui.hover_tab_close = Some(i); IDC_ARROW }
            HitRegion::NewTab => { self.ui.hover_new_tab = true; IDC_ARROW }
            HitRegion::VaultToggleBtn => { self.ui.hover_tab_nav = Some(-2); IDC_ARROW }
            HitRegion::TabScrollLeft => { self.ui.hover_tab_nav = Some(-1); IDC_ARROW }
            HitRegion::TabScrollRight => { self.ui.hover_tab_nav = Some(1); IDC_ARROW }
            HitRegion::Caption(b) => { self.ui.hover_caption = Some(b); IDC_ARROW }
            HitRegion::Scrollbar => { self.ui.hover_scroll = true; IDC_ARROW }
            HitRegion::Splitter => IDC_SIZEWE,
            HitRegion::Status(act) => { self.ui.hover_status = Some(act); IDC_ARROW }
            HitRegion::VaultCard(i) | HitRegion::VaultCardPin(i) | HitRegion::VaultCardTrash(i) => { self.ui.vault.hover_card = Some(i); IDC_ARROW }
            HitRegion::VaultFolderRow(i) | HitRegion::VaultFolderRename(i) | HitRegion::VaultFolderDelete(i) => { self.ui.vault.hover_folder = Some(i); IDC_ARROW }
            HitRegion::VaultNavView(v) => { self.ui.vault.hover_nav = Some(v); IDC_ARROW }
            HitRegion::VaultSearchScopeToggle => IDC_HAND,
            HitRegion::StickyHeading(_) | HitRegion::GutterFold(_) => IDC_HAND,
            HitRegion::VaultSearchBox | HitRegion::VaultTaskInput => IDC_IBEAM,
            HitRegion::EditorPane(0) if self.is_rich_active() => {
                let idx = self.editing_tab_idx();
                let dist = (x - self.last_hover_pos.0).hypot(y - self.last_hover_pos.1);
                if self.tabs[idx].has_selection() || dist >= 1.8 {
                    self.last_hover_pos = (x, y);
                    let rhit = self.painter.hit_test_rich_doc(x, y, &self.tabs[idx], &self.ui, &self.vault.vault_root);
                    if let Some(RichHitResult::SelectionFmt { btn }) = rhit {
                        self.ui.hover_sel_btn = Some(btn);
                    }
                    let cid = match rhit {
                        None => IDC_ARROW,
                        Some(RichHitResult::ImageHandle { handle, .. }) => match handle {
                            0 | 4 => IDC_SIZENWSE,
                            2 | 6 => IDC_SIZENESW,
                            3 | 7 => IDC_SIZEWE,
                            _ => IDC_SIZENS,
                        },
                        Some(
                            RichHitResult::SelectionFmt { .. }
                            | RichHitResult::Image { .. }
                            | RichHitResult::ImageToolbar { .. }
                            | RichHitResult::ImageCaptionClick { .. }
                            | RichHitResult::TableAddRow { .. }
                            | RichHitResult::TableAddCol { .. }
                            | RichHitResult::CodeCopy { .. }
                            | RichHitResult::TaskCheckbox { .. }
                            | RichHitResult::Audio { .. }
                            | RichHitResult::Sketch { .. },
                        ) => IDC_HAND,
                        Some(RichHitResult::TextByte { byte_pos }) => {
                            let (li, col_b) = self.tabs[idx].engine.byte_to_line_col(byte_pos);
                            let ls = self.tabs[idx].engine.line_start_byte(li);
                            let le = self.tabs[idx].engine.line_end_byte(li, false);
                            let line_str = self.tabs[idx].engine.slice_to_string(ls, le);
                            if rich_link_at_line_byte(&line_str, col_b).is_some() { IDC_HAND } else { IDC_IBEAM }
                        }
                    };
                    unsafe { if let Ok(c) = LoadCursorW(None, cid) { SetCursor(Some(c)); } }
                } else {
                    self.ui.hover_sel_btn = prev_sel_btn;
                }
                let next = (
                    (self.ui.hover_tab, self.ui.hover_tab_close, self.ui.hover_new_tab, self.ui.hover_tab_nav, self.ui.hover_caption, self.ui.hover_scroll),
                    (self.ui.hover_status, self.ui.vault.hover_card, self.ui.vault.hover_folder, self.ui.vault.hover_nav),
                    (self.ui.table_pick, self.ui.hover_tooltip.map(|t| t.0), self.ui.hover_region),
                );
                if prev != next || prev_vtabs_hover != new_vtabs_hover || prev_sel_btn != self.ui.hover_sel_btn {
                    self.request_redraw();
                }
                return;
            }
            HitRegion::EditorPane(0) if self.active_tab().pdf.is_some() => {
                match self.active_tab().pdf.as_ref().map(|p| p.tool).unwrap_or_default() {
                    crate::pdf_viewer::PdfTool::Hand => IDC_HAND,
                    _ => IDC_ARROW,
                }
            }
            HitRegion::EditorPane(_) | HitRegion::FindQueryInput | HitRegion::FindReplaceInput => IDC_IBEAM,
            _ => IDC_ARROW,
        };
        unsafe { if let Ok(c) = LoadCursorW(None, cursor_id) { SetCursor(Some(c)); } }
        let next = (
            (self.ui.hover_tab, self.ui.hover_tab_close, self.ui.hover_new_tab, self.ui.hover_tab_nav, self.ui.hover_caption, self.ui.hover_scroll),
            (self.ui.hover_status, self.ui.vault.hover_card, self.ui.vault.hover_folder, self.ui.vault.hover_nav),
            (self.ui.table_pick, self.ui.hover_tooltip.map(|t| t.0), self.ui.hover_region),
        );
        if prev != next || prev_vtabs_hover != new_vtabs_hover || prev_sel_btn != self.ui.hover_sel_btn { self.request_redraw(); }
    }

    fn on_left_down(&mut self, x: f32, y: f32, shift: bool, alt: bool) {
        let hit = self.painter.hit_test_chrome(x, y, self.ui.width, self.ui.height, &self.tabs, &self.ui, &self.vault.vault_root);

        if self.ui.context_menu.open {
            if let HitRegion::ContextMenuRow(idx) = hit {
                self.apply_context_menu_row(idx);
                self.ui.context_menu.open = false;
                self.request_redraw();
                return;
            }
            self.ui.context_menu.open = false;
        }

        // Close popovers if clicked outside
        if self.ui.popover != PopoverKind::None
            && !matches!(
                hit,
                HitRegion::TitleShareBtn
                    | HitRegion::TitleThemeBtn
                    | HitRegion::VertTabsMenuBtn
                    | HitRegion::VertTabsTurnOff
                    | HitRegion::VertTabsSearch
                    | HitRegion::ReopenClosedTab(_)
                    | HitRegion::FmtFolderBtn
                    | HitRegion::FmtTextStyleBtn
                    | HitRegion::FmtTextColor
                    | HitRegion::TextColorOption(_)
                    | HitRegion::TemplateOption(_)
                    | HitRegion::FmtTable
                    | HitRegion::FmtInsertBtn
                    | HitRegion::ActionOverflowBtn
                    | HitRegion::ActionOverflowItem(_)
                    | HitRegion::FmtNoteStyle
                    | HitRegion::TableGridPick(_, _)
                    | HitRegion::InsertOption(_)
                    | HitRegion::StyleTemplate(_)
                    | HitRegion::StyleTint(_)
                    | HitRegion::TextStyleOption(_)
                    | HitRegion::ShareExportPdf
                    | HitRegion::SharePrint
                    | HitRegion::ShareBacklinks
                    | HitRegion::ShareHistory
                    | HitRegion::BacklinkOption(_)
                    | HitRegion::HistoryOption(_)
                    | HitRegion::NoteFontDown
                    | HitRegion::NoteFontUp
                    | HitRegion::NoteLineSpacing(_)
                    | HitRegion::ShareCopyImage
                    | HitRegion::ShareSaveImage
                    | HitRegion::ShareSaveDoc
                    | HitRegion::ShareCopyText
                    | HitRegion::MoveFolderItem(_)
                    | HitRegion::ThemeOption(_)
                    | HitRegion::PdfCustomColor
                    | HitRegion::PdfPickerSwatch(_)
                    | HitRegion::PdfRecentColor(_)
                    | HitRegion::PdfSvSquare
                    | HitRegion::PdfHueBar
                    | HitRegion::PdfOpacityBar
                    | HitRegion::OverlayBody
            )
        {
            self.ui.popover = PopoverKind::None;
        }

        // Route clicks inside an open live native PDF tab (toolbar + vector ink/highlight/rect canvas)
        if self.ui.overlay == OverlayKind::None
            && !(self.ui.vault.open && (self.ui.vault.view == VaultView::Tasks || self.ui.vault.gallery_mode))
            && matches!(hit, HitRegion::EditorPane(0))
            && self.active_tab().pdf.is_some()
        {
            let m = self.painter.last_metrics;
            if x >= m.primary.x && y >= m.editor_top {
                let pdf_pane = m.pdf_pane(self.ui.width);
                if let Some(pdf_hit) = self
                    .active_tab()
                    .pdf
                    .as_ref()
                    .and_then(|p| crate::pdf_painter::hit_test_pdf_toolbar(x, y, p, &pdf_pane))
                {
                    self.handle_pdf_action(pdf_hit, x, y);
                    return;
                }
                let scroll = self.active_tab().scroll_px as f32;
                let tool = self.active_tab().pdf.as_ref().map(|p| p.tool).unwrap_or_default();
                if tool == crate::pdf_viewer::PdfTool::Hand {
                    if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                        pdf.commit_active_text_box();
                    }
                    self.dragging_pdf_pan = Some((y, self.active_tab().scroll_px));
                    unsafe { SetCapture(self.hwnd); }
                    return;
                } else {
                    let hwnd = self.hwnd;
                    if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                        if let Some((pg, x_pt, y_pt)) =
                            crate::pdf_painter::pdf_point_at_xy(x, y, pdf, &pdf_pane, scroll)
                        {
                            if tool == crate::pdf_viewer::PdfTool::Text {
                                pdf.begin_draw(pg, x_pt, y_pt);
                                self.ensure_caret_visible();
                            } else {
                                pdf.commit_active_text_box();
                                unsafe { SetCapture(hwnd); }
                                pdf.begin_draw(pg, x_pt, y_pt);
                            }
                            self.request_redraw();
                            return;
                        } else if pdf.active_text_box.is_some() {
                            pdf.commit_active_text_box();
                            self.request_redraw();
                            return;
                        }
                    }
                }
            }
        }

        match hit {
            HitRegion::Caption(CaptionBtn::Minimize) => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
            },
            HitRegion::Caption(CaptionBtn::Maximize) => self.toggle_maximize(),
            HitRegion::Caption(CaptionBtn::Close) => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            HitRegion::Tab(i) => {
                if i < self.tabs.len() {
                    self.clear_pending_styles();
                    self.ui.active_tab = i;
                    self.ui.focused_pane = 0;
                    self.ui.popover = PopoverKind::None;
                    self.ui.selected_media_line = None;
                    self.ui.vault.gallery_mode = false;
                    self.ui.vault.search_focused = false;
                    self.ui.popup.kind = EditorPopupKind::None;
                    if self.ui.vault.view == VaultView::Tasks { self.ui.vault.view = VaultView::AllNotes; }
                    self.painter.invalidate_cache();
                    self.update_find_matches();
                    self.kick_lazy_indexer_if_needed();
                    self.refresh_active_note_meta();
                    self.reset_caret_blink();
                    self.sync_window_title();
                    self.request_redraw();
                }
            }
            HitRegion::TabClose(i) => self.close_tab(i),
            HitRegion::NewTab => self.new_tab(false),
            HitRegion::TitleSplitBtn => self.toggle_split(),
            HitRegion::TabScrollLeft => if self.ui.tab_scroll_idx > 0 { self.ui.tab_scroll_idx -= 1; self.request_redraw(); },
            HitRegion::TabScrollRight => if self.ui.tab_scroll_idx + 1 < self.tabs.len() { self.ui.tab_scroll_idx += 1; self.request_redraw(); },
            HitRegion::VaultToggleBtn => self.toggle_vault(),
            HitRegion::VertTabsMenuBtn => {
                self.ui.vtabs_hover = true;
                self.ui.popover = if self.ui.popover == PopoverKind::VertTabsMenu {
                    PopoverKind::None
                } else {
                    PopoverKind::VertTabsMenu
                };
                self.request_redraw();
            }
            HitRegion::VertTabsPin => {
                self.ui.vtabs_pinned = !self.ui.vtabs_pinned;
                self.settings.vtabs_pinned = self.ui.vtabs_pinned;
                if self.ui.vtabs_pinned {
                    self.ui.vtabs_hover = true;
                }
                self.painter.invalidate_cache();
                self.request_redraw();
                self.show_toast(if self.ui.vtabs_pinned { "Pinned vertical tabs" } else { "Unpinned vertical tabs" });
            }
            HitRegion::VertTabsTurnOff => {
                self.ui.popover = PopoverKind::None;
                self.ui.vtabs_hover = false;
                self.toggle_vertical_tabs();
            }
            HitRegion::VertTabsSearch => {
                self.ui.popover = PopoverKind::None;
                self.open_overlay(OverlayKind::TabSwitcher);
            }
            HitRegion::ReopenClosedTab(slot) => {
                self.ui.popover = PopoverKind::None;
                self.reopen_closed_tab(slot);
            }
            HitRegion::Status(StatusAction::LineCol) => self.open_overlay(OverlayKind::GoToLine),
            HitRegion::Status(StatusAction::Eol) => self.toggle_line_ending(),
            HitRegion::Status(StatusAction::Zoom) => self.set_font_size(16.0),
            HitRegion::Status(StatusAction::Wrap) => self.toggle_wrap(),
            HitRegion::Status(StatusAction::CleanMd) => self.toggle_source_mode(),
            HitRegion::Status(StatusAction::Theme) => self.set_theme(self.theme_kind.next()),
            HitRegion::Status(StatusAction::Help) => self.open_overlay(OverlayKind::Shortcuts),
            HitRegion::StickyHeading(line_idx) => self.goto_line(line_idx + 1, 1),
            HitRegion::GutterFold(line_idx) => { self.toggle_fold_line(line_idx); }
            HitRegion::ConflictReload => {
                let p = self.active_tab().path.clone();
                if let Some(path) = p { self.reload_tab_from_disk(&path); }
            }
            HitRegion::ConflictKeep => {
                let tab = self.active_tab_mut();
                tab.disk_conflict = false;
                if let Some(p) = tab.path.clone() { tab.disk_stamp = file_stamp(&p); }
                self.request_redraw();
            }
            HitRegion::FindQueryInput => { self.ui.find.focus_replace = false; self.request_redraw(); }
            HitRegion::FindReplaceInput => { self.ui.find.focus_replace = true; self.request_redraw(); }
            HitRegion::FindCase => { self.ui.find.case_sensitive = !self.ui.find.case_sensitive; self.update_find_matches(); self.request_redraw(); }
            HitRegion::FindWord => { self.ui.find.whole_word = !self.ui.find.whole_word; self.update_find_matches(); self.request_redraw(); }
            HitRegion::FindRegex => { self.ui.find.regex = !self.ui.find.regex; self.update_find_matches(); self.request_redraw(); }
            HitRegion::FindPreserveCase => { self.ui.find.preserve_case = !self.ui.find.preserve_case; self.request_redraw(); }
            HitRegion::FindPrev => self.step_match(false),
            HitRegion::FindNext => self.step_match(true),
            HitRegion::FindClose => { self.ui.overlay = OverlayKind::None; self.request_redraw(); }
            HitRegion::FindReplaceOne => self.replace_current_match(),
            HitRegion::FindReplaceAll => self.replace_all_matches(),
            HitRegion::PaletteRow(idx) => {
                self.activate_palette_or_outline_row(idx);
            }
            HitRegion::Splitter => {
                self.dragging_splitter = true;
                unsafe { SetCapture(self.hwnd); }
            }
            HitRegion::Scrollbar => {
                let m = self.painter.last_metrics;
                self.ui.dragging_scroll = true;
                if y >= m.scroll_thumb_y && y <= m.scroll_thumb_y + m.scroll_thumb_h {
                    self.dragging_scroll_offset = y - m.scroll_thumb_y;
                } else {
                    self.dragging_scroll_offset = m.scroll_thumb_h * 0.5;
                    self.apply_scrollbar_drag_y(y);
                }
                unsafe { SetCapture(self.hwnd); }
                self.request_redraw();
            }
            HitRegion::EditorPane(pane) | HitRegion::Gutter(pane) => {
                self.clear_pending_styles();
                self.ui.focused_pane = pane;
                self.ui.vault.search_focused = false;
                self.ui.vault.task_input_focused = false;
                self.ui.popup.kind = EditorPopupKind::None;
                if !matches!(self.ui.overlay, OverlayKind::Find | OverlayKind::Replace) {
                    self.ui.overlay = OverlayKind::None;
                }
                let now = Instant::now();
                let near = (x - self.last_click_pos.0).abs() < 6.0 && (y - self.last_click_pos.1).abs() < 6.0;
                if near && now.duration_since(self.last_click_time).as_millis() <= 420 {
                    self.click_count = (self.click_count % 3) + 1;
                } else {
                    self.click_count = 1;
                }
                self.last_click_time = now;
                self.last_click_pos = (x, y);
                let clicks = self.click_count;

                if pane == 0 && self.is_rich_active() {
                    let idx = self.editing_tab_idx();
                    if let Some(rhit) = self.painter.hit_test_rich_doc(x, y, &self.tabs[idx], &self.ui, &self.vault.vault_root) {
                        match rhit {
                            RichHitResult::SelectionFmt { btn } => {
                                match btn {
                                    0 => self.toggle_inline_wrap("**"),
                                    1 => self.toggle_inline_wrap("*"),
                                    2 => self.toggle_inline_wrap("=="),
                                    3 => self.toggle_inline_wrap("~~"),
                                    4 => self.toggle_inline_wrap("`"),
                                    _ => self.wrap_selection_as_link(),
                                }
                                return;
                            }
                            RichHitResult::ImageHandle { line_idx, handle } => {
                                self.ui.selected_media_line = Some(line_idx);
                                if let Some(ref doc) = self.painter.rich_doc {
                                    if let Some(blk) = doc.blocks.iter().find(|b| b.line_idx == line_idx) {
                                        if let BlockKind::Image { w, h, .. } = blk.kind {
                                            self.ui.image_resize = Some(ImageDragState {
                                                line_idx,
                                                handle,
                                                start_x: x,
                                                start_y: y,
                                                start_w: w,
                                                start_h: h,
                                                live_w: w,
                                            });
                                            unsafe { SetCapture(self.hwnd); }
                                        }
                                    }
                                }
                                self.request_redraw();
                                return;
                            }
                            RichHitResult::ImageToolbar { line_idx, action } => {
                                self.apply_image_action(line_idx, action);
                                return;
                            }
                            RichHitResult::ImageCaptionClick { line_idx } => {
                                self.apply_image_action(line_idx, ImageAction::EditCaption);
                                return;
                            }
                            RichHitResult::TableAddRow { line_idx } | RichHitResult::TableAddCol { line_idx } => {
                                let op = if matches!(rhit, RichHitResult::TableAddRow { .. }) { "add_row" } else { "add_col" };
                                self.modify_table_at_line(line_idx, 0, op);
                                return;
                            }
                            RichHitResult::CodeCopy { line_idx } => {
                                self.ui.selected_media_line = None;
                                self.copy_code_block_at_line(line_idx);
                                return;
                            }
                            RichHitResult::TaskCheckbox { line_idx } => {
                                self.ui.selected_media_line = None;
                                self.toggle_markdown_checkbox_at_line(line_idx);
                                return;
                            }
                            RichHitResult::Image { line_idx, path } => {
                                self.ui.selected_media_line = Some(line_idx);
                                let pos = self.active_tab().engine.line_start_byte(line_idx);
                                let tab = self.active_tab_mut();
                                tab.cursor = pos;
                                tab.anchor = pos;
                                if clicks >= 2 && path.exists() {
                                    self.ui.vault.lightbox_path = Some(path);
                                    self.ui.lightbox_line = Some(line_idx);
                                    self.ui.lightbox_crop_mode = false;
                                    self.ui.lightbox_crop = [0.08, 0.08, 0.92, 0.92];
                                    self.ui.overlay = OverlayKind::ImageLightbox;
                                }
                                self.request_redraw();
                                return;
                            }
                            RichHitResult::Sketch { line_idx, path } => {
                                self.ui.selected_media_line = Some(line_idx);
                                let pos = self.active_tab().engine.line_start_byte(line_idx);
                                let tab = self.active_tab_mut();
                                tab.cursor = pos;
                                tab.anchor = pos;
                                if clicks >= 2 && path.exists() {
                                    let paper = self.ui.vault.ink.paper;
                                    self.ui.vault.ink.load_fresh(load_ink_strokes(&path), paper);
                                    self.ui.vault.editing_sketch_path = Some(path);
                                    self.ui.overlay = OverlayKind::SketchModal;
                                }
                                self.request_redraw();
                                return;
                            }
                            RichHitResult::Audio { path } => {
                                self.ui.selected_media_line = None;
                                if self.voice.playing_file.as_deref() == Some(path.as_path()) {
                                    self.voice.stop_playback();
                                } else {
                                    let _ = self.voice.play_file(&path);
                                }
                                self.request_redraw();
                                return;
                            }
                            RichHitResult::TextByte { byte_pos } => {
                                self.ui.selected_media_line = None;
                                if clicks == 1 && ctrl_down() && !alt {
                                    if self.handle_link_ctrl_click(byte_pos) { return; }
                                }
                                self.apply_editor_click(byte_pos, clicks, shift, alt);
                                return;
                            }
                        }
                    }
                }
                self.ui.selected_media_line = None;

                let idx = if pane == 0 {
                    self.editing_tab_idx()
                } else {
                    self.ui.split_tab.unwrap_or(self.ui.active_tab).min(self.tabs.len().saturating_sub(1))
                };
                let pos = self.painter.hit_test_source_dip(x, y, pane, &self.tabs[idx], &self.ui);
                if clicks == 1 && !alt && !shift && !ctrl_down() {
                    if self.handle_markdown_checkbox_click(pos) { return; }
                }
                if clicks == 1 && ctrl_down() && !alt {
                    if self.handle_wikilink_ctrl_click(pos) { return; }
                }
                self.apply_editor_click(pos, clicks, shift, alt);
            }
            other => self.handle_ui_action(other, x, y),
        }
    }

    fn apply_editor_click(&mut self, pos: usize, clicks: u8, shift: bool, alt: bool) {
        let hwnd = self.hwnd;
        let mut start_drag = false;
        let tab = self.active_tab_mut();
        if alt && !shift {
            if let Some(ei) = tab.extra_carets.iter().position(|&(c, _)| c == pos) {
                tab.extra_carets.remove(ei);
            } else if pos != tab.cursor {
                tab.extra_carets.push((pos, pos));
            }
        } else if clicks == 2 {
            tab.extra_carets.clear();
            let (line, col_b) = tab.engine.byte_to_line_col(pos);
            let ls = tab.engine.line_start_byte(line);
            let lt = tab.engine.line_text(line);
            let (ws, we) = word_range_at(&lt, col_b);
            tab.anchor = ls + ws;
            tab.cursor = ls + we;
        } else if clicks == 3 {
            tab.extra_carets.clear();
            let (line, _) = tab.engine.byte_to_line_col(pos);
            tab.anchor = tab.engine.line_start_byte(line);
            tab.cursor = tab.engine.line_end_byte(line, true);
        } else {
            tab.extra_carets.clear();
            tab.cursor = pos;
            if !shift { tab.anchor = pos; }
            start_drag = true;
        }
        tab.preferred_x = None;
        tab.history.seal_current();
        if start_drag {
            self.dragging_sel = true;
            self.ui.selecting = true;
            unsafe { SetCapture(hwnd); }
        }
        self.reset_caret_blink();
        self.request_redraw();
    }

    fn on_key_down(&mut self, vk: VIRTUAL_KEY) -> bool {
        let ctrl = ctrl_down();
        let shift = shift_down();
        let alt = alt_down();

        if vk == VK_F1 {
            let next = if self.ui.overlay == OverlayKind::Shortcuts { OverlayKind::None } else { OverlayKind::Shortcuts };
            self.open_overlay(next);
            return true;
        }
        if vk == VK_ESCAPE {
            if self.ui.format_painter.take().is_some() {
                self.show_toast("Format Painter off");
                self.request_redraw();
                return true;
            }
            if self.ui.reading_mode && self.ui.overlay == OverlayKind::None && self.ui.popover == PopoverKind::None {
                self.ui.reading_mode = false;
                self.painter.invalidate_cache();
                self.request_redraw();
                return true;
            }
            if self.ui.context_menu.open {
                self.ui.context_menu.open = false;
                self.request_redraw();
                return true;
            }
            if self.ui.popover != PopoverKind::None {
                self.ui.popover = PopoverKind::None;
                self.request_redraw();
                return true;
            }
            if self.ui.popup.kind != EditorPopupKind::None {
                self.ui.popup.kind = EditorPopupKind::None;
                self.request_redraw();
                return true;
            }
            if self.ui.vault.search_focused || self.ui.vault.task_input_focused {
                self.ui.vault.search_focused = false;
                self.ui.vault.task_input_focused = false;
                self.request_redraw();
                return true;
            }
            if self.ui.overlay != OverlayKind::None {
                self.ui.overlay = OverlayKind::None;
                self.ui.vault.editing_sketch_path = None;
                self.request_redraw();
                return true;
            }
            if self.ui.selected_media_line.is_some() {
                self.ui.selected_media_line = None;
                self.request_redraw();
                return true;
            }
            if !self.active_tab().extra_carets.is_empty() {
                self.active_tab_mut().extra_carets.clear();
                self.request_redraw();
                return true;
            }
            if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                if pdf.active_text_box.take().is_some() {
                    self.request_redraw();
                    return true;
                }
                if pdf.search_open {
                    pdf.search_open = false;
                    pdf.search_hits.clear();
                    pdf.active_search_hit = None;
                    self.request_redraw();
                    return true;
                }
            }
            return false;
        }
        if vk == VK_F3 {
            if self.active_tab().pdf.as_ref().is_some_and(|p| p.search_open && !p.search_query.is_empty()) {
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    pdf.step_search(if shift { -1 } else { 1 });
                }
                self.scroll_to_pdf_current_page();
                self.request_redraw();
                return true;
            }
            if !self.ui.find.query.is_empty() { self.step_match(!shift); } else { self.open_overlay(OverlayKind::Find); }
            return true;
        }
        if vk == VK_F5 { self.run_command("reload"); return true; }

        if ctrl && alt {
            match vk.0 {
                0x4C /* L */ => { self.run_command("line_nums"); return true; }
                0x4D /* M */ => { self.run_command("clean_md"); return true; }
                0x4E /* N */ => { self.run_command("vault_new"); return true; }
                0x53 /* S */ => { self.toggle_split(); return true; }
                0x54 /* T */ => { self.open_daily_note(); return true; }
                0x56 /* V */ => { self.toggle_vertical_tabs(); return true; }
                0x5A /* Z */ => { self.run_command("focus_mode"); return true; }
                0x20 /* SPACE */ => { self.open_quick_capture_from_hotkey(); return true; }
                _ => {}
            }
        }
        if vk == VIRTUAL_KEY(0x7A) /* F11 */ {
            self.run_command("reading_mode");
            return true;
        }
        if alt && shift && !ctrl {
            match vk {
                VK_UP => { self.add_column_caret(false); return true; }
                VK_DOWN => { self.add_column_caret(true); return true; }
                VIRTUAL_KEY(0x43) /* C */ => { self.run_command("format_painter"); return true; }
                VIRTUAL_KEY(0x45) /* E */ => { self.expand_selection(); return true; }
                VIRTUAL_KEY(0x46) /* F */ => { self.run_smart_format(); return true; }
                _ => {}
            }
        }
        if alt && !ctrl && !shift && self.ui.overlay == OverlayKind::None && vk == VIRTUAL_KEY(0x48) /* H */ {
            self.open_history_popover();
            return true;
        }
        if alt && !ctrl && !shift && matches!(self.ui.overlay, OverlayKind::Find | OverlayKind::Replace) {
            match vk.0 {
                0x43 /* C */ => { self.ui.find.case_sensitive = !self.ui.find.case_sensitive; self.update_find_matches(); self.request_redraw(); return true; }
                0x57 /* W */ => { self.ui.find.whole_word = !self.ui.find.whole_word; self.update_find_matches(); self.request_redraw(); return true; }
                0x52 /* R */ => { self.ui.find.regex = !self.ui.find.regex; self.update_find_matches(); self.request_redraw(); return true; }
                0x50 /* P */ => { self.ui.find.preserve_case = !self.ui.find.preserve_case; self.request_redraw(); return true; }
                _ => {}
            }
        }
        if alt && !ctrl && !shift && self.ui.overlay == OverlayKind::None && !self.ui.vault.search_focused && !self.ui.vault.task_input_focused {
            match vk {
                VK_UP => { self.move_current_line(false); return true; }
                VK_DOWN => { self.move_current_line(true); return true; }
                VIRTUAL_KEY(0x55) /* U */ => { self.soft_undo_cursor(); return true; }
                VIRTUAL_KEY(0x5A) /* Z */ => { self.toggle_wrap(); return true; }
                _ => {}
            }
        }
        if ctrl && !alt {
            let ed_focus = self.ui.overlay == OverlayKind::None && !self.ui.vault.search_focused && !self.ui.vault.task_input_focused;
            match vk.0 {
                0x42 /* B */ => {
                    if shift && self.ui.overlay == OverlayKind::None {
                        self.open_backlinks_popover();
                    } else if ed_focus && self.active_tab().is_markdown {
                        self.toggle_inline_wrap("**");
                    } else if self.ui.overlay == OverlayKind::None {
                        self.toggle_vault();
                    }
                    return true;
                }
                0x49 /* I */ if ed_focus && self.active_tab().is_markdown => {
                    self.toggle_inline_wrap("*");
                    return true;
                }
                0x55 /* U */ if ed_focus && self.active_tab().is_markdown => {
                    self.toggle_inline_wrap_pair("<u>", "</u>");
                    return true;
                }
                0x4B /* K */ if !shift && ed_focus && self.active_tab().is_markdown => {
                    self.wrap_selection_as_link();
                    return true;
                }
                0x4C /* L */ if !shift && ed_focus && self.active_tab().is_markdown => {
                    self.set_paragraph_alignment(TextAlign::Left);
                    return true;
                }
                0x45 /* E */ if !shift && ed_focus && self.active_tab().is_markdown => {
                    self.set_paragraph_alignment(TextAlign::Center);
                    return true;
                }
                0x52 /* R */ if !shift && ed_focus && self.active_tab().is_markdown => {
                    self.set_paragraph_alignment(TextAlign::Right);
                    return true;
                }
                0x4A /* J */ if shift && ed_focus && self.active_tab().is_markdown => {
                    self.set_paragraph_alignment(TextAlign::Justify);
                    return true;
                }
                0x58 /* X */ if shift && ed_focus && self.active_tab().is_markdown => {
                    self.toggle_inline_wrap("~~");
                    return true;
                }
                0x48 /* H */ if shift && ed_focus && self.active_tab().is_markdown => {
                    self.toggle_inline_wrap("==");
                    return true;
                }
                0xC0 /* ` */ if ed_focus && self.active_tab().is_markdown => {
                    self.toggle_inline_wrap("`");
                    return true;
                }
                0x31 /* 1 */ | 0x32 /* 2 */ | 0x33 /* 3 */ if !shift && ed_focus && self.active_tab().is_markdown => {
                    let p = match vk.0 { 0x31 => "# ", 0x32 => "## ", _ => "### " };
                    self.set_line_heading_prefix(p);
                    return true;
                }
                0x46 /* F */ if shift => { self.open_new_folder_modal(); return true; }
                0x4E /* N */ => {
                    if shift {
                        self.open_quick_capture_from_hotkey();
                    } else {
                        self.new_tab(false);
                    }
                    return true;
                }
                0x4F /* O */ => {
                    if shift { self.open_overlay(OverlayKind::Outline); } else { self.dialog_open(); }
                    return true;
                }
                0x53 /* S */ => { if shift { self.dialog_save_as(); } else { self.save_active(); } return true; }
                0x57 /* W */ => { self.close_tab(self.editing_tab_idx()); return true; }
                0x41 /* A */ if shift => { self.open_overlay(OverlayKind::TabSwitcher); return true; }
                0xDC /* \ */ if self.ui.overlay == OverlayKind::None => { self.toggle_vault(); return true; }
                0x46 /* F */ => {
                    if self.active_tab().pdf.is_some() {
                        if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                            pdf.commit_active_text_box();
                            pdf.search_open = true;
                            if !pdf.search_query.is_empty() && pdf.search_hits.is_empty() {
                                pdf.run_search();
                            }
                        }
                        self.scroll_to_pdf_current_page();
                        self.ensure_caret_visible();
                        self.request_redraw();
                    } else {
                        self.open_overlay(OverlayKind::Find);
                    }
                    return true;
                }
                0x48 /* H */ => {
                    if self.active_tab().pdf.is_some() {
                        if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                            pdf.commit_active_text_box();
                            pdf.search_open = true;
                        }
                        self.request_redraw();
                    } else {
                        self.open_overlay(OverlayKind::Replace);
                    }
                    return true;
                }
                0x47 /* G */ => {
                    if self.active_tab().pdf.is_none() {
                        self.open_overlay(OverlayKind::GoToLine);
                    }
                    return true;
                }
                0x50 /* P */ => {
                    if shift { self.print_active_note(); } else { self.open_overlay(OverlayKind::Palette); }
                    return true;
                }
                0x54 /* T */ if shift => { self.set_theme(self.theme_kind.next()); return true; }
                0x5A /* Z */ => {
                    if self.ui.overlay == OverlayKind::SketchModal {
                        if shift { self.ui.vault.ink.redo(); } else { self.ui.vault.ink.undo(); }
                        self.request_redraw();
                        return true;
                    }
                    if self.ui.overlay != OverlayKind::None || self.ui.vault.search_focused || self.ui.vault.task_input_focused {
                        return true;
                    }
                    if self.active_tab().pdf.is_some() {
                        if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                            let pg = pdf.current_page;
                            if shift { pdf.redo_page(pg); } else { pdf.undo_page(pg); }
                        }
                        self.request_redraw();
                        return true;
                    }
                    if shift { self.redo(); } else { self.undo(); }
                    return true;
                }
                0x59 /* Y */ => {
                    if self.ui.overlay == OverlayKind::SketchModal {
                        self.ui.vault.ink.redo();
                        self.request_redraw();
                        return true;
                    }
                    if self.ui.overlay != OverlayKind::None || self.ui.vault.search_focused || self.ui.vault.task_input_focused {
                        return true;
                    }
                    if self.active_tab().pdf.is_some() {
                        if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                            let pg = pdf.current_page;
                            pdf.redo_page(pg);
                        }
                        self.request_redraw();
                        return true;
                    }
                    self.redo();
                    return true;
                }
                0x41 /* A */ if self.ui.overlay == OverlayKind::None => {
                    if self.ui.vault.search_focused || self.ui.vault.task_input_focused {
                        return true;
                    }
                    let tab = self.active_tab_mut();
                    tab.extra_carets.clear();
                    tab.anchor = 0;
                    tab.cursor = tab.engine.len_bytes();
                    self.request_redraw();
                    return true;
                }
                0x43 /* C */ if self.ui.overlay == OverlayKind::None => {
                    if self.ui.vault.search_focused {
                        let q = self.ui.vault.search_query.clone();
                        let _ = set_clipboard_text(self.hwnd, &q);
                        return true;
                    }
                    if self.ui.vault.task_input_focused {
                        let q = self.ui.vault.task_input.clone();
                        let _ = set_clipboard_text(self.hwnd, &q);
                        return true;
                    }
                    self.copy_selection();
                    return true;
                }
                0x58 /* X */ if self.ui.overlay == OverlayKind::None => {
                    if self.ui.vault.search_focused {
                        let q = std::mem::take(&mut self.ui.vault.search_query);
                        let _ = set_clipboard_text(self.hwnd, &q);
                        let _ = self.refresh_vault(false);
                        self.request_redraw();
                        return true;
                    }
                    if self.ui.vault.task_input_focused {
                        let q = std::mem::take(&mut self.ui.vault.task_input);
                        let _ = set_clipboard_text(self.hwnd, &q);
                        self.request_redraw();
                        return true;
                    }
                    self.cut_selection();
                    return true;
                }
                0x56 /* V */ => { self.paste_clipboard(); return true; }
                0x44 /* D */ if ed_focus => {
                    if shift { self.duplicate_line(); } else { self.add_next_match_cursor(); }
                    return true;
                }
                0x4A /* J */ if ed_focus => { self.join_selected_lines(); return true; }
                0xBF /* / */ if ed_focus => { self.toggle_comment(); return true; }
                0xDB /* [ */ if shift && ed_focus => { self.toggle_fold_at_caret(); return true; }
                0xDD /* ] */ if shift && ed_focus => { self.unfold_at_caret(); return true; }
                0x4B /* K */ if shift && ed_focus => { self.delete_current_line(); return true; }
                0xBB /* = */ | 0x6B /* + */ => {
                    let idx = self.editing_tab_idx();
                    if let Some(ref mut pdf) = self.tabs[idx].pdf {
                        let old_z = pdf.zoom.max(0.1);
                        pdf.zoom = (pdf.zoom + 0.15).clamp(0.45, 3.0);
                        let zr = (pdf.zoom / old_z) as f64;
                        self.tabs[idx].scroll_px *= zr;
                        self.tabs[idx].target_scroll_px *= zr;
                        self.request_redraw();
                    } else {
                        self.zoom_by(1.0);
                    }
                    return true;
                }
                0xBD /* - */ | 0x6D /* - */ => {
                    let idx = self.editing_tab_idx();
                    if let Some(ref mut pdf) = self.tabs[idx].pdf {
                        let old_z = pdf.zoom.max(0.1);
                        pdf.zoom = (pdf.zoom - 0.15).clamp(0.45, 3.0);
                        let zr = (pdf.zoom / old_z) as f64;
                        self.tabs[idx].scroll_px *= zr;
                        self.tabs[idx].target_scroll_px *= zr;
                        self.request_redraw();
                    } else {
                        self.zoom_by(-1.0);
                    }
                    return true;
                }
                0x30 /* 0 */ | 0x60 /* num0 */ => {
                    let idx = self.editing_tab_idx();
                    if let Some(ref mut pdf) = self.tabs[idx].pdf {
                        let old_z = pdf.zoom.max(0.1);
                        pdf.zoom = 1.15;
                        let zr = (pdf.zoom / old_z) as f64;
                        self.tabs[idx].scroll_px *= zr;
                        self.tabs[idx].target_scroll_px *= zr;
                        self.request_redraw();
                    } else {
                        self.set_font_size(16.0);
                    }
                    return true;
                }
                _ => {}
            }
            if vk == VK_TAB && self.tabs.len() > 1 {
                if shift {
                    self.ui.active_tab = (self.ui.active_tab + self.tabs.len() - 1) % self.tabs.len();
                } else {
                    self.ui.active_tab = (self.ui.active_tab + 1) % self.tabs.len();
                }
                self.ensure_tab_visible_in_strip(self.ui.active_tab);
                self.painter.invalidate_cache();
                self.refresh_active_note_meta();
                self.sync_window_title();
                self.request_redraw();
                return true;
            }
        }

        // Delete selected inline photo/sketch cleanly on Delete/Backspace
        if (vk == VK_DELETE || vk == VK_BACK) && self.ui.overlay == OverlayKind::None {
            if let Some(line_idx) = self.ui.selected_media_line.take() {
                let tab = self.active_tab_mut();
                if line_idx < tab.engine.line_count() {
                    let ls = tab.engine.line_start_byte(line_idx);
                    let le = tab.engine.line_end_byte(line_idx, true);
                    tab.engine.delete_range(ls, le);
                    tab.cursor = ls.min(tab.engine.len_bytes());
                    tab.anchor = tab.cursor;
                    tab.revision += 1;
                    tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Remove Media", CoalesceKind::None);
                    self.arm_wal_timer();
                    self.refresh_active_note_meta();
                    self.request_redraw();
                    return true;
                }
            }
        }

        match self.ui.overlay {
            OverlayKind::Find | OverlayKind::Replace => match vk {
                VK_RETURN => {
                    if self.ui.overlay == OverlayKind::Replace && self.ui.find.focus_replace {
                        self.replace_current_match();
                    } else {
                        self.step_match(!shift);
                    }
                    return true;
                }
                VK_TAB => {
                    if self.ui.overlay == OverlayKind::Replace {
                        self.ui.find.focus_replace = !self.ui.find.focus_replace;
                        self.request_redraw();
                    }
                    return true;
                }
                VK_BACK => {
                    if self.ui.find.focus_replace { self.ui.find.replace.pop(); }
                    else { self.ui.find.query.pop(); self.update_find_matches(); }
                    self.request_redraw();
                    return true;
                }
                _ => return false,
            },
            OverlayKind::GoToLine => match vk {
                VK_RETURN => {
                    if let Ok(line1) = self.ui.overlay_input.trim().parse::<usize>() { self.goto_line(line1, 1); }
                    self.ui.overlay = OverlayKind::None;
                    self.request_redraw();
                    return true;
                }
                VK_BACK => { self.ui.overlay_input.pop(); self.request_redraw(); return true; }
                _ => return false,
            },
            OverlayKind::Palette | OverlayKind::Outline | OverlayKind::TabSwitcher => {
                let count = self.palette_or_outline_count();
                match vk {
                    VK_DOWN => { if count > 0 { self.ui.palette_selected = (self.ui.palette_selected + 1) % count; self.request_redraw(); } return true; }
                    VK_UP => { if count > 0 { self.ui.palette_selected = (self.ui.palette_selected + count - 1) % count; self.request_redraw(); } return true; }
                    VK_RETURN => {
                        self.activate_palette_or_outline_row(self.ui.palette_selected);
                        return true;
                    }
                    VK_BACK => { self.ui.overlay_input.pop(); self.ui.palette_selected = 0; self.request_redraw(); return true; }
                    _ => return false,
                }
            }
            OverlayKind::QuickCapture | OverlayKind::LockNote | OverlayKind::UnlockNote | OverlayKind::NewFolder | OverlayKind::RenameFolder | OverlayKind::ImageCaption => match vk {
                VK_RETURN => { self.submit_modal_input(); return true; }
                VK_BACK => { self.ui.overlay_input.pop(); self.request_redraw(); return true; }
                _ => return false,
            },
            OverlayKind::SketchModal => {
                if vk == VK_DELETE || vk == VK_BACK {
                    if !self.ui.vault.ink.selected_strokes.is_empty() {
                        self.ui.vault.ink.delete_selected();
                        self.request_redraw();
                    }
                }
                return true;
            }
            OverlayKind::Shortcuts | OverlayKind::ImageLightbox => return true,
            OverlayKind::None => {}
        }

        if self.ui.vault.task_input_focused {
            match vk {
                VK_BACK => { self.ui.vault.task_input.pop(); self.request_redraw(); return true; }
                VK_RETURN => { self.submit_inline_task(); return true; }
                VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_DELETE | VK_TAB => return true,
                _ => {}
            }
        }
        if self.ui.vault.search_focused {
            match vk {
                VK_BACK => {
                    self.ui.vault.search_query.pop();
                    let _ = self.refresh_vault(false);
                    self.request_redraw();
                    return true;
                }
                VK_RETURN => {
                    if let Some(first) = self.ui.vault.notes.first().cloned() { self.open_vault_note(&first.abs_path); }
                    return true;
                }
                VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_DELETE | VK_TAB => return true,
                _ => {}
            }
        }

        if self.ui.popup.kind != EditorPopupKind::None {
            let count = self.inline_popup_count();
            match vk {
                VK_DOWN => { if count > 0 { self.ui.popup.selected = (self.ui.popup.selected + 1) % count; self.request_redraw(); } return true; }
                VK_UP => { if count > 0 { self.ui.popup.selected = (self.ui.popup.selected + count - 1) % count; self.request_redraw(); } return true; }
                VK_RETURN | VK_TAB => { self.apply_inline_popup(self.ui.popup.selected); return true; }
                _ => {}
            }
        }

        if self.active_tab().pdf.is_some() {
            let mut did_edit = false;
            let mut jump_page = None;
            if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                if let Some((_, _, _, _, ref mut body)) = pdf.active_text_box {
                    match vk {
                        VK_BACK => { body.pop(); did_edit = true; }
                        VK_RETURN => {
                            if shift {
                                body.push('\n');
                            } else {
                                pdf.commit_active_text_box();
                            }
                            did_edit = true;
                        }
                        _ => {}
                    }
                } else if pdf.search_open {
                    match vk {
                        VK_BACK => {
                            pdf.search_query.pop();
                            pdf.run_search();
                            did_edit = true;
                            jump_page = Some(pdf.current_page);
                        }
                        VK_RETURN => {
                            pdf.step_search(if shift { -1 } else { 1 });
                            did_edit = true;
                            jump_page = Some(pdf.current_page);
                        }
                        _ => {}
                    }
                } else if matches!(vk, VK_PRIOR | VK_NEXT | VK_HOME | VK_END) {
                    let next_pg = match vk {
                        VK_PRIOR => pdf.current_page.saturating_sub(1),
                        VK_NEXT => (pdf.current_page + 1).min(pdf.page_count.saturating_sub(1)),
                        VK_HOME => 0,
                        _ => pdf.page_count.saturating_sub(1),
                    };
                    pdf.current_page = next_pg;
                    jump_page = Some(next_pg);
                    did_edit = true;
                }
            }
            if let Some(pg) = jump_page {
                self.scroll_to_pdf_page(pg);
            }
            if did_edit {
                self.ensure_caret_visible();
                self.request_redraw();
                return true;
            }
            if matches!(vk, VK_BACK | VK_DELETE | VK_RETURN | VK_TAB | VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT) {
                return true;
            }
        }

        match vk {
            VK_LEFT => { self.move_horizontal(false, ctrl, shift); true }
            VK_RIGHT => { self.move_horizontal(true, ctrl, shift); true }
            VK_UP => { self.move_vertical(-1, shift); true }
            VK_DOWN => { self.move_vertical(1, shift); true }
            VK_PRIOR => {
                let step = self.painter.last_metrics.visible_lines.saturating_sub(2).max(1) as isize;
                self.move_vertical(-step, shift);
                true
            }
            VK_NEXT => {
                let step = self.painter.last_metrics.visible_lines.saturating_sub(2).max(1) as isize;
                self.move_vertical(step, shift);
                true
            }
            VK_HOME => { self.move_home_end(false, ctrl, shift); true }
            VK_END => { self.move_home_end(true, ctrl, shift); true }
            VK_BACK => { self.smart_backspace(ctrl); true }
            VK_DELETE => { self.delete_direction(true, ctrl); true }
            VK_RETURN => { self.insert_newline(); true }
            VK_TAB => { self.handle_tab(shift); true }
            _ => false,
        }
    }

    fn on_char(&mut self, ch: char) {
        if ch.is_control() { return; }
        match self.ui.overlay {
            OverlayKind::Find | OverlayKind::Replace => {
                if self.ui.find.focus_replace { self.ui.find.replace.push(ch); }
                else {
                    self.ui.find.query.push(ch);
                    self.update_find_matches();
                    if let Some(m) = self.ui.find.active_match.and_then(|i| self.ui.find.matches.get(i)).copied() {
                        self.select_and_reveal(m.start, m.end);
                    }
                }
                self.request_redraw();
            }
            OverlayKind::GoToLine => { if ch.is_ascii_digit() { self.ui.overlay_input.push(ch); self.request_redraw(); } }
            OverlayKind::Palette | OverlayKind::Outline | OverlayKind::TabSwitcher => {
                self.ui.overlay_input.push(ch);
                self.ui.palette_selected = 0;
                self.request_redraw();
            }
            OverlayKind::QuickCapture | OverlayKind::LockNote | OverlayKind::UnlockNote | OverlayKind::NewFolder | OverlayKind::RenameFolder | OverlayKind::ImageCaption => {
                self.ui.overlay_input.push(ch);
                self.request_redraw();
            }
            OverlayKind::Shortcuts | OverlayKind::SketchModal | OverlayKind::ImageLightbox => {}
            OverlayKind::None => {
                if self.active_tab().pdf.is_some() {
                    let mut search_changed = false;
                    let mut text_changed = false;
                    if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                        if let Some((_, _, _, _, ref mut body)) = pdf.active_text_box {
                            body.push(ch);
                            text_changed = true;
                        } else if pdf.search_open {
                            pdf.search_query.push(ch);
                            pdf.run_search();
                            search_changed = true;
                        }
                    }
                    if search_changed {
                        self.scroll_to_pdf_current_page();
                    }
                    if text_changed || search_changed {
                        self.ensure_caret_visible();
                        self.request_redraw();
                    }
                    return;
                }
                if self.ui.vault.task_input_focused {
                    self.ui.vault.task_input.push(ch);
                    self.request_redraw();
                    return;
                }
                if self.ui.vault.search_focused {
                    self.ui.vault.search_query.push(ch);
                    self.ui.vault.drawer_scroll = 0.0;
                    let _ = self.refresh_vault(false);
                    self.request_redraw();
                    return;
                }
                if self.try_auto_pair_char(ch) {
                    return;
                }
                let mut buf = [0u8; 4];
                self.insert_user_text(ch.encode_utf8(&mut buf));
            }
        }
    }

    fn clear_pending_styles(&mut self) {
        self.ui.pending_bold = false;
        self.ui.pending_italic = false;
        self.ui.pending_underline = false;
        self.ui.pending_strike = false;
        self.ui.pending_highlight = false;
        self.ui.pending_text_color = None;
    }

    fn insert_user_text(&mut self, text: &str) {
        if text.is_empty() || self.active_tab().read_only { return; }
        self.ui.selected_media_line = None;
        let has_pending = self.ui.pending_bold
            || self.ui.pending_italic
            || self.ui.pending_underline
            || self.ui.pending_strike
            || self.ui.pending_highlight
            || self.ui.pending_text_color.is_some();
        let is_word_char = text.chars().all(|c| !c.is_whitespace());
        if has_pending && self.is_rich_active() && self.active_tab().extra_carets.is_empty() && !self.active_tab().has_selection() {
            if is_word_char {
                let pb = self.ui.pending_bold;
                let pi = self.ui.pending_italic;
                let pu = self.ui.pending_underline;
                let ps = self.ui.pending_strike;
                let ph = self.ui.pending_highlight;
                let pc = self.ui.pending_text_color.clone();
                self.clear_pending_styles();
                let mut pre = String::new();
                let mut suf = String::new();
                if let Some(hex) = pc {
                    pre.push_str(&format!("<span style=\"color:{hex}\">"));
                    suf.insert_str(0, "</span>");
                }
                if ph { pre.push_str("=="); suf.insert_str(0, "=="); }
                if ps { pre.push_str("~~"); suf.insert_str(0, "~~"); }
                if pu { pre.push_str("<u>"); suf.insert_str(0, "</u>"); }
                if pb { pre.push_str("**"); suf.insert_str(0, "**"); }
                if pi { pre.push('*'); suf.insert(0, '*'); }
                let wrapped = format!("{pre}{text}{suf}");
                let caret_back = suf.len();
                {
                    let tab = self.active_tab_mut();
                    let old_lines = tab.engine.line_count();
                    let (edit_line, _) = tab.engine.byte_to_line_col(tab.cursor);
                    let after = tab.engine.insert(tab.cursor, &wrapped) + wrapped.len();
                    tab.cursor = after - caret_back;
                    tab.anchor = tab.cursor;
                    let new_lines = tab.engine.line_count();
                    tab.display.adjust_for_line_delta(edit_line, new_lines as isize - old_lines as isize);
                    tab.preferred_x = None;
                    tab.revision += 1;
                    tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Type", CoalesceKind::TypingWord);
                }
                self.ensure_caret_visible();
                self.reset_caret_blink();
                self.arm_wal_timer();
                self.update_inline_popup();
                self.sync_window_title();
                self.request_redraw();
                return;
            }
        }
        let coalesce = if self.active_tab().extra_carets.is_empty() && text.len() <= 4 && is_word_char {
            CoalesceKind::TypingWord
        } else {
            CoalesceKind::None
        };
        let label = if text == "\n" || text == "\r\n" { "Newline" } else if text.len() > 8 { "Paste" } else { "Type" };

        {
            let tab = self.active_tab_mut();
            let old_lines = tab.engine.line_count();
            let edit_pos = if tab.extra_carets.is_empty() {
                tab.cursor.min(tab.anchor)
            } else {
                tab.extra_carets.iter().map(|&(c, a)| c.min(a)).min().unwrap_or(tab.cursor).min(tab.cursor.min(tab.anchor))
            };
            let (edit_line, _) = tab.engine.byte_to_line_col(edit_pos);

            if tab.extra_carets.is_empty() {
                let (s, e) = tab.selection_range().unwrap_or((tab.cursor, tab.cursor));
                let after = if s != e { tab.engine.replace(s, e, text) } else { tab.engine.insert(s, text) + text.len() };
                tab.cursor = after;
                tab.anchor = after;
            } else {
                // Merge overlapping/adjacent multi-cursor ranges before editing back-to-front.
                let mut raw_ranges: Vec<(usize, usize, bool)> = Vec::with_capacity(1 + tab.extra_carets.len());
                raw_ranges.push((tab.cursor.min(tab.anchor), tab.cursor.max(tab.anchor), true));
                for &(c, a) in &tab.extra_carets {
                    raw_ranges.push((c.min(a), c.max(a), false));
                }
                raw_ranges.sort_by_key(|&(s, e, _)| (s, e));
                let mut merged: Vec<(usize, usize, bool)> = Vec::with_capacity(raw_ranges.len());
                for (s, e, is_main) in raw_ranges {
                    if let Some(last) = merged.last_mut() {
                        if s < last.1 || (s == last.1 && s == e && last.0 == last.1) {
                            last.1 = last.1.max(e);
                            last.2 |= is_main;
                            continue;
                        }
                    }
                    merged.push((s, e, is_main));
                }
                merged.reverse();
                let mut updated: Vec<(usize, usize, bool)> = Vec::with_capacity(merged.len());
                for (s, e, is_main) in merged {
                    let removed = e - s;
                    let after = if s != e { tab.engine.replace(s, e, text) } else { tab.engine.insert(s, text) + text.len() };
                    let delta = text.len() as isize - removed as isize;
                    for prev in &mut updated {
                        prev.0 = (prev.0 as isize + delta).max(0) as usize;
                        prev.1 = (prev.1 as isize + delta).max(0) as usize;
                    }
                    updated.push((after, after, is_main));
                }
                tab.extra_carets.clear();
                for (c, a, is_main) in updated {
                    if is_main { tab.cursor = c; tab.anchor = a; } else { tab.extra_carets.push((c, a)); }
                }
            }
            let new_lines = tab.engine.line_count();
            tab.display.adjust_for_line_delta(edit_line, new_lines as isize - old_lines as isize);
            tab.preferred_x = None;
            tab.revision += 1;
            tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, label, coalesce);
        }
        self.ensure_caret_visible();
        self.reset_caret_blink();
        self.arm_wal_timer();
        self.update_inline_popup();
        self.sync_window_title();
        self.request_redraw();
    }

    fn insert_media_markdown(&mut self, tag_line: &str) {
        if self.active_tab().read_only || self.active_tab().pdf.is_some() {
            self.show_toast("Cannot insert media into read-only or PDF tab");
            return;
        }
        // Ensure Rich visual mode is active so pasted images appear immediately — never raw markdown!
        if !self.ui.clean_markdown || self.active_tab().view_source {
            self.ui.clean_markdown = true;
            self.settings.clean_markdown = true;
            let t = self.active_tab_mut();
            t.view_source = false;
            t.is_markdown = true;
        }
        let eol = self.active_tab().line_ending.as_str().to_owned();
        let at_empty_line = {
            let tab = self.active_tab();
            let (l, _) = tab.engine.byte_to_line_col(tab.cursor);
            tab.engine.line_text(l).trim().is_empty()
        };
        if at_empty_line {
            let tab = self.active_tab_mut();
            let (l, _) = tab.engine.byte_to_line_col(tab.cursor);
            let ls = tab.engine.line_start_byte(l);
            let le = tab.engine.line_end_byte(l, false);
            let after = tab.engine.replace(ls, le, &format!("{tag_line}{eol}"));
            tab.cursor = after;
            tab.anchor = after;
            tab.revision += 1;
            tab.history.record(tab.engine.clone(), after, after, "Insert Photo", CoalesceKind::None);
            self.ensure_caret_visible();
            self.arm_wal_timer();
        } else {
            self.insert_user_text(&format!("{eol}{tag_line}{eol}"));
        }
        self.reset_caret_blink();
        self.painter.invalidate_cache();
        self.request_redraw();
    }

    fn smart_backspace(&mut self, word: bool) {
        if self.active_tab().read_only { return; }
        if self.is_rich_active() && !word && !self.active_tab().has_selection() {
            let tab = self.active_tab();
            let (l, col_b) = tab.engine.byte_to_line_col(tab.cursor);
            let lt = tab.engine.line_text(l);
            let in_code = is_line_in_fence(&tab.engine, l);
            let trim_len = lt.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
            let after = &lt[trim_len..];
            let prefix_len = if in_code {
                None
            } else if after.starts_with("- [ ] ")
                || after.starts_with("- [x] ")
                || after.starts_with("- [X] ")
                || after.starts_with("* [ ] ")
                || after.starts_with("* [x] ")
                || after.starts_with("* [X] ")
            {
                Some(trim_len + 6)
            } else if after.starts_with("> [!STICKY] ") {
                Some(trim_len + 12)
            } else if after.starts_with("> [!WARNING] ") || after.starts_with("> [!CAUTION] ") {
                Some(trim_len + 13)
            } else if after.starts_with("> [!NOTE] ") {
                Some(trim_len + 10)
            } else if after.starts_with("> [!TIP] ") {
                Some(trim_len + 9)
            } else if after.starts_with("###### ") {
                Some(trim_len + 7)
            } else if after.starts_with("##### ") {
                Some(trim_len + 6)
            } else if after.starts_with("#### ") {
                Some(trim_len + 5)
            } else if after.starts_with("### ") {
                Some(trim_len + 4)
            } else if after.starts_with("## ") {
                Some(trim_len + 3)
            } else if after.starts_with("# ") || after.starts_with("- ") || after.starts_with("* ") || after.starts_with("> ") {
                Some(trim_len + 2)
            } else if let Some((_, rest)) = parse_numbered_prefix(after) {
                let plen = after.len() - rest.len();
                Some(trim_len + plen)
            } else {
                None
            };
            if let Some(plen) = prefix_len {
                if col_b == plen {
                    // Outdent nested lists one indent step before stripping the marker cleanly.
                    let drop_end = if trim_len > 0 && (after.starts_with("- ") || after.starts_with("* ") || after.starts_with("- [") || after.starts_with("* [") || parse_numbered_prefix(after).is_some()) {
                        if lt.starts_with('\t') { 1 } else { trim_len.min(2) }
                    } else {
                        plen
                    };
                    let tab_m = self.active_tab_mut();
                    let ls = tab_m.engine.line_start_byte(l);
                    tab_m.engine.delete_range(ls, ls + drop_end);
                    let np = ls + (plen - drop_end);
                    tab_m.cursor = np;
                    tab_m.anchor = np;
                    tab_m.revision += 1;
                    tab_m.history.record(tab_m.engine.clone(), np, np, "Clear Formatting", CoalesceKind::None);
                    if drop_end < plen {
                        self.renumber_lists_at(l);
                    }
                    self.arm_wal_timer();
                    self.request_redraw();
                    return;
                }
            }
        }
        // Helix Backspace: delete empty pair (`(|)`, `"|"`) in one stroke
        if !word && !self.active_tab().read_only && !self.active_tab().has_selection() && self.active_tab().extra_carets.is_empty() {
            let pair_bounds = {
                let tab = self.active_tab();
                let (l, col_b) = tab.engine.byte_to_line_col(tab.cursor);
                let lt = tab.engine.line_text(l);
                if col_b <= lt.len() && lt.is_char_boundary(col_b) && should_delete_empty_pair(&lt[..col_b], &lt[col_b..]) {
                    if let (Some(prev_c), Some(next_c)) = (lt[..col_b].chars().next_back(), lt[col_b..].chars().next()) {
                        let ls = tab.engine.line_start_byte(l);
                        Some((ls + col_b - prev_c.len_utf8(), ls + col_b + next_c.len_utf8()))
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some((ds, de)) = pair_bounds {
                let tab_m = self.active_tab_mut();
                tab_m.engine.delete_range(ds, de);
                tab_m.cursor = ds;
                tab_m.anchor = ds;
                tab_m.revision += 1;
                tab_m.history.record(tab_m.engine.clone(), ds, ds, "Delete pair", CoalesceKind::None);
                self.ensure_caret_visible();
                self.reset_caret_blink();
                self.arm_wal_timer();
                self.sync_window_title();
                self.request_redraw();
                return;
            }
        }
        self.delete_direction(false, word);
    }

    fn try_auto_pair_char(&mut self, ch: char) -> bool {
        if self.active_tab().read_only || !self.active_tab().extra_carets.is_empty() {
            return false;
        }
        let is_md = self.active_tab().is_markdown;
        let sel = self.active_tab().selection_range();
        let outcome = {
            let tab = self.active_tab();
            if sel.is_some() {
                auto_pair_action("", "", true, is_md, ch)
            } else {
                let (l, col_b) = tab.engine.byte_to_line_col(tab.cursor);
                let lt = tab.engine.line_text(l);
                if col_b <= lt.len() && lt.is_char_boundary(col_b) {
                    auto_pair_action(&lt[..col_b], &lt[col_b..], false, is_md, ch)
                } else {
                    AutoPairOutcome::None
                }
            }
        };
        match outcome {
            AutoPairOutcome::None => false,
            AutoPairOutcome::SkipClose => {
                let tab = self.active_tab_mut();
                let next = (tab.cursor + ch.len_utf8()).min(tab.engine.len_bytes());
                tab.cursor = next;
                tab.anchor = next;
                tab.preferred_x = None;
                self.ensure_caret_visible();
                self.reset_caret_blink();
                self.update_inline_popup();
                self.request_redraw();
                true
            }
            AutoPairOutcome::InsertPair(open, close) => {
                let pair_s = format!("{open}{close}");
                let open_len = open.len_utf8();
                let tab = self.active_tab_mut();
                let pos = tab.cursor;
                tab.engine.insert(pos, &pair_s);
                tab.cursor = pos + open_len;
                tab.anchor = tab.cursor;
                tab.preferred_x = None;
                tab.revision += 1;
                tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Auto-pair", CoalesceKind::None);
                self.ensure_caret_visible();
                self.reset_caret_blink();
                self.arm_wal_timer();
                self.update_inline_popup();
                self.sync_window_title();
                self.request_redraw();
                true
            }
            AutoPairOutcome::WrapSelection(open, close) => {
                let Some((s, e)) = sel else { return false };
                let tab = self.active_tab_mut();
                let inner = tab.engine.slice_to_string(s, e);
                let wrapped = format!("{open}{inner}{close}");
                tab.engine.replace(s, e, &wrapped);
                let open_len = open.len_utf8();
                tab.anchor = s + open_len;
                tab.cursor = s + open_len + inner.len();
                tab.preferred_x = None;
                tab.revision += 1;
                tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Wrap selection", CoalesceKind::None);
                self.ensure_caret_visible();
                self.reset_caret_blink();
                self.arm_wal_timer();
                self.sync_window_title();
                self.request_redraw();
                true
            }
        }
    }

    fn insert_newline(&mut self) {
        if self.active_tab().read_only { return; }
        // In Rich Markdown tables, Enter advances/adds row cleanly instead of splitting `| col |` lines.
        if !self.active_tab().has_selection() && self.active_tab().extra_carets.is_empty() && self.is_rich_active() {
            let tab = self.active_tab();
            let (line, _) = tab.engine.byte_to_line_col(tab.cursor);
            let lt = tab.engine.line_text(line);
            if !is_line_in_fence(&tab.engine, line)
                && lt.trim_start().starts_with('|')
                && !slate_core::is_table_separator(&lt)
                && slate_core::unescaped_pipe_indices(&lt).len() >= 2
            {
                let eol = tab.line_ending.as_str().to_owned();
                let total = tab.engine.line_count();
                let mut next_l = line + 1;
                if next_l < total && slate_core::is_table_separator(&tab.engine.line_text(next_l)) {
                    next_l += 1;
                }
                if next_l < total && tab.engine.line_text(next_l).trim_start().starts_with('|') {
                    let nlt = tab.engine.line_text(next_l);
                    let ranges = slate_core::split_table_cell_ranges(&nlt);
                    let col0 = ranges.first().map(|r| r.0).unwrap_or(1);
                    let pos = tab.engine.line_start_byte(next_l) + col0;
                    let t = self.active_tab_mut();
                    t.cursor = pos;
                    t.anchor = pos;
                    self.ensure_caret_visible();
                    self.reset_caret_blink();
                    self.request_redraw();
                } else {
                    let cols = slate_core::split_table_cell_ranges(&lt).len().max(1);
                    let row = format!("{eol}|{}", "     |".repeat(cols));
                    let insert_after_line = if line + 1 < total && slate_core::is_table_separator(&tab.engine.line_text(line + 1)) {
                        line + 1
                    } else {
                        line
                    };
                    let le = tab.engine.line_end_byte(insert_after_line, false);
                    let t = self.active_tab_mut();
                    t.engine.insert(le, &row);
                    t.display.adjust_for_line_delta(insert_after_line, 1);
                    t.cursor = le + eol.len() + 2;
                    t.anchor = t.cursor;
                    t.revision += 1;
                    t.history.record(t.engine.clone(), t.cursor, t.anchor, "Add Table Row", CoalesceKind::None);
                    self.arm_wal_timer();
                    self.ensure_caret_visible();
                    self.reset_caret_blink();
                    self.request_redraw();
                }
                return;
            }
        }
        // If caret sits right before closing `**`, `*`, `==`, `~~`, or `` ` ``,
        // jump past the closing marker BEFORE inserting newline so `**bold\n**` never splits!
        if !self.active_tab().has_selection() && self.active_tab().extra_carets.is_empty() && self.active_tab().is_markdown {
            let tab = self.active_tab_mut();
            let (line_i, col_b) = tab.engine.byte_to_line_col(tab.cursor);
            let lt = tab.engine.line_text(line_i);
            let adv = slate_core::inline_close_advance(&lt, col_b);
            if adv > 0 {
                tab.cursor = (tab.cursor + adv).min(tab.engine.len_bytes());
                tab.anchor = tab.cursor;
            }
        }
        if !self.active_tab().extra_carets.is_empty() {
            let eol = self.active_tab().line_ending.as_str().to_owned();
            self.insert_user_text(&eol);
            return;
        }
        enum EnterPlan {
            ExitList(usize),
            OutdentList(usize, usize),
            DoubleBreak { indent_inner: String, indent_close: String },
            Continue(String, Option<usize>),
        }
        let (eol, plan) = {
            let tab = self.active_tab();
            let eol = tab.line_ending.as_str();
            let (line, col_b) = tab.engine.byte_to_line_col(tab.selection_range().map(|x| x.0).unwrap_or(tab.cursor));
            let lt = tab.engine.line_text(line);
            let trimmed_ws: String = lt.chars().take_while(|&c| c == ' ' || c == '\t').collect();
            let after = &lt[trimmed_ws.len()..];
            let after_trim = after.trim_end();
            let in_code = !tab.is_markdown || is_line_in_fence(&tab.engine, line);

            if !in_code && matches!(after_trim, "- [ ]" | "- [x]" | "- [X]" | "* [ ]" | "* [x]" | "* [X]" | "-" | "*" | ">") {
                if !trimmed_ws.is_empty() {
                    let drop_b = if trimmed_ws.starts_with('\t') { 1 } else { trimmed_ws.len().min(2) };
                    (eol, EnterPlan::OutdentList(line, drop_b))
                } else {
                    (eol, EnterPlan::ExitList(line))
                }
            } else if !in_code && tab.is_markdown {
                let (vis_lt, line_align) = slate_core::split_align_comment(&lt);
                if line_align != TextAlign::Left && vis_lt.trim().is_empty() {
                    // Empty centered/right/justified line: Enter exits alignment back to normal Left.
                    (eol, EnterPlan::ExitList(line))
                } else if line_align != TextAlign::Left && self.is_rich_active() && !tab.has_selection() {
                    let ls = tab.engine.line_start_byte(line);
                    let le = tab.engine.line_end_byte(line, false);
                    let mut split_at = col_b.min(vis_lt.len());
                    while split_at > 0 && !vis_lt.is_char_boundary(split_at) { split_at -= 1; }
                    let before_s = &vis_lt[..split_at];
                    let after_s = &vis_lt[split_at..];
                    let is_heading = after.starts_with('#');
                    let next_cont = if !is_heading && (after.starts_with("- [ ] ") || after.starts_with("- [x] ") || after.starts_with("- [X] ")) {
                        format!("{trimmed_ws}- [ ] ")
                    } else if !is_heading && (after.starts_with("* [ ] ") || after.starts_with("* [x] ") || after.starts_with("* [X] ")) {
                        format!("{trimmed_ws}* [ ] ")
                    } else if !is_heading && after.starts_with("- ") {
                        format!("{trimmed_ws}- ")
                    } else if !is_heading && after.starts_with("* ") {
                        format!("{trimmed_ws}* ")
                    } else if !is_heading && after.starts_with("> ") {
                        format!("{trimmed_ws}> ")
                    } else if let Some((num, _)) = (!is_heading).then(|| parse_numbered_prefix(after)).flatten() {
                        format!("{trimmed_ws}{}. ", num + 1)
                    } else if !is_heading {
                        trimmed_ws.clone()
                    } else {
                        String::new()
                    };
                    let top_line = slate_core::set_line_alignment(before_s, line_align);
                    let bot_body = format!("{next_cont}{after_s}");
                    let bot_line = if is_heading {
                        bot_body
                    } else {
                        slate_core::set_line_alignment(&bot_body, line_align)
                    };
                    let combined = format!("{top_line}{eol}{bot_line}");
                    let new_cur = ls + top_line.len() + eol.len() + next_cont.len();
                    let tab_m = self.active_tab_mut();
                    let old_lines = tab_m.engine.line_count();
                    let _ = tab_m.engine.replace(ls, le, &combined);
                    tab_m.cursor = new_cur;
                    tab_m.anchor = new_cur;
                    let new_lines = tab_m.engine.line_count();
                    tab_m.display.adjust_for_line_delta(line, new_lines as isize - old_lines as isize);
                    tab_m.preferred_x = None;
                    tab_m.revision += 1;
                    tab_m.history.record(tab_m.engine.clone(), new_cur, new_cur, "Newline", CoalesceKind::None);
                    self.ensure_caret_visible();
                    self.reset_caret_blink();
                    self.arm_wal_timer();
                    self.update_inline_popup();
                    self.sync_window_title();
                    self.request_redraw();
                    return;
                } else if let Some((num, rest)) = parse_numbered_prefix(after) {
                    if rest.trim().is_empty() {
                        if !trimmed_ws.is_empty() {
                            let drop_b = if trimmed_ws.starts_with('\t') { 1 } else { trimmed_ws.len().min(2) };
                            (eol, EnterPlan::OutdentList(line, drop_b))
                        } else {
                            (eol, EnterPlan::ExitList(line))
                        }
                    } else {
                        (eol, EnterPlan::Continue(format!("{trimmed_ws}{}. ", num + 1), Some(line + 1)))
                    }
                } else if after.starts_with("- [ ] ") || after.starts_with("- [x] ") || after.starts_with("- [X] ") {
                    (eol, EnterPlan::Continue(format!("{trimmed_ws}- [ ] "), None))
                } else if after.starts_with("* [ ] ") || after.starts_with("* [x] ") || after.starts_with("* [X] ") {
                    (eol, EnterPlan::Continue(format!("{trimmed_ws}* [ ] "), None))
                } else if after.starts_with("- ") {
                    (eol, EnterPlan::Continue(format!("{trimmed_ws}- "), None))
                } else if after.starts_with("* ") {
                    (eol, EnterPlan::Continue(format!("{trimmed_ws}* "), None))
                } else if after.starts_with("> ") {
                    (eol, EnterPlan::Continue(format!("{trimmed_ws}> "), None))
                } else if in_code && !tab.has_selection() && col_b <= lt.len() && lt.is_char_boundary(col_b) {
                    let unit = auto_detect_indent_unit(&tab.engine);
                    let (before_ws, after_ws) = smart_code_newline_plan(&lt[..col_b], &lt[col_b..], unit);
                    if let Some(close_ws) = after_ws {
                        (eol, EnterPlan::DoubleBreak { indent_inner: before_ws, indent_close: close_ws })
                    } else {
                        (eol, EnterPlan::Continue(before_ws, None))
                    }
                } else {
                    (eol, EnterPlan::Continue(trimmed_ws, None))
                }
            } else if in_code && !tab.has_selection() && col_b <= lt.len() && lt.is_char_boundary(col_b) {
                let unit = auto_detect_indent_unit(&tab.engine);
                let (before_ws, after_ws) = smart_code_newline_plan(&lt[..col_b], &lt[col_b..], unit);
                if let Some(close_ws) = after_ws {
                    (eol, EnterPlan::DoubleBreak { indent_inner: before_ws, indent_close: close_ws })
                } else {
                    (eol, EnterPlan::Continue(before_ws, None))
                }
            } else {
                (eol, EnterPlan::Continue(trimmed_ws, None))
            }
        };

        match plan {
            EnterPlan::OutdentList(line, drop_b) => {
                let tab = self.active_tab_mut();
                let ls = tab.engine.line_start_byte(line);
                tab.engine.delete_range(ls, ls + drop_b);
                tab.cursor = tab.engine.line_end_byte(line, false);
                tab.anchor = tab.cursor;
                tab.revision += 1;
                tab.history.record(tab.engine.clone(), tab.cursor, tab.cursor, "Outdent List", CoalesceKind::None);
                self.renumber_lists_at(line);
                self.ensure_caret_visible();
                self.arm_wal_timer();
                self.request_redraw();
            }
            EnterPlan::ExitList(line) => {
                let tab = self.active_tab_mut();
                let ls = tab.engine.line_start_byte(line);
                let le = tab.engine.line_end_byte(line, false);
                tab.engine.delete_range(ls, le);
                tab.cursor = ls;
                tab.anchor = ls;
                tab.revision += 1;
                tab.history.record(tab.engine.clone(), ls, ls, "End List", CoalesceKind::None);
                self.ensure_caret_visible();
                self.arm_wal_timer();
                self.request_redraw();
            }
            EnterPlan::DoubleBreak { indent_inner, indent_close } => {
                let inner_s = format!("{eol}{indent_inner}");
                let full_s = format!("{inner_s}{eol}{indent_close}");
                let caret_delta = inner_s.len();
                let tab = self.active_tab_mut();
                let (edit_l, _) = tab.engine.byte_to_line_col(tab.cursor);
                let old_lines = tab.engine.line_count();
                let pos = tab.cursor;
                tab.engine.insert(pos, &full_s);
                tab.cursor = pos + caret_delta;
                tab.anchor = tab.cursor;
                let new_lines = tab.engine.line_count();
                tab.display.adjust_for_line_delta(edit_l, new_lines as isize - old_lines as isize);
                tab.preferred_x = None;
                tab.revision += 1;
                tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Smart Newline", CoalesceKind::None);
                self.ensure_caret_visible();
                self.reset_caret_blink();
                self.arm_wal_timer();
                self.sync_window_title();
                self.request_redraw();
            }
            EnterPlan::Continue(cont, renum_line) => {
                self.insert_user_text(&format!("{eol}{cont}"));
                if let Some(rl) = renum_line {
                    self.renumber_lists_at(rl);
                }
            }
        }
    }

    fn handle_tab(&mut self, shift: bool) {
        if self.active_tab().read_only { return; }
        if !self.active_tab().has_selection() && self.active_tab().extra_carets.is_empty() && self.is_rich_active() {
            let tab = self.active_tab();
            let (line, col_b) = tab.engine.byte_to_line_col(tab.cursor);
            let lt = tab.engine.line_text(line);
            if lt.trim_start().starts_with('|') && !is_line_in_fence(&tab.engine, line) {
                let pipes = slate_core::unescaped_pipe_indices(&lt);
                if pipes.len() >= 2 {
                    let ranges = slate_core::split_table_cell_ranges(&lt);
                    let cur_cell = pipes
                        .windows(2)
                        .position(|w| col_b <= w[1])
                        .unwrap_or(ranges.len().saturating_sub(1))
                        .min(ranges.len().saturating_sub(1));
                    let total = tab.engine.line_count();
                    if shift {
                        if cur_cell > 0 {
                            let pos = tab.engine.line_start_byte(line) + ranges[cur_cell - 1].0;
                            let t = self.active_tab_mut();
                            t.cursor = pos;
                            t.anchor = pos;
                            self.reset_caret_blink();
                            self.request_redraw();
                            return;
                        } else if line > 0 {
                            let mut prev_l = line - 1;
                            if prev_l > 0 && slate_core::is_table_separator(&tab.engine.line_text(prev_l)) {
                                prev_l -= 1;
                            }
                            let plt = tab.engine.line_text(prev_l);
                            if plt.trim_start().starts_with('|') && !slate_core::is_table_separator(&plt) {
                                let pr = slate_core::split_table_cell_ranges(&plt);
                                if let Some(last_c) = pr.last() {
                                    let pos = tab.engine.line_start_byte(prev_l) + last_c.0;
                                    let t = self.active_tab_mut();
                                    t.cursor = pos;
                                    t.anchor = pos;
                                    self.ensure_caret_visible();
                                    self.reset_caret_blink();
                                    self.request_redraw();
                                    return;
                                }
                            }
                        }
                        return;
                    } else if cur_cell + 1 < ranges.len() {
                        let pos = tab.engine.line_start_byte(line) + ranges[cur_cell + 1].0;
                        let t = self.active_tab_mut();
                        t.cursor = pos;
                        t.anchor = pos;
                        self.reset_caret_blink();
                        self.request_redraw();
                        return;
                    } else {
                        let mut next_l = line + 1;
                        if next_l < total && slate_core::is_table_separator(&tab.engine.line_text(next_l)) {
                            next_l += 1;
                        }
                        if next_l < total {
                            let nlt = tab.engine.line_text(next_l);
                            if nlt.trim_start().starts_with('|') && !slate_core::is_table_separator(&nlt) {
                                let nr = slate_core::split_table_cell_ranges(&nlt);
                                let c0 = nr.first().map(|r| r.0).unwrap_or(1);
                                let pos = tab.engine.line_start_byte(next_l) + c0;
                                let t = self.active_tab_mut();
                                t.cursor = pos;
                                t.anchor = pos;
                                self.ensure_caret_visible();
                                self.reset_caret_blink();
                                self.request_redraw();
                                return;
                            }
                        }
                        // Last cell of last table row: insert clean new row cleanly after separator/line.
                        let cols = ranges.len().max(1);
                        let eol = tab.line_ending.as_str().to_owned();
                        let row = format!("{eol}|{}", "     |".repeat(cols));
                        let insert_after = if line + 1 < total && slate_core::is_table_separator(&tab.engine.line_text(line + 1)) {
                            line + 1
                        } else {
                            line
                        };
                        let le = tab.engine.line_end_byte(insert_after, false);
                        let t = self.active_tab_mut();
                        t.engine.insert(le, &row);
                        t.display.adjust_for_line_delta(insert_after, 1);
                        t.cursor = le + eol.len() + 2;
                        t.anchor = t.cursor;
                        t.revision += 1;
                        t.history.record(t.engine.clone(), t.cursor, t.anchor, "Add Table Row", CoalesceKind::None);
                        self.arm_wal_timer();
                        self.ensure_caret_visible();
                        self.reset_caret_blink();
                        self.request_redraw();
                        return;
                    }
                }
            }
        }
        // MS Word–style Tab / Shift+Tab indentation for Markdown list items
        if !self.active_tab().has_selection() && self.active_tab().extra_carets.is_empty() && self.active_tab().is_markdown {
            let (line, _) = self.active_tab().engine.byte_to_line_col(self.active_tab().cursor);
            let lt = self.active_tab().engine.line_text(line);
            let tr = lt.trim_start();
            let is_list = tr.starts_with("- ")
                || tr.starts_with("* ")
                || tr.starts_with("- [ ] ")
                || tr.starts_with("- [x] ")
                || tr.starts_with("- [X] ")
                || tr.starts_with("* [ ] ")
                || tr.starts_with("* [x] ")
                || tr.starts_with("* [X] ")
                || slate_core::parse_numbered_prefix(tr).is_some();
            if is_list {
                let ls = self.active_tab().engine.line_start_byte(line);
                let tab = self.active_tab_mut();
                if shift {
                    let lead = if lt.starts_with('\t') { 1 } else { lt.bytes().take_while(|&b| b == b' ').count().min(2) };
                    if lead > 0 {
                        tab.engine.delete_range(ls, ls + lead);
                        tab.cursor = tab.cursor.saturating_sub(lead).max(ls);
                        tab.anchor = tab.cursor;
                    }
                } else {
                    tab.engine.insert(ls, "  ");
                    tab.cursor += 2;
                    tab.anchor = tab.cursor;
                }
                tab.revision += 1;
                tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Indent List", CoalesceKind::None);
                self.renumber_lists_at(line);
                self.arm_wal_timer();
                self.request_redraw();
                return;
            }
        }
        let unit = if self.settings.use_spaces { " ".repeat(self.settings.tab_size) } else { "\t".to_owned() };
        if !shift && !self.active_tab().has_selection() {
            self.insert_user_text(&unit);
            return;
        }
        let tab_size = self.settings.tab_size;
        let tab = self.active_tab_mut();
        let (ss, se) = tab.selection_range().unwrap_or((tab.cursor, tab.cursor));
        tab.extra_carets.clear();
        let start_l = tab.engine.byte_to_line_col(ss).0;
        let end_l = tab.engine.byte_to_line_col(se).0;
        for line in (start_l..=end_l).rev() {
            let ls = tab.engine.line_start_byte(line);
            if shift {
                let lt = tab.engine.line_text(line);
                let remove = if lt.starts_with('\t') { 1 } else { lt.bytes().take(tab_size).take_while(|&b| b == b' ').count() };
                if remove > 0 { tab.engine.delete_range(ls, ls + remove); }
            } else {
                tab.engine.insert(ls, &unit);
            }
        }
        tab.anchor = tab.engine.line_start_byte(start_l);
        tab.cursor = tab.engine.line_end_byte(end_l, false);
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, if shift { "Unindent" } else { "Indent" }, CoalesceKind::None);
        self.arm_wal_timer();
        self.sync_window_title();
        self.request_redraw();
    }

    fn delete_direction(&mut self, forward: bool, word: bool) {
        if self.active_tab().read_only { return; }
        // In Clean Rich mode, keep hidden `<!-- align:... -->` directives safe across line joins.
        if !word && self.is_rich_active() && self.active_tab().extra_carets.is_empty() && !self.active_tab().has_selection() {
            let tab_r = self.active_tab();
            let (l, col_b) = tab_r.engine.byte_to_line_col(tab_r.cursor);
            let lt = tab_r.engine.line_text(l);
            let (vis_cur, cur_align) = slate_core::split_align_comment(&lt);
            if forward && cur_align != TextAlign::Left && col_b >= vis_cur.len() && l + 1 < tab_r.engine.line_count() {
                let ls = tab_r.engine.line_start_byte(l);
                let next_le = tab_r.engine.line_end_byte(l + 1, false);
                let next_lt = tab_r.engine.line_text(l + 1);
                let (next_vis, _) = slate_core::split_align_comment(&next_lt);
                let merged = slate_core::set_line_alignment(&format!("{vis_cur}{next_vis}"), cur_align);
                let new_cur = ls + vis_cur.len();
                let tab = self.active_tab_mut();
                let old_lines = tab.engine.line_count();
                let _ = tab.engine.replace(ls, next_le, &merged);
                tab.cursor = new_cur;
                tab.anchor = new_cur;
                tab.display.adjust_for_line_delta(l, tab.engine.line_count() as isize - old_lines as isize);
                tab.revision += 1;
                tab.preferred_x = None;
                tab.history.record(tab.engine.clone(), new_cur, new_cur, "Delete", CoalesceKind::Deleting);
                self.ensure_caret_visible();
                self.reset_caret_blink();
                self.arm_wal_timer();
                self.update_inline_popup();
                self.sync_window_title();
                self.request_redraw();
                return;
            }
            if !forward && col_b == 0 && l > 0 {
                let prev_lt = tab_r.engine.line_text(l - 1);
                let (prev_vis, prev_align) = slate_core::split_align_comment(&prev_lt);
                if prev_align != TextAlign::Left || cur_align != TextAlign::Left {
                    let prev_ls = tab_r.engine.line_start_byte(l - 1);
                    let cur_le = tab_r.engine.line_end_byte(l, false);
                    let keep_align = if prev_vis.is_empty() { cur_align } else { prev_align };
                    let merged = slate_core::set_line_alignment(&format!("{prev_vis}{vis_cur}"), keep_align);
                    let new_cur = prev_ls + prev_vis.len();
                    let tab = self.active_tab_mut();
                    let old_lines = tab.engine.line_count();
                    let _ = tab.engine.replace(prev_ls, cur_le, &merged);
                    tab.cursor = new_cur;
                    tab.anchor = new_cur;
                    tab.display.adjust_for_line_delta(l - 1, tab.engine.line_count() as isize - old_lines as isize);
                    tab.revision += 1;
                    tab.preferred_x = None;
                    tab.history.record(tab.engine.clone(), new_cur, new_cur, "Delete", CoalesceKind::Deleting);
                    self.ensure_caret_visible();
                    self.reset_caret_blink();
                    self.arm_wal_timer();
                    self.update_inline_popup();
                    self.sync_window_title();
                    self.request_redraw();
                    return;
                }
            }
        }
        {
            let tab = self.active_tab_mut();
            let old_lines = tab.engine.line_count();
            let edit_pos = if tab.extra_carets.is_empty() {
                tab.cursor.min(tab.anchor)
            } else {
                tab.extra_carets.iter().map(|&(c, a)| c.min(a)).min().unwrap_or(tab.cursor).min(tab.cursor.min(tab.anchor))
            };
            let (edit_line, _) = tab.engine.byte_to_line_col(edit_pos);
            if tab.extra_carets.is_empty() {
                if let Some((s, e)) = tab.selection_range() {
                    tab.engine.delete_range(s, e);
                    tab.cursor = s;
                    tab.anchor = s;
                    tab.history.record(tab.engine.clone(), s, s, "Delete", CoalesceKind::None);
                } else {
                    let (ds, de) = compute_delete_span(&tab.engine, tab.cursor, forward, word);
                    if ds == de { return; }
                    tab.engine.delete_range(ds, de);
                    tab.cursor = ds;
                    tab.anchor = ds;
                    tab.history.record(tab.engine.clone(), ds, ds, "Delete", CoalesceKind::Deleting);
                }
            } else {
                let mut raw_ranges: Vec<(usize, usize, bool)> = Vec::with_capacity(1 + tab.extra_carets.len());
                let (mc, ma) = if tab.cursor != tab.anchor {
                    (tab.cursor.min(tab.anchor), tab.cursor.max(tab.anchor))
                } else {
                    compute_delete_span(&tab.engine, tab.cursor, forward, word)
                };
                raw_ranges.push((mc, ma, true));
                for &(c, a) in &tab.extra_carets {
                    let (ds, de) = if c != a { (c.min(a), c.max(a)) } else { compute_delete_span(&tab.engine, c, forward, word) };
                    raw_ranges.push((ds, de, false));
                }
                raw_ranges.sort_by_key(|&(s, e, _)| (s, e));
                let mut merged: Vec<(usize, usize, bool)> = Vec::with_capacity(raw_ranges.len());
                for (s, e, is_main) in raw_ranges {
                    if let Some(last) = merged.last_mut() {
                        if s <= last.1 {
                            last.1 = last.1.max(e);
                            last.2 |= is_main;
                            continue;
                        }
                    }
                    merged.push((s, e, is_main));
                }
                merged.reverse();
                let mut updated: Vec<(usize, usize, bool)> = Vec::with_capacity(merged.len());
                for (ds, de, is_main) in merged {
                    if ds < de {
                        tab.engine.delete_range(ds, de);
                        let delta = de - ds;
                        for prev in &mut updated {
                            prev.0 = prev.0.saturating_sub(delta);
                            prev.1 = prev.1.saturating_sub(delta);
                        }
                    }
                    updated.push((ds, ds, is_main));
                }
                tab.extra_carets.clear();
                for (c, a, is_main) in updated {
                    if is_main { tab.cursor = c; tab.anchor = a; } else { tab.extra_carets.push((c, a)); }
                }
                tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Delete", CoalesceKind::None);
            }
            let new_lines = tab.engine.line_count();
            tab.display.adjust_for_line_delta(edit_line, new_lines as isize - old_lines as isize);
            tab.revision += 1;
            tab.preferred_x = None;
        }
        self.ensure_caret_visible();
        self.reset_caret_blink();
        self.arm_wal_timer();
        self.update_inline_popup();
        self.sync_window_title();
        self.request_redraw();
    }

    fn move_horizontal(&mut self, right: bool, word: bool, shift: bool) {
        self.clear_pending_styles();
        if !word && self.is_rich_active() && self.active_tab().extra_carets.is_empty() {
            let idx = self.editing_tab_idx();
            if !shift && self.tabs[idx].cursor != self.tabs[idx].anchor {
                let t = if right { self.tabs[idx].cursor.max(self.tabs[idx].anchor) } else { self.tabs[idx].cursor.min(self.tabs[idx].anchor) };
                let tab = &mut self.tabs[idx];
                tab.cursor = t;
                tab.anchor = t;
                tab.preferred_x = None;
                tab.history.seal_current();
                self.ensure_caret_visible();
                self.reset_caret_blink();
                self.request_redraw();
                return;
            }
            let cur = self.tabs[idx].cursor;
            let np = self.painter.step_caret_horizontal_rich(
                &self.tabs[idx],
                cur,
                if right { 1 } else { -1 },
                &self.vault.vault_root,
            );
            let tab = &mut self.tabs[idx];
            tab.cursor = np;
            if !shift { tab.anchor = np; }
            tab.preferred_x = None;
            tab.history.seal_current();
            self.ensure_caret_visible();
            self.reset_caret_blink();
            self.request_redraw();
            return;
        }

        let tab = self.active_tab_mut();
        let step_one = |eng: &TextEngine, c: usize, a: usize| -> (usize, usize) {
            if !shift && c != a && !word {
                let t = if right { c.max(a) } else { c.min(a) };
                (t, t)
            } else {
                let (line, col_b) = eng.byte_to_line_col(c);
                let ls = eng.line_start_byte(line);
                let le = eng.line_end_byte(line, false);
                let np = if right {
                    if c >= eng.len_bytes() { c } else if c == le { eng.line_start_byte(line + 1) }
                    else { let lt = eng.line_text(line); ls + if word { next_word(&lt, col_b) } else { next_grapheme(&lt, col_b) } }
                } else if c == 0 { 0 } else if c == ls { eng.line_end_byte(line - 1, false) }
                else { let lt = eng.line_text(line); ls + if word { prev_word(&lt, col_b) } else { prev_grapheme(&lt, col_b) } };
                (np, if shift { a } else { np })
            }
        };
        let (nc, na) = step_one(&tab.engine, tab.cursor, tab.anchor);
        tab.cursor = nc;
        tab.anchor = na;
        let eng = tab.engine.clone();
        for (ec, ea) in &mut tab.extra_carets {
            let (c2, a2) = step_one(&eng, *ec, *ea);
            *ec = c2;
            *ea = a2;
        }
        tab.preferred_x = None;
        tab.history.seal_current();
        self.ensure_caret_visible();
        self.reset_caret_blink();
        self.request_redraw();
    }

    fn move_vertical(&mut self, delta_lines: isize, shift: bool) {
        let idx = self.editing_tab_idx();
        if self.is_rich_active() {
            let cur = self.tabs[idx].cursor;
            let abs_pref = self.tabs[idx].preferred_x.map(|px| self.painter.last_metrics.primary.text_x + px);
            let (new_pos, target_x) = self.painter.move_caret_vertical_rich(
                &self.tabs[idx],
                cur,
                delta_lines,
                abs_pref,
                &self.vault.vault_root,
            );
            let rel_pref_x = target_x - self.painter.last_metrics.primary.text_x;
            let tab = &mut self.tabs[idx];
            tab.extra_carets.clear();
            tab.cursor = new_pos;
            if !shift { tab.anchor = new_pos; }
            tab.preferred_x = Some(rel_pref_x);
            tab.history.seal_current();
            self.ensure_caret_visible();
            self.reset_caret_blink();
            self.request_redraw();
            return;
        }

        let cur = self.tabs[idx].cursor;
        let cur_x = self.tabs[idx].preferred_x.unwrap_or_else(|| self.painter.caret_visual_x(&self.tabs[idx], cur, &self.ui, &self.vault.vault_root));
        let new_pos = {
            let cur_line = self.tabs[idx].engine.byte_to_line_col(cur).0;
            let total_lines = self.tabs[idx].engine.line_count();
            let tgt_line = self.tabs[idx].display.step_visible_line(cur_line, delta_lines, total_lines);
            self.painter.hit_test_source_at_x(&self.tabs[idx], tgt_line, cur_x, &self.ui)
        };

        let tab = self.active_tab_mut();
        if !tab.extra_carets.is_empty() {
            let eng = tab.engine.clone();
            let disp = tab.display.clone();
            let total_l = eng.line_count();
            for (ec, ea) in &mut tab.extra_carets {
                let (cl, col_b) = eng.byte_to_line_col(*ec);
                let tl = disp.step_visible_line(cl, delta_lines, total_l);
                let ls = eng.line_start_byte(tl);
                let le = eng.line_end_byte(tl, false);
                let np = eng.snap_byte((ls + col_b).min(le));
                *ec = np;
                if !shift { *ea = np; }
            }
        }
        tab.cursor = new_pos;
        if !shift { tab.anchor = new_pos; }
        tab.preferred_x = Some(cur_x);
        tab.history.seal_current();
        self.ensure_caret_visible();
        self.reset_caret_blink();
        self.request_redraw();
    }

    fn move_home_end(&mut self, end: bool, ctrl: bool, shift: bool) {
        let rich = self.is_rich_active();
        let tab = self.active_tab_mut();
        let calc = |eng: &TextEngine, pos: usize| -> usize {
            if ctrl {
                if end { eng.len_bytes() } else { 0 }
            } else {
                let (line, col_b) = eng.byte_to_line_col(pos);
                let ls = eng.line_start_byte(line);
                let lt = eng.line_text(line);
                let vis_end = if rich { ls + slate_core::split_align_comment(&lt).0.len() } else { eng.line_end_byte(line, false) };
                if end { vis_end } else {
                    let first_non_ws = lt.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
                    if col_b == first_non_ws && first_non_ws > 0 { ls } else { ls + first_non_ws }
                }
            }
        };
        let eng = tab.engine.clone();
        let target = calc(&eng, tab.cursor);
        tab.cursor = target;
        if !shift { tab.anchor = target; }
        for (ec, ea) in &mut tab.extra_carets {
            *ec = calc(&eng, *ec);
            if !shift { *ea = *ec; }
        }
        tab.preferred_x = None;
        self.ensure_caret_visible();
        self.reset_caret_blink();
        self.request_redraw();
    }

    fn push_cursor_undo(tab: &mut TabDoc) {
        let pair = (tab.cursor, tab.anchor);
        if tab.cursor_undo_stack.last().copied() != Some(pair) {
            tab.cursor_undo_stack.push(pair);
            if tab.cursor_undo_stack.len() > 32 {
                tab.cursor_undo_stack.remove(0);
            }
        }
    }

    fn soft_undo_cursor(&mut self) {
        let tab = self.active_tab_mut();
        if !tab.extra_carets.is_empty() {
            tab.extra_carets.pop();
            self.request_redraw();
            return;
        }
        if let Some((pc, pa)) = tab.cursor_undo_stack.pop() {
            let max_b = tab.engine.len_bytes();
            tab.cursor = tab.engine.snap_byte(pc.min(max_b));
            tab.anchor = tab.engine.snap_byte(pa.min(max_b));
            self.ensure_caret_visible();
            self.reset_caret_blink();
            self.request_redraw();
        }
    }

    fn expand_selection(&mut self) {
        let tab = self.active_tab_mut();
        let (s, e) = tab.selection_range().unwrap_or((tab.cursor, tab.cursor));
        if let Some((ns, ne)) = expand_selection_range(&tab.engine, s, e) {
            Self::push_cursor_undo(tab);
            tab.extra_carets.clear();
            tab.anchor = ns;
            tab.cursor = ne;
            tab.preferred_x = None;
            self.ensure_caret_visible();
            self.reset_caret_blink();
            self.request_redraw();
        }
    }

    fn selected_line_bounds(&self) -> (usize, usize) {
        let tab = self.active_tab();
        if let Some((s, e)) = tab.selection_range() {
            let (sl, _) = tab.engine.byte_to_line_col(s);
            let (mut el, ec) = tab.engine.byte_to_line_col(e);
            if el > sl && ec == 0 {
                el -= 1;
            }
            (sl, el)
        } else {
            let (line, _) = tab.engine.byte_to_line_col(tab.cursor);
            (line, line)
        }
    }

    fn toggle_comment(&mut self) {
        if self.active_tab().read_only { return; }
        let (sl, el) = self.selected_line_bounds();
        let (tok, close, eol, lines) = {
            let tab = self.active_tab();
            let p_str = tab.path.as_ref().map(|p| p.to_string_lossy().into_owned());
            let (tok, close) = comment_token_for_path(p_str.as_deref(), tab.is_markdown);
            let lines: Vec<String> = (sl..=el).map(|i| tab.engine.line_text(i)).collect();
            (tok, close, tab.line_ending.as_str().to_owned(), lines)
        };
        let new_lines = toggle_comments_lines(&lines, tok, close);
        let tab = self.active_tab_mut();
        let sa = tab.engine.line_start_byte(sl);
        let eb = tab.engine.line_end_byte(el, false);
        let rep = new_lines.join(&eol);
        let end = tab.engine.replace(sa, eb, &rep);
        if sl == el {
            tab.cursor = end;
            tab.anchor = end;
        } else {
            tab.anchor = sa;
            tab.cursor = end;
        }
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Toggle Comment", CoalesceKind::None);
        self.arm_wal_timer();
        self.ensure_caret_visible();
        self.request_redraw();
    }

    fn join_selected_lines(&mut self) {
        if self.active_tab().read_only { return; }
        let (sl, mut el) = self.selected_line_bounds();
        let total = self.active_tab().engine.line_count();
        if sl == el {
            if sl + 1 >= total { return; }
            el += 1;
        }
        let lines: Vec<String> = (sl..=el).map(|i| self.active_tab().engine.line_text(i)).collect();
        let joined = join_lines_smart(&lines);
        let tab = self.active_tab_mut();
        let sa = tab.engine.line_start_byte(sl);
        let eb = tab.engine.line_end_byte(el, false);
        let end = tab.engine.replace(sa, eb, &joined);
        tab.cursor = end;
        tab.anchor = end;
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), end, end, "Join Lines", CoalesceKind::None);
        self.arm_wal_timer();
        self.ensure_caret_visible();
        self.request_redraw();
    }

    fn sort_selected_lines(&mut self, descending: bool) {
        if self.active_tab().read_only { return; }
        let (mut sl, mut el) = self.selected_line_bounds();
        let total = self.active_tab().engine.line_count();
        if sl == el {
            sl = 0;
            el = total.saturating_sub(1);
        }
        if el <= sl { return; }
        let eol = self.active_tab().line_ending.as_str().to_owned();
        let lines: Vec<String> = (sl..=el).map(|i| self.active_tab().engine.line_text(i)).collect();
        let sorted = sort_lines_smart(&lines, descending);
        if sorted == lines { return; }
        let tab = self.active_tab_mut();
        let sa = tab.engine.line_start_byte(sl);
        let eb = tab.engine.line_end_byte(el, false);
        let end = tab.engine.replace(sa, eb, &sorted.join(&eol));
        tab.anchor = sa;
        tab.cursor = end;
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Sort Lines", CoalesceKind::None);
        self.arm_wal_timer();
        self.request_redraw();
        self.show_toast(if descending { "Sorted Z → A" } else { "Sorted A → Z" });
    }

    fn dedup_selected_lines(&mut self) {
        if self.active_tab().read_only { return; }
        let (mut sl, mut el) = self.selected_line_bounds();
        let total = self.active_tab().engine.line_count();
        if sl == el {
            sl = 0;
            el = total.saturating_sub(1);
        }
        let eol = self.active_tab().line_ending.as_str().to_owned();
        let lines: Vec<String> = (sl..=el).map(|i| self.active_tab().engine.line_text(i)).collect();
        let (deduped, removed) = delete_duplicate_lines_smart(&lines);
        if removed == 0 {
            self.show_toast("No duplicate lines");
            return;
        }
        let tab = self.active_tab_mut();
        let sa = tab.engine.line_start_byte(sl);
        let eb = tab.engine.line_end_byte(el, false);
        let end = tab.engine.replace(sa, eb, &deduped.join(&eol));
        tab.cursor = end.min(tab.engine.len_bytes());
        tab.anchor = sa.min(tab.cursor);
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Deduplicate Lines", CoalesceKind::None);
        self.arm_wal_timer();
        self.request_redraw();
        self.show_toast(format!("Removed {removed} duplicate lines"));
    }

    fn trim_trailing_ws(&mut self) {
        if self.active_tab().read_only { return; }
        let total = self.active_tab().engine.line_count();
        if total == 0 { return; }
        let eol = self.active_tab().line_ending.as_str().to_owned();
        let lines: Vec<String> = (0..total).map(|i| self.active_tab().engine.line_text(i)).collect();
        let (trimmed, count) = trim_trailing_ws_lines(&lines);
        if count == 0 {
            self.show_toast("Whitespace already clean");
            return;
        }
        let tab = self.active_tab_mut();
        let full_end = tab.engine.len_bytes();
        let rep = trimmed.join(&eol);
        let had_eol = tab.engine.slice_bytes(full_end.saturating_sub(eol.len()), full_end) == eol.as_bytes();
        let full_rep = if had_eol { format!("{rep}{eol}") } else { rep };
        tab.engine.replace(0, full_end, &full_rep);
        tab.cursor = tab.engine.snap_byte(tab.cursor.min(tab.engine.len_bytes()));
        tab.anchor = tab.cursor;
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Trim Whitespace", CoalesceKind::None);
        self.arm_wal_timer();
        self.request_redraw();
        self.show_toast(format!("Trimmed whitespace on {count} lines"));
    }

    fn transform_selected_case(&mut self, mode: CaseTransform) {
        if self.active_tab().read_only { return; }
        let tab = self.active_tab_mut();
        let (s, e) = if let Some((s, e)) = tab.selection_range() {
            (s, e)
        } else {
            let (line, col_b) = tab.engine.byte_to_line_col(tab.cursor);
            let ls = tab.engine.line_start_byte(line);
            let lt = tab.engine.line_text(line);
            let (ws, we) = word_range_at(&lt, col_b);
            if we <= ws { return; }
            (ls + ws, ls + we)
        };
        let src = tab.engine.slice_to_string(s, e);
        let rep = transform_text_case(&src, mode);
        if rep == src { return; }
        let after = tab.engine.replace(s, e, &rep);
        tab.anchor = s;
        tab.cursor = after;
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), after, s, "Transform Case", CoalesceKind::None);
        self.arm_wal_timer();
        self.request_redraw();
    }

    fn toggle_fold_line(&mut self, line_idx: usize) {
        let tab = self.active_tab_mut();
        if tab.display.toggle_fold_at(&tab.engine, line_idx) {
            self.request_redraw();
        }
    }

    fn toggle_fold_at_caret(&mut self) {
        let (cur_line, target_line) = {
            let tab = self.active_tab();
            let (cl, _) = tab.engine.byte_to_line_col(tab.cursor);
            let direct = detect_fold_region(&tab.engine, cl).map(|_| cl);
            let chosen = direct.or_else(|| {
                if tab.display.is_fold_header(cl) {
                    Some(cl)
                } else {
                    (0..cl).rev().find(|&l| detect_fold_region(&tab.engine, l).map(|(end, _)| end >= cl).unwrap_or(false))
                }
            });
            (cl, chosen)
        };
        if let Some(tl) = target_line {
            self.toggle_fold_line(tl);
            let tab = self.active_tab_mut();
            if tab.display.is_line_hidden(cur_line) {
                let ls = tab.engine.line_start_byte(tl);
                tab.cursor = ls;
                tab.anchor = ls;
            }
        }
    }

    fn unfold_at_caret(&mut self) {
        let tab = self.active_tab_mut();
        let (cl, _) = tab.engine.byte_to_line_col(tab.cursor);
        if tab.display.is_fold_header(cl) {
            tab.display.toggle_fold_at(&tab.engine, cl);
            self.request_redraw();
        }
    }

    fn unfold_all_sections(&mut self) {
        let tab = self.active_tab_mut();
        if !tab.display.folds().is_empty() {
            tab.display.unfold_all();
            self.request_redraw();
            self.show_toast("All sections unfolded");
        }
    }

    fn add_next_match_cursor(&mut self) {
        let tab = self.active_tab_mut();
        if tab.cursor == tab.anchor {
            let (line, col_b) = tab.engine.byte_to_line_col(tab.cursor);
            let ls = tab.engine.line_start_byte(line);
            let lt = tab.engine.line_text(line);
            let (ws, we) = word_range_at(&lt, col_b);
            if ws < we {
                Self::push_cursor_undo(tab);
                tab.anchor = ls + ws;
                tab.cursor = ls + we;
                self.request_redraw();
            }
            return;
        }
        let (ps, pe) = (tab.cursor.min(tab.anchor), tab.cursor.max(tab.anchor));
        let query = tab.engine.slice_to_string(ps, pe);
        if query.is_empty() { return; }
        let search_after = tab.extra_carets.iter().map(|&(c, a)| c.max(a)).max().unwrap_or(pe).max(pe);
        if let Ok(hits) = find_all(&tab.engine, &query, SearchOptions { case_sensitive: true, regex: false, max_results: 5000 }) {
            if let Some(m) = hits.iter().find(|m| m.start >= search_after).or_else(|| hits.first()).copied() {
                if (m.end, m.start) != (tab.cursor, tab.anchor) && !tab.extra_carets.contains(&(m.end, m.start)) {
                    Self::push_cursor_undo(tab);
                    tab.extra_carets.push((m.end, m.start));
                    self.request_redraw();
                }
            }
        }
    }

    fn add_column_caret(&mut self, down: bool) {
        let tab = self.active_tab_mut();
        let ref_pos = tab.extra_carets.last().map(|x| x.0).unwrap_or(tab.cursor);
        let (cur_line, col_b) = tab.engine.byte_to_line_col(ref_pos);
        let tgt_line = tab.display.step_visible_line(cur_line, if down { 1 } else { -1 }, tab.engine.line_count());
        if tgt_line == cur_line { return; }
        let ls = tab.engine.line_start_byte(tgt_line);
        let le = tab.engine.line_end_byte(tgt_line, false);
        let pos = tab.engine.snap_byte((ls + col_b).min(le));
        if pos != tab.cursor && !tab.extra_carets.contains(&(pos, pos)) {
            tab.extra_carets.push((pos, pos));
            self.request_redraw();
        }
    }

    fn duplicate_line(&mut self) {
        if self.active_tab().read_only { return; }
        let tab = self.active_tab_mut();
        if let Some((s, e)) = tab.selection_range() {
            let txt = tab.engine.slice_to_string(s, e);
            tab.engine.insert(e, &txt);
            tab.anchor = e;
            tab.cursor = e + txt.len();
        } else {
            let (line, _) = tab.engine.byte_to_line_col(tab.cursor);
            let lt = tab.engine.line_text(line);
            let le = tab.engine.line_end_byte(line, false);
            let insert_s = format!("{}{lt}", tab.line_ending.as_str());
            tab.engine.insert(le, &insert_s);
            tab.cursor += insert_s.len();
            tab.anchor = tab.cursor;
        }
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Duplicate", CoalesceKind::None);
        self.arm_wal_timer();
        self.ensure_caret_visible();
        self.request_redraw();
    }

    fn delete_current_line(&mut self) {
        if self.active_tab().read_only { return; }
        let tab = self.active_tab_mut();
        let (line, _) = tab.engine.byte_to_line_col(tab.cursor);
        let ls = tab.engine.line_start_byte(line);
        let le_full = tab.engine.line_end_byte(line, true);
        let (ds, de) = if line + 1 == tab.engine.line_count() && line > 0 {
            (tab.engine.line_end_byte(line - 1, false), le_full)
        } else {
            (ls, le_full)
        };
        tab.engine.delete_range(ds, de);
        tab.cursor = ds.min(tab.engine.len_bytes());
        tab.anchor = tab.cursor;
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Delete line", CoalesceKind::None);
        self.arm_wal_timer();
        self.request_redraw();
    }

    fn move_current_line(&mut self, down: bool) {
        if self.active_tab().read_only { return; }
        let tab = self.active_tab_mut();
        let lines = tab.engine.line_count();
        let (sl, el, has_sel, orig_s, orig_e, cursor_is_end) = if let Some((s, e)) = tab.selection_range() {
            let (sl, _) = tab.engine.byte_to_line_col(s);
            let (mut el, ec) = tab.engine.byte_to_line_col(e);
            if el > sl && ec == 0 {
                el -= 1;
            }
            (sl, el, true, s, e, tab.cursor >= tab.anchor)
        } else {
            let (line, _) = tab.engine.byte_to_line_col(tab.cursor);
            (line, line, false, tab.cursor, tab.cursor, true)
        };
        if (!down && sl == 0) || (down && el + 1 >= lines) { return; }

        let eol = tab.line_ending.as_str().to_owned();
        if down {
            let sa = tab.engine.line_start_byte(sl);
            let blk_end = tab.engine.line_end_byte(el, false);
            let blk = tab.engine.slice_to_string(sa, blk_end);
            let below = tab.engine.line_text(el + 1);
            let eb = tab.engine.line_end_byte(el + 1, false);
            let shift_b = below.len() + eol.len();
            let swapped = format!("{below}{eol}{blk}");
            tab.engine.replace(sa, eb, &swapped);
            if has_sel {
                let ns = (orig_s + shift_b).min(tab.engine.len_bytes());
                let ne = (orig_e + shift_b).min(tab.engine.len_bytes());
                if cursor_is_end { tab.anchor = ns; tab.cursor = ne; } else { tab.anchor = ne; tab.cursor = ns; }
            } else {
                let col_b = orig_s.saturating_sub(sa);
                let nl = sl + 1;
                let np = tab.engine.line_start_byte(nl) + col_b.min(tab.engine.line_text(nl).len());
                tab.cursor = np;
                tab.anchor = np;
            }
        } else {
            let above_line = sl - 1;
            let sa = tab.engine.line_start_byte(above_line);
            let above = tab.engine.line_text(above_line);
            let blk_start = tab.engine.line_start_byte(sl);
            let blk_end = tab.engine.line_end_byte(el, false);
            let blk = tab.engine.slice_to_string(blk_start, blk_end);
            let shift_b = above.len() + eol.len();
            let swapped = format!("{blk}{eol}{above}");
            tab.engine.replace(sa, blk_end, &swapped);
            if has_sel {
                let ns = orig_s.saturating_sub(shift_b);
                let ne = orig_e.saturating_sub(shift_b);
                if cursor_is_end { tab.anchor = ns; tab.cursor = ne; } else { tab.anchor = ne; tab.cursor = ns; }
            } else {
                let col_b = orig_s.saturating_sub(blk_start);
                let nl = above_line;
                let np = tab.engine.line_start_byte(nl) + col_b.min(tab.engine.line_text(nl).len());
                tab.cursor = np;
                tab.anchor = np;
            }
        }
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Move line", CoalesceKind::None);
        self.arm_wal_timer();
        self.ensure_caret_visible();
        self.request_redraw();
    }

    fn copy_selection(&mut self) {
        // If user clicked/selected an inline photo, Ctrl+C copies the actual image pixels like Word!
        if let Some(line_idx) = self.ui.selected_media_line {
            let tab = self.active_tab();
            if line_idx < tab.engine.line_count() {
                let lt = tab.engine.line_text(line_idx);
                if let Some((_alt, target)) = slate_core::parse_media_embed(lt.trim()) {
                    let abs = crate::media_store::resolve_note_asset(tab.path.as_deref(), &self.vault.vault_root, &target);
                    if abs.exists() && clipboard_copy_image_file(self.hwnd, &abs).is_ok() {
                        self.show_toast("Image copied");
                        return;
                    }
                }
            }
        }
        let txt = {
            let tab = self.active_tab();
            if let Some((s, e)) = tab.selection_range() {
                tab.engine.slice_to_string(s, e)
            } else {
                let (line, _) = tab.engine.byte_to_line_col(tab.cursor);
                format!("{}{}", tab.engine.line_text(line), tab.line_ending.as_str())
            }
        };
        if set_clipboard_text(self.hwnd, &txt) {
            self.show_toast("Copied");
        }
    }

    fn cut_selection(&mut self) {
        if self.active_tab().read_only { return; }
        self.copy_selection();
        if let Some(media_line) = self.ui.selected_media_line.take() {
            let tab = self.active_tab_mut();
            if media_line < tab.engine.line_count() {
                let ls = tab.engine.line_start_byte(media_line);
                let le = tab.engine.line_end_byte(media_line, true);
                tab.engine.delete_range(ls, le);
                tab.cursor = ls.min(tab.engine.len_bytes());
                tab.anchor = tab.cursor;
                tab.revision += 1;
                tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Cut Media", CoalesceKind::None);
                self.painter.invalidate_cache();
                self.arm_wal_timer();
                self.request_redraw();
                return;
            }
        }
        let tab = self.active_tab_mut();
        if let Some((s, e)) = tab.selection_range() {
            tab.engine.delete_range(s, e);
            tab.cursor = s;
            tab.anchor = s;
            tab.revision += 1;
            tab.history.record(tab.engine.clone(), s, s, "Cut", CoalesceKind::None);
        } else {
            self.delete_current_line();
            return;
        }
        self.arm_wal_timer();
        self.request_redraw();
    }

    fn paste_clipboard(&mut self) {
        // In note editing mode, support pasting screenshots/copied photos just like Microsoft Word!
        if self.ui.overlay == OverlayKind::None
            && !self.ui.vault.search_focused
            && !self.ui.vault.task_input_focused
            && self.active_tab().is_markdown
            && !self.active_tab().read_only
            && self.active_tab().pdf.is_none()
        {
            if let Some((_abs, rel)) = clipboard_paste_image_to_vault(self.hwnd, &self.vault.vault_root) {
                self.insert_media_markdown(&format!("![Image]({rel})"));
                self.show_toast("Image pasted");
                return;
            }
        }

        let Some(txt) = get_clipboard_text(self.hwnd) else { return };
        match self.ui.overlay {
            OverlayKind::Find | OverlayKind::Replace => {
                let clean = txt.replace(['\r', '\n'], "");
                if self.ui.find.focus_replace { self.ui.find.replace.push_str(&clean); }
                else { self.ui.find.query.push_str(&clean); self.update_find_matches(); }
                self.request_redraw();
            }
            OverlayKind::Palette | OverlayKind::Outline | OverlayKind::TabSwitcher => {
                self.ui.overlay_input.push_str(&txt.replace(['\r', '\n'], ""));
                self.ui.palette_selected = 0;
                self.request_redraw();
            }
            OverlayKind::GoToLine => {
                let digits: String = txt.chars().filter(|c| c.is_ascii_digit()).collect();
                self.ui.overlay_input.push_str(&digits);
                self.request_redraw();
            }
            OverlayKind::QuickCapture | OverlayKind::NewFolder | OverlayKind::RenameFolder | OverlayKind::ImageCaption => {
                self.ui.overlay_input.push_str(&txt.replace(['\r', '\n'], " "));
                self.request_redraw();
            }
            OverlayKind::LockNote | OverlayKind::UnlockNote => {
                self.ui.overlay_input.push_str(&txt.replace(['\r', '\n'], ""));
                self.request_redraw();
            }
            OverlayKind::Shortcuts | OverlayKind::SketchModal | OverlayKind::ImageLightbox => {}
            OverlayKind::None => {
                if self.ui.vault.search_focused {
                    self.ui.vault.search_query.push_str(&txt.replace(['\r', '\n'], ""));
                    let _ = self.refresh_vault(false);
                    self.request_redraw();
                    return;
                }
                if self.ui.vault.task_input_focused {
                    self.ui.vault.task_input.push_str(&txt.replace(['\r', '\n'], " "));
                    self.request_redraw();
                    return;
                }
                // Notion/Craft smart URL paste onto selection: turn selected phrase into `[phrase](url)`!
                if self.active_tab().is_markdown && !self.active_tab().read_only && self.active_tab().pdf.is_none() {
                    if !self.active_tab().has_selection() && self.is_rich_active() {
                        let (li, _) = self.active_tab().engine.byte_to_line_col(self.active_tab().cursor);
                        if !is_line_in_fence(&self.active_tab().engine, li) {
                            if let Some(md_tbl) = slate_core::tsv_or_csv_to_markdown_table(&txt, false) {
                                let eol = self.active_tab().line_ending.as_str().to_owned();
                                let formatted = if eol == "\n" { md_tbl } else { md_tbl.replace('\n', &eol) };
                                self.insert_user_text(&formatted);
                                self.show_toast("Pasted as Markdown table");
                                return;
                            }
                        }
                    }
                    if let Some((s, e)) = self.active_tab().selection_range() {
                        let url = txt.trim();
                        if (url.starts_with("https://") || url.starts_with("http://"))
                            && !url.contains(char::is_whitespace)
                            && url.len() <= 2048
                        {
                            let sel_txt = self.active_tab().engine.slice_to_string(s, e);
                            if !sel_txt.contains('\n') && !sel_txt.contains('\r') && !sel_txt.trim().is_empty() {
                                let linked = format!("[{sel_txt}]({url})");
                                {
                                    let tab = self.active_tab_mut();
                                    let end = tab.engine.replace(s, e, &linked);
                                    tab.anchor = end;
                                    tab.cursor = end;
                                    tab.preferred_x = None;
                                    tab.revision += 1;
                                    tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Link", CoalesceKind::None);
                                }
                                self.ensure_caret_visible();
                                self.reset_caret_blink();
                                self.arm_wal_timer();
                                self.request_redraw();
                                self.show_toast("Link added");
                                return;
                            }
                        }
                    }
                }
                let eol = self.active_tab().line_ending.as_str();
                let norm = txt.replace("\r\n", "\n").replace('\r', "\n");
                let final_txt = if eol == "\n" { norm } else { norm.replace('\n', eol) };
                self.insert_user_text(&final_txt);
            }
        }
    }

    fn undo(&mut self) {
        let tab = self.active_tab_mut();
        if tab.read_only { return; }
        if let Some(node) = tab.history.undo() {
            tab.engine = node.snapshot.clone();
            tab.display.unfold_all();
            tab.cursor = node.cursor.min(tab.engine.len_bytes());
            tab.anchor = node.anchor.min(tab.engine.len_bytes());
            tab.extra_carets.clear();
            tab.revision += 1;
            self.ui.selected_media_line = None;
            self.ensure_caret_visible();
            self.update_inline_popup();
            self.refresh_active_note_meta();
            self.arm_wal_timer();
            self.sync_window_title();
            self.request_redraw();
        }
    }

    fn redo(&mut self) {
        let tab = self.active_tab_mut();
        if tab.read_only { return; }
        if let Some(node) = tab.history.redo() {
            tab.engine = node.snapshot.clone();
            tab.display.unfold_all();
            tab.cursor = node.cursor.min(tab.engine.len_bytes());
            tab.anchor = node.anchor.min(tab.engine.len_bytes());
            tab.extra_carets.clear();
            tab.revision += 1;
            self.ui.selected_media_line = None;
            self.ensure_caret_visible();
            self.update_inline_popup();
            self.refresh_active_note_meta();
            self.arm_wal_timer();
            self.sync_window_title();
            self.request_redraw();
        }
    }

    fn toggle_inline_wrap(&mut self, marker: &str) {
        let tab = self.active_tab_mut();
        if tab.read_only { return; }
        let mlen = marker.len();
        let range = if let Some((s, e)) = tab.selection_range() {
            Some((s, e))
        } else {
            // If caret lies inside an existing balanced `**...**` / `*...*` / `==...==` / `~~...~~` span,
            // unwrap that whole span cleanly instead of double-wrapping a single word inside it!
            let (line_idx, col_b) = tab.engine.byte_to_line_col(tab.cursor);
            let ls = tab.engine.line_start_byte(line_idx);
            let line = tab.engine.line_text(line_idx);
            if let Some((span_s, span_e)) = slate_core::enclosing_inline_span(&line, col_b, marker) {
                Some((ls + span_s, ls + span_e))
            } else {
                // Otherwise, format the word touching the caret cleanly instead of dropping empty `****`.
                let b = line.as_bytes();
                let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80;
                let mut ws = col_b.min(b.len());
                while ws > 0 && is_word(b[ws - 1]) { ws -= 1; }
                let mut we = col_b.min(b.len());
                while we < b.len() && is_word(b[we]) { we += 1; }
                if we > ws { Some((ls + ws, ls + we)) } else { None }
            }
        };
        if let Some((s, e)) = range {
            let sel = tab.engine.slice_to_string(s, e);
            let is_single_star = marker == "*";
            let outer_wrapped = if is_single_star {
                let left_star = s >= 1 && tab.engine.slice_to_string(s - 1, s) == "*";
                let left_dbl = s >= 2 && tab.engine.slice_to_string(s - 2, s) == "**";
                let left_tri = s >= 3 && tab.engine.slice_to_string(s - 3, s) == "***";
                let right_star = e + 1 <= tab.engine.len_bytes() && tab.engine.slice_to_string(e, e + 1) == "*";
                let right_dbl = e + 2 <= tab.engine.len_bytes() && tab.engine.slice_to_string(e, e + 2) == "**";
                let right_tri = e + 3 <= tab.engine.len_bytes() && tab.engine.slice_to_string(e, e + 3) == "***";
                left_star && (!left_dbl || left_tri) && right_star && (!right_dbl || right_tri)
            } else {
                s >= mlen
                    && e + mlen <= tab.engine.len_bytes()
                    && tab.engine.slice_to_string(s - mlen, s) == marker
                    && tab.engine.slice_to_string(e, e + mlen) == marker
            };
            let inner_wrapped = sel.starts_with(marker)
                && sel.ends_with(marker)
                && sel.len() >= mlen * 2
                && (!is_single_star
                    || ((!sel.starts_with("**") || sel.starts_with("***"))
                        && (!sel.ends_with("**") || sel.ends_with("***"))))
                && !sel[mlen..sel.len() - mlen].contains(marker);
            if outer_wrapped {
                let end = tab.engine.replace(s - mlen, e + mlen, &sel);
                tab.anchor = s - mlen;
                tab.cursor = end;
            } else if inner_wrapped {
                let inner = sel[mlen..sel.len() - mlen].to_owned();
                let end = tab.engine.replace(s, e, &inner);
                tab.anchor = s;
                tab.cursor = end;
            } else {
                let trimmed_lead = sel.len() - sel.trim_start().len();
                let trimmed_trail = sel.len() - sel.trim_end().len();
                if trimmed_lead + trimmed_trail < sel.len() {
                    let core = &sel[trimmed_lead..sel.len() - trimmed_trail];
                    let lead = &sel[..trimmed_lead];
                    let trail = &sel[sel.len() - trimmed_trail..];
                    let wrapped = format!("{lead}{marker}{core}{marker}{trail}");
                    let _ = tab.engine.replace(s, e, &wrapped);
                    tab.anchor = s + trimmed_lead + mlen;
                    tab.cursor = tab.anchor + core.len();
                } else {
                    let wrapped = format!("{marker}{sel}{marker}");
                    let end = tab.engine.replace(s, e, &wrapped);
                    tab.anchor = s + mlen;
                    tab.cursor = end - mlen;
                }
            }
            tab.revision += 1;
            tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Format", CoalesceKind::None);
            self.ensure_caret_visible();
            self.reset_caret_blink();
            self.arm_wal_timer();
        } else {
            // Caret at whitespace/empty line: step past closing marker if right before it, else toggle pending state (never emit `****`).
            let (line_idx, col_b) = tab.engine.byte_to_line_col(tab.cursor);
            let line = tab.engine.line_text(line_idx);
            if col_b + mlen <= line.len() && line.get(col_b..col_b + mlen) == Some(marker) {
                tab.cursor += mlen;
                tab.anchor = tab.cursor;
            } else {
                match marker {
                    "**" => self.ui.pending_bold = !self.ui.pending_bold,
                    "*" => self.ui.pending_italic = !self.ui.pending_italic,
                    "==" => self.ui.pending_highlight = !self.ui.pending_highlight,
                    "~~" => self.ui.pending_strike = !self.ui.pending_strike,
                    _ => {}
                }
            }
            self.reset_caret_blink();
        }
        self.request_redraw();
    }

    fn toggle_inline_wrap_pair(&mut self, open: &str, close: &str) {
        let tab = self.active_tab_mut();
        if tab.read_only { return; }
        let olen = open.len();
        let clen = close.len();
        let range = if let Some((s, e)) = tab.selection_range() {
            Some((s, e))
        } else {
            let (line_idx, col_b) = tab.engine.byte_to_line_col(tab.cursor);
            let ls = tab.engine.line_start_byte(line_idx);
            let line = tab.engine.line_text(line_idx);
            if let Some((span_s, span_e)) = slate_core::enclosing_inline_pair(&line, col_b, open, close) {
                Some((ls + span_s, ls + span_e))
            } else {
                let b = line.as_bytes();
                let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80;
                let mut ws = col_b.min(b.len());
                while ws > 0 && is_word(b[ws - 1]) { ws -= 1; }
                let mut we = col_b.min(b.len());
                while we < b.len() && is_word(b[we]) { we += 1; }
                if we > ws { Some((ls + ws, ls + we)) } else { None }
            }
        };
        if let Some((s, e)) = range {
            let win_s = s.saturating_sub(olen.max(64));
            let win_e = (e + clen.max(64)).min(tab.engine.len_bytes());
            let local = tab.engine.slice_to_string(win_s, win_e);
            let ls_rel = s.saturating_sub(win_s);
            let le_rel = e.saturating_sub(win_s);
            if le_rel <= local.len() && local.is_char_boundary(ls_rel) && local.is_char_boundary(le_rel) {
                let (rs, re, rep, na, nc) = slate_core::toggle_inline_wrap_pair(&local, ls_rel, le_rel, open, close);
                let _ = tab.engine.replace(win_s + rs, win_s + re, &rep);
                tab.anchor = win_s + na;
                tab.cursor = win_s + nc;
            } else {
                let sel = tab.engine.slice_to_string(s, e);
                let wrapped = format!("{open}{sel}{close}");
                let end = tab.engine.replace(s, e, &wrapped);
                tab.anchor = s + olen;
                tab.cursor = end - clen;
            }
            tab.revision += 1;
            tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Format", CoalesceKind::None);
            self.ensure_caret_visible();
            self.reset_caret_blink();
            self.arm_wal_timer();
        } else {
            let (line_idx, col_b) = tab.engine.byte_to_line_col(tab.cursor);
            let line = tab.engine.line_text(line_idx);
            if col_b + clen <= line.len() && line.get(col_b..col_b + clen) == Some(close) {
                tab.cursor += clen;
                tab.anchor = tab.cursor;
            } else if open == "<u>" {
                self.ui.pending_underline = !self.ui.pending_underline;
            }
            self.reset_caret_blink();
        }
        self.request_redraw();
    }

    fn apply_text_color(&mut self, color_hex: Option<&str>) {
        let tab = self.active_tab_mut();
        if tab.read_only { return; }
        let range = if let Some((s, e)) = tab.selection_range() {
            Some((s, e))
        } else {
            let (line_idx, col_b) = tab.engine.byte_to_line_col(tab.cursor);
            let ls = tab.engine.line_start_byte(line_idx);
            let line = tab.engine.line_text(line_idx);
            if let Some((span_s, span_e, _, _)) = slate_core::enclosing_color_span(&line, col_b) {
                Some((ls + span_s, ls + span_e))
            } else {
                let b = line.as_bytes();
                let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80;
                let mut ws = col_b.min(b.len());
                while ws > 0 && is_word(b[ws - 1]) { ws -= 1; }
                let mut we = col_b.min(b.len());
                while we < b.len() && is_word(b[we]) { we += 1; }
                if we > ws { Some((ls + ws, ls + we)) } else { None }
            }
        };
        if let Some((s, e)) = range {
            // Check immediately outside `[s, e]` for an existing `<span style="color:#RRGGBB">...</span>`
            // so replacing or resetting color on an active selection never double-wraps spans!
            let outer_win_s = s.saturating_sub(64);
            let outer_win_e = (e + 7).min(tab.engine.len_bytes());
            let before_s = tab.engine.slice_to_string(outer_win_s, s);
            let after_s = tab.engine.slice_to_string(e, outer_win_e);
            let (eff_s, eff_e) = if after_s.as_bytes().len() >= 7 && after_s.as_bytes()[..7].eq_ignore_ascii_case(b"</span>") {
                if let Some(lt_off) = before_s.rfind('<') {
                    if let Some((open_len, _)) = slate_core::parse_color_span_open(&before_s[lt_off..]) {
                        if lt_off + open_len == before_s.len() {
                            (outer_win_s + lt_off, e + 7)
                        } else { (s, e) }
                    } else { (s, e) }
                } else { (s, e) }
            } else {
                (s, e)
            };
            let sel = tab.engine.slice_to_string(eff_s, eff_e);
            let inner = if let Some((open_len, _)) = slate_core::parse_color_span_open(&sel) {
                let sb = sel.as_bytes();
                if sb.len() >= open_len + 7 && sb[sb.len() - 7..].eq_ignore_ascii_case(b"</span>") {
                    sel[open_len..sel.len() - 7].to_owned()
                } else {
                    sel
                }
            } else {
                sel
            };
            let (rs, re, rep, na, nc) = match color_hex {
                Some(hex) => {
                    let open = format!("<span style=\"color:{hex}\">");
                    let olen = open.len();
                    let w = format!("{open}{inner}</span>");
                    let wlen = w.len();
                    (eff_s, eff_e, w, eff_s + olen, eff_s + wlen - 7)
                }
                None => {
                    let len = inner.len();
                    (eff_s, eff_e, inner, eff_s, eff_s + len)
                }
            };
            let _ = tab.engine.replace(rs, re, &rep);
            tab.anchor = na;
            tab.cursor = nc;
            tab.revision += 1;
            tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Text Color", CoalesceKind::None);
            self.ensure_caret_visible();
            self.reset_caret_blink();
            self.arm_wal_timer();
        } else {
            self.ui.pending_text_color = color_hex.map(str::to_owned);
            self.reset_caret_blink();
        }
        self.request_redraw();
    }

    fn wrap_selection_as_link(&mut self) {
        let clip_url = get_clipboard_text(self.hwnd)
            .map(|u| u.trim().to_owned())
            .filter(|u| (u.starts_with("https://") || u.starts_with("http://")) && !u.contains(char::is_whitespace) && u.len() <= 2048);
        {
            let tab = self.active_tab_mut();
            if tab.read_only { return; }
            let Some((s, e)) = tab.selection_range() else { return; };
            let sel = tab.engine.slice_to_string(s, e);
            if sel.contains('\n') || sel.contains('\r') { return; }
            if let Some(url) = clip_url {
                let linked = format!("[{sel}]({url})");
                let end = tab.engine.replace(s, e, &linked);
                tab.anchor = end;
                tab.cursor = end;
            } else {
                let linked = format!("[{sel}](https://)");
                let end = tab.engine.replace(s, e, &linked);
                tab.anchor = end - 1;
                tab.cursor = end - 1;
            }
            tab.revision += 1;
            tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Link", CoalesceKind::None);
        }
        self.ensure_caret_visible();
        self.reset_caret_blink();
        self.arm_wal_timer();
        self.request_redraw();
    }

    fn renumber_lists_at(&mut self, anchor_line: usize) {
        let total = self.active_tab().engine.line_count();
        if anchor_line >= total { return; }
        let is_listish = |t: &str| {
            let tr = t.trim_start();
            parse_numbered_prefix(tr).is_some()
                || tr.starts_with("- ")
                || tr.starts_with("* ")
                || tr.starts_with("- [ ")
                || tr.starts_with("- [x")
                || tr.starts_with("- [X")
        };
        let min_l = anchor_line.saturating_sub(250);
        let max_l = (anchor_line + 250).min(total - 1);
        let mut s = anchor_line;
        while s > min_l && is_listish(&self.active_tab().engine.line_text(s - 1)) {
            s -= 1;
        }
        let mut e = anchor_line;
        while e < max_l && is_listish(&self.active_tab().engine.line_text(e + 1)) {
            e += 1;
        }
        let orig: Vec<String> = (s..=e).map(|i| self.active_tab().engine.line_text(i)).collect();
        let updates = slate_core::renumber_numbered_list_lines(&orig, anchor_line - s);
        if !updates.is_empty() {
            let tab = self.active_tab_mut();
            let (cur_l, cur_c) = tab.engine.byte_to_line_col(tab.cursor);
            for (local_i, rep) in updates.into_iter().rev() {
                let abs_l = s + local_i;
                let bs = tab.engine.line_start_byte(abs_l);
                let be = tab.engine.line_end_byte(abs_l, false);
                let _ = tab.engine.replace(bs, be, &rep);
            }
            if cur_l >= s && cur_l <= e {
                let nls = tab.engine.line_start_byte(cur_l);
                let nlt_len = tab.engine.line_text(cur_l).len();
                let np = tab.engine.snap_byte(nls + cur_c.min(nlt_len));
                tab.cursor = np;
                tab.anchor = np;
            }
            tab.revision += 1;
            tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Renumber List", CoalesceKind::None);
        }
    }

    fn clear_inline_formatting(&mut self) {
        let tab = self.active_tab_mut();
        if tab.read_only { return; }
        let (s, e) = if let Some((mut s, mut e)) = tab.selection_range() {
            // Also expand across immediately enclosing inline markers (e.g. Bold then Clear Format).
            for (open, close) in [("**", "**"), ("==", "=="), ("~~", "~~"), ("<u>", "</u>"), ("`", "`"), ("*", "*")] {
                if s >= open.len()
                    && e + close.len() <= tab.engine.len_bytes()
                    && tab.engine.slice_to_string(s - open.len(), s).eq_ignore_ascii_case(open)
                    && tab.engine.slice_to_string(e, e + close.len()).eq_ignore_ascii_case(close)
                {
                    s -= open.len();
                    e += close.len();
                }
            }
            let bs_off = s.saturating_sub(64);
            let before_s = tab.engine.slice_to_string(bs_off, s);
            let after_s = tab.engine.slice_to_string(e, (e + 7).min(tab.engine.len_bytes()));
            if after_s.as_bytes().len() >= 7 && after_s.as_bytes()[..7].eq_ignore_ascii_case(b"</span>") {
                if let Some(lt) = before_s.rfind('<') {
                    if let Some((olen, _)) = slate_core::parse_color_span_open(&before_s[lt..]) {
                        if lt + olen == before_s.len() {
                            s = bs_off + lt;
                            e += 7;
                        }
                    }
                }
            }
            (s, e)
        } else {
            let (line_idx, col_b) = tab.engine.byte_to_line_col(tab.cursor);
            let ls = tab.engine.line_start_byte(line_idx);
            let line = tab.engine.line_text(line_idx);
            let mut found = None;
            for mk in ["**", "==", "~~", "`", "*"] {
                if let Some((ss, ee)) = slate_core::enclosing_inline_span(&line, col_b, mk) {
                    found = Some((ls + ss, ls + ee));
                    break;
                }
            }
            if found.is_none() {
                if let Some((ss, ee)) = slate_core::enclosing_inline_pair(&line, col_b, "<u>", "</u>") {
                    found = Some((ls + ss, ls + ee));
                } else if let Some((ss, ee, _, _)) = slate_core::enclosing_color_span(&line, col_b) {
                    found = Some((ls + ss, ls + ee));
                }
            }
            let Some(rng) = found else { return; };
            rng
        };
        let raw = tab.engine.slice_to_string(s, e);
        let stripped = slate_core::preserve_lines_clear_inline(&raw);
        let end = tab.engine.replace(s, e, &stripped);
        tab.anchor = s;
        tab.cursor = end;
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), end, s, "Clear Format", CoalesceKind::None);
        self.ensure_caret_visible();
        self.arm_wal_timer();
        self.request_redraw();
    }

    fn set_line_heading_prefix(&mut self, prefix: &str) {
        let tab = self.active_tab_mut();
        if tab.read_only { return; }
        let (sl, el) = if let Some((s, e)) = tab.selection_range() {
            let (sl, _) = tab.engine.byte_to_line_col(s);
            let (mut el, ec) = tab.engine.byte_to_line_col(e);
            if ec == 0 && el > sl { el -= 1; }
            (sl, el)
        } else {
            let (l, _) = tab.engine.byte_to_line_col(tab.cursor);
            (l, l)
        };
        for l in (sl..=el).rev() {
            let ls = tab.engine.line_start_byte(l);
            let le = tab.engine.line_end_byte(l, false);
            let line_s = tab.engine.line_text(l);
            let (vis_line_s, line_align) = slate_core::split_align_comment(&line_s);
            let lead_len = vis_line_s.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
            let after = &vis_line_s[lead_len..];
            let body = after
                .strip_prefix("###### ")
                .or_else(|| after.strip_prefix("##### "))
                .or_else(|| after.strip_prefix("#### "))
                .or_else(|| after.strip_prefix("### "))
                .or_else(|| after.strip_prefix("## "))
                .or_else(|| after.strip_prefix("# "))
                .or_else(|| after.strip_prefix("- [ ] "))
                .or_else(|| after.strip_prefix("- [x] "))
                .or_else(|| after.strip_prefix("- [X] "))
                .or_else(|| after.strip_prefix("* [ ] "))
                .or_else(|| after.strip_prefix("* [x] "))
                .or_else(|| after.strip_prefix("* [X] "))
                .or_else(|| after.strip_prefix("> [!STICKY] "))
                .or_else(|| after.strip_prefix("> [!NOTE] "))
                .or_else(|| after.strip_prefix("> [!TIP] "))
                .or_else(|| after.strip_prefix("> [!WARNING] "))
                .or_else(|| after.strip_prefix("> [!CAUTION] "))
                .or_else(|| after.strip_prefix("- "))
                .or_else(|| after.strip_prefix("* "))
                .or_else(|| after.strip_prefix("> "))
                .or_else(|| parse_numbered_prefix(after).map(|(_, rest)| rest))
                .unwrap_or(after);
            let cur_col = tab.cursor.saturating_sub(ls);
            let removed = vis_line_s.len() - body.len();
            let new_vis = format!("{prefix}{body}");
            let new_line = slate_core::set_line_alignment(&new_vis, line_align);
            let _end = tab.engine.replace(ls, le, &new_line);
            if sl == el {
                let np = (ls + prefix.len() + cur_col.saturating_sub(removed)).min(ls + new_vis.len());
                tab.cursor = np;
                tab.anchor = np;
            }
        }
        if sl != el {
            tab.anchor = tab.engine.line_start_byte(sl);
            tab.cursor = tab.engine.line_end_byte(el, false);
        }
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Text Style", CoalesceKind::None);
        self.ensure_caret_visible();
        self.reset_caret_blink();
        self.arm_wal_timer();
        self.request_redraw();
    }

    fn toggle_line_prefix(&mut self, prefix: &str) {
        let is_numbered = prefix == "1. ";
        let (start_line, end_line) = {
            let tab = self.active_tab();
            if tab.read_only { return; }
            if let Some((s, e)) = tab.selection_range() {
                let (sl, _) = tab.engine.byte_to_line_col(s);
                let (mut el, ec) = tab.engine.byte_to_line_col(e);
                if ec == 0 && el > sl { el -= 1; }
                (sl, el)
            } else {
                let (l, _) = tab.engine.byte_to_line_col(tab.cursor);
                (l, l)
            }
        };
        let strip_any_prefix = |line_s: &str| -> (usize, String) {
            let lead_len = line_s.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
            let after = &line_s[lead_len..];
            let stripped = after
                .strip_prefix("###### ")
                .or_else(|| after.strip_prefix("##### "))
                .or_else(|| after.strip_prefix("#### "))
                .or_else(|| after.strip_prefix("### "))
                .or_else(|| after.strip_prefix("## "))
                .or_else(|| after.strip_prefix("# "))
                .or_else(|| after.strip_prefix("- [ ] "))
                .or_else(|| after.strip_prefix("- [x] "))
                .or_else(|| after.strip_prefix("- [X] "))
                .or_else(|| after.strip_prefix("* [ ] "))
                .or_else(|| after.strip_prefix("* [x] "))
                .or_else(|| after.strip_prefix("- "))
                .or_else(|| after.strip_prefix("* "))
                .or_else(|| after.strip_prefix("> "))
                .or_else(|| parse_numbered_prefix(after).map(|(_, rest)| rest))
                .unwrap_or(after);
            let removed = lead_len + (after.len() - stripped.len());
            (removed, stripped.to_owned())
        };

        {
            let tab = self.active_tab_mut();
            if start_line == end_line {
                let l = start_line;
                let ls = tab.engine.line_start_byte(l);
                let le = tab.engine.line_end_byte(l, false);
                let cur_col = tab.cursor.saturating_sub(ls);
                let line_s = tab.engine.line_text(l);
                let (vis_line_s, line_align) = slate_core::split_align_comment(&line_s);
                let lead_len = vis_line_s.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
                let lead = &vis_line_s[..lead_len];
                let after = &vis_line_s[lead_len..];
                let already_match = if is_numbered {
                    parse_numbered_prefix(after).map(|(_, rest)| (vis_line_s.len() - rest.len(), format!("{lead}{rest}")))
                } else if prefix == "- [ ] " {
                    after
                        .strip_prefix("- [ ] ")
                        .or_else(|| after.strip_prefix("- [x] "))
                        .or_else(|| after.strip_prefix("- [X] "))
                        .or_else(|| after.strip_prefix("* [ ] "))
                        .or_else(|| after.strip_prefix("* [x] "))
                        .or_else(|| after.strip_prefix("* [X] "))
                        .map(|rest| (6usize, format!("{lead}{rest}")))
                } else if prefix == "- " && (after.starts_with("- [ ] ") || after.starts_with("- [x] ") || after.starts_with("- [X] ")) {
                    None
                } else {
                    after.strip_prefix(prefix).map(|rest| (prefix.len(), format!("{lead}{rest}")))
                };
                let (new_vis, new_col) = if let Some((plen, rest_line)) = already_match {
                    (rest_line, cur_col.saturating_sub(plen))
                } else if is_numbered {
                    let (removed, body) = strip_any_prefix(vis_line_s);
                    let nl = format!("{lead}1. {body}");
                    let rel = cur_col.saturating_sub(removed);
                    (nl, lead.len() + 3 + rel)
                } else {
                    let (removed, body) = strip_any_prefix(vis_line_s);
                    let nl = format!("{lead}{prefix}{body}");
                    let rel = cur_col.saturating_sub(removed);
                    (nl, lead.len() + prefix.len() + rel)
                };
                let new_line = slate_core::set_line_alignment(&new_vis, line_align);
                let _end = tab.engine.replace(ls, le, &new_line);
                tab.cursor = (ls + new_col).min(ls + new_vis.len());
                tab.anchor = tab.cursor;
            } else {
                let mut all_have = true;
                for l in start_line..=end_line {
                    let txt = tab.engine.line_text(l);
                    let tr = slate_core::split_align_comment(&txt).0.trim_start();
                    let matches = if is_numbered { parse_numbered_prefix(tr).is_some() } else { tr.starts_with(prefix) };
                    if !matches {
                        all_have = false;
                        break;
                    }
                }
                for l in (start_line..=end_line).rev() {
                    let ls = tab.engine.line_start_byte(l);
                    let le = tab.engine.line_end_byte(l, false);
                    let line_s = tab.engine.line_text(l);
                    let (vis_line_s, line_align) = slate_core::split_align_comment(&line_s);
                    let lead_len = vis_line_s.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
                    let lead = &vis_line_s[..lead_len];
                    let after = &vis_line_s[lead_len..];
                    let new_vis = if all_have {
                        if is_numbered {
                            parse_numbered_prefix(after).map(|(_, r)| format!("{lead}{r}")).unwrap_or_else(|| vis_line_s.to_owned())
                        } else {
                            format!("{lead}{}", after.strip_prefix(prefix).unwrap_or(after))
                        }
                    } else if is_numbered {
                        let (_, body) = strip_any_prefix(vis_line_s);
                        let n = (l - start_line) + 1;
                        format!("{lead}{n}. {body}")
                    } else {
                        let (_, body) = strip_any_prefix(vis_line_s);
                        format!("{lead}{prefix}{body}")
                    };
                    let new_line = slate_core::set_line_alignment(&new_vis, line_align);
                    let _ = tab.engine.replace(ls, le, &new_line);
                }
                let ns = tab.engine.line_start_byte(start_line);
                let ne = tab.engine.line_end_byte(end_line, false);
                tab.anchor = ns;
                tab.cursor = ne;
            }
            tab.revision += 1;
            tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Block Format", CoalesceKind::None);
        }
        if is_numbered {
            self.renumber_lists_at(start_line);
        }
        self.ensure_caret_visible();
        self.reset_caret_blink();
        self.arm_wal_timer();
        self.request_redraw();
    }

    fn set_paragraph_alignment(&mut self, align: TextAlign) {
        if self.active_tab().read_only {
            return;
        }
        // Align selected image block directly if one is active
        if let Some(img_line) = self.ui.selected_media_line {
            let ma = match align {
                TextAlign::Center => MediaAlign::Center,
                TextAlign::Right => MediaAlign::Right,
                TextAlign::Left | TextAlign::Justify => MediaAlign::Left,
            };
            self.commit_image_attrs(img_line, None, Some(ma));
            return;
        }

        let (sl, el, col_b_cur) = {
            let tab = self.active_tab();
            if let Some((s, e)) = tab.selection_range() {
                let (sl, _) = tab.engine.byte_to_line_col(s);
                let (mut el, ec) = tab.engine.byte_to_line_col(e);
                if ec == 0 && el > sl {
                    el -= 1;
                }
                (sl, el, tab.cursor.saturating_sub(tab.engine.line_start_byte(sl)))
            } else {
                let (l, cb) = tab.engine.byte_to_line_col(tab.cursor);
                (l, l, cb)
            }
        };

        // Single-line image embed under caret: sync image alignment tag cleanly
        if sl == el {
            let lt = self.active_tab().engine.line_text(sl);
            let tr = slate_core::split_align_comment(&lt).0.trim();
            if let Some((_, target)) = parse_media_embed(tr) {
                let low = target.to_ascii_lowercase();
                if !low.ends_with(".ink.json") && !low.ends_with(".wav") && !low.ends_with(".mp3") && !low.ends_with(".m4a") {
                    let ma = match align {
                        TextAlign::Center => MediaAlign::Center,
                        TextAlign::Right => MediaAlign::Right,
                        TextAlign::Left | TextAlign::Justify => MediaAlign::Left,
                    };
                    self.commit_image_attrs(sl, None, Some(ma));
                    return;
                }
            }
            // Active Markdown table cell: update column alignment in the table separator row
            if !is_line_in_fence(&self.active_tab().engine, sl)
                && tr.starts_with('|')
                && slate_core::unescaped_pipe_indices(tr).len() >= 2
                && !slate_core::is_table_separator(tr)
            {
                let mut t0 = sl;
                while t0 > 0 && self.active_tab().engine.line_text(t0 - 1).trim_start().starts_with('|') {
                    t0 -= 1;
                }
                let sep_line = t0 + 1;
                if sep_line < self.active_tab().engine.line_count() {
                    let sep_s = self.active_tab().engine.line_text(sep_line);
                    if slate_core::is_table_separator(&sep_s) {
                        let pipes = slate_core::unescaped_pipe_indices(&lt);
                        let ci = pipes.windows(2).position(|w| col_b_cur <= w[1]).unwrap_or(0);
                        let new_sep = slate_core::set_table_col_alignment(&sep_s, ci, align);
                        let tab = self.active_tab_mut();
                        let sep_start = tab.engine.line_start_byte(sep_line);
                        let sep_end = tab.engine.line_end_byte(sep_line, false);
                        let _ = tab.engine.replace(sep_start, sep_end, &new_sep);
                        tab.revision += 1;
                        tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Table Align", CoalesceKind::None);
                        self.ensure_caret_visible();
                        self.reset_caret_blink();
                        self.arm_wal_timer();
                        self.request_redraw();
                        return;
                    }
                }
            }
        }

        let total_lines = self.active_tab().engine.line_count();
        for l in (sl..=el.min(total_lines.saturating_sub(1))).rev() {
            if is_line_in_fence(&self.active_tab().engine, l) {
                continue;
            }
            let lt = self.active_tab().engine.line_text(l);
            let tr = lt.trim();
            if tr == "---" || tr == "***" || slate_core::is_table_separator(tr) || tr.starts_with('|') {
                continue;
            }
            if sl != el && tr.is_empty() {
                continue;
            }
            let (vis_lt, _) = slate_core::split_align_comment(&lt);
            let new_line = slate_core::set_line_alignment(&lt, align);
            let tab = self.active_tab_mut();
            let ls = tab.engine.line_start_byte(l);
            let le = tab.engine.line_end_byte(l, false);
            let _ = tab.engine.replace(ls, le, &new_line);
            if sl == el {
                let np = ls + col_b_cur.min(vis_lt.len());
                tab.cursor = tab.engine.snap_byte(np);
                tab.anchor = tab.cursor;
            }
        }
        {
            let tab = self.active_tab_mut();
            if sl != el {
                tab.anchor = tab.engine.line_start_byte(sl);
                let end_lt = tab.engine.line_text(el);
                let end_vis = slate_core::split_align_comment(&end_lt).0.len();
                tab.cursor = tab.engine.line_start_byte(el) + end_vis;
            }
            tab.revision += 1;
            tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Align Text", CoalesceKind::None);
        }
        self.ensure_caret_visible();
        self.reset_caret_blink();
        self.arm_wal_timer();
        self.sync_window_title();
        self.request_redraw();
    }

    fn toggle_source_mode(&mut self) {
        let currently_rich = self.is_rich_active();
        if currently_rich {
            self.active_tab_mut().view_source = true;
            let t = self.active_tab_mut();
            t.scroll_line = 0.0;
            t.target_scroll_line = 0.0;
        } else {
            self.ui.clean_markdown = true;
            self.settings.clean_markdown = true;
            let t = self.active_tab_mut();
            t.view_source = false;
            t.is_markdown = true;
            t.scroll_x = 0.0;
        }
        let is_src = !self.is_rich_active();
        self.painter.invalidate_cache();
        self.ensure_caret_visible();
        self.reset_caret_blink();
        self.show_toast(if is_src { "Plain Text / Source" } else { "Rich Note" });
    }

    fn new_tab(&mut self, ephemeral: bool) {
        self.clear_pending_styles();
        let tab = if ephemeral {
            TabDoc::new_ephemeral(format!("ghost-{}", slate_core::history_tree::now_ms()), "Private Note".to_owned())
        } else {
            let untitled_n = self.tabs.iter().filter(|t| t.path.is_none() && !t.ephemeral).count();
            let title = if untitled_n == 0 {
                "Untitled".to_owned()
            } else {
                format!("Untitled {}", untitled_n + 1)
            };
            let id = AppPaths::new_untitled_id(self.untitled_seq);
            self.untitled_seq += 1;
            TabDoc::new_empty(id, title)
        };
        self.tabs.push(tab);
        self.ui.active_tab = self.tabs.len() - 1;
        self.ui.focused_pane = 0;
        self.ui.selected_media_line = None;
        self.ensure_tab_visible_in_strip(self.ui.active_tab);
        self.arm_wal_timer();
        self.painter.invalidate_cache();
        self.reset_caret_blink();
        self.sync_window_title();
        self.request_redraw();
    }

    fn toggle_split(&mut self) {
        if self.ui.split_mode == SplitMode::None {
            if self.tabs.len() == 1 {
                let untitled_n = self.tabs.iter().filter(|t| t.path.is_none() && !t.ephemeral).count();
                let title = if untitled_n == 0 { "Untitled".to_owned() } else { format!("Untitled {}", untitled_n + 1) };
                let id = AppPaths::new_untitled_id(self.untitled_seq);
                self.untitled_seq += 1;
                self.tabs.push(TabDoc::new_empty(id, title));
                self.ui.split_tab = Some(self.tabs.len() - 1);
            } else {
                let max_idx = self.tabs.len().saturating_sub(1);
                let cur = self.ui.split_tab.unwrap_or((self.ui.active_tab + 1) % self.tabs.len()).min(max_idx);
                let alt_tab = if cur == self.ui.active_tab {
                    (self.ui.active_tab + 1) % self.tabs.len()
                } else {
                    cur
                };
                self.ui.split_tab = Some(alt_tab);
            }
            self.ui.split_mode = SplitMode::SideBySide;
            self.show_toast("Split view");
        } else {
            self.ui.split_mode = SplitMode::None;
            self.ui.focused_pane = 0;
            self.show_toast("Single pane");
        }
        self.painter.invalidate_cache();
        self.request_redraw();
    }

    fn record_closed_tab(&mut self, tab: &TabDoc) {
        if tab.ephemeral {
            return;
        }
        let text = if tab.path.is_none() || tab.is_dirty() {
            let len = tab.engine.len_bytes().min(2 * 1024 * 1024);
            Some(tab.engine.slice_to_string(0, len))
        } else {
            None
        };
        if tab.path.is_none() && text.as_deref().unwrap_or("").trim().is_empty() {
            return;
        }
        self.ui.recently_closed.insert(
            0,
            crate::editor_state::ClosedTabEntry {
                title: tab.title.clone(),
                path: tab.path.clone(),
                text,
                closed_ms: slate_core::history_tree::now_ms(),
            },
        );
        self.ui.recently_closed.truncate(12);
    }

    fn reopen_closed_tab(&mut self, slot: usize) {
        if slot >= self.ui.recently_closed.len() {
            self.show_toast("No recently closed tab");
            return;
        }
        let entry = self.ui.recently_closed.remove(slot);
        if let Some(path) = entry.path {
            if path.exists() {
                if path.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("pdf")).unwrap_or(false) {
                    self.import_pdf_file(&path);
                    self.show_toast(format!("Reopened {}", entry.title));
                    return;
                }
                self.open_path(&path, true, None);
                if let Some(txt) = entry.text {
                    if let Some(tab) = self.tabs.get_mut(self.ui.active_tab) {
                        if tab.engine.slice_to_string(0, tab.engine.len_bytes().min(2 * 1024 * 1024)) != txt {
                            let len = tab.engine.len_bytes();
                            tab.engine.replace(0, len, &txt);
                            tab.history.record(tab.engine.clone(), 0, 0, "Reopen draft", CoalesceKind::None);
                            self.arm_wal_timer();
                        }
                    }
                }
                self.show_toast(format!("Reopened {}", entry.title));
                return;
            }
        }
        let id = AppPaths::new_untitled_id(self.untitled_seq);
        self.untitled_seq += 1;
        let mut tab = TabDoc::new_empty(id, entry.title.clone());
        if let Some(txt) = entry.text {
            if !txt.is_empty() {
                tab.engine.insert(0, &txt);
                tab.history.record(tab.engine.clone(), txt.len(), txt.len(), "Reopen tab", CoalesceKind::None);
                tab.cursor = txt.len();
                tab.anchor = txt.len();
            }
        }
        self.tabs.push(tab);
        self.ui.active_tab = self.tabs.len() - 1;
        self.ui.focused_pane = 0;
        self.ensure_tab_visible_in_strip(self.ui.active_tab);
        self.arm_wal_timer();
        self.painter.invalidate_cache();
        self.sync_window_title();
        self.request_redraw();
        self.show_toast(format!("Reopened {}", entry.title));
    }

    fn close_tab(&mut self, idx: usize) {
        let _ = self.close_tab_checked(idx);
    }

    fn close_tab_checked(&mut self, idx: usize) -> bool {
        if idx >= self.tabs.len() { return false; }
        let is_empty_draft = self.tabs[idx].path.is_none()
            && self.tabs[idx].engine.len_bytes() == 0;
        if self.tabs[idx].ephemeral {
            self.tabs[idx].wipe_ephemeral();
        } else if is_empty_draft {
            // Blank untitled tabs close cleanly without prompting.
        } else if self.tabs[idx].is_dirty() {
            let msg = format!("Save changes to {}?", self.tabs[idx].title);
            let wmsg = to_wide_str(&msg);
            let res = unsafe { MessageBoxW(Some(self.hwnd), PCWSTR(wmsg.as_ptr()), w!("Raeen Notes"), MB_YESNOCANCEL | MB_ICONQUESTION) };
            if res == IDYES {
                self.ui.active_tab = idx;
                self.ui.focused_pane = 0;
                if self.tabs[idx].pdf.is_some() {
                    if !self.save_pdf_tab(idx) {
                        return false;
                    }
                } else if !self.save_active() {
                    return false;
                }
                let closed = self.tabs[idx].clone();
                self.record_closed_tab(&closed);
            } else if res != IDNO {
                return false;
            } else {
                let closed = self.tabs[idx].clone();
                self.record_closed_tab(&closed);
            }
        } else {
            let closed = self.tabs[idx].clone();
            self.record_closed_tab(&closed);
        }
        SafetyLog::clear(&self.paths.recovery_path_for_id(&self.tabs[idx].doc_id));
        self.ui.hover_tab = None;
        self.ui.hover_tab_close = None;
        self.ui.hover_new_tab = false;
        self.ui.selected_media_line = None;
        self.ui.popover = PopoverKind::None;
        let prev_active = self.ui.active_tab;
        self.tabs.remove(idx);
        if self.tabs.is_empty() {
            let id = AppPaths::new_untitled_id(self.untitled_seq);
            self.untitled_seq += 1;
            self.tabs.push(TabDoc::new_empty(id, "Untitled".to_owned()));
            self.ui.active_tab = 0;
            self.ui.split_mode = SplitMode::None;
            self.ui.split_tab = None;
            self.ui.tab_scroll_idx = 0;
            self.ui.vtabs_scroll = 0.0;
        } else {
            if idx < prev_active {
                self.ui.active_tab = prev_active - 1;
            } else if prev_active >= self.tabs.len() {
                self.ui.active_tab = self.tabs.len() - 1;
            }
            if let Some(st) = self.ui.split_tab {
                self.ui.split_tab = if st == idx {
                    Some(self.ui.active_tab)
                } else if st > idx {
                    Some(st - 1)
                } else {
                    Some(st)
                };
            }
            if idx < self.ui.tab_scroll_idx {
                self.ui.tab_scroll_idx = self.ui.tab_scroll_idx.saturating_sub(1);
            }
        }
        if self.ui.tab_scroll_idx >= self.tabs.len() { self.ui.tab_scroll_idx = self.tabs.len().saturating_sub(1); }
        let max_vt = (self.tabs.len() as f32 * 35.0 - 200.0).max(0.0);
        self.ui.vtabs_scroll = self.ui.vtabs_scroll.clamp(0.0, max_vt);
        self.ui.focused_pane = 0;
        self.painter.invalidate_cache();
        self.refresh_active_note_meta();
        self.update_find_matches();
        self.sync_window_title();
        self.request_redraw();
        true
    }

    fn close_tabs_right(&mut self, pivot: usize) -> bool {
        while pivot + 1 < self.tabs.len() {
            if !self.close_tab_checked(pivot + 1) {
                return false;
            }
        }
        true
    }

    fn close_tabs_left(&mut self, pivot: usize) {
        for i in (0..pivot).rev() {
            if i < self.tabs.len() && !self.close_tab_checked(i) {
                break;
            }
        }
    }

    fn close_other_tabs(&mut self, keep_idx: usize) {
        if keep_idx >= self.tabs.len() { return; }
        if !self.close_tabs_right(keep_idx) { return; }
        if keep_idx < self.tabs.len() {
            self.close_tabs_left(keep_idx);
        }
    }

    fn palette_or_outline_count(&self) -> usize {
        let q = self.ui.overlay_input.trim();
        if self.ui.overlay == OverlayKind::TabSwitcher {
            return self.tabs.iter().filter(|t| fuzzy_match_utf16(q, t.display_title()).is_some()).count();
        }
        let outline_mode = self.ui.overlay == OverlayKind::Outline || q.starts_with('#');
        if outline_mode {
            let hq = q.strip_prefix('#').unwrap_or(q).trim();
            return extract_outline_headings(&self.active_tab().engine, 250)
                .into_iter()
                .filter(|h| fuzzy_match_utf16(hq, &h.text).is_some())
                .count();
        }
        filter_palette(&self.ui.overlay_input).len()
    }

    fn activate_palette_or_outline_row(&mut self, filtered_idx: usize) {
        let q = self.ui.overlay_input.trim().to_owned();
        if self.ui.overlay == OverlayKind::TabSwitcher {
            self.activate_filtered_tab(filtered_idx);
            return;
        }
        let outline_mode = self.ui.overlay == OverlayKind::Outline || q.starts_with('#');
        if outline_mode {
            let hq = q.strip_prefix('#').unwrap_or(&q).trim();
            let filtered: Vec<_> = extract_outline_headings(&self.active_tab().engine, 250)
                .into_iter()
                .filter(|h| fuzzy_match_utf16(hq, &h.text).is_some())
                .collect();
            if let Some(h) = filtered.get(filtered_idx) {
                let target_line1 = h.line + 1;
                self.ui.overlay = OverlayKind::None;
                self.goto_line(target_line1, 1);
            }
            return;
        }
        if let Some(item) = filter_palette(&self.ui.overlay_input).get(filtered_idx) {
            let cmd = item.id;
            self.ui.overlay = OverlayKind::None;
            self.run_command(cmd);
        }
    }

    fn activate_filtered_tab(&mut self, filtered_idx: usize) {
        let q = self.ui.overlay_input.trim();
        let mut scored: Vec<(i32, usize)> = self.tabs.iter().enumerate()
            .filter_map(|(i, t)| fuzzy_match_utf16(q, t.display_title()).map(|(sc, _)| (sc, i)))
            .collect();
        if !q.is_empty() {
            scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        }
        if let Some(&(_, target)) = scored.get(filtered_idx) {
            self.ui.active_tab = target;
            self.ui.overlay = OverlayKind::None;
            self.ensure_tab_visible_in_strip(target);
            self.painter.invalidate_cache();
            self.refresh_active_note_meta();
            self.sync_window_title();
            self.request_redraw();
        }
    }

    fn open_path(&mut self, path: &Path, focus: bool, goto_line: Option<usize>) {
        if path.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("pdf")).unwrap_or(false) {
            self.import_pdf_file(path);
            return;
        }
        let clean_p = strip_verbatim(std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()));
        if focus {
            self.ui.vault.gallery_mode = false;
        }
        if let Some(existing) = self.tabs.iter().position(|t| t.path.as_deref().is_some_and(|p| paths_eq_ci(p, &clean_p))) {
            if focus { self.ui.active_tab = existing; }
            self.ensure_tab_visible_in_strip(self.ui.active_tab);
            if let Some(ln) = goto_line { self.goto_line(ln, 1); }
            self.refresh_active_note_meta();
            self.sync_window_title();
            self.request_redraw();
            return;
        }
        let is_md = path_starts_with_ci(&clean_p, &self.vault.vault_root)
            || matches!(
                clean_p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
                Some("md") | Some("markdown") | Some("mdx")
            );
        match load_file(&clean_p) {
            Ok(loaded) => {
                let le = loaded.engine.detect_line_ending();
                let doc_id = AppPaths::doc_id_for_path(&clean_p);
                let head_b = loaded.engine.len_bytes().min(4096);
                let is_locked = slate_core::is_encrypted_note_doc(&loaded.engine.slice_to_string(0, head_b));
                let history = HistoryTree::new(loaded.engine.clone(), 0);
                let mut tab = TabDoc {
                    doc_id,
                    path: Some(clean_p),
                    title: "Untitled".to_owned(),
                    engine: loaded.engine,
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
                    line_ending: le,
                    has_bom: loaded.has_bom,
                    read_only: is_locked,
                    ephemeral: false,
                    used_mmap: loaded.used_mmap,
                    disk_stamp: loaded.stamp,
                    disk_conflict: false,
                    revision: 1,
                    is_markdown: is_md,
                    view_source: false,
                    pdf: None,
                    log_dirty_pending: false,
                    recovery_needs_rewrite: true,
                };
                tab.refresh_title();

                // Replace current unmodified vault note/untitled tab in serene 3-pane mode when opening from sidebar!
                if self.tabs.len() == 1 && !self.tabs[0].ephemeral && !self.tabs[0].is_dirty() && (self.ui.vault.open || self.tabs[0].path.is_none()) {
                    let old_id = self.tabs[0].doc_id.clone();
                    SafetyLog::clear(&self.paths.recovery_path_for_id(&old_id));
                    self.tabs[0] = tab;
                    self.ui.active_tab = 0;
                } else {
                    self.tabs.push(tab);
                    if focus { self.ui.active_tab = self.tabs.len() - 1; }
                }
                self.ui.selected_media_line = None;
                self.ensure_tab_visible_in_strip(self.ui.active_tab);
                if let Some(ln) = goto_line { self.goto_line(ln, 1); }
                self.painter.invalidate_cache();
                self.kick_lazy_indexer_if_needed();
                self.update_find_matches();
                self.refresh_active_note_meta();
                self.sync_window_title();
                self.request_redraw();
            }
            Err(e) => self.show_toast(format!("Could not open: {e}")),
        }
    }

    fn reload_tab_from_disk(&mut self, path: &Path) {
        let target_idx = self
            .tabs
            .iter()
            .position(|t| t.path.as_deref() == Some(path))
            .unwrap_or_else(|| self.editing_tab_idx());
        if target_idx >= self.tabs.len() {
            return;
        }
        if self.tabs[target_idx].pdf.is_some() {
            if let Ok(reloaded) = crate::pdf_viewer::PdfTabState::open(path) {
                self.tabs[target_idx].pdf = Some(reloaded);
                self.painter.invalidate_cache();
                self.sync_window_title();
                self.request_redraw();
            }
            return;
        }
        if let Ok(loaded) = load_file(path) {
            let le = loaded.engine.detect_line_ending();
            let head_b = loaded.engine.len_bytes().min(4096);
            let is_locked = slate_core::is_encrypted_note_doc(&loaded.engine.slice_to_string(0, head_b));
            let doc_id = {
                let tab = &mut self.tabs[target_idx];
                let prev_cursor = tab.cursor.min(loaded.engine.len_bytes());
                tab.engine = loaded.engine;
                tab.history.reset(tab.engine.clone(), prev_cursor, "Reload");
                tab.display = DisplayMap::new();
                tab.cursor = prev_cursor;
                tab.anchor = prev_cursor;
                tab.extra_carets.clear();
                tab.line_ending = le;
                tab.has_bom = loaded.has_bom;
                tab.read_only = is_locked;
                tab.used_mmap = loaded.used_mmap;
                tab.disk_stamp = loaded.stamp;
                tab.disk_conflict = false;
                tab.revision += 1;
                tab.doc_id.clone()
            };
            SafetyLog::clear(&self.paths.recovery_path_for_id(&doc_id));
            self.painter.invalidate_cache();
            self.refresh_active_note_meta();
            self.sync_window_title();
            self.request_redraw();
        }
    }

    fn save_pdf_tab(&mut self, idx: usize) -> bool {
        if idx >= self.tabs.len() { return false; }
        if let Some(ref mut pdf) = self.tabs[idx].pdf {
            pdf.commit_active_text_box();
        }
        let data = self.tabs[idx].pdf.as_ref().map(|p| {
            (p.path.clone(), p.page_sizes.clone(), p.annots.clone(), p.page_rotations.clone())
        });
        let Some((src, sizes, annots, rots)) = data else { return false; };
        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("annotated");
        let Some(dst) = self.dialog_save_pdf_path(stem) else { return false; };
        match crate::pdf_viewer::save_annotated_pdf_incremental(&src, &dst, &sizes, &annots, &rots) {
            Ok(n) => {
                if paths_eq_ci(&src, &dst) {
                    let old_sidecar = self.tabs[idx].pdf.as_ref().map(|p| p.annot_store_path());
                    let old_hash = self.tabs[idx].pdf.as_ref().map(|p| p.doc_hash.clone());
                    if let Some(sc) = old_sidecar {
                        let _ = std::fs::remove_file(sc);
                    }
                    if let Some(h) = old_hash {
                        self.painter.invalidate_pdf_cache(&h);
                    }
                    if let Ok(reloaded) = crate::pdf_viewer::PdfTabState::open(&dst) {
                        let old_scroll = self.tabs[idx].scroll_px;
                        self.tabs[idx].pdf = Some(reloaded);
                        self.tabs[idx].scroll_px = old_scroll;
                        self.tabs[idx].target_scroll_px = old_scroll;
                        self.tabs[idx].disk_stamp = file_stamp(&dst);
                    } else if let Some(ref mut pdf) = self.tabs[idx].pdf {
                        pdf.annots.clear();
                        pdf.page_rotations.clear();
                        pdf.dirty_annots = false;
                    }
                } else if let Some(ref mut pdf) = self.tabs[idx].pdf {
                    pdf.dirty_annots = false;
                }
                self.painter.invalidate_cache();
                self.sync_window_title();
                self.show_toast(format!("Saved PDF with {n} native edits"));
                true
            }
            Err(e) => {
                self.show_toast(e);
                false
            }
        }
    }

    fn save_active(&mut self) -> bool {
        let idx = self.editing_tab_idx();
        if self.tabs[idx].pdf.is_some() {
            return self.save_pdf_tab(idx);
        }
        if self.tabs[idx].read_only {
            self.show_toast("Tab is read-only");
            return false;
        }
        let path_opt = self.tabs[idx].path.clone();
        match path_opt {
            Some(p) => self.save_tab_to_path(idx, &p),
            None => self.dialog_save_as(),
        }
    }

    fn save_tab_to_path(&mut self, idx: usize, path: &Path) -> bool {
        if idx >= self.tabs.len() { return false; }
        if self.tabs[idx].pdf.is_some() || self.tabs[idx].read_only {
            return false;
        }
        self.tabs[idx].engine.finish_indexing();
        let has_bom = self.tabs[idx].has_bom;
        match save_atomic(path, &self.tabs[idx].engine, has_bom) {
            Ok(()) => {
                SafetyLog::clear(&self.paths.recovery_path_for_id(&self.tabs[idx].doc_id));
                let tab = &mut self.tabs[idx];
                tab.ephemeral = false;
                tab.path = Some(strip_verbatim(path.to_path_buf()));
                tab.doc_id = AppPaths::doc_id_for_path(path);
                tab.refresh_title();
                tab.history.mark_saved();
                tab.disk_stamp = file_stamp(path);
                tab.disk_conflict = false;
                tab.log_dirty_pending = false;
                tab.recovery_needs_rewrite = true;
                let saved_abs = tab.path.clone();
                self.sync_window_title();
                if let Some(ref sp) = saved_abs {
                    if path_starts_with_ci(sp, &self.vault.vault_root) {
                        let _ = self.vault.reindex_file(sp);
                        if self.ui.vault.open { let _ = self.refresh_vault(false); }
                    }
                }
                self.refresh_active_note_meta();
                self.show_toast("Saved");
                true
            }
            Err(e) => { self.show_toast(format!("Save failed: {e}")); false }
        }
    }

    fn dialog_open(&mut self) {
        let mut buf = vec![0u16; 4096];
        let filter: Vec<u16> = "Notes, PDF & Text\0*.md;*.markdown;*.txt;*.pdf;*.log;*.json;*.rs\0All Files\0*.*\0\0".encode_utf16().collect();
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(0);
            let p = String::from_utf16_lossy(&buf[..end]);
            let path = Path::new(&p);
            if path.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("pdf")).unwrap_or(false) {
                self.import_pdf_file(path);
            } else {
                self.open_path(path, true, None);
            }
        }
    }

    fn dialog_pick_image(&mut self) {
        let mut buf = vec![0u16; 4096];
        let filter: Vec<u16> = "Images\0*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.gif\0All Files\0*.*\0\0".encode_utf16().collect();
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(0);
            let p = String::from_utf16_lossy(&buf[..end]);
            let src = Path::new(&p);
            if let Ok((_dst, rel)) = import_image_dedup(&self.vault.vault_root, src) {
                let alt = src.file_stem().and_then(|s| s.to_str()).unwrap_or("Photo");
                self.insert_media_markdown(&format!("![{alt}]({rel})"));
                self.show_toast("Photo added");
            }
        }
    }

    fn dialog_import_pdf(&mut self) {
        let mut buf = vec![0u16; 4096];
        let filter: Vec<u16> = "PDF Documents\0*.pdf\0All Files\0*.*\0\0".encode_utf16().collect();
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(0);
            let p = String::from_utf16_lossy(&buf[..end]);
            self.import_pdf_file(Path::new(&p));
        }
    }

    fn import_pdf_file(&mut self, pdf_path: &Path) {
        let clean = strip_verbatim(std::fs::canonicalize(pdf_path).unwrap_or_else(|_| pdf_path.to_path_buf()));
        if let Some(existing) = self.tabs.iter().position(|t| t.pdf.as_ref().map(|p| p.path.as_path()) == Some(clean.as_path())) {
            self.ui.active_tab = existing;
            self.ui.vault.gallery_mode = false;
            self.ui.selected_media_line = None;
            self.ensure_tab_visible_in_strip(existing);
            self.painter.invalidate_cache();
            self.sync_window_title();
            self.request_redraw();
            return;
        }
        // True native PDF viewer — opens the PDF directly in memory with ZERO PNGs dumped to assets/!
        match crate::pdf_viewer::PdfTabState::open(pdf_path) {
            Ok(pdf_state) => {
                let pages = pdf_state.page_count;
                let title = pdf_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Document.pdf")
                    .to_owned();
                let mut tab = TabDoc::new_empty(AppPaths::doc_id_for_path(pdf_path), title);
                tab.path = Some(clean);
                tab.is_markdown = false;
                tab.read_only = true;
                tab.pdf = Some(pdf_state);
                self.tabs.push(tab);
                self.ui.active_tab = self.tabs.len() - 1;
                self.ui.vault.gallery_mode = false;
                self.ui.selected_media_line = None;
                self.ensure_tab_visible_in_strip(self.ui.active_tab);
                self.painter.invalidate_cache();
                self.sync_window_title();
                self.request_redraw();
                self.show_toast(format!("Opened PDF ({pages} pages • live vector view)"));
            }
            Err(e) => self.show_toast(format!("Could not open PDF: {e}")),
        }
    }

    fn apply_scrollbar_drag_y(&mut self, y: f32) {
        let m = self.painter.last_metrics;
        if self.active_tab().pdf.is_some() {
            let pdf_pane = m.pdf_pane(self.ui.width);
            let view_top = m.editor_top + crate::pdf_painter::PDF_TOOLBAR_H;
            let view_h = (m.editor_h - crate::pdf_painter::PDF_TOOLBAR_H).max(1.0);
            let track = (view_h - 8.0 - m.scroll_thumb_h).max(1.0);
            let frac = ((y - view_top - 4.0 - self.dragging_scroll_offset) / track).clamp(0.0, 1.0);
            let max_px = self.active_tab().pdf.as_ref().map(|pdf| {
                let (_, total_pdf_h) = crate::pdf_painter::pdf_page_placements(pdf, &pdf_pane);
                (total_pdf_h - view_h).max(0.0) as f64
            }).unwrap_or(0.0);
            {
                let tab = self.active_tab_mut();
                tab.scroll_px = frac as f64 * max_px;
                tab.target_scroll_px = tab.scroll_px;
            }
            self.sync_pdf_current_page();
        } else if self.is_rich_active() {
            let track = (m.primary.h - 8.0 - m.scroll_thumb_h).max(1.0);
            let frac = ((y - m.primary.y - 4.0 - self.dragging_scroll_offset) / track).clamp(0.0, 1.0);
            let total_h = self.painter.rich_doc.as_ref().map(|d| d.total_h).unwrap_or(m.primary.h);
            let max_px = (total_h - m.primary.h).max(0.0) as f64;
            let tab = self.active_tab_mut();
            tab.scroll_px = frac as f64 * max_px;
            tab.target_scroll_px = tab.scroll_px;
        } else {
            let track = (m.primary.h - 8.0 - m.scroll_thumb_h).max(1.0);
            let frac = ((y - m.primary.y - 4.0 - self.dragging_scroll_offset) / track).clamp(0.0, 1.0);
            let tab = self.active_tab_mut();
            let max_v = tab.display.total_visual_rows(&tab.engine).saturating_sub(1) as f64;
            tab.scroll_line = frac as f64 * max_v;
            tab.target_scroll_line = tab.scroll_line;
        }
        self.request_redraw();
    }

    fn sync_pdf_current_page(&mut self) {
        let m = self.painter.last_metrics;
        let pdf_pane = m.pdf_pane(self.ui.width);
        let idx = self.editing_tab_idx();
        let scroll = self.tabs[idx].target_scroll_px as f32;
        if let Some(ref mut pdf) = self.tabs[idx].pdf {
            let (pls, _) = crate::pdf_painter::pdf_page_placements(pdf, &pdf_pane);
            let mid = scroll + (pdf_pane.h - crate::pdf_painter::PDF_TOOLBAR_H).max(1.0) * 0.35;
            for pl in pls {
                if pl.y_doc <= mid && pl.y_doc + pl.h >= mid {
                    pdf.current_page = pl.page_idx;
                    break;
                }
            }
        }
    }

    fn update_sketch_drag(&mut self, x: f32, y: f32) {
        let (mx, my, mw, mh, _, _, _, _) =
            ScreenPainter::sketch_modal_bounds(self.ui.width, self.ui.height);
        let has_sel = !self.ui.vault.ink.selected_strokes.is_empty();
        let dock = ScreenPainter::sketch_dock_geometry(
            mx,
            mw,
            my,
            mh,
            self.ui.vault.ink.recent_colors.len(),
            has_sel,
        );
        match self.ink_drag_mode {
            1 => {
                let tx = dock.size_slider[0] + 7.0;
                let tw = (dock.size_slider[2] - 14.0).max(1.0);
                let r = ((x - tx) / tw).clamp(0.0, 1.0);
                self.ui.vault.ink.size_px = 1.0 + r * 27.0;
            }
            2 => {
                let ox = dock.opacity_slider[0] + 5.0;
                let ow = (dock.opacity_slider[2] - 10.0).max(1.0);
                let r = ((x - ox) / ow).clamp(0.0, 1.0);
                self.ui.vault.ink.alpha_mul = (0.15 + r * 0.85).clamp(0.15, 1.0);
            }
            3 => {
                let (_, sv, _) = ScreenPainter::sketch_color_studio_rects(mx, my, mh);
                let fx = ((x - sv[0]) / sv[2].max(1.0)).clamp(0.0, 1.0);
                let fy = ((y - sv[1]) / sv[3].max(1.0)).clamp(0.0, 1.0);
                let h = self.ui.vault.ink.hsv_h;
                self.ui.vault.ink.set_hsv(h, fx, 1.0 - fy);
                if self.ui.vault.ink.tool == InkTool::Eraser {
                    self.ui.vault.ink.tool = InkTool::Pen;
                }
            }
            4 => {
                let (_, _, hue) = ScreenPainter::sketch_color_studio_rects(mx, my, mh);
                let fy = ((y - hue[1]) / hue[3].max(1.0)).clamp(0.0, 1.0);
                let s = self.ui.vault.ink.hsv_s;
                let v = self.ui.vault.ink.hsv_v;
                self.ui.vault.ink.set_hsv(fy * 359.9, s, v);
                if self.ui.vault.ink.tool == InkTool::Eraser {
                    self.ui.vault.ink.tool = InkTool::Pen;
                }
            }
            5 => {
                let sr = dock.spec_rect;
                let fx = ((x - sr[0]) / sr[2].max(1.0)).clamp(0.0, 1.0);
                let fy = ((y - sr[1]) / sr[3].max(1.0)).clamp(0.0, 1.0);
                self.ui.vault.ink.set_color_rgb(crate::ink_store::spectrum_bar_pick(fx, fy));
                if self.ui.vault.ink.tool == InkTool::Eraser {
                    self.ui.vault.ink.tool = InkTool::Pen;
                }
            }
            _ => {}
        }
        self.request_redraw();
    }

    fn update_pdf_drag(&mut self, x: f32, y: f32) {
        let m = self.painter.last_metrics;
        match self.pdf_drag_mode {
            1 => {
                let pdf_pane = m.pdf_pane(self.ui.width);
                if let Some(sr) = self
                    .active_tab()
                    .pdf
                    .as_ref()
                    .and_then(|p| crate::pdf_painter::pdf_size_slider_rect(p, &pdf_pane))
                {
                    let r = ((x - sr[0]) / sr[2].max(1.0)).clamp(0.0, 1.0);
                    if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                        pdf.size_pt = 1.0 + r * 17.0;
                    }
                }
            }
            2 => {
                let (_, sv, _, _) = ScreenPainter::pdf_picker_plane_rects(&m, self.ui.width);
                let fx = ((x - sv[0]) / sv[2].max(1.0)).clamp(0.0, 1.0);
                let fy = ((y - sv[1]) / sv[3].max(1.0)).clamp(0.0, 1.0);
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    let h = pdf.hsv_h;
                    pdf.set_hsv(h, fx, 1.0 - fy);
                    if pdf.tool == crate::pdf_viewer::PdfTool::Hand || pdf.tool == crate::pdf_viewer::PdfTool::Eraser {
                        pdf.tool = crate::pdf_viewer::PdfTool::Pen;
                    }
                }
            }
            3 => {
                let (_, _, hue, _) = ScreenPainter::pdf_picker_plane_rects(&m, self.ui.width);
                let fy = ((y - hue[1]) / hue[3].max(1.0)).clamp(0.0, 1.0);
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    let s = pdf.hsv_s;
                    let v = pdf.hsv_v;
                    pdf.set_hsv(fy * 359.9, s, v);
                    if pdf.tool == crate::pdf_viewer::PdfTool::Hand || pdf.tool == crate::pdf_viewer::PdfTool::Eraser {
                        pdf.tool = crate::pdf_viewer::PdfTool::Pen;
                    }
                }
            }
            4 => {
                let (_, _, _, op) = ScreenPainter::pdf_picker_plane_rects(&m, self.ui.width);
                let fy = ((y - op[1]) / op[3].max(1.0)).clamp(0.0, 1.0);
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    pdf.opacity = (1.0 - fy * 0.85).clamp(0.15, 1.0);
                }
            }
            _ => {}
        }
        self.request_redraw();
    }

    fn handle_pdf_action(&mut self, hit: HitRegion, click_x: f32, click_y: f32) {
        match hit {
            HitRegion::PdfCustomColor => {
                self.ui.popover = if self.ui.popover == PopoverKind::PdfColorPicker {
                    PopoverKind::None
                } else {
                    PopoverKind::PdfColorPicker
                };
                self.request_redraw();
            }
            HitRegion::PdfPickerSwatch(ci) => {
                if let Some(&rgb) = INK_PALETTE.get(ci) {
                    if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                        pdf.set_color_rgb(rgb);
                        if pdf.tool == crate::pdf_viewer::PdfTool::Hand || pdf.tool == crate::pdf_viewer::PdfTool::Eraser {
                            pdf.tool = crate::pdf_viewer::PdfTool::Pen;
                        }
                    }
                    self.ui.popover = PopoverKind::None;
                    self.request_redraw();
                }
            }
            HitRegion::PdfRecentColor(ri) => {
                let col = self
                    .active_tab()
                    .pdf
                    .as_ref()
                    .and_then(|p| p.recent_colors.get(ri).copied());
                if let Some(rgb) = col {
                    if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                        pdf.set_color_rgb(rgb);
                        if pdf.tool == crate::pdf_viewer::PdfTool::Hand || pdf.tool == crate::pdf_viewer::PdfTool::Eraser {
                            pdf.tool = crate::pdf_viewer::PdfTool::Pen;
                        }
                    }
                    self.ui.popover = PopoverKind::None;
                    self.request_redraw();
                }
            }
            HitRegion::PdfSvSquare => {
                self.pdf_drag_mode = 2;
                unsafe { SetCapture(self.hwnd); }
                self.update_pdf_drag(click_x, click_y);
            }
            HitRegion::PdfHueBar => {
                self.pdf_drag_mode = 3;
                unsafe { SetCapture(self.hwnd); }
                self.update_pdf_drag(click_x, click_y);
            }
            HitRegion::PdfOpacityBar => {
                self.pdf_drag_mode = 4;
                unsafe { SetCapture(self.hwnd); }
                self.update_pdf_drag(click_x, click_y);
            }
            HitRegion::PdfSizeSlider => {
                self.pdf_drag_mode = 1;
                unsafe { SetCapture(self.hwnd); }
                self.update_pdf_drag(click_x, click_y);
            }
            HitRegion::PdfTool(id) => {
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    pdf.commit_active_text_box();
                    pdf.tool = match id {
                        1 => crate::pdf_viewer::PdfTool::Pen,
                        2 => crate::pdf_viewer::PdfTool::Highlight,
                        3 => crate::pdf_viewer::PdfTool::Rect,
                        4 => crate::pdf_viewer::PdfTool::Text,
                        5 => crate::pdf_viewer::PdfTool::Eraser,
                        _ => crate::pdf_viewer::PdfTool::Hand,
                    };
                }
                self.request_redraw();
            }
            HitRegion::PdfColor(ci) => {
                if let Some(&rgb) = crate::pdf_viewer::PDF_INK_PALETTE.get(ci) {
                    if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                        pdf.set_color_rgb(rgb);
                        if pdf.tool == crate::pdf_viewer::PdfTool::Hand
                            || pdf.tool == crate::pdf_viewer::PdfTool::Eraser
                        {
                            pdf.tool = crate::pdf_viewer::PdfTool::Pen;
                        }
                    }
                    self.request_redraw();
                }
            }
            HitRegion::PdfShapeToggle => {
                let mut on = true;
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    pdf.auto_shape = !pdf.auto_shape;
                    on = pdf.auto_shape;
                }
                self.show_toast(if on { "Auto-shape snap ON" } else { "Auto-shape snap OFF" });
            }
            HitRegion::PdfUndo => {
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    let p = pdf.current_page;
                    pdf.undo_page(p);
                }
                self.request_redraw();
            }
            HitRegion::PdfRedo => {
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    let p = pdf.current_page;
                    pdf.redo_page(p);
                }
                self.request_redraw();
            }
            HitRegion::PdfClearPage => {
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    let p = pdf.current_page;
                    pdf.clear_page(p);
                }
                self.show_toast("Cleared page ink");
            }
            HitRegion::PdfZoomIn => {
                let idx = self.editing_tab_idx();
                if let Some(ref mut pdf) = self.tabs[idx].pdf {
                    let old_z = pdf.zoom.max(0.1);
                    pdf.zoom = (pdf.zoom + 0.15).clamp(0.45, 3.0);
                    let zr = (pdf.zoom / old_z) as f64;
                    self.tabs[idx].scroll_px *= zr;
                    self.tabs[idx].target_scroll_px *= zr;
                }
                self.request_redraw();
            }
            HitRegion::PdfZoomOut => {
                let idx = self.editing_tab_idx();
                if let Some(ref mut pdf) = self.tabs[idx].pdf {
                    let old_z = pdf.zoom.max(0.1);
                    pdf.zoom = (pdf.zoom - 0.15).clamp(0.45, 3.0);
                    let zr = (pdf.zoom / old_z) as f64;
                    self.tabs[idx].scroll_px *= zr;
                    self.tabs[idx].target_scroll_px *= zr;
                }
                self.request_redraw();
            }
            HitRegion::PdfPrevPage | HitRegion::PdfNextPage => {
                let is_next = matches!(hit, HitRegion::PdfNextPage);
                let target_pg = self.active_tab_mut().pdf.as_mut().map(|pdf| {
                    pdf.commit_active_text_box();
                    let next_p = if is_next {
                        (pdf.current_page + 1).min(pdf.page_count.saturating_sub(1))
                    } else {
                        pdf.current_page.saturating_sub(1)
                    };
                    pdf.current_page = next_p;
                    next_p
                });
                if let Some(pg) = target_pg {
                    self.scroll_to_pdf_page(pg);
                }
                self.request_redraw();
            }
            HitRegion::PdfRotatePage => {
                let mut rot_info = None;
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    pdf.commit_active_text_box();
                    pdf.rotate_current_page();
                    let pg = pdf.current_page;
                    let deg = pdf.page_rotation(pg);
                    rot_info = Some((pg, deg));
                }
                if let Some((pg, deg)) = rot_info {
                    self.scroll_to_pdf_page(pg);
                    self.show_toast(format!("Rotated page {} to {deg}°", pg + 1));
                }
            }
            HitRegion::PdfThumbToggle => {
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    pdf.show_thumbs = !pdf.show_thumbs;
                }
                self.request_redraw();
            }
            HitRegion::PdfThumbPage(pg) => {
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    pdf.commit_active_text_box();
                    pdf.current_page = pg.min(pdf.page_count.saturating_sub(1));
                    pdf.thumb_scroll_y = -1.0;
                }
                self.scroll_to_pdf_page(pg);
                self.request_redraw();
            }
            HitRegion::PdfSearchToggle => {
                let mut open_now = false;
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    pdf.commit_active_text_box();
                    pdf.search_open = !pdf.search_open;
                    open_now = pdf.search_open;
                    if !open_now {
                        pdf.search_hits.clear();
                        pdf.active_search_hit = None;
                    } else if !pdf.search_query.is_empty() && pdf.search_hits.is_empty() {
                        pdf.run_search();
                    }
                }
                if open_now {
                    self.scroll_to_pdf_current_page();
                    self.ensure_caret_visible();
                }
                self.request_redraw();
            }
            HitRegion::PdfSearchInput => {
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    pdf.commit_active_text_box();
                    pdf.search_open = true;
                }
                self.ensure_caret_visible();
                self.request_redraw();
            }
            HitRegion::PdfSearchPrev | HitRegion::PdfSearchNext => {
                let delta = if matches!(hit, HitRegion::PdfSearchNext) { 1 } else { -1 };
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    pdf.step_search(delta);
                }
                self.scroll_to_pdf_current_page();
                self.request_redraw();
            }
            HitRegion::PdfSearchClose => {
                if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                    pdf.search_open = false;
                    pdf.search_hits.clear();
                    pdf.active_search_hit = None;
                }
                self.request_redraw();
            }
            HitRegion::PdfOcrPage => {
                let info = self.active_tab().pdf.as_ref().map(|p| (p.path.clone(), p.current_page));
                if let Some((path, pg)) = info {
                    match crate::pdf_viewer::ocr_pdf_page_in_memory(&path, pg) {
                        Ok(txt) if !txt.trim().is_empty() => {
                            let _ = set_clipboard_text(self.hwnd, &txt);
                            let wc = txt.split_whitespace().count();
                            self.show_toast(format!("Page {} OCR copied ({wc} words)", pg + 1));
                        }
                        Ok(_) => self.show_toast("No text found on this page"),
                        Err(e) => self.show_toast(format!("OCR failed: {e}")),
                    }
                }
            }
            HitRegion::PdfSaveAnnotated => {
                let idx = self.editing_tab_idx();
                let _ = self.save_pdf_tab(idx);
            }
            _ => {}
        }
    }

    fn scroll_to_pdf_page(&mut self, page_idx: u32) {
        let m = self.painter.last_metrics;
        let pdf_pane = m.pdf_pane(self.ui.width);
        let target_scroll = self.active_tab().pdf.as_ref().and_then(|pdf| {
            let (pls, _) = crate::pdf_painter::pdf_page_placements(pdf, &pdf_pane);
            pls.into_iter()
                .find(|p| p.page_idx == page_idx)
                .map(|pl| (pl.y_doc - 12.0).max(0.0) as f64)
        });
        if let Some(sc) = target_scroll {
            let tab = self.active_tab_mut();
            tab.scroll_px = sc;
            tab.target_scroll_px = sc;
        }
    }

    fn scroll_to_pdf_current_page(&mut self) {
        if let Some(pg) = self.active_tab().pdf.as_ref().map(|p| p.current_page) {
            self.scroll_to_pdf_page(pg);
        }
    }

    fn dialog_save_as(&mut self) -> bool {
        let idx = self.editing_tab_idx();
        let mut buf = vec![0u16; 4096];
        let init_name = self.tabs[idx].title.clone();
        for (i, u) in init_name.encode_utf16().enumerate().take(buf.len() - 1) { buf[i] = u; }
        let filter: Vec<u16> = "Markdown Note\0*.md\0Plain Text\0*.txt\0All Files\0*.*\0\0".encode_utf16().collect();
        let def_ext = w!("md");
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrDefExt: def_ext,
            Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if unsafe { GetSaveFileNameW(&mut ofn) }.as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(0);
            let p = String::from_utf16_lossy(&buf[..end]);
            return self.save_tab_to_path(idx, Path::new(&p));
        }
        false
    }

    fn dialog_save_export_path(
        &self,
        default_stem: &str,
        ext: &str,
        filter_zero_sep: &str,
        prefer_pictures: bool,
    ) -> Option<PathBuf> {
        let mut buf = vec![0u16; 4096];
        let init = format!("{default_stem}.{ext}");
        for (i, u) in init.encode_utf16().enumerate().take(buf.len() - 1) { buf[i] = u; }
        let sub = if prefer_pictures { "Pictures" } else { "Documents" };
        let dir = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .map(|h| h.join(sub))
            .filter(|p| p.exists());
        let init_dir_w = dir.as_ref().map(|p| to_wide_str(&p.to_string_lossy()));
        let filter: Vec<u16> = filter_zero_sep.encode_utf16().collect();
        let def_ext = to_wide_str(ext);
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrInitialDir: init_dir_w.as_ref().map(|w| PCWSTR(w.as_ptr())).unwrap_or(PCWSTR::null()),
            lpstrDefExt: PCWSTR(def_ext.as_ptr()),
            Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };
        if unsafe { GetSaveFileNameW(&mut ofn) }.as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(0);
            Some(PathBuf::from(String::from_utf16_lossy(&buf[..end])))
        } else {
            None
        }
    }

    fn dialog_save_png_path(&self, default_stem: &str) -> Option<PathBuf> {
        self.dialog_save_export_path(default_stem, "png", "PNG Image\0*.png\0\0", true)
    }

    fn dialog_save_pdf_path(&self, default_stem: &str) -> Option<PathBuf> {
        self.dialog_save_export_path(default_stem, "pdf", "PDF Document\0*.pdf\0\0", false)
    }

    fn check_active_disk_change(&mut self) {
        let (path_opt, prev_stamp, dirty, is_pdf) = {
            let t = self.active_tab();
            (t.path.clone(), t.disk_stamp, t.is_dirty(), t.pdf.is_some())
        };
        if is_pdf { return; }
        let Some(path) = path_opt else { return };
        let Some(now_stamp) = file_stamp(&path) else { return };
        if Some(now_stamp) != prev_stamp {
            if dirty {
                if !self.active_tab().disk_conflict {
                    self.active_tab_mut().disk_conflict = true;
                    self.request_redraw();
                }
            } else {
                self.reload_tab_from_disk(&path);
            }
        }
    }

    fn open_overlay(&mut self, kind: OverlayKind) {
        self.ui.popover = PopoverKind::None;
        self.ui.overlay = kind;
        self.ui.overlay_input.clear();
        self.ui.palette_selected = 0;
        if matches!(kind, OverlayKind::Find | OverlayKind::Replace) {
            self.ui.find.focus_replace = false;
            self.ui.find.find_origin = Some(self.active_tab().cursor);
            if let Some((s, e)) = self.active_tab().selection_range() {
                if e - s <= 128 {
                    let sel = self.active_tab().engine.slice_to_string(s, e);
                    if !sel.contains('\n') && !sel.contains('\r') { self.ui.find.query = sel; }
                }
            }
            self.update_find_matches();
        }
        self.request_redraw();
    }

    fn update_find_matches(&mut self) {
        if self.ui.find.query.is_empty() {
            self.ui.find.matches.clear();
            self.ui.find.active_match = None;
            self.ui.find.error = None;
            return;
        }
        let opts = SearchOptions { case_sensitive: self.ui.find.case_sensitive, regex: self.ui.find.regex, max_results: 20_000 };
        match find_all_with_word(&self.active_tab().engine, &self.ui.find.query, opts, self.ui.find.whole_word) {
            Ok(list) => {
                let origin = self.ui.find.find_origin.unwrap_or(self.active_tab().cursor);
                let active = if list.is_empty() { None } else { Some(list.iter().position(|m| m.start >= origin).unwrap_or(0)) };
                self.ui.find.matches = list;
                self.ui.find.active_match = active;
                self.ui.find.error = None;
            }
            Err(e) => { self.ui.find.matches.clear(); self.ui.find.active_match = None; self.ui.find.error = Some(e); }
        }
    }

    fn step_match(&mut self, forward: bool) {
        if self.ui.find.matches.is_empty() { self.update_find_matches(); }
        let len = self.ui.find.matches.len();
        if len == 0 { return; }
        let cur = self.ui.find.active_match.unwrap_or(0);
        let next = if forward { (cur + 1) % len } else { (cur + len - 1) % len };
        self.ui.find.active_match = Some(next);
        let m = self.ui.find.matches[next];
        self.ui.find.find_origin = Some(m.start);
        self.select_and_reveal(m.start, m.end);
        self.request_redraw();
    }

    fn replace_current_match(&mut self) {
        if self.active_tab().read_only { return; }
        let Some(idx) = self.ui.find.active_match else { return };
        let Some(m) = self.ui.find.matches.get(idx).copied() else { return };
        let raw_rep = self.ui.find.replace.clone();
        let preserve = self.ui.find.preserve_case;
        {
            let tab = self.active_tab_mut();
            let rep = if preserve {
                let matched = tab.engine.slice_to_string(m.start, m.end);
                preserve_case_replacement(&matched, &raw_rep)
            } else {
                raw_rep
            };
            let after = tab.engine.replace(m.start, m.end, &rep);
            tab.cursor = after;
            tab.anchor = after;
            tab.revision += 1;
            tab.history.record(tab.engine.clone(), after, after, "Replace", CoalesceKind::None);
        }
        self.arm_wal_timer();
        self.update_find_matches();
        self.request_redraw();
    }

    fn replace_all_matches(&mut self) {
        if self.active_tab().read_only || self.ui.find.query.is_empty() { return; }
        let q = self.ui.find.query.clone();
        let rep = self.ui.find.replace.clone();
        let whole_word = self.ui.find.whole_word;
        let preserve_case = self.ui.find.preserve_case;
        let opts = SearchOptions { case_sensitive: self.ui.find.case_sensitive, regex: self.ui.find.regex, max_results: usize::MAX };
        let res = {
            let tab = self.active_tab_mut();
            replace_all_with_options(&mut tab.engine, &q, &rep, opts, whole_word, preserve_case)
        };
        match res {
            Ok(n) if n > 0 => {
                let tab = self.active_tab_mut();
                tab.cursor = tab.cursor.min(tab.engine.len_bytes());
                tab.anchor = tab.cursor;
                tab.revision += 1;
                tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Replace all", CoalesceKind::None);
                self.arm_wal_timer();
                self.update_find_matches();
                self.show_toast(format!("Replaced {n}"));
            }
            Ok(_) => self.show_toast("0 matches"),
            Err(e) => self.show_toast(e),
        }
    }

    fn select_and_reveal(&mut self, start: usize, end: usize) {
        let tab = self.active_tab_mut();
        tab.extra_carets.clear();
        tab.anchor = start.min(tab.engine.len_bytes());
        tab.cursor = end.min(tab.engine.len_bytes());
        self.ensure_caret_visible();
    }

    fn goto_line(&mut self, line1: usize, col1: usize) {
        let tab = self.active_tab_mut();
        let line0 = line1.saturating_sub(1).min(tab.engine.line_count().saturating_sub(1));
        let ls = tab.engine.line_start_byte(line0);
        let lt = tab.engine.line_text(line0);
        let mut byte_col = 0usize;
        for (i, ch) in lt.chars().enumerate() {
            if i + 1 >= col1 { break; }
            byte_col += ch.len_utf8();
        }
        let pos = ls + byte_col;
        tab.extra_carets.clear();
        tab.cursor = pos;
        tab.anchor = pos;
        tab.preferred_x = None;
        self.ensure_caret_visible();
        self.reset_caret_blink();
        self.request_redraw();
    }

    fn toggle_wrap(&mut self) {
        self.ui.word_wrap = !self.ui.word_wrap;
        self.settings.word_wrap = self.ui.word_wrap;
        self.painter.invalidate_cache();
        self.request_redraw();
    }

    fn toggle_line_ending(&mut self) {
        let tab = self.active_tab_mut();
        if tab.read_only { return; }
        let next_le = match tab.line_ending {
            LineEnding::Lf => LineEnding::CrLf,
            LineEnding::CrLf | LineEnding::Cr => LineEnding::Lf,
        };
        tab.line_ending = next_le;
        let len = tab.engine.len_bytes();
        if len > 0 && len <= 4 * 1024 * 1024 {
            let raw = tab.engine.slice_to_string(0, len);
            let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
            let converted = if next_le == LineEnding::CrLf {
                normalized.replace('\n', "\r\n")
            } else {
                normalized
            };
            if converted != raw {
                tab.engine.replace(0, len, &converted);
                tab.cursor = tab.engine.snap_byte(tab.cursor.min(tab.engine.len_bytes()));
                tab.anchor = tab.engine.snap_byte(tab.anchor.min(tab.engine.len_bytes()));
                tab.revision += 1;
                tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Line Endings", CoalesceKind::None);
                self.arm_wal_timer();
                self.sync_window_title();
            }
        }
        let label = self.active_tab().line_ending.label();
        self.show_toast(label);
        self.request_redraw();
    }

    fn set_theme(&mut self, kind: ThemeKind) {
        self.theme_kind = kind;
        self.settings.theme = kind.name().to_owned();
        self.ui.has_mica = apply_dwm_style(self.hwnd, kind);
        self.painter.set_theme(kind);
        self.show_toast(kind.label());
    }

    fn set_font_size(&mut self, size: f32) {
        let clamped = size.clamp(10.0, 36.0);
        self.ui.font_size = clamped;
        self.settings.font_size = clamped;
        self.painter.set_font_size(clamped);
        self.request_redraw();
    }

    fn zoom_by(&mut self, delta: f32) { self.set_font_size(self.ui.font_size + delta); }

    fn run_command(&mut self, id: &str) {
        match id {
            "new_tab" => self.new_tab(false),
            "new_private" => self.new_tab(true),
            "toggle_link" => self.wrap_selection_as_link(),
            "align_left" => self.set_paragraph_alignment(TextAlign::Left),
            "align_center" => self.set_paragraph_alignment(TextAlign::Center),
            "align_right" => self.set_paragraph_alignment(TextAlign::Right),
            "align_justify" => self.set_paragraph_alignment(TextAlign::Justify),
            "undo" => self.undo(),
            "redo" => self.redo(),
            "toggle_underline" => self.toggle_inline_wrap_pair("<u>", "</u>"),
            "toggle_strike" => self.toggle_inline_wrap("~~"),
            "text_color" => {
                self.ui.popover = if self.ui.popover == PopoverKind::TextColorMenu {
                    PopoverKind::None
                } else {
                    PopoverKind::TextColorMenu
                };
                self.request_redraw();
            }
            "indent" => self.handle_tab(false),
            "outdent" => self.handle_tab(true),
            "clear_format" => self.clear_inline_formatting(),
            "smart_format" => self.run_smart_format(),
            "daily_note" => self.open_daily_note(),
            "rollover_tasks" => self.rollover_tasks_today(),
            "new_from_template" => {
                self.ui.vault.templates = self.vault.list_templates();
                self.ui.popover = PopoverKind::TemplateMenu;
                self.request_redraw();
            }
            "ocr_image" => {
                let target_line = self.ui.selected_media_line.or_else(|| {
                    let t = self.active_tab();
                    let (li, _) = t.engine.byte_to_line_col(t.cursor);
                    let lt = t.engine.line_text(li);
                    parse_media_embed(lt.trim()).map(|_| li)
                });
                let is_img = target_line.is_some_and(|li| {
                    let lt = self.active_tab().engine.line_text(li);
                    parse_media_embed(lt.trim()).is_some_and(|(_, tgt)| {
                        let low = tgt.to_ascii_lowercase();
                        !low.ends_with(".ink.json") && !low.ends_with(".wav") && !low.ends_with(".mp3")
                    })
                });
                if let (Some(li), true) = (target_line, is_img) {
                    self.apply_image_action(li, ImageAction::Ocr);
                } else {
                    self.show_toast("Select an image first to run OCR");
                }
            }
            "format_painter" => self.toggle_format_painter(),
            "paste_as_table" => {
                if let Some(txt) = get_clipboard_text(self.hwnd) {
                    if let Some(md_tbl) = slate_core::tsv_or_csv_to_markdown_table(&txt, true) {
                        let eol = self.active_tab().line_ending.as_str().to_owned();
                        let formatted = if eol == "\n" { md_tbl } else { md_tbl.replace('\n', &eol) };
                        self.insert_user_text(&formatted);
                        self.show_toast("Inserted spreadsheet table");
                    } else {
                        self.show_toast("Clipboard does not look like TSV/CSV rows");
                    }
                }
            }
            "copy_action_items" => {
                let t = self.active_tab();
                let raw = t.engine.slice_to_string(0, t.engine.len_bytes().min(512 * 1024));
                let items = slate_core::extract_meeting_action_items(&raw);
                if items.is_empty() {
                    self.show_toast("No open action items found in this note");
                } else {
                    let joined = items.join("\r\n");
                    if set_clipboard_text(self.hwnd, &joined) {
                        self.show_toast(format!("Copied {} action item(s)", items.len()));
                    }
                }
            }
            "backlinks" => self.open_backlinks_popover(),
            "history_timeline" => self.open_history_popover(),
            "print_note" => self.print_active_note(),
            "reading_mode" => {
                self.ui.reading_mode = !self.ui.reading_mode;
                self.ui.popover = PopoverKind::None;
                self.painter.invalidate_cache();
                self.request_redraw();
                self.show_toast(if self.ui.reading_mode { "Reading Mode (Esc/F11 to exit)" } else { "Exited Reading Mode" });
            }
            "line_spacing_cycle" => {
                let next = if self.ui.line_spacing < 0.92 {
                    1.0
                } else if self.ui.line_spacing < 1.12 {
                    1.22
                } else {
                    0.85
                };
                self.set_line_spacing(next);
            }
            "toggle_split" => self.toggle_split(),
            "reopen_closed" => self.reopen_closed_tab(0),
            "new_folder" => self.open_new_folder_modal(),
            "open" => self.dialog_open(),
            "save" => { self.save_active(); }
            "save_as" => { self.dialog_save_as(); }
            "close_tab" => self.close_tab(self.editing_tab_idx()),
            "switch_tab" => self.open_overlay(OverlayKind::TabSwitcher),
            "find" => {
                if self.active_tab().pdf.is_some() {
                    if let Some(ref mut pdf) = self.active_tab_mut().pdf {
                        pdf.commit_active_text_box();
                        pdf.search_open = true;
                    }
                    self.request_redraw();
                } else {
                    self.open_overlay(OverlayKind::Find);
                }
            }
            "replace" => self.open_overlay(OverlayKind::Replace),
            "outline" => self.open_overlay(OverlayKind::Outline),
            "comment" => self.toggle_comment(),
            "join_lines" => self.join_selected_lines(),
            "expand_sel" => self.expand_selection(),
            "toggle_fold" => self.toggle_fold_at_caret(),
            "unfold_all" => self.unfold_all_sections(),
            "sort_asc" => self.sort_selected_lines(false),
            "sort_desc" => self.sort_selected_lines(true),
            "dedup_lines" => self.dedup_selected_lines(),
            "trim_ws" => self.trim_trailing_ws(),
            "case_upper" => self.transform_selected_case(CaseTransform::Upper),
            "case_lower" => self.transform_selected_case(CaseTransform::Lower),
            "case_title" => self.transform_selected_case(CaseTransform::Title),
            "goto" => self.open_overlay(OverlayKind::GoToLine),
            "wrap" => self.toggle_wrap(),
            "line_nums" => {
                self.ui.line_numbers = !self.ui.line_numbers;
                self.settings.line_numbers = self.ui.line_numbers;
                self.request_redraw();
            }
            "clean_md" => self.toggle_source_mode(),
            "theme_paper" => self.set_theme(ThemeKind::Paper),
            "theme_sepia" => self.set_theme(ThemeKind::Sepia),
            "theme_mint" => self.set_theme(ThemeKind::MintTea),
            "theme_blush" => self.set_theme(ThemeKind::Blush),
            "theme_sandstone" => self.set_theme(ThemeKind::Sandstone),
            "theme_graphite" => self.set_theme(ThemeKind::Graphite),
            "theme_midnight" => self.set_theme(ThemeKind::Midnight),
            "theme_everforest" => self.set_theme(ThemeKind::Everforest),
            "theme_rosepine" => self.set_theme(ThemeKind::RosePine),
            "theme_oled" => self.set_theme(ThemeKind::Oled),
            "theme_cycle" => self.set_theme(self.theme_kind.next()),
            "reload" => if let Some(p) = self.active_tab().path.clone() { self.reload_tab_from_disk(&p); },
            "zoom_in" => self.zoom_by(1.0),
            "zoom_out" => self.zoom_by(-1.0),
            "zoom_reset" => self.set_font_size(16.0),
            "shortcuts" => self.open_overlay(OverlayKind::Shortcuts),
            "exit_app" => self.exit_entire_app(),
            "vault_toggle" => self.toggle_vault(),
            "vertical_tabs" => self.toggle_vertical_tabs(),
            "focus_mode" => {
                self.ui.focus_mode = !self.ui.focus_mode;
                self.show_toast(if self.ui.focus_mode { "Focus Mode ON" } else { "Focus Mode OFF" });
                self.request_redraw();
            }
            "vault_new" => self.create_new_vault_note(),
            "quick_capture" => self.open_quick_capture_from_hotkey(),
            "vault_tasks" => { self.ui.vault.open = true; self.ui.vault.view = VaultView::Tasks; let _ = self.refresh_vault(true); self.request_redraw(); }
            "insert_table" => self.insert_table_template(),
            "sticky_note" => {
                let eol = self.active_tab().line_ending.as_str().to_owned();
                self.insert_user_text(&format!("{eol}> [!STICKY] Note here…{eol}"));
                self.show_toast("Sticky note added");
            }
            "page_style" => {
                let next = match self.ui.page_style.as_str() {
                    "blank" => "ruled",
                    "ruled" => "wide",
                    "wide" => "grid",
                    "grid" => "dots",
                    "dots" => "cornell",
                    "cornell" => "todo",
                    "todo" => "music",
                    _ => "blank",
                };
                self.ui.page_style = next.to_owned();
                self.settings.page_style = next.to_owned();
                let label = match next {
                    "ruled" => "Page template: Ruled",
                    "wide" => "Page template: Wide Ruled",
                    "grid" => "Page template: Grid",
                    "dots" => "Page template: Dot Grid",
                    "cornell" => "Page template: Cornell Notes",
                    "todo" => "Page template: To-Do List",
                    "music" => "Page template: Music Staff",
                    _ => "Page template: Blank",
                };
                self.request_redraw();
                self.show_toast(label);
            }
            "tpl_meeting" => self.insert_meeting_template(),
            "tpl_brief" => self.insert_brief_template(),
            "export_pdf" => self.export_active_to_pdf(),
            "import_pdf" => self.dialog_import_pdf(),
            "insert_image" => self.dialog_pick_image(),
            "open_sketch" => {
                let paper = self.ui.vault.ink.paper;
                self.ui.vault.ink.load_fresh(Vec::new(), paper);
                self.ui.vault.editing_sketch_path = None;
                self.ui.overlay = OverlayKind::SketchModal;
                self.request_redraw();
            }
            "share_menu" => {
                self.ui.popover = if self.ui.popover == PopoverKind::ShareMenu { PopoverKind::None } else { PopoverKind::ShareMenu };
                self.request_redraw();
            }
            "lock_note" => self.open_lock_modal(),
            "voice_toggle" => self.toggle_voice_memo(),
            _ => {}
        }
    }

    fn update_ime_window(&mut self) {
        let himc = unsafe { ImmGetContext(self.hwnd) };
        if himc.0.is_null() { return; }
        let idx = self.editing_tab_idx();
        let m = self.painter.last_metrics;
        let pane_rect = if self.ui.split_mode == SplitMode::SideBySide && self.ui.focused_pane == 1 {
            m.secondary.unwrap_or(m.primary)
        } else {
            m.primary
        };
        let scale = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as f32 / 96.0;
        let (dip_x, dip_y) = if self.ui.focused_pane == 0 && self.is_rich_active() {
            let cur = self.tabs[idx].cursor;
            let scroll_px = self.tabs[idx].scroll_px as f32;
            let (cx, cy, _) = self.painter.caret_pos_in_rich_doc(&self.tabs[idx], cur, &self.ui, &self.vault.vault_root);
            (cx, pane_rect.y + cy - scroll_px)
        } else {
            let cur = self.tabs[idx].cursor;
            let cx = self.painter.caret_visual_x(&self.tabs[idx], cur, &self.ui, &self.vault.vault_root);
            let t = &self.tabs[idx];
            let (line, _) = t.engine.byte_to_line_col(cur);
            let vrow = t.display.logical_to_visual_row(line);
            (pane_rect.text_x + cx - if self.ui.word_wrap { 0.0 } else { t.scroll_x }, pane_rect.y + 12.0 + (vrow as f64 - t.scroll_line) as f32 * m.line_h)
        };
        let form = COMPOSITIONFORM {
            dwStyle: CFS_POINT,
            ptCurrentPos: POINT { x: (dip_x * scale) as i32, y: (dip_y * scale) as i32 },
            rcArea: RECT::default(),
        };
        unsafe {
            let _ = ImmSetCompositionWindow(himc, &form);
            let _ = ImmReleaseContext(self.hwnd, himc);
        }
    }

    fn kick_lazy_indexer_if_needed(&mut self) {
        if self.index_in_flight { return; }
        let Some((block, start, total)) = self.active_tab().engine.lazy_tail_cursor() else { return };
        let doc_id = self.active_tab().doc_id.clone();
        let end = (start + 8 * 1024 * 1024).min(total);
        let tx = self.index_tx.clone();
        let hwnd_raw = self.hwnd.0 as isize;
        self.index_in_flight = true;
        thread::spawn(move || {
            let (chunks, new_end) = TextEngine::index_block_slice(&block, start, end);
            let _ = tx.send(IndexDoneMsg { doc_id, chunks, new_end });
            unsafe { let _ = PostMessageW(Some(HWND(hwnd_raw as *mut _)), WM_APP_INDEX_CHUNK, WPARAM(0), LPARAM(0)); }
        });
    }

    fn drain_index_chunks(&mut self) {
        while let Ok(msg) = self.index_rx.try_recv() {
            self.index_in_flight = false;
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.doc_id == msg.doc_id) {
                tab.engine.attach_indexed_tail(msg.chunks, msg.new_end);
                tab.history.update_current_snapshot_silent(tab.engine.clone());
            }
            self.request_redraw();
            self.kick_lazy_indexer_if_needed();
        }
    }

    fn flush_recovery_logs(&mut self) {
        for tab in &mut self.tabs {
            if tab.ephemeral { continue; }
            let persist = tab.is_dirty() || (tab.path.is_none() && !tab.engine.is_empty());
            if persist && (tab.log_dirty_pending || tab.recovery_needs_rewrite) {
                let log_path = self.paths.recovery_path_for_id(&tab.doc_id);
                let doc_path_s = tab.path.as_ref().map(|p| p.to_string_lossy().into_owned());
                if SafetyLog::rewrite_snapshot(&log_path, doc_path_s.as_deref(), &tab.engine).is_ok() {
                    tab.log_dirty_pending = false;
                    tab.recovery_needs_rewrite = false;
                }
            } else if !persist {
                SafetyLog::clear(&self.paths.recovery_path_for_id(&tab.doc_id));
                tab.log_dirty_pending = false;
            }
        }
        self.save_session();
    }

    fn save_session(&self) {
        let mut active_mapped = None;
        let mut split_mapped = None;
        let mut tabs: Vec<SessionTab> = Vec::new();
        for (i, t) in self.tabs.iter().enumerate() {
            if t.ephemeral { continue; }
            let out_idx = tabs.len();
            if i == self.ui.active_tab { active_mapped = Some(out_idx); }
            if self.ui.split_tab == Some(i) { split_mapped = Some(out_idx); }
            tabs.push(SessionTab {
                doc_id: t.doc_id.clone(),
                path: t.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                cursor: t.cursor,
                scroll_line: t.scroll_line,
                dirty: t.is_dirty() || (t.path.is_none() && !t.engine.is_empty()),
                scroll_px: t.scroll_px,
                view_source: t.view_source,
            });
        }
        let split_mode = match self.ui.split_mode {
            SplitMode::None => 0,
            SplitMode::SideBySide => 1,
        };
        let sess = SessionState {
            active_index: active_mapped.unwrap_or(0).min(tabs.len().saturating_sub(1)),
            tabs,
            split_mode,
            split_tab: split_mapped,
            split_ratio: self.ui.split_ratio.clamp(0.2, 0.8),
        };
        sess.save(&self.paths.session_file);
    }

    fn restore_session(&mut self) {
        let sess = SessionState::load(&self.paths.session_file);
        let mut draft_seq = 0usize;
        for st in sess.tabs {
            let is_pdf_path = st
                .path
                .as_deref()
                .is_some_and(|p| p.to_ascii_lowercase().ends_with(".pdf"));
            if is_pdf_path {
                if let Some(p) = st.path {
                    let pb = PathBuf::from(&p);
                    if pb.exists() {
                        self.import_pdf_file(&pb);
                        if let Some(tab) = self.tabs.last_mut() {
                            tab.scroll_px = st.scroll_px;
                            tab.target_scroll_px = st.scroll_px;
                        }
                    }
                }
                continue;
            }
            let log_path = self.paths.recovery_path_for_id(&st.doc_id);
            if st.dirty && log_path.exists() {
                if let Ok(rec) = SafetyLog::replay(&log_path) {
                    let path_opt = st.path.map(PathBuf::from).or_else(|| rec.file_path.map(PathBuf::from));
                    let le = rec.text.detect_line_ending();
                    let is_enc = slate_core::is_encrypted_note_doc(&rec.text.slice_to_string(0, rec.text.len_bytes().min(4096)));
                    let is_md = path_opt.as_deref().is_none_or(|p| {
                        matches!(
                            p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
                            None | Some("md") | Some("markdown") | Some("mdx")
                        )
                    });
                    let cur = st.cursor.min(rec.text.len_bytes());
                    let mut history = HistoryTree::new(rec.text.clone(), cur);
                    history.mark_unsaved();
                    let default_title = if path_opt.is_none() {
                        draft_seq += 1;
                        if draft_seq == 1 { "Untitled".to_owned() } else { format!("Untitled {draft_seq}") }
                    } else {
                        "Untitled".to_owned()
                    };
                    let mut tab = TabDoc {
                        doc_id: st.doc_id,
                        path: path_opt.clone(),
                        title: default_title,
                        engine: rec.text,
                        history,
                        display: DisplayMap::new(),
                        cursor: cur,
                        anchor: cur,
                        extra_carets: Vec::new(),
                        cursor_undo_stack: Vec::new(),
                        preferred_x: None,
                        scroll_line: st.scroll_line,
                        target_scroll_line: st.scroll_line,
                        scroll_px: st.scroll_px,
                        target_scroll_px: st.scroll_px,
                        scroll_x: 0.0,
                        line_ending: le,
                        has_bom: false,
                        read_only: is_enc,
                        ephemeral: false,
                        used_mmap: false,
                        disk_stamp: path_opt.as_deref().and_then(file_stamp),
                        disk_conflict: false,
                        revision: 1,
                        is_markdown: is_md,
                        view_source: st.view_source,
                        pdf: None,
                        log_dirty_pending: false,
                        recovery_needs_rewrite: true,
                    };
                    tab.refresh_title();
                    self.tabs.push(tab);
                    continue;
                }
            }
            if let Some(p) = st.path {
                let pb = PathBuf::from(&p);
                if pb.exists() {
                    self.open_path(&pb, false, None);
                    if let Some(tab) = self.tabs.last_mut() {
                        tab.cursor = st.cursor.min(tab.engine.len_bytes());
                        tab.anchor = tab.cursor;
                        tab.scroll_line = st.scroll_line;
                        tab.target_scroll_line = st.scroll_line;
                        tab.scroll_px = st.scroll_px;
                        tab.target_scroll_px = st.scroll_px;
                        tab.view_source = st.view_source;
                    }
                }
            }
        }
        if !self.tabs.is_empty() {
            self.ui.active_tab = sess.active_index.min(self.tabs.len() - 1);
            if sess.split_mode == 1 && self.tabs.len() > 1 {
                let candidate = sess.split_tab.unwrap_or((self.ui.active_tab + 1) % self.tabs.len()).min(self.tabs.len() - 1);
                self.ui.split_tab = Some(if candidate == self.ui.active_tab {
                    (self.ui.active_tab + 1) % self.tabs.len()
                } else {
                    candidate
                });
                self.ui.split_mode = SplitMode::SideBySide;
                self.ui.split_ratio = sess.split_ratio.clamp(0.2, 0.8);
            } else {
                self.ui.split_mode = SplitMode::None;
                self.ui.split_tab = None;
            }
        }
    }

    fn persist_all_before_exit(&mut self) {
        for t in &mut self.tabs { if t.ephemeral { t.wipe_ephemeral(); } }
        self.flush_recovery_logs();
        let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        unsafe {
            if GetWindowPlacement(self.hwnd, &mut wp).is_ok() {
                let r = wp.rcNormalPosition;
                self.settings.win_x = Some(r.left);
                self.settings.win_y = Some(r.top);
                self.settings.win_width = (r.right - r.left).max(480);
                self.settings.win_height = (r.bottom - r.top).max(320);
                self.settings.maximized = IsZoomed(self.hwnd).as_bool();
            }
        }
        self.settings.vault_open = self.ui.vault.open;
        self.settings.vertical_tabs = self.ui.vertical_tabs;
        self.settings.vtabs_pinned = self.ui.vtabs_pinned;
        self.settings.save(&self.paths.settings_file);
    }

    fn drain_ipc(&mut self) {
        while let Ok(req) = self.ipc_rx.try_recv() {
            let resp = self.handle_ipc(&req.payload);
            let _ = req.reply.send(resp);
        }
    }

    fn handle_ipc(&mut self, raw: &str) -> String {
        let Ok(v) = Json::parse(raw) else { return r#"{"ok":false,"error":"invalid json"}"#.to_owned(); };
        let cmd = v.get("cmd").and_then(|x| x.as_str()).unwrap_or("");
        let tab_idx = v.get("tab").and_then(|x| x.as_u64()).map(|n| n as usize).unwrap_or(self.ui.active_tab);

        match cmd {
            "ping" => r#"{"ok":true,"app":"slate","version":"0.2.0"}"#.to_owned(),
            "focus" => {
                self.show_and_focus_main_window();
                r#"{"ok":true}"#.to_owned()
            }
            "status" => {
                let t = self.active_tab();
                let (ln, col) = t.human_line_col();
                let mut m = Json::obj();
                m.insert("ok".into(), Json::Bool(true));
                m.insert("active_tab".into(), Json::Int(self.ui.active_tab as i64));
                m.insert("tabs".into(), Json::Int(self.tabs.len() as i64));
                m.insert("title".into(), Json::Str(t.title.clone()));
                if !t.ephemeral {
                    if let Some(p) = &t.path { m.insert("path".into(), Json::Str(p.to_string_lossy().into_owned())); }
                    m.insert("line".into(), Json::Int(ln as i64));
                    m.insert("col".into(), Json::Int(col as i64));
                    m.insert("lines".into(), Json::Int(t.engine.line_count() as i64));
                    m.insert("bytes".into(), Json::Int(t.engine.total_bytes_including_tail() as i64));
                }
                m.insert("theme".into(), Json::Str(self.theme_kind.name().to_owned()));
                Json::Obj(m).to_json_string()
            }
            "tabs" => {
                let arr = self.tabs.iter().enumerate().map(|(i, t)| {
                    let mut m = Json::obj();
                    m.insert("index".into(), Json::Int(i as i64));
                    m.insert("active".into(), Json::Bool(i == self.ui.active_tab));
                    m.insert("ephemeral".into(), Json::Bool(t.ephemeral));
                    m.insert("title".into(), Json::Str(t.title.clone()));
                    if !t.ephemeral {
                        if let Some(p) = &t.path { m.insert("path".into(), Json::Str(p.to_string_lossy().into_owned())); }
                        m.insert("lines".into(), Json::Int(t.engine.line_count() as i64));
                    }
                    m.insert("dirty".into(), Json::Bool(t.is_dirty()));
                    Json::Obj(m)
                }).collect();
                let mut root = Json::obj();
                root.insert("ok".into(), Json::Bool(true));
                root.insert("tabs".into(), Json::Arr(arr));
                Json::Obj(root).to_json_string()
            }
            "open" => {
                let Some(path_s) = v.get("path").and_then(|x| x.as_str()) else { return r#"{"ok":false,"error":"missing path"}"#.to_owned(); };
                let focus = v.get("focus").and_then(|x| x.as_bool()).unwrap_or(true);
                let line = v.get("line").and_then(|x| x.as_u64()).map(|n| n as usize);
                self.open_path(Path::new(path_s), focus, line);
                if focus { self.show_and_focus_main_window(); }
                r#"{"ok":true}"#.to_owned()
            }
            "read" => {
                let Some(t) = self.tabs.get(tab_idx) else { return r#"{"ok":false,"error":"invalid tab"}"#.to_owned(); };
                if t.ephemeral { return r#"{"ok":false,"error":"private"}"#.to_owned(); }
                let total = t.engine.line_count();
                let s1 = v.get("start_line").and_then(|x| x.as_u64()).unwrap_or(1) as usize;
                let e1 = v.get("end_line").and_then(|x| x.as_u64()).unwrap_or(total as u64) as usize;
                let s0 = s1.saturating_sub(1).min(total.saturating_sub(1));
                let e0 = e1.saturating_sub(1).min(total.saturating_sub(1));
                let text = if e0 >= s0 {
                    let bs = t.engine.line_start_byte(s0);
                    let be = t.engine.line_end_byte(e0, true);
                    t.engine.slice_to_string(bs, be.min(bs + 2 * 1024 * 1024))
                } else { String::new() };
                let mut m = Json::obj();
                m.insert("ok".into(), Json::Bool(true));
                m.insert("lines".into(), Json::Int(total as i64));
                m.insert("text".into(), Json::Str(text));
                Json::Obj(m).to_json_string()
            }
            "insert" => {
                let Some(text) = v.get("text").and_then(|x| x.as_str()) else { return r#"{"ok":false}"#.to_owned(); };
                let Some(t) = self.tabs.get_mut(tab_idx) else { return r#"{"ok":false}"#.to_owned(); };
                if t.ephemeral || t.read_only || t.pdf.is_some() {
                    return r#"{"ok":false,"error":"tab is protected or read-only"}"#.to_owned();
                }
                let pos = t.cursor.min(t.engine.len_bytes());
                let actual = t.engine.insert(pos, text);
                t.cursor = actual + text.len();
                t.anchor = t.cursor;
                t.revision += 1;
                t.history.record(t.engine.clone(), t.cursor, t.anchor, "IPC insert", CoalesceKind::None);
                self.arm_wal_timer_for(tab_idx);
                self.request_redraw();
                r#"{"ok":true}"#.to_owned()
            }
            "append" => {
                let Some(text) = v.get("text").and_then(|x| x.as_str()) else { return r#"{"ok":false}"#.to_owned(); };
                let Some(t) = self.tabs.get_mut(tab_idx) else { return r#"{"ok":false}"#.to_owned(); };
                if t.ephemeral || t.read_only || t.pdf.is_some() {
                    return r#"{"ok":false,"error":"tab is protected or read-only"}"#.to_owned();
                }
                let end = t.engine.len_bytes();
                t.engine.insert(end, text);
                t.cursor = t.engine.len_bytes();
                t.anchor = t.cursor;
                t.revision += 1;
                t.history.record(t.engine.clone(), t.cursor, t.anchor, "IPC append", CoalesceKind::None);
                self.arm_wal_timer_for(tab_idx);
                self.request_redraw();
                r#"{"ok":true}"#.to_owned()
            }
            "replace_lines" => {
                let Some(text) = v.get("text").and_then(|x| x.as_str()) else { return r#"{"ok":false}"#.to_owned(); };
                let Some(s1) = v.get("start_line").and_then(|x| x.as_u64()) else { return r#"{"ok":false}"#.to_owned(); };
                let e1 = v.get("end_line").and_then(|x| x.as_u64()).unwrap_or(s1);
                if e1 < s1 {
                    return r#"{"ok":false,"error":"start_line must be <= end_line"}"#.to_owned();
                }
                let Some(t) = self.tabs.get_mut(tab_idx) else { return r#"{"ok":false}"#.to_owned(); };
                if t.ephemeral || t.read_only || t.pdf.is_some() {
                    return r#"{"ok":false,"error":"tab is protected or read-only"}"#.to_owned();
                }
                let total = t.engine.line_count();
                let s0 = (s1 as usize).saturating_sub(1).min(total.saturating_sub(1));
                let e0 = (e1 as usize).saturating_sub(1).min(total.saturating_sub(1));
                let after = t.engine.replace(t.engine.line_start_byte(s0), t.engine.line_end_byte(e0, false), text);
                t.cursor = after;
                t.anchor = after;
                t.revision += 1;
                t.history.record(t.engine.clone(), after, after, "IPC edit", CoalesceKind::None);
                self.arm_wal_timer_for(tab_idx);
                self.request_redraw();
                r#"{"ok":true}"#.to_owned()
            }
            "save" => {
                let p_opt = v.get("path").and_then(|x| x.as_str()).map(PathBuf::from).or_else(|| self.tabs.get(tab_idx).and_then(|t| t.path.clone()));
                let Some(p) = p_opt else { return r#"{"ok":false}"#.to_owned(); };
                let ok = self.save_tab_to_path(tab_idx, &p);
                format!(r#"{{"ok":{ok}}}"#)
            }
            "goto" => {
                let line = v.get("line").and_then(|x| x.as_u64()).unwrap_or(1) as usize;
                let col = v.get("col").and_then(|x| x.as_u64()).unwrap_or(1) as usize;
                if tab_idx < self.tabs.len() { self.ui.active_tab = tab_idx; self.goto_line(line, col); r#"{"ok":true}"#.to_owned() } else { r#"{"ok":false}"#.to_owned() }
            }
            "theme" => {
                if let Some(name) = v.get("name").and_then(|x| x.as_str()) { self.set_theme(ThemeKind::from_name(name)); } else { self.set_theme(self.theme_kind.next()); }
                r#"{"ok":true}"#.to_owned()
            }
            "clean" => { self.toggle_source_mode(); r#"{"ok":true}"#.to_owned() }
            "close" => { unsafe { let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)); } r#"{"ok":true}"#.to_owned() }
            _ => r#"{"ok":false,"error":"unknown cmd"}"#.to_owned(),
        }
    }

    fn toggle_vault(&mut self) {
        self.ui.vault.open = !self.ui.vault.open;
        self.settings.vault_open = self.ui.vault.open;
        if self.ui.vault.open { let _ = self.refresh_vault(true); } else { self.ui.vault.search_focused = false; }
        self.painter.invalidate_cache();
        self.request_redraw();
    }

    fn toggle_vertical_tabs(&mut self) {
        self.ui.vertical_tabs = !self.ui.vertical_tabs;
        self.settings.vertical_tabs = self.ui.vertical_tabs;
        self.painter.invalidate_cache();
        self.request_redraw();
        self.show_toast(if self.ui.vertical_tabs { "Vertical tabs" } else { "Horizontal tabs" });
    }

    fn refresh_vault(&mut self, create_if_missing: bool) -> Result<(), String> {
        self.vault.sync_vault(create_if_missing)?;
        let trashed_only = self.ui.vault.view == VaultView::Trash;
        let pinned_only = self.ui.vault.view == VaultView::Pinned;
        let folder_ref = if self.ui.vault.view == VaultView::Folder { self.ui.vault.active_folder.as_deref() } else { None };
        let tag_ref = self.ui.vault.tag_filter.as_deref();

        self.ui.vault.folders = self.vault.list_folders();
        self.ui.vault.templates = self.vault.list_templates();
        let scoped_folder = if self.ui.vault.search_in_folder && self.ui.vault.view == VaultView::Folder {
            self.ui.vault.active_folder.as_deref()
        } else {
            None
        };
        self.ui.vault.notes = if self.ui.vault.view == VaultView::Locked {
            let q = self.ui.vault.search_query.trim().to_ascii_lowercase();
            self.vault
                .list_locked_notes()
                .into_iter()
                .filter(|n| {
                    let tag_ok = tag_ref.is_none_or(|tg| n.tags.iter().any(|t| t.eq_ignore_ascii_case(tg)));
                    let q_ok = q.is_empty()
                        || n.title.to_ascii_lowercase().contains(&q)
                        || n.rel_path.to_ascii_lowercase().contains(&q)
                        || n.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q));
                    tag_ok && q_ok
                })
                .collect()
        } else if self.ui.vault.search_query.trim().is_empty() {
            let mut list = self.vault.list_notes_in_folder(folder_ref, pinned_only, trashed_only, tag_ref, 400);
            if self.ui.vault.view == VaultView::Today {
                let today = crate::vault_painter::current_local_day();
                list.retain(|n| {
                    n.mtime_ms > 0
                        && crate::vault_painter::local_day_from_epoch_ms(n.mtime_ms) >= today
                });
            }
            list
        } else {
            let mut list: Vec<_> = self
                .vault
                .search_hybrid_filtered(&self.ui.vault.search_query, scoped_folder, pinned_only, trashed_only, false, tag_ref, 300)
                .into_iter()
                .map(|h| h.note)
                .collect();
            if self.ui.vault.view == VaultView::Today {
                let today = crate::vault_painter::current_local_day();
                list.retain(|n| {
                    n.mtime_ms > 0
                        && crate::vault_painter::local_day_from_epoch_ms(n.mtime_ms) >= today
                });
            }
            list
        };
        self.ui.vault.tags = self.vault.list_all_tags();
        self.ui.vault.locked_notes = self.vault.list_locked_notes();
        self.ui.vault.tasks = self.vault.list_tasks(true, 200);
        self.ui.popup.links = self.vault.list_note_titles();
        self.refresh_active_note_meta();
        Ok(())
    }

    fn refresh_active_note_meta(&mut self) {
        if self.tabs.is_empty() {
            self.ui.vault.active_note_meta = None;
            return;
        }
        let tab = self.active_tab();
        if tab.is_markdown && !tab.ephemeral {
            let full_len = tab.engine.len_bytes().min(64 * 1024);
            let txt = tab.engine.slice_to_string(0, full_len);
            self.ui.vault.active_note_meta = Some(parse_note_metadata(&txt, &tab.title));
        } else {
            self.ui.vault.active_note_meta = None;
        }
    }

    fn open_vault_note(&mut self, abs_path: &Path) {
        if !abs_path.exists() { return; }
        self.open_path(abs_path, true, None);
        self.ui.vault.search_focused = false;
        if self.ui.vault.view == VaultView::Tasks { self.ui.vault.view = VaultView::AllNotes; }
        self.painter.invalidate_cache();
        self.request_redraw();
    }

    fn run_smart_format(&mut self) {
        let tab = self.active_tab_mut();
        if tab.read_only || tab.pdf.is_some() { return; }
        let len = tab.engine.len_bytes();
        if len > 2 * 1024 * 1024 {
            self.show_toast("Note too large for smart format (>2 MB)");
            return;
        }
        let raw = tab.engine.slice_to_string(0, len);
        let formatted = slate_core::smart_format_note(&raw);
        if formatted == raw {
            self.show_toast("Already cleanly formatted");
            return;
        }
        let _ = tab.engine.replace(0, len, &formatted);
        tab.cursor = tab.cursor.min(tab.engine.len_bytes());
        tab.anchor = tab.cursor;
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Smart Format", CoalesceKind::None);
        self.ensure_caret_visible();
        self.arm_wal_timer();
        self.sync_window_title();
        self.show_toast("Smart formatted note");
        self.request_redraw();
    }

    fn open_daily_note(&mut self) {
        let (y, m, d, _, _) = local_now_parts();
        let date_iso = format!("{y:04}-{m:02}-{d:02}");
        match self.vault.open_or_create_daily_note(&date_iso) {
            Ok((path, created, rolled)) => {
                let _ = self.refresh_vault(false);
                self.open_vault_note(&path);
                if created && rolled > 0 {
                    self.show_toast(format!("Today's note ready ({rolled} tasks rolled over)"));
                } else if created {
                    self.show_toast(format!("Created Daily/{date_iso}.md"));
                } else {
                    self.show_toast(format!("Opened Daily/{date_iso}.md"));
                }
            }
            Err(e) => self.show_toast(format!("Daily note failed: {e}")),
        }
    }

    fn set_line_spacing(&mut self, mult: f32) {
        let clamped = mult.clamp(0.80, 1.45);
        self.ui.line_spacing = clamped;
        self.settings.line_spacing = clamped;
        self.painter.set_line_spacing(clamped);
        let lbl = if clamped < 0.92 { "Line spacing: Tight" } else if clamped < 1.12 { "Line spacing: Normal" } else { "Line spacing: Relaxed" };
        self.show_toast(lbl);
        self.request_redraw();
    }

    fn toggle_format_painter(&mut self) {
        if let Some(style) = self.ui.format_painter.take() {
            // Apply captured style to current selection / word at caret!
            if style.bold { self.toggle_inline_wrap("**"); }
            if style.italic { self.toggle_inline_wrap("*"); }
            if style.underline { self.toggle_inline_wrap_pair("<u>", "</u>"); }
            if style.strike { self.toggle_inline_wrap("~~"); }
            if style.highlight { self.toggle_inline_wrap("=="); }
            if let Some(ref c) = style.text_color {
                self.apply_text_color(Some(c));
            }
            self.show_toast("Style applied");
            self.request_redraw();
            return;
        }
        let tab = self.active_tab();
        let (li, col_b) = tab.engine.byte_to_line_col(tab.cursor);
        let line = tab.engine.line_text(li);
        let (b, i, hi) = slate_core::inline_styles_at_cursor(&line, col_b);
        let (ul, sk, col) = slate_core::inline_extra_styles_at_cursor(&line, col_b);
        if !(b || i || ul || sk || hi || col.is_some()) {
            self.show_toast("Place cursor inside formatted text to copy its style");
            return;
        }
        self.ui.format_painter = Some(crate::editor_state::FormatPainterStyle {
            bold: b,
            italic: i,
            underline: ul,
            strike: sk,
            highlight: hi,
            text_color: col,
        });
        self.show_toast("Format Painter ON — select target & click Paint (Esc to cancel)");
        self.request_redraw();
    }

    fn open_backlinks_popover(&mut self) {
        let (title, path) = {
            let t = self.active_tab();
            (t.title.clone(), t.path.clone())
        };
        let _ = self.vault.sync_vault(false);
        self.ui.backlinks = self.vault.list_backlinks(&title, path.as_deref());
        self.ui.popover = if self.ui.popover == PopoverKind::BacklinksMenu {
            PopoverKind::None
        } else {
            PopoverKind::BacklinksMenu
        };
        self.request_redraw();
    }

    fn open_history_popover(&mut self) {
        let mut entries = self.active_tab().history.outline();
        entries.reverse();
        self.ui.history_entries = entries;
        self.ui.popover = if self.ui.popover == PopoverKind::HistoryMenu {
            PopoverKind::None
        } else {
            PopoverKind::HistoryMenu
        };
        self.request_redraw();
    }

    fn print_active_note(&mut self) {
        let (md, title, np) = {
            let t = self.active_tab();
            if let Some(ref pdf) = t.pdf {
                let p = pdf.path.clone();
                let wp = to_wide_str(&p.to_string_lossy());
                unsafe {
                    let _ = ShellExecuteW(Some(self.hwnd), w!("print"), PCWSTR(wp.as_ptr()), None, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
                }
                self.show_toast("Sent PDF to Windows print handler");
                return;
            }
            (t.engine.slice_to_string(0, t.engine.len_bytes().min(512 * 1024)), t.title.clone(), t.path.clone())
        };
        let stem = title.trim_end_matches(".md").trim_end_matches(".txt");
        match crate::pdf_export::export_note_to_pdf_bytes(&self.painter.d2d_factory, &self.painter.dwrite, &md, stem, np.as_deref(), &self.vault.vault_root) {
            Ok(bytes) => {
                let out_path = std::env::temp_dir().join(format!("raeen-print-{}.pdf", slate_core::path_hash_hex(&title)));
                if std::fs::write(&out_path, &bytes).is_ok() {
                    let wp = to_wide_str(&out_path.to_string_lossy());
                    let h = unsafe { ShellExecuteW(Some(self.hwnd), w!("print"), PCWSTR(wp.as_ptr()), None, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL) };
                    if h.0 as isize <= 32 {
                        unsafe {
                            let _ = ShellExecuteW(Some(self.hwnd), w!("open"), PCWSTR(wp.as_ptr()), None, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
                        }
                        self.show_toast("Opened print-ready PDF (use Ctrl+P to print)");
                    } else {
                        self.show_toast("Printing note…");
                    }
                }
            }
            Err(e) => self.show_toast(format!("Print export failed: {e}")),
        }
    }

    fn rollover_tasks_today(&mut self) {
        let (y, m, d, _, _) = local_now_parts();
        let date_iso = format!("{y:04}-{m:02}-{d:02}");
        let daily_path = self.vault.vault_root.join("Daily").join(format!("{date_iso}.md"));
        if let Some(open_idx) = self.tabs.iter().position(|t| t.path.as_deref().is_some_and(|p| paths_eq_ci(p, &daily_path))) {
            // Update open tab directly in memory so unsaved edits & undo history are NEVER wiped!
            let cur_txt = self.tabs[open_idx].engine.slice_to_string(0, self.tabs[open_idx].engine.len_bytes());
            let missing = self.vault.missing_rollover_tasks(&date_iso, &cur_txt);
            if missing.is_empty() {
                self.ui.active_tab = open_idx;
                self.show_toast("No new tasks to roll over");
                self.request_redraw();
                return;
            }
            let updated = VaultStore::insert_tasks_into_daily_text(&cur_txt, &missing);
            let len = self.tabs[open_idx].engine.len_bytes();
            self.tabs[open_idx].engine.replace(0, len, &updated);
            self.tabs[open_idx].cursor = self.tabs[open_idx].cursor.min(self.tabs[open_idx].engine.len_bytes());
            self.tabs[open_idx].anchor = self.tabs[open_idx].cursor;
            self.tabs[open_idx].revision += 1;
            let snap = self.tabs[open_idx].engine.clone();
            let cur = self.tabs[open_idx].cursor;
            self.tabs[open_idx].history.record(snap, cur, cur, "Rollover Tasks", CoalesceKind::None);
            self.ui.active_tab = open_idx;
            self.arm_wal_timer_for(open_idx);
            self.sync_window_title();
            self.show_toast(format!("Rolled over {} unfinished task(s)", missing.len()));
            self.request_redraw();
            return;
        }
        match self.vault.rollover_tasks_to_today(&date_iso) {
            Ok((path, added)) => {
                let _ = self.refresh_vault(false);
                self.open_vault_note(&path);
                if added > 0 {
                    self.show_toast(format!("Rolled over {added} unfinished task(s)"));
                } else {
                    self.show_toast("No new tasks to roll over");
                }
            }
            Err(e) => self.show_toast(format!("Rollover failed: {e}")),
        }
    }

    fn create_note_from_template(&mut self, slot: usize) {
        let (y, m, d, _, _) = local_now_parts();
        let date_iso = format!("{y:04}-{m:02}-{d:02}");
        let folder = if self.ui.vault.view == VaultView::Folder {
            self.ui.vault.active_folder.as_deref()
        } else {
            None
        };
        let (title, raw_body) = match slot {
            0 => {
                self.open_daily_note();
                return;
            }
            1 => (format!("Meeting {date_iso}"), slate_core::meeting_template(&date_iso)),
            2 => (format!("Project Brief {date_iso}"), slate_core::project_brief_template()),
            _ => {
                let idx = slot - 3;
                let Some((name, path)) = self.ui.vault.templates.get(idx).cloned() else {
                    return;
                };
                let Ok(raw) = std::fs::read_to_string(&path) else {
                    self.show_toast("Could not read template file");
                    return;
                };
                let t = format!("{name} {date_iso}");
                let expanded = slate_core::expand_template(&raw, &date_iso, &t);
                (t, expanded)
            }
        };
        if let Ok(path) = self.vault.create_note_raw_in_folder(folder, &title, &raw_body) {
            let _ = self.refresh_vault(false);
            self.open_vault_note(&path);
            self.show_toast(format!("Created from template: {title}"));
        }
    }

    fn create_new_vault_note(&mut self) {
        let q = self.ui.vault.search_query.trim().to_owned();
        let folder = if self.ui.vault.view == VaultView::Folder { self.ui.vault.active_folder.as_deref() } else { None };
        if let Ok(path) = self.vault.create_note_in_folder(folder, &q, "", None, CardColor::None, &[]) {
            self.ui.vault.open = true;
            self.settings.vault_open = true;
            if self.ui.vault.view == VaultView::Tasks || self.ui.vault.view == VaultView::Trash {
                self.ui.vault.view = VaultView::AllNotes;
            }
            let _ = self.refresh_vault(true);
            self.open_vault_note(&path);
            self.show_toast("New Note");
        }
    }

    fn open_new_folder_modal(&mut self) {
        self.ui.vault.rename_target_folder = None;
        self.ui.overlay = OverlayKind::NewFolder;
        self.ui.overlay_input.clear();
        self.request_redraw();
    }

    fn open_quick_capture_from_hotkey(&mut self) {
        self.show_and_focus_main_window();
        self.ui.overlay = OverlayKind::QuickCapture;
        self.ui.overlay_input.clear();
        self.ui.vault.search_focused = false;
        self.request_redraw();
    }

    fn submit_modal_input(&mut self) {
        let text = self.ui.overlay_input.trim().to_owned();
        let kind = self.ui.overlay;
        match kind {
            OverlayKind::LockNote => self.submit_lock_note(),
            OverlayKind::UnlockNote => self.submit_unlock_note(),
            OverlayKind::NewFolder => {
                self.ui.overlay = OverlayKind::None;
                self.ui.overlay_input.clear();
                if !text.is_empty() {
                    let parent = if self.ui.vault.view == VaultView::Folder { self.ui.vault.active_folder.as_deref() } else { None };
                    if let Ok(rel) = self.vault.create_folder(parent, &text) {
                        self.ui.vault.view = VaultView::Folder;
                        self.ui.vault.active_folder = Some(rel);
                        let _ = self.refresh_vault(true);
                        self.show_toast("Folder created");
                    }
                }
                self.request_redraw();
            }
            OverlayKind::RenameFolder => {
                self.ui.overlay = OverlayKind::None;
                self.ui.overlay_input.clear();
                if !text.is_empty() {
                    if let Some(old_rel) = self.ui.vault.rename_target_folder.take() {
                        if let Ok(new_rel) = self.vault.rename_folder(&old_rel, &text) {
                            let old_dir = self.vault.vault_root.join(old_rel.replace('/', "\\"));
                            let new_dir = self.vault.vault_root.join(new_rel.replace('/', "\\"));
                            for i in 0..self.tabs.len() {
                                if let Some(rel_sub) = self.tabs[i].path.as_ref().and_then(|p| strip_path_prefix_ci(p, &old_dir)) {
                                    self.rebind_open_tab_path(i, new_dir.join(rel_sub));
                                }
                            }
                            if self.ui.vault.active_folder.as_deref() == Some(old_rel.as_str()) {
                                self.ui.vault.active_folder = Some(new_rel);
                            }
                            let _ = self.refresh_vault(false);
                            self.sync_window_title();
                            self.show_toast("Folder renamed");
                        }
                    }
                }
                self.request_redraw();
            }
            OverlayKind::ImageCaption => {
                self.ui.overlay = OverlayKind::None;
                self.ui.overlay_input.clear();
                if let Some(li) = self.ui.editing_caption_line.take() {
                    let tab = self.active_tab_mut();
                    if li < tab.engine.line_count() {
                        let lt = tab.engine.line_text(li);
                        if let Some((alt_raw, target)) = parse_media_embed(lt.trim()) {
                            let mut attrs = parse_media_attrs(alt_raw);
                            attrs.alt = text;
                            let new_line = format_media_embed(&attrs, target);
                            let ls = tab.engine.line_start_byte(li);
                            let le = tab.engine.line_end_byte(li, false);
                            let end = tab.engine.replace(ls, le, &new_line);
                            tab.cursor = end;
                            tab.anchor = end;
                            tab.revision += 1;
                            tab.history.record(tab.engine.clone(), end, end, "Edit Caption", CoalesceKind::None);
                            self.arm_wal_timer();
                            self.painter.invalidate_cache();
                            self.show_toast("Caption updated");
                        }
                    }
                }
                self.request_redraw();
            }
            OverlayKind::QuickCapture => {
                if text.is_empty() {
                    self.ui.overlay = OverlayKind::None;
                    self.request_redraw();
                    return;
                }
                let payload = if self.ui.vault.quick_capture_todo && !text.starts_with("- [") && !text.to_ascii_lowercase().starts_with("todo:") {
                    format!("todo: {text}")
                } else {
                    text
                };
                if let Ok(path) = self.vault.quick_capture(&payload) {
                    if let Some(t) = self.tabs.iter().position(|t| t.path.as_deref() == Some(path.as_path())) {
                        if !self.tabs[t].is_dirty() { self.reload_tab_from_disk(&path); }
                    }
                    if self.ui.vault.open { let _ = self.refresh_vault(true); }
                    self.ui.overlay = OverlayKind::None;
                    self.ui.overlay_input.clear();
                    self.show_toast("Saved note");
                }
            }
            _ => {}
        }
    }

    fn handle_ui_action(&mut self, hit: HitRegion, click_x: f32, click_y: f32) {
        match hit {
            HitRegion::TitleCommandPill => self.open_overlay(OverlayKind::Palette),
            HitRegion::TitleThemeBtn => {
                self.ui.popover = if self.ui.popover == PopoverKind::ThemeMenu { PopoverKind::None } else { PopoverKind::ThemeMenu };
                self.request_redraw();
            }
            HitRegion::ThemeOption(idx) => {
                self.ui.popover = PopoverKind::None;
                if let Some(&tid) = slate_core::ThemeId::ALL.get(idx) {
                    self.set_theme(tid);
                }
            }
            HitRegion::TitleShareBtn => {
                self.ui.popover = if self.ui.popover == PopoverKind::ShareMenu { PopoverKind::None } else { PopoverKind::ShareMenu };
                self.request_redraw();
            }
            HitRegion::FmtFolderBtn => {
                if self.ui.popover == PopoverKind::MoveFolder {
                    self.ui.popover = PopoverKind::None;
                } else {
                    let _ = self.vault.sync_vault(true);
                    self.ui.vault.folders = self.vault.list_folders();
                    self.ui.popover = PopoverKind::MoveFolder;
                }
                self.request_redraw();
            }
            HitRegion::MoveFolderItem(idx) => {
                self.ui.popover = PopoverKind::None;
                let (folder_rel, folder_label) = if idx == usize::MAX {
                    (String::new(), "Root".to_owned())
                } else if let Some(f) = self.ui.vault.folders.get(idx) {
                    (f.rel_path.clone(), f.name.clone())
                } else {
                    return;
                };
                let tab_idx = self.editing_tab_idx();
                if let Some(old_p) = self.tabs[tab_idx].path.clone() {
                    if self.tabs[tab_idx].is_dirty() { self.save_tab_to_path(tab_idx, &old_p); }
                    match self.vault.move_note_to_folder(&old_p, &folder_rel) {
                        Ok(new_p) => {
                            self.rebind_open_tab_path(tab_idx, new_p);
                            let _ = self.refresh_vault(false);
                            self.sync_window_title();
                            self.show_toast(format!("Moved to {folder_label}"));
                        }
                        Err(e) => self.show_toast(e),
                    }
                } else {
                    let len = self.tabs[tab_idx].engine.len_bytes();
                    let body = self.tabs[tab_idx].engine.slice_to_string(0, len);
                    let raw_title = self.tabs[tab_idx].title.clone();
                    let parsed = parse_note_metadata(&body, &raw_title);
                    let stem = if parsed.title.trim().is_empty() {
                        "Untitled".to_owned()
                    } else {
                        parsed.title
                    };
                    let folder_opt = if folder_rel.is_empty() { None } else { Some(folder_rel.as_str()) };
                    match self.vault.create_note_raw_in_folder(folder_opt, &stem, &body) {
                        Ok(new_p) => {
                            self.rebind_open_tab_path(tab_idx, new_p);
                            let _ = self.refresh_vault(false);
                            self.sync_window_title();
                            self.show_toast(format!("Moved to {folder_label}"));
                        }
                        Err(e) => self.show_toast(e),
                    }
                }
                self.request_redraw();
            }
            HitRegion::SharePrint => {
                self.ui.popover = PopoverKind::None;
                self.print_active_note();
            }
            HitRegion::ShareBacklinks => {
                self.ui.popover = PopoverKind::None;
                self.open_backlinks_popover();
            }
            HitRegion::ShareHistory => {
                self.ui.popover = PopoverKind::None;
                self.open_history_popover();
            }
            HitRegion::BacklinkOption(i) => {
                self.ui.popover = PopoverKind::None;
                if let Some(bl) = self.ui.backlinks.get(i).cloned() {
                    self.open_vault_note(&bl.abs_path);
                }
            }
            HitRegion::HistoryOption(id) => {
                self.ui.popover = PopoverKind::None;
                let tab = self.active_tab_mut();
                if !tab.read_only {
                    if let Some(node) = tab.history.jump_to(id) {
                        tab.engine = node.snapshot.clone();
                        tab.cursor = node.cursor.min(tab.engine.len_bytes());
                        tab.anchor = node.anchor.min(tab.engine.len_bytes());
                        tab.extra_carets.clear();
                        tab.revision += 1;
                        self.ensure_caret_visible();
                        self.update_inline_popup();
                        self.refresh_active_note_meta();
                        self.arm_wal_timer();
                        self.sync_window_title();
                        self.show_toast(format!("Restored snapshot #{id}"));
                        self.request_redraw();
                    }
                }
            }
            HitRegion::NoteFontDown => self.zoom_by(-1.0),
            HitRegion::NoteFontUp => self.zoom_by(1.0),
            HitRegion::NoteLineSpacing(si) => {
                let mult = match si {
                    0 => 0.85,
                    2 => 1.22,
                    _ => 1.0,
                };
                self.set_line_spacing(mult);
            }
            HitRegion::ShareExportPdf => {
                self.ui.popover = PopoverKind::None;
                self.export_active_to_pdf();
            }
            HitRegion::ShareCopyImage => {
                self.ui.popover = PopoverKind::None;
                let (md, title, np) = {
                    let t = self.active_tab();
                    (t.engine.slice_to_string(0, t.engine.len_bytes().min(128 * 1024)), t.title.clone(), t.path.clone())
                };
                let stem = title.trim_end_matches(".md").trim_end_matches(".txt");
                if let Ok((pbgra, png, w, h)) = render_note_to_card_buffers(&self.painter.d2d_factory, &self.painter.dwrite, &md, stem, np.as_deref(), &self.vault.vault_root, self.theme_kind) {
                    if clipboard_write_pbgra_and_png(self.hwnd, &pbgra, w, h, &png).is_ok() {
                        self.show_toast("Image copied to clipboard");
                    }
                }
                self.request_redraw();
            }
            HitRegion::ShareSaveImage => {
                self.ui.popover = PopoverKind::None;
                let (md, title, np) = {
                    let t = self.active_tab();
                    (t.engine.slice_to_string(0, t.engine.len_bytes().min(128 * 1024)), t.title.clone(), t.path.clone())
                };
                let stem = title.trim_end_matches(".md").trim_end_matches(".txt");
                if let Some(out_path) = self.dialog_save_png_path(stem) {
                    if let Ok((_, png, _, _)) = render_note_to_card_buffers(&self.painter.d2d_factory, &self.painter.dwrite, &md, stem, np.as_deref(), &self.vault.vault_root, self.theme_kind) {
                        if std::fs::write(&out_path, &png).is_ok() {
                            self.show_toast(format!("Saved {}", out_path.file_name().and_then(|s| s.to_str()).unwrap_or("image.png")));
                        }
                    }
                }
                self.request_redraw();
            }
            HitRegion::ShareSaveDoc => {
                self.ui.popover = PopoverKind::None;
                self.dialog_save_as();
            }
            HitRegion::ShareCopyText => {
                self.ui.popover = PopoverKind::None;
                let tab = self.active_tab();
                let raw = tab.engine.slice_to_string(0, tab.engine.len_bytes());
                let parsed = parse_note_metadata(&raw, &tab.title);
                if set_clipboard_text(self.hwnd, &parsed.body) {
                    self.show_toast("Copied note text");
                }
            }
            // Formatting toolbar buttons
            HitRegion::FmtTextStyleBtn => {
                self.ui.popover = if self.ui.popover == PopoverKind::TextStyleMenu { PopoverKind::None } else { PopoverKind::TextStyleMenu };
                self.request_redraw();
            }
            HitRegion::TextStyleOption(slot) => {
                self.ui.popover = PopoverKind::None;
                let prefix = match slot {
                    0 => "# ",
                    1 => "### ",
                    2 => "## ",
                    3 => "#### ",
                    4 => "##### ",
                    5 => "###### ",
                    _ => "",
                };
                self.set_line_heading_prefix(prefix);
            }
            HitRegion::ActionOverflowBtn => {
                self.ui.popover = if self.ui.popover == PopoverKind::ActionOverflow {
                    PopoverKind::None
                } else {
                    PopoverKind::ActionOverflow
                };
                self.request_redraw();
            }
            HitRegion::ActionOverflowItem(slot) => {
                self.ui.popover = PopoverKind::None;
                match slot {
                    0 => self.run_smart_format(),
                    1 => self.toggle_format_painter(),
                    2 => {
                        self.ui.vault.templates = self.vault.list_templates();
                        self.ui.popover = PopoverKind::TemplateMenu;
                        self.request_redraw();
                    }
                    3 => self.open_backlinks_popover(),
                    4 => self.open_history_popover(),
                    5 => {
                        self.ui.popover = PopoverKind::TextColorMenu;
                        self.request_redraw();
                    }
                    6 => self.clear_inline_formatting(),
                    7 => self.set_paragraph_alignment(TextAlign::Left),
                    8 => self.set_paragraph_alignment(TextAlign::Center),
                    9 => self.set_paragraph_alignment(TextAlign::Right),
                    10 => self.set_paragraph_alignment(TextAlign::Justify),
                    11 => self.toggle_line_prefix("- "),
                    12 => self.toggle_line_prefix("1. "),
                    13 => self.toggle_line_prefix("- [ ] "),
                    14 => self.handle_tab(true),
                    15 => self.handle_tab(false),
                    16 => self.toggle_line_prefix("> "),
                    17 => {
                        let eol = self.active_tab().line_ending.as_str().to_owned();
                        self.insert_user_text(&format!("{eol}---{eol}"));
                    }
                    18 => { self.ui.popover = PopoverKind::TablePicker; self.request_redraw(); }
                    19 => { self.ui.popover = PopoverKind::InsertMenu; self.request_redraw(); }
                    20 => { self.ui.popover = PopoverKind::NoteStyle; self.request_redraw(); }
                    _ => {
                        let _ = self.vault.sync_vault(true);
                        self.ui.vault.folders = self.vault.list_folders();
                        self.ui.move_folder_scroll = 0;
                        self.ui.popover = PopoverKind::MoveFolder;
                        self.request_redraw();
                    }
                }
            }
            HitRegion::FmtUndo => self.undo(),
            HitRegion::FmtRedo => self.redo(),
            HitRegion::FmtFormatPainter => self.toggle_format_painter(),
            HitRegion::FmtBold => self.toggle_inline_wrap("**"),
            HitRegion::FmtItalic => self.toggle_inline_wrap("*"),
            HitRegion::FmtUnderline => self.toggle_inline_wrap_pair("<u>", "</u>"),
            HitRegion::FmtStrike => self.toggle_inline_wrap("~~"),
            HitRegion::FmtHighlight => self.toggle_inline_wrap("=="),
            HitRegion::FmtTextColor => {
                self.ui.popover = if self.ui.popover == PopoverKind::TextColorMenu {
                    PopoverKind::None
                } else {
                    PopoverKind::TextColorMenu
                };
                self.request_redraw();
            }
            HitRegion::TextColorOption(idx) => {
                self.ui.popover = PopoverKind::None;
                let hex = crate::editor_state::TEXT_COLOR_PALETTE.get(idx).map(|&(_, h)| h);
                self.apply_text_color(hex);
            }
            HitRegion::FmtClearFormat => self.clear_inline_formatting(),
            HitRegion::FmtOutdent => self.handle_tab(true),
            HitRegion::FmtIndent => self.handle_tab(false),
            HitRegion::FmtSmartFormat => self.run_smart_format(),
            HitRegion::TemplateOption(slot) => {
                self.ui.popover = PopoverKind::None;
                self.create_note_from_template(slot);
            }
            HitRegion::VaultSearchScopeToggle => {
                self.ui.vault.search_in_folder = !self.ui.vault.search_in_folder;
                let _ = self.refresh_vault(false);
                self.request_redraw();
            }
            HitRegion::FmtAlignLeft => self.set_paragraph_alignment(TextAlign::Left),
            HitRegion::FmtAlignCenter => self.set_paragraph_alignment(TextAlign::Center),
            HitRegion::FmtAlignRight => self.set_paragraph_alignment(TextAlign::Right),
            HitRegion::FmtAlignJustify => self.set_paragraph_alignment(TextAlign::Justify),
            HitRegion::FmtBullet => self.toggle_line_prefix("- "),
            HitRegion::FmtNumbered => self.toggle_line_prefix("1. "),
            HitRegion::FmtChecklist => self.toggle_line_prefix("- [ ] "),
            HitRegion::FmtQuote => self.toggle_line_prefix("> "),
            HitRegion::FmtTable => {
                self.ui.popover = if self.ui.popover == PopoverKind::TablePicker {
                    PopoverKind::None
                } else {
                    PopoverKind::TablePicker
                };
                self.request_redraw();
            }
            HitRegion::TableGridPick(cols, rows) => {
                self.ui.popover = PopoverKind::None;
                let eol = self.active_tab().line_ending.as_str().to_owned();
                let raw_tbl = slate_core::build_markdown_table(cols, rows);
                let tbl = if eol == "\n" { raw_tbl } else { raw_tbl.replace('\n', &eol) };
                self.insert_user_text(&format!("{eol}{tbl}"));
                self.show_toast(format!("Inserted {cols}×{rows} Table"));
            }
            HitRegion::FmtDivider => {
                let eol = self.active_tab().line_ending.as_str().to_owned();
                self.insert_user_text(&format!("{eol}---{eol}"));
            }
            HitRegion::FmtInsertBtn => {
                if self.voice.recording {
                    self.toggle_voice_memo();
                } else {
                    self.ui.popover = if self.ui.popover == PopoverKind::InsertMenu {
                        PopoverKind::None
                    } else {
                        PopoverKind::InsertMenu
                    };
                    self.request_redraw();
                }
            }
            HitRegion::InsertOption(idx) => {
                self.ui.popover = PopoverKind::None;
                match idx {
                    0 => self.dialog_import_pdf(),
                    1 => self.toggle_voice_memo(),
                    2 => self.dialog_pick_image(),
                    3 => self.run_command("open_sketch"),
                    4 => self.run_command("sticky_note"),
                    5 => {
                        self.ui.popover = PopoverKind::TablePicker;
                        self.request_redraw();
                    }
                    _ => {}
                }
            }
            HitRegion::FmtNoteStyle => {
                self.ui.popover = if self.ui.popover == PopoverKind::NoteStyle {
                    PopoverKind::None
                } else {
                    PopoverKind::NoteStyle
                };
                self.request_redraw();
            }
            HitRegion::StyleTemplate(idx) => {
                let ps = match idx {
                    1 => "ruled",
                    2 => "wide",
                    3 => "grid",
                    4 => "dots",
                    5 => "cornell",
                    6 => "todo",
                    7 => "music",
                    _ => "blank",
                };
                self.ui.page_style = ps.to_owned();
                self.settings.page_style = ps.to_owned();
                self.request_redraw();
            }
            HitRegion::StyleTint(idx) => {
                let st = match idx {
                    1 => "cream",
                    2 => "yellow",
                    3 => "sky",
                    4 => "sage",
                    5 => "rose",
                    6 => "lavender",
                    7 => "sand",
                    8 => "slate",
                    9 => "graphite",
                    _ => "default",
                };
                self.ui.sheet_tint = st.to_owned();
                self.settings.sheet_tint = st.to_owned();
                self.request_redraw();
            }
            HitRegion::FmtPinBtn => {
                let pinned = self.ui.vault.active_note_meta.as_ref().map(|m| m.pinned).unwrap_or(false);
                self.set_active_note_frontmatter("pinned", if pinned { None } else { Some("true") });
            }
            HitRegion::FmtLockBtn => self.open_lock_modal(),
            HitRegion::FmtSourceBtn => self.toggle_source_mode(),
            // Folders & Notes Sidebars
            HitRegion::VaultNewNote => {
                self.ui.vault.gallery_mode = false;
                self.create_new_vault_note();
            }
            HitRegion::VaultImportPdf => self.dialog_import_pdf(),
            HitRegion::VaultGalleryToggle => {
                self.ui.vault.gallery_mode = !self.ui.vault.gallery_mode;
                self.ui.vault.workspace_scroll = 0.0;
                self.painter.invalidate_cache();
                self.request_redraw();
            }
            HitRegion::VaultNavView(v) => {
                self.ui.vault.view = v;
                if v != VaultView::Folder { self.ui.vault.active_folder = None; }
                self.ui.vault.tag_filter = None;
                self.ui.vault.drawer_scroll = 0.0;
                self.ui.vault.workspace_scroll = 0.0;
                self.ui.vault.search_focused = false;
                self.ui.vault.task_input_focused = false;
                let _ = self.refresh_vault(true);
                self.painter.invalidate_cache();
                self.request_redraw();
            }
            HitRegion::VaultFolderRow(i) => {
                if let Some(f) = self.ui.vault.folders.get(i).cloned() {
                    self.ui.vault.view = VaultView::Folder;
                    self.ui.vault.active_folder = Some(f.rel_path);
                    self.ui.vault.tag_filter = None;
                    self.ui.vault.drawer_scroll = 0.0;
                    let _ = self.refresh_vault(false);
                    self.request_redraw();
                }
            }
            HitRegion::VaultFolderNew => self.open_new_folder_modal(),
            HitRegion::VaultFolderRename(i) => {
                if let Some(f) = self.ui.vault.folders.get(i).cloned() {
                    self.ui.vault.rename_target_folder = Some(f.rel_path);
                    self.ui.overlay = OverlayKind::RenameFolder;
                    self.ui.overlay_input = f.name;
                    self.request_redraw();
                }
            }
            HitRegion::VaultFolderDelete(i) => {
                if let Some(f) = self.ui.vault.folders.get(i).cloned() {
                    if self.vault.delete_folder(&f.rel_path).is_ok() {
                        let del_dir = self.vault.vault_root.join(f.rel_path.replace('/', "\\"));
                        self.detach_or_close_deleted_tabs(&del_dir, true);
                        if self.ui.vault.active_folder.as_deref() == Some(f.rel_path.as_str()) {
                            self.ui.vault.view = VaultView::AllNotes;
                            self.ui.vault.active_folder = None;
                        }
                        let _ = self.refresh_vault(false);
                        self.show_toast("Folder moved to Trash");
                    }
                }
            }
            HitRegion::VaultEmptyTrash => {
                if let Ok(n) = self.vault.empty_trash() {
                    let trash_dir = self.vault.vault_root.join(".trash");
                    self.detach_or_close_deleted_tabs(&trash_dir, true);
                    let _ = self.refresh_vault(false);
                    self.show_toast(format!("Emptied {n} notes"));
                }
            }
            HitRegion::VaultSearchBox => { self.ui.vault.search_focused = true; self.ui.vault.task_input_focused = false; self.request_redraw(); }
            HitRegion::VaultSearchClear => { self.ui.vault.search_query.clear(); let _ = self.refresh_vault(false); self.request_redraw(); }
            HitRegion::VaultTaskInput => { self.ui.vault.task_input_focused = true; self.ui.vault.search_focused = false; self.request_redraw(); }
            HitRegion::VaultTagChip(idx) => {
                if let Some((tag, _)) = self.ui.vault.tags.get(idx) {
                    let clicked = tag.clone();
                    if self.ui.vault.tag_filter.as_deref() == Some(clicked.as_str()) {
                        self.ui.vault.tag_filter = None;
                    } else {
                        self.ui.vault.tag_filter = Some(clicked);
                    }
                    self.ui.vault.drawer_scroll = 0.0;
                    let _ = self.refresh_vault(false);
                    self.request_redraw();
                }
            }
            HitRegion::VaultCard(idx) => {
                if let Some(n) = self.ui.vault.notes.get(idx).cloned() {
                    self.ui.vault.gallery_mode = false;
                    self.open_vault_note(&n.abs_path);
                }
            }
            HitRegion::VaultCardPin(idx) => {
                if let Some(n) = self.ui.vault.notes.get(idx).cloned() {
                    let val = if n.pinned { None } else { Some("true") };
                    let _ = self.vault.set_note_meta(&n.abs_path, "pinned", val);
                    self.sync_open_tab_from_disk(&n.abs_path);
                    let _ = self.refresh_vault(false);
                    self.request_redraw();
                }
            }
            HitRegion::VaultCardTrash(idx) => {
                if let Some(n) = self.ui.vault.notes.get(idx).cloned() {
                    if n.trashed {
                        if let Ok(restored_p) = self.vault.restore_note(&n.abs_path) {
                            if let Some(ti) = self.tabs.iter().position(|t| t.path.as_deref().is_some_and(|p| paths_eq_ci(p, &n.abs_path))) {
                                self.rebind_open_tab_path(ti, restored_p);
                            }
                            self.show_toast("Restored");
                        }
                    } else if self.vault.trash_note(&n.abs_path).is_ok() {
                        self.detach_or_close_deleted_tabs(&n.abs_path, false);
                        self.show_toast("Moved to Trash");
                    }
                    let _ = self.refresh_vault(false);
                    self.sync_window_title();
                    self.request_redraw();
                }
            }
            HitRegion::VaultTaskToggle(idx) => {
                if let Some(t) = self.ui.vault.tasks.get(idx).cloned() {
                    if let Some(ti) = self.tabs.iter().position(|tab| tab.path.as_deref().is_some_and(|p| paths_eq_ci(p, &t.abs_path))) {
                        if self.tabs[ti].read_only {
                            self.show_toast("Note is locked / read-only");
                            return;
                        }
                        if let Some(new_done) = toggle_task_line(&mut self.tabs[ti].engine, t.line_num) {
                            let cur = self.tabs[ti].cursor.min(self.tabs[ti].engine.len_bytes());
                            self.tabs[ti].cursor = cur;
                            self.tabs[ti].anchor = cur;
                            self.tabs[ti].revision += 1;
                            let snap = self.tabs[ti].engine.clone();
                            self.tabs[ti].history.record(snap, cur, cur, "Toggle Task", CoalesceKind::None);
                            self.save_tab_to_path(ti, &t.abs_path);
                            self.show_toast(if new_done { "Completed" } else { "Reopened" });
                        }
                    } else if self.vault.toggle_task(&t.abs_path, t.line_num).is_ok() {
                        self.sync_open_tab_from_disk(&t.abs_path);
                    }
                    let _ = self.refresh_vault(false);
                    self.painter.invalidate_cache();
                    self.request_redraw();
                }
            }
            HitRegion::VaultTaskOpen(idx) => {
                if let Some(t) = self.ui.vault.tasks.get(idx).cloned() {
                    self.ui.vault.view = VaultView::AllNotes;
                    self.open_path(&t.abs_path, true, Some(t.line_num + 1));
                }
            }
            // Sketchpad modal
            HitRegion::VaultInkCanvas => {
                let (_, _, _, _, cx, cy, cw, ch) = ScreenPainter::sketch_modal_bounds(self.ui.width, self.ui.height);
                unsafe { SetCapture(self.hwnd); }
                self.ui.vault.ink.begin_stroke((click_x - cx).clamp(0.0, cw), (click_y - cy).clamp(0.0, ch));
                self.request_redraw();
            }
            HitRegion::VaultInkColorToggle => {
                self.ui.vault.ink.show_color_studio = !self.ui.vault.ink.show_color_studio;
                self.request_redraw();
            }
            HitRegion::VaultInkSvSquare => {
                self.ink_drag_mode = 3;
                unsafe { SetCapture(self.hwnd); }
                self.update_sketch_drag(click_x, click_y);
            }
            HitRegion::VaultInkHueBar => {
                self.ink_drag_mode = 4;
                unsafe { SetCapture(self.hwnd); }
                self.update_sketch_drag(click_x, click_y);
            }
            HitRegion::VaultInkSizeSlider => {
                self.ink_drag_mode = 1;
                unsafe { SetCapture(self.hwnd); }
                self.update_sketch_drag(click_x, click_y);
            }
            HitRegion::VaultInkOpacitySlider => {
                self.ink_drag_mode = 2;
                unsafe { SetCapture(self.hwnd); }
                self.update_sketch_drag(click_x, click_y);
            }
            HitRegion::VaultInkSpectrum => {
                self.ink_drag_mode = 5;
                unsafe { SetCapture(self.hwnd); }
                self.update_sketch_drag(click_x, click_y);
            }
            HitRegion::VaultInkTool(t) => {
                self.ui.vault.ink.tool = match t {
                    1 => InkTool::Fountain,
                    2 => InkTool::Pencil,
                    3 => InkTool::Brush,
                    4 => InkTool::Highlighter,
                    5 => InkTool::Eraser,
                    6 => InkTool::Lasso,
                    _ => InkTool::Pen,
                };
                self.request_redraw();
            }
            HitRegion::VaultInkSelectionDelete => {
                self.ui.vault.ink.delete_selected();
                self.request_redraw();
            }
            HitRegion::VaultInkShapeToggle => {
                self.ui.vault.ink.auto_shape = !self.ui.vault.ink.auto_shape;
                self.request_redraw();
            }
            HitRegion::VaultInkRecentColor(ri) => {
                if let Some(rgb) = self.ui.vault.ink.recent_colors.get(ri).copied() {
                    self.ui.vault.ink.set_color_rgb(rgb);
                    if self.ui.vault.ink.tool == InkTool::Eraser { self.ui.vault.ink.tool = InkTool::Pen; }
                    self.request_redraw();
                }
            }
            HitRegion::VaultInkColor(ci) => {
                if let Some(&rgb) = INK_PALETTE.get(ci) {
                    self.ui.vault.ink.set_color_rgb(rgb);
                    if self.ui.vault.ink.tool == InkTool::Eraser { self.ui.vault.ink.tool = InkTool::Pen; }
                    self.request_redraw();
                }
            }
            HitRegion::VaultInkPaper => {
                self.ui.vault.ink.paper = match self.ui.vault.ink.paper {
                    PaperStyle::DotGrid => PaperStyle::Ruled,
                    PaperStyle::Ruled => PaperStyle::WideRuled,
                    PaperStyle::WideRuled => PaperStyle::Grid,
                    PaperStyle::Grid => PaperStyle::Cornell,
                    PaperStyle::Cornell => PaperStyle::Todo,
                    PaperStyle::Todo => PaperStyle::Music,
                    PaperStyle::Music => PaperStyle::Blank,
                    PaperStyle::Blank => PaperStyle::DotGrid,
                };
                self.request_redraw();
            }
            HitRegion::VaultInkUndo => { self.ui.vault.ink.undo(); self.request_redraw(); }
            HitRegion::VaultInkRedo => { self.ui.vault.ink.redo(); self.request_redraw(); }
            HitRegion::VaultInkClear => { self.ui.vault.ink.clear(); self.request_redraw(); }
            HitRegion::VaultInkCancel => {
                self.ui.overlay = OverlayKind::None;
                self.ui.vault.ink.show_color_studio = false;
                self.ui.vault.editing_sketch_path = None;
                self.request_redraw();
            }
            HitRegion::VaultInkEmbed => {
                if let Some(existing_p) = self.ui.vault.editing_sketch_path.take() {
                    let json = slate_core::encode_ink_json(&self.ui.vault.ink.strokes);
                    let _ = std::fs::write(&existing_p, json);
                    self.painter.invalidate_sketch_cache(&existing_p);
                    self.ui.overlay = OverlayKind::None;
                    self.ui.vault.ink.show_color_studio = false;
                    self.ui.vault.ink.clear();
                    self.painter.invalidate_cache();
                    self.show_toast("Sketch updated");
                } else if !self.ui.vault.ink.strokes.is_empty() {
                    if let Ok((_p, rel)) = self.ui.vault.ink.save_to_vault_assets(&self.vault.vault_root) {
                        self.ui.vault.ink.clear();
                        self.ui.vault.ink.show_color_studio = false;
                        self.ui.overlay = OverlayKind::None;
                        self.insert_media_markdown(&format!("![sketch]({rel})"));
                        self.show_toast("Sketch inserted");
                    }
                } else {
                    self.ui.overlay = OverlayKind::None;
                    self.ui.vault.ink.show_color_studio = false;
                    self.request_redraw();
                }
            }
            // Lightbox actions
            HitRegion::LightboxCopy => {
                if let Some(ref p) = self.ui.vault.lightbox_path {
                    if clipboard_copy_image_file(self.hwnd, p).is_ok() { self.show_toast("Image copied"); }
                }
            }
            HitRegion::LightboxSave => {
                if let Some(ref src) = self.ui.vault.lightbox_path.clone() {
                    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("photo");
                    if let Some(dst) = self.dialog_save_png_path(stem) {
                        if crate::media_store::save_image_as_png(src, &dst).is_ok() {
                            self.show_toast("Saved image");
                        }
                    }
                }
            }
            HitRegion::LightboxCropToggle => {
                self.ui.lightbox_crop_mode = !self.ui.lightbox_crop_mode;
                self.ui.lightbox_crop = [0.08, 0.08, 0.92, 0.92];
                self.request_redraw();
            }
            HitRegion::LightboxCropReset => {
                self.ui.lightbox_crop = [0.05, 0.05, 0.95, 0.95];
                self.request_redraw();
            }
            HitRegion::LightboxCropApply => {
                let mut cropped_done = false;
                if let (Some(li), Some(src_path)) = (self.ui.lightbox_line, self.ui.vault.lightbox_path.clone()) {
                    if let Ok((dst, rel)) = crate::media_store::crop_image_file_dedup(&self.vault.vault_root, &src_path, self.ui.lightbox_crop) {
                        let idx = self.editing_tab_idx();
                        if li < self.tabs[idx].engine.line_count() && !self.tabs[idx].read_only {
                            let lt = self.tabs[idx].engine.line_text(li);
                            if let Some((alt_raw, _)) = parse_media_embed(lt.trim()) {
                                let attrs = parse_media_attrs(alt_raw);
                                let new_line = format_media_embed(&attrs, &rel);
                                let ls = self.tabs[idx].engine.line_start_byte(li);
                                let le = self.tabs[idx].engine.line_end_byte(li, false);
                                let after = self.tabs[idx].engine.replace(ls, le, &new_line);
                                self.tabs[idx].cursor = after;
                                self.tabs[idx].anchor = after;
                                self.tabs[idx].revision += 1;
                                let snap = self.tabs[idx].engine.clone();
                                self.tabs[idx].history.record(snap, after, after, "Crop Image", CoalesceKind::None);
                                self.ui.vault.lightbox_path = Some(dst);
                                self.ui.lightbox_crop_mode = false;
                                self.painter.invalidate_cache();
                                self.arm_wal_timer();
                                cropped_done = true;
                            }
                        }
                    }
                }
                self.show_toast(if cropped_done { "Image cropped" } else { "Could not crop image" });
                self.request_redraw();
            }
            HitRegion::OverlayBody if self.ui.overlay == OverlayKind::ImageLightbox && self.ui.lightbox_crop_mode => {
                if let Some(ref lp) = self.ui.vault.lightbox_path {
                    if let Ok((_, iw, ih)) = crate::media_store::decode_image_pbgra(lp) {
                        let [dx, dy, dw, dh] = ScreenPainter::lightbox_image_rect(iw, ih, self.ui.width, self.ui.height);
                        self.lightbox_crop_drag = Some((click_x, click_y, dx, dy, dw, dh));
                        unsafe { SetCapture(self.hwnd); }
                    }
                }
            }
            HitRegion::ModalCancel => {
                self.ui.overlay = OverlayKind::None;
                self.ui.overlay_input.clear();
                self.ui.editing_caption_line = None;
                self.ui.vault.pending_unlock_path = None;
                self.request_redraw();
            }
            HitRegion::SplitPaneClose => {
                if self.ui.split_mode != SplitMode::None {
                    self.toggle_split();
                }
            }
            HitRegion::SplitPaneFocus => {
                if self.ui.split_mode != SplitMode::None {
                    self.ui.focused_pane = 1;
                    self.request_redraw();
                }
            }
            HitRegion::LightboxClose => {
                self.ui.overlay = OverlayKind::None;
                self.ui.vault.lightbox_path = None;
                self.ui.lightbox_line = None;
                self.ui.lightbox_crop_mode = false;
                self.lightbox_crop_drag = None;
                self.request_redraw();
            }
            HitRegion::PopupRow(idx) => self.apply_inline_popup(idx),
            HitRegion::QuickCaptureTodoToggle => { self.ui.vault.quick_capture_todo = !self.ui.vault.quick_capture_todo; self.request_redraw(); }
            HitRegion::QuickCaptureSubmit => self.submit_modal_input(),
            HitRegion::PdfCustomColor
            | HitRegion::PdfPickerSwatch(_)
            | HitRegion::PdfRecentColor(_)
            | HitRegion::PdfSvSquare
            | HitRegion::PdfHueBar
            | HitRegion::PdfOpacityBar => self.handle_pdf_action(hit, click_x, click_y),
            _ => {}
        }
    }

    fn rebind_open_tab_path(&mut self, idx: usize, new_path: PathBuf) {
        if idx >= self.tabs.len() { return; }
        let old_id = self.tabs[idx].doc_id.clone();
        SafetyLog::clear(&self.paths.recovery_path_for_id(&old_id));
        let clean_path = strip_verbatim(new_path);
        let tab = &mut self.tabs[idx];
        tab.doc_id = AppPaths::doc_id_for_path(&clean_path);
        tab.disk_stamp = file_stamp(&clean_path);
        if let Some(ref mut pdf) = tab.pdf {
            pdf.path = clean_path.clone();
        }
        tab.path = Some(clean_path);
        tab.history.mark_saved();
        tab.disk_conflict = false;
        tab.refresh_title();
    }

    fn detach_or_close_deleted_tabs(&mut self, target: &Path, is_dir: bool) {
        let tgt_norm = target.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
        let tgt_prefix = if tgt_norm.ends_with('\\') { tgt_norm.clone() } else { format!("{tgt_norm}\\") };
        let mut i = self.tabs.len();
        while i > 0 {
            i -= 1;
            let matches = self.tabs[i].path.as_ref().is_some_and(|p| {
                let p_norm = p.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
                if is_dir {
                    p_norm == tgt_norm || p_norm.starts_with(&tgt_prefix)
                } else {
                    p_norm == tgt_norm
                }
            });
            if !matches { continue; }
            let old_id = self.tabs[i].doc_id.clone();
            SafetyLog::clear(&self.paths.recovery_path_for_id(&old_id));
            if self.tabs[i].is_dirty() {
                let new_id = AppPaths::new_untitled_id(self.untitled_seq);
                self.untitled_seq += 1;
                let tab = &mut self.tabs[i];
                tab.path = None;
                tab.disk_stamp = None;
                tab.disk_conflict = false;
                tab.doc_id = new_id;
                tab.refresh_title();
            } else {
                self.close_tab(i);
            }
        }
        self.sync_window_title();
    }

    fn sync_open_tab_from_disk(&mut self, path: &Path) {
        if let Some(idx) = self.tabs.iter().position(|t| t.path.as_deref().is_some_and(|p| paths_eq_ci(p, path))) {
            if !self.tabs[idx].is_dirty() {
                if let Ok(loaded) = load_file(path) {
                    let tab = &mut self.tabs[idx];
                    tab.engine = loaded.engine;
                    tab.has_bom = loaded.has_bom;
                    tab.disk_stamp = loaded.stamp;
                    tab.cursor = tab.cursor.min(tab.engine.len_bytes());
                    tab.anchor = tab.cursor;
                    tab.history = HistoryTree::new(tab.engine.clone(), tab.cursor);
                    tab.revision += 1;
                    self.painter.invalidate_cache();
                }
            }
        }
    }

    fn toggle_markdown_checkbox_at_line(&mut self, line_idx: usize) {
        let idx = self.editing_tab_idx();
        if !self.tabs[idx].is_markdown || self.tabs[idx].read_only || self.tabs[idx].pdf.is_some() { return; }
        let Some(new_done) = toggle_task_line(&mut self.tabs[idx].engine, line_idx) else { return };
        let cur = self.tabs[idx].cursor.min(self.tabs[idx].engine.len_bytes());
        self.tabs[idx].cursor = cur;
        self.tabs[idx].anchor = cur;
        self.tabs[idx].revision += 1;
        let snap = self.tabs[idx].engine.clone();
        self.tabs[idx].history.record(snap, cur, cur, "Toggle Task", CoalesceKind::None);
        self.painter.invalidate_cache();
        self.arm_wal_timer();
        if !self.tabs[idx].disk_conflict {
            if let Some(p) = self.tabs[idx].path.clone() {
                if p.starts_with(&self.vault.vault_root) { let _ = self.save_tab_to_path(idx, &p); }
            }
        }
        self.show_toast(if new_done { "Completed" } else { "Reopened" });
        self.request_redraw();
    }

    fn handle_markdown_checkbox_click(&mut self, pos: usize) -> bool {
        let idx = self.editing_tab_idx();
        if !self.tabs[idx].is_markdown || self.tabs[idx].read_only { return false; }
        let (line_idx, col_b) = self.tabs[idx].engine.byte_to_line_col(pos);
        let lt = self.tabs[idx].engine.line_text(line_idx);
        let Some((bracket_rel, _)) = parse_task_prefix(&lt) else { return false };
        if col_b > bracket_rel + 4 { return false; }
        self.toggle_markdown_checkbox_at_line(line_idx);
        true
    }

    fn handle_wikilink_ctrl_click(&mut self, pos: usize) -> bool {
        let tab = self.active_tab();
        if !tab.is_markdown { return false; }
        let (line_idx, col_b) = tab.engine.byte_to_line_col(pos);
        let lt = tab.engine.line_text(line_idx);
        let mut c_col = col_b.min(lt.len());
        while c_col > 0 && !lt.is_char_boundary(c_col) {
            c_col -= 1;
        }
        let before = &lt[..c_col];
        let after = &lt[c_col..];
        let Some(open_rel) = before.rfind("[[") else { return false };
        if before[open_rel + 2..].contains("]]") { return false; }
        let Some(close_rel) = after.find("]]") else { return false };
        let inner = format!("{}{}", &before[open_rel + 2..], &after[..close_rel]);
        let target = inner.split('|').next().unwrap_or(&inner).split('#').next().unwrap_or(&inner).trim();
        if target.is_empty() { return false; }
        if let Some(existing) = self.vault.resolve_wikilink(target) {
            self.open_vault_note(&existing);
        } else if let Ok(created) = self.vault.create_note(target, "", None, CardColor::None, &[]) {
            let _ = self.refresh_vault(true);
            self.open_vault_note(&created);
        }
        true
    }

    fn inline_popup_count(&self) -> usize {
        match self.ui.popup.kind {
            EditorPopupKind::None => 0,
            EditorPopupKind::Slash => filter_slash_options(&self.ui.popup.query).len().min(8),
            EditorPopupKind::WikiLink => filter_wikilinks(&self.ui).len().min(8),
        }
    }

    fn update_inline_popup(&mut self) {
        let idx = self.editing_tab_idx();
        if !self.tabs[idx].is_markdown || !self.tabs[idx].extra_carets.is_empty() || self.ui.overlay != OverlayKind::None {
            self.ui.popup.kind = EditorPopupKind::None;
            return;
        }
        let (line_idx, col_b, cursor) = {
            let t = &self.tabs[idx];
            let (l, c) = t.engine.byte_to_line_col(t.cursor);
            (l, c, t.cursor)
        };
        let ls = self.tabs[idx].engine.line_start_byte(line_idx);
        let lt = self.tabs[idx].engine.line_text(line_idx);
        let prefix = &lt[..col_b.min(lt.len())];

        let mut next_kind = EditorPopupKind::None;
        let mut next_trigger = 0usize;
        let mut next_query = String::new();

        if let Some(open) = prefix.rfind("[[") {
            let q = &prefix[open + 2..];
            if !q.contains("]]") && q.len() <= 36 {
                next_kind = EditorPopupKind::WikiLink;
                next_trigger = ls + open;
                next_query = q.to_owned();
            }
        }
        if next_kind == EditorPopupKind::None {
            if let Some(slash_pos) = prefix.rfind('/') {
                let before_slash = &prefix[..slash_pos];
                let q = &prefix[slash_pos + 1..];
                if (before_slash.trim().is_empty() || before_slash.ends_with(' ')) && q.len() <= 16 && !q.chars().any(char::is_whitespace) {
                    next_kind = EditorPopupKind::Slash;
                    next_trigger = ls + slash_pos;
                    next_query = q.to_owned();
                }
            }
        }
        if next_kind == EditorPopupKind::None { self.ui.popup.kind = EditorPopupKind::None; return; }
        if next_kind == EditorPopupKind::WikiLink && self.ui.popup.links.is_empty() && self.vault.vault_root.exists() {
            let _ = self.vault.sync_vault(false);
            self.ui.popup.links = self.vault.list_note_titles();
        }

        let m = self.painter.last_metrics;
        let split_sec = self.ui.split_mode == SplitMode::SideBySide && self.ui.focused_pane == 1;
        let pane_rect = if split_sec { m.secondary.unwrap_or(m.primary) } else { m.primary };
        let rich = self.ui.focused_pane == 0 && self.is_rich_active();
        let (ax, ay) = if rich {
            let scroll_px = self.tabs[idx].scroll_px as f32;
            let (cx, cy, ch) = self.painter.caret_pos_in_rich_doc(&self.tabs[idx], cursor, &self.ui, &self.vault.vault_root);
            (cx, pane_rect.y + cy - scroll_px + ch)
        } else {
            let cx = self.painter.caret_visual_x(&self.tabs[idx], cursor, &self.ui, &self.vault.vault_root);
            let t = &self.tabs[idx];
            let vrow = t.display.logical_to_visual_row(line_idx);
            (pane_rect.text_x + cx - if self.ui.word_wrap { 0.0 } else { t.scroll_x }, pane_rect.y + 12.0 + ((vrow as f64 - t.scroll_line) as f32 + 1.0) * m.line_h)
        };
        if self.ui.popup.kind != next_kind || self.ui.popup.query != next_query { self.ui.popup.selected = 0; }
        self.ui.popup.kind = next_kind;
        self.ui.popup.trigger_byte = next_trigger;
        self.ui.popup.query = next_query;
        self.ui.popup.anchor_x = ax;
        self.ui.popup.anchor_y = ay;
    }

    fn apply_inline_popup(&mut self, slot: usize) {
        let kind = self.ui.popup.kind;
        if kind == EditorPopupKind::None { return; }
        let trigger = self.ui.popup.trigger_byte;
        let mut trigger_photo = false;
        let mut trigger_sketch = false;
        let mut trigger_voice = false;
        let replacement: Option<String> = match kind {
            EditorPopupKind::Slash => {
                let opts = filter_slash_options(&self.ui.popup.query);
                opts.get(slot).and_then(|(_, opt)| match opt.id {
                    "h1" => Some("# ".to_owned()),
                    "h2" => Some("## ".to_owned()),
                    "task" => Some("- [ ] ".to_owned()),
                    "bullet" => Some("- ".to_owned()),
                    "numbered" | "num" => Some("1. ".to_owned()),
                    "table" => Some(slate_core::commands::TABLE_TEMPLATE_3X3.to_owned()),
                    "quote" => Some("> ".to_owned()),
                    "highlight" => Some("==highlight==".to_owned()),
                    "code" => Some("```\n\n```".to_owned()),
                    "callout" => Some("> [!NOTE] ".to_owned()),
                    "divider" => Some("---\n".to_owned()),
                    "meeting" | "tpl_meeting" => {
                        let (y, m, d, _, _) = local_now_parts();
                        Some(slate_core::meeting_template(&format!("{y:04}-{m:02}-{d:02}")))
                    }
                    "brief" | "tpl_brief" => Some(slate_core::project_brief_template()),
                    "today" => {
                        let (y, m, d, _, _) = local_now_parts();
                        Some(format!("{y:04}-{m:02}-{d:02}"))
                    }
                    "image" => { trigger_photo = true; Some(String::new()) }
                    "sketch" => { trigger_sketch = true; Some(String::new()) }
                    "voice" => { trigger_voice = true; Some(String::new()) }
                    "wikilink" => Some("[[".to_owned()),
                    _ => Some(String::new()),
                })
            }
            EditorPopupKind::WikiLink => {
                let links = filter_wikilinks(&self.ui);
                links.get(slot).map(|(title, _)| format!("[[{title}]]"))
            }
            EditorPopupKind::None => None,
        };
        let Some(rep) = replacement else { self.ui.popup.kind = EditorPopupKind::None; return; };
        let tab = self.active_tab_mut();
        let cur = tab.cursor;
        if trigger <= cur && cur <= tab.engine.len_bytes() {
            let end = tab.engine.replace(trigger, cur, &rep);
            tab.cursor = end;
            tab.anchor = end;
            tab.revision += 1;
            let snap = tab.engine.clone();
            tab.history.record(snap, end, end, "Insert Block", CoalesceKind::None);
        }
        self.ui.popup.kind = EditorPopupKind::None;
        if rep == "[[" { self.update_inline_popup(); }
        self.ensure_caret_visible();
        self.arm_wal_timer();
        self.sync_window_title();
        self.request_redraw();
        if trigger_photo { self.dialog_pick_image(); }
        if trigger_sketch { self.run_command("open_sketch"); }
        if trigger_voice { self.toggle_voice_memo(); }
    }

    fn submit_inline_task(&mut self) {
        let txt = self.ui.vault.task_input.trim().to_owned();
        if txt.is_empty() { return; }
        let payload = if txt.starts_with("- [") || txt.to_ascii_lowercase().starts_with("todo:") { txt } else { format!("todo: {txt}") };
        if self.vault.quick_capture(&payload).is_ok() {
            self.ui.vault.task_input.clear();
            let _ = self.refresh_vault(true);
            self.show_toast("Task added");
        }
        self.request_redraw();
    }

    fn set_active_note_frontmatter(&mut self, key: &str, value: Option<&str>) {
        let idx = self.editing_tab_idx();
        let raw = self.tabs[idx].engine.slice_to_string(0, self.tabs[idx].engine.len_bytes());
        let updated = set_frontmatter_field(&raw, key, value);
        if updated != raw {
            let tab = &mut self.tabs[idx];
            tab.engine = TextEngine::from_text(&updated);
            tab.cursor = tab.cursor.min(tab.engine.len_bytes());
            tab.anchor = tab.cursor;
            tab.revision += 1;
            let snap = tab.engine.clone();
            tab.history.record(snap, tab.cursor, tab.anchor, "Update Note", CoalesceKind::None);
            if let Some(p) = tab.path.clone() {
                if p.starts_with(&self.vault.vault_root) { let _ = self.save_tab_to_path(idx, &p); }
            }
            self.painter.invalidate_cache();
            self.refresh_active_note_meta();
            if self.ui.vault.open { let _ = self.refresh_vault(false); }
            self.request_redraw();
        }
    }

    fn open_lock_modal(&mut self) {
        let idx = self.editing_tab_idx();
        let head = self.tabs[idx].engine.slice_to_string(0, self.tabs[idx].engine.len_bytes().min(4096));
        let is_enc = slate_core::is_encrypted_note_doc(&head);
        self.ui.vault.pending_unlock_path = self.tabs[idx].path.clone();
        self.ui.overlay = if is_enc { OverlayKind::UnlockNote } else { OverlayKind::LockNote };
        self.ui.overlay_input.clear();
        self.request_redraw();
    }

    fn submit_lock_note(&mut self) {
        let pw = self.ui.overlay_input.clone();
        self.ui.overlay = OverlayKind::None;
        self.ui.overlay_input.clear();
        if pw.is_empty() { return; }
        let idx = self.editing_tab_idx();
        let plain = self.tabs[idx].engine.slice_to_string(0, self.tabs[idx].engine.len_bytes());
        let title = self.tabs[idx].title.clone();
        match encrypt_note_markdown(&title, &plain, &pw) {
            Ok(env) => {
                let enc_eng = TextEngine::from_text(&env);
                if let Some(p) = self.tabs[idx].path.clone() {
                    if let Err(e) = save_atomic(&p, &enc_eng, false) {
                        self.show_toast(format!("Lock save failed: {e}"));
                        return;
                    }
                    SafetyLog::clear(&self.paths.recovery_path_for_id(&self.tabs[idx].doc_id));
                    self.tabs[idx].disk_stamp = file_stamp(&p);
                    self.tabs[idx].disk_conflict = false;
                    self.tabs[idx].log_dirty_pending = false;
                    self.tabs[idx].recovery_needs_rewrite = false;
                    if path_starts_with_ci(&p, &self.vault.vault_root) {
                        let _ = self.vault.reindex_file(&p);
                    }
                }
                let tab = &mut self.tabs[idx];
                tab.engine = enc_eng;
                tab.history = HistoryTree::new(tab.engine.clone(), 0);
                tab.display.unfold_all();
                tab.cursor = 0;
                tab.anchor = 0;
                tab.extra_carets.clear();
                tab.read_only = true;
                tab.revision += 1;
                if tab.path.is_none() {
                    tab.history.mark_unsaved();
                }
                let _ = self.refresh_vault(false);
                self.painter.invalidate_cache();
                self.refresh_active_note_meta();
                self.sync_window_title();
                self.show_toast("Note locked");
            }
            Err(e) => self.show_toast(e),
        }
    }

    fn submit_unlock_note(&mut self) {
        let pw = self.ui.overlay_input.clone();
        self.ui.overlay = OverlayKind::None;
        self.ui.overlay_input.clear();
        let path_opt = self.ui.vault.pending_unlock_path.take();
        if let Some(path) = path_opt {
            let Ok(raw) = std::fs::read_to_string(&path) else { self.show_toast("Could not read note"); return; };
            match decrypt_note_markdown(&raw, &pw) {
                Ok(plain) => {
                    let eng = TextEngine::from_text(&plain);
                    if save_atomic(&path, &eng, false).is_ok() {
                        self.open_vault_note(&path);
                        for tab in &mut self.tabs {
                            if tab.path.as_deref() == Some(path.as_path()) {
                                tab.read_only = false;
                            }
                        }
                        self.sync_open_tab_from_disk(&path);
                        let _ = self.refresh_vault(false);
                        self.refresh_active_note_meta();
                        self.sync_window_title();
                        self.show_toast("Note unlocked");
                    }
                }
                Err(_) => self.show_toast("Wrong password"),
            }
        } else {
            let idx = self.editing_tab_idx();
            let raw = self.tabs[idx].engine.slice_to_string(0, self.tabs[idx].engine.len_bytes());
            match decrypt_note_markdown(&raw, &pw) {
                Ok(plain) => {
                    let tab = &mut self.tabs[idx];
                    tab.engine = TextEngine::from_text(&plain);
                    tab.history = HistoryTree::new(tab.engine.clone(), 0);
                    tab.history.mark_unsaved();
                    tab.display.unfold_all();
                    tab.cursor = 0;
                    tab.anchor = 0;
                    tab.extra_carets.clear();
                    tab.read_only = false;
                    tab.revision += 1;
                    self.painter.invalidate_cache();
                    self.refresh_active_note_meta();
                    self.sync_window_title();
                    self.show_toast("Note unlocked (unsaved)");
                }
                Err(_) => self.show_toast("Wrong password"),
            }
        }
    }

    fn on_right_up(&mut self, x: f32, y: f32) {
        self.ui.popover = PopoverKind::None;
        let hit = self.painter.hit_test_chrome(x, y, self.ui.width, self.ui.height, &self.tabs, &self.ui, &self.vault.vault_root);
        match hit {
            HitRegion::DragBar
            | HitRegion::Tab(_)
            | HitRegion::TabClose(_)
            | HitRegion::VaultToggleBtn
            | HitRegion::VertTabsMenuBtn
            | HitRegion::VertTabsPin
            | HitRegion::VertTabsBg
            | HitRegion::TabScrollLeft
            | HitRegion::TabScrollRight => {
                let tab_opt = match hit {
                    HitRegion::Tab(i) | HitRegion::TabClose(i) => Some(i),
                    _ => None,
                };
                let items = if let Some(ti) = tab_opt {
                    let mut items = vec![
                        ContextMenuItem { action_id: "close_tab", label: "Close tab", shortcut: "Ctrl+W", danger: false },
                    ];
                    if self.tabs.len() > 1 {
                        items.push(ContextMenuItem { action_id: "close_others", label: "Close other tabs", shortcut: "", danger: false });
                    }
                    if ti > 0 {
                        items.push(ContextMenuItem {
                            action_id: "close_left",
                            label: if self.ui.vertical_tabs { "Close tabs above" } else { "Close tabs to the left" },
                            shortcut: "",
                            danger: false,
                        });
                    }
                    if ti + 1 < self.tabs.len() {
                        items.push(ContextMenuItem {
                            action_id: "close_right",
                            label: if self.ui.vertical_tabs { "Close tabs below" } else { "Close tabs to the right" },
                            shortcut: "",
                            danger: false,
                        });
                    }
                    items
                } else {
                    vec![
                        ContextMenuItem { action_id: "new_tab", label: "New tab", shortcut: "Ctrl+N", danger: false },
                        ContextMenuItem { action_id: "quick_capture", label: "Quick Note", shortcut: "Ctrl+Shift+N", danger: false },
                        ContextMenuItem { action_id: "toggle_split", label: if self.ui.split_mode == SplitMode::None { "Split view" } else { "Close split view" }, shortcut: "Ctrl+Alt+S", danger: false },
                        ContextMenuItem { action_id: "---", label: "", shortcut: "", danger: false },
                        ContextMenuItem {
                            action_id: "toggle_vtabs",
                            label: if self.ui.vertical_tabs { "Turn off vertical tabs" } else { "Turn on vertical tabs" },
                            shortcut: "Ctrl+Alt+V",
                            danger: false,
                        },
                        ContextMenuItem {
                            action_id: "toggle_vault",
                            label: if self.ui.vault.open { "Hide folders sidebar" } else { "Show folders sidebar" },
                            shortcut: "Ctrl+\\",
                            danger: false,
                        },
                        ContextMenuItem { action_id: "---", label: "", shortcut: "", danger: false },
                        ContextMenuItem { action_id: "toggle_source", label: "Toggle Source / Clean", shortcut: "Ctrl+Alt+M", danger: false },
                        ContextMenuItem { action_id: "cycle_theme", label: "Switch Theme", shortcut: "Ctrl+Shift+T", danger: false },
                        ContextMenuItem { action_id: "save", label: "Save", shortcut: "Ctrl+S", danger: false },
                    ]
                };
                self.ui.context_menu = ContextMenuState {
                    open: true,
                    x,
                    y,
                    kind: ContextMenuKind::TitleBar(tab_opt),
                    items,
                };
            }
            HitRegion::VaultCard(idx) | HitRegion::VaultCardPin(idx) | HitRegion::VaultCardTrash(idx) => {
                let Some(n) = self.ui.vault.notes.get(idx) else { return };
                let mut items = vec![
                    ContextMenuItem { action_id: "open", label: "Open Note", shortcut: "", danger: false },
                    ContextMenuItem { action_id: "pin", label: if n.pinned { "Unpin Note" } else { "Pin Note" }, shortcut: "", danger: false },
                    ContextMenuItem { action_id: "export_pdf", label: "Export as PDF…", shortcut: "", danger: false },
                    ContextMenuItem { action_id: "trash", label: if n.trashed { "Restore Note" } else { "Move to Trash" }, shortcut: "", danger: !n.trashed },
                ];
                if n.trashed {
                    items.push(ContextMenuItem {
                        action_id: "delete_perm",
                        label: "Delete Permanently",
                        shortcut: "",
                        danger: true,
                    });
                }
                self.ui.context_menu = ContextMenuState {
                    open: true,
                    x,
                    y,
                    kind: ContextMenuKind::NoteCard(idx),
                    items,
                };
            }
            HitRegion::VaultFolderRow(idx) | HitRegion::VaultFolderRename(idx) | HitRegion::VaultFolderDelete(idx) => {
                if idx >= self.ui.vault.folders.len() { return; }
                self.ui.context_menu = ContextMenuState {
                    open: true,
                    x,
                    y,
                    kind: ContextMenuKind::FolderRow(idx),
                    items: vec![
                        ContextMenuItem { action_id: "new_note", label: "New Note Here", shortcut: "", danger: false },
                        ContextMenuItem { action_id: "new_folder", label: "New Subfolder", shortcut: "", danger: false },
                        ContextMenuItem { action_id: "rename", label: "Rename Folder", shortcut: "", danger: false },
                        ContextMenuItem { action_id: "delete", label: "Delete Folder", shortcut: "", danger: true },
                    ],
                };
            }
            HitRegion::EditorPane(0) => {
                let mut img_line = None;
                let mut sketch_hit = None;
                let mut tbl_hit = None;
                if self.is_rich_active() {
                    let idx = self.editing_tab_idx();
                    match self.painter.hit_test_rich_doc(x, y, &self.tabs[idx], &self.ui, &self.vault.vault_root) {
                        Some(RichHitResult::Image { line_idx, .. }) | Some(RichHitResult::ImageCaptionClick { line_idx }) => {
                            self.ui.selected_media_line = Some(line_idx);
                            img_line = Some(line_idx);
                        }
                        Some(RichHitResult::Sketch { line_idx, path }) => {
                            self.ui.selected_media_line = Some(line_idx);
                            sketch_hit = Some((line_idx, path));
                        }
                        Some(RichHitResult::TextByte { byte_pos }) => {
                            let (li, col_b) = self.tabs[idx].engine.byte_to_line_col(byte_pos);
                            let lt = self.tabs[idx].engine.line_text(li);
                            if lt.trim_start().starts_with('|') {
                                let col_i = slate_core::unescaped_pipe_indices(&lt[..col_b.min(lt.len())]).len().saturating_sub(1);
                                tbl_hit = Some((li, col_i));
                            }
                        }
                        _ => {}
                    }
                }
                if let Some((s_line, s_path)) = sketch_hit {
                    self.ui.context_menu = ContextMenuState {
                        open: true,
                        x,
                        y,
                        kind: ContextMenuKind::SketchLine(s_line, s_path),
                        items: vec![
                            ContextMenuItem { action_id: "edit_sketch", label: "Edit Sketch", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "delete_sketch", label: "Delete Sketch", shortcut: "Del", danger: true },
                        ],
                    };
                } else if let Some(li) = img_line {
                    self.ui.context_menu = ContextMenuState {
                        open: true,
                        x,
                        y,
                        kind: ContextMenuKind::ImageLine(li),
                        items: vec![
                            ContextMenuItem { action_id: "caption", label: "Edit Caption…", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "crop_img", label: "Crop Image…", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "fullscreen", label: "Open Fullscreen", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "size_s", label: "Width: 25%", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "size_m", label: "Width: 50%", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "size_l", label: "Width: 75%", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "size_full", label: "Width: Full (100%)", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "align_left", label: "Align Left", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "align_center", label: "Align Center", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "align_right", label: "Align Right", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "ocr_img", label: "Copy Text (OCR)", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "copy_img", label: "Copy Image", shortcut: "Ctrl+C", danger: false },
                            ContextMenuItem { action_id: "save_img", label: "Save Image As…", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "delete_img", label: "Delete Image", shortcut: "Del", danger: true },
                        ],
                    };
                } else if let Some((ti, col_i)) = tbl_hit {
                    self.ui.context_menu = ContextMenuState {
                        open: true,
                        x,
                        y,
                        kind: ContextMenuKind::TableLine(ti, col_i),
                        items: vec![
                            ContextMenuItem { action_id: "add_row", label: "Insert Row Below", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "add_col", label: "Insert Column Right", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "del_row", label: "Delete Row", shortcut: "", danger: true },
                            ContextMenuItem { action_id: "del_col", label: "Delete Column", shortcut: "", danger: true },
                        ],
                    };
                } else {
                    let mut items = vec![
                        ContextMenuItem { action_id: "cut", label: "Cut", shortcut: "Ctrl+X", danger: false },
                        ContextMenuItem { action_id: "copy", label: "Copy", shortcut: "Ctrl+C", danger: false },
                        ContextMenuItem { action_id: "paste", label: "Paste", shortcut: "Ctrl+V", danger: false },
                    ];
                    if self.active_tab().has_selection() {
                        items.extend([
                            ContextMenuItem { action_id: "comment", label: "Toggle Comment", shortcut: "Ctrl+/", danger: false },
                            ContextMenuItem { action_id: "join_lines", label: "Join Lines", shortcut: "Ctrl+J", danger: false },
                            ContextMenuItem { action_id: "sort_asc", label: "Sort Lines (A-Z)", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "case_title", label: "Title Case", shortcut: "", danger: false },
                            ContextMenuItem { action_id: "case_upper", label: "UPPERCASE", shortcut: "", danger: false },
                        ]);
                    }
                    items.extend([
                        ContextMenuItem { action_id: "bold", label: "Bold", shortcut: "Ctrl+B", danger: false },
                        ContextMenuItem { action_id: "italic", label: "Italic", shortcut: "Ctrl+I", danger: false },
                        ContextMenuItem { action_id: "highlight", label: "Highlight", shortcut: "", danger: false },
                        ContextMenuItem { action_id: "table", label: "Insert Table…", shortcut: "", danger: false },
                        ContextMenuItem { action_id: "sticky", label: "Insert Sticky Note", shortcut: "", danger: false },
                        ContextMenuItem { action_id: "page_style", label: "Note Style (Blank / Ruled / Grid / Dots)", shortcut: "", danger: false },
                        ContextMenuItem { action_id: "export_pdf", label: "Export as PDF…", shortcut: "", danger: false },
                    ]);
                    self.ui.context_menu = ContextMenuState {
                        open: true,
                        x,
                        y,
                        kind: ContextMenuKind::Editor,
                        items,
                    };
                }
            }
            _ => {
                self.ui.context_menu.open = false;
            }
        }
        self.request_redraw();
    }

    fn apply_context_menu_row(&mut self, idx: usize) {
        let kind = self.ui.context_menu.kind.clone();
        let Some(item) = self.ui.context_menu.items.get(idx).copied() else { return };
        match kind {
            ContextMenuKind::NoteCard(card_i) => match item.action_id {
                "open" => self.handle_ui_action(HitRegion::VaultCard(card_i), 0.0, 0.0),
                "pin" => self.handle_ui_action(HitRegion::VaultCardPin(card_i), 0.0, 0.0),
                "export_pdf" => {
                    if let Some(n) = self.ui.vault.notes.get(card_i).cloned() {
                        self.open_vault_note(&n.abs_path);
                        self.export_active_to_pdf();
                    }
                }
                "trash" => self.handle_ui_action(HitRegion::VaultCardTrash(card_i), 0.0, 0.0),
                "delete_perm" => {
                    if let Some(n) = self.ui.vault.notes.get(card_i).cloned() {
                        match self.vault.delete_trashed_note(&n.abs_path) {
                            Ok(()) => {
                                self.detach_or_close_deleted_tabs(&n.abs_path, false);
                                let _ = self.refresh_vault(false);
                                self.sync_window_title();
                                self.show_toast("Deleted permanently");
                            }
                            Err(e) => self.show_toast(e),
                        }
                    }
                }
                _ => {}
            },
            ContextMenuKind::FolderRow(fi) => match item.action_id {
                "new_note" => {
                    if let Some(f) = self.ui.vault.folders.get(fi).cloned() {
                        self.ui.vault.view = VaultView::Folder;
                        self.ui.vault.active_folder = Some(f.rel_path);
                    }
                    self.create_new_vault_note();
                }
                "new_folder" => self.open_new_folder_modal(),
                "rename" => self.handle_ui_action(HitRegion::VaultFolderRename(fi), 0.0, 0.0),
                "delete" => self.handle_ui_action(HitRegion::VaultFolderDelete(fi), 0.0, 0.0),
                _ => {}
            },
            ContextMenuKind::ImageLine(li) => match item.action_id {
                "caption" => self.apply_image_action(li, ImageAction::EditCaption),
                "crop_img" => self.apply_image_action(li, ImageAction::Crop),
                "fullscreen" => self.apply_image_action(li, ImageAction::OpenFullscreen),
                "size_s" => self.apply_image_action(li, ImageAction::Small),
                "size_m" => self.apply_image_action(li, ImageAction::Medium),
                "size_l" => self.apply_image_action(li, ImageAction::Large),
                "size_full" => self.apply_image_action(li, ImageAction::Full),
                "align_left" => self.apply_image_action(li, ImageAction::AlignLeft),
                "align_center" => self.apply_image_action(li, ImageAction::AlignCenter),
                "align_right" => self.apply_image_action(li, ImageAction::AlignRight),
                "ocr_img" => self.apply_image_action(li, ImageAction::Ocr),
                "copy_img" => self.apply_image_action(li, ImageAction::Copy),
                "save_img" => self.apply_image_action(li, ImageAction::SaveAs),
                "delete_img" => self.apply_image_action(li, ImageAction::Delete),
                _ => {}
            },
            ContextMenuKind::SketchLine(li, path) => match item.action_id {
                "edit_sketch" => {
                    if path.exists() {
                        let paper = self.ui.vault.ink.paper;
                        self.ui.vault.ink.load_fresh(load_ink_strokes(&path), paper);
                        self.ui.vault.editing_sketch_path = Some(path);
                        self.ui.overlay = OverlayKind::SketchModal;
                        self.request_redraw();
                    }
                }
                "delete_sketch" => self.delete_media_line(li),
                _ => {}
            },
            ContextMenuKind::TableLine(li, col_i) => {
                self.modify_table_at_line(li, col_i, item.action_id);
            }
            ContextMenuKind::TitleBar(tab_opt) => match item.action_id {
                "new_tab" => self.new_tab(false),
                "quick_capture" => self.open_quick_capture_from_hotkey(),
                "toggle_split" => self.toggle_split(),
                "close_tab" => self.close_tab(tab_opt.unwrap_or(self.ui.active_tab)),
                "close_others" => self.close_other_tabs(tab_opt.unwrap_or(self.ui.active_tab)),
                "close_left" => self.close_tabs_left(tab_opt.unwrap_or(self.ui.active_tab)),
                "close_right" => { self.close_tabs_right(tab_opt.unwrap_or(self.ui.active_tab)); },
                "toggle_vtabs" => self.toggle_vertical_tabs(),
                "toggle_vault" => self.toggle_vault(),
                "toggle_source" => self.toggle_source_mode(),
                "cycle_theme" => self.set_theme(self.theme_kind.next()),
                "save" => { self.save_active(); }
                _ => {}
            },
            ContextMenuKind::Editor => match item.action_id {
                "cut" => self.cut_selection(),
                "copy" => self.copy_selection(),
                "paste" => self.paste_clipboard(),
                "comment" => self.toggle_comment(),
                "join_lines" => self.join_selected_lines(),
                "sort_asc" => self.sort_selected_lines(false),
                "case_title" => self.transform_selected_case(CaseTransform::Title),
                "case_upper" => self.transform_selected_case(CaseTransform::Upper),
                "bold" => self.toggle_inline_wrap("**"),
                "italic" => self.toggle_inline_wrap("*"),
                "highlight" => self.toggle_inline_wrap("=="),
                "table" => {
                    self.ui.popover = PopoverKind::TablePicker;
                    self.request_redraw();
                }
                "sticky" => self.run_command("sticky_note"),
                "page_style" => self.run_command("page_style"),
                "export_pdf" => self.export_active_to_pdf(),
                _ => {}
            },
            ContextMenuKind::None => {}
        }
    }

    fn handle_link_ctrl_click(&mut self, pos: usize) -> bool {
        let tab = self.active_tab();
        if !tab.is_markdown { return false; }
        let (line_idx, col_b) = tab.engine.byte_to_line_col(pos);
        let line_str = tab.engine.line_text(line_idx);
        if let Some(link) = rich_link_at_line_byte(&line_str, col_b) {
            if let Some(target) = link.strip_prefix("wiki:") {
                if let Some(existing) = self.vault.resolve_wikilink(target) {
                    self.open_vault_note(&existing);
                } else if let Ok(created) = self.vault.create_note(target, "", None, CardColor::None, &[]) {
                    let _ = self.refresh_vault(true);
                    self.open_vault_note(&created);
                }
                return true;
            }
            if link.starts_with("https://") || link.starts_with("http://") {
                let wurl = to_wide_str(&link);
                unsafe {
                    ShellExecuteW(
                        Some(self.hwnd),
                        w!("open"),
                        PCWSTR(wurl.as_ptr()),
                        PCWSTR::null(),
                        PCWSTR::null(),
                        SW_SHOWNORMAL,
                    );
                }
                self.show_toast("Opened link");
                return true;
            }
        }
        self.handle_wikilink_ctrl_click(pos)
    }

    fn commit_image_attrs(
        &mut self,
        line_idx: usize,
        new_width: Option<u32>,
        new_align: Option<MediaAlign>,
    ) {
        let idx = self.editing_tab_idx();
        if line_idx >= self.tabs[idx].engine.line_count() || self.tabs[idx].read_only || self.tabs[idx].pdf.is_some() { return; }
        let raw = self.tabs[idx].engine.line_text(line_idx);
        let Some((alt_raw, target)) = parse_media_embed(raw.trim()) else { return };
        let mut attrs = parse_media_attrs(alt_raw);
        if let Some(w) = new_width { attrs.width_px = Some(w); }
        if let Some(al) = new_align { attrs.align = al; }
        let updated = format_media_embed(&attrs, target);
        let ls = self.tabs[idx].engine.line_start_byte(line_idx);
        let le = self.tabs[idx].engine.line_end_byte(line_idx, false);
        let after = self.tabs[idx].engine.replace(ls, le, &updated);
        self.tabs[idx].cursor = after;
        self.tabs[idx].anchor = after;
        self.tabs[idx].revision += 1;
        let snap = self.tabs[idx].engine.clone();
        self.tabs[idx].history.record(snap, after, after, "Resize Image", CoalesceKind::None);
        self.ui.selected_media_line = Some(line_idx);
        self.painter.invalidate_cache();
        self.arm_wal_timer();
        if !self.tabs[idx].disk_conflict {
            if let Some(p) = self.tabs[idx].path.clone() {
                if p.starts_with(&self.vault.vault_root) { let _ = self.save_tab_to_path(idx, &p); }
            }
        }
        self.request_redraw();
    }

    fn apply_image_action(&mut self, line_idx: usize, action: ImageAction) {
        match action {
            ImageAction::EditCaption => {
                let tab = self.active_tab();
                let cur_alt = if line_idx < tab.engine.line_count() {
                    let lt = tab.engine.line_text(line_idx);
                    parse_media_embed(lt.trim())
                        .map(|(a, _)| parse_media_attrs(a).alt)
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                self.ui.editing_caption_line = Some(line_idx);
                self.ui.overlay_input = cur_alt;
                self.ui.overlay = OverlayKind::ImageCaption;
                self.request_redraw();
            }
            ImageAction::OpenFullscreen | ImageAction::Crop => {
                let tab = self.active_tab();
                if line_idx < tab.engine.line_count() {
                    let lt = tab.engine.line_text(line_idx);
                    if let Some((_a, target)) = parse_media_embed(lt.trim()) {
                        let abs = resolve_note_asset(tab.path.as_deref(), &self.vault.vault_root, target);
                        self.ui.vault.lightbox_path = Some(abs);
                        self.ui.lightbox_line = Some(line_idx);
                        self.ui.lightbox_crop_mode = matches!(action, ImageAction::Crop);
                        self.ui.lightbox_crop = [0.08, 0.08, 0.92, 0.92];
                        self.ui.overlay = OverlayKind::ImageLightbox;
                        self.request_redraw();
                    }
                }
            }
            ImageAction::Small => {
                let w = (self.painter.last_metrics.primary.text_area_w * 0.25).round().max(120.0) as u32;
                self.commit_image_attrs(line_idx, Some(w), None);
            }
            ImageAction::Medium => {
                let w = (self.painter.last_metrics.primary.text_area_w * 0.50).round().max(180.0) as u32;
                self.commit_image_attrs(line_idx, Some(w), None);
            }
            ImageAction::Large => {
                let w = (self.painter.last_metrics.primary.text_area_w * 0.75).round().max(220.0) as u32;
                self.commit_image_attrs(line_idx, Some(w), None);
            }
            ImageAction::Full => {
                let w = self.painter.last_metrics.primary.text_area_w.round() as u32;
                self.commit_image_attrs(line_idx, Some(w.max(240)), None);
            }
            ImageAction::AlignLeft => self.commit_image_attrs(line_idx, None, Some(MediaAlign::Left)),
            ImageAction::AlignCenter => self.commit_image_attrs(line_idx, None, Some(MediaAlign::Center)),
            ImageAction::AlignRight => self.commit_image_attrs(line_idx, None, Some(MediaAlign::Right)),
            ImageAction::Copy => {
                self.ui.selected_media_line = Some(line_idx);
                self.copy_selection();
            }
            ImageAction::Ocr => {
                let tab = self.active_tab();
                if line_idx < tab.engine.line_count() {
                    let lt = tab.engine.line_text(line_idx);
                    if let Some((_alt, target)) = parse_media_embed(lt.trim()) {
                        let abs = resolve_note_asset(tab.path.as_deref(), &self.vault.vault_root, target);
                        match crate::ocr_pdf::ocr_image_file(&abs) {
                            Ok(text) if !text.trim().is_empty() => {
                                let _ = set_clipboard_text(self.hwnd, &text);
                                let words = text.split_whitespace().count();
                                self.show_toast(format!("OCR copied ({words} words)"));
                            }
                            Ok(_) => self.show_toast("No text found in image"),
                            Err(e) => self.show_toast(format!("OCR failed: {e}")),
                        }
                    }
                }
            }
            ImageAction::SaveAs => {
                let tab = self.active_tab();
                if line_idx < tab.engine.line_count() {
                    let lt = tab.engine.line_text(line_idx);
                    if let Some((alt, target)) = parse_media_embed(lt.trim()) {
                        let abs = resolve_note_asset(tab.path.as_deref(), &self.vault.vault_root, target);
                        let stem_owned = abs
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .map(str::to_owned)
                            .unwrap_or_else(|| {
                                let c = parse_media_attrs(alt).alt;
                                if c.is_empty() { "image".to_owned() } else { c }
                            });
                        if let Some(dst) = self.dialog_save_png_path(&stem_owned) {
                            if save_image_as_png(&abs, &dst).is_ok() {
                                self.show_toast("Saved image");
                            }
                        }
                    }
                }
            }
            ImageAction::Delete => {
                self.delete_media_line(line_idx);
            }
        }
    }

    fn modify_table_at_line(&mut self, li: usize, col_i: usize, op: &str) {
        let eol = self.active_tab().line_ending.as_str().to_owned();
        let all_lines: Vec<String> = (0..self.active_tab().engine.line_count())
            .map(|i| self.active_tab().engine.line_text(i))
            .collect();
        if let Some((b_start, b_end, new_lines)) =
            slate_core::table_modify_row_col(&all_lines, li, col_i, op)
        {
            let tab = self.active_tab_mut();
            let bs = tab.engine.line_start_byte(b_start);
            let be = tab.engine.line_end_byte(b_end - 1, false);
            let rep = new_lines.join(&eol);
            let end = tab.engine.replace(bs, be, &rep);
            tab.cursor = bs.min(end);
            tab.anchor = tab.cursor;
            tab.revision += 1;
            tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Edit Table", CoalesceKind::None);
            self.arm_wal_timer();
            self.painter.invalidate_cache();
            self.request_redraw();
        } else {
            self.show_toast("Cannot remove last/separator row");
        }
    }

    fn delete_media_line(&mut self, line_idx: usize) {
        let idx = self.editing_tab_idx();
        {
            let tab = &mut self.tabs[idx];
            if tab.read_only || tab.pdf.is_some() || line_idx >= tab.engine.line_count() {
                return;
            }
            let ls = tab.engine.line_start_byte(line_idx);
            let le_full = tab.engine.line_end_byte(line_idx, true);
            let total_lines = tab.engine.line_count();
            let del_end = if le_full > ls { le_full } else { tab.engine.line_end_byte(line_idx, false) };
            let mut del_start = ls;
            if del_end == le_full && line_idx + 1 >= total_lines && del_start > 0 {
                let prev_end = tab.engine.line_end_byte(line_idx - 1, false);
                if prev_end < del_start {
                    del_start = prev_end;
                }
            }
            let _ = tab.engine.delete(del_start, del_end);
            let pos = del_start.min(tab.engine.len_bytes());
            tab.cursor = pos;
            tab.anchor = pos;
            tab.extra_carets.clear();
            tab.revision += 1;
            let snap = tab.engine.clone();
            tab.history.record(snap, pos, pos, "Delete Image", CoalesceKind::None);
        }
        self.ui.selected_media_line = None;
        self.painter.invalidate_cache();
        self.arm_wal_timer();
        if !self.tabs[idx].disk_conflict {
            if let Some(p) = self.tabs[idx].path.clone() {
                if p.starts_with(&self.vault.vault_root) {
                    let _ = self.save_tab_to_path(idx, &p);
                }
            }
        }
        self.show_toast("Removed photo");
        self.request_redraw();
    }

    fn copy_code_block_at_line(&mut self, open_line: usize) {
        let tab = self.active_tab();
        let total = tab.engine.line_count();
        let mut lines = Vec::new();
        for li in (open_line + 1)..total {
            let t = tab.engine.line_text(li);
            let tr = t.trim();
            if tr.starts_with("```") || tr.starts_with("~~~") {
                break;
            }
            lines.push(t);
        }
        if set_clipboard_text(self.hwnd, &lines.join("\n")) {
            self.show_toast("Code copied");
        }
    }

    fn export_active_to_pdf(&mut self) {
        let (md, title, np) = {
            let t = self.active_tab();
            (t.engine.slice_to_string(0, t.engine.len_bytes().min(512 * 1024)), t.title.clone(), t.path.clone())
        };
        let stem = title.trim_end_matches(".md").trim_end_matches(".txt");
        if let Some(out_path) = self.dialog_save_pdf_path(stem) {
            match export_note_to_pdf(
                &self.painter.d2d_factory,
                &self.painter.dwrite,
                &md,
                stem,
                np.as_deref(),
                &self.vault.vault_root,
                &out_path,
            ) {
                Ok(_) => self.show_toast(format!(
                    "Exported {}",
                    out_path.file_name().and_then(|s| s.to_str()).unwrap_or("note.pdf")
                )),
                Err(e) => self.show_toast(e),
            }
        }
        self.request_redraw();
    }

    fn insert_table_template(&mut self) {
        let eol = self.active_tab().line_ending.as_str().to_owned();
        let raw_tbl = slate_core::commands::TABLE_TEMPLATE_3X3;
        let tbl = if eol == "\n" { raw_tbl.to_owned() } else { raw_tbl.replace('\n', &eol) };
        self.insert_user_text(&format!("{eol}{tbl}"));
    }

    fn insert_meeting_template(&mut self) {
        let (y, m, d, _, _) = local_now_parts();
        let eol = self.active_tab().line_ending.as_str().to_owned();
        let tpl = format!("# Meeting Notes — {y:04}-{m:02}-{d:02}{eol}{eol}## Attendees{eol}- {eol}{eol}## Agenda{eol}1. {eol}{eol}## Action Items{eol}- [ ] {eol}");
        self.insert_user_text(&tpl);
    }

    fn insert_brief_template(&mut self) {
        let eol = self.active_tab().line_ending.as_str().to_owned();
        let tpl = format!("# Project Brief{eol}{eol}> [!NOTE] Executive Summary{eol}{eol}## Milestones{eol}|  |  |  |{eol}| --- | --- | --- |{eol}|  |  |  |{eol}{eol}## Next Steps{eol}- [ ] {eol}");
        self.insert_user_text(&tpl);
    }

    fn show_and_focus_main_window(&mut self) {
        unsafe {
            let cmd = if IsZoomed(self.hwnd).as_bool() {
                SW_SHOWMAXIMIZED
            } else if IsIconic(self.hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOWNORMAL
            };
            let _ = ShowWindow(self.hwnd, cmd);
            let _ = SetForegroundWindow(self.hwnd);
            SetTimer(Some(self.hwnd), TIMER_CARET, 530, None);
            SetTimer(Some(self.hwnd), TIMER_WATCH, 2000, None);
        }
        self.ui.focused = true;
        self.ui.caret_visible = true;
        self.request_redraw();
    }

    fn exit_entire_app(&mut self) {
        if self.anim_running {
            self.anim_running = false;
            set_winmm_timer_period(false);
        }
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_CARET);
            let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
            let _ = KillTimer(Some(self.hwnd), TIMER_WATCH);
            let _ = KillTimer(Some(self.hwnd), TIMER_WAL);
            let _ = KillTimer(Some(self.hwnd), TIMER_VTABS_HOVER);
            let _ = ReleaseCapture();
        }
        self.persist_all_before_exit();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }

    fn toggle_voice_memo(&mut self) {
        if self.voice.recording {
            match self.voice.stop_and_save() {
                Ok((_p, rel)) => {
                    self.ui.vault.voice_recording = false;
                    self.ui.vault.voice_secs = 0;
                    self.insert_media_markdown(&format!("![Voice]({rel})"));
                    self.show_toast("Voice recording added");
                }
                Err(e) => { self.ui.vault.voice_recording = false; self.show_toast(e); }
            }
        } else {
            match self.voice.start_recording(&self.vault.vault_root) {
                Ok(_) => { self.ui.vault.voice_recording = true; self.ui.vault.voice_secs = 0; self.show_toast("Recording…"); }
                Err(e) => self.show_toast(e),
            }
        }
        self.request_redraw();
    }
}

fn compute_delete_span(engine: &TextEngine, pos: usize, forward: bool, word: bool) -> (usize, usize) {
    let (line, col_b) = engine.byte_to_line_col(pos);
    let ls = engine.line_start_byte(line);
    if forward {
        if pos >= engine.len_bytes() { return (pos, pos); }
        let le = engine.line_end_byte(line, false);
        if pos == le { (pos, engine.line_end_byte(line, true)) }
        else {
            let lt = engine.line_text(line);
            (pos, ls + if word { next_word(&lt, col_b) } else { next_grapheme(&lt, col_b) })
        }
    } else if pos == 0 {
        (0, 0)
    } else if pos == ls {
        (engine.line_end_byte(line - 1, false), pos)
    } else {
        let lt = engine.line_text(line);
        (ls + if word { prev_word(&lt, col_b) } else { prev_grapheme(&lt, col_b) }, pos)
    }
}

#[inline]
fn ctrl_down() -> bool { unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 } }
#[inline]
fn shift_down() -> bool { unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 } }
#[inline]
fn alt_down() -> bool { unsafe { (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 } }

fn strip_verbatim(path: PathBuf) -> PathBuf {
    if let Some(s) = path.to_str() {
        if let Some(rest) = s.strip_prefix(r"\\?\") { return PathBuf::from(rest); }
    }
    path
}

fn set_winmm_timer_period(begin: bool) {
    type TimePeriodFn = unsafe extern "system" fn(u32) -> u32;
    static WINMM_FNS: std::sync::OnceLock<(Option<TimePeriodFn>, Option<TimePeriodFn>)> = std::sync::OnceLock::new();
    let &(begin_fn, end_fn) = WINMM_FNS.get_or_init(|| unsafe {
        let Ok(h) = LoadLibraryW(w!("winmm.dll")) else { return (None, None); };
        let b = GetProcAddress(h, s!("timeBeginPeriod")).map(|p| std::mem::transmute::<_, TimePeriodFn>(p));
        let e = GetProcAddress(h, s!("timeEndPeriod")).map(|p| std::mem::transmute::<_, TimePeriodFn>(p));
        (b, e)
    });
    if let Some(f) = if begin { begin_fn } else { end_fn } {
        let _ = unsafe { f(1) };
    }
}

fn paths_eq_ci(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .replace('/', "\\")
        .eq_ignore_ascii_case(&b.to_string_lossy().replace('/', "\\"))
}

fn path_starts_with_ci(path: &Path, base: &Path) -> bool {
    let p = path.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    let b = base.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    let b_trim = b.trim_end_matches('\\');
    p == b_trim || p.starts_with(&format!("{b_trim}\\"))
}

fn strip_path_prefix_ci(path: &Path, base: &Path) -> Option<PathBuf> {
    let p_str = path.to_string_lossy().replace('/', "\\");
    let b_str = base.to_string_lossy().replace('/', "\\");
    let b_trim = b_str.trim_end_matches('\\');
    let p_low = p_str.to_ascii_lowercase();
    let b_low = b_trim.to_ascii_lowercase();
    let prefix = format!("{b_low}\\");
    if p_low.starts_with(&prefix) {
        Some(PathBuf::from(&p_str[prefix.len()..]))
    } else {
        None
    }
}

fn to_wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn set_clipboard_text(hwnd: HWND, text: &str) -> bool {
    let wide = to_wide_str(text);
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() { return false; }
        let _ = EmptyClipboard();
        if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) {
            let dst = GlobalLock(hmem) as *mut u16;
            if !dst.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
                let _ = GlobalUnlock(hmem);
                let _ = SetClipboardData(CF_UNICODETEXT_U32, Some(windows::Win32::Foundation::HANDLE(hmem.0)));
            }
        }
        let _ = CloseClipboard();
    }
    true
}

fn get_clipboard_text(hwnd: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(Some(hwnd)).ok()?;
        let handle = GetClipboardData(CF_UNICODETEXT_U32).ok()?;
        let hmem = HGLOBAL(handle.0);
        let ptr = GlobalLock(hmem) as *const u16;
        if ptr.is_null() { let _ = CloseClipboard(); return None; }
        let max_u16 = GlobalSize(hmem) / std::mem::size_of::<u16>();
        let mut len = 0usize;
        while len < max_u16 && *ptr.add(len) != 0 { len += 1; }
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
        let _ = GlobalUnlock(hmem);
        let _ = CloseClipboard();
        Some(out)
    }
}
