use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Once;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, Ellipse,
    EndPaint, FillRect, InvalidateRect, LineTo, MoveToEx, ScreenToClient, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, DT_LEFT, DT_SINGLELINE, DT_VCENTER, FONT_CHARSET, FONT_CLIP_PRECISION,
    FONT_OUTPUT_PRECISION, FONT_QUALITY, HBRUSH, HGDIOBJ, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::EM_SETMARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowTextW, IsWindow, PostMessageW, RegisterClassExW, SendMessageW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, EN_CHANGE, ES_AUTOVSCROLL, ES_MULTILINE,
    ES_WANTRETURN, GWLP_USERDATA, HTCAPTION, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE,
    SW_SHOW, WM_APP, WM_CLOSE, WM_COMMAND, WM_CREATE, WM_CTLCOLOREDIT, WM_DESTROY,
    WM_LBUTTONDOWN, WM_NCHITTEST, WM_NCDESTROY, WM_PAINT, WM_SETFONT, WM_SIZE, WNDCLASSEXW,
    WS_CHILD, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_THICKFRAME,
    WS_VISIBLE, WS_VSCROLL,
};

pub const WM_APP_STICKY_SAVED: u32 = WM_APP + 42;
const ID_EDIT: isize = 101;
const HEADER_H: i32 = 34;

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

struct StickyState {
    owner: HWND,
    file_path: PathBuf,
    title: String,
    color_idx: usize,
    topmost: bool,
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

fn colorref(rgb: u32) -> COLORREF {
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    COLORREF(r | (g << 8) | (b << 16))
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct StickyWinManager {
    windows: Vec<HWND>,
}

struct StickyCreateParam {
    state: Option<Box<StickyState>>,
}

impl StickyWinManager {
    pub fn new() -> Self {
        Self { windows: Vec::new() }
    }

    pub fn open_note(
        &mut self,
        owner: HWND,
        file_path: PathBuf,
        title: String,
        initial_body: String,
    ) -> Result<(), String> {
        self.windows.retain(|&h| unsafe { IsWindow(Some(h)).as_bool() });
        for &existing in &self.windows {
            let ptr = unsafe { GetWindowLongPtrW(existing, GWLP_USERDATA) as *mut StickyState };
            if !ptr.is_null() {
                let st = unsafe { &*ptr };
                if st.file_path == file_path {
                    unsafe {
                        let _ = ShowWindow(existing, SW_SHOW);
                        let _ = SetForegroundWindow(existing);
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

        let offset = (self.windows.len() as i32 % 5) * 28;
        let x = 160 + offset;
        let y = 120 + offset;
        let w = 310;
        let h = 320;
        let pal = STICKY_COLORS[0];
        let body_brush = unsafe { CreateSolidBrush(colorref(pal.body_rgb)) };
        let mut param = StickyCreateParam {
            state: Some(Box::new(StickyState {
                owner,
                file_path,
                title: title.clone(),
                color_idx: 0,
                topmost: true,
                edit_hwnd: HWND::default(),
                edit_font: HGDIOBJ::default(),
                body_brush,
            })),
        };
        let wtitle = to_wide(&format!("{title} — Sticky Note"));
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                cls,
                PCWSTR(wtitle.as_ptr()),
                WS_POPUP | WS_THICKFRAME | WS_VISIBLE | WS_CLIPCHILDREN,
                x,
                y,
                w,
                h,
                Some(owner),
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
                let win_text = initial_body.replace("\r\n", "\n").replace('\n', "\r\n");
                let wide_body = to_wide(&win_text);
                let _ = SetWindowTextW(st_ref.edit_hwnd, PCWSTR(wide_body.as_ptr()));
            }
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        self.windows.push(hwnd);
        Ok(())
    }

    pub fn close_all(&mut self) {
        for hwnd in self.windows.drain(..) {
            unsafe {
                if IsWindow(Some(hwnd)).as_bool() {
                    let _ = DestroyWindow(hwnd);
                }
            }
        }
    }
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

unsafe fn save_sticky_contents(st: &StickyState) {
    if st.edit_hwnd.0.is_null() {
        return;
    }
    unsafe {
        let len = GetWindowTextLengthW(st.edit_hwnd).max(0);
        let mut buf = vec![0u16; (len + 1) as usize];
        let read_len = GetWindowTextW(st.edit_hwnd, &mut buf) as usize;
        let body = String::from_utf16_lossy(&buf[..read_len.min(buf.len())]).replace("\r\n", "\n");
        let _ = slate_core::save_file_atomic(&st.file_path, &body);
        if !st.owner.0.is_null() {
            let _ = PostMessageW(Some(st.owner), WM_APP_STICKY_SAVED, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn sticky_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { match msg {
        WM_CREATE => {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            let param = &mut *(cs.lpCreateParams as *mut StickyCreateParam);
            let Ok(edit) = CreateWindowExW(
                Default::default(),
                w!("EDIT"),
                w!(""),
                WS_CHILD | WS_VISIBLE | WS_VSCROLL | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32),
                10,
                HEADER_H + 6,
                290,
                274,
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
            st.edit_hwnd = edit;
            let raw = Box::into_raw(st);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
            let st = &mut *raw;
            let font_face = to_wide("Segoe UI");
            let hfont = CreateFontW(
                -19,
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
            );
            st.edit_font = hfont.into();
            if !edit.0.is_null() {
                SendMessageW(edit, WM_SETFONT, Some(WPARAM(hfont.0 as usize)), Some(LPARAM(1)));
                SendMessageW(edit, EM_SETMARGINS, Some(WPARAM(3)), Some(LPARAM((10 << 16) | 10)));
            }
            st.edit_hwnd = edit;
            LRESULT(0)
        }
        WM_SIZE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
            if !ptr.is_null() {
                let st = &*ptr;
                let w = (lparam.0 & 0xFFFF) as i32;
                let h = ((lparam.0 >> 16) & 0xFFFF) as i32;
                let _ = SetWindowPos(
                    st.edit_hwnd,
                    None,
                    6,
                    HEADER_H + 4,
                    (w - 12).max(40),
                    (h - HEADER_H - 10).max(40),
                    Default::default(),
                );
            }
            LRESULT(0)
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
                if !ptr.is_null() {
                    save_sticky_contents(&*ptr);
                }
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let res = DefWindowProcW(hwnd, msg, wparam, lparam);
            if res.0 == 1 {
                let mut pt = POINT {
                    x: (lparam.0 & 0xFFFF) as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
                };
                let _ = ScreenToClient(hwnd, &mut pt);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                if pt.y >= 0 && pt.y < HEADER_H && pt.x > 106 && pt.x < rc.right - 56 {
                    return LRESULT(HTCAPTION as isize);
                }
            }
            res
        }
        WM_LBUTTONDOWN => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                if y >= 0 && y <= HEADER_H {
                    // 6 color dots at x=12, 28, 44, 60, 76, 92
                    for ci in 0..STICKY_COLORS.len() {
                        let cx = 16 + ci as i32 * 16;
                        if (x - cx).abs() <= 7 {
                            st.color_idx = ci;
                            let pal = STICKY_COLORS[ci];
                            if !st.body_brush.0.is_null() {
                                let _ = DeleteObject(st.body_brush.into());
                            }
                            st.body_brush = CreateSolidBrush(colorref(pal.body_rgb));
                            let _ = InvalidateRect(Some(hwnd), None, true);
                            let _ = InvalidateRect(Some(st.edit_hwnd), None, true);
                            return LRESULT(0);
                        }
                    }
                    // Pin toggle at rc.right - 46
                    if x >= rc.right - 56 && x < rc.right - 28 {
                        st.topmost = !st.topmost;
                        let z = if st.topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
                        let _ = SetWindowPos(hwnd, Some(z), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
                        let _ = InvalidateRect(Some(hwnd), None, true);
                        return LRESULT(0);
                    }
                    // Close X at rc.right - 26
                    if x >= rc.right - 28 {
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
                let pal = STICKY_COLORS[st.color_idx];
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let b_body = CreateSolidBrush(colorref(pal.body_rgb));
                FillRect(hdc, &rc, b_body);
                let _ = DeleteObject(b_body.into());

                let hdr_rc = RECT { left: 0, top: 0, right: rc.right, bottom: HEADER_H };
                let b_hdr = CreateSolidBrush(colorref(pal.header_rgb));
                FillRect(hdc, &hdr_rc, b_hdr);
                let _ = DeleteObject(b_hdr.into());

                for (ci, col) in STICKY_COLORS.iter().enumerate() {
                    let cx = 16 + ci as i32 * 16;
                    let cy = HEADER_H / 2;
                    let r = if ci == st.color_idx { 6 } else { 4 };
                    let dot_br = CreateSolidBrush(colorref(col.dot_rgb));
                    let old_br = SelectObject(hdc, dot_br.into());
                    let _ = Ellipse(hdc, cx - r, cy - r, cx + r, cy + r);
                    SelectObject(hdc, old_br);
                    let _ = DeleteObject(dot_br.into());
                }

                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, colorref(pal.fg_rgb));
                let mut title_rc = RECT { left: 112, top: 0, right: rc.right - 58, bottom: HEADER_H };
                let mut wtitle = to_wide(&st.title);
                DrawTextW(hdc, &mut wtitle, &mut title_rc, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

                let pen = CreatePen(PS_SOLID, 1, colorref(pal.fg_rgb));
                let old_pen = SelectObject(hdc, pen.into());
                // Pin indicator on top-right
                let px = rc.right - 42;
                let py = HEADER_H / 2;
                let _ = MoveToEx(hdc, px - 4, py - 4, None);
                let _ = LineTo(hdc, px + 4, py - 4);
                let _ = MoveToEx(hdc, px, py - 4, None);
                let _ = LineTo(hdc, px, py + 5);
                if st.topmost {
                    let _ = Ellipse(hdc, px - 2, py - 2, px + 2, py + 2);
                }
                // Close X button
                let cx = rc.right - 16;
                let cy = HEADER_H / 2;
                let _ = MoveToEx(hdc, cx - 4, cy - 4, None);
                let _ = LineTo(hdc, cx + 4, cy + 4);
                let _ = MoveToEx(hdc, cx + 4, cy - 4, None);
                let _ = LineTo(hdc, cx - 4, cy + 4);
                SelectObject(hdc, old_pen);
                let _ = DeleteObject(pen.into());
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_CLOSE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
            if !ptr.is_null() {
                save_sticky_contents(&*ptr);
            }
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        WM_NCDESTROY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    } }
}
