use crate::text_engine::TextEngine;

/// Maximum lines per side for full Myers diff; beyond this, falls back to a
/// fast greedy linear-space prefix/suffix diff so UI never stalls.
pub const MAX_MYERS_LINES: usize = 4000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffKind {
    Equal,
    Delete,
    Insert,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffRow {
    pub left_line: Option<usize>,
    pub right_line: Option<usize>,
    pub kind: DiffKind,
    pub text: String,
}

pub fn diff_engines(left: &TextEngine, right: &TextEngine) -> Vec<DiffRow> {
    let ln = left.line_count();
    let rn = right.line_count();
    if ln > MAX_MYERS_LINES || rn > MAX_MYERS_LINES {
        return fast_prefix_suffix_diff(left, right);
    }
    let a: Vec<String> = (0..ln).map(|i| left.line_text(i)).collect();
    let b: Vec<String> = (0..rn).map(|i| right.line_text(i)).collect();
    myers_line_diff(&a, &b)
}

/// Computes an exact minimal line diff using Myers O(ND) edit graph with
/// common prefix/suffix trimming.
pub fn myers_line_diff(a: &[String], b: &[String]) -> Vec<DiffRow> {
    let mut prefix = 0usize;
    while prefix < a.len() && prefix < b.len() && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix + prefix < a.len()
        && suffix + prefix < b.len()
        && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mut out = Vec::with_capacity(a.len().max(b.len()) + 8);
    for i in 0..prefix {
        out.push(DiffRow {
            left_line: Some(i),
            right_line: Some(i),
            kind: DiffKind::Equal,
            text: a[i].clone(),
        });
    }

    let mid_a = &a[prefix..a.len() - suffix];
    let mid_b = &b[prefix..b.len() - suffix];
    let n = mid_a.len();
    let m = mid_b.len();

    if n == 0 {
        for (j, s) in mid_b.iter().enumerate() {
            out.push(DiffRow {
                left_line: None,
                right_line: Some(prefix + j),
                kind: DiffKind::Insert,
                text: s.clone(),
            });
        }
    } else if m == 0 {
        for (i, s) in mid_a.iter().enumerate() {
            out.push(DiffRow {
                left_line: Some(prefix + i),
                right_line: None,
                kind: DiffKind::Delete,
                text: s.clone(),
            });
        }
    } else {
        let max_d = n + m;
        let offset = max_d as isize;
        let mut v = vec![0usize; 2 * max_d + 1];
        let mut trace: Vec<Vec<usize>> = Vec::new();
        let mut found_d = max_d;

        'outer: for d in 0..=max_d {
            trace.push(v.clone());
            let d_i = d as isize;
            let mut k = -d_i;
            while k <= d_i {
                let idx = (k + offset) as usize;
                let mut x = if k == -d_i
                    || (k != d_i && v[(k - 1 + offset) as usize] < v[(k + 1 + offset) as usize])
                {
                    v[(k + 1 + offset) as usize]
                } else {
                    v[(k - 1 + offset) as usize] + 1
                };
                let mut y = (x as isize - k) as usize;
                while x < n && y < m && mid_a[x] == mid_b[y] {
                    x += 1;
                    y += 1;
                }
                v[idx] = x;
                if x >= n && y >= m {
                    found_d = d;
                    break 'outer;
                }
                k += 2;
            }
        }

        // Backtrack shortest edit path.
        let mut ops: Vec<DiffRow> = Vec::new();
        let mut x = n;
        let mut y = m;
        for d in (1..=found_d).rev() {
            let v_prev = &trace[d];
            let k = x as isize - y as isize;
            let d_i = d as isize;
            let prev_k = if k == -d_i
                || (k != d_i
                    && v_prev[(k - 1 + offset) as usize] < v_prev[(k + 1 + offset) as usize])
            {
                k + 1
            } else {
                k - 1
            };
            let prev_x = v_prev[(prev_k + offset) as usize];
            let prev_y = (prev_x as isize - prev_k) as usize;

            while x > prev_x && y > prev_y {
                x -= 1;
                y -= 1;
                ops.push(DiffRow {
                    left_line: Some(prefix + x),
                    right_line: Some(prefix + y),
                    kind: DiffKind::Equal,
                    text: mid_a[x].clone(),
                });
            }
            if x > prev_x {
                x -= 1;
                ops.push(DiffRow {
                    left_line: Some(prefix + x),
                    right_line: None,
                    kind: DiffKind::Delete,
                    text: mid_a[x].clone(),
                });
            } else if y > prev_y {
                y -= 1;
                ops.push(DiffRow {
                    left_line: None,
                    right_line: Some(prefix + y),
                    kind: DiffKind::Insert,
                    text: mid_b[y].clone(),
                });
            }
        }
        while x > 0 && y > 0 {
            x -= 1;
            y -= 1;
            ops.push(DiffRow {
                left_line: Some(prefix + x),
                right_line: Some(prefix + y),
                kind: DiffKind::Equal,
                text: mid_a[x].clone(),
            });
        }
        ops.reverse();
        out.extend(ops);
    }

    for i in 0..suffix {
        let li = a.len() - suffix + i;
        let ri = b.len() - suffix + i;
        out.push(DiffRow {
            left_line: Some(li),
            right_line: Some(ri),
            kind: DiffKind::Equal,
            text: a[li].clone(),
        });
    }
    out
}

fn fast_prefix_suffix_diff(left: &TextEngine, right: &TextEngine) -> Vec<DiffRow> {
    let ln = left.line_count();
    let rn = right.line_count();
    let mut prefix = 0usize;
    while prefix < ln && prefix < rn && left.line_text(prefix) == right.line_text(prefix) {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix + prefix < ln
        && suffix + prefix < rn
        && left.line_text(ln - 1 - suffix) == right.line_text(rn - 1 - suffix)
    {
        suffix += 1;
    }
    let mut out = Vec::new();
    for i in 0..prefix {
        out.push(DiffRow {
            left_line: Some(i),
            right_line: Some(i),
            kind: DiffKind::Equal,
            text: left.line_text(i),
        });
    }
    for i in prefix..(ln - suffix) {
        out.push(DiffRow {
            left_line: Some(i),
            right_line: None,
            kind: DiffKind::Delete,
            text: left.line_text(i),
        });
    }
    for j in prefix..(rn - suffix) {
        out.push(DiffRow {
            left_line: None,
            right_line: Some(j),
            kind: DiffKind::Insert,
            text: right.line_text(j),
        });
    }
    for i in 0..suffix {
        let li = ln - suffix + i;
        let ri = rn - suffix + i;
        out.push(DiffRow {
            left_line: Some(li),
            right_line: Some(ri),
            kind: DiffKind::Equal,
            text: left.line_text(li),
        });
    }
    out
}
