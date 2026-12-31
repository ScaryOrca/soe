//! Pure cursor/selection motions over a [`Document`].

use unicode_width::UnicodeWidthChar;

use crate::buffer::Selection;
use crate::document::{Document, Pos};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Whitespace,
    Word,
    Punctuation,
}

fn class_of(c: char, long: bool) -> Class {
    if c.is_whitespace() {
        Class::Whitespace
    } else if long || c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punctuation
    }
}

pub fn move_left(doc: &Document, pos: Pos) -> Pos {
    if pos.col > 0 {
        Pos::new(pos.line, pos.col - 1)
    } else if pos.line > 0 {
        let line = pos.line - 1;
        Pos::new(line, doc.line_len(line))
    } else {
        Pos::new(0, 0)
    }
}

pub fn move_right(doc: &Document, pos: Pos) -> Pos {
    let len = doc.line_len(pos.line);
    if pos.col < len {
        Pos::new(pos.line, pos.col + 1)
    } else if pos.line + 1 < doc.line_count() {
        Pos::new(pos.line + 1, 0)
    } else {
        pos
    }
}

pub fn move_vertical(doc: &Document, pos: Pos, delta: isize) -> Pos {
    let line = pos.line as isize + delta;
    let line = line.clamp(0, doc.line_count().saturating_sub(1) as isize) as usize;
    Pos::new(line, pos.col.min(doc.line_len(line)))
}

/// Display width of one character starting at visual column `col`. Tabs expand
/// to 4-column stops; combining marks have width zero.
pub fn display_width(c: char, col: usize) -> usize {
    if c == '\t' {
        4 - (col % 4)
    } else {
        UnicodeWidthChar::width(c).unwrap_or(0)
    }
}

/// Visual (display) column of a logical character position. Tabs and wide
/// characters count for their displayed width.
pub fn visual_col(doc: &Document, pos: Pos) -> usize {
    let line = doc.line(pos.line);
    let mut col = 0usize;
    for (i, c) in line.chars().enumerate() {
        if i >= pos.col {
            break;
        }
        col += display_width(c, col);
    }
    col
}

/// Total display width of a line.
pub fn visual_width(line: &str) -> usize {
    let mut col = 0usize;
    for c in line.chars() {
        col += display_width(c, col);
    }
    col
}

/// Character position on `line` nearest to a desired visual column. If the
/// column falls inside a tab or wide character, the cursor lands on that
/// character; past the end of the line it lands on the end-of-line position.
pub fn pos_at_visual_col(doc: &Document, line: usize, target: usize) -> Pos {
    let line = line.min(doc.line_count().saturating_sub(1));
    if target == 0 {
        return Pos::new(line, 0);
    }
    let mut col = 0usize;
    for (i, c) in doc.line(line).chars().enumerate() {
        let w = display_width(c, col);
        if w == 0 {
            continue;
        }
        if col + w > target {
            return Pos::new(line, i);
        }
        col += w;
        if col == target {
            return Pos::new(line, i + 1);
        }
    }
    Pos::new(line, doc.line_len(line))
}

/// Vertical motion that preserves a desired visual column across lines and
/// tabs. `target_col` is remembered by the caller between repeated motions.
pub fn move_vertical_visual(doc: &Document, pos: Pos, delta: isize, target_col: usize) -> Pos {
    let line = pos.line as isize + delta;
    let line = line.clamp(0, doc.line_count().saturating_sub(1) as isize) as usize;
    pos_at_visual_col(doc, line, target_col)
}

pub fn line_start(pos: Pos) -> Pos {
    Pos::new(pos.line, 0)
}

pub fn line_end(doc: &Document, pos: Pos) -> Pos {
    Pos::new(pos.line, doc.line_len(pos.line))
}

pub fn first_non_whitespace(doc: &Document, line: usize) -> Pos {
    let col = doc
        .line(line)
        .chars()
        .position(|c| !c.is_whitespace())
        .unwrap_or(0);
    Pos::new(line, col)
}

pub fn file_start() -> Pos {
    Pos::new(0, 0)
}

/// Last character of the file. An empty final line puts the cursor at col 0.
pub fn file_end(doc: &Document) -> Pos {
    let line = doc.line_count().saturating_sub(1);
    let len = doc.line_len(line);
    Pos::new(line, len.saturating_sub(1))
}

/// End of the last line (the virtual end-of-line position).
pub fn last_line_end(doc: &Document) -> Pos {
    let line = doc.line_count().saturating_sub(1);
    Pos::new(line, doc.line_len(line))
}

/// Helix-style `w`: moves to the last character before the next word starts,
/// including intervening whitespace. `head` is that last character.
pub fn next_word_head(doc: &Document, pos: Pos, long: bool) -> Option<Pos> {
    let flat = doc.flat_chars();
    let n = flat.len();
    if n == 0 {
        return None;
    }
    let cur = doc.pos_to_flat(pos).min(n);
    if cur >= n {
        return None;
    }
    let mut i = cur;
    loop {
        if i < n {
            let c = class_of(flat[i], long);
            if c != Class::Whitespace {
                while i < n && class_of(flat[i], long) == c {
                    i += 1;
                }
            }
        }
        while i < n && class_of(flat[i], long) == Class::Whitespace {
            i += 1;
        }
        if i >= n {
            // No next word: run through to the final character.
            let target = n - 1;
            return (target > cur).then(|| doc.flat_to_pos(target));
        }
        let boundary = i - 1;
        if boundary > cur {
            return Some(doc.flat_to_pos(boundary));
        }
        // We were sitting on the whitespace immediately before this block;
        // consume the block as well so the motion makes progress.
    }
}

/// Helix-style `e`: last character of the current or next word.
pub fn word_end(doc: &Document, pos: Pos, long: bool) -> Option<Pos> {
    let flat = doc.flat_chars();
    let n = flat.len();
    if n == 0 {
        return None;
    }
    let cur = doc.pos_to_flat(pos).min(n);
    let mut i = cur;
    loop {
        while i < n && class_of(flat[i], long) == Class::Whitespace {
            i += 1;
        }
        if i >= n {
            return None;
        }
        let c = class_of(flat[i], long);
        while i + 1 < n && class_of(flat[i + 1], long) == c {
            i += 1;
        }
        if i > cur {
            return Some(doc.flat_to_pos(i));
        }
        // Already at the end of this block: try the following word.
        i += 1;
    }
}

/// Start of the previous word (or whitespace block).
pub fn prev_word_start(doc: &Document, pos: Pos, long: bool) -> Option<Pos> {
    let flat = doc.flat_chars();
    let n = flat.len();
    let cur = doc.pos_to_flat(pos).min(n);
    if cur == 0 || n == 0 {
        return None;
    }
    let mut i = cur;
    loop {
        while i > 0 && class_of(flat[i - 1], long) == Class::Whitespace {
            i -= 1;
        }
        if i == 0 {
            return Some(Pos::new(0, 0));
        }
        let c = class_of(flat[i - 1], long);
        while i > 0 && class_of(flat[i - 1], long) == c {
            i -= 1;
        }
        if i < cur {
            return Some(doc.flat_to_pos(i));
        }
        // Sitting at the first character of a word: keep going to the
        // previous block.
    }
}

/// Selection produced by a backward word motion. The cursor lands on the
/// previous word start; the anchor normally stays on the old head so the
/// preceding word and its trailing whitespace are selected. If the old head
/// sits on the first character of a following block (for example the first
/// letter of the next word), exclude that character instead of selecting it.
pub fn prev_word_selection(doc: &Document, head: Pos, long: bool) -> Option<Selection> {
    let target = prev_word_start(doc, head, long)?;
    let flat = doc.flat_chars();
    let cur = doc.pos_to_flat(head).min(flat.len());
    let exclude_head = cur < flat.len()
        && class_of(flat[cur], long) != Class::Whitespace
        && (cur == 0 || class_of(flat[cur - 1], long) != class_of(flat[cur], long));
    let anchor = if exclude_head {
        move_left(doc, head)
    } else {
        head
    };
    Some(Selection::new(anchor, target))
}

/// First non-whitespace position at or after a flat offset (used to start a
/// repeated word motion on the next word rather than its leading whitespace).
pub fn skip_whitespace_forward(doc: &Document, offset: usize, long: bool) -> usize {
    let flat = doc.flat_chars();
    let mut i = offset.min(flat.len());
    while i < flat.len() && class_of(flat[i], long) == Class::Whitespace {
        i += 1;
    }
    i
}

/// Find the next/previous occurrence of a character, optionally stopping one
/// character short of it (`t`/`T`).
#[allow(clippy::needless_range_loop)]
pub fn find_char(doc: &Document, pos: Pos, ch: char, forward: bool, till: bool) -> Option<Pos> {
    let flat = doc.flat_chars();
    let n = flat.len();
    let cur = doc.pos_to_flat(pos).min(n);
    if forward {
        for i in (cur + 1)..n {
            if flat[i] == ch {
                let target = if till { i.saturating_sub(1) } else { i };
                if target == cur {
                    return None;
                }
                return Some(doc.flat_to_pos(target));
            }
        }
        None
    } else {
        for i in (0..cur).rev() {
            if flat[i] == ch {
                let target = if till { i + 1 } else { i };
                if target >= cur {
                    return None;
                }
                return Some(doc.flat_to_pos(target));
            }
        }
        None
    }
}

/// Go to the bracket matching the first bracket at or after `pos`.
pub fn matching_bracket(doc: &Document, pos: Pos) -> Option<Pos> {
    let flat = doc.flat_chars();
    let n = flat.len();
    let cur = doc.pos_to_flat(pos).min(n);
    let pairs = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')];
    for start in cur..n {
        let c = flat[start];
        let Some(&(open, close)) = pairs.iter().find(|(o, cl)| c == *o || c == *cl) else {
            continue;
        };
        if c == open {
            let mut depth = 0usize;
            for (i, &x) in flat.iter().enumerate().skip(start) {
                if x == open {
                    depth += 1;
                } else if x == close {
                    depth -= 1;
                    if depth == 0 {
                        return Some(doc.flat_to_pos(i));
                    }
                }
            }
        } else {
            let mut depth = 0usize;
            for i in (0..=start).rev() {
                let x = flat[i];
                if x == close {
                    depth += 1;
                } else if x == open {
                    depth -= 1;
                    if depth == 0 {
                        return Some(doc.flat_to_pos(i));
                    }
                }
            }
        }
        // No pair for this bracket; try the next one on the line.
        if flat[start] == '\n' {
            break;
        }
    }
    None
}

pub fn next_paragraph(doc: &Document, pos: Pos) -> Pos {
    let n = doc.line_count();
    let mut line = pos.line;
    // If currently inside a paragraph, move past it first.
    if !doc.line(line).trim().is_empty() {
        while line < n && !doc.line(line).trim().is_empty() {
            line += 1;
        }
    }
    while line < n && doc.line(line).trim().is_empty() {
        line += 1;
    }
    if line < n {
        Pos::new(line, 0)
    } else {
        pos
    }
}

pub fn prev_paragraph(doc: &Document, pos: Pos) -> Pos {
    let n = doc.line_count();
    let cur = pos.line;
    if n == 0 {
        return pos;
    }
    // Walk backwards looking for the first line of a non-empty paragraph.
    let mut line = cur;
    while line > 0 {
        line -= 1;
        if doc.line(line).trim().is_empty() {
            continue;
        }
        if line == 0 || doc.line(line - 1).trim().is_empty() {
            return Pos::new(line, 0);
        }
    }
    Pos::new(0, 0)
}

/// Word text object (`w`/`W`, `ma`/`mi`). Returns an ordered, forward
/// selection. `around` also takes trailing horizontal whitespace.
pub fn word_object(doc: &Document, pos: Pos, long: bool, around: bool) -> Selection {
    let flat = doc.flat_chars();
    let n = flat.len();
    if n == 0 {
        return Selection::point(Pos::new(0, 0));
    }
    let cur = doc.pos_to_flat(pos).min(n - 1);
    let c = class_of(flat[cur], long);
    let mut start = cur;
    let mut end = cur;
    while start > 0 && class_of(flat[start - 1], long) == c {
        start -= 1;
    }
    while end + 1 < n && class_of(flat[end + 1], long) == c {
        end += 1;
    }
    if around {
        while end + 1 < n && flat[end + 1] != '\n' && flat[end + 1].is_whitespace() {
            end += 1;
        }
    }
    Selection::new(doc.flat_to_pos(start), doc.flat_to_pos(end))
}

fn pair_for(c: char) -> Option<(char, char, bool)> {
    match c {
        '(' | ')' => Some(('(', ')', true)),
        '[' | ']' => Some(('[', ']', true)),
        '{' | '}' => Some(('{', '}', true)),
        '<' | '>' => Some(('<', '>', true)),
        '"' => Some(('"', '"', false)),
        '\'' => Some(('\'', '\'', false)),
        '`' => Some(('`', '`', false)),
        _ => None,
    }
}

/// Selection around or inside the enclosing bracket/quote pair at `pos`.
#[allow(clippy::needless_range_loop)]
pub fn enclosing_pair(doc: &Document, pos: Pos, key: char, around: bool) -> Option<Selection> {
    let (open, close, nested) = pair_for(key)?;
    let flat = doc.flat_chars();
    let n = flat.len();
    if n == 0 {
        return None;
    }
    let cur = doc.pos_to_flat(pos).min(n - 1);

    // Find the opening delimiter.
    let mut open_idx = None;
    let mut depth = 0usize;
    for i in (0..=cur).rev() {
        let c = flat[i];
        if nested && c == close {
            depth += 1;
        } else if c == open {
            if nested {
                if depth == 0 {
                    open_idx = Some(i);
                    break;
                }
                depth -= 1;
            } else {
                open_idx = Some(i);
                break;
            }
        }
    }
    let open_idx = open_idx?;

    // Find the closing delimiter after the opening one.
    let mut close_idx = None;
    let mut depth = if nested { 1usize } else { 0usize };
    for i in (open_idx + 1)..n {
        let c = flat[i];
        if nested {
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    close_idx = Some(i);
                    break;
                }
            }
        } else if c == close {
            close_idx = Some(i);
            break;
        }
    }
    let close_idx = close_idx?;
    if cur < open_idx || cur > close_idx {
        return None;
    }
    if around {
        Some(Selection::new(
            doc.flat_to_pos(open_idx),
            doc.flat_to_pos(close_idx),
        ))
    } else if open_idx < close_idx.saturating_sub(1) {
        Some(Selection::new(
            doc.flat_to_pos(open_idx + 1),
            doc.flat_to_pos(close_idx - 1),
        ))
    } else {
        let p = doc.flat_to_pos(open_idx + 1);
        Some(Selection::point(p))
    }
}

/// Paragraph text object: contiguous non-blank lines. `around` includes the
/// blank lines that follow the paragraph (or precede it at end of file).
pub fn paragraph_object(doc: &Document, pos: Pos, around: bool) -> Selection {
    let n = doc.line_count();
    let mut line = pos.line.min(n.saturating_sub(1));
    // If on blank lines, pick the paragraph below, else the one above.
    if doc.line(line).trim().is_empty() {
        let mut down = line;
        while down < n && doc.line(down).trim().is_empty() {
            down += 1;
        }
        if down < n {
            line = down;
        } else {
            let mut up = line;
            while up > 0 && doc.line(up).trim().is_empty() {
                up -= 1;
            }
            line = up;
        }
    }
    if doc.line(line).trim().is_empty() {
        // Entire buffer is blank.
        let len = doc.line_len(n - 1);
        return Selection::new(Pos::new(0, 0), Pos::new(n - 1, len));
    }
    let mut first = line;
    while first > 0 && !doc.line(first - 1).trim().is_empty() {
        first -= 1;
    }
    let mut last = line;
    while last + 1 < n && !doc.line(last + 1).trim().is_empty() {
        last += 1;
    }
    if around {
        let mut blank = last + 1;
        while blank < n && doc.line(blank).trim().is_empty() {
            blank += 1;
        }
        if blank > last + 1 {
            last = blank - 1;
        } else {
            while first > 0 && doc.line(first - 1).trim().is_empty() {
                first -= 1;
            }
        }
        // Include the line ending after the final line so deleting the object
        // takes the whole paragraph, matching how linewise selections work.
        Selection::new(Pos::new(first, 0), Pos::new(last, doc.line_len(last)))
    } else {
        let end_col = doc.line_len(last).saturating_sub(1);
        // A line-wise inner selection; keeping the newline out of the way makes
        // operations on the paragraph text behave as expected.
        let start = Pos::new(first, 0);
        let mut end = Pos::new(last, end_col);
        if last == first && doc.line_len(last) == 0 {
            end = start;
        }
        Selection::new(start, end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat_pos(doc: &Document, pos: Pos) -> usize {
        doc.pos_to_flat(pos)
    }

    #[test]
    fn horizontal_and_vertical_motion() {
        let doc = Document::from_text("abcd\nef\n\nxyz");
        let p = move_right(&doc, Pos::new(0, 3));
        assert_eq!(p, Pos::new(0, 4)); // EOL
        assert_eq!(move_right(&doc, p), Pos::new(1, 0));
        assert_eq!(move_left(&doc, Pos::new(1, 0)), Pos::new(0, 4));
        assert_eq!(move_vertical(&doc, Pos::new(0, 3), 1), Pos::new(1, 2));
        assert_eq!(move_vertical(&doc, Pos::new(0, 3), 2), Pos::new(2, 0));
        assert_eq!(move_vertical(&doc, Pos::new(1, 0), 99), Pos::new(3, 0));
    }

    #[test]
    fn word_motions_are_helix_shaped() {
        let doc = Document::from_text("foo bar baz");
        let w = next_word_head(&doc, Pos::new(0, 0), false).unwrap();
        assert_eq!(flat_pos(&doc, w), 3); // the space after foo
        let w2 = next_word_head(&doc, w, false).unwrap();
        assert_eq!(w2, Pos::new(0, 7)); // the space after bar
        let e = word_end(&doc, Pos::new(0, 0), false).unwrap();
        assert_eq!(e, Pos::new(0, 2));
        assert_eq!(
            prev_word_start(&doc, Pos::new(0, 6), false),
            Some(Pos::new(0, 4))
        );
        assert_eq!(
            prev_word_start(&doc, Pos::new(0, 4), false),
            Some(Pos::new(0, 0))
        );
    }

    #[test]
    fn word_motion_spans_lines_and_punctuation() {
        let doc = Document::from_text("foo.bar\n  baz");
        let w = next_word_head(&doc, Pos::new(0, 0), false).unwrap();
        assert_eq!(w, Pos::new(0, 2)); // last character of foo
        let w = next_word_head(&doc, w, false).unwrap();
        assert_eq!(w, Pos::new(0, 3)); // the punctuation block "."
                                       // At the punctuation boundary the next `w` consumes the following word
                                       // and the whitespace after it.
        let w = next_word_head(&doc, w, false).unwrap();
        assert_eq!(w, Pos::new(1, 1)); // indentation before baz
        let w = next_word_head(&doc, w, false).unwrap();
        assert_eq!(w, Pos::new(1, 4)); // last character of baz
        let big = next_word_head(&doc, Pos::new(0, 0), true).unwrap();
        assert_eq!(big, Pos::new(1, 1)); // whole "foo.bar" plus leading whitespace
    }

    #[test]
    fn visual_columns_account_for_tabs_and_wide_characters() {
        let doc = Document::from_text("a\tb\tc\n0123456789\n界x\n");
        // a=1, tab->4, b=5, tab->8, c=9
        assert_eq!(visual_col(&doc, Pos::new(0, 0)), 0);
        assert_eq!(visual_col(&doc, Pos::new(0, 1)), 1); // on first tab
        assert_eq!(visual_col(&doc, Pos::new(0, 2)), 4); // on b
        assert_eq!(visual_col(&doc, Pos::new(0, 3)), 5); // on second tab
        assert_eq!(visual_col(&doc, Pos::new(0, 4)), 8); // on c
        assert_eq!(visual_col(&doc, Pos::new(0, 5)), 9); // EOL
        assert_eq!(visual_width("a\tb\tc"), 9);
        // Wide character: 界 occupies display columns 0 and 1, x is at col 2.
        assert_eq!(visual_col(&doc, Pos::new(2, 1)), 2);
        assert_eq!(visual_col(&doc, Pos::new(2, 2)), 3);

        // Targets inside a tab land on the tab; exact boundaries land after it.
        assert_eq!(pos_at_visual_col(&doc, 0, 0), Pos::new(0, 0));
        assert_eq!(pos_at_visual_col(&doc, 0, 2), Pos::new(0, 1));
        assert_eq!(pos_at_visual_col(&doc, 0, 4), Pos::new(0, 2));
        assert_eq!(pos_at_visual_col(&doc, 0, 6), Pos::new(0, 3));
        assert_eq!(pos_at_visual_col(&doc, 0, 8), Pos::new(0, 4));
        assert_eq!(pos_at_visual_col(&doc, 0, 9), Pos::new(0, 5));
        assert_eq!(pos_at_visual_col(&doc, 0, 99), Pos::new(0, 5));

        // With a remembered target, going down to a tab row and back up to a
        // plain row returns to the original column.
        let p = pos_at_visual_col(&doc, 1, 6);
        assert_eq!(p, Pos::new(1, 6));
        let p = move_vertical_visual(&doc, p, -1, 6);
        assert_eq!(p, Pos::new(0, 3));
        let p = move_vertical_visual(&doc, p, 1, 6);
        assert_eq!(p, Pos::new(1, 6));
    }

    #[test]
    fn find_and_brackets() {
        let doc = Document::from_text("a(b[c]d)e");
        let p = find_char(&doc, Pos::new(0, 0), ']', true, false).unwrap();
        assert_eq!(p, Pos::new(0, 5));
        let p = find_char(&doc, Pos::new(0, 5), '(', false, false).unwrap();
        assert_eq!(p, Pos::new(0, 1));
        let m = matching_bracket(&doc, Pos::new(0, 1)).unwrap();
        assert_eq!(m, Pos::new(0, 7));
        let m = matching_bracket(&doc, Pos::new(0, 3)).unwrap();
        assert_eq!(m, Pos::new(0, 5));
    }

    #[test]
    fn pair_object() {
        let doc = Document::from_text("let x = foo(bar, baz);");
        let inside = enclosing_pair(&doc, Pos::new(0, 14), '(', false).unwrap();
        assert_eq!(inside, Selection::new(Pos::new(0, 12), Pos::new(0, 19)));
        let around = enclosing_pair(&doc, Pos::new(0, 14), '(', true).unwrap();
        assert_eq!(around, Selection::new(Pos::new(0, 11), Pos::new(0, 20)));
    }
}
