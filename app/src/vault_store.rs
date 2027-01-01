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

type FnOpenV2 = unsafe extern "system" fn(*const u8, *mut *mut c_void, i32, *const u8) -> i32;
type FnCloseV2 = unsafe extern "system" fn(*mut c_void) -> i32;
type FnExec = unsafe extern "system" fn(
    *mut c_void,
    *const u8,
    Option<unsafe extern "system" fn(*mut c_void, i32, *mut *mut u8, *mut *mut u8) -> i32>,
    *mut c_void,
    *mut *mut u8,
) -> i32;
type FnFree = unsafe extern "system" fn(*mut c_void);
type FnPrepareV2 =
    unsafe extern "system" fn(*mut c_void, *const u8, i32, *mut *mut c_void, *mut *const u8) -> i32;
type FnStep = unsafe extern "system" fn(*mut c_void) -> i32;
type FnReset = unsafe extern "system" fn(*mut c_void) -> i32;
type FnFinalize = unsafe extern "system" fn(*mut c_void) -> i32;
type FnBindText = unsafe extern "system" fn(*mut c_void, i32, *const u8, i32, isize) -> i32;
type FnBindInt64 = unsafe extern "system" fn(*mut c_void, i32, i64) -> i32;
type FnBindBlob = unsafe extern "system" fn(*mut c_void, i32, *const u8, i32, isize) -> i32;
type FnColText = unsafe extern "system" fn(*mut c_void, i32) -> *const u8;
type FnColInt64 = unsafe extern "system" fn(*mut c_void, i32) -> i64;
type FnColBlob = unsafe extern "system" fn(*mut c_void, i32) -> *const u8;
type FnColBytes = unsafe extern "system" fn(*mut c_void, i32) -> i32;
type FnColDouble = unsafe extern "system" fn(*mut c_void, i32) -> f64;
type FnErrmsg = unsafe extern "system" fn(*mut c_void) -> *const u8;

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
            "PRAGMA busy_timeout=1500;
             PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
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
               vec BLOB NOT NULL,
               first_image TEXT NOT NULL DEFAULT '',
               encrypted INTEGER NOT NULL DEFAULT 0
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
             CREATE INDEX IF NOT EXISTS idx_note_links_target ON note_links(target_norm);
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
        )?;
        let _ = self.exec("ALTER TABLE notes ADD COLUMN first_image TEXT NOT NULL DEFAULT '';");
        let _ = self.exec("ALTER TABLE notes ADD COLUMN encrypted INTEGER NOT NULL DEFAULT 0;");
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct VaultBacklink {
    pub title: String,
    pub abs_path: PathBuf,
    pub snippet: String,
}

#[derive(Clone, Debug)]
pub struct VaultFolder {
    pub rel_path: String,
    pub name: String,
    pub depth: usize,
    pub note_count: usize,
}

#[derive(Clone, Debug)]
pub struct VaultNoteSummary {
    pub rel_path: String,
    pub folder_rel: String,
    pub abs_path: PathBuf,
    pub title: String,
    pub excerpt: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub color: CardColor,
    pub board: String,
    pub due: String,
    pub trashed: bool,
    pub encrypted: bool,
    pub mtime_ms: i64,
    pub open_tasks: usize,
    pub done_tasks: usize,
    pub first_image: Option<String>,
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
                    let first_img = parsed.images.first().cloned();
                    self.fallback_notes.push(VaultNoteSummary {
                        folder_rel: folder_of_rel(&rel_path),
                        rel_path,
                        abs_path,
                        title: parsed.title,
                        excerpt: parsed.excerpt,
                        tags: parsed.tags,
                        pinned: parsed.pinned,
                        color: parsed.color,
                        board: parsed.board.unwrap_or_default(),
                        due: parsed.due.unwrap_or_default(),
                        trashed: is_trashed,
                        encrypted: parsed.encrypted,
                        mtime_ms,
                        open_tasks,
                        done_tasks,
                        first_image: first_img,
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
        let mut root_prefix = norm_path_key(&self.vault_root);
        if !root_prefix.ends_with('\\') && !root_prefix.ends_with('/') {
            root_prefix.push('\\');
        }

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
            let old_norm = old_abs.replace('/', "\\").to_lowercase();
            let root_norm = root_prefix.replace('/', "\\");
            let same_root = old_norm.starts_with(&root_norm);
            if !same_root || !seen.contains(&rel_path) {
                to_delete.push(rel_path);
            }
        }

        if to_upsert.is_empty() && to_delete.is_empty() && !self.vecs.is_empty() {
            return Ok(stats);
        }

        db.exec("BEGIN IMMEDIATE;")?;
        let tx_res = (|| -> Result<(), String> {
            let stmts = UpsertStmts::prepare(db)?;
            for rel in &to_delete {
                stmts.delete_note(rel)?;
                stats.removed += 1;
            }
            for (rel_path, abs_path, trashed, mtime_ms, size_bytes) in to_upsert {
                if stmts.upsert_file(&rel_path, &abs_path, trashed, mtime_ms, size_bytes)?.is_some() {
                    stats.updated += 1;
                }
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
        if !is_indexable_note_rel(path, &rel_path) {
            return Ok(());
        }
        let trashed = is_trashed_rel(&rel_path);
        let Ok(meta) = fs::metadata(path) else {
            return self.sync_vault(false).map(|_| ());
        };
        if meta.len() > MAX_INDEX_FILE_BYTES {
            return Ok(());
        }
        let (size_bytes, mtime_ms) = file_meta_nums(&meta);

        db.exec("BEGIN IMMEDIATE;")?;
        let res = (|| -> Result<Option<[i8; VEC_DIM]>, String> {
            let stmts = UpsertStmts::prepare(db)?;
            stmts.upsert_file(&rel_path, path, trashed, mtime_ms, size_bytes)
        })();
        let vec_opt = match res {
            Ok(v) => v,
            Err(e) => {
                let _ = db.exec("ROLLBACK;");
                return Err(e);
            }
        };
        db.exec("COMMIT;")?;
        if let Some(vec) = vec_opt {
            self.vecs.insert(rel_path, vec);
        } else {
            self.vecs.remove(&rel_path);
        }
        Ok(())
    }

    pub fn list_notes(
        &self,
        include_trashed_only: bool,
        tag_filter: Option<&str>,
        limit: usize,
    ) -> Vec<VaultNoteSummary> {
        self.list_notes_in_folder(None, false, include_trashed_only, tag_filter, limit)
    }

    pub fn list_notes_in_folder(
        &self,
        folder_rel: Option<&str>,
        pinned_only: bool,
        include_trashed_only: bool,
        tag_filter: Option<&str>,
        limit: usize,
    ) -> Vec<VaultNoteSummary> {
        let norm_folder = folder_rel
            .map(|s| s.trim_matches('/').to_owned())
            .filter(|s| !s.is_empty());

        let filter_extra = |n: &VaultNoteSummary| -> bool {
            if pinned_only && !n.pinned {
                return false;
            }
            if let Some(ref f) = norm_folder {
                let prefix = format!("{f}/");
                if n.folder_rel != *f && !n.folder_rel.starts_with(&prefix) {
                    return false;
                }
            }
            true
        };

        let Some(ref db) = self.db else {
            let mut v: Vec<VaultNoteSummary> = self
                .fallback_notes
                .iter()
                .filter(|n| n.trashed == include_trashed_only)
                .filter(|n| {
                    tag_filter
                        .map(|tf| n.tags.iter().any(|t| t.eq_ignore_ascii_case(tf)))
                        .unwrap_or(true)
                })
                .filter(|n| filter_extra(n))
                .cloned()
                .collect();
            v.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| b.mtime_ms.cmp(&a.mtime_ms)));
            v.truncate(limit);
            return v;
        };

        let mut out = Vec::new();
        let trashed_flag = if include_trashed_only { 1i64 } else { 0i64 };
        let mut conds = vec!["n.trashed = ?1".to_owned()];
        let mut next_param = 2usize;
        let tag_bind = tag_filter.map(|t| {
            let idx = next_param;
            next_param += 1;
            conds.push(format!("nt.tag = ?{idx}"));
            t.to_lowercase()
        });
        if pinned_only {
            conds.push("n.pinned = 1".to_owned());
        }
        let folder_binds = norm_folder.as_ref().map(|f| {
            let i1 = next_param;
            let i2 = next_param + 1;
            next_param += 2;
            let f_esc = f.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            conds.push(format!(
                "(LOWER(n.rel_path) LIKE LOWER(?{i1}) ESCAPE '\\' AND INSTR(SUBSTR(n.rel_path, LENGTH(?{i2}) + 2), '/') >= 0)"
            ));
            (format!("{f_esc}/%"), f.clone())
        });
        let limit_idx = next_param;
        let join_sql = if tag_filter.is_some() {
            "JOIN note_tags nt ON nt.rel_path = n.rel_path"
        } else {
            ""
        };
        let sql = format!(
            "SELECT n.rel_path, n.abs_path, n.title, n.excerpt, n.tags_csv, n.links_csv,
                    n.pinned, n.color, n.board, n.due, n.trashed, n.created, n.mtime_ms,
                    COALESCE((SELECT SUM(CASE WHEN t.done=0 THEN 1 ELSE 0 END) FROM note_tasks t WHERE t.rel_path=n.rel_path), 0),
                    COALESCE((SELECT SUM(CASE WHEN t.done=1 THEN 1 ELSE 0 END) FROM note_tasks t WHERE t.rel_path=n.rel_path), 0),
                    n.first_image, n.encrypted
             FROM notes n
             {join_sql}
             WHERE {}
             ORDER BY n.pinned DESC, n.mtime_ms DESC
             LIMIT ?{limit_idx}",
            conds.join(" AND ")
        );
        let Ok(stmt) = db.prepare(&sql) else {
            return out;
        };
        let _ = stmt.bind_i64(1, trashed_flag);
        let mut bi = 2i32;
        if let Some(ref tb) = tag_bind {
            let _ = stmt.bind_text(bi, tb);
            bi += 1;
        }
        if let Some((ref pat, ref fraw)) = folder_binds {
            let _ = stmt.bind_text(bi, pat);
            let _ = stmt.bind_text(bi + 1, fraw);
            bi += 2;
        }
        let _ = stmt.bind_i64(bi, limit as i64);
        while let Ok(true) = stmt.step_row() {
            let item = read_summary_row(&stmt);
            if filter_extra(&item) {
                out.push(item);
                if out.len() >= limit {
                    break;
                }
            }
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
        self.search_hybrid_in_folder(query, None, tag_filter, include_trashed, limit)
    }

    pub fn search_hybrid_in_folder(
        &self,
        query: &str,
        folder_rel: Option<&str>,
        tag_filter: Option<&str>,
        include_trashed: bool,
        limit: usize,
    ) -> Vec<VaultSearchHit> {
        self.search_hybrid_filtered(query, folder_rel, false, false, include_trashed, tag_filter, limit)
    }

    pub fn search_hybrid_filtered(
        &self,
        query: &str,
        folder_rel: Option<&str>,
        pinned_only: bool,
        trashed_only: bool,
        include_trashed: bool,
        tag_filter: Option<&str>,
        limit: usize,
    ) -> Vec<VaultSearchHit> {
        let q = query.trim();
        if q.is_empty() {
            return self
                .list_notes_in_folder(folder_rel, pinned_only, trashed_only, tag_filter, limit)
                .into_iter()
                .map(|note| VaultSearchHit { note, score: 1.0 })
                .collect();
        }

        let mut by_rel: HashMap<String, VaultNoteSummary> = HashMap::new();
        if trashed_only {
            for n in self.list_notes_in_folder(folder_rel, pinned_only, true, tag_filter, 2000) {
                by_rel.insert(n.rel_path.clone(), n);
            }
        } else {
            for n in self.list_notes_in_folder(folder_rel, pinned_only, false, tag_filter, 5000) {
                by_rel.insert(n.rel_path.clone(), n);
            }
            if include_trashed {
                for n in self.list_notes_in_folder(folder_rel, pinned_only, true, tag_filter, 1000) {
                    by_rel.insert(n.rel_path.clone(), n);
                }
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

    pub fn list_folders(&self) -> Vec<VaultFolder> {
        if !self.vault_root.exists() {
            return Vec::new();
        }
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        if let Some(ref db) = self.db {
            if let Ok(stmt) = db.prepare("SELECT rel_path FROM notes WHERE trashed = 0") {
                while let Ok(true) = stmt.step_row() {
                    let f = folder_of_rel(&stmt.col_str(0));
                    if !f.is_empty() {
                        let mut acc = String::new();
                        for part in f.split('/') {
                            if !acc.is_empty() {
                                acc.push('/');
                            }
                            acc.push_str(part);
                            *counts.entry(acc.clone()).or_insert(0) += 1;
                        }
                    }
                }
            }
        } else {
            for n in &self.fallback_notes {
                if !n.trashed && !n.folder_rel.is_empty() {
                    let mut acc = String::new();
                    for part in n.folder_rel.split('/') {
                        if !acc.is_empty() {
                            acc.push('/');
                        }
                        acc.push_str(part);
                        *counts.entry(acc.clone()).or_insert(0) += 1;
                    }
                }
            }
        }
        let mut folders = Vec::new();
        collect_vault_dirs(&self.vault_root, &self.vault_root, 0, &counts, &mut folders);
        folders
    }

    /// Indexed SQLite lookup of all notes linking via `[[WikiLink]]` to `note_title` / `note_rel`,
    /// returning clean plain-text context snippets (zero raw Markdown clutter).
    pub fn list_backlinks(&self, note_title: &str, note_path: Option<&Path>) -> Vec<VaultBacklink> {
        let mut targets: Vec<String> = Vec::new();
        let t_norm = note_title.trim().trim_end_matches(".md").trim_end_matches(".txt").to_lowercase();
        if !t_norm.is_empty() {
            targets.push(t_norm.clone());
        }
        let self_rel = note_path
            .and_then(|p| p.strip_prefix(&self.vault_root).ok())
            .map(normalize_rel)
            .unwrap_or_default();
        if !self_rel.is_empty() {
            let rel_no_ext = self_rel.trim_end_matches(".md").trim_end_matches(".txt").to_lowercase();
            if rel_no_ext != t_norm {
                targets.push(rel_no_ext);
            }
            if let Some(stem) = note_path.and_then(|p| p.file_stem()).and_then(|s| s.to_str()) {
                let s_norm = stem.trim().to_lowercase();
                if !s_norm.is_empty() && !targets.contains(&s_norm) {
                    targets.push(s_norm);
                }
            }
        }
        if targets.is_empty() {
            return Vec::new();
        }
        let Some(ref db) = self.db else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for tgt in &targets {
            if let Ok(stmt) = db.prepare(
                "SELECT DISTINCT n.title, n.rel_path, n.abs_path, n.excerpt
                 FROM note_links nl
                 JOIN notes n ON n.rel_path = nl.src_path
                 WHERE n.trashed = 0 AND nl.target_norm = ?1
                 ORDER BY n.mtime_ms DESC
                 LIMIT 50",
            ) {
                let _ = stmt.bind_text(1, tgt);
                while let Ok(true) = stmt.step_row() {
                    let rel = stmt.col_str(1);
                    if rel == self_rel || !seen.insert(rel.clone()) {
                        continue;
                    }
                    let abs = PathBuf::from(stmt.col_str(2));
                    let fallback = slate_core::clean_markdown_text(&stmt.col_str(3), true);
                    let snippet = fs::read_to_string(&abs)
                        .ok()
                        .and_then(|raw| {
                            raw.lines().find(|l| {
                                let ll = l.to_lowercase();
                                ll.contains(&format!("[[{tgt}"))
                            }).map(|l| slate_core::clean_markdown_text(l, true))
                        })
                        .filter(|s| !s.is_empty())
                        .unwrap_or(fallback);
                    out.push(VaultBacklink {
                        title: stmt.col_str(0),
                        abs_path: abs,
                        snippet,
                    });
                }
            }
        }
        out
    }

    pub fn create_folder(&mut self, parent_rel: Option<&str>, name: &str) -> Result<String, String> {
        let raw_trim = name.trim();
        let clean = sanitize_filename(raw_trim);
        if clean.is_empty()
            || raw_trim.eq_ignore_ascii_case(".trash")
            || raw_trim.eq_ignore_ascii_case("assets")
            || clean.eq_ignore_ascii_case(".trash")
            || clean.eq_ignore_ascii_case("assets")
        {
            return Err("invalid or reserved folder name".to_owned());
        }
        let rel = match parent_rel {
            Some(p) => {
                let p_clean = slate_core::sanitize_vault_rel(p, true)?;
                if p_clean.is_empty() {
                    clean
                } else {
                    let top = p_clean.split('/').next().unwrap_or("");
                    if top.eq_ignore_ascii_case(".trash") || top.eq_ignore_ascii_case("assets") {
                        return Err("reserved folder".to_owned());
                    }
                    format!("{p_clean}/{clean}")
                }
            }
            None => clean,
        };
        let target = slate_core::verify_inside_vault(
            &self.vault_root,
            &self.vault_root.join(rel.replace('/', "\\")),
        )?;
        fs::create_dir_all(&target).map_err(|e| format!("create folder failed: {e}"))?;
        Ok(rel)
    }

    pub fn rename_folder(&mut self, rel_path: &str, new_name: &str) -> Result<String, String> {
        let rel_norm = slate_core::sanitize_vault_rel(rel_path, false)?;
        let top = rel_norm.split('/').next().unwrap_or("");
        if top.eq_ignore_ascii_case(".trash") || top.eq_ignore_ascii_case("assets") {
            return Err("cannot rename reserved folder".to_owned());
        }
        let clean = sanitize_filename(new_name.trim());
        if clean.is_empty() || clean.eq_ignore_ascii_case(".trash") || clean.eq_ignore_ascii_case("assets") {
            return Err("invalid or reserved folder name".to_owned());
        }
        let old_dir = slate_core::verify_inside_vault(
            &self.vault_root,
            &self.vault_root.join(rel_norm.replace('/', "\\")),
        )?;
        if !old_dir.exists() {
            return Err("folder not found".to_owned());
        }
        let parent = Path::new(&rel_norm)
            .parent()
            .and_then(|p| p.to_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.replace('\\', "/"));
        let new_rel = match parent {
            Some(p) => format!("{p}/{clean}"),
            None => clean,
        };
        let new_dir = slate_core::verify_inside_vault(
            &self.vault_root,
            &self.vault_root.join(new_rel.replace('/', "\\")),
        )?;
        let same_ci = new_dir
            .to_string_lossy()
            .eq_ignore_ascii_case(&old_dir.to_string_lossy());
        if new_dir.exists() && !same_ci {
            return Err("a folder with that name already exists".to_owned());
        }
        if same_ci && new_dir != old_dir {
            let tmp_name = format!(".raeen-ren-{}", slate_core::history_tree::now_ms());
            let tmp_dir = old_dir.parent().unwrap_or(&self.vault_root).join(tmp_name);
            fs::rename(&old_dir, &tmp_dir).map_err(|e| format!("rename folder failed: {e}"))?;
            if let Err(e) = fs::rename(&tmp_dir, &new_dir) {
                let _ = fs::rename(&tmp_dir, &old_dir);
                return Err(format!("rename folder failed: {e}"));
            }
        } else {
            fs::rename(&old_dir, &new_dir).map_err(|e| format!("rename folder failed: {e}"))?;
        }
        let _ = self.sync_vault(false);
        Ok(new_rel)
    }

    pub fn delete_folder(&mut self, rel_path: &str) -> Result<(), String> {
        let rel_norm = slate_core::sanitize_vault_rel(rel_path, false)?;
        let top = rel_norm.split('/').next().unwrap_or("");
        if top.eq_ignore_ascii_case(".trash") || top.eq_ignore_ascii_case("assets") {
            return Err("cannot delete reserved folder".to_owned());
        }
        let dir = slate_core::verify_inside_vault(
            &self.vault_root,
            &self.vault_root.join(rel_norm.replace('/', "\\")),
        )?;
        if !dir.exists() {
            return Ok(());
        }
        // Move the entire folder atomically to `.trash/` so notes AND PDFs/images/audio survive recovery!
        let _ = slate_core::delete_folder_rel(&self.vault_root, &rel_norm)?;
        let _ = self.sync_vault(false);
        Ok(())
    }

    pub fn move_note_to_folder(&mut self, note_path: &Path, target_folder_rel: &str) -> Result<PathBuf, String> {
        let src = slate_core::verify_inside_vault(&self.vault_root, note_path)?;
        let clean_rel = slate_core::sanitize_vault_rel(target_folder_rel, true)?;
        let dest_dir = if clean_rel.is_empty() {
            self.vault_root.clone()
        } else {
            let top = clean_rel.split('/').next().unwrap_or("");
            if top.eq_ignore_ascii_case(".trash") || top.eq_ignore_ascii_case("assets") {
                return Err("cannot move note to reserved folder".to_owned());
            }
            self.vault_root.join(clean_rel.replace('/', "\\"))
        };
        let dest_dir = slate_core::verify_inside_vault(&self.vault_root, &dest_dir)?;
        fs::create_dir_all(&dest_dir).map_err(|e| format!("create target folder failed: {e}"))?;
        let fname = src
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("invalid note path")?;
        if src.parent() == Some(dest_dir.as_path()) {
            return Ok(src);
        }
        let dst = unique_dest_path(dest_dir.join(fname), "");
        if let Err(e) = fs::rename(&src, &dst) {
            fs::copy(&src, &dst).map_err(|ce| format!("move note failed: {e} / {ce}"))?;
            let _ = fs::remove_file(&src);
        }
        let _ = self.sync_vault(false);
        Ok(dst)
    }

    pub fn empty_trash(&mut self) -> Result<usize, String> {
        let trash_dir = self.vault_root.join(".trash");
        if !trash_dir.exists() {
            return Ok(0);
        }
        let Ok(canon_trash) = fs::canonicalize(&trash_dir) else {
            return Ok(0);
        };
        let mut removed = 0usize;
        if let Ok(rd) = fs::read_dir(&trash_dir) {
            for entry in rd.flatten() {
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                if ft.is_symlink() {
                    continue;
                }
                let p = entry.path();
                let Ok(canon_p) = fs::canonicalize(&p) else {
                    continue;
                };
                if !canon_p.starts_with(&canon_trash) {
                    continue;
                }
                if ft.is_file() {
                    if fs::remove_file(&p).is_ok() {
                        removed += 1;
                    }
                } else if ft.is_dir() && fs::remove_dir_all(&p).is_ok() {
                    removed += 1;
                }
            }
        }
        let _ = self.sync_vault(false);
        Ok(removed)
    }

    pub fn list_templates(&self) -> Vec<(String, PathBuf)> {
        let dir = self.vault_root.join("Templates");
        let Ok(rd) = fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut out: Vec<(String, PathBuf)> = Vec::new();
        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() || !ft.is_file() {
                continue;
            }
            let p = entry.path();
            let is_md = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("txt"))
                .unwrap_or(false);
            if !is_md {
                continue;
            }
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                let clean = stem.trim();
                if !clean.is_empty() && !clean.starts_with('.') {
                    out.push((clean.to_owned(), p));
                }
            }
        }
        out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        out
    }

    pub fn find_previous_daily_note(&self, today_iso: &str) -> Option<PathBuf> {
        let dir = self.vault_root.join("Daily");
        let Ok(rd) = fs::read_dir(&dir) else {
            return None;
        };
        let mut best: Option<(String, PathBuf)> = None;
        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() || !ft.is_file() {
                continue;
            }
            let p = entry.path();
            let is_md = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("md"))
                .unwrap_or(false);
            if !is_md {
                continue;
            }
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let is_iso = stem.len() == 10
                && stem.as_bytes()[4] == b'-'
                && stem.as_bytes()[7] == b'-'
                && stem.bytes().enumerate().all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit());
            if is_iso && stem < today_iso {
                if best.as_ref().map(|(s, _)| stem > s.as_str()).unwrap_or(true) {
                    best = Some((stem.to_owned(), p));
                }
            }
        }
        best.map(|(_, p)| p)
    }

    /// Opens `Daily/{today_iso}.md` or creates it while rolling over unfinished `- [ ]` tasks
    /// from the most recent earlier daily note. Returns `(path, created_new, rolled_count)`.
    pub fn open_or_create_daily_note(&mut self, today_iso: &str) -> Result<(PathBuf, bool, usize), String> {
        let valid_iso = today_iso.len() == 10
            && today_iso.as_bytes()[4] == b'-'
            && today_iso.as_bytes()[7] == b'-'
            && today_iso.bytes().enumerate().all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit());
        if !valid_iso {
            return Err("invalid daily note date".to_owned());
        }
        let dir = self.vault_root.join("Daily");
        let path = dir.join(format!("{today_iso}.md"));
        if path.exists() {
            return Ok((path, false, 0));
        }
        fs::create_dir_all(&dir).map_err(|e| format!("create Daily dir failed: {e}"))?;
        let rolled = self
            .find_previous_daily_note(today_iso)
            .and_then(|prev| fs::read_to_string(prev).ok())
            .map(|txt| slate_core::extract_unfinished_tasks(&txt))
            .unwrap_or_default();
        let rolled_count = rolled.len();
        let content = slate_core::build_daily_note_content(today_iso, &rolled);
        slate_core::save_file_atomic(&path, &content)?;
        let _ = self.sync_vault(false);
        Ok((path, true, rolled_count))
    }

    /// Computes missing unfinished task lines from the previous daily note relative to `cur_txt`
    /// using exact normalized task matching (case-insensitive `- [x]`/`- [X]`/`* [x]`).
    pub fn missing_rollover_tasks(&self, today_iso: &str, cur_txt: &str) -> Vec<String> {
        let Some(prev) = self.find_previous_daily_note(today_iso) else {
            return Vec::new();
        };
        let Ok(prev_txt) = fs::read_to_string(&prev) else {
            return Vec::new();
        };
        let candidates = slate_core::extract_unfinished_tasks(&prev_txt);
        if candidates.is_empty() {
            return Vec::new();
        }
        let mut present: HashSet<String> = HashSet::new();
        let mut in_fence = false;
        let mut fence_ch = b'`';
        let mut fence_len = 0usize;
        for line in cur_txt.lines() {
            let t = line.trim();
            if let Some((fc, fl)) = slate_core::parse_fence_marker(t) {
                if !in_fence {
                    in_fence = true;
                    fence_ch = fc;
                    fence_len = fl;
                } else if fc == fence_ch && fl >= fence_len {
                    in_fence = false;
                }
                continue;
            }
            if in_fence {
                continue;
            }
            let body = t
                .strip_prefix("- [ ] ")
                .or_else(|| t.strip_prefix("- [x] "))
                .or_else(|| t.strip_prefix("- [X] "))
                .or_else(|| t.strip_prefix("* [ ] "))
                .or_else(|| t.strip_prefix("* [x] "))
                .or_else(|| t.strip_prefix("* [X] "));
            if let Some(b) = body {
                let norm = b.trim().to_ascii_lowercase();
                if !norm.is_empty() {
                    present.insert(norm);
                }
            }
        }
        candidates
            .into_iter()
            .filter(|t| {
                let norm = t.strip_prefix("- [ ] ").unwrap_or(t).trim().to_ascii_lowercase();
                !norm.is_empty() && !present.contains(&norm)
            })
            .collect()
    }

    /// Inserts rolled-over task lines right under an exact `## Tasks` heading outside code fences.
    pub fn insert_tasks_into_daily_text(cur_txt: &str, missing: &[String]) -> String {
        let eol = if cur_txt.contains("\r\n") { "\r\n" } else { "\n" };
        let add_block = missing.join(eol);
        let mut in_fence = false;
        let mut fence_ch = b'`';
        let mut fence_len = 0usize;
        let mut offset = 0usize;
        for line in cur_txt.split('\n') {
            let line_no_cr = line.strip_suffix('\r').unwrap_or(line);
            let t = line_no_cr.trim();
            if let Some((fc, fl)) = slate_core::parse_fence_marker(t) {
                if !in_fence {
                    in_fence = true;
                    fence_ch = fc;
                    fence_len = fl;
                } else if fc == fence_ch && fl >= fence_len {
                    in_fence = false;
                }
            } else if !in_fence && t == "## Tasks" {
                let nl_end = offset + line.len();
                if nl_end >= cur_txt.len() {
                    return format!("{cur_txt}{eol}{add_block}{eol}");
                }
                let after = (nl_end + 1).min(cur_txt.len());
                return format!("{}{add_block}{eol}{}", &cur_txt[..after], &cur_txt[after..]);
            }
            offset += line.len() + 1;
        }
        let sep = if cur_txt.ends_with('\n') { "" } else { eol };
        format!("{cur_txt}{sep}{eol}## Rolled Over Tasks{eol}{add_block}{eol}")
    }

    /// Appends unfinished `- [ ]` tasks from the previous daily note into today's daily note,
    /// skipping tasks that already appear there. Returns `(today_path, added_count)`.
    pub fn rollover_tasks_to_today(&mut self, today_iso: &str) -> Result<(PathBuf, usize), String> {
        let (path, created, rolled) = self.open_or_create_daily_note(today_iso)?;
        if created {
            return Ok((path, rolled));
        }
        let cur_txt = fs::read_to_string(&path).map_err(|e| format!("read today daily failed: {e}"))?;
        let missing = self.missing_rollover_tasks(today_iso, &cur_txt);
        if missing.is_empty() {
            return Ok((path, 0));
        }
        let updated = Self::insert_tasks_into_daily_text(&cur_txt, &missing);
        slate_core::save_file_atomic(&path, &updated)?;
        let _ = self.sync_vault(false);
        Ok((path, missing.len()))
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
        self.create_note_in_folder(None, title, body, board, color, tags)
    }

    pub fn create_note_in_folder(
        &mut self,
        folder_rel: Option<&str>,
        title: &str,
        body: &str,
        board: Option<&str>,
        color: CardColor,
        tags: &[String],
    ) -> Result<PathBuf, String> {
        let target_dir = match folder_rel {
            Some(p) => {
                let clean = slate_core::sanitize_vault_rel(p, true)?;
                if clean.is_empty() {
                    self.vault_root.clone()
                } else {
                    let top = clean.split('/').next().unwrap_or("");
                    if top.eq_ignore_ascii_case(".trash") || top.eq_ignore_ascii_case("assets") {
                        return Err("cannot create note in reserved folder".to_owned());
                    }
                    slate_core::verify_inside_vault(
                        &self.vault_root,
                        &self.vault_root.join(clean.replace('/', "\\")),
                    )?
                }
            }
            None => self.vault_root.clone(),
        };
        fs::create_dir_all(&target_dir)
            .map_err(|e| format!("create vault dir failed: {e}"))?;
        let clean_title = if title.trim().is_empty() {
            let (y, m, d, hh, mm) = local_now_parts();
            format!("Note {y:04}-{m:02}-{d:02} {hh:02}{mm:02}")
        } else {
            title.trim().to_owned()
        };
        let stem = sanitize_filename(&clean_title);
        let mut candidate = target_dir.join(format!("{stem}.md"));
        let mut suffix = 2usize;
        while candidate.exists() {
            candidate = target_dir.join(format!("{stem}-{suffix}.md"));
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

    /// Saves raw Markdown content verbatim into `folder_rel` without prepending duplicate
    /// frontmatter or `# Title` headings (used for Templates & moving untitled notes).
    pub fn create_note_raw_in_folder(
        &mut self,
        folder_rel: Option<&str>,
        title: &str,
        raw_content: &str,
    ) -> Result<PathBuf, String> {
        let target_dir = match folder_rel {
            Some(p) => {
                let clean = slate_core::sanitize_vault_rel(p, true)?;
                if clean.is_empty() {
                    self.vault_root.clone()
                } else {
                    let top = clean.split('/').next().unwrap_or("");
                    if top.eq_ignore_ascii_case(".trash") || top.eq_ignore_ascii_case("assets") {
                        return Err("cannot create note in reserved folder".to_owned());
                    }
                    slate_core::verify_inside_vault(
                        &self.vault_root,
                        &self.vault_root.join(clean.replace('/', "\\")),
                    )?
                }
            }
            None => self.vault_root.clone(),
        };
        fs::create_dir_all(&target_dir).map_err(|e| format!("create vault dir failed: {e}"))?;
        let stem = sanitize_filename(if title.trim().is_empty() { "Untitled" } else { title.trim() });
        let stem = if stem.is_empty() { "Untitled".to_owned() } else { stem };
        let mut candidate = target_dir.join(format!("{stem}.md"));
        let mut n = 2usize;
        while candidate.exists() {
            candidate = target_dir.join(format!("{stem} {n}.md"));
            n += 1;
        }
        slate_core::save_file_atomic(&candidate, raw_content)?;
        let _ = self.reindex_file(&candidate);
        Ok(candidate)
    }

    pub fn set_note_meta(
        &mut self,
        path: &Path,
        key: &str,
        value: Option<&str>,
    ) -> Result<(), String> {
        let checked = slate_core::verify_inside_vault(&self.vault_root, path)?;
        let raw = fs::read_to_string(&checked).map_err(|e| format!("read note failed: {e}"))?;
        let updated = set_frontmatter_field(&raw, key, value);
        let engine = TextEngine::from_text(&updated);
        save_atomic(&checked, &engine, false).map_err(|e| format!("save note failed: {e}"))?;
        self.reindex_file(&checked)
    }

    pub fn toggle_task(&mut self, path: &Path, line_num: usize) -> Result<bool, String> {
        let checked = slate_core::verify_inside_vault(&self.vault_root, path)?;
        let raw = fs::read_to_string(&checked).map_err(|e| format!("read note failed: {e}"))?;
        let mut engine = TextEngine::from_text(&raw);
        let Some(new_done) = toggle_task_line(&mut engine, line_num) else {
            return Err(format!("line {line_num} is not a markdown task"));
        };
        save_atomic(&checked, &engine, false).map_err(|e| format!("save task failed: {e}"))?;
        self.reindex_file(&checked)?;
        Ok(new_done)
    }

    pub fn trash_note(&mut self, path: &Path) -> Result<PathBuf, String> {
        let checked = slate_core::verify_inside_vault(&self.vault_root, path)?;
        let rel = checked
            .strip_prefix(&self.vault_root)
            .map(normalize_rel)
            .map_err(|_| "note is outside vault".to_owned())?;
        if is_trashed_rel(&rel) {
            return Ok(checked);
        }
        let trash_dir = self.vault_root.join(".trash");
        let dst = unique_dest_path(trash_dir.join(&rel), "");
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create .trash failed: {e}"))?;
        }
        fs::rename(&checked, &dst).map_err(|e| format!("move to .trash failed: {e}"))?;
        let _ = self.sync_vault(false);
        Ok(dst)
    }

    pub fn delete_trashed_note(&mut self, trashed_path: &Path) -> Result<(), String> {
        let meta = fs::symlink_metadata(trashed_path)
            .map_err(|e| format!("stat trashed note failed: {e}"))?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err("refusing to permanently delete non-file or symlink".to_owned());
        }
        let trash_dir = self.vault_root.join(".trash");
        let canon_trash = fs::canonicalize(&trash_dir)
            .map_err(|_| "trash folder does not exist".to_owned())?;
        let canon_target = fs::canonicalize(trashed_path)
            .map_err(|e| format!("resolve trashed note failed: {e}"))?;
        if !canon_target.starts_with(&canon_trash) {
            return Err("note is not inside Trash".to_owned());
        }
        fs::remove_file(&canon_target).map_err(|e| format!("permanent delete failed: {e}"))?;
        let _ = self.sync_vault(false);
        Ok(())
    }

    pub fn restore_note(&mut self, trashed_path: &Path) -> Result<PathBuf, String> {
        let checked = slate_core::verify_inside_vault(&self.vault_root, trashed_path)?;
        let trash_dir = self.vault_root.join(".trash");
        let canon_trash = fs::canonicalize(&trash_dir)
            .map_err(|_| "note is not inside .trash".to_owned())?;
        let canon_chk = fs::canonicalize(&checked)
            .map_err(|_| "note is not inside .trash".to_owned())?;
        let rel = canon_chk
            .strip_prefix(&canon_trash)
            .map_err(|_| "note is not inside .trash".to_owned())?;
        let dst = unique_dest_path(self.vault_root.join(rel), "restored");
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("restore dir failed: {e}"))?;
        }
        fs::rename(&checked, &dst).map_err(|e| format!("restore rename failed: {e}"))?;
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

struct UpsertStmts<'a> {
    del_note: Stmt<'a>,
    del_tags: Stmt<'a>,
    del_links: Stmt<'a>,
    del_tasks: Stmt<'a>,
    del_fts: Stmt<'a>,
    ins_note: Stmt<'a>,
    ins_tag: Stmt<'a>,
    ins_link: Stmt<'a>,
    ins_task: Stmt<'a>,
    ins_fts: Stmt<'a>,
}

impl<'a> UpsertStmts<'a> {
    fn prepare(db: &'a SqliteDb) -> Result<Self, String> {
        Ok(Self {
            del_note: db.prepare("DELETE FROM notes WHERE rel_path = ?1")?,
            del_tags: db.prepare("DELETE FROM note_tags WHERE rel_path = ?1")?,
            del_links: db.prepare("DELETE FROM note_links WHERE src_path = ?1")?,
            del_tasks: db.prepare("DELETE FROM note_tasks WHERE rel_path = ?1")?,
            del_fts: db.prepare("DELETE FROM notes_fts WHERE rel_path = ?1")?,
            ins_note: db.prepare(
                "INSERT OR REPLACE INTO notes(
                   rel_path, abs_path, title, excerpt, tags_csv, links_csv,
                   pinned, color, board, due, trashed, created, mtime_ms, size_bytes, vec, first_image, encrypted
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            )?,
            ins_tag: db.prepare("INSERT OR IGNORE INTO note_tags(rel_path, tag) VALUES (?1, ?2)")?,
            ins_link: db.prepare("INSERT OR IGNORE INTO note_links(src_path, target_norm) VALUES (?1, ?2)")?,
            ins_task: db.prepare(
                "INSERT OR REPLACE INTO note_tasks(rel_path, line_num, done, text, due)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?,
            ins_fts: db.prepare(
                "INSERT INTO notes_fts(rel_path, title, tags, body) VALUES (?1, ?2, ?3, ?4)",
            )?,
        })
    }

    fn delete_note(&self, rel: &str) -> Result<(), String> {
        for s in [&self.del_note, &self.del_tags, &self.del_links, &self.del_tasks, &self.del_fts] {
            s.bind_text(1, rel)?;
            s.exec_reset()?;
        }
        Ok(())
    }

    fn upsert_file(
        &self,
        rel_path: &str,
        abs_path: &Path,
        trashed: bool,
        mtime_ms: i64,
        size_bytes: i64,
    ) -> Result<Option<[i8; VEC_DIM]>, String> {
        let Ok(raw) = fs::read_to_string(abs_path) else {
            let _ = self.delete_note(rel_path);
            return Ok(None);
        };
        let parsed = parse_note_metadata(&raw, &file_stem_title(abs_path));
        let is_trashed = trashed || parsed.trashed;
        let tags_csv = parsed.tags.join(",");
        let links_csv = parsed.links.join(",");
        let vec = if parsed.encrypted {
            [0i8; VEC_DIM]
        } else {
            embed_text_128(&parsed.title, &tags_csv, &parsed.body)
        };
        let vec_bytes: Vec<u8> = vec.iter().map(|&x| x as u8).collect();
        let abs_str = abs_path.to_string_lossy().into_owned();
        let due_str = parsed.due.clone().unwrap_or_default();
        let first_img = parsed.images.first().map(|s| s.as_str()).unwrap_or("");

        self.ins_note.bind_text(1, rel_path)?;
        self.ins_note.bind_text(2, &abs_str)?;
        self.ins_note.bind_text(3, &parsed.title)?;
        self.ins_note.bind_text(4, &parsed.excerpt)?;
        self.ins_note.bind_text(5, &tags_csv)?;
        self.ins_note.bind_text(6, &links_csv)?;
        self.ins_note.bind_i64(7, if parsed.pinned { 1 } else { 0 })?;
        self.ins_note.bind_text(8, parsed.color.as_str())?;
        self.ins_note.bind_text(9, parsed.board.as_deref().unwrap_or(""))?;
        self.ins_note.bind_text(10, &due_str)?;
        self.ins_note.bind_i64(11, if is_trashed { 1 } else { 0 })?;
        self.ins_note.bind_text(12, parsed.created.as_deref().unwrap_or(""))?;
        self.ins_note.bind_i64(13, mtime_ms)?;
        self.ins_note.bind_i64(14, size_bytes)?;
        self.ins_note.bind_blob(15, &vec_bytes)?;
        self.ins_note.bind_text(16, first_img)?;
        self.ins_note.bind_i64(17, if parsed.encrypted { 1 } else { 0 })?;
        self.ins_note.exec_reset()?;

        for s in [&self.del_tags, &self.del_links, &self.del_tasks, &self.del_fts] {
            s.bind_text(1, rel_path)?;
            s.exec_reset()?;
        }
        for tag in &parsed.tags {
            self.ins_tag.bind_text(1, rel_path)?;
            self.ins_tag.bind_text(2, tag)?;
            self.ins_tag.exec_reset()?;
        }
        for link in &parsed.links {
            let norm = link.trim().to_lowercase();
            if !norm.is_empty() {
                self.ins_link.bind_text(1, rel_path)?;
                self.ins_link.bind_text(2, &norm)?;
                self.ins_link.exec_reset()?;
            }
        }
        for task in &parsed.tasks {
            self.ins_task.bind_text(1, rel_path)?;
            self.ins_task.bind_i64(2, task.line_num as i64)?;
            self.ins_task.bind_i64(3, if task.done { 1 } else { 0 })?;
            self.ins_task.bind_text(4, &task.text)?;
            self.ins_task.bind_text(5, &due_str)?;
            self.ins_task.exec_reset()?;
        }
        if !parsed.encrypted {
            self.ins_fts.bind_text(1, rel_path)?;
            self.ins_fts.bind_text(2, &parsed.title)?;
            self.ins_fts.bind_text(3, &tags_csv)?;
            self.ins_fts.bind_text(4, &parsed.body)?;
            self.ins_fts.exec_reset()?;
        }
        if is_trashed { Ok(None) } else { Ok(Some(vec)) }
    }
}

fn folder_of_rel(rel_path: &str) -> String {
    match rel_path.rsplit_once('/') {
        Some((dir, _)) => dir.to_owned(),
        None => String::new(),
    }
}

fn collect_vault_dirs(
    root: &Path,
    dir: &Path,
    depth: usize,
    counts: &BTreeMap<String, usize>,
    out: &mut Vec<VaultFolder>,
) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut subdirs: Vec<(String, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let ft = e.file_type().ok()?;
            if !ft.is_dir() {
                return None;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || is_ignored_vault_dir(&name) {
                return None;
            }
            Some((name, e.path()))
        })
        .collect();
    subdirs.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    for (name, p) in subdirs {
        let Ok(rel) = p.strip_prefix(root) else { continue };
        let rel_path = normalize_rel(rel);
        let note_count = counts.get(&rel_path).copied().unwrap_or(0);
        out.push(VaultFolder {
            rel_path,
            name,
            depth,
            note_count,
        });
        collect_vault_dirs(root, &p, depth + 1, counts, out);
    }
}

fn read_summary_row(stmt: &Stmt<'_>) -> VaultNoteSummary {
    let rel_path = stmt.col_str(0);
    let tags_csv = stmt.col_str(4);
    let excerpt = stmt.col_str(3);
    let encrypted = stmt.col_i64(16) != 0;
    let first_raw = stmt.col_str(15);
    VaultNoteSummary {
        folder_rel: folder_of_rel(&rel_path),
        rel_path,
        abs_path: PathBuf::from(stmt.col_str(1)),
        title: stmt.col_str(2),
        excerpt,
        tags: split_csv(&tags_csv),
        pinned: stmt.col_i64(6) != 0,
        color: CardColor::from_str(&stmt.col_str(7)),
        board: stmt.col_str(8),
        due: stmt.col_str(9),
        trashed: stmt.col_i64(10) != 0,
        encrypted,
        mtime_ms: stmt.col_i64(12),
        open_tasks: stmt.col_i64(13).max(0) as usize,
        done_tasks: stmt.col_i64(14).max(0) as usize,
        first_image: if first_raw.is_empty() { None } else { Some(first_raw) },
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
                if is_ignored_vault_dir(&name_str) {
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

fn is_ignored_vault_dir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".git" | "node_modules" | "target" | ".obsidian" | ".slate" | "assets" | "exports" | "templates"
    )
}

fn is_indexable_note_rel(path: &Path, rel_path: &str) -> bool {
    let is_note = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("txt"));
    if !is_note {
        return false;
    }
    let parts: Vec<&str> = rel_path.split('/').collect();
    if let Some(fname) = parts.last() {
        if fname.starts_with('.') || fname.ends_with(".slate.tmp") {
            return false;
        }
    }
    for seg in &parts[..parts.len().saturating_sub(1)] {
        if seg.eq_ignore_ascii_case(".trash") {
            continue;
        }
        if seg.starts_with('.') || is_ignored_vault_dir(seg) {
            return false;
        }
    }
    true
}

fn is_trashed_rel(rel: &str) -> bool {
    let low = rel.to_ascii_lowercase();
    low == ".trash" || low.starts_with(".trash/")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_vault_indexing_folders_search_tasks_and_trash() {
        let root = std::env::temp_dir().join(format!("slate-vault-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let vault_dir = root.join("notes");
        let db_path = root.join("vault-index.db");

        let mut store = VaultStore::open(&db_path, vault_dir.clone());
        assert!(store.is_sqlite_backed(), "winsqlite3.dll should load on Windows 11");

        let folder = store.create_folder(None, "Work").expect("create folder");
        let p1 = store
            .create_note_in_folder(
                Some(&folder),
                "Rust Engine Design",
                "Zero-copy rope piece table and [[DirectComposition]] GPU pipeline.\n![hero](assets/demo.png)\n- [ ] Benchmark AVX2 vector scan\n- [x] Ship phase 1 #rust #architecture",
                None,
                CardColor::Sky,
                &["rust".into(), "engine".into()],
            )
            .expect("create note 1");
        let _p2 = store
            .create_note(
                "DirectComposition",
                "Flip-model swapchain compositing with Acrylic Mica and #gpu shaders.",
                None,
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

        let folders = store.list_folders();
        assert!(folders.iter().any(|f| f.rel_path == "Work" && f.note_count == 1));
        let in_work = store.list_notes_in_folder(Some("Work"), false, false, None, 20);
        assert_eq!(in_work.len(), 1);
        assert_eq!(in_work[0].first_image.as_deref(), Some("assets/demo.png"));

        let hits = store.search_hybrid("Benchmark AVX2", None, false, 10);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].note.title, "Rust Engine Design");

        // Scoped folder search matches inside Work and excludes root-only text
        let scoped_hit = store.search_hybrid_in_folder("Benchmark", Some("Work"), None, false, 10);
        assert_eq!(scoped_hit.len(), 1);
        assert_eq!(scoped_hit[0].note.folder_rel, "Work");
        let scoped_miss = store.search_hybrid_in_folder("Acrylic Mica", Some("Work"), None, false, 10);
        assert!(scoped_miss.is_empty());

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

        let trashed = store.trash_note(&p1).expect("trash");
        assert!(trashed.exists());
        assert_eq!(store.list_notes(true, None, 20).len(), 1);
        let restored = store.restore_note(&trashed).expect("restore");
        assert!(restored.exists());
        assert_eq!(store.list_notes(true, None, 20).len(), 0);

        // Single-note permanent delete inside Trash refuses live notes & leaves sibling trashed notes alone
        assert!(store.delete_trashed_note(&restored).is_err());
        let throwaway = store.create_note("Delete Only Me", "bye", None, CardColor::None, &[]).expect("throwaway");
        let trashed_a = store.trash_note(&throwaway).expect("trash a");
        let extra = store.create_note("Keep Trashed", "stay", None, CardColor::None, &[]).expect("extra");
        let trashed_b = store.trash_note(&extra).expect("trash b");
        store.delete_trashed_note(&trashed_a).expect("delete single trashed");
        assert!(!trashed_a.exists());
        assert!(trashed_b.exists());
        assert_eq!(store.list_notes(true, None, 20).len(), 1);
        store.delete_trashed_note(&trashed_b).expect("cleanup b");

        // Custom templates discovery in <vault>/Templates/*.md
        let tpl_dir = vault_dir.join("Templates");
        fs::create_dir_all(&tpl_dir).expect("tpl dir");
        fs::write(tpl_dir.join("Weekly Review.md"), "# {{title}}\n{{date}}\n").expect("write tpl");
        let templates = store.list_templates();
        assert_eq!(templates.len(), 1);
        assert_eq!(templates[0].0, "Weekly Review");

        // Daily note creation + unfinished task rollover + idempotency
        let daily_dir = vault_dir.join("Daily");
        fs::create_dir_all(&daily_dir).expect("daily dir");
        fs::write(
            daily_dir.join("2027-01-01.md"),
            "# 2027-01-01\n\n## Tasks\n- [ ] Carry me\n- [x] Finished\n",
        )
        .expect("write prev daily");
        let (today_path, created, rolled) = store.open_or_create_daily_note("2027-01-02").expect("daily");
        assert!(created);
        assert_eq!(rolled, 1);
        let today_txt = fs::read_to_string(&today_path).expect("read today");
        assert!(today_txt.contains("- [ ] Carry me"));
        assert!(!today_txt.contains("Finished"));
        let (_, added_again) = store.rollover_tasks_to_today("2027-01-02").expect("rollover again");
        assert_eq!(added_again, 0);

        // Exact completed-task dedup & fence-aware ## Tasks insertion
        let custom_today = "# 2027-01-02\n\n```\n## Tasks\n```\n\n## Tasks\n- [X] Carry me\n- [ ] Buy milk chocolate\n";
        let miss = store.missing_rollover_tasks("2027-01-02", custom_today);
        assert!(miss.is_empty());

        // Path traversal / symlink / invalid daily date protections
        let outside = root.join("outside.md");
        fs::write(&outside, "secret").expect("outside file");
        assert!(store.trash_note(&outside).is_err());
        assert!(store.open_or_create_daily_note("../../evil").is_err());

        // Backlinks indexed lookup returns clean plain-text snippets
        let backlinks = store.list_backlinks("DirectComposition", None);
        assert!(!backlinks.is_empty());
        assert_eq!(backlinks[0].title, "Rust Engine Design");
        assert!(!backlinks[0].snippet.contains("[["));

        // Pinned / Trash search isolation
        let trash_hits = store.search_hybrid_filtered("Benchmark", None, false, true, false, None, 20);
        assert!(trash_hits.is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
