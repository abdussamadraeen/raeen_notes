/// Subtle, zero-copy span highlighter for plain Markdown lines.
/// Keeps writing calm and readable with zero heavy parser dependencies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanKind {
    Heading,
    Marker,
    Bold,
    Italic,
    Code,
    Quote,
    Link,
    Fence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StyleSpan {
    pub utf16_start: u32,
    pub utf16_len: u32,
    pub kind: SpanKind,
}

/// Computes Markdown styling spans in UTF-16 offsets for DirectWrite.
/// `in_fence` indicates whether the line sits inside a fenced ``` code block.
pub fn highlight_markdown_line(line: &str, in_fence: bool) -> Vec<StyleSpan> {
    let mut spans = Vec::new();
    let trimmed = line.trim_start();
    let leading_u16 = line[..line.len() - trimmed.len()].encode_utf16().count() as u32;

    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        let len = line.encode_utf16().count() as u32;
        spans.push(StyleSpan {
            utf16_start: 0,
            utf16_len: len,
            kind: SpanKind::Fence,
        });
        return spans;
    }

    if in_fence {
        let len = line.encode_utf16().count() as u32;
        if len > 0 {
            spans.push(StyleSpan {
                utf16_start: 0,
                utf16_len: len,
                kind: SpanKind::Code,
            });
        }
        return spans;
    }

    // Headings (# .. ######)
    if trimmed.starts_with('#') {
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes)
            && trimmed
                .as_bytes()
                .get(hashes)
                .map(|&b| b == b' ' || b == b'\t')
                .unwrap_or(false)
        {
            let total_u16 = line.encode_utf16().count() as u32;
            spans.push(StyleSpan {
                utf16_start: leading_u16,
                utf16_len: hashes as u32,
                kind: SpanKind::Marker,
            });
            spans.push(StyleSpan {
                utf16_start: leading_u16 + hashes as u32,
                utf16_len: total_u16.saturating_sub(leading_u16 + hashes as u32),
                kind: SpanKind::Heading,
            });
            return spans;
        }
    }

    // Blockquotes
    if trimmed.starts_with('>') {
        let total_u16 = line.encode_utf16().count() as u32;
        spans.push(StyleSpan {
            utf16_start: leading_u16,
            utf16_len: 1,
            kind: SpanKind::Marker,
        });
        spans.push(StyleSpan {
            utf16_start: leading_u16 + 1,
            utf16_len: total_u16.saturating_sub(leading_u16 + 1),
            kind: SpanKind::Quote,
        });
        return spans;
    }

    // List markers (-, *, +, 1.)
    if (trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ "))
        && trimmed.len() >= 2
    {
        spans.push(StyleSpan {
            utf16_start: leading_u16,
            utf16_len: 1,
            kind: SpanKind::Marker,
        });
    }

    // Inline code, bold, italic, and links using byte-to-UTF-16 tracking.
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut u16_pos = 0u32;
    while i < bytes.len() {
        let ch = line[i..].chars().next().unwrap();
        let ch_u16 = ch.len_utf16() as u32;
        let ch_len = ch.len_utf8();

        if ch == '`' {
            if let Some(rel) = line[i + 1..].find('`') {
                let inner_end = i + 1 + rel;
                let span_u16 = line[i..=inner_end].encode_utf16().count() as u32;
                spans.push(StyleSpan {
                    utf16_start: u16_pos,
                    utf16_len: span_u16,
                    kind: SpanKind::Code,
                });
                u16_pos += span_u16;
                i = inner_end + 1;
                continue;
            }
        }

        if ch == '*' && bytes.get(i + 1) == Some(&b'*') {
            if let Some(rel) = line[i + 2..].find("**") {
                if rel > 0 {
                    let close_end = i + 2 + rel + 2;
                    let total = line[i..close_end].encode_utf16().count() as u32;
                    spans.push(StyleSpan {
                        utf16_start: u16_pos,
                        utf16_len: total,
                        kind: SpanKind::Bold,
                    });
                    spans.push(StyleSpan {
                        utf16_start: u16_pos,
                        utf16_len: 2,
                        kind: SpanKind::Marker,
                    });
                    spans.push(StyleSpan {
                        utf16_start: u16_pos + total - 2,
                        utf16_len: 2,
                        kind: SpanKind::Marker,
                    });
                    u16_pos += total;
                    i = close_end;
                    continue;
                }
            }
        }

        if ch == '*' && bytes.get(i + 1).map(|&b| b != b' ' && b != b'*').unwrap_or(false) {
            if let Some(rel) = line[i + 1..].find('*') {
                if rel > 0 {
                    let close_end = i + 1 + rel + 1;
                    let total = line[i..close_end].encode_utf16().count() as u32;
                    spans.push(StyleSpan {
                        utf16_start: u16_pos,
                        utf16_len: total,
                        kind: SpanKind::Italic,
                    });
                    spans.push(StyleSpan {
                        utf16_start: u16_pos,
                        utf16_len: 1,
                        kind: SpanKind::Marker,
                    });
                    spans.push(StyleSpan {
                        utf16_start: u16_pos + total - 1,
                        utf16_len: 1,
                        kind: SpanKind::Marker,
                    });
                    u16_pos += total;
                    i = close_end;
                    continue;
                }
            }
        }

        if ch == '[' {
            if let Some(mid) = line[i + 1..].find("](") {
                let url_start = i + 1 + mid + 2;
                if let Some(url_rel) = line[url_start..].find(')') {
                    let end = url_start + url_rel + 1;
                    let total = line[i..end].encode_utf16().count() as u32;
                    spans.push(StyleSpan {
                        utf16_start: u16_pos,
                        utf16_len: total,
                        kind: SpanKind::Link,
                    });
                    u16_pos += total;
                    i = end;
                    continue;
                }
            }
        }

        u16_pos += ch_u16;
        i += ch_len;
    }

    spans
}
