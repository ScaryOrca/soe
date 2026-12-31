//! Insert mode key handling.

use super::super::*;
use crate::buffer::InsertTx;
use crate::motions;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl Editor {
    pub(in crate::editor) fn handle_insert_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if ctrl {
            match key.code {
                KeyCode::Char('c') | KeyCode::Char('[') => self.leave_insert(),
                KeyCode::Char('s') => {
                    let back_up_cursor = self.insert_append || self.insert_typed;
                    self.buf_mut().checkpoint_insert_tx(back_up_cursor);
                    // Arm a fresh transaction for further typing after the
                    // checkpoint. Its "before" cursor is Normal-mode shaped
                    // (the live insertion point stays where it is).
                    let mut before = self.buf().snapshot();
                    if back_up_cursor {
                        for sel in &mut before.selections {
                            if sel.head.col > 0 {
                                sel.head.col -= 1;
                            }
                            sel.anchor = sel.head;
                        }
                    }
                    self.buf_mut().insert_tx = Some(InsertTx {
                        before,
                        record: String::new(),
                    });
                    self.set_message("Checkpoint");
                }
                KeyCode::Char('h') | KeyCode::Backspace => self.insert_backspace(),
                KeyCode::Char('w') => self.insert_delete_word_backward(),
                KeyCode::Char('u') => self.insert_kill_to_line_start(),
                KeyCode::Char('k') => self.insert_kill_to_line_end(),
                KeyCode::Char('d') | KeyCode::Delete => self.insert_delete_forward(),
                KeyCode::Char('j') | KeyCode::Char('m') => self.insert_literal("\n"),
                KeyCode::Char('r') => self.begin_pending(PendingKey::InsertRegister),
                KeyCode::Char('b') => self.move_insert_cursors(motions::move_left),
                KeyCode::Char('f') => self.move_insert_cursors(motions::move_right),
                KeyCode::Char('a') => self.move_insert_cursors(|_, p| Pos::new(p.line, 0)),
                KeyCode::Char('e') => {
                    self.move_insert_cursors(|doc, p| Pos::new(p.line, doc.line_len(p.line)))
                }
                _ => {}
            }
            return;
        }
        if alt {
            match key.code {
                KeyCode::Backspace => self.insert_delete_word_backward(),
                KeyCode::Char('d') | KeyCode::Delete => self.insert_delete_word_forward(),
                KeyCode::Left => self.move_insert_cursors(motions::move_left),
                KeyCode::Right => self.move_insert_cursors(motions::move_right),
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Esc => self.leave_insert(),
            KeyCode::Enter => self.insert_literal("\n"),
            KeyCode::Backspace => self.insert_backspace(),
            KeyCode::Delete => self.insert_delete_forward(),
            KeyCode::Tab => self.insert_literal("\t"),
            KeyCode::Char(c) => self.insert_literal(&c.to_string()),
            KeyCode::Left => self.move_insert_cursors(motions::move_left),
            KeyCode::Right => self.move_insert_cursors(motions::move_right),
            KeyCode::Up => self.apply_vertical_motion_extend(-1, false),
            KeyCode::Down => self.apply_vertical_motion_extend(1, false),
            KeyCode::Home => self.move_insert_cursors(|_, p| Pos::new(p.line, 0)),
            KeyCode::End => {
                self.move_insert_cursors(|doc, p| Pos::new(p.line, doc.line_len(p.line)))
            }
            KeyCode::PageUp => {
                let d = self.pagination_delta(false, false);
                self.apply_vertical_motion_extend(d, false);
            }
            KeyCode::PageDown => {
                let d = self.pagination_delta(true, false);
                self.apply_vertical_motion_extend(d, false);
            }
            _ => {}
        }
    }

    // ---- normal/select/goto/space/window/match/view input ---------------
}
