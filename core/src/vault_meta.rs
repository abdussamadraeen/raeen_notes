use std::collections::BTreeSet;

use crate::text_engine::TextEngine;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardColor {
    #[default]
    None,
    Sky,
    Amber,
    Rose,
    Mint,
    Violet,
}

impl CardColor {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "sky" | "blue" => Self::Sky,
            "amber" | "yellow" | "gold" => Self::Amber,
            "rose" | "red" | "pink" => Self::Rose,
            "mint" | "green" => Self::Mint,
            "violet" | "purple" => Self::Violet,
            _ => Self::None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Sky => "sky",
            Self::Amber => "amber",
            Self::Rose => "rose",
            Self::Mint => "mint",
            Self::Violet => "violet",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::None => Self::Sky,
            Self::Sky => Self::Amber,
            Self::Amber => Self::Rose,
            Self::Rose => Self::Mint,
            Self::Mint => Self::Violet,
            Self::Violet => Self::None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskItem {
    pub line_num: usize,
    pub done: bool,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedNote {
    pub title: String,
    pub excerpt: String,
    pub body: String,
    pub body_start_line: usize,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub tasks: Vec<TaskItem>,
    pub pinned: bool,
    pub color: CardColor,
    pub board: Option<String>,
    pub due: Option<String>,
    pub trashed: bool,
    pub encrypted: bool,
    pub created: Option<String>,
    pub images: Vec<String>,
    pub ink_refs: Vec<String>,
    pub audio_refs: Vec<String>,
    pub word_count: usize,
    pub reading_mins: usize,
}

/// Parses clean YAML frontmatter, inline `#tags`, `[[WikiLinks]]`, `- [ ]` tasks,
/// title, and excerpt from a plain UTF-8 Markdown document.
pub fn parse_note_metadata(text: &str, fallback_title: &str) -> ParsedNote {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut out = ParsedNote::default();
    let mut tag_set = BTreeSet::new();
    let mut link_set = BTreeSet::new();

    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let mut body_start = 0usize;
    let mut explicit_title: Option<String> = None;

    // Optional YAML frontmatter at line 0 (`---`).
    if lines.first().map(|l| l.trim() == "---").unwrap_or(false) {
        if let Some(end_idx) = lines.iter().skip(1).position(|l| l.trim() == "---") {
            let fm_end = end_idx + 1;
            body_start = fm_end + 1;
            let mut in_tags_list = false;
            for &raw_line in &lines[1..fm_end] {
                let t = raw_line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                if in_tags_list && t.starts_with("- ") {
                    let tg = clean_tag(t[2..].trim());
                    if !tg.is_empty() {
                        tag_set.insert(tg);
                    }
                    continue;
                }
                in_tags_list = false;
                if let Some((k, v)) = t.split_once(':') {
                    let key = k.trim().to_ascii_lowercase();
                    let val = unquote(v.trim());
                    match key.as_str() {
                        "title" if !val.is_empty() => explicit_title = Some(val.to_owned()),
                        "pinned" | "pin" => out.pinned = matches!(val.to_ascii_lowercase().as_str(), "true" | "yes" | "1"),
                        "trashed" | "trash" => out.trashed = matches!(val.to_ascii_lowercase().as_str(), "true" | "yes" | "1"),
                        "encrypted" | "locked" => out.encrypted = matches!(val.to_ascii_lowercase().as_str(), "true" | "yes" | "1"),
                        "color" => out.color = CardColor::from_str(val),
                        "board" if !val.is_empty() => out.board = Some(val.to_owned()),
                        "due" if !val.is_empty() => out.due = Some(val.to_owned()),
                        "created" | "date" if !val.is_empty() => out.created = Some(val.to_owned()),
                        "tags" => {
                            if val.is_empty() {
                                in_tags_list = true;
                            } else {
                                let inner = val.trim_start_matches('[').trim_end_matches(']');
                                for part in inner.split([',', ' ']) {
                                    let tg = clean_tag(part);
                                    if !tg.is_empty() {
                                        tag_set.insert(tg);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    out.body_start_line = body_start;
    if body_start < lines.len() {
        out.body = lines[body_start..].join("\n");
    }

    let mut in_fence = false;
    let mut heading_title: Option<String> = None;
    let mut first_line_title: Option<String> = None;
    let mut excerpt_buf = String::new();

    for (idx, &line) in lines.iter().enumerate().skip(body_start) {
        let (vis_line, _) = crate::rich_doc::split_align_comment(line);
        let trimmed = vis_line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }

        // Task checklist `- [ ] ...` / `- [x] ...`
        if let Some((done, task_txt)) = parse_task_line(trimmed) {
            if !task_txt.is_empty() {
                out.tasks.push(TaskItem {
                    line_num: idx,
                    done,
                    text: task_txt.to_owned(),
                });
            }
        }

        // Title candidates
        if heading_title.is_none() && trimmed.starts_with('#') {
            let clean = trimmed.trim_start_matches('#').trim();
            if !clean.is_empty() {
                heading_title = Some(clean.to_owned());
            }
        } else if first_line_title.is_none() && !trimmed.is_empty() {
            let clean = trimmed
                .trim_start_matches("- [ ] ")
                .trim_start_matches("- [x] ")
                .trim_start_matches("- ")
                .trim();
            if !clean.is_empty() {
                first_line_title = Some(clean.chars().take(72).collect());
            }
        }

        // Excerpt (skip the exact heading line if it becomes the title)
        if !trimmed.is_empty() && excerpt_buf.len() < 160 {
            let skip_heading = explicit_title.is_none()
                && heading_title.as_deref() == Some(trimmed.trim_start_matches('#').trim());
            if !skip_heading {
                if !excerpt_buf.is_empty() {
                    excerpt_buf.push(' ');
                }
                let cleaned = trimmed
                    .trim_start_matches('#')
                    .trim_start_matches('>')
                    .trim();
                excerpt_buf.push_str(cleaned);
            }
        }

        // Inline `#tags`
        extract_inline_tags(line, &mut tag_set);
        // Inline `[[WikiLinks]]`
        extract_wiki_links(line, &mut link_set);
        // Inline media embeds `![alt](target)`
        if let Some((_alt, target)) = parse_media_embed(trimmed) {
            let low = target.to_ascii_lowercase();
            if low.ends_with(".ink.json") {
                out.ink_refs.push(target.to_owned());
            } else if low.ends_with(".wav") || low.ends_with(".mp3") || low.ends_with(".m4a") {
                out.audio_refs.push(target.to_owned());
            } else {
                out.images.push(target.to_owned());
            }
        }
        out.word_count += trimmed.split_whitespace().count();
    }
    out.reading_mins = ((out.word_count + 199) / 200).max(if out.word_count > 0 { 1 } else { 0 });

    out.title = explicit_title
        .or(heading_title)
        .or(first_line_title)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback_title.to_owned());

    if out.encrypted {
        out.excerpt = "Encrypted note — unlock with passphrase".to_owned();
    } else if excerpt_buf.chars().count() > 140 {
        let mut short: String = excerpt_buf.chars().take(138).collect();
        short.push('…');
        out.excerpt = short;
    } else {
        out.excerpt = excerpt_buf;
    }

    out.tags = tag_set.into_iter().collect();
    out.links = link_set.into_iter().collect();
    out
}

/// Horizontal alignment for inline image/diagram blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MediaAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Parsed layout attributes stored inside `![alt|w=420,center](path)` embeds.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct MediaAttrs {
    pub alt: String,
    pub width_px: Option<u32>,
    pub align: MediaAlign,
}

/// Parses optional layout metadata from a Markdown image alt string (`alt|w=420,center`).
pub fn parse_media_attrs(alt_raw: &str) -> MediaAttrs {
    let mut attrs = MediaAttrs::default();
    let Some((alt, opts)) = alt_raw.split_once('|') else {
        attrs.alt = alt_raw.trim().to_owned();
        return attrs;
    };
    attrs.alt = alt.trim().to_owned();
    for tok in opts.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let low = tok.to_ascii_lowercase();
        if let Some(w_str) = low.strip_prefix("w=") {
            if let Ok(w) = w_str.parse::<u32>() {
                attrs.width_px = Some(w.clamp(64, 2400));
            }
        } else if low == "center" || low == "align=center" {
            attrs.align = MediaAlign::Center;
        } else if low == "right" || low == "align=right" {
            attrs.align = MediaAlign::Right;
        } else if low == "left" || low == "align=left" {
            attrs.align = MediaAlign::Left;
        } else if let Ok(w) = low.parse::<u32>() {
            attrs.width_px = Some(w.clamp(64, 2400));
        }
    }
    attrs
}

/// Formats `MediaAttrs` and asset `target` back into standard Markdown embed syntax.
pub fn format_media_embed(attrs: &MediaAttrs, target: &str) -> String {
    let alt = if attrs.alt.trim().is_empty() { "Image" } else { attrs.alt.trim() };
    let mut parts: Vec<String> = Vec::new();
    if let Some(w) = attrs.width_px {
        parts.push(format!("w={w}"));
    }
    match attrs.align {
        MediaAlign::Left => {}
        MediaAlign::Center => parts.push("center".to_owned()),
        MediaAlign::Right => parts.push("right".to_owned()),
    }
    if parts.is_empty() {
        format!("![{alt}]({target})")
    } else {
        format!("![{alt}|{}]({target})", parts.join(","))
    }
}

/// Returns `(alt, path)` if a trimmed Markdown line is a standalone `![alt](path)` embed.
pub fn parse_media_embed(trimmed: &str) -> Option<(&str, &str)> {
    let rest = trimmed.strip_prefix("![")?;
    let mid = rest.find("](")?;
    let alt = &rest[..mid];
    let after = &rest[mid + 2..];
    let end = after.find(')')?;
    let target = after[..end].trim();
    if target.is_empty() {
        None
    } else {
        Some((alt, target))
    }
}

/// Returns the first 0-based line index AFTER YAML frontmatter (or `0` if none).
pub fn frontmatter_body_start_line(text: &str) -> usize {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    if lines.first().map(|l| l.trim() == "---").unwrap_or(false) {
        if let Some(end_rel) = lines.iter().skip(1).position(|l| l.trim() == "---") {
            return end_rel + 2;
        }
    }
    0
}

/// Inserts, updates, or removes a top-level YAML frontmatter key cleanly.
pub fn set_frontmatter_field(text: &str, key: &str, value: Option<&str>) -> String {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let has_fm = lines.first().map(|l| l.trim() == "---").unwrap_or(false)
        && lines.iter().skip(1).any(|l| l.trim() == "---");

    if !has_fm {
        let Some(val) = value else {
            return text.to_owned();
        };
        if val.is_empty() {
            return text.to_owned();
        }
        return format!("---{eol}{key}: {val}{eol}---{eol}{text}");
    }

    let Some(end_rel) = lines.iter().skip(1).position(|l| l.trim() == "---") else {
        return text.to_owned();
    };
    let fm_end = end_rel + 1;
    let mut fm_lines: Vec<String> = Vec::new();
    let mut replaced = false;
    let key_low = key.to_ascii_lowercase();

    for &line in &lines[1..fm_end] {
        if let Some((k, _)) = line.split_once(':') {
            if k.trim().to_ascii_lowercase() == key_low {
                replaced = true;
                if let Some(v) = value {
                    if !v.is_empty() {
                        fm_lines.push(format!("{key}: {v}"));
                    }
                }
                continue;
            }
        }
        fm_lines.push(line.to_owned());
    }
    if !replaced {
        if let Some(v) = value {
            if !v.is_empty() {
                fm_lines.push(format!("{key}: {v}"));
            }
        }
    }

    let body = if fm_end + 1 < lines.len() {
        lines[fm_end + 1..].join(eol)
    } else {
        String::new()
    };
    if fm_lines.is_empty() {
        body
    } else if body.is_empty() {
        format!("---{eol}{}{eol}---{eol}", fm_lines.join(eol))
    } else {
        format!("---{eol}{}{eol}---{eol}{body}", fm_lines.join(eol))
    }
}

/// If `line` starts with `[indent]- [ ]` or `[indent]* [x]` returns `(bracket_byte_offset, is_done)`.
pub fn parse_task_prefix(line: &str) -> Option<(usize, bool)> {
    let leading = line
        .as_bytes()
        .iter()
        .take_while(|&&b| b == b' ' || b == b'\t')
        .count();
    let rest = &line[leading..];
    if rest.starts_with("- [ ] ") || rest.starts_with("* [ ] ") || rest == "- [ ]" || rest == "* [ ]" {
        Some((leading + 2, false))
    } else if rest.starts_with("- [x] ")
        || rest.starts_with("- [X] ")
        || rest.starts_with("* [x] ")
        || rest.starts_with("* [X] ")
        || rest == "- [x]"
        || rest == "- [X]"
    {
        Some((leading + 2, true))
    } else {
        None
    }
}

/// Toggles `- [ ]` <-> `- [x]` directly inside `engine` on `line_idx`.
/// Returns `Some(new_checked_state)` if that line was a task item.
pub fn toggle_task_line(engine: &mut TextEngine, line_idx: usize) -> Option<bool> {
    if line_idx >= engine.line_count() {
        return None;
    }
    let line_str = engine.line_text(line_idx);
    let (bracket_pos, was_done) = parse_task_prefix(&line_str)?;
    let ls = engine.line_start_byte(line_idx);
    let mark_pos = ls + bracket_pos + 1;
    engine.replace(mark_pos, mark_pos + 1, if was_done { " " } else { "x" });
    Some(!was_done)
}

fn parse_task_line(trimmed: &str) -> Option<(bool, &str)> {
    if let Some(rest) = trimmed.strip_prefix("- [ ]").or_else(|| trimmed.strip_prefix("* [ ]")) {
        return Some((false, rest.trim()));
    }
    if let Some(rest) = trimmed
        .strip_prefix("- [x]")
        .or_else(|| trimmed.strip_prefix("- [X]"))
        .or_else(|| trimmed.strip_prefix("* [x]"))
        .or_else(|| trimmed.strip_prefix("* [X]"))
    {
        return Some((true, rest.trim()));
    }
    None
}

fn extract_inline_tags(line: &str, out: &mut BTreeSet<String>) {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut in_backtick = false;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            in_backtick = !in_backtick;
            i += 1;
            continue;
        }
        if !in_backtick && bytes[i] == b'#' {
            let prev_ok = i == 0 || bytes[i - 1].is_ascii_whitespace() || bytes[i - 1] == b'(';
            if prev_ok && i + 1 < bytes.len() {
                let next = bytes[i + 1];
                if next.is_ascii_alphabetic() || next == b'_' {
                    let start = i + 1;
                    let mut end = start;
                    while end < bytes.len() {
                        let b = bytes[end];
                        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'/' {
                            end += 1;
                        } else {
                            break;
                        }
                    }
                    let tag = clean_tag(&line[start..end]);
                    if !tag.is_empty() {
                        out.insert(tag);
                    }
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
}

fn extract_wiki_links(line: &str, out: &mut BTreeSet<String>) {
    let mut from = 0usize;
    while let Some(rel) = line[from..].find("[[") {
        let start = from + rel + 2;
        if let Some(end_rel) = line[start..].find("]]") {
            let raw = &line[start..start + end_rel];
            let target = raw
                .split('|')
                .next()
                .unwrap_or("")
                .split('#')
                .next()
                .unwrap_or("")
                .trim();
            if !target.is_empty() {
                out.insert(target.to_owned());
            }
            from = start + end_rel + 2;
        } else {
            break;
        }
    }
}

fn clean_tag(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('#')
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '-' && c != '/')
        .to_ascii_lowercase()
}

fn unquote(s: &str) -> &str {
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        &s[1..s.len() - 1]
    } else {
        s
    }
}
