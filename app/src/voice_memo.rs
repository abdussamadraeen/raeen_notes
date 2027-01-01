use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use windows::core::{s, w};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::vault_store::local_now_parts;

type HWAVEIN = *mut c_void;
type FnMciSendStringW = unsafe extern "system" fn(*const u16, *mut u16, u32, isize) -> u32;
type FnPlaySoundW = unsafe extern "system" fn(*const u16, isize, u32) -> i32;
type FnWaveInGetNumDevs = unsafe extern "system" fn() -> u32;
type FnWaveInOpen = unsafe extern "system" fn(
    *mut HWAVEIN,
    u32,
    *const WaveFormatEx,
    usize,
    usize,
    u32,
) -> u32;
type FnWaveInPrepareHeader = unsafe extern "system" fn(HWAVEIN, *mut WaveHdr, u32) -> u32;
type FnWaveInUnprepareHeader = unsafe extern "system" fn(HWAVEIN, *mut WaveHdr, u32) -> u32;
type FnWaveInAddBuffer = unsafe extern "system" fn(HWAVEIN, *mut WaveHdr, u32) -> u32;
type FnWaveInStart = unsafe extern "system" fn(HWAVEIN) -> u32;
type FnWaveInStop = unsafe extern "system" fn(HWAVEIN) -> u32;
type FnWaveInReset = unsafe extern "system" fn(HWAVEIN) -> u32;
type FnWaveInClose = unsafe extern "system" fn(HWAVEIN) -> u32;

const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
const WAVE_FORMAT_PCM: u16 = 1;
const CALLBACK_NULL: u32 = 0;
const WHDR_DONE: u32 = 0x0000_0001;
const SND_ASYNC: u32 = 0x0001;
const SND_NODEFAULT: u32 = 0x0002;
const SND_FILENAME: u32 = 0x0002_0000;

#[repr(C)]
#[derive(Clone, Copy)]
struct WaveFormatEx {
    w_format_tag: u16,
    n_channels: u16,
    n_samples_per_sec: u32,
    n_avg_bytes_per_sec: u32,
    n_block_align: u16,
    w_bits_per_sample: u16,
    cb_size: u16,
}

#[repr(C)]
struct WaveHdr {
    lp_data: *mut u8,
    dw_buffer_length: u32,
    dw_bytes_recorded: u32,
    dw_user: usize,
    dw_flags: u32,
    dw_loops: u32,
    lp_next: *mut WaveHdr,
    reserved: usize,
}

struct CaptureJob {
    stop_flag: Arc<AtomicBool>,
    pcm_samples: Arc<Mutex<Vec<u8>>>,
    sample_rate: u32,
    channels: u16,
    bits_per_sample: u16,
    thread: Option<JoinHandle<()>>,
}

/// Zero-dependency Windows voice memo recorder & player backed by direct Win32 `waveIn*` PCM capture
/// (with automatic multi-format fallback across laptop arrays, USB mics, and Bluetooth headsets).
pub struct VoiceMemo {
    module: Option<HMODULE>,
    mci: Option<FnMciSendStringW>,
    play_sound: Option<FnPlaySoundW>,
    wave_in_num_devs: Option<FnWaveInGetNumDevs>,
    wave_in_open: Option<FnWaveInOpen>,
    wave_in_prep: Option<FnWaveInPrepareHeader>,
    wave_in_unprep: Option<FnWaveInUnprepareHeader>,
    wave_in_add: Option<FnWaveInAddBuffer>,
    wave_in_start: Option<FnWaveInStart>,
    wave_in_stop: Option<FnWaveInStop>,
    wave_in_reset: Option<FnWaveInReset>,
    wave_in_close: Option<FnWaveInClose>,
    pub recording: bool,
    pub rec_started: Option<Instant>,
    pub current_file: Option<PathBuf>,
    pub playing_file: Option<PathBuf>,
    capture: Option<CaptureJob>,
}

impl Default for VoiceMemo {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for VoiceMemo {
    fn drop(&mut self) {
        self.stop_capture_thread();
        self.stop_playback();
        if let Some(m) = self.module.take() {
            unsafe {
                let _ = FreeLibrary(m);
            }
        }
    }
}

unsafe fn load_sym<T: Copy>(h: HMODULE, name: windows::core::PCSTR) -> Option<T> {
    unsafe { GetProcAddress(h, name).map(|p| std::mem::transmute_copy(&p)) }
}

impl VoiceMemo {
    pub fn new() -> Self {
        unsafe {
            let Ok(h) = LoadLibraryW(w!("winmm.dll")) else {
                return Self {
                    module: None,
                    mci: None,
                    play_sound: None,
                    wave_in_num_devs: None,
                    wave_in_open: None,
                    wave_in_prep: None,
                    wave_in_unprep: None,
                    wave_in_add: None,
                    wave_in_start: None,
                    wave_in_stop: None,
                    wave_in_reset: None,
                    wave_in_close: None,
                    recording: false,
                    rec_started: None,
                    current_file: None,
                    playing_file: None,
                    capture: None,
                };
            };
            Self {
                module: Some(h),
                mci: load_sym(h, s!("mciSendStringW")),
                play_sound: load_sym(h, s!("PlaySoundW")),
                wave_in_num_devs: load_sym(h, s!("waveInGetNumDevs")),
                wave_in_open: load_sym(h, s!("waveInOpen")),
                wave_in_prep: load_sym(h, s!("waveInPrepareHeader")),
                wave_in_unprep: load_sym(h, s!("waveInUnprepareHeader")),
                wave_in_add: load_sym(h, s!("waveInAddBuffer")),
                wave_in_start: load_sym(h, s!("waveInStart")),
                wave_in_stop: load_sym(h, s!("waveInStop")),
                wave_in_reset: load_sym(h, s!("waveInReset")),
                wave_in_close: load_sym(h, s!("waveInClose")),
                recording: false,
                rec_started: None,
                current_file: None,
                playing_file: None,
                capture: None,
            }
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
        let Some(num_devs) = self.wave_in_num_devs else {
            return Err("Windows audio capture API unavailable".to_owned());
        };
        if unsafe { num_devs() } == 0 {
            return Err("No microphone device detected".to_owned());
        }
        let (Some(w_open), Some(w_prep), Some(w_unprep), Some(w_add), Some(w_start), Some(w_stop), Some(w_reset), Some(w_close)) = (
            self.wave_in_open,
            self.wave_in_prep,
            self.wave_in_unprep,
            self.wave_in_add,
            self.wave_in_start,
            self.wave_in_stop,
            self.wave_in_reset,
            self.wave_in_close,
        ) else {
            return Err("winmm waveIn API incomplete".to_owned());
        };

        let assets = vault_root.join("assets");
        fs::create_dir_all(&assets).map_err(|e| format!("create assets dir failed: {e}"))?;
        let (y, m, d, hh, mm) = local_now_parts();
        let ss = (slate_core::history_tree::now_ms() / 1000) % 60;
        let base_stem = format!("voice-{y:04}{m:02}{d:02}-{hh:02}{mm:02}{ss:02}");
        let mut path = assets.join(format!("{base_stem}.wav"));
        let mut n = 2usize;
        while path.exists() {
            path = assets.join(format!("{base_stem}-{n}.wav"));
            n += 1;
        }

        let candidates: &[(u32, u16, u16)] = &[
            (44100, 1, 16),
            (48000, 1, 16),
            (16000, 1, 16),
            (44100, 2, 16),
            (48000, 2, 16),
        ];

        let mut chosen_hwi: HWAVEIN = ptr::null_mut();
        let mut chosen_fmt = WaveFormatEx {
            w_format_tag: WAVE_FORMAT_PCM,
            n_channels: 1,
            n_samples_per_sec: 44100,
            n_avg_bytes_per_sec: 88200,
            n_block_align: 2,
            w_bits_per_sample: 16,
            cb_size: 0,
        };
        let mut opened = false;
        for &(rate, ch, bits) in candidates {
            let block_align = ch * (bits / 8);
            let fmt = WaveFormatEx {
                w_format_tag: WAVE_FORMAT_PCM,
                n_channels: ch,
                n_samples_per_sec: rate,
                n_avg_bytes_per_sec: rate * block_align as u32,
                n_block_align: block_align,
                w_bits_per_sample: bits,
                cb_size: 0,
            };
            let mut hwi: HWAVEIN = ptr::null_mut();
            let rc = unsafe { w_open(&mut hwi, WAVE_MAPPER, &fmt, 0, 0, CALLBACK_NULL) };
            if rc == 0 && !hwi.is_null() {
                chosen_hwi = hwi;
                chosen_fmt = fmt;
                opened = true;
                break;
            }
        }
        if !opened {
            return Err("Could not open microphone (check Windows mic permissions)".to_owned());
        }

        // Convert pointer handle to `usize` so capture worker owns lifecycle cleanly across threads.
        let hwi_addr = chosen_hwi as usize;
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let pcm_samples = Arc::new(Mutex::new(Vec::<u8>::with_capacity(256 * 1024)));
        let pcm_clone = Arc::clone(&pcm_samples);
        let chunk_bytes = (chosen_fmt.n_avg_bytes_per_sec as usize / 10).max(2048);

        let handle = thread::spawn(move || unsafe {
            let hwi = hwi_addr as HWAVEIN;
            const BUF_COUNT: usize = 4;
            let mut raw_bufs: Vec<Vec<u8>> = (0..BUF_COUNT).map(|_| vec![0u8; chunk_bytes]).collect();
            let mut hdrs: Vec<WaveHdr> = (0..BUF_COUNT)
                .map(|i| WaveHdr {
                    lp_data: raw_bufs[i].as_mut_ptr(),
                    dw_buffer_length: chunk_bytes as u32,
                    dw_bytes_recorded: 0,
                    dw_user: 0,
                    dw_flags: 0,
                    dw_loops: 0,
                    lp_next: ptr::null_mut(),
                    reserved: 0,
                })
                .collect();
            let hdr_sz = std::mem::size_of::<WaveHdr>() as u32;
            for hdr in &mut hdrs {
                let _ = w_prep(hwi, hdr, hdr_sz);
                let _ = w_add(hwi, hdr, hdr_sz);
            }
            let _ = w_start(hwi);

            let mut ring_head = 0usize;
            while !stop_clone.load(Ordering::Relaxed) {
                let mut any = false;
                for step in 0..BUF_COUNT {
                    let idx = (ring_head + step) % BUF_COUNT;
                    let hdr = &mut hdrs[idx];
                    let hp: *mut WaveHdr = hdr;
                    std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
                    let flags = ptr::read_volatile(ptr::addr_of!((*hp).dw_flags));
                    if (flags & WHDR_DONE) != 0 {
                        any = true;
                        let rec_bytes = ptr::read_volatile(ptr::addr_of!((*hp).dw_bytes_recorded)) as usize;
                        let buf_cap = ptr::read_volatile(ptr::addr_of!((*hp).dw_buffer_length)) as usize;
                        let data_ptr = ptr::read_volatile(ptr::addr_of!((*hp).lp_data));
                        let rec = rec_bytes.min(buf_cap);
                        if rec > 0 && !data_ptr.is_null() {
                            const MAX_PCM_BYTES: usize = 256 * 1024 * 1024;
                            if let Ok(mut out) = pcm_clone.lock() {
                                if out.len() < MAX_PCM_BYTES {
                                    let take = rec.min(MAX_PCM_BYTES - out.len());
                                    let slice = std::slice::from_raw_parts(data_ptr, take);
                                    out.extend_from_slice(slice);
                                }
                            }
                        }
                        ptr::write_volatile(ptr::addr_of_mut!((*hp).dw_bytes_recorded), 0);
                        ptr::write_volatile(ptr::addr_of_mut!((*hp).dw_flags), flags & !WHDR_DONE);
                        let _ = w_add(hwi, hdr, hdr_sz);
                        ring_head = (idx + 1) % BUF_COUNT;
                    }
                }
                if !any {
                    thread::sleep(std::time::Duration::from_millis(12));
                }
            }

            let _ = w_stop(hwi);
            let _ = w_reset(hwi);
            std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
            for step in 0..BUF_COUNT {
                let idx = (ring_head + step) % BUF_COUNT;
                let hdr = &mut hdrs[idx];
                let hp: *mut WaveHdr = hdr;
                let rec_bytes = ptr::read_volatile(ptr::addr_of!((*hp).dw_bytes_recorded)) as usize;
                let buf_cap = ptr::read_volatile(ptr::addr_of!((*hp).dw_buffer_length)) as usize;
                let data_ptr = ptr::read_volatile(ptr::addr_of!((*hp).lp_data));
                if rec_bytes > 0 && !data_ptr.is_null() {
                    const MAX_PCM_BYTES: usize = 256 * 1024 * 1024;
                    let rec = rec_bytes.min(buf_cap);
                    if let Ok(mut out) = pcm_clone.lock() {
                        if out.len() < MAX_PCM_BYTES {
                            let take = rec.min(MAX_PCM_BYTES - out.len());
                            let slice = std::slice::from_raw_parts(data_ptr, take);
                            out.extend_from_slice(slice);
                        }
                    }
                }
                let _ = w_unprep(hwi, hdr, hdr_sz);
            }
            let _ = w_close(hwi);
        });

        self.capture = Some(CaptureJob {
            stop_flag,
            pcm_samples,
            sample_rate: chosen_fmt.n_samples_per_sec,
            channels: chosen_fmt.n_channels,
            bits_per_sample: chosen_fmt.w_bits_per_sample,
            thread: Some(handle),
        });
        self.recording = true;
        self.rec_started = Some(Instant::now());
        self.current_file = Some(path.clone());
        Ok(path)
    }

    fn stop_capture_thread(&mut self) -> Option<(Vec<u8>, u32, u16, u16)> {
        let mut job = self.capture.take()?;
        job.stop_flag.store(true, Ordering::Relaxed);
        if let Some(t) = job.thread.take() {
            let _ = t.join();
        }
        let pcm = job
            .pcm_samples
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        Some((pcm, job.sample_rate, job.channels, job.bits_per_sample))
    }

    pub fn stop_and_save(&mut self) -> Result<(PathBuf, String), String> {
        if !self.recording {
            return Err("not recording".to_owned());
        }
        self.recording = false;
        self.rec_started = None;
        let path = self
            .current_file
            .take()
            .ok_or_else(|| "missing target audio path".to_owned())?;
        let Some((pcm, sample_rate, channels, bits_per_sample)) = self.stop_capture_thread() else {
            return Err("Capture session missing".to_owned());
        };
        if pcm.is_empty() {
            return Err("No audio captured from microphone".to_owned());
        }

        let wav = encode_pcm_wav(&pcm, sample_rate, channels, bits_per_sample);
        fs::write(&path, &wav).map_err(|e| format!("Failed to save WAV recording: {e}"))?;

        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("voice.wav");
        Ok((path.clone(), format!("assets/{fname}")))
    }

    pub fn play_file(&mut self, path: &Path) -> Result<(), String> {
        self.stop_playback();
        let path_str = path.to_string_lossy();
        if path_str.chars().any(|c| c == '"' || c.is_control()) || !path.exists() {
            return Err("Invalid or missing audio file".to_owned());
        }
        let lower = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if lower == "wav" {
            if let Some(ps) = self.play_sound {
                let wide: Vec<u16> = path_str
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                if unsafe { ps(wide.as_ptr(), 0, SND_FILENAME | SND_ASYNC | SND_NODEFAULT) } != 0 {
                    self.playing_file = Some(path.to_path_buf());
                    return Ok(());
                }
            }
        }
        let open_cmd = format!("open \"{path_str}\" alias slate_play");
        if self.send(&open_cmd) != 0 {
            return Err("Could not play audio file".to_owned());
        }
        let _ = self.send("play slate_play");
        self.playing_file = Some(path.to_path_buf());
        Ok(())
    }

    pub fn stop_playback(&mut self) {
        if let Some(ps) = self.play_sound {
            unsafe {
                let _ = ps(ptr::null(), 0, 0);
            }
        }
        let _ = self.send("close slate_play");
        self.playing_file = None;
    }
}

fn encode_pcm_wav(pcm: &[u8], sample_rate: u32, channels: u16, bits_per_sample: u16) -> Vec<u8> {
    let data_len = pcm.len() as u32;
    let riff_len = 36u32.saturating_add(data_len);
    let block_align = channels * (bits_per_sample / 8);
    let byte_rate = sample_rate * block_align as u32;

    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_len.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(pcm);
    out
}
