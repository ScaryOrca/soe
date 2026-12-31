//! Picker, prompt, and pending-key handling.

use super::super::*;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl Editor {
    pub(in crate::editor) fn handle_picker_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        if ctrl || alt {
            match key.code {
                KeyCode::Char('c') if ctrl => {
                    self.close_picker();
                }
                KeyCode::Char('p') if ctrl => self.picker_move(-1, 0),
                KeyCode::Char('n') if ctrl => self.picker_move(1, 0),
                KeyCode::Char('u') if ctrl => self.picker_move(-1, 10),
                KeyCode::Char('d') if ctrl => self.picker_move(1, 10),
                KeyCode::Char('a') if ctrl => {
                    if let Some(p) = self.picker.as_mut() {
                        p.cursor = 0;
                    }
                }
                KeyCode::Char('e') if ctrl => {
                    if let Some(p) = self.picker.as_mut() {
                        p.cursor = p.query.chars().count();
                    }
                }
                KeyCode::Char('b') if ctrl => self.picker_left(),
                KeyCode::Char('f') if ctrl => self.picker_right(),
                KeyCode::Char('w') if ctrl => self.picker_edit(|p| p.delete_word_backward()),
                KeyCode::Char('k') if ctrl => self.picker_edit(|p| p.kill_to_end()),
                KeyCode::Char('b') if alt => self.picker_edit(|p| p.move_word(false)),
                KeyCode::Char('f') if alt => self.picker_edit(|p| p.move_word(true)),
                KeyCode::Char('d') if alt => self.picker_edit(|p| p.delete_word_forward()),
                KeyCode::Backspace if ctrl => self.picker_edit(|p| p.delete_word_backward()),
                KeyCode::Backspace if alt => self.picker_edit(|p| p.delete_word_backward()),
                KeyCode::Delete if ctrl => self.picker_edit(|p| p.delete_word_forward()),
                KeyCode::Delete if alt => self.picker_edit(|p| p.delete_word_forward()),
                KeyCode::Left if ctrl => self.picker_edit(|p| p.move_word(false)),
                KeyCode::Right if ctrl => self.picker_edit(|p| p.move_word(true)),
                KeyCode::Char('s') | KeyCode::Char('v') if ctrl => {
                    self.set_message("Splits are not supported in soe");
                }
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Esc => self.close_picker(),
            KeyCode::Enter => self.picker_confirm(),
            KeyCode::Up => self.picker_move(-1, 0),
            KeyCode::Down => self.picker_move(1, 0),
            KeyCode::BackTab => self.picker_move(-1, 0),
            KeyCode::Tab => self.picker_move(1, 0),
            KeyCode::PageUp => self.picker_move(-1, 10),
            KeyCode::PageDown => self.picker_move(1, 10),
            KeyCode::Home => self.picker_move(isize::MIN / 2, 0),
            KeyCode::End => self.picker_move(isize::MAX / 2, 0),
            KeyCode::Left => self.picker_left(),
            KeyCode::Right => self.picker_right(),
            KeyCode::Backspace => self.picker_edit(|p| p.backspace()),
            KeyCode::Delete => self.picker_edit(|p| p.delete()),
            KeyCode::Char(c) => {
                if shift && c.is_ascii_uppercase() {
                    // crossterm already supplies the uppercase character.
                }
                self.picker_edit(|p| p.insert_char(c));
            }
            _ => {}
        }
    }

    pub(in crate::editor) fn picker_edit(&mut self, f: impl FnOnce(&mut Picker)) {
        if let Some(p) = self.picker.as_mut() {
            f(p);
        }
    }

    pub(in crate::editor) fn picker_move(&mut self, delta: isize, page: usize) {
        let height = self.picker_results_height();
        if let Some(p) = self.picker.as_mut() {
            if delta == isize::MIN / 2 {
                p.selected = 0;
            } else if delta == isize::MAX / 2 {
                p.selected = p.filtered.len().saturating_sub(1);
            } else {
                p.move_selection(delta, page);
            }
            p.ensure_selected_visible(height);
        }
    }

    pub(in crate::editor) fn picker_results_height(&self) -> usize {
        let h = self.viewport_height.max(1);
        let popup_h = h.saturating_sub(4).clamp(5, 18).min(h);
        popup_h.saturating_sub(4).max(1)
    }

    pub(in crate::editor) fn picker_left(&mut self) {
        if let Some(p) = self.picker.as_mut() {
            p.cursor = p.cursor.saturating_sub(1);
        }
    }

    pub(in crate::editor) fn picker_right(&mut self) {
        if let Some(p) = self.picker.as_mut() {
            p.cursor = (p.cursor + 1).min(p.query.chars().count());
        }
    }

    pub(in crate::editor) fn handle_prompt_key(&mut self, key: KeyEvent, kind: PromptKind) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if ctrl || alt {
            match key.code {
                KeyCode::Char('c') if ctrl => {
                    self.mode = Mode::Normal;
                    self.input = InputState::default();
                }
                KeyCode::Char('[') if ctrl => {
                    self.mode = Mode::Normal;
                    self.input = InputState::default();
                }
                KeyCode::Char('b') if ctrl => self.input.left(),
                KeyCode::Char('f') if ctrl => self.input.right(),
                KeyCode::Char('a') if ctrl => self.input.home(),
                KeyCode::Char('e') if ctrl => self.input.end(),
                KeyCode::Char('w') if ctrl => self.input.delete_word_backward(),
                KeyCode::Char('u') if ctrl => self.input.kill_to_start(),
                KeyCode::Char('k') if ctrl => self.input.kill_to_end(),
                KeyCode::Char('h') if ctrl => self.input.backspace(),
                KeyCode::Char('d') if ctrl => self.input.delete(),
                KeyCode::Char('p') if ctrl => self.history_up(kind),
                KeyCode::Char('n') if ctrl => self.history_down(kind),
                KeyCode::Char('b') if alt => self.input.move_word(false),
                KeyCode::Char('f') if alt => self.input.move_word(true),
                KeyCode::Char('d') if alt => self.input.delete_word_forward(),
                KeyCode::Backspace if ctrl => self.input.delete_word_backward(),
                KeyCode::Backspace if alt => self.input.delete_word_backward(),
                KeyCode::Delete if ctrl => self.input.delete_word_forward(),
                KeyCode::Left if ctrl => self.input.move_word(false),
                KeyCode::Right if ctrl => self.input.move_word(true),
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.input = InputState::default();
            }
            KeyCode::Enter => self.submit_prompt(kind),
            KeyCode::Up => self.history_up(kind),
            KeyCode::Down => self.history_down(kind),
            KeyCode::Left => self.input.left(),
            KeyCode::Right => self.input.right(),
            KeyCode::Home => self.input.home(),
            KeyCode::End => self.input.end(),
            KeyCode::Backspace => self.input.backspace(),
            KeyCode::Delete => self.input.delete(),
            KeyCode::Tab if kind == PromptKind::Command => self.complete_command(),
            KeyCode::Char(c) => self.input.insert_char(c),
            _ => {}
        }
    }

    // ---- pending one/two-key commands ----------------------------------

    pub(in crate::editor) fn handle_pending_key(&mut self, key: KeyEvent, pending: PendingKey) {
        let ctrl_cancel = key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('['));
        if key.code == KeyCode::Esc || ctrl_cancel {
            self.mode = self.pending_return(pending);
            if matches!(pending, PendingKey::SurroundReplace { from: Some(_) }) {
                self.mode = Mode::Normal;
            }
            return;
        }
        let ch = match key.code {
            KeyCode::Char(c) => c,
            KeyCode::Enter => '\n',
            _ => {
                self.mode = self.pending_return(pending);
                return;
            }
        };
        match pending {
            PendingKey::FindChar { forward, till } => {
                if ch == '\n' {
                    self.mode = self.pending_return(pending);
                    return;
                }
                self.mode = self.pending_return(pending);
                self.apply_find(ch, forward, till);
            }
            PendingKey::ReplaceChar => {
                self.replace_char_with(ch);
                self.mode = Mode::Normal;
            }
            PendingKey::Register => {
                self.active_register = ch;
                self.mode = self.pending_return(pending);
                self.set_message(format!("Register {ch}"));
            }
            PendingKey::InsertRegister => {
                let text = self
                    .get_register(ch)
                    .map(|r| r.text.clone())
                    .unwrap_or_default();
                self.mode = Mode::Insert;
                self.insert_literal(&text);
                self.mode = Mode::Insert;
            }
            PendingKey::SurroundAdd => {
                self.surround_add(ch);
                self.mode = Mode::Normal;
            }
            PendingKey::SurroundDelete => {
                self.surround_delete(ch);
                self.mode = Mode::Normal;
            }
            PendingKey::SurroundReplace { from: None } => {
                self.mode = Mode::Pending(PendingKey::SurroundReplace { from: Some(ch) });
            }
            PendingKey::SurroundReplace { from: Some(from) } => {
                self.surround_replace(from, ch);
                self.mode = Mode::Normal;
            }
            PendingKey::TextObject { around } => {
                self.apply_text_object(around, ch);
                self.mode = Mode::Normal;
            }
            PendingKey::Unimpaired { open } => {
                self.apply_unimpaired(open, ch);
                self.mode = self.pending_return(pending);
            }
        }
    }
}
