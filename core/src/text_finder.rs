use crate::text_chunk::snap_boundary_backward;
use crate::text_engine::TextEngine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub regex: bool,
    pub max_results: usize,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            case_sensitive: false,
            regex: false,
            max_results: 10_000,
        }
    }
}

/// Searches `engine` directly with zero full-document copy for literal queries
/// and a guaranteed linear-time Thompson NFA engine for regex queries (no ReDoS).
pub fn find_all(engine: &TextEngine, query: &str, opts: SearchOptions) -> Result<Vec<MatchRange>, String> {
    if query.is_empty() || opts.max_results == 0 {
        return Ok(Vec::new());
    }
    if opts.regex {
        let re = MiniRegex::compile(query, opts.case_sensitive)?;
        Ok(find_regex_in_engine(engine, &re, opts.max_results))
    } else {
        Ok(find_literal_in_engine(
            engine,
            query,
            opts.case_sensitive,
            opts.max_results,
        ))
    }
}

/// Finds the first match strictly at or after `from_byte` (wrapping around to 0 if needed).
pub fn find_next(
    engine: &TextEngine,
    query: &str,
    from_byte: usize,
    opts: SearchOptions,
) -> Result<Option<MatchRange>, String> {
    if query.is_empty() {
        return Ok(None);
    }
    let all = find_all(
        engine,
        query,
        SearchOptions {
            max_results: opts.max_results.max(50_000),
            ..opts
        },
    )?;
    if all.is_empty() {
        return Ok(None);
    }
    if let Some(m) = all.iter().find(|m| m.start >= from_byte) {
        return Ok(Some(*m));
    }
    Ok(Some(all[0]))
}

/// Replaces all occurrences of `query` in `engine` and returns replacement count.
pub fn replace_all(
    engine: &mut TextEngine,
    query: &str,
    replacement: &str,
    opts: SearchOptions,
) -> Result<usize, String> {
    let matches = find_all(
        engine,
        query,
        SearchOptions {
            max_results: usize::MAX,
            ..opts
        },
    )?;
    if matches.is_empty() {
        return Ok(0);
    }
    let count = matches.len();
    for m in matches.into_iter().rev() {
        engine.replace(m.start, m.end, replacement);
    }
    Ok(count)
}

fn find_literal_in_engine(
    engine: &TextEngine,
    query: &str,
    case_sensitive: bool,
    max_results: usize,
) -> Vec<MatchRange> {
    let mut results = Vec::new();
    let q_bytes = query.as_bytes();
    let q_len = q_bytes.len();
    if q_len == 0 {
        return results;
    }

    // Fast streaming search across chunk boundaries using a small overlap tail.
    let q_lower: Vec<u8> = if case_sensitive {
        Vec::new()
    } else {
        query.to_ascii_lowercase().into_bytes()
    };
    let needle = if case_sensitive { q_bytes } else { &q_lower };
    let is_ascii_query = needle.iter().all(|&b| b < 0x80);

    if is_ascii_query {
        let mut tail: Vec<u8> = Vec::new();
        let mut tail_base = 0usize;
        let first_b = needle[0];
        let first_u = first_b.to_ascii_uppercase();

        engine.for_each_chunk_from(0, |chunk_start, slice| {
            let mut work_start = chunk_start;
            let combined: Vec<u8>;
            let hay: &[u8] = if !tail.is_empty() {
                work_start = tail_base;
                let mut v = Vec::with_capacity(tail.len() + slice.len());
                v.extend_from_slice(&tail);
                v.extend_from_slice(slice);
                combined = v;
                &combined
            } else {
                slice
            };

            let scan_limit = if hay.len() >= q_len {
                hay.len() - q_len + 1
            } else {
                0
            };
            let mut i = 0usize;
            while i < scan_limit {
                let b = hay[i];
                let lead_hit = if case_sensitive {
                    b == first_b
                } else {
                    b == first_b || b == first_u
                };
                if lead_hit {
                    let matched = if case_sensitive {
                        &hay[i..i + q_len] == needle
                    } else {
                        hay[i..i + q_len]
                            .iter()
                            .zip(needle.iter())
                            .all(|(&h, &n)| h.to_ascii_lowercase() == n)
                    };
                    if matched {
                        results.push(MatchRange {
                            start: work_start + i,
                            end: work_start + i + q_len,
                        });
                        if results.len() >= max_results {
                            return false;
                        }
                        i += q_len;
                        continue;
                    }
                }
                i += 1;
            }

            let keep = (q_len - 1).min(hay.len());
            let keep_from = hay.len() - keep;
            tail = hay[keep_from..].to_vec();
            tail_base = work_start + keep_from;
            true
        });
        return results;
    }

    // Unicode-aware fallback (handles Devanagari, accented Latin, CJK, emoji).
    let full = engine.to_string_full();
    let needle_str = if case_sensitive {
        query.to_owned()
    } else {
        query.to_lowercase()
    };
    if case_sensitive {
        let mut from = 0;
        while let Some(rel) = full[from..].find(&needle_str) {
            let start = from + rel;
            let end = start + needle_str.len();
            results.push(MatchRange { start, end });
            if results.len() >= max_results {
                break;
            }
            from = end;
        }
    } else {
        // Case-fold char by char while preserving exact original byte offsets.
        let needle_chars: Vec<char> = needle_str.chars().collect();
        let chars: Vec<(usize, char)> = full.char_indices().collect();
        let mut i = 0;
        while i < chars.len() {
            let mut ci = i;
            let mut ni = 0;
            let mut ok = true;
            while ni < needle_chars.len() {
                if ci >= chars.len() {
                    ok = false;
                    break;
                }
                let mut matched_one = true;
                for lc in chars[ci].1.to_lowercase() {
                    if ni >= needle_chars.len() || lc != needle_chars[ni] {
                        matched_one = false;
                        break;
                    }
                    ni += 1;
                }
                if !matched_one {
                    ok = false;
                    break;
                }
                ci += 1;
            }
            if ok {
                let start = chars[i].0;
                let end = if ci < chars.len() {
                    chars[ci].0
                } else {
                    full.len()
                };
                results.push(MatchRange { start, end });
                if results.len() >= max_results {
                    break;
                }
                i = ci.max(i + 1);
            } else {
                i += 1;
            }
        }
    }
    results
}

fn find_regex_in_engine(engine: &TextEngine, re: &MiniRegex, max_results: usize) -> Vec<MatchRange> {
    let mut results = Vec::new();
    let lines = engine.line_count();
    for line_idx in 0..lines {
        let start_b = engine.line_start_byte(line_idx);
        let end_b = engine.line_end_byte(line_idx, false);
        let bytes = engine.slice_bytes(start_b, end_b);
        let line_str = match std::str::from_utf8(&bytes) {
            Ok(s) => s,
            Err(_) => {
                // Skip invalid byte sequences gracefully while keeping byte offsets clean.
                continue;
            }
        };
        let mut pos = 0;
        while pos <= line_str.len() {
            if let Some((ms, me)) = re.find_in_line(line_str, pos) {
                results.push(MatchRange {
                    start: start_b + ms,
                    end: start_b + me,
                });
                if results.len() >= max_results {
                    return results;
                }
                if me == ms {
                    if ms >= line_str.len() {
                        break;
                    }
                    pos = next_char_pos(line_str, ms);
                } else {
                    pos = me;
                }
            } else {
                break;
            }
        }
    }
    results
}

#[inline]
fn next_char_pos(s: &str, byte_pos: usize) -> usize {
    let mut p = byte_pos + 1;
    while p < s.len() && !s.is_char_boundary(p) {
        p += 1;
    }
    p
}

// --- Zero-dependency Thompson NFA Regex Engine (guaranteed O(n * states)) ---

#[derive(Clone, Debug)]
enum CharClass {
    Literal(char),
    Any,
    Set(Vec<ClassAtom>, bool), // (atoms, negated)
}

#[derive(Clone, Debug)]
enum ClassAtom {
    Single(char),
    Range(char, char),
    Digit,
    Word,
    Space,
    NotDigit,
    NotWord,
    NotSpace,
}

impl CharClass {
    fn matches(&self, ch: char, case_sensitive: bool) -> bool {
        match self {
            Self::Any => ch != '\n' && ch != '\r',
            Self::Literal(target) => eq_char(ch, *target, case_sensitive),
            Self::Set(atoms, neg) => {
                let mut hit = false;
                for atom in atoms {
                    match atom {
                        ClassAtom::Single(c) => {
                            if eq_char(ch, *c, case_sensitive) {
                                hit = true;
                                break;
                            }
                        }
                        ClassAtom::Range(a, b) => {
                            let c = if case_sensitive {
                                ch
                            } else {
                                ch.to_ascii_lowercase()
                            };
                            let la = if case_sensitive {
                                *a
                            } else {
                                a.to_ascii_lowercase()
                            };
                            let lb = if case_sensitive {
                                *b
                            } else {
                                b.to_ascii_lowercase()
                            };
                            if c >= la && c <= lb {
                                hit = true;
                                break;
                            }
                        }
                        ClassAtom::Digit => hit = ch.is_ascii_digit(),
                        ClassAtom::Word => hit = ch.is_alphanumeric() || ch == '_',
                        ClassAtom::Space => hit = ch.is_whitespace(),
                        ClassAtom::NotDigit => hit = !ch.is_ascii_digit(),
                        ClassAtom::NotWord => hit = !(ch.is_alphanumeric() || ch == '_'),
                        ClassAtom::NotSpace => hit = !ch.is_whitespace(),
                    }
                    if hit {
                        break;
                    }
                }
                if *neg { !hit } else { hit }
            }
        }
    }
}

#[inline]
fn eq_char(a: char, b: char, case_sensitive: bool) -> bool {
    if case_sensitive || (a.is_ascii() && b.is_ascii()) {
        if case_sensitive {
            a == b
        } else {
            a.eq_ignore_ascii_case(&b)
        }
    } else {
        a.to_lowercase().eq(b.to_lowercase())
    }
}

#[derive(Clone, Debug)]
enum State {
    Match,
    Split(usize, usize),
    Jump(usize),
    Consume(CharClass, usize),
    AnchorStart(usize),
    AnchorEnd(usize),
}

pub struct MiniRegex {
    states: Vec<State>,
    start: usize,
    case_sensitive: bool,
}

impl MiniRegex {
    pub fn compile(pattern: &str, case_sensitive: bool) -> Result<Self, String> {
        let chars: Vec<char> = pattern.chars().collect();
        let mut p = RegexParser {
            chars,
            pos: 0,
            states: Vec::new(),
        };
        let frag = p.parse_alt()?;
        if p.pos != p.chars.len() {
            return Err(format!("unexpected '{}' in regex", p.chars[p.pos]));
        }
        let match_state = p.states.len();
        p.states.push(State::Match);
        p.patch(&frag.outs, match_state);
        Ok(Self {
            states: p.states,
            start: frag.start,
            case_sensitive,
        })
    }

    /// Single-pass Thompson NFA search with leftmost-longest semantics.
    /// Guaranteed O(line.len() * states.len()) worst-case time even on ReDoS patterns
    /// and massive unmatching lines (e.g. 65 KB of 'x' against `[a-z]+\\d{2,3}`).
    pub fn find_in_line(&self, line: &str, from_byte: usize) -> Option<(usize, usize)> {
        let from_byte = snap_boundary_backward(line.as_bytes(), from_byte);
        let n = self.states.len();
        if n == 0 {
            return None;
        }
        let mut cur: Vec<(usize, usize)> = Vec::with_capacity(32); // (state, origin_byte)
        let mut next: Vec<(usize, usize)> = Vec::with_capacity(32);
        let mut cur_gen_arr = vec![0u32; n];
        let mut cur_origin = vec![usize::MAX; n];
        let mut cur_slot = vec![0usize; n];
        let mut next_gen_arr = vec![0u32; n];
        let mut next_origin = vec![usize::MAX; n];
        let mut next_slot = vec![0usize; n];
        let mut stack: Vec<(usize, usize)> = Vec::with_capacity(32);

        let mut best: Option<(usize, usize)> = None;
        let mut gen_cur = 1u32;
        let mut gen_next = 1u32;

        let mut iter = line[from_byte..].char_indices().peekable();
        let mut pos = from_byte;

        loop {
            // Spawn a new candidate thread at `pos` only if no earlier match is locked in.
            if best.is_none() {
                self.add_thread(
                    self.start,
                    pos,
                    line,
                    pos,
                    gen_cur,
                    &mut cur,
                    &mut cur_gen_arr,
                    &mut cur_origin,
                    &mut cur_slot,
                    &mut stack,
                );
            }

            // Record any thread reaching Match; keep leftmost start, then longest end.
            for &(st, origin) in &cur {
                if matches!(self.states[st], State::Match) {
                    best = match best {
                        None => Some((origin, pos)),
                        Some((bs, be)) if origin < bs || (origin == bs && pos > be) => {
                            Some((origin, pos))
                        }
                        Some(prev) => Some(prev),
                    };
                }
            }

            let Some((rel, ch)) = iter.next() else {
                break;
            };
            let ch_end = from_byte + rel + ch.len_utf8();

            gen_next = gen_next.wrapping_add(1);
            if gen_next == 0 {
                next_gen_arr.fill(0);
                gen_next = 1;
            }
            next.clear();

            for &(st, origin) in &cur {
                if let Some((bs, _)) = best {
                    if origin > bs {
                        continue;
                    }
                }
                if let State::Consume(ref cls, target) = self.states[st] {
                    if cls.matches(ch, self.case_sensitive) {
                        self.add_thread(
                            target,
                            origin,
                            line,
                            ch_end,
                            gen_next,
                            &mut next,
                            &mut next_gen_arr,
                            &mut next_origin,
                            &mut next_slot,
                            &mut stack,
                        );
                    }
                }
            }

            std::mem::swap(&mut cur, &mut next);
            std::mem::swap(&mut cur_gen_arr, &mut next_gen_arr);
            std::mem::swap(&mut cur_origin, &mut next_origin);
            std::mem::swap(&mut cur_slot, &mut next_slot);
            std::mem::swap(&mut gen_cur, &mut gen_next);
            pos = ch_end;

            if best.is_some() && cur.is_empty() {
                break;
            }
        }

        best
    }

    #[allow(clippy::too_many_arguments)]
    fn add_thread(
        &self,
        initial: usize,
        origin: usize,
        line: &str,
        byte_pos: usize,
        stamp: u32,
        list: &mut Vec<(usize, usize)>,
        seen_gen: &mut [u32],
        best_origin: &mut [usize],
        slot_of: &mut [usize],
        stack: &mut Vec<(usize, usize)>,
    ) {
        stack.clear();
        stack.push((initial, origin));
        while let Some((st, org)) = stack.pop() {
            if seen_gen[st] == stamp && best_origin[st] <= org {
                continue;
            }
            let already_listed = seen_gen[st] == stamp;
            seen_gen[st] = stamp;
            best_origin[st] = org;
            match &self.states[st] {
                State::Split(a, b) => {
                    stack.push((*b, org));
                    stack.push((*a, org));
                }
                State::Jump(t) => stack.push((*t, org)),
                State::AnchorStart(t) => {
                    if byte_pos == 0 {
                        stack.push((*t, org));
                    }
                }
                State::AnchorEnd(t) => {
                    if byte_pos == line.len() {
                        stack.push((*t, org));
                    }
                }
                _ => {
                    if already_listed {
                        list[slot_of[st]].1 = org;
                    } else {
                        slot_of[st] = list.len();
                        list.push((st, org));
                    }
                }
            }
        }
    }
}

struct Frag {
    start: usize,
    outs: Vec<usize>,
}

struct RegexParser {
    chars: Vec<char>,
    pos: usize,
    states: Vec<State>,
}

impl RegexParser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn push_state(&mut self, st: State) -> usize {
        let id = self.states.len();
        self.states.push(st);
        id
    }

    fn patch(&mut self, outs: &[usize], target: usize) {
        for &id in outs {
            match &mut self.states[id] {
                State::Jump(t)
                | State::Consume(_, t)
                | State::AnchorStart(t)
                | State::AnchorEnd(t) => *t = target,
                State::Split(_, b) => *b = target,
                State::Match => {}
            }
        }
    }

    fn empty_frag(&mut self) -> Frag {
        let s = self.push_state(State::Jump(0));
        Frag {
            start: s,
            outs: vec![s],
        }
    }

    fn parse_alt(&mut self) -> Result<Frag, String> {
        let mut left = self.parse_concat()?;
        while self.peek() == Some('|') {
            self.bump();
            let right = self.parse_concat()?;
            let s = self.push_state(State::Split(left.start, right.start));
            let mut outs = left.outs;
            outs.extend(right.outs);
            left = Frag { start: s, outs };
        }
        Ok(left)
    }

    fn parse_concat(&mut self) -> Result<Frag, String> {
        let mut acc: Option<Frag> = None;
        while let Some(ch) = self.peek() {
            if ch == '|' || ch == ')' {
                break;
            }
            let atom = self.parse_quantified()?;
            acc = Some(match acc {
                None => atom,
                Some(prev) => {
                    self.patch(&prev.outs, atom.start);
                    Frag {
                        start: prev.start,
                        outs: atom.outs,
                    }
                }
            });
        }
        Ok(acc.unwrap_or_else(|| self.empty_frag()))
    }

    fn parse_quantified(&mut self) -> Result<Frag, String> {
        let start_pos = self.pos;
        let base = self.parse_atom()?;
        match self.peek() {
            Some('*') => {
                self.bump();
                let split = self.push_state(State::Split(base.start, 0));
                self.patch(&base.outs, split);
                Ok(Frag {
                    start: split,
                    outs: vec![split],
                })
            }
            Some('+') => {
                self.bump();
                let split = self.push_state(State::Split(base.start, 0));
                self.patch(&base.outs, split);
                Ok(Frag {
                    start: base.start,
                    outs: vec![split],
                })
            }
            Some('?') => {
                self.bump();
                let split = self.push_state(State::Split(base.start, 0));
                let mut outs = base.outs;
                outs.push(split);
                Ok(Frag { start: split, outs })
            }
            Some('{') => {
                let save = self.pos;
                if let Some((min, max)) = self.try_parse_brace() {
                    if max.unwrap_or(min) > 128 || min > 128 {
                        return Err("quantifier bound too large (max 128)".to_owned());
                    }
                    let slice: Vec<char> = self.chars[start_pos..save].to_vec();
                    let mut acc: Option<Frag> = None;
                    for _ in 0..min {
                        let f = self.clone_atom(&slice)?;
                        acc = Some(match acc {
                            None => f,
                            Some(p) => {
                                self.patch(&p.outs, f.start);
                                Frag {
                                    start: p.start,
                                    outs: f.outs,
                                }
                            }
                        });
                    }
                    match max {
                        Some(m) => {
                            for _ in min..m {
                                let f = self.clone_atom(&slice)?;
                                let sp = self.push_state(State::Split(f.start, 0));
                                let mut outs = f.outs;
                                outs.push(sp);
                                let opt = Frag { start: sp, outs };
                                acc = Some(match acc {
                                    None => opt,
                                    Some(p) => {
                                        self.patch(&p.outs, opt.start);
                                        Frag {
                                            start: p.start,
                                            outs: opt.outs,
                                        }
                                    }
                                });
                            }
                        }
                        None => {
                            let f = self.clone_atom(&slice)?;
                            let sp = self.push_state(State::Split(f.start, 0));
                            self.patch(&f.outs, sp);
                            let star = Frag {
                                start: sp,
                                outs: vec![sp],
                            };
                            acc = Some(match acc {
                                None => star,
                                Some(p) => {
                                    self.patch(&p.outs, star.start);
                                    Frag {
                                        start: p.start,
                                        outs: star.outs,
                                    }
                                }
                            });
                        }
                    }
                    Ok(acc.unwrap_or_else(|| self.empty_frag()))
                } else {
                    self.pos = save;
                    Ok(base)
                }
            }
            _ => Ok(base),
        }
    }

    fn clone_atom(&mut self, slice: &[char]) -> Result<Frag, String> {
        let mut sub = RegexParser {
            chars: slice.to_vec(),
            pos: 0,
            states: std::mem::take(&mut self.states),
        };
        let frag = sub.parse_atom()?;
        self.states = sub.states;
        Ok(frag)
    }

    fn try_parse_brace(&mut self) -> Option<(usize, Option<usize>)> {
        if self.bump()? != '{' {
            return None;
        }
        let min = self.parse_uint()?;
        match self.peek()? {
            '}' => {
                self.bump();
                Some((min, Some(min)))
            }
            ',' => {
                self.bump();
                if self.peek() == Some('}') {
                    self.bump();
                    Some((min, None))
                } else {
                    let max = self.parse_uint()?;
                    if self.bump() != Some('}') || max < min {
                        return None;
                    }
                    Some((min, Some(max)))
                }
            }
            _ => None,
        }
    }

    fn parse_uint(&mut self) -> Option<usize> {
        let start = self.pos;
        let mut val = 0usize;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                self.bump();
                val = val.checked_mul(10)?.checked_add((c as u8 - b'0') as usize)?;
            } else {
                break;
            }
        }
        if self.pos == start { None } else { Some(val) }
    }

    fn parse_atom(&mut self) -> Result<Frag, String> {
        let ch = self.bump().ok_or_else(|| "unexpected end of regex".to_owned())?;
        match ch {
            '(' => {
                let inner = self.parse_alt()?;
                if self.bump() != Some(')') {
                    return Err("missing ')'".to_owned());
                }
                Ok(inner)
            }
            '^' => {
                let s = self.push_state(State::AnchorStart(0));
                Ok(Frag {
                    start: s,
                    outs: vec![s],
                })
            }
            '$' => {
                let s = self.push_state(State::AnchorEnd(0));
                Ok(Frag {
                    start: s,
                    outs: vec![s],
                })
            }
            '.' => {
                let s = self.push_state(State::Consume(CharClass::Any, 0));
                Ok(Frag {
                    start: s,
                    outs: vec![s],
                })
            }
            '[' => self.parse_char_class(),
            '\\' => {
                let esc = self.bump().ok_or_else(|| "dangling '\\'".to_owned())?;
                let cls = match esc {
                    'd' => CharClass::Set(vec![ClassAtom::Digit], false),
                    'D' => CharClass::Set(vec![ClassAtom::NotDigit], false),
                    'w' => CharClass::Set(vec![ClassAtom::Word], false),
                    'W' => CharClass::Set(vec![ClassAtom::NotWord], false),
                    's' => CharClass::Set(vec![ClassAtom::Space], false),
                    'S' => CharClass::Set(vec![ClassAtom::NotSpace], false),
                    'n' => CharClass::Literal('\n'),
                    'r' => CharClass::Literal('\r'),
                    't' => CharClass::Literal('\t'),
                    other => CharClass::Literal(other),
                };
                let s = self.push_state(State::Consume(cls, 0));
                Ok(Frag {
                    start: s,
                    outs: vec![s],
                })
            }
            '*' | '+' | '?' => Err(format!("unexpected quantifier '{ch}'")),
            other => {
                let s = self.push_state(State::Consume(CharClass::Literal(other), 0));
                Ok(Frag {
                    start: s,
                    outs: vec![s],
                })
            }
        }
    }

    fn parse_char_class(&mut self) -> Result<Frag, String> {
        let mut neg = false;
        if self.peek() == Some('^') {
            neg = true;
            self.bump();
        }
        let mut atoms = Vec::new();
        let mut first = true;
        while let Some(c) = self.bump() {
            if c == ']' && !first {
                let s = self.push_state(State::Consume(CharClass::Set(atoms, neg), 0));
                return Ok(Frag {
                    start: s,
                    outs: vec![s],
                });
            }
            first = false;
            if c == '\\' {
                let esc = self.bump().ok_or_else(|| "unclosed escape in []".to_owned())?;
                match esc {
                    'd' => atoms.push(ClassAtom::Digit),
                    'D' => atoms.push(ClassAtom::NotDigit),
                    'w' => atoms.push(ClassAtom::Word),
                    'W' => atoms.push(ClassAtom::NotWord),
                    's' => atoms.push(ClassAtom::Space),
                    'S' => atoms.push(ClassAtom::NotSpace),
                    'n' => atoms.push(ClassAtom::Single('\n')),
                    'r' => atoms.push(ClassAtom::Single('\r')),
                    't' => atoms.push(ClassAtom::Single('\t')),
                    o => atoms.push(ClassAtom::Single(o)),
                }
                continue;
            }
            if self.peek() == Some('-') {
                let save = self.pos;
                self.bump();
                if let Some(end) = self.peek() {
                    if end != ']' {
                        self.bump();
                        atoms.push(ClassAtom::Range(c, end));
                        continue;
                    }
                }
                self.pos = save;
            }
            atoms.push(ClassAtom::Single(c));
        }
        Err("unclosed '['".to_owned())
    }
}

#[inline]
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_word_char_byte_before(engine: &TextEngine, byte_pos: usize) -> bool {
    if byte_pos == 0 {
        return false;
    }
    let from = byte_pos.saturating_sub(4);
    let bytes = engine.slice_bytes(from, byte_pos);
    let mut start = 0usize;
    while start < bytes.len() && (bytes[start] & 0xC0) == 0x80 {
        start += 1;
    }
    std::str::from_utf8(&bytes[start..])
        .ok()
        .and_then(|s| s.chars().next_back())
        .map(is_word_char)
        .unwrap_or(false)
}

fn is_word_char_byte_at(engine: &TextEngine, byte_pos: usize) -> bool {
    let len = engine.len_bytes();
    if byte_pos >= len {
        return false;
    }
    let to = (byte_pos + 4).min(len);
    let bytes = engine.slice_bytes(byte_pos, to);
    for end in (1..=bytes.len()).rev() {
        if let Ok(s) = std::str::from_utf8(&bytes[..end]) {
            if let Some(c) = s.chars().next() {
                return is_word_char(c);
            }
        }
    }
    false
}

/// Filters match ranges down to standalone whole-word boundaries (ignoring substrings inside words).
pub fn filter_whole_word_matches(engine: &TextEngine, matches: Vec<MatchRange>) -> Vec<MatchRange> {
    matches
        .into_iter()
        .filter(|m| !is_word_char_byte_before(engine, m.start) && !is_word_char_byte_at(engine, m.end))
        .collect()
}

/// Searches `engine` with optional VS Code-style whole-word filtering.
pub fn find_all_with_word(
    engine: &TextEngine,
    query: &str,
    opts: SearchOptions,
    whole_word: bool,
) -> Result<Vec<MatchRange>, String> {
    if !whole_word {
        return find_all(engine, query, opts);
    }
    let raw = find_all(
        engine,
        query,
        SearchOptions {
            max_results: opts.max_results.saturating_mul(4).max(opts.max_results),
            ..opts
        },
    )?;
    let mut filtered = filter_whole_word_matches(engine, raw);
    filtered.truncate(opts.max_results);
    Ok(filtered)
}

/// Preserves uppercase, lowercase, Title Case, or toggleCase from `matched` onto `replacement`
/// (following VS Code's `buildReplaceStringWithCasePreserved`).
pub fn preserve_case_replacement(matched: &str, replacement: &str) -> String {
    if matched.is_empty() || replacement.is_empty() {
        return replacement.to_owned();
    }
    let mut m_chars = matched.chars();
    let Some(first_m) = m_chars.next() else {
        return replacement.to_owned();
    };
    let rest_m: Vec<char> = m_chars.collect();
    let has_alpha = matched.chars().any(|c| c.is_alphabetic());
    if !has_alpha {
        return replacement.to_owned();
    }
    if matched
        .chars()
        .filter(|c| c.is_alphabetic())
        .all(|c| c.is_uppercase())
    {
        return replacement.to_uppercase();
    }
    if matched
        .chars()
        .filter(|c| c.is_alphabetic())
        .all(|c| c.is_lowercase())
    {
        return replacement.to_lowercase();
    }
    let rest_lower = rest_m
        .iter()
        .filter(|c| c.is_alphabetic())
        .all(|c| c.is_lowercase());
    if first_m.is_uppercase() && rest_lower {
        let mut r_chars = replacement.chars();
        if let Some(first_r) = r_chars.next() {
            let mut out = String::with_capacity(replacement.len());
            for uc in first_r.to_uppercase() {
                out.push(uc);
            }
            out.push_str(&r_chars.as_str().to_lowercase());
            return out;
        }
    }
    let rest_has_alpha = rest_m.iter().any(|c| c.is_alphabetic());
    let rest_upper = rest_m
        .iter()
        .filter(|c| c.is_alphabetic())
        .all(|c| c.is_uppercase());
    if first_m.is_lowercase() && rest_has_alpha && rest_upper {
        let mut r_chars = replacement.chars();
        if let Some(first_r) = r_chars.next() {
            let mut out = String::with_capacity(replacement.len());
            for lc in first_r.to_lowercase() {
                out.push(lc);
            }
            out.push_str(&r_chars.as_str().to_uppercase());
            return out;
        }
    }
    replacement.to_owned()
}

/// Replaces all occurrences honoring optional whole-word matching and VS Code case preservation.
pub fn replace_all_with_options(
    engine: &mut TextEngine,
    query: &str,
    replacement: &str,
    opts: SearchOptions,
    whole_word: bool,
    preserve_case: bool,
) -> Result<usize, String> {
    let matches = find_all_with_word(
        engine,
        query,
        SearchOptions {
            max_results: usize::MAX,
            ..opts
        },
        whole_word,
    )?;
    if matches.is_empty() {
        return Ok(0);
    }
    let count = matches.len();
    for m in matches.into_iter().rev() {
        let rep = if preserve_case {
            let matched = engine.slice_to_string(m.start, m.end);
            preserve_case_replacement(&matched, replacement)
        } else {
            replacement.to_owned()
        };
        engine.replace(m.start, m.end, &rep);
    }
    Ok(count)
}

/// Extracts the identifier/word under `col_b` within `line` for VS Code-style cursor word highlighting.
pub fn identifier_word_under_caret(line: &str, col_b: usize) -> Option<(usize, usize, String)> {
    let (ws, we) = crate::text_chunk::word_range_at(line, col_b.min(line.len()));
    if we <= ws {
        return None;
    }
    let word = &line[ws..we];
    if word.chars().count() < 2 || !word.chars().all(is_word_char) {
        return None;
    }
    Some((ws, we, word.to_owned()))
}

/// Finds exact whole-word case-sensitive byte spans of `needle` in `line` (bounded visible-line scan).
pub fn find_word_occurrences_in_line(line: &str, needle: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if needle.is_empty() || needle.len() > line.len() {
        return out;
    }
    let mut from = 0usize;
    while let Some(rel) = line[from..].find(needle) {
        let s = from + rel;
        let e = s + needle.len();
        let left_ok = line[..s]
            .chars()
            .next_back()
            .map(|c| !is_word_char(c))
            .unwrap_or(true);
        let right_ok = line[e..]
            .chars()
            .next()
            .map(|c| !is_word_char(c))
            .unwrap_or(true);
        if left_ok && right_ok {
            out.push((s, e));
        }
        from = e;
    }
    out
}
