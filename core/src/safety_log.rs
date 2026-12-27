use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

use crate::history_tree::now_ms;
use crate::text_engine::TextEngine;

const LOG_HEADER_MAGIC: &[u8; 4] = b"SLWL";
const LOG_VERSION: u16 = 1;
const RECORD_MAGIC: u32 = 0x534C_5243; // "SLRC"

const OP_BASE_SNAPSHOT: u8 = 1;
const OP_INSERT: u8 = 2;
const OP_DELETE: u8 = 3;
const OP_META: u8 = 4;
const OP_SAVED: u8 = 5;

/// Precomputed CRC32C (Castagnoli) lookup table (0x82F63B78 reflected).
const CRC32C_TABLE: [u32; 256] = make_crc32c_table();

const fn make_crc32c_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0x82F6_3B78;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

#[inline]
pub fn crc32c_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &b in bytes {
        let idx = ((crc ^ b as u32) & 0xFF) as usize;
        crc = (crc >> 8) ^ CRC32C_TABLE[idx];
    }
    crc
}

#[inline]
pub fn crc32c(bytes: &[u8]) -> u32 {
    !crc32c_update(!0u32, bytes)
}

/// Deterministic 64-bit FNV-1a hash used for stable recovery file IDs.
pub fn path_hash_hex(input: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in input.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogOp {
    BaseSnapshot(Vec<u8>),
    Insert { byte_offset: u64, data: Vec<u8> },
    Delete { byte_offset: u64, byte_len: u64 },
    Meta { file_path: String },
    Saved,
}

#[derive(Clone, Debug)]
pub struct RecoveredDoc {
    pub file_path: Option<String>,
    pub text: TextEngine,
    pub dirty_after_save: bool,
    pub records_replayed: usize,
    pub skipped_corrupt_tail: bool,
    pub last_timestamp_ms: u64,
}

/// Crash-proof append-only Write-Ahead Log protected by per-record CRC32C.
/// Stored inside `%LOCALAPPDATA%\Slate\recovery\` so user folders stay spotless.
pub struct SafetyLog {
    file: File,
    seq: u64,
}

impl SafetyLog {
    pub fn open_or_create(path: &Path) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let existed = path.exists() && path.metadata().map(|m| m.len() >= 16).unwrap_or(false);
        let next_seq = if existed {
            Self::replay(path)
                .map(|r| (r.records_replayed as u64) + 1)
                .unwrap_or(1)
        } else {
            1
        };
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(path)?;
        if !existed {
            let mut hdr = [0u8; 16];
            hdr[0..4].copy_from_slice(LOG_HEADER_MAGIC);
            hdr[4..6].copy_from_slice(&LOG_VERSION.to_le_bytes());
            file.write_all(&hdr)?;
            file.flush()?;
        }
        Ok(Self { file, seq: next_seq })
    }

    pub fn rewrite_snapshot(path: &Path, doc_path: Option<&str>, text: &TextEngine) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)?;
        let mut hdr = [0u8; 16];
        hdr[0..4].copy_from_slice(LOG_HEADER_MAGIC);
        hdr[4..6].copy_from_slice(&LOG_VERSION.to_le_bytes());
        file.write_all(&hdr)?;
        let mut log = Self { file, seq: 1 };
        if let Some(p) = doc_path {
            log.append(&LogOp::Meta {
                file_path: p.to_owned(),
            })?;
        }
        // Snapshot only reasonable sizes (< 32 MB) directly; huge files rely on path + deltas.
        if text.len_bytes() <= 32 * 1024 * 1024 {
            let mut buf = Vec::with_capacity(text.len_bytes());
            text.for_each_chunk(|b| {
                buf.extend_from_slice(b);
                true
            });
            log.append(&LogOp::BaseSnapshot(buf))?;
        }
        log.sync()?;
        Ok(log)
    }

    pub fn append(&mut self, op: &LogOp) -> io::Result<()> {
        let ts = now_ms();
        let (code, payload) = encode_op(op);
        let payload_len = payload.len() as u32;

        let mut header = Vec::with_capacity(21 + payload.len());
        header.extend_from_slice(&self.seq.to_le_bytes());
        header.extend_from_slice(&ts.to_le_bytes());
        header.push(code);
        header.extend_from_slice(&payload_len.to_le_bytes());
        header.extend_from_slice(&payload);
        let checksum = crc32c(&header);

        self.file.write_all(&RECORD_MAGIC.to_le_bytes())?;
        self.file.write_all(&header)?;
        self.file.write_all(&checksum.to_le_bytes())?;
        self.file.flush()?;
        self.seq += 1;
        Ok(())
    }

    pub fn sync(&mut self) -> io::Result<()> {
        self.file.flush()?;
        self.file.sync_data()
    }

    pub fn clear(path: &Path) {
        let _ = fs::remove_file(path);
    }

    /// Replays a recovery log file, stopping safely at the first torn or
    /// corrupted trailing record so all intact keystrokes survive.
    pub fn replay(path: &Path) -> io::Result<RecoveredDoc> {
        let mut raw = Vec::new();
        File::open(path)?.read_to_end(&mut raw)?;
        Self::replay_bytes(&raw)
    }

    pub fn replay_bytes(raw: &[u8]) -> io::Result<RecoveredDoc> {
        if raw.len() < 16 || &raw[0..4] != LOG_HEADER_MAGIC {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid safety log header",
            ));
        }
        let version = u16::from_le_bytes([raw[4], raw[5]]);
        if version != LOG_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unsupported safety log version",
            ));
        }

        let mut pos = 16usize;
        let mut file_path: Option<String> = None;
        let mut text = TextEngine::new();
        let mut dirty_after_save = false;
        let mut records_replayed = 0usize;
        let mut skipped_corrupt_tail = false;
        let mut last_timestamp_ms = 0u64;

        while pos < raw.len() {
            // Need magic(4) + seq(8) + ts(8) + op(1) + len(4) + crc(4) = 29 bytes min.
            if pos + 29 > raw.len() {
                skipped_corrupt_tail = true;
                break;
            }
            let magic = u32::from_le_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]]);
            if magic != RECORD_MAGIC {
                skipped_corrupt_tail = true;
                break;
            }
            let body_start = pos + 4;
            let ts = u64::from_le_bytes(raw[body_start + 8..body_start + 16].try_into().unwrap());
            let code = raw[body_start + 16];
            let payload_len =
                u32::from_le_bytes(raw[body_start + 17..body_start + 21].try_into().unwrap())
                    as usize;
            let body_end = match body_start.checked_add(21).and_then(|v| v.checked_add(payload_len)) {
                Some(v) if v + 4 <= raw.len() => v,
                _ => {
                    skipped_corrupt_tail = true;
                    break;
                }
            };
            let stored_crc =
                u32::from_le_bytes(raw[body_end..body_end + 4].try_into().unwrap());
            let actual_crc = crc32c(&raw[body_start..body_end]);
            if stored_crc != actual_crc {
                skipped_corrupt_tail = true;
                break;
            }

            let payload = &raw[body_start + 21..body_end];
            if let Some(op) = decode_op(code, payload) {
                match op {
                    LogOp::Meta { file_path: p } => file_path = Some(p),
                    LogOp::BaseSnapshot(bytes) => {
                        text = TextEngine::from_bytes(bytes);
                        dirty_after_save = true;
                    }
                    LogOp::Insert { byte_offset, data } => {
                        let s = String::from_utf8_lossy(&data);
                        text.insert(byte_offset as usize, &s);
                        dirty_after_save = true;
                    }
                    LogOp::Delete {
                        byte_offset,
                        byte_len,
                    } => {
                        let s = byte_offset as usize;
                        let e = s.saturating_add(byte_len as usize);
                        text.delete_range(s, e);
                        dirty_after_save = true;
                    }
                    LogOp::Saved => {
                        dirty_after_save = false;
                    }
                }
                records_replayed += 1;
                last_timestamp_ms = ts;
            } else {
                skipped_corrupt_tail = true;
                break;
            }
            pos = body_end + 4;
        }

        Ok(RecoveredDoc {
            file_path,
            text,
            dirty_after_save,
            records_replayed,
            skipped_corrupt_tail,
            last_timestamp_ms,
        })
    }
}

fn encode_op(op: &LogOp) -> (u8, Vec<u8>) {
    match op {
        LogOp::BaseSnapshot(bytes) => (OP_BASE_SNAPSHOT, bytes.clone()),
        LogOp::Insert { byte_offset, data } => {
            let mut out = Vec::with_capacity(8 + data.len());
            out.extend_from_slice(&byte_offset.to_le_bytes());
            out.extend_from_slice(data);
            (OP_INSERT, out)
        }
        LogOp::Delete {
            byte_offset,
            byte_len,
        } => {
            let mut out = Vec::with_capacity(16);
            out.extend_from_slice(&byte_offset.to_le_bytes());
            out.extend_from_slice(&byte_len.to_le_bytes());
            (OP_DELETE, out)
        }
        LogOp::Meta { file_path } => (OP_META, file_path.as_bytes().to_vec()),
        LogOp::Saved => (OP_SAVED, Vec::new()),
    }
}

fn decode_op(code: u8, payload: &[u8]) -> Option<LogOp> {
    match code {
        OP_BASE_SNAPSHOT => Some(LogOp::BaseSnapshot(payload.to_vec())),
        OP_INSERT => {
            if payload.len() < 8 {
                return None;
            }
            let byte_offset = u64::from_le_bytes(payload[0..8].try_into().ok()?);
            Some(LogOp::Insert {
                byte_offset,
                data: payload[8..].to_vec(),
            })
        }
        OP_DELETE => {
            if payload.len() != 16 {
                return None;
            }
            let byte_offset = u64::from_le_bytes(payload[0..8].try_into().ok()?);
            let byte_len = u64::from_le_bytes(payload[8..16].try_into().ok()?);
            Some(LogOp::Delete {
                byte_offset,
                byte_len,
            })
        }
        OP_META => Some(LogOp::Meta {
            file_path: String::from_utf8(payload.to_vec()).ok()?,
        }),
        OP_SAVED => Some(LogOp::Saved),
        _ => None,
    }
}
