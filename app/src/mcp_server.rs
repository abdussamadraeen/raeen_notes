use std::io::{self, BufRead, Write};
use std::path::Path;

use slate_core::{find_all, replace_all, CardColor, Json, SearchOptions, TextEngine};

use crate::file_reader::{load_file, save_atomic};
use crate::live_bridge::send_request;
use crate::vault_store::{VaultNoteSummary, VaultStore};

const SUPPORTED_PROTOCOL: &str = "2026-07-28";

/// Runs a stateless Model Context Protocol (MCP 2026-07-28) JSON-RPC 2.0 server
/// over stdio so AI assistants and coding agents can natively read, search,
/// compare-and-swap edit, and inspect Slate files or live open tabs.
pub fn run_mcp_stdio() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line_res in stdin.lock().lines() {
        let Ok(line) = line_res else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(resp) = handle_rpc(trimmed) {
            let _ = writeln!(out, "{resp}");
            let _ = out.flush();
        }
    }
}

fn handle_rpc(raw: &str) -> Option<String> {
    let req = match Json::parse(raw) {
        Ok(v) => v,
        Err(e) => return Some(err_resp(Json::Null, -32700, &format!("parse error: {e}"))),
    };
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|x| x.as_str()).unwrap_or("");
    let params = req.get("params");

    // Notifications (no id) require no response.
    if id.is_none() || method.starts_with("notifications/") {
        return None;
    }
    let id_val = id.unwrap_or(Json::Null);

    let resp = match method {
        "initialize" => {
            let client_ver = params
                .and_then(|p| p.get("protocolVersion"))
                .and_then(|x| x.as_str())
                .unwrap_or(SUPPORTED_PROTOCOL);
            let proto = match client_ver {
                "2026-07-28" | "2025-11-25" | "2025-06-18" | "2025-03-26" | "2024-11-05" => {
                    client_ver
                }
                _ => SUPPORTED_PROTOCOL,
            };

            let mut tools_cap = Json::obj();
            tools_cap.insert("listChanged".into(), Json::Bool(false));
            let mut res_cap = Json::obj();
            res_cap.insert("listChanged".into(), Json::Bool(false));
            let mut caps = Json::obj();
            caps.insert("tools".into(), Json::Obj(tools_cap));
            caps.insert("resources".into(), Json::Obj(res_cap));

            let mut server_info = Json::obj();
            server_info.insert("name".into(), Json::Str("slate".into()));
            server_info.insert("version".into(), Json::Str("0.2.0".into()));

            let mut result = Json::obj();
            result.insert("protocolVersion".into(), Json::Str(proto.into()));
            result.insert("capabilities".into(), Json::Obj(caps));
            result.insert("serverInfo".into(), Json::Obj(server_info));
            ok_resp(id_val, Json::Obj(result))
        }
        "ping" => ok_resp(id_val, Json::Obj(Json::obj())),
        "tools/list" => {
            let mut result = Json::obj();
            result.insert("tools".into(), Json::Arr(tool_definitions()));
            ok_resp(id_val, Json::Obj(result))
        }
        "tools/call" => {
            let name = params
                .and_then(|p| p.get("name"))
                .and_then(|x| x.as_str())
                .unwrap_or("");
            let args = params.and_then(|p| p.get("arguments"));
            match execute_tool(name, args) {
                Ok(text) => ok_resp(id_val, tool_ok(text)),
                Err(msg) => ok_resp(id_val, tool_err(msg)),
            }
        }
        "resources/list" => {
            let resources = list_open_resources();
            let mut result = Json::obj();
            result.insert("resources".into(), Json::Arr(resources));
            ok_resp(id_val, Json::Obj(result))
        }
        "resources/read" => {
            let uri = params
                .and_then(|p| p.get("uri"))
                .and_then(|x| x.as_str())
                .unwrap_or("");
            match read_resource_uri(uri) {
                Ok((mime, text)) => {
                    let mut item = Json::obj();
                    item.insert("uri".into(), Json::Str(uri.into()));
                    item.insert("mimeType".into(), Json::Str(mime.into()));
                    item.insert("text".into(), Json::Str(text));
                    let mut result = Json::obj();
                    result.insert("contents".into(), Json::Arr(vec![Json::Obj(item)]));
                    ok_resp(id_val, Json::Obj(result))
                }
                Err(e) => err_resp(id_val, -32602, &e),
            }
        }
        _ => err_resp(id_val, -32601, &format!("method not found: {method}")),
    };
    Some(resp)
}

fn ok_resp(id: Json, result: Json) -> String {
    let mut m = Json::obj();
    m.insert("jsonrpc".into(), Json::Str("2.0".into()));
    m.insert("id".into(), id);
    m.insert("result".into(), result);
    Json::Obj(m).to_json_string()
}

fn err_resp(id: Json, code: i64, msg: &str) -> String {
    let mut e = Json::obj();
    e.insert("code".into(), Json::Int(code));
    e.insert("message".into(), Json::Str(msg.into()));
    let mut m = Json::obj();
    m.insert("jsonrpc".into(), Json::Str("2.0".into()));
    m.insert("id".into(), id);
    m.insert("error".into(), Json::Obj(e));
    Json::Obj(m).to_json_string()
}

fn tool_ok(text: String) -> Json {
    let mut item = Json::obj();
    item.insert("type".into(), Json::Str("text".into()));
    item.insert("text".into(), Json::Str(text));
    let mut res = Json::obj();
    res.insert("content".into(), Json::Arr(vec![Json::Obj(item)]));
    res.insert("isError".into(), Json::Bool(false));
    Json::Obj(res)
}

fn tool_err(msg: String) -> Json {
    let mut item = Json::obj();
    item.insert("type".into(), Json::Str("text".into()));
    item.insert("text".into(), Json::Str(msg));
    let mut res = Json::obj();
    res.insert("content".into(), Json::Arr(vec![Json::Obj(item)]));
    res.insert("isError".into(), Json::Bool(true));
    Json::Obj(res)
}

fn prop(ty: &str, desc: &str) -> Json {
    let mut m = Json::obj();
    m.insert("type".into(), Json::Str(ty.into()));
    m.insert("description".into(), Json::Str(desc.into()));
    Json::Obj(m)
}

fn make_tool(
    name: &str,
    desc: &str,
    props: Vec<(&str, Json)>,
    required: &[&str],
    destructive: bool,
    read_only: bool,
) -> Json {
    let mut pmap = Json::obj();
    for (k, v) in props {
        pmap.insert(k.into(), v);
    }
    let req_arr: Vec<Json> = required.iter().map(|s| Json::Str((*s).into())).collect();
    let mut schema = Json::obj();
    schema.insert("type".into(), Json::Str("object".into()));
    schema.insert("properties".into(), Json::Obj(pmap));
    if !req_arr.is_empty() {
        schema.insert("required".into(), Json::Arr(req_arr));
    }

    let mut ann = Json::obj();
    ann.insert("readOnlyHint".into(), Json::Bool(read_only));
    ann.insert("destructiveHint".into(), Json::Bool(destructive));

    let mut t = Json::obj();
    t.insert("name".into(), Json::Str(name.into()));
    t.insert("description".into(), Json::Str(desc.into()));
    t.insert("inputSchema".into(), Json::Obj(schema));
    t.insert("annotations".into(), Json::Obj(ann));
    Json::Obj(t)
}

fn tool_definitions() -> Vec<Json> {
    vec![
        make_tool(
            "slate_read_file",
            "Read lines from a UTF-8 file using Slate's zero-copy Piece-Tree Rope.",
            vec![
                ("path", prop("string", "File path")),
                ("start_line", prop("integer", "1-based start line (default 1)")),
                ("end_line", prop("integer", "1-based end line (inclusive)")),
            ],
            &["path"],
            false,
            true,
        ),
        make_tool(
            "slate_write_file",
            "Atomically write full UTF-8 content to a file (temp + fsync + ReplaceFileW).",
            vec![
                ("path", prop("string", "File path")),
                ("text", prop("string", "Full file content")),
                ("confirm", prop("boolean", "Must be true to overwrite an existing file")),
            ],
            &["path", "text"],
            true,
            false,
        ),
        make_tool(
            "slate_edit_file",
            "Edit a file by line range, insert line, append, or search/replace with optional CRC32C check.",
            vec![
                ("path", prop("string", "File path")),
                ("start_line", prop("integer", "1-based start line for replacement")),
                ("end_line", prop("integer", "1-based end line for replacement")),
                ("insert_line", prop("integer", "1-based line to insert before")),
                ("append", prop("boolean", "Append text to end of file")),
                ("old_text", prop("string", "Search string to replace")),
                ("text", prop("string", "Replacement or inserted text")),
                ("expected_crc32c", prop("string", "Optional 8-char hex CRC32C guard against stale overwrites")),
            ],
            &["path", "text"],
            false,
            false,
        ),
        make_tool(
            "slate_search_file",
            "Search a file via literal or linear-time Thompson NFA regex without ReDoS.",
            vec![
                ("path", prop("string", "File path")),
                ("query", prop("string", "Search pattern")),
                ("regex", prop("boolean", "Interpret query as regex")),
                ("case_sensitive", prop("boolean", "Case-sensitive search")),
                ("max_results", prop("integer", "Max matches (default 100)")),
            ],
            &["path", "query"],
            false,
            true,
        ),
        make_tool(
            "slate_file_info",
            "Inspect file byte count, lines, UTF-16 count, EOL, BOM, and CRC32C.",
            vec![("path", prop("string", "File path"))],
            &["path"],
            false,
            true,
        ),
        make_tool(
            "slate_live_tabs",
            "List open tabs in the running Slate GUI window (ephemeral ghost tabs report redacted metadata).",
            vec![],
            &[],
            false,
            true,
        ),
        make_tool(
            "slate_live_read",
            "Read lines from an open non-ephemeral tab in the running Slate GUI window.",
            vec![
                ("tab", prop("integer", "0-based tab index (default active tab)")),
                ("start_line", prop("integer", "1-based start line")),
                ("end_line", prop("integer", "1-based end line")),
            ],
            &[],
            false,
            true,
        ),
        make_tool(
            "slate_live_edit",
            "Insert or replace lines inside a live non-ephemeral tab in the running Slate window (records undo step in HistoryTree).",
            vec![
                ("tab", prop("integer", "0-based tab index (default active)")),
                ("start_line", prop("integer", "1-based start line for replace_lines")),
                ("end_line", prop("integer", "1-based end line for replace_lines")),
                ("line", prop("integer", "1-based line for insert")),
                ("append", prop("boolean", "Append to end of live tab")),
                ("text", prop("string", "Text to insert/replace")),
            ],
            &["text"],
            false,
            false,
        ),
        make_tool(
            "slate_live_open",
            "Open a file and optionally jump to a line inside the running Slate GUI window.",
            vec![
                ("path", prop("string", "File path")),
                ("line", prop("integer", "1-based line to jump to")),
            ],
            &["path"],
            false,
            false,
        ),
        make_tool(
            "slate_vault_search",
            "Hybrid SQLite FTS5 BM25 + AVX2 vector RRF search across Vault markdown notes.",
            vec![
                ("query", prop("string", "Search query")),
                ("tag", prop("string", "Optional #tag filter")),
                ("limit", prop("integer", "Max results (default 20)")),
            ],
            &["query"],
            false,
            true,
        ),
        make_tool(
            "slate_vault_list",
            "List active or trashed Vault markdown notes sorted by pin and recency.",
            vec![
                ("tag", prop("string", "Optional #tag filter")),
                ("trashed", prop("boolean", "List .trash notes instead of active")),
                ("limit", prop("integer", "Max results (default 50)")),
            ],
            &[],
            false,
            true,
        ),
        make_tool(
            "slate_vault_tasks",
            "List open or completed markdown tasks (- [ ] / - [x]) across the Vault.",
            vec![
                ("include_done", prop("boolean", "Include completed [x] tasks (default false)")),
                ("limit", prop("integer", "Max tasks (default 100)")),
            ],
            &[],
            false,
            true,
        ),
        make_tool(
            "slate_vault_capture",
            "Quick-capture a thought or `todo:` task to today's Daily note, or create a titled Vault note.",
            vec![
                ("text", prop("string", "Note body or capture text")),
                ("title", prop("string", "Optional title (creates standalone note when provided)")),
                ("board", prop("string", "Optional board column (e.g. Inbox, Active, Done)")),
                ("tags", prop("string", "Optional comma-separated tags")),
            ],
            &["text"],
            false,
            false,
        ),
        make_tool(
            "slate_vault_toggle_task",
            "Toggle a markdown task checkbox (- [ ] <-> - [x]) at a 1-based line in a Vault note.",
            vec![
                ("path", prop("string", "Absolute or Vault-relative note path")),
                ("line", prop("integer", "1-based line number of the task")),
            ],
            &["path", "line"],
            false,
            false,
        ),
        make_tool(
            "slate_vault_format",
            "Smart-format raw text into structured Markdown headings, checkboxes, bullets, and callouts.",
            vec![("text", prop("string", "Raw text or markdown to format"))],
            &["text"],
            false,
            true,
        ),
        make_tool(
            "slate_vault_merge",
            "Non-interleaving 3-way line merge for human + AI collaborative edits.",
            vec![
                ("base", prop("string", "Common ancestor text")),
                ("ours", prop("string", "Local version text")),
                ("theirs", prop("string", "Incoming version text")),
            ],
            &["base", "ours", "theirs"],
            false,
            true,
        ),
    ]
}

fn execute_tool(name: &str, args: Option<&Json>) -> Result<String, String> {
    let get_str = |k: &str| args.and_then(|a| a.get(k)).and_then(|x| x.as_str()).map(|s| s.to_owned());
    let get_u64 = |k: &str| args.and_then(|a| a.get(k)).and_then(|x| x.as_u64());
    let get_bool = |k: &str| args.and_then(|a| a.get(k)).and_then(|x| x.as_bool()).unwrap_or(false);

    match name {
        "slate_read_file" => {
            let path = get_str("path").ok_or("missing path")?;
            let loaded = load_file(Path::new(&path)).map_err(|e| e.to_string())?;
            let mut engine = loaded.engine;
            engine.finish_indexing();
            let total = engine.line_count();
            let s1 = get_u64("start_line").unwrap_or(1) as usize;
            let e1 = get_u64("end_line").unwrap_or(total as u64) as usize;
            let s0 = s1.saturating_sub(1).min(total.saturating_sub(1));
            let e0 = e1.saturating_sub(1).min(total.saturating_sub(1));
            let text = if e0 >= s0 {
                let bs = engine.line_start_byte(s0);
                let be = engine.line_end_byte(e0, true);
                engine.slice_to_string(bs, be.min(bs + 2 * 1024 * 1024))
            } else {
                String::new()
            };
            let mut m = Json::obj();
            m.insert("lines".into(), Json::Int(total as i64));
            m.insert("start_line".into(), Json::Int((s0 + 1) as i64));
            m.insert("end_line".into(), Json::Int((e0 + 1) as i64));
            m.insert("crc32c".into(), Json::Str(format!("{:08x}", engine.crc32c())));
            m.insert("text".into(), Json::Str(text));
            Ok(Json::Obj(m).to_json_string())
        }
        "slate_write_file" => {
            let path = get_str("path").ok_or("missing path")?;
            let text = get_str("text").ok_or("missing text")?;
            let p = Path::new(&path);
            if p.exists() && !get_bool("confirm") {
                return Err("elicitation_required: file exists; re-call with confirm=true after user confirmation".into());
            }
            let engine = TextEngine::from_text(&text);
            save_atomic(p, &engine, false).map_err(|e| e.to_string())?;
            Ok(format!(r#"{{"ok":true,"bytes":{},"crc32c":"{:08x}"}}"#, engine.len_bytes(), engine.crc32c()))
        }
        "slate_edit_file" => {
            let path = get_str("path").ok_or("missing path")?;
            let text = get_str("text").ok_or("missing text")?;
            let loaded = load_file(Path::new(&path)).map_err(|e| e.to_string())?;
            let mut engine = loaded.engine;
            engine.finish_indexing();
            if let Some(exp) = get_str("expected_crc32c") {
                let actual = format!("{:08x}", engine.crc32c());
                if !actual.eq_ignore_ascii_case(&exp) {
                    return Err(format!("conflict: file crc32c is {actual}, expected {exp}"));
                }
            }
            let edits = if let Some(old) = get_str("old_text") {
                replace_all(&mut engine, &old, &text, SearchOptions::default())?
            } else if let Some(s1) = get_u64("start_line") {
                let e1 = get_u64("end_line").unwrap_or(s1);
                if e1 < s1 {
                    return Err("start_line must be <= end_line".into());
                }
                let total = engine.line_count();
                let s0 = (s1 as usize).saturating_sub(1).min(total.saturating_sub(1));
                let e0 = (e1 as usize).saturating_sub(1).min(total.saturating_sub(1));
                let bs = engine.line_start_byte(s0);
                let be = engine.line_end_byte(e0, false);
                engine.replace(bs, be, &text);
                1
            } else if let Some(l1) = get_u64("insert_line") {
                let l0 = (l1 as usize).saturating_sub(1).min(engine.line_count().saturating_sub(1));
                let bs = engine.line_start_byte(l0);
                engine.insert(bs, &text);
                1
            } else if get_bool("append") {
                let end = engine.len_bytes();
                engine.insert(end, &text);
                1
            } else {
                return Err("specify start_line, insert_line, append, or old_text".into());
            };
            save_atomic(Path::new(&path), &engine, loaded.has_bom).map_err(|e| e.to_string())?;
            Ok(format!(r#"{{"ok":true,"edits":{edits},"bytes":{},"lines":{},"crc32c":"{:08x}"}}"#, engine.len_bytes(), engine.line_count(), engine.crc32c()))
        }
        "slate_search_file" => {
            let path = get_str("path").ok_or("missing path")?;
            let query = get_str("query").ok_or("missing query")?;
            let loaded = load_file(Path::new(&path)).map_err(|e| e.to_string())?;
            let mut engine = loaded.engine;
            engine.finish_indexing();
            let opts = SearchOptions {
                regex: get_bool("regex"),
                case_sensitive: get_bool("case_sensitive"),
                max_results: get_u64("max_results").unwrap_or(100) as usize,
            };
            let hits = find_all(&engine, &query, opts)?;
            let arr = hits
                .iter()
                .map(|h| {
                    let (ln, cb) = engine.byte_to_line_col(h.start);
                    let mut m = Json::obj();
                    m.insert("line".into(), Json::Int((ln + 1) as i64));
                    m.insert("col_byte".into(), Json::Int((cb + 1) as i64));
                    m.insert("text".into(), Json::Str(engine.line_text(ln)));
                    Json::Obj(m)
                })
                .collect();
            let mut root = Json::obj();
            root.insert("count".into(), Json::Int(hits.len() as i64));
            root.insert("matches".into(), Json::Arr(arr));
            Ok(Json::Obj(root).to_json_string())
        }
        "slate_file_info" => {
            let path = get_str("path").ok_or("missing path")?;
            let loaded = load_file(Path::new(&path)).map_err(|e| e.to_string())?;
            let mut engine = loaded.engine;
            engine.finish_indexing();
            let mut m = Json::obj();
            m.insert("bytes".into(), Json::Int(engine.len_bytes() as i64));
            m.insert("utf16".into(), Json::Int(engine.len_utf16() as i64));
            m.insert("lines".into(), Json::Int(engine.line_count() as i64));
            m.insert("eol".into(), Json::Str(engine.detect_line_ending().label().into()));
            m.insert("bom".into(), Json::Bool(loaded.has_bom));
            m.insert("crc32c".into(), Json::Str(format!("{:08x}", engine.crc32c())));
            Ok(Json::Obj(m).to_json_string())
        }
        "slate_live_tabs" => send_request(r#"{"cmd":"tabs"}"#),
        "slate_live_read" => {
            let mut m = Json::obj();
            m.insert("cmd".into(), Json::Str("read".into()));
            if let Some(t) = get_u64("tab") {
                m.insert("tab".into(), Json::Int(t as i64));
            }
            if let Some(s) = get_u64("start_line") {
                m.insert("start_line".into(), Json::Int(s as i64));
            }
            if let Some(e) = get_u64("end_line") {
                m.insert("end_line".into(), Json::Int(e as i64));
            }
            send_request(&Json::Obj(m).to_json_string())
        }
        "slate_live_edit" => {
            let text = get_str("text").ok_or("missing text")?;
            let mut m = Json::obj();
            if let Some(t) = get_u64("tab") {
                m.insert("tab".into(), Json::Int(t as i64));
            }
            m.insert("text".into(), Json::Str(text));
            if get_bool("append") {
                m.insert("cmd".into(), Json::Str("append".into()));
            } else if let Some(s1) = get_u64("start_line") {
                m.insert("cmd".into(), Json::Str("replace_lines".into()));
                m.insert("start_line".into(), Json::Int(s1 as i64));
                m.insert("end_line".into(), Json::Int(get_u64("end_line").unwrap_or(s1) as i64));
            } else {
                m.insert("cmd".into(), Json::Str("insert".into()));
                if let Some(l) = get_u64("line") {
                    m.insert("line".into(), Json::Int(l as i64));
                }
            }
            send_request(&Json::Obj(m).to_json_string())
        }
        "slate_live_open" => {
            let path = get_str("path").ok_or("missing path")?;
            let mut m = Json::obj();
            m.insert("cmd".into(), Json::Str("open".into()));
            m.insert("path".into(), Json::Str(path));
            if let Some(l) = get_u64("line") {
                m.insert("line".into(), Json::Int(l as i64));
            }
            send_request(&Json::Obj(m).to_json_string())
        }
        "slate_vault_search" => {
            let query = get_str("query").ok_or("missing query")?;
            let tag = get_str("tag");
            let limit = get_u64("limit").unwrap_or(20) as usize;
            let (_, _, mut store) = VaultStore::open_configured();
            let _ = store.sync_vault(false);
            let hits = store.search_hybrid(&query, tag.as_deref(), false, limit);
            let arr: Vec<Json> = hits
                .into_iter()
                .map(|h| {
                    let mut o = note_summary_json(&h.note);
                    if let Json::Obj(ref mut map) = o {
                        map.insert("score".into(), Json::Num(h.score as f64));
                    }
                    o
                })
                .collect();
            let mut out = Json::obj();
            out.insert("vault_root".into(), Json::Str(store.vault_root.to_string_lossy().into_owned()));
            out.insert("results".into(), Json::Arr(arr));
            Ok(Json::Obj(out).to_json_string())
        }
        "slate_vault_list" => {
            let tag = get_str("tag");
            let trashed = get_bool("trashed");
            let limit = get_u64("limit").unwrap_or(50) as usize;
            let (_, _, mut store) = VaultStore::open_configured();
            let _ = store.sync_vault(false);
            let notes = store.list_notes(trashed, tag.as_deref(), limit);
            let arr: Vec<Json> = notes.iter().map(note_summary_json).collect();
            let mut out = Json::obj();
            out.insert("vault_root".into(), Json::Str(store.vault_root.to_string_lossy().into_owned()));
            out.insert("notes".into(), Json::Arr(arr));
            Ok(Json::Obj(out).to_json_string())
        }
        "slate_vault_tasks" => {
            let include_done = get_bool("include_done");
            let limit = get_u64("limit").unwrap_or(100) as usize;
            let (_, _, mut store) = VaultStore::open_configured();
            let _ = store.sync_vault(false);
            let tasks = store.list_tasks(include_done, limit);
            let arr: Vec<Json> = tasks
                .into_iter()
                .map(|t| {
                    let mut m = Json::obj();
                    m.insert("rel_path".into(), Json::Str(t.rel_path));
                    m.insert("abs_path".into(), Json::Str(t.abs_path.to_string_lossy().into_owned()));
                    m.insert("note_title".into(), Json::Str(t.note_title));
                    m.insert("line".into(), Json::Int((t.line_num + 1) as i64));
                    m.insert("done".into(), Json::Bool(t.done));
                    m.insert("text".into(), Json::Str(t.text));
                    if !t.due.is_empty() {
                        m.insert("due".into(), Json::Str(t.due));
                    }
                    Json::Obj(m)
                })
                .collect();
            let mut out = Json::obj();
            out.insert("tasks".into(), Json::Arr(arr));
            Ok(Json::Obj(out).to_json_string())
        }
        "slate_vault_capture" => {
            let text = get_str("text").ok_or("missing text")?;
            let (_, _, mut store) = VaultStore::open_configured();
            let path = if let Some(title) = get_str("title").filter(|s| !s.trim().is_empty()) {
                let board = get_str("board");
                let tags: Vec<String> = get_str("tags")
                    .unwrap_or_default()
                    .split(',')
                    .map(|s| s.trim().trim_start_matches('#').to_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
                store.create_note(&title, &text, board.as_deref(), CardColor::None, &tags)?
            } else {
                store.quick_capture(&text)?
            };
            let mut m = Json::obj();
            m.insert("ok".into(), Json::Bool(true));
            m.insert("path".into(), Json::Str(path.to_string_lossy().into_owned()));
            Ok(Json::Obj(m).to_json_string())
        }
        "slate_vault_toggle_task" => {
            let raw_p = get_str("path").ok_or("missing path")?;
            let line1 = get_u64("line").ok_or("missing 1-based line")? as usize;
            let (_, _, mut store) = VaultStore::open_configured();
            let cand = if Path::new(&raw_p).is_absolute() {
                Path::new(&raw_p).to_path_buf()
            } else {
                store.vault_root.join(&raw_p)
            };
            let p = slate_core::verify_inside_vault(&store.vault_root, &cand)?;
            let done = store.toggle_task(&p, line1.saturating_sub(1))?;
            let mut m = Json::obj();
            m.insert("ok".into(), Json::Bool(true));
            m.insert("done".into(), Json::Bool(done));
            m.insert("path".into(), Json::Str(p.to_string_lossy().into_owned()));
            Ok(Json::Obj(m).to_json_string())
        }
        "slate_vault_format" => {
            let text = get_str("text").ok_or("missing text")?;
            let formatted = slate_core::smart_format_note(&text);
            let mut m = Json::obj();
            m.insert("formatted".into(), Json::Str(formatted));
            Ok(Json::Obj(m).to_json_string())
        }
        "slate_vault_merge" => {
            let base = get_str("base").ok_or("missing base")?;
            let ours = get_str("ours").ok_or("missing ours")?;
            let theirs = get_str("theirs").ok_or("missing theirs")?;
            let res = slate_core::merge_three_way(&base, &ours, &theirs);
            let mut m = Json::obj();
            m.insert("text".into(), Json::Str(res.text));
            m.insert("conflicts".into(), Json::Int(res.conflicts as i64));
            Ok(Json::Obj(m).to_json_string())
        }
        _ => Err(format!("unknown tool: {name}")),
    }
}

fn note_summary_json(n: &VaultNoteSummary) -> Json {
    let mut m = Json::obj();
    m.insert("rel_path".into(), Json::Str(n.rel_path.clone()));
    m.insert("abs_path".into(), Json::Str(n.abs_path.to_string_lossy().into_owned()));
    m.insert("title".into(), Json::Str(n.title.clone()));
    m.insert("excerpt".into(), Json::Str(n.excerpt.clone()));
    m.insert(
        "tags".into(),
        Json::Arr(n.tags.iter().map(|t| Json::Str(t.clone())).collect()),
    );
    m.insert("pinned".into(), Json::Bool(n.pinned));
    if n.color != CardColor::None {
        m.insert("color".into(), Json::Str(n.color.as_str().into()));
    }
    if !n.board.is_empty() {
        m.insert("board".into(), Json::Str(n.board.clone()));
    }
    if !n.due.is_empty() {
        m.insert("due".into(), Json::Str(n.due.clone()));
    }
    m.insert("open_tasks".into(), Json::Int(n.open_tasks as i64));
    m.insert("done_tasks".into(), Json::Int(n.done_tasks as i64));
    Json::Obj(m)
}

fn list_open_resources() -> Vec<Json> {
    let Ok(resp) = send_request(r#"{"cmd":"tabs"}"#) else {
        return Vec::new();
    };
    let Ok(v) = Json::parse(&resp) else {
        return Vec::new();
    };
    let Some(Json::Arr(tabs)) = v.get("tabs") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for t in tabs {
        if t.get("ephemeral").and_then(|x| x.as_bool()).unwrap_or(false) {
            continue;
        }
        let idx = t.get("index").and_then(|x| x.as_i64()).unwrap_or(0);
        let title = t.get("title").and_then(|x| x.as_str()).unwrap_or("Untitled");
        let mut r = Json::obj();
        r.insert("uri".into(), Json::Str(format!("slate://tab/{idx}")));
        r.insert("name".into(), Json::Str(title.into()));
        r.insert("mimeType".into(), Json::Str("text/markdown".into()));
        out.push(Json::Obj(r));
    }
    out
}

fn read_resource_uri(uri: &str) -> Result<(String, String), String> {
    let idx_s = uri
        .strip_prefix("slate://tab/")
        .ok_or("unsupported resource URI")?;
    let idx = idx_s.parse::<i64>().map_err(|_| "invalid tab index")?;
    let req = format!(r#"{{"cmd":"read","tab":{idx}}}"#);
    let resp = send_request(&req)?;
    let parsed = Json::parse(&resp)?;
    if !parsed.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) {
        return Err(parsed
            .get("error")
            .and_then(|x| x.as_str())
            .unwrap_or("read failed")
            .to_owned());
    }
    let text = parsed
        .get("text")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_owned();
    Ok(("text/markdown".to_owned(), text))
}
