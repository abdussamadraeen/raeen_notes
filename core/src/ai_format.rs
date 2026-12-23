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
    let mut prev_blank = true;

    for &raw_line in &lines[start..] {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            out.push(trimmed.to_owned());
            prev_blank = false;
            continue;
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

        // Convert plain `todo:` / `TODO:` / `action:` / `task:` prefixes to `- [ ]`.
        let low = trimmed.to_ascii_lowercase();
        let formatted = if let Some(rest) = low
            .strip_prefix("todo:")
            .or_else(|| low.strip_prefix("task:"))
            .or_else(|| low.strip_prefix("action:"))
            .or_else(|| low.strip_prefix("[ ] "))
        {
            let cut = trimmed.len() - rest.len();
            format!("- [ ] {}", trimmed[cut..].trim())
        } else if trimmed.starts_with("• ") || trimmed.starts_with("· ") || trimmed.starts_with("* ") {
            format!("- {}", trimmed[trimmed.chars().next().unwrap().len_utf8()..].trim())
        } else if trimmed.starts_with("note:") || low.starts_with("note:") {
            format!("> [!NOTE] {}", trimmed[5..].trim())
        } else if trimmed.starts_with("warning:") || low.starts_with("warning:") {
            format!("> [!WARNING] {}", trimmed[8..].trim())
        } else if trimmed.starts_with('#') {
            seen_title = true;
            trimmed.to_owned()
        } else if !seen_title && trimmed.len() <= 68 && !trimmed.ends_with('.') && !trimmed.starts_with('-') {
            seen_title = true;
            format!("# {trimmed}")
        } else if trimmed.ends_with(':') && trimmed.len() <= 48 && !trimmed.starts_with('-') {
            if !prev_blank {
                out.push(String::new());
            }
            format!("## {}", trimmed.trim_end_matches(':').trim())
        } else {
            trimmed.to_owned()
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
