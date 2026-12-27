use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::json_mini::Json;
use crate::rich_doc::clean_markdown_text;
use crate::text_engine::TextEngine;
use crate::vault_meta::{parse_note_metadata, set_frontmatter_field, toggle_task_line};
use crate::vector_search::{cosine_i8, embed_text_128, reciprocal_rank_fusion, VEC_DIM};

const MAX_SCAN_FILE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct VaultFolderInfo {
    pub rel_path: String,
    pub name: String,
    pub depth: usize,
    pub note_count: usize,
}

#[derive(Clone, Debug)]
pub struct VaultNoteInfo {
    pub rel_path: String,
    pub abs_path: String,
    pub folder_rel: String,
    pub title: String,
    pub excerpt: String,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub pinned: bool,
    pub trashed: bool,
    pub encrypted: bool,
    pub first_image: Option<String>,
    pub word_count: usize,
    pub reading_mins: usize,
    pub open_tasks: usize,
    pub total_tasks: usize,
    pub mtime_ms: u64,
    pub vec: [i8; VEC_DIM],
}

#[derive(Clone, Debug)]
pub struct VaultTaskInfo {
    pub note_rel: String,
    pub note_abs: String,
    pub note_title: String,
    pub line_num: usize,
    pub done: bool,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct VaultSnapshot {
    pub folders: Vec<VaultFolderInfo>,
    pub notes: Vec<VaultNoteInfo>,
    pub tags: Vec<(String, usize)>,
    pub tasks: Vec<VaultTaskInfo>,
}

fn rel_slash(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn mtime_millis(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => ' ',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "Untitled".to_owned()
    } else {
        trimmed.chars().take(80).collect()
    }
}

pub fn save_file_atomic(path: &Path, content: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("note");
    let pid = std::process::id();
    let tmp = parent.join(format!(".{fname}.{pid}.slate-tmp"));
    let write_res = (|| -> Result<(), String> {
        let mut f = fs::File::create(&tmp).map_err(|e| format!("create temp failed: {e}"))?;
        f.write_all(content.as_bytes())
            .map_err(|e| format!("write failed: {e}"))?;
        let _ = f.sync_all();
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    fs::rename(&tmp, path)
        .or_else(|_| {
            let _ = fs::remove_file(path);
            fs::rename(&tmp, path).map_err(|e| format!("atomic rename failed: {e}"))
        })
        .map_err(|e| {
            let _ = fs::remove_file(&tmp);
            e
        })
}

pub fn seed_welcome_vault(vault_root: &Path) -> Result<(), String> {
    fs::create_dir_all(vault_root).map_err(|e| format!("create vault root failed: {e}"))?;
    let work = vault_root.join("Work");
    let personal = vault_root.join("Personal");
    fs::create_dir_all(&work).map_err(|e| format!("{e}"))?;
    fs::create_dir_all(&personal).map_err(|e| format!("{e}"))?;
    let assets = vault_root.join("assets");
    let _ = fs::create_dir_all(&assets);

    let has_md = fs::read_dir(vault_root)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .any(|e| {
            e.path().extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("md")).unwrap_or(false)
        });
    if has_md {
        return Ok(());
    }

    let welcome = "---\npinned: true\ntags: [welcome, guide]\n---\n\n# Welcome to Slate\n\nSlate stores your notes as ==plain UTF-8 Markdown files== inside real folders — identical on **Windows** and **Android**.\n\n> [!TIP] Try resizing images, drawing freehand sketches, recording voice memos, or exporting multi-page PDFs from Share.\n\n## Highlights\n| Feature | Windows | Android |\n| --- | --- | --- |\n| Shared Core | `slate-core` | `slate-core` JNI |\n| Themes | Paper, Sepia, Graphite, OLED | Identical |\n| Format | `.md` + `assets/` | Identical |\n\n## Quick Checklist\n1. Create a folder or note from the sidebar\n2. Type `/` for tables, checklists, callouts, and templates\n3. Sync your vault folder between Android & Windows freely\n\n- [ ] Tap to check off a task\n- [ ] Open [[Personal/Reading List]]\n";
    let _ = save_file_atomic(&vault_root.join("Welcome to Slate.md"), welcome);

    let reading = "---\ntags: [reading]\n---\n\n# Reading List\n\nQuiet notes and articles worth revisiting.\n\n- [ ] The Design of Everyday Things\n- [ ] Working in Public\n";
    let _ = save_file_atomic(&personal.join("Reading List.md"), reading);

    let brief = "---\ntags: [work, planning]\n---\n\n# Project Brief\n\n> [!NOTE] Shared Rust engine keeps Windows and Android in sync.\n\n## Milestones\n| Phase | Status | Target |\n| --- | --- | --- |\n| Core Engine | Ready | Done |\n| Android App | Active | Now |\n\n- [x] Move themes, parser, and templates into `slate-core`\n- [ ] Review PDF export layout\n";
    let _ = save_file_atomic(&work.join("Project Brief.md"), brief);
    Ok(())
}

fn scan_dir(
    root: &Path,
    dir: &Path,
    is_trash_dir: bool,
    folders: &mut Vec<VaultFolderInfo>,
    notes: &mut Vec<VaultNoteInfo>,
    tasks: &mut Vec<VaultTaskInfo>,
    tag_counts: &mut BTreeMap<String, usize>,
) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') && name != ".trash" {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            if !is_trash_dir && name.eq_ignore_ascii_case("assets") {
                continue;
            }
            if name == ".trash" {
                scan_dir(root, &path, true, folders, notes, tasks, tag_counts);
                continue;
            }
            if !is_trash_dir {
                let rel = rel_slash(root, &path);
                let depth = rel.matches('/').count();
                folders.push(VaultFolderInfo {
                    rel_path: rel,
                    name,
                    depth,
                    note_count: 0,
                });
            }
            scan_dir(root, &path, is_trash_dir, folders, notes, tasks, tag_counts);
            continue;
        }

        let is_md = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown") || e.eq_ignore_ascii_case("txt"))
            .unwrap_or(false);
        if !is_md || meta.len() > MAX_SCAN_FILE_BYTES {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else { continue };
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Untitled");
        let parsed = parse_note_metadata(&raw, stem);
        let rel = rel_slash(root, &path);
        let folder_rel = if is_trash_dir {
            String::new()
        } else {
            path.parent()
                .map(|p| if p == root { String::new() } else { rel_slash(root, p) })
                .unwrap_or_default()
        };
        let trashed = is_trash_dir || parsed.trashed;
        let first_image = parsed
            .images
            .first()
            .map(|t| resolve_note_asset(Some(&path), root, t).to_string_lossy().into_owned());
        let excerpt = clean_markdown_text(&parsed.excerpt, false);
        let open_tasks = parsed.tasks.iter().filter(|t| !t.done).count();
        let total_tasks = parsed.tasks.len();

        if !trashed {
            for tg in &parsed.tags {
                *tag_counts.entry(tg.clone()).or_insert(0) += 1;
            }
            for tk in &parsed.tasks {
                tasks.push(VaultTaskInfo {
                    note_rel: rel.clone(),
                    note_abs: path.to_string_lossy().into_owned(),
                    note_title: parsed.title.clone(),
                    line_num: tk.line_num,
                    done: tk.done,
                    text: clean_markdown_text(&tk.text, false),
                });
            }
        }

        let tag_joined = parsed.tags.join(" ");
        let vec = embed_text_128(&parsed.title, &tag_joined, &parsed.body);
        notes.push(VaultNoteInfo {
            rel_path: rel,
            abs_path: path.to_string_lossy().into_owned(),
            folder_rel,
            title: parsed.title,
            excerpt,
            tags: parsed.tags,
            links: parsed.links,
            pinned: parsed.pinned && !trashed,
            trashed,
            encrypted: parsed.encrypted,
            first_image,
            word_count: parsed.word_count,
            reading_mins: parsed.reading_mins,
            open_tasks,
            total_tasks,
            mtime_ms: mtime_millis(&meta),
            vec,
        });
    }
}

pub fn scan_vault(vault_root: &Path) -> VaultSnapshot {
    let _ = fs::create_dir_all(vault_root);
    let mut folders = Vec::new();
    let mut notes = Vec::new();
    let mut tasks = Vec::new();
    let mut tag_counts: BTreeMap<String, usize> = BTreeMap::new();
    scan_dir(vault_root, vault_root, false, &mut folders, &mut notes, &mut tasks, &mut tag_counts);

    for f in &mut folders {
        f.note_count = notes
            .iter()
            .filter(|n| !n.trashed && n.folder_rel == f.rel_path)
            .count();
    }
    folders.sort_by(|a, b| a.rel_path.to_ascii_lowercase().cmp(&b.rel_path.to_ascii_lowercase()));
    notes.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.mtime_ms.cmp(&a.mtime_ms))
    });
    tasks.sort_by(|a, b| a.done.cmp(&b.done).then_with(|| a.note_title.cmp(&b.note_title)));
    let mut tags: Vec<(String, usize)> = tag_counts.into_iter().collect();
    tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    VaultSnapshot {
        folders,
        notes,
        tags,
        tasks,
    }
}

/// Hybrid lexical + AVX2/scalar semantic RRF search identical to Windows Slate.
pub fn filter_notes<'a>(
    snap: &'a VaultSnapshot,
    view: &str,
    folder_rel: &str,
    tag_filter: &str,
    query: &str,
) -> Vec<&'a VaultNoteInfo> {
    let q_trim = query.trim();
    let q_low = q_trim.to_ascii_lowercase();
    let base: Vec<&VaultNoteInfo> = snap
        .notes
        .iter()
        .filter(|n| match view {
            "trash" => n.trashed,
            "pinned" => !n.trashed && n.pinned,
            "locked" => !n.trashed && n.encrypted,
            "folder" => {
                !n.trashed
                    && (n.folder_rel == folder_rel
                        || (!folder_rel.is_empty()
                            && n.folder_rel.starts_with(&format!("{folder_rel}/"))))
            }
            _ => !n.trashed,
        })
        .filter(|n| {
            tag_filter.is_empty() || n.tags.iter().any(|t| t.eq_ignore_ascii_case(tag_filter))
        })
        .collect();

    if q_trim.is_empty() {
        return base;
    }

    let lex_hits: Vec<String> = base
        .iter()
        .filter(|n| {
            n.title.to_ascii_lowercase().contains(&q_low)
                || n.excerpt.to_ascii_lowercase().contains(&q_low)
                || n.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q_low))
                || n.rel_path.to_ascii_lowercase().contains(&q_low)
        })
        .map(|n| n.rel_path.clone())
        .collect();

    let q_vec = embed_text_128(q_trim, q_trim, q_trim);
    let mut sem_scored: Vec<(f32, &str)> = base
        .iter()
        .map(|n| (cosine_i8(&q_vec, &n.vec), n.rel_path.as_str()))
        .filter(|&(sc, _)| sc > 0.14)
        .collect();
    sem_scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let sem_refs: Vec<&str> = sem_scored.iter().take(40).map(|x| x.1).collect();
    let lex_refs: Vec<&str> = lex_hits.iter().map(|s| s.as_str()).collect();
    let fused = reciprocal_rank_fusion(&lex_refs, &sem_refs, 60.0);

    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (id, _) in fused {
        if seen.insert(id) {
            if let Some(note) = base.iter().find(|n| n.rel_path == id) {
                out.push(*note);
            }
        }
    }
    out
}

/// Validates and normalizes a vault-relative subpath, rejecting `..`, drive prefixes,
/// UNC/root prefixes, and control characters.
pub fn sanitize_vault_rel(rel: &str, allow_empty: bool) -> Result<String, String> {
    let normalized = rel.trim().replace('\\', "/");
    let trimmed = normalized.trim_matches('/');
    if trimmed.is_empty() {
        return if allow_empty {
            Ok(String::new())
        } else {
            Err("empty relative path".to_owned())
        };
    }
    if normalized.starts_with("//") || normalized.contains(':') {
        return Err("invalid path prefix".to_owned());
    }
    let mut parts = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err("path traversal is not allowed".to_owned());
        }
        if seg.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*')) {
            return Err("invalid path character".to_owned());
        }
        parts.push(seg);
    }
    Ok(parts.join("/"))
}

fn canonicalize_best_effort(path: &Path) -> Result<PathBuf, String> {
    let abs = if path.is_relative() {
        std::env::current_dir()
            .map_err(|e| format!("cwd failed: {e}"))?
            .join(path)
    } else {
        path.to_path_buf()
    };
    let mut existing = abs;
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name().map(|n| n.to_os_string()) else {
            return Err("path outside vault".to_owned());
        };
        if name == "." || name == ".." {
            return Err("path traversal is not allowed".to_owned());
        }
        tail.push(name);
        if !existing.pop() {
            return Err("path outside vault".to_owned());
        }
    }
    let mut resolved = fs::canonicalize(&existing).map_err(|e| format!("canonicalize failed: {e}"))?;
    for seg in tail.into_iter().rev() {
        resolved.push(seg);
    }
    Ok(resolved)
}

/// Ensures `candidate` (whether existing or to-be-created) resolves inside `vault_root`
/// after canonicalizing existing path components (defeating symlink/junction/.. escapes).
pub fn verify_inside_vault(vault_root: &Path, candidate: &Path) -> Result<PathBuf, String> {
    let canon_root = canonicalize_best_effort(vault_root)?;
    let canon_cand = canonicalize_best_effort(candidate)?;
    let rel = canon_cand
        .strip_prefix(&canon_root)
        .map_err(|_| "path escapes vault root".to_owned())?;
    if rel.as_os_str().is_empty() {
        Ok(vault_root.to_path_buf())
    } else {
        Ok(vault_root.join(rel))
    }
}

pub fn create_note_file(
    vault_root: &Path,
    folder_rel: &str,
    title: &str,
    body: &str,
) -> Result<PathBuf, String> {
    let clean_rel = sanitize_vault_rel(folder_rel, true)?;
    let dir = if clean_rel.is_empty() {
        vault_root.to_path_buf()
    } else {
        let first = clean_rel.split('/').next().unwrap_or("");
        if first.eq_ignore_ascii_case(".trash") || first.eq_ignore_ascii_case("assets") {
            return Err("cannot create notes inside reserved folder".to_owned());
        }
        vault_root.join(clean_rel.replace('/', std::path::MAIN_SEPARATOR_STR))
    };
    let dir = verify_inside_vault(vault_root, &dir)?;
    fs::create_dir_all(&dir).map_err(|e| format!("create dir failed: {e}"))?;
    let base = sanitize_filename(title);
    let mut cand = dir.join(format!("{base}.md"));
    let mut n = 2usize;
    while cand.exists() {
        cand = dir.join(format!("{base} {n}.md"));
        n += 1;
    }
    let content = if body.is_empty() {
        format!("# {base}\n\n")
    } else {
        body.to_owned()
    };
    save_file_atomic(&cand, &content)?;
    Ok(cand)
}

pub fn create_folder_rel(vault_root: &Path, parent_rel: &str, name: &str) -> Result<String, String> {
    let parent_clean = sanitize_vault_rel(parent_rel, true)?;
    let parent_top = parent_clean.split('/').next().unwrap_or("");
    if parent_top.eq_ignore_ascii_case(".trash") || parent_top.eq_ignore_ascii_case("assets") {
        return Err("reserved folder name".to_owned());
    }
    let raw_trim = name.trim();
    let clean = sanitize_filename(raw_trim);
    if raw_trim.eq_ignore_ascii_case(".trash")
        || raw_trim.eq_ignore_ascii_case("assets")
        || clean.eq_ignore_ascii_case(".trash")
        || clean.eq_ignore_ascii_case("assets")
    {
        return Err("reserved folder name".to_owned());
    }
    let dir = if parent_clean.is_empty() {
        vault_root.join(&clean)
    } else {
        vault_root
            .join(parent_clean.replace('/', std::path::MAIN_SEPARATOR_STR))
            .join(&clean)
    };
    let dir = verify_inside_vault(vault_root, &dir)?;
    fs::create_dir_all(&dir).map_err(|e| format!("create folder failed: {e}"))?;
    Ok(if parent_clean.is_empty() {
        clean
    } else {
        format!("{parent_clean}/{clean}")
    })
}

pub fn rename_folder_rel(vault_root: &Path, old_rel: &str, new_name: &str) -> Result<String, String> {
    let old_clean = sanitize_vault_rel(old_rel, false)?;
    let top = old_clean.split('/').next().unwrap_or("");
    if top.eq_ignore_ascii_case(".trash") || top.eq_ignore_ascii_case("assets") {
        return Err("cannot rename reserved folder".to_owned());
    }
    let old_path = verify_inside_vault(
        vault_root,
        &vault_root.join(old_clean.replace('/', std::path::MAIN_SEPARATOR_STR)),
    )?;
    let parent = old_path.parent().unwrap_or(vault_root);
    let new_trim = new_name.trim();
    let clean_new = sanitize_filename(new_trim);
    if new_trim.eq_ignore_ascii_case(".trash")
        || new_trim.eq_ignore_ascii_case("assets")
        || clean_new.eq_ignore_ascii_case(".trash")
        || clean_new.eq_ignore_ascii_case("assets")
    {
        return Err("reserved folder name".to_owned());
    }
    let new_path = verify_inside_vault(vault_root, &parent.join(&clean_new))?;
    if new_path.exists() && new_path != old_path {
        return Err("A folder with that name already exists".to_owned());
    }
    fs::rename(&old_path, &new_path).map_err(|e| format!("rename folder failed: {e}"))?;
    Ok(match old_clean.rsplit_once('/') {
        Some((p, _)) => format!("{p}/{clean_new}"),
        None => clean_new,
    })
}

pub fn delete_folder_rel(vault_root: &Path, folder_rel: &str) -> Result<String, String> {
    let clean = sanitize_vault_rel(folder_rel, false)?;
    let top = clean.split('/').next().unwrap_or("");
    if top.eq_ignore_ascii_case(".trash") || top.eq_ignore_ascii_case("assets") {
        return Err("cannot delete reserved folder".to_owned());
    }
    let src = verify_inside_vault(
        vault_root,
        &vault_root.join(clean.replace('/', std::path::MAIN_SEPARATOR_STR)),
    )?;
    if !src.is_dir() {
        return Err("folder not found".to_owned());
    }
    let trash = vault_root.join(".trash");
    fs::create_dir_all(&trash).map_err(|e| format!("{e}"))?;
    let name = src.file_name().ok_or_else(|| "invalid folder".to_owned())?;
    let base_name = name.to_string_lossy();
    let mut dst = trash.join(name);
    let mut n = 2usize;
    while dst.exists() {
        dst = trash.join(format!("{base_name} {n}"));
        n += 1;
    }
    fs::rename(&src, &dst).map_err(|e| format!("delete folder failed: {e}"))?;
    Ok(dst.to_string_lossy().into_owned())
}

pub fn move_note_to_folder(
    vault_root: &Path,
    note_path: &Path,
    folder_rel: &str,
) -> Result<PathBuf, String> {
    let src = verify_inside_vault(vault_root, note_path)?;
    let clean_rel = sanitize_vault_rel(folder_rel, true)?;
    let dir = if clean_rel.is_empty() {
        vault_root.to_path_buf()
    } else {
        let top = clean_rel.split('/').next().unwrap_or("");
        if top.eq_ignore_ascii_case(".trash") || top.eq_ignore_ascii_case("assets") {
            return Err("cannot move notes into reserved folder".to_owned());
        }
        vault_root.join(clean_rel.replace('/', std::path::MAIN_SEPARATOR_STR))
    };
    let dir = verify_inside_vault(vault_root, &dir)?;
    fs::create_dir_all(&dir).map_err(|e| format!("{e}"))?;
    let fname = src.file_name().ok_or_else(|| "invalid note name".to_owned())?;
    let mut dst = dir.join(fname);
    if dst == src {
        return Ok(dst);
    }
    if dst.exists() {
        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("note");
        let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("md");
        let mut n = 2usize;
        loop {
            dst = dir.join(format!("{stem} {n}.{ext}"));
            if !dst.exists() {
                break;
            }
            n += 1;
        }
    }
    fs::rename(&src, &dst).map_err(|e| format!("move note failed: {e}"))?;
    Ok(dst)
}

pub fn trash_note_file(vault_root: &Path, note_path: &Path) -> Result<PathBuf, String> {
    let src = verify_inside_vault(vault_root, note_path)?;
    let trash = vault_root.join(".trash");
    fs::create_dir_all(&trash).map_err(|e| format!("{e}"))?;
    let fname = src.file_name().ok_or_else(|| "invalid note name".to_owned())?;
    let mut dst = trash.join(fname);
    let mut n = 2usize;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("note");
    let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("md");
    while dst.exists() {
        dst = trash.join(format!("{stem} {n}.{ext}"));
        n += 1;
    }
    fs::rename(&src, &dst).map_err(|e| format!("trash failed: {e}"))?;
    Ok(dst)
}

pub fn restore_note_file(vault_root: &Path, note_path: &Path) -> Result<PathBuf, String> {
    let src = verify_inside_vault(vault_root, note_path)?;
    let fname = src.file_name().ok_or_else(|| "invalid note name".to_owned())?;
    let mut dst = vault_root.join(fname);
    let mut n = 2usize;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("note");
    let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("md");
    while dst.exists() {
        dst = vault_root.join(format!("{stem} {n}.{ext}"));
        n += 1;
    }
    fs::rename(&src, &dst).map_err(|e| format!("restore failed: {e}"))?;
    Ok(dst)
}

pub fn empty_trash_dir(vault_root: &Path) -> Result<usize, String> {
    let trash = vault_root.join(".trash");
    if !trash.exists() {
        return Ok(0);
    }
    let mut count = 0usize;
    if let Ok(entries) = fs::read_dir(&trash) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_file() {
                if fs::remove_file(&p).is_ok() {
                    count += 1;
                }
            } else if p.is_dir() && fs::remove_dir_all(&p).is_ok() {
                count += 1;
            }
        }
    }
    Ok(count)
}

pub fn toggle_task_in_file(note_path: &Path, line_num: usize) -> Result<bool, String> {
    let raw = fs::read_to_string(note_path).map_err(|e| format!("{e}"))?;
    let mut eng = TextEngine::from_text(&raw);
    let new_done = toggle_task_line(&mut eng, line_num).ok_or_else(|| "not a task line".to_owned())?;
    save_file_atomic(note_path, &eng.to_string_full())?;
    Ok(new_done)
}

pub fn set_note_meta_in_file(
    note_path: &Path,
    key: &str,
    value: Option<&str>,
) -> Result<(), String> {
    let raw = fs::read_to_string(note_path).map_err(|e| format!("{e}"))?;
    let updated = set_frontmatter_field(&raw, key, value);
    save_file_atomic(note_path, &updated)
}

pub fn resolve_note_asset(note_path: Option<&Path>, vault_root: &Path, target: &str) -> PathBuf {
    let raw = target.trim();
    if raw.is_empty() || raw.starts_with("\\\\") || raw.starts_with("//") {
        return vault_root.join(".invalid-asset");
    }
    let clean = raw.replace('/', std::path::MAIN_SEPARATOR_STR);
    let rel = Path::new(&clean);
    let has_unsafe_component = rel.components().any(|c| {
        matches!(
            c,
            std::path::Component::Prefix(_)
                | std::path::Component::RootDir
                | std::path::Component::ParentDir
        )
    });
    if has_unsafe_component {
        return vault_root.join(".invalid-asset");
    }
    if let Some(np) = note_path {
        if let Some(dir) = np.parent() {
            let cand = dir.join(rel);
            if cand.exists() {
                if let Ok(safe) = verify_inside_vault(vault_root, &cand) {
                    return safe;
                }
            }
        }
    }
    let root_cand = vault_root.join(rel);
    if root_cand.exists() {
        if let Ok(safe) = verify_inside_vault(vault_root, &root_cand) {
            return safe;
        }
    }
    if let Some(fname) = rel.file_name() {
        let assets_cand = vault_root.join("assets").join(fname);
        if let Ok(safe) = verify_inside_vault(vault_root, &assets_cand) {
            return safe;
        }
    }
    vault_root.join(".invalid-asset")
}

pub fn resolve_wikilink(snap: &VaultSnapshot, target: &str) -> Option<String> {
    let q = target.trim().to_ascii_lowercase();
    if q.is_empty() {
        return None;
    }
    snap.notes
        .iter()
        .find(|n| {
            !n.trashed
                && (n.title.to_ascii_lowercase() == q
                    || n.rel_path.trim_end_matches(".md").to_ascii_lowercase() == q
                    || n.rel_path
                        .rsplit('/')
                        .next()
                        .unwrap_or("")
                        .trim_end_matches(".md")
                        .to_ascii_lowercase()
                        == q)
        })
        .map(|n| n.abs_path.clone())
}

pub fn vault_snapshot_to_json(
    snap: &VaultSnapshot,
    view: &str,
    folder_rel: &str,
    tag_filter: &str,
    query: &str,
) -> String {
    let folders_arr: Vec<Json> = snap
        .folders
        .iter()
        .map(|f| {
            let mut o = Json::obj();
            o.insert("rel".to_owned(), Json::Str(f.rel_path.clone()));
            o.insert("name".to_owned(), Json::Str(f.name.clone()));
            o.insert("depth".to_owned(), Json::Int(f.depth as i64));
            o.insert("count".to_owned(), Json::Int(f.note_count as i64));
            Json::Obj(o)
        })
        .collect();

    let filtered = filter_notes(snap, view, folder_rel, tag_filter, query);
    let notes_arr: Vec<Json> = filtered
        .into_iter()
        .map(|n| {
            let mut o = Json::obj();
            o.insert("rel".to_owned(), Json::Str(n.rel_path.clone()));
            o.insert("abs".to_owned(), Json::Str(n.abs_path.clone()));
            o.insert("folder".to_owned(), Json::Str(n.folder_rel.clone()));
            o.insert("title".to_owned(), Json::Str(n.title.clone()));
            o.insert("excerpt".to_owned(), Json::Str(n.excerpt.clone()));
            o.insert("pinned".to_owned(), Json::Bool(n.pinned));
            o.insert("trashed".to_owned(), Json::Bool(n.trashed));
            o.insert("encrypted".to_owned(), Json::Bool(n.encrypted));
            if let Some(ref img) = n.first_image {
                o.insert("firstImage".to_owned(), Json::Str(img.clone()));
            }
            o.insert("words".to_owned(), Json::Int(n.word_count as i64));
            o.insert("mins".to_owned(), Json::Int(n.reading_mins as i64));
            o.insert("openTasks".to_owned(), Json::Int(n.open_tasks as i64));
            o.insert("totalTasks".to_owned(), Json::Int(n.total_tasks as i64));
            o.insert("mtime".to_owned(), Json::Int(n.mtime_ms as i64));
            o.insert(
                "tags".to_owned(),
                Json::Arr(n.tags.iter().map(|t| Json::Str(t.clone())).collect()),
            );
            Json::Obj(o)
        })
        .collect();

    let tags_arr: Vec<Json> = snap
        .tags
        .iter()
        .map(|(t, cnt)| {
            let mut o = Json::obj();
            o.insert("tag".to_owned(), Json::Str(t.clone()));
            o.insert("count".to_owned(), Json::Int(*cnt as i64));
            Json::Obj(o)
        })
        .collect();

    let tasks_arr: Vec<Json> = snap
        .tasks
        .iter()
        .map(|t| {
            let mut o = Json::obj();
            o.insert("noteRel".to_owned(), Json::Str(t.note_rel.clone()));
            o.insert("noteAbs".to_owned(), Json::Str(t.note_abs.clone()));
            o.insert("noteTitle".to_owned(), Json::Str(t.note_title.clone()));
            o.insert("line".to_owned(), Json::Int(t.line_num as i64));
            o.insert("done".to_owned(), Json::Bool(t.done));
            o.insert("text".to_owned(), Json::Str(t.text.clone()));
            Json::Obj(o)
        })
        .collect();

    let mut root = Json::obj();
    root.insert("folders".to_owned(), Json::Arr(folders_arr));
    root.insert("notes".to_owned(), Json::Arr(notes_arr));
    root.insert("tags".to_owned(), Json::Arr(tags_arr));
    root.insert("tasks".to_owned(), Json::Arr(tasks_arr));
    Json::Obj(root).to_json_string()
}

/// Pure-Rust deterministic asset filename hash (FNV-1a 64-bit) to deduplicate photos across devices.
pub fn asset_hash_hex(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

pub fn save_asset_dedup(vault_root: &Path, ext: &str, bytes: &[u8]) -> Result<(PathBuf, String), String> {
    let assets = vault_root.join("assets");
    fs::create_dir_all(&assets).map_err(|e| format!("create assets failed: {e}"))?;
    let clean_ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    let final_ext = if clean_ext.is_empty() { "png" } else { clean_ext.as_str() };
    let fname = format!("img-{}.{final_ext}", asset_hash_hex(bytes));
    let abs = assets.join(&fname);
    if !abs.exists() {
        fs::write(&abs, bytes).map_err(|e| format!("write asset failed: {e}"))?;
    }
    Ok((abs, format!("assets/{fname}")))
}
