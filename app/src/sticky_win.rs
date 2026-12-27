use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Once;

use slate_core::{save_file_atomic, Json};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, Ellipse,
    EndPaint, FillRect, InvalidateRect, LineTo, MoveToEx, ScreenToClient, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER, FONT_CHARSET,
    FONT_CLIP_PRECISION, FONT_OUTPUT_PRECISION, FONT_QUALITY, HBRUSH, HGDIOBJ, PAINTSTRUCT,
    PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::EM_SETMARGINS;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetAncestor, GetClassNameW, GetClientRect,
    GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, IsIconic, IsWindow, IsWindowVisible, PostMessageW, RegisterClassExW,
    SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
    ShowWindow, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, EN_CHANGE, ES_AUTOVSCROLL, ES_MULTILINE,
    ES_WANTRETURN, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, GA_ROOT, GWLP_USERDATA,
    HTCAPTION, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, SC_MINIMIZE, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE,
    WINDOW_STYLE, WINEVENT_OUTOFCONTEXT, WM_APP, WM_CLOSE, WM_COMMAND, WM_CREATE,
    WM_CTLCOLOREDIT, WM_DPICHANGED, WM_EXITSIZEMOVE, WM_LBUTTONDOWN, WM_NCHITTEST, WM_NCDESTROY,
    WM_PAINT, WM_SETFONT, WM_SIZE, WM_SYSCOMMAND, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_THICKFRAME, WS_VISIBLE, WS_VSCROLL,
};

pub const WM_APP_STICKY_SAVED: u32 = WM_APP + 42;
pub const WM_APP_TRAY: u32 = WM_APP + 43;
pub const WM_APP_STICKY_CLOSED: u32 = WM_APP + 44;
pub const WM_APP_STICKY_CHANGED: u32 = WM_APP + 45;

const ID_EDIT: isize = 101;
const HEADER_H_DIP: i32 = 34;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedStickyNote {
    pub file_path: String,
    pub title: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub color_idx: usize,
    pub topmost: bool,
}

#[derive(Clone, Copy)]
struct StickyPalette {
    header_rgb: u32,
    body_rgb: u32,
    fg_rgb: u32,
    dot_rgb: u32,
}

const STICKY_COLORS: &[StickyPalette] = &[
    StickyPalette { header_rgb: 0xFFE98A, body_rgb: 0xFFF5C4, fg_rgb: 0x242016, dot_rgb: 0xEAB308 },
    StickyPalette { header_rgb: 0xB8F0D2, body_rgb: 0xDFF9EB, fg_rgb: 0x16261E, dot_rgb: 0x10B981 },
    StickyPalette { header_rgb: 0xBAE0FF, body_rgb: 0xE3F2FF, fg_rgb: 0x16212C, dot_rgb: 0x3B82F6 },
    StickyPalette { header_rgb: 0xDDD0FF, body_rgb: 0xEFE8FF, fg_rgb: 0x1F1A2C, dot_rgb: 0x8B5CF6 },
    StickyPalette { header_rgb: 0xFFC7D8, body_rgb: 0xFFE4ED, fg_rgb: 0x2B191F, dot_rgb: 0xEC4899 },
    StickyPalette { header_rgb: 0x2B303A, body_rgb: 0x20242C, fg_rgb: 0xE8ECF4, dot_rgb: 0x64748B },
];

thread_local! {
    static STICKY_REGISTRY: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
    static IN_RECONCILE: Cell<bool> = const { Cell::new(false) };
    static SHUTTING_DOWN: Cell<bool> = const { Cell::new(false) };
}

struct StickyState {
    notify_hwnd: HWND,
    file_path: PathBuf,
    title: String,
    color_idx: usize,
    topmost: bool,
    suppress_change: bool,
    dpi: i32,
    edit_hwnd: HWND,
    edit_font: HGDIOBJ,
    body_brush: HBRUSH,
}

impl Drop for StickyState {
    fn drop(&mut self) {
        unsafe {
            if !self.body_brush.0.is_null() {
                let _ = DeleteObject(self.body_brush.into());
            }
            if !self.edit_font.0.is_null() {
                let _ = DeleteObject(self.edit_font);
            }
        }
    }
}

#[inline]
fn scale_px(dip: i32, dpi: i32) -> i32 {
    (dip * dpi.max(96) + 48) / 96
}

fn create_sticky_font(dpi: i32) -> HGDIOBJ {
    let font_face = to_wide("Segoe UI");
    let font_h = -((14 * dpi.max(96) + 36) / 72).max(14);
    unsafe {
        CreateFontW(
            font_h,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            FONT_CHARSET(1),
            FONT_OUTPUT_PRECISION(0),
            FONT_CLIP_PRECISION(0),
            FONT_QUALITY(5),
            0,
            PCWSTR(font_face.as_ptr()),
        )
        .into()
    }
}

fn colorref(rgb: u32) -> COLORREF {
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    COLORREF(r | (g << 8) | (b << 16))
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn window_class_name(hwnd: HWND) -> String {
    if hwnd.0.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 96];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    if n <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn notify_host(notify_hwnd: HWND, msg: u32, wparam: usize) {
    if !notify_hwnd.0.is_null() && unsafe { IsWindow(Some(notify_hwnd)).as_bool() } {
        unsafe {
            let _ = PostMessageW(Some(notify_hwnd), msg, WPARAM(wparam), LPARAM(0));
        }
    }
}

/// Keeps Desktop-mode sticky notes visible right on top of the wallpaper during `Win+D`/Desktop
/// focus while tucking unpinned notes gracefully below normal app windows when working in apps.
pub fn reconcile_desktop_stickies(fg_override: Option<HWND>) {
    if SHUTTING_DOWN.get() || IN_RECONCILE.get() {
        return;
    }
    IN_RECONCILE.set(true);

    let hwnds: Vec<HWND> = STICKY_REGISTRY.with(|reg| {
        let mut r = reg.borrow_mut();
        r.retain(|&h| unsafe { IsWindow(Some(h)).as_bool() });
        r.clone()
    });
    if !hwnds.is_empty() {
        let fg_raw = fg_override.unwrap_or_else(|| unsafe { GetForegroundWindow() });
        let fg_root = if !fg_raw.0.is_null() {
            let root = unsafe { GetAncestor(fg_raw, GA_ROOT) };
            if root.0.is_null() { fg_raw } else { root }
        } else {
            fg_raw
        };
        let cls = window_class_name(fg_root);
        let fg_is_desktop = fg_root.0.is_null() || cls == "Progman" || cls == "WorkerW";
        let fg_is_sticky = !fg_root.0.is_null() && hwnds.contains(&fg_root);
        let fg_is_transient_shell = matches!(
            cls.as_str(),
            "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "NotifyIconOverflowWindow"
                | "TopLevelWindowForOverflowXamlIsland"
                | "XamlExplorerHostWindow"
                | "TaskListThumbnailWnd"
                | "MultitaskingViewFrame"
        );

        for &h in &hwnds {
            let ptr = unsafe { GetWindowLongPtrW(h, GWLP_USERDATA) as *const StickyState };
            let pin_top = if ptr.is_null() { false } else { unsafe { (*ptr).topmost } };
            unsafe {
                if IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                if !IsWindowVisible(h).as_bool() {
                    let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                }
            }
            if fg_is_desktop || pin_top {
                unsafe {
                    let _ = SetWindowPos(
                        h,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            } else if fg_is_sticky || fg_is_transient_shell {
                // Preserve current band so clicking/typing on a sticky or opening Start/Tray
                // doesn't unexpectedly drop or bury desktop stickies.
            } else {
                // Normal app window is active: drop unpinned Desktop-mode notes cleanly to HWND_BOTTOM
                // (still above desktop wallpaper, cleanly below open applications).
                unsafe {
                    let _ = SetWindowPos(
                        h,
                        Some(HWND_NOTOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    let _ = SetWindowPos(
                        h,
                        Some(HWND_BOTTOM),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }

    IN_RECONCILE.set(false);
}

unsafe extern "system" fn sticky_win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND {
        reconcile_desktop_stickies(if hwnd.0.is_null() { None } else { Some(hwnd) });
    } else if event == EVENT_SYSTEM_MINIMIZEEND {
        reconcile_desktop_stickies(None);
    }
}

pub struct StickyWinManager {
    windows: Vec<HWND>,
    hooks: Vec<HWINEVENTHOOK>,
}

impl Drop for StickyWinManager {
    fn drop(&mut self) {
        self.close_all();
        for h in self.hooks.drain(..) {
            if !h.0.is_null() {
                unsafe {
                    let _ = UnhookWinEvent(h);
                }
            }
        }
    }
}

struct StickyCreateParam {
    state: Option<Box<StickyState>>,
}

impl StickyWinManager {
    pub fn new() -> Self {
        Self {
            windows: Vec::new(),
            hooks: Vec::new(),
        }
    }

    fn ensure_hooks(&mut self) {
        if !self.hooks.is_empty() {
            return;
        }
        unsafe {
            let h1 = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(sticky_win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            if !h1.0.is_null() {
                self.hooks.push(h1);
            }
            let h2 = SetWinEventHook(
                EVENT_SYSTEM_MINIMIZEEND,
                EVENT_SYSTEM_MINIMIZEEND,
                None,
                Some(sticky_win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            if !h2.0.is_null() {
                self.hooks.push(h2);
            }
        }
    }

    pub fn prune_closed(&mut self) {
        self.windows.retain(|&h| unsafe { IsWindow(Some(h)).as_bool() });
    }

    pub fn has_open(&mut self) -> bool {
        self.prune_closed();
        !self.windows.is_empty()
    }

    pub fn set_all_topmost(&mut self, topmost: bool) {
        self.prune_closed();
        for &h in &self.windows {
            let ptr = unsafe { GetWindowLongPtrW(h, GWLP_USERDATA) as *mut StickyState };
            if !ptr.is_null() {
                unsafe {
                    (*ptr).topmost = topmost;
                    let z = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
                    let _ = SetWindowPos(h, Some(z), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    let _ = InvalidateRect(Some(h), None, true);
                }
            }
        }
        if !topmost {
            reconcile_desktop_stickies(None);
        }
    }

    pub fn snapshot(&mut self) -> Vec<SavedStickyNote> {
        self.prune_closed();
        let mut out = Vec::with_capacity(self.windows.len());
        for &h in &self.windows {
            let ptr = unsafe { GetWindowLongPtrW(h, GWLP_USERDATA) as *const StickyState };
            if ptr.is_null() {
                continue;
            }
            let st = unsafe { &*ptr };
            let mut rc = RECT::default();
            if unsafe { GetWindowRect(h, &mut rc) }.is_err() {
                continue;
            }
            let w = (rc.right - rc.left).clamp(220, 1200);
            let h_px = (rc.bottom - rc.top).clamp(180, 1200);
            out.push(SavedStickyNote {
                file_path: st.file_path.to_string_lossy().into_owned(),
                title: st.title.clone(),
                x: rc.left,
                y: rc.top,
                w,
                h: h_px,
                color_idx: st.color_idx,
                topmost: st.topmost,
            });
        }
        out
    }

    pub fn open_note(
        &mut self,
        notify_hwnd: HWND,
        file_path: PathBuf,
        title: String,
        initial_body: String,
    ) -> Result<(), String> {
        self.open_note_with_opts(notify_hwnd, file_path, title, initial_body, None, true)
    }

    pub fn open_note_with_opts(
        &mut self,
        notify_hwnd: HWND,
        file_path: PathBuf,
        title: String,
        initial_body: String,
        saved: Option<&SavedStickyNote>,
        focus_on_open: bool,
    ) -> Result<(), String> {
        self.ensure_hooks();
        self.prune_closed();
        for &existing in &self.windows {
            let ptr = unsafe { GetWindowLongPtrW(existing, GWLP_USERDATA) as *mut StickyState };
            if !ptr.is_null() {
                let st = unsafe { &*ptr };
                if st.file_path == file_path {
                    unsafe {
                        let _ = ShowWindow(existing, if focus_on_open { SW_SHOW } else { SW_SHOWNOACTIVATE });
                        if focus_on_open {
                            let _ = SetForegroundWindow(existing);
                        }
                    }
                    return Ok(());
                }
            }
        }
        static REG_ONCE: Once = Once::new();
        let hinst = unsafe { GetModuleHandleW(None).map_err(|e| format!("{e}"))? };
        let cls = w!("RaeenStickyNoteClass");
        REG_ONCE.call_once(|| unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(sticky_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: cls,
                ..Default::default()
            };
            RegisterClassExW(&wc);
        });

        let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
        let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
        let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(800);
        let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) }.max(600);
        let offset = (self.windows.len() as i32 % 5) * 28;
        let (x, y, w, h, color_idx, topmost) = if let Some(s) = saved {
            let cw = s.w.clamp(220, 1200);
            let ch = s.h.clamp(180, 1200);
            let cx = s.x.clamp(vx, (vx + vw - cw).max(vx));
            let cy = s.y.clamp(vy, (vy + vh - ch).max(vy));
            (cx, cy, cw, ch, s.color_idx % STICKY_COLORS.len(), s.topmost)
        } else {
            (160 + offset, 120 + offset, 316, 330, 0, false)
        };

        let pal = STICKY_COLORS[color_idx];
        let body_brush = unsafe { CreateSolidBrush(colorref(pal.body_rgb)) };
        let mut param = StickyCreateParam {
            state: Some(Box::new(StickyState {
                notify_hwnd,
                file_path,
                title: title.clone(),
                color_idx,
                topmost,
                suppress_change: false,
                dpi: 96,
                edit_hwnd: HWND::default(),
                edit_font: HGDIOBJ::default(),
                body_brush,
            })),
        };
        let ex_style = if topmost {
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW
        } else {
            WS_EX_TOOLWINDOW
        };
        let wtitle = to_wide(&format!("{title} — Sticky Note"));
        // Unowned popup (`None` parent): survives main Raeen Notes minimize/hide-to-tray!
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                cls,
                PCWSTR(wtitle.as_ptr()),
                WS_POPUP | WS_THICKFRAME | WS_VISIBLE | WS_CLIPCHILDREN,
                x,
                y,
                w,
                h,
                None,
                None,
                Some(hinst.into()),
                Some((&mut param as *mut StickyCreateParam) as *const _),
            )
            .map_err(|e| format!("Create sticky window failed: {e}"))?
        };
        let _ = param.state.take();

        unsafe {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
            if !ptr.is_null() && !(*ptr).edit_hwnd.0.is_null() {
                let st_ref = &mut *ptr;
                st_ref.suppress_change = true;
                let win_text = initial_body.replace("\r\n", "\n").replace('\n', "\r\n");
                let wide_body = to_wide(&win_text);
                let _ = SetWindowTextW(st_ref.edit_hwnd, PCWSTR(wide_body.as_ptr()));
                st_ref.suppress_change = false;
            }
            let _ = ShowWindow(hwnd, if focus_on_open { SW_SHOW } else { SW_SHOWNOACTIVATE });
            if focus_on_open {
                let _ = SetForegroundWindow(hwnd);
            }
        }
        self.windows.push(hwnd);
        if !focus_on_open {
            reconcile_desktop_stickies(None);
        }
        Ok(())
    }

    pub fn close_all(&mut self) {
        SHUTTING_DOWN.set(true);
        for hwnd in self.windows.drain(..) {
            unsafe {
                if IsWindow(Some(hwnd)).as_bool() {
                    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const StickyState;
                    if !ptr.is_null() {
                        save_sticky_contents(&*ptr, false);
                    }
                    let _ = DestroyWindow(hwnd);
                }
            }
        }
        SHUTTING_DOWN.set(false);
    }
}

pub fn load_saved_stickies(path: &Path) -> Vec<SavedStickyNote> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(Json::Arr(items)) = Json::parse(&raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(fp) = item.get("file_path").and_then(|x| x.as_str()) else {
            continue;
        };
        if fp.trim().is_empty() {
            continue;
        }
        let title = item
            .get("title")
            .and_then(|x| x.as_str())
            .unwrap_or("Sticky Note")
            .to_owned();
        let x = item.get("x").and_then(|v| v.as_i64()).unwrap_or(160) as i32;
        let y = item.get("y").and_then(|v| v.as_i64()).unwrap_or(120) as i32;
        let w = item.get("w").and_then(|v| v.as_i64()).unwrap_or(316) as i32;
        let h = item.get("h").and_then(|v| v.as_i64()).unwrap_or(330) as i32;
        let color_idx = item.get("color_idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let topmost = item.get("topmost").and_then(|v| v.as_bool()).unwrap_or(false);
        out.push(SavedStickyNote {
            file_path: fp.to_owned(),
            title,
            x,
            y,
            w,
            h,
            color_idx,
            topmost,
        });
    }
    out
}

pub fn save_saved_stickies(path: &Path, items: &[SavedStickyNote]) {
    let arr: Vec<Json> = items
        .iter()
        .map(|s| {
            let mut m = Json::obj();
            m.insert("file_path".into(), Json::Str(s.file_path.clone()));
            m.insert("title".into(), Json::Str(s.title.clone()));
            m.insert("x".into(), Json::Int(s.x as i64));
            m.insert("y".into(), Json::Int(s.y as i64));
            m.insert("w".into(), Json::Int(s.w as i64));
            m.insert("h".into(), Json::Int(s.h as i64));
            m.insert("color_idx".into(), Json::Int(s.color_idx as i64));
            m.insert("topmost".into(), Json::Bool(s.topmost));
            Json::Obj(m)
        })
        .collect();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = save_file_atomic(path, &Json::Arr(arr).to_json_string());
}

pub fn default_sticky_note_path(vault_root: &Path) -> PathBuf {
    let dir = vault_root.join("Sticky Notes");
    let _ = fs::create_dir_all(&dir);
    let ts = slate_core::history_tree::now_ms();
    let mut cand = dir.join(format!("Sticky-{ts}.md"));
    let mut n = 2usize;
    while cand.exists() {
        cand = dir.join(format!("Sticky-{ts}-{n}.md"));
        n += 1;
    }
    cand
}

unsafe fn save_sticky_contents(st: &StickyState, notify: bool) {
    if st.edit_hwnd.0.is_null() {
        return;
    }
    unsafe {
        let len = GetWindowTextLengthW(st.edit_hwnd).max(0);
        let mut buf = vec![0u16; (len + 1) as usize];
        let read_len = GetWindowTextW(st.edit_hwnd, &mut buf) as usize;
        let body = String::from_utf16_lossy(&buf[..read_len.min(buf.len())]).replace("\r\n", "\n");
        let _ = save_file_atomic(&st.file_path, &body);
        if notify {
            notify_host(st.notify_hwnd, WM_APP_STICKY_SAVED, 0);
        }
    }
}

unsafe extern "system" fn sticky_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_CREATE => {
                let cs = &*(lparam.0 as *const CREATESTRUCTW);
                let param = &mut *(cs.lpCreateParams as *mut StickyCreateParam);
                let dpi = GetDpiForWindow(hwnd).max(96) as i32;
                let hdr_h = scale_px(HEADER_H_DIP, dpi);
                let pad = scale_px(8, dpi);
                let Ok(edit) = CreateWindowExW(
                    Default::default(),
                    w!("EDIT"),
                    w!(""),
                    WS_CHILD
                        | WS_VISIBLE
                        | WS_VSCROLL
                        | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32),
                    pad,
                    hdr_h + scale_px(4, dpi),
                    (cs.cx - pad * 2).max(40),
                    (cs.cy - hdr_h - scale_px(10, dpi)).max(40),
                    Some(hwnd),
                    Some(windows::Win32::UI::WindowsAndMessaging::HMENU(ID_EDIT as _)),
                    Some(cs.hInstance),
                    None,
                ) else {
                    return LRESULT(-1);
                };
                let Some(mut st) = param.state.take() else {
                    return LRESULT(-1);
                };
                st.dpi = dpi;
                st.edit_hwnd = edit;
                st.edit_font = create_sticky_font(dpi);
                let raw = Box::into_raw(st);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
                let st = &*raw;
                STICKY_REGISTRY.with(|reg| {
                    let mut r = reg.borrow_mut();
                    if !r.contains(&hwnd) {
                        r.push(hwnd);
                    }
                });
                let round: i32 = 2;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    &round as *const i32 as *const _,
                    std::mem::size_of::<i32>() as u32,
                );
                if !edit.0.is_null() {
                    SendMessageW(
                        edit,
                        WM_SETFONT,
                        Some(WPARAM(st.edit_font.0 as usize)),
                        Some(LPARAM(1)),
                    );
                    let m_px = scale_px(10, dpi) as usize;
                    SendMessageW(
                        edit,
                        EM_SETMARGINS,
                        Some(WPARAM(3)),
                        Some(LPARAM(((m_px << 16) | m_px) as isize)),
                    );
                }
                LRESULT(0)
            }
            WM_SIZE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
                if !ptr.is_null() {
                    let st = &*ptr;
                    let w = (lparam.0 & 0xFFFF) as i32;
                    let h = ((lparam.0 >> 16) & 0xFFFF) as i32;
                    let hdr_h = scale_px(HEADER_H_DIP, st.dpi);
                    let pad = scale_px(6, st.dpi);
                    let _ = SetWindowPos(
                        st.edit_hwnd,
                        None,
                        pad,
                        hdr_h + scale_px(4, st.dpi),
                        (w - pad * 2).max(40),
                        (h - hdr_h - scale_px(10, st.dpi)).max(40),
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let new_dpi = (wparam.0 & 0xFFFF) as i32;
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
                if !ptr.is_null() && new_dpi >= 96 {
                    let st = &mut *ptr;
                    st.dpi = new_dpi;
                    let new_font = create_sticky_font(new_dpi);
                    if !st.edit_font.0.is_null() {
                        let _ = DeleteObject(st.edit_font);
                    }
                    st.edit_font = new_font;
                    SendMessageW(
                        st.edit_hwnd,
                        WM_SETFONT,
                        Some(WPARAM(st.edit_font.0 as usize)),
                        Some(LPARAM(1)),
                    );
                }
                let suggested = &*(lparam.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    (suggested.right - suggested.left).max(200),
                    (suggested.bottom - suggested.top).max(160),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                let _ = InvalidateRect(Some(hwnd), None, true);
                LRESULT(0)
            }
            WM_SYSCOMMAND => {
                // Keep desktop sticky notes immune to accidental/shell minimize commands.
                if (wparam.0 & 0xFFF0) == SC_MINIMIZE as usize {
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CTLCOLOREDIT => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
                if !ptr.is_null() {
                    let st = &*ptr;
                    let pal = STICKY_COLORS[st.color_idx];
                    let hdc = windows::Win32::Graphics::Gdi::HDC(wparam.0 as _);
                    SetTextColor(hdc, colorref(pal.fg_rgb));
                    SetBkColor(hdc, colorref(pal.body_rgb));
                    return LRESULT(st.body_brush.0 as isize);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_COMMAND => {
                let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
                let id = (wparam.0 & 0xFFFF) as isize;
                if id == ID_EDIT && code == EN_CHANGE {
                    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
                    if !ptr.is_null() && !(*ptr).suppress_change {
                        save_sticky_contents(&*ptr, true);
                    }
                }
                LRESULT(0)
            }
            WM_EXITSIZEMOVE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
                if !ptr.is_null() {
                    notify_host((*ptr).notify_hwnd, WM_APP_STICKY_CHANGED, 0);
                }
                LRESULT(0)
            }
            WM_NCHITTEST => {
                let res = DefWindowProcW(hwnd, msg, wparam, lparam);
                if res.0 == 1 {
                    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const StickyState;
                    let dpi = if ptr.is_null() { 96 } else { (*ptr).dpi };
                    let hdr_h = scale_px(HEADER_H_DIP, dpi);
                    let mut pt = POINT {
                        x: (lparam.0 & 0xFFFF) as i16 as i32,
                        y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
                    };
                    let _ = ScreenToClient(hwnd, &mut pt);
                    let mut rc = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rc);
                    if pt.y >= 0
                        && pt.y < hdr_h
                        && pt.x > scale_px(106, dpi)
                        && pt.x < rc.right - scale_px(56, dpi)
                    {
                        return LRESULT(HTCAPTION as isize);
                    }
                }
                res
            }
            WM_LBUTTONDOWN => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
                if !ptr.is_null() {
                    let st = &mut *ptr;
                    let dpi = st.dpi;
                    let hdr_h = scale_px(HEADER_H_DIP, dpi);
                    let x = (lparam.0 & 0xFFFF) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    let mut rc = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rc);
                    if y >= 0 && y <= hdr_h {
                        for ci in 0..STICKY_COLORS.len() {
                            let cx = scale_px(16 + ci as i32 * 16, dpi);
                            if (x - cx).abs() <= scale_px(7, dpi) {
                                st.color_idx = ci;
                                let pal = STICKY_COLORS[ci];
                                if !st.body_brush.0.is_null() {
                                    let _ = DeleteObject(st.body_brush.into());
                                }
                                st.body_brush = CreateSolidBrush(colorref(pal.body_rgb));
                                let _ = InvalidateRect(Some(hwnd), None, true);
                                let _ = InvalidateRect(Some(st.edit_hwnd), None, true);
                                notify_host(st.notify_hwnd, WM_APP_STICKY_CHANGED, 0);
                                return LRESULT(0);
                            }
                        }
                        if x >= rc.right - scale_px(56, dpi) && x < rc.right - scale_px(28, dpi) {
                            st.topmost = !st.topmost;
                            let z = if st.topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
                            let _ = SetWindowPos(
                                hwnd,
                                Some(z),
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                            );
                            let _ = InvalidateRect(Some(hwnd), None, true);
                            notify_host(st.notify_hwnd, WM_APP_STICKY_CHANGED, 0);
                            return LRESULT(0);
                        }
                        if x >= rc.right - scale_px(28, dpi) {
                            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                            return LRESULT(0);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
                if !ptr.is_null() {
                    let st = &*ptr;
                    let dpi = st.dpi;
                    let hdr_h = scale_px(HEADER_H_DIP, dpi);
                    let pal = STICKY_COLORS[st.color_idx];
                    let mut rc = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rc);
                    let b_body = CreateSolidBrush(colorref(pal.body_rgb));
                    FillRect(hdc, &rc, b_body);
                    let _ = DeleteObject(b_body.into());

                    let hdr_rc = RECT {
                        left: 0,
                        top: 0,
                        right: rc.right,
                        bottom: hdr_h,
                    };
                    let b_hdr = CreateSolidBrush(colorref(pal.header_rgb));
                    FillRect(hdc, &hdr_rc, b_hdr);
                    let _ = DeleteObject(b_hdr.into());

                    for (ci, col) in STICKY_COLORS.iter().enumerate() {
                        let cx = scale_px(16 + ci as i32 * 16, dpi);
                        let cy = hdr_h / 2;
                        let r = scale_px(if ci == st.color_idx { 6 } else { 4 }, dpi);
                        let dot_br = CreateSolidBrush(colorref(col.dot_rgb));
                        let old_br = SelectObject(hdc, dot_br.into());
                        let _ = Ellipse(hdc, cx - r, cy - r, cx + r, cy + r);
                        SelectObject(hdc, old_br);
                        let _ = DeleteObject(dot_br.into());
                    }

                    SetBkMode(hdc, TRANSPARENT);
                    SetTextColor(hdc, colorref(pal.fg_rgb));
                    let old_font = if !st.edit_font.0.is_null() {
                        Some(SelectObject(hdc, st.edit_font))
                    } else {
                        None
                    };
                    let mut title_rc = RECT {
                        left: scale_px(112, dpi),
                        top: 0,
                        right: rc.right - scale_px(58, dpi),
                        bottom: hdr_h,
                    };
                    let mut wtitle = to_wide(&st.title);
                    DrawTextW(
                        hdc,
                        &mut wtitle,
                        &mut title_rc,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                    if let Some(prev_f) = old_font {
                        SelectObject(hdc, prev_f);
                    }

                    let pen = CreatePen(PS_SOLID, scale_px(1, dpi).max(1), colorref(pal.fg_rgb));
                    let old_pen = SelectObject(hdc, pen.into());
                    let px = rc.right - scale_px(42, dpi);
                    let py = hdr_h / 2;
                    let d4 = scale_px(4, dpi);
                    let d5 = scale_px(5, dpi);
                    let _ = MoveToEx(hdc, px - d4, py - d4, None);
                    let _ = LineTo(hdc, px + d4, py - d4);
                    let _ = MoveToEx(hdc, px, py - d4, None);
                    let _ = LineTo(hdc, px, py + d5);
                    if st.topmost {
                        let d3 = scale_px(3, dpi);
                        let pin_br = CreateSolidBrush(colorref(pal.dot_rgb));
                        let old_b = SelectObject(hdc, pin_br.into());
                        let _ = Ellipse(hdc, px - d3, py - d3, px + d3, py + d3);
                        SelectObject(hdc, old_b);
                        let _ = DeleteObject(pin_br.into());
                    }

                    let cx = rc.right - scale_px(16, dpi);
                    let cy = hdr_h / 2;
                    let _ = MoveToEx(hdc, cx - d4, cy - d4, None);
                    let _ = LineTo(hdc, cx + d4, cy + d4);
                    let _ = MoveToEx(hdc, cx + d4, cy - d4, None);
                    let _ = LineTo(hdc, cx - d4, cy + d4);
                    SelectObject(hdc, old_pen);
                    let _ = DeleteObject(pen.into());
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_CLOSE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
                if !ptr.is_null() {
                    save_sticky_contents(&*ptr, !SHUTTING_DOWN.get());
                }
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_NCDESTROY => {
                STICKY_REGISTRY.with(|reg| reg.borrow_mut().retain(|&h| h != hwnd));
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
                let notify = if !ptr.is_null() {
                    let st = Box::from_raw(ptr);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let nh = st.notify_hwnd;
                    drop(st);
                    Some(nh)
                } else {
                    None
                };
                if let Some(nh) = notify {
                    if !SHUTTING_DOWN.get() {
                        notify_host(nh, WM_APP_STICKY_CLOSED, hwnd.0 as usize);
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_stickies_json_roundtrip() {
        let dir = std::env::temp_dir().join(format!("slate_sticky_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("sticky_notes.json");
        let items = vec![
            SavedStickyNote {
                file_path: "C:\\Notes\\Todo.md".to_owned(),
                title: "Todo".to_owned(),
                x: 240,
                y: 140,
                w: 320,
                h: 340,
                color_idx: 2,
                topmost: false,
            },
            SavedStickyNote {
                file_path: "C:\\Notes\\Pin.md".to_owned(),
                title: "Pin".to_owned(),
                x: 600,
                y: 180,
                w: 280,
                h: 260,
                color_idx: 5,
                topmost: true,
            },
        ];
        save_saved_stickies(&path, &items);
        let loaded = load_saved_stickies(&path);
        assert_eq!(loaded, items);
        let _ = fs::remove_dir_all(&dir);
    }
}
