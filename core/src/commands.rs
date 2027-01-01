use crate::json_mini::Json;

/// Single source of truth for slash commands, palette actions, and note templates
/// shared identically across Windows and Android.
#[derive(Clone, Copy, Debug)]
pub struct SlashOptionSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct PaletteCommandSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub shortcut: &'static str,
}

pub const SLASH_COMMANDS: &[SlashOptionSpec] = &[
    SlashOptionSpec { id: "h1", label: "Title Heading", hint: "Large" },
    SlashOptionSpec { id: "h2", label: "Section Heading", hint: "Medium" },
    SlashOptionSpec { id: "task", label: "Checklist Item", hint: "To-do" },
    SlashOptionSpec { id: "bullet", label: "Bullet List", hint: "List" },
    SlashOptionSpec { id: "num", label: "Numbered List", hint: "1. 2. 3." },
    SlashOptionSpec { id: "table", label: "Table (3×3)", hint: "Grid" },
    SlashOptionSpec { id: "quote", label: "Quote", hint: "Indent" },
    SlashOptionSpec { id: "highlight", label: "Highlight", hint: "==mark==" },
    SlashOptionSpec { id: "code", label: "Code Block", hint: "Monospace" },
    SlashOptionSpec { id: "callout", label: "Callout Box", hint: "Highlight" },
    SlashOptionSpec { id: "divider", label: "Divider Line", hint: "Separator" },
    SlashOptionSpec { id: "image", label: "Insert Photo…", hint: "Image" },
    SlashOptionSpec { id: "sketch", label: "Draw Sketch", hint: "Freehand" },
    SlashOptionSpec { id: "voice", label: "Voice Recording", hint: "Audio" },
    SlashOptionSpec { id: "meeting", label: "Meeting Notes Template", hint: "Template" },
    SlashOptionSpec { id: "brief", label: "Project Brief Template", hint: "Template" },
    SlashOptionSpec { id: "today", label: "Today's Date", hint: "Date" },
    SlashOptionSpec { id: "wikilink", label: "Link to Note", hint: "[[Note]]" },
];

pub const PALETTE_SPECS: &[PaletteCommandSpec] = &[
    PaletteCommandSpec { id: "new_tab", label: "New Tab", shortcut: "Ctrl+N" },
    PaletteCommandSpec { id: "vault_new", label: "New Vault Note", shortcut: "Ctrl+Alt+N" },
    PaletteCommandSpec { id: "new_folder", label: "New Folder", shortcut: "Ctrl+Shift+F" },
    PaletteCommandSpec { id: "quick_capture", label: "Quick Note", shortcut: "Ctrl+Shift+N" },
    PaletteCommandSpec { id: "toggle_split", label: "Toggle Split View", shortcut: "Ctrl+Alt+S" },
    PaletteCommandSpec { id: "align_left", label: "Align Left", shortcut: "Ctrl+L" },
    PaletteCommandSpec { id: "align_center", label: "Align Center", shortcut: "Ctrl+E" },
    PaletteCommandSpec { id: "align_right", label: "Align Right", shortcut: "Ctrl+R" },
    PaletteCommandSpec { id: "align_justify", label: "Justify Paragraph", shortcut: "Ctrl+Shift+J" },
    PaletteCommandSpec { id: "undo", label: "Undo", shortcut: "Ctrl+Z" },
    PaletteCommandSpec { id: "redo", label: "Redo", shortcut: "Ctrl+Y" },
    PaletteCommandSpec { id: "toggle_underline", label: "Underline", shortcut: "Ctrl+U" },
    PaletteCommandSpec { id: "toggle_strike", label: "Strikethrough", shortcut: "Ctrl+Shift+X" },
    PaletteCommandSpec { id: "text_color", label: "Text Color…", shortcut: "" },
    PaletteCommandSpec { id: "indent", label: "Indent Line / List", shortcut: "Tab" },
    PaletteCommandSpec { id: "outdent", label: "Outdent Line / List", shortcut: "Shift+Tab" },
    PaletteCommandSpec { id: "clear_format", label: "Clear Inline Formatting", shortcut: "" },
    PaletteCommandSpec { id: "smart_format", label: "Smart Format Note", shortcut: "Alt+Shift+F" },
    PaletteCommandSpec { id: "daily_note", label: "Open Today's Daily Note", shortcut: "Ctrl+Alt+T" },
    PaletteCommandSpec { id: "rollover_tasks", label: "Rollover Unfinished Tasks to Today", shortcut: "" },
    PaletteCommandSpec { id: "new_from_template", label: "New Note from Template…", shortcut: "" },
    PaletteCommandSpec { id: "ocr_image", label: "Extract Text from Selected Image (OCR)", shortcut: "" },
    PaletteCommandSpec { id: "format_painter", label: "Format Painter (Copy / Apply Style)", shortcut: "Alt+Shift+C" },
    PaletteCommandSpec { id: "paste_as_table", label: "Paste Spreadsheet / CSV as Table", shortcut: "" },
    PaletteCommandSpec { id: "copy_action_items", label: "Copy Meeting Action Items Summary", shortcut: "" },
    PaletteCommandSpec { id: "backlinks", label: "Show Backlinks (Notes Linking Here)", shortcut: "Ctrl+Shift+B" },
    PaletteCommandSpec { id: "history_timeline", label: "Version History Timeline", shortcut: "Alt+H" },
    PaletteCommandSpec { id: "print_note", label: "Print Note…", shortcut: "Ctrl+Shift+P" },
    PaletteCommandSpec { id: "reading_mode", label: "Toggle Reading Mode", shortcut: "F11" },
    PaletteCommandSpec { id: "line_spacing_cycle", label: "Cycle Line Spacing (Compact / Normal / Relaxed)", shortcut: "" },
    PaletteCommandSpec { id: "vault_toggle", label: "Show / Hide Folders Sidebar", shortcut: "Ctrl+\\" },
    PaletteCommandSpec { id: "vertical_tabs", label: "Toggle Vertical Tabs", shortcut: "Ctrl+Alt+V" },
    PaletteCommandSpec { id: "insert_image", label: "Insert Photo…", shortcut: "" },
    PaletteCommandSpec { id: "insert_table", label: "Insert Table (3×3)", shortcut: "" },
    PaletteCommandSpec { id: "tpl_meeting", label: "Template: Meeting Notes", shortcut: "" },
    PaletteCommandSpec { id: "tpl_brief", label: "Template: Project Brief", shortcut: "" },
    PaletteCommandSpec { id: "open_sketch", label: "Draw Sketch", shortcut: "" },
    PaletteCommandSpec { id: "voice_toggle", label: "Start / Stop Voice Recording", shortcut: "" },
    PaletteCommandSpec { id: "export_pdf", label: "Export as PDF…", shortcut: "" },
    PaletteCommandSpec { id: "share_menu", label: "Share / Export Note", shortcut: "" },
    PaletteCommandSpec { id: "lock_note", label: "Lock / Unlock Note", shortcut: "" },
    PaletteCommandSpec { id: "clean_md", label: "Toggle Rich Clean / Markdown Source", shortcut: "Ctrl+Alt+M" },
    PaletteCommandSpec { id: "focus_mode", label: "Focus Mode (Dim Unfocused)", shortcut: "Ctrl+Alt+Z" },
    PaletteCommandSpec { id: "outline", label: "Go to Heading / Outline", shortcut: "Ctrl+Shift+O" },
    PaletteCommandSpec { id: "comment", label: "Toggle Line / Block Comment", shortcut: "Ctrl+/" },
    PaletteCommandSpec { id: "join_lines", label: "Join Selected Lines", shortcut: "Ctrl+J" },
    PaletteCommandSpec { id: "expand_sel", label: "Expand Selection", shortcut: "Alt+Shift+E" },
    PaletteCommandSpec { id: "toggle_fold", label: "Fold / Unfold Section", shortcut: "Ctrl+Shift+[" },
    PaletteCommandSpec { id: "unfold_all", label: "Unfold All Sections", shortcut: "" },
    PaletteCommandSpec { id: "sort_asc", label: "Sort Lines Ascending (A-Z)", shortcut: "" },
    PaletteCommandSpec { id: "sort_desc", label: "Sort Lines Descending (Z-A)", shortcut: "" },
    PaletteCommandSpec { id: "dedup_lines", label: "Remove Duplicate Lines", shortcut: "" },
    PaletteCommandSpec { id: "trim_ws", label: "Trim Trailing Whitespace", shortcut: "" },
    PaletteCommandSpec { id: "case_upper", label: "Transform to UPPERCASE", shortcut: "" },
    PaletteCommandSpec { id: "case_lower", label: "Transform to lowercase", shortcut: "" },
    PaletteCommandSpec { id: "case_title", label: "Transform to Title Case", shortcut: "" },
    PaletteCommandSpec { id: "find", label: "Find in Note", shortcut: "Ctrl+F" },
    PaletteCommandSpec { id: "replace", label: "Find & Replace", shortcut: "Ctrl+H" },
    PaletteCommandSpec { id: "vault_tasks", label: "View Tasks", shortcut: "" },
    PaletteCommandSpec { id: "theme_paper", label: "Theme: Paper", shortcut: "" },
    PaletteCommandSpec { id: "theme_sepia", label: "Theme: Sepia", shortcut: "" },
    PaletteCommandSpec { id: "theme_mint", label: "Theme: Mint", shortcut: "" },
    PaletteCommandSpec { id: "theme_blush", label: "Theme: Sakura", shortcut: "" },
    PaletteCommandSpec { id: "theme_sandstone", label: "Theme: Sand", shortcut: "" },
    PaletteCommandSpec { id: "theme_graphite", label: "Theme: Graphite", shortcut: "" },
    PaletteCommandSpec { id: "theme_midnight", label: "Theme: Midnight", shortcut: "" },
    PaletteCommandSpec { id: "theme_everforest", label: "Theme: Forest", shortcut: "" },
    PaletteCommandSpec { id: "theme_rosepine", label: "Theme: Rose", shortcut: "" },
    PaletteCommandSpec { id: "theme_oled", label: "Theme: OLED", shortcut: "" },
    PaletteCommandSpec { id: "theme_cycle", label: "Switch Theme", shortcut: "Ctrl+Shift+T" },
];

pub const TABLE_TEMPLATE_3X3: &str =
    "|     |     |     |\n| --- | --- | --- |\n|     |     |     |\n";

pub fn meeting_template(date_iso: &str) -> String {
    format!(
        "# Meeting Notes — {date_iso}\n\n## Attendees\n- \n\n## Agenda\n1. \n\n## Action Items\n- [ ] \n"
    )
}

pub fn project_brief_template() -> String {
    "# Project Brief\n\n> [!NOTE] Executive Summary\n\n## Milestones\n| Milestone | Owner | Target |\n| --- | --- | --- |\n|     |     |     |\n\n## Next Steps\n- [ ] \n".to_owned()
}

/// Expands `{{date}}` and `{{title}}` template placeholders identically on Windows and Android.
pub fn expand_template(raw: &str, date_iso: &str, title: &str) -> String {
    raw.replace("{{date}}", date_iso).replace("{{title}}", title)
}

/// Extracts unique non-empty unfinished task lines (`- [ ] ...` / `* [ ] ...`) outside code fences.
pub fn extract_unfinished_tasks(markdown: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut in_fence = false;
    for raw_line in markdown.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let body = trimmed
            .strip_prefix("- [ ] ")
            .or_else(|| trimmed.strip_prefix("* [ ] "));
        if let Some(task_body) = body {
            let clean = task_body.trim();
            if !clean.is_empty() && seen.insert(clean.to_owned()) {
                out.push(format!("- [ ] {clean}"));
            }
        }
    }
    out
}

/// Builds a clean Daily Note with optional rolled-over unfinished tasks from the previous day.
pub fn build_daily_note_content(date_iso: &str, rolled_tasks: &[String]) -> String {
    let mut out = format!("# {date_iso}\n\n## Today's Focus\n- \n\n## Tasks\n");
    if rolled_tasks.is_empty() {
        out.push_str("- [ ] \n");
    } else {
        for task in rolled_tasks {
            out.push_str(task.trim_end());
            out.push('\n');
        }
    }
    out.push_str("\n## Notes\n\n");
    out
}

pub fn slash_expansion(id: &str, date_iso: &str) -> Option<String> {
    match id {
        "h1" => Some("# ".to_owned()),
        "h2" => Some("## ".to_owned()),
        "task" => Some("- [ ] ".to_owned()),
        "bullet" => Some("- ".to_owned()),
        "num" | "numbered" => Some("1. ".to_owned()),
        "table" => Some(TABLE_TEMPLATE_3X3.to_owned()),
        "quote" => Some("> ".to_owned()),
        "highlight" => Some("==highlight==".to_owned()),
        "code" => Some("```\n\n```".to_owned()),
        "callout" => Some("> [!NOTE] ".to_owned()),
        "divider" => Some("---\n".to_owned()),
        "meeting" | "tpl_meeting" => Some(meeting_template(date_iso)),
        "brief" | "tpl_brief" => Some(project_brief_template()),
        "today" => Some(date_iso.to_owned()),
        "wikilink" => Some("[[".to_owned()),
        _ => None,
    }
}

pub fn commands_registry_json() -> String {
    let slash_arr: Vec<Json> = SLASH_COMMANDS
        .iter()
        .map(|s| {
            let mut o = Json::obj();
            o.insert("id".to_owned(), Json::Str(s.id.to_owned()));
            o.insert("label".to_owned(), Json::Str(s.label.to_owned()));
            o.insert("hint".to_owned(), Json::Str(s.hint.to_owned()));
            Json::Obj(o)
        })
        .collect();
    let pal_arr: Vec<Json> = PALETTE_SPECS
        .iter()
        .map(|p| {
            let mut o = Json::obj();
            o.insert("id".to_owned(), Json::Str(p.id.to_owned()));
            o.insert("label".to_owned(), Json::Str(p.label.to_owned()));
            o.insert("shortcut".to_owned(), Json::Str(p.shortcut.to_owned()));
            Json::Obj(o)
        })
        .collect();
    let mut root = Json::obj();
    root.insert("slash".to_owned(), Json::Arr(slash_arr));
    root.insert("palette".to_owned(), Json::Arr(pal_arr));
    Json::Obj(root).to_json_string()
}

/// Extracts unique non-empty action items (`- [ ]`, `* [ ]`, `TODO:`, `ACTION:`, `TASK:`)
/// outside code fences — great for pasting clean follow-ups into Outlook/Teams/Slack.
pub fn extract_meeting_action_items(markdown: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut in_fence = false;
    let mut fence_ch = b'`';
    let mut fence_len = 0usize;
    for raw_line in markdown.lines() {
        let trimmed = raw_line.trim();
        if let Some((fc, fl)) = crate::rich_doc::parse_fence_marker(trimmed) {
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
        let low = trimmed.to_ascii_lowercase();
        let body = trimmed
            .strip_prefix("- [ ] ")
            .or_else(|| trimmed.strip_prefix("* [ ] "))
            .or_else(|| low.strip_prefix("todo:").map(|r| &trimmed[trimmed.len() - r.len()..]))
            .or_else(|| low.strip_prefix("action:").map(|r| &trimmed[trimmed.len() - r.len()..]))
            .or_else(|| low.strip_prefix("task:").map(|r| &trimmed[trimmed.len() - r.len()..]));
        if let Some(task_body) = body {
            let clean = task_body.trim();
            let key = clean.to_ascii_lowercase();
            if !clean.is_empty() && seen.insert(key) {
                out.push(format!("- [ ] {clean}"));
            }
        }
    }
    out
}

fn parse_delimited_row(line: &str, sep: char) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(ch);
            }
        } else if ch == '"' && cur.is_empty() {
            in_quotes = true;
        } else if ch == sep {
            fields.push(cur.trim().replace('|', "\\|"));
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    fields.push(cur.trim().replace('|', "\\|"));
    fields
}

/// Converts Excel / Google Sheets TSV (or optionally CSV) clipboard text into a clean
/// Markdown table with RFC-4180 quote handling and escaped pipe characters.
pub fn tsv_or_csv_to_markdown_table(raw: &str, allow_csv: bool) -> Option<String> {
    let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
    let lines: Vec<&str> = clean
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty())
        .collect();
    if lines.len() < 2 || lines.len() > 500 {
        return None;
    }
    let sep = if lines.iter().filter(|l| l.contains('\t')).count() >= 2 {
        '\t'
    } else if allow_csv && lines.iter().filter(|l| l.contains(',')).count() >= 2 {
        ','
    } else {
        return None;
    };
    let rows: Vec<Vec<String>> = lines.iter().map(|l| parse_delimited_row(l, sep)).collect();
    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    if cols < 2 || cols > 24 {
        return None;
    }
    // Require genuine tabular consistency: at least half the rows must have >= 2 cells.
    if rows.iter().filter(|r| r.len() >= 2).count() * 2 < rows.len() {
        return None;
    }
    let mut out = String::new();
    let push_row = |buf: &mut String, row: &[String]| {
        buf.push('|');
        for ci in 0..cols {
            let val = row.get(ci).map(String::as_str).unwrap_or("");
            buf.push(' ');
            buf.push_str(val);
            buf.push_str(" |");
        }
        buf.push('\n');
    };
    push_row(&mut out, &rows[0]);
    out.push('|');
    for _ in 0..cols {
        out.push_str(" --- |");
    }
    out.push('\n');
    for r in &rows[1..] {
        push_row(&mut out, r);
    }
    Some(out)
}

/// VS Code QuickInput-style subsequence fuzzy matcher returning `(score, matched_utf16_indices)`.
pub fn fuzzy_match_utf16(query: &str, candidate: &str) -> Option<(i32, Vec<usize>)> {
    let q: Vec<char> = query.trim().chars().flat_map(|c| c.to_lowercase()).collect();
    if q.is_empty() {
        return Some((0, Vec::new()));
    }
    let mut cand_chars: Vec<(usize, char, char)> = Vec::new();
    let mut u16_pos = 0usize;
    for ch in candidate.chars() {
        let ch_u16 = ch.len_utf16();
        for low in ch.to_lowercase() {
            cand_chars.push((u16_pos, ch, low));
        }
        u16_pos += ch_u16;
    }
    let mut matched = Vec::with_capacity(q.len());
    let mut score = 0i32;
    let mut qi = 0usize;
    let mut prev_idx: Option<usize> = None;

    for (ci, &(pos_u16, orig, low)) in cand_chars.iter().enumerate() {
        if qi < q.len() && low == q[qi] {
            matched.push(pos_u16);
            if ci == 0 {
                score += 32;
            } else {
                let prev_ch = cand_chars[ci - 1].1;
                if !prev_ch.is_alphanumeric() || (orig.is_uppercase() && prev_ch.is_lowercase()) {
                    score += 18;
                }
            }
            if prev_idx.map(|p| p + 1 == ci).unwrap_or(false) {
                score += 16;
            } else {
                score += 4;
            }
            prev_idx = Some(ci);
            qi += 1;
        }
    }
    if qi == q.len() {
        score -= (cand_chars.len() as i32).min(40) / 4;
        Some((score, matched))
    } else {
        None
    }
}
