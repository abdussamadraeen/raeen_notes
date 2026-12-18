use std::sync::Arc;

/// Backing byte storage that `TextChunk` slices point into without copying.
/// The core crate only uses `Arc<[u8]>`, while platform layers (such as the
/// Windows app) can plug in a read-only memory-mapped file.
pub trait ByteStore: Send + Sync {
    fn as_bytes(&self) -> &[u8];
}

struct OwnedBytes(Box<[u8]>);

impl ByteStore for OwnedBytes {
    #[inline]
    fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Shared, immutable handle to a backing byte buffer.
#[derive(Clone)]
pub struct ByteBlock {
    store: Arc<dyn ByteStore>,
}

impl ByteBlock {
    #[inline]
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self {
            store: Arc::new(OwnedBytes(bytes.into_boxed_slice())),
        }
    }

    #[inline]
    pub fn from_store(store: Arc<dyn ByteStore>) -> Self {
        Self { store }
    }

    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        self.store.as_bytes()
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.store.as_bytes().len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl std::fmt::Debug for ByteBlock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ByteBlock")
            .field("len", &self.len())
            .finish()
    }
}

/// Associative summary cached at every internal tree node.
/// Tracking `starts_with_lf` and `ends_with_cr` keeps line counts exact
/// even if a piece boundary ever lands between `\r` and `\n`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextStats {
    pub bytes: usize,
    pub utf16: usize,
    pub line_breaks: usize,
    pub starts_with_lf: bool,
    pub ends_with_cr: bool,
}

impl TextStats {
    pub const ZERO: Self = Self {
        bytes: 0,
        utf16: 0,
        line_breaks: 0,
        starts_with_lf: false,
        ends_with_cr: false,
    };

    #[inline]
    pub fn combine(self, other: Self) -> Self {
        if self.bytes == 0 {
            return other;
        }
        if other.bytes == 0 {
            return self;
        }
        let crlf_seam = usize::from(self.ends_with_cr && other.starts_with_lf);
        Self {
            bytes: self.bytes + other.bytes,
            utf16: self.utf16 + other.utf16,
            line_breaks: self.line_breaks + other.line_breaks - crlf_seam,
            starts_with_lf: self.starts_with_lf,
            ends_with_cr: other.ends_with_cr,
        }
    }
}

/// Immutable slice pointing into either a `ByteBlock` (zero-copy, great for
/// mmap and loaded files) or a small inline UTF-8 buffer (great for typing
/// coalescing with zero allocation churn).
#[derive(Clone, Debug)]
pub enum ChunkData {
    Shared {
        block: ByteBlock,
        start: usize,
        end: usize,
    },
    Inline(String),
}

/// Leaf piece inside `TextEngine`.
#[derive(Clone, Debug)]
pub struct TextChunk {
    data: ChunkData,
    stats: TextStats,
}

pub const INLINE_CHUNK_MAX: usize = 512;

impl TextChunk {
    #[inline]
    pub fn from_shared(block: ByteBlock, start: usize, end: usize) -> Self {
        debug_assert!(start <= end && end <= block.len());
        let stats = compute_stats(&block.as_bytes()[start..end]);
        Self {
            data: ChunkData::Shared { block, start, end },
            stats,
        }
    }

    #[inline]
    pub fn from_shared_with_stats(
        block: ByteBlock,
        start: usize,
        end: usize,
        stats: TextStats,
    ) -> Self {
        debug_assert!(start <= end && end <= block.len());
        Self {
            data: ChunkData::Shared { block, start, end },
            stats,
        }
    }

    #[inline]
    pub fn from_inline(text: String) -> Self {
        let stats = compute_stats(text.as_bytes());
        Self {
            data: ChunkData::Inline(text),
            stats,
        }
    }

    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        match &self.data {
            ChunkData::Shared { block, start, end } => &block.as_bytes()[*start..*end],
            ChunkData::Inline(s) => s.as_bytes(),
        }
    }

    #[inline]
    pub fn as_str_lossy_slice(&self) -> &str {
        // Every chunk is split only on valid UTF-8 boundaries.
        // If a user ever opens raw invalid UTF-8 bytes, callers rendering text
        // go through `append_utf8_lossy` instead.
        std::str::from_utf8(self.as_bytes()).unwrap_or("")
    }

    #[inline]
    pub fn stats(&self) -> TextStats {
        self.stats
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.stats.bytes
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.stats.bytes == 0
    }

    #[inline]
    pub fn is_inline(&self) -> bool {
        matches!(self.data, ChunkData::Inline(_))
    }

    /// Slices `[local_start..local_end]` without copying shared buffers.
    pub fn slice(&self, local_start: usize, local_end: usize) -> Self {
        debug_assert!(local_start <= local_end && local_end <= self.len());
        match &self.data {
            ChunkData::Shared { block, start, .. } => {
                Self::from_shared(block.clone(), *start + local_start, *start + local_end)
            }
            ChunkData::Inline(s) => {
                let bytes = &s.as_bytes()[local_start..local_end];
                let text = String::from_utf8_lossy(bytes).into_owned();
                Self::from_inline(text)
            }
        }
    }

    /// Appends `text` into this inline chunk in place if it stays small.
    /// Returns `true` if appended in place.
    pub fn try_append_inline(&mut self, text: &str) -> bool {
        if let ChunkData::Inline(existing) = &mut self.data {
            if existing.len() + text.len() <= INLINE_CHUNK_MAX {
                existing.push_str(text);
                let added = compute_stats(text.as_bytes());
                self.stats = self.stats.combine(added);
                return true;
            }
        }
        false
    }

    /// Inserts `text` inside an inline chunk in place if it stays small.
    pub fn try_insert_inline(&mut self, local_byte: usize, text: &str) -> bool {
        if let ChunkData::Inline(existing) = &mut self.data {
            if existing.len() + text.len() <= INLINE_CHUNK_MAX
                && existing.is_char_boundary(local_byte)
            {
                existing.insert_str(local_byte, text);
                self.stats = compute_stats(existing.as_bytes());
                return true;
            }
        }
        false
    }

    /// Attempts to merge `other` into `self` if both are tiny inline chunks
    /// or adjacent slices of the exact same `ByteBlock`.
    pub fn try_merge(&mut self, other: &Self) -> bool {
        match (&mut self.data, &other.data) {
            (
                ChunkData::Shared { block: b1, end: e1, .. },
                ChunkData::Shared {
                    block: b2,
                    start: s2,
                    end: e2,
                },
            ) if Arc::ptr_eq(&b1.store, &b2.store) && *e1 == *s2 => {
                *e1 = *e2;
                self.stats = self.stats.combine(other.stats);
                true
            }
            (ChunkData::Inline(a), ChunkData::Inline(b))
                if a.len() + b.len() <= INLINE_CHUNK_MAX =>
            {
                a.push_str(b);
                self.stats = self.stats.combine(other.stats);
                true
            }
            _ => false,
        }
    }
}

/// Computes exact `(bytes, utf16, line_breaks, starts_with_lf, ends_with_cr)`.
/// Uses AVX2 on x86_64 when available, otherwise fast 64-bit SWAR scanning for
/// ASCII runs, falling back cleanly to UTF-8 decoding only on non-ASCII bytes.
pub fn compute_stats(bytes: &[u8]) -> TextStats {
    if bytes.is_empty() {
        return TextStats::ZERO;
    }

    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if is_x86_feature_detected!("avx2") && bytes.len() >= 64 {
            // SAFETY: runtime check confirmed AVX2 support.
            return unsafe { compute_stats_avx2(bytes) };
        }
    }

    compute_stats_scalar_swar(bytes)
}

#[inline]
fn compute_stats_scalar_swar(bytes: &[u8]) -> TextStats {
    let starts_with_lf = bytes[0] == b'\n';
    let ends_with_cr = bytes[bytes.len() - 1] == b'\r';

    let mut i = 0;
    let mut line_breaks = 0usize;
    let mut utf16 = 0usize;
    let mut prev_cr = false;

    while i < bytes.len() {
        // Fast 8-byte pure-ASCII SWAR path.
        if i + 8 <= bytes.len() {
            let mut word_bytes = [0u8; 8];
            word_bytes.copy_from_slice(&bytes[i..i + 8]);
            let word = u64::from_ne_bytes(word_bytes);
            if (word & 0x8080_8080_8080_8080) == 0 {
                let lf_mask = has_byte_u64(word, b'\n');
                let cr_mask = has_byte_u64(word, b'\r');
                if lf_mask == 0 && cr_mask == 0 {
                    utf16 += 8;
                    prev_cr = false;
                    i += 8;
                    continue;
                }
            }
        }

        let b = bytes[i];
        if b < 0x80 {
            if b == b'\n' {
                if !prev_cr {
                    line_breaks += 1;
                }
                prev_cr = false;
            } else if b == b'\r' {
                line_breaks += 1;
                prev_cr = true;
            } else {
                prev_cr = false;
            }
            utf16 += 1;
            i += 1;
        } else if b < 0xC0 {
            // Lone continuation byte (invalid UTF-8); count as 1 replacement unit.
            prev_cr = false;
            utf16 += 1;
            i += 1;
        } else if b < 0xE0 {
            prev_cr = false;
            utf16 += 1;
            i += if i + 1 < bytes.len() && is_cont(bytes[i + 1]) {
                2
            } else {
                1
            };
        } else if b < 0xF0 {
            prev_cr = false;
            utf16 += 1;
            if i + 2 < bytes.len() && is_cont(bytes[i + 1]) && is_cont(bytes[i + 2]) {
                i += 3;
            } else {
                i += 1;
            }
        } else {
            prev_cr = false;
            if i + 3 < bytes.len()
                && is_cont(bytes[i + 1])
                && is_cont(bytes[i + 2])
                && is_cont(bytes[i + 3])
            {
                utf16 += 2; // surrogate pair in UTF-16
                i += 4;
            } else {
                utf16 += 1;
                i += 1;
            }
        }
    }

    TextStats {
        bytes: bytes.len(),
        utf16,
        line_breaks,
        starts_with_lf,
        ends_with_cr,
    }
}

#[inline]
const fn has_byte_u64(x: u64, n: u8) -> u64 {
    let v = x ^ (0x0101_0101_0101_0101u64 * n as u64);
    v.wrapping_sub(0x0101_0101_0101_0101u64) & !v & 0x8080_8080_8080_8080u64
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx2")]
unsafe fn compute_stats_avx2(bytes: &[u8]) -> TextStats {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::*;

    let starts_with_lf = bytes[0] == b'\n';
    let ends_with_cr = bytes[bytes.len() - 1] == b'\r';

    let mut i = 0usize;
    let mut line_breaks = 0usize;
    let mut utf16 = 0usize;
    let mut prev_cr = false;

    let v_lf = _mm256_set1_epi8(b'\n' as i8);
    let v_cr = _mm256_set1_epi8(b'\r' as i8);

    while i + 32 <= bytes.len() {
        // SAFETY: i + 32 <= bytes.len().
        let chunk = unsafe { _mm256_loadu_si256(bytes.as_ptr().add(i) as *const __m256i) };
        let non_ascii = _mm256_movemask_epi8(chunk) as u32;
        if non_ascii == 0 {
            let lf_mask = _mm256_movemask_epi8(_mm256_cmpeq_epi8(chunk, v_lf)) as u32;
            let cr_mask = _mm256_movemask_epi8(_mm256_cmpeq_epi8(chunk, v_cr)) as u32;
            if cr_mask == 0 && !prev_cr {
                line_breaks += lf_mask.count_ones() as usize;
                prev_cr = false;
            } else {
                // Count standalone CR and LF not immediately preceded by CR.
                let cr_shifted = (cr_mask << 1) | u32::from(prev_cr);
                let fresh_lf = lf_mask & !cr_shifted;
                line_breaks += cr_mask.count_ones() as usize + fresh_lf.count_ones() as usize;
                prev_cr = (cr_mask & (1u32 << 31)) != 0;
            }
            utf16 += 32;
            i += 32;
        } else {
            // Non-ASCII encountered: handle the next 32+ bytes via UTF-8 decoder.
            let tail_end = (i + 36).min(bytes.len());
            let mut end = tail_end;
            while end < bytes.len() && is_cont(bytes[end]) {
                end += 1;
            }
            let sub = compute_stats_scalar_swar(&bytes[i..end]);
            let crlf_seam = usize::from(prev_cr && sub.starts_with_lf);
            line_breaks += sub.line_breaks - crlf_seam;
            utf16 += sub.utf16;
            prev_cr = sub.ends_with_cr;
            i = end;
        }
    }

    if i < bytes.len() {
        let sub = compute_stats_scalar_swar(&bytes[i..]);
        let crlf_seam = usize::from(prev_cr && sub.starts_with_lf);
        line_breaks += sub.line_breaks - crlf_seam;
        utf16 += sub.utf16;
    }

    TextStats {
        bytes: bytes.len(),
        utf16,
        line_breaks,
        starts_with_lf,
        ends_with_cr,
    }
}

#[inline]
pub const fn is_cont(b: u8) -> bool {
    (b & 0xC0) == 0x80
}

#[inline]
pub fn is_char_boundary(bytes: &[u8], idx: usize) -> bool {
    if idx == 0 || idx == bytes.len() {
        return true;
    }
    if idx > bytes.len() {
        return false;
    }
    !is_cont(bytes[idx])
}

/// Snaps `idx` backward to the nearest valid UTF-8 character boundary.
#[inline]
pub fn snap_boundary_backward(bytes: &[u8], idx: usize) -> usize {
    let mut i = idx.min(bytes.len());
    let mut steps = 0;
    while i > 0 && i < bytes.len() && is_cont(bytes[i]) && steps < 4 {
        i -= 1;
        steps += 1;
    }
    i
}

/// Snaps `idx` forward to the nearest valid UTF-8 character boundary.
#[inline]
pub fn snap_boundary_forward(bytes: &[u8], idx: usize) -> usize {
    let mut i = idx.min(bytes.len());
    let mut steps = 0;
    while i < bytes.len() && is_cont(bytes[i]) && steps < 4 {
        i += 1;
        steps += 1;
    }
    i
}

/// Snaps a split point so it never lands mid-UTF-8 char or between `\r` and `\n`.
#[inline]
pub fn snap_chunk_boundary(bytes: &[u8], idx: usize) -> usize {
    let mut i = snap_boundary_backward(bytes, idx);
    if i > 0 && i < bytes.len() && bytes[i - 1] == b'\r' && bytes[i] == b'\n' {
        i += 1;
    }
    i
}

/// Counts UTF-16 code units in a UTF-8 slice.
#[inline]
pub fn count_utf16(bytes: &[u8]) -> usize {
    compute_stats(bytes).utf16
}

/// Finds the byte offset within `bytes` corresponding to `target_utf16` code units.
pub fn utf16_to_byte_offset(bytes: &[u8], target_utf16: usize) -> usize {
    let mut i = 0;
    let mut u16_pos = 0;
    while i < bytes.len() && u16_pos < target_utf16 {
        let b = bytes[i];
        if b < 0x80 {
            u16_pos += 1;
            i += 1;
        } else if b < 0xC0 {
            u16_pos += 1;
            i += 1;
        } else if b < 0xE0 {
            u16_pos += 1;
            i += if i + 1 < bytes.len() && is_cont(bytes[i + 1]) {
                2
            } else {
                1
            };
        } else if b < 0xF0 {
            u16_pos += 1;
            i += if i + 2 < bytes.len() && is_cont(bytes[i + 1]) && is_cont(bytes[i + 2]) {
                3
            } else {
                1
            };
        } else if i + 3 < bytes.len()
            && is_cont(bytes[i + 1])
            && is_cont(bytes[i + 2])
            && is_cont(bytes[i + 3])
        {
            if u16_pos + 2 > target_utf16 {
                break;
            }
            u16_pos += 2;
            i += 4;
        } else {
            u16_pos += 1;
            i += 1;
        }
    }
    i
}

/// Returns the byte offset of the `n`-th line break (0-based) within `bytes`,
/// pointing to the first byte *after* that line break.
/// Uses 8-byte SWAR skipping for fast jumps inside large chunks.
pub fn byte_after_nth_line_break(bytes: &[u8], target: usize) -> Option<usize> {
    if target == 0 {
        return Some(0);
    }
    let mut count = 0usize;
    let mut i = 0usize;
    let len = bytes.len();
    while i < len {
        // Fast 8-byte skip when no '\n' or '\r' is present.
        while i + 8 <= len {
            let mut wb = [0u8; 8];
            wb.copy_from_slice(&bytes[i..i + 8]);
            let w = u64::from_ne_bytes(wb);
            if has_byte_u64(w, b'\n') == 0 && has_byte_u64(w, b'\r') == 0 {
                i += 8;
            } else {
                break;
            }
        }
        if i >= len {
            break;
        }
        let b = bytes[i];
        if b == b'\n' {
            count += 1;
            if count == target {
                return Some(i + 1);
            }
            i += 1;
        } else if b == b'\r' {
            if i + 1 < len && bytes[i + 1] == b'\n' {
                count += 1;
                if count == target {
                    return Some(i + 2);
                }
                i += 2;
            } else {
                count += 1;
                if count == target {
                    return Some(i + 1);
                }
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    None
}

// --- Zero-dependency Unicode grapheme & word stepping ---

#[inline]
pub fn is_zwj(ch: char) -> bool {
    ch == '\u{200D}'
}

#[inline]
pub fn is_extend(ch: char) -> bool {
    let c = ch as u32;
    matches!(
        c,
        0x0300..=0x036F   // Combining Diacritical Marks
        | 0x0483..=0x0489 // Cyrillic combining
        | 0x0591..=0x05BD // Hebrew marks
        | 0x05BF | 0x05C1..=0x05C2 | 0x05C4..=0x05C5 | 0x05C7
        | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7..=0x06E8 | 0x06EA..=0x06ED // Arabic
        | 0x0900..=0x0903 | 0x093A..=0x094F | 0x0951..=0x0957 | 0x0962..=0x0963 // Devanagari marks/matras/virama
        | 0x0981..=0x0983 | 0x09BC | 0x09BE..=0x09C4 | 0x09C7..=0x09C8 | 0x09CB..=0x09CD | 0x09D7 | 0x09E2..=0x09E3 // Bengali
        | 0x0A01..=0x0A03 | 0x0A3C | 0x0A3E..=0x0A4D | 0x0A51 | 0x0A70..=0x0A71 | 0x0A75 // Gurmukhi
        | 0x0A81..=0x0A83 | 0x0ABC | 0x0ABE..=0x0ACD | 0x0AE2..=0x0AE3 // Gujarati
        | 0x0B82 | 0x0BBE..=0x0BCD | 0x0BD7 // Tamil
        | 0x0C00..=0x0C04 | 0x0C3E..=0x0C56 | 0x0C62..=0x0C63 // Telugu
        | 0x0D00..=0x0D03 | 0x0D3B..=0x0D4D | 0x0D57 | 0x0D62..=0x0D63 // Malayalam
        | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E // Thai
        | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF
        | 0x20D0..=0x20FF // Combining marks for symbols (keycap enclosing 0x20E3)
        | 0xFE00..=0xFE0F // Variation Selectors
        | 0xFE20..=0xFE2F
        | 0x1F3FB..=0x1F3FF // Emoji skin tone modifiers
        | 0xE0100..=0xE01EF // Variation Selectors Supplement
        | 0xE0020..=0xE007F // Emoji tag sequences (subdivision flags)
    )
}

#[inline]
pub fn is_indic_virama(ch: char) -> bool {
    matches!(
        ch as u32,
        0x094D | 0x09CD | 0x0A4D | 0x0ACD | 0x0B4D | 0x0BCD | 0x0C4D | 0x0CCD | 0x0D4D
    )
}

#[inline]
pub fn is_regional_indicator(ch: char) -> bool {
    matches!(ch as u32, 0x1F1E6..=0x1F1FF)
}

/// Steps forward by one user-perceived grapheme cluster inside `s` starting at `pos`.
pub fn next_grapheme(s: &str, pos: usize) -> usize {
    if pos >= s.len() {
        return s.len();
    }
    let pos = snap_boundary_backward(s.as_bytes(), pos);
    let bytes = s.as_bytes();
    if bytes[pos] == b'\r' && pos + 1 < bytes.len() && bytes[pos + 1] == b'\n' {
        return pos + 2;
    }

    let mut iter = s[pos..].char_indices();
    let Some((_, first)) = iter.next() else {
        return s.len();
    };
    let mut end = pos + first.len_utf8();
    if first == '\n' || first == '\r' {
        return end;
    }

    // Regional indicator flag pairs (count preceding consecutive indicators).
    if is_regional_indicator(first) {
        let prev_count = s[..pos]
            .chars()
            .rev()
            .take_while(|&c| is_regional_indicator(c))
            .count();
        if prev_count % 2 == 0 {
            if let Some((_, next)) = iter.next() {
                if is_regional_indicator(next) {
                    return end + next.len_utf8();
                }
            }
        }
        return end;
    }

    let mut prev = first;
    while let Some((rel, ch)) = iter.next() {
        if ch == '\r' || ch == '\n' {
            break;
        }
        if is_extend(ch) || is_zwj(ch) || is_zwj(prev) || is_indic_virama(prev) {
            end = pos + rel + ch.len_utf8();
            prev = ch;
        } else {
            break;
        }
    }
    end
}

/// Steps backward by one user-perceived grapheme cluster inside `s` ending at `pos`.
pub fn prev_grapheme(s: &str, pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }
    let target = snap_boundary_backward(s.as_bytes(), pos.min(s.len()));
    let scan_from = if target > 128 {
        let mut p = snap_boundary_forward(s.as_bytes(), target - 128);
        while p < target && s.as_bytes()[p] != b'\n' && s.as_bytes()[p] != b'\r' {
            p += 1;
        }
        if p < target {
            p + 1
        } else {
            snap_boundary_backward(s.as_bytes(), target.saturating_sub(128))
        }
    } else {
        0
    };
    let mut cur = scan_from;
    let mut last = cur;
    while cur < target {
        last = cur;
        let next = next_grapheme(s, cur);
        if next <= cur {
            break;
        }
        cur = next;
    }
    last
}

#[inline]
pub fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// Steps backward by one word boundary inside `s` from byte `pos`.
pub fn prev_word(s: &str, pos: usize) -> usize {
    let pos = snap_boundary_backward(s.as_bytes(), pos.min(s.len()));
    let mut chars = s[..pos].char_indices().rev().peekable();
    // Skip trailing horizontal whitespace.
    while let Some(&(_, ch)) = chars.peek() {
        if ch.is_whitespace() && ch != '\n' && ch != '\r' {
            chars.next();
        } else {
            break;
        }
    }
    let Some(&(idx, first)) = chars.peek() else {
        return 0;
    };
    if first == '\n' || first == '\r' {
        return idx;
    }
    let want_word = is_word_char(first);
    let mut out = idx;
    for (i, ch) in chars {
        if ch == '\n' || ch == '\r' || ch.is_whitespace() || is_word_char(ch) != want_word {
            break;
        }
        out = i;
    }
    out
}

/// Steps forward by one word boundary inside `s` from byte `pos`.
pub fn next_word(s: &str, pos: usize) -> usize {
    let pos = snap_boundary_backward(s.as_bytes(), pos.min(s.len()));
    let mut chars = s[pos..].char_indices().peekable();
    let Some(&(_, first)) = chars.peek() else {
        return s.len();
    };
    if first == '\n' || first == '\r' {
        return next_grapheme(s, pos);
    }
    if first.is_whitespace() {
        let mut end = pos;
        for (rel, ch) in chars {
            if !ch.is_whitespace() || ch == '\n' || ch == '\r' {
                return pos + rel;
            }
            end = pos + rel + ch.len_utf8();
        }
        return end;
    }
    let want_word = is_word_char(first);
    let mut end = pos;
    for (rel, ch) in chars {
        if ch == '\n' || ch == '\r' || ch.is_whitespace() || is_word_char(ch) != want_word {
            return pos + rel;
        }
        end = pos + rel + ch.len_utf8();
    }
    end
}

/// Returns `(start, end)` byte range of the word or punctuation run around `pos`.
pub fn word_range_at(s: &str, pos: usize) -> (usize, usize) {
    let pos = snap_boundary_backward(s.as_bytes(), pos.min(s.len()));
    if s.is_empty() {
        return (0, 0);
    }
    let ch = if pos < s.len() {
        s[pos..].chars().next()
    } else {
        s[..pos].chars().next_back()
    };
    let Some(c) = ch else { return (pos, pos) };
    if c == '\n' || c == '\r' {
        return (pos, pos);
    }
    let cat = if is_word_char(c) {
        0u8
    } else if c.is_whitespace() {
        1u8
    } else {
        2u8
    };
    let class_of = |x: char| -> u8 {
        if x == '\n' || x == '\r' {
            3
        } else if is_word_char(x) {
            0
        } else if x.is_whitespace() {
            1
        } else {
            2
        }
    };

    let mut start = pos;
    for (i, x) in s[..pos].char_indices().rev() {
        if class_of(x) != cat {
            break;
        }
        start = i;
    }
    let mut end = pos;
    for (rel, x) in s[pos..].char_indices() {
        if class_of(x) != cat {
            break;
        }
        end = pos + rel + x.len_utf8();
    }
    (start, end)
}
