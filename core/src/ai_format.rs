/// Instant offline structural note formatter (0 MB model overhead, deterministic).
/// Converts raw messy text dumps into clean Markdown with `# Title`, `- [ ]` tasks,
/// normalized bullets, spaced headings, and preserved code fences.
pub fn smart_format_note(raw: &str) -> String {
    let raw = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
    let eol = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = raw
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();

    let mut out: Vec<String> = Vec::new();
    let mut start = 0usize;

    // Preserve existing YAML frontmatter untouched.
    if lines.first().map(|l| l.trim() == "---").unwrap_or(false) {
        if let Some(end_rel) = lines.iter().skip(1).position(|l| l.trim() == "---") {
            let fm_end = end_rel + 1;
            for &l in &lines[..=fm_end] {
                out.push(l.to_owned());
            }
            out.push(String::new());
            start = fm_end + 1;
        }
    }

    let mut seen_title = false;
    let mut in_fence = false;
    let mut fence_ch = b'`';
    let mut fence_len = 0usize;
    let mut prev_blank = true;

    for &raw_line in &lines[start..] {
        let trimmed = raw_line.trim();
        if let Some((fc, fl)) = crate::rich_doc::parse_fence_marker(trimmed) {
            if !in_fence {
                in_fence = true;
                fence_ch = fc;
                fence_len = fl;
                out.push(trimmed.to_owned());
                prev_blank = false;
                continue;
            } else if fc == fence_ch && fl >= fence_len {
                in_fence = false;
                out.push(trimmed.to_owned());
                prev_blank = false;
                continue;
            }
        }
        if in_fence {
            out.push(raw_line.to_owned());
            prev_blank = false;
            continue;
        }
        if trimmed.is_empty() {
            if !prev_blank {
                out.push(String::new());
                prev_blank = true;
            }
            continue;
        }

        let lead_ws_len = raw_line.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
        let lead_ws = &raw_line[..lead_ws_len];

        // Convert plain `todo:` / `TODO:` / `action:` / `task:` prefixes to `- [ ]`.
        let low = trimmed.to_ascii_lowercase();
        let is_structured_start = trimmed.starts_with('-')
            || trimmed.starts_with('*')
            || trimmed.starts_with('>')
            || trimmed.starts_with('|')
            || trimmed.starts_with("![")
            || trimmed.starts_with("---")
            || crate::rich_doc::parse_numbered_prefix(trimmed).is_some();

        let formatted = if let Some(rest) = low
            .strip_prefix("todo:")
            .or_else(|| low.strip_prefix("task:"))
            .or_else(|| low.strip_prefix("action:"))
            .or_else(|| low.strip_prefix("[ ] "))
        {
            let cut = trimmed.len() - rest.len();
            format!("{lead_ws}- [ ] {}", trimmed[cut..].trim())
        } else if trimmed.starts_with("• ") || trimmed.starts_with("· ") || trimmed.starts_with("* ") {
            format!("{lead_ws}- {}", trimmed[trimmed.chars().next().unwrap().len_utf8()..].trim())
        } else if trimmed.starts_with("- ") || trimmed.starts_with("- [") {
            format!("{lead_ws}{trimmed}")
        } else if low.starts_with("note:") {
            format!("> [!NOTE] {}", trimmed[5..].trim())
        } else if low.starts_with("warning:") {
            format!("> [!WARNING] {}", trimmed[8..].trim())
        } else if trimmed.starts_with('#') {
            seen_title = true;
            trimmed.to_owned()
        } else if !seen_title && trimmed.len() <= 68 && !trimmed.ends_with('.') && !is_structured_start {
            seen_title = true;
            format!("# {trimmed}")
        } else if trimmed.ends_with(':') && trimmed.len() <= 48 && !is_structured_start {
            if !prev_blank {
                out.push(String::new());
            }
            format!("## {}", trimmed.trim_end_matches(':').trim())
        } else {
            if is_structured_start {
                format!("{lead_ws}{trimmed}")
            } else {
                trimmed.to_owned()
            }
        };

        let is_heading = formatted.starts_with('#');
        if is_heading && !prev_blank && !out.is_empty() {
            out.push(String::new());
        }
        out.push(formatted);
        prev_blank = false;
    }

    while out.last().map(|s| s.is_empty()).unwrap_or(false) {
        out.pop();
    }
    let mut joined = out.join(eol);
    if !joined.is_empty() {
        joined.push_str(eol);
    }
    joined
}
