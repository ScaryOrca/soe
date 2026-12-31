//! Ex-command execution, prompt input/history/completion, and picker glue.

use super::files::load_document;
use super::*;
use crate::motions;

impl Editor {
    pub(super) fn execute_command(&mut self, raw: &str) {
        let raw = raw.trim();
        if raw.is_empty() {
            return;
        }
        let (cmd, rest) = match raw.split_once(char::is_whitespace) {
            Some((c, r)) => (c, r.trim()),
            None => (raw, ""),
        };
        let unquote = |s: &str| -> String {
            let s = s.trim();
            if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
                || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
            {
                s[1..s.len() - 1].to_string()
            } else {
                s.to_string()
            }
        };
        let resolve = |s: &str| -> PathBuf {
            let p = PathBuf::from(&s);
            if p.is_absolute() {
                p
            } else {
                self.cwd.join(p)
            }
        };
        match cmd {
            "w" | "write" | "w!" | "write!" => {
                let path = if rest.is_empty() {
                    None
                } else {
                    Some(resolve(&unquote(rest)))
                };
                self.save_current(path.as_deref());
            }
            "wa" | "wall" | "wa!" => {
                self.write_all();
            }
            "q" | "quit" => {
                self.close_current(false);
            }
            "q!" | "quit!" => {
                self.close_current(true);
            }
            "wq" | "x" | "xit" => {
                if rest.is_empty() {
                    if self.save_current(None) {
                        self.close_current(true);
                    }
                } else if self.save_current(Some(&resolve(&unquote(rest)))) {
                    self.close_current(true);
                }
            }
            "wq!" | "x!" | "xit!" => {
                if rest.is_empty() {
                    if self.buf().doc.path.is_some() {
                        if !self.buf().doc.modified || self.save_current(None) {
                            self.close_current(true);
                        }
                    } else {
                        self.close_current(true);
                    }
                } else {
                    let path = resolve(&unquote(rest));
                    if self.save_current(Some(&path)) {
                        self.close_current(true);
                    }
                }
            }
            "wqa" | "wqall" | "xa" | "xall" => {
                if self.write_all() {
                    self.should_quit = true;
                }
            }
            "wqa!" | "wqall!" => {
                self.should_quit = true;
            }
            "o" | "open" => {
                if rest.is_empty() {
                    self.set_error("Usage: :open <path>");
                } else {
                    let path = resolve(&unquote(rest));
                    self.open_file(&path, true);
                }
            }
            "e" | "edit" | "reload" => {
                if rest.is_empty() {
                    let Some(path) = self.buf().doc.path.clone() else {
                        self.set_error("Buffer has no file name");
                        return;
                    };
                    if self.buf().doc.modified {
                        self.set_error("Unsaved changes (save first or use :q! and reopen)");
                        return;
                    }
                    match load_document(&path) {
                        Ok(doc) => {
                            let cur = self.buf().cursor();
                            let b = self.buf_mut();
                            b.doc = doc;
                            b.undo_stack.clear();
                            b.redo_stack.clear();
                            b.insert_tx = None;
                            b.set_cursor(cur);
                            b.normalize();
                            self.set_message(format!("Reloaded {}", path.display()));
                        }
                        Err(e) => self.set_error(e),
                    }
                } else {
                    let path = resolve(&unquote(rest));
                    self.open_file(&path, true);
                }
            }
            "bn" | "bnext" => self.next_buffer(),
            "bp" | "bprev" => self.prev_buffer(),
            "b" | "buffer" => {
                if rest.is_empty() {
                    self.open_buffer_picker();
                } else if let Ok(n) = rest.parse::<usize>() {
                    if n >= 1 && n <= self.buffers.len() {
                        self.switch_to_buffer(n - 1, true);
                    } else {
                        self.set_error(format!("No buffer {n}"));
                    }
                } else {
                    let needle = unquote(rest);
                    if let Some(i) = self
                        .buffers
                        .iter()
                        .position(|b| b.doc.name() == needle || b.doc.display_path() == needle)
                    {
                        self.switch_to_buffer(i, true);
                    } else {
                        self.set_error(format!("No buffer named {needle}"));
                    }
                }
            }
            "bd" | "bclose" | "bdelete" => {
                self.close_current(false);
            }
            "bd!" | "bclose!" | "bdelete!" => {
                self.close_current(true);
            }
            "ls" | "buffers" | "buf" => self.open_buffer_picker(),
            "help" => self.set_message(
                "i/a insert · v select · d/c/y · p/P paste · u/U undo/redo · / ? search · n/N · g goto · Space pickers/actions · : commands",
            ),
            "h" => self.set_message(
                "soe: Helix-style modal editor. Press : then Tab for command help. README.md lists every binding.",
            ),
            "set" | "theme" | "format" | "fmt" | "sort" => {
                self.set_message(format!(":{cmd} is not supported in soe"));
            }
            _ => self.set_error(format!("Unknown command: {cmd}")),
        }
    }

    pub(super) fn open_prompt(&mut self, kind: PromptKind, initial: &str) {
        self.input = InputState::new(initial);
        self.picker = None;
        self.mode = Mode::Prompt(kind);
        self.scroll_follow = true;
    }

    pub(super) fn prompt_history(&self, kind: PromptKind) -> &Vec<String> {
        match kind {
            PromptKind::Command => &self.command_history,
            PromptKind::Search { .. } => &self.search_history,
            _ => &self.command_history,
        }
    }

    pub(super) fn history_enabled(kind: PromptKind) -> bool {
        matches!(kind, PromptKind::Command | PromptKind::Search { .. })
    }

    pub(super) fn history_up(&mut self, kind: PromptKind) {
        if !Self::history_enabled(kind) {
            return;
        }
        let len = self.prompt_history(kind).len();
        if len == 0 {
            return;
        }
        let next = match self.input.history_idx {
            None => len - 1,
            Some(i) if i > 0 => i - 1,
            Some(i) => i,
        };
        self.input.history_idx = Some(next);
        let text = self.prompt_history(kind)[next].clone();
        self.input.text = text.clone();
        self.input.cursor = text.chars().count();
    }

    pub(super) fn history_down(&mut self, kind: PromptKind) {
        if !Self::history_enabled(kind) {
            return;
        }
        let len = self.prompt_history(kind).len();
        let Some(i) = self.input.history_idx else {
            return;
        };
        if i + 1 >= len {
            self.input.history_idx = None;
            self.input.text.clear();
            self.input.cursor = 0;
        } else {
            let next = i + 1;
            self.input.history_idx = Some(next);
            let text = self.prompt_history(kind)[next].clone();
            self.input.text = text.clone();
            self.input.cursor = text.chars().count();
        }
    }

    pub(super) fn complete_command(&mut self) {
        let text = self.input.text.clone();
        let trimmed_start = text.trim_start();
        let leading = text.len() - trimmed_start.len();
        if trimmed_start.contains(char::is_whitespace) {
            return;
        }
        let token = trimmed_start;
        if token.is_empty() {
            return;
        }
        // All command names, with duplicates (e.g. `w` and `w [path]`) removed.
        let mut names: Vec<&str> = COMMAND_HELP
            .iter()
            .map(|(cmd, _)| cmd.split_whitespace().next().unwrap_or(""))
            .collect();
        names.sort_unstable();
        names.dedup();
        let candidates_for = |prefix: &str| -> Vec<&str> {
            names
                .iter()
                .copied()
                .filter(|c| c.starts_with(prefix))
                .collect()
        };
        let candidates = candidates_for(token);
        if candidates.is_empty() {
            return;
        }
        // Complete the longest common prefix first.
        let lcp = candidates.iter().fold(candidates[0].to_string(), |acc, c| {
            acc.chars()
                .zip(c.chars())
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| a)
                .collect()
        });
        let replacement = if lcp.len() > token.len() {
            lcp
        } else {
            // Already a complete command name: cycle through all commands
            // sharing its shortest prefix that has more than one match. This
            // lets Tab repeatedly cycle e.g. b -> bclose -> bnext -> bprev ->
            // b instead of getting stuck on the first completion.
            let mut cycle = candidates_for(token);
            if cycle.len() == 1 {
                let chars: Vec<char> = token.chars().collect();
                // Start with the shortest prefix, so cycling covers the whole
                // command family (e.g. all `b...` commands) rather than only a
                // narrow sub-prefix such as `bclose` / `bclose!`.
                for end in 1..chars.len() {
                    let prefix: String = chars[..end].iter().collect();
                    let group = candidates_for(&prefix);
                    if group.len() > 1 {
                        cycle = group;
                        break;
                    }
                }
            }
            let cur = cycle.iter().position(|c| *c == token).unwrap_or(0);
            cycle[(cur + 1) % cycle.len()].to_string()
        };
        let rest = trimmed_start[token.len()..].to_string();
        let mut new_text = " ".repeat(leading);
        new_text.push_str(&replacement);
        new_text.push_str(&rest);
        self.input.text = new_text.clone();
        self.input.cursor = new_text.chars().count();
    }

    pub(super) fn submit_prompt(&mut self, kind: PromptKind) {
        let text = self.input.text.clone();
        self.mode = Mode::Normal;
        self.input = InputState::default();
        match kind {
            PromptKind::Command => {
                let trimmed = text.trim().to_string();
                if !trimmed.is_empty() {
                    self.command_history.retain(|c| c != &trimmed);
                    self.command_history.push(trimmed.clone());
                }
                self.execute_command(&trimmed);
            }
            PromptKind::Search { forward } => {
                if text.is_empty() {
                    if self.search_pattern.is_some() {
                        self.search_next(true);
                    }
                } else {
                    self.search_from_prompt(&text, forward);
                }
            }
            PromptKind::GotoLine => {
                self.mode = Mode::Normal;
                let target = if text.trim().is_empty() {
                    motions::file_start()
                } else {
                    match text.trim().parse::<usize>() {
                        Ok(n) => {
                            let line = n.saturating_sub(1).min(self.buf().doc.line_count() - 1);
                            Pos::new(line, 0)
                        }
                        Err(_) => {
                            self.set_error(format!("Not a line number: {}", text.trim()));
                            return;
                        }
                    }
                };
                self.begin_jump();
                self.apply_goto_target(target, false);
                self.end_jump();
            }
            PromptKind::GotoColumn { extend } => {
                let line = self.buf().primary().head.line;
                let col = if text.trim().is_empty() {
                    0
                } else {
                    match text.trim().parse::<usize>() {
                        Ok(n) => n.saturating_sub(1).min(self.buf().doc.line_len(line)),
                        Err(_) => {
                            self.set_error(format!("Not a column number: {}", text.trim()));
                            self.mode = Mode::Normal;
                            return;
                        }
                    }
                };
                self.apply_goto_target(Pos::new(line, col), extend);
                // A goto motion started from Select mode returns to Select.
                self.mode = if extend { Mode::Select } else { Mode::Normal };
            }
            PromptKind::SelectRegex
            | PromptKind::SplitRegex
            | PromptKind::KeepSelections { .. } => {
                self.apply_regex_prompt(kind, &text);
            }
        }
    }

    // ---- pickers --------------------------------------------------------

    pub(super) fn open_file_picker(&mut self) {
        // A fresh picker starts with an empty query. `Space '` is the way to
        // reopen the previous picker with its query intact.
        let picker = Picker::files(&self.cwd, "");
        self.last_picker = Some((PickerKind::Files, String::new()));
        self.picker = Some(picker);
        self.mode = Mode::Picker;
        self.input = InputState::default();
    }

    pub(super) fn open_buffer_picker(&mut self) {
        let picker = Picker::buffers(&self.buffers, self.active, "");
        self.last_picker = Some((PickerKind::Buffers, String::new()));
        self.picker = Some(picker);
        self.mode = Mode::Picker;
        self.input = InputState::default();
    }

    pub(super) fn open_changed_files_picker(&mut self) {
        match Picker::changed_files(&self.cwd, "") {
            Ok(picker) => {
                self.last_picker = Some((PickerKind::ChangedFiles, String::new()));
                self.picker = Some(picker);
                self.mode = Mode::Picker;
                self.input = InputState::default();
            }
            Err(e) => {
                self.picker = None;
                self.mode = Mode::Normal;
                self.set_error(e);
            }
        }
    }

    pub(super) fn reopen_last_picker(&mut self) {
        let Some((kind, query)) = self.last_picker.clone() else {
            self.set_message("No last picker");
            return;
        };
        let picker = match kind {
            PickerKind::Files => Picker::files(&self.cwd, &query),
            PickerKind::Buffers => Picker::buffers(&self.buffers, self.active, &query),
            PickerKind::ChangedFiles => match Picker::changed_files(&self.cwd, &query) {
                Ok(picker) => picker,
                Err(e) => {
                    self.picker = None;
                    self.mode = Mode::Normal;
                    self.set_error(e);
                    return;
                }
            },
        };
        self.picker = Some(picker);
        self.mode = Mode::Picker;
    }

    pub(super) fn close_picker(&mut self) {
        if let Some(p) = self.picker.take() {
            self.last_picker = Some((p.kind, p.query));
        }
        self.mode = Mode::Normal;
    }

    pub(super) fn picker_confirm(&mut self) {
        let Some(picker) = self.picker.take() else {
            self.mode = Mode::Normal;
            return;
        };
        let Some(item) = picker.selected_item().cloned() else {
            self.picker = Some(picker);
            self.set_message("No matching entries");
            return;
        };
        self.last_picker = Some((picker.kind, picker.query.clone()));
        match picker.kind {
            PickerKind::Files | PickerKind::ChangedFiles => {
                self.mode = Mode::Normal;
                if let Some(path) = item.path {
                    self.open_file(&path, true);
                }
            }
            PickerKind::Buffers => {
                self.mode = Mode::Normal;
                if let Some(idx) = item.buffer_idx {
                    self.switch_to_buffer(idx, true);
                }
            }
        }
    }

    // ---- input: top-level dispatch -------------------------------------
}
