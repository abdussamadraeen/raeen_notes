use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::text_engine::TextEngine;

pub const DEFAULT_MAX_NODES: usize = 512;
const COALESCE_WINDOW_MS: u64 = 1500;

#[derive(Clone, Debug)]
pub struct HistoryNode {
    pub id: u64,
    pub parent: Option<u64>,
    pub children: Vec<u64>,
    pub snapshot: TextEngine,
    pub cursor: usize,
    pub anchor: usize,
    pub timestamp_ms: u64,
    pub label: String,
    pub saved: bool,
    coalesce_kind: CoalesceKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoalesceKind {
    None,
    TypingWord,
    Deleting,
}

/// Non-destructive branching undo/redo tree backed by O(1) `Arc` snapshots of
/// `TextEngine`. Undoing and typing creates a new branch instead of erasing
/// prior work.
#[derive(Clone, Debug)]
pub struct HistoryTree {
    nodes: HashMap<u64, HistoryNode>,
    order: Vec<u64>,
    root_id: u64,
    current_id: u64,
    next_id: u64,
    max_nodes: usize,
    saved_id: Option<u64>,
}

impl HistoryTree {
    pub fn new(initial: TextEngine, cursor: usize) -> Self {
        let now = now_ms();
        let root = HistoryNode {
            id: 0,
            parent: None,
            children: Vec::new(),
            snapshot: initial,
            cursor,
            anchor: cursor,
            timestamp_ms: now,
            label: "Open".to_owned(),
            saved: true,
            coalesce_kind: CoalesceKind::None,
        };
        let mut nodes = HashMap::new();
        nodes.insert(0, root);
        Self {
            nodes,
            order: vec![0],
            root_id: 0,
            current_id: 0,
            next_id: 1,
            max_nodes: DEFAULT_MAX_NODES,
            saved_id: Some(0),
        }
    }

    pub fn with_max_nodes(mut self, max_nodes: usize) -> Self {
        self.max_nodes = max_nodes.max(4);
        self
    }

    #[inline]
    pub fn current_id(&self) -> u64 {
        self.current_id
    }

    #[inline]
    pub fn root_id(&self) -> u64 {
        self.root_id
    }

    #[inline]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    #[inline]
    pub fn saved_id(&self) -> Option<u64> {
        self.saved_id
    }

    #[inline]
    pub fn is_dirty(&self) -> bool {
        self.saved_id != Some(self.current_id)
    }

    pub fn get(&self, id: u64) -> Option<&HistoryNode> {
        self.nodes.get(&id)
    }

    pub fn current(&self) -> &HistoryNode {
        &self.nodes[&self.current_id]
    }

    /// Records a new state, coalescing rapid word typing or consecutive deletes
    /// when safe (no children, not marked saved, within time window).
    pub fn record(
        &mut self,
        snapshot: TextEngine,
        cursor: usize,
        anchor: usize,
        label: impl Into<String>,
        coalesce_kind: CoalesceKind,
    ) -> u64 {
        let now = now_ms();
        let label = label.into();

        let can_coalesce = if coalesce_kind != CoalesceKind::None && self.current_id != self.root_id
        {
            if let Some(cur) = self.nodes.get(&self.current_id) {
                cur.children.is_empty()
                    && !cur.saved
                    && cur.coalesce_kind == coalesce_kind
                    && now.saturating_sub(cur.timestamp_ms) <= COALESCE_WINDOW_MS
            } else {
                false
            }
        } else {
            false
        };

        if can_coalesce {
            let cur = self.nodes.get_mut(&self.current_id).unwrap();
            cur.snapshot = snapshot;
            cur.cursor = cursor;
            cur.anchor = anchor;
            cur.timestamp_ms = now;
            return self.current_id;
        }

        let id = self.next_id;
        self.next_id += 1;
        let parent_id = self.current_id;
        if let Some(parent) = self.nodes.get_mut(&parent_id) {
            parent.children.push(id);
            // Once a branch forks, prevent mutating the parent in place.
            parent.coalesce_kind = CoalesceKind::None;
        }

        self.nodes.insert(
            id,
            HistoryNode {
                id,
                parent: Some(parent_id),
                children: Vec::new(),
                snapshot,
                cursor,
                anchor,
                timestamp_ms: now,
                label,
                saved: false,
                coalesce_kind,
            },
        );
        self.order.push(id);
        self.current_id = id;
        self.prune_if_needed();
        id
    }

    /// Marks the current node as saved (and clears the saved flag on the previous one).
    pub fn mark_saved(&mut self) {
        if let Some(prev) = self.saved_id.take() {
            if let Some(node) = self.nodes.get_mut(&prev) {
                node.saved = false;
            }
        }
        if let Some(cur) = self.nodes.get_mut(&self.current_id) {
            cur.saved = true;
            cur.coalesce_kind = CoalesceKind::None;
        }
        self.saved_id = Some(self.current_id);
    }

    /// Marks the entire tree unsaved (e.g. after replaying a dirty recovery log or in-memory unlock).
    pub fn mark_unsaved(&mut self) {
        if let Some(prev) = self.saved_id.take() {
            if let Some(node) = self.nodes.get_mut(&prev) {
                node.saved = false;
            }
        }
    }

    /// Breaks coalescing so the next keystroke starts a distinct history step.
    pub fn seal_current(&mut self) {
        if let Some(cur) = self.nodes.get_mut(&self.current_id) {
            cur.coalesce_kind = CoalesceKind::None;
        }
    }

    /// Moves to the parent node if any.
    pub fn undo(&mut self) -> Option<&HistoryNode> {
        let parent_id = self.nodes.get(&self.current_id)?.parent?;
        if let Some(cur) = self.nodes.get_mut(&self.current_id) {
            cur.coalesce_kind = CoalesceKind::None;
        }
        self.current_id = parent_id;
        self.nodes.get(&parent_id)
    }

    /// Moves to the most recent child branch if any.
    pub fn redo(&mut self) -> Option<&HistoryNode> {
        let child_id = *self.nodes.get(&self.current_id)?.children.last()?;
        self.current_id = child_id;
        self.nodes.get(&child_id)
    }

    /// Jumps directly to any preserved node ID across any branch.
    pub fn jump_to(&mut self, id: u64) -> Option<&HistoryNode> {
        if !self.nodes.contains_key(&id) {
            return None;
        }
        if let Some(cur) = self.nodes.get_mut(&self.current_id) {
            cur.coalesce_kind = CoalesceKind::None;
        }
        self.current_id = id;
        self.nodes.get(&id)
    }

    /// Replaces the current node's snapshot directly (e.g. after background lazy
    /// indexing finishes without altering undo history or dirty state).
    pub fn update_current_snapshot_silent(&mut self, snapshot: TextEngine) {
        if let Some(cur) = self.nodes.get_mut(&self.current_id) {
            cur.snapshot = snapshot;
        }
    }

    /// Resets the tree to a single root node (e.g. external reload).
    pub fn reset(&mut self, snapshot: TextEngine, cursor: usize, label: &str) {
        let now = now_ms();
        self.nodes.clear();
        self.order.clear();
        self.nodes.insert(
            0,
            HistoryNode {
                id: 0,
                parent: None,
                children: Vec::new(),
                snapshot,
                cursor,
                anchor: cursor,
                timestamp_ms: now,
                label: label.to_owned(),
                saved: true,
                coalesce_kind: CoalesceKind::None,
            },
        );
        self.order.push(0);
        self.root_id = 0;
        self.current_id = 0;
        self.next_id = 1;
        self.saved_id = Some(0);
    }

    /// Flattens the tree in depth-first order for display in the History drawer
    /// or `slate live history`. Returns `(node_id, depth, is_current, label, bytes, lines, saved, timestamp_ms)`.
    pub fn outline(&self) -> Vec<HistoryEntry> {
        let mut out = Vec::with_capacity(self.nodes.len());
        self.collect_outline(self.root_id, 0, &mut out);
        out
    }

    fn collect_outline(&self, id: u64, depth: usize, out: &mut Vec<HistoryEntry>) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        out.push(HistoryEntry {
            id: node.id,
            parent: node.parent,
            depth,
            is_current: node.id == self.current_id,
            saved: node.saved,
            label: node.label.clone(),
            bytes: node.snapshot.len_bytes(),
            lines: node.snapshot.line_count(),
            branches: node.children.len(),
            timestamp_ms: node.timestamp_ms,
        });
        for &child in node.children.iter().rev() {
            self.collect_outline(child, depth + 1, out);
        }
    }

    fn prune_if_needed(&mut self) {
        while self.nodes.len() > self.max_nodes {
            // Find the oldest non-root, non-current, non-saved leaf node to drop safely.
            let candidate = self.order.iter().copied().find(|&id| {
                id != self.root_id
                    && id != self.current_id
                    && self.saved_id != Some(id)
                    && self
                        .nodes
                        .get(&id)
                        .map(|n| n.children.is_empty())
                        .unwrap_or(false)
            });
            let Some(drop_id) = candidate else {
                // If all leaves are protected, collapse the root forward one step.
                if let Some(root) = self.nodes.get(&self.root_id) {
                    if root.children.len() == 1
                        && self.root_id != self.current_id
                        && self.saved_id != Some(self.root_id)
                    {
                        let old_root = self.root_id;
                        let new_root = root.children[0];
                        self.nodes.remove(&old_root);
                        self.order.retain(|&x| x != old_root);
                        if let Some(nr) = self.nodes.get_mut(&new_root) {
                            nr.parent = None;
                        }
                        self.root_id = new_root;
                        continue;
                    }
                }
                break;
            };
            if let Some(node) = self.nodes.remove(&drop_id) {
                if let Some(pid) = node.parent {
                    if let Some(parent) = self.nodes.get_mut(&pid) {
                        parent.children.retain(|&c| c != drop_id);
                    }
                }
            }
            self.order.retain(|&x| x != drop_id);
        }
    }
}

#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub id: u64,
    pub parent: Option<u64>,
    pub depth: usize,
    pub is_current: bool,
    pub saved: bool,
    pub label: String,
    pub bytes: usize,
    pub lines: usize,
    pub branches: usize,
    pub timestamp_ms: u64,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
