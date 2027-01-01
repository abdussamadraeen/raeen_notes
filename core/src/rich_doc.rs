use crate::json_mini::Json;
use crate::vault_meta::{
    frontmatter_body_start_line, parse_media_attrs, parse_media_embed, MediaAlign,
};

/// Shared inline styling runs emitted identically for Windows DirectWrite and Android Canvas/Spans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RichSpanStyle {
    Bold,
    Italic,
    Underline,
    Strike,
    Highlight,
    Color,
    Code,
    Link,
}

impl RichSpanStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bold => "bold",
            Self::Italic => "italic",
            Self::Underline => "underline",
            Self::Strike => "strike",
            Self::Highlight => "highlight",
            Self::Color => "color",
            Self::Code => "code",
            Self::Link => "link",
        }
    }
}

/// Parses an exact `<span style="color:#RRGGBB">` opening tag (case-insensitive hex,
/// optional trailing `;` and spaces) returning `(open_tag_byte_len, "#RRGGBB")`.
pub fn parse_color_span_open(s: &str) -> Option<(usize, String)> {
    let prefix = "<span style=\"color:";
    if s.len() < prefix.len() + 9 {
        return None;
    }
    if !s.is_char_boundary(prefix.len()) || !s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        return None;
    }
    let rest = &s[prefix.len()..];
    let rest_trim = rest.trim_start_matches(' ');
    let lead_ws = rest.len() - rest_trim.len();
    if rest_trim.len() < 9 || !rest_trim.starts_with('#') {
        return None;
    }
    let hex_bytes = &rest_trim.as_bytes()[1..7];
    if !hex_bytes.iter().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let tail = &rest_trim[7..];
    let after_semi = tail.trim_start_matches(' ');
    let after_semi = after_semi.strip_prefix(';').unwrap_or(after_semi);
    let after_ws = after_semi.trim_start_matches(' ');
    let close = after_ws.strip_prefix("\">")?;
    let consumed = s.len() - close.len();
    if lead_ws > 8 || consumed > 64 {
        return None;
    }
    let hex_upper = std::str::from_utf8(hex_bytes).ok()?.to_ascii_uppercase();
    Some((consumed, format!("#{hex_upper}")))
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
    H4,
    H5,
    H6,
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

/// Paragraph / block alignment persisted losslessly as a Clean Markdown trailing comment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

impl TextAlign {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
            Self::Justify => "justify",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "left" => Some(Self::Left),
            "center" | "centre" => Some(Self::Center),
            "right" => Some(Self::Right),
            "justify" | "justified" => Some(Self::Justify),
            _ => None,
        }
    }
}

/// Splits an optional trailing `<!-- align:... -->` marker from a Markdown line.
/// Returns `(visible_line_prefix, alignment)`. Preserves user-typed trailing spaces.
pub fn split_align_comment(raw: &str) -> (&str, TextAlign) {
    let trimmed_end = raw.trim_end_matches(|c: char| c == ' ' || c == '\t');
    if let Some(body_no_close) = trimmed_end.strip_suffix("-->") {
        if let Some(open_idx) = body_no_close.rfind("<!--") {
            let inside = body_no_close[open_idx + 4..].trim();
            if let Some(rest) = inside
                .strip_prefix("align:")
                .or_else(|| inside.strip_prefix("ALIGN:"))
            {
                if let Some(align) = TextAlign::from_str(rest) {
                    let prefix = &trimmed_end[..open_idx];
                    let clean_prefix = prefix.strip_suffix(' ').unwrap_or(prefix);
                    return (clean_prefix, align);
                }
            }
        }
    }
    (raw, TextAlign::Left)
}

/// Applies or updates a line's trailing alignment directive without disturbing its text.
pub fn set_line_alignment(raw: &str, align: TextAlign) -> String {
    let (vis, _) = split_align_comment(raw);
    match align {
        TextAlign::Left => vis.to_owned(),
        _ => {
            if vis.is_empty() {
                format!("<!-- align:{} -->", align.as_str())
            } else {
                format!("{vis} <!-- align:{} -->", align.as_str())
            }
        }
    }
}

/// Parses GFM column alignments (`:---`, `:---:`, `---:`) from a Markdown table separator row.
pub fn table_col_alignments(sep_line: &str) -> Vec<TextAlign> {
    parse_table_cells(sep_line)
        .into_iter()
        .map(|cell| {
            let c = cell.trim();
            let left = c.starts_with(':');
            let right = c.ends_with(':');
            match (left, right) {
                (true, true) => TextAlign::Center,
                (false, true) => TextAlign::Right,
                _ => TextAlign::Left,
            }
        })
        .collect()
}

/// Updates one column's alignment token inside a Markdown pipe table separator row.
pub fn set_table_col_alignment(sep_line: &str, col_idx: usize, align: TextAlign) -> String {
    let mut cells = parse_table_cells(sep_line);
    if col_idx >= cells.len() {
        return sep_line.to_owned();
    }
    cells[col_idx] = match align {
        TextAlign::Center => ":---:".to_owned(),
        TextAlign::Right => "---:".to_owned(),
        TextAlign::Left | TextAlign::Justify => "---".to_owned(),
    };
    format_table_row(&cells)
}

#[derive(Clone, Debug)]
pub struct RichBlock {
    pub line_idx: usize,
    pub raw: String,
    pub trim_prefix_bytes: usize,
    pub align: TextAlign,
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

/// Returns UTF-8 byte indices of unescaped `|` pipe delimiters (skipping `\|`).
pub fn unescaped_pipe_indices(raw: &str) -> Vec<usize> {
    let bytes = raw.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'|' {
            let mut backslashes = 0usize;
            let mut j = i;
            while j > 0 && bytes[j - 1] == b'\\' {
                backslashes += 1;
                j -= 1;
            }
            if backslashes % 2 == 0 {
                out.push(i);
            }
        }
        i += 1;
    }
    out
}

/// Splits a Markdown pipe table line into exact UTF-8 byte ranges for each cell.
pub fn split_table_cell_ranges(raw: &str) -> Vec<(usize, usize)> {
    let mut pipes = unescaped_pipe_indices(raw);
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
                let mid = if inner_e > inner_s && raw.is_char_boundary(inner_s + 1) {
                    inner_s + 1
                } else {
                    inner_s
                };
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

fn find_balanced_url_end(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (i, b) in s.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => {
                if depth == 0 {
                    return Some(i);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || hb.len() < nb.len() {
        return None;
    }
    for i in 0..=hb.len() - nb.len() {
        if hb[i..i + nb.len()].eq_ignore_ascii_case(nb) && haystack.is_char_boundary(i) {
            return Some(i);
        }
    }
    None
}

fn has_single_star(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'*' {
            let mut run = 1usize;
            while i + run < b.len() && b[i + run] == b'*' {
                run += 1;
            }
            if run == 1 {
                return true;
            }
            i += run;
        } else {
            i += 1;
        }
    }
    false
}

fn find_closing_double_star(slice: &str) -> Option<usize> {
    let b = slice.as_bytes();
    let mut i = 0usize;
    while i + 1 < b.len() {
        if b[i] == b'*' && b[i + 1] == b'*' {
            if i + 2 < b.len() && b[i + 2] == b'*' && has_single_star(&slice[..i]) {
                return Some(i + 1);
            }
            if slice.is_char_boundary(i) {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn find_closing_single_star(slice: &str) -> Option<usize> {
    let b = slice.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'*' {
            let prev_star = i > 0 && b[i - 1] == b'*';
            let next_star = i + 1 < b.len() && b[i + 1] == b'*';
            if !prev_star && !next_star && slice.is_char_boundary(i) {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// Returns `true` when `md` contains a real `SLATE-ENC-V1:` envelope outside fenced code blocks.
pub fn is_encrypted_note_doc(md: &str) -> bool {
    is_real_encrypted_doc(md)
}

fn is_real_encrypted_doc(md: &str) -> bool {
    let mut in_fence = false;
    let mut fence_ch = b'`';
    let mut fence_len = 0usize;
    for raw in md.lines() {
        let t = raw.trim();
        if let Some((fc, fl)) = parse_fence_marker(t) {
            if !in_fence {
                in_fence = true;
                fence_ch = fc;
                fence_len = fl;
            } else if fc == fence_ch && fl >= fence_len {
                in_fence = false;
            }
            continue;
        }
        if !in_fence && t.starts_with("SLATE-ENC-V1:") {
            return true;
        }
    }
    false
}

/// Parses an opening fenced-code delimiter (```` ``` ```` or `~~~` with length >= 3).
pub fn parse_fence_marker(trimmed: &str) -> Option<(u8, usize)> {
    let b = trimmed.as_bytes();
    let first = *b.first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let len = b.iter().take_while(|&&x| x == first).count();
    if len >= 3 {
        Some((first, len))
    } else {
        None
    }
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
                if let Some(url_end) = find_balanced_url_end(&raw[url_start..]) {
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

/// Strips inline Markdown inside a table cell, collapsing `\|` -> `|` with exact UTF-16 maps.
pub fn strip_table_cell_rich(raw: &str) -> StrippedRichText {
    strip_inline_rich_inner(raw, 0, true)
}

/// Strips inline Markdown (`**bold**`, `*italic*`, `~~strike~~`, `==highlight==`, `` `code` ``,
/// `[[wiki]]`, `[label](url)`) while keeping exact bidirectional UTF-16 index maps.
pub fn strip_inline_rich(raw: &str, trim_prefix_bytes: usize) -> StrippedRichText {
    strip_inline_rich_inner(raw, trim_prefix_bytes, false)
}

fn strip_inline_rich_inner(raw: &str, trim_prefix_bytes: usize, collapse_escaped_pipe: bool) -> StrippedRichText {
    let (vis_raw, _) = split_align_comment(raw);
    let raw_bytes = vis_raw.as_bytes();
    let total_raw_u16: usize = raw.encode_utf16().count();
    let vis_raw_u16: usize = vis_raw.encode_utf16().count();
    let raw_to_disp_u16 = vec![0u16; total_raw_u16 + 1];
    let disp_to_raw_u16 = Vec::with_capacity(vis_raw_u16 + 1);
    let display = String::with_capacity(vis_raw.len());
    let spans = Vec::new();
    let highlight_ranges = Vec::new();

    let mut i = trim_prefix_bytes.min(raw_bytes.len());
    while i > 0 && !vis_raw.is_char_boundary(i) {
        i -= 1;
    }

    struct InlineCtx<'a> {
        vis_raw: &'a str,
        collapse_escaped_pipe: bool,
        raw_u16_idx: usize,
        disp_u16_idx: usize,
        display: String,
        raw_to_disp_u16: Vec<u16>,
        disp_to_raw_u16: Vec<u16>,
        spans: Vec<RichSpan>,
        highlight_ranges: Vec<(u32, u32)>,
    }

    impl<'a> InlineCtx<'a> {
        fn push_char(&mut self, ch: char) {
            let len_u16 = ch.len_utf16();
            let d_clamped = self.disp_u16_idx.min(u16::MAX as usize) as u16;
            let r_clamped = self.raw_u16_idx.min(u16::MAX as usize) as u16;
            if self.raw_u16_idx < self.raw_to_disp_u16.len() {
                self.raw_to_disp_u16[self.raw_u16_idx] = d_clamped;
            }
            self.disp_to_raw_u16.push(r_clamped);
            if len_u16 == 2 {
                let d1_clamped = (self.disp_u16_idx + 1).min(u16::MAX as usize) as u16;
                let r1_clamped = (self.raw_u16_idx + 1).min(u16::MAX as usize) as u16;
                if self.raw_u16_idx + 1 < self.raw_to_disp_u16.len() {
                    self.raw_to_disp_u16[self.raw_u16_idx + 1] = d1_clamped;
                }
                self.disp_to_raw_u16.push(r1_clamped);
            }
            self.display.push(ch);
            self.raw_u16_idx += len_u16;
            self.disp_u16_idx += len_u16;
        }

        fn skip_u16(&mut self, count: usize) {
            let d_clamped = self.disp_u16_idx.min(u16::MAX as usize) as u16;
            for _ in 0..count {
                if self.raw_u16_idx < self.raw_to_disp_u16.len() {
                    self.raw_to_disp_u16[self.raw_u16_idx] = d_clamped;
                    self.raw_u16_idx += 1;
                }
            }
        }

        fn parse_range(&mut self, start_b: usize, end_b: usize, depth: u8) {
            let raw_bytes = self.vis_raw.as_bytes();
            let mut i = start_b;
            while i < end_b {
                let slice = &self.vis_raw[i..end_b];
                if depth < 8 {
                    if slice.starts_with("***") && i + 3 <= end_b {
                        if let Some(rel_end) = self.vis_raw[i + 3..end_b].find("***") {
                            if rel_end > 0 {
                                self.skip_u16(3);
                                let start_d = self.disp_u16_idx as u32;
                                self.parse_range(i + 3, i + 3 + rel_end, depth + 1);
                                let len_d = (self.disp_u16_idx as u32).saturating_sub(start_d);
                                if len_d > 0 {
                                    self.spans.push(RichSpan { start_u16: start_d, len_u16: len_d, style: RichSpanStyle::Bold, target: None });
                                    self.spans.push(RichSpan { start_u16: start_d, len_u16: len_d, style: RichSpanStyle::Italic, target: None });
                                }
                                self.skip_u16(3);
                                i += 3 + rel_end + 3;
                                continue;
                            }
                        }
                    }
                    if slice.starts_with("**") && i + 2 <= end_b {
                        if let Some(rel_end) = find_closing_double_star(&self.vis_raw[i + 2..end_b]) {
                            self.skip_u16(2);
                            if rel_end > 0 {
                                let start_d = self.disp_u16_idx as u32;
                                self.parse_range(i + 2, i + 2 + rel_end, depth + 1);
                                let len_d = (self.disp_u16_idx as u32).saturating_sub(start_d);
                                if len_d > 0 {
                                    self.spans.push(RichSpan { start_u16: start_d, len_u16: len_d, style: RichSpanStyle::Bold, target: None });
                                }
                            }
                            self.skip_u16(2);
                            i += 2 + rel_end + 2;
                            continue;
                        }
                    }
                    if raw_bytes[i..end_b].len() >= 3 && raw_bytes[i..i + 3].eq_ignore_ascii_case(b"<u>") {
                        if let Some(rel_end) = find_ascii_ci(&self.vis_raw[i + 3..end_b], "</u>") {
                            self.skip_u16(3);
                            if rel_end > 0 {
                                let start_d = self.disp_u16_idx as u32;
                                self.parse_range(i + 3, i + 3 + rel_end, depth + 1);
                                let len_d = (self.disp_u16_idx as u32).saturating_sub(start_d);
                                if len_d > 0 {
                                    self.spans.push(RichSpan { start_u16: start_d, len_u16: len_d, style: RichSpanStyle::Underline, target: None });
                                }
                            }
                            self.skip_u16(4);
                            i += 3 + rel_end + 4;
                            continue;
                        }
                    }
                    if raw_bytes[i] == b'<' {
                        if let Some((open_len, color_hex)) = parse_color_span_open(slice) {
                            let inner_start = i + open_len;
                            if inner_start <= end_b {
                                if let Some(rel_end) = find_ascii_ci(&self.vis_raw[inner_start..end_b], "</span>") {
                                    let open_u16 = self.vis_raw[i..inner_start].encode_utf16().count();
                                    self.skip_u16(open_u16);
                                    if rel_end > 0 {
                                        let start_d = self.disp_u16_idx as u32;
                                        self.parse_range(inner_start, inner_start + rel_end, depth + 1);
                                        let len_d = (self.disp_u16_idx as u32).saturating_sub(start_d);
                                        if len_d > 0 {
                                            self.spans.push(RichSpan { start_u16: start_d, len_u16: len_d, style: RichSpanStyle::Color, target: Some(color_hex) });
                                        }
                                    }
                                    self.skip_u16(7);
                                    i = inner_start + rel_end + 7;
                                    continue;
                                }
                            }
                        }
                    }
                    if slice.starts_with("~~") && i + 2 <= end_b {
                        if let Some(rel_end) = self.vis_raw[i + 2..end_b].find("~~") {
                            self.skip_u16(2);
                            if rel_end > 0 {
                                let start_d = self.disp_u16_idx as u32;
                                self.parse_range(i + 2, i + 2 + rel_end, depth + 1);
                                let len_d = (self.disp_u16_idx as u32).saturating_sub(start_d);
                                if len_d > 0 {
                                    self.spans.push(RichSpan { start_u16: start_d, len_u16: len_d, style: RichSpanStyle::Strike, target: None });
                                }
                            }
                            self.skip_u16(2);
                            i += 2 + rel_end + 2;
                            continue;
                        }
                    }
                    if slice.starts_with("==") && i + 2 <= end_b {
                        if let Some(rel_end) = self.vis_raw[i + 2..end_b].find("==") {
                            self.skip_u16(2);
                            if rel_end > 0 {
                                let start_d = self.disp_u16_idx as u32;
                                self.parse_range(i + 2, i + 2 + rel_end, depth + 1);
                                let len_d = (self.disp_u16_idx as u32).saturating_sub(start_d);
                                if len_d > 0 {
                                    self.spans.push(RichSpan { start_u16: start_d, len_u16: len_d, style: RichSpanStyle::Highlight, target: None });
                                    self.highlight_ranges.push((start_d, len_d));
                                }
                            }
                            self.skip_u16(2);
                            i += 2 + rel_end + 2;
                            continue;
                        }
                    }
                    if raw_bytes[i] == b'*'
                        && i + 1 < end_b
                        && raw_bytes[i + 1] != b' '
                        && raw_bytes[i + 1] != b'*'
                    {
                        if let Some(rel_end) = find_closing_single_star(&self.vis_raw[i + 1..end_b]) {
                            if rel_end > 0 && !self.vis_raw[i + 1..i + 1 + rel_end].ends_with(' ') {
                                self.skip_u16(1);
                                let start_d = self.disp_u16_idx as u32;
                                self.parse_range(i + 1, i + 1 + rel_end, depth + 1);
                                let len_d = (self.disp_u16_idx as u32).saturating_sub(start_d);
                                if len_d > 0 {
                                    self.spans.push(RichSpan { start_u16: start_d, len_u16: len_d, style: RichSpanStyle::Italic, target: None });
                                }
                                self.skip_u16(1);
                                i += 1 + rel_end + 1;
                                continue;
                            }
                        }
                    }
                    if raw_bytes[i] == b'`' && i + 1 < end_b {
                        if let Some(rel_end) = self.vis_raw[i + 1..end_b].find('`') {
                            if rel_end > 0 {
                                self.skip_u16(1);
                                let start_d = self.disp_u16_idx as u32;
                                let code_inner = &self.vis_raw[i + 1..i + 1 + rel_end];
                                let mut ci = 0usize;
                                while ci < code_inner.len() {
                                    if self.collapse_escaped_pipe && code_inner[ci..].starts_with("\\|") {
                                        let d_c = self.disp_u16_idx.min(u16::MAX as usize) as u16;
                                        let r_c = self.raw_u16_idx.min(u16::MAX as usize) as u16;
                                        if self.raw_u16_idx < self.raw_to_disp_u16.len() {
                                            self.raw_to_disp_u16[self.raw_u16_idx] = d_c;
                                        }
                                        if self.raw_u16_idx + 1 < self.raw_to_disp_u16.len() {
                                            self.raw_to_disp_u16[self.raw_u16_idx + 1] = d_c;
                                        }
                                        self.disp_to_raw_u16.push(r_c);
                                        self.display.push('|');
                                        self.raw_u16_idx += 2;
                                        self.disp_u16_idx += 1;
                                        ci += 2;
                                    } else if let Some(ch) = code_inner[ci..].chars().next() {
                                        self.push_char(ch);
                                        ci += ch.len_utf8();
                                    } else {
                                        break;
                                    }
                                }
                                let len_d = (self.disp_u16_idx as u32).saturating_sub(start_d);
                                if len_d > 0 {
                                    self.spans.push(RichSpan { start_u16: start_d, len_u16: len_d, style: RichSpanStyle::Code, target: None });
                                }
                                self.skip_u16(1);
                                i += 1 + rel_end + 1;
                                continue;
                            }
                        }
                    }
                    if slice.starts_with("[[") && i + 2 < end_b {
                        if let Some(rel_end) = self.vis_raw[i + 2..end_b].find("]]") {
                            if rel_end > 0 {
                                let inner = &self.vis_raw[i + 2..i + 2 + rel_end];
                                let link_target = inner
                                    .split('|')
                                    .next()
                                    .unwrap_or(inner)
                                    .split('#')
                                    .next()
                                    .unwrap_or(inner)
                                    .trim()
                                    .to_owned();
                                self.skip_u16(2);
                                let start_d = self.disp_u16_idx as u32;
                                for ch in self.vis_raw[i + 2..i + 2 + rel_end].chars() {
                                    self.push_char(ch);
                                }
                                let len_d = (self.disp_u16_idx as u32).saturating_sub(start_d);
                                if len_d > 0 {
                                    self.spans.push(RichSpan { start_u16: start_d, len_u16: len_d, style: RichSpanStyle::Link, target: Some(format!("wiki:{link_target}")) });
                                }
                                self.skip_u16(2);
                                i += 2 + rel_end + 2;
                                continue;
                            }
                        }
                    }
                    if raw_bytes[i] == b'[' && !slice.starts_with("![") && i + 1 < end_b {
                        if let Some(mid) = self.vis_raw[i + 1..end_b].find("](") {
                            let url_start = i + 1 + mid + 2;
                            if mid > 0 && url_start < end_b {
                                if let Some(url_rel_end) = find_balanced_url_end(&self.vis_raw[url_start..end_b]) {
                                    let url = self.vis_raw[url_start..url_start + url_rel_end].trim().to_owned();
                                    self.skip_u16(1);
                                    let start_d = self.disp_u16_idx as u32;
                                    self.parse_range(i + 1, i + 1 + mid, depth + 1);
                                    let len_d = (self.disp_u16_idx as u32).saturating_sub(start_d);
                                    if len_d > 0 {
                                        self.spans.push(RichSpan { start_u16: start_d, len_u16: len_d, style: RichSpanStyle::Link, target: Some(url) });
                                    }
                                    let suffix_u16 = self.vis_raw[i + 1 + mid..=url_start + url_rel_end]
                                        .encode_utf16()
                                        .count();
                                    self.skip_u16(suffix_u16);
                                    i = url_start + url_rel_end + 1;
                                    continue;
                                }
                            }
                        }
                    }
                }
                if self.collapse_escaped_pipe && slice.starts_with("\\|") && i + 2 <= end_b {
                    let d_c = self.disp_u16_idx.min(u16::MAX as usize) as u16;
                    let r_c = self.raw_u16_idx.min(u16::MAX as usize) as u16;
                    if self.raw_u16_idx < self.raw_to_disp_u16.len() {
                        self.raw_to_disp_u16[self.raw_u16_idx] = d_c;
                    }
                    if self.raw_u16_idx + 1 < self.raw_to_disp_u16.len() {
                        self.raw_to_disp_u16[self.raw_u16_idx + 1] = d_c;
                    }
                    self.disp_to_raw_u16.push(r_c);
                    self.display.push('|');
                    self.raw_u16_idx += 2;
                    self.disp_u16_idx += 1;
                    i += 2;
                    continue;
                }
                if let Some(ch) = slice.chars().next() {
                    self.push_char(ch);
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
        }
    }

    let mut ctx = InlineCtx {
        vis_raw,
        collapse_escaped_pipe,
        raw_u16_idx: vis_raw[..i].encode_utf16().count(),
        disp_u16_idx: 0,
        display,
        raw_to_disp_u16,
        disp_to_raw_u16,
        spans,
        highlight_ranges,
    };
    ctx.parse_range(i, raw_bytes.len(), 0);
    let InlineCtx {
        display,
        mut raw_to_disp_u16,
        mut disp_to_raw_u16,
        spans,
        highlight_ranges,
        disp_u16_idx,
        ..
    } = ctx;
    for slot in raw_to_disp_u16.iter_mut().skip(vis_raw_u16) {
        *slot = disp_u16_idx.min(u16::MAX as usize) as u16;
    }
    disp_to_raw_u16.push(vis_raw_u16.min(u16::MAX as usize) as u16);

    StrippedRichText {
        display,
        disp_to_raw_u16,
        raw_to_disp_u16,
        spans,
        highlight_ranges,
    }
}

/// Strips inline formatting markers (`**`, `*`, `<u>`, `</u>`, `~~`, `==`, `` ` ``,
/// `<span style="color:#RRGGBB">`, `</span>`) while preserving line breaks, whitespace,
/// alignment comments, and `![image](url)` embeds verbatim.
pub fn preserve_lines_clear_inline(raw: &str) -> String {
    let mut out_lines = Vec::new();
    for part in raw.split('\n') {
        let cr = part.ends_with('\r');
        let line = part.strip_suffix('\r').unwrap_or(part);
        let (vis, align) = split_align_comment(line);
        let mut out = String::with_capacity(vis.len());
        let bytes = vis.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i..].starts_with(b"![") {
                if let Some(mid) = vis[i + 2..].find("](") {
                    let us = i + 4 + mid;
                    if let Some(end) = find_balanced_url_end(&vis[us..]) {
                        out.push_str(&vis[i..us + end + 1]);
                        i = us + end + 1;
                        continue;
                    }
                }
            }
            if bytes[i..].len() >= 3 && bytes[i..i + 3].eq_ignore_ascii_case(b"<u>") {
                i += 3;
                continue;
            }
            if bytes[i..].len() >= 4 && bytes[i..i + 4].eq_ignore_ascii_case(b"</u>") {
                i += 4;
                continue;
            }
            if bytes[i..].len() >= 7 && bytes[i..i + 7].eq_ignore_ascii_case(b"</span>") {
                i += 7;
                continue;
            }
            if bytes[i] == b'<' {
                if let Some((open_len, _)) = parse_color_span_open(&vis[i..]) {
                    i += open_len;
                    continue;
                }
            }
            if bytes[i..].starts_with(b"***") {
                i += 3;
                continue;
            }
            if bytes[i..].starts_with(b"**")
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
                if let Some(end) = find_closing_single_star(&vis[i + 1..]) {
                    if end > 0 && !vis[i + 1..i + 1 + end].ends_with(' ') {
                        out.push_str(&preserve_lines_clear_inline(&vis[i + 1..i + 1 + end]));
                        i += 1 + end + 1;
                        continue;
                    }
                }
            }
            if let Some(ch) = vis[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        let mut rebuilt = set_line_alignment(&out, align);
        if cr {
            rebuilt.push('\r');
        }
        out_lines.push(rebuilt);
    }
    out_lines.join("\n")
}

/// Strips Markdown formatting into clean plain text for previews, excerpts, and sharing.
pub fn clean_markdown_text(raw: &str, strip_leading_markers: bool) -> String {
    let mut s = split_align_comment(raw).0.trim().to_owned();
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
        if bytes[i..].starts_with(b"<u>") || bytes[i..].starts_with(b"<U>") {
            i += 3;
            continue;
        }
        if bytes[i..].starts_with(b"</u>") || bytes[i..].starts_with(b"</U>") {
            i += 4;
            continue;
        }
        if bytes[i..].starts_with(b"</span>") || bytes[i..].starts_with(b"</SPAN>") {
            i += 7;
            continue;
        }
        if bytes[i] == b'<' {
            if let Some((open_len, _)) = parse_color_span_open(&s[i..]) {
                i += open_len;
                continue;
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
    if is_real_encrypted_doc(md) {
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
    let mut fence_ch = b'`';
    let mut fence_len = 0usize;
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

        if let Some((fc, fl)) = parse_fence_marker(trimmed) {
            if !in_fence {
                in_fence = true;
                fence_ch = fc;
                fence_len = fl;
                let lang = trimmed
                    .trim_start_matches(fc as char)
                    .trim()
                    .to_owned();
                blocks.push(RichBlock {
                    line_idx,
                    raw: raw.to_owned(),
                    trim_prefix_bytes: raw.len(),
                    align: TextAlign::Left,
                    kind: RichBlockKind::CodeFenceOpen { lang },
                    text: empty_text(raw_u16_len),
                });
                continue;
            } else if fc == fence_ch && fl >= fence_len {
                in_fence = false;
                blocks.push(RichBlock {
                    line_idx,
                    raw: raw.to_owned(),
                    trim_prefix_bytes: raw.len(),
                    align: TextAlign::Left,
                    kind: RichBlockKind::CodeFenceClose,
                    text: empty_text(raw_u16_len),
                });
                continue;
            }
        }

        if in_fence {
            let id_map: Vec<u16> = (0..=raw_u16_len as u16).collect();
            blocks.push(RichBlock {
                line_idx,
                raw: raw.to_owned(),
                trim_prefix_bytes: 0,
                align: TextAlign::Left,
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

        let (vis_raw, align) = split_align_comment(raw);
        let vis_trimmed = vis_raw.trim();

        if vis_trimmed.is_empty() && align == TextAlign::Left {
            blocks.push(RichBlock {
                line_idx,
                raw: String::new(),
                trim_prefix_bytes: 0,
                align: TextAlign::Left,
                kind: RichBlockKind::Blank,
                text: empty_text(0),
            });
            continue;
        }

        if vis_trimmed == "---" || vis_trimmed == "***" {
            blocks.push(RichBlock {
                line_idx,
                raw: raw.to_owned(),
                trim_prefix_bytes: raw.len(),
                align: TextAlign::Left,
                kind: RichBlockKind::Divider,
                text: empty_text(raw_u16_len),
            });
            continue;
        }

        if vis_trimmed.starts_with('|') && unescaped_pipe_indices(vis_trimmed).len() >= 2 {
            let neighbor_is_pipe = lines
                .get(line_idx.saturating_sub(1))
                .filter(|_| line_idx > 0)
                .map(|l| l.trim_start().starts_with('|') && unescaped_pipe_indices(l).len() >= 2)
                .unwrap_or(false)
                || lines
                    .get(line_idx + 1)
                    .map(|l| l.trim_start().starts_with('|') && unescaped_pipe_indices(l).len() >= 2)
                    .unwrap_or(false);
            if is_table_separator(vis_trimmed) {
                blocks.push(RichBlock {
                    line_idx,
                    raw: raw.to_owned(),
                    trim_prefix_bytes: raw.len(),
                    align: TextAlign::Left,
                    kind: RichBlockKind::TableSep,
                    text: empty_text(raw_u16_len),
                });
                continue;
            }
            if neighbor_is_pipe {
                let next_is_sep = lines
                    .get(line_idx + 1)
                    .map(|l| is_table_separator(l))
                    .unwrap_or(false);
                let ranges = split_table_cell_ranges(vis_raw);
                if !ranges.is_empty() {
                    let cells = ranges
                        .into_iter()
                        .map(|(cs, ce)| {
                            let stripped = strip_inline_rich(&vis_raw[cs..ce], 0);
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
                        align: TextAlign::Left,
                        kind: RichBlockKind::TableRow {
                            is_header: next_is_sep,
                            cells,
                        },
                        text: empty_text(raw_u16_len),
                    });
                    continue;
                }
            }
        }

        if let Some((alt_raw, target)) = parse_media_embed(vis_trimmed) {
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
                align: TextAlign::Left,
                kind,
                text: empty_text(raw_u16_len),
            });
            continue;
        }

        let leading = vis_raw.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
        let after = &vis_raw[leading..];
        let indent = (leading / 2).min(4);

        let (kind, trim_prefix_bytes) = if after.starts_with("# ") {
            (RichBlockKind::H1, leading + 2)
        } else if after.starts_with("## ") {
            (RichBlockKind::H2, leading + 3)
        } else if after.starts_with("### ") {
            (RichBlockKind::H3, leading + 4)
        } else if after.starts_with("#### ") {
            (RichBlockKind::H4, leading + 5)
        } else if after.starts_with("##### ") {
            (RichBlockKind::H5, leading + 6)
        } else if after.starts_with("###### ") {
            (RichBlockKind::H6, leading + 7)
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
            } else if after_q.starts_with("[!STICKY] ") {
                (3, 10)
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
            align,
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
/// Properly unwraps outer asymmetric/symmetric markers around the selection to prevent double wrapping.
pub fn toggle_inline_wrap_pair(
    full_text: &str,
    sel_start_b: usize,
    sel_end_b: usize,
    open: &str,
    close: &str,
) -> (usize, usize, String, usize, usize) {
    let mut s = sel_start_b.min(sel_end_b).min(full_text.len());
    let mut e = sel_start_b.max(sel_end_b).min(full_text.len());
    while s > 0 && !full_text.is_char_boundary(s) {
        s -= 1;
    }
    while e < full_text.len() && !full_text.is_char_boundary(e) {
        e += 1;
    }
    let olen = open.len();
    let clen = close.len();
    if s == e {
        return (s, s, format!("{open}{close}"), s + olen, s + olen);
    }
    let sel = &full_text[s..e];
    let fbytes = full_text.as_bytes();
    let is_single_star = open == "*" && close == "*";
    let outer_left_ok = if is_single_star {
        s >= 1
            && fbytes[s - 1] == b'*'
            && !(s >= 2 && fbytes[s - 2] == b'*' && !(s >= 3 && fbytes[s - 3] == b'*'))
    } else {
        s >= olen && fbytes[s - olen..s] == *open.as_bytes()
    };
    let outer_right_ok = if is_single_star {
        e < fbytes.len()
            && fbytes[e] == b'*'
            && !(e + 1 < fbytes.len()
                && fbytes[e + 1] == b'*'
                && !(e + 2 < fbytes.len() && fbytes[e + 2] == b'*'))
    } else {
        e + clen <= fbytes.len() && fbytes[e..e + clen] == *close.as_bytes()
    };
    let outer = outer_left_ok && outer_right_ok;
    let inner_pairs_match = sel.len() >= olen + clen
        && sel.starts_with(open)
        && sel.ends_with(close)
        && (!is_single_star || (!sel.starts_with("**") || sel.starts_with("***")) && (!sel.ends_with("**") || sel.ends_with("***")))
        && {
            let mid = &sel[olen..sel.len() - clen];
            if open == close {
                if is_single_star {
                    find_closing_single_star(mid).is_none()
                } else {
                    !mid.contains(open)
                }
            } else {
                find_ascii_ci(mid, close).is_none()
            }
        };
    if outer {
        let rep = sel.to_owned();
        let len = rep.len();
        (s - olen, e + clen, rep, s - olen, s - olen + len)
    } else if inner_pairs_match {
        let rep = sel[olen..sel.len() - clen].to_owned();
        let len = rep.len();
        (s, e, rep, s, s + len)
    } else {
        let rep = format!("{open}{sel}{close}");
        let len = rep.len();
        (s, e, rep, s + olen, s + len - clen)
    }
}

/// Properly unwraps outer markers around the selection to prevent `****double wrapping****`.
pub fn toggle_inline_wrap_text(
    full_text: &str,
    sel_start_b: usize,
    sel_end_b: usize,
    marker: &str,
) -> (usize, usize, String, usize, usize) {
    toggle_inline_wrap_pair(full_text, sel_start_b, sel_end_b, marker, marker)
}

/// Smart Enter continuation identical across Windows and Android (`None` = exit empty list item).
pub fn smart_enter_continuation(line: &str) -> Option<String> {
    let ws: String = line.chars().take_while(|&c| c == ' ' || c == '\t').collect();
    let after = &line[ws.len()..];
    let after_trim = after.trim_end();
    if matches!(
        after_trim,
        "- [ ]" | "- [x]" | "- [X]" | "* [ ]" | "* [x]" | "* [X]" | "-" | "*" | ">"
    ) {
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
    if after.starts_with("* [ ] ") || after.starts_with("* [x] ") || after.starts_with("* [X] ") {
        return Some(format!("{ws}* [ ] "));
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

/// If `col_b` lies inside a balanced inline span (`**bold**`, `*italic*`, `==mark==`, `~~strike~~`,
/// `` `code` ``), returns the outer byte range `(span_start_b, span_end_b)` on `line`.
pub fn enclosing_inline_span(line: &str, col_b: usize, marker: &str) -> Option<(usize, usize)> {
    let c = col_b.min(line.len());
    let mlen = marker.len();
    if mlen == 0 {
        return None;
    }
    let bytes = line.as_bytes();
    let mbytes = marker.as_bytes();
    let mut i = 0usize;
    while i + mlen <= bytes.len() {
        if marker != "`" && bytes[i] == b'`' {
            if let Some(rel) = line[i + 1..].find('`') {
                i += 1 + rel + 1;
                continue;
            }
        }
        let matches_marker = bytes[i..].starts_with(mbytes)
            && match marker {
                "*" => !bytes[i..].starts_with(b"**") && (i == 0 || bytes[i - 1] != b'*'),
                "**" => {
                    (!bytes[i..].starts_with(b"***") || bytes[i..].starts_with(b"****"))
                        && (i == 0 || bytes[i - 1] != b'*')
                }
                _ => true,
            };
        if matches_marker {
            let inner_start = i + mlen;
            let found_close = if marker == "**" {
                find_closing_double_star(&line[inner_start..])
                    .filter(|&rel| !bytes[inner_start + rel..].starts_with(b"***") || has_single_star(&line[inner_start..inner_start + rel]))
            } else if marker == "*" {
                find_closing_single_star(&line[inner_start..])
            } else {
                line[inner_start..].find(marker)
            };
            if let Some(rel) = found_close {
                let close_start = inner_start + rel;
                let close_end = close_start + mlen;
                if c >= inner_start && c <= close_start {
                    return Some((i, close_end));
                }
                i = close_end;
                continue;
            }
        }
        if let Some(ch) = line[i..].chars().next() {
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    None
}

/// If `col_b` lies inside a balanced asymmetric inline span (`<u>...</u>`), returns its outer
/// byte range `(span_start_b, span_end_b)` on `line`.
pub fn enclosing_inline_pair(line: &str, col_b: usize, open: &str, close: &str) -> Option<(usize, usize)> {
    if open == close {
        return enclosing_inline_span(line, col_b, open);
    }
    let c = col_b.min(line.len());
    let olen = open.len();
    let clen = close.len();
    if olen == 0 || clen == 0 {
        return None;
    }
    let mut i = 0usize;
    while i + olen <= line.len() {
        if line.as_bytes()[i..].len() >= olen && line.as_bytes()[i..i + olen].eq_ignore_ascii_case(open.as_bytes()) {
            let inner_start = i + olen;
            if let Some(rel) = find_ascii_ci(&line[inner_start..], close) {
                let close_start = inner_start + rel;
                let close_end = close_start + clen;
                if c >= inner_start && c <= close_start {
                    return Some((i, close_end));
                }
                i = close_end;
                continue;
            }
        }
        if let Some(ch) = line[i..].chars().next() {
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    None
}

/// If `col_b` lies inside `<span style="color:#RRGGBB">...</span>`, returns
/// `(outer_start_b, outer_end_b, open_tag_len, "#RRGGBB")`.
pub fn enclosing_color_span(line: &str, col_b: usize) -> Option<(usize, usize, usize, String)> {
    let c = col_b.min(line.len());
    let mut i = 0usize;
    while i < line.len() {
        if line.as_bytes()[i] == b'<' {
            if let Some((open_len, hex)) = parse_color_span_open(&line[i..]) {
                let inner_start = i + open_len;
                if let Some(rel) = line[inner_start..].find("</span>") {
                    let close_start = inner_start + rel;
                    let close_end = close_start + 7;
                    if c >= inner_start && c <= close_start {
                        return Some((i, close_end, open_len, hex));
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
    None
}

/// Detects whether `col_b` sits inside balanced `**bold**`, `*italic*`, or `==highlight==`
/// (including empty `**|**`, `*|*`, or `==|==` immediately after toggling formatting).
pub fn inline_styles_at_cursor(line: &str, col_b: usize) -> (bool, bool, bool) {
    (
        enclosing_inline_span(line, col_b, "**").is_some(),
        enclosing_inline_span(line, col_b, "*").is_some(),
        enclosing_inline_span(line, col_b, "==").is_some(),
    )
}

/// Detects whether `col_b` sits inside `<u>underline</u>`, `~~strike~~`, or `<span style="color:#RRGGBB">`.
pub fn inline_extra_styles_at_cursor(line: &str, col_b: usize) -> (bool, bool, Option<String>) {
    (
        enclosing_inline_pair(line, col_b, "<u>", "</u>").is_some(),
        enclosing_inline_span(line, col_b, "~~").is_some(),
        enclosing_color_span(line, col_b).map(|(_, _, _, hex)| hex),
    )
}

fn count_unmatched_marker(before: &str, marker: &str) -> usize {
    let bytes = before.as_bytes();
    let mbytes = marker.as_bytes();
    let mut i = 0usize;
    let mut count = 0usize;
    while i + mbytes.len() <= bytes.len() {
        if bytes[i..].starts_with(mbytes)
            && (marker != "*"
                || (!bytes[i..].starts_with(b"**") && (i == 0 || bytes[i - 1] != b'*')))
        {
            count += 1;
            i += mbytes.len();
        } else {
            i += 1;
        }
    }
    count
}

/// When pressing Enter right before closing inline markers (`**`, `==`, `~~`, `*`, `` ` ``),
/// returns how many bytes to jump past them so Enter never splits `**bold\n**` across lines!
pub fn inline_close_advance(line: &str, col_b: usize) -> usize {
    let mut cur = col_b.min(line.len());
    while cur > 0 && !line.is_char_boundary(cur) {
        cur -= 1;
    }
    let start = cur;
    for _ in 0..6 {
        let rest = &line[cur..];
        let before = &line[..cur];
        let before_low = before.to_ascii_lowercase();
        if rest.starts_with("***")
            && count_unmatched_marker(before, "***") % 2 == 1
        {
            cur += 3;
        } else if rest.starts_with("**")
            && !rest.starts_with("***")
            && count_unmatched_marker(before, "**") % 2 == 1
        {
            cur += 2;
        } else if rest.starts_with("==") && count_unmatched_marker(before, "==") % 2 == 1 {
            cur += 2;
        } else if rest.starts_with("~~") && count_unmatched_marker(before, "~~") % 2 == 1 {
            cur += 2;
        } else if rest.starts_with('*')
            && !rest.starts_with("**")
            && count_unmatched_marker(before, "*") % 2 == 1
        {
            cur += 1;
        } else if rest.starts_with('`') && count_unmatched_marker(before, "`") % 2 == 1 {
            cur += 1;
        } else if rest.len() >= 4
            && rest.as_bytes()[..4].eq_ignore_ascii_case(b"</u>")
            && before_low.matches("<u>").count() > before_low.matches("</u>").count()
        {
            cur += 4;
        } else if rest.len() >= 7
            && rest.as_bytes()[..7].eq_ignore_ascii_case(b"</span>")
            && before_low.matches("<span style=\"color:").count() > before_low.matches("</span>").count()
        {
            cur += 7;
        } else {
            break;
        }
    }
    cur - start
}

/// Generates a clean empty Markdown table with `cols × rows` (`rows` includes the header row).
pub fn build_markdown_table(cols: usize, rows: usize) -> String {
    let c = cols.clamp(1, 12);
    let r = rows.clamp(1, 20);
    let mut out = String::new();
    out.push('|');
    for _ in 0..c {
        out.push_str("     |");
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

fn classify_list_line(line: &str) -> Option<(usize, usize, Option<usize>, &str)> {
    let ws_bytes = line.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
    let indent_w: usize = line[..ws_bytes]
        .bytes()
        .map(|b| if b == b'\t' { 2 } else { 1 })
        .sum();
    let after = &line[ws_bytes..];
    if after.starts_with("- ") || after.starts_with("* ") {
        return Some((ws_bytes, indent_w, None, ""));
    }
    if let Some((num, rest)) = parse_numbered_prefix(after) {
        return Some((ws_bytes, indent_w, Some(num), rest));
    }
    None
}

/// Renumbers contiguous Markdown numbered list blocks around `seed_line`,
/// maintaining independent hierarchical numbering across nested indentation depths.
pub fn renumber_numbered_list_lines(lines: &[String], seed_line: usize) -> Vec<(usize, String)> {
    if seed_line >= lines.len() || classify_list_line(&lines[seed_line]).is_none() {
        return Vec::new();
    }
    let mut start = seed_line;
    while start > 0 && classify_list_line(&lines[start - 1]).is_some() {
        start -= 1;
    }
    let mut end = seed_line + 1;
    while end < lines.len() && classify_list_line(&lines[end]).is_some() {
        end += 1;
    }
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut updates = Vec::new();
    for (idx, line) in lines.iter().enumerate().take(end).skip(start) {
        if let Some((ws_bytes, indent_w, num_opt, rest)) = classify_list_line(line) {
            while stack.last().map(|&(d, _)| d > indent_w).unwrap_or(false) {
                stack.pop();
            }
            if let Some(old_num) = num_opt {
                let next_num = if let Some(top) = stack.last_mut() {
                    if top.0 == indent_w {
                        top.1 += 1;
                        top.1
                    } else {
                        stack.push((indent_w, 1));
                        1
                    }
                } else {
                    stack.push((indent_w, 1));
                    1
                };
                if next_num != old_num {
                    updates.push((idx, format!("{}{}. {rest}", &line[..ws_bytes], next_num)));
                }
            }
        }
    }
    updates
}

fn parse_table_cells(line: &str) -> Vec<String> {
    let tr = line.trim();
    let ranges = split_table_cell_ranges(tr);
    if !ranges.is_empty() {
        return ranges
            .into_iter()
            .map(|(cs, ce)| tr[cs..ce].trim().to_owned())
            .collect();
    }
    let inner = tr.strip_prefix('|').unwrap_or(tr);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    vec![inner.trim().to_owned()]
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
            if rows.len() <= 2
                || (rel == 1 && is_table_separator(&all_lines[target_line]))
                || (rel == 0 && rows.len() >= 2 && is_table_separator(&all_lines[start + 1]))
            {
                return None;
            }
            rows.remove(rel);
        }
        "add_col" => {
            let ins = (target_col + 1).min(col_count);
            for (ri, r) in rows.iter_mut().enumerate() {
                let val = if ri == 1 && is_table_separator(&all_lines[start + 1]) {
                    "---".to_owned()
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
            if b.align != TextAlign::Left {
                o.insert("align".to_owned(), Json::Str(b.align.as_str().to_owned()));
            }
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
                RichBlockKind::H4 => {
                    o.insert("kind".to_owned(), Json::Str("h4".to_owned()));
                }
                RichBlockKind::H5 => {
                    o.insert("kind".to_owned(), Json::Str("h5".to_owned()));
                }
                RichBlockKind::H6 => {
                    o.insert("kind".to_owned(), Json::Str("h6".to_owned()));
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

/// Selects language-appropriate line/block comment tokens for a note or code file.
pub fn comment_token_for_path(path: Option<&str>, is_markdown: bool) -> (&'static str, &'static str) {
    let ext = path
        .and_then(|p| p.rsplit('.').next())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "rs" | "c" | "cc" | "cpp" | "h" | "hpp" | "js" | "jsx" | "ts" | "tsx" | "java"
        | "kt" | "kts" | "go" | "swift" | "cs" | "dart" => ("//", ""),
        "py" | "sh" | "bash" | "zsh" | "yaml" | "yml" | "toml" | "ini" | "conf" | "rb" => ("#", ""),
        "sql" | "lua" | "hs" => ("--", ""),
        "css" => ("/*", "*/"),
        "md" | "markdown" | "html" | "htm" | "xml" | "svg" => ("<!--", "-->"),
        _ if is_markdown => ("<!--", "-->"),
        _ => ("#", ""),
    }
}

/// VS Code + Helix hybrid line/block comment toggler preserving minimum common indent.
pub fn toggle_comments_lines(
    lines: &[String],
    line_tok: &str,
    block_close: &str,
) -> Vec<String> {
    if lines.is_empty() || line_tok.is_empty() {
        return lines.to_vec();
    }
    let non_blank: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, _)| i)
        .collect();

    if !block_close.is_empty() {
        if non_blank.is_empty() {
            let mut out = lines.to_vec();
            out[0] = format!("{} {line_tok}  {block_close}", out[0]);
            return out;
        }
        let all_commented = non_blank.iter().all(|&i| {
            let t = lines[i].trim();
            t.starts_with(line_tok) && t.ends_with(block_close) && t.len() >= line_tok.len() + block_close.len()
        });
        return lines
            .iter()
            .map(|l| {
                let lead = l.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
                let t = l[lead..].trim_end();
                if t.is_empty() {
                    return l.clone();
                }
                if all_commented {
                    let inner = &t[line_tok.len()..t.len() - block_close.len()];
                    let inner = inner.strip_prefix(' ').unwrap_or(inner);
                    let inner = inner.strip_suffix(' ').unwrap_or(inner);
                    format!("{}{}", &l[..lead], inner)
                } else {
                    format!("{}{line_tok} {t} {block_close}", &l[..lead])
                }
            })
            .collect();
    }

    if non_blank.is_empty() {
        return lines
            .iter()
            .enumerate()
            .map(|(i, l)| if i == 0 { format!("{l}{line_tok} ") } else { l.clone() })
            .collect();
    }

    let all_commented = non_blank.iter().all(|&i| {
        let lead = lines[i].bytes().take_while(|&b| b == b' ' || b == b'\t').count();
        lines[i][lead..].starts_with(line_tok)
    });

    if all_commented {
        return lines
            .iter()
            .map(|l| {
                let lead = l.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
                let rest = &l[lead..];
                if let Some(after) = rest.strip_prefix(line_tok) {
                    let after = after.strip_prefix(' ').unwrap_or(after);
                    format!("{}{}", &l[..lead], after)
                } else {
                    l.clone()
                }
            })
            .collect();
    }

    let min_indent = non_blank
        .iter()
        .map(|&i| lines[i].bytes().take_while(|&b| b == b' ' || b == b'\t').count())
        .min()
        .unwrap_or(0);

    lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                l.clone()
            } else {
                let at = min_indent.min(l.len());
                format!("{}{line_tok} {}", &l[..at], &l[at..])
            }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseTransform {
    Upper,
    Lower,
    Title,
}

/// Case transformer modeled after VS Code's `AbstractCaseAction` (preserves apostrophes in words).
pub fn transform_text_case(text: &str, mode: CaseTransform) -> String {
    match mode {
        CaseTransform::Upper => text.to_uppercase(),
        CaseTransform::Lower => text.to_lowercase(),
        CaseTransform::Title => {
            let mut out = String::with_capacity(text.len());
            let mut cap_next = true;
            let chars: Vec<char> = text.chars().collect();
            for (i, &ch) in chars.iter().enumerate() {
                if ch.is_alphanumeric() {
                    if cap_next {
                        for uc in ch.to_uppercase() {
                            out.push(uc);
                        }
                        cap_next = false;
                    } else {
                        for lc in ch.to_lowercase() {
                            out.push(lc);
                        }
                    }
                } else {
                    out.push(ch);
                    let is_internal_apos = (ch == '\'' || ch == '’')
                        && i > 0
                        && chars[i - 1].is_alphabetic()
                        && chars.get(i + 1).map(|n| n.is_alphabetic()).unwrap_or(false);
                    if !is_internal_apos {
                        cap_next = true;
                    }
                }
            }
            out
        }
    }
}

/// Joins multiple lines cleanly with single spaces, stripping inner indentation (VS Code JoinLinesAction).
pub fn join_lines_smart(lines: &[String]) -> String {
    let mut out = String::new();
    for l in lines {
        let trimmed_end = l.trim_end_matches([' ', '\t']);
        if out.is_empty() {
            out.push_str(trimmed_end);
        } else {
            let inner = l.trim();
            if inner.is_empty() {
                continue;
            }
            if !out.ends_with([' ', '\t']) {
                out.push(' ');
            }
            out.push_str(inner);
        }
    }
    out
}

/// Sorts lines case-insensitively with ordinal tiebreak (VS Code SortLinesCommand).
pub fn sort_lines_smart(lines: &[String], descending: bool) -> Vec<String> {
    let mut out = lines.to_vec();
    out.sort_by(|a, b| {
        let ord = a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b));
        if descending { ord.reverse() } else { ord }
    });
    out
}

/// Removes subsequent duplicate lines while keeping first occurrence order (VS Code DeleteDuplicateLinesAction).
pub fn delete_duplicate_lines_smart(lines: &[String]) -> (Vec<String>, usize) {
    let mut seen = std::collections::HashSet::with_capacity(lines.len());
    let mut out = Vec::with_capacity(lines.len());
    let mut removed = 0usize;
    for l in lines {
        if seen.insert(l.clone()) {
            out.push(l.clone());
        } else {
            removed += 1;
        }
    }
    (out, removed)
}

/// Trims trailing spaces/tabs from every line and returns `(trimmed_lines, modified_count)`.
pub fn trim_trailing_ws_lines(lines: &[String]) -> (Vec<String>, usize) {
    let mut changed = 0usize;
    let out = lines
        .iter()
        .map(|l| {
            let t = l.trim_end_matches([' ', '\t']);
            if t.len() != l.len() {
                changed += 1;
            }
            t.to_owned()
        })
        .collect();
    (out, changed)
}

/// Builds the active VS Code/Lapce-style sticky heading trail enclosing `top_line`.
pub fn sticky_heading_trail(
    engine: &crate::text_engine::TextEngine,
    top_line: usize,
) -> Vec<OutlineHeading> {
    if top_line == 0 {
        return Vec::new();
    }
    let headings = extract_outline_headings(engine, 500);
    let mut trail: Vec<OutlineHeading> = Vec::new();
    for h in headings {
        if h.line >= top_line {
            break;
        }
        while trail.last().map(|prev| prev.level >= h.level).unwrap_or(false) {
            trail.pop();
        }
        trail.push(h);
    }
    if trail.len() > 3 {
        trail.drain(0..trail.len() - 3);
    }
    trail
}

/// Helix-inspired positive indent delta histogram across leading non-blank lines.
pub fn auto_detect_indent_unit(engine: &crate::text_engine::TextEngine) -> &'static str {
    let limit = engine.line_count().min(300);
    let mut tab_score = 0.0f32;
    let mut sp2_score = 0.0f32;
    let mut sp4_score = 0.0f32;
    let mut prev_spaces = 0usize;

    for l in 0..limit {
        let (line, _) = engine.line_text_bounded(l, 64);
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with('\t') {
            tab_score += 2.0;
            prev_spaces = 0;
            continue;
        }
        let sp = line.bytes().take_while(|&b| b == b' ').count();
        if sp > prev_spaces {
            let delta = sp - prev_spaces;
            if delta == 2 {
                sp2_score += 1.0;
            } else if delta == 4 {
                sp4_score += 1.0;
            }
        }
        prev_spaces = sp;
    }

    if tab_score > sp2_score && tab_score > sp4_score {
        "\t"
    } else if sp2_score > sp4_score * 1.1 {
        "  "
    } else {
        "    "
    }
}

/// CodeMirror 6 `newlineAndIndent` plan: supports `{|}` double-break and post-opener auto-indent.
pub fn smart_code_newline_plan(
    line_before: &str,
    line_after: &str,
    indent_unit: &str,
) -> (String, Option<String>) {
    let base_indent: String = line_before
        .chars()
        .take_while(|&c| c == ' ' || c == '\t')
        .collect();
    let tb = line_before.trim_end();
    let ta = line_after.trim_start();
    let between_pair = (tb.ends_with('{') && ta.starts_with('}'))
        || (tb.ends_with('[') && ta.starts_with(']'))
        || (tb.ends_with('(') && ta.starts_with(')'));
    if between_pair {
        return (format!("{base_indent}{indent_unit}"), Some(base_indent));
    }
    if tb.ends_with('{') || tb.ends_with('[') || tb.ends_with('(') || tb.ends_with(':') {
        return (format!("{base_indent}{indent_unit}"), None);
    }
    (base_indent, None)
}

/// Progressively expands `[sel_start..sel_end]` through word -> inner quote/bracket -> outer -> line -> paragraph.
pub fn expand_selection_range(
    engine: &crate::text_engine::TextEngine,
    sel_start: usize,
    sel_end: usize,
) -> Option<(usize, usize)> {
    let total_len = engine.len_bytes();
    let (s, e) = (sel_start.min(sel_end).min(total_len), sel_start.max(sel_end).min(total_len));
    let total_lines = engine.line_count();
    if total_lines == 0 {
        return None;
    }
    let (sl, col_s) = engine.byte_to_line_col(s);
    let ls = engine.line_start_byte(sl);
    let lt = engine.line_text(sl);
    let le = ls + lt.len();

    if s == e {
        let (ws, we) = crate::text_chunk::word_range_at(&lt, col_s);
        if we > ws {
            return Some((ls + ws, ls + we));
        }
    }

    // Check inline quotes on the same line if selection lies inside one line
    if s >= ls && e <= le {
        for q in [b'"', b'\'', b'`'] {
            let bytes = lt.as_bytes();
            let mut idx = 0usize;
            while idx < bytes.len() {
                if bytes[idx] == q {
                    if let Some(rel_close) = bytes[idx + 1..].iter().position(|&b| b == q) {
                        let qs = ls + idx;
                        let qe = qs + 1 + rel_close;
                        if qs < s && e <= qe && (s > qs + 1 || e < qe) {
                            return Some((qs + 1, qe));
                        }
                        if s == qs + 1 && e == qe {
                            return Some((qs, qe + 1));
                        }
                        idx = idx + 1 + rel_close + 1;
                        continue;
                    }
                }
                idx += 1;
            }
        }
    }

    // Check enclosing balanced brackets `()`, `[]`, `{}` in bounded 8KB window
    const WIN: usize = 8_192;
    let win_s = s.saturating_sub(WIN);
    let win_e = (e + WIN).min(total_len);
    let left_slice = engine.slice_bytes(win_s, s);
    let right_slice = engine.slice_bytes(e, win_e);
    let mut best: Option<(usize, usize)> = None;
    for (ob, cb) in [(b'(', b')'), (b'[', b']'), (b'{', b'}')] {
        let mut depth = 0usize;
        let mut open_abs = None;
        for i in (0..left_slice.len()).rev() {
            if left_slice[i] == cb {
                depth += 1;
            } else if left_slice[i] == ob {
                if depth == 0 {
                    open_abs = Some(win_s + i);
                    break;
                }
                depth -= 1;
            }
        }
        if let Some(oa) = open_abs {
            let mut depth_r = 0usize;
            let mut close_abs = None;
            for (i, &ch) in right_slice.iter().enumerate() {
                if ch == ob {
                    depth_r += 1;
                } else if ch == cb {
                    if depth_r == 0 {
                        close_abs = Some(e + i);
                        break;
                    }
                    depth_r -= 1;
                }
            }
            if let Some(ca) = close_abs {
                let candidate = if s > oa + 1 || e < ca {
                    (oa + 1, ca)
                } else {
                    (oa, ca + 1)
                };
                if best.map(|b| (candidate.1 - candidate.0) < (b.1 - b.0)).unwrap_or(true) {
                    best = Some(candidate);
                }
            }
        }
    }
    if let Some((bs, be)) = best {
        if bs < s || be > e {
            return Some((bs, be));
        }
    }

    let (el, _) = engine.byte_to_line_col(e);
    if sl == el && (s > ls || e < le) {
        return Some((ls, le));
    }

    // Paragraph expansion
    let mut p_start = sl;
    while p_start > 0 && !engine.line_text_bounded(p_start - 1, 64).0.trim().is_empty() {
        p_start -= 1;
    }
    let mut p_end = el;
    while p_end + 1 < total_lines && !engine.line_text_bounded(p_end + 1, 64).0.trim().is_empty() {
        p_end += 1;
    }
    let ps = engine.line_start_byte(p_start);
    let pe = engine.line_end_byte(p_end, false);
    if ps < s || pe > e {
        return Some((ps, pe));
    }
    if s > 0 || e < total_len {
        return Some((0, total_len));
    }
    None
}
