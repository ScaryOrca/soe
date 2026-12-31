//! Small fuzzy pickers for files and open buffers (`Space f`, `Space F`,
//! `Space b`, `Space '`).

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::buffer::Buffer;

const MAX_FILES: usize = 5000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerKind {
    Files,
    Buffers,
    ChangedFiles,
}

#[derive(Clone, Debug)]
pub struct PickerItem {
    pub label: String,
    pub detail: String,
    pub path: Option<PathBuf>,
    pub buffer_idx: Option<usize>,
    pub modified: bool,
}

#[derive(Clone, Debug)]
pub struct FilteredItem {
    pub index: usize,
    pub score: i32,
    /// Byte positions in the label matched by the query, for highlighting.
    pub positions: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct Picker {
    pub kind: PickerKind,
    pub title: &'static str,
    pub prompt: &'static str,
    pub items: Vec<PickerItem>,
    pub filtered: Vec<FilteredItem>,
    pub query: String,
    /// Cursor position in the query, in characters.
    pub cursor: usize,
    pub selected: usize,
    pub scroll: usize,
}

impl Picker {
    pub fn files(root: &Path, query: &str) -> Self {
        let mut paths = Vec::new();
        collect_files(root, root, 0, &mut paths);
        paths.sort();
        let items = paths
            .into_iter()
            .map(|rel| {
                let abs = root.join(&rel);
                PickerItem {
                    label: rel.clone(),
                    detail: String::new(),
                    path: Some(abs),
                    buffer_idx: None,
                    modified: false,
                }
            })
            .collect();
        let mut picker = Self {
            kind: PickerKind::Files,
            title: " Open file ",
            prompt: "> ",
            items,
            filtered: Vec::new(),
            query: String::new(),
            cursor: 0,
            selected: 0,
            scroll: 0,
        };
        picker.set_query(query);
        picker
    }

    pub fn buffers(buffers: &[Buffer], active: usize, query: &str) -> Self {
        let items = buffers
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let marker = if i == active { " (current)" } else { "" };
                PickerItem {
                    label: b.doc.name(),
                    detail: format!("{}{}", b.doc.display_path(), marker),
                    path: b.doc.path.clone(),
                    buffer_idx: Some(i),
                    modified: b.doc.modified,
                }
            })
            .collect();
        let mut picker = Self {
            kind: PickerKind::Buffers,
            title: " Buffers ",
            prompt: "> ",
            items,
            filtered: Vec::new(),
            query: String::new(),
            cursor: 0,
            selected: 0,
            scroll: 0,
        };
        picker.set_query(query);
        picker
    }

    /// Changed files from `git status` in the repository containing `cwd`.
    /// Fails with a user-facing message when git is unavailable or `cwd` is not
    /// inside a Git work tree.
    pub fn changed_files(cwd: &Path, query: &str) -> Result<Self, String> {
        let top = Command::new("git")
            .arg("-C")
            .arg(cwd)
            .args(["rev-parse", "--show-toplevel"])
            .output()
            .map_err(|e| format!("Could not run git: {e}"))?;
        if !top.status.success() {
            let stderr = String::from_utf8_lossy(&top.stderr);
            let detail = stderr.trim();
            return Err(if detail.is_empty() {
                "Not inside a git repository".to_string()
            } else {
                format!("Not inside a git repository ({detail})")
            });
        }
        // Keep the repository root as raw OS bytes; it may be non-UTF-8 on Unix.
        let root = git_path_from_bytes(&top.stdout);
        let status = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["status", "--porcelain=v1", "-z", "--untracked-files=all"])
            .output()
            .map_err(|e| format!("Could not run git status: {e}"))?;
        if !status.status.success() {
            let stderr = String::from_utf8_lossy(&status.stderr);
            let detail = stderr.trim();
            return Err(if detail.is_empty() {
                "git status failed".to_string()
            } else {
                format!("git status failed: {detail}")
            });
        }
        let mut items: Vec<PickerItem> = parse_status_z(&status.stdout)
            .into_iter()
            .filter_map(|entry| {
                let path = root.join(&entry.path);
                // Submodules (and changed symlinks to directories) show up in
                // git status as directories and cannot be opened as buffers.
                if path.is_dir() {
                    return None;
                }
                Some(PickerItem {
                    label: entry.label,
                    detail: entry.detail,
                    path: Some(path),
                    buffer_idx: None,
                    modified: false,
                })
            })
            .collect();
        items.sort_by(|a, b| {
            a.label
                .to_lowercase()
                .cmp(&b.label.to_lowercase())
                .then_with(|| a.label.cmp(&b.label))
        });
        let mut picker = Self {
            kind: PickerKind::ChangedFiles,
            title: " Changed files ",
            prompt: "> ",
            items,
            filtered: Vec::new(),
            query: String::new(),
            cursor: 0,
            selected: 0,
            scroll: 0,
        };
        picker.set_query(query);
        Ok(picker)
    }

    pub fn set_query(&mut self, query: &str) {
        self.query = query.to_string();
        self.cursor = self.query.chars().count();
        self.refilter();
    }

    pub fn refilter(&mut self) {
        let scored: Vec<FilteredItem> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                fuzzy_match(&item.label, &self.query).map(|(score, positions)| FilteredItem {
                    index: i,
                    score,
                    positions,
                })
            })
            .collect();
        if !self.query.is_empty() {
            let needle = self.query.to_lowercase();
            // Lowercase each label once instead of inside every comparison.
            let mut keyed: Vec<(FilteredItem, String, bool)> = scored
                .into_iter()
                .map(|f| {
                    let lower = self.items[f.index].label.to_lowercase();
                    let starts = lower.starts_with(&needle);
                    (f, lower, starts)
                })
                .collect();
            keyed.sort_by(|a, b| {
                b.0.score
                    .cmp(&a.0.score)
                    .then_with(|| b.2.cmp(&a.2))
                    .then_with(|| a.1.len().cmp(&b.1.len()))
                    .then_with(|| a.1.cmp(&b.1))
            });
            self.filtered = keyed.into_iter().map(|(f, _, _)| f).collect();
        } else {
            let mut keyed: Vec<(FilteredItem, String)> = scored
                .into_iter()
                .map(|f| {
                    let lower = self.items[f.index].label.to_lowercase();
                    (f, lower)
                })
                .collect();
            keyed.sort_by(|a, b| a.1.cmp(&b.1));
            self.filtered = keyed.into_iter().map(|(f, _)| f).collect();
        }
        self.selected = 0;
        self.scroll = 0;
    }

    pub fn selected_item(&self) -> Option<&PickerItem> {
        self.filtered
            .get(self.selected)
            .and_then(|f| self.items.get(f.index))
    }

    pub fn move_selection(&mut self, delta: isize, page: usize) {
        let len = self.filtered.len();
        if len == 0 {
            self.selected = 0;
            return;
        }
        let cur = self.selected as isize;
        let mut next = if page > 0 {
            if delta < 0 {
                cur - page as isize
            } else {
                cur + page as isize
            }
        } else {
            cur + delta
        };
        if next < 0 {
            next = 0;
        }
        if next >= len as isize {
            next = len as isize - 1;
        }
        self.selected = next as usize;
    }

    /// Keep the selected entry inside a results viewport of `height` rows.
    pub fn ensure_selected_visible(&mut self, height: usize) {
        if height == 0 {
            self.scroll = 0;
            return;
        }
        if self.selected < self.scroll {
            self.scroll = self.selected;
        }
        if self.selected >= self.scroll + height {
            self.scroll = self.selected + 1 - height;
        }
    }

    // ---- query editing (char-index based) ------------------------------

    fn byte_at_cursor(&self) -> usize {
        self.query
            .char_indices()
            .nth(self.cursor)
            .map(|(i, _)| i)
            .unwrap_or(self.query.len())
    }

    pub fn insert_char(&mut self, c: char) {
        let at = self.byte_at_cursor();
        self.query.insert(at, c);
        self.cursor += 1;
        self.refilter();
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let end = self.byte_at_cursor();
        let start = self
            .query
            .char_indices()
            .nth(self.cursor - 1)
            .map(|(i, _)| i)
            .unwrap_or(0);
        self.query.replace_range(start..end, "");
        self.cursor -= 1;
        self.refilter();
    }

    pub fn delete(&mut self) {
        let len = self.query.chars().count();
        if self.cursor >= len {
            return;
        }
        let start = self.byte_at_cursor();
        let end = self
            .query
            .char_indices()
            .nth(self.cursor + 1)
            .map(|(i, _)| i)
            .unwrap_or(self.query.len());
        self.query.replace_range(start..end, "");
        self.refilter();
    }

    pub fn kill_to_start(&mut self) {
        let end = self.byte_at_cursor();
        self.query.replace_range(0..end, "");
        self.cursor = 0;
        self.refilter();
    }

    pub fn kill_to_end(&mut self) {
        let start = self.byte_at_cursor();
        self.query.truncate(start);
        self.refilter();
    }

    /// Delete the word before the query cursor.
    pub fn delete_word_backward(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let chars: Vec<char> = self.query.chars().collect();
        let mut i = self.cursor;
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        let start = chars.iter().take(i).map(|c| c.len_utf8()).sum::<usize>();
        let end = chars
            .iter()
            .take(self.cursor)
            .map(|c| c.len_utf8())
            .sum::<usize>();
        self.query.replace_range(start..end, "");
        self.cursor = i;
        self.refilter();
    }

    /// Delete the word after the query cursor.
    pub fn delete_word_forward(&mut self) {
        let chars: Vec<char> = self.query.chars().collect();
        let n = chars.len();
        let mut i = self.cursor;
        while i < n && chars[i].is_whitespace() {
            i += 1;
        }
        while i < n && !chars[i].is_whitespace() {
            i += 1;
        }
        if i == self.cursor {
            return;
        }
        let start = chars
            .iter()
            .take(self.cursor)
            .map(|c| c.len_utf8())
            .sum::<usize>();
        let end = chars.iter().take(i).map(|c| c.len_utf8()).sum::<usize>();
        self.query.replace_range(start..end, "");
        self.refilter();
    }

    pub fn move_word(&mut self, forward: bool) {
        let chars: Vec<char> = self.query.chars().collect();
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct StatusEntry {
    /// Raw path relative to the repository root.
    path: OsString,
    /// Escaped/display form used by the picker and fuzzy matcher.
    label: String,
    detail: String,
}

/// Git's unmerged (merge-conflict) porcelain status codes. These must be
/// reported as conflicts even when one side is `D` (deleted).
fn is_unmerged(x: char, y: char) -> bool {
    matches!(
        (x, y),
        ('D', 'D') | ('A', 'U') | ('U', 'D') | ('U', 'A') | ('D', 'U') | ('A', 'A') | ('U', 'U')
    )
}

/// Parse raw `git status --porcelain=v1 -z --untracked-files=all` bytes into
/// entries. Deleted files are omitted, except unmerged/conflicted entries
/// (including `DD`, `UD`, `DU`), which are always listed as conflicts.
/// Rename/copy entries use the destination path and consume the extra original
/// path record. Paths stay as raw OS strings so non-UTF-8 Unix filenames work.
fn parse_status_z(output: &[u8]) -> Vec<StatusEntry> {
    let mut entries = Vec::new();
    let mut records = output.split(|&b| b == 0);
    while let Some(record) = records.next() {
        if record.len() < 4 {
            continue;
        }
        let x = record[0] as char;
        let y = record[1] as char;
        let path_bytes = &record[3..];
        // In -z mode renames/copies are followed by a second NUL-terminated
        // record containing the original path.
        if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            let _original_path = records.next();
        }
        if path_bytes.is_empty() {
            continue;
        }
        let conflict = is_unmerged(x, y);
        if !conflict && (x == 'D' || y == 'D') {
            continue;
        }
        let path = os_string_from_git_bytes(path_bytes);
        let label = display_label(&path);
        entries.push(StatusEntry {
            path,
            label,
            detail: status_description(x, y, conflict).to_string(),
        });
    }
    entries
}

fn status_description(x: char, y: char, conflict: bool) -> &'static str {
    if conflict {
        return "conflicted";
    }
    match (x, y) {
        ('?', '?') => "untracked",
        ('A', ' ') => "added",
        ('A', _) => "added, modified",
        ('M', ' ') => "staged modification",
        ('M', _) => "staged + unstaged",
        (' ', 'M') => "modified",
        (' ', 'T') | ('T', _) => "type changed",
        ('R', ' ') => "renamed",
        ('R', _) => "renamed, modified",
        ('C', ' ') => "copied",
        ('C', _) => "copied, modified",
        _ => "changed",
    }
}

/// Trim the line ending git adds to `rev-parse --show-toplevel` without
/// disturbing raw bytes (or trailing spaces) in the path itself.
fn git_path_from_bytes(mut bytes: &[u8]) -> PathBuf {
    while matches!(bytes.last(), Some(b'\n' | b'\r')) {
        bytes = &bytes[..bytes.len() - 1];
    }
    PathBuf::from(os_string_from_git_bytes(bytes))
}

#[cfg(unix)]
fn os_string_from_git_bytes(bytes: &[u8]) -> OsString {
    use std::os::unix::ffi::OsStringExt;
    OsString::from_vec(bytes.to_vec())
}

#[cfg(not(unix))]
fn os_string_from_git_bytes(bytes: &[u8]) -> OsString {
    OsString::from(String::from_utf8_lossy(bytes).into_owned())
}

/// Render a path for the picker. On Unix the raw bytes are decoded directly:
/// invalid UTF-8 bytes become `\xHH` escapes, and literal backslashes are
/// doubled, so two distinct byte sequences can never collapse to the same
/// display label. Control characters such as newlines are escaped too so they
/// cannot corrupt the terminal layout. The raw `path` is used for opening.
#[cfg(unix)]
fn display_label(path: &OsStr) -> String {
    use std::os::unix::ffi::OsStrExt;

    fn push_escaped_chars(out: &mut String, text: &str) {
        for c in text.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                c if c.is_control() => {
                    for escaped in c.escape_default() {
                        out.push(escaped);
                    }
                }
                c => out.push(c),
            }
        }
    }

    let bytes = path.as_bytes();
    let mut out = String::new();
    let mut i = 0usize;
    while i < bytes.len() {
        match std::str::from_utf8(&bytes[i..]) {
            Ok(valid) => {
                push_escaped_chars(&mut out, valid);
                break;
            }
            Err(err) => {
                let valid_len = err.valid_up_to();
                if valid_len > 0 {
                    if let Ok(valid) = std::str::from_utf8(&bytes[i..i + valid_len]) {
                        push_escaped_chars(&mut out, valid);
                    }
                    i += valid_len;
                }
                let invalid_len = err.error_len().unwrap_or(bytes.len() - i);
                for byte in &bytes[i..i + invalid_len] {
                    out.push_str(&format!("\\x{byte:02X}"));
                }
                i += invalid_len;
            }
        }
    }
    out
}

#[cfg(not(unix))]
fn display_label(path: &OsStr) -> String {
    let lossy = path.to_string_lossy();
    let mut out = String::with_capacity(lossy.len());
    for c in lossy.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {
                for escaped in c.escape_default() {
                    out.push(escaped);
                }
            }
            c => out.push(c),
        }
    }
    out
}

fn collect_files(root: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) {
    if depth > 16 || out.len() >= MAX_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        if out.len() >= MAX_FILES {
            break;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if matches!(
            name.as_str(),
            "target" | "node_modules" | "dist" | "build" | "vendor"
        ) {
            continue;
        }
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            collect_files(root, &path, depth + 1, out);
        } else if ft.is_file() || ft.is_symlink() {
            if let Ok(rel) = path.strip_prefix(root) {
                let mut label = String::new();
                for comp in rel.components() {
                    if !label.is_empty() {
                        label.push('/');
                    }
                    label.push_str(&comp.as_os_str().to_string_lossy());
                }
                if !label.is_empty() {
                    out.push(label);
                }
            }
        }
    }
}

/// Case-insensitive subsequence fuzzy match. Returns a score and the byte
/// offsets in `text` of matched characters. Consecutive characters and matches
/// after a path separator or at a word start score higher.
pub fn fuzzy_match(text: &str, query: &str) -> Option<(i32, Vec<usize>)> {
    if query.is_empty() {
        return Some((0, Vec::new()));
    }
    let text_chars: Vec<(usize, char)> = text.char_indices().collect();
    let query_chars: Vec<char> = query.chars().collect();
    let mut positions = Vec::with_capacity(query_chars.len());
    let mut score = 0i32;
    let mut ti = 0usize;
    let mut last_match: Option<usize> = None;
    for &qc in &query_chars {
        let lower = qc.to_lowercase().next().unwrap_or(qc);
        let mut found = None;
        while ti < text_chars.len() {
            let (byte_idx, tc) = text_chars[ti];
            let tl = tc.to_lowercase().next().unwrap_or(tc);
            if tl == lower {
                found = Some((ti, byte_idx, tc));
                break;
            }
            ti += 1;
        }
        let (idx, byte_idx, tc) = found?;
        score += 10;
        if let Some(last) = last_match {
            if idx == last + 1 {
                score += 18;
            } else {
                // Prefer matches closer together.
                score -= ((idx - last - 1) as i32).min(12);
            }
        }
        let prev = if idx == 0 {
            None
        } else {
            text_chars.get(idx - 1).map(|(_, c)| *c)
        };
        if idx == 0
            || matches!(
                prev,
                Some('/') | Some('_') | Some('-') | Some(' ') | Some('.')
            )
        {
            score += 14;
        }
        if tc.is_uppercase() && qc.is_uppercase() {
            score += 2;
        }
        positions.push(byte_idx);
        last_match = Some(idx);
        ti = idx + 1;
    }
    // Slightly prefer shorter labels when scores tie.
    score -= (text_chars.len() as i32) / 8;
    // Basename matches get a bonus.
    if let Some(base) = text.rsplit('/').next() {
        if let Some(base_score) = fuzzy_match_basic(base, query) {
            score += base_score;
        }
    }
    Some((score, positions))
}

fn fuzzy_match_basic(text: &str, query: &str) -> Option<i32> {
    let mut chars = text.chars().flat_map(char::to_lowercase);
    let mut score = 0;
    for q in query.chars().flat_map(char::to_lowercase) {
        let mut steps = 0;
        loop {
            match chars.next() {
                Some(c) if c == q => {
                    score += 5 - steps.min(4);
                    break;
                }
                Some(_) => steps += 1,
                None => return None,
            }
        }
    }
    Some(score)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcelain_status_parsing_handles_renames_deletions_and_untracked_files() {
        let output = concat!(
            " M src/main.rs\0",
            "?? new file.txt\0",
            "A  added.txt\0",
            "R  renamed.txt\0old.txt\0",
            " D deleted.txt\0",
            "MM both.txt\0",
            "C  copied.txt\0source.txt\0",
        );
        let parsed = parse_status_z(output.as_bytes());
        let summary: Vec<(String, String)> = parsed
            .into_iter()
            .map(|entry| (entry.label, entry.detail))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("src/main.rs".to_string(), "modified".to_string()),
                ("new file.txt".to_string(), "untracked".to_string()),
                ("added.txt".to_string(), "added".to_string()),
                ("renamed.txt".to_string(), "renamed".to_string()),
                ("both.txt".to_string(), "staged + unstaged".to_string()),
                ("copied.txt".to_string(), "copied".to_string()),
            ]
        );
    }

    #[test]
    fn porcelain_status_parsing_includes_every_merge_conflict_status() {
        // All seven unmerged XY codes, including the three containing a `D`
        // that must not be mistaken for ordinary deletions.
        let output = concat!(
            "DD both_deleted.txt\0",
            "AU added_by_us.txt\0",
            "UD deleted_by_them.txt\0",
            "UA added_by_them.txt\0",
            "DU deleted_by_us.txt\0",
            "AA both_added.txt\0",
            "UU both_modified.txt\0",
            " D ordinary_deleted.txt\0",
        );
        let parsed = parse_status_z(output.as_bytes());
        let summary: Vec<(String, String)> = parsed
            .into_iter()
            .map(|entry| (entry.label, entry.detail))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("both_deleted.txt".to_string(), "conflicted".to_string()),
                ("added_by_us.txt".to_string(), "conflicted".to_string()),
                ("deleted_by_them.txt".to_string(), "conflicted".to_string()),
                ("added_by_them.txt".to_string(), "conflicted".to_string()),
                ("deleted_by_us.txt".to_string(), "conflicted".to_string()),
                ("both_added.txt".to_string(), "conflicted".to_string()),
                ("both_modified.txt".to_string(), "conflicted".to_string()),
            ]
        );
    }

    #[test]
    fn porcelain_status_parsing_keeps_raw_paths_and_escapes_control_characters() {
        let output = b"?? weird \"name\"\nline\tbreak.txt\0";
        let parsed = parse_status_z(output);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].label, "weird \"name\"\\nline\\tbreak.txt");
        assert_eq!(
            parsed[0].path,
            OsString::from("weird \"name\"\nline\tbreak.txt")
        );
    }

    #[cfg(unix)]
    #[test]
    fn porcelain_status_parsing_preserves_non_utf8_unix_paths() {
        use std::os::unix::ffi::OsStringExt;

        let output = b"?? bad\xFFname.txt\0?? bad\xFEname.txt\0?? slash\\xFF.txt\0 M other.txt\0";
        let parsed = parse_status_z(output);
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].label, "bad\\xFFname.txt");
        assert_eq!(parsed[0].path.clone().into_vec(), b"bad\xFFname.txt");
        assert_eq!(parsed[1].label, "bad\\xFEname.txt");
        assert_eq!(parsed[1].path.clone().into_vec(), b"bad\xFEname.txt");
        // A literal backslash in a valid UTF-8 name is doubled, so it cannot
        // collide with the escape sequence for an invalid byte.
        assert_eq!(parsed[2].label, "slash\\\\xFF.txt");
        assert_eq!(parsed[2].path, OsString::from("slash\\xFF.txt"));
        assert_eq!(parsed[3].label, "other.txt");
        assert_eq!(
            parsed
                .iter()
                .map(|entry| entry.label.as_str())
                .collect::<std::collections::HashSet<_>>()
                .len(),
            4
        );
    }

    #[test]
    fn fuzzy_matches_subsequences() {
        assert!(fuzzy_match("src/main.rs", "smr").is_some());
        assert!(fuzzy_match("src/main.rs", "zzz").is_none());
        let (_, pos) = fuzzy_match("abc", "ac").unwrap();
        assert_eq!(pos, vec![0, 2]);
    }

    #[test]
    fn fuzzy_prefers_basename() {
        let a = fuzzy_match("zzz/main.rs", "main").unwrap().0;
        let b = fuzzy_match("main/zzz.rs", "main").unwrap().0;
        assert!(a > b);
    }

    #[test]
    fn query_editing_handles_words_and_unicode() {
        let mut p = Picker {
            kind: PickerKind::Files,
            title: " Open file ",
            prompt: "> ",
            items: Vec::new(),
            filtered: Vec::new(),
            query: "héllo wörld".to_string(),
            cursor: "héllo wörld".chars().count(),
            selected: 0,
            scroll: 0,
        };
        p.delete_word_backward();
        assert_eq!(p.query, "héllo ");
        p.delete_word_forward();
        assert_eq!(p.query, "héllo ");
        p.cursor = 0;
        p.delete_word_forward();
        assert_eq!(p.query, " ");
        p.insert_char('é');
        assert_eq!(p.query, "é ");
        assert_eq!(p.cursor, 1);
        p.delete();
        assert_eq!(p.query, "é");
    }
}
