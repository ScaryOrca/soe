//! Motion/selection glue, text transforms, case, indentation, comments,
//! increment/decrement, and surrounds.

use super::*;
use crate::buffer::FindRepeat;
use crate::motions;

impl Editor {
    pub(super) fn repeat_last_motion(&mut self) {
        let Some(last) = self.buf().last_find else {
            self.set_message("No previous motion to repeat");
            return;
        };
        self.apply_find(last.ch, last.forward, last.till);
    }

    // ---- motion application --------------------------------------------

    /// Collapse-style motions (h/j/k/l, page, home/end, goto). Extend instead
    /// when `extend` is true.
    pub(super) fn apply_collapse_motion_extend(
        &mut self,
        extend: bool,
        f: impl Fn(&Document, Pos) -> Pos,
    ) {
        let updates: Vec<Selection> = {
            let doc = &self.buf().doc;
            self.buf()
                .selections
                .iter()
                .map(|s| {
                    let target = f(doc, s.head);
                    if extend {
                        Selection::new(s.anchor, target)
                    } else {
                        Selection::point(target)
                    }
                })
                .collect()
        };
        self.buf_mut().selections = updates;
        self.buf_mut().normalize();
        self.scroll_follow = true;
    }

    pub(super) fn apply_collapse_motion(&mut self, f: impl Fn(&Document, Pos) -> Pos) {
        let extend = self.is_select();
        self.apply_collapse_motion_extend(extend, f);
    }

    /// Vertical motion that remembers each cursor's desired display column for
    /// as long as the user keeps pressing vertical-motion keys.
    pub(super) fn apply_vertical_motion_extend(&mut self, delta: isize, extend: bool) {
        let (updates, goals) = {
            let doc = &self.buf().doc;
            let goals: Vec<usize> = match self.buf().vertical_goals.as_ref() {
                Some(g) if g.len() == self.buf().selections.len() => g.clone(),
                _ => self
                    .buf()
                    .selections
                    .iter()
                    .map(|s| motions::visual_col(doc, s.head))
                    .collect(),
            };
            let updates: Vec<Selection> = self
                .buf()
                .selections
                .iter()
                .zip(goals.iter())
                .map(|(s, &goal)| {
                    let target = motions::move_vertical_visual(doc, s.head, delta, goal);
                    if extend {
                        Selection::new(s.anchor, target)
                    } else {
                        Selection::point(target)
                    }
                })
                .collect();
            (updates, goals)
        };
        self.buf_mut().vertical_goals = Some(goals);
        self.buf_mut().selections = updates;
        self.buf_mut().normalize();
        self.scroll_follow = true;
    }

    pub(super) fn apply_vertical_motion(&mut self, delta: isize) {
        let extend = self.is_select();
        self.apply_vertical_motion_extend(delta, extend);
    }

    /// Word/find motions. In normal mode a fresh selection is made from each
    /// cursor; in select mode the existing anchor is kept. A failed motion
    /// (`None`) leaves the selection untouched.
    pub(super) fn apply_directional_motion(&mut self, f: impl Fn(&Document, Pos) -> Option<Pos>) {
        let extend = self.is_select();
        let updates: Vec<Selection> = {
            let doc = &self.buf().doc;
            self.buf()
                .selections
                .iter()
                .map(|s| match f(doc, s.head) {
                    Some(target) => {
                        if extend {
                            Selection::new(s.anchor, target)
                        } else {
                            Selection::new(s.head, target)
                        }
                    }
                    None => *s,
                })
                .collect()
        };
        if updates != self.buf().selections {
            self.buf_mut().selections = updates;
            self.buf_mut().normalize();
            self.scroll_follow = true;
        }
    }

    pub(super) fn apply_word_motion(&mut self, kind: WordMotion) {
        let extend = self.is_select();
        let updates: Vec<Selection> = {
            let doc = &self.buf().doc;
            let flat_len = doc.flat_len();
            self.buf()
                .selections
                .iter()
                .map(|s| {
                    let long = matches!(
                        kind,
                        WordMotion::NextLongWord
                            | WordMotion::PrevLongWord
                            | WordMotion::LongWordEnd
                    );
                    let base =
                        match kind {
                            WordMotion::NextWord => motions::next_word_head(doc, s.head, false)
                                .map(|t| Selection::new(s.head, t)),
                            WordMotion::NextLongWord => motions::next_word_head(doc, s.head, true)
                                .map(|t| Selection::new(s.head, t)),
                            WordMotion::WordEnd => motions::word_end(doc, s.head, false)
                                .map(|t| Selection::new(s.head, t)),
                            WordMotion::LongWordEnd => motions::word_end(doc, s.head, true)
                                .map(|t| Selection::new(s.head, t)),
                            WordMotion::PrevWord => {
                                motions::prev_word_selection(doc, s.head, false)
                            }
                            WordMotion::PrevLongWord => {
                                motions::prev_word_selection(doc, s.head, true)
                            }
                        };

                    // In normal mode a second forward word motion starts on
                    // the next word rather than carrying the previous word's
                    // trailing whitespace into the new selection.
                    let forward = matches!(
                        kind,
                        WordMotion::NextWord
                            | WordMotion::NextLongWord
                            | WordMotion::WordEnd
                            | WordMotion::LongWordEnd
                    );
                    if !extend && forward && !s.is_cursor() && s.head >= s.anchor {
                        let head_flat = doc.pos_to_flat(s.head).min(flat_len);
                        let source = (head_flat + 1).min(flat_len);
                        let anchor_off = motions::skip_whitespace_forward(doc, source, long);
                        if anchor_off >= flat_len {
                            return *s;
                        }
                        let anchor_pos = doc.flat_to_pos(anchor_off);
                        let target = match kind {
                            WordMotion::WordEnd => motions::word_end(doc, anchor_pos, false),
                            WordMotion::LongWordEnd => motions::word_end(doc, anchor_pos, true),
                            _ => motions::next_word_head(doc, anchor_pos, long),
                        };
                        return match target {
                            Some(t) => Selection::new(anchor_pos, t),
                            None => *s,
                        };
                    }

                    match base {
                        Some(sel) => {
                            if extend {
                                Selection::new(s.anchor, sel.head)
                            } else {
                                sel
                            }
                        }
                        None => *s,
                    }
                })
                .collect()
        };
        if updates != self.buf().selections {
            self.buf_mut().selections = updates;
            self.buf_mut().normalize();
            self.scroll_follow = true;
        }
    }

    pub(super) fn apply_find(&mut self, ch: char, forward: bool, till: bool) {
        self.buf_mut().last_find = Some(FindRepeat { ch, forward, till });
        self.apply_directional_motion(|doc, pos| motions::find_char(doc, pos, ch, forward, till));
    }

    pub(super) fn apply_goto_target(&mut self, target: Pos, extend: bool) {
        let target = self.buf().doc.clamp_pos(target);
        self.apply_collapse_motion_extend(extend, |_, _| target);
    }

    pub(super) fn pagination_delta(&self, forward: bool, half: bool) -> isize {
        let h = self.viewport_height.max(1);
        let n = if half { (h / 2).max(1) } else { h.max(1) };
        if forward {
            n as isize
        } else {
            -(n as isize)
        }
    }

    pub(super) fn scroll_view(&mut self, delta: isize, half: bool) {
        let h = self.viewport_height.max(1);
        let n = if half { (h / 2).max(1) } else { 1 };
        let cur = self.buf().scroll_top as isize;
        let max_top = self.buf().doc.line_count().saturating_sub(1) as isize;
        self.buf_mut().scroll_top = (cur + delta * n as isize).clamp(0, max_top) as usize;
        self.scroll_follow = false;
    }

    pub(super) fn page_motion(&mut self, forward: bool, half: bool) {
        let delta = self.pagination_delta(forward, half);
        self.apply_vertical_motion(delta);
    }

    // ---- selection manipulation ----------------------------------------

    pub(super) fn collapse_selections(&mut self) {
        for s in &mut self.buf_mut().selections {
            s.anchor = s.head;
        }
        self.scroll_follow = true;
    }

    pub(super) fn flip_selections(&mut self) {
        for s in &mut self.buf_mut().selections {
            std::mem::swap(&mut s.anchor, &mut s.head);
        }
    }

    pub(super) fn ensure_selections_forward(&mut self) {
        for s in &mut self.buf_mut().selections {
            let (start, end) = (s.start(), s.end());
            s.anchor = start;
            s.head = end;
        }
    }

    pub(super) fn merge_all_selections(&mut self) {
        let Some(first) = self.buf().selections.first().copied() else {
            return;
        };
        let mut start = first.start();
        let mut end = first.end();
        for s in &self.buf().selections {
            start = start.min(s.start());
            end = end.max(s.end());
        }
        self.buf_mut().set_single(Selection::new(start, end));
    }

    pub(super) fn merge_consecutive_selections(&mut self) {
        if self.buf().selections.len() <= 1 {
            return;
        }
        let mut sels = self.buf().selections.clone();
        sels.sort_by_key(|s| s.start());
        let doc = &self.buf().doc;
        let mut merged: Vec<Selection> = Vec::new();
        let mut cur_start = sels[0].start();
        let mut cur_end = sels[0].end();
        let mut cur_end_flat = doc.pos_to_flat(cur_end);
        for s in sels.into_iter().skip(1) {
            let s_start = s.start();
            let s_end = s.end();
            let s_start_flat = doc.pos_to_flat(s_start);
            if s_start_flat <= cur_end_flat + 1 {
                cur_end = cur_end.max(s_end);
                cur_end_flat = doc.pos_to_flat(cur_end);
            } else {
                merged.push(Selection::new(cur_start, cur_end));
                cur_start = s_start;
                cur_end = s_end;
                cur_end_flat = doc.pos_to_flat(cur_end);
            }
        }
        merged.push(Selection::new(cur_start, cur_end));
        self.buf_mut().selections = merged;
        self.buf_mut().normalize();
    }

    pub(super) fn keep_primary(&mut self) {
        let p = self.buf().primary;
        let sel = self.buf().selections[p];
        self.buf_mut().set_single(sel);
    }

    pub(super) fn remove_primary(&mut self) {
        if self.buf().selections.len() <= 1 {
            return;
        }
        let p = self.buf().primary;
        self.buf_mut().selections.remove(p);
        self.buf_mut().primary = p.min(self.buf().selections.len() - 1);
        self.buf_mut().normalize();
    }

    pub(super) fn rotate_selection(&mut self, forward: bool) {
        let n = self.buf().selections.len();
        if n <= 1 {
            return;
        }
        let p = self.buf().primary;
        self.buf_mut().primary = if forward {
            (p + 1) % n
        } else {
            (p + n - 1) % n
        };
        self.scroll_follow = true;
    }

    pub(super) fn select_all(&mut self) {
        let end = motions::last_line_end(&self.buf().doc);
        self.buf_mut()
            .set_single(Selection::new(Pos::new(0, 0), end));
    }

    pub(super) fn extend_line_below(&mut self) {
        let doc = &self.buf().doc;
        let extending_previous_x =
            self.buf().x_line_selections.as_ref() == Some(&self.buf().selections);
        let mut out = Vec::new();
        for s in &self.buf().selections {
            let start = s.start();
            let end = s.end();
            let line_len = doc.line_len(end.line);
            let is_line = start.col == 0 && end.col == line_len;
            // On a non-empty line a linewise selection is unambiguous. On an
            // empty line the cursor and a line selection share the same
            // positions, so only extend when this is an immediate repeated `x`
            // whose previous result is the current selection set.
            let already_linewise = is_line && (line_len > 0 || extending_previous_x);
            if already_linewise && end.line + 1 < doc.line_count() {
                let next = end.line + 1;
                out.push(Selection::new(start, Pos::new(next, doc.line_len(next))));
            } else {
                // Expand the whole existing selection to line bounds rather
                // than discarding everything outside the cursor's line.
                out.push(Selection::new(
                    Pos::new(start.line, 0),
                    Pos::new(end.line, doc.line_len(end.line)),
                ));
            }
        }
        self.buf_mut().selections = out;
        self.buf_mut().primary = 0;
        self.buf_mut().normalize();
        let result = self.buf().selections.clone();
        self.buf_mut().x_line_selections = Some(result);
        self.scroll_follow = true;
    }

    pub(super) fn extend_to_line_bounds(&mut self) {
        let doc = &self.buf().doc;
        let out: Vec<Selection> = self
            .buf()
            .selections
            .iter()
            .map(|s| {
                let start = s.start();
                let end = s.end();
                Selection::new(
                    Pos::new(start.line, 0),
                    Pos::new(end.line, doc.line_len(end.line)),
                )
            })
            .collect();
        self.buf_mut().selections = out;
        self.buf_mut().normalize();
        self.scroll_follow = true;
    }

    pub(super) fn copy_selection_on_adjacent_line(&mut self, down: bool) {
        let doc = &self.buf().doc;
        let mut additions = Vec::new();
        for s in &self.buf().selections {
            let new_line = if down {
                s.head.line + 1
            } else {
                s.head.line.checked_sub(1).unwrap_or(usize::MAX)
            };
            if new_line >= doc.line_count() {
                continue;
            }
            let len = doc.line_len(new_line);
            let anchor = Pos::new(new_line, s.anchor.col.min(len));
            let head = Pos::new(new_line, s.head.col.min(len));
            additions.push(Selection::new(anchor, head));
        }
        if additions.is_empty() {
            return;
        }
        self.buf_mut().selections.extend(additions);
        self.buf_mut().normalize();
        self.scroll_follow = true;
    }

    pub(super) fn split_selection_on_newlines(&mut self) {
        let doc = &self.buf().doc;
        let mut out = Vec::new();
        for s in &self.buf().selections {
            let start = s.start();
            let end = s.end();
            if start.line == end.line {
                out.push(Selection::new(start, end));
                continue;
            }
            for line in start.line..=end.line {
                let len = doc.line_len(line);
                let start_col = if line == start.line {
                    start.col.min(len)
                } else {
                    0
                };
                let end_col = if line == end.line {
                    end.col.min(len)
                } else {
                    len
                };
                out.push(Selection::new(
                    Pos::new(line, start_col),
                    Pos::new(line, end_col),
                ));
            }
        }
        self.buf_mut().selections = out;
        self.buf_mut().primary = self
            .buf()
            .primary
            .min(self.buf().selections.len().saturating_sub(1));
        self.buf_mut().normalize();
    }

    // ---- text-changing commands ----------------------------------------

    /// Replace each inclusive flat range with its corresponding replacement and
    /// select the replacement text. Ranges must be sorted ascending and
    /// non-overlapping.
    pub(super) fn replace_ranges_select(
        &mut self,
        ranges: &[(usize, usize)],
        replacements: &[String],
    ) -> bool {
        if ranges.is_empty() {
            return false;
        }
        // Ranges are ascending and non-overlapping. Each replacement shifts
        // every later range by (new length - old length), not by the full new
        // length; the old characters are gone.
        let mut delta: isize = 0;
        let mut new_ranges: Vec<(usize, usize)> = Vec::new();
        for (i, &(s, e)) in ranges.iter().enumerate() {
            let len = replacements
                .get(i)
                .map(|t| Document::inserted_len(t))
                .unwrap_or(0);
            let start = (s as isize + delta).max(0) as usize;
            new_ranges.push((start, len));
            let old_len = e.saturating_sub(s) + 1;
            delta += len as isize - old_len as isize;
        }
        for (i, &(s, e)) in ranges.iter().enumerate().rev() {
            let flat_len = self.buf().doc.flat_len();
            if flat_len == 0 || s >= flat_len {
                continue;
            }
            let e = e.min(flat_len - 1);
            if s <= e {
                self.buf_mut().doc.replace_flat_range(
                    s,
                    e,
                    replacements.get(i).map(String::as_str).unwrap_or(""),
                );
            }
        }
        self.buf_mut().doc.modified = true;
        let doc = &self.buf().doc;
        let sels: Vec<Selection> = new_ranges
            .into_iter()
            .map(|(start, len)| {
                if len == 0 {
                    Selection::point(doc.flat_to_pos(start.min(doc.flat_len())))
                } else {
                    Selection::new(
                        doc.flat_to_pos(start.min(doc.flat_len())),
                        doc.flat_to_pos((start + len - 1).min(doc.flat_len())),
                    )
                }
            })
            .collect();
        self.buf_mut().selections = sels;
        self.buf_mut().primary = 0;
        self.buf_mut().normalize();
        let cursor = self.buf().cursor();
        self.buf_mut().doc.last_modified = Some(cursor);
        true
    }

    pub(super) fn selected_ranges_ascending(&self) -> Vec<(usize, usize)> {
        let mut ranges: Vec<(usize, usize)> = self
            .buf()
            .selections
            .iter()
            .filter_map(|s| self.buf().flat_range(*s))
            .collect();
        ranges.sort_unstable();
        ranges.dedup();
        ranges
    }

    pub(super) fn selected_texts_for_ranges(&self, ranges: &[(usize, usize)]) -> Vec<String> {
        let flat = self.buf().doc.flat_chars();
        ranges
            .iter()
            .map(|&(s, e)| {
                if s >= flat.len() {
                    String::new()
                } else {
                    flat[s..=e.min(flat.len() - 1)].iter().collect()
                }
            })
            .collect()
    }

    pub(super) fn switch_case_impl(&mut self, kind: CaseKind) {
        let before = self.buf().snapshot();
        let ranges = self.selected_ranges_ascending();
        if ranges.is_empty() {
            return;
        }
        let texts = self.selected_texts_for_ranges(&ranges);
        let replacements: Vec<String> = texts
            .iter()
            .map(|t| {
                t.chars()
                    .map(|c| match kind {
                        CaseKind::Switch => {
                            if c.is_lowercase() {
                                c.to_uppercase().next().unwrap_or(c)
                            } else if c.is_uppercase() {
                                c.to_lowercase().next().unwrap_or(c)
                            } else {
                                c
                            }
                        }
                        CaseKind::Lower => c.to_lowercase().next().unwrap_or(c),
                        CaseKind::Upper => c.to_uppercase().next().unwrap_or(c),
                    })
                    .collect()
            })
            .collect();
        if replacements == texts {
            return;
        }
        self.replace_ranges_select(&ranges, &replacements);
        self.buf_mut().commit(before);
    }

    pub(super) fn replace_char_with(&mut self, ch: char) {
        let before = self.buf().snapshot();
        let ranges = self.selected_ranges_ascending();
        if ranges.is_empty() {
            return;
        }
        let texts = self.selected_texts_for_ranges(&ranges);
        let replacements: Vec<String> = texts
            .iter()
            .map(|t| {
                t.chars()
                    .map(|c| if c == '\n' { '\n' } else { ch })
                    .collect()
            })
            .collect();
        if replacements == texts {
            return;
        }
        // Replacement can contain newlines (Enter), so recompute the new
        // selection ranges instead of keeping the old line/column positions.
        if self.replace_ranges_select(&ranges, &replacements) {
            self.buf_mut().commit(before);
        }
        self.mode = Mode::Normal;
        self.scroll_follow = true;
    }

    pub(super) fn indent_selections(&mut self, indent: bool) {
        let before = self.buf().snapshot();
        let mut lines: Vec<usize> = Vec::new();
        for s in &self.buf().selections {
            for l in s.start().line..=s.end().line {
                if !lines.contains(&l) {
                    lines.push(l);
                }
            }
        }
        lines.sort_unstable();
        let indent_str = "    ";
        let mut removed_per_line: HashMap<usize, usize> = HashMap::new();
        let mut changed = false;
        if indent {
            for &line in &lines {
                let new_line = format!("{indent_str}{}", self.buf().doc.lines[line]);
                self.buf_mut().doc.replace_line(line, new_line);
                changed = true;
            }
        } else {
            for &line in &lines {
                let chars: Vec<char> = self.buf().doc.lines[line].chars().collect();
                let mut n = 0usize;
                if chars.first() == Some(&'\t') {
                    n = 1;
                } else {
                    while n < chars.len() && n < 4 && chars[n] == ' ' {
                        n += 1;
                    }
                }
                if n > 0 {
                    let rest: String = chars.into_iter().skip(n).collect();
                    self.buf_mut().doc.replace_line(line, rest);
                    removed_per_line.insert(line, n);
                    changed = true;
                }
            }
        }
        if !changed {
            return;
        }
        self.buf_mut().doc.modified = true;
        let adjust = |pos: Pos, _doc: &Document| -> Pos {
            if indent {
                if lines.contains(&pos.line) && pos.col > 0 {
                    Pos::new(pos.line, pos.col + 4)
                } else {
                    pos
                }
            } else {
                let removed = removed_per_line.get(&pos.line).copied().unwrap_or(0);
                Pos::new(pos.line, pos.col.saturating_sub(removed))
            }
        };
        let doc = &self.buf().doc;
        let sels: Vec<Selection> = self
            .buf()
            .selections
            .iter()
            .map(|s| Selection::new(adjust(s.anchor, doc), adjust(s.head, doc)))
            .collect();
        self.buf_mut().selections = sels;
        self.buf_mut().normalize();
        self.buf_mut().commit(before);
        let cursor = self.buf().cursor();
        self.buf_mut().doc.last_modified = Some(cursor);
    }

    pub(super) fn trim_selections(&mut self) {
        let before = self.buf().snapshot();
        let ranges = self.selected_ranges_ascending();
        if ranges.is_empty() {
            return;
        }
        let texts = self.selected_texts_for_ranges(&ranges);
        let replacements: Vec<String> = texts.iter().map(|t| t.trim().to_string()).collect();
        if replacements == texts {
            return;
        }
        self.replace_ranges_select(&ranges, &replacements);
        self.buf_mut().commit(before);
    }

    pub(super) fn join_selections(&mut self, always_space: bool) {
        let before = self.buf().snapshot();
        let flat = self.buf().doc.flat_chars();
        let mut ranges = self.selected_ranges_ascending();
        if ranges.is_empty() {
            return;
        }
        // A linewise selection ends on the newline. Joining it should pull in
        // the next line too (Helix's `x` followed by `J` joins with the line
        // below), otherwise the newline would simply vanish.
        for i in 0..ranges.len() {
            let (_, e) = ranges[i];
            if e < flat.len() && flat[e] == '\n' && e + 1 < flat.len() {
                let next_start = ranges.get(i + 1).map(|r| r.0).unwrap_or(flat.len());
                let mut ext = e + 1;
                while ext + 1 < flat.len() && flat[ext + 1] != '\n' && ext + 1 < next_start {
                    ext += 1;
                }
                if ext < next_start {
                    ranges[i].1 = ext;
                }
            }
        }
        let texts = self.selected_texts_for_ranges(&ranges);
        let mut replacements = Vec::new();
        let mut any = false;
        for text in &texts {
            if !text.contains('\n') {
                replacements.push(text.clone());
                continue;
            }
            any = true;
            let parts: Vec<&str> = text.split('\n').collect();
            let mut out = String::new();
            out.push_str(parts[0].trim_end());
            for part in parts.iter().skip(1) {
                let t = part.trim();
                if always_space {
                    if !out.ends_with(' ') {
                        out.push(' ');
                    }
                    out.push_str(t);
                } else if !t.is_empty() {
                    if !out.is_empty() && !out.ends_with(char::is_whitespace) {
                        out.push(' ');
                    }
                    out.push_str(t);
                }
            }
            replacements.push(out);
        }
        if !any {
            return;
        }
        self.replace_ranges_select(&ranges, &replacements);
        self.buf_mut().commit(before);
    }

    pub(super) fn increment_selections(&mut self, delta: i128) {
        let before = self.buf().snapshot();
        let flat = self.buf().doc.flat_chars();
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        let mut repls: Vec<String> = Vec::new();
        // Helix increments the selected text itself. A plain cursor is a
        // one-character selection, so only that character is considered; do
        // not look ahead for a number elsewhere on the line.
        for sel in self.buf().selections.clone() {
            let Some((s, e)) = self.buf().flat_range(sel) else {
                continue;
            };
            let e = e.min(flat.len().saturating_sub(1));
            if s > e {
                continue;
            }
            let selected: String = flat[s..=e].iter().collect();
            let Some(new_text) = increment_number(&selected, delta) else {
                continue;
            };
            let range = (s, e);
            // Two cursors producing the same range would edit it twice.
            if ranges.contains(&range) {
                continue;
            }
            ranges.push(range);
            repls.push(new_text);
        }
        if ranges.is_empty() {
            return;
        }
        self.replace_ranges_select(&ranges, &repls);
        self.buf_mut().commit(before);
    }

    pub(super) fn line_comment_prefix(&self) -> Option<&'static str> {
        let ext = self
            .buf()
            .doc
            .path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        match ext.as_deref() {
            Some("rs") | Some("js") | Some("jsx") | Some("ts") | Some("tsx") | Some("c")
            | Some("h") | Some("cc") | Some("cpp") | Some("cxx") | Some("hpp") | Some("java")
            | Some("kt") | Some("kts") | Some("go") | Some("swift") | Some("scala")
            | Some("cs") | Some("php") | Some("dart") | Some("zig") | Some("jsonc") => Some("//"),
            Some("py") | Some("pyi") | Some("sh") | Some("bash") | Some("zsh") | Some("fish")
            | Some("toml") | Some("yaml") | Some("yml") | Some("rb") | Some("pl") | Some("pm")
            | Some("r") | Some("mk") | Some("nix") | Some("ex") | Some("exs") | Some("cmake")
            | Some("dockerfile") | Some("tf") => Some("#"),
            Some("lua") | Some("sql") | Some("hs") | Some("elm") | Some("ada") => Some("--"),
            Some("vim") => Some("\""),
            Some("ini") | Some("cfg") | Some("conf") => Some(";"),
            _ => {
                let name = self
                    .buf()
                    .doc
                    .path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or("");
                match name {
                    "Makefile" | "makefile" | "Dockerfile" | "CMakeLists.txt" | "Justfile" => {
                        Some("#")
                    }
                    _ => None,
                }
            }
        }
    }

    pub(super) fn toggle_line_comments(&mut self) {
        let Some(prefix) = self.line_comment_prefix() else {
            self.set_error("No line-comment syntax is known for this file type");
            return;
        };
        let before = self.buf().snapshot();
        let mut lines: Vec<usize> = Vec::new();
        for s in &self.buf().selections {
            for l in s.start().line..=s.end().line {
                if !lines.contains(&l) {
                    lines.push(l);
                }
            }
        }
        lines.sort_unstable();
        let nonblank: Vec<usize> = lines
            .iter()
            .copied()
            .filter(|&l| !self.buf().doc.lines[l].trim().is_empty())
            .collect();
        if nonblank.is_empty() {
            return;
        }
        let is_commented = |line: &str| line.trim_start().starts_with(prefix);
        let all_commented = nonblank
            .iter()
            .all(|&l| is_commented(&self.buf().doc.lines[l]));
        let min_indent = nonblank
            .iter()
            .map(|&l| {
                self.buf().doc.lines[l]
                    .chars()
                    .take_while(|c| c.is_whitespace())
                    .count()
            })
            .min()
            .unwrap_or(0);
        let mut deltas: HashMap<usize, isize> = HashMap::new();
        let mut changed = false;
        for &line in &lines {
            let text = self.buf().doc.lines[line].to_string();
            if text.trim().is_empty() {
                continue;
            }
            if all_commented {
                let indent = text.chars().take_while(|c| c.is_whitespace()).count();
                let chars: Vec<char> = text.chars().collect();
                let after_prefix = indent + prefix.chars().count();
                let mut remove = prefix.chars().count();
                if chars.get(after_prefix) == Some(&' ') {
                    remove += 1;
                }
                let new: String = chars[..indent]
                    .iter()
                    .chain(chars[indent + remove..].iter())
                    .collect();
                self.buf_mut().doc.replace_line(line, new);
                deltas.insert(line, -(remove as isize));
                changed = true;
            } else {
                let chars: Vec<char> = text.chars().collect();
                let new: String = chars[..min_indent].iter().collect::<String>()
                    + prefix
                    + " "
                    + &chars[min_indent..].iter().collect::<String>();
                self.buf_mut().doc.replace_line(line, new);
                let add = prefix.chars().count() + 1;
                deltas.insert(line, add as isize);
                changed = true;
            }
        }
        if !changed {
            return;
        }
        self.buf_mut().doc.modified = true;
        let adjust = |pos: Pos| -> Pos {
            let Some(&delta) = deltas.get(&pos.line) else {
                return pos;
            };
            if all_commented {
                let indent = self.buf().doc.lines[pos.line]
                    .chars()
                    .take_while(|c| c.is_whitespace())
                    .count();
                let cutoff = indent + (-delta) as usize;
                let col = if pos.col >= cutoff {
                    pos.col - (-delta) as usize
                } else if pos.col > indent {
                    indent
                } else {
                    pos.col
                };
                Pos::new(pos.line, col)
            } else {
                let indent = min_indent.min(pos.col);
                if pos.col >= indent {
                    Pos::new(pos.line, (pos.col as isize + delta) as usize)
                } else {
                    pos
                }
            }
        };
        let sels: Vec<Selection> = self
            .buf()
            .selections
            .iter()
            .map(|s| Selection::new(adjust(s.anchor), adjust(s.head)))
            .collect();
        self.buf_mut().selections = sels;
        self.buf_mut().normalize();
        self.buf_mut().commit(before);
        let cursor = self.buf().cursor();
        self.buf_mut().doc.last_modified = Some(cursor);
    }

    // ---- surrounds and text objects ------------------------------------

    pub(super) fn surround_add(&mut self, ch: char) {
        let (open, close) = match ch {
            '(' | ')' => ("(", ")"),
            '[' | ']' => ("[", "]"),
            '{' | '}' => ("{", "}"),
            '<' | '>' => ("<", ">"),
            other => {
                let s = other.to_string();
                return self.surround_add_pair(&s, &s);
            }
        };
        self.surround_add_pair(open, close);
    }

    pub(super) fn surround_add_pair(&mut self, open: &str, close: &str) {
        let before = self.buf().snapshot();
        let mut ranges: Vec<(usize, usize)> = self
            .buf()
            .selections
            .iter()
            .filter_map(|s| self.buf().flat_range(*s))
            .collect();
        ranges.sort_unstable();
        ranges.dedup();
        let flat_len = self.buf().doc.flat_len();
        if ranges.is_empty() {
            return;
        }
        ranges.retain(|&(s, _)| s <= flat_len);
        // Apply from the back. Within one selection insert the closer first so
        // the opener's offset is unaffected.
        for &(s, e) in ranges.iter().rev() {
            self.buf_mut().doc.insert_flat(e + 1, close);
            self.buf_mut().doc.insert_flat(s, open);
        }
        let open_len = open.chars().count();
        let mut shift = 0usize;
        let doc = &self.buf().doc;
        let mut sels = Vec::new();
        for &(s, e) in &ranges {
            let start = s + shift + open_len;
            let end = e + shift + open_len;
            sels.push(Selection::new(
                doc.flat_to_pos(start.min(doc.flat_len())),
                doc.flat_to_pos(end.min(doc.flat_len())),
            ));
            shift += open_len + close.chars().count();
        }
        self.buf_mut().selections = sels;
        self.buf_mut().primary = 0;
        self.buf_mut().normalize();
        self.buf_mut().doc.modified = true;
        self.buf_mut().commit(before);
        self.mode = Mode::Normal;
        self.scroll_follow = true;
    }

    pub(super) fn surround_delete(&mut self, ch: char) {
        let (open, close) = match ch {
            '(' | ')' => ('(', ')'),
            '[' | ']' => ('[', ']'),
            '{' | '}' => ('{', '}'),
            '<' | '>' => ('<', '>'),
            '"' => ('"', '"'),
            '\'' => ('\'', '\''),
            '`' => ('`', '`'),
            _ => {
                self.set_message(format!("Unsupported surround character: {ch}"));
                return;
            }
        };
        let before = self.buf().snapshot();
        let flat = self.buf().doc.flat_chars();
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        let mut sels_src: Vec<Selection> = self.buf().selections.clone();
        sels_src.sort_by_key(|s| s.start());
        for sel in &sels_src {
            let Some((s, e)) = self.buf().flat_range(*sel) else {
                continue;
            };
            if s == 0 || e + 1 >= flat.len() {
                continue;
            }
            if flat[s - 1] == open && flat[e + 1] == close {
                pairs.push((s, e));
            }
        }
        if pairs.is_empty() {
            self.set_message(format!("No matching {open}{close} surround found"));
            self.mode = Mode::Normal;
            return;
        }
        let count_before = |s: usize, pairs: &[(usize, usize)]| -> usize {
            pairs.iter().filter(|&&(ps, _)| ps < s).count()
        };
        let new_sels: Vec<Selection> = pairs
            .iter()
            .map(|&(s, e)| {
                let before_count = count_before(s, &pairs);
                let shift = before_count * 2 + 1;
                let start = s.saturating_sub(shift);
                let end = e.saturating_sub(shift).max(start);
                Selection::new(
                    self.buf().doc.flat_to_pos(start),
                    self.buf().doc.flat_to_pos(end),
                )
            })
            .collect();
        for &(s, e) in pairs.iter().rev() {
            self.buf_mut().doc.delete_flat_range(e + 1, e + 1);
            self.buf_mut().doc.delete_flat_range(s - 1, s - 1);
        }
        self.buf_mut().selections = new_sels;
        self.buf_mut().primary = 0;
        self.buf_mut().normalize();
        self.buf_mut().doc.modified = true;
        self.buf_mut().commit(before);
        self.mode = Mode::Normal;
        self.scroll_follow = true;
    }

    pub(super) fn surround_replace(&mut self, from: char, to: char) {
        let pair = |c: char| -> Option<(char, char)> {
            match c {
                '(' | ')' => Some(('(', ')')),
                '[' | ']' => Some(('[', ']')),
                '{' | '}' => Some(('{', '}')),
                '<' | '>' => Some(('<', '>')),
                '"' => Some(('"', '"')),
                '\'' => Some(('\'', '\'')),
                '`' => Some(('`', '`')),
                _ => None,
            }
        };
        let Some((from_open, from_close)) = pair(from) else {
            self.set_message(format!("Unsupported surround character: {from}"));
            self.mode = Mode::Normal;
            return;
        };
        let Some((to_open, to_close)) = pair(to) else {
            self.set_message(format!("Unsupported surround character: {to}"));
            self.mode = Mode::Normal;
            return;
        };
        let before = self.buf().snapshot();
        let flat = self.buf().doc.flat_chars();
        let mut ranges: Vec<(usize, usize)> = self
            .buf()
            .selections
            .iter()
            .filter_map(|s| self.buf().flat_range(*s))
            .collect();
        ranges.sort_unstable();
        let mut changed = false;
        for &(s, e) in ranges.iter().rev() {
            if s == 0 || e + 1 >= flat.len() {
                continue;
            }
            if flat[s - 1] == from_open && flat[e + 1] == from_close {
                let len = self.buf().doc.flat_len();
                if e + 1 < len {
                    self.buf_mut()
                        .doc
                        .replace_flat_range(e + 1, e + 1, &to_close.to_string());
                }
                if s > 0 && s - 1 < self.buf().doc.flat_len() {
                    self.buf_mut()
                        .doc
                        .replace_flat_range(s - 1, s - 1, &to_open.to_string());
                }
                changed = true;
            }
        }
        if changed {
            self.buf_mut().commit(before);
        } else {
            self.set_message(format!(
                "No matching {from_open}{from_close} surround found"
            ));
        }
        self.mode = Mode::Normal;
        self.scroll_follow = true;
    }

    pub(super) fn apply_text_object(&mut self, around: bool, key: char) {
        let doc = &self.buf().doc;
        let next: Vec<Selection> = self
            .buf()
            .selections
            .iter()
            .map(|s| {
                let pos = s.head;
                match key {
                    'w' => motions::word_object(doc, pos, false, around),
                    'W' => motions::word_object(doc, pos, true, around),
                    'p' => motions::paragraph_object(doc, pos, around),
                    '(' | ')' | 'b' => motions::enclosing_pair(doc, pos, '(', around).unwrap_or(*s),
                    '[' | ']' => motions::enclosing_pair(doc, pos, '[', around).unwrap_or(*s),
                    '{' | '}' | 'B' => motions::enclosing_pair(doc, pos, '{', around).unwrap_or(*s),
                    '<' | '>' => motions::enclosing_pair(doc, pos, '<', around).unwrap_or(*s),
                    '"' | '\'' | '`' => {
                        motions::enclosing_pair(doc, pos, key, around).unwrap_or(*s)
                    }
                    _ => *s,
                }
            })
            .collect();
        self.buf_mut().selections = next;
        self.buf_mut().primary = 0;
        self.buf_mut().normalize();
        self.mode = Mode::Normal;
        self.scroll_follow = true;
    }

    // ---- search and regex prompts --------------------------------------
}

/// Increment a selected integer literal, Helix-style. Supported forms are
/// decimal (optionally negative), `0x` hex, `0o` octal and `0b` binary, with
/// optional interior `_` separators. Leading zeros and hex digit case are
/// preserved, and arithmetic saturates.
fn increment_number(selected: &str, delta: i128) -> Option<String> {
    if selected.is_empty() || selected.starts_with('_') || selected.ends_with('_') {
        return None;
    }
    let sep_rtl: Vec<usize> = selected
        .chars()
        .rev()
        .enumerate()
        .filter_map(|(i, c)| (c == '_').then_some(i))
        .collect();
    let sep_count = sep_rtl.len();
    let word: String = selected.chars().filter(|&c| c != '_').collect();
    let lower = word.to_ascii_lowercase();
    let (radix, prefix) = if lower.starts_with("0x") {
        (16u32, "0x")
    } else if lower.starts_with("0o") {
        (8u32, "0o")
    } else if lower.starts_with("0b") {
        (2u32, "0b")
    } else {
        (10u32, "")
    };

    let mut new_text = if radix == 10 {
        // `str::parse` accepts an optional sign and decimal digits only.
        let value: i128 = word.parse().ok()?;
        let new_value = value.saturating_add(delta);
        if new_value == value {
            return None;
        }
        let number_len = word.chars().count();
        let format_length = (match (value.is_negative(), new_value.is_negative()) {
            (true, false) => number_len.saturating_sub(1),
            (false, true) => number_len + 1,
            _ => number_len,
        })
        .saturating_sub(sep_count)
        .max(1);
        if word.starts_with('0') || word.starts_with("-0") {
            format!("{:0width$}", new_value, width = format_length)
        } else {
            format!("{new_value}")
        }
    } else {
        let number = &word[2..];
        let value = u128::from_str_radix(number, radix).ok()?;
        let new_value = if delta >= 0 {
            value.saturating_add(delta as u128)
        } else {
            value.saturating_sub(delta.unsigned_abs())
        };
        if new_value == value {
            return None;
        }
        let format_length = number.chars().count().saturating_sub(sep_count).max(1);
        let digits = match radix {
            16 => {
                let upper = number.chars().filter(|c| c.is_ascii_uppercase()).count();
                let lower_count = number.chars().filter(|c| c.is_ascii_lowercase()).count();
                if upper > lower_count {
                    format!("{:0width$X}", new_value, width = format_length)
                } else {
                    format!("{:0width$x}", new_value, width = format_length)
                }
            }
            8 => format!("{:0width$o}", new_value, width = format_length),
            2 => format!("{:0width$b}", new_value, width = format_length),
            _ => return None,
        };
        format!("{prefix}{digits}")
    };

    // Put separators back at the same positions from the right, and add more
    // if the number grew, mirroring Helix's integer increment.
    if !sep_rtl.is_empty() {
        for &rtl in &sep_rtl {
            if rtl < new_text.len() {
                let idx = new_text.len() - rtl;
                if idx > 0 {
                    new_text.insert(idx, '_');
                }
            }
        }
        if new_text.len() > selected.len() {
            let spacing = match sep_rtl.as_slice() {
                [.., b, a] => a - b - 1,
                _ => sep_rtl[0],
            };
            let prefix_len = if radix == 10 { 0 } else { 2 };
            if let Some(mut index) = new_text.find('_').filter(|_| spacing > 0) {
                while index > prefix_len && index - prefix_len > spacing {
                    index -= spacing;
                    new_text.insert(index, '_');
                }
            }
        }
    }
    Some(new_text)
}
