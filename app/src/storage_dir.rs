use std::fs;
use std::path::{Path, PathBuf};

use slate_core::{path_hash_hex, Json};

/// Stores settings, session state, and SafetyLog recovery journals under
/// `%LOCALAPPDATA%\Slate\` so user folders stay spotless.
#[derive(Clone, Debug)]
pub struct AppPaths {
    pub root: PathBuf,
    pub recovery_dir: PathBuf,
    pub settings_file: PathBuf,
    pub session_file: PathBuf,
    pub vault_db_file: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Self {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir());
        let root = base.join("Slate");
        let recovery_dir = root.join("recovery");
        let settings_file = root.join("settings.json");
        let session_file = root.join("session.json");
        let vault_db_file = root.join("vault-index.db");
        let _ = fs::create_dir_all(&recovery_dir);
        Self {
            root,
            recovery_dir,
            settings_file,
            session_file,
            vault_db_file,
        }
    }

    pub fn resolve_vault_dir(&self, settings: &AppSettings) -> PathBuf {
        if let Some(env_dir) = std::env::var_os("SLATE_VAULT_DIR") {
            let p = PathBuf::from(env_dir);
            if !p.as_os_str().is_empty() {
                return p;
            }
        }
        if let Some(ref dir) = settings.vault_dir {
            if !dir.trim().is_empty() {
                return PathBuf::from(dir);
            }
        }
        if let Some(home) = std::env::var_os("USERPROFILE") {
            let docs = PathBuf::from(home).join("Documents");
            if docs.exists() {
                return docs.join("Slate Notes");
            }
        }
        self.root.join("Notes")
    }

    pub fn recovery_path_for_id(&self, doc_id: &str) -> PathBuf {
        self.recovery_dir.join(format!("{doc_id}.slog"))
    }

    pub fn doc_id_for_path(path: &Path) -> String {
        let norm = path.to_string_lossy().to_lowercase();
        format!("f-{}", path_hash_hex(&norm))
    }

    pub fn new_untitled_id(counter: u64) -> String {
        let pid = std::process::id();
        let ts = slate_core::history_tree::now_ms();
        format!("u-{}-{counter}", path_hash_hex(&format!("{pid}-{ts}-{counter}")))
    }

    pub fn list_recovery_files(&self) -> Vec<(String, PathBuf)> {
        let mut out = Vec::new();
        if let Ok(rd) = fs::read_dir(&self.recovery_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.extension().and_then(|s| s.to_str()) == Some("slog") {
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                        out.push((stem.to_owned(), p));
                    }
                }
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }
}

#[derive(Clone, Debug)]
pub struct AppSettings {
    pub theme: String,
    pub font_size: f32,
    pub word_wrap: bool,
    pub line_numbers: bool,
    pub markdown_tint: bool,
    pub clean_markdown: bool,
    pub tab_size: usize,
    pub use_spaces: bool,
    pub win_width: i32,
    pub win_height: i32,
    pub win_x: Option<i32>,
    pub win_y: Option<i32>,
    pub maximized: bool,
    pub vault_dir: Option<String>,
    pub vault_open: bool,
    pub vertical_tabs: bool,
    pub vtabs_pinned: bool,
    pub page_style: String,
    pub sheet_tint: String,
    pub line_spacing: f32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "paper".to_owned(),
            font_size: 16.0,
            word_wrap: true,
            line_numbers: false,
            markdown_tint: true,
            clean_markdown: true,
            tab_size: 4,
            use_spaces: true,
            win_width: 1440,
            win_height: 900,
            win_x: None,
            win_y: None,
            maximized: false,
            vault_dir: None,
            vault_open: true,
            vertical_tabs: false,
            vtabs_pinned: false,
            page_style: "blank".to_owned(),
            sheet_tint: "default".to_owned(),
            line_spacing: 1.0,
        }
    }
}

impl AppSettings {
    pub fn load(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(v) = Json::parse(&raw) else {
            return Self::default();
        };
        let mut s = Self::default();
        if let Some(t) = v.get("theme").and_then(|x| x.as_str()) {
            s.theme = t.to_owned();
        }
        if let Some(fs) = v.get("font_size").and_then(|x| match x {
            Json::Num(f) => Some(*f as f32),
            Json::Int(n) => Some(*n as f32),
            _ => None,
        }) {
            s.font_size = fs.clamp(9.0, 42.0);
        }
        if let Some(b) = v.get("word_wrap").and_then(|x| x.as_bool()) {
            s.word_wrap = b;
        }
        if let Some(b) = v.get("line_numbers").and_then(|x| x.as_bool()) {
            s.line_numbers = b;
        }
        if let Some(b) = v.get("markdown_tint").and_then(|x| x.as_bool()) {
            s.markdown_tint = b;
        }
        if let Some(b) = v.get("clean_markdown").and_then(|x| x.as_bool()) {
            s.clean_markdown = b;
        }
        if let Some(n) = v.get("tab_size").and_then(|x| x.as_u64()) {
            s.tab_size = (n as usize).clamp(1, 16);
        }
        if let Some(b) = v.get("use_spaces").and_then(|x| x.as_bool()) {
            s.use_spaces = b;
        }
        if let Some(n) = v.get("win_width").and_then(|x| x.as_i64()) {
            s.win_width = (n as i32).clamp(480, 7680);
        }
        if let Some(n) = v.get("win_height").and_then(|x| x.as_i64()) {
            s.win_height = (n as i32).clamp(320, 4320);
        }
        if let Some(n) = v.get("win_x").and_then(|x| x.as_i64()) {
            s.win_x = Some(n as i32);
        }
        if let Some(n) = v.get("win_y").and_then(|x| x.as_i64()) {
            s.win_y = Some(n as i32);
        }
        if let Some(b) = v.get("maximized").and_then(|x| x.as_bool()) {
            s.maximized = b;
        }
        if let Some(d) = v.get("vault_dir").and_then(|x| x.as_str()) {
            if !d.trim().is_empty() {
                s.vault_dir = Some(d.to_owned());
            }
        }
        if let Some(b) = v.get("vault_open").and_then(|x| x.as_bool()) {
            s.vault_open = b;
        }
        if let Some(b) = v.get("vertical_tabs").and_then(|x| x.as_bool()) {
            s.vertical_tabs = b;
        }
        if let Some(b) = v.get("vtabs_pinned").and_then(|x| x.as_bool()) {
            s.vtabs_pinned = b;
        }
        if let Some(ps) = v.get("page_style").and_then(|x| x.as_str()) {
            s.page_style = ps.to_owned();
        }
        if let Some(st) = v.get("sheet_tint").and_then(|x| x.as_str()) {
            s.sheet_tint = st.to_owned();
        }
        if let Some(ls) = v.get("line_spacing").and_then(|x| match x {
            Json::Num(f) => Some(*f as f32),
            Json::Int(n) => Some(*n as f32),
            _ => None,
        }) {
            s.line_spacing = ls.clamp(0.80, 1.45);
        }
        s
    }

    pub fn save(&self, path: &Path) {
        let mut m = Json::obj();
        m.insert("theme".into(), Json::Str(self.theme.clone()));
        m.insert("font_size".into(), Json::Num(self.font_size as f64));
        m.insert("word_wrap".into(), Json::Bool(self.word_wrap));
        m.insert("line_numbers".into(), Json::Bool(self.line_numbers));
        m.insert("markdown_tint".into(), Json::Bool(self.markdown_tint));
        m.insert("clean_markdown".into(), Json::Bool(self.clean_markdown));
        m.insert("tab_size".into(), Json::Int(self.tab_size as i64));
        m.insert("use_spaces".into(), Json::Bool(self.use_spaces));
        m.insert("win_width".into(), Json::Int(self.win_width as i64));
        m.insert("win_height".into(), Json::Int(self.win_height as i64));
        if let Some(x) = self.win_x {
            m.insert("win_x".into(), Json::Int(x as i64));
        }
        if let Some(y) = self.win_y {
            m.insert("win_y".into(), Json::Int(y as i64));
        }
        m.insert("maximized".into(), Json::Bool(self.maximized));
        if let Some(ref d) = self.vault_dir {
            m.insert("vault_dir".into(), Json::Str(d.clone()));
        }
        m.insert("page_style".into(), Json::Str(self.page_style.clone()));
        m.insert("sheet_tint".into(), Json::Str(self.sheet_tint.clone()));
        m.insert("line_spacing".into(), Json::Num(self.line_spacing as f64));
        m.insert("vault_open".into(), Json::Bool(self.vault_open));
        m.insert("vertical_tabs".into(), Json::Bool(self.vertical_tabs));
        m.insert("vtabs_pinned".into(), Json::Bool(self.vtabs_pinned));
        let text = Json::Obj(m).to_json_string();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, text.as_bytes()).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
    }
}

#[derive(Clone, Debug)]
pub struct SessionTab {
    pub doc_id: String,
    pub path: Option<String>,
    pub cursor: usize,
    pub scroll_line: f64,
    pub scroll_px: f64,
    pub view_source: bool,
    pub dirty: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SessionState {
    pub active_index: usize,
    pub split_mode: u8,
    pub split_tab: Option<usize>,
    pub split_ratio: f32,
    pub tabs: Vec<SessionTab>,
}

impl SessionState {
    pub fn load(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self { split_ratio: 0.5, ..Self::default() };
        };
        let Ok(v) = Json::parse(&raw) else {
            return Self { split_ratio: 0.5, ..Self::default() };
        };
        let active_index = v
            .get("active")
            .and_then(|x| x.as_u64())
            .unwrap_or(0) as usize;
        let split_mode = v.get("split_mode").and_then(|x| x.as_u64()).unwrap_or(0) as u8;
        let split_tab = v.get("split_tab").and_then(|x| x.as_u64()).map(|n| n as usize);
        let split_ratio = v
            .get("split_ratio")
            .and_then(|x| match x {
                Json::Num(f) => Some(*f as f32),
                Json::Int(n) => Some(*n as f32),
                _ => None,
            })
            .unwrap_or(0.5)
            .clamp(0.25, 0.75);
        let mut tabs = Vec::new();
        if let Some(Json::Arr(items)) = v.get("tabs") {
            for item in items {
                let doc_id = item
                    .get("id")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_owned();
                if doc_id.is_empty() {
                    continue;
                }
                let path = item
                    .get("path")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_owned());
                let cursor = item.get("cursor").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
                let scroll_line = item
                    .get("scroll")
                    .and_then(|x| match x {
                        Json::Num(f) => Some(*f),
                        Json::Int(n) => Some(*n as f64),
                        _ => None,
                    })
                    .unwrap_or(0.0);
                let scroll_px = item
                    .get("scroll_px")
                    .and_then(|x| match x {
                        Json::Num(f) => Some(*f),
                        Json::Int(n) => Some(*n as f64),
                        _ => None,
                    })
                    .unwrap_or(0.0);
                let view_source = item.get("view_source").and_then(|x| x.as_bool()).unwrap_or(false);
                let dirty = item.get("dirty").and_then(|x| x.as_bool()).unwrap_or(false);
                tabs.push(SessionTab {
                    doc_id,
                    path,
                    cursor,
                    scroll_line,
                    scroll_px,
                    view_source,
                    dirty,
                });
            }
        }
        Self {
            active_index,
            split_mode,
            split_tab,
            split_ratio,
            tabs,
        }
    }

    pub fn save(&self, path: &Path) {
        let mut arr = Vec::with_capacity(self.tabs.len());
        for t in &self.tabs {
            let mut m = Json::obj();
            m.insert("id".into(), Json::Str(t.doc_id.clone()));
            if let Some(p) = &t.path {
                m.insert("path".into(), Json::Str(p.clone()));
            }
            m.insert("cursor".into(), Json::Int(t.cursor as i64));
            m.insert("scroll".into(), Json::Num(t.scroll_line));
            m.insert("scroll_px".into(), Json::Num(t.scroll_px));
            m.insert("view_source".into(), Json::Bool(t.view_source));
            m.insert("dirty".into(), Json::Bool(t.dirty));
            arr.push(Json::Obj(m));
        }
        let mut root = Json::obj();
        root.insert("active".into(), Json::Int(self.active_index as i64));
        root.insert("split_mode".into(), Json::Int(self.split_mode as i64));
        if let Some(st) = self.split_tab {
            root.insert("split_tab".into(), Json::Int(st as i64));
        }
        root.insert("split_ratio".into(), Json::Num(self.split_ratio as f64));
        root.insert("tabs".into(), Json::Arr(arr));
        let text = Json::Obj(root).to_json_string();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, text.as_bytes()).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_vtabs_pinned() {
        let dir = std::env::temp_dir().join(format!("slate_settings_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("settings.json");

        let def = AppSettings::default();
        assert!(!def.vtabs_pinned);

        let mut mod_s = def;
        mod_s.vertical_tabs = true;
        mod_s.vtabs_pinned = true;
        mod_s.save(&file);

        let loaded = AppSettings::load(&file);
        assert!(loaded.vertical_tabs);
        assert!(loaded.vtabs_pinned);
        let _ = fs::remove_dir_all(&dir);
    }
}
