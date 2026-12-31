//! Regex search, regex selection prompts, and go-to-word labels.

use super::*;
use regex::Regex;

impl Editor {
    /// Convert regex matches over the flat document into inclusive flat char
    /// ranges.
    pub(super) fn regex_matches_flat(
        &self,
        pattern: &str,
    ) -> Result<Vec<(usize, usize)>, regex::Error> {
        let re = Regex::new(pattern)?;
        let flat_str = self.buf().doc.flat_text();
        let mut byte_to_char = vec![0usize; flat_str.len() + 1];
        let mut ci = 0usize;
        for (bi, ch) in flat_str.char_indices() {
            for slot in byte_to_char.iter_mut().skip(bi).take(ch.len_utf8()) {
                *slot = ci;
            }
            ci += 1;
        }
        byte_to_char[flat_str.len()] = ci;
        let mut out = Vec::new();
        for m in re.find_iter(&flat_str) {
            let s = byte_to_char[m.start()];
            let e_ex = byte_to_char[m.end()];
            let e = if e_ex > s { e_ex - 1 } else { s };
            out.push((s, e));
        }
        Ok(out)
    }

    pub(super) fn apply_search_match(&mut self, range: (usize, usize), add: bool) {
        let pos_s = self.buf().doc.flat_to_pos(range.0);
        let pos_e = self.buf().doc.flat_to_pos(range.1);
        let sel = Selection::new(pos_s, pos_e);
        if add {
            self.buf_mut().add_selection(sel);
        } else {
            self.buf_mut().set_single(sel);
        }
        self.scroll_follow = true;
    }

    /// Run a new `/` or `?` search from the primary cursor.
    pub(super) fn search_from_prompt(&mut self, pattern: &str, forward: bool) {
        if pattern.is_empty() {
            self.set_message("Empty search pattern");
            return;
        }
        self.search_pattern = Some(pattern.to_string());
        self.search_forward = forward;
        let matches = match self.regex_matches_flat(pattern) {
            Ok(m) => m,
            Err(e) => {
                self.set_error(format!("Invalid regex: {e}"));
                return;
            }
        };
        self.search_history.retain(|p| p != pattern);
        self.search_history.push(pattern.to_string());
        if matches.is_empty() {
            self.set_message(format!("Pattern not found: {pattern}"));
            return;
        }
        let cur_start = {
            let p = self.buf().primary();
            self.buf().doc.pos_to_flat(p.start())
        };
        let found = if forward {
            matches
                .iter()
                .copied()
                .find(|&(s, _)| s >= cur_start)
                .or_else(|| matches.first().copied())
        } else {
            matches
                .iter()
                .rev()
                .copied()
                .find(|&(_, e)| e < cur_start)
                .or_else(|| matches.last().copied())
        };
        if let Some(m) = found {
            self.begin_jump();
            self.apply_search_match(m, false);
            self.end_jump();
        }
    }

    pub(super) fn search_next(&mut self, same_direction: bool) {
        let Some(pattern) = self.search_pattern.clone() else {
            self.set_message("No previous search pattern");
            return;
        };
        let matches = match self.regex_matches_flat(&pattern) {
            Ok(m) => m,
            Err(e) => {
                self.set_error(format!("Invalid regex: {e}"));
                return;
            }
        };
        if matches.is_empty() {
            self.set_message(format!("Pattern not found: {pattern}"));
            return;
        }
        let forward = if same_direction {
            self.search_forward
        } else {
            !self.search_forward
        };
        let add = self.is_select();
        let (cur_start, cur_end) = {
            let p = self.buf().primary();
            let doc = &self.buf().doc;
            (
                doc.pos_to_flat(p.start()),
                doc.pos_to_flat(p.end()).min(doc.flat_len()),
            )
        };
        let found = if forward {
            matches
                .iter()
                .copied()
                .find(|&(s, _)| s > cur_end)
                .or_else(|| matches.first().copied())
        } else {
            matches
                .iter()
                .rev()
                .copied()
                .find(|&(s, _)| s < cur_start)
                .or_else(|| matches.last().copied())
        };
        if let Some(m) = found {
            if !add {
                self.begin_jump();
            }
            self.apply_search_match(m, add);
            if !add {
                self.end_jump();
            }
        }
    }

    pub(super) fn search_selection(&mut self, auto_word_bounds: bool) {
        let raw = self.buf().primary_text();
        if raw.is_empty() {
            self.set_message("Nothing selected to search for");
            return;
        }
        // `w` selections end on trailing whitespace. When searching for the
        // selected word, ignore that padding so `w*` finds the word itself.
        let text = if auto_word_bounds {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                raw.clone()
            } else {
                trimmed.to_string()
            }
        } else {
            raw.clone()
        };
        let mut pattern = regex::escape(&text);
        if auto_word_bounds {
            let first = text.chars().next().unwrap_or(' ');
            let last = text.chars().last().unwrap_or(' ');
            let is_word = |c: char| c.is_alphanumeric() || c == '_';
            if is_word(first) {
                pattern = format!(r"\b{pattern}");
            }
            if is_word(last) {
                pattern.push_str(r"\b");
            }
        }
        // Jump to the next occurrence after the current selection, wrapping.
        let start = {
            let p = self.buf().primary();
            self.buf()
                .flat_range(p)
                .map(|(_, e)| e + 1)
                .unwrap_or_else(|| self.buf().doc.pos_to_flat(p.head))
        };
        let matches = match self.regex_matches_flat(&pattern) {
            Ok(m) => m,
            Err(e) => {
                self.set_error(format!("Invalid regex: {e}"));
                return;
            }
        };
        self.search_pattern = Some(pattern.clone());
        self.search_forward = true;
        if matches.is_empty() {
            self.set_message("Pattern not found");
            return;
        }
        let found = matches
            .iter()
            .copied()
            .find(|&(s, _)| s >= start)
            .or_else(|| matches.first().copied());
        if let Some(m) = found {
            self.begin_jump();
            self.apply_search_match(m, false);
            self.end_jump();
        }
    }

    pub(super) fn apply_regex_prompt(&mut self, kind: PromptKind, pattern: &str) {
        match kind {
            PromptKind::SelectRegex => self.select_regex(pattern),
            PromptKind::SplitRegex => self.split_selections_on_regex(pattern),
            PromptKind::KeepSelections { keep } => self.filter_selections_by_regex(pattern, keep),
            _ => {}
        }
    }

    pub(super) fn select_regex(&mut self, pattern: &str) {
        if pattern.is_empty() {
            return;
        }
        let re = match Regex::new(pattern) {
            Ok(r) => r,
            Err(e) => {
                self.set_error(format!("Invalid regex: {e}"));
                return;
            }
        };
        let flat = self.buf().doc.flat_chars();
        let mut out: Vec<Selection> = Vec::new();
        let mut ranges: Vec<(usize, usize)> = self
            .buf()
            .selections
            .iter()
            .filter_map(|s| self.buf().flat_range(*s))
            .collect();
        ranges.sort_unstable();
        for (s, e) in ranges {
            if s >= flat.len() {
                continue;
            }
            let e = e.min(flat.len() - 1);
            let text: String = flat[s..=e].iter().collect();
            for m in re.find_iter(&text) {
                if m.start() == m.end() {
                    continue;
                }
                let start_char = text[..m.start()].chars().count();
                let len_char = text[m.start()..m.end()].chars().count();
                let ms = s + start_char;
                let me = ms + len_char - 1;
                out.push(Selection::new(
                    self.buf().doc.flat_to_pos(ms),
                    self.buf().doc.flat_to_pos(me),
                ));
            }
        }
        if out.is_empty() {
            self.set_message(format!("Pattern not found: {pattern}"));
            return;
        }
        self.buf_mut().selections = out;
        self.buf_mut().primary = 0;
        self.buf_mut().normalize();
        self.scroll_follow = true;
    }

    pub(super) fn split_selections_on_regex(&mut self, pattern: &str) {
        if pattern.is_empty() {
            return;
        }
        let re = match Regex::new(pattern) {
            Ok(r) => r,
            Err(e) => {
                self.set_error(format!("Invalid regex: {e}"));
                return;
            }
        };
        let flat = self.buf().doc.flat_chars();
        let mut out: Vec<Selection> = Vec::new();
        let mut ranges: Vec<(usize, usize)> = self
            .buf()
            .selections
            .iter()
            .filter_map(|s| self.buf().flat_range(*s))
            .collect();
        ranges.sort_unstable();
        for (s, e) in ranges {
            if s >= flat.len() {
                continue;
            }
            let e = e.min(flat.len() - 1);
            let text: String = flat[s..=e].iter().collect();
            let matches: Vec<(usize, usize)> = re
                .find_iter(&text)
                .filter(|m| m.start() != m.end())
                .map(|m| {
                    let a = text[..m.start()].chars().count();
                    let b = text[..m.end()].chars().count();
                    (a, b)
                })
                .collect();
            if matches.is_empty() {
                out.push(Selection::new(
                    self.buf().doc.flat_to_pos(s),
                    self.buf().doc.flat_to_pos(e),
                ));
                continue;
            }
            let text_len = text.chars().count();
            let mut cursor = 0usize;
            for (ms, me) in matches {
                if ms > cursor {
                    out.push(Selection::new(
                        self.buf().doc.flat_to_pos(s + cursor),
                        self.buf().doc.flat_to_pos(s + ms - 1),
                    ));
                }
                cursor = me;
            }
            if cursor < text_len {
                out.push(Selection::new(
                    self.buf().doc.flat_to_pos(s + cursor),
                    self.buf().doc.flat_to_pos(s + text_len - 1),
                ));
            }
        }
        if out.is_empty() {
            self.set_message(format!("Pattern not found: {pattern}"));
            return;
        }
        self.buf_mut().selections = out;
        self.buf_mut().primary = 0;
        self.buf_mut().normalize();
        self.scroll_follow = true;
    }

    pub(super) fn filter_selections_by_regex(&mut self, pattern: &str, keep: bool) {
        if pattern.is_empty() {
            return;
        }
        let re = match Regex::new(pattern) {
            Ok(r) => r,
            Err(e) => {
                self.set_error(format!("Invalid regex: {e}"));
                return;
            }
        };
        let sels = self.buf().selections.clone();
        let kept: Vec<Selection> = sels
            .into_iter()
            .filter(|s| {
                let text = self.buf().selection_text(*s);
                re.is_match(&text) == keep
            })
            .collect();
        if kept.is_empty() {
            self.set_message("No selections matched");
            return;
        }
        self.buf_mut().selections = kept;
        self.buf_mut().primary = 0;
        self.buf_mut().normalize();
        self.scroll_follow = true;
    }

    // ---- view alignment -------------------------------------------------

    /// Visible words of two or more word characters, ordered nearest-first
    /// around the primary cursor: forward word, backward word, next forward,
    /// next backward, and so on (the same order Helix uses). The word under
    /// the cursor is not a candidate.
    pub(super) fn word_label_candidates(&self) -> Vec<WordLabel> {
        const ALPHABET: usize = 26;
        const LIMIT: usize = ALPHABET * ALPHABET;

        let doc = &self.buf().doc;
        if doc.line_count() == 0 {
            return Vec::new();
        }
        let top = self.buf().scroll_top.min(doc.line_count() - 1);
        let height = self.viewport_height.max(1);
        let bottom = (top + height).min(doc.line_count());
        let cur_flat = doc.pos_to_flat(self.buf().primary().head);

        // (start flat, end flat, start pos, end pos) for visible words.
        let mut words: Vec<(usize, usize, Pos, Pos)> = Vec::new();
        for line in top..bottom {
            let chars: Vec<char> = doc.line(line).chars().collect();
            let mut i = 0usize;
            while i < chars.len() {
                if is_word_char(chars[i]) {
                    let start = i;
                    i += 1;
                    while i < chars.len() && is_word_char(chars[i]) {
                        i += 1;
                    }
                    if i - start >= 2 {
                        let start_pos = Pos::new(line, start);
                        let end_pos = Pos::new(line, i - 1);
                        words.push((
                            doc.pos_to_flat(start_pos),
                            doc.pos_to_flat(end_pos),
                            start_pos,
                            end_pos,
                        ));
                    }
                } else {
                    i += 1;
                }
            }
        }

        let forward: Vec<&(usize, usize, Pos, Pos)> = words
            .iter()
            .filter(|(start, _, _, _)| *start > cur_flat)
            .collect();
        let mut backward: Vec<&(usize, usize, Pos, Pos)> = words
            .iter()
            .filter(|(_, end, _, _)| *end < cur_flat)
            .collect();
        backward.reverse();

        let mut ordered: Vec<&(usize, usize, Pos, Pos)> = Vec::new();
        let (mut fi, mut bi) = (0usize, 0usize);
        while ordered.len() < LIMIT && (fi < forward.len() || bi < backward.len()) {
            if fi < forward.len() {
                ordered.push(forward[fi]);
                fi += 1;
            }
            if ordered.len() >= LIMIT {
                break;
            }
            if bi < backward.len() {
                ordered.push(backward[bi]);
                bi += 1;
            }
        }

        ordered
            .into_iter()
            .enumerate()
            .map(|(i, (_, _, start, end))| WordLabel {
                start: *start,
                end: *end,
                label: [
                    (b'a' + (i / ALPHABET) as u8) as char,
                    (b'a' + (i % ALPHABET) as u8) as char,
                ],
            })
            .collect()
    }

    pub(super) fn start_goto_word(&mut self, extend: bool) {
        let candidates = self.word_label_candidates();
        if candidates.is_empty() {
            self.goto_word_candidates.clear();
            self.mode = if extend { Mode::Select } else { Mode::Normal };
            self.set_message("No words to jump to in the visible area");
            return;
        }
        self.goto_word_candidates = candidates;
        self.mode = Mode::GotoWord {
            extend,
            first: None,
        };
        self.scroll_follow = true;
    }

    pub(super) fn cancel_goto_word(&mut self, extend: bool) {
        self.goto_word_candidates.clear();
        self.mode = if extend { Mode::Select } else { Mode::Normal };
        self.scroll_follow = true;
    }

    pub(super) fn jump_to_word_label(&mut self, target: WordLabel, extend: bool) {
        let old = self.buf().primary();
        let selection = if extend {
            // Match Helix's extend behavior: keep the old selection's start
            // when jumping forward from it, otherwise start at the target.
            let anchor = if target.start < old.start() {
                target.start
            } else {
                old.start()
            };
            Selection::new(anchor, target.end)
        } else {
            Selection::new(target.start, target.end)
        };
        self.begin_jump();
        self.buf_mut().set_single(selection);
        self.buf_mut().normalize();
        self.end_jump();
        self.goto_word_candidates.clear();
        self.mode = if extend { Mode::Select } else { Mode::Normal };
        self.scroll_follow = true;
    }

    pub(super) fn handle_goto_word_key(
        &mut self,
        key: KeyEvent,
        extend: bool,
        first: Option<usize>,
    ) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if key.code == KeyCode::Esc
            || (ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('[')))
        {
            self.cancel_goto_word(extend);
            return;
        }
        if ctrl || alt {
            self.cancel_goto_word(extend);
            return;
        }
        match key.code {
            KeyCode::Backspace if first.is_some() => {
                self.mode = Mode::GotoWord {
                    extend,
                    first: None,
                };
            }
            KeyCode::Char(c) if c.is_ascii_lowercase() => {
                let idx = (c as u8 - b'a') as usize;
                match first {
                    None => {
                        // Labels are assigned first-letter major: a*, b*, ...
                        // If no candidate starts with this letter, cancel.
                        if idx * 26 >= self.goto_word_candidates.len() {
                            self.cancel_goto_word(extend);
                        } else {
                            self.mode = Mode::GotoWord {
                                extend,
                                first: Some(idx),
                            };
                        }
                    }
                    Some(first_idx) => {
                        let selected = first_idx * 26 + idx;
                        if let Some(target) = self.goto_word_candidates.get(selected).cloned() {
                            self.jump_to_word_label(target, extend);
                        } else {
                            self.cancel_goto_word(extend);
                        }
                    }
                }
            }
            _ => self.cancel_goto_word(extend),
        }
    }
}
