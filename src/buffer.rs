//! Per-buffer state: selections, undo history, scroll offsets and the open
//! insert transaction.

use crate::document::{lines_equal, Document, LineList, Pos};

/// An inclusive, directed selection. `head` is the cursor; `anchor` is the
/// other end. A single cursor has `anchor == head`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Pos,
    pub head: Pos,
}

impl Selection {
    pub fn point(pos: Pos) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }

    pub fn new(anchor: Pos, head: Pos) -> Self {
        Self { anchor, head }
    }

    pub fn start(&self) -> Pos {
        self.anchor.min(self.head)
    }

    pub fn end(&self) -> Pos {
        self.anchor.max(self.head)
    }

    pub fn is_cursor(&self) -> bool {
        self.anchor == self.head
    }

    pub fn contains(&self, pos: Pos) -> bool {
        self.start() <= pos && pos <= self.end()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub lines: LineList,
    pub modified: bool,
    pub selections: Vec<Selection>,
    pub primary: usize,
}

#[derive(Clone, Debug)]
pub struct UndoEntry {
    pub before: Snapshot,
    pub after: Snapshot,
}

/// State captured when an insert-mode session makes its first edit. The whole
/// session is committed as one undo step when insert mode is left.
#[derive(Clone, Debug)]
pub struct InsertTx {
    pub before: Snapshot,
    pub record: String,
}

#[derive(Clone, Debug)]
pub struct Buffer {
    pub doc: Document,
    pub selections: Vec<Selection>,
    pub primary: usize,
    pub scroll_top: usize,
    pub scroll_left: usize,
    /// Desired visual column for each selection while a run of vertical
    /// motions is in progress. Reset by any non-vertical key.
    pub vertical_goals: Option<Vec<usize>>,
    /// Exact selection set produced by the previous `x` press, used to tell an
    /// empty-line line-selection apart from a plain cursor for repeated `x`.
    pub x_line_selections: Option<Vec<Selection>>,
    pub undo_stack: Vec<UndoEntry>,
    pub redo_stack: Vec<UndoEntry>,
    pub insert_tx: Option<InsertTx>,
    /// Text typed during the last insert session, for `.`.
    pub last_insert: Option<String>,
    pub last_find: Option<FindRepeat>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindRepeat {
    pub ch: char,
    pub forward: bool,
    pub till: bool,
}

impl Buffer {
    pub fn new(doc: Document) -> Self {
        Self {
            doc,
            selections: vec![Selection::point(Pos::new(0, 0))],
            primary: 0,
            scroll_top: 0,
            scroll_left: 0,
            vertical_goals: None,
            x_line_selections: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            insert_tx: None,
            last_insert: None,
            last_find: None,
        }
    }

    pub fn primary(&self) -> Selection {
        self.selections
            .get(self.primary)
            .copied()
            .unwrap_or_else(|| Selection::point(Pos::new(0, 0)))
    }

    pub fn cursor(&self) -> Pos {
        self.primary().head
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            lines: self.doc.lines.clone(),
            modified: self.doc.modified,
            selections: self.selections.clone(),
            primary: self.primary,
        }
    }

    pub fn restore(&mut self, snap: Snapshot) {
        self.doc.lines = snap.lines;
        self.doc.modified = snap.modified;
        self.selections = snap.selections;
        self.primary = snap.primary.min(self.selections.len().saturating_sub(1));
        self.insert_tx = None;
        self.vertical_goals = None;
        self.x_line_selections = None;
        self.clamp_selections();
    }

    /// Clamp all selections to the document without sorting or merging.
    pub fn clamp_selections(&mut self) {
        if self.selections.is_empty() {
            self.selections.push(Selection::point(Pos::new(0, 0)));
        }
        for sel in &mut self.selections {
            sel.anchor = self.doc.clamp_pos(sel.anchor);
            sel.head = self.doc.clamp_pos(sel.head);
        }
        if self.primary >= self.selections.len() {
            self.primary = self.selections.len() - 1;
        }
    }

    /// Sort, merge overlapping selections and keep the primary selection on the
    /// same logical cursor.
    pub fn normalize(&mut self) {
        if self.selections.is_empty() {
            self.selections.push(Selection::point(Pos::new(0, 0)));
            self.primary = 0;
            return;
        }
        self.clamp_selections();
        let old_primary = self.primary();
        let old_head = old_primary.head;
        let old_start = old_primary.start();

        self.selections.sort_by_key(|s| (s.start(), s.end()));
        let mut merged: Vec<Selection> = Vec::with_capacity(self.selections.len());
        for sel in self.selections.drain(..) {
            if let Some(last) = merged.last_mut() {
                if sel.start() <= last.end() {
                    // Extend the existing merged range, preserving its
                    // direction (and therefore which end is the cursor).
                    let new_start = last.start().min(sel.start());
                    let new_end = last.end().max(sel.end());
                    if last.head >= last.anchor {
                        last.anchor = new_start;
                        last.head = new_end;
                    } else {
                        last.anchor = new_end;
                        last.head = new_start;
                    }
                    continue;
                }
            }
            merged.push(sel);
        }
        self.selections = merged;

        // Prefer a selection containing the old primary head, then the old
        // primary start, then the nearest selection by start position.
        if let Some((idx, _)) = self
            .selections
            .iter()
            .enumerate()
            .find(|(_, s)| s.contains(old_head))
        {
            self.primary = idx;
        } else if let Some((idx, _)) = self
            .selections
            .iter()
            .enumerate()
            .find(|(_, s)| s.contains(old_start))
        {
            self.primary = idx;
        } else {
            let mut best = 0;
            let mut best_dist = usize::MAX;
            for (i, s) in self.selections.iter().enumerate() {
                let d = if s.start() >= old_head {
                    s.start().line.abs_diff(old_head.line) + s.start().col.abs_diff(old_head.col)
                } else if s.end() < old_head {
                    old_head.line.abs_diff(s.end().line) + old_head.col.abs_diff(s.end().col)
                } else {
                    0
                };
                if d < best_dist {
                    best_dist = d;
                    best = i;
                }
            }
            self.primary = best;
        }
    }

    pub fn set_single(&mut self, sel: Selection) {
        let mut sel = sel;
        sel.anchor = self.doc.clamp_pos(sel.anchor);
        sel.head = self.doc.clamp_pos(sel.head);
        self.selections = vec![sel];
        self.primary = 0;
    }

    /// Replace state with one cursor at `pos`.
    pub fn set_cursor(&mut self, pos: Pos) {
        self.set_single(Selection::point(pos));
    }

    pub fn add_selection(&mut self, sel: Selection) {
        let mut sel = sel;
        sel.anchor = self.doc.clamp_pos(sel.anchor);
        sel.head = self.doc.clamp_pos(sel.head);
        self.selections.push(sel);
        self.primary = self.selections.len() - 1;
        self.normalize();
    }

    /// Inclusive flat range selected by `sel`, or `None` when the selection is
    /// only the virtual end-of-file position.
    pub fn flat_range(&self, sel: Selection) -> Option<(usize, usize)> {
        let len = self.doc.flat_len();
        if len == 0 {
            return None;
        }
        let start = self.doc.pos_to_flat(sel.start()).min(len);
        let end = self.doc.pos_to_flat(sel.end()).min(len);
        if start >= len {
            return None;
        }
        Some((start, end.min(len - 1).max(start)))
    }

    /// Text currently covered by a selection (newlines included).
    pub fn selection_text(&self, sel: Selection) -> String {
        match self.flat_range(sel) {
            Some((s, e)) => self.doc.flat_chars()[s..=e].iter().collect(),
            None => String::new(),
        }
    }

    pub fn primary_text(&self) -> String {
        self.selection_text(self.primary())
    }

    /// Insert text before every cursor (insert-mode semantics): each cursor
    /// ends up after the text it inserted.
    pub fn insert_at_cursors(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // Common case: one cursor. Edit only the affected line instead of
        // flattening and rebuilding the whole document.
        if self.selections.len() == 1 {
            let pos = self.doc.clamp_pos(self.selections[0].head);
            let normalized = Document::normalized_text(text);
            let ins_len = normalized.chars().count();
            let newlines = normalized.matches('\n').count();
            let new_pos = if newlines == 0 {
                Pos::new(pos.line, pos.col + ins_len)
            } else {
                let tail = normalized.rsplit('\n').next().unwrap_or("");
                Pos::new(pos.line + newlines, tail.chars().count())
            };
            self.doc.insert_at(pos, &normalized);
            self.selections[0] = Selection::point(new_pos);
            self.primary = 0;
            return;
        }
        let ins_len = Document::inserted_len(text);
        let mut offsets: Vec<usize> = self
            .selections
            .iter()
            .map(|s| self.doc.pos_to_flat(s.head).min(self.doc.flat_len()))
            .collect();
        offsets.sort_unstable();
        offsets.dedup();
        for &off in offsets.iter().rev() {
            self.doc.insert_flat(off, text);
        }
        // Offsets are ascending. Each insertion shifts every later cursor,
        // including the cursor's own offset (which ends up after the inserted
        // text), so cursor `i` moves by `(i + 1) * ins_len`.
        self.selections = offsets
            .iter()
            .enumerate()
            .map(|(i, &off)| {
                let pos = self.doc.flat_to_pos(off + ins_len * (i + 1));
                Selection::point(pos)
            })
            .collect();
        self.primary = self.primary.min(self.selections.len().saturating_sub(1));
        self.normalize();
    }

    /// Delete every selection and leave one cursor at each removed range's
    /// start. Returns the removed text (newline-joined for multi-selection).
    pub fn delete_selections(&mut self) -> String {
        let len = self.doc.flat_len();
        // Remember every cursor start in original coordinates, including
        // selections that cover only the virtual EOF position (these have no
        // deletion range but must survive as anchored cursors).
        let starts: Vec<usize> = self
            .selections
            .iter()
            .map(|s| self.doc.pos_to_flat(s.start()).min(len))
            .collect();
        let mut ranges: Vec<(usize, usize)> = self
            .selections
            .iter()
            .filter_map(|s| self.flat_range(*s))
            .collect();
        ranges.sort_unstable();
        ranges.dedup();
        if ranges.is_empty() {
            return String::new();
        }
        let flat = self.doc.flat_chars();
        let mut removed = Vec::with_capacity(ranges.len());
        for &(s, e) in &ranges {
            let e = e.min(flat.len().saturating_sub(1));
            if s <= e {
                removed.push(flat[s..=e].iter().collect::<String>());
            }
        }
        for &(s, e) in ranges.iter().rev() {
            let e = e.min(self.doc.flat_len().saturating_sub(1));
            self.doc.delete_flat_range(s, e);
        }
        let count_before = |c: usize| -> usize {
            ranges
                .iter()
                .map(|&(s, e)| if c > s { (e + 1).min(c) - s } else { 0 })
                .sum()
        };
        let flat_len = self.doc.flat_len();
        self.selections = starts
            .into_iter()
            .map(|c| {
                let c = c.min(len);
                let off = c.saturating_sub(count_before(c)).min(flat_len);
                Selection::point(self.doc.flat_to_pos(off))
            })
            .collect();
        self.primary = 0;
        self.normalize();
        removed.join("\n")
    }

    // ---- undo -----------------------------------------------------------

    /// Record an atomic edit. `before` must be a snapshot taken before the
    /// document was changed.
    pub fn commit(&mut self, before: Snapshot) {
        if !lines_equal(&before.lines, &self.doc.lines) {
            let after = self.snapshot();
            self.undo_stack.push(UndoEntry { before, after });
            self.redo_stack.clear();
            self.doc.modified = true;
        }
        self.clamp_selections();
    }

    /// Capture the insert transaction before its first effective edit.
    pub fn ensure_insert_tx(&mut self) {
        if self.insert_tx.is_none() {
            let mut before = self.snapshot();
            // The snapshot represents the document as it was at the first
            // edit; modified is carried so undo can restore the saved state.
            if lines_equal(&before.lines, &self.doc.lines) {
                before.modified = self.doc.modified;
            }
            self.insert_tx = Some(InsertTx {
                before,
                record: String::new(),
            });
        }
    }

    /// Remember literal text typed during insert mode for `.`.
    pub fn record_insert(&mut self, text: &str) {
        if let Some(tx) = self.insert_tx.as_mut() {
            tx.record.push_str(text);
        }
    }

    /// Recompute undo snapshots' modified flags after a successful save so
    /// that undoing/redoing to the saved text clears the modified marker.
    pub fn mark_saved(&mut self) {
        let saved = self.doc.lines.clone();
        for entry in self.undo_stack.iter_mut().chain(self.redo_stack.iter_mut()) {
            entry.before.modified = !lines_equal(&entry.before.lines, &saved);
            entry.after.modified = !lines_equal(&entry.after.lines, &saved);
        }
        if let Some(tx) = self.insert_tx.as_mut() {
            tx.before.modified = !lines_equal(&tx.before.lines, &saved);
        }
        self.doc.modified = false;
    }

    /// Push an insert transaction onto the undo stack. `after` is the state to
    /// restore on redo (for Escape it has the normal-mode cursor already).
    fn push_insert_tx(&mut self, tx: InsertTx, after: Snapshot) {
        if !tx.record.is_empty() {
            self.last_insert = Some(tx.record);
        }
        if !lines_equal(&tx.before.lines, &self.doc.lines) {
            self.undo_stack.push(UndoEntry {
                before: tx.before,
                after,
            });
            self.redo_stack.clear();
            self.doc.modified = true;
        }
    }

    /// End the current insert transaction using the state as it stands. Called
    /// after the cursor has been adjusted for Normal mode on Escape.
    pub fn finish_insert_tx(&mut self) {
        if let Some(tx) = self.insert_tx.take() {
            let after = self.snapshot();
            self.push_insert_tx(tx, after);
        }
    }

    /// Commit an undo checkpoint while staying in Insert mode. The recorded
    /// redo state uses a Normal-mode cursor (one column left where possible)
    /// without moving the live insertion cursor.
    pub fn checkpoint_insert_tx(&mut self, back_up_cursor: bool) {
        if let Some(tx) = self.insert_tx.take() {
            let mut after = self.snapshot();
            if back_up_cursor {
                for sel in &mut after.selections {
                    if sel.head.col > 0 {
                        sel.head.col -= 1;
                    }
                    sel.anchor = sel.head;
                }
            }
            self.push_insert_tx(tx, after);
        }
    }

    pub fn undo(&mut self) -> bool {
        self.finish_insert_tx();
        if let Some(entry) = self.undo_stack.pop() {
            let restore = entry.before.clone();
            self.redo_stack.push(entry);
            self.restore(restore);
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        self.finish_insert_tx();
        if let Some(entry) = self.redo_stack.pop() {
            let restore = entry.after.clone();
            self.undo_stack.push(entry);
            self.restore(restore);
            true
        } else {
            false
        }
    }
}
