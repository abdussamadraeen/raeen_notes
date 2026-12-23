/// Bidirectional Markdown Outline -> Mind Map tree builder with deterministic
/// horizontal balanced layout in normalized `[0..1] x [0..1]` space.
#[derive(Clone, Debug)]
pub struct MindMapNode {
    pub id: usize,
    pub label: String,
    pub line_num: usize,
    pub depth: usize,
    pub branch: usize,
    pub is_task: bool,
    pub task_done: bool,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug)]
pub struct MindMapEdge {
    pub from: usize,
    pub to: usize,
    pub branch: usize,
}

#[derive(Clone, Debug, Default)]
pub struct MindMapLayout {
    pub nodes: Vec<MindMapNode>,
    pub edges: Vec<MindMapEdge>,
}

pub fn parse_outline_tree(text: &str, fallback_title: &str) -> MindMapLayout {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();

    let mut body_start = 0usize;
    let mut fm_title: Option<String> = None;
    if lines.first().map(|l| l.trim() == "---").unwrap_or(false) {
        if let Some(end_rel) = lines.iter().skip(1).position(|l| l.trim() == "---") {
            let fm_end = end_rel + 1;
            body_start = fm_end + 1;
            for &l in &lines[1..fm_end] {
                if let Some((k, v)) = l.split_once(':') {
                    if k.trim().eq_ignore_ascii_case("title") && !v.trim().is_empty() {
                        fm_title = Some(v.trim().trim_matches('"').to_owned());
                    }
                }
            }
        }
    }

    let mut raw_nodes: Vec<(usize, String, usize, bool, bool)> = Vec::new();
    let mut in_fence = false;
    let mut active_heading_depth = 1usize;

    for (idx, &line) in lines.iter().enumerate().skip(body_start) {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence || t.is_empty() || t == "---" {
            continue;
        }
        if t.starts_with('#') {
            let lvl = t.bytes().take_while(|&b| b == b'#').count().min(6);
            let title = t[lvl..].trim();
            if !title.is_empty() {
                active_heading_depth = lvl;
                raw_nodes.push((lvl.saturating_sub(1), title.to_owned(), idx, false, false));
            }
            continue;
        }
        let leading = line
            .bytes()
            .take_while(|&b| b == b' ' || b == b'\t')
            .count();
        let rest = &line[leading..];
        let indent_lvl = (leading / 2).min(4);
        if let Some(after) = rest.strip_prefix("- [ ] ").or_else(|| rest.strip_prefix("* [ ] ")) {
            raw_nodes.push((
                active_heading_depth + indent_lvl,
                after.trim().to_owned(),
                idx,
                true,
                false,
            ));
        } else if let Some(after) = rest
            .strip_prefix("- [x] ")
            .or_else(|| rest.strip_prefix("- [X] "))
            .or_else(|| rest.strip_prefix("* [x] "))
        {
            raw_nodes.push((
                active_heading_depth + indent_lvl,
                after.trim().to_owned(),
                idx,
                true,
                true,
            ));
        } else if let Some(after) = rest.strip_prefix("- ").or_else(|| rest.strip_prefix("* ")) {
            let clean = after.trim();
            if !clean.is_empty() {
                raw_nodes.push((
                    active_heading_depth + indent_lvl,
                    clean.to_owned(),
                    idx,
                    false,
                    false,
                ));
            }
        }
    }

    let root_label = if let Some(t) = fm_title {
        t
    } else if raw_nodes.first().map(|x| x.0 == 0).unwrap_or(false) {
        let first = raw_nodes.remove(0);
        first.1
    } else {
        fallback_title
            .trim_end_matches(".md")
            .trim_end_matches(".txt")
            .to_owned()
    };

    let mut nodes: Vec<MindMapNode> = Vec::new();
    let mut edges: Vec<MindMapEdge> = Vec::new();
    nodes.push(MindMapNode {
        id: 0,
        label: if root_label.is_empty() {
            "Note".to_owned()
        } else {
            root_label
        },
        line_num: body_start,
        depth: 0,
        branch: 0,
        is_task: false,
        task_done: false,
        x: 0.5,
        y: 0.5,
    });

    // Build parent-child hierarchy via depth stack.
    let mut stack: Vec<(usize, usize)> = vec![(0, 0)]; // (depth, node_id)
    let mut children: Vec<Vec<usize>> = vec![Vec::new()];
    let mut next_branch = 0usize;

    for (raw_d, label, line_num, is_task, task_done) in raw_nodes.into_iter().take(42) {
        let d = raw_d.max(1).min(4);
        while stack.len() > 1 && stack.last().map(|x| x.0 >= d).unwrap_or(false) {
            stack.pop();
        }
        let parent_id = stack.last().map(|x| x.1).unwrap_or(0);
        let branch = if parent_id == 0 {
            let b = next_branch;
            next_branch += 1;
            b
        } else {
            nodes[parent_id].branch
        };
        let id = nodes.len();
        let short_label = if label.chars().count() > 34 {
            let mut s: String = label.chars().take(33).collect();
            s.push('…');
            s
        } else {
            label
        };
        nodes.push(MindMapNode {
            id,
            label: short_label,
            line_num,
            depth: d,
            branch,
            is_task,
            task_done,
            x: 0.5,
            y: 0.5,
        });
        edges.push(MindMapEdge {
            from: parent_id,
            to: id,
            branch,
        });
        children.push(Vec::new());
        children[parent_id].push(id);
        stack.push((d, id));
    }

    // Balanced bilateral tree layout: even top-level branches go RIGHT, odd go LEFT.
    let top_kids = children[0].clone();
    let mut right_kids = Vec::new();
    let mut left_kids = Vec::new();
    for (i, kid) in top_kids.into_iter().enumerate() {
        if i % 2 == 0 {
            right_kids.push(kid);
        } else {
            left_kids.push(kid);
        }
    }

    fn count_leaves(id: usize, children: &[Vec<usize>]) -> usize {
        if children[id].is_empty() {
            1
        } else {
            children[id].iter().map(|&c| count_leaves(c, children)).sum()
        }
    }

    fn place_side(
        ids: &[usize],
        dir: f32,
        y0: f32,
        y1: f32,
        children: &[Vec<usize>],
        nodes: &mut [MindMapNode],
        depth_lvl: usize,
    ) {
        let total: usize = ids.iter().map(|&id| count_leaves(id, children)).sum();
        if total == 0 {
            return;
        }
        let mut cur_y = y0;
        let span = y1 - y0;
        let x_step = match depth_lvl {
            1 => 0.19,
            2 => 0.37,
            _ => 0.46,
        };
        let x = (0.5 + dir * x_step).clamp(0.08, 0.92);
        for &id in ids {
            let w = count_leaves(id, children) as f32 / total as f32;
            let seg_end = cur_y + span * w;
            nodes[id].x = x;
            nodes[id].y = ((cur_y + seg_end) * 0.5).clamp(0.10, 0.90);
            if !children[id].is_empty() {
                place_side(
                    &children[id],
                    dir,
                    cur_y + 0.01,
                    seg_end - 0.01,
                    children,
                    nodes,
                    depth_lvl + 1,
                );
            }
            cur_y = seg_end;
        }
    }

    place_side(&right_kids, 1.0, 0.12, 0.88, &children, &mut nodes, 1);
    place_side(&left_kids, -1.0, 0.12, 0.88, &children, &mut nodes, 1);

    MindMapLayout { nodes, edges }
}
