//! Yank/delete/change/paste, insert sessions, and insert-mode editing.

use super::*;
use crate::buffer::InsertTx;

impl Editor {
    pub(super) fn selection_is_linewise(&self, sel: Selection) -> bool {
        let start = sel.start();
        let end = sel.end();
        let doc = &self.buf().doc;
        start.col == 0 && end.col == doc.line_len(end.line)
    }

    pub(super) fn copy_selections_to_register(&mut self, name: char) {
        let sels = self.buf().selections.clone();
        let linewise = sels.iter().all(|s| self.selection_is_linewise(*s));
        let mut parts: Vec<String> = sels.iter().map(|s| self.buf().selection_text(*s)).collect();
        if linewise {
            for p in &mut parts {
                if !p.ends_with('\n') {
                    p.push('\n');
                }
            }
        }
        let text = if linewise {
            parts.join("")
        } else {
            parts.join("\n")
        };
        let count = sels.len();
        self.set_register(name, text.clone(), linewise);
        let what = if name == '+' { "clipboard" } else { "register" };
        let nchars = text.chars().count();
        self.set_message(format!(
            "Yanked {nchars} char{} to {what} ({} selection{})",
            if nchars == 1 { "" } else { "s" },
            count,
            if count == 1 { "" } else { "s" }
        ));
    }

    // ---- yank / delete / change / paste --------------------------------

    pub(super) fn yank_selections(&mut self) {
        self.copy_selections_to_register(self.active_register);
    }

    pub(super) fn delete_selections_impl(&mut self, yank: bool) {
        let before = self.buf().snapshot();
        let sels = self.buf().selections.clone();
        let linewise = sels.iter().all(|s| self.selection_is_linewise(*s));
        let mut parts: Vec<String> = sels.iter().map(|s| self.buf().selection_text(*s)).collect();
        if linewise {
            for p in &mut parts {
                if !p.ends_with('\n') {
                    p.push('\n');
                }
            }
        }
        let text = if linewise {
            parts.join("")
        } else {
            parts.join("\n")
        };
        let ranges: Vec<(usize, usize)> = self
            .buf()
            .selections
            .iter()
            .filter_map(|s| self.buf().flat_range(*s))
            .collect();
        if ranges.is_empty() {
            return;
        }
        self.buf_mut().delete_selections();
        if yank {
            self.set_register(self.active_register, text, linewise);
        }
        self.mode = Mode::Normal;
        self.buf_mut().commit(before);
        let last = self.buf().cursor();
        self.buf_mut().doc.last_modified = Some(last);
        self.scroll_follow = true;
    }

    pub(super) fn change_selections_impl(&mut self, yank: bool) {
        let before = self.buf().snapshot();
        let sels = self.buf().selections.clone();
        let linewise = sels.iter().all(|s| self.selection_is_linewise(*s));
        let mut parts: Vec<String> = sels.iter().map(|s| self.buf().selection_text(*s)).collect();
        if linewise {
            for p in &mut parts {
                if !p.ends_with('\n') {
                    p.push('\n');
                }
            }
        }
        let text = if linewise {
            parts.join("")
        } else {
            parts.join("\n")
        };
        let ranges: Vec<(usize, usize)> = self
            .buf()
            .selections
            .iter()
            .filter_map(|s| self.buf().flat_range(*s))
            .collect();
        if ranges.is_empty() {
            // Nothing selected: behave like i.
            self.enter_insert_before();
            return;
        }
        self.buf_mut().delete_selections();
        if yank {
            self.set_register(self.active_register, text, linewise);
        }
        // A change (delete + insert) is one undo step: the deletion is kept
        // open as the insert transaction's "before" state until insert mode is
        // left (or a checkpoint is committed).
        self.buf_mut().insert_tx = Some(InsertTx {
            before,
            record: String::new(),
        });
        self.insert_append = false;
        self.insert_typed = false;
        self.mode = Mode::Insert;
        self.scroll_follow = true;
    }

    /// Insert several texts at ascending flat offsets and select the inserted
    /// text for each one. Empty edits are ignored.
    pub(super) fn apply_inserts_selecting(&mut self, edits: Vec<(usize, String)>) -> bool {
        let mut edits: Vec<(usize, String)> =
            edits.into_iter().filter(|(_, t)| !t.is_empty()).collect();
        if edits.is_empty() {
            return false;
        }
        edits.sort_by_key(|(off, _)| *off);
        // Deduplicate identical insertion points.
        let mut deduped: Vec<(usize, String)> = Vec::new();
        for (off, text) in edits {
            if let Some(last) = deduped.last_mut() {
                if last.0 == off {
                    last.1.push_str(&text);
                    continue;
                }
            }
            deduped.push((off, text));
        }
        let flat_len = self.buf().doc.flat_len();
        let mut ranges: Vec<(usize, usize, bool)> = Vec::new(); // (start, len, had_text)
        let mut shift = 0usize;
        for (off, text) in &deduped {
            let off = (*off).min(flat_len);
            let len = Document::inserted_len(text);
            ranges.push((off + shift, len, len > 0));
            shift += len;
        }
        for (off, text) in deduped.iter().rev() {
            let off = (*off).min(self.buf().doc.flat_len());
            self.buf_mut().doc.insert_flat(off, text);
        }
        self.buf_mut().doc.modified = true;
        let doc = &self.buf().doc;
        let sels: Vec<Selection> = ranges
            .iter()
            .map(|&(start, len, had)| {
                if len == 0 || !had {
                    Selection::point(doc.flat_to_pos(start))
                } else {
                    Selection::new(doc.flat_to_pos(start), doc.flat_to_pos(start + len - 1))
                }
            })
            .collect();
        self.buf_mut().selections = sels;
        self.buf_mut().primary = 0;
        self.buf_mut().normalize();
        true
    }

    pub(super) fn paste_after(&mut self, before: bool) {
        let Some(reg) = self.get_register(self.active_register).cloned() else {
            self.set_error("Register is empty");
            return;
        };
        if reg.text.is_empty() && !reg.linewise {
            self.set_error("Register is empty");
            return;
        }
        let before_snap = self.buf().snapshot();
        let doc = &self.buf().doc;
        let flat_len = doc.flat_len();
        let last_line = doc.line_count().saturating_sub(1);
        let mut edits: Vec<(usize, String)> = Vec::new();
        if reg.linewise {
            if doc.lines.is_empty() {
                edits.push((0, reg.text.clone()));
            } else {
                for sel in &self.buf().selections {
                    if before {
                        let line = sel.start().line;
                        edits.push((doc.pos_to_flat(Pos::new(line, 0)), reg.text.clone()));
                    } else {
                        let target = sel.end().line + 1;
                        if target < doc.line_count() {
                            edits.push((doc.pos_to_flat(Pos::new(target, 0)), reg.text.clone()));
                        } else {
                            // Below the final line: append at EOF, adding a
                            // separating newline when the file has no trailing
                            // line break.
                            let prefix = if doc.line_len(last_line) > 0 {
                                "\n"
                            } else {
                                ""
                            };
                            edits.push((flat_len, format!("{prefix}{}", reg.text)));
                        }
                    }
                }
            }
        } else {
            for sel in &self.buf().selections {
                let off = if before {
                    doc.pos_to_flat(sel.start()).min(flat_len)
                } else {
                    match self.buf().flat_range(*sel) {
                        Some((_, e)) => (e + 1).min(flat_len),
                        None => flat_len,
                    }
                };
                edits.push((off, reg.text.clone()));
            }
        }
        if self.apply_inserts_selecting(edits) {
            self.buf_mut().commit(before_snap);
            let cursor = self.buf().primary();
            self.buf_mut().doc.last_modified = Some(cursor.head);
            self.mode = Mode::Normal;
            self.scroll_follow = true;
        }
    }

    pub(super) fn replace_with_register(&mut self) {
        let Some(reg) = self.get_register(self.active_register).cloned() else {
            self.set_error("Register is empty");
            return;
        };
        if reg.text.is_empty() {
            self.set_error("Register is empty");
            return;
        }
        let before_snap = self.buf().snapshot();
        let mut ranges: Vec<(usize, usize)> = self
            .buf()
            .selections
            .iter()
            .filter_map(|s| self.buf().flat_range(*s))
            .collect();
        ranges.sort_unstable();
        ranges.dedup();
        // After deleting the ranges, each one's start has moved left by the
        // total length of the earlier deleted ranges. Compute those final
        // insertion offsets before deleting, then let `apply_inserts_selecting`
        // apply the replacements and select them.
        let mut removed_before = 0usize;
        let mut edits: Vec<(usize, String)> = Vec::with_capacity(ranges.len());
        for &(s, e) in &ranges {
            edits.push((s.saturating_sub(removed_before), reg.text.clone()));
            removed_before += e.saturating_sub(s) + 1;
        }
        for &(s, e) in ranges.iter().rev() {
            let e = e.min(self.buf().doc.flat_len().saturating_sub(1));
            self.buf_mut().doc.delete_flat_range(s, e);
        }
        if self.apply_inserts_selecting(edits) {
            self.buf_mut().commit(before_snap);
            self.buf_mut().doc.last_modified = Some(self.buf().cursor());
        }
        self.mode = Mode::Normal;
        self.scroll_follow = true;
    }

    // ---- insert mode ----------------------------------------------------

    pub(super) fn insertion_offsets_for_before(&self) -> Vec<usize> {
        let flat_len = self.buf().doc.flat_len();
        self.buf()
            .selections
            .iter()
            .map(|s| self.buf().doc.pos_to_flat(s.start()).min(flat_len))
            .collect()
    }

    pub(super) fn insertion_offsets_for_after(&self) -> Vec<usize> {
        let flat_len = self.buf().doc.flat_len();
        self.buf()
            .selections
            .iter()
            .map(|s| match self.buf().flat_range(*s) {
                Some((_, e)) => (e + 1).min(flat_len),
                None => flat_len,
            })
            .collect()
    }

    pub(super) fn enter_insert_at_offsets(&mut self, offsets: Vec<usize>) {
        // Capture the pre-insert selection so undo returns there (rather than
        // to the collapsed insertion point).
        let before = self.buf().snapshot();
        let doc = &self.buf().doc;
        let mut positions: Vec<Pos> = offsets
            .into_iter()
            .map(|off| doc.flat_to_pos(off.min(doc.flat_len())))
            .collect();
        positions.sort();
        positions.dedup();
        self.buf_mut().selections = positions.into_iter().map(Selection::point).collect();
        self.buf_mut().primary = 0;
        self.buf_mut().normalize();
        self.buf_mut().insert_tx = Some(InsertTx {
            before,
            record: String::new(),
        });
        self.insert_append = false;
        self.insert_typed = false;
        self.mode = Mode::Insert;
        self.scroll_follow = true;
    }

    pub(super) fn enter_insert_before(&mut self) {
        let offsets = self.insertion_offsets_for_before();
        self.enter_insert_at_offsets(offsets);
    }

    pub(super) fn enter_insert_after(&mut self) {
        let offsets = self.insertion_offsets_for_after();
        self.enter_insert_at_offsets(offsets);
        self.insert_append = true;
    }

    pub(super) fn enter_insert_line_start(&mut self) {
        let offsets: Vec<usize> = self
            .buf()
            .selections
            .iter()
            .map(|s| {
                let line = s.head.line;
                self.buf().doc.pos_to_flat(Pos::new(line, 0))
            })
            .collect();
        self.enter_insert_at_offsets(offsets);
    }

    pub(super) fn enter_insert_line_end(&mut self) {
        let offsets: Vec<usize> = self
            .buf()
            .selections
            .iter()
            .map(|s| {
                let line = s.head.line;
                let len = self.buf().doc.line_len(line);
                self.buf().doc.pos_to_flat(Pos::new(line, len))
            })
            .collect();
        self.enter_insert_at_offsets(offsets);
        self.insert_append = true;
    }

    pub(super) fn open_line(&mut self, below: bool) {
        let before = self.buf().snapshot();
        let doc = &self.buf().doc;
        let flat_len = doc.flat_len();
        let mut offsets: Vec<usize> = self
            .buf()
            .selections
            .iter()
            .map(|s| {
                let line = if below { s.end().line } else { s.start().line };
                if below {
                    let len = doc.line_len(line);
                    doc.pos_to_flat(Pos::new(line, len)).min(flat_len)
                } else {
                    doc.pos_to_flat(Pos::new(line, 0)).min(flat_len)
                }
            })
            .collect();
        offsets.sort_unstable();
        offsets.dedup();
        // Insert newlines from the end so earlier offsets stay valid.
        for &off in offsets.iter().rev() {
            self.buf_mut().doc.insert_flat(off, "\n");
        }
        // Every insertion at or before a cursor shifts that cursor. For `o`
        // the cursor lands after its own newline (one extra), for `O` it lands
        // at the start of the new blank line (its own newline is at the
        // cursor offset).
        let doc = &self.buf().doc;
        let sels: Vec<Selection> = offsets
            .iter()
            .enumerate()
            .map(|(rank, &off)| {
                let cur = if below { off + rank + 1 } else { off + rank };
                Selection::point(doc.flat_to_pos(cur.min(doc.flat_len())))
            })
            .collect();
        self.buf_mut().selections = sels;
        self.buf_mut().primary = 0;
        self.buf_mut().normalize();
        self.buf_mut().doc.last_modified = Some(self.buf().cursor());
        // Opening a line is the first edit of a new insert session. The undo
        // entry is committed when insert mode is left, and `.` repeats it as
        // a newline insertion.
        self.buf_mut().insert_tx = Some(InsertTx {
            before,
            record: "\n".to_string(),
        });
        self.insert_append = false;
        self.insert_typed = false;
        self.mode = Mode::Insert;
        self.scroll_follow = true;
    }

    pub(super) fn insert_literal(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.buf_mut().ensure_insert_tx();
        self.buf_mut().insert_at_cursors(text);
        self.buf_mut().record_insert(text);
        self.insert_typed = true;
        let cursor = self.buf().cursor();
        self.buf_mut().doc.last_modified = Some(cursor);
        self.scroll_follow = true;
    }

    pub(super) fn insert_backspace(&mut self) {
        let flat_len = self.buf().doc.flat_len();
        if flat_len == 0 {
            return;
        }
        let (cursors, ranges): (Vec<usize>, Vec<(usize, usize)>) = {
            let doc = &self.buf().doc;
            let cursors: Vec<usize> = self
                .buf()
                .selections
                .iter()
                .map(|s| doc.pos_to_flat(s.head).min(flat_len))
                .collect();
            let ranges = cursors
                .iter()
                .filter(|&&o| o > 0)
                .map(|&o| (o - 1, o - 1))
                .collect();
            (cursors, ranges)
        };
        if ranges.is_empty() {
            return;
        }
        self.buf_mut().ensure_insert_tx();
        self.delete_ranges_for_cursors(ranges, &cursors);
    }

    pub(super) fn insert_delete_forward(&mut self) {
        let flat_len = self.buf().doc.flat_len();
        let (cursors, ranges): (Vec<usize>, Vec<(usize, usize)>) = {
            let doc = &self.buf().doc;
            let cursors: Vec<usize> = self
                .buf()
                .selections
                .iter()
                .map(|s| doc.pos_to_flat(s.head).min(flat_len))
                .collect();
            let ranges = cursors
                .iter()
                .filter(|&&o| o < flat_len)
                .map(|&o| (o, o))
                .collect();
            (cursors, ranges)
        };
        if ranges.is_empty() {
            return;
        }
        self.buf_mut().ensure_insert_tx();
        self.delete_ranges_for_cursors(ranges, &cursors);
    }

    pub(super) fn insert_kill_to_line_start(&mut self) {
        let (cursors, ranges): (Vec<usize>, Vec<(usize, usize)>) = {
            let doc = &self.buf().doc;
            let flat_len = doc.flat_len();
            let mut cursors = Vec::new();
            let mut ranges = Vec::new();
            for s in &self.buf().selections {
                let off = doc.pos_to_flat(s.head).min(flat_len);
                let start = doc.pos_to_flat(Pos::new(s.head.line, 0)).min(off);
                if off > start {
                    cursors.push(start);
                    ranges.push((start, off - 1));
                } else {
                    // No-op cursor (already at line start): keep it.
                    cursors.push(off);
                }
            }
            (cursors, ranges)
        };
        if ranges.is_empty() {
            return;
        }
        self.buf_mut().ensure_insert_tx();
        self.delete_ranges_for_cursors(ranges, &cursors);
    }

    pub(super) fn insert_kill_to_line_end(&mut self) {
        let (cursors, ranges): (Vec<usize>, Vec<(usize, usize)>) = {
            let doc = &self.buf().doc;
            let flat_len = doc.flat_len();
            let mut cursors = Vec::new();
            let mut ranges = Vec::new();
            for s in &self.buf().selections {
                let off = doc.pos_to_flat(s.head).min(flat_len);
                let line_len = doc.line_len(s.head.line);
                let eol = doc
                    .pos_to_flat(Pos::new(s.head.line, line_len))
                    .min(flat_len);
                cursors.push(off);
                if eol > off {
                    ranges.push((off, eol - 1));
                }
            }
            (cursors, ranges)
        };
        if ranges.is_empty() {
            return;
        }
        self.buf_mut().ensure_insert_tx();
        self.delete_ranges_for_cursors(ranges, &cursors);
    }

    pub(super) fn insert_delete_word_backward(&mut self) {
        let (cursors, ranges): (Vec<usize>, Vec<(usize, usize)>) = {
            let flat = self.buf().doc.flat_chars();
            let flat_len = flat.len();
            let mut cursors = Vec::new();
            let mut ranges = Vec::new();
            for s in &self.buf().selections {
                let off = self.buf().doc.pos_to_flat(s.head).min(flat_len);
                if off == 0 {
                    cursors.push(0);
                    continue;
                }
                let mut i = off;
                while i > 0 && flat[i - 1].is_whitespace() {
                    i -= 1;
                }
                while i > 0 && !flat[i - 1].is_whitespace() {
                    i -= 1;
                }
                cursors.push(i);
                if i < off {
                    ranges.push((i, off - 1));
                }
            }
            (cursors, ranges)
        };
        if ranges.is_empty() {
            return;
        }
        self.buf_mut().ensure_insert_tx();
        self.delete_ranges_for_cursors(ranges, &cursors);
    }

    pub(super) fn insert_delete_word_forward(&mut self) {
        let (cursors, ranges): (Vec<usize>, Vec<(usize, usize)>) = {
            let flat = self.buf().doc.flat_chars();
            let flat_len = flat.len();
            let mut cursors = Vec::new();
            let mut ranges = Vec::new();
            for s in &self.buf().selections {
                let off = self.buf().doc.pos_to_flat(s.head).min(flat_len);
                cursors.push(off);
                if off >= flat_len {
                    continue;
                }
                let mut i = off;
                while i < flat_len && flat[i].is_whitespace() {
                    i += 1;
                }
                while i < flat_len && !flat[i].is_whitespace() {
                    i += 1;
                }
                if i > off {
                    ranges.push((off, i - 1));
                }
            }
            (cursors, ranges)
        };
        if ranges.is_empty() {
            return;
        }
        self.buf_mut().ensure_insert_tx();
        self.delete_ranges_for_cursors(ranges, &cursors);
    }

    /// Delete inclusive flat ranges and reposition every insert cursor,
    /// including cursors whose own deletion was a no-op (for example Backspace
    /// at offset 0 next to another cursor in the middle of the buffer).
    ///
    /// `cursors` holds each cursor's desired flat position in the *original*
    /// document (usually the start of its deleted range). A cursor's final
    /// position is that offset minus the number of deleted characters that lay
    /// strictly before it.
    pub(super) fn delete_ranges_for_cursors(
        &mut self,
        mut ranges: Vec<(usize, usize)>,
        cursors: &[usize],
    ) -> bool {
        let flat_len = self.buf().doc.flat_len();
        ranges.retain(|&(s, e)| s < flat_len && s <= e);
        if ranges.is_empty() {
            return false;
        }
        for (s, e) in &mut ranges {
            *s = (*s).min(flat_len.saturating_sub(1));
            *e = (*e).min(flat_len.saturating_sub(1));
        }
        ranges.sort_unstable();
        // Merge overlapping and adjacent ranges so no character is counted or
        // deleted twice.
        let mut merged: Vec<(usize, usize)> = Vec::new();
        for (s, e) in ranges {
            if let Some(last) = merged.last_mut() {
                if s <= last.1 + 1 {
                    last.1 = last.1.max(e);
                    continue;
                }
            }
            merged.push((s, e));
        }
        let count_before = |c: usize| -> usize {
            merged
                .iter()
                .map(|&(s, e)| if c > s { (e + 1).min(c) - s } else { 0 })
                .sum()
        };
        let final_offsets: Vec<usize> = cursors
            .iter()
            .map(|&c| {
                let c = c.min(flat_len);
                c.saturating_sub(count_before(c))
            })
            .collect();
        for &(s, e) in merged.iter().rev() {
            self.buf_mut().doc.delete_flat_range(s, e);
        }
        let doc = &self.buf().doc;
        let sels: Vec<Selection> = final_offsets
            .into_iter()
            .map(|off| Selection::point(doc.flat_to_pos(off.min(doc.flat_len()))))
            .collect();
        self.buf_mut().selections = sels;
        self.buf_mut().primary = 0;
        self.buf_mut().normalize();
        let cursor = self.buf().cursor();
        self.buf_mut().doc.last_modified = Some(cursor);
        true
    }

    pub(super) fn move_insert_cursors(&mut self, f: impl Fn(&Document, Pos) -> Pos) {
        let updates: Vec<Selection> = {
            let doc = &self.buf().doc;
            self.buf()
                .selections
                .iter()
                .map(|s| Selection::point(f(doc, s.head)))
                .collect()
        };
        self.buf_mut().selections = updates;
        self.buf_mut().normalize();
        self.scroll_follow = true;
    }

    pub(super) fn leave_insert(&mut self) {
        let back_up = self.insert_append || self.insert_typed;
        self.insert_append = false;
        self.insert_typed = false;
        // Move the live cursor into its Normal-mode resting place first; the
        // insert transaction's redo snapshot records the state as it is now.
        if back_up {
            let doc = &self.buf().doc;
            let updates: Vec<Selection> = self
                .buf()
                .selections
                .iter()
                .map(|s| {
                    let mut p = doc.clamp_pos(s.head);
                    if p.col > 0 {
                        p.col -= 1;
                    }
                    Selection::point(p)
                })
                .collect();
            self.buf_mut().selections = updates;
        }
        self.buf_mut().finish_insert_tx();
        self.buf_mut().primary = 0;
        self.buf_mut().normalize();
        self.mode = Mode::Normal;
        self.scroll_follow = true;
    }

    // ---- undo / repeat --------------------------------------------------

    pub(super) fn undo(&mut self) {
        if self.buf_mut().undo() {
            self.mode = Mode::Normal;
            self.scroll_follow = true;
            self.set_message("Undo");
        } else {
            self.set_message("Already at oldest change");
        }
    }

    pub(super) fn redo(&mut self) {
        if self.buf_mut().redo() {
            self.mode = Mode::Normal;
            self.scroll_follow = true;
            self.set_message("Redo");
        } else {
            self.set_message("Already at newest change");
        }
    }

    pub(super) fn repeat_last_insert(&mut self) {
        let Some(text) = self.buf().last_insert.clone() else {
            self.set_message("No previous insert to repeat");
            return;
        };
        if text.is_empty() {
            return;
        }
        let before_snap = self.buf().snapshot();
        let flat_len = self.buf().doc.flat_len();
        let edits: Vec<(usize, String)> = self
            .buf()
            .selections
            .iter()
            .map(|s| {
                (
                    self.buf().doc.pos_to_flat(s.head).min(flat_len),
                    text.clone(),
                )
            })
            .collect();
        if self.apply_inserts_selecting(edits) {
            self.buf_mut().commit(before_snap);
            let last = self.buf().cursor();
            self.buf_mut().doc.last_modified = Some(last);
        }
        self.mode = Mode::Normal;
        self.scroll_follow = true;
    }
}
