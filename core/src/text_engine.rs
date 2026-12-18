use std::io::{self, Write};
use std::sync::Arc;

use crate::safety_log::crc32c_update;
use crate::text_chunk::{
    byte_after_nth_line_break, compute_stats, is_cont, snap_boundary_backward,
    snap_chunk_boundary, utf16_to_byte_offset, ByteBlock, ByteStore, TextChunk, TextStats,
    INLINE_CHUNK_MAX,
};

const MAX_CHILDREN: usize = 16;
const MAX_CHUNKS: usize = 16;
/// Target logical chunk size when indexing a backing `ByteBlock`.
/// Zero bytes are copied; 64 KB keeps a 100 MB file at ~1,600 leaf descriptors
/// (~100 KB RAM) with tiny O(log N) lookups and edits.
pub const DEFAULT_INDEX_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    CrLf,
    Cr,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
            Self::Cr => "\r",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::CrLf => "CRLF",
            Self::Cr => "CR",
        }
    }
}

#[derive(Clone, Debug)]
enum Node {
    Leaf(Vec<TextChunk>),
    Internal {
        height: u8,
        children: Vec<Arc<Node>>,
        child_stats: Vec<TextStats>,
    },
}

impl Node {
    fn empty_leaf() -> Self {
        Self::Leaf(Vec::new())
    }

    fn stats(&self) -> TextStats {
        match self {
            Self::Leaf(chunks) => {
                let mut acc = TextStats::ZERO;
                for c in chunks {
                    acc = acc.combine(c.stats());
                }
                acc
            }
            Self::Internal { child_stats, .. } => {
                let mut acc = TextStats::ZERO;
                for s in child_stats {
                    acc = acc.combine(*s);
                }
                acc
            }
        }
    }

    fn height(&self) -> u8 {
        match self {
            Self::Leaf(_) => 0,
            Self::Internal { height, .. } => *height,
        }
    }

    fn make_internal(children: Vec<Arc<Node>>) -> Arc<Self> {
        let height = children.first().map(|c| c.height() + 1).unwrap_or(1);
        let child_stats = children.iter().map(|c| c.stats()).collect();
        Arc::new(Self::Internal {
            height,
            children,
            child_stats,
        })
    }

    fn split_half(&mut self) -> Arc<Self> {
        match self {
            Self::Leaf(chunks) => {
                let mid = chunks.len() / 2;
                let right = chunks.split_off(mid);
                Arc::new(Self::Leaf(right))
            }
            Self::Internal {
                height,
                children,
                child_stats,
            } => {
                let mid = children.len() / 2;
                let right_children = children.split_off(mid);
                let right_stats = child_stats.split_off(mid);
                Arc::new(Self::Internal {
                    height: *height,
                    children: right_children,
                    child_stats: right_stats,
                })
            }
        }
    }

    fn needs_split(&self) -> bool {
        match self {
            Self::Leaf(chunks) => chunks.len() > MAX_CHUNKS,
            Self::Internal { children, .. } => children.len() > MAX_CHILDREN,
        }
    }
}

/// Optional tail metadata when a multi-hundred-MB or multi-GB file is opened
/// lazily so line 1 renders in < 1 ms while background scanning indexes the rest.
#[derive(Clone, Debug)]
struct LazyTail {
    block: ByteBlock,
    indexed_end: usize,
    total_len: usize,
}

/// Balanced Piece-Tree Rope backed by immutable `ByteBlock`s (zero-copy mmap or
/// owned buffers) with O(log N) byte, UTF-16, and line-break indexing.
///
/// Cloning `TextEngine` is O(1) via `Arc` structural sharing.
#[derive(Clone, Debug)]
pub struct TextEngine {
    root: Arc<Node>,
    stats: TextStats,
    lazy_tail: Option<LazyTail>,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEngine {
    #[inline]
    pub fn new() -> Self {
        Self {
            root: Arc::new(Node::empty_leaf()),
            stats: TextStats::ZERO,
            lazy_tail: None,
        }
    }

    pub fn from_text(text: &str) -> Self {
        if text.is_empty() {
            return Self::new();
        }
        if text.len() <= INLINE_CHUNK_MAX {
            let chunk = TextChunk::from_inline(text.to_owned());
            let stats = chunk.stats();
            return Self {
                root: Arc::new(Node::Leaf(vec![chunk])),
                stats,
                lazy_tail: None,
            };
        }
        Self::from_bytes(text.as_bytes().to_vec())
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        if bytes.is_empty() {
            return Self::new();
        }
        let block = ByteBlock::from_bytes(bytes);
        Self::from_block_indexed(block, DEFAULT_INDEX_CHUNK_BYTES)
    }

    pub fn from_store(store: Arc<dyn ByteStore>) -> Self {
        let len = store.as_bytes().len();
        if len == 0 {
            return Self::new();
        }
        let block = ByteBlock::from_store(store);
        Self::from_block_indexed(block, DEFAULT_INDEX_CHUNK_BYTES)
    }

    /// Indexes `[0..initial_bytes]` immediately and defers the remainder so
    /// multi-gigabyte files appear on screen in under a millisecond.
    pub fn from_store_lazy(store: Arc<dyn ByteStore>, initial_bytes: usize) -> Self {
        let total = store.as_bytes().len();
        if total == 0 {
            return Self::new();
        }
        let block = ByteBlock::from_store(store);
        if total <= initial_bytes {
            return Self::from_block_indexed(block, DEFAULT_INDEX_CHUNK_BYTES);
        }
        let prefix_end = snap_chunk_boundary(block.as_bytes(), initial_bytes).max(
            snap_boundary_backward(block.as_bytes(), initial_bytes.min(total)),
        );
        let chunks = build_chunks_for_range(&block, 0, prefix_end, DEFAULT_INDEX_CHUNK_BYTES);
        let (root, stats) = build_tree_from_chunks(chunks);
        Self {
            root,
            stats,
            lazy_tail: Some(LazyTail {
                block,
                indexed_end: prefix_end,
                total_len: total,
            }),
        }
    }

    /// Prepares the next chunk batch for a background indexer without locking `self`.
    pub fn lazy_tail_cursor(&self) -> Option<(ByteBlock, usize, usize)> {
        self.lazy_tail
            .as_ref()
            .map(|t| (t.block.clone(), t.indexed_end, t.total_len))
    }

    /// Scans a slice of a backing block outside any lock, returning ready `TextChunk`s.
    pub fn index_block_slice(
        block: &ByteBlock,
        start: usize,
        end: usize,
    ) -> (Vec<TextChunk>, usize) {
        let total = block.len();
        let clamped_end = if end >= total {
            total
        } else {
            snap_chunk_boundary(block.as_bytes(), end)
        };
        let chunks = build_chunks_for_range(block, start, clamped_end, DEFAULT_INDEX_CHUNK_BYTES);
        (chunks, clamped_end)
    }

    /// Appends a pre-indexed tail batch produced by `index_block_slice`.
    /// Returns `true` if the batch matched the current lazy cursor and was merged.
    pub fn attach_indexed_tail(&mut self, chunks: Vec<TextChunk>, new_end: usize) -> bool {
        let Some(tail) = &mut self.lazy_tail else {
            return false;
        };
        if new_end <= tail.indexed_end || new_end > tail.total_len {
            return false;
        }
        let block_total = tail.total_len;
        tail.indexed_end = new_end;
        let done = new_end >= block_total;
        if done {
            self.lazy_tail = None;
        }
        if !chunks.is_empty() {
            let (extra_root, extra_stats) = build_tree_from_chunks(chunks);
            if self.stats.bytes == 0 {
                self.root = extra_root;
                self.stats = extra_stats;
            } else {
                self.root = concat_nodes(self.root.clone(), extra_root);
                self.stats = self.stats.combine(extra_stats);
            }
        }
        true
    }

    /// Synchronously finishes indexing any remaining lazy tail (e.g., before save/full search).
    pub fn finish_indexing(&mut self) {
        while let Some((block, start, total)) = self.lazy_tail_cursor() {
            let end = (start + 8 * 1024 * 1024).min(total);
            let (chunks, new_end) = Self::index_block_slice(&block, start, end);
            if !self.attach_indexed_tail(chunks, new_end) {
                break;
            }
        }
    }

    fn from_block_indexed(block: ByteBlock, chunk_bytes: usize) -> Self {
        let len = block.len();
        let chunks = build_chunks_for_range(&block, 0, len, chunk_bytes);
        let (root, stats) = build_tree_from_chunks(chunks);
        Self {
            root,
            stats,
            lazy_tail: None,
        }
    }

    #[inline]
    pub fn is_fully_indexed(&self) -> bool {
        self.lazy_tail.is_none()
    }

    /// Bytes indexed so far in the tree.
    #[inline]
    pub fn len_bytes(&self) -> usize {
        self.stats.bytes
    }

    /// Total bytes including any unindexed lazy tail.
    #[inline]
    pub fn total_bytes_including_tail(&self) -> usize {
        match &self.lazy_tail {
            Some(t) => self.stats.bytes + (t.total_len - t.indexed_end),
            None => self.stats.bytes,
        }
    }

    #[inline]
    pub fn len_utf16(&self) -> usize {
        self.stats.utf16
    }

    #[inline]
    pub fn line_count(&self) -> usize {
        self.stats.line_breaks + 1
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.stats.bytes == 0 && self.lazy_tail.is_none()
    }

    #[inline]
    pub fn stats(&self) -> TextStats {
        self.stats
    }

    /// Snaps a byte offset to a valid UTF-8 boundary within the indexed text.
    pub fn snap_byte(&self, byte_pos: usize) -> usize {
        let pos = byte_pos.min(self.stats.bytes);
        if pos == 0 || pos == self.stats.bytes {
            return pos;
        }
        let mut found = pos;
        self.visit_chunk_at_byte(pos, |chunk, chunk_start| {
            let local = snap_boundary_backward(chunk.as_bytes(), pos - chunk_start);
            found = chunk_start + local;
        });
        found
    }

    /// Inserts `text` at `byte_pos` (automatically snapped to a UTF-8 boundary).
    /// Returns the actual snapped insertion byte position.
    pub fn insert(&mut self, byte_pos: usize, text: &str) -> usize {
        let pos = self.snap_byte(byte_pos);
        if text.is_empty() {
            return pos;
        }
        let mut to_insert = if text.len() <= INLINE_CHUNK_MAX {
            vec![TextChunk::from_inline(text.to_owned())]
        } else {
            let block = ByteBlock::from_bytes(text.as_bytes().to_vec());
            build_chunks_for_range(&block, 0, block.len(), DEFAULT_INDEX_CHUNK_BYTES)
        };

        if self.stats.bytes == 0 {
            let (root, stats) = build_tree_from_chunks(to_insert);
            self.root = root;
            self.stats = stats;
            return 0;
        }

        // Fast-path: single small text insertion can coalesce in place inside an
        // unshared inline chunk with zero B-tree splits or allocations.
        if to_insert.len() == 1 {
            if let Some(root_mut) = Arc::get_mut(&mut self.root) {
                if insert_inline_fast(root_mut, pos, text) {
                    self.stats = self.root.stats();
                    return pos;
                }
            }
        }

        let (left, right) = split_root(&self.root, pos);
        let (mid, _) = build_tree_from_chunks(std::mem::take(&mut to_insert));
        let merged = concat_nodes(concat_nodes(left, mid), right);
        self.stats = merged.stats();
        self.root = merged;
        pos
    }

    /// Deletes bytes in `[start..end)` (snapped to UTF-8 boundaries).
    /// Returns `(snapped_start, snapped_end)`.
    pub fn delete_range(&mut self, start: usize, end: usize) -> (usize, usize) {
        let s = self.snap_byte(start.min(end));
        let e = self.snap_byte(start.max(end));
        if s == e {
            return (s, e);
        }
        if s == 0 && e == self.stats.bytes {
            self.root = Arc::new(Node::empty_leaf());
            self.stats = TextStats::ZERO;
            return (s, e);
        }
        let (left, rest) = split_root(&self.root, s);
        let (_, right) = split_root(&rest, e - s);
        let merged = concat_nodes(left, right);
        self.stats = merged.stats();
        self.root = merged;
        (s, e)
    }

    /// Deletes `[start..end)` and returns the removed text.
    pub fn delete(&mut self, start: usize, end: usize) -> String {
        let s = self.snap_byte(start.min(end));
        let e = self.snap_byte(start.max(end));
        if s == e {
            return String::new();
        }
        let removed = self.slice_to_string(s, e);
        self.delete_range(s, e);
        removed
    }

    /// Replaces `[start..end)` with `text`, returning the byte offset immediately
    /// after the inserted text.
    pub fn replace(&mut self, start: usize, end: usize, text: &str) -> usize {
        let (s, _) = self.delete_range(start, end);
        let inserted = self.insert(s, text);
        inserted + text.len()
    }

    /// Copies bytes `[start..end)` into a `Vec<u8>`.
    pub fn slice_bytes(&self, start: usize, end: usize) -> Vec<u8> {
        let s = start.min(end).min(self.stats.bytes);
        let e = start.max(end).min(self.stats.bytes);
        if s == e {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(e - s);
        collect_bytes(&self.root, 0, s, e, &mut out);
        out
    }

    /// Copies `[start..end)` into a UTF-8 `String` (invalid bytes, if any, become U+FFFD).
    pub fn slice_to_string(&self, start: usize, end: usize) -> String {
        let bytes = self.slice_bytes(start, end);
        match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
        }
    }

    pub fn to_string_full(&self) -> String {
        self.slice_to_string(0, self.stats.bytes)
    }

    /// Returns the starting byte offset of `line` (0-based) in O(log N) time.
    pub fn line_start_byte(&self, line: usize) -> usize {
        if line == 0 {
            return 0;
        }
        if line >= self.line_count() {
            return self.stats.bytes;
        }
        let mut offset = 0usize;
        let mut breaks_before = 0usize;
        let mut prev_ended_cr = false;
        let mut node = self.root.as_ref();

        loop {
            match node {
                Node::Leaf(chunks) => {
                    for chunk in chunks {
                        let st = chunk.stats();
                        let combined_breaks =
                            st.line_breaks - usize::from(prev_ended_cr && st.starts_with_lf);
                        if breaks_before + combined_breaks >= line {
                            let bytes = chunk.as_bytes();
                            let skip_lf = usize::from(prev_ended_cr && st.starts_with_lf);
                            let need = line - breaks_before;
                            if let Some(rel) = byte_after_nth_line_break(&bytes[skip_lf..], need) {
                                return offset + skip_lf + rel;
                            }
                            return offset + st.bytes;
                        }
                        breaks_before += combined_breaks;
                        offset += st.bytes;
                        prev_ended_cr = st.ends_with_cr;
                    }
                    return self.stats.bytes;
                }
                Node::Internal {
                    children,
                    child_stats,
                    ..
                } => {
                    let mut descended = false;
                    for (child, st) in children.iter().zip(child_stats.iter()) {
                        let combined_breaks =
                            st.line_breaks - usize::from(prev_ended_cr && st.starts_with_lf);
                        if breaks_before + combined_breaks >= line {
                            node = child.as_ref();
                            descended = true;
                            break;
                        }
                        breaks_before += combined_breaks;
                        offset += st.bytes;
                        prev_ended_cr = st.ends_with_cr;
                    }
                    if !descended {
                        return self.stats.bytes;
                    }
                }
            }
        }
    }

    /// Returns the ending byte offset of `line` (0-based).
    /// When `include_eol` is false, stops before `\r\n`, `\n`, or `\r`.
    pub fn line_end_byte(&self, line: usize, include_eol: bool) -> usize {
        if line + 1 >= self.line_count() {
            return self.stats.bytes;
        }
        let next_start = self.line_start_byte(line + 1);
        if include_eol {
            return next_start;
        }
        let mut end = next_start;
        if end > 0 && self.byte_at(end - 1) == Some(b'\n') {
            end -= 1;
        }
        if end > 0 && self.byte_at(end - 1) == Some(b'\r') {
            end -= 1;
        }
        end
    }

    /// Returns the text of `line` (0-based) without trailing line break.
    pub fn line_text(&self, line: usize) -> String {
        let s = self.line_start_byte(line);
        let e = self.line_end_byte(line, false);
        self.slice_to_string(s, e)
    }

    /// Returns at most `max_bytes` (snapped to a UTF-8 boundary) of `line`, plus
    /// a flag indicating whether the line was truncated for safe rendering.
    pub fn line_text_bounded(&self, line: usize, max_bytes: usize) -> (String, bool) {
        let s = self.line_start_byte(line);
        let e = self.line_end_byte(line, false);
        if e - s <= max_bytes {
            return (self.slice_to_string(s, e), false);
        }
        let bytes = self.slice_bytes(s, s + max_bytes);
        let cut = snap_boundary_backward(&bytes, bytes.len());
        let text = match String::from_utf8(bytes[..cut].to_vec()) {
            Ok(v) => v,
            Err(err) => String::from_utf8_lossy(err.as_bytes()).into_owned(),
        };
        (text, true)
    }

    /// Returns `(line_index_0based, byte_offset_from_line_start)` in O(log N) time.
    pub fn byte_to_line_col(&self, byte_pos: usize) -> (usize, usize) {
        let pos = self.snap_byte(byte_pos);
        if pos == 0 {
            return (0, 0);
        }
        let prefix = self.stats_before_byte(pos);
        let mut line = prefix.line_breaks;
        // If `pos` sits strictly between `\r` and `\n`, it's still on the line before that break.
        if prefix.ends_with_cr && self.byte_at(pos) == Some(b'\n') {
            line = line.saturating_sub(1);
        }
        let line_start = self.line_start_byte(line);
        (line, pos.saturating_sub(line_start))
    }

    /// Converts `(line, utf16_col)` to a snapped byte position in O(log N).
    pub fn line_utf16_to_byte(&self, line: usize, utf16_col: usize) -> usize {
        let line = line.min(self.line_count().saturating_sub(1));
        let start = self.line_start_byte(line);
        let end = self.line_end_byte(line, false);
        if utf16_col == 0 || start == end {
            return start;
        }
        // Fast path for normal lines (< 1 MB): slice the line directly.
        if end - start <= 1024 * 1024 {
            let bytes = self.slice_bytes(start, end);
            return start + utf16_to_byte_offset(&bytes, utf16_col);
        }
        // Huge single line: use global UTF-16 offset lookup in O(log N).
        let base_u16 = self.byte_to_utf16(start);
        let target_u16 = (base_u16 + utf16_col).min(self.stats.utf16);
        self.utf16_to_byte(target_u16).min(end)
    }

    /// Converts a byte position to a UTF-16 code unit offset in O(log N).
    pub fn byte_to_utf16(&self, byte_pos: usize) -> usize {
        self.stats_before_byte(byte_pos.min(self.stats.bytes)).utf16
    }

    /// Converts a UTF-16 code unit offset to a valid UTF-8 byte offset in O(log N).
    pub fn utf16_to_byte(&self, utf16_pos: usize) -> usize {
        let target = utf16_pos.min(self.stats.utf16);
        if target == 0 {
            return 0;
        }
        if target == self.stats.utf16 {
            return self.stats.bytes;
        }
        let mut cur_u16 = 0usize;
        let mut cur_byte = 0usize;
        let mut node = self.root.as_ref();
        loop {
            match node {
                Node::Leaf(chunks) => {
                    for chunk in chunks {
                        let st = chunk.stats();
                        if cur_u16 + st.utf16 >= target {
                            let rel = utf16_to_byte_offset(chunk.as_bytes(), target - cur_u16);
                            return cur_byte + rel;
                        }
                        cur_u16 += st.utf16;
                        cur_byte += st.bytes;
                    }
                    return self.stats.bytes;
                }
                Node::Internal {
                    children,
                    child_stats,
                    ..
                } => {
                    let mut descended = false;
                    for (child, st) in children.iter().zip(child_stats.iter()) {
                        if cur_u16 + st.utf16 >= target {
                            node = child.as_ref();
                            descended = true;
                            break;
                        }
                        cur_u16 += st.utf16;
                        cur_byte += st.bytes;
                    }
                    if !descended {
                        return self.stats.bytes;
                    }
                }
            }
        }
    }

    /// Returns a single byte at `pos` in O(log N).
    pub fn byte_at(&self, pos: usize) -> Option<u8> {
        if pos >= self.stats.bytes {
            return None;
        }
        let mut out = None;
        self.visit_chunk_at_byte(pos, |chunk, start| {
            out = Some(chunk.as_bytes()[pos - start]);
        });
        out
    }

    fn stats_before_byte(&self, byte_pos: usize) -> TextStats {
        if byte_pos == 0 {
            return TextStats::ZERO;
        }
        if byte_pos >= self.stats.bytes {
            return self.stats;
        }
        let mut acc = TextStats::ZERO;
        let mut cur = 0usize;
        let mut node = self.root.as_ref();
        loop {
            match node {
                Node::Leaf(chunks) => {
                    for chunk in chunks {
                        let len = chunk.len();
                        if cur + len >= byte_pos {
                            let rel = byte_pos - cur;
                            if rel == len {
                                acc = acc.combine(chunk.stats());
                            } else {
                                acc = acc.combine(compute_stats(&chunk.as_bytes()[..rel]));
                            }
                            return acc;
                        }
                        acc = acc.combine(chunk.stats());
                        cur += len;
                    }
                    return acc;
                }
                Node::Internal {
                    children,
                    child_stats,
                    ..
                } => {
                    let mut descended = false;
                    for (child, st) in children.iter().zip(child_stats.iter()) {
                        if cur + st.bytes >= byte_pos {
                            node = child.as_ref();
                            descended = true;
                            break;
                        }
                        acc = acc.combine(*st);
                        cur += st.bytes;
                    }
                    if !descended {
                        return acc;
                    }
                }
            }
        }
    }

    fn visit_chunk_at_byte(&self, byte_pos: usize, mut f: impl FnMut(&TextChunk, usize)) {
        let mut cur = 0usize;
        let mut node = self.root.as_ref();
        loop {
            match node {
                Node::Leaf(chunks) => {
                    for chunk in chunks {
                        let len = chunk.len();
                        if byte_pos < cur + len {
                            f(chunk, cur);
                            return;
                        }
                        cur += len;
                    }
                    return;
                }
                Node::Internal {
                    children,
                    child_stats,
                    ..
                } => {
                    let mut descended = false;
                    for (child, st) in children.iter().zip(child_stats.iter()) {
                        if byte_pos < cur + st.bytes {
                            node = child.as_ref();
                            descended = true;
                            break;
                        }
                        cur += st.bytes;
                    }
                    if !descended {
                        return;
                    }
                }
            }
        }
    }

    /// Streams raw bytes from every chunk without allocating an intermediate copy.
    pub fn for_each_chunk(&self, mut f: impl FnMut(&[u8]) -> bool) {
        let _ = walk_chunks(&self.root, &mut f);
    }

    /// Streams raw bytes starting from `byte_pos`, calling `f(chunk_start, slice)`.
    /// Stops early if `f` returns `false`.
    pub fn for_each_chunk_from(&self, byte_pos: usize, mut f: impl FnMut(usize, &[u8]) -> bool) {
        let mut cur = 0usize;
        let _ = walk_chunks_from(&self.root, &mut cur, byte_pos, &mut f);
    }

    /// Writes the full document (including any unindexed tail) directly to `writer`.
    pub fn write_to(&self, writer: &mut impl Write) -> io::Result<()> {
        let mut err: Option<io::Error> = None;
        self.for_each_chunk(|bytes| match writer.write_all(bytes) {
            Ok(()) => true,
            Err(e) => {
                err = Some(e);
                false
            }
        });
        if let Some(e) = err {
            return Err(e);
        }
        if let Some(tail) = &self.lazy_tail {
            writer.write_all(&tail.block.as_bytes()[tail.indexed_end..tail.total_len])?;
        }
        Ok(())
    }

    /// Computes streaming CRC32C over the indexed document bytes.
    pub fn crc32c(&self) -> u32 {
        let mut crc = !0u32;
        self.for_each_chunk(|bytes| {
            crc = crc32c_update(crc, bytes);
            true
        });
        !crc
    }

    /// Samples up to the first 64 KB to detect the dominant line ending.
    pub fn detect_line_ending(&self) -> LineEnding {
        let sample_len = self.stats.bytes.min(64 * 1024);
        let sample = self.slice_bytes(0, sample_len);
        let mut crlf = 0usize;
        let mut lf = 0usize;
        let mut cr = 0usize;
        let mut i = 0;
        while i < sample.len() {
            if sample[i] == b'\r' {
                if i + 1 < sample.len() && sample[i + 1] == b'\n' {
                    crlf += 1;
                    i += 2;
                } else {
                    cr += 1;
                    i += 1;
                }
            } else if sample[i] == b'\n' {
                lf += 1;
                i += 1;
            } else {
                i += 1;
            }
        }
        if crlf > lf && crlf >= cr {
            LineEnding::CrLf
        } else if cr > lf && cr > crlf {
            LineEnding::Cr
        } else {
            LineEnding::Lf
        }
    }

    /// Returns `(words, chars)` for documents up to `max_scan_bytes`.
    pub fn word_count_bounded(&self, max_scan_bytes: usize) -> Option<(usize, usize)> {
        if self.stats.bytes > max_scan_bytes {
            return None;
        }
        let mut words = 0usize;
        let mut chars = 0usize;
        let mut in_word = false;
        self.for_each_chunk(|bytes| {
            let s = String::from_utf8_lossy(bytes);
            for ch in s.chars() {
                chars += 1;
                if ch.is_whitespace() {
                    in_word = false;
                } else if !in_word {
                    in_word = true;
                    words += 1;
                }
            }
            true
        });
        Some((words, chars))
    }

    /// Checks structural equality between two snapshots in O(1) if sharing the same root.
    #[inline]
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.root, &other.root)
            && self.lazy_tail.is_none()
            && other.lazy_tail.is_none()
    }

    /// Ensures the tree remains balanced (exposed mainly for tests/invariants).
    #[cfg(test)]
    pub fn debug_depth(&self) -> u8 {
        self.root.height()
    }
}

fn build_chunks_for_range(
    block: &ByteBlock,
    start: usize,
    end: usize,
    chunk_bytes: usize,
) -> Vec<TextChunk> {
    let bytes = block.as_bytes();
    let mut chunks = Vec::new();
    let mut cur = start;
    while cur < end {
        let raw_next = (cur + chunk_bytes).min(end);
        let next = if raw_next >= end {
            end
        } else {
            let snapped = snap_chunk_boundary(bytes, raw_next);
            if snapped <= cur {
                // Guarantee forward progress even on pathological input.
                let mut f = (raw_next).min(end);
                while f < end && is_cont(bytes[f]) {
                    f += 1;
                }
                f.max(cur + 1).min(end)
            } else {
                snapped.min(end)
            }
        };
        chunks.push(TextChunk::from_shared(block.clone(), cur, next));
        cur = next;
    }
    chunks
}

fn build_tree_from_chunks(chunks: Vec<TextChunk>) -> (Arc<Node>, TextStats) {
    if chunks.is_empty() {
        return (Arc::new(Node::empty_leaf()), TextStats::ZERO);
    }
    let mut level: Vec<Arc<Node>> = Vec::with_capacity((chunks.len() + MAX_CHUNKS - 1) / MAX_CHUNKS);
    let mut iter = chunks.into_iter();
    loop {
        let mut batch = Vec::with_capacity(MAX_CHUNKS);
        for _ in 0..MAX_CHUNKS {
            match iter.next() {
                Some(c) => {
                    if !c.is_empty() {
                        batch.push(c);
                    }
                }
                None => break,
            }
        }
        if batch.is_empty() {
            break;
        }
        level.push(Arc::new(Node::Leaf(batch)));
    }
    if level.is_empty() {
        return (Arc::new(Node::empty_leaf()), TextStats::ZERO);
    }

    while level.len() > 1 {
        let mut next_level = Vec::with_capacity((level.len() + MAX_CHILDREN - 1) / MAX_CHILDREN);
        let mut iter = level.into_iter();
        loop {
            let mut batch = Vec::with_capacity(MAX_CHILDREN);
            for _ in 0..MAX_CHILDREN {
                match iter.next() {
                    Some(n) => batch.push(n),
                    None => break,
                }
            }
            if batch.is_empty() {
                break;
            }
            if batch.len() == 1 && !next_level.is_empty() {
                // Rebalance single leftover child into previous internal node if possible.
                if let Some(prev) = next_level.last_mut() {
                    let prev_mut = Arc::make_mut(prev);
                    if let Node::Internal {
                        children,
                        child_stats,
                        ..
                    } = prev_mut
                    {
                        if children.len() < MAX_CHILDREN {
                            let child = batch.pop().unwrap();
                            child_stats.push(child.stats());
                            children.push(child);
                            continue;
                        }
                    }
                }
            }
            next_level.push(Node::make_internal(batch));
        }
        level = next_level;
    }

    let root = level.pop().unwrap();
    let stats = root.stats();
    (root, stats)
}

/// Attempts an in-place insert inside an inline leaf chunk (coalescing typing
/// with zero B-tree splits or allocations).
fn insert_inline_fast(node: &mut Node, pos: usize, text: &str) -> bool {
    match node {
        Node::Leaf(chunks) => {
            let mut cur = 0usize;
            let len = chunks.len();
            for (idx, chunk) in chunks.iter_mut().enumerate() {
                let clen = chunk.len();
                let is_last = idx + 1 == len;
                if pos > cur && (pos < cur + clen || (is_last && pos == cur + clen)) {
                    if chunk.try_insert_inline(pos - cur, text) {
                        return true;
                    }
                    return false;
                }
                if pos == cur && idx == 0 && chunk.try_insert_inline(0, text) {
                    return true;
                }
                cur += clen;
            }
            // Insert at the exact end of the preceding chunk if inline.
            cur = 0;
            for chunk in chunks.iter_mut() {
                let clen = chunk.len();
                if pos == cur + clen && chunk.try_append_inline(text) {
                    return true;
                }
                cur += clen;
            }
            false
        }
        Node::Internal {
            children,
            child_stats,
            ..
        } => {
            let mut cur = 0usize;
            let len = children.len();
            for idx in 0..len {
                let st_bytes = child_stats[idx].bytes;
                let is_last = idx + 1 == len;
                if pos < cur + st_bytes || pos == cur + st_bytes {
                    let ok = if let Some(child_mut) = Arc::get_mut(&mut children[idx]) {
                        insert_inline_fast(child_mut, pos - cur, text)
                    } else {
                        false
                    };
                    if ok {
                        child_stats[idx] = children[idx].stats();
                        return true;
                    }
                    // If `pos` sits on the seam between child idx and idx+1, try idx+1 next.
                    if pos == cur + st_bytes && !is_last {
                        cur += st_bytes;
                        continue;
                    }
                    return false;
                }
                cur += st_bytes;
            }
            false
        }
    }
}

/// Splits a tree cleanly at `byte_pos` into `(left, right)` with O(log N) cloning.
fn split_root(node: &Arc<Node>, byte_pos: usize) -> (Arc<Node>, Arc<Node>) {
    let total = node.stats().bytes;
    if byte_pos == 0 {
        return (Arc::new(Node::empty_leaf()), node.clone());
    }
    if byte_pos >= total {
        return (node.clone(), Arc::new(Node::empty_leaf()));
    }

    match node.as_ref() {
        Node::Leaf(chunks) => {
            let mut left = Vec::new();
            let mut right = Vec::new();
            let mut cur = 0usize;
            for chunk in chunks {
                let clen = chunk.len();
                if cur + clen <= byte_pos {
                    left.push(chunk.clone());
                } else if cur >= byte_pos {
                    right.push(chunk.clone());
                } else {
                    let local = snap_boundary_backward(chunk.as_bytes(), byte_pos - cur);
                    if local > 0 {
                        left.push(chunk.slice(0, local));
                    }
                    if local < clen {
                        right.push(chunk.slice(local, clen));
                    }
                }
                cur += clen;
            }
            (Arc::new(Node::Leaf(left)), Arc::new(Node::Leaf(right)))
        }
        Node::Internal {
            children,
            child_stats,
            ..
        } => {
            let mut cur = 0usize;
            let mut split_idx = children.len();
            for (i, st) in child_stats.iter().enumerate() {
                if byte_pos < cur + st.bytes {
                    split_idx = i;
                    break;
                }
                cur += st.bytes;
                if byte_pos == cur {
                    let l = make_node_from_slice(&children[..=i]);
                    let r = make_node_from_slice(&children[i + 1..]);
                    return (l, r);
                }
            }
            let (mid_l, mid_r) = split_root(&children[split_idx], byte_pos - cur);
            let mut l_children = children[..split_idx].to_vec();
            if mid_l.stats().bytes > 0 {
                l_children.push(mid_l);
            }
            let mut r_children = Vec::with_capacity(children.len() - split_idx);
            if mid_r.stats().bytes > 0 {
                r_children.push(mid_r);
            }
            r_children.extend_from_slice(&children[split_idx + 1..]);
            (concat_forest(l_children), concat_forest(r_children))
        }
    }
}

fn make_node_from_slice(slice: &[Arc<Node>]) -> Arc<Node> {
    if slice.is_empty() {
        return Arc::new(Node::empty_leaf());
    }
    if slice.len() == 1 {
        return slice[0].clone();
    }
    Node::make_internal(slice.to_vec())
}

fn concat_forest(mut nodes: Vec<Arc<Node>>) -> Arc<Node> {
    nodes.retain(|n| n.stats().bytes > 0);
    if nodes.is_empty() {
        return Arc::new(Node::empty_leaf());
    }
    let mut acc = nodes.remove(0);
    for n in nodes {
        acc = concat_nodes(acc, n);
    }
    acc
}

/// Concatenates two B-trees of arbitrary heights, keeping height balanced.
fn concat_nodes(left: Arc<Node>, right: Arc<Node>) -> Arc<Node> {
    if left.stats().bytes == 0 {
        return right;
    }
    if right.stats().bytes == 0 {
        return left;
    }
    match concat_inner(left, right) {
        (node, None) => node,
        (a, Some(b)) => Node::make_internal(vec![a, b]),
    }
}

fn concat_inner(mut left: Arc<Node>, mut right: Arc<Node>) -> (Arc<Node>, Option<Arc<Node>>) {
    let lh = left.height();
    let rh = right.height();

    if lh == rh {
        if lh == 0 {
            let l_mut = Arc::make_mut(&mut left);
            let need_split = {
                let (Node::Leaf(l_chunks), Node::Leaf(r_chunks)) = (&mut *l_mut, right.as_ref()) else {
                    unreachable!()
                };
                // Coalesce touching chunks if possible (adjacent mmap slice or tiny inline chunks).
                let mut merged_first = false;
                if let (Some(last), Some(first)) = (l_chunks.last_mut(), r_chunks.first()) {
                    if last.try_merge(first) {
                        merged_first = true;
                    }
                }
                let start = usize::from(merged_first);
                l_chunks.extend_from_slice(&r_chunks[start..]);
                l_chunks.len() > MAX_CHUNKS
            };
            if need_split {
                let extra = l_mut.split_half();
                return (left, Some(extra));
            }
            return (left, None);
        } else {
            let l_len = match left.as_ref() {
                Node::Internal { children, .. } => children.len(),
                _ => unreachable!(),
            };
            let r_len = match right.as_ref() {
                Node::Internal { children, .. } => children.len(),
                _ => unreachable!(),
            };
            if l_len + r_len <= MAX_CHILDREN {
                let l_mut = Arc::make_mut(&mut left);
                let (
                    Node::Internal {
                        children: lc,
                        child_stats: ls,
                        ..
                    },
                    Node::Internal {
                        children: rc,
                        child_stats: rs,
                        ..
                    },
                ) = (l_mut, right.as_ref())
                else {
                    unreachable!()
                };
                lc.extend_from_slice(rc);
                ls.extend_from_slice(rs);
                return (left, None);
            }
            return (left, Some(right));
        }
    }

    if lh > rh {
        let l_mut = Arc::make_mut(&mut left);
        if let Node::Internal {
            children,
            child_stats,
            ..
        } = l_mut
        {
            let last = children.pop().unwrap();
            child_stats.pop();
            let (a, b_opt) = concat_inner(last, right);
            child_stats.push(a.stats());
            children.push(a);
            if let Some(b) = b_opt {
                child_stats.push(b.stats());
                children.push(b);
            }
        }
        if l_mut.needs_split() {
            let extra = l_mut.split_half();
            return (left, Some(extra));
        }
        (left, None)
    } else {
        let r_mut = Arc::make_mut(&mut right);
        if let Node::Internal {
            children,
            child_stats,
            ..
        } = r_mut
        {
            let first = children.remove(0);
            child_stats.remove(0);
            let (a, b_opt) = concat_inner(left, first);
            if let Some(b) = b_opt {
                child_stats.insert(0, b.stats());
                children.insert(0, b);
            }
            child_stats.insert(0, a.stats());
            children.insert(0, a);
        }
        if r_mut.needs_split() {
            let extra = r_mut.split_half();
            return (right, Some(extra));
        }
        (right, None)
    }
}

fn collect_bytes(node: &Node, base: usize, start: usize, end: usize, out: &mut Vec<u8>) {
    match node {
        Node::Leaf(chunks) => {
            let mut cur = base;
            for chunk in chunks {
                let len = chunk.len();
                let c_end = cur + len;
                if c_end > start && cur < end {
                    let s = start.saturating_sub(cur);
                    let e = (end - cur).min(len);
                    out.extend_from_slice(&chunk.as_bytes()[s..e]);
                }
                cur = c_end;
                if cur >= end {
                    return;
                }
            }
        }
        Node::Internal {
            children,
            child_stats,
            ..
        } => {
            let mut cur = base;
            for (child, st) in children.iter().zip(child_stats.iter()) {
                let c_end = cur + st.bytes;
                if c_end > start && cur < end {
                    collect_bytes(child, cur, start, end, out);
                }
                cur = c_end;
                if cur >= end {
                    return;
                }
            }
        }
    }
}

fn walk_chunks(node: &Node, f: &mut impl FnMut(&[u8]) -> bool) -> bool {
    match node {
        Node::Leaf(chunks) => {
            for chunk in chunks {
                if !chunk.is_empty() && !f(chunk.as_bytes()) {
                    return false;
                }
            }
            true
        }
        Node::Internal { children, .. } => {
            for child in children {
                if !walk_chunks(child, f) {
                    return false;
                }
            }
            true
        }
    }
}

fn walk_chunks_from(
    node: &Node,
    cur: &mut usize,
    start: usize,
    f: &mut impl FnMut(usize, &[u8]) -> bool,
) -> bool {
    match node {
        Node::Leaf(chunks) => {
            for chunk in chunks {
                let len = chunk.len();
                let c_end = *cur + len;
                if c_end > start {
                    let rel = start.saturating_sub(*cur);
                    if !f(*cur + rel, &chunk.as_bytes()[rel..]) {
                        return false;
                    }
                }
                *cur = c_end;
            }
            true
        }
        Node::Internal {
            children,
            child_stats,
            ..
        } => {
            for (child, st) in children.iter().zip(child_stats.iter()) {
                if *cur + st.bytes <= start {
                    *cur += st.bytes;
                    continue;
                }
                if !walk_chunks_from(child, cur, start, f) {
                    return false;
                }
            }
            true
        }
    }
}
