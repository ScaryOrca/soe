use std::path::{Path, PathBuf};
use std::process::Command;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use soe::buffer::{Buffer, Selection};
use soe::document::{Document, Pos};
use soe::editor::{Editor, Mode};
use soe::picker::PickerKind;
use soe::theme;

fn k(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn code(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn alt(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT)
}

fn shift_key(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::SHIFT)
}

fn send(app: &mut Editor, keys: &str) {
    for ch in keys.chars() {
        match ch {
            '\n' => app.handle_key(code(KeyCode::Enter)),
            '\x1b' => app.handle_key(code(KeyCode::Esc)),
            '\x7f' => app.handle_key(code(KeyCode::Backspace)),
            _ => app.handle_key(k(ch)),
        }
    }
}

fn app_with(text: &str) -> Editor {
    let mut app = Editor::scratch();
    app.buf_mut().doc = Document::from_text(text);
    app.buf_mut().selections = vec![soe::buffer::Selection::point(soe::document::Pos::new(0, 0))];
    app.buf_mut().primary = 0;
    app.buf_mut().normalize();
    app
}

fn text(app: &Editor) -> String {
    app.buf().doc.text()
}

fn command(app: &mut Editor, cmd: &str) {
    app.handle_key(k(':'));
    send(app, cmd);
    app.handle_key(code(KeyCode::Enter));
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("soe-test-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn insert_escape_is_one_undo_step_and_repeatable() {
    let mut app = app_with("");
    send(&mut app, "ihello\x1b");
    assert_eq!(text(&app), "hello");
    assert_eq!(app.mode, Mode::Normal);
    // Esc moves the cursor back onto the final character.
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 4));
    assert!(app.buf().doc.modified);

    app.handle_key(k('u'));
    assert_eq!(text(&app), "");
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 0));
    assert!(!app.buf().doc.modified);
    app.handle_key(k('U'));
    assert_eq!(text(&app), "hello");
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 4));

    // `.` repeats the inserted text at the cursor.
    send(&mut app, "a!\x1b");
    assert_eq!(text(&app), "hello!");
    send(&mut app, ".");
    assert_eq!(text(&app), "hello!!");
}

#[test]
fn undo_of_insert_restores_the_pre_insert_selection_and_redo_lands_on_the_text() {
    // `a` inserts after the cursor; undo returns to the original cursor, redo
    // to the last typed character.
    let mut app = app_with("abc");
    send(&mut app, "aX\x1b");
    assert_eq!(text(&app), "aXbc");
    assert_eq!(app.buf().cursor(), Pos::new(0, 1));
    app.handle_key(k('u'));
    assert_eq!(text(&app), "abc");
    assert_eq!(app.buf().cursor(), Pos::new(0, 0));
    app.handle_key(k('U'));
    assert_eq!(text(&app), "aXbc");
    assert_eq!(app.buf().cursor(), Pos::new(0, 1));

    // `c` with no typing after it: redo must keep the cursor at the deletion
    // point, not one character to its left.
    let mut app = app_with("abc");
    app.buf_mut().set_cursor(Pos::new(0, 1));
    send(&mut app, "c\x1b");
    assert_eq!(text(&app), "ac");
    assert_eq!(app.buf().cursor(), Pos::new(0, 1));
    app.handle_key(k('u'));
    assert_eq!(text(&app), "abc");
    assert_eq!(app.buf().cursor(), Pos::new(0, 1));
    app.handle_key(k('U'));
    assert_eq!(text(&app), "ac");
    assert_eq!(app.buf().cursor(), Pos::new(0, 1));

    // A checkpoint in Insert mode splits the undo steps; each undo/redo lands
    // on the last character committed in that step.
    let mut app = app_with("");
    send(&mut app, "iabc");
    app.handle_key(ctrl('s'));
    send(&mut app, "de\x1b");
    assert_eq!(text(&app), "abcde");
    assert_eq!(app.buf().cursor(), Pos::new(0, 4));
    app.handle_key(k('u'));
    assert_eq!(text(&app), "abc");
    assert_eq!(app.buf().cursor(), Pos::new(0, 2));
    app.handle_key(k('u'));
    assert_eq!(text(&app), "");
    assert_eq!(app.buf().cursor(), Pos::new(0, 0));
    app.handle_key(k('U'));
    assert_eq!(text(&app), "abc");
    assert_eq!(app.buf().cursor(), Pos::new(0, 2));
    app.handle_key(k('U'));
    assert_eq!(text(&app), "abcde");
    assert_eq!(app.buf().cursor(), Pos::new(0, 4));

    // Checkpoint directly after `c` (before typing) must keep the undo cursor
    // at the deletion point too.
    let mut app = app_with("abc");
    app.buf_mut().set_cursor(Pos::new(0, 1));
    send(&mut app, "c");
    app.handle_key(ctrl('s'));
    send(&mut app, "X\x1b");
    assert_eq!(text(&app), "aXc");
    app.handle_key(k('u'));
    assert_eq!(text(&app), "ac");
    assert_eq!(app.buf().cursor(), Pos::new(0, 1));
    app.handle_key(k('u'));
    assert_eq!(text(&app), "abc");
    assert_eq!(app.buf().cursor(), Pos::new(0, 1));
    app.handle_key(k('U'));
    assert_eq!(text(&app), "ac");
    app.handle_key(k('U'));
    assert_eq!(text(&app), "aXc");
    assert_eq!(app.buf().cursor(), Pos::new(0, 1));
}

#[test]
fn a_appends_after_selection_and_i_inserts_before() {
    let mut app = app_with("world");
    send(&mut app, "wi");
    // w selected "world" (0..=4). i inserts before the selection start.
    send(&mut app, "hello \x1b");
    assert_eq!(text(&app), "hello world");

    let mut app = app_with("abc def");
    send(&mut app, "wa");
    // w from 0 selects "abc " (head on the space). a inserts after the head.
    send(&mut app, "X\x1b");
    assert_eq!(text(&app), "abc Xdef");
}

#[test]
fn word_motions_make_helix_selections() {
    let mut app = app_with("foo bar baz");
    app.handle_key(k('w'));
    assert_eq!(app.buf().primary_text(), "foo ");
    app.handle_key(k('w'));
    assert_eq!(app.buf().primary_text(), "bar ");
    app.handle_key(k('b'));
    assert_eq!(app.buf().primary_text(), "bar ");
    app.handle_key(k('e'));
    assert_eq!(app.buf().primary_text(), "bar");
    // In select mode the same motion extends the existing anchor.
    app.handle_key(k('v'));
    app.handle_key(k('e'));
    assert_eq!(app.buf().primary_text(), "bar baz");
}

#[test]
fn backward_word_motion_does_not_select_the_next_word_first_letter() {
    let mut app = app_with("foo bar baz");
    app.handle_key(k('w'));
    app.handle_key(k('w'));
    app.handle_key(k('b'));
    assert_eq!(app.buf().primary_text(), "bar ");
    // Moving back again lands on "foo"; the old cursor was on the first
    // letter of "bar" and must not be pulled into the selection.
    app.handle_key(k('b'));
    assert_eq!(app.buf().primary_text(), "foo ");
    assert_eq!(app.buf().cursor(), Pos::new(0, 0));

    // Same case starting from a plain cursor on the first char of a word.
    let mut app = app_with("foo bar");
    app.buf_mut().set_cursor(Pos::new(0, 4));
    app.handle_key(k('b'));
    assert_eq!(app.buf().primary_text(), "foo ");
}

#[test]
fn delete_yank_paste() {
    let mut app = app_with("hello world");
    // w selects the word and the space that follows it.
    send(&mut app, "wd");
    assert_eq!(text(&app), "world");
    app.handle_key(k('p'));
    // p pastes after the cursor character ('w').
    assert_eq!(text(&app), "whello orld");

    // yank a character, move right, then paste after/before.
    let mut app = app_with("xyz");
    app.handle_key(k('y'));
    app.handle_key(k('l'));
    app.handle_key(k('p'));
    assert_eq!(text(&app), "xyxz");
    app.handle_key(k('u'));
    app.handle_key(KeyEvent::new(KeyCode::Char('P'), KeyModifiers::SHIFT));
    assert_eq!(text(&app), "xxyz");

    // P before a word selection.
    let mut app = app_with("foo bar");
    send(&mut app, "wy");
    app.handle_key(k('w'));
    app.handle_key(KeyEvent::new(KeyCode::Char('P'), KeyModifiers::SHIFT));
    assert_eq!(text(&app), "foo foo bar");
}

#[test]
fn line_selection_delete_and_linewise_paste() {
    let mut app = app_with("one\ntwo\nthree\n");
    send(&mut app, "x");
    assert_eq!(app.buf().primary_text(), "one\n");
    // x again extends to the next line.
    app.handle_key(k('x'));
    assert_eq!(app.buf().primary_text(), "one\ntwo\n");
    app.handle_key(k('d'));
    assert_eq!(text(&app), "three\n");
    app.handle_key(k('p'));
    assert_eq!(text(&app), "three\none\ntwo\n");
    // The pasted text is selected linewise, so pasting again repeats it.
    app.handle_key(k('p'));
    assert_eq!(text(&app), "three\none\ntwo\none\ntwo\n");
}

#[test]
fn alt_delete_does_not_yank_and_change_enters_insert() {
    let mut app = app_with("foo bar");
    app.handle_key(k('y')); // yank "f"
    send(&mut app, "ww");
    app.handle_key(alt('d')); // delete "bar" without replacing the register
    assert_eq!(text(&app), "foo ");
    app.handle_key(k('P'));
    assert_eq!(text(&app), "foo f");
    app.handle_key(k('u'));

    let mut app = app_with("foo bar");
    send(&mut app, "wwc");
    assert_eq!(app.mode, Mode::Insert);
    send(&mut app, "baz\x1b");
    assert_eq!(text(&app), "foo baz");
    app.handle_key(k('u'));
    assert_eq!(text(&app), "foo bar");
}

#[test]
fn multiple_cursors_insert_and_delete() {
    let mut app = app_with("aa\nbb\ncc\n");
    send(&mut app, "C");
    assert_eq!(app.buf().selections.len(), 2);
    app.handle_key(k('C'));
    assert_eq!(app.buf().selections.len(), 3);
    send(&mut app, "i>\x1b");
    assert_eq!(text(&app), ">aa\n>bb\n>cc\n");
    app.handle_key(k('u'));
    assert_eq!(text(&app), "aa\nbb\ncc\n");

    // Deleting the selections with `d` removes one character at every cursor.
    send(&mut app, "Cd");
    assert_eq!(text(&app), "a\nb\nc\n");
}

#[test]
fn multiple_cursors_keep_advancing_while_typing() {
    let mut app = app_with("aa\nbb\ncc\n");
    send(&mut app, "CCi>x\x1b");
    assert_eq!(text(&app), ">xaa\n>xbb\n>xcc\n");
    // Esc leaves every cursor on the last character it typed ('x').
    let cursors: Vec<_> = app
        .buf()
        .selections
        .iter()
        .map(|s| (s.head.line, s.head.col))
        .collect();
    assert_eq!(cursors, vec![(0, 1), (1, 1), (2, 1)]);
    app.handle_key(k('u'));
    assert_eq!(text(&app), "aa\nbb\ncc\n");
}

#[test]
fn insert_without_editing_does_not_move_cursor_left() {
    let mut app = app_with("abc");
    app.buf_mut().set_cursor(soe::document::Pos::new(0, 1));
    send(&mut app, "i\x1b");
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 1));
    // `a` inserts after the cursor, so Escape returns to the original char.
    send(&mut app, "a\x1b");
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 1));
    // `A` types at the end of the line and Escape lands on the last typed
    // character.
    send(&mut app, "AXY\x1b");
    assert_eq!(text(&app), "abcXY");
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 4));
}

#[test]
fn shift_arrows_extend_selection() {
    let mut app = app_with("abc\ndef");
    app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT));
    assert_eq!(app.buf().primary_text(), "ab");
    assert_eq!(app.mode, Mode::Normal);
    app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
    assert_eq!(app.buf().primary_text(), "abc\nde");
    app.handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
    assert_eq!(app.buf().primary_text(), "abc\nd");
}

#[test]
fn tab_and_ctrl_i_jump_forward_on_legacy_terminals() {
    let mut app = app_with("abc abc");
    send(&mut app, "/bc\n");
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 2));
    app.handle_key(ctrl('o'));
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 0));
    // Legacy terminals send Tab for Ctrl-i.
    app.handle_key(code(KeyCode::Tab));
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 2));
}

#[test]
fn search_and_select_mode_accumulation() {
    let mut app = app_with("one two one two one");
    send(&mut app, "/one\n");
    assert_eq!(app.buf().primary_text(), "one");
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 2));
    app.handle_key(k('n'));
    assert_eq!(app.buf().primary_text(), "one");
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 10));
    app.handle_key(k('N'));
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 2));
    // Select mode + n keeps the old selection and adds the next one.
    send(&mut app, "vn");
    assert_eq!(app.buf().selections.len(), 2);
    send(&mut app, "d");
    assert_eq!(text(&app), " two  two one");
}

#[test]
fn regex_search_and_select() {
    let mut app = app_with("a1 b22 c333");
    send(&mut app, "/[0-9]+\n");
    assert_eq!(app.buf().primary_text(), "1");
    app.handle_key(k('n'));
    assert_eq!(app.buf().primary_text(), "22");
    app.handle_key(k('n'));
    assert_eq!(app.buf().primary_text(), "333");
    app.handle_key(k('n'));
    assert_eq!(app.buf().primary_text(), "1");

    // `s` selects matches inside the current selection. A single cursor only
    // covers one character, so use `%s` to select regex matches file-wide.
    let mut app = app_with("a1 b2 c3");
    send(&mut app, "s[0-9]\n");
    assert_eq!(app.buf().selections.len(), 1);
    app.handle_key(k('%'));
    send(&mut app, "s[0-9]\n");
    assert_eq!(app.buf().selections.len(), 3);
    assert_eq!(app.buf().selection_text(app.buf().selections[0]), "1");
    assert_eq!(app.buf().selection_text(app.buf().selections[2]), "3");

    // S splits the selection around matches.
    let mut app = app_with("one,two,three");
    app.handle_key(k('%'));
    send(&mut app, "S,\n");
    let texts: Vec<String> = app
        .buf()
        .selections
        .iter()
        .map(|s| app.buf().selection_text(*s))
        .collect();
    assert_eq!(texts, vec!["one", "two", "three"]);

    // K keeps selections matching a regex.
    app.handle_key(k('K'));
    send(&mut app, "t\n");
    assert_eq!(app.buf().selections.len(), 2);
}

#[test]
fn star_search_uses_selection() {
    let mut app = app_with("cat dog cat catalog");
    send(&mut app, "w*");
    assert_eq!(app.buf().primary_text(), "cat");
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 10));
    app.handle_key(k('n'));
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 2));
}

#[test]
fn goto_mode_and_line_number() {
    let mut app = app_with("zero\n  one\n\ntwo\nthree");
    app.handle_key(k('g'));
    app.handle_key(k('g'));
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 0));
    app.handle_key(k('g'));
    app.handle_key(k('e'));
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(4, 4));
    app.handle_key(k('g'));
    app.handle_key(k('h'));
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(4, 0));
    app.handle_key(k('g'));
    app.handle_key(k('s'));
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(4, 0));
    app.handle_key(k('G'));
    send(&mut app, "2\n");
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(1, 0));

    // g| goes to a column on the current line.
    app.handle_key(k('g'));
    app.handle_key(k('|'));
    send(&mut app, "3\n");
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(1, 2));

    // In select mode goto motions extend and select mode remains active.
    send(&mut app, "vgg");
    assert_eq!(app.buf().primary().start(), soe::document::Pos::new(0, 0));
    assert_eq!(app.buf().primary().end(), soe::document::Pos::new(1, 2));
    assert_eq!(app.mode, Mode::Select);
    // v g | also returns to Select after the column prompt.
    let mut app = app_with("abcd\nefgh");
    send(&mut app, "vg|3\n");
    assert_eq!(
        app.buf().primary(),
        soe::buffer::Selection::new(soe::document::Pos::new(0, 0), soe::document::Pos::new(0, 2))
    );
    assert_eq!(app.mode, Mode::Select);

    // Buffer-switch goto commands must still leave Goto mode when there is
    // only one buffer, and Escape from Goto in Select mode restores Select.
    let mut app = app_with("abcd");
    send(&mut app, "ggn");
    assert_eq!(app.mode, Mode::Normal);
    send(&mut app, "ggp");
    assert_eq!(app.mode, Mode::Normal);
    send(&mut app, "vg");
    app.handle_key(code(KeyCode::Esc));
    assert_eq!(app.mode, Mode::Select);
}

fn word_label_summary(app: &Editor) -> Vec<(Pos, Pos, [char; 2])> {
    app.goto_word_candidates
        .iter()
        .map(|c| (c.start, c.end, c.label))
        .collect()
}

#[test]
fn goto_word_labels_are_ordered_around_cursor_and_jump_to_words() {
    let mut app = app_with("alpha beta gamma\ndelta epsilon\n");
    app.set_viewport(10, 80);
    // Cursor inside "beta": beta itself gets no label.
    app.buf_mut().set_cursor(Pos::new(0, 8));
    app.buf_mut().normalize();
    send(&mut app, "gw");
    assert_eq!(
        app.mode,
        Mode::GotoWord {
            extend: false,
            first: None
        }
    );
    assert_eq!(
        word_label_summary(&app),
        vec![
            (Pos::new(0, 11), Pos::new(0, 15), ['a', 'a']), // gamma
            (Pos::new(0, 0), Pos::new(0, 4), ['a', 'b']),   // alpha
            (Pos::new(1, 0), Pos::new(1, 4), ['a', 'c']),   // delta
            (Pos::new(1, 6), Pos::new(1, 12), ['a', 'd']),  // epsilon
        ]
    );

    // First letter narrows to labels starting with it; second jumps.
    app.handle_key(k('a'));
    assert_eq!(
        app.mode,
        Mode::GotoWord {
            extend: false,
            first: Some(0)
        }
    );
    app.handle_key(k('c'));
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        app.buf().primary(),
        Selection::new(Pos::new(1, 0), Pos::new(1, 4))
    );
    assert_eq!(app.buf().primary_text(), "delta");
    assert!(app.goto_word_candidates.is_empty());

    // The jump is on the jumplist.
    app.handle_key(ctrl('o'));
    assert_eq!(app.buf().cursor(), Pos::new(0, 8));
    app.handle_key(ctrl('i'));
    assert_eq!(app.buf().primary_text(), "delta");

    // Escape, an invalid first letter, an invalid second letter and uppercase
    // all cancel and restore the previous selection/mode.
    for keys in ["gw\x1b", "gwz", "gwaz", "gwA"] {
        let mut app = app_with("alpha beta gamma\ndelta epsilon\n");
        app.set_viewport(10, 80);
        app.buf_mut().set_cursor(Pos::new(0, 8));
        app.buf_mut().normalize();
        send(&mut app, keys);
        assert_eq!(app.mode, Mode::Normal, "keys {keys:?}");
        assert!(app.goto_word_candidates.is_empty(), "keys {keys:?}");
        assert_eq!(app.buf().cursor(), Pos::new(0, 8), "keys {keys:?}");
    }

    // Backspace after the first letter returns to the first-letter prompt.
    let mut app = app_with("alpha beta gamma\ndelta epsilon\n");
    app.set_viewport(10, 80);
    app.buf_mut().set_cursor(Pos::new(0, 8));
    app.buf_mut().normalize();
    send(&mut app, "gw");
    app.handle_key(k('a'));
    app.handle_key(code(KeyCode::Backspace));
    assert_eq!(
        app.mode,
        Mode::GotoWord {
            extend: false,
            first: None
        }
    );
    send(&mut app, "ab");
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.buf().primary_text(), "alpha");
}

#[test]
fn goto_word_extends_from_select_and_only_labels_eligible_visible_words() {
    // Entered via `v g w`: the jump extends the old selection and returns to
    // Select mode.
    let mut app = app_with("alpha beta gamma\ndelta epsilon\n");
    app.set_viewport(10, 80);
    send(&mut app, "vgw");
    assert_eq!(
        app.mode,
        Mode::GotoWord {
            extend: true,
            first: None
        }
    );
    // Cursor is inside alpha, so labels start with beta.
    assert_eq!(
        word_label_summary(&app),
        vec![
            (Pos::new(0, 6), Pos::new(0, 9), ['a', 'a']),   // beta
            (Pos::new(0, 11), Pos::new(0, 15), ['a', 'b']), // gamma
            (Pos::new(1, 0), Pos::new(1, 4), ['a', 'c']),   // delta
            (Pos::new(1, 6), Pos::new(1, 12), ['a', 'd']),  // epsilon
        ]
    );
    send(&mut app, "ab");
    assert_eq!(app.mode, Mode::Select);
    assert_eq!(
        app.buf().primary(),
        Selection::new(Pos::new(0, 0), Pos::new(0, 15))
    );
    assert_eq!(app.buf().primary_text(), "alpha beta gamma");

    // Escape from word labels in Select mode restores Select mode.
    let mut app = app_with("alpha beta gamma\n");
    app.set_viewport(10, 80);
    send(&mut app, "vgw");
    app.handle_key(code(KeyCode::Esc));
    assert_eq!(app.mode, Mode::Select);
    assert!(app.goto_word_candidates.is_empty());

    // Single-character words and punctuation runs are not candidates.
    let mut app = app_with("a bb cc-dd ee\n");
    app.set_viewport(10, 80);
    app.buf_mut().set_cursor(Pos::new(0, 2)); // inside bb
    app.buf_mut().normalize();
    send(&mut app, "gw");
    assert_eq!(
        word_label_summary(&app),
        vec![
            (Pos::new(0, 5), Pos::new(0, 6), ['a', 'a']),   // cc
            (Pos::new(0, 8), Pos::new(0, 9), ['a', 'b']),   // dd
            (Pos::new(0, 11), Pos::new(0, 12), ['a', 'c']), // ee
        ]
    );
    app.handle_key(code(KeyCode::Esc));

    // Only lines currently in the viewport contribute candidates. With one
    // visible line and the cursor on its only word, there is nothing to jump
    // to.
    let mut app = app_with("alpha beta\nzeta eta\nomega\n");
    app.set_viewport(2, 80);
    app.buf_mut().scroll_top = 2;
    app.buf_mut().set_cursor(Pos::new(2, 0));
    app.buf_mut().normalize();
    send(&mut app, "gw");
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.goto_word_candidates.is_empty());
    assert!(app.message.as_ref().unwrap().contains("No words"));
}

#[test]
fn find_char_across_lines_and_repeat() {
    let mut app = app_with("abc\ndef\nabc");
    app.handle_key(k('f'));
    app.handle_key(k('c'));
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 2));
    app.handle_key(alt('.'));
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(2, 2));
    send(&mut app, "ggt");
    app.handle_key(k('c'));
    // t lands on the character just before the found 'c' (the 'b').
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 1));
    app.handle_key(k('F'));
    app.handle_key(k('e'));
    // There is no 'e' before column 1 on this line, so the failed motion
    // leaves the selection alone.
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 1));
    send(&mut app, "ggllllll");
    app.handle_key(k('F'));
    app.handle_key(k('e'));
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(1, 1));
}

#[test]
fn case_replace_join_and_indent() {
    let mut app = app_with("hello world");
    send(&mut app, "w`");
    assert_eq!(text(&app), "hello world");
    send(&mut app, "w~");
    assert_eq!(text(&app), "hello WORLD");
    app.handle_key(k('u'));
    assert_eq!(text(&app), "hello world");

    let mut app = app_with("abcdef");
    send(&mut app, "w");
    app.handle_key(k('r'));
    app.handle_key(k('x'));
    assert_eq!(text(&app), "xxxxxx");

    let mut app = app_with("one\ntwo\nthree");
    app.handle_key(k('%'));
    app.handle_key(k('J'));
    assert_eq!(text(&app), "one two three");

    let mut app = app_with("a\nb\nc");
    send(&mut app, "xx");
    assert_eq!(app.buf().primary_text(), "a\nb\n");
    app.handle_key(k('>'));
    assert_eq!(text(&app), "    a\n    b\nc");
    app.handle_key(k('<'));
    assert_eq!(text(&app), "a\nb\nc");
}

#[test]
fn increment_decrement_numbers() {
    let mut app = app_with("x = 41; y = 0x0f; z = -1");
    send(&mut app, "/41\n");
    app.handle_key(ctrl('a'));
    assert_eq!(text(&app), "x = 42; y = 0x0f; z = -1");
    app.handle_key(ctrl('x'));
    app.handle_key(ctrl('x'));
    assert_eq!(text(&app), "x = 40; y = 0x0f; z = -1");
    send(&mut app, "/0x0f\n");
    app.handle_key(ctrl('a'));
    assert_eq!(text(&app), "x = 40; y = 0x10; z = -1");
    send(&mut app, "/-1\n");
    app.handle_key(ctrl('a'));
    assert_eq!(text(&app), "x = 40; y = 0x10; z = 0");
}

#[test]
fn increment_follows_selection_semantics_and_supports_radices() {
    // A plain cursor is a one-character selection: Ctrl-a on a non-digit does
    // not look ahead to a later number on the line.
    let mut app = app_with("x = 41");
    app.buf_mut().set_cursor(Pos::new(0, 0));
    app.handle_key(ctrl('a'));
    assert_eq!(text(&app), "x = 41");

    // On a single digit, only that digit is incremented (Helix behavior).
    let mut app = app_with("x = 41");
    app.buf_mut().set_cursor(Pos::new(0, 4));
    app.handle_key(ctrl('a'));
    assert_eq!(text(&app), "x = 51");
    app.buf_mut().set_cursor(Pos::new(0, 5));
    app.handle_key(ctrl('a'));
    assert_eq!(text(&app), "x = 52");

    // A cursor on '-' is not itself a number.
    let mut app = app_with("y = -10");
    app.buf_mut().set_cursor(Pos::new(0, 4));
    app.handle_key(ctrl('a'));
    assert_eq!(text(&app), "y = -10");

    // Arbitrary selected text containing digits is not partially incremented.
    let mut app = app_with("x = 41");
    app.handle_key(k('%'));
    app.handle_key(ctrl('a'));
    assert_eq!(text(&app), "x = 41");

    // Whole-number selections: underscores, leading zeros and 0b/0o/0x forms.
    let mut app = app_with("1_999 0b0011 0o017 0x000f 0xABCD");
    app.handle_key(k('%'));
    send(&mut app, "s\\S+\n");
    assert_eq!(app.buf().selections.len(), 5);
    app.handle_key(ctrl('a'));
    assert_eq!(text(&app), "2_000 0b0100 0o020 0x0010 0xABCE");
    let texts: Vec<String> = app
        .buf()
        .selections
        .iter()
        .map(|s| app.buf().selection_text(*s))
        .collect();
    assert_eq!(texts, vec!["2_000", "0b0100", "0o020", "0x0010", "0xABCE"]);
    app.handle_key(ctrl('x'));
    assert_eq!(text(&app), "1_999 0b0011 0o017 0x000f 0xABCD");
}

#[test]
fn comments_toggle_for_file_type() {
    let mut app = app_with("one\n  two\n\nthree\n");
    app.buf_mut().doc.path = Some(PathBuf::from("/tmp/x.rs"));
    send(&mut app, "xx");
    app.handle_key(ctrl('c'));
    assert_eq!(text(&app), "// one\n//   two\n\nthree\n");
    app.handle_key(ctrl('c'));
    assert_eq!(text(&app), "one\n  two\n\nthree\n");

    let mut app = app_with("a = 1\nb = 2\n");
    app.buf_mut().doc.path = Some(PathBuf::from("/tmp/x.py"));
    send(&mut app, "x");
    app.handle_key(ctrl('c'));
    assert_eq!(text(&app), "# a = 1\nb = 2\n");
}

#[test]
fn surrounds_and_text_objects() {
    let mut app = app_with("let x = foo(bar);");
    send(&mut app, "/bar\n");
    send(&mut app, "ms[");
    assert_eq!(text(&app), "let x = foo([bar]);");
    assert_eq!(app.buf().primary_text(), "bar");
    send(&mut app, "mr[(");
    assert_eq!(text(&app), "let x = foo((bar));");
    send(&mut app, "md(");
    assert_eq!(text(&app), "let x = foo(bar);");

    let mut app = app_with("one two three");
    app.handle_key(k('m'));
    app.handle_key(k('i'));
    app.handle_key(k('w'));
    assert_eq!(app.buf().primary_text(), "one");
    app.handle_key(k('m'));
    app.handle_key(k('a'));
    app.handle_key(k('w'));
    assert_eq!(app.buf().primary_text(), "one ");

    let mut app = app_with("f(a[b]c)");
    app.buf_mut().set_cursor(soe::document::Pos::new(0, 4));
    app.handle_key(k('m'));
    app.handle_key(k('m'));
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 3));
}

#[test]
fn view_mode_scrolls_without_moving_cursor() {
    let mut app = app_with("0\n1\n2\n3\n4\n5\n6\n7\n8\n9\n");
    app.set_viewport(5, 80);
    // Merely entering one-shot view mode must not move the viewport.
    app.buf_mut().scroll_top = 2;
    app.handle_key(k('z'));
    assert!(matches!(app.mode, Mode::View { sticky: false }));
    assert_eq!(app.buf().scroll_top, 2);
    app.handle_key(code(KeyCode::Esc));
    assert_eq!(app.buf().scroll_top, 2);
    app.buf_mut().scroll_top = 0;
    app.handle_key(k('z'));
    app.handle_key(k('b'));
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 0));
    assert_eq!(app.buf().scroll_top, 0);
    app.handle_key(k('Z'));
    for _ in 0..4 {
        app.handle_key(k('j'));
    }
    assert!(matches!(app.mode, Mode::View { sticky: true }));
    assert_eq!(app.buf().scroll_top, 4);
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 0));
    app.handle_key(code(KeyCode::Esc));
    assert_eq!(app.mode, Mode::Normal);

    // Goto view alignments.
    send(&mut app, "gggg");
    assert_eq!(app.buf().scroll_top, 4);
    send(&mut app, "ggg");
}

#[test]
fn prompt_editing_and_history() {
    let mut app = app_with("abc");
    app.handle_key(k(':'));
    send(&mut app, "help");
    app.handle_key(code(KeyCode::Esc));
    assert_eq!(app.mode, Mode::Normal);
    command(&mut app, "help");
    assert!(app.message.as_ref().unwrap().contains("insert"));
    app.handle_key(k(':'));
    app.handle_key(code(KeyCode::Up));
    assert_eq!(app.input.text, "help");
    app.handle_key(code(KeyCode::Esc));

    // Command completion with Tab.
    app.handle_key(k(':'));
    send(&mut app, "bn");
    assert_eq!(app.input.text, "bn");
    app.handle_key(code(KeyCode::Tab));
    assert_eq!(app.input.text, "bnext");
    app.handle_key(code(KeyCode::Esc));

    // Tab cycles through all commands sharing a prefix.
    app.handle_key(k(':'));
    app.handle_key(k('b'));
    for expected in ["bclose", "bclose!", "bnext", "bprev", "buffers", "b"] {
        app.handle_key(code(KeyCode::Tab));
        assert_eq!(app.input.text, expected);
    }
    app.handle_key(code(KeyCode::Esc));

    // Command line editing: Ctrl-u clears, Ctrl-w deletes a word.
    app.handle_key(k(':'));
    send(&mut app, "write foo");
    app.handle_key(ctrl('w'));
    assert_eq!(app.input.text, "write ");
    app.handle_key(ctrl('u'));
    assert_eq!(app.input.text, "");
    app.handle_key(code(KeyCode::Esc));
}

#[test]
fn buffer_picker_switches_buffers() {
    let dir = temp_dir("buffers");
    std::fs::write(dir.join("one.txt"), "one\n").unwrap();
    std::fs::write(dir.join("two.txt"), "two\n").unwrap();
    let mut app = Editor::with_files(&[dir.join("one.txt"), dir.join("two.txt")]).unwrap();
    assert_eq!(app.buffers.len(), 2);
    app.handle_key(k(' '));
    app.handle_key(k('b'));
    assert_eq!(app.mode, Mode::Picker);
    send(&mut app, "two");
    app.handle_key(code(KeyCode::Enter));
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.active, 1);
    assert_eq!(text(&app), "two\n");
    // g a jumps to the alternate buffer.
    app.handle_key(k('g'));
    app.handle_key(k('a'));
    assert_eq!(app.active, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_picker_opens_relative_file() {
    let dir = temp_dir("files");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(dir.join("README.md"), "hi\n").unwrap();
    let mut app = Editor::scratch();
    app.cwd = dir.clone();
    app.handle_key(k(' '));
    app.handle_key(k('f'));
    assert!(matches!(app.mode, Mode::Picker));
    send(&mut app, "main");
    app.handle_key(code(KeyCode::Enter));
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(text(&app), "fn main() {}\n");
    assert_eq!(app.buffers.len(), 2);

    // Space f starts fresh; Space ' reopens the last picker with its query.
    app.handle_key(k(' '));
    app.handle_key(k('f'));
    assert_eq!(app.picker.as_ref().unwrap().query, "");
    send(&mut app, "main");
    app.handle_key(code(KeyCode::Esc));
    app.handle_key(k(' '));
    app.handle_key(k('\''));
    assert_eq!(app.picker.as_ref().unwrap().query, "main");
    assert_eq!(app.mode, Mode::Picker);
    app.handle_key(code(KeyCode::Esc));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn changed_files_picker_lists_git_changes_and_opens_the_selected_file() {
    if Command::new("git").arg("--version").output().is_err() {
        return; // git is not installed; the picker reports this to users.
    }
    let dir = temp_dir("changed-files");
    let repo = dir.join("repo");
    std::fs::create_dir_all(repo.join("sub")).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.email", "soe@example.invalid"]);
    git(&repo, &["config", "user.name", "soe test"]);
    for (name, content) in [
        ("tracked.txt", "one\n"),
        ("staged.txt", "base\n"),
        ("deleted.txt", "gone\n"),
        ("rename_old.txt", "rename me\n"),
        ("both.txt", "base\n"),
        ("conflict.txt", "base\n"),
    ] {
        std::fs::write(repo.join(name), content).unwrap();
    }
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "initial"]);

    // Produce a real merge conflict (UU) on conflict.txt.
    git(&repo, &["checkout", "-q", "-b", "side"]);
    std::fs::write(repo.join("conflict.txt"), "side\n").unwrap();
    git(&repo, &["add", "conflict.txt"]);
    git(&repo, &["commit", "-q", "-m", "side change"]);
    git(&repo, &["checkout", "-q", "main"]);
    std::fs::write(repo.join("conflict.txt"), "main\n").unwrap();
    git(&repo, &["add", "conflict.txt"]);
    git(&repo, &["commit", "-q", "-m", "main change"]);
    let merge = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["merge", "side"])
        .output()
        .unwrap();
    assert!(!merge.status.success(), "merge should conflict");

    // Unstaged modification, staged modification, deletion, staged rename,
    // untracked file (including one with a space in a subdirectory), and a
    // file with both staged and unstaged changes.
    std::fs::write(repo.join("tracked.txt"), "one changed\n").unwrap();
    std::fs::write(repo.join("staged.txt"), "staged change\n").unwrap();
    git(&repo, &["add", "staged.txt"]);
    std::fs::remove_file(repo.join("deleted.txt")).unwrap();
    git(&repo, &["mv", "rename_old.txt", "renamed.txt"]);
    std::fs::write(repo.join("new.txt"), "untracked\n").unwrap();
    std::fs::write(repo.join("sub").join("new file.txt"), "nested\n").unwrap();
    std::fs::write(repo.join("both.txt"), "staged part\n").unwrap();
    git(&repo, &["add", "both.txt"]);
    std::fs::write(repo.join("both.txt"), "unstaged part\n").unwrap();

    let mut app = Editor::scratch();
    app.cwd = repo.clone();
    send(&mut app, " g");
    assert_eq!(app.mode, Mode::Picker);
    let picker = app.picker.as_ref().unwrap();
    assert_eq!(picker.kind, PickerKind::ChangedFiles);
    assert_eq!(picker.title, " Changed files ");
    let entries: Vec<(String, String)> = picker
        .items
        .iter()
        .map(|item| (item.label.clone(), item.detail.clone()))
        .collect();
    assert_eq!(
        entries,
        vec![
            ("both.txt".to_string(), "staged + unstaged".to_string()),
            ("conflict.txt".to_string(), "conflicted".to_string()),
            ("new.txt".to_string(), "untracked".to_string()),
            ("renamed.txt".to_string(), "renamed".to_string()),
            ("staged.txt".to_string(), "staged modification".to_string()),
            ("sub/new file.txt".to_string(), "untracked".to_string()),
            ("tracked.txt".to_string(), "modified".to_string()),
        ]
    );
    assert!(picker.items.iter().all(|item| item
        .path
        .as_ref()
        .unwrap()
        .starts_with(std::fs::canonicalize(&repo).unwrap())));

    // Filter and open: typing narrows the list, Enter opens the changed file.
    send(&mut app, "tracked");
    assert_eq!(app.picker.as_ref().unwrap().filtered.len(), 1);
    app.handle_key(code(KeyCode::Enter));
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(text(&app), "one changed\n");
    assert_eq!(app.buffers.len(), 2);
    assert_eq!(
        app.buf().doc.path.as_ref(),
        Some(&soe::document::absolute_path(&repo.join("tracked.txt")))
    );

    // A fresh Space g starts with an empty query; Space ' reopens the changed
    // files picker with the previous query.
    send(&mut app, " g");
    assert_eq!(app.picker.as_ref().unwrap().query, "");
    send(&mut app, "staged");
    app.handle_key(code(KeyCode::Esc));
    send(&mut app, " '");
    assert_eq!(app.mode, Mode::Picker);
    {
        let picker = app.picker.as_ref().unwrap();
        assert_eq!(picker.kind, PickerKind::ChangedFiles);
        assert_eq!(picker.query, "staged");
        assert_eq!(picker.filtered.len(), 1);
    }
    app.handle_key(code(KeyCode::Esc));

    // Works when cwd is a subdirectory of the repository: paths are resolved
    // from the git work-tree root.
    let mut sub = Editor::scratch();
    sub.cwd = repo.join("sub");
    send(&mut sub, " g");
    assert_eq!(sub.mode, Mode::Picker);
    {
        let picker = sub.picker.as_ref().unwrap();
        assert_eq!(picker.kind, PickerKind::ChangedFiles);
        assert!(picker.items.iter().any(|item| item.label == "tracked.txt"));
    }
    sub.handle_key(code(KeyCode::Esc));

    // Outside a git repository the picker does not open and reports why.
    let plain = temp_dir("not-a-repo");
    let mut outside = Editor::scratch();
    outside.cwd = plain.clone();
    send(&mut outside, " g");
    assert_eq!(outside.mode, Mode::Normal);
    assert!(outside.picker.is_none());
    assert!(outside
        .message
        .as_ref()
        .unwrap()
        .contains("Not inside a git repository"));

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&plain);
}

#[cfg(unix)]
#[test]
fn changed_files_picker_handles_non_utf8_and_control_character_filenames() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let dir = temp_dir("changed-files-raw-names");
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    let bad_bytes = b"bad\xFFname.txt";
    let bad_name = OsString::from_vec(bad_bytes.to_vec());
    let bad_path = repo.join(&bad_name);
    std::fs::write(&bad_path, "raw name\n").unwrap();
    let fe_bytes = b"bad\xFEname.txt";
    let fe_path = repo.join(OsString::from_vec(fe_bytes.to_vec()));
    std::fs::write(&fe_path, "raw fe name\n").unwrap();
    let control_name = "line\nbreak.txt";
    std::fs::write(repo.join(control_name), "control name\n").unwrap();

    let mut app = Editor::scratch();
    app.cwd = repo.clone();
    send(&mut app, " g");
    assert_eq!(app.mode, Mode::Picker);
    {
        let picker = app.picker.as_ref().unwrap();
        assert_eq!(picker.items.len(), 3);
        // Invalid bytes are hex-escaped, so the two bad filenames no longer
        // collapse to the same U+FFFD display label.
        assert_eq!(picker.items[0].label, "bad\\xFEname.txt");
        assert_eq!(picker.items[0].path.as_ref(), Some(&fe_path));
        assert_eq!(picker.items[1].label, "bad\\xFFname.txt");
        assert_eq!(picker.items[1].path.as_ref(), Some(&bad_path));
        assert_ne!(picker.items[0].label, picker.items[1].label);
        assert_eq!(picker.items[2].label, "line\\nbreak.txt");
        assert_eq!(
            picker.items[2].path.as_ref(),
            Some(&soe::document::absolute_path(&repo.join(control_name)))
        );
        assert_eq!(picker.items[2].detail, "untracked");
    }

    // The control character is escaped only for display; the raw path opens.
    send(&mut app, "break");
    app.handle_key(code(KeyCode::Enter));
    assert_eq!(text(&app), "control name\n");
    assert_eq!(
        app.buf().doc.path.as_ref(),
        Some(&soe::document::absolute_path(&repo.join(control_name)))
    );

    // Each non-UTF-8 filename opens through its raw OS bytes, not through the
    // escaped display label.
    send(&mut app, " gxFE");
    assert_eq!(
        app.picker
            .as_ref()
            .unwrap()
            .selected_item()
            .unwrap()
            .path
            .as_ref(),
        Some(&fe_path)
    );
    app.handle_key(code(KeyCode::Enter));
    assert_eq!(text(&app), "raw fe name\n");
    assert_eq!(
        app.buf()
            .doc
            .path
            .as_ref()
            .unwrap()
            .file_name()
            .unwrap()
            .as_encoded_bytes(),
        fe_bytes.as_slice()
    );

    send(&mut app, " gxFF");
    assert_eq!(
        app.picker
            .as_ref()
            .unwrap()
            .selected_item()
            .unwrap()
            .path
            .as_ref(),
        Some(&bad_path)
    );
    app.handle_key(code(KeyCode::Enter));
    assert_eq!(text(&app), "raw name\n");
    let opened = app.buf().doc.path.as_ref().unwrap();
    assert_eq!(
        opened.file_name().unwrap().as_encoded_bytes(),
        bad_bytes.as_slice()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn commands_save_open_switch_close_and_quit() {
    let dir = temp_dir("commands");
    let path = dir.join("a.txt");
    std::fs::write(&path, "alpha\n").unwrap();
    let mut app = Editor::with_files(std::slice::from_ref(&path)).unwrap();
    send(&mut app, "iX\x1b");
    assert!(app.buf().doc.modified);
    // :q refuses to discard unsaved changes.
    command(&mut app, "q");
    assert!(!app.should_quit);
    assert!(app.message.as_ref().unwrap().contains("Unsaved"));
    // :q! closes the only buffer and quits.
    command(&mut app, "q!");
    assert!(app.should_quit);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "alpha\n");

    // Save with Ctrl-s, undo and redo should preserve the saved marker.
    let mut app = Editor::with_files(std::slice::from_ref(&path)).unwrap();
    send(&mut app, "iX\x1b");
    app.handle_key(ctrl('s'));
    assert!(!app.buf().doc.modified);
    app.handle_key(k('u'));
    assert!(app.buf().doc.modified);
    app.handle_key(k('U'));
    assert!(!app.buf().doc.modified);
    app.handle_key(k('u'));
    assert_eq!(text(&app), "alpha\n");
    // Restore the on-disk file, which the save test above modified.
    std::fs::write(&path, "alpha\n").unwrap();

    // :w refuses a scratch buffer with no file name.
    let mut app = Editor::scratch();
    send(&mut app, "inew\x1b");
    command(&mut app, "w!");
    assert!(app.message.as_ref().unwrap().contains("No file name"));
    let new_path = dir.join("new.txt");
    command(&mut app, &format!("w {}", new_path.display()));
    assert_eq!(std::fs::read_to_string(&new_path).unwrap(), "new");
    assert!(!app.buf().doc.modified);
    command(&mut app, &format!("open {}", path.display()));
    assert_eq!(app.buffers.len(), 2);
    assert_eq!(text(&app), "alpha\n");
    command(&mut app, "bprev");
    assert_eq!(text(&app), "new");
    command(&mut app, "bnext");
    assert_eq!(text(&app), "alpha\n");
    command(&mut app, "bclose");
    assert_eq!(app.buffers.len(), 1);
    assert_eq!(text(&app), "new");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_as_renames_only_the_current_buffer_and_refuses_other_open_buffers() {
    let dir = temp_dir("saveas");
    let one = dir.join("one.txt");
    let two = dir.join("two.txt");
    let three = dir.join("three.txt");
    let four = dir.join("four.txt");
    let spaced = dir.join("with space.txt");
    std::fs::write(&one, "one\n").unwrap();

    let mut app = Editor::with_files(std::slice::from_ref(&one)).unwrap();
    send(&mut app, "iA\x1b");
    command(&mut app, &format!("w {}", two.display()));
    assert_eq!(std::fs::read_to_string(&one).unwrap(), "one\n");
    assert_eq!(std::fs::read_to_string(&two).unwrap(), "Aone\n");
    assert_eq!(
        app.buf().doc.path.as_ref(),
        Some(&soe::document::absolute_path(&two))
    );
    assert!(!app.buf().doc.modified);

    // Undo/redo around save-as: the saved state is unmodified, the earlier
    // state is modified.
    app.handle_key(k('u'));
    assert_eq!(text(&app), "one\n");
    assert!(app.buf().doc.modified);
    app.handle_key(k('U'));
    assert_eq!(text(&app), "Aone\n");
    assert!(!app.buf().doc.modified);

    // Open the original file as a second buffer and try to save-as over the
    // first buffer's path. It must be refused and leave both buffers/files
    // untouched.
    command(&mut app, &format!("open {}", one.display()));
    assert_eq!(app.buffers.len(), 2);
    assert_eq!(app.active, 1);
    send(&mut app, "iB\x1b");
    command(&mut app, &format!("w {}", two.display()));
    assert!(
        app.message.as_ref().unwrap().contains("already open"),
        "message: {:?}",
        app.message
    );
    assert_eq!(std::fs::read_to_string(&two).unwrap(), "Aone\n");
    assert_eq!(std::fs::read_to_string(&one).unwrap(), "one\n");
    assert_eq!(text(&app), "Bone\n");
    assert!(app.buf().doc.modified);
    assert_eq!(
        app.buf().doc.path.as_ref(),
        Some(&soe::document::absolute_path(&one))
    );

    // Saving-as to a genuinely new path is allowed, including a quoted path
    // with spaces, and :wq <path> writes then closes only the current buffer.
    command(&mut app, &format!("w {}", three.display()));
    assert_eq!(std::fs::read_to_string(&three).unwrap(), "Bone\n");
    assert_eq!(std::fs::read_to_string(&one).unwrap(), "one\n");
    command(&mut app, &format!("w \"{}\"", spaced.display()));
    assert_eq!(std::fs::read_to_string(&spaced).unwrap(), "Bone\n");
    assert_eq!(
        app.buf().doc.path.as_ref(),
        Some(&soe::document::absolute_path(&spaced))
    );
    send(&mut app, "iC\x1b");
    command(&mut app, &format!("wq {}", four.display()));
    assert_eq!(std::fs::read_to_string(&four).unwrap(), "CBone\n");
    assert_eq!(app.buffers.len(), 1);
    assert!(!app.should_quit);
    assert_eq!(text(&app), "Aone\n");

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn save_as_and_open_resolve_nonexistent_files_through_symlinked_parents() {
    use std::os::unix::fs::symlink;

    let dir = temp_dir("symlink-parent");
    let real = dir.join("real");
    std::fs::create_dir_all(&real).unwrap();
    let link = dir.join("link");
    symlink(&real, &link).unwrap();

    let real_new = real.join("new.txt");
    let real_other = real.join("other.txt");
    let link_new = link.join("new.txt");
    let link_other = link.join("other.txt");

    // Opening both spellings of the same nonexistent file yields one buffer.
    let dedup = Editor::with_files(&[real_new.clone(), link_new.clone()]).unwrap();
    assert_eq!(dedup.buffers.len(), 1);
    assert_eq!(
        dedup.buffers[0].doc.path.as_ref(),
        Some(&soe::document::absolute_path(&real_new))
    );

    // Two genuinely different new files, one addressed through the real
    // parent and one later addressed through the symlinked parent.
    let mut app = Editor::with_files(std::slice::from_ref(&real_new)).unwrap();
    app.buffers.push(Buffer::new(Document::from_text("")));
    app.buffers[1].doc.path = Some(soe::document::absolute_path(&real_other));
    app.active = 0;
    send(&mut app, "iA\x1b");
    // `:open link/other.txt` (which does not exist yet) must find buffer 1
    // rather than creating a duplicate via the symlinked parent.
    command(&mut app, &format!("open {}", link_other.display()));
    assert_eq!(app.buffers.len(), 2);
    assert_eq!(app.active, 1);
    send(&mut app, "iB\x1b");

    // Save-as over buffer 0's not-yet-created file through the symlinked
    // parent must be refused.
    command(&mut app, &format!("w {}", link_new.display()));
    assert!(
        app.message.as_ref().unwrap().contains("already open"),
        "message: {:?}",
        app.message
    );
    assert_eq!(app.active, 1);
    assert_eq!(
        app.buf().doc.path.as_ref(),
        Some(&soe::document::absolute_path(&real_other))
    );
    assert_eq!(text(&app), "B");

    // `:wqa` then writes each buffer to its own file; neither overwrites the
    // other. Reading through the symlinked parent sees the same canonical file
    // as the real parent, still containing A.
    command(&mut app, "wqa");
    assert!(app.should_quit);
    assert_eq!(std::fs::read_to_string(&real_new).unwrap(), "A");
    assert_eq!(std::fs::read_to_string(&link_new).unwrap(), "A");
    assert_eq!(std::fs::read_to_string(&real_other).unwrap(), "B");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nonexistent_file_opens_as_empty_buffer_and_saves() {
    let dir = temp_dir("newfile");
    let path = dir.join("fresh.txt");
    let mut app = Editor::with_files(std::slice::from_ref(&path)).unwrap();
    assert_eq!(text(&app), "");
    assert_eq!(
        app.buf().doc.path.as_ref(),
        Some(&soe::document::absolute_path(&path))
    );
    send(&mut app, "ihello\x1b");
    app.handle_key(ctrl('s'));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn crlf_file_round_trips() {
    let dir = temp_dir("crlf");
    let path = dir.join("dos.txt");
    std::fs::write(&path, "one\r\ntwo\r\n").unwrap();
    let mut app = Editor::with_files(std::slice::from_ref(&path)).unwrap();
    assert_eq!(
        app.buf()
            .doc
            .lines
            .iter()
            .map(|l| l.to_string())
            .collect::<Vec<_>>(),
        vec!["one", "two", ""]
    );
    send(&mut app, "A!\x1b");
    app.handle_key(ctrl('s'));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "one!\r\ntwo\r\n");
    // A new line typed in a CRLF document still saves with CRLF endings.
    send(&mut app, "o");
    send(&mut app, "new\x1b");
    app.handle_key(ctrl('s'));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "one!\r\nnew\r\ntwo\r\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn open_line_and_unimpaired_newlines() {
    let mut app = app_with("one\ntwo");
    app.handle_key(k('o'));
    send(&mut app, "new\x1b");
    assert_eq!(text(&app), "one\nnew\ntwo");
    app.handle_key(k('u'));
    assert_eq!(text(&app), "one\ntwo");

    let mut app = app_with("one\ntwo");
    app.buf_mut().set_cursor(soe::document::Pos::new(0, 1));
    app.handle_key(k('O'));
    send(&mut app, "above\x1b");
    assert_eq!(text(&app), "above\none\ntwo");

    let mut app = app_with("one\ntwo");
    send(&mut app, "] ");
    assert_eq!(text(&app), "one\n\ntwo");
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 0));
    app.handle_key(k('u'));
    send(&mut app, "[ ");
    assert_eq!(text(&app), "\none\ntwo");
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(1, 0));
}

#[test]
fn registers_and_uppercase_register() {
    let mut app = app_with("one two");
    app.handle_key(k('"'));
    app.handle_key(k('a'));
    send(&mut app, "wy");
    assert_eq!(app.get_register('a').unwrap().text, "one ");
    send(&mut app, "w");
    app.handle_key(k('"'));
    app.handle_key(k('a'));
    app.handle_key(k('P'));
    assert_eq!(text(&app), "one one two");
}

#[test]
fn insert_mode_editing_keys() {
    let mut app = app_with("hello world");
    send(&mut app, "A");
    app.handle_key(ctrl('w'));
    send(&mut app, "there\x1b");
    assert_eq!(text(&app), "hello there");
    // 0 is not a Helix binding; gh goes to the start of the line.
    send(&mut app, "ghllllli");
    app.handle_key(ctrl('k'));
    send(&mut app, "\x1b");
    assert_eq!(text(&app), "hello");
    send(&mut app, "A");
    app.handle_key(ctrl('u'));
    send(&mut app, "x\x1b");
    assert_eq!(text(&app), "x");
}

#[test]
fn change_join_plain() {
    let mut app = app_with("one\ntwo\nthree");
    // `x` selects the line including its newline; J joins with the next line.
    send(&mut app, "xJ");
    assert_eq!(text(&app), "one two\nthree");
    assert_eq!(app.buf().primary_text(), "one two");
}

#[test]
fn select_mode_motions_and_selection_manipulation() {
    let mut app = app_with("abc\ndef\nghi");
    send(&mut app, "vlll");
    assert_eq!(app.buf().primary_text(), "abc\n");
    app.handle_key(k(';'));
    // Collapsing keeps the cursor at the head, which is on the newline.
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(0, 3));
    assert!(app.buf().primary().is_cursor());
    app.handle_key(k('l'));
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(1, 0));

    let mut app = app_with("abc\ndef");
    // Selecting both lines and splitting on newlines yields one selection per
    // line (the first still includes its newline).
    send(&mut app, "xx");
    app.handle_key(alt('s'));
    assert_eq!(app.buf().selections.len(), 2);
    assert_eq!(app.buf().selection_text(app.buf().selections[0]), "abc\n");
    assert_eq!(app.buf().selection_text(app.buf().selections[1]), "def");
    app.handle_key(alt('-'));
    assert_eq!(app.buf().selections.len(), 1);
    assert_eq!(app.buf().primary_text(), "abc\ndef");
}

#[test]
fn final_newline_is_an_addressable_empty_line() {
    let mut app = app_with("one\ntwo\n");
    app.handle_key(k('g'));
    app.handle_key(k('e'));
    // Last char is on the empty line after the final newline.
    assert_eq!(app.buf().cursor(), soe::document::Pos::new(2, 0));
    send(&mut app, "iend\x1b");
    assert_eq!(text(&app), "one\ntwo\nend");
}

#[test]
fn shift_select_keys_are_not_vim_visual_mode() {
    // V is not a Helix normal-mode binding, so it must not silently behave as
    // insert or alter text.
    let mut app = app_with("abc");
    app.handle_key(shift_key(KeyCode::Char('V')));
    assert_eq!(text(&app), "abc");
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn multi_selection_case_and_trim_keep_correct_ranges() {
    // Same-length replacements: the second and third selections must not drift.
    let mut app = app_with("foo bar baz");
    send(&mut app, "%s\\w+\n");
    app.handle_key(k('~'));
    assert_eq!(text(&app), "FOO BAR BAZ");
    let texts: Vec<String> = app
        .buf()
        .selections
        .iter()
        .map(|s| app.buf().selection_text(*s))
        .collect();
    assert_eq!(texts, vec!["FOO", "BAR", "BAZ"]);
    assert_eq!(app.buf().primary_text(), "FOO");

    // Length-changing replacements: trimming two leading-whitespace selections.
    let mut app = app_with("  aa  bb  ");
    app.handle_key(k('%'));
    send(&mut app, "s\\s+\\w+\n");
    assert_eq!(app.buf().selections.len(), 2);
    app.handle_key(k('_'));
    assert_eq!(text(&app), "aabb  ");
    let texts: Vec<String> = app
        .buf()
        .selections
        .iter()
        .map(|s| app.buf().selection_text(*s))
        .collect();
    assert_eq!(texts, vec!["aa", "bb"]);
}

#[test]
fn vertical_motion_remembers_visual_column_across_tabs_and_short_lines() {
    let text = "a\tb\tc\n0123456789\nabcdefghij";
    let mut app = app_with(text);
    // On line 1, character 6 is also visual column 6.
    app.buf_mut().set_cursor(Pos::new(1, 6));
    send(&mut app, "k");
    // On line 0 visual column 6 falls inside the second tab (columns 5-7), so
    // the cursor lands on that tab character.
    assert_eq!(app.buf().cursor(), Pos::new(0, 3));
    send(&mut app, "j");
    assert_eq!(app.buf().cursor(), Pos::new(1, 6));
    send(&mut app, "j");
    assert_eq!(app.buf().cursor(), Pos::new(2, 6));
    send(&mut app, "kk");
    assert_eq!(app.buf().cursor(), Pos::new(0, 3));

    // A horizontal key resets the remembered column: 'b' on line 0 is at
    // visual column 4, so the following j goes to character 4 on line 1.
    send(&mut app, "h");
    assert_eq!(app.buf().cursor(), Pos::new(0, 2));
    send(&mut app, "j");
    assert_eq!(app.buf().cursor(), Pos::new(1, 4));

    // The same remembered column works for Insert-mode Up/Down.
    let mut app = app_with("a\tb\tc\n0123456789");
    app.buf_mut().set_cursor(Pos::new(1, 6));
    send(&mut app, "i");
    app.handle_key(code(KeyCode::Up));
    assert_eq!(app.buf().cursor(), Pos::new(0, 3));
    app.handle_key(code(KeyCode::Down));
    assert_eq!(app.buf().cursor(), Pos::new(1, 6));
    app.handle_key(code(KeyCode::Esc));
    assert_eq!(app.mode, Mode::Normal);

    // Multiple cursors keep one goal column each.
    let mut app = app_with("a\tb\tc\n0123456789\n");
    app.buf_mut().selections = vec![
        Selection::point(Pos::new(1, 2)),
        Selection::point(Pos::new(1, 6)),
    ];
    app.buf_mut().primary = 0;
    app.buf_mut().normalize();
    send(&mut app, "k");
    assert_eq!(
        app.buf()
            .selections
            .iter()
            .map(|s| s.head)
            .collect::<Vec<_>>(),
        vec![Pos::new(0, 1), Pos::new(0, 3)]
    );
    send(&mut app, "j");
    assert_eq!(
        app.buf()
            .selections
            .iter()
            .map(|s| s.head)
            .collect::<Vec<_>>(),
        vec![Pos::new(1, 2), Pos::new(1, 6)]
    );
}

#[test]
fn no_op_cursors_survive_insert_and_normal_deletions() {
    let two_points = |a: Pos, b: Pos| {
        let mut app = app_with("abcd");
        app.buf_mut().selections = vec![Selection::point(a), Selection::point(b)];
        app.buf_mut().primary = 0;
        app.buf_mut().normalize();
        app
    };

    // Backspace: the cursor at offset 0 has nothing to delete, but must stay.
    let mut app = two_points(Pos::new(0, 0), Pos::new(0, 2));
    app.handle_key(k('i'));
    app.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    assert_eq!(text(&app), "acd");
    assert_eq!(app.mode, Mode::Insert);
    assert_eq!(
        app.buf()
            .selections
            .iter()
            .map(|s| s.head)
            .collect::<Vec<_>>(),
        vec![Pos::new(0, 0), Pos::new(0, 1)]
    );

    // Delete: the cursor at EOF has nothing to delete, but must stay there
    // (shifted left by the character deleted at the other cursor).
    let mut app = two_points(Pos::new(0, 0), Pos::new(0, 4));
    app.handle_key(k('i'));
    app.handle_key(KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE));
    assert_eq!(text(&app), "bcd");
    assert_eq!(app.mode, Mode::Insert);
    assert_eq!(
        app.buf()
            .selections
            .iter()
            .map(|s| s.head)
            .collect::<Vec<_>>(),
        vec![Pos::new(0, 0), Pos::new(0, 3)]
    );

    // Normal-mode `d` with one cursor on a word and another on the virtual
    // end-of-line position of the final line keeps both cursors.
    let mut app = two_points(Pos::new(0, 0), Pos::new(0, 4));
    app.handle_key(k('d'));
    assert_eq!(text(&app), "bcd");
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        app.buf()
            .selections
            .iter()
            .map(|s| s.head)
            .collect::<Vec<_>>(),
        vec![Pos::new(0, 0), Pos::new(0, 3)]
    );
}

#[test]
fn open_line_with_multiple_cursors_lands_on_each_new_blank_line() {
    let mut app = app_with("aa\nbb\ncc");
    app.buf_mut().selections = vec![
        Selection::point(Pos::new(0, 0)),
        Selection::point(Pos::new(1, 0)),
    ];
    app.buf_mut().primary = 0;
    app.buf_mut().normalize();
    app.handle_key(k('o'));
    assert_eq!(app.mode, Mode::Insert);
    assert_eq!(
        app.buf()
            .selections
            .iter()
            .map(|s| s.head)
            .collect::<Vec<_>>(),
        vec![Pos::new(1, 0), Pos::new(3, 0)]
    );
    send(&mut app, "X\x1b");
    assert_eq!(text(&app), "aa\nX\nbb\nX\ncc");

    let mut app = app_with("aa\nbb\ncc");
    app.buf_mut().selections = vec![
        Selection::point(Pos::new(1, 0)),
        Selection::point(Pos::new(2, 0)),
    ];
    app.buf_mut().primary = 0;
    app.buf_mut().normalize();
    app.handle_key(k('O'));
    assert_eq!(app.mode, Mode::Insert);
    assert_eq!(
        app.buf()
            .selections
            .iter()
            .map(|s| s.head)
            .collect::<Vec<_>>(),
        vec![Pos::new(1, 0), Pos::new(3, 0)]
    );
    send(&mut app, "Y\x1b");
    assert_eq!(text(&app), "aa\nY\nbb\nY\ncc");
}

#[test]
fn replace_with_newline_keeps_the_selection_on_all_replaced_characters() {
    let mut app = app_with("xabc");
    app.buf_mut().set_cursor(Pos::new(0, 2));
    send(&mut app, "vl");
    assert_eq!(app.buf().primary_text(), "bc");
    app.handle_key(k('r'));
    app.handle_key(code(KeyCode::Enter));
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(text(&app), "xa\n\n");
    assert_eq!(app.buf().primary_text(), "\n\n");
}

#[test]
fn x_in_select_mode_expands_the_whole_selection_to_line_bounds() {
    let mut app = app_with("one two\nthree four\nfive six\n");
    app.buf_mut().set_cursor(Pos::new(0, 4));
    send(&mut app, "vj");
    assert_eq!(app.buf().primary_text(), "two\nthree");
    app.handle_key(k('x'));
    assert_eq!(app.buf().primary_text(), "one two\nthree four\n");
    // Already linewise: x extends to the next line.
    app.handle_key(k('x'));
    assert_eq!(
        app.buf().primary_text(),
        "one two\nthree four\nfive six\n"
    );

    // A partial selection within one line expands to that line.
    let mut app = app_with("alpha beta\ngamma\n");
    app.buf_mut().set_cursor(Pos::new(0, 2));
    send(&mut app, "vl");
    app.handle_key(k('x'));
    assert_eq!(app.buf().primary_text(), "alpha beta\n");
}

#[test]
fn x_on_an_empty_line_selects_that_line_only_then_extends_on_repeat() {
    let mut app = app_with("a\n\nb\nc\n");
    send(&mut app, "ggj");
    assert_eq!(app.buf().cursor(), Pos::new(1, 0));
    app.handle_key(k('x'));
    // Only the empty line's newline, not the following line.
    assert_eq!(app.buf().primary_text(), "\n");
    app.handle_key(k('x'));
    assert_eq!(app.buf().primary_text(), "\nb\n");
    app.handle_key(k('d'));
    assert_eq!(text(&app), "a\nc\n");

    // Pressing another key between the two x presses starts a fresh line
    // selection rather than extending the previous one.
    let mut app = app_with("a\n\nb\n");
    send(&mut app, "ggjhjx");
    assert_eq!(app.buf().primary().start(), Pos::new(1, 0));
    assert_eq!(app.buf().primary().end(), Pos::new(1, 0));
    assert_eq!(app.buf().primary_text(), "\n");
}

#[test]
fn multi_cursor_delete_and_change_keep_cursor_offsets() {
    // Three cursors on the last character of each word.
    let mut app = app_with("aa bb cc");
    send(&mut app, "%s\\w+\n;");
    let cursors: Vec<_> = app.buf().selections.iter().map(|s| s.head).collect();
    assert_eq!(
        cursors,
        vec![
            soe::document::Pos::new(0, 1),
            soe::document::Pos::new(0, 4),
            soe::document::Pos::new(0, 7),
        ]
    );
    app.handle_key(k('d'));
    assert_eq!(text(&app), "a b c");
    let cursors: Vec<_> = app.buf().selections.iter().map(|s| s.head).collect();
    assert_eq!(
        cursors,
        vec![
            soe::document::Pos::new(0, 1),
            soe::document::Pos::new(0, 3),
            soe::document::Pos::new(0, 5),
        ]
    );

    // `c` deletes at all cursors and then typing inserts at the collapsed
    // positions, not at stale pre-deletion offsets.
    let mut app = app_with("aa bb cc");
    send(&mut app, "%s\\w+\n;cX\x1b");
    assert_eq!(text(&app), "aX bX cX");
    let cursors: Vec<_> = app.buf().selections.iter().map(|s| s.head).collect();
    assert_eq!(
        cursors,
        vec![
            soe::document::Pos::new(0, 1),
            soe::document::Pos::new(0, 4),
            soe::document::Pos::new(0, 7),
        ]
    );
}

#[test]
fn multi_cursor_replace_with_register_shifts_all_insertions() {
    let mut app = app_with("abcdefgh");
    app.set_register('"', "X".to_string(), false);
    send(&mut app, "%s[cg]\n");
    assert_eq!(app.buf().selections.len(), 2);
    app.handle_key(k('R'));
    assert_eq!(text(&app), "abXdefXh");
    let texts: Vec<String> = app
        .buf()
        .selections
        .iter()
        .map(|s| app.buf().selection_text(*s))
        .collect();
    assert_eq!(texts, vec!["X", "X"]);
    let cursors: Vec<_> = app.buf().selections.iter().map(|s| s.head).collect();
    assert_eq!(
        cursors,
        vec![soe::document::Pos::new(0, 2), soe::document::Pos::new(0, 6),]
    );
}

#[test]
fn unimpaired_newline_above_keeps_multiple_cursors_on_their_original_lines() {
    let mut app = app_with("zero\none\ntwo\nthree\n");
    app.buf_mut().selections = vec![
        Selection::point(Pos::new(1, 0)),
        Selection::point(Pos::new(3, 0)),
    ];
    app.buf_mut().primary = 0;
    app.buf_mut().normalize();
    send(&mut app, "[ ");
    assert_eq!(text(&app), "zero\n\none\ntwo\n\nthree\n");
    let lines: Vec<usize> = app.buf().selections.iter().map(|s| s.head.line).collect();
    assert_eq!(lines, vec![2, 5]);
    assert_eq!(app.buf().doc.line(2), "one");
    assert_eq!(app.buf().doc.line(5), "three");
}

#[test]
fn failed_save_as_in_wq_bang_does_not_close_the_buffer() {
    let dir = temp_dir("wqfail");
    let mut app = Editor::scratch();
    send(&mut app, "idata\x1b");
    let bad_path = dir.join("missing-parent").join("file.txt");
    command(&mut app, &format!("wq! {}", bad_path.display()));
    assert!(!app.should_quit);
    assert_eq!(app.buffers.len(), 1);
    assert!(app.buf().doc.modified);
    assert!(app.buf().doc.path.is_none());
    assert_eq!(text(&app), "data");
    assert!(app.message.as_ref().unwrap().contains("Could not save"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn view_page_motions_extend_when_entered_from_select_mode() {
    let text: String = (0..20).map(|i| format!("line {i}\n")).collect();
    let mut app = app_with(&text);
    app.set_viewport(5, 80);
    send(&mut app, "vZ");
    assert!(matches!(app.mode, Mode::View { sticky: true }));
    app.handle_key(ctrl('f'));
    let sel = app.buf().primary();
    assert_eq!(sel.anchor, Pos::new(0, 0));
    assert_eq!(sel.head, Pos::new(5, 0));
    assert!(matches!(app.mode, Mode::View { sticky: true }));
    app.handle_key(code(KeyCode::Esc));
    assert_eq!(app.mode, Mode::Select);
}

#[test]
fn lsp_only_bindings_are_unmapped() {
    // Goto LSP jumps: unrecognised, so they simply leave Goto without moving.
    for keys in ["gd", "gy", "gr", "gi"] {
        let mut app = app_with("alpha beta\n");
        send(&mut app, keys);
        assert_eq!(app.mode, Mode::Normal, "keys {keys:?}");
        assert!(app.message.is_none(), "keys {keys:?}: {:?}", app.message);
        assert_eq!(text(&app), "alpha beta\n");
        assert_eq!(app.buf().cursor(), Pos::new(0, 0));
    }

    // Space LSP actions are no longer mapped and produce no placeholder error.
    for ch in ['k', 'h', 's', 'S', 'd', 'D', 'r', 'a'] {
        let mut app = app_with("alpha beta\n");
        send(&mut app, " ");
        app.handle_key(k(ch));
        assert_eq!(app.mode, Mode::Normal, "Space {ch:?}");
        assert!(app.message.is_none(), "Space {ch:?}: {:?}", app.message);
        assert_eq!(text(&app), "alpha beta\n");
        assert_eq!(app.buf().cursor(), Pos::new(0, 0));
    }

    // Diagnostics unimpaired mappings are unbound as well.
    for keys in ["]d", "[d"] {
        let mut app = app_with("alpha beta\n");
        send(&mut app, keys);
        assert_eq!(app.mode, Mode::Normal, "keys {keys:?}");
        assert!(app.message.is_none(), "keys {keys:?}: {:?}", app.message);
        assert_eq!(text(&app), "alpha beta\n");
        assert_eq!(app.buf().cursor(), Pos::new(0, 0));
    }
}

#[test]
fn removed_jumplist_picker_bindings_are_unmapped() {
    for ch in ['j', 'G'] {
        let mut app = app_with("alpha beta\n");
        send(&mut app, " ");
        app.handle_key(KeyEvent::new(
            KeyCode::Char(ch),
            if ch == 'G' {
                KeyModifiers::SHIFT
            } else {
                KeyModifiers::NONE
            },
        ));
        assert_eq!(app.mode, Mode::Normal, "Space {ch:?}");
        assert!(app.message.is_none(), "Space {ch:?}: {:?}", app.message);
        assert_eq!(text(&app), "alpha beta\n");
        assert_eq!(app.buf().cursor(), Pos::new(0, 0));
    }
}

#[test]
fn ruler_theme_constants() {
    // The renderer uses the 80th column (index 79).
    assert_eq!(theme::RULER_COLUMN, 80);
}
