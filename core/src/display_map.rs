use std::collections::BTreeSet;

use crate::text_engine::TextEngine;

/// Maximum logical lines for full-document wrap row precomputation;
/// larger multi-MB/GB logs use O(1) virtual row approximation so open stays < 1ms.
pub const MAX_EXACT_WRAP_LINES: usize = 200_000;
const LEAF_LINES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoldKind {
    Heading(u8),
    CodeFence,
    Braces,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoldRegion {
    /// First visible header line (remains visible with a fold chevron).
    pub start_line: usize,
    /// Last hidden line inside the collapsed region (inclusive).
    pub end_line: usize,
    pub kind: FoldKind,
}

/// Manages folded regions, bookmarks, and O(log N) visual wrap row mapping
/// over a `TextEngine` without ever mutating the underlying text buffer.
#[derive(Clone, Debug, Default)]
pub struct DisplayMap {
    /// Sorted, non-overlapping collapsed ranges (`start_line < end_line`).
    folds: Vec<FoldRegion>,
    bookmarks: BTreeSet<usize>,
    /// Visual row count for each logical line when `wrap_cols` is active (and line_count <= MAX_EXACT_WRAP_LINES).
    block_sums: Vec<(usize, usize)>, // (visible_logical_lines, visual_rows) per LEAF_LINES block
    line_rows: Vec<u32>,             // 0 = hidden inside a fold, >= 1 = visual rows on screen
    wrap_cols: Option<usize>,
    tab_size: usize,
    cached_revision: u64,
    cached_line_count: usize,
    exact_mode: bool,
}

impl DisplayMap {
    pub fn new() -> Self {
        Self {
            tab_size: 4,
            ..Default::default()
        }
    }

    pub fn folds(&self) -> &[FoldRegion] {
        &self.folds
    }

    pub fn bookmarks(&self) -> &BTreeSet<usize> {
        &self.bookmarks
    }

    pub fn is_bookmarked(&self, line: usize) -> bool {
        self.bookmarks.contains(&line)
    }

    pub fn toggle_bookmark(&mut self, line: usize) -> bool {
        if self.bookmarks.contains(&line) {
            self.bookmarks.remove(&line);
            false
        } else {
            self.bookmarks.insert(line);
            true
        }
    }

    pub fn next_bookmark(&self, after_line: usize) -> Option<usize> {
        self.bookmarks
            .range((after_line + 1)..)
            .next()
            .copied()
            .or_else(|| self.bookmarks.iter().next().copied())
    }

    pub fn prev_bookmark(&self, before_line: usize) -> Option<usize> {
        self.bookmarks
            .range(..before_line)
            .next_back()
            .copied()
            .or_else(|| self.bookmarks.iter().next_back().copied())
    }

    pub fn is_fold_header(&self, line: usize) -> bool {
        self.folds.iter().any(|f| f.start_line == line)
    }

    pub fn is_line_hidden(&self, line: usize) -> bool {
        let idx = self.folds.partition_point(|f| f.start_line < line);
        if idx > 0 {
            let prev = self.folds[idx - 1];
            if line > prev.start_line && line <= prev.end_line {
                return true;
            }
        }
        false
    }

    /// Toggles folding at `line` if `line` is already folded or starts a foldable block.
    pub fn toggle_fold_at(&mut self, engine: &TextEngine, line: usize) -> bool {
        if let Some(pos) = self.folds.iter().position(|f| f.start_line == line) {
            self.folds.remove(pos);
            self.cached_revision = 0;
            return true;
        }
        let Some((end_line, kind)) = detect_fold_region(engine, line) else {
            return false;
        };
        if end_line <= line {
            return false;
        }
        // Drop any inner folds already enclosed by this outer region.
        self.folds
            .retain(|f| f.start_line < line || f.start_line > end_line);
        // Prevent creating an overlapping fold inside an existing collapsed region.
        if self.is_line_hidden(line) {
            return false;
        }
        let insert_at = self.folds.partition_point(|f| f.start_line < line);
        self.folds.insert(
            insert_at,
            FoldRegion {
                start_line: line,
                end_line,
                kind,
            },
        );
        self.cached_revision = 0;
        true
    }

    pub fn unfold_containing(&mut self, line: usize) -> bool {
        let before = self.folds.len();
        self.folds
            .retain(|f| !(line > f.start_line && line <= f.end_line));
        if self.folds.len() != before {
            self.cached_revision = 0;
            true
        } else {
            false
        }
    }

    pub fn unfold_all(&mut self) {
        if !self.folds.is_empty() {
            self.folds.clear();
            self.cached_revision = 0;
        }
    }

    pub fn fold_all_top_level(&mut self, engine: &TextEngine) {
        self.folds.clear();
        let total = engine.line_count().min(MAX_EXACT_WRAP_LINES);
        let mut line = 0usize;
        while line < total {
            if let Some((end_line, kind)) = detect_fold_region(engine, line) {
                if end_line > line {
                    self.folds.push(FoldRegion {
                        start_line: line,
                        end_line,
                        kind,
                    });
                    line = end_line + 1;
                    continue;
                }
            }
            line += 1;
        }
        self.cached_revision = 0;
    }

    /// Shifts fold bounds & bookmarks cleanly when `delta_lines` lines are
    /// inserted (`> 0`) or removed (`< 0`) at `edit_line`.
    pub fn adjust_for_line_delta(&mut self, edit_line: usize, delta_lines: isize) {
        if delta_lines == 0 {
            self.cached_revision = 0;
            return;
        }
        let mut next_marks = BTreeSet::new();
        for &m in &self.bookmarks {
            if m <= edit_line {
                next_marks.insert(m);
            } else {
                let shifted = m as isize + delta_lines;
                if delta_lines > 0 || m > (edit_line as isize - delta_lines) as usize {
                    if shifted >= 0 {
                        next_marks.insert(shifted as usize);
                    }
                }
            }
        }
        self.bookmarks = next_marks;

        let mut updated_folds = Vec::with_capacity(self.folds.len());
        for mut f in self.folds.drain(..) {
            if f.end_line < edit_line {
                updated_folds.push(f);
            } else if f.start_line > edit_line {
                let ns = f.start_line as isize + delta_lines;
                let ne = f.end_line as isize + delta_lines;
                if ns >= 0 && ne > ns {
                    f.start_line = ns as usize;
                    f.end_line = ne as usize;
                    updated_folds.push(f);
                }
            } else if delta_lines > 0 {
                f.end_line += delta_lines as usize;
                updated_folds.push(f);
            }
            // If edit overlapped a collapsed fold's interior with deletions, unfold it safely.
        }
        self.folds = updated_folds;
        self.cached_revision = 0;
    }

    /// Recomputes cached visual row blocks if document revision, wrap width, or
    /// fold state changed. Runs in O(lines) only on ≤ 200k-line documents.
    pub fn sync(
        &mut self,
        engine: &TextEngine,
        revision: u64,
        wrap_cols: Option<usize>,
        tab_size: usize,
    ) {
        let total = engine.line_count();
        let tab_size = tab_size.max(1);
        if self.cached_revision == revision
            && self.cached_line_count == total
            && self.wrap_cols == wrap_cols
            && self.tab_size == tab_size
            && self.cached_revision != 0
        {
            return;
        }
        self.cached_revision = revision.max(1);
        self.cached_line_count = total;
        self.wrap_cols = wrap_cols;
        self.tab_size = tab_size;

        if total > MAX_EXACT_WRAP_LINES {
            self.exact_mode = false;
            self.line_rows.clear();
            self.block_sums.clear();
            return;
        }
        self.exact_mode = true;
        self.line_rows.clear();
        self.line_rows.resize(total, 1);

        // Apply collapsed fold visibility in one linear pass.
        for f in &self.folds {
            let s = (f.start_line + 1).min(total);
            let e = (f.end_line + 1).min(total);
            for row in &mut self.line_rows[s..e] {
                *row = 0;
            }
        }

        if let Some(cols) = wrap_cols {
            let cols = cols.max(8);
            for (line_idx, row_cnt) in self.line_rows.iter_mut().enumerate() {
                if *row_cnt == 0 {
                    continue;
                }
                let s = engine.line_start_byte(line_idx);
                let e = engine.line_end_byte(line_idx, false);
                let bytes_len = e - s;
                // Fast path: short lines fit on 1 visual row without slicing text.
                if bytes_len <= cols / 4 || bytes_len == 0 {
                    *row_cnt = 1;
                } else {
                    let (txt, _) = engine.line_text_bounded(line_idx, 32 * 1024);
                    *row_cnt = count_wrapped_rows(&txt, cols, tab_size);
                }
            }
        }

        let num_blocks = (total + LEAF_LINES - 1) / LEAF_LINES;
        self.block_sums.clear();
        self.block_sums.reserve(num_blocks);
        for chunk in self.line_rows.chunks(LEAF_LINES) {
            let mut vis = 0usize;
            let mut rows = 0usize;
            for &r in chunk {
                if r > 0 {
                    vis += 1;
                    rows += r as usize;
                }
            }
            self.block_sums.push((vis, rows));
        }
    }

    pub fn total_visual_rows(&self, engine: &TextEngine) -> usize {
        if !self.exact_mode {
            return engine.line_count().max(1);
        }
        self.block_sums.iter().map(|b| b.1).sum::<usize>().max(1)
    }

    /// Maps a `0`-based logical line to its starting `0`-based visual row.
    pub fn logical_to_visual_row(&self, logical_line: usize) -> usize {
        if !self.exact_mode {
            return logical_line;
        }
        let target = logical_line.min(self.line_rows.len().saturating_sub(1));
        let block = target / LEAF_LINES;
        let mut row = 0usize;
        for b in &self.block_sums[..block.min(self.block_sums.len())] {
            row += b.1;
        }
        let start = block * LEAF_LINES;
        for &r in &self.line_rows[start..target] {
            row += r as usize;
        }
        row
    }

    /// Maps a `0`-based visual row back to `(logical_line, sub_row_within_line)`.
    pub fn visual_row_to_logical(&self, visual_row: usize) -> (usize, usize) {
        if !self.exact_mode {
            return (visual_row, 0);
        }
        if self.line_rows.is_empty() {
            return (0, 0);
        }
        let mut acc = 0usize;
        let mut block_idx = 0usize;
        for (i, &(_, b_rows)) in self.block_sums.iter().enumerate() {
            if acc + b_rows > visual_row {
                block_idx = i;
                break;
            }
            acc += b_rows;
            block_idx = i;
        }
        let start = block_idx * LEAF_LINES;
        let end = (start + LEAF_LINES).min(self.line_rows.len());
        for line in start..end {
            let r = self.line_rows[line] as usize;
            if r == 0 {
                continue;
            }
            if acc + r > visual_row {
                return (line, visual_row - acc);
            }
            acc += r;
        }
        // Clamp to the last visible line.
        let last_vis = self
            .line_rows
            .iter()
            .rposition(|&r| r > 0)
            .unwrap_or(0);
        (last_vis, 0)
    }

    /// Advances `logical_line` forward or backward skipping any hidden folded lines.
    pub fn step_visible_line(&self, line: usize, delta: isize, total_lines: usize) -> usize {
        if total_lines == 0 {
            return 0;
        }
        let mut cur = line.min(total_lines - 1) as isize;
        let step = if delta >= 0 { 1 } else { -1 };
        let mut rem = delta.unsigned_abs();
        while rem > 0 {
            let next = cur + step;
            if next < 0 || next >= total_lines as isize {
                break;
            }
            cur = next;
            if !self.is_line_hidden(cur as usize) {
                rem -= 1;
            }
        }
        let mut out = cur.clamp(0, total_lines as isize - 1) as usize;
        while out > 0 && self.is_line_hidden(out) {
            out -= 1;
        }
        out
    }

    pub fn visual_rows_for_line(&self, line: usize) -> usize {
        if !self.exact_mode {
            return 1;
        }
        self.line_rows.get(line).copied().unwrap_or(1) as usize
    }
}

fn count_wrapped_rows(line: &str, wrap_cols: usize, tab_size: usize) -> u32 {
    if line.is_empty() {
        return 1;
    }
    let mut rows = 1u32;
    let mut col = 0usize;
    for ch in line.chars() {
        let w = if ch == '\t' {
            tab_size - (col % tab_size)
        } else {
            1
        };
        if col + w > wrap_cols && col > 0 {
            rows += 1;
            col = w;
        } else {
            col += w;
        }
    }
    rows
}

/// Detects whether `line_idx` starts a foldable Markdown heading, fenced code
/// block, or brace block `{ ... }` / `[ ... ]`.
pub fn detect_fold_region(engine: &TextEngine, line_idx: usize) -> Option<(usize, FoldKind)> {
    let total = engine.line_count();
    if line_idx + 1 >= total {
        return None;
    }
    let (head, _) = engine.line_text_bounded(line_idx, 512);
    let trimmed = head.trim_start();

    // 1. Fenced code blocks
    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        let fence = if trimmed.starts_with("```") { "```" } else { "~~~" };
        let limit = (line_idx + 4096).min(total);
        for i in (line_idx + 1)..limit {
            let (l, _) = engine.line_text_bounded(i, 128);
            if l.trim_start().starts_with(fence) {
                return Some((i, FoldKind::CodeFence));
            }
        }
        return None;
    }

    // 2. Markdown headings (# .. ######)
    if trimmed.starts_with('#') {
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes)
            && trimmed
                .as_bytes()
                .get(hashes)
                .map(|&b| b == b' ' || b == b'\t')
                .unwrap_or(false)
        {
            let level = hashes as u8;
            let limit = (line_idx + 8192).min(total);
            let mut end = line_idx;
            let mut in_code = false;
            for i in (line_idx + 1)..limit {
                let (l, _) = engine.line_text_bounded(i, 128);
                let t = l.trim_start();
                if t.starts_with("```") || t.starts_with("~~~") {
                    in_code = !in_code;
                }
                if !in_code && t.starts_with('#') {
                    let h2 = t.bytes().take_while(|&b| b == b'#').count();
                    if (1..=6).contains(&h2)
                        && t.as_bytes()
                            .get(h2)
                            .map(|&b| b == b' ' || b == b'\t')
                            .unwrap_or(false)
                        && (h2 as u8) <= level
                    {
                        break;
                    }
                }
                end = i;
            }
            // Trim trailing blank lines from heading fold for cleaner aesthetics.
            while end > line_idx {
                let (l, _) = engine.line_text_bounded(end, 64);
                if l.trim().is_empty() {
                    end -= 1;
                } else {
                    break;
                }
            }
            if end > line_idx {
                return Some((end, FoldKind::Heading(level)));
            }
        }
    }

    // 3. Brace / bracket block ending in `{` or `[`
    let t_end = head.trim_end();
    let (open_ch, close_ch) = if t_end.ends_with('{') {
        ('{', '}')
    } else if t_end.ends_with('[') {
        ('[', ']')
    } else {
        return None;
    };
    let mut depth = 0i32;
    let limit = (line_idx + 4096).min(total);
    for i in line_idx..limit {
        let (l, _) = engine.line_text_bounded(i, 4096);
        for c in l.chars() {
            if c == open_ch {
                depth += 1;
            } else if c == close_ch {
                depth -= 1;
                if depth <= 0 && i > line_idx {
                    return Some((i, FoldKind::Braces));
                }
            }
        }
    }
    None
}
