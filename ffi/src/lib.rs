pub mod jni_sys;

use std::fs;
use std::path::Path;

use jni_sys::{jboolean, jbyteArray, jclass, jint, jstring, JNIEnv};
use slate_core::{
    clean_markdown_text, commands_registry_json, create_folder_rel, create_note_file,
    empty_trash_dir, find_all, format_media_embed, move_note_to_folder, parse_media_attrs,
    parse_rich_doc, rename_folder_rel, resolve_wikilink, restore_note_file, rich_doc_to_json,
    save_asset_dedup, save_file_atomic, scan_vault, seed_welcome_vault, set_frontmatter_field,
    set_note_meta_in_file, slash_expansion, smart_enter_continuation, smart_format_note,
    theme_tokens, toggle_inline_wrap_text, toggle_task_in_file, toggle_task_line,
    trash_note_file, vault_snapshot_to_json, Json, MediaAlign, MediaAttrs, SearchOptions,
    TextEngine, ThemeId,
};

fn ok_json(value: &str) -> String {
    let mut o = Json::obj();
    o.insert("ok".to_owned(), Json::Bool(true));
    o.insert("value".to_owned(), Json::Str(value.to_owned()));
    Json::Obj(o).to_json_string()
}

fn err_json(msg: &str) -> String {
    let mut o = Json::obj();
    o.insert("ok".to_owned(), Json::Bool(false));
    o.insert("error".to_owned(), Json::Str(msg.to_owned()));
    Json::Obj(o).to_json_string()
}

fn result_json(res: Result<String, String>) -> String {
    match res {
        Ok(v) => ok_json(&v),
        Err(e) => err_json(&e),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeCoreVersion(
    env: JNIEnv,
    _cls: jclass,
) -> jstring {
    unsafe { env.new_jstring(env!("CARGO_PKG_VERSION")) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeThemeJson(
    env: JNIEnv,
    _cls: jclass,
    name: jstring,
) -> jstring {
    let n = unsafe { env.read_jstring(name) };
    let json = theme_tokens(ThemeId::from_name(&n)).to_json();
    unsafe { env.new_jstring(&json) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeCommandsJson(
    env: JNIEnv,
    _cls: jclass,
) -> jstring {
    let json = commands_registry_json();
    unsafe { env.new_jstring(&json) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeSlashExpand(
    env: JNIEnv,
    _cls: jclass,
    id: jstring,
    date_iso: jstring,
) -> jstring {
    let id_s = unsafe { env.read_jstring(id) };
    let d_s = unsafe { env.read_jstring(date_iso) };
    let out = slash_expansion(&id_s, &d_s).unwrap_or_default();
    unsafe { env.new_jstring(&out) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeParseRichDocJson(
    env: JNIEnv,
    _cls: jclass,
    markdown: jstring,
) -> jstring {
    let md = unsafe { env.read_jstring(markdown) };
    let json = rich_doc_to_json(&parse_rich_doc(&md));
    unsafe { env.new_jstring(&json) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeCleanMarkdown(
    env: JNIEnv,
    _cls: jclass,
    raw: jstring,
    strip_leading: jboolean,
) -> jstring {
    let r = unsafe { env.read_jstring(raw) };
    let out = clean_markdown_text(&r, strip_leading != 0);
    unsafe { env.new_jstring(&out) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeFormatMediaEmbed(
    env: JNIEnv,
    _cls: jclass,
    alt: jstring,
    width_px: jint,
    align: jstring,
    target: jstring,
) -> jstring {
    let a = unsafe { env.read_jstring(alt) };
    let al_s = unsafe { env.read_jstring(align) };
    let t = unsafe { env.read_jstring(target) };
    let al = match al_s.trim().to_ascii_lowercase().as_str() {
        "center" => MediaAlign::Center,
        "right" => MediaAlign::Right,
        _ => MediaAlign::Left,
    };
    let attrs = MediaAttrs {
        alt: a,
        width_px: if width_px > 0 { Some(width_px as u32) } else { None },
        align: al,
    };
    let out = format_media_embed(&attrs, &t);
    unsafe { env.new_jstring(&out) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeParseMediaAttrsJson(
    env: JNIEnv,
    _cls: jclass,
    alt_raw: jstring,
) -> jstring {
    let a = unsafe { env.read_jstring(alt_raw) };
    let attrs = parse_media_attrs(&a);
    let mut o = Json::obj();
    o.insert("alt".to_owned(), Json::Str(attrs.alt));
    o.insert("w".to_owned(), Json::Int(attrs.width_px.unwrap_or(0) as i64));
    o.insert(
        "align".to_owned(),
        Json::Str(match attrs.align {
            MediaAlign::Left => "left".to_owned(),
            MediaAlign::Center => "center".to_owned(),
            MediaAlign::Right => "right".to_owned(),
        }),
    );
    unsafe { env.new_jstring(&Json::Obj(o).to_json_string()) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeToggleTaskLine(
    env: JNIEnv,
    _cls: jclass,
    markdown: jstring,
    line_idx: jint,
) -> jstring {
    let md = unsafe { env.read_jstring(markdown) };
    let mut eng = TextEngine::from_text(&md);
    if line_idx >= 0 {
        let _ = toggle_task_line(&mut eng, line_idx as usize);
    }
    let out = eng.to_string_full();
    unsafe { env.new_jstring(&out) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeToggleInlineWrapJson(
    env: JNIEnv,
    _cls: jclass,
    text: jstring,
    sel_start: jint,
    sel_end: jint,
    marker: jstring,
) -> jstring {
    let t = unsafe { env.read_jstring(text) };
    let m = unsafe { env.read_jstring(marker) };
    // Convert UTF-16 selection offsets from Kotlin to UTF-8 byte offsets safely
    let u16_to_b = |target: usize| -> usize {
        let mut acc = 0usize;
        for (bi, ch) in t.char_indices() {
            if acc >= target {
                return bi;
            }
            acc += ch.len_utf16();
        }
        t.len()
    };
    let sb = u16_to_b(sel_start.max(0) as usize);
    let eb = u16_to_b(sel_end.max(0) as usize);
    let (rs, re, rep, ns, ne) = toggle_inline_wrap_text(&t, sb, eb, &m);
    let mut updated = String::with_capacity(t.len() + rep.len());
    updated.push_str(&t[..rs]);
    updated.push_str(&rep);
    updated.push_str(&t[re..]);
    let b_to_u16 = |b: usize| updated[..b.min(updated.len())].encode_utf16().count();
    let mut o = Json::obj();
    o.insert("text".to_owned(), Json::Str(updated.clone()));
    o.insert("selStart".to_owned(), Json::Int(b_to_u16(ns) as i64));
    o.insert("selEnd".to_owned(), Json::Int(b_to_u16(ne) as i64));
    unsafe { env.new_jstring(&Json::Obj(o).to_json_string()) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeSmartEnter(
    env: JNIEnv,
    _cls: jclass,
    line: jstring,
) -> jstring {
    let l = unsafe { env.read_jstring(line) };
    let out = smart_enter_continuation(&l).unwrap_or_else(|| "__EXIT__".to_owned());
    unsafe { env.new_jstring(&out) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeSmartFormat(
    env: JNIEnv,
    _cls: jclass,
    raw: jstring,
) -> jstring {
    let r = unsafe { env.read_jstring(raw) };
    let out = smart_format_note(&r);
    unsafe { env.new_jstring(&out) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeSetFrontmatterField(
    env: JNIEnv,
    _cls: jclass,
    raw: jstring,
    key: jstring,
    value: jstring,
) -> jstring {
    let r = unsafe { env.read_jstring(raw) };
    let k = unsafe { env.read_jstring(key) };
    let v = unsafe { env.read_jstring(value) };
    let out = set_frontmatter_field(&r, &k, if v.is_empty() { None } else { Some(&v) });
    unsafe { env.new_jstring(&out) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultSeed(
    env: JNIEnv,
    _cls: jclass,
    vault_root: jstring,
) -> jstring {
    let vr = unsafe { env.read_jstring(vault_root) };
    let res = seed_welcome_vault(Path::new(&vr)).map(|_| vr);
    unsafe { env.new_jstring(&result_json(res)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultScanJson(
    env: JNIEnv,
    _cls: jclass,
    vault_root: jstring,
    view: jstring,
    folder_rel: jstring,
    tag_filter: jstring,
    query: jstring,
) -> jstring {
    let vr = unsafe { env.read_jstring(vault_root) };
    let v = unsafe { env.read_jstring(view) };
    let f = unsafe { env.read_jstring(folder_rel) };
    let tg = unsafe { env.read_jstring(tag_filter) };
    let q = unsafe { env.read_jstring(query) };
    let snap = scan_vault(Path::new(&vr));
    let json = vault_snapshot_to_json(&snap, &v, &f, &tg, &q);
    unsafe { env.new_jstring(&json) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultCreateNote(
    env: JNIEnv,
    _cls: jclass,
    vault_root: jstring,
    folder_rel: jstring,
    title: jstring,
    body: jstring,
) -> jstring {
    let vr = unsafe { env.read_jstring(vault_root) };
    let f = unsafe { env.read_jstring(folder_rel) };
    let t = unsafe { env.read_jstring(title) };
    let b = unsafe { env.read_jstring(body) };
    let res = create_note_file(Path::new(&vr), &f, &t, &b)
        .map(|p| p.to_string_lossy().into_owned());
    unsafe { env.new_jstring(&result_json(res)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultSaveAtomic(
    env: JNIEnv,
    _cls: jclass,
    abs_path: jstring,
    content: jstring,
) -> jstring {
    let p = unsafe { env.read_jstring(abs_path) };
    let c = unsafe { env.read_jstring(content) };
    let res = save_file_atomic(Path::new(&p), &c).map(|_| p);
    unsafe { env.new_jstring(&result_json(res)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultCreateFolder(
    env: JNIEnv,
    _cls: jclass,
    vault_root: jstring,
    parent_rel: jstring,
    name: jstring,
) -> jstring {
    let vr = unsafe { env.read_jstring(vault_root) };
    let pr = unsafe { env.read_jstring(parent_rel) };
    let n = unsafe { env.read_jstring(name) };
    unsafe { env.new_jstring(&result_json(create_folder_rel(Path::new(&vr), &pr, &n))) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultRenameFolder(
    env: JNIEnv,
    _cls: jclass,
    vault_root: jstring,
    old_rel: jstring,
    new_name: jstring,
) -> jstring {
    let vr = unsafe { env.read_jstring(vault_root) };
    let old = unsafe { env.read_jstring(old_rel) };
    let nn = unsafe { env.read_jstring(new_name) };
    unsafe { env.new_jstring(&result_json(rename_folder_rel(Path::new(&vr), &old, &nn))) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultDeleteFolder(
    env: JNIEnv,
    _cls: jclass,
    vault_root: jstring,
    folder_rel: jstring,
) -> jstring {
    let vr = unsafe { env.read_jstring(vault_root) };
    let f = unsafe { env.read_jstring(folder_rel) };
    let root = Path::new(&vr);
    let src = root.join(f.replace('/', std::path::MAIN_SEPARATOR_STR));
    let trash = root.join(".trash");
    let res = (|| {
        fs::create_dir_all(&trash).map_err(|e| format!("{e}"))?;
        let name = src.file_name().ok_or_else(|| "invalid folder".to_owned())?;
        let dst = trash.join(name);
        if dst.exists() {
            let _ = fs::remove_dir_all(&dst);
        }
        fs::rename(&src, &dst).map_err(|e| format!("delete folder failed: {e}"))?;
        Ok(dst.to_string_lossy().into_owned())
    })();
    unsafe { env.new_jstring(&result_json(res)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultMoveNote(
    env: JNIEnv,
    _cls: jclass,
    vault_root: jstring,
    abs_path: jstring,
    folder_rel: jstring,
) -> jstring {
    let vr = unsafe { env.read_jstring(vault_root) };
    let ap = unsafe { env.read_jstring(abs_path) };
    let fr = unsafe { env.read_jstring(folder_rel) };
    let res = move_note_to_folder(Path::new(&vr), Path::new(&ap), &fr)
        .map(|p| p.to_string_lossy().into_owned());
    unsafe { env.new_jstring(&result_json(res)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultTrashNote(
    env: JNIEnv,
    _cls: jclass,
    vault_root: jstring,
    abs_path: jstring,
) -> jstring {
    let vr = unsafe { env.read_jstring(vault_root) };
    let ap = unsafe { env.read_jstring(abs_path) };
    let res = trash_note_file(Path::new(&vr), Path::new(&ap))
        .map(|p| p.to_string_lossy().into_owned());
    unsafe { env.new_jstring(&result_json(res)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultRestoreNote(
    env: JNIEnv,
    _cls: jclass,
    vault_root: jstring,
    abs_path: jstring,
) -> jstring {
    let vr = unsafe { env.read_jstring(vault_root) };
    let ap = unsafe { env.read_jstring(abs_path) };
    let res = restore_note_file(Path::new(&vr), Path::new(&ap))
        .map(|p| p.to_string_lossy().into_owned());
    unsafe { env.new_jstring(&result_json(res)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultEmptyTrash(
    env: JNIEnv,
    _cls: jclass,
    vault_root: jstring,
) -> jint {
    let vr = unsafe { env.read_jstring(vault_root) };
    empty_trash_dir(Path::new(&vr)).unwrap_or(0) as jint
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultToggleTask(
    env: JNIEnv,
    _cls: jclass,
    abs_path: jstring,
    line_idx: jint,
) -> jstring {
    let ap = unsafe { env.read_jstring(abs_path) };
    let res = if line_idx >= 0 {
        toggle_task_in_file(Path::new(&ap), line_idx as usize).map(|d| if d { "true" } else { "false" }.to_owned())
    } else {
        Err("negative line index".to_owned())
    };
    unsafe { env.new_jstring(&result_json(res)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultSetMeta(
    env: JNIEnv,
    _cls: jclass,
    abs_path: jstring,
    key: jstring,
    value: jstring,
) -> jstring {
    let ap = unsafe { env.read_jstring(abs_path) };
    let k = unsafe { env.read_jstring(key) };
    let v = unsafe { env.read_jstring(value) };
    let res = set_note_meta_in_file(Path::new(&ap), &k, if v.is_empty() { None } else { Some(&v) })
        .map(|_| "ok".to_owned());
    unsafe { env.new_jstring(&result_json(res)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultResolveWikilink(
    env: JNIEnv,
    _cls: jclass,
    vault_root: jstring,
    target: jstring,
) -> jstring {
    let vr = unsafe { env.read_jstring(vault_root) };
    let t = unsafe { env.read_jstring(target) };
    let snap = scan_vault(Path::new(&vr));
    let out = resolve_wikilink(&snap, &t).unwrap_or_default();
    unsafe { env.new_jstring(&out) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeVaultSaveAssetDedup(
    env: JNIEnv,
    _cls: jclass,
    vault_root: jstring,
    ext: jstring,
    bytes: jbyteArray,
) -> jstring {
    let vr = unsafe { env.read_jstring(vault_root) };
    let e = unsafe { env.read_jstring(ext) };
    let data = unsafe { env.read_jbyte_array(bytes) };
    let res = save_asset_dedup(Path::new(&vr), &e, &data).map(|(_abs, rel)| rel);
    unsafe { env.new_jstring(&result_json(res)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_slate_notes_SlateCore_nativeFindAllJson(
    env: JNIEnv,
    _cls: jclass,
    text: jstring,
    query: jstring,
    case_sensitive: jboolean,
    regex: jboolean,
) -> jstring {
    let t = unsafe { env.read_jstring(text) };
    let q = unsafe { env.read_jstring(query) };
    let eng = TextEngine::from_text(&t);
    let opts = SearchOptions {
        case_sensitive: case_sensitive != 0,
        regex: regex != 0,
        max_results: 5000,
    };
    let out = match find_all(&eng, &q, opts) {
        Ok(hits) => {
            let arr: Vec<Json> = hits
                .into_iter()
                .map(|m| {
                    let s16 = t[..m.start.min(t.len())].encode_utf16().count();
                    let e16 = t[..m.end.min(t.len())].encode_utf16().count();
                    let mut o = Json::obj();
                    o.insert("s".to_owned(), Json::Int(s16 as i64));
                    o.insert("e".to_owned(), Json::Int(e16 as i64));
                    Json::Obj(o)
                })
                .collect();
            let mut r = Json::obj();
            r.insert("ok".to_owned(), Json::Bool(true));
            r.insert("hits".to_owned(), Json::Arr(arr));
            Json::Obj(r).to_json_string()
        }
        Err(e) => err_json(&e),
    };
    unsafe { env.new_jstring(&out) }
}
