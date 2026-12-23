/// Non-interleaving 3-way line merge for human + AI or multi-device Markdown sync.
/// Non-overlapping edits merge automatically; exact same-line collisions emit
/// explicit conflict markers (never silently scrambling characters).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeResult {
    pub text: String,
    pub conflicts: usize,
}

fn split_lines_keep(s: &str) -> Vec<&str> {
    if s.is_empty() {
        return Vec::new();
    }
    s.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

fn lcs_pairs<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<(usize, usize)> {
    let n = a.len();
    let m = b.len();
    if n == 0 || m == 0 {
        return Vec::new();
    }
    // Bound DP table cleanly for very large files by prefix/suffix trimming.
    let mut prefix = 0usize;
    while prefix < n && prefix < m && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < (n - prefix)
        && suffix < (m - prefix)
        && a[n - 1 - suffix] == b[m - 1 - suffix]
    {
        suffix += 1;
    }
    let mut pairs = Vec::with_capacity(prefix + suffix + 16);
    for i in 0..prefix {
        pairs.push((i, i));
    }
    let mid_a = &a[prefix..n - suffix];
    let mid_b = &b[prefix..m - suffix];
    if !mid_a.is_empty() && !mid_b.is_empty() && mid_a.len() * mid_b.len() <= 250_000 {
        let rows = mid_a.len() + 1;
        let cols = mid_b.len() + 1;
        let mut dp = vec![0u32; rows * cols];
        for i in (0..mid_a.len()).rev() {
            for j in (0..mid_b.len()).rev() {
                dp[i * cols + j] = if mid_a[i] == mid_b[j] {
                    dp[(i + 1) * cols + (j + 1)] + 1
                } else {
                    dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
                };
            }
        }
        let (mut i, mut j) = (0usize, 0usize);
        while i < mid_a.len() && j < mid_b.len() {
            if mid_a[i] == mid_b[j] {
                pairs.push((prefix + i, prefix + j));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    for s in 0..suffix {
        pairs.push((n - suffix + s, m - suffix + s));
    }
    pairs
}

#[derive(Clone, Debug)]
struct Hunk {
    b_start: usize,
    b_end: usize,
    repl: Vec<String>,
}

fn diff_hunks(base: &[&str], other: &[&str]) -> Vec<Hunk> {
    let matches = lcs_pairs(base, other);
    let mut hunks = Vec::new();
    let (mut bi, mut oi) = (0usize, 0usize);
    for (mb, mo) in matches {
        if mb > bi || mo > oi {
            hunks.push(Hunk {
                b_start: bi,
                b_end: mb,
                repl: other[oi..mo].iter().map(|s| (*s).to_owned()).collect(),
            });
        }
        bi = mb + 1;
        oi = mo + 1;
    }
    if bi < base.len() || oi < other.len() {
        hunks.push(Hunk {
            b_start: bi,
            b_end: base.len(),
            repl: other[oi..].iter().map(|s| (*s).to_owned()).collect(),
        });
    }
    hunks
}

pub fn merge_three_way(base: &str, ours: &str, theirs: &str) -> MergeResult {
    let eol = if ours.contains("\r\n") { "\r\n" } else { "\n" };
    let b = split_lines_keep(base);
    let o = split_lines_keep(ours);
    let t = split_lines_keep(theirs);

    if ours == theirs {
        return MergeResult {
            text: ours.to_owned(),
            conflicts: 0,
        };
    }
    if ours == base {
        return MergeResult {
            text: theirs.to_owned(),
            conflicts: 0,
        };
    }
    if theirs == base {
        return MergeResult {
            text: ours.to_owned(),
            conflicts: 0,
        };
    }

    let ho = diff_hunks(&b, &o);
    let ht = diff_hunks(&b, &t);

    let mut out: Vec<String> = Vec::new();
    let mut conflicts = 0usize;
    let (mut oi, mut ti, mut cursor) = (0usize, 0usize, 0usize);

    while oi < ho.len() || ti < ht.len() {
        let next_o = ho.get(oi);
        let next_t = ht.get(ti);
        match (next_o, next_t) {
            (Some(a), Some(c)) => {
                // Non-overlapping ours before theirs
                if a.b_end < c.b_start || (a.b_end == c.b_start && a.b_start < c.b_start) {
                    for line in &b[cursor..a.b_start] {
                        out.push((*line).to_owned());
                    }
                    out.extend(a.repl.iter().cloned());
                    cursor = a.b_end;
                    oi += 1;
                } else if c.b_end < a.b_start || (c.b_end == a.b_start && c.b_start < a.b_start) {
                    for line in &b[cursor..c.b_start] {
                        out.push((*line).to_owned());
                    }
                    out.extend(c.repl.iter().cloned());
                    cursor = c.b_end;
                    ti += 1;
                } else {
                    // Overlapping region: identical edit merges cleanly, else mark conflict.
                    let span_s = a.b_start.min(c.b_start);
                    let span_e = a.b_end.max(c.b_end);
                    for line in &b[cursor..span_s] {
                        out.push((*line).to_owned());
                    }
                    let mut ours_seg: Vec<String> = b[span_s..a.b_start]
                        .iter()
                        .map(|s| (*s).to_owned())
                        .collect();
                    ours_seg.extend(a.repl.iter().cloned());
                    ours_seg.extend(b[a.b_end..span_e].iter().map(|s| (*s).to_owned()));

                    let mut theirs_seg: Vec<String> = b[span_s..c.b_start]
                        .iter()
                        .map(|s| (*s).to_owned())
                        .collect();
                    theirs_seg.extend(c.repl.iter().cloned());
                    theirs_seg.extend(b[c.b_end..span_e].iter().map(|s| (*s).to_owned()));

                    if ours_seg == theirs_seg {
                        out.extend(ours_seg);
                    } else {
                        conflicts += 1;
                        out.push("<<<<<<< LOCAL".to_owned());
                        out.extend(ours_seg);
                        out.push("=======".to_owned());
                        out.extend(theirs_seg);
                        out.push(">>>>>>> INCOMING".to_owned());
                    }
                    cursor = span_e;
                    oi += 1;
                    ti += 1;
                }
            }
            (Some(a), None) => {
                for line in &b[cursor..a.b_start] {
                    out.push((*line).to_owned());
                }
                out.extend(a.repl.iter().cloned());
                cursor = a.b_end;
                oi += 1;
            }
            (None, Some(c)) => {
                for line in &b[cursor..c.b_start] {
                    out.push((*line).to_owned());
                }
                out.extend(c.repl.iter().cloned());
                cursor = c.b_end;
                ti += 1;
            }
            (None, None) => break,
        }
    }
    if cursor < b.len() {
        for line in &b[cursor..] {
            out.push((*line).to_owned());
        }
    }

    MergeResult {
        text: out.join(eol),
        conflicts,
    }
}
