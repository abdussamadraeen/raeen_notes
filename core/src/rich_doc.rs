use crate::json_mini::Json;
use crate::vault_meta::{
    frontmatter_body_start_line, parse_media_attrs, parse_media_embed, MediaAlign,
};

/// Shared inline styling runs emitted identically for Windows DirectWrite and Android Canvas/Spans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RichSpanStyle {
    Bold,
    Italic,
    Strike,
    Highlight,
    Code,
    Link,
}

impl RichSpanStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bold => "bold",
            Self::Italic => "italic",
            Self::Strike => "strike",
            Self::Highlight => "highlight",
            Self::Code => "code",
            Self::Link => "link",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RichSpan {
    pub start_u16: u32,
    pub len_u16: u32,
    pub style: RichSpanStyle,
    pub target: Option<String>,
}

#[derive(Clone, Debug)]
pub struct StrippedRichText {
    pub display: String,
    pub disp_to_raw_u16: Vec<u16>,
    pub raw_to_disp_u16: Vec<u16>,
    pub spans: Vec<RichSpan>,
    pub highlight_ranges: Vec<(u32, u32)>,
}

#[derive(Clone, Debug)]
pub struct RichTableCell {
    pub raw_start_b: usize,
    pub raw_end_b: usize,
    pub text: StrippedRichText,
}

#[derive(Clone, Debug)]
pub enum RichBlockKind {
    Blank,
    H1,
    H2,
    H3,
    Prose,
    Bullet { indent: usize },
    Numbered { num: usize, indent: usize },
    Task { done: bool, indent: usize },
    Quote { callout: u8 }, // 0=quote, 1=note/tip, 2=warn/caution
    CodeFenceOpen { lang: String },
    CodeFenceClose,
    CodeLine,
    TableSep,
    TableRow { is_header: bool, cells: Vec<RichTableCell> },
    Divider,
    Image { target: String, alt: String, width_px: Option<u32>, align: MediaAlign },
    Sketch { target: String },
    Audio { target: String, label: String },
}

#[derive(Clone, Debug)]
pub struct RichBlock {
    pub line_idx: usize,
    pub raw: String,
    pub trim_prefix_bytes: usize,
    pub kind: RichBlockKind,
    pub text: StrippedRichText,
}

#[derive(Clone, Debug)]
pub struct RichDocument {
    pub encrypted: bool,
    pub body_start_line: usize,
    pub word_count: usize,
    pub reading_mins: usize,
    pub blocks: Vec<RichBlock>,
}

/// Parses `"1. text"` or `"12) text"` returning `(number, rest_slice)`.
pub fn parse_numbered_prefix(t: &str) -> Option<(usize, &str)> {
    let digits = t.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 || digits > 4 {
        return None;
    }
    let after = &t[digits..];
    let rest = after.strip_prefix(". ").or_else(|| after.strip_prefix(") "))?;
    let num = t[..digits].parse::<usize>().ok()?;
    Some((num, rest))
}

/// Detects Markdown table separator rows (`| --- | :---: | ---: |`).
pub fn is_table_separator(t: &str) -> bool {
    let tr = t.trim();
    if !tr.starts_with('|') {
        return false;
    }
    let inner = tr.trim_matches('|');
    !inner.is_empty()
        && inner.split('|').all(|c| {
            let ct = c.trim();
            !ct.is_empty()
                && ct.chars().all(|ch| ch == '-' || ch == ':' || ch == ' ')
                && ct.contains('-')
        })
}

/// Splits a Markdown pipe table line into exact UTF-8 byte ranges for each cell.
pub fn split_table_cell_ranges(raw: &str) -> Vec<(usize, usize)> {
    let mut pipes: Vec<usize> = raw.match_indices('|').map(|(idx, _)| idx).collect();
    if pipes.len() < 2 {
        return Vec::new();
    }
    if !raw.trim_end().ends_with('|') {
        pipes.push(raw.len());
    }
    let mut out = Vec::with_capacity(pipes.len() - 1);
    for w in pipes.windows(2) {
        let inner_s = w[0] + 1;
        let inner_e = w[1];
        if inner_s <= inner_e && raw.is_char_boundary(inner_s) && raw.is_char_boundary(inner_e) {
            let sub = &raw[inner_s..inner_e];
            if sub.trim().is_empty() {
                let mid = inner_s + usize::from(inner_e > inner_s);
                out.push((mid, mid));
            } else {
                let trim_l = sub.len() - sub.trim_start().len();
                let trim_r = sub.len() - sub.trim_end().len();
                let cs = inner_s + trim_l.min(sub.len());
                let ce = inner_e.saturating_sub(trim_r).max(cs);
                out.push((cs, ce));
            }
        }
    }
    out
}

/// Returns `"https://..."` or `"wiki:Title"` if `byte_in_line` lies inside a link.
pub fn rich_link_at_line_byte(raw: &str, byte_in_line: usize) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"[[") {
            if let Some(end) = raw[i + 2..].find("]]") {
                let close = i + 4 + end;
                if byte_in_line >= i && byte_in_line <= close {
                    let inner = raw[i + 2..i + 2 + end].trim();
                    let target = inner
                        .split('|')
                        .next()
                        .unwrap_or(inner)
                        .split('#')
                        .next()
                        .unwrap_or(inner)
                        .trim();
                    if !target.is_empty() {
                        return Some(format!("wiki:{target}"));
                    }
                }
                i = close;
                continue;
            }
        }
        if bytes[i] == b'[' && !bytes[i..].starts_with(b"![") {
            if let Some(mid) = raw[i + 1..].find("](") {
                let url_start = i + 1 + mid + 2;
                if let Some(url_end) = raw[url_start..].find(')') {
                    let close = url_start + url_end + 1;
                    if byte_in_line >= i && byte_in_line <= close {
                        let url = raw[url_start..url_start + url_end].trim();
                        if !url.is_empty() {
                            return Some(url.to_owned());
                        }
                    }
                    i = close;
                    continue;
                }
            }
        }
        if let Some(ch) = raw[i..].chars().next() {
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    None
}

/// Strips inline Markdown (`**bold**`, `*italic*`, `~~strike~~`, `==highlight==`, `` `code` ``,
/// `[[wiki]]`, `[label](url)`) while keeping exact bidirectional UTF-16 index maps.
pub fn strip_inline_rich(raw: &str, trim_prefix_bytes: usize) -> StrippedRichText {
    let raw_bytes = raw.as_bytes();
    let total_raw_u16: usize = raw.encode_utf16().count();
    let mut raw_to_disp_u16 = vec![0u16; total_raw_u16 + 1];
    let mut disp_to_raw_u16 = Vec::with_capacity(total_raw_u16 + 1);
    let mut display = String::with_capacity(raw.len());
    let mut spans = Vec::new();
    let mut highlight_ranges = Vec::new();

    let mut i = trim_prefix_bytes.min(raw_bytes.len());
    while i > 0 && !raw.is_char_boundary(i) {
        i -= 1;
    }
    let mut raw_u16_idx = raw[..i].encode_utf16().count();
    let mut disp_u16_idx = 0usize;

    let push_char = |ch: char,
                     raw_pos: &mut usize,
                     disp_pos: &mut usize,
                     d_str: &mut String,
                     r2d: &mut Vec<u16>,
                     d2r: &mut Vec<u16>| {
        let len_u16 = ch.len_utf16();
        r2d[*raw_pos] = *disp_pos as u16;
        d2r.push(*raw_pos as u16);
        if len_u16 == 2 {
            r2d[*raw_pos + 1] = (*disp_pos + 1) as u16;
            d2r.push((*raw_pos + 1) as u16);
        }
        d_str.push(ch);
        *raw_pos += len_u16;
        *disp_pos += len_u16;
    };

    let skip_u16 = |count: usize, raw_pos: &mut usize, disp_pos: usize, r2d: &mut Vec<u16>| {
        for _ in 0..count {
            if *raw_pos < r2d.len() {
                r2d[*raw_pos] = disp_pos as u16;
                *raw_pos += 1;
            }
        }
    };

    while i < raw_bytes.len() {
        // **bold**
        if raw_bytes[i..].starts_with(b"**") {
            if let Some(rel_end) = raw[i + 2..].find("**") {
                if rel_end > 0 {
                    skip_u16(2, &mut raw_u16_idx, disp_u16_idx, &mut raw_to_disp_u16);
                    let start_d = disp_u16_idx as u32;
                    for ch in raw[i + 2..i + 2 + rel_end].chars() {
                        push_char(ch, &mut raw_u16_idx, &mut disp_u16_idx, &mut display, &mut raw_to_disp_u16, &mut disp_to_raw_u16);
                    }
                    spans.push(RichSpan {
                        start_u16: start_d,
                        len_u16: (disp_u16_idx as u32).saturating_sub(start_d),
                        style: RichSpanStyle::Bold,
                        target: None,
                    });
                    skip_u16(2, &mut raw_u16_idx, disp_u16_idx, &mut raw_to_disp_u16);
                    i += 2 + rel_end + 2;
                    continue;
                }
            }
        }
        // ~~strikethrough~~
        if raw_bytes[i..].starts_with(b"~~") {
            if let Some(rel_end) = raw[i + 2..].find("~~") {
                if rel_end > 0 {
                    skip_u16(2, &mut raw_u16_idx, disp_u16_idx, &mut raw_to_disp_u16);
                    let start_d = disp_u16_idx as u32;
                    for ch in raw[i + 2..i + 2 + rel_end].chars() {
                        push_char(ch, &mut raw_u16_idx, &mut disp_u16_idx, &mut display, &mut raw_to_disp_u16, &mut disp_to_raw_u16);
                    }
                    spans.push(RichSpan {
                        start_u16: start_d,
                        len_u16: (disp_u16_idx as u32).saturating_sub(start_d),
                        style: RichSpanStyle::Strike,
                        target: None,
                    });
                    skip_u16(2, &mut raw_u16_idx, disp_u16_idx, &mut raw_to_disp_u16);
                    i += 2 + rel_end + 2;
                    continue;
                }
            }
        }
        // ==highlight==
        if raw_bytes[i..].starts_with(b"==") {
            if let Some(rel_end) = raw[i + 2..].find("==") {
                if rel_end > 0 {
                    skip_u16(2, &mut raw_u16_idx, disp_u16_idx, &mut raw_to_disp_u16);
                    let start_d = disp_u16_idx as u32;
                    for ch in raw[i + 2..i + 2 + rel_end].chars() {
                        push_char(ch, &mut raw_u16_idx, &mut disp_u16_idx, &mut display, &mut raw_to_disp_u16, &mut disp_to_raw_u16);
                    }
                    let len_d = (disp_u16_idx as u32).saturating_sub(start_d);
                    spans.push(RichSpan {
                        start_u16: start_d,
                        len_u16: len_d,
                        style: RichSpanStyle::Highlight,
                        target: None,
                    });
                    highlight_ranges.push((start_d, len_d));
                    skip_u16(2, &mut raw_u16_idx, disp_u16_idx, &mut raw_to_disp_u16);
                    i += 2 + rel_end + 2;
                    continue;
                }
            }
        }
        // *italic*
        if raw_bytes[i] == b'*'
            && raw_bytes.get(i + 1).copied().map(|b| b != b' ' && b != b'*').unwrap_or(false)
        {
            if let Some(rel_end) = raw[i + 1..].find('*') {
                if rel_end > 0 && !raw[i + 1..i + 1 + rel_end].ends_with(' ') {
                    skip_u16(1, &mut raw_u16_idx, disp_u16_idx, &mut raw_to_disp_u16);
                    let start_d = disp_u16_idx as u32;
                    for ch in raw[i + 1..i + 1 + rel_end].chars() {
                        push_char(ch, &mut raw_u16_idx, &mut disp_u16_idx, &mut display, &mut raw_to_disp_u16, &mut disp_to_raw_u16);
                    }
                    spans.push(RichSpan {
                        start_u16: start_d,
                        len_u16: (disp_u16_idx as u32).saturating_sub(start_d),
                        style: RichSpanStyle::Italic,
                        target: None,
                    });
                    skip_u16(1, &mut raw_u16_idx, disp_u16_idx, &mut raw_to_disp_u16);
                    i += 1 + rel_end + 1;
                    continue;
                }
            }
        }
        // `inline code`
        if raw_bytes[i] == b'`' {
            if let Some(rel_end) = raw[i + 1..].find('`') {
                if rel_end > 0 {
                    skip_u16(1, &mut raw_u16_idx, disp_u16_idx, &mut raw_to_disp_u16);
                    let start_d = disp_u16_idx as u32;
                    for ch in raw[i + 1..i + 1 + rel_end].chars() {
                        push_char(ch, &mut raw_u16_idx, &mut disp_u16_idx, &mut display, &mut raw_to_disp_u16, &mut disp_to_raw_u16);
                    }
                    spans.push(RichSpan {
                        start_u16: start_d,
                        len_u16: (disp_u16_idx as u32).saturating_sub(start_d),
                        style: RichSpanStyle::Code,
                        target: None,
                    });
                    skip_u16(1, &mut raw_u16_idx, disp_u16_idx, &mut raw_to_disp_u16);
                    i += 1 + rel_end + 1;
                    continue;
                }
            }
        }
        // [[WikiLink]]
        if raw_bytes[i..].starts_with(b"[[") {
            if let Some(rel_end) = raw[i + 2..].find("]]") {
                if rel_end > 0 {
                    let inner = &raw[i + 2..i + 2 + rel_end];
                    let link_target = inner
                        .split('|')
                        .next()
                        .unwrap_or(inner)
                        .split('#')
                        .next()
                        .unwrap_or(inner)
                        .trim();
                    skip_u16(2, &mut raw_u16_idx, disp_u16_idx, &mut raw_to_disp_u16);
                    let start_d = disp_u16_idx as u32;
                    for ch in inner.chars() {
                        push_char(ch, &mut raw_u16_idx, &mut disp_u16_idx, &mut display, &mut raw_to_disp_u16, &mut disp_to_raw_u16);
                    }
                    spans.push(RichSpan {
                        start_u16: start_d,
                        len_u16: (disp_u16_idx as u32).saturating_sub(start_d),
                        style: RichSpanStyle::Link,
                        target: Some(format!("wiki:{link_target}")),
                    });
                    skip_u16(2, &mut raw_u16_idx, disp_u16_idx, &mut raw_to_disp_u16);
                    i += 2 + rel_end + 2;
                    continue;
                }
            }
        }
        // [Label](url)
        if raw_bytes[i] == b'[' && !raw_bytes[i..].starts_with(b"![") {
            if let Some(mid) = raw[i + 1..].find("](") {
                let url_start = i + 1 + mid + 2;
                if mid > 0 {
                    if let Some(url_rel_end) = raw[url_start..].find(')') {
                        let url = raw[url_start..url_start + url_rel_end].trim();
                        skip_u16(1, &mut raw_u16_idx, disp_u16_idx, &mut raw_to_disp_u16);
                        let start_d = disp_u16_idx as u32;
                        for ch in raw[i + 1..i + 1 + mid].chars() {
                            push_char(ch, &mut raw_u16_idx, &mut disp_u16_idx, &mut display, &mut raw_to_disp_u16, &mut disp_to_raw_u16);
                        }
                        spans.push(RichSpan {
                            start_u16: start_d,
                            len_u16: (disp_u16_idx as u32).saturating_sub(start_d),
                            style: RichSpanStyle::Link,
                            target: Some(url.to_owned()),
                        });
                        let suffix_u16 = raw[i + 1 + mid..=url_start + url_rel_end]
                            .encode_utf16()
                            .count();
                        skip_u16(suffix_u16, &mut raw_u16_idx, disp_u16_idx, &mut raw_to_disp_u16);
                        i = url_start + url_rel_end + 1;
                        continue;
                    }
                }
            }
        }

        if let Some(ch) = raw[i..].chars().next() {
            push_char(ch, &mut raw_u16_idx, &mut disp_u16_idx, &mut display, &mut raw_to_disp_u16, &mut disp_to_raw_u16);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    raw_to_disp_u16[total_raw_u16] = disp_u16_idx as u16;
    disp_to_raw_u16.push(total_raw_u16 as u16);

    StrippedRichText {
        display,
        disp_to_raw_u16,
        raw_to_disp_u16,
        spans,
        highlight_ranges,
    }
}

/// Strips Markdown formatting into clean plain text for previews, excerpts, and sharing.
pub fn clean_markdown_text(raw: &str, strip_leading_markers: bool) -> String {
    let mut s = raw.trim().to_owned();
    if strip_leading_markers {
        loop {
            let trimmed = s.trim_start();
            if let Some(rest) = trimmed
                .strip_prefix("- [x] ")
                .or_else(|| trimmed.strip_prefix("- [X] "))
                .or_else(|| trimmed.strip_prefix("- [ ] "))
                .or_else(|| trimmed.strip_prefix("> [!NOTE] "))
                .or_else(|| trimmed.strip_prefix("> [!TIP] "))
                .or_else(|| trimmed.strip_prefix("> [!WARNING] "))
                .or_else(|| trimmed.strip_prefix("> [!CAUTION] "))
                .or_else(|| trimmed.strip_prefix("- "))
                .or_else(|| trimmed.strip_prefix("* "))
                .or_else(|| trimmed.strip_prefix("> "))
            {
                s = rest.to_owned();
                continue;
            }
            if trimmed.starts_with('#') {
                let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
                if hashes > 0 && trimmed.as_bytes().get(hashes) == Some(&b' ') {
                    s = trimmed[hashes + 1..].to_owned();
                    continue;
                }
            }
            break;
        }
    }

    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"![") {
            if let Some(mid) = s[i + 2..].find("](") {
                if let Some(end) = s[i + 4 + mid..].find(')') {
                    i += 4 + mid + end + 1;
                    continue;
                }
            }
        }
        if bytes[i..].starts_with(b"[[") {
            if let Some(end) = s[i + 2..].find("]]") {
                out.push_str(&s[i + 2..i + 2 + end]);
                i += 4 + end;
                continue;
            }
        }
        if bytes[i] == b'[' {
            if let Some(mid) = s[i + 1..].find("](") {
                let url_start = i + 1 + mid + 2;
                if let Some(end) = s[url_start..].find(')') {
                    out.push_str(&s[i + 1..i + 1 + mid]);
                    i = url_start + end + 1;
                    continue;
                }
            }
        }
        if bytes[i..].starts_with(b"**")
            || bytes[i..].starts_with(b"__")
            || bytes[i..].starts_with(b"==")
            || bytes[i..].starts_with(b"~~")
        {
            i += 2;
            continue;
        }
        if bytes[i] == b'`' {
            i += 1;
            continue;
        }
        if bytes[i] == b'*'
            && bytes.get(i + 1).copied().map(|b| b != b' ' && b != b'*').unwrap_or(false)
        {
            if let Some(end) = s[i + 1..].find('*') {
                out.push_str(&s[i + 1..i + 1 + end]);
                i += 2 + end;
                continue;
            }
        }
        if let Some(ch) = s[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parses a complete UTF-8 Markdown note into structured blocks identically for Windows & Android.
pub fn parse_rich_doc(markdown: &str) -> RichDocument {
    let md = markdown.strip_prefix('\u{FEFF}').unwrap_or(markdown);
    if md.contains("SLATE-ENC-V1:") {
        return RichDocument {
            encrypted: true,
            body_start_line: 0,
            word_count: 0,
            reading_mins: 0,
            blocks: Vec::new(),
        };
    }

    let lines: Vec<&str> = md.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let body_start = frontmatter_body_start_line(md);
    let mut blocks = Vec::with_capacity(lines.len().saturating_sub(body_start));
    let mut in_fence = false;
    let mut word_count = 0usize;

    let empty_text = |raw_u16_len: usize| StrippedRichText {
        display: String::new(),
        disp_to_raw_u16: vec![0; raw_u16_len + 1],
        raw_to_disp_u16: vec![0; raw_u16_len + 1],
        spans: Vec::new(),
        highlight_ranges: Vec::new(),
    };

    for line_idx in body_start..lines.len() {
        let raw = lines[line_idx];
        let trimmed = raw.trim();
        let raw_u16_len = raw.encode_utf16().count();

        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            if !in_fence {
                in_fence = true;
                let lang = trimmed
                    .trim_start_matches('`')
                    .trim_start_matches('~')
                    .trim()
                    .to_owned();
                blocks.push(RichBlock {
                    line_idx,
                    raw: raw.to_owned(),
                    trim_prefix_bytes: raw.len(),
                    kind: RichBlockKind::CodeFenceOpen { lang },
                    text: empty_text(raw_u16_len),
                });
            } else {
                in_fence = false;
                blocks.push(RichBlock {
                    line_idx,
                    raw: raw.to_owned(),
                    trim_prefix_bytes: raw.len(),
                    kind: RichBlockKind::CodeFenceClose,
                    text: empty_text(raw_u16_len),
                });
            }
            continue;
        }

        if in_fence {
            let id_map: Vec<u16> = (0..=raw_u16_len as u16).collect();
            blocks.push(RichBlock {
                line_idx,
                raw: raw.to_owned(),
                trim_prefix_bytes: 0,
                kind: RichBlockKind::CodeLine,
                text: StrippedRichText {
                    display: raw.to_owned(),
                    disp_to_raw_u16: id_map.clone(),
                    raw_to_disp_u16: id_map,
                    spans: Vec::new(),
                    highlight_ranges: Vec::new(),
                },
            });
            continue;
        }

        if trimmed.is_empty() {
            blocks.push(RichBlock {
                line_idx,
                raw: String::new(),
                trim_prefix_bytes: 0,
                kind: RichBlockKind::Blank,
                text: empty_text(0),
            });
            continue;
        }

        if trimmed == "---" || trimmed == "***" {
            blocks.push(RichBlock {
                line_idx,
                raw: raw.to_owned(),
                trim_prefix_bytes: raw.len(),
                kind: RichBlockKind::Divider,
                text: empty_text(raw_u16_len),
            });
            continue;
        }

        if trimmed.starts_with('|') && trimmed.matches('|').count() >= 2 {
            if is_table_separator(trimmed) {
                blocks.push(RichBlock {
                    line_idx,
                    raw: raw.to_owned(),
                    trim_prefix_bytes: raw.len(),
                    kind: RichBlockKind::TableSep,
                    text: empty_text(raw_u16_len),
                });
                continue;
            }
            let next_is_sep = lines
                .get(line_idx + 1)
                .map(|l| is_table_separator(l))
                .unwrap_or(false);
            let ranges = split_table_cell_ranges(raw);
            if !ranges.is_empty() {
                let cells = ranges
                    .into_iter()
                    .map(|(cs, ce)| {
                        let stripped = strip_inline_rich(&raw[cs..ce], 0);
                        word_count += stripped.display.split_whitespace().count();
                        RichTableCell {
                            raw_start_b: cs,
                            raw_end_b: ce,
                            text: stripped,
                        }
                    })
                    .collect();
                blocks.push(RichBlock {
                    line_idx,
                    raw: raw.to_owned(),
                    trim_prefix_bytes: 0,
                    kind: RichBlockKind::TableRow {
                        is_header: next_is_sep,
                        cells,
                    },
                    text: empty_text(raw_u16_len),
                });
                continue;
            }
        }

        if let Some((alt_raw, target)) = parse_media_embed(trimmed) {
            let attrs = parse_media_attrs(alt_raw);
            let low = target.to_ascii_lowercase();
            let kind = if low.ends_with(".wav") || low.ends_with(".mp3") || low.ends_with(".m4a") {
                let label = if attrs.alt.trim().is_empty() || attrs.alt == "voice" {
                    "Voice Recording".to_owned()
                } else {
                    attrs.alt
                };
                RichBlockKind::Audio {
                    target: target.to_owned(),
                    label,
                }
            } else if low.ends_with(".ink.json") {
                RichBlockKind::Sketch {
                    target: target.to_owned(),
                }
            } else {
                RichBlockKind::Image {
                    target: target.to_owned(),
                    alt: attrs.alt,
                    width_px: attrs.width_px,
                    align: attrs.align,
                }
            };
            blocks.push(RichBlock {
                line_idx,
                raw: raw.to_owned(),
                trim_prefix_bytes: raw.len(),
                kind,
                text: empty_text(raw_u16_len),
            });
            continue;
        }

        let leading = raw.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
        let after = &raw[leading..];
        let indent = (leading / 2).min(4);

        let (kind, trim_prefix_bytes) = if let Some(rest) = after.strip_prefix("# ") {
            (RichBlockKind::H1, leading + 2 + (rest.len() - rest.trim_start().len()))
        } else if let Some(rest) = after.strip_prefix("## ") {
            (RichBlockKind::H2, leading + 3 + (rest.len() - rest.trim_start().len()))
        } else if let Some(rest) = after.strip_prefix("### ") {
            (RichBlockKind::H3, leading + 4 + (rest.len() - rest.trim_start().len()))
        } else if after.starts_with("- [ ] ") || after.starts_with("* [ ] ") {
            (RichBlockKind::Task { done: false, indent }, leading + 6)
        } else if after.starts_with("- [x] ")
            || after.starts_with("- [X] ")
            || after.starts_with("* [x] ")
            || after.starts_with("* [X] ")
        {
            (RichBlockKind::Task { done: true, indent }, leading + 6)
        } else if after.starts_with("- ") || after.starts_with("* ") {
            (RichBlockKind::Bullet { indent }, leading + 2)
        } else if let Some((num, rest)) = parse_numbered_prefix(after) {
            (RichBlockKind::Numbered { num, indent }, leading + (after.len() - rest.len()))
        } else if let Some(after_q) = after.strip_prefix("> ") {
            let (qk, extra) = if after_q.starts_with("[!WARNING] ") || after_q.starts_with("[!CAUTION] ") {
                (2, 11)
            } else if after_q.starts_with("[!NOTE] ") {
                (1, 8)
            } else if after_q.starts_with("[!TIP] ") {
                (1, 7)
            } else {
                (0, 0)
            };
            (RichBlockKind::Quote { callout: qk }, leading + 2 + extra)
        } else {
            (RichBlockKind::Prose, 0)
        };

        let text = strip_inline_rich(raw, trim_prefix_bytes);
        word_count += text.display.split_whitespace().count();
        blocks.push(RichBlock {
            line_idx,
            raw: raw.to_owned(),
            trim_prefix_bytes,
            kind,
            text,
        });
    }

    let reading_mins = if word_count == 0 { 0 } else { (word_count / 200).max(1) };
    RichDocument {
        encrypted: false,
        body_start_line: body_start,
        word_count,
        reading_mins,
        blocks,
    }
}

/// Computes the exact replacement when toggling `**bold**`, `*italic*`, `==highlight==`, etc.
/// Properly unwraps outer markers around the selection to prevent `****double wrapping****`.
pub fn toggle_inline_wrap_text(
    full_text: &str,
    sel_start_b: usize,
    sel_end_b: usize,
    marker: &str,
) -> (usize, usize, String, usize, usize) {
    let s = sel_start_b.min(sel_end_b).min(full_text.len());
    let e = sel_start_b.max(sel_end_b).min(full_text.len());
    let mlen = marker.len();
    if s == e {
        return (s, s, format!("{marker}{marker}"), s + mlen, s + mlen);
    }
    let sel = &full_text[s..e];
    let outer = s >= mlen
        && e + mlen <= full_text.len()
        && full_text.is_char_boundary(s - mlen)
        && full_text.is_char_boundary(e + mlen)
        && &full_text[s - mlen..s] == marker
        && &full_text[e..e + mlen] == marker;
    if outer {
        let rep = sel.to_owned();
        let len = rep.len();
        (s - mlen, e + mlen, rep, s - mlen, s - mlen + len)
    } else if sel.starts_with(marker) && sel.ends_with(marker) && sel.len() >= mlen * 2 {
        let rep = sel[mlen..sel.len() - mlen].to_owned();
        let len = rep.len();
        (s, e, rep, s, s + len)
    } else {
        let rep = format!("{marker}{sel}{marker}");
        let len = rep.len();
        (s, e, rep, s + mlen, s + len - mlen)
    }
}

/// Smart Enter continuation identical across Windows and Android (`None` = exit empty list item).
pub fn smart_enter_continuation(line: &str) -> Option<String> {
    let ws: String = line.chars().take_while(|&c| c == ' ' || c == '\t').collect();
    let after = &line[ws.len()..];
    if after == "- [ ] " || after == "- [ ]" || after == "- [x] " || after == "- " || after == "* " || after == "> " {
        return None;
    }
    if let Some((num, rest)) = parse_numbered_prefix(after) {
        return if rest.trim().is_empty() {
            None
        } else {
            Some(format!("{ws}{}. ", num + 1))
        };
    }
    if after.starts_with("- [ ] ") || after.starts_with("- [x] ") || after.starts_with("- [X] ") {
        return Some(format!("{ws}- [ ] "));
    }
    if after.starts_with("- ") {
        return Some(format!("{ws}- "));
    }
    if after.starts_with("* ") {
        return Some(format!("{ws}* "));
    }
    if after.starts_with("> ") {
        return Some(format!("{ws}> "));
    }
    Some(ws)
}

/// Detects whether `col_b` sits inside balanced `**bold**`, `*italic*`, or `==highlight==`
/// (including empty `**|**`, `*|*`, or `==|==` immediately after toggling formatting).
pub fn inline_styles_at_cursor(line: &str, col_b: usize) -> (bool, bool, bool) {
    let c = col_b.min(line.len());
    let has_enclosing = |marker: &str| -> bool {
        let mlen = marker.len();
        let bytes = line.as_bytes();
        let mbytes = marker.as_bytes();
        let mut i = 0usize;
        while i + mlen <= bytes.len() {
            let matches_marker = bytes[i..].starts_with(mbytes)
                && (marker != "*"
                    || (!bytes[i..].starts_with(b"**")
                        && (i == 0 || bytes[i - 1] != b'*')));
            if matches_marker {
                let inner_start = i + mlen;
                if let Some(rel) = line[inner_start..].find(marker) {
                    let close_start = inner_start + rel;
                    let valid_close = marker != "*"
                        || (!bytes[close_start..].starts_with(b"**")
                            && (close_start == 0 || bytes[close_start - 1] != b'*'));
                    if valid_close {
                        let close_end = close_start + mlen;
                        if c >= inner_start && c <= close_start {
                            return true;
                        }
                        i = close_end;
                        continue;
                    }
                }
            }
            if let Some(ch) = line[i..].chars().next() {
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        false
    };
    (has_enclosing("**"), has_enclosing("*"), has_enclosing("=="))
}

/// When pressing Enter right before closing inline markers (`**`, `==`, `~~`, `*`, `` ` ``),
/// returns how many bytes to jump past them so Enter never splits `**bold\n**` across lines!
pub fn inline_close_advance(line: &str, col_b: usize) -> usize {
    let mut cur = col_b.min(line.len());
    let start = cur;
    for _ in 0..4 {
        let rest = &line[cur..];
        let before = &line[..cur];
        if rest.starts_with("**") && before.contains("**") {
            cur += 2;
        } else if rest.starts_with("==") && before.contains("==") {
            cur += 2;
        } else if rest.starts_with("~~") && before.contains("~~") {
            cur += 2;
        } else if rest.starts_with('*')
            && !rest.starts_with("**")
            && before.bytes().any(|b| b == b'*')
        {
            cur += 1;
        } else if rest.starts_with('`') && before.contains('`') {
            cur += 1;
        } else {
            break;
        }
    }
    cur - start
}

/// Generates a clean Markdown table with `cols × rows` (`rows` includes the header row).
pub fn build_markdown_table(cols: usize, rows: usize) -> String {
    let c = cols.clamp(1, 12);
    let r = rows.clamp(1, 20);
    let mut out = String::new();
    out.push('|');
    for i in 1..=c {
        out.push_str(&format!(" Col {i} |"));
    }
    out.push('\n');
    out.push('|');
    for _ in 0..c {
        out.push_str(" --- |");
    }
    out.push('\n');
    for _ in 1..r {
        out.push('|');
        for _ in 0..c {
            out.push_str("     |");
        }
        out.push('\n');
    }
    out
}

fn parse_table_cells(line: &str) -> Vec<String> {
    let tr = line.trim();
    let inner = tr.strip_prefix('|').unwrap_or(tr);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner.split('|').map(|s| s.trim().to_owned()).collect()
}

fn format_table_row(cells: &[String]) -> String {
    let mut out = String::from("|");
    for cell in cells {
        if cell.is_empty() {
            out.push_str("     |");
        } else {
            out.push(' ');
            out.push_str(cell);
            out.push_str(" |");
        }
    }
    out
}

/// Applies MS Word–style table mutations (`"add_row"`, `"add_col"`, `"del_row"`, `"del_col"`)
/// on the contiguous Markdown table containing `target_line`.
/// Returns `(block_start_line, block_end_exclusive, new_lines)`.
pub fn table_modify_row_col(
    all_lines: &[String],
    target_line: usize,
    target_col: usize,
    op: &str,
) -> Option<(usize, usize, Vec<String>)> {
    if target_line >= all_lines.len() || !all_lines[target_line].trim_start().starts_with('|') {
        return None;
    }
    let mut start = target_line;
    while start > 0 && all_lines[start - 1].trim_start().starts_with('|') {
        start -= 1;
    }
    let mut end = target_line + 1;
    while end < all_lines.len() && all_lines[end].trim_start().starts_with('|') {
        end += 1;
    }
    let mut rows: Vec<Vec<String>> = all_lines[start..end]
        .iter()
        .map(|l| parse_table_cells(l))
        .collect();
    let col_count = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    for r in &mut rows {
        r.resize(col_count, String::new());
    }
    let rel = target_line - start;
    match op {
        "add_row" => {
            let insert_at = if rel == 0 && rows.len() >= 2 && is_table_separator(&all_lines[start + 1]) {
                2
            } else {
                (rel + 1).min(rows.len())
            };
            rows.insert(insert_at, vec![String::new(); col_count]);
        }
        "del_row" => {
            if rows.len() <= 2 || (rel == 1 && is_table_separator(&all_lines[target_line])) {
                return None;
            }
            rows.remove(rel);
        }
        "add_col" => {
            let ins = (target_col + 1).min(col_count);
            for (ri, r) in rows.iter_mut().enumerate() {
                let val = if ri == 1 && is_table_separator(&all_lines[start + 1]) {
                    "---".to_owned()
                } else if ri == 0 {
                    format!("Col {}", col_count + 1)
                } else {
                    String::new()
                };
                r.insert(ins, val);
            }
        }
        "del_col" => {
            if col_count <= 1 {
                return None;
            }
            let rm = target_col.min(col_count - 1);
            for r in &mut rows {
                r.remove(rm);
            }
        }
        _ => return None,
    }
    let new_lines: Vec<String> = rows.iter().map(|r| format_table_row(r)).collect();
    Some((start, end, new_lines))
}

pub fn rich_doc_to_json(doc: &RichDocument) -> String {
    let blocks_arr: Vec<Json> = doc
        .blocks
        .iter()
        .map(|b| {
            let mut o = Json::obj();
            o.insert("line".to_owned(), Json::Int(b.line_idx as i64));
            o.insert("display".to_owned(), Json::Str(b.text.display.clone()));
            let spans: Vec<Json> = b
                .text
                .spans
                .iter()
                .map(|sp| {
                    let mut so = Json::obj();
                    so.insert("s".to_owned(), Json::Int(sp.start_u16 as i64));
                    so.insert("l".to_owned(), Json::Int(sp.len_u16 as i64));
                    so.insert("k".to_owned(), Json::Str(sp.style.as_str().to_owned()));
                    if let Some(ref t) = sp.target {
                        so.insert("t".to_owned(), Json::Str(t.clone()));
                    }
                    Json::Obj(so)
                })
                .collect();
            if !spans.is_empty() {
                o.insert("spans".to_owned(), Json::Arr(spans));
            }
            match &b.kind {
                RichBlockKind::Blank => {
                    o.insert("kind".to_owned(), Json::Str("blank".to_owned()));
                }
                RichBlockKind::H1 => {
                    o.insert("kind".to_owned(), Json::Str("h1".to_owned()));
                }
                RichBlockKind::H2 => {
                    o.insert("kind".to_owned(), Json::Str("h2".to_owned()));
                }
                RichBlockKind::H3 => {
                    o.insert("kind".to_owned(), Json::Str("h3".to_owned()));
                }
                RichBlockKind::Prose => {
                    o.insert("kind".to_owned(), Json::Str("prose".to_owned()));
                }
                RichBlockKind::Bullet { indent } => {
                    o.insert("kind".to_owned(), Json::Str("bullet".to_owned()));
                    o.insert("indent".to_owned(), Json::Int(*indent as i64));
                }
                RichBlockKind::Numbered { num, indent } => {
                    o.insert("kind".to_owned(), Json::Str("numbered".to_owned()));
                    o.insert("num".to_owned(), Json::Int(*num as i64));
                    o.insert("indent".to_owned(), Json::Int(*indent as i64));
                }
                RichBlockKind::Task { done, indent } => {
                    o.insert("kind".to_owned(), Json::Str("task".to_owned()));
                    o.insert("done".to_owned(), Json::Bool(*done));
                    o.insert("indent".to_owned(), Json::Int(*indent as i64));
                }
                RichBlockKind::Quote { callout } => {
                    o.insert("kind".to_owned(), Json::Str("quote".to_owned()));
                    o.insert("callout".to_owned(), Json::Int(*callout as i64));
                }
                RichBlockKind::CodeFenceOpen { lang } => {
                    o.insert("kind".to_owned(), Json::Str("code_open".to_owned()));
                    o.insert("lang".to_owned(), Json::Str(lang.clone()));
                }
                RichBlockKind::CodeFenceClose => {
                    o.insert("kind".to_owned(), Json::Str("code_close".to_owned()));
                }
                RichBlockKind::CodeLine => {
                    o.insert("kind".to_owned(), Json::Str("code_line".to_owned()));
                }
                RichBlockKind::TableSep => {
                    o.insert("kind".to_owned(), Json::Str("table_sep".to_owned()));
                }
                RichBlockKind::TableRow { is_header, cells } => {
                    o.insert("kind".to_owned(), Json::Str("table_row".to_owned()));
                    o.insert("header".to_owned(), Json::Bool(*is_header));
                    let c_arr: Vec<Json> = cells
                        .iter()
                        .map(|c| {
                            let mut co = Json::obj();
                            co.insert("text".to_owned(), Json::Str(c.text.display.clone()));
                            let csp: Vec<Json> = c
                                .text
                                .spans
                                .iter()
                                .map(|sp| {
                                    let mut so = Json::obj();
                                    so.insert("s".to_owned(), Json::Int(sp.start_u16 as i64));
                                    so.insert("l".to_owned(), Json::Int(sp.len_u16 as i64));
                                    so.insert("k".to_owned(), Json::Str(sp.style.as_str().to_owned()));
                                    if let Some(ref t) = sp.target {
                                        so.insert("t".to_owned(), Json::Str(t.clone()));
                                    }
                                    Json::Obj(so)
                                })
                                .collect();
                            if !csp.is_empty() {
                                co.insert("spans".to_owned(), Json::Arr(csp));
                            }
                            Json::Obj(co)
                        })
                        .collect();
                    o.insert("cells".to_owned(), Json::Arr(c_arr));
                }
                RichBlockKind::Divider => {
                    o.insert("kind".to_owned(), Json::Str("divider".to_owned()));
                }
                RichBlockKind::Image { target, alt, width_px, align } => {
                    o.insert("kind".to_owned(), Json::Str("image".to_owned()));
                    o.insert("target".to_owned(), Json::Str(target.clone()));
                    o.insert("alt".to_owned(), Json::Str(alt.clone()));
                    if let Some(w) = width_px {
                        o.insert("w".to_owned(), Json::Int(*w as i64));
                    }
                    let al = match align {
                        MediaAlign::Left => "left",
                        MediaAlign::Center => "center",
                        MediaAlign::Right => "right",
                    };
                    o.insert("align".to_owned(), Json::Str(al.to_owned()));
                }
                RichBlockKind::Sketch { target } => {
                    o.insert("kind".to_owned(), Json::Str("sketch".to_owned()));
                    o.insert("target".to_owned(), Json::Str(target.clone()));
                }
                RichBlockKind::Audio { target, label } => {
                    o.insert("kind".to_owned(), Json::Str("audio".to_owned()));
                    o.insert("target".to_owned(), Json::Str(target.clone()));
                    o.insert("label".to_owned(), Json::Str(label.clone()));
                }
            }
            Json::Obj(o)
        })
        .collect();

    let mut root = Json::obj();
    root.insert("encrypted".to_owned(), Json::Bool(doc.encrypted));
    root.insert("bodyStartLine".to_owned(), Json::Int(doc.body_start_line as i64));
    root.insert("wordCount".to_owned(), Json::Int(doc.word_count as i64));
    root.insert("readingMins".to_owned(), Json::Int(doc.reading_mins as i64));
    root.insert("blocks".to_owned(), Json::Arr(blocks_arr));
    Json::Obj(root).to_json_string()
}

/// Action returned by Helix-inspired smart auto-pair evaluation on typing a delimiter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoPairOutcome {
    None,
    SkipClose,
    InsertPair(char, char),
    WrapSelection(char, char),
}

/// Evaluates whether typing `ch` should insert a closing delimiter, skip over an existing
/// closer, or wrap the active selection (using Helix `auto_pairs.rs` word-boundary rules so
/// apostrophes inside contractions like `don't` never emit stray closing quotes).
pub fn auto_pair_action(
    line_before: &str,
    line_after: &str,
    has_selection: bool,
    is_markdown: bool,
    ch: char,
) -> AutoPairOutcome {
    if has_selection {
        return match ch {
            '(' => AutoPairOutcome::WrapSelection('(', ')'),
            '[' => AutoPairOutcome::WrapSelection('[', ']'),
            '{' => AutoPairOutcome::WrapSelection('{', '}'),
            '"' => AutoPairOutcome::WrapSelection('"', '"'),
            '\'' => AutoPairOutcome::WrapSelection('\'', '\''),
            '`' => AutoPairOutcome::WrapSelection('`', '`'),
            '*' if is_markdown => AutoPairOutcome::WrapSelection('*', '*'),
            '~' if is_markdown => AutoPairOutcome::WrapSelection('~', '~'),
            '=' if is_markdown => AutoPairOutcome::WrapSelection('=', '='),
            _ => AutoPairOutcome::None,
        };
    }

    let next_c = line_after.chars().next();
    if matches!(ch, ')' | ']' | '}' | '"' | '\'' | '`') && next_c == Some(ch) {
        return AutoPairOutcome::SkipClose;
    }

    let pair = match ch {
        '(' => Some(('(', ')')),
        '[' => Some(('[', ']')),
        '{' => Some(('{', '}')),
        '"' => Some(('"', '"')),
        '\'' => Some(('\'', '\'')),
        '`' => Some(('`', '`')),
        _ => None,
    };
    let Some((open, close)) = pair else {
        return AutoPairOutcome::None;
    };

    // Leave triple-backtick fences uninterrupted.
    if open == '`' && line_before.ends_with("``") {
        return AutoPairOutcome::None;
    }

    let next_ok = next_c.map(|c| !c.is_alphanumeric()).unwrap_or(true);
    if !next_ok {
        return AutoPairOutcome::None;
    }
    if open == close {
        let prev_ok = line_before
            .chars()
            .next_back()
            .map(|c| !c.is_alphanumeric() && c != '\\')
            .unwrap_or(true);
        if !prev_ok {
            return AutoPairOutcome::None;
        }
    }
    AutoPairOutcome::InsertPair(open, close)
}

/// Returns true when Backspace sits directly inside an empty delimiter pair (`(|)`, `"|"`, etc.).
pub fn should_delete_empty_pair(line_before: &str, line_after: &str) -> bool {
    matches!(
        (line_before.chars().next_back(), line_after.chars().next()),
        (Some('('), Some(')'))
            | (Some('['), Some(']'))
            | (Some('{'), Some('}'))
            | (Some('"'), Some('"'))
            | (Some('\''), Some('\''))
            | (Some('`'), Some('`'))
    )
}

/// Bounded (10 KB) plaintext bracket matcher modeled after Helix `find_matching_bracket_plaintext`.
/// Checks the byte at `cursor_byte` first, then the byte immediately before `cursor_byte`.
pub fn find_matching_bracket(
    engine: &crate::text_engine::TextEngine,
    cursor_byte: usize,
) -> Option<(usize, usize)> {
    const MAX_SCAN_BYTES: usize = 10_000;
    let len = engine.len_bytes();
    if len < 2 {
        return None;
    }
    let pair_for = |b: u8| -> Option<(u8, u8, bool)> {
        match b {
            b'(' => Some((b'(', b')', true)),
            b')' => Some((b')', b'(', false)),
            b'[' => Some((b'[', b']', true)),
            b']' => Some((b']', b'[', false)),
            b'{' => Some((b'{', b'}', true)),
            b'}' => Some((b'}', b'{', false)),
            _ => None,
        }
    };

    let mut probe = cursor_byte.min(len);
    let mut info = if probe < len {
        engine.slice_bytes(probe, probe + 1).first().copied().and_then(pair_for)
    } else {
        None
    };
    if info.is_none() && probe > 0 {
        if let Some(p) = engine.slice_bytes(probe - 1, probe).first().copied().and_then(pair_for) {
            probe -= 1;
            info = Some(p);
        }
    }
    let (open_b, close_b, fwd) = info?;

    if fwd {
        let end = (probe + 1 + MAX_SCAN_BYTES).min(len);
        let slice = engine.slice_bytes(probe + 1, end);
        let mut depth = 1usize;
        for (i, &ch) in slice.iter().enumerate() {
            if ch == open_b {
                depth += 1;
            } else if ch == close_b {
                depth -= 1;
                if depth == 0 {
                    return Some((probe, probe + 1 + i));
                }
            }
        }
    } else {
        let start = probe.saturating_sub(MAX_SCAN_BYTES);
        let slice = engine.slice_bytes(start, probe);
        let mut depth = 1usize;
        for i in (0..slice.len()).rev() {
            let ch = slice[i];
            if ch == open_b {
                depth += 1;
            } else if ch == close_b {
                depth -= 1;
                if depth == 0 {
                    return Some((probe, start + i));
                }
            }
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineHeading {
    pub level: u8,
    pub line: usize,
    pub byte_offset: usize,
    pub text: String,
}

/// Extracts Markdown `#`..`######` headings from `engine`, skipping frontmatter and code fences.
pub fn extract_outline_headings(
    engine: &crate::text_engine::TextEngine,
    max_headings: usize,
) -> Vec<OutlineHeading> {
    let mut out = Vec::new();
    let total = engine.line_count();
    let body_start = if total > 0 {
        let limit = total.min(64);
        let mut head = String::new();
        for l in 0..limit {
            if l > 0 {
                head.push('\n');
            }
            let (lt, _) = engine.line_text_bounded(l, 256);
            head.push_str(&lt);
        }
        frontmatter_body_start_line(&head)
    } else {
        0
    };

    let mut in_fence = false;
    for line_idx in body_start..total {
        let (raw, _) = engine.line_text_bounded(line_idx, 512);
        let t = raw.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let hashes = t.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && t.as_bytes().get(hashes) == Some(&b' ') {
            let title = t[hashes + 1..].trim();
            if !title.is_empty() {
                out.push(OutlineHeading {
                    level: hashes as u8,
                    line: line_idx,
                    byte_offset: engine.line_start_byte(line_idx),
                    text: title.to_owned(),
                });
                if out.len() >= max_headings {
                    break;
                }
            }
        }
    }
    out
}
