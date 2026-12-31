//! Goto, Space, Window, Match, View, and unimpaired handling.

use super::super::*;
use crate::motions;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl Editor {
    pub(in crate::editor) fn apply_unimpaired(&mut self, open: bool, ch: char) {
        let base_select = matches!(self.pending_base, Mode::Select);
        match ch {
            'p' => {
                self.apply_collapse_motion_extend(base_select, |doc, pos| {
                    if open {
                        motions::next_paragraph(doc, pos)
                    } else {
                        motions::prev_paragraph(doc, pos)
                    }
                });
            }
            ' ' => {
                let before = self.buf().snapshot();
                let doc = &self.buf().doc;
                let mut edits: Vec<(usize, usize)> = Vec::new(); // (offset, line)
                for s in &self.buf().selections {
                    let line = if open { s.end().line } else { s.start().line };
                    let off = if open {
                        let len = doc.line_len(line);
                        doc.pos_to_flat(Pos::new(line, len)).min(doc.flat_len())
                    } else {
                        doc.pos_to_flat(Pos::new(line, 0)).min(doc.flat_len())
                    };
                    edits.push((off, line));
                }
                edits.sort_unstable();
                edits.dedup();
                for &(off, _) in edits.iter().rev() {
                    self.buf_mut().doc.insert_flat(off, "\n");
                }
                if !open {
                    // The cursor should stay with its original line. Each
                    // inserted blank line pushes down every original line at
                    // or after it, so a line moves by the number of newlines
                    // inserted at or above it (not just one when several
                    // cursors added blank lines above different lines).
                    let mut inserted_lines: Vec<usize> =
                        edits.iter().map(|&(_, line)| line).collect();
                    inserted_lines.sort_unstable();
                    inserted_lines.dedup();
                    let shift_for = |line: usize| -> usize {
                        inserted_lines.iter().take_while(|&&l| l <= line).count()
                    };
                    for s in &mut self.buf_mut().selections {
                        s.anchor.line += shift_for(s.anchor.line);
                        s.head.line += shift_for(s.head.line);
                    }
                    self.buf_mut().clamp_selections();
                }
                self.buf_mut().commit(before);
                self.scroll_follow = true;
            }
            'f' | 't' | 'a' | 'c' | 'T' => {
                self.set_message(format!(
                    "]{} / [{} requires tree-sitter syntax support (not available)",
                    ch, ch
                ));
            }
            'g' | 'G' => {
                self.set_message("Change navigation is not available (no git integration)");
            }
            _ => {}
        }
    }

    // ---- insert-mode input ---------------------------------------------

    pub(in crate::editor) fn enter_view(&mut self, sticky: bool) {
        self.view_return = if self.is_select() {
            Mode::Select
        } else {
            Mode::Normal
        };
        self.mode = Mode::View { sticky };
        self.scroll_follow = false;
    }

    pub(in crate::editor) fn handle_view_key(&mut self, key: KeyEvent, sticky: bool) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let return_mode = self.view_return;
        let extend = matches!(return_mode, Mode::Select);
        let view_page = |this: &mut Self, forward: bool, half: bool| {
            let delta = this.pagination_delta(forward, half);
            this.apply_vertical_motion_extend(delta, extend);
        };
        let finish = |this: &mut Self| {
            if sticky {
                this.mode = Mode::View { sticky: true };
            } else {
                this.mode = return_mode;
            }
        };
        if ctrl {
            match key.code {
                KeyCode::Char('f') => {
                    view_page(self, true, false);
                    finish(self);
                }
                KeyCode::Char('b') => {
                    view_page(self, false, false);
                    finish(self);
                }
                KeyCode::Char('d') => {
                    view_page(self, true, true);
                    finish(self);
                }
                KeyCode::Char('u') => {
                    view_page(self, false, true);
                    finish(self);
                }
                KeyCode::Char('[') | KeyCode::Char('c') => {
                    self.mode = return_mode;
                }
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Esc => self.mode = return_mode,
            KeyCode::Char('z') | KeyCode::Char('c') => {
                self.align_view('c');
                finish(self);
            }
            KeyCode::Char('t') => {
                self.align_view('t');
                finish(self);
            }
            KeyCode::Char('b') => {
                self.align_view('b');
                finish(self);
            }
            KeyCode::Char('m') => {
                self.align_view('m');
                finish(self);
            }
            KeyCode::Char('j') | KeyCode::Down => {
                self.scroll_view(1, false);
                finish(self);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.scroll_view(-1, false);
                finish(self);
            }
            KeyCode::PageDown => {
                view_page(self, true, false);
                finish(self);
            }
            KeyCode::PageUp => {
                view_page(self, false, false);
                finish(self);
            }
            _ => finish(self),
        }
    }

    pub(in crate::editor) fn handle_goto_key(&mut self, key: KeyEvent, extend: bool) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if ctrl || alt || key.code == KeyCode::Esc {
            // A goto motion started from Select returns to Select.
            self.mode = if extend { Mode::Select } else { Mode::Normal };
            return;
        }
        let code = key.code;
        match code {
            KeyCode::Char('g') => {
                self.begin_jump();
                self.apply_goto_target(motions::file_start(), extend);
                self.end_jump();
            }
            KeyCode::Char('e') => {
                self.begin_jump();
                self.apply_goto_target(motions::file_end(&self.buf().doc), extend);
                self.end_jump();
            }
            KeyCode::Char('h') => {
                let line = self.buf().primary().head.line;
                self.apply_goto_target(Pos::new(line, 0), extend);
            }
            KeyCode::Char('l') => {
                let line = self.buf().primary().head.line;
                let len = self.buf().doc.line_len(line);
                self.apply_goto_target(Pos::new(line, len), extend);
            }
            KeyCode::Char('s') => {
                let line = self.buf().primary().head.line;
                let target = motions::first_non_whitespace(&self.buf().doc, line);
                self.apply_goto_target(target, extend);
            }
            KeyCode::Char('|') => {
                self.open_prompt(PromptKind::GotoColumn { extend }, "");
                return;
            }
            KeyCode::Char('t') => self.align_view('t'),
            KeyCode::Char('c') => self.align_view('c'),
            KeyCode::Char('b') => self.align_view('b'),
            KeyCode::Char('a') | KeyCode::Char('m') => {
                if let Some(alt_idx) = self.alternate_buffer {
                    if alt_idx < self.buffers.len() && alt_idx != self.active {
                        self.switch_to_buffer(alt_idx, true);
                        return;
                    }
                }
                self.set_message("No alternate buffer");
            }
            KeyCode::Char('n') => {
                self.next_buffer();
            }
            KeyCode::Char('p') => {
                self.prev_buffer();
            }
            KeyCode::Char('.') => {
                if let Some(pos) = self.buf().doc.last_modified {
                    self.apply_goto_target(pos, extend);
                } else {
                    self.set_message("No modification recorded yet");
                }
            }
            KeyCode::Char('j') => {
                self.apply_vertical_motion_extend(1, extend);
            }
            KeyCode::Char('k') => {
                self.apply_vertical_motion_extend(-1, extend);
            }
            KeyCode::Char('f') => {
                let text = self.buf().primary_text();
                let name = text.trim();
                if name.is_empty() {
                    self.set_message("No file name under selection");
                } else {
                    let p = PathBuf::from(name);
                    let path = if p.is_absolute() {
                        p
                    } else if let Some(dir) = self.buf().doc.path.as_ref().and_then(|f| f.parent())
                    {
                        dir.join(p)
                    } else {
                        self.cwd.join(p)
                    };
                    self.mode = Mode::Normal;
                    self.open_file(&path, true);
                    return;
                }
            }
            KeyCode::Char('w') => {
                self.start_goto_word(extend);
                return;
            }
            _ => {}
        }
        // Returning to Select after `v g <motion>` keeps the extension sticky.
        self.mode = if extend { Mode::Select } else { Mode::Normal };
    }

    pub(in crate::editor) fn align_view(&mut self, how: char) {
        let h = self.viewport_height.max(1);
        let w = self.viewport_width.max(1);
        let line = self.buf().cursor().line;
        let doc = &self.buf().doc;
        let scroll_top = match how {
            't' => line,
            'c' | 'z' => line.saturating_sub(h / 2),
            'b' => line.saturating_sub(h.saturating_sub(1)),
            _ => self.buf().scroll_top,
        };
        let max_top = doc.line_count().saturating_sub(1);
        self.buf_mut().scroll_top = scroll_top.min(max_top);
        if how == 'm' || how == 'z' {
            let col = motions::visual_col(&self.buf().doc, self.buf().cursor());
            let max_left = self
                .buf()
                .doc
                .lines
                .iter()
                .map(|l| motions::visual_width(l))
                .max()
                .unwrap_or(0);
            let left = col.saturating_sub(w / 2);
            self.buf_mut().scroll_left = left.min(max_left.saturating_sub(1));
        }
        self.scroll_follow = false;
    }

    // ---- command execution ---------------------------------------------

    pub(in crate::editor) fn handle_space_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        self.mode = Mode::Normal;
        if ctrl || alt || key.code == KeyCode::Esc {
            return;
        }
        match key.code {
            KeyCode::Char('f') | KeyCode::Char('F') => {
                self.open_file_picker();
            }
            KeyCode::Char('b') => {
                self.open_buffer_picker();
            }
            KeyCode::Char('g') => {
                self.open_changed_files_picker();
            }
            KeyCode::Char('\'') => {
                self.reopen_last_picker();
            }
            KeyCode::Char('w') => {
                self.mode = Mode::Window;
            }
            KeyCode::Char('c') => {
                self.toggle_line_comments();
            }
            KeyCode::Char('C') => {
                self.set_message(
                    "Block comments are not supported; use c or Ctrl-c for line comments",
                );
            }
            KeyCode::Char('y') => {
                let text = self.buf().primary_text();
                let linewise = self.selection_is_linewise(self.buf().primary());
                if text.is_empty() && !linewise {
                    self.set_message("Nothing to yank");
                } else {
                    // Copy to the system clipboard register. OSC 52 emission is
                    // handled by the terminal front end when this register is set.
                    let mut t = text;
                    if linewise && !t.ends_with('\n') {
                        t.push('\n');
                    }
                    self.set_register('+', t, linewise);
                    self.set_message("Yanked main selection to clipboard");
                }
            }
            KeyCode::Char('Y') => {
                // Helix's `Space y` yanks every selection to the system
                // clipboard and `Space Y` yanks just the main selection. soe's
                // clipboard register always receives the main selection here.
                let text = self.buf().primary_text();
                let linewise = self.selection_is_linewise(self.buf().primary());
                if text.is_empty() && !linewise {
                    self.set_message("Nothing to yank");
                } else {
                    let mut t = text;
                    if linewise && !t.ends_with('\n') {
                        t.push('\n');
                    }
                    self.set_register('+', t, linewise);
                    self.set_message("Yanked main selection to clipboard");
                }
            }
            KeyCode::Char('p') => {
                let old = self.active_register;
                self.active_register = '+';
                self.paste_after(false);
                self.active_register = old;
            }
            KeyCode::Char('P') => {
                let old = self.active_register;
                self.active_register = '+';
                self.paste_after(true);
                self.active_register = old;
            }
            KeyCode::Char('R') => {
                let old = self.active_register;
                self.active_register = '+';
                self.replace_with_register();
                self.active_register = old;
            }
            KeyCode::Char('/') => self.set_message(
                "Workspace search is not supported in soe; use Space f and / inside a buffer",
            ),
            KeyCode::Char('?') => self.set_message(
                "Command palette is not supported; press : for the command line (Tab completes)",
            ),
            KeyCode::Char('K') => {
                self.set_message("Keep selections is K in normal mode (not a Space binding)");
            }
            _ => {}
        }
    }

    pub(in crate::editor) fn handle_window_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if ctrl || alt {
            match key.code {
                KeyCode::Char('w') => {
                    self.mode = Mode::Normal;
                    return;
                }
                KeyCode::Char('q') => {
                    self.close_current(false);
                    self.mode = Mode::Normal;
                    return;
                }
                KeyCode::Char('o') => {
                    self.mode = Mode::Normal;
                    return;
                }
                KeyCode::Char('v') | KeyCode::Char('s') => {
                    self.set_message("Splits are not supported in soe");
                    self.mode = Mode::Normal;
                    return;
                }
                _ => {}
            }
        }
        match key.code {
            KeyCode::Esc => self.mode = Mode::Normal,
            KeyCode::Char('w') => self.mode = Mode::Normal,
            KeyCode::Char('q') => {
                self.mode = Mode::Normal;
                self.close_current(false);
            }
            KeyCode::Char('o') => self.mode = Mode::Normal,
            KeyCode::Char('h') | KeyCode::Char('j') | KeyCode::Char('k') | KeyCode::Char('l') => {
                self.mode = Mode::Normal;
            }
            KeyCode::Char('H') | KeyCode::Char('J') | KeyCode::Char('K') | KeyCode::Char('L') => {
                self.mode = Mode::Normal;
            }
            KeyCode::Char('v') | KeyCode::Char('s') => {
                self.set_message("Splits are not supported in soe");
                self.mode = Mode::Normal;
            }
            KeyCode::Char('f') | KeyCode::Char('F') => {
                self.mode = Mode::Normal;
                let text = self.buf().primary_text();
                let name = text.trim().to_string();
                if name.is_empty() {
                    self.set_message("No file name under selection");
                } else {
                    let p = PathBuf::from(&name);
                    let path = if p.is_absolute() {
                        p
                    } else if let Some(dir) = self.buf().doc.path.as_ref().and_then(|f| f.parent())
                    {
                        dir.join(p)
                    } else {
                        self.cwd.join(p)
                    };
                    self.open_file(&path, true);
                }
            }
            _ => self.mode = Mode::Normal,
        }
    }

    pub(in crate::editor) fn handle_match_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if ctrl || alt || key.code == KeyCode::Esc {
            self.mode = Mode::Normal;
            return;
        }
        match key.code {
            KeyCode::Char('m') => {
                let updates: Vec<Selection> = {
                    let doc = &self.buf().doc;
                    self.buf()
                        .selections
                        .iter()
                        .map(|s| match motions::matching_bracket(doc, s.head) {
                            Some(p) => Selection::point(p),
                            None => *s,
                        })
                        .collect()
                };
                self.buf_mut().selections = updates;
                self.buf_mut().normalize();
                self.scroll_follow = true;
                self.mode = Mode::Normal;
            }
            KeyCode::Char('s') => {
                self.pending_base = Mode::Normal;
                self.mode = Mode::Pending(PendingKey::SurroundAdd);
            }
            KeyCode::Char('r') => {
                self.pending_base = Mode::Normal;
                self.mode = Mode::Pending(PendingKey::SurroundReplace { from: None });
            }
            KeyCode::Char('d') => {
                self.pending_base = Mode::Normal;
                self.mode = Mode::Pending(PendingKey::SurroundDelete);
            }
            KeyCode::Char('a') => {
                self.pending_base = Mode::Normal;
                self.mode = Mode::Pending(PendingKey::TextObject { around: true });
            }
            KeyCode::Char('i') => {
                self.pending_base = Mode::Normal;
                self.mode = Mode::Pending(PendingKey::TextObject { around: false });
            }
            _ => {
                self.mode = Mode::Normal;
            }
        }
    }

    // ---- rendering helpers ---------------------------------------------
}
