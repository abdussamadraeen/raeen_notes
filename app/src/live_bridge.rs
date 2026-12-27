use std::sync::mpsc;
use std::thread;

use slate_core::path_hash_hex;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, WPARAM};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_NONE, OPEN_EXISTING,
    PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Posted to the main UI window when an external CLI / AI request arrives.
pub const WM_APP_IPC: u32 = 0x8001;
/// Posted when background lazy indexing of a huge file finishes a chunk.
pub const WM_APP_INDEX_CHUNK: u32 = 0x8002;

pub struct IpcRequest {
    pub payload: String,
    pub reply: mpsc::Sender<String>,
}

pub fn pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".to_owned());
    let tag = path_hash_hex(&user.to_lowercase());
    format!(r"\\.\pipe\slate-ipc-{tag}")
}

fn to_wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Sends a single newline-delimited JSON request to a running Slate window.
pub fn send_request(json_line: &str) -> Result<String, String> {
    let name = pipe_name();
    let wide = to_wide_str(&name);

    // Wait briefly if another client just finished connecting.
    let _ = unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), 500) };

    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .map_err(|_| "no running Slate window".to_owned())?;

    if handle == INVALID_HANDLE_VALUE {
        return Err("no running Slate window".to_owned());
    }

    let mut msg = json_line.as_bytes().to_vec();
    if !msg.ends_with(b"\n") {
        msg.push(b'\n');
    }
    let mut written = 0u32;
    let w_res = unsafe { WriteFile(handle, Some(&msg), Some(&mut written), None) };
    if let Err(e) = w_res {
        unsafe {
            let _ = CloseHandle(handle);
        }
        return Err(format!("pipe write failed: {e}"));
    }

    let mut resp = Vec::with_capacity(4096);
    let mut buf = [0u8; 4096];
    loop {
        let mut read = 0u32;
        let ok = unsafe { ReadFile(handle, Some(&mut buf), Some(&mut read), None) };
        if ok.is_err() || read == 0 {
            break;
        }
        resp.extend_from_slice(&buf[..read as usize]);
        if resp.contains(&b'\n') {
            break;
        }
        if resp.len() > 8 * 1024 * 1024 {
            break;
        }
    }

    unsafe {
        let _ = CloseHandle(handle);
    }

    let s = String::from_utf8_lossy(&resp).trim_end().to_owned();
    if s.is_empty() {
        Err("empty response from Slate window".to_owned())
    } else {
        Ok(s)
    }
}

/// Starts a sleeping Named Pipe server thread (0% idle CPU) that forwards
/// requests to the UI thread via `PostMessageW`.
pub fn start_server(hwnd_raw: isize, tx: mpsc::Sender<IpcRequest>) {
    let name = pipe_name();
    thread::Builder::new()
        .name("slate-ipc".to_owned())
        .spawn(move || {
            let wide = to_wide_str(&name);
            let mut pipe_errs = 0u8;
            loop {
                let pipe: HANDLE = unsafe {
                    CreateNamedPipeW(
                        PCWSTR(wide.as_ptr()),
                        PIPE_ACCESS_DUPLEX,
                        PIPE_TYPE_BYTE
                            | PIPE_READMODE_BYTE
                            | PIPE_WAIT
                            | PIPE_REJECT_REMOTE_CLIENTS,
                        8,
                        64 * 1024,
                        64 * 1024,
                        0,
                        None,
                    )
                };
                if pipe == INVALID_HANDLE_VALUE {
                    pipe_errs += 1;
                    if pipe_errs >= 8 {
                        break;
                    }
                    thread::sleep(std::time::Duration::from_millis(200));
                    continue;
                }
                pipe_errs = 0;

                // Blocks in kernel until a client connects (0% CPU).
                let connected = unsafe { ConnectNamedPipe(pipe, None) }.is_ok();
                if !connected {
                    // ERROR_PIPE_CONNECTED (535) means client connected right before ConnectNamedPipe.
                    let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
                    if err != 535 {
                        unsafe {
                            let _ = CloseHandle(pipe);
                        }
                        continue;
                    }
                }

                let mut req_bytes = Vec::with_capacity(1024);
                let mut buf = [0u8; 4096];
                let mut too_large = false;
                loop {
                    let mut read = 0u32;
                    let ok = unsafe { ReadFile(pipe, Some(&mut buf), Some(&mut read), None) };
                    if ok.is_err() || read == 0 {
                        break;
                    }
                    if let Some(pos) = buf[..read as usize].iter().position(|&b| b == b'\n') {
                        req_bytes.extend_from_slice(&buf[..pos]);
                        break;
                    }
                    req_bytes.extend_from_slice(&buf[..read as usize]);
                    if req_bytes.len() > 8 * 1024 * 1024 {
                        too_large = true;
                        break;
                    }
                }

                let payload = if too_large {
                    String::new()
                } else {
                    String::from_utf8_lossy(&req_bytes).trim().to_owned()
                };
                let resp = if too_large {
                    r#"{"ok":false,"error":"request exceeds 8 MB limit"}"#.to_owned()
                } else if payload.is_empty() {
                    r#"{"ok":false,"error":"empty request"}"#.to_owned()
                } else {
                    let (reply_tx, reply_rx) = mpsc::channel();
                    if tx.send(IpcRequest { payload, reply: reply_tx }).is_ok() {
                        let hwnd = HWND(hwnd_raw as *mut _);
                        unsafe {
                            let _ = PostMessageW(Some(hwnd), WM_APP_IPC, WPARAM(0), LPARAM(0));
                        }
                        reply_rx
                            .recv_timeout(std::time::Duration::from_secs(5))
                            .unwrap_or_else(|_| r#"{"ok":false,"error":"timeout"}"#.to_owned())
                    } else {
                        break;
                    }
                };

                let mut out = resp.into_bytes();
                out.push(b'\n');
                let mut written = 0u32;
                let _ = unsafe { WriteFile(pipe, Some(&out), Some(&mut written), None) };
                unsafe {
                    let _ = DisconnectNamedPipe(pipe);
                    let _ = CloseHandle(pipe);
                }
            }
        })
        .ok();
}
