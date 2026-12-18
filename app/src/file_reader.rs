use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;

use slate_core::{ByteStore, TextEngine};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetFileSizeEx, MoveFileExW, ReplaceFileW, FILE_ATTRIBUTE_NORMAL,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, MOVEFILE_REPLACE_EXISTING,
    MOVEFILE_WRITE_THROUGH, OPEN_EXISTING, REPLACE_FILE_FLAGS,
};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS,
    PAGE_READONLY,
};

/// Files up to 16 MB are copied into RAM and closed immediately so external
/// tools (git, compilers, AI agents) never hit Windows file-sharing locks.
pub const MMAP_THRESHOLD_BYTES: u64 = 16 * 1024 * 1024;
/// Files larger than 64 MB index only the first 16 MB on open so line 1 paints
/// in under 1 ms while background scanning finishes the rest.
pub const LAZY_INDEX_THRESHOLD_BYTES: u64 = 64 * 1024 * 1024;
pub const INITIAL_LAZY_PREFIX_BYTES: usize = 16 * 1024 * 1024;

pub struct LoadedFile {
    pub engine: TextEngine,
    pub has_bom: bool,
    pub used_mmap: bool,
    pub stamp: Option<(u64, u64)>,
}

/// Read-only Windows memory-mapped file view implementing `slate_core::ByteStore`.
/// Opened with `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE` so it
/// does not block external readers or replacements.
pub struct MappedFile {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    mapping: HANDLE,
    file: HANDLE,
    len: usize,
}

// SAFETY: Read-only mapping whose lifetime is tied to `self`.
unsafe impl Send for MappedFile {}
unsafe impl Sync for MappedFile {}

impl MappedFile {
    pub fn open(path: &Path) -> io::Result<Self> {
        let wide = to_wide(path);
        // GENERIC_READ = 0x80000000
        let file = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                0x8000_0000,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        }
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("open failed: {e}")))?;

        if file == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }

        let mut size_i64 = 0i64;
        if let Err(e) = unsafe { GetFileSizeEx(file, &mut size_i64) } {
            unsafe {
                let _ = CloseHandle(file);
            }
            return Err(io::Error::new(io::ErrorKind::Other, format!("size failed: {e}")));
        }
        if size_i64 <= 0 {
            unsafe {
                let _ = CloseHandle(file);
            }
            return Err(io::Error::new(io::ErrorKind::InvalidData, "empty file"));
        }
        let len = usize::try_from(size_i64 as u64).map_err(|_| {
            unsafe {
                let _ = CloseHandle(file);
            }
            io::Error::new(io::ErrorKind::Other, "file exceeds address space")
        })?;

        let mapping = unsafe { CreateFileMappingW(file, None, PAGE_READONLY, 0, 0, None) }
            .map_err(|e| {
                unsafe {
                    let _ = CloseHandle(file);
                }
                io::Error::new(io::ErrorKind::Other, format!("mapping failed: {e}"))
            })?;

        let view = unsafe { MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0) };
        if view.Value.is_null() {
            unsafe {
                let _ = CloseHandle(mapping);
                let _ = CloseHandle(file);
            }
            return Err(io::Error::last_os_error());
        }

        Ok(Self {
            view,
            mapping,
            file,
            len,
        })
    }
}

impl ByteStore for MappedFile {
    #[inline]
    fn as_bytes(&self) -> &[u8] {
        // SAFETY: `view.Value` is a valid read-only mapping of length `self.len`
        // for the full lifetime of `self`.
        unsafe { std::slice::from_raw_parts(self.view.Value as *const u8, self.len) }
    }
}

impl Drop for MappedFile {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.mapping);
            let _ = CloseHandle(self.file);
        }
    }
}

/// Loads a file using smart dual-mode I/O:
/// - `<= 16 MB`: reads into memory and immediately closes the OS handle (zero lock!).
/// - `> 16 MB`: read-only shared `mmap` (zero copy!).
/// - `> 64 MB`: lazy prefix index for sub-millisecond startup.
pub fn load_file(path: &Path) -> io::Result<LoadedFile> {
    let meta = fs::metadata(path)?;
    let byte_len = meta.len();
    let stamp = file_stamp_from_meta(&meta);

    if byte_len == 0 {
        return Ok(LoadedFile {
            engine: TextEngine::new(),
            has_bom: false,
            used_mmap: false,
            stamp,
        });
    }

    if byte_len <= MMAP_THRESHOLD_BYTES {
        let mut raw = Vec::with_capacity(byte_len as usize);
        File::open(path)?.read_to_end(&mut raw)?;
        let (has_bom, engine) = if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
            raw.drain(0..3);
            (true, TextEngine::from_bytes(raw))
        } else {
            (false, TextEngine::from_bytes(raw))
        };
        return Ok(LoadedFile {
            engine,
            has_bom,
            used_mmap: false,
            stamp,
        });
    }

    let mapped = Arc::new(MappedFile::open(path)?);
    let slice = mapped.as_bytes();
    let has_bom = slice.starts_with(&[0xEF, 0xBB, 0xBF]);
    let store: Arc<dyn ByteStore> = if has_bom {
        Arc::new(SkipPrefixStore {
            inner: mapped,
            skip: 3,
        })
    } else {
        mapped
    };

    let engine = if byte_len > LAZY_INDEX_THRESHOLD_BYTES {
        TextEngine::from_store_lazy(store, INITIAL_LAZY_PREFIX_BYTES)
    } else {
        TextEngine::from_store(store)
    };

    Ok(LoadedFile {
        engine,
        has_bom,
        used_mmap: true,
        stamp,
    })
}

struct SkipPrefixStore {
    inner: Arc<MappedFile>,
    skip: usize,
}

impl ByteStore for SkipPrefixStore {
    #[inline]
    fn as_bytes(&self) -> &[u8] {
        let b = self.inner.as_bytes();
        if self.skip <= b.len() {
            &b[self.skip..]
        } else {
            &[]
        }
    }
}

/// Atomically writes `engine` to `path` via temp file + fsync + `ReplaceFileW`
/// (preserving NTFS ACLs/metadata when replacing an existing file).
pub fn save_atomic(path: &Path, engine: &TextEngine, has_bom: bool) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("note.txt");
    let pid = std::process::id();
    let tmp = parent.join(format!(".{fname}.{pid}.slate.tmp"));

    let write_res = (|| -> io::Result<()> {
        let file = File::create(&tmp)?;
        let mut writer = BufWriter::with_capacity(64 * 1024, file);
        if has_bom {
            writer.write_all(&[0xEF, 0xBB, 0xBF])?;
        }
        engine.write_to(&mut writer)?;
        writer.flush()?;
        let inner = writer.into_inner().map_err(|e| e.into_error())?;
        inner.sync_all()?;
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }

    let tmp_w = to_wide(&tmp);
    let dst_w = to_wide(path);

    if path.exists() {
        let replaced = unsafe {
            ReplaceFileW(
                PCWSTR(dst_w.as_ptr()),
                PCWSTR(tmp_w.as_ptr()),
                PCWSTR::null(),
                REPLACE_FILE_FLAGS(0),
                None,
                None,
            )
        };
        if replaced.is_ok() {
            return Ok(());
        }
    }

    // Fallback for new files or filesystems where ReplaceFileW isn't applicable.
    let moved = unsafe {
        MoveFileExW(
            PCWSTR(tmp_w.as_ptr()),
            PCWSTR(dst_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if let Err(e) = moved {
        let _ = fs::remove_file(&tmp);
        return Err(io::Error::new(
            io::ErrorKind::Other,
            format!("atomic replace failed: {e}"),
        ));
    }
    Ok(())
}

pub fn file_stamp(path: &Path) -> Option<(u64, u64)> {
    let meta = fs::metadata(path).ok()?;
    file_stamp_from_meta(&meta)
}

fn file_stamp_from_meta(meta: &fs::Metadata) -> Option<(u64, u64)> {
    use std::os::windows::fs::MetadataExt;
    Some((meta.len(), meta.last_write_time()))
}

pub fn to_wide(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}
