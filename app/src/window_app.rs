use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use slate_core::{
    find_all, next_grapheme, next_word, parse_note_metadata, parse_outline_tree, parse_task_prefix,
    prev_grapheme, prev_word, set_frontmatter_field, smart_format_note, toggle_task_line,
    word_range_at, CardColor, CoalesceKind, DisplayMap, HistoryTree, Json, LineEnding, MacroOp,
    MacroRecorder, SafetyLog, SearchOptions, TextEngine,
};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HGLOBAL, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, ScreenToClient, HBRUSH, PAINTSTRUCT,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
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
    VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F2, VK_F3, VK_F5, VK_HOME,
    VK_LEFT, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowPlacement, IsZoomed, KillTimer, LoadCursorW,
    MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW, SetCursor, SetForegroundWindow,
    SetTimer, SetWindowLongPtrW, SetWindowTextW, ShowWindow, TranslateMessage, CS_DBLCLKS,
    CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION,
    HTCLIENT, HTLEFT, HTMAXBUTTON, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IDC_ARROW, IDC_IBEAM,
    IDC_SIZEWE, IDNO, IDYES, MB_ICONQUESTION, MB_YESNOCANCEL, MSG, NCCALCSIZE_PARAMS, SC_MAXIMIZE,
    SC_MINIMIZE, SC_RESTORE, SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SM_CYSIZEFRAME, SW_MAXIMIZE,
    SW_RESTORE, SW_SHOW, WINDOWPLACEMENT, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED,
    WM_DROPFILES, WM_ERASEBKGND, WM_HOTKEY, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION,
    WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCALCSIZE,
    WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_PAINT, WM_SETFOCUS,
    WM_SIZE, WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW, WS_EX_ACCEPTFILES,
    WS_EX_NOREDIRECTIONBITMAP, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_OVERLAPPEDWINDOW, WS_SYSMENU,
    WS_THICKFRAME,
};

use crate::crypto_lock::{decrypt_note_markdown, encrypt_note_markdown, probe_pqc_algorithms};
use crate::editor_state::{
    filter_palette, CaptionBtn, EditorPopupKind, HitRegion, InlinePopupState, OverlayKind,
    SplitMode, StatusAction, TabDoc, UiSnapshot, VaultUiState, VaultView,
};
use crate::file_reader::{file_stamp, load_file, save_atomic};
use crate::ink_store::{InkTool, PaperStyle, INK_PALETTE};
use crate::live_bridge::{start_server, IpcRequest, WM_APP_INDEX_CHUNK, WM_APP_IPC};
use crate::media_store::{export_note_to_png_card, scan_vault_media, MediaKind};
use crate::screen_painter::ScreenPainter;
use crate::storage_dir::{AppPaths, AppSettings, SessionState, SessionTab};
use crate::studio_views::{filter_slash_options, filter_wikilinks};
use crate::theme::ThemeKind;
use crate::vault_store::{local_now_parts, VaultStore};
use crate::voice_memo::VoiceMemo;

const TIMER_CARET: usize = 1;
const TIMER_ANIM: usize = 2;
const HOTKEY_QUICK_CAPTURE: i32 = 1;
const TIMER_WATCH: usize = 3;
const TIMER_WAL: usize = 4;

const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const CFS_POINT: u32 = 0x0002;
const CF_UNICODETEXT_U32: u32 = 13;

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
    macros: MacroRecorder,
    untitled_seq: u64,
    ghost_seq: u64,
    dragging_sel: bool,
    dragging_splitter: bool,
    dragging_scroll_offset: f32,
    tracking_mouse: bool,
    last_click_time: Instant,
    click_count: u8,
    last_click_pos: (f32, f32),
    toast_started: Option<Instant>,
    anim_running: bool,
    wal_timer_armed: bool,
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
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinst.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        hbrBackground: HBRUSH(std::ptr::null_mut()),
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe {
        RegisterClassExW(&wc);
    }

    let x = settings.win_x.unwrap_or(140);
    let y = settings.win_y.unwrap_or(90);
    let style = WS_OVERLAPPEDWINDOW | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_ACCEPTFILES | WS_EX_NOREDIRECTIONBITMAP,
            class_name,
            w!("Slate"),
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
    unsafe {
        let _ = GetClientRect(hwnd, &mut rect);
    }
    let width_px = (rect.right - rect.left).max(1) as u32;
    let height_px = (rect.bottom - rect.top).max(1) as u32;
    let scale = dpi / 96.0;

    let painter = ScreenPainter::new(hwnd, dpi, width_px, height_px, theme_kind, settings.font_size)
        .map_err(|e| format!("DirectComposition init failed: {e}"))?;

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
        macro_recording: false,
        font_size: settings.font_size,
        active_tab: 0,
        split_mode: SplitMode::None,
        split_tab: None,
        split_ratio: 0.5,
        focused_pane: 0,
        tab_scroll_idx: 0,
        hover_tab: None,
        hover_tab_close: None,
        hover_new_tab: false,
        hover_new_ghost: false,
        hover_tab_nav: None,
        hover_caption: None,
        hover_scroll: false,
        dragging_scroll: false,
        hover_status: None,
        overlay: OverlayKind::None,
        overlay_input: String::new(),
        palette_selected: 0,
        history_open: false,
        history_scroll: 0.0,
        history_hover: None,
        find: Default::default(),
        toast: None,
        vault: {
            let (cal_year, cal_month, _, _, _) = local_now_parts();
            let (pqc_mlkem, pqc_mldsa) = probe_pqc_algorithms();
            VaultUiState {
                open: settings.vault_open,
                cal_year,
                cal_month,
                pqc_mlkem,
                pqc_mldsa,
                ..Default::default()
            }
        },
        popup: InlinePopupState::default(),
    };

    let vault_root = paths.resolve_vault_dir(&settings);
    let vault = VaultStore::open(&paths.vault_db_file, vault_root);

    let mut state = Box::new(WindowState {
        hwnd,
        paths,
        settings,
        painter,
        tabs: Vec::new(),
        ui,
        macros: MacroRecorder::new(),
        untitled_seq: 1,
        ghost_seq: 1,
        dragging_sel: false,
        dragging_splitter: false,
        dragging_scroll_offset: 0.0,
        tracking_mouse: false,
        last_click_time: Instant::now(),
        click_count: 0,
        last_click_pos: (0.0, 0.0),
        toast_started: None,
        anim_running: false,
        wal_timer_armed: false,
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

    state.restore_session();
    for path in initial_files {
        state.open_path(&path, true, None);
    }
    if state.tabs.is_empty() {
        let id = AppPaths::new_untitled_id(state.untitled_seq);
        state.untitled_seq += 1;
        state.tabs.push(TabDoc::new_empty(id, "Untitled".to_owned()));
    }
    if state.ui.vault.open {
        let _ = state.refresh_vault(false);
    }
    state.refresh_related_notes();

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
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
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

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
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
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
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
            let hit = st.painter.hit_test_chrome(xd, yd, st.ui.width, st.ui.height, &st.tabs, &st.ui);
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
            if wparam.0 as u32 == HTMAXBUTTON {
                return LRESULT(0);
            }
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
                // Synchronous present prevents DirectComposition resize black flicker.
                st.render_now();
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as f32;
            st.painter.set_dpi(new_dpi);
            let scale = new_dpi / 96.0;
            st.ui.width = st.width_px as f32 / scale;
            st.ui.height = st.height_px as f32 / scale;
            st.render_now();
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe {
                let _ = BeginPaint(hwnd, &mut ps);
            }
            st.render_now();
            unsafe {
                let _ = EndPaint(hwnd, &mut ps);
            }
            LRESULT(0)
        }
        WM_SETFOCUS => {
            st.ui.focused = true;
            st.ui.caret_visible = true;
            unsafe {
                SetTimer(Some(hwnd), TIMER_CARET, 530, None);
            }
            st.check_active_disk_change();
            st.request_redraw();
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            st.ui.focused = false;
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_CARET);
            }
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
                    if st.ui.focused && st.ui.overlay == OverlayKind::None {
                        st.ui.caret_visible = !st.ui.caret_visible;
                        st.request_redraw();
                    }
                }
                TIMER_ANIM => st.step_animation(),
                TIMER_WATCH => {
                    if st.ui.focused {
                        st.check_active_disk_change();
                    }
                }
                TIMER_WAL => {
                    unsafe {
                        let _ = KillTimer(Some(hwnd), TIMER_WAL);
                    }
                    st.wal_timer_armed = false;
                    st.flush_recovery_logs();
                    st.refresh_related_notes();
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
        WM_APP_IPC => {
            st.drain_ipc();
            LRESULT(0)
        }
        WM_APP_INDEX_CHUNK => {
            st.drain_index_chunks();
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
            for i in 0..count {
                let len = unsafe { DragQueryFileW(hdrop, i, None) };
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    unsafe {
                        DragQueryFileW(hdrop, i, Some(&mut buf));
                    }
                    let path_str = String::from_utf16_lossy(&buf[..len as usize]);
                    let dropped = Path::new(&path_str);
                    let is_img = dropped
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp"))
                        .unwrap_or(false);
                    if is_img {
                        if let Ok((_dst, rel)) = crate::media_store::import_image_dedup(&st.vault.vault_root, dropped) {
                            let alt = dropped.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
                            st.insert_user_text(&format!("\n![{alt}]({rel})\n"));
                            let _ = st.refresh_vault(true);
                            st.show_toast("Image imported to assets/");
                        }
                    } else {
                        st.open_path(dropped, true, None);
                    }
                }
            }
            unsafe {
                DragFinish(hdrop);
            }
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
                        unsafe {
                            ImmGetCompositionStringW(himc, GCS_COMPSTR, Some(buf.as_mut_ptr() as *mut _), bytes as u32);
                        }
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
                        unsafe {
                            ImmGetCompositionStringW(himc, GCS_RESULTSTR, Some(buf.as_mut_ptr() as *mut _), bytes as u32);
                        }
                        let text = String::from_utf16_lossy(&buf);
                        st.ui.ime_composition.clear();
                        st.insert_user_text(&text);
                    }
                }
                unsafe {
                    let _ = ImmReleaseContext(hwnd, himc);
                }
            }
            if (flags & GCS_RESULTSTR.0) != 0 {
                return LRESULT(0);
            }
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
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                }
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
            st.ui.hover_tab = None;
            st.ui.hover_tab_close = None;
            st.ui.hover_new_tab = false;
            st.ui.hover_new_ghost = false;
            st.ui.hover_tab_nav = None;
            st.ui.hover_caption = None;
            st.ui.hover_scroll = false;
            st.ui.hover_status = None;
            st.ui.history_hover = None;
            st.request_redraw();
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (xd, yd) = st.painter.px_to_dip(x, y);
            st.on_left_down(xd, yd, shift_down(), alt_down());
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if st.ui.vault.ink.drawing {
                st.ui.vault.ink.end_stroke();
                unsafe {
                    let _ = ReleaseCapture();
                }
                st.request_redraw();
            }
            if st.dragging_sel || st.ui.dragging_scroll || st.dragging_splitter {
                st.dragging_sel = false;
                st.ui.dragging_scroll = false;
                st.dragging_splitter = false;
                unsafe {
                    let _ = ReleaseCapture();
                }
                st.request_redraw();
            }
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (xd, yd) = st.painter.px_to_dip(x, y);
            if let HitRegion::Tab(i) | HitRegion::TabClose(i) =
                st.painter.hit_test_chrome(xd, yd, st.ui.width, st.ui.height, &st.tabs, &st.ui)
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
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            let (xd, yd) = st.painter.px_to_dip(pt.x, pt.y);
            if yd < 36.0 {
                if delta > 0.0 && st.ui.tab_scroll_idx > 0 {
                    st.ui.tab_scroll_idx -= 1;
                } else if delta < 0.0 && st.ui.tab_scroll_idx + 1 < st.tabs.len() {
                    st.ui.tab_scroll_idx += 1;
                }
                st.request_redraw();
            } else if ctrl_down() {
                if delta > 0.0 { st.zoom_by(1.0); } else { st.zoom_by(-1.0); }
            } else if shift_down() {
                let idx = st.editing_tab_idx();
                st.tabs[idx].scroll_x = (st.tabs[idx].scroll_x + lines_delta * 24.0).max(0.0);
                st.request_redraw();
            } else if st.ui.vault.open && xd < st.painter.last_metrics.vault_w {
                let max_scroll = (st.ui.vault.notes.len() as f32 * 78.0 - 200.0).max(0.0);
                st.ui.vault.drawer_scroll = (st.ui.vault.drawer_scroll + lines_delta * 38.0).clamp(0.0, max_scroll);
                st.request_redraw();
            } else if st.ui.vault.open && st.ui.vault.view == VaultView::Tasks {
                let max_scroll = (st.ui.vault.tasks.len() as f32 * 40.0 - 200.0).max(0.0);
                st.ui.vault.workspace_scroll = (st.ui.vault.workspace_scroll + lines_delta * 38.0).clamp(0.0, max_scroll);
                st.request_redraw();
            } else if st.ui.history_open && xd >= st.painter.last_metrics.history_x {
                let max_h = (st.active_tab().history.node_count() as f32 * 28.0 - 120.0).max(0.0);
                st.ui.history_scroll = (st.ui.history_scroll + lines_delta * 28.0).clamp(0.0, max_h);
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
            if st.on_key_down(vk) {
                LRESULT(0)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_CHAR => {
            let code = wparam.0 as u32;
            if let Some(ch) = char::from_u32(code) {
                st.on_char(ch);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            st.persist_all_before_exit();
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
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
            self.ui
                .split_tab
                .unwrap_or(self.ui.active_tab)
                .min(max_idx)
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

    fn render_now(&mut self) {
        self.painter.is_maximized = unsafe { IsZoomed(self.hwnd) }.as_bool();
        self.painter.render(self.width_px, self.height_px, &mut self.tabs, &self.ui);
    }

    fn request_redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn sync_window_title(&self) {
        let tab = &self.tabs[self.ui.active_tab.min(self.tabs.len() - 1)];
        let dot = if tab.is_dirty() { "• " } else { "" };
        let prefix = if tab.ephemeral { "[Ghost] " } else { "" };
        let title = format!("{prefix}{dot}{} — Slate", tab.title);
        let w = to_wide_str(&title);
        unsafe {
            let _ = SetWindowTextW(self.hwnd, PCWSTR(w.as_ptr()));
        }
    }

    fn ensure_tab_visible_in_strip(&mut self, idx: usize) {
        if idx < self.ui.tab_scroll_idx {
            self.ui.tab_scroll_idx = idx;
            return;
        }
        for _ in 0..self.tabs.len() {
            let m = self.painter.compute_metrics(self.ui.width, self.ui.height, &self.tabs, &self.ui);
            let drawn = m.tab_count_drawn.max(1);
            let last_drawn = self.ui.tab_scroll_idx + drawn - 1;
            if idx <= last_drawn || self.ui.tab_scroll_idx + 1 >= self.tabs.len() {
                break;
            }
            self.ui.tab_scroll_idx += 1;
        }
    }

    fn reset_caret_blink(&mut self) {
        self.ui.caret_visible = true;
        if self.ui.focused {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_CARET, 530, None);
            }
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
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_ANIM, 8, None);
            }
        }
    }

    fn arm_wal_timer(&mut self) {
        if self.active_tab().ephemeral {
            return;
        }
        self.active_tab_mut().log_dirty_pending = true;
        if !self.wal_timer_armed {
            self.wal_timer_armed = true;
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_WAL, 800, None);
            }
        }
    }

    fn step_animation(&mut self) {
        let mut keep_going = false;
        let tab = self.active_tab_mut();
        let diff = tab.target_scroll_line - tab.scroll_line;
        if diff.abs() > 0.004 {
            tab.scroll_line += diff * 0.28;
            keep_going = true;
        } else if diff != 0.0 {
            tab.scroll_line = tab.target_scroll_line;
        }

        if let Some(started) = self.toast_started {
            let secs = started.elapsed().as_secs_f32();
            if secs < 0.95 {
                keep_going = true;
            } else if secs < 1.35 {
                let a = 1.0 - (secs - 0.95) / 0.40;
                if let Some((_, ref mut alpha)) = self.ui.toast {
                    *alpha = a.clamp(0.0, 1.0);
                }
                keep_going = true;
            } else {
                self.ui.toast = None;
                self.toast_started = None;
            }
        }

        if !keep_going {
            self.anim_running = false;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
            }
        }
        self.request_redraw();
    }

    fn scroll_by(&mut self, rows_delta: f64) {
        let tab = self.active_tab_mut();
        let max_vrow = tab.display.total_visual_rows(&tab.engine).saturating_sub(1) as f64;
        tab.target_scroll_line = (tab.target_scroll_line + rows_delta).clamp(0.0, max_vrow);
        self.ensure_anim_timer();
    }

    fn ensure_caret_visible(&mut self) {
        let vis = self.painter.last_metrics.visible_lines.max(1);
        let cursor = self.active_tab().cursor;
        let caret_line = self.active_tab().engine.byte_to_line_col(cursor).0;
        if self.active_tab_mut().display.unfold_containing(caret_line) {
            let rev = self.active_tab().revision;
            let eng = self.active_tab().engine.clone();
            let wrap_cols = if self.ui.word_wrap {
                Some(self.painter.wrap_cols_for_pane(&self.painter.last_metrics.primary))
            } else {
                None
            };
            self.active_tab_mut().display.sync(&eng, rev, wrap_cols, 4);
        }
        let caret_vrow = self.active_tab().display.logical_to_visual_row(caret_line) as f64;
        let max_vrow = self
            .active_tab()
            .display
            .total_visual_rows(&self.active_tab().engine)
            .saturating_sub(1) as f64;
        {
            let tab = self.active_tab_mut();
            if caret_vrow < tab.target_scroll_line {
                tab.target_scroll_line = caret_vrow;
                tab.scroll_line = caret_vrow;
            } else if caret_vrow >= tab.target_scroll_line + (vis.saturating_sub(1)) as f64 {
                let tgt = (caret_vrow - (vis.saturating_sub(2)) as f64).clamp(0.0, max_vrow);
                tab.target_scroll_line = tgt;
                tab.scroll_line = tgt;
            }
        }
        if !self.ui.word_wrap {
            let tab_copy = self.active_tab().clone();
            let ui_copy = self.ui.clone();
            let cx = self.painter.caret_visual_x(&tab_copy, cursor, &ui_copy);
            let avail = (self.painter.last_metrics.primary.text_area_w - 28.0).max(80.0);
            let tab = self.active_tab_mut();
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
        if self.ui.vault.ink.drawing {
            let m = self.painter.last_metrics;
            let nx = x - (m.vault_w + 20.0);
            let ny = y - (m.editor_top + 62.0);
            self.ui.vault.ink.push_point(nx, ny);
            self.request_redraw();
            return;
        }
        if self.dragging_splitter {
            let hx = self.painter.last_metrics.history_x.max(200.0);
            self.ui.split_ratio = (x / hx).clamp(0.25, 0.75);
            self.painter.invalidate_cache();
            self.request_redraw();
            return;
        }
        if self.ui.dragging_scroll {
            let m = self.painter.last_metrics;
            let track = (m.editor_h - 8.0 - m.scroll_thumb_h).max(1.0);
            let frac = ((y - m.editor_top - 4.0 - self.dragging_scroll_offset) / track).clamp(0.0, 1.0);
            let tab = self.active_tab_mut();
            let max_v = tab.display.total_visual_rows(&tab.engine).saturating_sub(1) as f64;
            tab.scroll_line = frac as f64 * max_v;
            tab.target_scroll_line = tab.scroll_line;
            self.request_redraw();
            return;
        }
        if self.dragging_sel {
            let pane = self.ui.focused_pane;
            let tab = self.active_tab().clone();
            let ui = self.ui.clone();
            let pos = self.painter.hit_test_editor_dip(x, y, pane, &tab, &ui);
            let t = self.active_tab_mut();
            t.cursor = pos;
            t.preferred_x = None;
            self.reset_caret_blink();
            self.request_redraw();
            return;
        }

        let hit = self.painter.hit_test_chrome(x, y, self.ui.width, self.ui.height, &self.tabs, &self.ui);
        let prev = (
            (
                self.ui.hover_tab,
                self.ui.hover_tab_close,
                self.ui.hover_new_tab,
                self.ui.hover_new_ghost,
                self.ui.hover_tab_nav,
                self.ui.hover_caption,
                self.ui.hover_scroll,
            ),
            (
                self.ui.hover_status,
                self.ui.history_hover,
                self.ui.vault.hover_card,
                self.ui.vault.graph_hover,
                self.ui.vault.hover_rail,
                self.ui.vault.mindmap_hover,
            ),
        );
        self.ui.hover_tab = None;
        self.ui.hover_tab_close = None;
        self.ui.hover_new_tab = false;
        self.ui.hover_new_ghost = false;
        self.ui.hover_tab_nav = None;
        self.ui.hover_caption = None;
        self.ui.hover_scroll = false;
        self.ui.hover_status = None;
        self.ui.history_hover = None;
        self.ui.vault.hover_card = None;
        self.ui.vault.graph_hover = None;
        self.ui.vault.hover_rail = None;
        self.ui.vault.mindmap_hover = None;

        let cursor_id = match hit {
            HitRegion::Tab(i) => { self.ui.hover_tab = Some(i); IDC_ARROW }
            HitRegion::TabClose(i) => {
                self.ui.hover_tab = Some(i);
                self.ui.hover_tab_close = Some(i);
                IDC_ARROW
            }
            HitRegion::NewTab => { self.ui.hover_new_tab = true; IDC_ARROW }
            HitRegion::NewGhostTab => { self.ui.hover_new_ghost = true; IDC_ARROW }
            HitRegion::VaultToggleBtn => { self.ui.hover_tab_nav = Some(-2); IDC_ARROW }
            HitRegion::TabScrollLeft => { self.ui.hover_tab_nav = Some(-1); IDC_ARROW }
            HitRegion::TabScrollRight => { self.ui.hover_tab_nav = Some(1); IDC_ARROW }
            HitRegion::Caption(b) => { self.ui.hover_caption = Some(b); IDC_ARROW }
            HitRegion::Scrollbar => { self.ui.hover_scroll = true; IDC_ARROW }
            HitRegion::Splitter => IDC_SIZEWE,
            HitRegion::Status(act) => { self.ui.hover_status = Some(act); IDC_ARROW }
            HitRegion::HistoryNode(id) => { self.ui.history_hover = Some(id); IDC_ARROW }
            HitRegion::VaultCard(i)
            | HitRegion::VaultCardPin(i)
            | HitRegion::VaultCardColor(i)
            | HitRegion::VaultCardTrash(i) => {
                self.ui.vault.hover_card = Some(i);
                IDC_ARROW
            }
            HitRegion::VaultGraphNode(i) => {
                self.ui.vault.graph_hover = Some(i);
                IDC_ARROW
            }
            HitRegion::VaultViewTab(v) => {
                self.ui.vault.hover_rail = Some(v);
                IDC_ARROW
            }
            HitRegion::VaultMindMapNode(i) => {
                self.ui.vault.mindmap_hover = Some(i);
                IDC_ARROW
            }
            HitRegion::VaultSearchBox | HitRegion::VaultTaskInput => IDC_IBEAM,
            HitRegion::EditorPane(_) | HitRegion::FindQueryInput | HitRegion::FindReplaceInput => IDC_IBEAM,
            HitRegion::Gutter(_) | HitRegion::GutterFold(_, _) => IDC_ARROW,
            _ => IDC_ARROW,
        };
        unsafe {
            if let Ok(c) = LoadCursorW(None, cursor_id) {
                SetCursor(Some(c));
            }
        }
        let next = (
            (
                self.ui.hover_tab,
                self.ui.hover_tab_close,
                self.ui.hover_new_tab,
                self.ui.hover_new_ghost,
                self.ui.hover_tab_nav,
                self.ui.hover_caption,
                self.ui.hover_scroll,
            ),
            (
                self.ui.hover_status,
                self.ui.history_hover,
                self.ui.vault.hover_card,
                self.ui.vault.graph_hover,
                self.ui.vault.hover_rail,
                self.ui.vault.mindmap_hover,
            ),
        );
        if prev != next {
            self.request_redraw();
        }
    }

    fn on_left_down(&mut self, x: f32, y: f32, shift: bool, alt: bool) {
        let hit = self.painter.hit_test_chrome(x, y, self.ui.width, self.ui.height, &self.tabs, &self.ui);
        match hit {
            HitRegion::Caption(CaptionBtn::Minimize) => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
            },
            HitRegion::Caption(CaptionBtn::Maximize) => self.toggle_maximize(),
            HitRegion::Caption(CaptionBtn::Close) => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            HitRegion::TabScrollLeft => {
                if self.ui.tab_scroll_idx > 0 {
                    self.ui.tab_scroll_idx -= 1;
                    self.request_redraw();
                }
            }
            HitRegion::TabScrollRight => {
                if self.ui.tab_scroll_idx + 1 < self.tabs.len() {
                    self.ui.tab_scroll_idx += 1;
                    self.request_redraw();
                }
            }
            HitRegion::Tab(i) => {
                if i < self.tabs.len() {
                    self.ui.active_tab = i;
                    self.ui.focused_pane = 0;
                    self.ui.vault.search_focused = false;
                    self.ui.vault.related_open = false;
                    self.ui.popup.kind = EditorPopupKind::None;
                    if !matches!(self.ui.vault.view, VaultView::Notes | VaultView::Trash) {
                        self.ui.vault.view = VaultView::Notes;
                    }
                    self.painter.invalidate_cache();
                    self.update_find_matches();
                    self.kick_lazy_indexer_if_needed();
                    self.refresh_related_notes();
                    self.reset_caret_blink();
                    self.sync_window_title();
                    self.request_redraw();
                }
            }
            HitRegion::TabClose(i) => self.close_tab(i),
            HitRegion::NewTab => self.new_tab(false),
            HitRegion::NewGhostTab => self.new_tab(true),
            HitRegion::VaultToggleBtn => self.toggle_vault(),
            HitRegion::Status(StatusAction::RelatedChip) => {
                self.ui.vault.related_open = !self.ui.vault.related_open;
                self.request_redraw();
            }
            HitRegion::Status(StatusAction::LineCol) => self.open_overlay(OverlayKind::GoToLine),
            HitRegion::Status(StatusAction::Eol) => self.toggle_line_ending(),
            HitRegion::Status(StatusAction::Zoom) => self.set_font_size(14.0),
            HitRegion::Status(StatusAction::Wrap) => self.toggle_wrap(),
            HitRegion::Status(StatusAction::CleanMd) => self.run_command("clean_md"),
            HitRegion::Status(StatusAction::Split) => {
                if self.ui.split_mode == SplitMode::None {
                    self.run_command("split_toggle");
                } else if self.ui.split_mode == SplitMode::SideBySide {
                    self.run_command("diff_toggle");
                } else {
                    self.ui.split_mode = SplitMode::None;
                    self.ui.focused_pane = 0;
                    self.request_redraw();
                }
            }
            HitRegion::Status(StatusAction::History) => self.toggle_history(),
            HitRegion::Status(StatusAction::Theme) => self.set_theme(self.theme_kind.next()),
            HitRegion::Status(StatusAction::Help) => self.open_overlay(OverlayKind::Shortcuts),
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
            HitRegion::FindCase => {
                self.ui.find.case_sensitive = !self.ui.find.case_sensitive;
                self.update_find_matches();
                self.request_redraw();
            }
            HitRegion::FindRegex => {
                self.ui.find.regex = !self.ui.find.regex;
                self.update_find_matches();
                self.request_redraw();
            }
            HitRegion::FindPrev => self.step_match(false),
            HitRegion::FindNext => self.step_match(true),
            HitRegion::FindClose => { self.ui.overlay = OverlayKind::None; self.request_redraw(); }
            HitRegion::FindReplaceOne => self.replace_current_match(),
            HitRegion::FindReplaceAll => self.replace_all_matches(),
            HitRegion::PaletteRow(idx) => {
                if self.ui.overlay == OverlayKind::TabSwitcher {
                    self.activate_filtered_tab(idx);
                } else {
                    let items = filter_palette(&self.ui.overlay_input);
                    if let Some(item) = items.get(idx) {
                        let cmd = item.id;
                        self.ui.overlay = OverlayKind::None;
                        self.run_command(cmd);
                    }
                }
            }
            HitRegion::HistoryNode(id) => {
                let tab = self.active_tab_mut();
                if let Some(node) = tab.history.jump_to(id) {
                    tab.engine = node.snapshot.clone();
                    tab.cursor = node.cursor.min(tab.engine.len_bytes());
                    tab.anchor = node.anchor.min(tab.engine.len_bytes());
                    tab.extra_carets.clear();
                    tab.revision += 1;
                    self.ensure_caret_visible();
                    self.arm_wal_timer();
                    self.request_redraw();
                }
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
                    let track = (m.editor_h - 8.0 - m.scroll_thumb_h).max(1.0);
                    let frac = ((y - m.editor_top - 4.0 - self.dragging_scroll_offset) / track).clamp(0.0, 1.0);
                    let tab = self.active_tab_mut();
                    let max_v = tab.display.total_visual_rows(&tab.engine).saturating_sub(1) as f64;
                    tab.scroll_line = frac as f64 * max_v;
                    tab.target_scroll_line = tab.scroll_line;
                }
                unsafe { SetCapture(self.hwnd); }
                self.request_redraw();
            }
            HitRegion::GutterFold(pane, line) => {
                self.ui.focused_pane = pane;
                let changed = {
                    let tab = self.active_tab_mut();
                    let eng = tab.engine.clone();
                    tab.display.toggle_fold_at(&eng, line)
                };
                if changed {
                    self.painter.invalidate_cache();
                    self.request_redraw();
                }
            }
            HitRegion::EditorPane(pane) | HitRegion::Gutter(pane) => {
                self.ui.focused_pane = pane;
                self.ui.vault.search_focused = false;
                self.ui.vault.task_input_focused = false;
                self.ui.vault.related_open = false;
                self.ui.popup.kind = EditorPopupKind::None;
                if matches!(self.ui.overlay, OverlayKind::Palette | OverlayKind::GoToLine | OverlayKind::Shortcuts | OverlayKind::TabSwitcher | OverlayKind::QuickCapture | OverlayKind::LockNote | OverlayKind::UnlockNote) {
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

                let tab_copy = self.active_tab().clone();
                let ui_copy = self.ui.clone();
                let pos = self.painter.hit_test_editor_dip(x, y, pane, &tab_copy, &ui_copy);

                let clicks = self.click_count;
                if clicks == 1 && !alt && !shift && !ctrl_down() {
                    if self.handle_markdown_checkbox_click(pos) {
                        return;
                    }
                }
                if clicks == 1 && ctrl_down() && !alt {
                    if self.handle_wikilink_ctrl_click(pos) {
                        return;
                    }
                }
                let hwnd = self.hwnd;
                let mut start_drag = false;
                let tab = self.active_tab_mut();

                if alt && !shift {
                    // Alt+Click adds/toggles a multi-cursor caret!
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
                    if !shift {
                        tab.anchor = pos;
                    }
                    start_drag = true;
                }
                tab.preferred_x = None;
                tab.history.seal_current();
                if start_drag {
                    self.dragging_sel = true;
                    unsafe { SetCapture(hwnd); }
                }
                self.reset_caret_blink();
                self.request_redraw();
            }
            other => {
                self.handle_vault_click(other, x, y);
            }
        }
    }

    fn on_key_down(&mut self, vk: VIRTUAL_KEY) -> bool {
        let ctrl = ctrl_down();
        let shift = shift_down();
        let alt = alt_down();

        if vk == VK_F1 {
            let next = if self.ui.overlay == OverlayKind::Shortcuts {
                OverlayKind::None
            } else {
                OverlayKind::Shortcuts
            };
            self.open_overlay(next);
            return true;
        }
        if vk == VK_F2 {
            if ctrl {
                self.toggle_bookmark();
            } else {
                self.jump_bookmark(!shift);
            }
            return true;
        }
        if vk == VK_ESCAPE {
            if self.ui.popup.kind != EditorPopupKind::None {
                self.ui.popup.kind = EditorPopupKind::None;
                self.request_redraw();
                return true;
            }
            if self.ui.vault.related_open {
                self.ui.vault.related_open = false;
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
                self.request_redraw();
                return true;
            }
            if !self.active_tab().extra_carets.is_empty() {
                self.active_tab_mut().extra_carets.clear();
                self.request_redraw();
                return true;
            }
            if self.ui.history_open {
                self.ui.history_open = false;
                self.request_redraw();
                return true;
            }
            return false;
        }
        if vk == VK_F3 {
            if !self.ui.find.query.is_empty() {
                self.step_match(!shift);
            } else {
                self.open_overlay(OverlayKind::Find);
            }
            return true;
        }
        if vk == VK_F5 {
            self.run_command("reload");
            return true;
        }

        if ctrl && alt {
            match vk.0 {
                0x48 /* H */ => { self.toggle_history(); return true; }
                0x4C /* L */ => { self.run_command("line_nums"); return true; }
                0x4D /* M */ => { self.run_command("clean_md"); return true; }
                0x4E /* N */ => { self.run_command("vault_new"); return true; }
                0x52 /* R */ => { self.play_macro(); return true; }
                0x20 /* SPACE */ => { self.open_quick_capture_from_hotkey(); return true; }
                _ => {}
            }
        }
        if alt && shift && !ctrl {
            match vk {
                VK_UP => { self.add_column_caret(false); return true; }
                VK_DOWN => { self.add_column_caret(true); return true; }
                _ => {}
            }
        }
        if alt && !ctrl && !shift {
            match vk {
                VK_UP => { self.move_current_line(false); return true; }
                VK_DOWN => { self.move_current_line(true); return true; }
                VIRTUAL_KEY(0x5A) /* Z */ => { self.toggle_wrap(); return true; }
                VIRTUAL_KEY(0x44) /* D */ => { self.run_command("diff_toggle"); return true; }
                _ => {}
            }
        }
        if ctrl && !alt {
            match vk.0 {
                0x42 /* B */ => { self.toggle_vault(); return true; }
                0x46 /* F */ if shift => { self.run_command("ai_format"); return true; }
                0x4E /* N */ => { self.new_tab(shift); return true; }
                0x4F /* O */ => { self.dialog_open(); return true; }
                0x53 /* S */ => {
                    if shift { self.dialog_save_as(); } else { self.save_active(); }
                    return true;
                }
                0x57 /* W */ => { self.close_tab(self.ui.active_tab); return true; }
                0x41 /* A */ if shift => { self.open_overlay(OverlayKind::TabSwitcher); return true; }
                0x52 /* R */ if shift => { self.toggle_macro_record(); return true; }
                0xDB /* [ */ if shift => { self.run_command("fold_toggle"); return true; }
                0xDD /* ] */ if shift => { self.run_command("unfold_all"); return true; }
                0xDC /* \ */ => { self.run_command("split_toggle"); return true; }
                0x46 /* F */ => { self.open_overlay(OverlayKind::Find); return true; }
                0x48 /* H */ => { self.open_overlay(OverlayKind::Replace); return true; }
                0x47 /* G */ => { self.open_overlay(OverlayKind::GoToLine); return true; }
                0x50 /* P */ => { self.open_overlay(OverlayKind::Palette); return true; }
                0x54 /* T */ if shift => { self.set_theme(self.theme_kind.next()); return true; }
                0x5A /* Z */ => {
                    if shift { self.redo(); } else { self.undo(); }
                    return true;
                }
                0x59 /* Y */ => { self.redo(); return true; }
                0x41 /* A */ if self.ui.overlay == OverlayKind::None => {
                    let tab = self.active_tab_mut();
                    tab.extra_carets.clear();
                    tab.anchor = 0;
                    tab.cursor = tab.engine.len_bytes();
                    self.request_redraw();
                    return true;
                }
                0x43 /* C */ if self.ui.overlay == OverlayKind::None => { self.copy_selection(); return true; }
                0x58 /* X */ if self.ui.overlay == OverlayKind::None => { self.cut_selection(); return true; }
                0x56 /* V */ => { self.paste_clipboard(); return true; }
                0x44 /* D */ if self.ui.overlay == OverlayKind::None => {
                    if shift { self.duplicate_line(); } else { self.add_next_match_cursor(); }
                    return true;
                }
                0x4B /* K */ if shift && self.ui.overlay == OverlayKind::None => { self.delete_current_line(); return true; }
                0xBB /* = */ | 0x6B /* + */ => { self.zoom_by(1.0); return true; }
                0xBD /* - */ | 0x6D /* - */ => { self.zoom_by(-1.0); return true; }
                0x30 /* 0 */ | 0x60 /* num0 */ => { self.set_font_size(14.0); return true; }
                _ => {}
            }
            if vk == VK_TAB {
                if self.tabs.len() > 1 {
                    if shift {
                        self.ui.active_tab = (self.ui.active_tab + self.tabs.len() - 1) % self.tabs.len();
                    } else {
                        self.ui.active_tab = (self.ui.active_tab + 1) % self.tabs.len();
                    }
                    self.ensure_tab_visible_in_strip(self.ui.active_tab);
                    self.painter.invalidate_cache();
                    self.update_find_matches();
                    self.sync_window_title();
                    self.request_redraw();
                }
                return true;
            }
        }

        // Overlays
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
                    if self.ui.find.focus_replace {
                        self.ui.find.replace.pop();
                    } else {
                        self.ui.find.query.pop();
                        self.update_find_matches();
                    }
                    self.request_redraw();
                    return true;
                }
                _ => return false,
            },
            OverlayKind::GoToLine => match vk {
                VK_RETURN => {
                    if let Ok(line1) = self.ui.overlay_input.trim().parse::<usize>() {
                        self.goto_line(line1, 1);
                    }
                    self.ui.overlay = OverlayKind::None;
                    self.request_redraw();
                    return true;
                }
                VK_BACK => {
                    self.ui.overlay_input.pop();
                    self.request_redraw();
                    return true;
                }
                _ => return false,
            },
            OverlayKind::Palette | OverlayKind::TabSwitcher => {
                let is_tabs = self.ui.overlay == OverlayKind::TabSwitcher;
                let count = if is_tabs {
                    let q = self.ui.overlay_input.trim().to_ascii_lowercase();
                    self.tabs.iter().filter(|t| q.is_empty() || t.title.to_ascii_lowercase().contains(&q)).count()
                } else {
                    filter_palette(&self.ui.overlay_input).len()
                };
                match vk {
                    VK_DOWN => {
                        if count > 0 {
                            self.ui.palette_selected = (self.ui.palette_selected + 1) % count;
                            self.request_redraw();
                        }
                        return true;
                    }
                    VK_UP => {
                        if count > 0 {
                            self.ui.palette_selected = (self.ui.palette_selected + count - 1) % count;
                            self.request_redraw();
                        }
                        return true;
                    }
                    VK_RETURN => {
                        if is_tabs {
                            self.activate_filtered_tab(self.ui.palette_selected);
                        } else {
                            let items = filter_palette(&self.ui.overlay_input);
                            if let Some(item) = items.get(self.ui.palette_selected) {
                                let id = item.id;
                                self.ui.overlay = OverlayKind::None;
                                self.run_command(id);
                            }
                        }
                        return true;
                    }
                    VK_BACK => {
                        self.ui.overlay_input.pop();
                        self.ui.palette_selected = 0;
                        self.request_redraw();
                        return true;
                    }
                    _ => return false,
                }
            }
            OverlayKind::QuickCapture | OverlayKind::LockNote | OverlayKind::UnlockNote => match vk {
                VK_RETURN => {
                    match self.ui.overlay {
                        OverlayKind::LockNote => self.submit_lock_note(),
                        OverlayKind::UnlockNote => self.submit_unlock_note(),
                        _ => self.submit_quick_capture(),
                    }
                    return true;
                }
                VK_BACK => {
                    self.ui.overlay_input.pop();
                    self.request_redraw();
                    return true;
                }
                _ => return false,
            },
            OverlayKind::Shortcuts => return true,
            OverlayKind::None => {}
        }

        if self.ui.vault.task_input_focused {
            match vk {
                VK_BACK => {
                    self.ui.vault.task_input.pop();
                    self.request_redraw();
                    return true;
                }
                VK_RETURN => {
                    self.submit_inline_task();
                    return true;
                }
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
                    if let Some(first) = self.ui.vault.notes.first().cloned() {
                        self.open_vault_note(&first.abs_path);
                    }
                    return true;
                }
                _ => {}
            }
        }

        if self.ui.popup.kind != EditorPopupKind::None {
            let count = self.inline_popup_count();
            match vk {
                VK_DOWN => {
                    if count > 0 {
                        self.ui.popup.selected = (self.ui.popup.selected + 1) % count;
                        self.request_redraw();
                    }
                    return true;
                }
                VK_UP => {
                    if count > 0 {
                        self.ui.popup.selected = (self.ui.popup.selected + count - 1) % count;
                        self.request_redraw();
                    }
                    return true;
                }
                VK_RETURN | VK_TAB => {
                    self.apply_inline_popup(self.ui.popup.selected);
                    return true;
                }
                _ => {}
            }
        }

        // Standard editing & navigation (with Macro recording!)
        match vk {
            VK_LEFT => { self.macros.push(MacroOp::MoveLeft { word: ctrl, shift }); self.move_horizontal(false, ctrl, shift); true }
            VK_RIGHT => { self.macros.push(MacroOp::MoveRight { word: ctrl, shift }); self.move_horizontal(true, ctrl, shift); true }
            VK_UP => { self.macros.push(MacroOp::MoveUp { shift }); self.move_vertical(-1, shift); true }
            VK_DOWN => { self.macros.push(MacroOp::MoveDown { shift }); self.move_vertical(1, shift); true }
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
            VK_HOME => { self.macros.push(MacroOp::Home { ctrl, shift }); self.move_home_end(false, ctrl, shift); true }
            VK_END => { self.macros.push(MacroOp::End { ctrl, shift }); self.move_home_end(true, ctrl, shift); true }
            VK_BACK => { self.macros.push(MacroOp::Backspace { word: ctrl }); self.delete_direction(false, ctrl); true }
            VK_DELETE => { self.macros.push(MacroOp::Delete { word: ctrl }); self.delete_direction(true, ctrl); true }
            VK_RETURN => { self.macros.push(MacroOp::Newline); self.insert_newline(); true }
            VK_TAB => { self.macros.push(MacroOp::Tab { shift }); self.handle_tab(shift); true }
            _ => false,
        }
    }

    fn on_char(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        match self.ui.overlay {
            OverlayKind::Find | OverlayKind::Replace => {
                if self.ui.find.focus_replace {
                    self.ui.find.replace.push(ch);
                } else {
                    self.ui.find.query.push(ch);
                    self.update_find_matches();
                    if let Some(m) = self.ui.find.active_match.and_then(|i| self.ui.find.matches.get(i)).copied() {
                        self.select_and_reveal(m.start, m.end);
                    }
                }
                self.request_redraw();
            }
            OverlayKind::GoToLine => {
                if ch.is_ascii_digit() {
                    self.ui.overlay_input.push(ch);
                    self.request_redraw();
                }
            }
            OverlayKind::Palette | OverlayKind::TabSwitcher => {
                self.ui.overlay_input.push(ch);
                self.ui.palette_selected = 0;
                self.request_redraw();
            }
            OverlayKind::QuickCapture | OverlayKind::LockNote | OverlayKind::UnlockNote => {
                self.ui.overlay_input.push(ch);
                self.request_redraw();
            }
            OverlayKind::Shortcuts => {}
            OverlayKind::None => {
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
                let mut buf = [0u8; 4];
                let s = ch.encode_utf8(&mut buf);
                self.macros.push(MacroOp::Insert(s.to_owned()));
                self.insert_user_text(s);
            }
        }
    }

    fn insert_user_text(&mut self, text: &str) {
        if text.is_empty() || self.active_tab().read_only {
            return;
        }
        let is_word_char = text.chars().all(|c| !c.is_whitespace());
        let coalesce = if self.active_tab().extra_carets.is_empty() && text.len() <= 4 && is_word_char {
            CoalesceKind::TypingWord
        } else {
            CoalesceKind::None
        };
        let label = if text == "\n" || text == "\r\n" { "Newline" } else if text.len() > 8 { "Paste" } else { "Type" };

        {
            let tab = self.active_tab_mut();
            let old_lines = tab.engine.line_count();
            let (edit_line, _) = tab.engine.byte_to_line_col(tab.cursor);

            if tab.extra_carets.is_empty() {
                let (s, e) = tab.selection_range().unwrap_or((tab.cursor, tab.cursor));
                let after = if s != e {
                    tab.engine.replace(s, e, text)
                } else {
                    tab.engine.insert(s, text) + text.len()
                };
                tab.cursor = after;
                tab.anchor = after;
            } else {
                // Multi-caret edit: process back-to-front by range start so offsets stay exact.
                let mut carets: Vec<(usize, usize, bool)> = Vec::with_capacity(1 + tab.extra_carets.len());
                carets.push((tab.cursor, tab.anchor, true));
                for &(c, a) in &tab.extra_carets {
                    carets.push((c, a, false));
                }
                carets.sort_by_key(|&(c, a, _)| std::cmp::Reverse(c.min(a)));

                let mut updated: Vec<(usize, usize, bool)> = Vec::with_capacity(carets.len());
                for (i, &(c, a, is_main)) in carets.iter().enumerate() {
                    let s = c.min(a);
                    let e = c.max(a);
                    let removed = e - s;
                    let after = if s != e {
                        tab.engine.replace(s, e, text)
                    } else {
                        tab.engine.insert(s, text) + text.len()
                    };
                    let delta = text.len() as isize - removed as isize;
                    // Shift already-processed carets to the right.
                    for prev in &mut updated {
                        prev.0 = (prev.0 as isize + delta).max(0) as usize;
                        prev.1 = (prev.1 as isize + delta).max(0) as usize;
                    }
                    let _ = i;
                    updated.push((after, after, is_main));
                }
                tab.extra_carets.clear();
                for (c, a, is_main) in updated {
                    if is_main {
                        tab.cursor = c;
                        tab.anchor = a;
                    } else {
                        tab.extra_carets.push((c, a));
                    }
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

    fn insert_newline(&mut self) {
        if self.active_tab().read_only {
            return;
        }
        let (eol, indent) = {
            let tab = self.active_tab();
            let (line, _) = tab.engine.byte_to_line_col(tab.selection_range().map(|x| x.0).unwrap_or(tab.cursor));
            let lt = tab.engine.line_text(line);
            let ind: String = lt.chars().take_while(|&c| c == ' ' || c == '\t').collect();
            (tab.line_ending.as_str(), ind)
        };
        let mut s = String::with_capacity(eol.len() + indent.len());
        s.push_str(eol);
        s.push_str(&indent);
        self.insert_user_text(&s);
    }

    fn handle_tab(&mut self, shift: bool) {
        if self.active_tab().read_only {
            return;
        }
        let unit = if self.settings.use_spaces {
            " ".repeat(self.settings.tab_size)
        } else {
            "\t".to_owned()
        };
        if !shift && !self.active_tab().has_selection() {
            self.insert_user_text(&unit);
            return;
        }
        let tab_size = self.settings.tab_size;
        let tab = self.active_tab_mut();
        let (ss, se) = tab.selection_range().unwrap_or((tab.cursor, tab.cursor));
        let start_l = tab.engine.byte_to_line_col(ss).0;
        let end_l = tab.engine.byte_to_line_col(se).0;
        for line in (start_l..=end_l).rev() {
            let ls = tab.engine.line_start_byte(line);
            if shift {
                let lt = tab.engine.line_text(line);
                let remove = if lt.starts_with('\t') {
                    1
                } else {
                    lt.bytes().take(tab_size).take_while(|&b| b == b' ').count()
                };
                if remove > 0 {
                    tab.engine.delete_range(ls, ls + remove);
                }
            } else {
                tab.engine.insert(ls, &unit);
            }
        }
        let new_s = tab.engine.line_start_byte(start_l);
        let new_e = tab.engine.line_end_byte(end_l, false);
        tab.anchor = new_s;
        tab.cursor = new_e;
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, if shift { "Unindent" } else { "Indent" }, CoalesceKind::None);
        self.arm_wal_timer();
        self.sync_window_title();
        self.request_redraw();
    }

    fn delete_direction(&mut self, forward: bool, word: bool) {
        if self.active_tab().read_only {
            return;
        }
        {
            let tab = self.active_tab_mut();
            let old_lines = tab.engine.line_count();
            let (edit_line, _) = tab.engine.byte_to_line_col(tab.cursor);

            if tab.extra_carets.is_empty() {
                if let Some((s, e)) = tab.selection_range() {
                    tab.engine.delete_range(s, e);
                    tab.cursor = s;
                    tab.anchor = s;
                    tab.history.record(tab.engine.clone(), s, s, "Delete", CoalesceKind::None);
                } else {
                    let pos = tab.cursor;
                    let (ds, de) = compute_delete_span(&tab.engine, pos, forward, word);
                    if ds == de {
                        return;
                    }
                    tab.engine.delete_range(ds, de);
                    tab.cursor = ds;
                    tab.anchor = ds;
                    tab.history.record(tab.engine.clone(), ds, ds, "Delete", CoalesceKind::Deleting);
                }
            } else {
                let mut carets: Vec<(usize, usize, bool)> = Vec::with_capacity(1 + tab.extra_carets.len());
                carets.push((tab.cursor, tab.anchor, true));
                for &(c, a) in &tab.extra_carets {
                    carets.push((c, a, false));
                }
                carets.sort_by_key(|&(c, a, _)| std::cmp::Reverse(c.min(a)));

                let mut updated: Vec<(usize, usize, bool)> = Vec::with_capacity(carets.len());
                for &(c, a, is_main) in &carets {
                    let (ds, de) = if c != a {
                        (c.min(a), c.max(a))
                    } else {
                        compute_delete_span(&tab.engine, c, forward, word)
                    };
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
                    if is_main {
                        tab.cursor = c;
                        tab.anchor = a;
                    } else {
                        tab.extra_carets.push((c, a));
                    }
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
                    if c >= eng.len_bytes() {
                        c
                    } else if c == le {
                        eng.line_start_byte(line + 1)
                    } else {
                        let lt = eng.line_text(line);
                        ls + if word { next_word(&lt, col_b) } else { next_grapheme(&lt, col_b) }
                    }
                } else if c == 0 {
                    0
                } else if c == ls {
                    eng.line_end_byte(line - 1, false)
                } else {
                    let lt = eng.line_text(line);
                    ls + if word { prev_word(&lt, col_b) } else { prev_grapheme(&lt, col_b) }
                };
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
        let tab_copy = self.active_tab().clone();
        let ui_copy = self.ui.clone();
        let cur_x = tab_copy
            .preferred_x
            .unwrap_or_else(|| self.painter.caret_visual_x(&tab_copy, tab_copy.cursor, &ui_copy));
        let (cur_line, _) = tab_copy.engine.byte_to_line_col(tab_copy.cursor);
        let tgt_line = tab_copy
            .display
            .step_visible_line(cur_line, delta_lines, tab_copy.engine.line_count());
        let ls = tab_copy.engine.line_start_byte(tgt_line);
        let le = tab_copy.engine.line_end_byte(tgt_line, false);
        let approx_u16 = ((cur_x / (self.ui.font_size * 0.60)).round().max(0.0)) as usize;
        let new_pos = tab_copy.engine.line_utf16_to_byte(tgt_line, approx_u16).clamp(ls, le);

        let tab = self.active_tab_mut();
        tab.extra_carets.clear();
        tab.cursor = new_pos;
        if !shift {
            tab.anchor = new_pos;
        }
        tab.preferred_x = Some(cur_x);
        tab.history.seal_current();
        self.ensure_caret_visible();
        self.reset_caret_blink();
        self.request_redraw();
    }

    fn move_home_end(&mut self, end: bool, ctrl: bool, shift: bool) {
        let tab = self.active_tab_mut();
        let calc = |eng: &TextEngine, pos: usize| -> usize {
            if ctrl {
                if end { eng.len_bytes() } else { 0 }
            } else {
                let (line, col_b) = eng.byte_to_line_col(pos);
                let ls = eng.line_start_byte(line);
                let le = eng.line_end_byte(line, false);
                if end {
                    le
                } else {
                    let lt = eng.line_text(line);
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

    fn add_next_match_cursor(&mut self) {
        let tab = self.active_tab_mut();
        if tab.cursor == tab.anchor {
            let (line, col_b) = tab.engine.byte_to_line_col(tab.cursor);
            let ls = tab.engine.line_start_byte(line);
            let lt = tab.engine.line_text(line);
            let (ws, we) = word_range_at(&lt, col_b);
            if ws < we {
                tab.anchor = ls + ws;
                tab.cursor = ls + we;
                self.request_redraw();
            }
            return;
        }
        let (ps, pe) = (tab.cursor.min(tab.anchor), tab.cursor.max(tab.anchor));
        let query = tab.engine.slice_to_string(ps, pe);
        if query.is_empty() {
            return;
        }
        let search_after = tab
            .extra_carets
            .iter()
            .map(|&(c, a)| c.max(a))
            .max()
            .unwrap_or(pe)
            .max(pe);
        if let Ok(hits) = find_all(&tab.engine, &query, SearchOptions { case_sensitive: true, regex: false, max_results: 5000 }) {
            let next = hits
                .iter()
                .find(|m| m.start >= search_after)
                .or_else(|| hits.first())
                .copied();
            if let Some(m) = next {
                if (m.end, m.start) != (tab.cursor, tab.anchor)
                    && !tab.extra_carets.contains(&(m.end, m.start))
                {
                    tab.extra_carets.push((m.end, m.start));
                    let _ = m;
                    self.request_redraw();
                }
            }
        }
    }

    fn add_column_caret(&mut self, down: bool) {
        let tab = self.active_tab_mut();
        let ref_pos = tab.extra_carets.last().map(|x| x.0).unwrap_or(tab.cursor);
        let (cur_line, col_b) = tab.engine.byte_to_line_col(ref_pos);
        let tgt_line = tab
            .display
            .step_visible_line(cur_line, if down { 1 } else { -1 }, tab.engine.line_count());
        if tgt_line == cur_line {
            return;
        }
        let ls = tab.engine.line_start_byte(tgt_line);
        let le = tab.engine.line_end_byte(tgt_line, false);
        let pos = tab.engine.snap_byte((ls + col_b).min(le));
        if pos != tab.cursor && !tab.extra_carets.contains(&(pos, pos)) {
            tab.extra_carets.push((pos, pos));
            self.request_redraw();
        }
    }

    fn toggle_bookmark(&mut self) {
        let tab = self.active_tab_mut();
        let (line, _) = tab.engine.byte_to_line_col(tab.cursor);
        let on = tab.display.toggle_bookmark(line);
        self.show_toast(if on { "Bookmarked" } else { "Unbookmarked" });
    }

    fn jump_bookmark(&mut self, forward: bool) {
        let line = {
            let tab = self.active_tab();
            let (cur, _) = tab.engine.byte_to_line_col(tab.cursor);
            if forward {
                tab.display.next_bookmark(cur)
            } else {
                tab.display.prev_bookmark(cur)
            }
        };
        if let Some(l) = line {
            self.goto_line(l + 1, 1);
        } else {
            self.show_toast("No bookmarks");
        }
    }

    fn toggle_macro_record(&mut self) {
        let on = self.macros.toggle();
        self.ui.macro_recording = on;
        self.show_toast(if on { "Recording macro" } else { "Macro saved" });
    }

    fn play_macro(&mut self) {
        if self.macros.is_recording() || !self.macros.has_saved() {
            return;
        }
        let ops = self.macros.saved_ops().to_vec();
        for op in ops {
            match op {
                MacroOp::Insert(s) => self.insert_user_text(&s),
                MacroOp::Newline => self.insert_newline(),
                MacroOp::Backspace { word } => self.delete_direction(false, word),
                MacroOp::Delete { word } => self.delete_direction(true, word),
                MacroOp::MoveLeft { word, shift } => self.move_horizontal(false, word, shift),
                MacroOp::MoveRight { word, shift } => self.move_horizontal(true, word, shift),
                MacroOp::MoveUp { shift } => self.move_vertical(-1, shift),
                MacroOp::MoveDown { shift } => self.move_vertical(1, shift),
                MacroOp::Home { ctrl, shift } => self.move_home_end(false, ctrl, shift),
                MacroOp::End { ctrl, shift } => self.move_home_end(true, ctrl, shift),
                MacroOp::Tab { shift } => self.handle_tab(shift),
                MacroOp::DuplicateLine => self.duplicate_line(),
                MacroOp::DeleteLine => self.delete_current_line(),
            }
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
            tab.display.adjust_for_line_delta(line, 1);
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
        tab.display.adjust_for_line_delta(line, -1);
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), tab.cursor, tab.anchor, "Delete line", CoalesceKind::None);
        self.arm_wal_timer();
        self.request_redraw();
    }

    fn move_current_line(&mut self, down: bool) {
        if self.active_tab().read_only { return; }
        let tab = self.active_tab_mut();
        let (line, col_b) = tab.engine.byte_to_line_col(tab.cursor);
        let lines = tab.engine.line_count();
        if (!down && line == 0) || (down && line + 1 >= lines) { return; }
        let (a, b) = if down { (line, line + 1) } else { (line - 1, line) };
        let ta = tab.engine.line_text(a);
        let tb = tab.engine.line_text(b);
        let sa = tab.engine.line_start_byte(a);
        let eb = tab.engine.line_end_byte(b, false);
        let eol = tab.line_ending.as_str();
        let swapped = format!("{tb}{eol}{ta}");
        tab.engine.replace(sa, eb, &swapped);
        let new_line = if down { line + 1 } else { line - 1 };
        let new_pos = tab.engine.line_start_byte(new_line) + col_b.min(tab.engine.line_text(new_line).len());
        tab.cursor = new_pos;
        tab.anchor = new_pos;
        tab.revision += 1;
        tab.history.record(tab.engine.clone(), new_pos, new_pos, "Move line", CoalesceKind::None);
        self.arm_wal_timer();
        self.ensure_caret_visible();
        self.request_redraw();
    }

    fn copy_selection(&mut self) {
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
        let Some(txt) = get_clipboard_text(self.hwnd) else { return };
        match self.ui.overlay {
            OverlayKind::Find | OverlayKind::Replace => {
                let clean = txt.replace(['\r', '\n'], "");
                if self.ui.find.focus_replace {
                    self.ui.find.replace.push_str(&clean);
                } else {
                    self.ui.find.query.push_str(&clean);
                    self.update_find_matches();
                }
                self.request_redraw();
            }
            OverlayKind::Palette | OverlayKind::TabSwitcher => {
                self.ui.overlay_input.push_str(&txt.replace(['\r', '\n'], ""));
                self.ui.palette_selected = 0;
                self.request_redraw();
            }
            OverlayKind::GoToLine => {
                let digits: String = txt.chars().filter(|c| c.is_ascii_digit()).collect();
                self.ui.overlay_input.push_str(&digits);
                self.request_redraw();
            }
            _ => {
                let eol = self.active_tab().line_ending.as_str();
                let norm = txt.replace("\r\n", "\n").replace('\r', "\n");
                let final_txt = if eol == "\n" { norm } else { norm.replace('\n', eol) };
                self.insert_user_text(&final_txt);
            }
        }
    }

    fn undo(&mut self) {
        let tab = self.active_tab_mut();
        if let Some(node) = tab.history.undo() {
            tab.engine = node.snapshot.clone();
            tab.cursor = node.cursor.min(tab.engine.len_bytes());
            tab.anchor = node.anchor.min(tab.engine.len_bytes());
            tab.extra_carets.clear();
            tab.revision += 1;
            self.ensure_caret_visible();
            self.arm_wal_timer();
            self.sync_window_title();
            self.request_redraw();
        }
    }

    fn redo(&mut self) {
        let tab = self.active_tab_mut();
        if let Some(node) = tab.history.redo() {
            tab.engine = node.snapshot.clone();
            tab.cursor = node.cursor.min(tab.engine.len_bytes());
            tab.anchor = node.anchor.min(tab.engine.len_bytes());
            tab.extra_carets.clear();
            tab.revision += 1;
            self.ensure_caret_visible();
            self.arm_wal_timer();
            self.sync_window_title();
            self.request_redraw();
        }
    }

    fn new_tab(&mut self, ephemeral: bool) {
        let tab = if ephemeral {
            let id = format!("ghost-{}", self.ghost_seq);
            let title = if self.ghost_seq == 1 {
                "Ghost".to_owned()
            } else {
                format!("Ghost {}", self.ghost_seq)
            };
            self.ghost_seq += 1;
            TabDoc::new_ephemeral(id, title)
        } else {
            let id = AppPaths::new_untitled_id(self.untitled_seq);
            self.untitled_seq += 1;
            TabDoc::new_empty(id, "Untitled".to_owned())
        };
        self.tabs.push(tab);
        self.ui.active_tab = self.tabs.len() - 1;
        self.ui.focused_pane = 0;
        self.ensure_tab_visible_in_strip(self.ui.active_tab);
        self.painter.invalidate_cache();
        self.reset_caret_blink();
        self.sync_window_title();
        self.request_redraw();
    }

    fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() { return; }
        if self.tabs[idx].ephemeral {
            // Ephemeral scratch tabs wipe immediately with zero disk prompts or traces.
            self.tabs[idx].wipe_ephemeral();
        } else if self.tabs[idx].is_dirty() {
            let msg = format!("Save changes to {}?", self.tabs[idx].title);
            let wmsg = to_wide_str(&msg);
            let res = unsafe {
                MessageBoxW(Some(self.hwnd), PCWSTR(wmsg.as_ptr()), w!("Slate"), MB_YESNOCANCEL | MB_ICONQUESTION)
            };
            if res == IDYES {
                self.ui.active_tab = idx;
                if !self.save_active() { return; }
            } else if res != IDNO {
                return;
            }
        }
        let log_path = self.paths.recovery_path_for_id(&self.tabs[idx].doc_id);
        SafetyLog::clear(&log_path);
        self.tabs.remove(idx);
        if self.tabs.is_empty() {
            let id = AppPaths::new_untitled_id(self.untitled_seq);
            self.untitled_seq += 1;
            self.tabs.push(TabDoc::new_empty(id, "Untitled".to_owned()));
            self.ui.active_tab = 0;
            self.ui.split_mode = SplitMode::None;
        } else {
            if self.ui.active_tab >= self.tabs.len() {
                self.ui.active_tab = self.tabs.len() - 1;
            }
            if let Some(st) = self.ui.split_tab {
                if st >= self.tabs.len() {
                    self.ui.split_tab = Some(self.ui.active_tab);
                }
            }
        }
        if self.ui.tab_scroll_idx >= self.tabs.len() {
            self.ui.tab_scroll_idx = self.tabs.len().saturating_sub(1);
        }
        self.ui.focused_pane = 0;
        self.painter.invalidate_cache();
        self.update_find_matches();
        self.sync_window_title();
        self.request_redraw();
    }

    fn activate_filtered_tab(&mut self, filtered_idx: usize) {
        let q = self.ui.overlay_input.trim().to_ascii_lowercase();
        let matched: Vec<usize> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| q.is_empty() || t.title.to_ascii_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect();
        if let Some(&real_idx) = matched.get(filtered_idx) {
            self.ui.active_tab = real_idx;
            self.ui.focused_pane = 0;
            self.ui.overlay = OverlayKind::None;
            self.ensure_tab_visible_in_strip(real_idx);
            self.painter.invalidate_cache();
            self.sync_window_title();
            self.request_redraw();
        }
    }

    fn open_path(&mut self, path: &Path, focus: bool, goto_line: Option<usize>) {
        let canonical = strip_verbatim(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()));
        if let Some(pos) = self.tabs.iter().position(|t| {
            !t.ephemeral
                && t.path
                    .as_ref()
                    .map(|p| strip_verbatim(p.canonicalize().unwrap_or_else(|_| p.clone())) == canonical)
                    .unwrap_or(false)
        }) {
            if focus {
                self.ui.active_tab = pos;
                self.ensure_tab_visible_in_strip(pos);
                self.sync_window_title();
            }
            if let Some(ln) = goto_line {
                self.goto_line(ln, 1);
            }
            self.request_redraw();
            return;
        }

        match load_file(path) {
            Ok(loaded) => {
                let le = loaded.engine.detect_line_ending();
                let doc_id = AppPaths::doc_id_for_path(&canonical);
                let history = HistoryTree::new(loaded.engine.clone(), 0);
                let mut tab = TabDoc {
                    doc_id,
                    path: Some(canonical),
                    title: String::new(),
                    engine: loaded.engine,
                    history,
                    display: DisplayMap::new(),
                    cursor: 0,
                    anchor: 0,
                    extra_carets: Vec::new(),
                    preferred_x: None,
                    scroll_line: 0.0,
                    target_scroll_line: 0.0,
                    scroll_x: 0.0,
                    line_ending: le,
                    has_bom: loaded.has_bom,
                    read_only: false,
                    ephemeral: false,
                    used_mmap: loaded.used_mmap,
                    disk_stamp: loaded.stamp,
                    disk_conflict: false,
                    revision: 1,
                    is_markdown: true,
                    log_dirty_pending: false,
                    recovery_needs_rewrite: true,
                };
                tab.refresh_title();

                if self.tabs.len() == 1
                    && !self.tabs[0].ephemeral
                    && self.tabs[0].path.is_none()
                    && self.tabs[0].engine.is_empty()
                    && !self.tabs[0].is_dirty()
                {
                    let old_id = self.tabs[0].doc_id.clone();
                    SafetyLog::clear(&self.paths.recovery_path_for_id(&old_id));
                    self.tabs[0] = tab;
                    self.ui.active_tab = 0;
                } else {
                    self.tabs.push(tab);
                    if focus {
                        self.ui.active_tab = self.tabs.len() - 1;
                    }
                }
                self.ensure_tab_visible_in_strip(self.ui.active_tab);
                if let Some(ln) = goto_line {
                    self.goto_line(ln, 1);
                }
                self.painter.invalidate_cache();
                self.kick_lazy_indexer_if_needed();
                self.update_find_matches();
                self.sync_window_title();
                self.request_redraw();
            }
            Err(e) => self.show_toast(format!("Open failed: {e}")),
        }
    }

    fn reload_tab_from_disk(&mut self, path: &Path) {
        match load_file(path) {
            Ok(loaded) => {
                let le = loaded.engine.detect_line_ending();
                let doc_id = {
                    let tab = self.active_tab_mut();
                    let prev_cursor = tab.cursor.min(loaded.engine.len_bytes());
                    tab.engine = loaded.engine;
                    tab.history.reset(tab.engine.clone(), prev_cursor, "Reload");
                    tab.display = DisplayMap::new();
                    tab.cursor = prev_cursor;
                    tab.anchor = prev_cursor;
                    tab.extra_carets.clear();
                    tab.line_ending = le;
                    tab.has_bom = loaded.has_bom;
                    tab.used_mmap = loaded.used_mmap;
                    tab.disk_stamp = loaded.stamp;
                    tab.disk_conflict = false;
                    tab.revision += 1;
                    tab.doc_id.clone()
                };
                SafetyLog::clear(&self.paths.recovery_path_for_id(&doc_id));
                self.kick_lazy_indexer_if_needed();
                self.update_find_matches();
                self.sync_window_title();
                self.show_toast("Reloaded");
            }
            Err(e) => self.show_toast(format!("Reload failed: {e}")),
        }
    }

    fn save_active(&mut self) -> bool {
        let idx = self.editing_tab_idx();
        let path_opt = self.tabs[idx].path.clone();
        match path_opt {
            Some(p) => self.save_tab_to_path(idx, &p),
            None => self.dialog_save_as(),
        }
    }

    fn save_tab_to_path(&mut self, idx: usize, path: &Path) -> bool {
        if idx >= self.tabs.len() { return false; }
        self.tabs[idx].engine.finish_indexing();
        let has_bom = self.tabs[idx].has_bom;
        match save_atomic(path, &self.tabs[idx].engine, has_bom) {
            Ok(()) => {
                let old_log = self.paths.recovery_path_for_id(&self.tabs[idx].doc_id);
                SafetyLog::clear(&old_log);
                let tab = &mut self.tabs[idx];
                tab.ephemeral = false; // Saving explicitly promotes an Ephemeral Ghost tab!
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
                    if sp.starts_with(&self.vault.vault_root) {
                        let _ = self.vault.reindex_file(sp);
                        if self.ui.vault.open {
                            let _ = self.refresh_vault(false);
                        }
                    }
                }
                self.refresh_related_notes();
                self.show_toast("Saved");
                true
            }
            Err(e) => {
                self.show_toast(format!("Save failed: {e}"));
                false
            }
        }
    }

    fn dialog_open(&mut self) {
        let mut buf = vec![0u16; 4096];
        let filter: Vec<u16> = "Text & Markdown\0*.txt;*.md;*.markdown;*.rs;*.toml;*.json;*.log;*.py;*.js;*.ts;*.yml;*.yaml\0All Files\0*.*\0\0"
            .encode_utf16()
            .collect();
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
            self.open_path(Path::new(&p), true, None);
        }
    }

    fn dialog_save_as(&mut self) -> bool {
        let idx = self.editing_tab_idx();
        let mut buf = vec![0u16; 4096];
        let init_name = self.tabs[idx].title.clone();
        for (i, u) in init_name.encode_utf16().enumerate().take(buf.len() - 1) {
            buf[i] = u;
        }
        let filter: Vec<u16> = "Markdown\0*.md\0Text\0*.txt\0All Files\0*.*\0\0"
            .encode_utf16()
            .collect();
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

    fn check_active_disk_change(&mut self) {
        let (path_opt, prev_stamp, dirty) = {
            let t = self.active_tab();
            (t.path.clone(), t.disk_stamp, t.is_dirty())
        };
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
        self.ui.overlay = kind;
        self.ui.overlay_input.clear();
        self.ui.palette_selected = 0;
        if matches!(kind, OverlayKind::Find | OverlayKind::Replace) {
            self.ui.find.focus_replace = false;
            if let Some((s, e)) = self.active_tab().selection_range() {
                if e - s <= 128 {
                    let sel = self.active_tab().engine.slice_to_string(s, e);
                    if !sel.contains('\n') && !sel.contains('\r') {
                        self.ui.find.query = sel;
                    }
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
        let opts = SearchOptions {
            case_sensitive: self.ui.find.case_sensitive,
            regex: self.ui.find.regex,
            max_results: 20_000,
        };
        match find_all(&self.active_tab().engine, &self.ui.find.query, opts) {
            Ok(list) => {
                let cursor = self.active_tab().cursor;
                let active = if list.is_empty() {
                    None
                } else {
                    Some(list.iter().position(|m| m.start >= cursor).unwrap_or(0))
                };
                self.ui.find.matches = list;
                self.ui.find.active_match = active;
                self.ui.find.error = None;
            }
            Err(e) => {
                self.ui.find.matches.clear();
                self.ui.find.active_match = None;
                self.ui.find.error = Some(e);
            }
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
        self.select_and_reveal(m.start, m.end);
        self.request_redraw();
    }

    fn replace_current_match(&mut self) {
        if self.active_tab().read_only { return; }
        let Some(idx) = self.ui.find.active_match else { return };
        let Some(m) = self.ui.find.matches.get(idx).copied() else { return };
        let rep = self.ui.find.replace.clone();
        {
            let tab = self.active_tab_mut();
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
        let opts = SearchOptions { case_sensitive: self.ui.find.case_sensitive, regex: self.ui.find.regex, max_results: usize::MAX };
        let res = {
            let tab = self.active_tab_mut();
            slate_core::replace_all(&mut tab.engine, &q, &rep, opts)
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

    fn toggle_history(&mut self) {
        self.ui.history_open = !self.ui.history_open;
        self.request_redraw();
    }

    fn toggle_line_ending(&mut self) {
        let tab = self.active_tab_mut();
        tab.line_ending = match tab.line_ending {
            LineEnding::Lf => LineEnding::CrLf,
            LineEnding::CrLf | LineEnding::Cr => LineEnding::Lf,
        };
        let label = tab.line_ending.label();
        self.show_toast(label);
    }

    fn set_theme(&mut self, kind: ThemeKind) {
        self.theme_kind = kind;
        self.settings.theme = kind.name().to_owned();
        self.ui.has_mica = apply_dwm_style(self.hwnd, kind);
        self.painter.set_theme(kind);
        self.show_toast(kind.label());
    }

    fn set_font_size(&mut self, size: f32) {
        let clamped = size.clamp(9.0, 42.0);
        self.ui.font_size = clamped;
        self.settings.font_size = clamped;
        self.painter.set_font_size(clamped);
        self.request_redraw();
    }

    fn zoom_by(&mut self, delta: f32) {
        self.set_font_size(self.ui.font_size + delta);
    }

    fn run_command(&mut self, id: &str) {
        match id {
            "new_tab" => self.new_tab(false),
            "new_ghost" => self.new_tab(true),
            "keep_ghost" => { self.dialog_save_as(); }
            "open" => self.dialog_open(),
            "save" => { self.save_active(); }
            "save_as" => { self.dialog_save_as(); }
            "close_tab" => self.close_tab(self.ui.active_tab),
            "switch_tab" => self.open_overlay(OverlayKind::TabSwitcher),
            "split_toggle" => {
                if self.ui.split_mode == SplitMode::SideBySide {
                    self.ui.split_mode = SplitMode::None;
                    self.ui.focused_pane = 0;
                } else {
                    self.ui.split_mode = SplitMode::SideBySide;
                    let other = if self.tabs.len() > 1 {
                        (self.ui.active_tab + 1) % self.tabs.len()
                    } else {
                        self.ui.active_tab
                    };
                    self.ui.split_tab = Some(other);
                }
                self.painter.invalidate_cache();
                self.request_redraw();
            }
            "diff_toggle" => {
                if self.ui.split_mode == SplitMode::Diff {
                    self.ui.split_mode = SplitMode::None;
                } else {
                    self.ui.split_mode = SplitMode::Diff;
                    let other = if self.tabs.len() > 1 {
                        (self.ui.active_tab + 1) % self.tabs.len()
                    } else {
                        self.ui.active_tab
                    };
                    self.ui.split_tab = Some(other);
                    self.ui.focused_pane = 0;
                }
                self.painter.invalidate_cache();
                self.request_redraw();
            }
            "find" => self.open_overlay(OverlayKind::Find),
            "replace" => self.open_overlay(OverlayKind::Replace),
            "goto" => self.open_overlay(OverlayKind::GoToLine),
            "history" => self.toggle_history(),
            "wrap" => self.toggle_wrap(),
            "line_nums" => {
                self.ui.line_numbers = !self.ui.line_numbers;
                self.settings.line_numbers = self.ui.line_numbers;
                self.request_redraw();
            }
            "clean_md" => {
                self.ui.clean_markdown = !self.ui.clean_markdown;
                self.settings.clean_markdown = self.ui.clean_markdown;
                self.painter.invalidate_cache();
                self.show_toast(if self.ui.clean_markdown { "Clean MD" } else { "Raw MD" });
            }
            "fold_toggle" => {
                let changed = {
                    let tab = self.active_tab_mut();
                    let (line, _) = tab.engine.byte_to_line_col(tab.cursor);
                    let eng = tab.engine.clone();
                    tab.display.toggle_fold_at(&eng, line)
                };
                if changed {
                    self.painter.invalidate_cache();
                    self.request_redraw();
                }
            }
            "fold_all" => {
                {
                    let tab = self.active_tab_mut();
                    let eng = tab.engine.clone();
                    tab.display.fold_all_top_level(&eng);
                }
                self.painter.invalidate_cache();
                self.request_redraw();
            }
            "unfold_all" => {
                self.active_tab_mut().display.unfold_all();
                self.painter.invalidate_cache();
                self.request_redraw();
            }
            "bookmark_toggle" => self.toggle_bookmark(),
            "bookmark_next" => self.jump_bookmark(true),
            "macro_record" => self.toggle_macro_record(),
            "macro_play" => self.play_macro(),
            "add_cursor_next" => self.add_next_match_cursor(),
            "eol" => self.toggle_line_ending(),
            "theme_graphite" => self.set_theme(ThemeKind::Graphite),
            "theme_paper" => self.set_theme(ThemeKind::Paper),
            "theme_sepia" => self.set_theme(ThemeKind::Sepia),
            "theme_oled" => self.set_theme(ThemeKind::Oled),
            "theme_cycle" => self.set_theme(self.theme_kind.next()),
            "readonly" => {
                let ro = {
                    let t = self.active_tab_mut();
                    t.read_only = !t.read_only;
                    t.read_only
                };
                self.show_toast(if ro { "Read-only" } else { "Editable" });
            }
            "reload" => {
                if let Some(p) = self.active_tab().path.clone() {
                    self.reload_tab_from_disk(&p);
                }
            }
            "zoom_in" => self.zoom_by(1.0),
            "zoom_out" => self.zoom_by(-1.0),
            "zoom_reset" => self.set_font_size(14.0),
            "shortcuts" => self.open_overlay(OverlayKind::Shortcuts),
            "vault_toggle" => self.toggle_vault(),
            "vault_new" => self.create_new_vault_note(),
            "quick_capture" => self.open_quick_capture_from_hotkey(),
            "vault_tasks" => self.open_vault_view(VaultView::Tasks),
            "vault_boards" => self.open_vault_view(VaultView::Boards),
            "vault_calendar" => self.open_vault_view(VaultView::Calendar),
            "vault_graph" => self.open_vault_view(VaultView::Graph),
            "vault_mindmap" => self.open_vault_view(VaultView::MindMap),
            "vault_sketch" => self.open_vault_view(VaultView::Sketch),
            "vault_media" => self.open_vault_view(VaultView::Media),
            "vault_locked" => self.open_vault_view(VaultView::Locked),
            "ai_format" => self.format_active_note(),
            "export_png" => self.export_active_note_png(),
            "lock_note" => self.open_lock_modal(),
            "voice_toggle" => self.toggle_voice_memo(),
            _ => {}
        }
    }

    fn update_ime_window(&mut self) {
        let himc = unsafe { ImmGetContext(self.hwnd) };
        if himc.0.is_null() { return; }
        let tab = self.active_tab().clone();
        let ui = self.ui.clone();
        let cx = self.painter.caret_visual_x(&tab, tab.cursor, &ui);
        let (line, _) = tab.engine.byte_to_line_col(tab.cursor);
        let vrow = tab.display.logical_to_visual_row(line);
        let m = self.painter.last_metrics;
        let scale = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as f32 / 96.0;
        let dip_x = m.primary.text_x + cx - if ui.word_wrap { 0.0 } else { tab.scroll_x };
        let dip_y = m.primary.y + 10.0 + (vrow as f64 - tab.scroll_line) as f32 * m.line_h;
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
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd_raw as *mut _)), WM_APP_INDEX_CHUNK, WPARAM(0), LPARAM(0));
            }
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
            if tab.ephemeral {
                continue;
            }
            if tab.is_dirty() && tab.log_dirty_pending {
                let log_path = self.paths.recovery_path_for_id(&tab.doc_id);
                let doc_path_s = tab.path.as_ref().map(|p| p.to_string_lossy().into_owned());
                if SafetyLog::rewrite_snapshot(&log_path, doc_path_s.as_deref(), &tab.engine).is_ok() {
                    tab.log_dirty_pending = false;
                    tab.recovery_needs_rewrite = false;
                }
            } else if !tab.is_dirty() {
                SafetyLog::clear(&self.paths.recovery_path_for_id(&tab.doc_id));
                tab.log_dirty_pending = false;
            }
        }
        self.save_session();
    }

    fn save_session(&self) {
        let tabs: Vec<SessionTab> = self
            .tabs
            .iter()
            .filter(|t| !t.ephemeral)
            .map(|t| SessionTab {
                doc_id: t.doc_id.clone(),
                path: t.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                cursor: t.cursor,
                scroll_line: t.scroll_line,
                dirty: t.is_dirty(),
            })
            .collect();
        let sess = SessionState {
            active_index: self.ui.active_tab.min(tabs.len().saturating_sub(1)),
            tabs,
        };
        sess.save(&self.paths.session_file);
    }

    fn restore_session(&mut self) {
        let sess = SessionState::load(&self.paths.session_file);
        for st in sess.tabs {
            let log_path = self.paths.recovery_path_for_id(&st.doc_id);
            if st.dirty && log_path.exists() {
                if let Ok(rec) = SafetyLog::replay(&log_path) {
                    let path_opt = st.path.map(PathBuf::from).or_else(|| rec.file_path.map(PathBuf::from));
                    let le = rec.text.detect_line_ending();
                    let mut history = HistoryTree::new(TextEngine::new(), 0);
                    history.record(rec.text.clone(), st.cursor, st.cursor, "Recovered", CoalesceKind::None);
                    let mut tab = TabDoc {
                        doc_id: st.doc_id,
                        path: path_opt.clone(),
                        title: "Untitled".to_owned(),
                        engine: rec.text,
                        history,
                        display: DisplayMap::new(),
                        cursor: st.cursor,
                        anchor: st.cursor,
                        extra_carets: Vec::new(),
                        preferred_x: None,
                        scroll_line: st.scroll_line,
                        target_scroll_line: st.scroll_line,
                        scroll_x: 0.0,
                        line_ending: le,
                        has_bom: false,
                        read_only: false,
                        ephemeral: false,
                        used_mmap: false,
                        disk_stamp: path_opt.as_deref().and_then(file_stamp),
                        disk_conflict: false,
                        revision: 1,
                        is_markdown: true,
                        log_dirty_pending: false,
                        recovery_needs_rewrite: false,
                    };
                    tab.refresh_title();
                    tab.cursor = tab.cursor.min(tab.engine.len_bytes());
                    tab.anchor = tab.cursor;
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
                    }
                }
            }
        }
        if !self.tabs.is_empty() {
            self.ui.active_tab = sess.active_index.min(self.tabs.len() - 1);
        }
    }

    fn persist_all_before_exit(&mut self) {
        // Wipe ephemeral ghost buffers cleanly before saving session.
        for t in &mut self.tabs {
            if t.ephemeral {
                t.wipe_ephemeral();
            }
        }
        self.flush_recovery_logs();
        let mut wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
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
        self.settings.save(&self.paths.settings_file);
    }

    fn drain_ipc(&mut self) {
        while let Ok(req) = self.ipc_rx.try_recv() {
            let resp = self.handle_ipc(&req.payload);
            let _ = req.reply.send(resp);
        }
    }

    fn handle_ipc(&mut self, raw: &str) -> String {
        let Ok(v) = Json::parse(raw) else {
            return r#"{"ok":false,"error":"invalid json"}"#.to_owned();
        };
        let cmd = v.get("cmd").and_then(|x| x.as_str()).unwrap_or("");
        let tab_idx = v
            .get("tab")
            .and_then(|x| x.as_u64())
            .map(|n| n as usize)
            .unwrap_or(self.ui.active_tab);

        match cmd {
            "ping" => r#"{"ok":true,"app":"slate","version":"0.2.0"}"#.to_owned(),
            "focus" => {
                unsafe {
                    let _ = ShowWindow(self.hwnd, if IsZoomed(self.hwnd).as_bool() { SW_MAXIMIZE } else { SW_RESTORE });
                    let _ = SetForegroundWindow(self.hwnd);
                }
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
                m.insert("ephemeral".into(), Json::Bool(t.ephemeral));
                if !t.ephemeral {
                    if let Some(p) = &t.path {
                        m.insert("path".into(), Json::Str(p.to_string_lossy().into_owned()));
                    }
                    m.insert("line".into(), Json::Int(ln as i64));
                    m.insert("col".into(), Json::Int(col as i64));
                    m.insert("lines".into(), Json::Int(t.engine.line_count() as i64));
                    m.insert("bytes".into(), Json::Int(t.engine.total_bytes_including_tail() as i64));
                }
                m.insert("dirty".into(), Json::Bool(t.is_dirty()));
                m.insert("eol".into(), Json::Str(t.line_ending.label().to_owned()));
                m.insert("theme".into(), Json::Str(self.theme_kind.name().to_owned()));
                m.insert("wrap".into(), Json::Bool(self.ui.word_wrap));
                m.insert("split".into(), Json::Str(match self.ui.split_mode { SplitMode::None => "none", SplitMode::SideBySide => "side", SplitMode::Diff => "diff" }.into()));
                Json::Obj(m).to_json_string()
            }
            "tabs" => {
                let mut arr = Vec::with_capacity(self.tabs.len());
                for (i, t) in self.tabs.iter().enumerate() {
                    let mut m = Json::obj();
                    m.insert("index".into(), Json::Int(i as i64));
                    m.insert("active".into(), Json::Bool(i == self.ui.active_tab));
                    m.insert("ephemeral".into(), Json::Bool(t.ephemeral));
                    m.insert("title".into(), Json::Str(t.title.clone()));
                    if !t.ephemeral {
                        if let Some(p) = &t.path {
                            m.insert("path".into(), Json::Str(p.to_string_lossy().into_owned()));
                        }
                        m.insert("lines".into(), Json::Int(t.engine.line_count() as i64));
                        m.insert("bytes".into(), Json::Int(t.engine.total_bytes_including_tail() as i64));
                    }
                    m.insert("dirty".into(), Json::Bool(t.is_dirty()));
                    arr.push(Json::Obj(m));
                }
                let mut root = Json::obj();
                root.insert("ok".into(), Json::Bool(true));
                root.insert("tabs".into(), Json::Arr(arr));
                Json::Obj(root).to_json_string()
            }
            "open" => {
                let Some(path_s) = v.get("path").and_then(|x| x.as_str()) else {
                    return r#"{"ok":false,"error":"missing path"}"#.to_owned();
                };
                let focus = v.get("focus").and_then(|x| x.as_bool()).unwrap_or(true);
                let line = v.get("line").and_then(|x| x.as_u64()).map(|n| n as usize);
                self.open_path(Path::new(path_s), focus, line);
                if focus {
                    unsafe { let _ = SetForegroundWindow(self.hwnd); }
                }
                r#"{"ok":true}"#.to_owned()
            }
            "read" => {
                let Some(t) = self.tabs.get(tab_idx) else {
                    return r#"{"ok":false,"error":"invalid tab"}"#.to_owned();
                };
                if t.ephemeral {
                    return r#"{"ok":false,"error":"ephemeral tab is private"}"#.to_owned();
                }
                let total = t.engine.line_count();
                let start1 = v.get("start_line").and_then(|x| x.as_u64()).unwrap_or(1) as usize;
                let end1 = v.get("end_line").and_then(|x| x.as_u64()).unwrap_or(total as u64) as usize;
                let s0 = start1.saturating_sub(1).min(total.saturating_sub(1));
                let e0 = end1.saturating_sub(1).min(total.saturating_sub(1));
                let text = if e0 >= s0 {
                    let bs = t.engine.line_start_byte(s0);
                    let be = t.engine.line_end_byte(e0, true);
                    t.engine.slice_to_string(bs, be.min(bs + 2 * 1024 * 1024))
                } else {
                    String::new()
                };
                let mut m = Json::obj();
                m.insert("ok".into(), Json::Bool(true));
                m.insert("lines".into(), Json::Int(total as i64));
                m.insert("start_line".into(), Json::Int((s0 + 1) as i64));
                m.insert("end_line".into(), Json::Int((e0 + 1) as i64));
                m.insert("text".into(), Json::Str(text));
                Json::Obj(m).to_json_string()
            }
            "insert" => {
                let Some(text) = v.get("text").and_then(|x| x.as_str()) else {
                    return r#"{"ok":false,"error":"missing text"}"#.to_owned();
                };
                let Some(t) = self.tabs.get_mut(tab_idx) else {
                    return r#"{"ok":false,"error":"invalid tab"}"#.to_owned();
                };
                if t.ephemeral {
                    return r#"{"ok":false,"error":"ephemeral tab is private"}"#.to_owned();
                }
                let pos = if v.get("end").and_then(|x| x.as_bool()).unwrap_or(false) {
                    t.engine.len_bytes()
                } else if let Some(b) = v.get("byte").and_then(|x| x.as_u64()) {
                    b as usize
                } else if let Some(l1) = v.get("line").and_then(|x| x.as_u64()) {
                    let l0 = (l1 as usize).saturating_sub(1).min(t.engine.line_count().saturating_sub(1));
                    let c1 = v.get("col").and_then(|x| x.as_u64()).unwrap_or(1) as usize;
                    let ls = t.engine.line_start_byte(l0);
                    let lt = t.engine.line_text(l0);
                    let mut bc = 0usize;
                    for (i, ch) in lt.chars().enumerate() {
                        if i + 1 >= c1 { break; }
                        bc += ch.len_utf8();
                    }
                    ls + bc
                } else {
                    t.cursor
                };
                let actual = t.engine.insert(pos, text);
                t.cursor = actual + text.len();
                t.anchor = t.cursor;
                t.revision += 1;
                t.history.record(t.engine.clone(), t.cursor, t.anchor, "IPC insert", CoalesceKind::None);
                self.arm_wal_timer();
                self.request_redraw();
                let mut m = Json::obj();
                m.insert("ok".into(), Json::Bool(true));
                m.insert("byte".into(), Json::Int(actual as i64));
                Json::Obj(m).to_json_string()
            }
            "append" => {
                let Some(text) = v.get("text").and_then(|x| x.as_str()) else {
                    return r#"{"ok":false,"error":"missing text"}"#.to_owned();
                };
                let Some(t) = self.tabs.get_mut(tab_idx) else {
                    return r#"{"ok":false,"error":"invalid tab"}"#.to_owned();
                };
                if t.ephemeral {
                    return r#"{"ok":false,"error":"ephemeral tab is private"}"#.to_owned();
                }
                let end = t.engine.len_bytes();
                t.engine.insert(end, text);
                t.cursor = t.engine.len_bytes();
                t.anchor = t.cursor;
                t.revision += 1;
                t.history.record(t.engine.clone(), t.cursor, t.anchor, "IPC append", CoalesceKind::None);
                self.arm_wal_timer();
                self.request_redraw();
                r#"{"ok":true}"#.to_owned()
            }
            "replace_lines" => {
                let Some(text) = v.get("text").and_then(|x| x.as_str()) else {
                    return r#"{"ok":false,"error":"missing text"}"#.to_owned();
                };
                let Some(s1) = v.get("start_line").and_then(|x| x.as_u64()) else {
                    return r#"{"ok":false,"error":"missing start_line"}"#.to_owned();
                };
                let e1 = v.get("end_line").and_then(|x| x.as_u64()).unwrap_or(s1);
                let Some(t) = self.tabs.get_mut(tab_idx) else {
                    return r#"{"ok":false,"error":"invalid tab"}"#.to_owned();
                };
                if t.ephemeral {
                    return r#"{"ok":false,"error":"ephemeral tab is private"}"#.to_owned();
                }
                let total = t.engine.line_count();
                let s0 = (s1 as usize).saturating_sub(1).min(total.saturating_sub(1));
                let e0 = (e1 as usize).saturating_sub(1).min(total.saturating_sub(1));
                let bs = t.engine.line_start_byte(s0);
                let be = t.engine.line_end_byte(e0, false);
                let after = t.engine.replace(bs, be, text);
                t.cursor = after;
                t.anchor = after;
                t.revision += 1;
                t.history.record(t.engine.clone(), after, after, "IPC edit", CoalesceKind::None);
                self.arm_wal_timer();
                self.request_redraw();
                r#"{"ok":true}"#.to_owned()
            }
            "save" => {
                let p_opt = v
                    .get("path")
                    .and_then(|x| x.as_str())
                    .map(PathBuf::from)
                    .or_else(|| self.tabs.get(tab_idx).and_then(|t| t.path.clone()));
                let Some(p) = p_opt else {
                    return r#"{"ok":false,"error":"no path for untitled tab"}"#.to_owned();
                };
                let ok = self.save_tab_to_path(tab_idx, &p);
                let mut m = Json::obj();
                m.insert("ok".into(), Json::Bool(ok));
                Json::Obj(m).to_json_string()
            }
            "goto" => {
                let line = v.get("line").and_then(|x| x.as_u64()).unwrap_or(1) as usize;
                let col = v.get("col").and_then(|x| x.as_u64()).unwrap_or(1) as usize;
                if tab_idx < self.tabs.len() {
                    self.ui.active_tab = tab_idx;
                    self.ui.focused_pane = 0;
                    self.goto_line(line, col);
                    r#"{"ok":true}"#.to_owned()
                } else {
                    r#"{"ok":false,"error":"invalid tab"}"#.to_owned()
                }
            }
            "search" => {
                let Some(q) = v.get("query").and_then(|x| x.as_str()) else {
                    return r#"{"ok":false,"error":"missing query"}"#.to_owned();
                };
                let Some(t) = self.tabs.get(tab_idx) else {
                    return r#"{"ok":false,"error":"invalid tab"}"#.to_owned();
                };
                if t.ephemeral {
                    return r#"{"ok":false,"error":"ephemeral tab is private"}"#.to_owned();
                }
                let opts = SearchOptions {
                    regex: v.get("regex").and_then(|x| x.as_bool()).unwrap_or(false),
                    case_sensitive: v.get("case").and_then(|x| x.as_bool()).unwrap_or(false),
                    max_results: v.get("max").and_then(|x| x.as_u64()).unwrap_or(100) as usize,
                };
                match find_all(&t.engine, q, opts) {
                    Ok(hits) => {
                        let arr = hits
                            .into_iter()
                            .map(|h| {
                                let (ln, cb) = t.engine.byte_to_line_col(h.start);
                                let mut o = Json::obj();
                                o.insert("line".into(), Json::Int((ln + 1) as i64));
                                o.insert("col_byte".into(), Json::Int((cb + 1) as i64));
                                o.insert("start".into(), Json::Int(h.start as i64));
                                o.insert("end".into(), Json::Int(h.end as i64));
                                Json::Obj(o)
                            })
                            .collect();
                        let mut root = Json::obj();
                        root.insert("ok".into(), Json::Bool(true));
                        root.insert("matches".into(), Json::Arr(arr));
                        Json::Obj(root).to_json_string()
                    }
                    Err(e) => {
                        let mut root = Json::obj();
                        root.insert("ok".into(), Json::Bool(false));
                        root.insert("error".into(), Json::Str(e));
                        Json::Obj(root).to_json_string()
                    }
                }
            }
            "history" => {
                let Some(t) = self.tabs.get(tab_idx) else {
                    return r#"{"ok":false,"error":"invalid tab"}"#.to_owned();
                };
                if t.ephemeral {
                    return r#"{"ok":false,"error":"ephemeral tab is private"}"#.to_owned();
                }
                let arr = t
                    .history
                    .outline()
                    .into_iter()
                    .map(|e| {
                        let mut o = Json::obj();
                        o.insert("id".into(), Json::Int(e.id as i64));
                        if let Some(p) = e.parent { o.insert("parent".into(), Json::Int(p as i64)); }
                        o.insert("current".into(), Json::Bool(e.is_current));
                        o.insert("saved".into(), Json::Bool(e.saved));
                        o.insert("label".into(), Json::Str(e.label));
                        o.insert("bytes".into(), Json::Int(e.bytes as i64));
                        o.insert("lines".into(), Json::Int(e.lines as i64));
                        Json::Obj(o)
                    })
                    .collect();
                let mut root = Json::obj();
                root.insert("ok".into(), Json::Bool(true));
                root.insert("nodes".into(), Json::Arr(arr));
                Json::Obj(root).to_json_string()
            }
            "undo" => { self.undo(); r#"{"ok":true}"#.to_owned() }
            "redo" => { self.redo(); r#"{"ok":true}"#.to_owned() }
            "theme" => {
                if let Some(name) = v.get("name").and_then(|x| x.as_str()) {
                    self.set_theme(ThemeKind::from_name(name));
                } else {
                    self.set_theme(self.theme_kind.next());
                }
                let mut root = Json::obj();
                root.insert("ok".into(), Json::Bool(true));
                root.insert("theme".into(), Json::Str(self.theme_kind.name().to_owned()));
                Json::Obj(root).to_json_string()
            }
            "wrap" => {
                if let Some(b) = v.get("enabled").and_then(|x| x.as_bool()) {
                    self.ui.word_wrap = b;
                    self.settings.word_wrap = b;
                    self.painter.invalidate_cache();
                    self.request_redraw();
                } else {
                    self.toggle_wrap();
                }
                let mut root = Json::obj();
                root.insert("ok".into(), Json::Bool(true));
                root.insert("wrap".into(), Json::Bool(self.ui.word_wrap));
                Json::Obj(root).to_json_string()
            }
            "ghost" => {
                self.new_tab(true);
                r#"{"ok":true,"ephemeral":true}"#.to_owned()
            }
            "split" => {
                let mode = v.get("mode").and_then(|x| x.as_str()).unwrap_or("side");
                match mode {
                    "diff" => self.run_command("diff_toggle"),
                    "none" | "off" => {
                        self.ui.split_mode = SplitMode::None;
                        self.ui.focused_pane = 0;
                        self.request_redraw();
                    }
                    _ => self.run_command("split_toggle"),
                }
                r#"{"ok":true}"#.to_owned()
            }
            "clean" => {
                self.run_command("clean_md");
                r#"{"ok":true}"#.to_owned()
            }
            "close" => {
                unsafe { let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)); }
                r#"{"ok":true}"#.to_owned()
            }
            _ => r#"{"ok":false,"error":"unknown cmd"}"#.to_owned(),
        }
    }
}

fn compute_delete_span(engine: &TextEngine, pos: usize, forward: bool, word: bool) -> (usize, usize) {
    let (line, col_b) = engine.byte_to_line_col(pos);
    let ls = engine.line_start_byte(line);
    if forward {
        if pos >= engine.len_bytes() {
            return (pos, pos);
        }
        let le = engine.line_end_byte(line, false);
        if pos == le {
            (pos, engine.line_end_byte(line, true))
        } else {
            let lt = engine.line_text(line);
            let end_rel = if word { next_word(&lt, col_b) } else { next_grapheme(&lt, col_b) };
            (pos, ls + end_rel)
        }
    } else {
        if pos == 0 {
            return (0, 0);
        }
        if pos == ls {
            let prev_end = engine.line_end_byte(line - 1, false);
            (prev_end, pos)
        } else {
            let lt = engine.line_text(line);
            let start_rel = if word { prev_word(&lt, col_b) } else { prev_grapheme(&lt, col_b) };
            (ls + start_rel, pos)
        }
    }
}

#[inline]
fn ctrl_down() -> bool {
    unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 }
}

#[inline]
fn shift_down() -> bool {
    unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 }
}

#[inline]
fn alt_down() -> bool {
    unsafe { (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 }
}

fn strip_verbatim(path: PathBuf) -> PathBuf {
    if let Some(s) = path.to_str() {
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path
}

fn to_wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn set_clipboard_text(hwnd: HWND, text: &str) -> bool {
    let wide = to_wide_str(text);
    let byte_len = wide.len() * 2;
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() { return false; }
        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            let _ = CloseClipboard();
            return false;
        };
        let dst = GlobalLock(hmem) as *mut u16;
        if !dst.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            let _ = GlobalUnlock(hmem);
            let _ = SetClipboardData(CF_UNICODETEXT_U32, Some(windows::Win32::Foundation::HANDLE(hmem.0)));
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
        if ptr.is_null() {
            let _ = CloseClipboard();
            return None;
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 { len += 1; }
        let slice = std::slice::from_raw_parts(ptr, len);
        let out = String::from_utf16_lossy(slice);
        let _ = GlobalUnlock(hmem);
        let _ = CloseClipboard();
        Some(out)
    }
}

impl WindowState {
    fn toggle_vault(&mut self) {
        self.ui.vault.open = !self.ui.vault.open;
        self.settings.vault_open = self.ui.vault.open;
        if self.ui.vault.open {
            let _ = self.refresh_vault(true);
        } else {
            self.ui.vault.search_focused = false;
        }
        self.painter.invalidate_cache();
        self.request_redraw();
    }

    fn open_vault_view(&mut self, view: VaultView) {
        self.ui.vault.open = true;
        self.settings.vault_open = true;
        self.ui.vault.view = view;
        self.ui.vault.search_focused = false;
        let _ = self.refresh_vault(true);
        self.painter.invalidate_cache();
        self.request_redraw();
    }

    fn refresh_vault(&mut self, create_if_missing: bool) -> Result<(), String> {
        self.vault.sync_vault(create_if_missing)?;
        let trashed_only = self.ui.vault.view == VaultView::Trash;
        let tag_ref = self.ui.vault.tag_filter.as_deref();
        if self.ui.vault.search_query.trim().is_empty() {
            self.ui.vault.notes = self.vault.list_notes(trashed_only, tag_ref, 300);
        } else {
            self.ui.vault.notes = self
                .vault
                .search_hybrid(&self.ui.vault.search_query, tag_ref, trashed_only, 300)
                .into_iter()
                .map(|h| h.note)
                .collect();
        }
        self.ui.vault.tags = self.vault.list_all_tags();
        self.ui.vault.locked_notes = self.vault.list_locked_notes();
        self.ui.vault.tasks = self.vault.list_tasks(true, 200);
        self.ui.vault.boards = self.vault.list_boards();
        let (days, mnotes) = self
            .vault
            .list_calendar_month(self.ui.vault.cal_year, self.ui.vault.cal_month);
        self.ui.vault.cal_days = days;
        self.ui.vault.cal_notes = mnotes;
        self.ui.vault.graph = self.vault.build_graph_data(120);
        self.ui.vault.media = scan_vault_media(&self.vault.vault_root);
        self.ui.popup.links = self.vault.list_note_titles();
        self.refresh_related_notes();
        Ok(())
    }

    fn refresh_related_notes(&mut self) {
        if self.tabs.is_empty() {
            self.ui.vault.related.clear();
            self.ui.vault.active_note_meta = None;
            return;
        }
        let tab = self.active_tab();
        if tab.is_markdown && !tab.ephemeral {
            let full_len = tab.engine.len_bytes().min(64 * 1024);
            let txt = tab.engine.slice_to_string(0, full_len);
            let parsed = parse_note_metadata(&txt, &tab.title);
            self.ui.vault.mindmap = parse_outline_tree(&txt, &tab.title);
            self.ui.vault.active_note_meta = Some(parsed);
        } else {
            self.ui.vault.active_note_meta = None;
            self.ui.vault.mindmap = Default::default();
        }
        if !self.vault.vault_root.exists() {
            self.ui.vault.related.clear();
            return;
        }
        let tab = self.active_tab();
        if tab.ephemeral || tab.engine.len_bytes() < 16 {
            self.ui.vault.related.clear();
            return;
        }
        let max_lines = tab.engine.line_count().min(60);
        let mut snippet = String::new();
        for l in 0..max_lines {
            let (lt, _) = tab.engine.line_text_bounded(l, 256);
            snippet.push_str(&lt);
            snippet.push('\n');
        }
        self.ui.vault.related =
            self.vault
                .related_notes(tab.path.as_deref(), &tab.title, "", &snippet, 5);
    }

    fn open_vault_note(&mut self, abs_path: &Path) {
        if !abs_path.exists() {
            return;
        }
        self.open_path(abs_path, true, None);
        self.ui.vault.search_focused = false;
        self.ui.vault.related_open = false;
        if !matches!(self.ui.vault.view, VaultView::Notes | VaultView::Trash) {
            self.ui.vault.view = VaultView::Notes;
        }
        self.painter.invalidate_cache();
        self.refresh_related_notes();
        self.request_redraw();
    }

    fn create_new_vault_note(&mut self) {
        let q = self.ui.vault.search_query.trim().to_owned();
        let res = self.vault.create_note(&q, "", None, slate_core::CardColor::None, &[]);
        if let Ok(path) = res {
            self.ui.vault.open = true;
            self.settings.vault_open = true;
            self.ui.vault.view = VaultView::Notes;
            let _ = self.refresh_vault(true);
            self.open_vault_note(&path);
            self.show_toast("Created Note");
        }
    }

    fn open_quick_capture_from_hotkey(&mut self) {
        unsafe {
            if IsZoomed(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_MAXIMIZE);
            } else {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
        self.ui.overlay = OverlayKind::QuickCapture;
        self.ui.overlay_input.clear();
        self.ui.vault.search_focused = false;
        self.request_redraw();
    }

    fn submit_quick_capture(&mut self) {
        let text = self.ui.overlay_input.trim().to_owned();
        if text.is_empty() {
            self.ui.overlay = OverlayKind::None;
            self.request_redraw();
            return;
        }
        let payload = if self.ui.vault.quick_capture_todo
            && !text.starts_with("- [")
            && !text.to_ascii_lowercase().starts_with("todo:")
        {
            format!("todo: {text}")
        } else {
            text
        };
        match self.vault.quick_capture(&payload) {
            Ok(path) => {
                if let Some(t) = self.tabs.iter().position(|t| t.path.as_deref() == Some(path.as_path())) {
                    if !self.tabs[t].is_dirty() {
                        self.reload_tab_from_disk(&path);
                    }
                }
                if self.ui.vault.open {
                    let _ = self.refresh_vault(true);
                }
                self.ui.overlay = OverlayKind::None;
                self.ui.overlay_input.clear();
                self.show_toast("Captured to Daily");
            }
            Err(e) => {
                self.show_toast(format!("Capture failed: {e}"));
            }
        }
    }

    fn handle_vault_click(&mut self, hit: HitRegion, click_x: f32, click_y: f32) {
        match hit {
            HitRegion::TitleCommandPill => self.open_overlay(OverlayKind::Palette),
            HitRegion::TitleCaptureBtn => self.open_quick_capture_from_hotkey(),
            HitRegion::TitleThemeBtn => self.set_theme(self.theme_kind.next()),
            HitRegion::VaultNewNote => self.create_new_vault_note(),
            HitRegion::VaultViewTab(v) => {
                self.ui.vault.view = v;
                self.ui.vault.workspace_scroll = 0.0;
                self.ui.vault.search_focused = false;
                self.ui.vault.task_input_focused = false;
                let _ = self.refresh_vault(true);
                self.painter.invalidate_cache();
                self.request_redraw();
            }
            HitRegion::VaultSearchBox => {
                self.ui.vault.search_focused = true;
                self.ui.vault.task_input_focused = false;
                self.request_redraw();
            }
            HitRegion::VaultTaskInput => {
                self.ui.vault.task_input_focused = true;
                self.ui.vault.search_focused = false;
                self.request_redraw();
            }
            HitRegion::VaultBoardAdd(ci) => {
                let bname = self.ui.vault.boards.get(ci).map(|c| c.name.clone()).unwrap_or_else(|| "Inbox".to_owned());
                if let Ok(p) = self.vault.create_note("", "", Some(&bname), CardColor::None, &[]) {
                    let _ = self.refresh_vault(true);
                    self.open_vault_note(&p);
                    self.show_toast(format!("New card in {bname}"));
                }
            }
            HitRegion::VaultCalNewEntry => {
                let (y, m, d) = (self.ui.vault.cal_year, self.ui.vault.cal_month, self.ui.vault.cal_selected_day.unwrap_or_else(|| local_now_parts().2));
                let daily_dir = self.vault.vault_root.join("Daily");
                let _ = std::fs::create_dir_all(&daily_dir);
                let path = daily_dir.join(format!("{y:04}-{m:02}-{d:02}.md"));
                if !path.exists() {
                    let content = format!("---\ncreated: {y:04}-{m:02}-{d:02}\nboard: Inbox\ntags: [daily]\n---\n\n# Daily {y:04}-{m:02}-{d:02}\n\n");
                    let _ = std::fs::write(&path, content);
                }
                let _ = self.refresh_vault(true);
                self.open_vault_note(&path);
            }
            HitRegion::VaultMindMapNode(idx) => {
                if let Some(node) = self.ui.vault.mindmap.nodes.get(idx) {
                    let line1 = node.line_num + 1;
                    self.ui.vault.view = VaultView::Notes;
                    self.goto_line(line1, 1);
                    self.painter.invalidate_cache();
                    self.request_redraw();
                }
            }
            HitRegion::VaultInkCanvas => {
                let m = self.painter.last_metrics;
                unsafe { SetCapture(self.hwnd); }
                self.ui.vault.ink.begin_stroke(click_x - (m.vault_w + 20.0), click_y - (m.editor_top + 62.0));
                self.request_redraw();
            }
            HitRegion::VaultInkTool(t) => {
                self.ui.vault.ink.tool = match t { 1 => InkTool::Highlighter, 2 => InkTool::Eraser, _ => InkTool::Pen };
                self.request_redraw();
            }
            HitRegion::VaultInkColor(ci) => {
                if let Some(&rgb) = INK_PALETTE.get(ci) {
                    self.ui.vault.ink.color_rgb = rgb;
                    if self.ui.vault.ink.tool == InkTool::Eraser {
                        self.ui.vault.ink.tool = InkTool::Pen;
                    }
                    self.request_redraw();
                }
            }
            HitRegion::VaultInkPaper => {
                self.ui.vault.ink.paper = match self.ui.vault.ink.paper {
                    PaperStyle::DotGrid => PaperStyle::Ruled,
                    PaperStyle::Ruled => PaperStyle::Blank,
                    PaperStyle::Blank => PaperStyle::DotGrid,
                };
                self.request_redraw();
            }
            HitRegion::VaultInkUndo => { self.ui.vault.ink.undo(); self.request_redraw(); }
            HitRegion::VaultInkClear => { self.ui.vault.ink.clear(); self.request_redraw(); }
            HitRegion::VaultInkEmbed => {
                if !self.ui.vault.ink.strokes.is_empty() {
                    if let Ok((_p, rel)) = self.ui.vault.ink.save_to_vault_assets(&self.vault.vault_root) {
                        self.ui.vault.ink.clear();
                        self.ui.vault.view = VaultView::Notes;
                        self.insert_user_text(&format!("\n![sketch]({rel})\n"));
                        let _ = self.refresh_vault(true);
                        self.show_toast("Sketch embedded");
                    }
                }
            }
            HitRegion::VaultMediaItem(idx) => {
                if let Some(item) = self.ui.vault.media.get(idx).cloned() {
                    match item.kind {
                        MediaKind::Audio => {
                            if self.voice.playing_file.as_deref() == Some(item.abs_path.as_path()) {
                                self.voice.stop_playback();
                                self.show_toast("Playback stopped");
                            } else {
                                let _ = self.voice.play_file(&item.abs_path);
                                self.show_toast("Playing voice memo");
                            }
                        }
                        _ => {
                            self.ui.vault.view = VaultView::Notes;
                            self.insert_user_text(&format!("\n![{}]({})\n", item.name, item.rel_path));
                            self.show_toast("Embedded in note");
                        }
                    }
                }
            }
            HitRegion::VaultLockedCard(idx) => {
                if let Some(n) = self.ui.vault.locked_notes.get(idx).cloned() {
                    self.ui.vault.pending_unlock_path = Some(n.abs_path);
                    self.ui.overlay = OverlayKind::UnlockNote;
                    self.ui.overlay_input.clear();
                    self.request_redraw();
                }
            }
            HitRegion::VaultVoiceToggle | HitRegion::PropVoiceBtn => self.toggle_voice_memo(),
            HitRegion::PropBoardCycle => {
                let cur = self.ui.vault.active_note_meta.as_ref().and_then(|m| m.board.as_deref()).unwrap_or("Inbox");
                let next = match cur { "Inbox" => "Active", "Active" => "Done", _ => "Inbox" };
                self.set_active_note_frontmatter("board", Some(next));
            }
            HitRegion::PropColorDot(i) => {
                let col = match i { 1 => Some("sky"), 2 => Some("amber"), 3 => Some("rose"), 4 => Some("mint"), 5 => Some("violet"), _ => None };
                self.set_active_note_frontmatter("color", col);
            }
            HitRegion::PropPinToggle => {
                let pinned = self.ui.vault.active_note_meta.as_ref().map(|m| m.pinned).unwrap_or(false);
                self.set_active_note_frontmatter("pinned", if pinned { None } else { Some("true") });
            }
            HitRegion::PropLockToggle => self.open_lock_modal(),
            HitRegion::PropFormatBtn => self.format_active_note(),
            HitRegion::PropMindMapBtn => self.open_vault_view(VaultView::MindMap),
            HitRegion::PropExportBtn => self.export_active_note_png(),
            HitRegion::PropRawToggle => self.run_command("clean_md"),
            HitRegion::VaultSearchClear => {
                self.ui.vault.search_query.clear();
                let _ = self.refresh_vault(false);
                self.request_redraw();
            }
            HitRegion::VaultTagChip(idx) => {
                if idx == usize::MAX {
                    self.ui.vault.tag_filter = None;
                } else if let Some((tag, _)) = self.ui.vault.tags.get(idx) {
                    let clicked = tag.clone();
                    if self.ui.vault.tag_filter.as_deref() == Some(clicked.as_str()) {
                        self.ui.vault.tag_filter = None;
                    } else {
                        self.ui.vault.tag_filter = Some(clicked);
                    }
                }
                self.ui.vault.drawer_scroll = 0.0;
                let _ = self.refresh_vault(false);
                self.request_redraw();
            }
            HitRegion::VaultCard(idx) => {
                if let Some(n) = self.ui.vault.notes.get(idx).cloned() {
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
            HitRegion::VaultCardColor(idx) => {
                if let Some(n) = self.ui.vault.notes.get(idx).cloned() {
                    let next = n.color.next();
                    let val = if next == slate_core::CardColor::None {
                        None
                    } else {
                        Some(next.as_str())
                    };
                    let _ = self.vault.set_note_meta(&n.abs_path, "color", val);
                    self.sync_open_tab_from_disk(&n.abs_path);
                    let _ = self.refresh_vault(false);
                    self.request_redraw();
                }
            }
            HitRegion::VaultCardTrash(idx) => {
                if let Some(n) = self.ui.vault.notes.get(idx).cloned() {
                    if n.trashed {
                        let _ = self.vault.restore_note(&n.abs_path);
                        self.show_toast("Restored Note");
                    } else {
                        let _ = self.vault.trash_note(&n.abs_path);
                        self.show_toast("Moved to Trash");
                    }
                    let _ = self.refresh_vault(false);
                    self.request_redraw();
                }
            }
            HitRegion::VaultTaskToggle(idx) => {
                if let Some(t) = self.ui.vault.tasks.get(idx).cloned() {
                    if self.vault.toggle_task(&t.abs_path, t.line_num).is_ok() {
                        self.sync_open_tab_from_disk(&t.abs_path);
                        let _ = self.refresh_vault(false);
                        self.request_redraw();
                    }
                }
            }
            HitRegion::VaultTaskOpen(idx) => {
                if let Some(t) = self.ui.vault.tasks.get(idx).cloned() {
                    self.open_path(&t.abs_path, true, Some(t.line_num + 1));
                    self.ui.vault.view = VaultView::Notes;
                    self.painter.invalidate_cache();
                    self.request_redraw();
                }
            }
            HitRegion::VaultBoardCard(ci, card_i) => {
                if let Some(n) = self.ui.vault.boards.get(ci).and_then(|c| c.notes.get(card_i)).cloned() {
                    self.open_vault_note(&n.abs_path);
                }
            }
            HitRegion::VaultBoardMove(ci, card_i, dir) => {
                let target_ci = if dir < 0 { ci.saturating_sub(1) } else { ci + 1 };
                let target_name = self.ui.vault.boards.get(target_ci).map(|c| c.name.clone());
                let card = self.ui.vault.boards.get(ci).and_then(|c| c.notes.get(card_i)).cloned();
                if let (Some(board_name), Some(n)) = (target_name, card) {
                    let _ = self.vault.set_note_meta(&n.abs_path, "board", Some(&board_name));
                    self.sync_open_tab_from_disk(&n.abs_path);
                    let _ = self.refresh_vault(false);
                    self.request_redraw();
                }
            }
            HitRegion::VaultCalPrev => {
                if self.ui.vault.cal_month <= 1 {
                    self.ui.vault.cal_month = 12;
                    self.ui.vault.cal_year -= 1;
                } else {
                    self.ui.vault.cal_month -= 1;
                }
                self.ui.vault.cal_selected_day = None;
                let _ = self.refresh_vault(false);
                self.request_redraw();
            }
            HitRegion::VaultCalNext => {
                if self.ui.vault.cal_month >= 12 {
                    self.ui.vault.cal_month = 1;
                    self.ui.vault.cal_year += 1;
                } else {
                    self.ui.vault.cal_month += 1;
                }
                self.ui.vault.cal_selected_day = None;
                let _ = self.refresh_vault(false);
                self.request_redraw();
            }
            HitRegion::VaultCalToday => {
                let (y, m, d, _, _) = local_now_parts();
                self.ui.vault.cal_year = y;
                self.ui.vault.cal_month = m;
                self.ui.vault.cal_selected_day = Some(d);
                let _ = self.refresh_vault(false);
                self.request_redraw();
            }
            HitRegion::VaultCalDay(day) => {
                self.ui.vault.cal_selected_day = Some(day);
                let y = self.ui.vault.cal_year;
                let m = self.ui.vault.cal_month;
                let daily = self.vault.vault_root.join("Daily").join(format!("{y:04}-{m:02}-{day:02}.md"));
                if daily.exists() {
                    self.open_vault_note(&daily);
                } else {
                    self.request_redraw();
                }
            }
            HitRegion::VaultCalNote(idx) => {
                if let Some(n) = self.ui.vault.cal_notes.get(idx).cloned() {
                    self.open_vault_note(&n.abs_path);
                }
            }
            HitRegion::VaultGraphNode(idx) => {
                if let Some(node) = self.ui.vault.graph.nodes.get(idx) {
                    let abs = self.vault.vault_root.join(node.rel_path.replace('/', "\\"));
                    self.open_vault_note(&abs);
                }
            }
            HitRegion::PopupRow(idx) => {
                self.apply_inline_popup(idx);
            }
            HitRegion::QuickCaptureTodoToggle => {
                self.ui.vault.quick_capture_todo = !self.ui.vault.quick_capture_todo;
                self.request_redraw();
            }
            HitRegion::QuickCaptureSubmit => match self.ui.overlay {
                OverlayKind::LockNote => self.submit_lock_note(),
                OverlayKind::UnlockNote => self.submit_unlock_note(),
                _ => self.submit_quick_capture(),
            },
            HitRegion::RelatedPopoverItem(idx) => {
                if let Some(hit) = self.ui.vault.related.get(idx).cloned() {
                    self.open_vault_note(&hit.note.abs_path);
                }
            }
            _ => {}
        }
    }

    fn sync_open_tab_from_disk(&mut self, path: &Path) {
        if let Some(idx) = self.tabs.iter().position(|t| t.path.as_deref() == Some(path)) {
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

    fn handle_markdown_checkbox_click(&mut self, pos: usize) -> bool {
        let idx = self.editing_tab_idx();
        if !self.tabs[idx].is_markdown || self.tabs[idx].read_only {
            return false;
        }
        let (line_idx, col_b) = self.tabs[idx].engine.byte_to_line_col(pos);
        let lt = self.tabs[idx].engine.line_text(line_idx);
        let Some((bracket_rel, _done)) = parse_task_prefix(&lt) else {
            return false;
        };
        if col_b > bracket_rel + 4 {
            return false;
        }
        let Some(new_done) = toggle_task_line(&mut self.tabs[idx].engine, line_idx) else {
            return false;
        };
        let cur = self.tabs[idx].cursor.min(self.tabs[idx].engine.len_bytes());
        self.tabs[idx].cursor = cur;
        self.tabs[idx].anchor = cur;
        self.tabs[idx].revision += 1;
        let snap = self.tabs[idx].engine.clone();
        self.tabs[idx].history.record(snap, cur, cur, "Toggle Task", CoalesceKind::None);
        self.painter.invalidate_cache();
        self.arm_wal_timer();
        if let Some(p) = self.tabs[idx].path.clone() {
            if p.starts_with(&self.vault.vault_root) {
                let _ = self.save_tab_to_path(idx, &p);
            }
        }
        self.show_toast(if new_done { "Task done" } else { "Task reopened" });
        self.request_redraw();
        true
    }

    fn handle_wikilink_ctrl_click(&mut self, pos: usize) -> bool {
        let tab = self.active_tab();
        if !tab.is_markdown {
            return false;
        }
        let (line_idx, col_b) = tab.engine.byte_to_line_col(pos);
        let lt = tab.engine.line_text(line_idx);
        let before = &lt[..col_b.min(lt.len())];
        let after = &lt[col_b.min(lt.len())..];
        let Some(open_rel) = before.rfind("[[") else { return false };
        if before[open_rel + 2..].contains("]]") {
            return false;
        }
        let Some(close_rel) = after.find("]]") else { return false };
        let inner = format!("{}{}", &before[open_rel + 2..], &after[..close_rel]);
        let target = inner.split('|').next().unwrap_or(&inner).split('#').next().unwrap_or(&inner).trim();
        if target.is_empty() {
            return false;
        }
        if let Some(existing) = self.vault.resolve_wikilink(target) {
            self.open_vault_note(&existing);
        } else if let Ok(created) = self.vault.create_note(target, "", None, slate_core::CardColor::None, &[]) {
            let _ = self.refresh_vault(true);
            self.open_vault_note(&created);
            self.show_toast(format!("Created [[{target}]]"));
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
        let tab_c = self.active_tab().clone();
        if !tab_c.is_markdown || !tab_c.extra_carets.is_empty() || self.ui.overlay != OverlayKind::None {
            self.ui.popup.kind = EditorPopupKind::None;
            return;
        }
        let (line_idx, col_b) = tab_c.engine.byte_to_line_col(tab_c.cursor);
        let ls = tab_c.engine.line_start_byte(line_idx);
        let lt = tab_c.engine.line_text(line_idx);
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
                let valid_boundary =
                    before_slash.trim().is_empty() || before_slash.ends_with(' ') || before_slash.ends_with('\t');
                if valid_boundary
                    && q.len() <= 16
                    && !q.chars().any(char::is_whitespace)
                {
                    next_kind = EditorPopupKind::Slash;
                    next_trigger = ls + slash_pos;
                    next_query = q.to_owned();
                }
            }
        }

        if next_kind == EditorPopupKind::None {
            self.ui.popup.kind = EditorPopupKind::None;
            return;
        }

        if next_kind == EditorPopupKind::WikiLink && self.ui.popup.links.is_empty() {
            if self.vault.vault_root.exists() {
                let _ = self.vault.sync_vault(false);
                self.ui.popup.links = self.vault.list_note_titles();
            }
        }

        let ui_c = self.ui.clone();
        let cx = self.painter.caret_visual_x(&tab_c, tab_c.cursor, &ui_c);
        let m = self.painter.last_metrics;
        let vrow = tab_c.display.logical_to_visual_row(line_idx);
        let ax = m.primary.text_x + cx - if ui_c.word_wrap { 0.0 } else { tab_c.scroll_x };
        let ay = m.primary.y + 10.0 + ((vrow as f64 - tab_c.scroll_line) as f32 + 1.0) * m.line_h;

        if self.ui.popup.kind != next_kind || self.ui.popup.query != next_query {
            self.ui.popup.selected = 0;
        }
        self.ui.popup.kind = next_kind;
        self.ui.popup.trigger_byte = next_trigger;
        self.ui.popup.query = next_query;
        self.ui.popup.anchor_x = ax;
        self.ui.popup.anchor_y = ay;
    }

    fn apply_inline_popup(&mut self, slot: usize) {
        let kind = self.ui.popup.kind;
        if kind == EditorPopupKind::None {
            return;
        }
        let trigger = self.ui.popup.trigger_byte;
        let replacement: Option<String> = match kind {
            EditorPopupKind::Slash => {
                let opts = filter_slash_options(&self.ui.popup.query);
                opts.get(slot).map(|(_, opt)| match opt.id {
                    "h1" => "# ".to_owned(),
                    "h2" => "## ".to_owned(),
                    "task" => "- [ ] ".to_owned(),
                    "bullet" => "- ".to_owned(),
                    "quote" => "> ".to_owned(),
                    "code" => "```\n\n```".to_owned(),
                    "callout" => "> [!NOTE] ".to_owned(),
                    "divider" => "---\n".to_owned(),
                    "today" => {
                        let (y, m, d, _, _) = local_now_parts();
                        format!("{y:04}-{m:02}-{d:02}")
                    }
                    "wikilink" => "[[".to_owned(),
                    _ => String::new(),
                })
            }
            EditorPopupKind::WikiLink => {
                let links = filter_wikilinks(&self.ui);
                links.get(slot).map(|(title, _)| format!("[[{title}]]"))
            }
            EditorPopupKind::None => None,
        };
        let Some(rep) = replacement else {
            self.ui.popup.kind = EditorPopupKind::None;
            return;
        };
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
        if rep == "[[" {
            self.update_inline_popup();
        }
        self.ensure_caret_visible();
        self.arm_wal_timer();
        self.sync_window_title();
        self.request_redraw();
    }

    fn submit_inline_task(&mut self) {
        let txt = self.ui.vault.task_input.trim().to_owned();
        if txt.is_empty() {
            return;
        }
        let payload = if txt.starts_with("- [") || txt.to_ascii_lowercase().starts_with("todo:") {
            txt
        } else {
            format!("todo: {txt}")
        };
        if self.vault.quick_capture(&payload).is_ok() {
            self.ui.vault.task_input.clear();
            let _ = self.refresh_vault(true);
            self.show_toast("Task added to Daily");
        }
        self.request_redraw();
    }

    fn set_active_note_frontmatter(&mut self, key: &str, value: Option<&str>) {
        let idx = self.editing_tab_idx();
        let len = self.tabs[idx].engine.len_bytes();
        let raw = self.tabs[idx].engine.slice_to_string(0, len);
        let updated = set_frontmatter_field(&raw, key, value);
        if updated != raw {
            let tab = &mut self.tabs[idx];
            tab.engine = TextEngine::from_text(&updated);
            tab.cursor = tab.cursor.min(tab.engine.len_bytes());
            tab.anchor = tab.cursor;
            tab.revision += 1;
            let snap = tab.engine.clone();
            tab.history.record(snap, tab.cursor, tab.anchor, "Update Properties", CoalesceKind::None);
            if let Some(p) = tab.path.clone() {
                if p.starts_with(&self.vault.vault_root) {
                    let _ = self.save_tab_to_path(idx, &p);
                }
            }
            self.painter.invalidate_cache();
            self.refresh_related_notes();
            if self.ui.vault.open {
                let _ = self.refresh_vault(false);
            }
            self.request_redraw();
        }
    }

    fn format_active_note(&mut self) {
        let idx = self.editing_tab_idx();
        if !self.tabs[idx].is_markdown || self.tabs[idx].read_only {
            return;
        }
        let len = self.tabs[idx].engine.len_bytes();
        let raw = self.tabs[idx].engine.slice_to_string(0, len);
        let formatted = smart_format_note(&raw);
        if formatted != raw {
            let tab = &mut self.tabs[idx];
            tab.engine = TextEngine::from_text(&formatted);
            tab.cursor = tab.cursor.min(tab.engine.len_bytes());
            tab.anchor = tab.cursor;
            tab.revision += 1;
            let snap = tab.engine.clone();
            tab.history.record(snap, tab.cursor, tab.anchor, "Smart Format", CoalesceKind::None);
            self.painter.invalidate_cache();
            self.refresh_related_notes();
            self.show_toast("Formatted Markdown");
        } else {
            self.show_toast("Already clean");
        }
    }

    fn export_active_note_png(&mut self) {
        let tab = self.active_tab();
        let len = tab.engine.len_bytes().min(128 * 1024);
        let md = tab.engine.slice_to_string(0, len);
        let stem = tab.title.trim_end_matches(".md").trim_end_matches(".txt");
        let exports_dir = self.vault.vault_root.join("exports");
        let out_path = exports_dir.join(format!("{stem}.png"));
        match export_note_to_png_card(&self.painter.d2d_factory, &self.painter.dwrite, &md, stem, self.theme_kind, &out_path) {
            Ok(p) => self.show_toast(format!("Exported {}", p.file_name().and_then(|s| s.to_str()).unwrap_or("card.png"))),
            Err(e) => self.show_toast(format!("Export failed: {e}")),
        }
    }

    fn open_lock_modal(&mut self) {
        let idx = self.editing_tab_idx();
        let len = self.tabs[idx].engine.len_bytes().min(2048);
        let head = self.tabs[idx].engine.slice_to_string(0, len);
        let is_enc = head.contains("SLATE-ENC-V1:");
        self.ui.vault.pending_unlock_path = self.tabs[idx].path.clone();
        self.ui.overlay = if is_enc { OverlayKind::UnlockNote } else { OverlayKind::LockNote };
        self.ui.overlay_input.clear();
        self.request_redraw();
    }

    fn submit_lock_note(&mut self) {
        let pw = self.ui.overlay_input.clone();
        self.ui.overlay = OverlayKind::None;
        self.ui.overlay_input.clear();
        if pw.is_empty() {
            return;
        }
        let idx = self.editing_tab_idx();
        let len = self.tabs[idx].engine.len_bytes();
        let plain = self.tabs[idx].engine.slice_to_string(0, len);
        let title = self.tabs[idx].title.clone();
        match encrypt_note_markdown(&title, &plain, &pw) {
            Ok(env) => {
                let tab = &mut self.tabs[idx];
                tab.engine = TextEngine::from_text(&env);
                tab.cursor = 0;
                tab.anchor = 0;
                tab.revision += 1;
                if let Some(p) = tab.path.clone() {
                    let _ = self.save_tab_to_path(idx, &p);
                }
                let _ = self.refresh_vault(false);
                self.painter.invalidate_cache();
                self.show_toast("Note encrypted (AES-256-GCM)");
            }
            Err(e) => self.show_toast(e),
        }
    }

    fn submit_unlock_note(&mut self) {
        let pw = self.ui.overlay_input.clone();
        self.ui.overlay = OverlayKind::None;
        self.ui.overlay_input.clear();
        let Some(path) = self.ui.vault.pending_unlock_path.take() else {
            return;
        };
        let Ok(raw) = std::fs::read_to_string(&path) else {
            self.show_toast("Could not read locked note");
            return;
        };
        match decrypt_note_markdown(&raw, &pw) {
            Ok(plain) => {
                let eng = TextEngine::from_text(&plain);
                if save_atomic(&path, &eng, false).is_ok() {
                    self.open_vault_note(&path);
                    self.sync_open_tab_from_disk(&path);
                    let _ = self.refresh_vault(false);
                    self.show_toast("Note unlocked");
                }
            }
            Err(e) => self.show_toast(e),
        }
    }

    fn toggle_voice_memo(&mut self) {
        if self.voice.recording {
            match self.voice.stop_and_save() {
                Ok((_p, rel)) => {
                    self.ui.vault.voice_recording = false;
                    self.ui.vault.voice_secs = 0;
                    self.insert_user_text(&format!("\n![voice]({rel})\n"));
                    let _ = self.refresh_vault(true);
                    self.show_toast("Voice memo saved");
                }
                Err(e) => {
                    self.ui.vault.voice_recording = false;
                    self.show_toast(e);
                }
            }
        } else {
            match self.voice.start_recording(&self.vault.vault_root) {
                Ok(_) => {
                    self.ui.vault.voice_recording = true;
                    self.ui.vault.voice_secs = 0;
                    self.show_toast("Recording voice memo…");
                }
                Err(e) => self.show_toast(e),
            }
        }
        self.request_redraw();
    }
}
