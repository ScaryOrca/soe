//! Normal and Select mode key handling.

use super::super::*;
use crate::motions;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl Editor {
    pub(in crate::editor) fn handle_normal_key(&mut self, key: KeyEvent) {
        match self.mode {
            Mode::Goto { extend } => {
                self.handle_goto_key(key, extend);
                return;
            }
            Mode::Space => {
                self.handle_space_key(key);
                return;
            }
            Mode::Window => {
                self.handle_window_key(key);
                return;
            }
            Mode::Match => {
                self.handle_match_key(key);
                return;
            }
            Mode::View { sticky } => {
                self.handle_view_key(key, sticky);
                return;
            }
            Mode::Normal | Mode::Select => {}
            _ => return,
        }
        self.handle_normal_or_select_key(key);
    }

    pub(in crate::editor) fn handle_normal_or_select_key(&mut self, key: KeyEvent) {
        let select = self.is_select();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);

        if ctrl {
            match key.code {
                KeyCode::Char('s') => {
                    self.save_current(None);
                }
                KeyCode::Char('c') => {
                    self.toggle_line_comments();
                }
                KeyCode::Char('o') => self.jump_back(),
                KeyCode::Char('i') => self.jump_forward(),
                KeyCode::Char('b') => self.page_motion(false, false),
                KeyCode::Char('f') => self.page_motion(true, false),
                KeyCode::Char('u') => self.page_motion(false, true),
                KeyCode::Char('d') => self.page_motion(true, true),
                KeyCode::Char('e') => self.scroll_view(1, false),
                KeyCode::Char('y') => self.scroll_view(-1, false),
                KeyCode::Char('w') => self.mode = Mode::Window,
                KeyCode::Char('[') => self.mode = Mode::Normal,
                KeyCode::Char('a') => self.increment_selections(1),
                KeyCode::Char('x') => self.increment_selections(-1),
                _ => {}
            }
            return;
        }
        if alt {
            match key.code {
                KeyCode::Char('.') => self.repeat_last_motion(),
                KeyCode::Char('u') => self.undo(),
                KeyCode::Char('U') => self.redo(),
                KeyCode::Char(';') => self.flip_selections(),
                KeyCode::Char(':') => self.ensure_selections_forward(),
                KeyCode::Char('s') => self.split_selection_on_newlines(),
                KeyCode::Char('-') => self.merge_all_selections(),
                KeyCode::Char('_') => self.merge_consecutive_selections(),
                KeyCode::Char(',') => self.remove_primary(),
                KeyCode::Char('c') => self.change_selections_impl(false),
                KeyCode::Char('d') => self.delete_selections_impl(false),
                KeyCode::Char('`') => self.switch_case_impl(CaseKind::Upper),
                KeyCode::Char('C') => self.copy_selection_on_adjacent_line(false),
                KeyCode::Char('x') => self.extend_to_line_bounds(),
                KeyCode::Char('J') => self.join_selections(true),
                KeyCode::Char('K') => {
                    self.open_prompt(PromptKind::KeepSelections { keep: false }, "")
                }
                KeyCode::Char('*') => self.search_selection(false),
                KeyCode::Backspace => self.delete_selections_impl(false),
                KeyCode::Delete => self.delete_selections_impl(false),
                _ => {}
            }
            return;
        }

        // Shift + arrows/Home/End extend the selection, as in Helix.
        if shift {
            match key.code {
                KeyCode::Left => {
                    self.apply_collapse_motion_extend(true, motions::move_left);
                    return;
                }
                KeyCode::Right => {
                    self.apply_collapse_motion_extend(true, motions::move_right);
                    return;
                }
                KeyCode::Down => {
                    self.apply_vertical_motion_extend(1, true);
                    return;
                }
                KeyCode::Up => {
                    self.apply_vertical_motion_extend(-1, true);
                    return;
                }
                KeyCode::Home => {
                    self.apply_collapse_motion_extend(true, |_, p| motions::line_start(p));
                    return;
                }
                KeyCode::End => {
                    self.apply_collapse_motion_extend(true, motions::line_end);
                    return;
                }
                _ => {}
            }
        }

        match key.code {
            KeyCode::Esc => {
                if select {
                    self.mode = Mode::Normal;
                }
            }
            // Tab and Ctrl-i send the same byte on legacy terminals; both mean
            // "jump forward" in Helix normal/select mode.
            KeyCode::Tab => self.jump_forward(),
            KeyCode::Left | KeyCode::Char('h') => self.apply_collapse_motion(motions::move_left),
            KeyCode::Right | KeyCode::Char('l') => self.apply_collapse_motion(motions::move_right),
            KeyCode::Down | KeyCode::Char('j') => self.apply_vertical_motion(1),
            KeyCode::Up | KeyCode::Char('k') => self.apply_vertical_motion(-1),
            KeyCode::Home => self.apply_collapse_motion(|_, p| motions::line_start(p)),
            KeyCode::End => self.apply_collapse_motion(motions::line_end),
            KeyCode::PageUp => self.page_motion(false, false),
            KeyCode::PageDown => self.page_motion(true, false),
            KeyCode::Char('w') => self.apply_word_motion(WordMotion::NextWord),
            KeyCode::Char('b') => self.apply_word_motion(WordMotion::PrevWord),
            KeyCode::Char('e') => self.apply_word_motion(WordMotion::WordEnd),
            KeyCode::Char('W') => self.apply_word_motion(WordMotion::NextLongWord),
            KeyCode::Char('B') => self.apply_word_motion(WordMotion::PrevLongWord),
            KeyCode::Char('E') => self.apply_word_motion(WordMotion::LongWordEnd),
            KeyCode::Char('f') => self.begin_pending(PendingKey::FindChar {
                forward: true,
                till: false,
            }),
            KeyCode::Char('t') => self.begin_pending(PendingKey::FindChar {
                forward: true,
                till: true,
            }),
            KeyCode::Char('F') => self.begin_pending(PendingKey::FindChar {
                forward: false,
                till: false,
            }),
            KeyCode::Char('T') => self.begin_pending(PendingKey::FindChar {
                forward: false,
                till: true,
            }),
            KeyCode::Char('G') => self.open_prompt(PromptKind::GotoLine, ""),
            KeyCode::Char(' ') => {
                self.mode = Mode::Space;
                self.input = InputState::default();
            }
            KeyCode::Char(':') => self.open_prompt(PromptKind::Command, ""),
            KeyCode::Char('/') => self.open_prompt(PromptKind::Search { forward: true }, ""),
            KeyCode::Char('?') => self.open_prompt(PromptKind::Search { forward: false }, ""),
            KeyCode::Char('n') => self.search_next(true),
            KeyCode::Char('N') => self.search_next(false),
            KeyCode::Char('*') => self.search_selection(true),
            KeyCode::Char('K') => self.open_prompt(PromptKind::KeepSelections { keep: true }, ""),
            KeyCode::Char('s') => self.open_prompt(PromptKind::SelectRegex, ""),
            KeyCode::Char('S') => self.open_prompt(PromptKind::SplitRegex, ""),
            KeyCode::Char('g') => self.mode = Mode::Goto { extend: select },
            KeyCode::Char('m') => self.mode = Mode::Match,
            KeyCode::Char('v') => {
                self.mode = if select { Mode::Normal } else { Mode::Select };
                self.scroll_follow = true;
            }
            KeyCode::Char('z') => self.enter_view(false),
            KeyCode::Char('Z') => self.enter_view(true),
            KeyCode::Char('i') => self.enter_insert_before(),
            KeyCode::Char('a') => self.enter_insert_after(),
            KeyCode::Char('I') => self.enter_insert_line_start(),
            KeyCode::Char('A') => self.enter_insert_line_end(),
            KeyCode::Char('o') => self.open_line(true),
            KeyCode::Char('O') => self.open_line(false),
            KeyCode::Char('d') => self.delete_selections_impl(true),
            KeyCode::Char('c') => self.change_selections_impl(true),
            KeyCode::Char('y') => self.yank_selections(),
            KeyCode::Char('p') => self.paste_after(false),
            KeyCode::Char('P') => self.paste_after(true),
            KeyCode::Char('u') => self.undo(),
            KeyCode::Char('U') => self.redo(),
            KeyCode::Char('.') => self.repeat_last_insert(),
            KeyCode::Char('r') => self.begin_pending(PendingKey::ReplaceChar),
            KeyCode::Char('R') => self.replace_with_register(),
            KeyCode::Char('~') => self.switch_case_impl(CaseKind::Switch),
            KeyCode::Char('`') => self.switch_case_impl(CaseKind::Lower),
            KeyCode::Char('>') => self.indent_selections(true),
            KeyCode::Char('<') => self.indent_selections(false),
            KeyCode::Char('_') => self.trim_selections(),
            KeyCode::Char('J') => self.join_selections(false),
            KeyCode::Char('C') => self.copy_selection_on_adjacent_line(true),
            KeyCode::Char('(') => self.rotate_selection(false),
            KeyCode::Char(')') => self.rotate_selection(true),
            KeyCode::Char(',') => self.keep_primary(),
            KeyCode::Char(';') => self.collapse_selections(),
            KeyCode::Char('"') => self.begin_pending(PendingKey::Register),
            KeyCode::Char('x') => self.extend_line_below(),
            KeyCode::Char('X') => self.extend_to_line_bounds(),
            KeyCode::Char('%') => self.select_all(),
            KeyCode::Char('[') => self.begin_pending(PendingKey::Unimpaired { open: false }),
            KeyCode::Char(']') => self.begin_pending(PendingKey::Unimpaired { open: true }),
            key @ (KeyCode::Char('|')
            | KeyCode::Char('!')
            | KeyCode::Char('$')
            | KeyCode::Char('&')
            | KeyCode::Char('=')) => {
                let key = match key {
                    KeyCode::Char(c) => c.to_string(),
                    _ => String::new(),
                };
                self.set_message(format!(
                    "{key} is not supported in soe (no shell pipe / formatter integration)"
                ));
            }
            KeyCode::Char('Q') | KeyCode::Char('q') => {
                self.set_message("Macros are not supported in soe");
            }
            _ => {}
        }
    }
}
