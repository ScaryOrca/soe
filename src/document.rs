//! Text storage for soe.
//!
//! A document is a list of lines without their line terminators. Editing is
//! performed on a flat character buffer internally; that keeps range edits,
//! multi-cursor inserts and pastes simple and exact. The line list is rebuilt
//! after every edit.

use std::borrow::Cow;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Persistent line storage: the outer `Arc` lets snapshots and undo/redo share
/// the whole line table in O(1), and each line is itself an `Arc<str>` so
/// unchanged lines are shared even after an edit copies the pointer table.
pub type LineList = Arc<Vec<Arc<str>>>;

/// A position in the document. `col` is a character index and may equal the
/// line length, which denotes the newline / end-of-line position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

impl Pos {
    pub const fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    fn as_str(self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::Crlf => "\r\n",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Document {
    pub lines: LineList,
    pub path: Option<PathBuf>,
    pub modified: bool,
    pub line_ending: LineEnding,
    /// Where the most recent edit happened, for `g.`.
    pub last_modified: Option<Pos>,
}

impl Document {
    /// An empty, unnamed buffer.
    pub fn scratch() -> Self {
        Self {
            lines: Arc::new(vec![Arc::from("")]),
            path: None,
            modified: false,
            line_ending: LineEnding::Lf,
            last_modified: None,
        }
    }

    /// Build a document from arbitrary text. Used by tests and by file loading.
    pub fn from_text(text: &str) -> Self {
        let line_ending = if text.contains("\r\n") {
            LineEnding::Crlf
        } else {
            LineEnding::Lf
        };
        let normalized = Self::normalized_text(text);
        let flat: Vec<char> = normalized.chars().collect();
        Self {
            lines: Arc::new(split_flat(&flat)),
            path: None,
            modified: false,
            line_ending,
            last_modified: None,
        }
    }

    pub fn open(path: &Path) -> io::Result<Self> {
        let bytes = fs::read(path)?;
        let text = String::from_utf8(bytes).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} is not valid UTF-8", path.display()),
            )
        })?;
        let mut doc = Self::from_text(&text);
        doc.path = Some(absolute_path(path));
        Ok(doc)
    }

    /// The full document text, using the document's original line ending.
    pub fn text(&self) -> String {
        join_lines(&self.lines, self.line_ending.as_str())
    }

    /// Mutable access to the line table with copy-on-write: snapshots and undo
    /// entries that still share the old table keep it untouched, while this
    /// document gets a fresh pointer table. Individual unchanged line strings
    /// remain shared.
    fn lines_mut(&mut self) -> &mut Vec<Arc<str>> {
        Arc::make_mut(&mut self.lines)
    }

    /// Replace one line with new text, sharing all other lines. Marks the
    /// document as modified.
    pub fn replace_line(&mut self, line: usize, text: String) {
        if line < self.lines.len() {
            self.lines_mut()[line] = Arc::from(text);
            self.modified = true;
        }
    }

    /// Save to the document's path or to `override_path` (which then becomes
    /// the document's path). Returns the path that was written.
    pub fn save(&mut self, override_path: Option<&Path>) -> io::Result<PathBuf> {
        let path = match override_path {
            Some(p) => absolute_path(p),
            None => self
                .path
                .clone()
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?,
        };
        write_file_atomic(&path, &self.text())?;
        self.path = Some(path.clone());
        self.modified = false;
        Ok(path)
    }

    pub fn name(&self) -> String {
        match &self.path {
            Some(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.to_string_lossy().into_owned()),
            None => "[scratch]".to_string(),
        }
    }

    pub fn display_path(&self) -> String {
        match &self.path {
            Some(p) => p.to_string_lossy().into_owned(),
            None => "[scratch]".to_string(),
        }
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn line(&self, idx: usize) -> &str {
        self.lines.get(idx).map(|l| l.as_ref()).unwrap_or("")
    }

    /// Number of characters in a line, excluding its terminator.
    pub fn line_len(&self, line: usize) -> usize {
        match self.lines.get(line) {
            Some(l) if l.is_ascii() => l.len(),
            Some(l) => l.chars().count(),
            None => 0,
        }
    }

    pub fn line_chars(&self, line: usize) -> Vec<char> {
        self.line(line).chars().collect()
    }

    /// Clamp a position to a valid line and column.
    pub fn clamp_pos(&self, pos: Pos) -> Pos {
        let line = pos.line.min(self.lines.len().saturating_sub(1));
        let col = pos.col.min(self.line_len(line));
        Pos::new(line, col)
    }

    /// The document as flat characters with `\n` between lines.
    pub fn flat_chars(&self) -> Vec<char> {
        self.flat_text().chars().collect()
    }

    /// The flat document text with `\n` between lines, regardless of the
    /// document's saved line-ending style.
    pub fn flat_text(&self) -> String {
        join_lines(&self.lines, "\n")
    }

    pub fn flat_len(&self) -> usize {
        self.lines
            .iter()
            .map(|l| {
                if l.is_ascii() {
                    l.len()
                } else {
                    l.chars().count()
                }
            })
            .sum::<usize>()
            + self.lines.len()
            - 1
    }

    /// Flat character offset of `pos`. For the last line's end-of-line this is
    /// `flat_len()` (the virtual end of the document). For every other line's
    /// end-of-line it is the offset of that line's newline.
    pub fn pos_to_flat(&self, pos: Pos) -> usize {
        let line = pos.line.min(self.lines.len().saturating_sub(1));
        let mut offset = 0usize;
        for (i, l) in self.lines.iter().enumerate() {
            if i == line {
                return offset + pos.col.min(l.chars().count());
            }
            offset += l.chars().count() + 1;
        }
        offset
    }

    /// Inverse of [`Document::pos_to_flat`], clamped to the document.
    pub fn flat_to_pos(&self, mut offset: usize) -> Pos {
        for (i, l) in self.lines.iter().enumerate() {
            let len = l.chars().count();
            if offset <= len {
                return Pos::new(i, offset);
            }
            offset -= len + 1;
        }
        let last = self.lines.len().saturating_sub(1);
        Pos::new(last, self.line_len(last))
    }

    /// Insert `text` before `pos`. Newlines in `text` split lines. This edits
    /// the line list directly: typing inside a line no longer copies the whole
    /// document.
    pub fn insert_at(&mut self, pos: Pos, text: &str) {
        if text.is_empty() {
            return;
        }
        let pos = self.clamp_pos(pos);
        let normalized = Self::normalized_text(text);
        let chars = self.line_chars(pos.line);
        let col = pos.col.min(chars.len());
        // Fast path for ordinary character insertion: one new line string and
        // no intermediate prefix/suffix allocations.
        if !normalized.contains('\n') {
            let mut new_line = String::with_capacity(chars.len() + normalized.len());
            new_line.extend(chars[..col].iter());
            new_line.push_str(&normalized);
            new_line.extend(chars[col..].iter());
            self.lines_mut()[pos.line] = Arc::from(new_line);
        } else {
            let prefix: String = chars[..col].iter().collect();
            let suffix: String = chars[col..].iter().collect();
            let parts: Vec<&str> = normalized.split('\n').collect();
            let mut inserted: Vec<Arc<str>> = Vec::with_capacity(parts.len());
            let mut first = prefix;
            first.push_str(parts[0]);
            inserted.push(Arc::from(first));
            for part in &parts[1..parts.len() - 1] {
                inserted.push(Arc::from(*part));
            }
            let mut last = parts[parts.len() - 1].to_string();
            last.push_str(&suffix);
            inserted.push(Arc::from(last));
            self.lines_mut().splice(pos.line..=pos.line, inserted);
        }
        self.modified = true;
        self.last_modified = Some(pos);
    }

    /// Insert text at a flat character offset.
    pub fn insert_flat(&mut self, offset: usize, text: &str) {
        if text.is_empty() {
            return;
        }
        let offset = offset.min(self.flat_len());
        let pos = self.flat_to_pos(offset);
        self.insert_at(pos, text);
    }

    /// Delete the inclusive flat range `start..=end`, returning the removed
    /// text. Out-of-range or empty ranges are a no-op. The newline character at
    /// the end of a non-final line is addressable as that line's EOL position.
    pub fn delete_flat_range(&mut self, start: usize, end: usize) -> String {
        let len = self.flat_len();
        if len == 0 || start >= len {
            return String::new();
        }
        let (start, end) = if start <= end {
            (start, end.min(len - 1))
        } else {
            (end.min(len - 1), start.min(len - 1))
        };
        if start > end || start >= len {
            return String::new();
        }
        let sp = self.flat_to_pos(start);
        let ep = self.flat_to_pos(end);
        let start_chars = self.line_chars(sp.line);
        let start_len = start_chars.len();
        let sc = sp.col.min(start_len);
        let prefix: String = start_chars[..sc].iter().collect();
        let mut removed = String::new();

        if sp.line == ep.line {
            let line = sp.line;
            if sc >= start_len {
                // Start is the newline of this (empty) line: delete the
                // newline and join with the following line.
                if line + 1 >= self.lines.len() {
                    return String::new();
                }
                removed.push('\n');
                let next = self.lines_mut().remove(line + 1);
                let mut merged = prefix;
                merged.push_str(&next);
                self.lines_mut()[line] = Arc::from(merged);
            } else if ep.col >= start_len {
                // Range ends on this line's newline: consume the rest of the
                // line and the newline, pulling the next line up.
                if line + 1 >= self.lines.len() {
                    // Defensive: no real newline exists after the final line.
                    let ec = start_len - 1;
                    removed.extend(start_chars[sc..=ec].iter());
                    let mut new_line = prefix;
                    new_line.extend(start_chars[ec + 1..].iter());
                    self.lines_mut()[line] = Arc::from(new_line);
                } else {
                    removed.extend(start_chars[sc..].iter());
                    removed.push('\n');
                    let next = self.lines_mut().remove(line + 1);
                    let mut merged = prefix;
                    merged.push_str(&next);
                    self.lines_mut()[line] = Arc::from(merged);
                }
            } else {
                let ec = ep.col.min(start_len - 1);
                removed.extend(start_chars[sc..=ec].iter());
                let mut new_line = prefix;
                new_line.extend(start_chars[ec + 1..].iter());
                self.lines_mut()[line] = Arc::from(new_line);
            }
        } else {
            // First line: from the start column through its newline.
            if sc < start_len {
                removed.extend(start_chars[sc..].iter());
                removed.push('\n');
            } else {
                removed.push('\n');
            }
            // Whole lines strictly between the start and end lines.
            for line in &self.lines[sp.line + 1..ep.line] {
                removed.push_str(line);
                removed.push('\n');
            }
            // End line.
            let end_chars = self.line_chars(ep.line);
            let end_len = end_chars.len();
            let mut merged = prefix;
            let drain_end;
            if ep.col < end_len {
                removed.extend(end_chars[..=ep.col].iter());
                merged.extend(end_chars[ep.col + 1..].iter());
                drain_end = ep.line + 1;
            } else {
                // End is this line's newline; the following line's content
                // remains and is joined onto the first line.
                removed.extend(end_chars.iter());
                removed.push('\n');
                if ep.line + 1 < self.lines.len() {
                    merged.push_str(&self.lines[ep.line + 1]);
                    drain_end = ep.line + 2;
                } else {
                    drain_end = ep.line + 1;
                }
            }
            self.lines_mut()
                .splice(sp.line..drain_end, std::iter::once(Arc::from(merged)));
        }
        self.modified = true;
        removed
    }

    /// Replace the inclusive flat range with `text`, returning the removed text.
    pub fn replace_flat_range(&mut self, start: usize, end: usize, text: &str) -> String {
        let removed = self.delete_flat_range(start, end);
        self.insert_flat(start, text);
        removed
    }

    /// Insert text at a flat offset, then return the number of characters
    /// inserted.
    pub fn inserted_len(text: &str) -> usize {
        if text.contains('\r') {
            normalize_newlines(text).chars().count()
        } else {
            text.chars().count()
        }
    }

    /// Borrow `text` unchanged when it has no carriage returns, or allocate a
    /// copy with CRLF/CR normalised to LF. Typing ordinary characters therefore
    /// performs no string allocation for newline normalisation.
    pub fn normalized_text(text: &str) -> Cow<'_, str> {
        if text.contains('\r') {
            Cow::Owned(normalize_newlines(text))
        } else {
            Cow::Borrowed(text)
        }
    }
}

/// Write `text` to `path` without truncating the destination first.
///
/// On Unix the data is written and synced to a uniquely named temporary file
/// in the same directory, existing permissions are copied onto it, and the
/// temporary file is renamed over the destination. A crash or failed write
/// therefore leaves the old file intact. Special files (devices, FIFOs, etc.)
/// cannot be replaced this way and are written in place; read-only regular
/// files are rejected rather than bypassing their mode via rename.
fn write_file_atomic(path: &Path, text: &str) -> io::Result<()> {
    let existing = match fs::metadata(path) {
        Ok(meta) => Some(meta),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if let Some(meta) = &existing {
        if meta.permissions().readonly() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "file is read-only",
            ));
        }
        if !meta.file_type().is_file() {
            return fs::write(path, text);
        }
    }

    #[cfg(unix)]
    {
        write_file_atomic_unix(path, text, existing.as_ref())
    }

    #[cfg(not(unix))]
    {
        let _ = existing;
        fs::write(path, text)
    }
}

/// Create the temporary file used by atomic save.
///
/// When replacing an existing file the temporary file is created owner-only
/// (0600) from the outset, before any bytes are written, so a private file's
/// contents are never exposed through a more permissive temporary file. The
/// original permissions are copied only after the contents are fully written
/// and synced, immediately before the rename.
///
/// For a brand-new destination the temporary file is created with 0666 so the
/// kernel applies the process umask; that is already the permission the new
/// file is meant to have, so there is no escalation window in that case either.
#[cfg(unix)]
fn create_atomic_temp_file(path: &Path, replacing_existing: bool) -> io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;

    let mode = if replacing_existing { 0o600 } else { 0o666 };
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)
}

#[cfg(unix)]
fn write_file_atomic_unix(
    path: &Path,
    text: &str,
    existing: Option<&fs::Metadata>,
) -> io::Result<()> {
    use std::ffi::OsString;
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    let existing_perms = existing.map(|m| m.permissions());

    let mut last_err = None;
    for _ in 0..32 {
        let seq = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let mut temp_name = OsString::from(".");
        temp_name.push(file_name);
        temp_name.push(format!(".soe-tmp-{}-{}", std::process::id(), seq));
        let temp_path = parent.join(temp_name);
        let mut file = match create_atomic_temp_file(&temp_path, existing.is_some()) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                last_err = Some(e);
                continue;
            }
            Err(e) => return Err(e),
        };

        let write_result = file
            .write_all(text.as_bytes())
            .and_then(|_| file.sync_all());
        if let Err(e) = write_result {
            drop(file);
            let _ = fs::remove_file(&temp_path);
            return Err(e);
        }
        if let Some(perms) = existing_perms.clone() {
            if let Err(e) = fs::set_permissions(&temp_path, perms) {
                drop(file);
                let _ = fs::remove_file(&temp_path);
                return Err(e);
            }
        }
        drop(file);
        if let Err(e) = fs::rename(&temp_path, path) {
            let _ = fs::remove_file(&temp_path);
            return Err(e);
        }
        // Best-effort sync of the directory entry so the rename itself is
        // durable too. Filesystems that do not support this are ignored.
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
        return Ok(());
    }
    Err(last_err.unwrap_or_else(|| {
        io::Error::new(
            io::ErrorKind::AlreadyExists,
            "could not create a temporary file for atomic save",
        )
    }))
}

pub fn normalize_newlines(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

fn split_flat(flat: &[char]) -> Vec<Arc<str>> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for &c in flat {
        if c == '\n' {
            lines.push(Arc::from(std::mem::take(&mut current)));
        } else {
            current.push(c);
        }
    }
    lines.push(Arc::from(current));
    lines
}

fn join_lines(lines: &[Arc<str>], separator: &str) -> String {
    let chars: usize = lines
        .iter()
        .map(|l| {
            if l.is_ascii() {
                l.len()
            } else {
                l.chars().count()
            }
        })
        .sum();
    let cap = chars + lines.len().saturating_sub(1) * separator.chars().count();
    let mut out = String::with_capacity(cap);
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push_str(separator);
        }
        out.push_str(line);
    }
    out
}

/// Compare two persistent line tables. Unchanged lines are usually the same
/// `Arc` allocation, so the pointer check avoids comparing their text; only
/// lines that were actually replaced need a string comparison.
pub fn lines_equal(a: &LineList, b: &LineList) -> bool {
    if Arc::ptr_eq(a, b) {
        return true;
    }
    if a.len() != b.len() {
        return false;
    }
    a.iter()
        .zip(b.iter())
        .all(|(x, y)| Arc::ptr_eq(x, y) || x == y)
}

/// Make a path absolute and resolve it to a stable identity even when the final
/// file does not exist yet.
///
/// Existing paths are canonicalised directly. For a non-existent destination,
/// the deepest existing ancestor is canonicalised (so a symlink in any existing
/// parent directory is resolved) and the remaining components are normalised
/// lexically. This ensures `real/new.txt` and `link-to-real/new.txt` refer to
/// the same not-yet-created file.
pub fn absolute_path(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };

    // Find the longest syntactic prefix that exists and canonicalise it.
    for ancestor in joined.ancestors() {
        let Ok(mut out) = fs::canonicalize(ancestor) else {
            continue;
        };
        let Ok(rest) = joined.strip_prefix(ancestor) else {
            // Defensive: ancestors are prefixes by construction. If that ever
            // changes, fall back to the canonical ancestor itself.
            return out;
        };
        let mut valid = true;
        for comp in rest.components() {
            match comp {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    if !out.pop() && !out.has_root() {
                        out.push(comp.as_os_str());
                    }
                }
                std::path::Component::RootDir | std::path::Component::Prefix(_) => {
                    // Cannot occur in a relative suffix; fail into the lexical
                    // fallback below rather than producing a malformed path.
                    valid = false;
                    break;
                }
                other => out.push(other.as_os_str()),
            }
        }
        if valid && !out.as_os_str().is_empty() {
            return out;
        }
    }

    // Fallback: no existing ancestor could be canonicalised (for example the
    // current directory was deleted). Normalise lexically from the root-aware
    // absolute path.
    let mut out = PathBuf::new();
    for comp in joined.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !out.pop() && !out.has_root() {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        joined
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_text_and_line_endings() {
        for text in ["", "a", "a\n", "a\nb", "a\nb\n", "a\r\nb\r\n", "a\r\nb"] {
            let doc = Document::from_text(text);
            assert_eq!(doc.text(), text);
        }
    }

    #[test]
    fn positions_and_flat_offsets_round_trip() {
        let doc = Document::from_text("abc\nde\n\nf");
        let len = doc.flat_len();
        for off in 0..=len + 2 {
            let pos = doc.flat_to_pos(off.min(len));
            assert_eq!(doc.pos_to_flat(pos), off.min(len), "offset {off}");
        }
        assert_eq!(doc.pos_to_flat(Pos::new(0, 3)), 3); // newline
        assert_eq!(doc.flat_to_pos(3), Pos::new(0, 3));
        assert_eq!(doc.flat_to_pos(4), Pos::new(1, 0));
        assert_eq!(doc.flat_to_pos(len), Pos::new(3, 1));
    }

    #[test]
    fn line_selection_delete_consumes_newline() {
        let mut doc = Document::from_text("one\ntwo\nthree\n");
        // "two" line selected including its EOL position (col 3).
        let removed = doc.delete_flat_range(
            doc.pos_to_flat(Pos::new(1, 0)),
            doc.pos_to_flat(Pos::new(1, 3)),
        );
        assert_eq!(removed, "two\n");
        assert_eq!(doc.text(), "one\nthree\n");
    }

    #[test]
    fn deleting_last_line_eol_is_virtual() {
        let mut doc = Document::from_text("one\ntwo");
        let off = doc.pos_to_flat(Pos::new(1, 3));
        assert!(doc.delete_flat_range(off, off).is_empty());
        assert_eq!(doc.text(), "one\ntwo");
    }

    #[test]
    fn insert_and_replace() {
        let mut doc = Document::from_text("hello world");
        doc.insert_at(Pos::new(0, 5), ",");
        assert_eq!(doc.text(), "hello, world");
        let removed = doc.replace_flat_range(0, 4, "HI");
        assert_eq!(removed, "hello");
        assert_eq!(doc.text(), "HI, world");
        // Replacing 0..=4 removes "hello" (five characters) and leaves " world".
        let mut doc = Document::from_text("hello world");
        let removed = doc.replace_flat_range(0, 4, "HI");
        assert_eq!(removed, "hello");
        assert_eq!(doc.text(), "HI world");
    }

    #[test]
    fn absolute_path_normalises_nonexistent_paths_lexically() {
        // This path does not exist, so canonicalisation fails and the lexical
        // normaliser must resolve ".." without touching the filesystem.
        let p = absolute_path(Path::new("/soe-no-such-dir-xyz/../plain.txt"));
        assert_eq!(p, PathBuf::from("/plain.txt"));
        // ".." above the filesystem root stays at the root.
        let p = absolute_path(Path::new("/../soe-no-such-dir-xyz"));
        assert_eq!(p, PathBuf::from("/soe-no-such-dir-xyz"));
    }

    #[cfg(unix)]
    #[test]
    fn absolute_path_resolves_symlinked_parents_for_nonexistent_files() {
        use std::os::unix::fs::symlink;

        let dir = std::env::temp_dir().join(format!("soe-abspath-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let real = dir.join("real-parent");
        let elsewhere = dir.join("elsewhere").join("target");
        fs::create_dir_all(&real).unwrap();
        fs::create_dir_all(&elsewhere).unwrap();
        let link = dir.join("link-parent");
        symlink(&real, &link).unwrap();
        let link_to_elsewhere = dir.join("link-elsewhere");
        symlink(&elsewhere, &link_to_elsewhere).unwrap();

        // The final file does not exist yet, but both spellings must resolve to
        // the same canonical location under the real parent directory.
        let via_real = absolute_path(&real.join("new.txt"));
        let via_link = absolute_path(&link.join("new.txt"));
        assert_eq!(via_real, fs::canonicalize(&real).unwrap().join("new.txt"));
        assert_eq!(via_link, via_real);
        assert!(!via_link.starts_with(fs::canonicalize(&dir).unwrap().join("link-parent")));

        // Even nested directories that do not exist yet keep the resolved
        // parent prefix.
        assert_eq!(
            absolute_path(&link.join("missing-subdir").join("new.txt")),
            fs::canonicalize(&real)
                .unwrap()
                .join("missing-subdir")
                .join("new.txt")
        );

        // ".." after a symlink must be interpreted relative to the symlink's
        // target, not lexically relative to the link's own directory.
        let with_parent = link_to_elsewhere.join("..").join("new.txt");
        assert_eq!(
            absolute_path(&with_parent),
            fs::canonicalize(dir.join("elsewhere"))
                .unwrap()
                .join("new.txt")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn insert_newline_at_eol_splits_line() {
        let mut doc = Document::from_text("abc");
        doc.insert_at(Pos::new(0, 3), "\n");
        assert_eq!(
            doc.lines.iter().map(|l| l.to_string()).collect::<Vec<_>>(),
            vec!["abc", ""]
        );
        assert_eq!(doc.text(), "abc\n");
    }

    fn flat_of(lines: &[Arc<str>]) -> Vec<char> {
        let joined = lines
            .iter()
            .map(|l| l.as_ref())
            .collect::<Vec<&str>>()
            .join("\n");
        joined.chars().collect()
    }

    fn owned_lines(lines: &[Arc<str>]) -> Vec<String> {
        lines.iter().map(|l| l.to_string()).collect()
    }

    fn ref_insert(lines: &[Arc<str>], pos: Pos, text: &str) -> Vec<String> {
        let mut flat: Vec<char> = flat_of(lines);
        let line = pos.line.min(lines.len() - 1);
        let mut offset = 0usize;
        for (i, l) in lines.iter().enumerate() {
            if i == line {
                offset += pos.col.min(l.chars().count());
                break;
            }
            offset += l.chars().count() + 1;
        }
        let ins: Vec<char> = normalize_newlines(text).chars().collect();
        flat.splice(offset..offset, ins);
        let mut out = Vec::new();
        let mut cur = String::new();
        for c in flat {
            if c == '\n' {
                out.push(std::mem::take(&mut cur));
            } else {
                cur.push(c);
            }
        }
        out.push(cur);
        out
    }

    fn ref_delete(lines: &[Arc<str>], start: usize, end: usize) -> (Vec<String>, String) {
        let mut flat: Vec<char> = flat_of(lines);
        let len = flat.len();
        if len == 0 || start >= len {
            return (owned_lines(lines), String::new());
        }
        let (s, e) = if start <= end {
            (start, end.min(len - 1))
        } else {
            (end.min(len - 1), start.min(len - 1))
        };
        if s > e || s >= len {
            return (owned_lines(lines), String::new());
        }
        let removed: String = flat[s..=e].iter().collect();
        flat.drain(s..=e);
        let mut out = Vec::new();
        let mut cur = String::new();
        for c in flat {
            if c == '\n' {
                out.push(std::mem::take(&mut cur));
            } else {
                cur.push(c);
            }
        }
        out.push(cur);
        (out, removed)
    }

    #[test]
    fn snapshots_share_the_line_table_and_unchanged_lines() {
        let mut doc = Document::from_text("one\ntwo\nthree\n");
        let snapshot = doc.lines.clone();
        // Cloning a snapshot only clones the outer Arc.
        assert!(Arc::ptr_eq(&snapshot, &doc.lines));

        // Editing one line copies the pointer table once but shares every
        // untouched line string with the snapshot.
        doc.insert_at(Pos::new(0, 3), "!");
        assert!(!Arc::ptr_eq(&snapshot, &doc.lines));
        assert_eq!(snapshot[0].as_ref(), "one");
        assert_eq!(doc.lines[0].as_ref(), "one!");
        assert!(Arc::ptr_eq(&snapshot[1], &doc.lines[1]));
        assert!(Arc::ptr_eq(&snapshot[2], &doc.lines[2]));
        assert!(Arc::ptr_eq(&snapshot[3], &doc.lines[3]));

        // Inserting a newline shares the untouched prefix and suffix lines
        // around the split and keeps old snapshots intact.
        let snapshot2 = doc.lines.clone();
        doc.insert_at(Pos::new(1, 1), "\n");
        assert_eq!(snapshot2[1].as_ref(), "two");
        assert_eq!(doc.lines[1].as_ref(), "t");
        assert_eq!(doc.lines[2].as_ref(), "wo");
        assert!(Arc::ptr_eq(&snapshot2[0], &doc.lines[0]));
        assert!(Arc::ptr_eq(&snapshot2[3], &doc.lines[4]));

        // Deleting across lines also leaves earlier snapshots untouched.
        let snapshot3 = doc.lines.clone();
        doc.delete_flat_range(
            doc.pos_to_flat(Pos::new(0, 2)),
            doc.pos_to_flat(Pos::new(2, 1)),
        );
        let snap_text = snapshot3
            .iter()
            .map(|l| l.as_ref())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(snap_text, "one!\nt\nwo\nthree\n");
        assert_eq!(doc.text(), "on\nthree\n");
        assert!(Arc::ptr_eq(&snapshot3[3], &doc.lines[1]));
        assert!(Arc::ptr_eq(&snapshot3[4], &doc.lines[2]));
    }

    #[test]
    fn line_based_edits_match_a_flat_character_reference() {
        // Deterministic pseudo-random documents and edits, including empty
        // lines, tabs, wide characters and combining marks.
        let mut state = 0x1234_5678_9ABC_DEF0u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let alphabet = ['a', 'b', ' ', '\t', 'é', '界', 'e', '\u{301}'];
        for case in 0..40 {
            let mut text = String::new();
            let n = (next() % 30) as usize;
            for _ in 0..n {
                if next() % 5 == 0 {
                    text.push('\n');
                } else {
                    text.push(alphabet[(next() as usize) % alphabet.len()]);
                }
            }
            let mut doc = Document::from_text(&text);
            for step in 0..60 {
                if next() % 2 == 0 {
                    // Insert at a random valid position with random text
                    // (possibly containing newlines).
                    let line = (next() as usize) % doc.line_count();
                    let col = (next() as usize) % (doc.line_len(line) + 1);
                    let mut ins = String::new();
                    for _ in 0..(next() % 5) {
                        if next() % 5 == 0 {
                            ins.push('\n');
                        } else {
                            ins.push(alphabet[(next() as usize) % alphabet.len()]);
                        }
                    }
                    let expected = ref_insert(&doc.lines, Pos::new(line, col), &ins);
                    doc.insert_at(Pos::new(line, col), &ins);
                    assert_eq!(
                        owned_lines(&doc.lines),
                        expected,
                        "insert mismatch case {case} step {step} pos {line}:{col} text {ins:?}"
                    );
                } else {
                    // Delete a random inclusive range of flat characters.
                    let len = doc.flat_len();
                    if len == 0 {
                        continue;
                    }
                    let a = (next() as usize) % (len + 2);
                    let b = (next() as usize) % (len + 2);
                    let (expected_lines, expected_removed) = ref_delete(&doc.lines, a, b);
                    let removed = doc.delete_flat_range(a, b);
                    assert_eq!(
                        removed, expected_removed,
                        "removed mismatch case {case} step {step} range {a}..={b}"
                    );
                    assert_eq!(
                        owned_lines(&doc.lines),
                        expected_lines,
                        "delete mismatch case {case} step {step} range {a}..={b}"
                    );
                }
                // Round-trip invariants.
                let flat_len = doc.flat_len();
                assert_eq!(flat_len, doc.flat_text().chars().count());
                for off in 0..=flat_len {
                    let p = doc.flat_to_pos(off);
                    assert_eq!(doc.pos_to_flat(p), off);
                }
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn atomic_save_preserves_permissions_and_leaves_no_temp_files() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("soe-atomic-save-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("file.txt");
        fs::write(&path, "old contents").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();

        let mut doc = Document::from_text("new contents\n");
        doc.path = Some(absolute_path(&path));
        doc.modified = true;
        let written = doc.save(None).unwrap();
        assert_eq!(written, absolute_path(&path));
        assert_eq!(fs::read_to_string(&path).unwrap(), "new contents\n");
        assert!(!doc.modified);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );

        let leftovers: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".soe-tmp-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temp files left behind: {leftovers:?}"
        );

        // A new file can be created atomically too.
        let new_path = dir.join("brand-new.txt");
        let mut new_doc = Document::from_text("fresh");
        assert_eq!(
            new_doc.save(Some(&new_path)).unwrap(),
            absolute_path(&new_path)
        );
        assert_eq!(fs::read_to_string(&new_path).unwrap(), "fresh");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_temp_for_private_file_is_owner_only_from_creation() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("soe-atomic-private-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // The production helper must create replacement temp files with no
        // group/other permission bits, before any contents are written.
        let probe = dir.join(".probe.soe-tmp");
        let file = create_atomic_temp_file(&probe, true).unwrap();
        let mode = fs::metadata(&probe).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode & 0o077, 0, "temp file exposed bits: {mode:o}");
        assert_eq!(
            mode & 0o400,
            0o400,
            "owner must be able to read back: {mode:o}"
        );
        assert_eq!(mode & 0o200, 0o200, "owner must be able to write: {mode:o}");
        drop(file);
        fs::remove_file(&probe).unwrap();

        // A private existing file stays private after an atomic save, and no
        // temp file is left behind.
        let path = dir.join("private.txt");
        fs::write(&path, "old secret").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let mut doc = Document::from_text("new secret\n");
        doc.path = Some(absolute_path(&path));
        doc.modified = true;
        doc.save(None).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "new secret\n");
        let leftovers = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".soe-tmp-"))
            .count();
        assert_eq!(leftovers, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn failed_atomic_save_leaves_the_original_file_untouched() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("soe-atomic-save-fail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("readonly.txt");
        fs::write(&path, "precious data").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();

        let mut doc = Document::from_text("replacement that must not land");
        doc.path = Some(absolute_path(&path));
        doc.modified = true;
        let err = doc.save(None).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read_to_string(&path).unwrap(), "precious data");
        assert!(doc.modified);

        let leftovers = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".soe-tmp-"))
            .count();
        assert_eq!(leftovers, 0);

        // Missing parent directory: the failed create leaves nothing behind.
        let bad_path = dir.join("no-such-dir").join("file.txt");
        let mut bad_doc = Document::from_text("data");
        let err = bad_doc.save(Some(&bad_path)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);

        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
