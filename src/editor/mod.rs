//! Editor state and key handling. This module is deliberately independent of
//! the terminal backend so the whole editor can be driven from unit tests.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::buffer::{Buffer, Selection};
use crate::document::{absolute_path, Document, Pos};
use crate::picker::{Picker, PickerKind};
use crate::theme::RULER_COLUMN;

mod commands;
mod edit_ops;
mod files;
mod keys;
mod search;
mod transforms;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Insert,
    Select,
    Goto {
        extend: bool,
    },
    /// `g w`: waiting for a one- or two-letter word label. `first` holds the
    /// first letter's alphabet index once it has been typed.
    GotoWord {
        extend: bool,
        first: Option<usize>,
    },
    Space,
    Window,
    Match,
    View {
        sticky: bool,
    },
    Prompt(PromptKind),
    Picker,
    Pending(PendingKey),
}

/// One visible jump target shown while `g w` waits for its label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordLabel {
    pub start: Pos,
    pub end: Pos,
    pub label: [char; 2],
}

impl Mode {
    pub fn label(&self) -> &'static str {
        match self {
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Select => "SELECT",
            Mode::Goto { .. } => "GOTO",
            Mode::GotoWord { .. } => "WORD",
            Mode::Space => "SPACE",
            Mode::Window => "WINDOW",
            Mode::Match => "MATCH",
            Mode::View { .. } => "VIEW",
            Mode::Prompt(kind) => kind.label(),
            Mode::Picker => "PICKER",
            Mode::Pending(p) => p.label(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptKind {
    Command,
    Search { forward: bool },
    GotoLine,
    GotoColumn { extend: bool },
    SelectRegex,
    SplitRegex,
    KeepSelections { keep: bool },
}

impl PromptKind {
    pub fn label(self) -> &'static str {
        match self {
            PromptKind::Command => "COMMAND",
            PromptKind::Search { .. } => "SEARCH",
            PromptKind::GotoLine | PromptKind::GotoColumn { .. } => "GOTO",
            PromptKind::SelectRegex | PromptKind::SplitRegex => "SELECT",
            PromptKind::KeepSelections { .. } => "SELECT",
        }
    }

    pub fn prefix(self) -> &'static str {
        match self {
            PromptKind::Command => ":",
            PromptKind::Search { forward: true } => "/",
            PromptKind::Search { forward: false } => "?",
            PromptKind::GotoLine => "goto line: ",
            PromptKind::GotoColumn { .. } => "goto column: ",
            PromptKind::SelectRegex => "select: ",
            PromptKind::SplitRegex => "split: ",
            PromptKind::KeepSelections { keep: true } => "keep: ",
            PromptKind::KeepSelections { keep: false } => "remove: ",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingKey {
    FindChar { forward: bool, till: bool },
    ReplaceChar,
    Register,
    InsertRegister,
    SurroundAdd,
    SurroundReplace { from: Option<char> },
    SurroundDelete,
    TextObject { around: bool },
    Unimpaired { open: bool },
}

impl PendingKey {
    pub fn label(self) -> &'static str {
        match self {
            PendingKey::FindChar { .. } => "FIND",
            PendingKey::ReplaceChar => "REPLACE",
            PendingKey::Register | PendingKey::InsertRegister => "REGISTER",
            PendingKey::SurroundAdd
            | PendingKey::SurroundReplace { .. }
            | PendingKey::SurroundDelete => "MATCH",
            PendingKey::TextObject { .. } => "MATCH",
            PendingKey::Unimpaired { .. } => "NORMAL",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct InputState {
    pub text: String,
    pub cursor: usize,
    pub history_idx: Option<usize>,
}

impl InputState {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_string(),
            cursor: text.chars().count(),
            history_idx: None,
        }
    }

    fn byte_at_cursor(&self) -> usize {
        self.text
            .char_indices()
            .nth(self.cursor)
            .map(|(i, _)| i)
            .unwrap_or(self.text.len())
    }

    pub fn insert_char(&mut self, c: char) {
        let at = self.byte_at_cursor();
        self.text.insert(at, c);
        self.cursor += 1;
        self.history_idx = None;
    }

    pub fn insert_str(&mut self, s: &str) {
        let at = self.byte_at_cursor();
        self.text.insert_str(at, s);
        self.cursor += s.chars().count();
        self.history_idx = None;
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let end = self.byte_at_cursor();
        let start = self
            .text
            .char_indices()
            .nth(self.cursor - 1)
            .map(|(i, _)| i)
            .unwrap_or(0);
        self.text.replace_range(start..end, "");
        self.cursor -= 1;
        self.history_idx = None;
    }

    pub fn delete(&mut self) {
        let len = self.text.chars().count();
        if self.cursor >= len {
            return;
        }
        let start = self.byte_at_cursor();
        let end = self
            .text
            .char_indices()
            .nth(self.cursor + 1)
            .map(|(i, _)| i)
            .unwrap_or(self.text.len());
        self.text.replace_range(start..end, "");
        self.history_idx = None;
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.text.chars().count());
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.text.chars().count();
    }

    pub fn kill_to_start(&mut self) {
        let end = self.byte_at_cursor();
        self.text.replace_range(0..end, "");
        self.cursor = 0;
        self.history_idx = None;
    }

    pub fn kill_to_end(&mut self) {
        let start = self.byte_at_cursor();
        self.text.truncate(start);
        self.history_idx = None;
    }

    pub fn delete_word_backward(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = self.cursor;
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        let start: usize = chars.iter().take(i).map(|c| c.len_utf8()).sum();
        let end: usize = chars.iter().take(self.cursor).map(|c| c.len_utf8()).sum();
        self.text.replace_range(start..end, "");
        self.cursor = i;
        self.history_idx = None;
    }

    pub fn delete_word_forward(&mut self) {
        let chars: Vec<char> = self.text.chars().collect();
        let n = chars.len();
        let mut i = self.cursor;
        while i < n && chars[i].is_whitespace() {
            i += 1;
        }
        while i < n && !chars[i].is_whitespace() {
            i += 1;
        }
        let start: usize = chars.iter().take(self.cursor).map(|c| c.len_utf8()).sum();
        let end: usize = chars.iter().take(i).map(|c| c.len_utf8()).sum();
        self.text.replace_range(start..end, "");
        self.history_idx = None;
    }

    pub fn move_word(&mut self, forward: bool) {
        let chars: Vec<char> = self.text.chars().collect();
        let n = chars.len();
        let mut i = self.cursor;
        if forward {
            while i < n && !chars[i].is_whitespace() {
                i += 1;
            }
            while i < n && chars[i].is_whitespace() {
                i += 1;
            }
        } else {
            while i > 0 && chars[i - 1].is_whitespace() {
                i -= 1;
            }
            while i > 0 && !chars[i - 1].is_whitespace() {
                i -= 1;
            }
        }
        self.cursor = i;
    }
}

#[derive(Clone, Debug, Default)]
pub struct Register {
    pub text: String,
    pub linewise: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Jump {
    buffer: usize,
    selections: Vec<Selection>,
    primary: usize,
}

pub const COMMAND_HELP: &[(&str, &str)] = &[
    ("w [path]", "write the current buffer"),
    ("wa", "write all modified buffers"),
    ("q", "close the current buffer"),
    ("q!", "close without saving"),
    ("wq [path]", "write and close"),
    ("wq!", "write and close without checking"),
    ("wqa", "write all and quit"),
    ("open <path>", "open a file in a new buffer"),
    ("edit [path]", "reload the file or open a path"),
    ("reload", "reload the current file from disk"),
    ("bnext", "switch to the next buffer"),
    ("bprev", "switch to the previous buffer"),
    ("b <n|name>", "pick or switch to a buffer"),
    ("bclose", "close the current buffer"),
    ("bclose!", "close without saving"),
    ("buffers", "pick an open buffer"),
    ("help", "show keybinding help in the message line"),
    ("h", "short help about soe"),
];

pub struct Editor {
    pub buffers: Vec<Buffer>,
    pub active: usize,
    pub mode: Mode,
    pub should_quit: bool,
    pub input: InputState,
    pub picker: Option<Picker>,
    pub registers: HashMap<char, Register>,
    pub active_register: char,
    pub last_picker: Option<(PickerKind, String)>,
    pub command_history: Vec<String>,
    pub search_history: Vec<String>,
    pub message: Option<String>,
    pub message_is_error: bool,
    pub search_pattern: Option<String>,
    pub search_forward: bool,
    /// OSC 52 clipboard payload produced by a yank; consumed by the terminal
    /// front end after the key has been handled.
    pub pending_osc52: Option<String>,
    /// Candidate words and labels while `g w` is waiting for input.
    pub goto_word_candidates: Vec<WordLabel>,
    /// Whether the current insert session backs the cursor up on Escape (`a`
    /// and `A`), and whether literal text has been inserted in this session.
    insert_append: bool,
    insert_typed: bool,
    pub scroll_follow: bool,
    pub viewport_height: usize,
    pub viewport_width: usize,
    pub cwd: PathBuf,
    jump_list: Vec<Jump>,
    jump_idx: Option<usize>,
    alternate_buffer: Option<usize>,
    pending_base: Mode,
    view_return: Mode,
}

impl Default for Editor {
    fn default() -> Self {
        Self::scratch()
    }
}

impl Editor {
    pub fn scratch() -> Self {
        let mut registers = HashMap::new();
        registers.insert('"', Register::default());
        registers.insert('+', Register::default());
        Self {
            buffers: vec![Buffer::new(Document::scratch())],
            active: 0,
            mode: Mode::Normal,
            should_quit: false,
            input: InputState::default(),
            picker: None,
            registers,
            active_register: '"',
            last_picker: None,
            command_history: Vec::new(),
            search_history: Vec::new(),
            message: None,
            message_is_error: false,
            search_pattern: None,
            search_forward: true,
            pending_osc52: None,
            goto_word_candidates: Vec::new(),
            insert_append: false,
            insert_typed: false,
            scroll_follow: true,
            viewport_height: 24,
            viewport_width: 80,
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            jump_list: Vec::new(),
            jump_idx: None,
            alternate_buffer: None,
            pending_base: Mode::Normal,
            view_return: Mode::Normal,
        }
    }

    /// Open the files named on the command line. With no files a scratch
    /// buffer is opened. Non-existent paths are opened as new empty files.
    pub fn with_files(paths: &[PathBuf]) -> Result<Self, String> {
        let mut app = Self::scratch();
        app.buffers.clear();
        if paths.is_empty() {
            app.buffers.push(Buffer::new(Document::scratch()));
            app.active = 0;
            return Ok(app);
        }
        for path in paths {
            let abs = absolute_path(path);
            if app
                .buffers
                .iter()
                .any(|b| b.doc.path.as_ref() == Some(&abs))
            {
                continue;
            }
            let doc = files::load_document(path)?;
            app.buffers.push(Buffer::new(doc));
        }
        app.active = 0;
        Ok(app)
    }

    // ---- basic accessors ------------------------------------------------

    pub fn buf(&self) -> &Buffer {
        &self.buffers[self.active]
    }

    pub fn buf_mut(&mut self) -> &mut Buffer {
        let active = self.active;
        &mut self.buffers[active]
    }

    pub fn set_message(&mut self, msg: impl Into<String>) {
        self.message = Some(msg.into());
        self.message_is_error = false;
    }

    pub fn set_error(&mut self, msg: impl Into<String>) {
        self.message = Some(msg.into());
        self.message_is_error = true;
    }

    pub fn clear_message(&mut self) {
        self.message = None;
        self.message_is_error = false;
    }

    pub fn mode_label(&self) -> &'static str {
        self.mode.label()
    }

    pub fn set_viewport(&mut self, height: usize, width: usize) {
        self.viewport_height = height.max(1);
        self.viewport_width = width.max(1);
    }

    /// Zero-based display column in the document marked by the ruler.
    pub fn ruler_x(&self) -> usize {
        RULER_COLUMN - 1
    }

    /// Screen x of the ruler in the current viewport, if it is visible.
    pub fn ruler_screen_x(&self) -> Option<usize> {
        let x = self.ruler_x() as isize - self.buf().scroll_left as isize;
        (x >= 0 && (x as usize) < self.viewport_width).then_some(x as usize)
    }

    pub fn has_ruler(&self) -> bool {
        self.ruler_screen_x().is_some()
    }

    fn is_select(&self) -> bool {
        matches!(self.mode, Mode::Select)
    }

    fn pending_return(&self, p: PendingKey) -> Mode {
        // Text objects, surrounds and unimpaired mappings handle their own
        // return modes; everything else returns to where it was invoked from.
        match p {
            PendingKey::TextObject { .. }
            | PendingKey::SurroundAdd
            | PendingKey::SurroundReplace { .. }
            | PendingKey::SurroundDelete => Mode::Normal,
            PendingKey::Unimpaired { .. } => self.pending_base,
            _ => self.pending_base,
        }
    }

    fn begin_pending(&mut self, p: PendingKey) {
        self.pending_base = match self.mode {
            Mode::Select => Mode::Select,
            Mode::Insert => Mode::Insert,
            _ => Mode::Normal,
        };
        self.mode = Mode::Pending(p);
    }

    // ---- jumps and buffers ---------------------------------------------

    pub fn handle_key(&mut self, key: KeyEvent) {
        if self.should_quit {
            return;
        }
        // A run of vertical motions keeps a remembered display column so tabs
        // and short lines do not cause column drift. Any other key ends it.
        if !keeps_vertical_goal(self.mode, &key) {
            self.buf_mut().vertical_goals = None;
        }
        // Only an immediate repeat of `x` in Normal/Select may extend the
        // line selections made by the previous `x` (needed to disambiguate an
        // empty line, where a cursor and a one-character line selection have
        // the same positions).
        let immediate_x = matches!(self.mode, Mode::Normal | Mode::Select)
            && !key.modifiers.contains(KeyModifiers::CONTROL)
            && !key.modifiers.contains(KeyModifiers::ALT)
            && key.code == KeyCode::Char('x');
        if !immediate_x {
            self.buf_mut().x_line_selections = None;
        }
        match self.mode {
            Mode::Picker => self.handle_picker_key(key),
            Mode::Prompt(kind) => self.handle_prompt_key(key, kind),
            Mode::Pending(pending) => self.handle_pending_key(key, pending),
            Mode::GotoWord { extend, first } => self.handle_goto_word_key(key, extend, first),
            Mode::Insert => self.handle_insert_key(key),
            _ => self.handle_normal_key(key),
        }
    }

    pub fn command_suggestions(&self) -> Vec<(&'static str, &'static str)> {
        let Mode::Prompt(PromptKind::Command) = self.mode else {
            return Vec::new();
        };
        if self.input.text.contains(char::is_whitespace) {
            return Vec::new();
        }
        let token = self.input.text.trim_start();
        COMMAND_HELP
            .iter()
            .copied()
            .filter(|(cmd, _)| {
                let name = cmd.split_whitespace().next().unwrap_or("");
                token.is_empty() || name.starts_with(token)
            })
            .collect()
    }

    pub fn status_position(&self) -> String {
        let pos = self.buf().cursor();
        format!("{}:{}", pos.line + 1, pos.col + 1)
    }

    pub fn selection_count(&self) -> usize {
        self.buf().selections.len()
    }
}

// ---- types and helpers used across the editor submodules ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WordMotion {
    NextWord,
    PrevWord,
    WordEnd,
    NextLongWord,
    PrevLongWord,
    LongWordEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CaseKind {
    Switch,
    Lower,
    Upper,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn keeps_vertical_goal(mode: Mode, key: &KeyEvent) -> bool {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let plain = !ctrl && !alt;
    match mode {
        Mode::Normal | Mode::Select => match key.code {
            KeyCode::Up
            | KeyCode::Down
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Char('j')
            | KeyCode::Char('k') => plain,
            KeyCode::Char('d') | KeyCode::Char('u') => ctrl,
            _ => false,
        },
        Mode::Goto { .. } => plain && matches!(key.code, KeyCode::Char('j') | KeyCode::Char('k')),
        Mode::Insert => {
            plain
                && matches!(
                    key.code,
                    KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown
                )
        }
        Mode::View { .. } => {
            (plain && matches!(key.code, KeyCode::PageUp | KeyCode::PageDown))
                || (ctrl
                    && matches!(
                        key.code,
                        KeyCode::Char('d')
                            | KeyCode::Char('u')
                            | KeyCode::Char('f')
                            | KeyCode::Char('b')
                    ))
        }
        _ => false,
    }
}
