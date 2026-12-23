use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::Instant;

use windows::core::{s, w};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::vault_store::local_now_parts;

type FnMciSendStringW = unsafe extern "system" fn(*const u16, *mut u16, u32, isize) -> u32;

/// Zero-dependency Windows voice memo recorder & player backed by `winmm.dll` MCI.
pub struct VoiceMemo {
    module: Option<HMODULE>,
    mci: Option<FnMciSendStringW>,
    pub recording: bool,
    pub rec_started: Option<Instant>,
    pub current_file: Option<PathBuf>,
    pub playing_file: Option<PathBuf>,
}

impl Default for VoiceMemo {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for VoiceMemo {
    fn drop(&mut self) {
        let _ = self.send("close slate_rec");
        let _ = self.send("close slate_play");
        if let Some(m) = self.module.take() {
            unsafe {
                let _ = FreeLibrary(m);
            }
        }
    }
}

impl VoiceMemo {
    pub fn new() -> Self {
        let (module, mci) = unsafe {
            if let Ok(h) = LoadLibraryW(w!("winmm.dll")) {
                if let Some(p) = GetProcAddress(h, s!("mciSendStringW")) {
                    let f: FnMciSendStringW = std::mem::transmute_copy(&p);
                    (Some(h), Some(f))
                } else {
                    let _ = FreeLibrary(h);
                    (None, None)
                }
            } else {
                (None, None)
            }
        };
        Self {
            module,
            mci,
            recording: false,
            rec_started: None,
            current_file: None,
            playing_file: None,
        }
    }

    fn send(&self, cmd: &str) -> u32 {
        let Some(f) = self.mci else { return 1 };
        let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { f(wide.as_ptr(), ptr::null_mut(), 0, 0) }
    }

    pub fn elapsed_secs(&self) -> u64 {
        self.rec_started.map(|s| s.elapsed().as_secs()).unwrap_or(0)
    }

    pub fn start_recording(&mut self, vault_root: &Path) -> Result<PathBuf, String> {
        if self.recording {
            return self
                .current_file
                .clone()
                .ok_or_else(|| "already recording".to_owned());
        }
        let assets = vault_root.join("assets");
        fs::create_dir_all(&assets).map_err(|e| format!("create assets dir failed: {e}"))?;
        let (y, m, d, hh, mm) = local_now_parts();
        let ss = slate_core::history_tree::now_ms() % 60_000 / 1000;
        let path = assets.join(format!("voice-{y:04}{m:02}{d:02}-{hh:02}{mm:02}{ss:02}.wav"));

        let _ = self.send("close slate_rec");
        if self.send("open new type waveaudio alias slate_rec") != 0 {
            return Err("No microphone device available".to_owned());
        }
        let _ = self.send("set slate_rec bitspersample 16 channels 1 samplespersec 16000");
        if self.send("record slate_rec") != 0 {
            let _ = self.send("close slate_rec");
            return Err("Failed to start audio recording".to_owned());
        }
        self.recording = true;
        self.rec_started = Some(Instant::now());
        self.current_file = Some(path.clone());
        Ok(path)
    }

    pub fn stop_and_save(&mut self) -> Result<(PathBuf, String), String> {
        if !self.recording {
            return Err("not recording".to_owned());
        }
        let path = self
            .current_file
            .take()
            .ok_or_else(|| "missing target audio path".to_owned())?;
        let _ = self.send("stop slate_rec");
        let cmd = format!("save slate_rec \"{}\"", path.display());
        let rc = self.send(&cmd);
        let _ = self.send("close slate_rec");
        self.recording = false;
        self.rec_started = None;
        if rc != 0 {
            return Err("Failed to save WAV recording".to_owned());
        }
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("voice.wav");
        Ok((path.clone(), format!("assets/{fname}")))
    }

    pub fn play_file(&mut self, path: &Path) -> Result<(), String> {
        let _ = self.send("close slate_play");
        let open_cmd = format!("open \"{}\" type waveaudio alias slate_play", path.display());
        if self.send(&open_cmd) != 0 {
            return Err("Could not play audio file".to_owned());
        }
        let _ = self.send("play slate_play");
        self.playing_file = Some(path.to_path_buf());
        Ok(())
    }

    pub fn stop_playback(&mut self) {
        let _ = self.send("close slate_play");
        self.playing_file = None;
    }
}
