#![windows_subsystem = "windows"]

mod crypto_lock;
mod editor_state;
mod file_reader;
mod icons;
mod ink_store;
mod live_bridge;
mod mcp_server;
mod media_store;
mod note_chrome;
mod ocr_pdf;
mod pdf_export;
mod pdf_painter;
mod pdf_viewer;
mod screen_painter;
mod sticky_win;
mod storage_dir;
mod theme;
mod vault_painter;
mod vault_store;
mod voice_memo;
mod window_app;

use std::io::{self, Read};
use std::path::{Path, PathBuf};

use slate_core::{
    bench_suite::run_synthetic_bench, find_all, replace_all, Json, SafetyLog, SearchOptions,
    TextEngine,
};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::System::Console::{GetStdHandle, STD_OUTPUT_HANDLE};

use crate::file_reader::{load_file, save_atomic};
use crate::live_bridge::send_request;
use crate::storage_dir::AppPaths;
use crate::vault_store::VaultStore;

fn ensure_console_if_needed() {
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        let has_pipe = h.map(|x| !x.is_invalid() && !x.0.is_null()).unwrap_or(false);
        if !has_pipe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        if send_request(r#"{"cmd":"focus"}"#).is_ok() {
            return;
        }
        let _ = window_app::run_gui(Vec::new());
        return;
    }

    match args[0].as_str() {
        "help" | "--help" | "-h" => {
            ensure_console_if_needed();
            print_help();
        }
        "version" | "--version" | "-v" => {
            ensure_console_if_needed();
            println!("slate 0.1.0");
        }
        "read" => {
            ensure_console_if_needed();
            if let Err(e) = cmd_read(&args[1..]) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        "write" => {
            ensure_console_if_needed();
            if let Err(e) = cmd_write(&args[1..]) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        "edit" => {
            ensure_console_if_needed();
            if let Err(e) = cmd_edit(&args[1..]) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        "search" => {
            ensure_console_if_needed();
            if let Err(e) = cmd_search(&args[1..]) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        "info" => {
            ensure_console_if_needed();
            if let Err(e) = cmd_info(&args[1..]) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        "recover" => {
            ensure_console_if_needed();
            if let Err(e) = cmd_recover(&args[1..]) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        "bench" => {
            ensure_console_if_needed();
            cmd_bench(&args[1..]);
        }
        "live" => {
            ensure_console_if_needed();
            if let Err(e) = cmd_live(&args[1..]) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        "mcp" => {
            ensure_console_if_needed();
            mcp_server::run_mcp_stdio();
        }
        "vault" => {
            ensure_console_if_needed();
            if let Err(e) = cmd_vault(&args[1..]) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        "capture" => {
            ensure_console_if_needed();
            if let Err(e) = cmd_capture(&args[1..]) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        "format" => {
            ensure_console_if_needed();
            if let Err(e) = cmd_format(&args[1..]) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        "merge" => {
            ensure_console_if_needed();
            if let Err(e) = cmd_merge(&args[1..]) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        "export" => {
            ensure_console_if_needed();
            if let Err(e) = cmd_export(&args[1..]) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        "crypto-info" => {
            ensure_console_if_needed();
            let (mlkem, mldsa) = crypto_lock::probe_pqc_algorithms();
            println!("aes_256_gcm=true\npbkdf2_sha256=true\npqc_mlkem={mlkem}\npqc_mldsa={mldsa}");
        }
        "ocr" => {
            ensure_console_if_needed();
            let Some(p) = args.get(1) else {
                eprintln!("usage: slate ocr <image>");
                std::process::exit(1);
            };
            match ocr_pdf::ocr_image_file(Path::new(p)) {
                Ok(text) => println!("{text}"),
                Err(e) => { eprintln!("error: {e}"); std::process::exit(1); }
            }
        }
        "pdf-info" => {
            ensure_console_if_needed();
            let Some(p) = args.get(1) else {
                eprintln!("usage: slate pdf-info <file.pdf>");
                std::process::exit(1);
            };
            match ocr_pdf::pdf_page_count(Path::new(p)) {
                Ok(n) => println!("{n}"),
                Err(e) => { eprintln!("error: {e}"); std::process::exit(1); }
            }
        }
        "--new-window" => {
            let files: Vec<PathBuf> = args[1..].iter().map(PathBuf::from).collect();
            let _ = window_app::run_gui(files);
        }
        _ => {
            // Try forwarding file open to an existing running window first (instant single-instance!).
            let files: Vec<PathBuf> = args
                .iter()
                .filter(|a| *a != "--new-window")
                .map(|s| PathBuf::from(s))
                .collect();
            if !args.iter().any(|a| a == "--new-window") {
                if send_request(r#"{"cmd":"ping"}"#).is_ok() {
                    for f in &files {
                        let abs = f.canonicalize().unwrap_or_else(|_| f.clone());
                        let mut m = Json::obj();
                        m.insert("cmd".into(), Json::Str("open".into()));
                        m.insert("path".into(), Json::Str(abs.to_string_lossy().into_owned()));
                        m.insert("focus".into(), Json::Bool(true));
                        let _ = send_request(&Json::Obj(m).to_json_string());
                    }
                    return;
                }
            }
            let _ = window_app::run_gui(files);
        }
    }
}

fn print_help() {
    println!(
        "slate 0.1.0\n\
         \n\
         GUI:\n\
         \tslate [file ...] [--new-window]\n\
         \n\
         CLI (files):\n\
         \tslate read <file> [--lines A:B] [--json]\n\
         \tslate write <file> [--text STR | --stdin]\n\
         \tslate edit <file> [--lines A:B | --insert N | --append | --replace OLD NEW] [--text STR | --stdin]\n\
         \tslate search <file> <query> [--regex] [--case] [--max N] [--json]\n\
         \tslate info <file> [--json]\n\
         \tslate recover [--list | --restore <id> <out>]\n\
         \tslate bench [mb]\n\
         \n\
         Live IPC (running window):\n\
         \tslate live <ping|status|tabs|open|read|insert|replace_lines|append|search|save|goto|history|undo|redo|focus|close> [json-or-args]\n\
         \n\
         Vault & Studio:\n\
         \tslate vault <sync|list|search|tasks|new> [args] [--json]\n\
         \tslate capture <text...>\n\
         \tslate format <file> [--in-place]\n\
         \tslate merge <base> <ours> <theirs> [--out merged.md]\n\
         \tslate export <file> [--out card.png] [--theme graphite|paper|sepia|oled]\n\
         \tslate crypto-info\n\
         \n\
         MCP (2026-07-28 stdio server for AI agents):\n\
         \tslate mcp"
    );
}

fn cmd_read(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("missing file path")?;
    let mut lines_spec: Option<(usize, usize)> = None;
    let mut as_json = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--lines" => {
                let spec = args.get(i + 1).ok_or("missing A:B for --lines")?;
                lines_spec = Some(parse_line_range(spec)?);
                i += 2;
            }
            "--json" => {
                as_json = true;
                i += 1;
            }
            other => return Err(format!("unknown flag: {other}")),
        }
    }
    let loaded = load_file(Path::new(path)).map_err(|e| e.to_string())?;
    let mut engine = loaded.engine;
    engine.finish_indexing();
    let total = engine.line_count();
    let (s1, e1) = lines_spec.unwrap_or((1, total));
    let s0 = s1.saturating_sub(1).min(total.saturating_sub(1));
    let e0 = e1.saturating_sub(1).min(total.saturating_sub(1));
    let text = if e0 >= s0 {
        let bs = engine.line_start_byte(s0);
        let be = engine.line_end_byte(e0, true);
        engine.slice_to_string(bs, be)
    } else {
        String::new()
    };
    if as_json {
        let mut m = Json::obj();
        m.insert("path".into(), Json::Str(path.clone()));
        m.insert("lines".into(), Json::Int(total as i64));
        m.insert("bytes".into(), Json::Int(engine.len_bytes() as i64));
        m.insert("start_line".into(), Json::Int((s0 + 1) as i64));
        m.insert("end_line".into(), Json::Int((e0 + 1) as i64));
        m.insert("text".into(), Json::Str(text));
        println!("{}", Json::Obj(m).to_json_string());
    } else {
        print!("{text}");
    }
    Ok(())
}

fn cmd_write(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("missing file path")?;
    let mut text: Option<String> = None;
    let mut use_stdin = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--text" => {
                text = Some(args.get(i + 1).ok_or("missing --text value")?.clone());
                i += 2;
            }
            "--stdin" => {
                use_stdin = true;
                i += 1;
            }
            other => return Err(format!("unknown flag: {other}")),
        }
    }
    let body = if use_stdin {
        let mut s = String::new();
        io::stdin().read_to_string(&mut s).map_err(|e| e.to_string())?;
        s
    } else {
        text.unwrap_or_default()
    };
    let engine = TextEngine::from_text(&body);
    save_atomic(Path::new(path), &engine, false).map_err(|e| e.to_string())?;
    println!("{{\"ok\":true,\"bytes\":{}}}", engine.len_bytes());
    Ok(())
}

fn cmd_edit(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("missing file path")?;
    let mut lines_spec: Option<(usize, usize)> = None;
    let mut insert_line: Option<usize> = None;
    let mut append = false;
    let mut replace_pair: Option<(String, String)> = None;
    let mut text: Option<String> = None;
    let mut use_stdin = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--lines" => {
                lines_spec = Some(parse_line_range(args.get(i + 1).ok_or("missing A:B")?)?);
                i += 2;
            }
            "--insert" => {
                insert_line = Some(args.get(i + 1).ok_or("missing line")?.parse().map_err(|_| "invalid line")?);
                i += 2;
            }
            "--append" => {
                append = true;
                i += 1;
            }
            "--replace" => {
                let old = args.get(i + 1).ok_or("missing OLD")?.clone();
                let new = args.get(i + 2).ok_or("missing NEW")?.clone();
                replace_pair = Some((old, new));
                i += 3;
            }
            "--text" => {
                text = Some(args.get(i + 1).ok_or("missing --text value")?.clone());
                i += 2;
            }
            "--stdin" => {
                use_stdin = true;
                i += 1;
            }
            other => return Err(format!("unknown flag: {other}")),
        }
    }

    let payload = if use_stdin {
        let mut s = String::new();
        io::stdin().read_to_string(&mut s).map_err(|e| e.to_string())?;
        s
    } else {
        text.unwrap_or_default()
    };

    let loaded = load_file(Path::new(path)).map_err(|e| e.to_string())?;
    let mut engine = loaded.engine;
    engine.finish_indexing();

    let count = if let Some((old, new)) = replace_pair {
        replace_all(&mut engine, &old, &new, SearchOptions::default())?
    } else if let Some((s1, e1)) = lines_spec {
        let total = engine.line_count();
        let s0 = s1.saturating_sub(1).min(total.saturating_sub(1));
        let e0 = e1.saturating_sub(1).min(total.saturating_sub(1));
        let bs = engine.line_start_byte(s0);
        let be = engine.line_end_byte(e0, false);
        engine.replace(bs, be, &payload);
        1
    } else if let Some(ln) = insert_line {
        let l0 = ln.saturating_sub(1).min(engine.line_count().saturating_sub(1));
        let bs = engine.line_start_byte(l0);
        engine.insert(bs, &payload);
        1
    } else if append {
        let end = engine.len_bytes();
        engine.insert(end, &payload);
        1
    } else {
        return Err("specify --lines, --insert, --append, or --replace".to_owned());
    };

    save_atomic(Path::new(path), &engine, loaded.has_bom).map_err(|e| e.to_string())?;
    println!(
        "{{\"ok\":true,\"edits\":{count},\"bytes\":{},\"lines\":{}}}",
        engine.len_bytes(),
        engine.line_count()
    );
    Ok(())
}

fn cmd_search(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err("usage: slate search <file> <query> [--regex] [--case] [--max N] [--json]".to_owned());
    }
    let path = &args[0];
    let query = &args[1];
    let mut opts = SearchOptions {
        case_sensitive: false,
        regex: false,
        max_results: 200,
    };
    let mut as_json = false;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--regex" => { opts.regex = true; i += 1; }
            "--case" => { opts.case_sensitive = true; i += 1; }
            "--max" => {
                opts.max_results = args.get(i + 1).ok_or("missing --max")?.parse().map_err(|_| "invalid --max")?;
                i += 2;
            }
            "--json" => { as_json = true; i += 1; }
            other => return Err(format!("unknown flag: {other}")),
        }
    }
    let loaded = load_file(Path::new(path)).map_err(|e| e.to_string())?;
    let mut engine = loaded.engine;
    engine.finish_indexing();
    let hits = find_all(&engine, query, opts)?;
    if as_json {
        let arr = hits
            .iter()
            .map(|h| {
                let (ln, cb) = engine.byte_to_line_col(h.start);
                let mut m = Json::obj();
                m.insert("line".into(), Json::Int((ln + 1) as i64));
                m.insert("col_byte".into(), Json::Int((cb + 1) as i64));
                m.insert("start".into(), Json::Int(h.start as i64));
                m.insert("end".into(), Json::Int(h.end as i64));
                m.insert("text".into(), Json::Str(engine.line_text(ln)));
                Json::Obj(m)
            })
            .collect();
        let mut root = Json::obj();
        root.insert("count".into(), Json::Int(hits.len() as i64));
        root.insert("matches".into(), Json::Arr(arr));
        println!("{}", Json::Obj(root).to_json_string());
    } else {
        for h in hits {
            let (ln, _) = engine.byte_to_line_col(h.start);
            println!("{}: {}", ln + 1, engine.line_text(ln));
        }
    }
    Ok(())
}

fn cmd_info(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("missing file path")?;
    let as_json = args.iter().any(|a| a == "--json");
    let loaded = load_file(Path::new(path)).map_err(|e| e.to_string())?;
    let mut engine = loaded.engine;
    engine.finish_indexing();
    let eol = engine.detect_line_ending().label();
    let crc = format!("{:08x}", engine.crc32c());
    if as_json {
        let mut m = Json::obj();
        m.insert("path".into(), Json::Str(path.clone()));
        m.insert("bytes".into(), Json::Int(engine.len_bytes() as i64));
        m.insert("utf16".into(), Json::Int(engine.len_utf16() as i64));
        m.insert("lines".into(), Json::Int(engine.line_count() as i64));
        m.insert("eol".into(), Json::Str(eol.into()));
        m.insert("bom".into(), Json::Bool(loaded.has_bom));
        m.insert("mmap".into(), Json::Bool(loaded.used_mmap));
        m.insert("crc32c".into(), Json::Str(crc));
        println!("{}", Json::Obj(m).to_json_string());
    } else {
        println!(
            "{path}\n  bytes: {}\n  lines: {}\n  eol: {eol}\n  bom: {}\n  mmap: {}\n  crc32c: {crc}",
            engine.len_bytes(),
            engine.line_count(),
            loaded.has_bom,
            loaded.used_mmap
        );
    }
    Ok(())
}

fn cmd_recover(args: &[String]) -> Result<(), String> {
    let paths = AppPaths::resolve();
    if args.first().map(|s| s.as_str()) == Some("--restore") {
        let id = args.get(1).ok_or("missing recovery id")?;
        let out = args.get(2).ok_or("missing output path")?;
        let log = paths.recovery_path_for_id(id);
        let rec = SafetyLog::replay(&log).map_err(|e| e.to_string())?;
        save_atomic(Path::new(out), &rec.text, false).map_err(|e| e.to_string())?;
        println!("{{\"ok\":true,\"bytes\":{},\"out\":\"{}\"}}", rec.text.len_bytes(), out);
        return Ok(());
    }
    let files = paths.list_recovery_files();
    if files.is_empty() {
        println!("no recovery logs");
        return Ok(());
    }
    for (id, p) in files {
        match SafetyLog::replay(&p) {
            Ok(rec) => println!(
                "{id}\t{} B\t{} records\tcorrupt_tail={}\t{:?}",
                rec.text.len_bytes(),
                rec.records_replayed,
                rec.skipped_corrupt_tail,
                rec.file_path
            ),
            Err(e) => println!("{id}\tunreadable: {e}"),
        }
    }
    Ok(())
}

fn cmd_bench(args: &[String]) {
    let mb: usize = args.first().and_then(|s| s.parse().ok()).unwrap_or(64);
    let target = mb.clamp(1, 512) * 1024 * 1024;
    let r = run_synthetic_bench(target);
    println!(
        "size:       {:.1} MB ({} lines)\n\
         index:      {:.2} ms ({:.0} MB/s)\n\
         1k lookups: {:.3} ms\n\
         100k edits: {:.2} ms\n\
         search:     {:.2} ms ({} hits)",
        r.bytes as f64 / (1024.0 * 1024.0),
        r.lines,
        r.index_ms,
        r.throughput_mb_s,
        r.lookup_1k_ms,
        r.edit_100k_ms,
        r.search_ms,
        r.search_hits
    );
}

fn cmd_live(args: &[String]) -> Result<(), String> {
    let sub = args.first().ok_or("missing live command")?;
    let json = if sub.starts_with('{') {
        sub.clone()
    } else {
        let mut m = Json::obj();
        m.insert("cmd".into(), Json::Str(sub.clone()));
        match sub.as_str() {
            "open" => {
                let p = args.get(1).ok_or("missing path")?;
                let abs = Path::new(p).canonicalize().unwrap_or_else(|_| PathBuf::from(p));
                m.insert("path".into(), Json::Str(abs.to_string_lossy().into_owned()));
                if let Some(ln) = args.get(2).and_then(|s| s.parse::<i64>().ok()) {
                    m.insert("line".into(), Json::Int(ln));
                }
            }
            "read" => {
                if let Some(spec) = args.get(1) {
                    let (a, b) = parse_line_range(spec)?;
                    m.insert("start_line".into(), Json::Int(a as i64));
                    m.insert("end_line".into(), Json::Int(b as i64));
                }
            }
            "append" => {
                let txt = args.get(1).ok_or("missing text")?;
                m.insert("text".into(), Json::Str(txt.clone()));
            }
            "goto" => {
                let ln = args.get(1).ok_or("missing line")?.parse::<i64>().map_err(|_| "invalid line")?;
                m.insert("line".into(), Json::Int(ln));
                if let Some(c) = args.get(2).and_then(|s| s.parse::<i64>().ok()) {
                    m.insert("col".into(), Json::Int(c));
                }
            }
            "search" => {
                let q = args.get(1).ok_or("missing query")?;
                m.insert("query".into(), Json::Str(q.clone()));
            }
            "save" => {
                if let Some(p) = args.get(1) {
                    m.insert("path".into(), Json::Str(p.clone()));
                }
            }
            "theme" => {
                if let Some(t) = args.get(1) {
                    m.insert("name".into(), Json::Str(t.clone()));
                }
            }
            "wrap" => {
                if let Some(v) = args.get(1) {
                    let on = matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes");
                    m.insert("enabled".into(), Json::Bool(on));
                }
            }
            "split" => {
                if let Some(v) = args.get(1) {
                    m.insert("mode".into(), Json::Str(v.clone()));
                }
            }
            _ => {}
        }
        Json::Obj(m).to_json_string()
    };
    let resp = send_request(&json)?;
    println!("{resp}");
    Ok(())
}

fn parse_line_range(spec: &str) -> Result<(usize, usize), String> {
    if let Some((a, b)) = spec.split_once(':') {
        let start = a.parse::<usize>().map_err(|_| "invalid start line")?;
        let end = b.parse::<usize>().map_err(|_| "invalid end line")?;
        Ok((start, end))
    } else {
        let n = spec.parse::<usize>().map_err(|_| "invalid line")?;
        Ok((n, n))
    }
}

fn cmd_capture(args: &[String]) -> Result<(), String> {
    let text = if args.first().map(|s| s.as_str()) == Some("--stdin") {
        let mut s = String::new();
        io::stdin().read_to_string(&mut s).map_err(|e| e.to_string())?;
        s
    } else {
        args.join(" ")
    };
    if text.trim().is_empty() {
        return Err("missing capture text".to_owned());
    }
    let (_, _, mut store) = VaultStore::open_configured();
    let path = store.quick_capture(&text)?;
    println!("{}", path.display());
    Ok(())
}

fn cmd_vault(args: &[String]) -> Result<(), String> {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    let as_json = rest.iter().any(|a| a == "--json");
    let (_, _, mut store) = VaultStore::open_configured();

    match sub {
        "sync" => {
            let stats = store.sync_vault(true)?;
            if as_json {
                let mut m = Json::obj();
                m.insert("sqlite".into(), Json::Bool(store.is_sqlite_backed()));
                m.insert("scanned".into(), Json::Int(stats.scanned as i64));
                m.insert("updated".into(), Json::Int(stats.updated as i64));
                m.insert("removed".into(), Json::Int(stats.removed as i64));
                println!("{}", Json::Obj(m).to_json_string());
            } else {
                println!(
                    "vault: {} (sqlite={}, scanned={}, updated={}, removed={})",
                    store.vault_root.display(),
                    store.is_sqlite_backed(),
                    stats.scanned,
                    stats.updated,
                    stats.removed
                );
            }
        }
        "list" => {
            let _ = store.sync_vault(false);
            let trashed = rest.iter().any(|a| a == "--trashed");
            let tag = flag_value(rest, "--tag");
            let notes = store.list_notes(trashed, tag.as_deref(), 200);
            if as_json {
                let arr: Vec<Json> = notes
                    .iter()
                    .map(|n| {
                        let mut m = Json::obj();
                        m.insert("rel_path".into(), Json::Str(n.rel_path.clone()));
                        m.insert("title".into(), Json::Str(n.title.clone()));
                        m.insert("pinned".into(), Json::Bool(n.pinned));
                        m.insert("open_tasks".into(), Json::Int(n.open_tasks as i64));
                        Json::Obj(m)
                    })
                    .collect();
                println!("{}", Json::Arr(arr).to_json_string());
            } else {
                for n in notes {
                    let pin = if n.pinned { "* " } else { "" };
                    println!("{pin}{}  [{}]", n.title, n.rel_path);
                }
            }
        }
        "search" => {
            let _ = store.sync_vault(false);
            let query = rest.first().filter(|s| !s.starts_with("--")).ok_or("missing query")?;
            let tag = flag_value(rest, "--tag");
            let limit = flag_value(rest, "--limit")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(20);
            let hits = store.search_hybrid(query, tag.as_deref(), false, limit);
            if as_json {
                let arr: Vec<Json> = hits
                    .iter()
                    .map(|h| {
                        let mut m = Json::obj();
                        m.insert("rel_path".into(), Json::Str(h.note.rel_path.clone()));
                        m.insert("title".into(), Json::Str(h.note.title.clone()));
                        m.insert("score".into(), Json::Num(h.score as f64));
                        Json::Obj(m)
                    })
                    .collect();
                println!("{}", Json::Arr(arr).to_json_string());
            } else {
                for h in hits {
                    println!("{:.4}  {}  [{}]", h.score, h.note.title, h.note.rel_path);
                }
            }
        }
        "tasks" => {
            let _ = store.sync_vault(false);
            let include_all = rest.iter().any(|a| a == "--all");
            let tasks = store.list_tasks(include_all, 200);
            if as_json {
                let arr: Vec<Json> = tasks
                    .iter()
                    .map(|t| {
                        let mut m = Json::obj();
                        m.insert("rel_path".into(), Json::Str(t.rel_path.clone()));
                        m.insert("line".into(), Json::Int((t.line_num + 1) as i64));
                        m.insert("done".into(), Json::Bool(t.done));
                        m.insert("text".into(), Json::Str(t.text.clone()));
                        Json::Obj(m)
                    })
                    .collect();
                println!("{}", Json::Arr(arr).to_json_string());
            } else {
                for t in tasks {
                    let mark = if t.done { "x" } else { " " };
                    println!("- [{mark}] {}  ({}:{})", t.text, t.rel_path, t.line_num + 1);
                }
            }
        }
        "new" => {
            let title = rest.first().filter(|s| !s.starts_with("--")).ok_or("missing title")?;
            let text = flag_value(rest, "--text").unwrap_or_default();
            let board = flag_value(rest, "--board");
            let tags: Vec<String> = flag_value(rest, "--tag")
                .map(|t| vec![t.trim_start_matches('#').to_owned()])
                .unwrap_or_default();
            let p = store.create_note(
                title,
                &text,
                board.as_deref(),
                slate_core::CardColor::None,
                &tags,
            )?;
            println!("{}", p.display());
        }
        other => return Err(format!("unknown vault subcommand: {other}")),
    }
    Ok(())
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
}

fn cmd_format(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("missing file path")?;
    let in_place = args.iter().any(|a| a == "--in-place");
    let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let formatted = slate_core::smart_format_note(&raw);
    if in_place {
        let eng = TextEngine::from_text(&formatted);
        save_atomic(Path::new(path), &eng, false).map_err(|e| e.to_string())?;
        println!("formatted: {path}");
    } else {
        print!("{formatted}");
    }
    Ok(())
}

fn cmd_merge(args: &[String]) -> Result<(), String> {
    if args.len() < 3 {
        return Err("usage: slate merge <base> <ours> <theirs> [--out merged.md]".to_owned());
    }
    let base = std::fs::read_to_string(&args[0]).map_err(|e| e.to_string())?;
    let ours = std::fs::read_to_string(&args[1]).map_err(|e| e.to_string())?;
    let theirs = std::fs::read_to_string(&args[2]).map_err(|e| e.to_string())?;
    let res = slate_core::merge_three_way(&base, &ours, &theirs);
    if let Some(out) = flag_value(&args[3..], "--out") {
        let eng = TextEngine::from_text(&res.text);
        save_atomic(Path::new(&out), &eng, false).map_err(|e| e.to_string())?;
        println!("merged: {out} (conflicts={})", res.conflicts);
    } else {
        print!("{}", res.text);
    }
    Ok(())
}

fn cmd_export(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("missing file path")?;
    let md = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let stem = Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("note");
    let out = flag_value(&args[1..], "--out")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(path).with_extension("png"));
    let t = theme::ThemeKind::from_name(&flag_value(&args[1..], "--theme").unwrap_or_else(|| "graphite".to_owned()));
    let d2d: windows::Win32::Graphics::Direct2D::ID2D1Factory1 = unsafe {
        windows::Win32::Graphics::Direct2D::D2D1CreateFactory(
            windows::Win32::Graphics::Direct2D::D2D1_FACTORY_TYPE_SINGLE_THREADED,
            None,
        )
    }
    .map_err(|e| format!("{e}"))?;
    let dwrite: windows::Win32::Graphics::DirectWrite::IDWriteFactory = unsafe {
        windows::Win32::Graphics::DirectWrite::DWriteCreateFactory(
            windows::Win32::Graphics::DirectWrite::DWRITE_FACTORY_TYPE_SHARED,
        )
    }
    .map_err(|e| format!("{e}"))?;
    let np = Path::new(path);
    let mut vault_root = np.parent().unwrap_or_else(|| Path::new("."));
    let mut probe = Some(vault_root);
    for _ in 0..4 {
        if let Some(dir) = probe {
            if dir.join("assets").is_dir() {
                vault_root = dir;
                break;
            }
            probe = dir.parent();
        }
    }
    let saved = if out.extension().and_then(|s| s.to_str()).unwrap_or("").eq_ignore_ascii_case("pdf") {
        pdf_export::export_note_to_pdf(&d2d, &dwrite, &md, stem, Some(np), vault_root, &out)?
    } else {
        media_store::export_note_to_png_card(&d2d, &dwrite, &md, stem, Some(np), vault_root, t, &out)?
    };
    println!("{}", saved.display());
    Ok(())
}
