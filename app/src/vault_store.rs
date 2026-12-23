use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::{c_void, CString};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;

use slate_core::{
    cosine_i8, embed_text_128, parse_note_metadata, reciprocal_rank_fusion, set_frontmatter_field,
    toggle_task_line, CardColor, TextEngine, VEC_DIM,
};
use windows::core::{s, w};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::GetLocalTime;

use crate::file_reader::save_atomic;
use crate::storage_dir::{AppPaths, AppSettings};

const SQLITE_OK: i32 = 0;
const SQLITE_ROW: i32 = 100;
const SQLITE_DONE: i32 = 101;
const SQLITE_OPEN_READWRITE: i32 = 0x0000_0002;
const SQLITE_OPEN_CREATE: i32 = 0x0000_0004;
const SQLITE_TRANSIENT: isize = -1;

const MAX_INDEX_FILE_BYTES: u64 = 4 * 1024 * 1024;

type FnOpenV2 = unsafe extern "C" fn(*const u8, *mut *mut c_void, i32, *const u8) -> i32;
type FnCloseV2 = unsafe extern "C" fn(*mut c_void) -> i32;
type FnExec = unsafe extern "C" fn(
    *mut c_void,
    *const u8,
    Option<unsafe extern "C" fn(*mut c_void, i32, *mut *mut u8, *mut *mut u8) -> i32>,
    *mut c_void,
    *mut *mut u8,
) -> i32;
type FnFree = unsafe extern "C" fn(*mut c_void);
type FnPrepareV2 =
    unsafe extern "C" fn(*mut c_void, *const u8, i32, *mut *mut c_void, *mut *const u8) -> i32;
type FnStep = unsafe extern "C" fn(*mut c_void) -> i32;
type FnReset = unsafe extern "C" fn(*mut c_void) -> i32;
type FnFinalize = unsafe extern "C" fn(*mut c_void) -> i32;
type FnBindText = unsafe extern "C" fn(*mut c_void, i32, *const u8, i32, isize) -> i32;
type FnBindInt64 = unsafe extern "C" fn(*mut c_void, i32, i64) -> i32;
type FnBindBlob = unsafe extern "C" fn(*mut c_void, i32, *const u8, i32, isize) -> i32;
type FnColText = unsafe extern "C" fn(*mut c_void, i32) -> *const u8;
type FnColInt64 = unsafe extern "C" fn(*mut c_void, i32) -> i64;
type FnColBlob = unsafe extern "C" fn(*mut c_void, i32) -> *const u8;
type FnColBytes = unsafe extern "C" fn(*mut c_void, i32) -> i32;
type FnColDouble = unsafe extern "C" fn(*mut c_void, i32) -> f64;
type FnErrmsg = unsafe extern "C" fn(*mut c_void) -> *const u8;

struct SqliteApi {
    module: HMODULE,
    open_v2: FnOpenV2,
    close_v2: FnCloseV2,
    exec: FnExec,
    free: FnFree,
    prepare_v2: FnPrepareV2,
    step: FnStep,
    reset: FnReset,
    finalize: FnFinalize,
    bind_text: FnBindText,
    bind_int64: FnBindInt64,
    bind_blob: FnBindBlob,
    col_text: FnColText,
    col_int64: FnColInt64,
    col_blob: FnColBlob,
    col_bytes: FnColBytes,
    col_double: FnColDouble,
    errmsg: FnErrmsg,
}

unsafe fn load_sym<T>(module: HMODULE, name: windows::core::PCSTR) -> Result<T, String> {
    let p = unsafe { GetProcAddress(module, name) }
        .ok_or_else(|| format!("missing winsqlite3 symbol: {:?}", name))?;
    Ok(unsafe { std::mem::transmute_copy::<_, T>(&p) })
}

impl SqliteApi {
    fn load() -> Result<Self, String> {
        let module = unsafe { LoadLibraryW(w!("winsqlite3.dll")) }
            .map_err(|e| format!("LoadLibraryW(winsqlite3.dll) failed: {e}"))?;
        let res = (|| -> Result<Self, String> {
            unsafe {
                Ok(Self {
                    module,
                    open_v2: load_sym(module, s!("sqlite3_open_v2"))?,
                    close_v2: load_sym(module, s!("sqlite3_close_v2"))?,
                    exec: load_sym(module, s!("sqlite3_exec"))?,
                    free: load_sym(module, s!("sqlite3_free"))?,
                    prepare_v2: load_sym(module, s!("sqlite3_prepare_v2"))?,
                    step: load_sym(module, s!("sqlite3_step"))?,
                    reset: load_sym(module, s!("sqlite3_reset"))?,
                    finalize: load_sym(module, s!("sqlite3_finalize"))?,
                    bind_text: load_sym(module, s!("sqlite3_bind_text"))?,
                    bind_int64: load_sym(module, s!("sqlite3_bind_int64"))?,
                    bind_blob: load_sym(module, s!("sqlite3_bind_blob"))?,
                    col_text: load_sym(module, s!("sqlite3_column_text"))?,
                    col_int64: load_sym(module, s!("sqlite3_column_int64"))?,
                    col_blob: load_sym(module, s!("sqlite3_column_blob"))?,
                    col_bytes: load_sym(module, s!("sqlite3_column_bytes"))?,
                    col_double: load_sym(module, s!("sqlite3_column_double"))?,
                    errmsg: load_sym(module, s!("sqlite3_errmsg"))?,
                })
            }
        })();
        if res.is_err() {
            unsafe {
                let _ = FreeLibrary(module);
            }
        }
        res
    }
}

struct SqliteDb {
    api: SqliteApi,
    db: *mut c_void,
}

impl Drop for SqliteDb {
    fn drop(&mut self) {
        unsafe {
            if !self.db.is_null() {
                let _ = (self.api.close_v2)(self.db);
                self.db = ptr::null_mut();
            }
            if !self.api.module.0.is_null() {
                let _ = FreeLibrary(self.api.module);
            }
        }
    }
}

struct Stmt<'a> {
    api: &'a SqliteApi,
    stmt: *mut c_void,
    db: *mut c_void,
}

impl<'a> Drop for Stmt<'a> {
    fn drop(&mut self) {
        if !self.stmt.is_null() {
            unsafe {
                let _ = (self.api.finalize)(self.stmt);
            }
            self.stmt = ptr::null_mut();
        }
    }
}

impl<'a> Stmt<'a> {
    fn bind_text(&self, idx: i32, val: &str) -> Result<(), String> {
        let bytes = val.as_bytes();
        let ptr = if bytes.is_empty() {
            b"".as_ptr()
        } else {
            bytes.as_ptr()
        };
        let len = i32::try_from(bytes.len()).map_err(|_| "text too large".to_owned())?;
        let rc = unsafe { (self.api.bind_text)(self.stmt, idx, ptr, len, SQLITE_TRANSIENT) };
        if rc != SQLITE_OK {
            return Err(db_err(self.api, self.db, "bind_text"));
        }
        Ok(())
    }

    fn bind_i64(&self, idx: i32, val: i64) -> Result<(), String> {
        let rc = unsafe { (self.api.bind_int64)(self.stmt, idx, val) };
        if rc != SQLITE_OK {
            return Err(db_err(self.api, self.db, "bind_int64"));
        }
        Ok(())
    }

    fn bind_blob(&self, idx: i32, bytes: &[u8]) -> Result<(), String> {
        let dummy = [0u8; 1];
        let ptr = if bytes.is_empty() {
            dummy.as_ptr()
        } else {
            bytes.as_ptr()
        };
        let len = i32::try_from(bytes.len()).map_err(|_| "blob too large".to_owned())?;
        let rc = unsafe { (self.api.bind_blob)(self.stmt, idx, ptr, len, SQLITE_TRANSIENT) };
        if rc != SQLITE_OK {
            return Err(db_err(self.api, self.db, "bind_blob"));
        }
        Ok(())
    }

    fn step_row(&self) -> Result<bool, String> {
        let rc = unsafe { (self.api.step)(self.stmt) };
        match rc {
            SQLITE_ROW => Ok(true),
            SQLITE_DONE => Ok(false),
            _ => Err(db_err(self.api, self.db, "step")),
        }
    }

    fn exec_reset(&self) -> Result<(), String> {
        let rc = unsafe { (self.api.step)(self.stmt) };
        let reset_rc = unsafe { (self.api.reset)(self.stmt) };
        if rc != SQLITE_DONE && rc != SQLITE_ROW {
            return Err(db_err(self.api, self.db, "step"));
        }
        if reset_rc != SQLITE_OK {
            return Err(db_err(self.api, self.db, "reset"));
        }
        Ok(())
    }

    fn col_str(&self, col: i32) -> String {
        unsafe {
            let p = (self.api.col_text)(self.stmt, col);
            if p.is_null() {
                return String::new();
            }
            let len = (self.api.col_bytes)(self.stmt, col).max(0) as usize;
            let slice = std::slice::from_raw_parts(p, len);
            String::from_utf8_lossy(slice).into_owned()
        }
    }

    fn col_i64(&self, col: i32) -> i64 {
        unsafe { (self.api.col_int64)(self.stmt, col) }
    }

    fn col_f64(&self, col: i32) -> f64 {
        unsafe { (self.api.col_double)(self.stmt, col) }
    }

    fn col_vec128(&self, col: i32) -> Option<[i8; VEC_DIM]> {
        unsafe {
            let p = (self.api.col_blob)(self.stmt, col);
            let len = (self.api.col_bytes)(self.stmt, col);
            if p.is_null() || len != VEC_DIM as i32 {
                return None;
            }
            let slice = std::slice::from_raw_parts(p, VEC_DIM);
            let mut out = [0i8; VEC_DIM];
            for (i, &b) in slice.iter().enumerate() {
                out[i] = b as i8;
            }
            Some(out)
        }
    }
}

fn db_err(api: &SqliteApi, db: *mut c_void, ctx: &str) -> String {
    if db.is_null() {
        return format!("{ctx}: null db");
    }
    unsafe {
        let p = (api.errmsg)(db);
        if p.is_null() {
            return format!("{ctx}: sqlite error");
        }
        let cstr = std::ffi::CStr::from_ptr(p as *const i8);
        format!("{ctx}: {}", cstr.to_string_lossy())
    }
}

impl SqliteDb {
    fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let api = SqliteApi::load()?;
        let path_str = path.to_string_lossy();
        let c_path = CString::new(path_str.as_bytes()).map_err(|_| "invalid db path".to_owned())?;
        let mut db = ptr::null_mut();
        let rc = unsafe {
            (api.open_v2)(
                c_path.as_ptr() as *const u8,
                &mut db,
                SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE,
                ptr::null(),
            )
        };
        if rc != SQLITE_OK || db.is_null() {
            let msg = if db.is_null() {
                format!("sqlite3_open_v2 failed rc={rc}")
            } else {
                let m = db_err(&api, db, "open_v2");
                unsafe {
                    let _ = (api.close_v2)(db);
                }
                m
            };
            unsafe {
                let _ = FreeLibrary(api.module);
            }
            return Err(msg);
        }
        let me = Self { api, db };
        me.init_schema()?;
        Ok(me)
    }

    fn exec(&self, sql: &str) -> Result<(), String> {
        let c_sql = CString::new(sql).map_err(|_| "sql contains interior NUL".to_owned())?;
        let mut err_ptr: *mut u8 = ptr::null_mut();
        let rc = unsafe {
            (self.api.exec)(
                self.db,
                c_sql.as_ptr() as *const u8,
                None,
                ptr::null_mut(),
                &mut err_ptr,
            )
        };
        if rc != SQLITE_OK {
            let msg = if !err_ptr.is_null() {
                let s = unsafe {
                    std::ffi::CStr::from_ptr(err_ptr as *const i8)
                        .to_string_lossy()
                        .into_owned()
                };
                unsafe { (self.api.free)(err_ptr as *mut c_void) };
                s
            } else {
                db_err(&self.api, self.db, "exec")
            };
            return Err(msg);
        }
        Ok(())
    }

    fn prepare<'a>(&'a self, sql: &str) -> Result<Stmt<'a>, String> {
        let bytes = sql.as_bytes();
        let mut stmt = ptr::null_mut();
        let rc = unsafe {
            (self.api.prepare_v2)(
                self.db,
                bytes.as_ptr(),
                i32::try_from(bytes.len()).map_err(|_| "sql too long".to_owned())?,
                &mut stmt,
                ptr::null_mut(),
            )
        };
        if rc != SQLITE_OK || stmt.is_null() {
            return Err(db_err(&self.api, self.db, "prepare_v2"));
        }
        Ok(Stmt {
            api: &self.api,
            stmt,
            db: self.db,
        })
    }

    fn init_schema(&self) -> Result<(), String> {
        self.exec(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA busy_timeout=1500;
             PRAGMA temp_store=MEMORY;
             CREATE TABLE IF NOT EXISTS notes (
               rel_path TEXT PRIMARY KEY,
               abs_path TEXT NOT NULL,
               title TEXT NOT NULL,
               excerpt TEXT NOT NULL,
               tags_csv TEXT NOT NULL,
               links_csv TEXT NOT NULL,
               pinned INTEGER NOT NULL DEFAULT 0,
               color TEXT NOT NULL DEFAULT 'none',
               board TEXT NOT NULL DEFAULT '',
               due TEXT NOT NULL DEFAULT '',
               trashed INTEGER NOT NULL DEFAULT 0,
               created TEXT NOT NULL DEFAULT '',
               mtime_ms INTEGER NOT NULL,
               size_bytes INTEGER NOT NULL,
               vec BLOB NOT NULL
             );
             CREATE TABLE IF NOT EXISTS note_tags (
               rel_path TEXT NOT NULL,
               tag TEXT NOT NULL,
               PRIMARY KEY (rel_path, tag)
             );
             CREATE INDEX IF NOT EXISTS idx_note_tags_tag ON note_tags(tag);
             CREATE TABLE IF NOT EXISTS note_links (
               src_path TEXT NOT NULL,
               target_norm TEXT NOT NULL,
               PRIMARY KEY (src_path, target_norm)
             );
             CREATE TABLE IF NOT EXISTS note_tasks (
               rel_path TEXT NOT NULL,
               line_num INTEGER NOT NULL,
               done INTEGER NOT NULL,
               text TEXT NOT NULL,
               due TEXT NOT NULL DEFAULT '',
               PRIMARY KEY (rel_path, line_num)
             );
             CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
               rel_path UNINDEXED,
               title,
               tags,
               body,
               tokenize='porter unicode61'
             );",
        )
    }
}

#[derive(Clone, Debug)]
pub struct VaultNoteSummary {
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub title: String,
    pub excerpt: String,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub pinned: bool,
    pub color: CardColor,
    pub board: String,
    pub due: String,
    pub trashed: bool,
    pub encrypted: bool,
    pub created: String,
    pub mtime_ms: i64,
    pub open_tasks: usize,
    pub done_tasks: usize,
}

#[derive(Clone, Debug)]
pub struct VaultSearchHit {
    pub note: VaultNoteSummary,
    pub score: f32,
}

#[derive(Clone, Debug)]
pub struct VaultTaskEntry {
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub note_title: String,
    pub line_num: usize,
    pub done: bool,
    pub text: String,
    pub due: String,
}

#[derive(Clone, Debug)]
pub struct BoardColumn {
    pub name: String,
    pub notes: Vec<VaultNoteSummary>,
}

#[derive(Clone, Debug)]
pub struct GraphNode {
    pub rel_path: String,
    pub title: String,
    pub pinned: bool,
    pub color: CardColor,
    pub degree: usize,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug)]
pub struct GraphEdge {
    pub from_idx: usize,
    pub to_idx: usize,
}

#[derive(Clone, Debug, Default)]
pub struct VaultGraph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

#[derive(Clone, Debug)]
pub struct CalendarDayInfo {
    pub note_count: usize,
    pub open_task_count: usize,
    pub top_title: String,
}

#[derive(Clone, Debug, Default)]
pub struct SyncStats {
    pub scanned: usize,
    pub updated: usize,
    pub removed: usize,
}

pub struct VaultStore {
    db: Option<SqliteDb>,
    pub vault_root: PathBuf,
    vecs: HashMap<String, [i8; VEC_DIM]>,
    fallback_notes: Vec<VaultNoteSummary>,
    fallback_tasks: Vec<VaultTaskEntry>,
}

impl VaultStore {
    pub fn open_configured() -> (AppPaths, AppSettings, Self) {
        let paths = AppPaths::resolve();
        let settings = AppSettings::load(&paths.settings_file);
        let vault_root = paths.resolve_vault_dir(&settings);
        let store = Self::open(&paths.vault_db_file, vault_root);
        (paths, settings, store)
    }

    pub fn open(db_path: &Path, vault_root: PathBuf) -> Self {
        let db = SqliteDb::open(db_path).ok();
        let mut store = Self {
            db,
            vault_root,
            vecs: HashMap::new(),
            fallback_notes: Vec::new(),
            fallback_tasks: Vec::new(),
        };
        store.reload_vectors();
        store
    }

    pub fn is_sqlite_backed(&self) -> bool {
        self.db.is_some()
    }

    fn reload_vectors(&mut self) {
        self.vecs.clear();
        let Some(ref db) = self.db else { return };
        if let Ok(stmt) = db.prepare("SELECT rel_path, vec FROM notes WHERE trashed = 0") {
            while let Ok(true) = stmt.step_row() {
                let rel = stmt.col_str(0);
                if let Some(v) = stmt.col_vec128(1) {
                    self.vecs.insert(rel, v);
                }
            }
        }
    }

    /// Incrementally scans `self.vault_root` for `.md` / `.txt` notes and syncs changes into SQLite.
    pub fn sync_vault(&mut self, create_if_missing: bool) -> Result<SyncStats, String> {
        if create_if_missing {
            fs::create_dir_all(&self.vault_root)
                .map_err(|e| format!("create vault dir failed: {e}"))?;
        } else if !self.vault_root.exists() {
            return Ok(SyncStats::default());
        }

        let mut files = Vec::new();
        collect_note_files(&self.vault_root, &self.vault_root, &mut files);

        let mut stats = SyncStats {
            scanned: files.len(),
            updated: 0,
            removed: 0,
        };

        if self.db.is_none() {
            self.fallback_notes.clear();
            self.fallback_tasks.clear();
            self.vecs.clear();
            for (rel_path, abs_path, trashed, mtime_ms, _size) in files {
                if let Ok(raw) = fs::read_to_string(&abs_path) {
                    let parsed = parse_note_metadata(&raw, &file_stem_title(&abs_path));
                    let is_trashed = trashed || parsed.trashed;
                    let tags_csv = parsed.tags.join(",");
                    let vec = embed_text_128(&parsed.title, &tags_csv, &parsed.body);
                    if !is_trashed {
                        self.vecs.insert(rel_path.clone(), vec);
                    }
                    let mut open_tasks = 0usize;
                    let mut done_tasks = 0usize;
                    for t in &parsed.tasks {
                        if t.done {
                            done_tasks += 1;
                        } else {
                            open_tasks += 1;
                        }
                        if !is_trashed {
                            self.fallback_tasks.push(VaultTaskEntry {
                                rel_path: rel_path.clone(),
                                abs_path: abs_path.clone(),
                                note_title: parsed.title.clone(),
                                line_num: t.line_num,
                                done: t.done,
                                text: t.text.clone(),
                                due: parsed.due.clone().unwrap_or_default(),
                            });
                        }
                    }
                    self.fallback_notes.push(VaultNoteSummary {
                        rel_path,
                        abs_path,
                        title: parsed.title,
                        excerpt: parsed.excerpt,
                        tags: parsed.tags,
                        links: parsed.links,
                        pinned: parsed.pinned,
                        color: parsed.color,
                        board: parsed.board.unwrap_or_default(),
                        due: parsed.due.unwrap_or_default(),
                        trashed: is_trashed,
                        encrypted: parsed.encrypted,
                        created: parsed.created.unwrap_or_default(),
                        mtime_ms,
                        open_tasks,
                        done_tasks,
                    });
                    stats.updated += 1;
                }
            }
            return Ok(stats);
        }

        let db = self.db.as_ref().expect("checked");
        let mut existing: HashMap<String, (i64, i64, String)> = HashMap::new();
        {
            let stmt = db.prepare("SELECT rel_path, mtime_ms, size_bytes, abs_path FROM notes")?;
            while stmt.step_row()? {
                existing.insert(
                    stmt.col_str(0),
                    (stmt.col_i64(1), stmt.col_i64(2), stmt.col_str(3)),
                );
            }
        }

        let mut seen: HashSet<String> = HashSet::with_capacity(files.len());
        let mut to_upsert = Vec::new();
        let root_prefix = norm_path_key(&self.vault_root);

        for (rel_path, abs_path, trashed, mtime_ms, size_bytes) in files {
            seen.insert(rel_path.clone());
            let abs_str = abs_path.to_string_lossy().into_owned();
            if let Some((old_m, old_s, old_abs)) = existing.get(&rel_path) {
                if *old_m == mtime_ms && *old_s == size_bytes && *old_abs == abs_str {
                    continue;
                }
            }
            to_upsert.push((rel_path, abs_path, trashed, mtime_ms, size_bytes));
        }

        let mut to_delete = Vec::new();
        for (rel_path, (_m, _s, old_abs)) in existing {
            // Prune missing files OR stale rows from another vault_root
            let same_root = old_abs
                .to_lowercase()
                .starts_with(&root_prefix);
            if !same_root || !seen.contains(&rel_path) {
                to_delete.push(rel_path);
            }
        }

        if to_upsert.is_empty() && to_delete.is_empty() && !self.vecs.is_empty() {
            return Ok(stats);
        }

        db.exec("BEGIN IMMEDIATE;")?;
        let tx_res = (|| -> Result<(), String> {
            let del_note = db.prepare("DELETE FROM notes WHERE rel_path = ?1")?;
            let del_tags = db.prepare("DELETE FROM note_tags WHERE rel_path = ?1")?;
            let del_links = db.prepare("DELETE FROM note_links WHERE src_path = ?1")?;
            let del_tasks = db.prepare("DELETE FROM note_tasks WHERE rel_path = ?1")?;
            let del_fts = db.prepare("DELETE FROM notes_fts WHERE rel_path = ?1")?;

            for rel in &to_delete {
                for s in [&del_note, &del_tags, &del_links, &del_tasks, &del_fts] {
                    s.bind_text(1, rel)?;
                    s.exec_reset()?;
                }
                stats.removed += 1;
            }

            let ins_note = db.prepare(
                "INSERT OR REPLACE INTO notes(
                   rel_path, abs_path, title, excerpt, tags_csv, links_csv,
                   pinned, color, board, due, trashed, created, mtime_ms, size_bytes, vec
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            )?;
            let ins_tag =
                db.prepare("INSERT OR IGNORE INTO note_tags(rel_path, tag) VALUES (?1, ?2)")?;
            let ins_link = db.prepare(
                "INSERT OR IGNORE INTO note_links(src_path, target_norm) VALUES (?1, ?2)",
            )?;
            let ins_task = db.prepare(
                "INSERT OR REPLACE INTO note_tasks(rel_path, line_num, done, text, due)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            let ins_fts = db.prepare(
                "INSERT INTO notes_fts(rel_path, title, tags, body) VALUES (?1, ?2, ?3, ?4)",
            )?;

            for (rel_path, abs_path, trashed, mtime_ms, size_bytes) in to_upsert {
                let raw = match fs::read_to_string(&abs_path) {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                let parsed = parse_note_metadata(&raw, &file_stem_title(&abs_path));
                let is_trashed = trashed || parsed.trashed;
                let tags_csv = parsed.tags.join(",");
                let links_csv = parsed.links.join(",");
                let vec = embed_text_128(&parsed.title, &tags_csv, &parsed.body);
                let vec_bytes: Vec<u8> = vec.iter().map(|&x| x as u8).collect();
                let abs_str = abs_path.to_string_lossy().into_owned();
                let due_str = parsed.due.clone().unwrap_or_default();

                ins_note.bind_text(1, &rel_path)?;
                ins_note.bind_text(2, &abs_str)?;
                ins_note.bind_text(3, &parsed.title)?;
                ins_note.bind_text(4, &parsed.excerpt)?;
                ins_note.bind_text(5, &tags_csv)?;
                ins_note.bind_text(6, &links_csv)?;
                ins_note.bind_i64(7, if parsed.pinned { 1 } else { 0 })?;
                ins_note.bind_text(8, parsed.color.as_str())?;
                ins_note.bind_text(9, parsed.board.as_deref().unwrap_or(""))?;
                ins_note.bind_text(10, &due_str)?;
                ins_note.bind_i64(11, if is_trashed { 1 } else { 0 })?;
                ins_note.bind_text(12, parsed.created.as_deref().unwrap_or(""))?;
                ins_note.bind_i64(13, mtime_ms)?;
                ins_note.bind_i64(14, size_bytes)?;
                ins_note.bind_blob(15, &vec_bytes)?;
                ins_note.exec_reset()?;

                for s in [&del_tags, &del_links, &del_tasks, &del_fts] {
                    s.bind_text(1, &rel_path)?;
                    s.exec_reset()?;
                }

                for tag in &parsed.tags {
                    ins_tag.bind_text(1, &rel_path)?;
                    ins_tag.bind_text(2, tag)?;
                    ins_tag.exec_reset()?;
                }
                for link in &parsed.links {
                    let norm = link.trim().to_lowercase();
                    if !norm.is_empty() {
                        ins_link.bind_text(1, &rel_path)?;
                        ins_link.bind_text(2, &norm)?;
                        ins_link.exec_reset()?;
                    }
                }
                for task in &parsed.tasks {
                    ins_task.bind_text(1, &rel_path)?;
                    ins_task.bind_i64(2, task.line_num as i64)?;
                    ins_task.bind_i64(3, if task.done { 1 } else { 0 })?;
                    ins_task.bind_text(4, &task.text)?;
                    ins_task.bind_text(5, &due_str)?;
                    ins_task.exec_reset()?;
                }

                if !parsed.encrypted {
                    ins_fts.bind_text(1, &rel_path)?;
                    ins_fts.bind_text(2, &parsed.title)?;
                    ins_fts.bind_text(3, &tags_csv)?;
                    ins_fts.bind_text(4, &parsed.body)?;
                    ins_fts.exec_reset()?;
                }

                stats.updated += 1;
            }
            Ok(())
        })();

        if let Err(e) = tx_res {
            let _ = db.exec("ROLLBACK;");
            return Err(e);
        }
        db.exec("COMMIT;")?;
        self.reload_vectors();
        Ok(stats)
    }

    pub fn reindex_file(&mut self, path: &Path) -> Result<(), String> {
        let Some(ref db) = self.db else {
            return self.sync_vault(false).map(|_| ());
        };
        let Ok(rel) = path.strip_prefix(&self.vault_root) else {
            return self.sync_vault(false).map(|_| ());
        };
        let rel_path = normalize_rel(rel);
        let trashed = is_trashed_rel(&rel_path);
        let Ok(meta) = fs::metadata(path) else {
            return self.sync_vault(false).map(|_| ());
        };
        let (size_bytes, mtime_ms) = file_meta_nums(&meta);
        let raw = fs::read_to_string(path).map_err(|e| format!("read failed: {e}"))?;
        let parsed = parse_note_metadata(&raw, &file_stem_title(path));
        let is_trashed = trashed || parsed.trashed;
        let tags_csv = parsed.tags.join(",");
        let links_csv = parsed.links.join(",");
        let vec = if parsed.encrypted {
            [0i8; VEC_DIM]
        } else {
            embed_text_128(&parsed.title, &tags_csv, &parsed.body)
        };
        let vec_bytes: Vec<u8> = vec.iter().map(|&x| x as u8).collect();
        let abs_str = path.to_string_lossy().into_owned();
        let due_str = parsed.due.clone().unwrap_or_default();

        db.exec("BEGIN IMMEDIATE;")?;
        let res = (|| -> Result<(), String> {
            let ins_note = db.prepare(
                "INSERT OR REPLACE INTO notes(
                   rel_path, abs_path, title, excerpt, tags_csv, links_csv,
                   pinned, color, board, due, trashed, created, mtime_ms, size_bytes, vec
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            )?;
            ins_note.bind_text(1, &rel_path)?;
            ins_note.bind_text(2, &abs_str)?;
            ins_note.bind_text(3, &parsed.title)?;
            ins_note.bind_text(4, &parsed.excerpt)?;
            ins_note.bind_text(5, &tags_csv)?;
            ins_note.bind_text(6, &links_csv)?;
            ins_note.bind_i64(7, if parsed.pinned { 1 } else { 0 })?;
            ins_note.bind_text(8, parsed.color.as_str())?;
            ins_note.bind_text(9, parsed.board.as_deref().unwrap_or(""))?;
            ins_note.bind_text(10, &due_str)?;
            ins_note.bind_i64(11, if is_trashed { 1 } else { 0 })?;
            ins_note.bind_text(12, parsed.created.as_deref().unwrap_or(""))?;
            ins_note.bind_i64(13, mtime_ms)?;
            ins_note.bind_i64(14, size_bytes)?;
            ins_note.bind_blob(15, &vec_bytes)?;
            ins_note.exec_reset()?;

            for sql in [
                "DELETE FROM note_tags WHERE rel_path = ?1",
                "DELETE FROM note_links WHERE src_path = ?1",
                "DELETE FROM note_tasks WHERE rel_path = ?1",
                "DELETE FROM notes_fts WHERE rel_path = ?1",
            ] {
                let s = db.prepare(sql)?;
                s.bind_text(1, &rel_path)?;
                s.exec_reset()?;
            }

            let ins_tag =
                db.prepare("INSERT OR IGNORE INTO note_tags(rel_path, tag) VALUES (?1, ?2)")?;
            for tag in &parsed.tags {
                ins_tag.bind_text(1, &rel_path)?;
                ins_tag.bind_text(2, tag)?;
                ins_tag.exec_reset()?;
            }
            let ins_link = db.prepare(
                "INSERT OR IGNORE INTO note_links(src_path, target_norm) VALUES (?1, ?2)",
            )?;
            for link in &parsed.links {
                let norm = link.trim().to_lowercase();
                if !norm.is_empty() {
                    ins_link.bind_text(1, &rel_path)?;
                    ins_link.bind_text(2, &norm)?;
                    ins_link.exec_reset()?;
                }
            }
            let ins_task = db.prepare(
                "INSERT OR REPLACE INTO note_tasks(rel_path, line_num, done, text, due)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for task in &parsed.tasks {
                ins_task.bind_text(1, &rel_path)?;
                ins_task.bind_i64(2, task.line_num as i64)?;
                ins_task.bind_i64(3, if task.done { 1 } else { 0 })?;
                ins_task.bind_text(4, &task.text)?;
                ins_task.bind_text(5, &due_str)?;
                ins_task.exec_reset()?;
            }
            let ins_fts = db.prepare(
                "INSERT INTO notes_fts(rel_path, title, tags, body) VALUES (?1, ?2, ?3, ?4)",
            )?;
            ins_fts.bind_text(1, &rel_path)?;
            ins_fts.bind_text(2, &parsed.title)?;
            ins_fts.bind_text(3, &tags_csv)?;
            ins_fts.bind_text(4, &parsed.body)?;
            ins_fts.exec_reset()?;
            Ok(())
        })();
        if let Err(e) = res {
            let _ = db.exec("ROLLBACK;");
            return Err(e);
        }
        db.exec("COMMIT;")?;
        if is_trashed {
            self.vecs.remove(&rel_path);
        } else {
            self.vecs.insert(rel_path, vec);
        }
        Ok(())
    }

    pub fn list_notes(
        &self,
        include_trashed_only: bool,
        tag_filter: Option<&str>,
        limit: usize,
    ) -> Vec<VaultNoteSummary> {
        let Some(ref db) = self.db else {
            return self
                .fallback_notes
                .iter()
                .filter(|n| n.trashed == include_trashed_only)
                .filter(|n| {
                    tag_filter
                        .map(|tf| n.tags.iter().any(|t| t.eq_ignore_ascii_case(tf)))
                        .unwrap_or(true)
                })
                .take(limit)
                .cloned()
                .collect();
        };

        let mut out = Vec::new();
        let trashed_flag = if include_trashed_only { 1i64 } else { 0i64 };
        let sql = if tag_filter.is_some() {
            "SELECT n.rel_path, n.abs_path, n.title, n.excerpt, n.tags_csv, n.links_csv,
                    n.pinned, n.color, n.board, n.due, n.trashed, n.created, n.mtime_ms,
                    COALESCE((SELECT SUM(CASE WHEN t.done=0 THEN 1 ELSE 0 END) FROM note_tasks t WHERE t.rel_path=n.rel_path), 0),
                    COALESCE((SELECT SUM(CASE WHEN t.done=1 THEN 1 ELSE 0 END) FROM note_tasks t WHERE t.rel_path=n.rel_path), 0)
             FROM notes n
             JOIN note_tags nt ON nt.rel_path = n.rel_path
             WHERE n.trashed = ?1 AND nt.tag = ?2
             ORDER BY n.pinned DESC, n.mtime_ms DESC
             LIMIT ?3"
        } else {
            "SELECT n.rel_path, n.abs_path, n.title, n.excerpt, n.tags_csv, n.links_csv,
                    n.pinned, n.color, n.board, n.due, n.trashed, n.created, n.mtime_ms,
                    COALESCE((SELECT SUM(CASE WHEN t.done=0 THEN 1 ELSE 0 END) FROM note_tasks t WHERE t.rel_path=n.rel_path), 0),
                    COALESCE((SELECT SUM(CASE WHEN t.done=1 THEN 1 ELSE 0 END) FROM note_tasks t WHERE t.rel_path=n.rel_path), 0)
             FROM notes n
             WHERE n.trashed = ?1
             ORDER BY n.pinned DESC, n.mtime_ms DESC
             LIMIT ?2"
        };
        let Ok(stmt) = db.prepare(sql) else {
            return out;
        };
        let _ = stmt.bind_i64(1, trashed_flag);
        if let Some(tag) = tag_filter {
            let _ = stmt.bind_text(2, &tag.to_lowercase());
            let _ = stmt.bind_i64(3, limit as i64);
        } else {
            let _ = stmt.bind_i64(2, limit as i64);
        }
        while let Ok(true) = stmt.step_row() {
            out.push(read_summary_row(&stmt));
        }
        out
    }

    pub fn search_hybrid(
        &self,
        query: &str,
        tag_filter: Option<&str>,
        include_trashed: bool,
        limit: usize,
    ) -> Vec<VaultSearchHit> {
        let q = query.trim();
        if q.is_empty() {
            return self
                .list_notes(false, tag_filter, limit)
                .into_iter()
                .map(|note| VaultSearchHit { note, score: 1.0 })
                .collect();
        }

        let all_notes = self.list_notes(false, tag_filter, 2000);
        let mut by_rel: HashMap<String, VaultNoteSummary> =
            all_notes.into_iter().map(|n| (n.rel_path.clone(), n)).collect();
        if include_trashed {
            for n in self.list_notes(true, tag_filter, 500) {
                by_rel.insert(n.rel_path.clone(), n);
            }
        }
        if by_rel.is_empty() {
            return Vec::new();
        }

        let mut bm25_ranked: Vec<String> = Vec::new();
        if let Some(ref db) = self.db {
            if let Some(fts_q) = sanitize_fts5_query(q) {
                if let Ok(stmt) = db.prepare(
                    "SELECT rel_path, bm25(notes_fts, 10.0, 4.0, 1.0) AS r
                     FROM notes_fts
                     WHERE notes_fts MATCH ?1
                     ORDER BY r ASC
                     LIMIT 64",
                ) {
                    let _ = stmt.bind_text(1, &fts_q);
                    while let Ok(true) = stmt.step_row() {
                        let rel = stmt.col_str(0);
                        let _ = stmt.col_f64(1);
                        if by_rel.contains_key(&rel) {
                            bm25_ranked.push(rel);
                        }
                    }
                }
            }
        } else {
            let ql = q.to_lowercase();
            let mut scored: Vec<(String, i32)> = by_rel
                .values()
                .filter_map(|n| {
                    let tl = n.title.to_lowercase();
                    let el = n.excerpt.to_lowercase();
                    if tl.contains(&ql) {
                        Some((n.rel_path.clone(), 10))
                    } else if el.contains(&ql) {
                        Some((n.rel_path.clone(), 4))
                    } else {
                        None
                    }
                })
                .collect();
            scored.sort_by(|a, b| b.1.cmp(&a.1));
            bm25_ranked = scored.into_iter().map(|x| x.0).collect();
        }

        let q_vec = embed_text_128(q, q, q);
        let mut vec_scored: Vec<(String, f32)> = self
            .vecs
            .iter()
            .filter(|(rel, _)| by_rel.contains_key(*rel))
            .map(|(rel, v)| (rel.clone(), cosine_i8(&q_vec, v)))
            .filter(|(_, s)| *s >= 0.14)
            .collect();
        vec_scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        vec_scored.truncate(64);
        let vec_ranked: Vec<String> = vec_scored.into_iter().map(|x| x.0).collect();

        let fused = reciprocal_rank_fusion(&bm25_ranked, &vec_ranked, 60.0);
        let mut hits: Vec<VaultSearchHit> = fused
            .into_iter()
            .filter_map(|(rel, score)| by_rel.remove(&rel).map(|note| VaultSearchHit { note, score }))
            .collect();

        // Also boost exact title substring matches when query is very short (1-2 chars)
        if hits.is_empty() {
            let ql = q.to_lowercase();
            for (_, n) in by_rel {
                if n.title.to_lowercase().contains(&ql)
                    || n.tags.iter().any(|t| t.to_lowercase().contains(&ql))
                    || n.excerpt.to_lowercase().contains(&ql)
                {
                    hits.push(VaultSearchHit {
                        note: n,
                        score: 0.01,
                    });
                }
            }
            hits.sort_by(|a, b| b.note.mtime_ms.cmp(&a.note.mtime_ms));
        }
        hits.truncate(limit);
        hits
    }

    /// Subtle semantic + tag "Sprouting" suggestions for the active editor note.
    pub fn related_notes(
        &self,
        active_path: Option<&Path>,
        title: &str,
        tags_csv: &str,
        body: &str,
        limit: usize,
    ) -> Vec<VaultSearchHit> {
        if body.trim().len() < 12 && title.trim().is_empty() {
            return Vec::new();
        }
        let active_rel = active_path
            .and_then(|p| p.strip_prefix(&self.vault_root).ok())
            .map(normalize_rel);
        let q_vec = embed_text_128(title, tags_csv, body);
        let mut scored: Vec<(String, f32)> = self
            .vecs
            .iter()
            .filter(|(rel, _)| active_rel.as_deref() != Some(rel.as_str()))
            .filter_map(|(rel, v)| {
                let s = cosine_i8(&q_vec, v);
                if s >= 0.22 {
                    Some((rel.clone(), s))
                } else {
                    None
                }
            })
            .collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        scored.truncate(limit);
        if scored.is_empty() {
            return Vec::new();
        }
        let map: HashMap<String, VaultNoteSummary> = self
            .list_notes(false, None, 2000)
            .into_iter()
            .map(|n| (n.rel_path.clone(), n))
            .collect();
        scored
            .into_iter()
            .filter_map(|(rel, score)| map.get(&rel).cloned().map(|note| VaultSearchHit { note, score }))
            .collect()
    }

    pub fn list_tasks(&self, include_done: bool, limit: usize) -> Vec<VaultTaskEntry> {
        let Some(ref db) = self.db else {
            return self
                .fallback_tasks
                .iter()
                .filter(|t| include_done || !t.done)
                .take(limit)
                .cloned()
                .collect();
        };
        let mut out = Vec::new();
        let sql = if include_done {
            "SELECT t.rel_path, n.abs_path, n.title, t.line_num, t.done, t.text, t.due
             FROM note_tasks t
             JOIN notes n ON n.rel_path = t.rel_path
             WHERE n.trashed = 0
             ORDER BY t.done ASC, (t.due = '') ASC, t.due ASC, n.pinned DESC, n.mtime_ms DESC, t.line_num ASC
             LIMIT ?1"
        } else {
            "SELECT t.rel_path, n.abs_path, n.title, t.line_num, t.done, t.text, t.due
             FROM note_tasks t
             JOIN notes n ON n.rel_path = t.rel_path
             WHERE n.trashed = 0 AND t.done = 0
             ORDER BY (t.due = '') ASC, t.due ASC, n.pinned DESC, n.mtime_ms DESC, t.line_num ASC
             LIMIT ?1"
        };
        let Ok(stmt) = db.prepare(sql) else {
            return out;
        };
        let _ = stmt.bind_i64(1, limit as i64);
        while let Ok(true) = stmt.step_row() {
            out.push(VaultTaskEntry {
                rel_path: stmt.col_str(0),
                abs_path: PathBuf::from(stmt.col_str(1)),
                note_title: stmt.col_str(2),
                line_num: stmt.col_i64(3).max(0) as usize,
                done: stmt.col_i64(4) != 0,
                text: stmt.col_str(5),
                due: stmt.col_str(6),
            });
        }
        out
    }

    pub fn list_boards(&self) -> Vec<BoardColumn> {
        let notes = self.list_notes(false, None, 1000);
        let mut cols: BTreeMap<String, Vec<VaultNoteSummary>> = BTreeMap::new();
        cols.insert("Inbox".to_owned(), Vec::new());
        cols.insert("Active".to_owned(), Vec::new());
        cols.insert("Done".to_owned(), Vec::new());

        for n in notes {
            let b = n.board.trim();
            let col_name = if !b.is_empty() {
                b.to_owned()
            } else if n.tags.iter().any(|t| t == "inbox" || t == "capture") {
                "Inbox".to_owned()
            } else if n.open_tasks > 0 {
                "Active".to_owned()
            } else if n.done_tasks > 0 && n.open_tasks == 0 {
                "Done".to_owned()
            } else {
                "Inbox".to_owned()
            };
            cols.entry(col_name).or_default().push(n);
        }

        let mut ordered = Vec::new();
        for standard in ["Inbox", "Active", "Done"] {
            if let Some(items) = cols.remove(standard) {
                ordered.push(BoardColumn {
                    name: standard.to_owned(),
                    notes: items,
                });
            }
        }
        for (name, items) in cols {
            ordered.push(BoardColumn { name, notes: items });
        }
        ordered
    }

    pub fn list_calendar_month(
        &self,
        year: i32,
        month: u32,
    ) -> (Vec<CalendarDayInfo>, Vec<VaultNoteSummary>) {
        let dim = days_in_month(year, month);
        let mut days: Vec<CalendarDayInfo> = (1..=dim)
            .map(|_| CalendarDayInfo {
                note_count: 0,
                open_task_count: 0,
                top_title: String::new(),
            })
            .collect();

        let prefix = format!("{year:04}-{month:02}-");
        let tz_offset = local_tz_offset_secs();
        let notes = self.list_notes(false, None, 1000);
        let mut month_notes = Vec::new();

        for n in notes {
            let mut matched_day: Option<u32> = None;
            if let Some(d) = parse_day_if_prefix(&n.due, &prefix, dim) {
                matched_day = Some(d);
            } else if let Some(d) = parse_day_if_prefix(&n.created, &prefix, dim) {
                matched_day = Some(d);
            } else {
                let (my, mm, md) = local_date_from_unix_ms(n.mtime_ms, tz_offset);
                if my == year && mm == month && md >= 1 && md <= dim {
                    matched_day = Some(md);
                }
            }
            if let Some(d) = matched_day {
                let slot = &mut days[(d - 1) as usize];
                slot.note_count += 1;
                slot.open_task_count += n.open_tasks;
                if slot.top_title.is_empty() {
                    slot.top_title = n.title.clone();
                }
                month_notes.push(n);
            }
        }

        (days, month_notes)
    }

    pub fn build_graph_data(&self, max_nodes: usize) -> VaultGraph {
        let notes = self.list_notes(false, None, max_nodes);
        let count = notes.len();
        if count == 0 {
            return VaultGraph::default();
        }

        let mut lookup: HashMap<String, usize> = HashMap::with_capacity(count * 2);
        for (i, n) in notes.iter().enumerate() {
            lookup.insert(n.title.trim().to_lowercase(), i);
            let stem = Path::new(&n.rel_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .trim()
                .to_lowercase();
            if !stem.is_empty() {
                lookup.insert(stem, i);
            }
            lookup.insert(n.rel_path.trim().to_lowercase(), i);
        }

        let mut edge_set: HashSet<(usize, usize)> = HashSet::new();
        for (i, n) in notes.iter().enumerate() {
            for l in &n.links {
                let k = l.trim().to_lowercase();
                if let Some(&j) = lookup.get(&k) {
                    if i != j {
                        let pair = if i < j { (i, j) } else { (j, i) };
                        edge_set.insert(pair);
                    }
                }
            }
        }

        // If explicit [[WikiLinks]] are sparse, connect notes sharing non-trivial #tags
        if edge_set.len() < count / 2 {
            let mut by_tag: HashMap<&str, Vec<usize>> = HashMap::new();
            for (i, n) in notes.iter().enumerate() {
                for t in &n.tags {
                    if t != "daily" && t != "inbox" {
                        by_tag.entry(t.as_str()).or_default().push(i);
                    }
                }
            }
            for (_tag, idxs) in by_tag {
                if idxs.len() >= 2 && idxs.len() <= 8 {
                    for w in idxs.windows(2) {
                        let pair = if w[0] < w[1] { (w[0], w[1]) } else { (w[1], w[0]) };
                        edge_set.insert(pair);
                    }
                }
            }
        }

        let edges: Vec<GraphEdge> = edge_set
            .into_iter()
            .map(|(from_idx, to_idx)| GraphEdge { from_idx, to_idx })
            .collect();
        let mut degree = vec![0usize; count];
        for e in &edges {
            degree[e.from_idx] += 1;
            degree[e.to_idx] += 1;
        }

        // Deterministic golden-angle phyllotaxis seed + 45 Fruchterman-Reingold steps
        let mut pos: Vec<(f32, f32)> = (0..count)
            .map(|i| {
                let r = 0.08 + 0.34 * ((i + 1) as f32 / (count as f32 + 1.0)).sqrt();
                let theta = (i as f32) * 2.399_963_2;
                (0.5 + r * theta.cos(), 0.5 + r * theta.sin())
            })
            .collect();

        let k = (0.72 / (count as f32).sqrt()).max(0.08);
        let k2 = k * k;
        for step in 0..45 {
            let temp = 0.08 * (1.0 - step as f32 / 48.0).max(0.05);
            let mut disp = vec![(0.0f32, 0.0f32); count];
            for i in 0..count {
                for j in (i + 1)..count {
                    let dx = pos[i].0 - pos[j].0;
                    let dy = pos[i].1 - pos[j].1;
                    let d2 = dx * dx + dy * dy + 1e-4;
                    let d = d2.sqrt();
                    let rep = k2 / d;
                    let fx = (dx / d) * rep;
                    let fy = (dy / d) * rep;
                    disp[i].0 += fx;
                    disp[i].1 += fy;
                    disp[j].0 -= fx;
                    disp[j].1 -= fy;
                }
            }
            for e in &edges {
                let dx = pos[e.from_idx].0 - pos[e.to_idx].0;
                let dy = pos[e.from_idx].1 - pos[e.to_idx].1;
                let d = (dx * dx + dy * dy + 1e-4).sqrt();
                let attr = (d * d) / k;
                let fx = (dx / d) * attr;
                let fy = (dy / d) * attr;
                disp[e.from_idx].0 -= fx;
                disp[e.from_idx].1 -= fy;
                disp[e.to_idx].0 += fx;
                disp[e.to_idx].1 += fy;
            }
            for i in 0..count {
                // Gentle center gravity so disconnected islands stay well framed
                disp[i].0 += (0.5 - pos[i].0) * 0.14;
                disp[i].1 += (0.5 - pos[i].1) * 0.14;
                let len = (disp[i].0 * disp[i].0 + disp[i].1 * disp[i].1).sqrt().max(1e-5);
                let step_len = len.min(temp);
                pos[i].0 = (pos[i].0 + (disp[i].0 / len) * step_len).clamp(0.12, 0.86);
                pos[i].1 = (pos[i].1 + (disp[i].1 / len) * step_len).clamp(0.10, 0.88);
            }
        }

        let nodes = notes
            .into_iter()
            .enumerate()
            .map(|(i, n)| GraphNode {
                rel_path: n.rel_path,
                title: n.title,
                pinned: n.pinned,
                color: n.color,
                degree: degree[i],
                x: pos[i].0,
                y: pos[i].1,
            })
            .collect();

        VaultGraph { nodes, edges }
    }

    pub fn list_all_tags(&self) -> Vec<(String, usize)> {
        let Some(ref db) = self.db else {
            let mut counts: BTreeMap<String, usize> = BTreeMap::new();
            for n in &self.fallback_notes {
                if !n.trashed {
                    for t in &n.tags {
                        *counts.entry(t.clone()).or_insert(0) += 1;
                    }
                }
            }
            let mut v: Vec<(String, usize)> = counts.into_iter().collect();
            v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            return v;
        };
        let mut out = Vec::new();
        if let Ok(stmt) = db.prepare(
            "SELECT nt.tag, COUNT(*) AS cnt
             FROM note_tags nt
             JOIN notes n ON n.rel_path = nt.rel_path
             WHERE n.trashed = 0
             GROUP BY nt.tag
             ORDER BY cnt DESC, nt.tag ASC
             LIMIT 100",
        ) {
            while let Ok(true) = stmt.step_row() {
                out.push((stmt.col_str(0), stmt.col_i64(1).max(0) as usize));
            }
        }
        out
    }

    pub fn list_note_titles(&self) -> Vec<(String, String)> {
        self.list_notes(false, None, 300)
            .into_iter()
            .map(|n| (n.title, n.rel_path))
            .collect()
    }

    pub fn list_locked_notes(&self) -> Vec<VaultNoteSummary> {
        self.list_notes(false, None, 500)
            .into_iter()
            .filter(|n| n.encrypted)
            .collect()
    }

    pub fn resolve_wikilink(&self, target: &str) -> Option<PathBuf> {
        let norm = target.trim().trim_matches(|c| c == '[' || c == ']').to_lowercase();
        if norm.is_empty() {
            return None;
        }
        let notes = self.list_notes(false, None, 2000);
        for n in &notes {
            if n.title.trim().to_lowercase() == norm {
                return Some(n.abs_path.clone());
            }
        }
        for n in &notes {
            let stem = Path::new(&n.rel_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .trim()
                .to_lowercase();
            if stem == norm || n.rel_path.to_lowercase() == norm {
                return Some(n.abs_path.clone());
            }
        }
        None
    }

    pub fn create_note(
        &mut self,
        title: &str,
        body: &str,
        board: Option<&str>,
        color: CardColor,
        tags: &[String],
    ) -> Result<PathBuf, String> {
        fs::create_dir_all(&self.vault_root)
            .map_err(|e| format!("create vault dir failed: {e}"))?;
        let clean_title = if title.trim().is_empty() {
            let (y, m, d, hh, mm) = local_now_parts();
            format!("Note {y:04}-{m:02}-{d:02} {hh:02}{mm:02}")
        } else {
            title.trim().to_owned()
        };
        let stem = sanitize_filename(&clean_title);
        let mut candidate = self.vault_root.join(format!("{stem}.md"));
        let mut suffix = 2usize;
        while candidate.exists() {
            candidate = self.vault_root.join(format!("{stem}-{suffix}.md"));
            suffix += 1;
        }

        let (y, m, d, _, _) = local_now_parts();
        let today = format!("{y:04}-{m:02}-{d:02}");
        let mut fm_lines = Vec::new();
        fm_lines.push(format!("created: {today}"));
        if color != CardColor::None {
            fm_lines.push(format!("color: {}", color.as_str()));
        }
        if let Some(b) = board {
            if !b.trim().is_empty() {
                fm_lines.push(format!("board: {}", b.trim()));
            }
        }
        if !tags.is_empty() {
            fm_lines.push(format!("tags: [{}]", tags.join(", ")));
        }

        let mut content = String::new();
        content.push_str("---\n");
        for l in fm_lines {
            content.push_str(&l);
            content.push('\n');
        }
        content.push_str("---\n\n");
        content.push_str("# ");
        content.push_str(&clean_title);
        content.push_str("\n\n");
        if !body.trim().is_empty() {
            content.push_str(body.trim_end());
            content.push('\n');
        }

        let engine = TextEngine::from_text(&content);
        save_atomic(&candidate, &engine, false).map_err(|e| format!("save note failed: {e}"))?;
        let _ = self.reindex_file(&candidate);
        Ok(candidate)
    }

    pub fn quick_capture(&mut self, raw_text: &str) -> Result<PathBuf, String> {
        let trimmed = raw_text.trim();
        if trimmed.is_empty() {
            return Err("empty capture text".to_owned());
        }
        let daily_dir = self.vault_root.join("Daily");
        fs::create_dir_all(&daily_dir).map_err(|e| format!("create Daily dir failed: {e}"))?;
        let (y, m, d, hh, mm) = local_now_parts();
        let date_str = format!("{y:04}-{m:02}-{d:02}");
        let path = daily_dir.join(format!("{date_str}.md"));

        let mut existing = if path.exists() {
            fs::read_to_string(&path).unwrap_or_default()
        } else {
            format!(
                "---\ncreated: {date_str}\nboard: Inbox\ntags: [daily, inbox]\n---\n\n# Daily {date_str}\n\n"
            )
        };
        if !existing.ends_with('\n') {
            existing.push('\n');
        }

        let formatted_line = if let Some(rest) = trimmed
            .strip_prefix("todo:")
            .or_else(|| trimmed.strip_prefix("TODO:"))
        {
            format!("- [ ] {} ({hh:02}:{mm:02})\n", rest.trim())
        } else if trimmed.starts_with("- [ ]") || trimmed.starts_with("- [x]") {
            format!("{trimmed}\n")
        } else {
            format!("- **{hh:02}:{mm:02}** {trimmed}\n")
        };
        existing.push_str(&formatted_line);

        let engine = TextEngine::from_text(&existing);
        save_atomic(&path, &engine, false).map_err(|e| format!("save capture failed: {e}"))?;
        let _ = self.reindex_file(&path);
        Ok(path)
    }

    pub fn set_note_meta(
        &mut self,
        path: &Path,
        key: &str,
        value: Option<&str>,
    ) -> Result<(), String> {
        let raw = fs::read_to_string(path).map_err(|e| format!("read note failed: {e}"))?;
        let updated = set_frontmatter_field(&raw, key, value);
        let engine = TextEngine::from_text(&updated);
        save_atomic(path, &engine, false).map_err(|e| format!("save note failed: {e}"))?;
        self.reindex_file(path)
    }

    pub fn toggle_task(&mut self, path: &Path, line_num: usize) -> Result<bool, String> {
        let raw = fs::read_to_string(path).map_err(|e| format!("read note failed: {e}"))?;
        let mut engine = TextEngine::from_text(&raw);
        let Some(new_done) = toggle_task_line(&mut engine, line_num) else {
            return Err(format!("line {line_num} is not a markdown task"));
        };
        save_atomic(path, &engine, false).map_err(|e| format!("save task failed: {e}"))?;
        self.reindex_file(path)?;
        Ok(new_done)
    }

    pub fn trash_note(&mut self, path: &Path) -> Result<PathBuf, String> {
        let rel = path
            .strip_prefix(&self.vault_root)
            .map(normalize_rel)
            .unwrap_or_else(|_| {
                path.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("note.md")
                    .to_owned()
            });
        if is_trashed_rel(&rel) {
            return Ok(path.to_path_buf());
        }
        let trash_dir = self.vault_root.join(".trash");
        let dst = unique_dest_path(trash_dir.join(&rel), "");
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create .trash failed: {e}"))?;
        }
        fs::rename(path, &dst).map_err(|e| format!("move to .trash failed: {e}"))?;
        let _ = self.sync_vault(false);
        Ok(dst)
    }

    pub fn restore_note(&mut self, trashed_path: &Path) -> Result<PathBuf, String> {
        let trash_dir = self.vault_root.join(".trash");
        let rel = trashed_path
            .strip_prefix(&trash_dir)
            .map_err(|_| "note is not inside .trash".to_owned())?;
        let dst = unique_dest_path(self.vault_root.join(rel), "restored");
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("restore dir failed: {e}"))?;
        }
        fs::rename(trashed_path, &dst).map_err(|e| format!("restore rename failed: {e}"))?;
        let _ = self.sync_vault(false);
        Ok(dst)
    }
}

fn unique_dest_path(mut dst: PathBuf, label: &str) -> PathBuf {
    if !dst.exists() {
        return dst;
    }
    let stem = dst
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("note")
        .to_owned();
    let ext = dst
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("md")
        .to_owned();
    let mut n = 2usize;
    while dst.exists() {
        let name = if label.is_empty() {
            format!("{stem}-{n}.{ext}")
        } else {
            format!("{stem}-{label}-{n}.{ext}")
        };
        dst.set_file_name(name);
        n += 1;
    }
    dst
}

fn read_summary_row(stmt: &Stmt<'_>) -> VaultNoteSummary {
    let tags_csv = stmt.col_str(4);
    let links_csv = stmt.col_str(5);
    let excerpt = stmt.col_str(3);
    let encrypted = excerpt.starts_with("Encrypted note");
    VaultNoteSummary {
        rel_path: stmt.col_str(0),
        abs_path: PathBuf::from(stmt.col_str(1)),
        title: stmt.col_str(2),
        excerpt,
        tags: split_csv(&tags_csv),
        links: split_csv(&links_csv),
        pinned: stmt.col_i64(6) != 0,
        color: CardColor::from_str(&stmt.col_str(7)),
        board: stmt.col_str(8),
        due: stmt.col_str(9),
        trashed: stmt.col_i64(10) != 0,
        encrypted,
        created: stmt.col_str(11),
        mtime_ms: stmt.col_i64(12),
        open_tasks: stmt.col_i64(13).max(0) as usize,
        done_tasks: stmt.col_i64(14).max(0) as usize,
    }
}

fn split_csv(csv: &str) -> Vec<String> {
    csv.split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_owned())
        .collect()
}

fn collect_note_files(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(String, PathBuf, bool, i64, i64)>,
) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if let Ok(ft) = entry.file_type() {
            if ft.is_dir() {
                if matches!(
                    name_str.as_ref(),
                    ".git" | "node_modules" | "target" | ".obsidian" | ".slate"
                ) {
                    continue;
                }
                collect_note_files(root, &p, out);
            } else if ft.is_file() {
                if name_str.ends_with(".slate.tmp") || name_str.starts_with('.') {
                    continue;
                }
                let is_note = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("txt"))
                    .unwrap_or(false);
                if !is_note {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if meta.len() > MAX_INDEX_FILE_BYTES {
                    continue;
                }
                let Ok(rel) = p.strip_prefix(root) else {
                    continue;
                };
                let rel_path = normalize_rel(rel);
                let trashed = is_trashed_rel(&rel_path);
                let (size_bytes, mtime_ms) = file_meta_nums(&meta);
                out.push((rel_path, p, trashed, mtime_ms, size_bytes));
            }
        }
    }
}

fn normalize_rel(rel: &Path) -> String {
    rel.to_string_lossy().replace('\\', "/")
}

fn norm_path_key(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

fn is_trashed_rel(rel: &str) -> bool {
    rel == ".trash" || rel.starts_with(".trash/")
}

fn file_stem_title(p: &Path) -> String {
    p.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled")
        .to_owned()
}

fn file_meta_nums(meta: &fs::Metadata) -> (i64, i64) {
    let size = meta.len() as i64;
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    (size, mtime_ms)
}

fn sanitize_fts5_query(query: &str) -> Option<String> {
    let mut terms = Vec::new();
    let mut cur = String::new();
    for ch in query.chars() {
        if ch.is_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else if !cur.is_empty() {
            terms.push(format!("\"{}\"*", cur));
            cur.clear();
        }
    }
    if !cur.is_empty() {
        terms.push(format!("\"{}\"*", cur));
    }
    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" "))
    }
}

fn sanitize_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || ch.is_control() {
            out.push('-');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim().trim_matches('.');
    if trimmed.is_empty() {
        "Note".to_owned()
    } else {
        trimmed.chars().take(80).collect()
    }
}

pub fn local_now_parts() -> (i32, u32, u32, u32, u32) {
    let st = unsafe { GetLocalTime() };
    (
        st.wYear as i32,
        st.wMonth as u32,
        st.wDay as u32,
        st.wHour as u32,
        st.wMinute as u32,
    )
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let yr = y + if m <= 2 { 1 } else { 0 };
    (yr as i32, m as u32, d as u32)
}

fn local_tz_offset_secs() -> i64 {
    let st = unsafe { GetLocalTime() };
    let local_secs = days_from_civil(st.wYear as i64, st.wMonth as i64, st.wDay as i64) * 86400
        + (st.wHour as i64) * 3600
        + (st.wMinute as i64) * 60
        + (st.wSecond as i64);
    let utc_secs = (slate_core::history_tree::now_ms() / 1000) as i64;
    let raw_diff = local_secs - utc_secs;
    // Snap to nearest 15-minute increment (handles IST +05:30 cleanly without jitter).
    ((raw_diff + if raw_diff >= 0 { 450 } else { -450 }) / 900) * 900
}

fn local_date_from_unix_ms(mtime_ms: i64, tz_offset_secs: i64) -> (i32, u32, u32) {
    let secs = mtime_ms.div_euclid(1000) + tz_offset_secs;
    let days = secs.div_euclid(86400);
    civil_from_days(days)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

pub fn weekday_of_first(year: i32, month: u32) -> u32 {
    // 0 = Sun, 1 = Mon, ... 6 = Sat; Unix epoch 1970-01-01 was Thursday (4).
    let d = days_from_civil(year as i64, month as i64, 1);
    (d + 4).rem_euclid(7) as u32
}

fn parse_day_if_prefix(date_str: &str, prefix: &str, max_day: u32) -> Option<u32> {
    let rest = date_str.strip_prefix(prefix)?;
    let day_str: String = rest.chars().take(2).collect();
    let d = day_str.parse::<u32>().ok()?;
    if d >= 1 && d <= max_day {
        Some(d)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_vault_indexing_search_tasks_boards_and_trash() {
        let root = std::env::temp_dir().join(format!("slate-vault-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let vault_dir = root.join("notes");
        let db_path = root.join("vault-index.db");

        let mut store = VaultStore::open(&db_path, vault_dir.clone());
        assert!(store.is_sqlite_backed(), "winsqlite3.dll should load on Windows 11");

        let p1 = store
            .create_note(
                "Rust Engine Design",
                "Zero-copy rope piece table and [[DirectComposition]] GPU pipeline.\n- [ ] Benchmark AVX2 vector scan\n- [x] Ship phase 1 #rust #architecture",
                Some("Active"),
                CardColor::Sky,
                &["rust".into(), "engine".into()],
            )
            .expect("create note 1");
        let _p2 = store
            .create_note(
                "DirectComposition",
                "Flip-model swapchain compositing with Acrylic Mica and #gpu shaders.",
                Some("Done"),
                CardColor::Amber,
                &["gpu".into()],
            )
            .expect("create note 2");
        let p_cap = store
            .quick_capture("todo: Verify global hotkey Alt+Ctrl+Space")
            .expect("quick capture");
        assert!(p_cap.exists());

        let stats = store.sync_vault(true).expect("sync");
        assert!(stats.scanned >= 3);

        let hits = store.search_hybrid("Benchmark AVX2", None, false, 10);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].note.title, "Rust Engine Design");

        let tasks = store.list_tasks(false, 20);
        assert!(tasks.len() >= 2);
        let first_task = tasks
            .iter()
            .find(|t| t.text.contains("Benchmark AVX2"))
            .expect("task present");
        let toggled = store.toggle_task(&p1, first_task.line_num).expect("toggle task");
        assert!(toggled);
        let open_after = store.list_tasks(false, 20);
        assert!(open_after.iter().all(|t| !t.text.contains("Benchmark AVX2")));

        let boards = store.list_boards();
        assert!(boards.iter().any(|b| b.name == "Active"));
        assert!(boards.iter().any(|b| b.name == "Done"));

        let graph = store.build_graph_data(50);
        assert!(graph.nodes.len() >= 3);
        assert!(!graph.edges.is_empty());

        let trashed = store.trash_note(&p1).expect("trash");
        assert!(trashed.exists());
        assert_eq!(store.list_notes(true, None, 20).len(), 1);
        let restored = store.restore_note(&trashed).expect("restore");
        assert!(restored.exists());
        assert_eq!(store.list_notes(true, None, 20).len(), 0);

        let _ = fs::remove_dir_all(&root);
    }
}
