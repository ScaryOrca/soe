//! File and buffer lifecycle, jumplist, and register storage.

use super::*;

impl Editor {
    pub(super) fn current_jump(&self) -> Jump {
        Jump {
            buffer: self.active,
            selections: self.buf().selections.clone(),
            primary: self.buf().primary,
        }
    }

    pub(super) fn begin_jump(&mut self) {
        let cur = self.current_jump();
        if let Some(idx) = self.jump_idx {
            self.jump_list.truncate(idx + 1);
        }
        if self.jump_list.last() != Some(&cur) {
            self.jump_list.push(cur);
        }
    }

    pub(super) fn end_jump(&mut self) {
        let cur = self.current_jump();
        if let Some(idx) = self.jump_idx {
            self.jump_list.truncate(idx + 1);
        }
        if self.jump_list.last() != Some(&cur) {
            self.jump_list.push(cur);
        }
        self.jump_idx = Some(self.jump_list.len().saturating_sub(1));
    }

    pub(super) fn go_to_jump(&mut self, jump: Jump) -> bool {
        if jump.buffer >= self.buffers.len() {
            return false;
        }
        self.buffers[self.active].insert_tx = None;
        self.active = jump.buffer;
        self.mode = Mode::Normal;
        self.picker = None;
        self.goto_word_candidates.clear();
        {
            let b = self.buf_mut();
            b.selections = jump.selections;
            b.primary = jump.primary.min(b.selections.len().saturating_sub(1));
            b.vertical_goals = None;
            b.x_line_selections = None;
            b.normalize();
        }
        self.scroll_follow = true;
        true
    }

    pub fn jump_back(&mut self) {
        let Some(idx) = self.jump_idx else {
            if self.jump_list.is_empty() {
                self.set_message("Jump list is empty");
                return;
            }
            let last = self.jump_list.len() - 1;
            let jump = self.jump_list[last].clone();
            self.jump_idx = Some(last);
            self.go_to_jump(jump);
            return;
        };
        if idx == 0 {
            self.set_message("Already at the oldest jump");
            return;
        }
        let mut target = idx - 1;
        loop {
            if self.go_to_jump(self.jump_list[target].clone()) {
                self.jump_idx = Some(target);
                return;
            }
            if target == 0 {
                self.set_message("No older jump is available");
                return;
            }
            target -= 1;
        }
    }

    pub fn jump_forward(&mut self) {
        let Some(idx) = self.jump_idx else {
            self.set_message("Already at the newest jump");
            return;
        };
        let mut target = idx + 1;
        while target < self.jump_list.len() {
            if self.go_to_jump(self.jump_list[target].clone()) {
                self.jump_idx = Some(target);
                return;
            }
            target += 1;
        }
        self.set_message("Already at the newest jump");
    }

    pub fn switch_to_buffer(&mut self, idx: usize, record_jump: bool) {
        if idx >= self.buffers.len() {
            return;
        }
        if idx != self.active {
            if record_jump {
                self.begin_jump();
            }
            self.alternate_buffer = Some(self.active);
            self.active = idx;
            if record_jump {
                self.end_jump();
            }
        }
        self.mode = Mode::Normal;
        self.picker = None;
        self.input = InputState::default();
        self.scroll_follow = true;
    }

    /// Open `path` and make it the active buffer. If the file is already open
    /// its buffer is focused instead.
    pub fn open_file(&mut self, path: &Path, record_jump: bool) -> bool {
        let abs = absolute_path(path);
        if let Some(i) = self
            .buffers
            .iter()
            .position(|b| b.doc.path.as_ref() == Some(&abs))
        {
            self.switch_to_buffer(i, record_jump);
            return true;
        }
        match load_document(path) {
            Ok(doc) => {
                let name = doc.name();
                self.buffers.push(Buffer::new(doc));
                let idx = self.buffers.len() - 1;
                self.switch_to_buffer(idx, record_jump);
                self.set_message(format!("Opened {name}"));
                true
            }
            Err(e) => {
                self.set_error(e);
                false
            }
        }
    }

    pub fn close_current(&mut self, force: bool) -> bool {
        if self.buf().doc.modified && !force {
            self.set_error("Unsaved changes (use :q! to discard)");
            return false;
        }
        if self.buffers.len() <= 1 {
            self.should_quit = true;
            return true;
        }
        self.buffers.remove(self.active);
        if self.active >= self.buffers.len() {
            self.active = self.buffers.len() - 1;
        }
        self.jump_list.clear();
        self.jump_idx = None;
        self.alternate_buffer = None;
        self.mode = Mode::Normal;
        self.picker = None;
        self.input = InputState::default();
        self.scroll_follow = true;
        true
    }

    pub fn save_current(&mut self, path: Option<&Path>) -> bool {
        // Save-as must not silently create two buffers for the same file. The
        // other buffer would keep its own undo history and could overwrite the
        // file again later.
        if let Some(target) = path {
            let abs = absolute_path(target);
            if let Some(other) = self
                .buffers
                .iter()
                .enumerate()
                .find(|(i, b)| *i != self.active && b.doc.path.as_ref() == Some(&abs))
            {
                self.set_error(format!(
                    "{} is already open in buffer {}",
                    abs.display(),
                    other.0 + 1
                ));
                return false;
            }
        }
        let result = self.buf_mut().doc.save(path);
        match result {
            Ok(written) => {
                self.buf_mut().mark_saved();
                self.set_message(format!("wrote {}", written.display()));
                true
            }
            Err(e) => {
                if e.kind() == std::io::ErrorKind::InvalidInput {
                    self.set_error("No file name (use :w <path>)");
                } else {
                    self.set_error(format!("Could not save: {e}"));
                }
                false
            }
        }
    }

    pub fn write_all(&mut self) -> bool {
        let mut ok = true;
        for i in 0..self.buffers.len() {
            if !self.buffers[i].doc.modified {
                continue;
            }
            if self.buffers[i].doc.path.is_none() {
                self.set_error(format!(
                    "Buffer {} has no file name (use :w <path> while it is active)",
                    i + 1
                ));
                ok = false;
                continue;
            }
            let result = self.buffers[i].doc.save(None);
            match result {
                Ok(_) => self.buffers[i].mark_saved(),
                Err(e) => {
                    self.set_error(format!("Could not save buffer {}: {e}", i + 1));
                    ok = false;
                }
            }
        }
        if ok {
            self.set_message("wrote all modified buffers");
        }
        ok
    }

    // ---- register helpers ----------------------------------------------

    pub fn set_register(&mut self, name: char, text: String, linewise: bool) {
        if name == '+' {
            self.pending_osc52 = Some(text.clone());
        }
        self.registers.insert(name, Register { text, linewise });
    }

    pub fn get_register(&self, name: char) -> Option<&Register> {
        self.registers.get(&name)
    }

    pub(super) fn next_buffer(&mut self) {
        if self.buffers.len() > 1 {
            let next = (self.active + 1) % self.buffers.len();
            self.switch_to_buffer(next, true);
        }
    }

    pub(super) fn prev_buffer(&mut self) {
        if self.buffers.len() > 1 {
            let prev = (self.active + self.buffers.len() - 1) % self.buffers.len();
            self.switch_to_buffer(prev, true);
        }
    }

    // ---- prompts --------------------------------------------------------
}

pub(super) fn load_document(path: &Path) -> Result<Document, String> {
    if path.is_dir() {
        return Err(format!("{} is a directory", path.display()));
    }
    match Document::open(path) {
        Ok(doc) => Ok(doc),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut doc = Document::from_text("");
            doc.path = Some(absolute_path(path));
            Ok(doc)
        }
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}
