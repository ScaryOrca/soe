use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use soe::document::{Document, Pos};
use soe::editor::{Editor, Mode};
use soe::render::render;
use soe::screen::{Buffer, Color, Frame, Modifier, Rect};
use soe::theme;

fn k(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn app_with(text: &str, width: usize, height: usize) -> Editor {
    let mut app = Editor::scratch();
    app.buf_mut().doc = Document::from_text(text);
    app.buf_mut().selections = vec![soe::buffer::Selection::point(Pos::new(0, 0))];
    app.buf_mut().primary = 0;
    app.buf_mut().normalize();
    app.set_viewport(height.saturating_sub(2), width);
    app
}

fn draw_frame(app: &mut Editor, width: u16, height: u16) -> Frame {
    let mut frame = Frame::new(Rect::new(0, 0, width, height));
    render(&mut frame, app);
    frame
}

fn draw(app: &mut Editor, width: u16, height: u16) -> Buffer {
    draw_frame(app, width, height).into_parts().0
}

fn cell(buf: &Buffer, x: u16, y: u16) -> &soe::screen::Cell {
    buf.cell((x, y)).unwrap()
}

fn row_text(buf: &Buffer, y: u16) -> String {
    let mut s = String::new();
    for x in 0..buf.area.width {
        s.push_str(cell(buf, x, y).symbol());
    }
    s.trim_end().to_string()
}

fn screen_text(buf: &Buffer) -> String {
    (0..buf.area.height)
        .map(|y| row_text(buf, y))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn text_starts_at_column_zero_with_no_line_numbers() {
    let mut app = app_with("abc\ndef\n", 100, 20);
    let buf = draw(&mut app, 100, 20);
    assert_eq!(cell(&buf, 0, 0).symbol(), "a");
    assert_eq!(cell(&buf, 1, 0).symbol(), "b");
    assert_eq!(cell(&buf, 2, 0).symbol(), "c");
    assert_eq!(cell(&buf, 0, 1).symbol(), "d");
    // Blank rows past EOF contain no gutter or line-number glyphs.
    assert_eq!(cell(&buf, 0, 5).symbol(), " ");
    assert_eq!(cell(&buf, 1, 5).symbol(), " ");
}

#[test]
fn current_line_is_highlighted_across_the_editor_and_moves_with_cursor() {
    let mut app = app_with("first\nsecond\nthird\n", 100, 20);
    let buf = draw(&mut app, 100, 20);
    // Current line is row 0.
    assert_eq!(cell(&buf, 50, 0).bg, theme::CURRENT_LINE_BG);
    assert_eq!(cell(&buf, 99, 0).bg, theme::CURRENT_LINE_BG);
    // Other lines and blank rows keep the default background.
    assert_eq!(cell(&buf, 50, 1).bg, Color::Reset);
    assert_eq!(cell(&buf, 50, 2).bg, Color::Reset);
    assert_eq!(cell(&buf, 50, 10).bg, Color::Reset);
    // The cursor itself is brighter than the line highlight.
    assert_eq!(cell(&buf, 0, 0).bg, theme::CURSOR_BG);

    // Move down: the highlight follows the primary cursor.
    app.handle_key(k('j'));
    let buf = draw(&mut app, 100, 20);
    assert_eq!(cell(&buf, 50, 0).bg, Color::Reset);
    assert_eq!(cell(&buf, 50, 1).bg, theme::CURRENT_LINE_BG);
    assert_eq!(cell(&buf, 0, 1).bg, theme::CURSOR_BG);
    assert_eq!(cell(&buf, 0, 0).bg, Color::Reset);
}

#[test]
fn ruler_is_at_column_eighty_on_every_editor_row() {
    let mut app = app_with("short line\n", 100, 20);
    let buf = draw(&mut app, 100, 20);
    for y in 0..18u16 {
        let c = cell(&buf, 79, y);
        // The ruler is a block only: blank cells keep a space, never a bar.
        assert_eq!(c.symbol(), " ", "ruler cell glyph on row {y}");
        assert_eq!(c.bg, theme::RULER_BG, "ruler background on row {y}");
        assert_eq!(c.fg, theme::RULER_FG, "ruler foreground on row {y}");
    }
    // Neighbouring columns are not part of the ruler.
    for y in 0..18u16 {
        assert_ne!(cell(&buf, 78, y).bg, theme::RULER_BG);
        assert_ne!(cell(&buf, 80, y).bg, theme::RULER_BG);
    }
    // The column-80 character is preserved when text reaches it.
    let mut app = app_with(&format!("{}X\n", "a".repeat(79)), 100, 20);
    let buf = draw(&mut app, 100, 20);
    let ruler = cell(&buf, 79, 0);
    assert_eq!(ruler.symbol(), "X");
    assert_eq!(ruler.bg, theme::RULER_BG);
    assert_eq!(cell(&buf, 78, 0).symbol(), "a");
    assert_eq!(cell(&buf, 78, 0).bg, theme::CURRENT_LINE_BG);

    // A cursor sitting in column 80 stays visible through the ruler stripe.
    let mut app = app_with(&"b".repeat(90), 100, 20);
    app.buf_mut().set_cursor(Pos::new(0, 79));
    app.scroll_follow = true;
    let buf = draw(&mut app, 100, 20);
    let c = cell(&buf, 79, 0);
    assert_eq!(c.symbol(), "b");
    assert_eq!(c.bg, theme::RULER_CURSOR_BG);
    assert_eq!(c.fg, theme::CURSOR_FG);
}

#[test]
fn selected_text_overrides_the_ruler_colours() {
    let line = "a".repeat(100);
    let mut app = app_with(&line, 100, 12);
    // Select a span that crosses column 80 while keeping the cursor elsewhere.
    app.buf_mut().selections = vec![soe::buffer::Selection::new(
        Pos::new(0, 85),
        Pos::new(0, 70),
    )];
    app.buf_mut().primary = 0;
    let buf = draw(&mut app, 100, 12);
    let selected = cell(&buf, 79, 0);
    assert_eq!(selected.symbol(), "a");
    assert_eq!(selected.bg, theme::SELECTION_BG);
    assert_eq!(selected.fg, theme::SELECTION_FG);
    // The ruler still paints unselected rows.
    assert_eq!(cell(&buf, 79, 1).bg, theme::RULER_BG);
    assert_eq!(cell(&buf, 79, 1).fg, theme::RULER_FG);
}

#[test]
fn ruler_is_hidden_when_the_terminal_is_narrower_than_column_eighty() {
    let mut app = app_with("line\n", 79, 10);
    let buf = draw(&mut app, 79, 10);
    // Column 79 (one based) is the last cell, so column 80 is off screen.
    assert_ne!(cell(&buf, 78, 0).bg, theme::RULER_BG);
    assert!(!app.has_ruler());

    let mut app = app_with("line\n", 80, 10);
    let buf = draw(&mut app, 80, 10);
    assert_eq!(cell(&buf, 79, 0).symbol(), " ");
    assert_eq!(cell(&buf, 79, 0).bg, theme::RULER_BG);
    assert!(app.has_ruler());
}

#[test]
fn ruler_tracks_document_column_eighty_when_scrolling_horizontally() {
    let line: String = (0..150)
        .map(|i| char::from(b'a' + (i % 26) as u8))
        .collect();
    let mut app = app_with(&line, 100, 10);
    // Put the cursor at column 130 (one based 131).
    app.handle_key(k('g'));
    app.handle_key(k('|'));
    for c in "131".chars() {
        app.handle_key(k(c));
    }
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let buf = draw(&mut app, 100, 10);
    assert!(app.buf().scroll_left > 0);
    let expected_screen_x = 79 - app.buf().scroll_left;
    assert_eq!(app.ruler_screen_x(), Some(expected_screen_x));
    // The ruler has moved left with the text and marks document column 80.
    let ruler = cell(&buf, expected_screen_x as u16, 0);
    assert_eq!(ruler.bg, theme::RULER_BG);
    assert_eq!(ruler.symbol(), line.chars().nth(79).unwrap().to_string());
    assert_ne!(cell(&buf, 79, 0).bg, theme::RULER_BG);
    // The cursor near the right edge is visible.
    let cursor_x = 130 - app.buf().scroll_left;
    assert_eq!(cell(&buf, cursor_x as u16, 0).bg, theme::CURSOR_BG);

    // Once column 80 scrolls off the left edge, the ruler is hidden.
    let line = "x".repeat(200);
    let mut app = app_with(&line, 60, 10);
    app.handle_key(k('g'));
    app.handle_key(k('l'));
    let buf = draw(&mut app, 60, 10);
    assert!(app.buf().scroll_left > 79);
    assert!(!app.has_ruler());
    for x in 0..60u16 {
        assert_ne!(cell(&buf, x, 0).bg, theme::RULER_BG);
    }
}

#[test]
fn long_lines_scroll_and_cursor_stays_visible() {
    let line = "x".repeat(200);
    let mut app = app_with(&line, 60, 10);
    // g l puts the cursor on the end-of-line position (column 200).
    app.handle_key(k('g'));
    app.handle_key(k('l'));
    let buf = draw(&mut app, 60, 10);
    assert!(app.buf().scroll_left > 0);
    assert_eq!(app.buf().scroll_left, 201 - 60);
    assert_eq!(
        cell(&buf, 59, 0).bg,
        theme::CURSOR_BG,
        "cursor at end of line should be on screen"
    );
}

#[test]
fn selection_and_cursor_styles_without_syntax_colours() {
    let mut app = app_with("let value = 42;\n", 100, 12);
    // w selects "let ".
    app.handle_key(k('w'));
    let buf = draw(&mut app, 100, 12);
    // Selected characters and the trailing-space cursor use selection/cursor
    // styles; the rest of the text has no syntax colouring at all.
    assert_eq!(cell(&buf, 0, 0).bg, theme::SELECTION_BG);
    assert_eq!(cell(&buf, 2, 0).bg, theme::SELECTION_BG);
    assert_eq!(cell(&buf, 3, 0).bg, theme::CURSOR_BG);
    for x in 4..15u16 {
        let c = cell(&buf, x, 0);
        assert_eq!(c.fg, Color::Reset, "plain text at x={x}");
        assert_eq!(c.bg, theme::CURRENT_LINE_BG, "line highlight at x={x}");
    }
}

#[test]
fn tabs_wide_characters_and_combining_marks_are_laid_out_by_display_width() {
    // Tab at column 0 expands to a four-column stop; the cursor on 'b' is at x=4.
    let mut app = app_with("a\tb\n", 100, 12);
    app.buf_mut().set_cursor(Pos::new(0, 2));
    let buf = draw(&mut app, 100, 12);
    assert_eq!(cell(&buf, 0, 0).symbol(), "a");
    assert_eq!(cell(&buf, 1, 0).symbol(), " ");
    assert_eq!(cell(&buf, 2, 0).symbol(), " ");
    assert_eq!(cell(&buf, 3, 0).symbol(), " ");
    assert_eq!(cell(&buf, 4, 0).symbol(), "b");
    assert_eq!(cell(&buf, 4, 0).bg, theme::CURSOR_BG);

    // The cursor on the tab covers all three tab cells.
    app.buf_mut().set_cursor(Pos::new(0, 1));
    let buf = draw(&mut app, 100, 12);
    for x in 1..=3u16 {
        assert_eq!(cell(&buf, x, 0).bg, theme::CURSOR_BG, "tab cell {x}");
    }
    assert_eq!(cell(&buf, 4, 0).symbol(), "b");
    assert_eq!(cell(&buf, 4, 0).bg, theme::CURRENT_LINE_BG);

    // A wide CJK character occupies two cells and shifts the following text.
    let mut app = app_with("a界b\n", 100, 12);
    app.buf_mut().set_cursor(Pos::new(0, 2));
    let buf = draw(&mut app, 100, 12);
    assert_eq!(cell(&buf, 1, 0).symbol(), "界");
    assert_eq!(cell(&buf, 3, 0).symbol(), "b");
    assert_eq!(cell(&buf, 3, 0).bg, theme::CURSOR_BG);

    // A combining accent stays attached to its base character.
    let mut app = app_with("e\u{301}x\n", 100, 12);
    app.buf_mut().set_cursor(Pos::new(0, 2));
    let buf = draw(&mut app, 100, 12);
    assert_eq!(cell(&buf, 0, 0).symbol(), "e\u{301}");
    assert_eq!(cell(&buf, 1, 0).symbol(), "x");
    assert_eq!(cell(&buf, 1, 0).bg, theme::CURSOR_BG);
    // The combining mark is also a valid character position; a cursor there
    // must remain visible by styling the combined cell.
    app.buf_mut().set_cursor(Pos::new(0, 1));
    let buf = draw(&mut app, 100, 12);
    assert_eq!(cell(&buf, 0, 0).symbol(), "e\u{301}");
    assert_eq!(cell(&buf, 0, 0).bg, theme::CURSOR_BG);
    assert_eq!(cell(&buf, 1, 0).bg, theme::CURRENT_LINE_BG);

    // In Insert mode the beam on a combining mark is still positioned after
    // its base character in the cell buffer.
    app.handle_key(k('i'));
    let frame = draw_frame(&mut app, 100, 12);
    assert_eq!(frame.cursor_position(), Some((1, 0)));
}

#[test]
fn wide_cursor_and_wide_glyphs_never_overflow_the_right_edge() {
    // Cursor on a wide character in the last column: the view scrolls one cell
    // so both halves of the glyph (and the cursor block) are on screen.
    let line = format!("{}界", "a".repeat(99));
    let mut app = app_with(&line, 100, 12);
    app.buf_mut().set_cursor(Pos::new(0, 99));
    let buf = draw(&mut app, 100, 12);
    assert_eq!(app.buf().scroll_left, 1);
    assert_eq!(cell(&buf, 98, 0).symbol(), "界");
    assert_eq!(cell(&buf, 98, 0).bg, theme::CURSOR_BG);
    // (Ratatui skips the continuation cell when diffing a wide glyph; the
    // terminal paints it as part of the glyph. The important part is that the
    // glyph sits at columns 98-99 instead of overflowing past column 99.)
    assert_eq!(row_text(&buf, 0).chars().count(), 99); // 98 a's + 界

    // A wide glyph at the right edge that is not under the cursor is clipped
    // rather than written half-way past the terminal boundary.
    let line = format!("{}界", "a".repeat(98));
    let mut app = app_with(&line, 99, 12);
    let buf = draw(&mut app, 99, 12);
    assert_eq!(app.buf().scroll_left, 0);
    assert_eq!(cell(&buf, 97, 0).symbol(), "a");
    assert_eq!(cell(&buf, 98, 0).symbol(), " ");

    // In Insert mode the beam is positioned on the first cell of the wide
    // character and remains on screen.
    app.buf_mut().set_cursor(Pos::new(0, 0));
    app.handle_key(k('g'));
    app.handle_key(k('l'));
    app.handle_key(k('i'));
    let frame = draw_frame(&mut app, 99, 12);
    // At EOL after the wide character, the beam sits at column 100 shifted by
    // the horizontal scroll to the last screen cell.
    assert_eq!(app.buf().scroll_left, 2);
    assert_eq!(frame.cursor_position(), Some((98, 0)));
}

#[test]
fn insert_mode_uses_the_terminal_beam_cursor_not_a_block_cell() {
    let mut app = app_with("abc\n", 100, 12);
    app.handle_key(k('i'));
    app.handle_key(k('X'));
    let frame = draw_frame(&mut app, 100, 12);
    // "X" inserted before 'a'; the beam sits on 'a' at screen cell (1, 0).
    assert_eq!(frame.cursor_position(), Some((1, 0)));
    let buf = frame.buffer();
    assert_eq!(cell(buf, 0, 0).symbol(), "X");
    assert_eq!(cell(buf, 1, 0).symbol(), "a");
    // No cell on the row is painted with the block-cursor background in
    // Insert mode; the text cell keeps the normal current-line background.
    for x in 0..15u16 {
        assert_ne!(cell(buf, x, 0).bg, theme::CURSOR_BG, "cell {x}");
    }
    assert_eq!(cell(buf, 1, 0).bg, theme::CURRENT_LINE_BG);
    let status = row_text(buf, 10);
    assert!(status.contains("INSERT"));
    assert!(status.contains("[+]"));
    assert!(status.contains("1:2"));

    // At end of line the beam is positioned in the cell after the last char.
    app.handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
    let frame = draw_frame(&mut app, 100, 12);
    assert_eq!(frame.cursor_position(), Some((4, 0)));
    assert_eq!(cell(frame.buffer(), 4, 0).symbol(), " ");
}

#[test]
fn idle_bottom_line_shows_no_keybinding_guide() {
    let mut app = app_with("abc\n", 100, 12);
    let buf = draw(&mut app, 100, 12);
    // The bottom row is blank in Normal mode: no hints, no filled bar.
    assert_eq!(row_text(&buf, 11), "");
    for x in 0..100u16 {
        let c = cell(&buf, x, 11);
        assert_eq!(c.symbol(), " ");
        assert_eq!(c.bg, Color::Reset, "bottom row cell {x}");
    }
    // Select and Insert are quiet too.
    app.handle_key(k('v'));
    let buf = draw(&mut app, 100, 12);
    assert_eq!(row_text(&buf, 11), "");
    app.handle_key(k('i'));
    let buf = draw(&mut app, 100, 12);
    assert_eq!(row_text(&buf, 11), "");
    // A message or prompt still uses the bottom line when there is one.
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    app.handle_key(k(':'));
    let buf = draw(&mut app, 100, 12);
    assert!(row_text(&buf, 11).starts_with(':'));
}

#[test]
fn status_line_shows_mode_file_and_position() {
    let mut app = app_with("abc\ndef\n", 100, 12);
    app.buf_mut().doc.path = Some(std::path::PathBuf::from("/tmp/example.rs"));
    app.buf_mut().set_cursor(Pos::new(1, 2));
    let buf = draw(&mut app, 100, 12);
    let status = row_text(&buf, 10);
    assert!(status.contains("NORMAL"));
    assert!(status.contains("example.rs"));
    assert!(status.contains("2:3"));
    assert!(!status.contains("[+]"));
    assert_eq!(cell(&buf, 0, 10).bg, theme::STATUS_BG);
    assert_eq!(cell(&buf, 0, 10).fg, theme::STATUS_FG);
    assert_eq!(cell(&buf, 0, 10).bg, theme::BADGE_BG);
    assert_eq!(cell(&buf, 0, 10).fg, theme::BADGE_FG);
    assert_eq!(cell(&buf, 99, 10).bg, theme::STATUS_BG);
}

#[test]
fn status_bar_is_black_and_prompt_row_is_transparent() {
    for setup in ["", ":", ":unknown-command\n"] {
        let mut app = app_with("abc\n", 80, 10);
        send_keys(&mut app, setup);
        let buf = draw(&mut app, 80, 10);
        // Status row: completely black with white text, including the mode.
        for x in 0..80u16 {
            let c = cell(&buf, x, 8);
            assert_eq!(c.bg, theme::STATUS_BG, "status bg at x={x} setup {setup:?}");
            assert_eq!(c.fg, theme::STATUS_FG, "status fg at x={x} setup {setup:?}");
        }
        // Prompt/message row: terminal default (transparent) except the
        // prompt cursor block.
        for x in 0..80u16 {
            let c = cell(&buf, x, 9);
            let is_cursor = c.bg == theme::BAR_CURSOR_BG && c.fg == theme::BAR_CURSOR_FG;
            if !is_cursor {
                assert_eq!(
                    c.bg,
                    Color::Reset,
                    "prompt bg at x={x} setup {setup:?}"
                );
                assert_eq!(
                    c.fg,
                    Color::Reset,
                    "prompt fg at x={x} setup {setup:?}"
                );
            }
        }
    }
}

fn send_keys(app: &mut Editor, text: &str) {
    for ch in text.chars() {
        match ch {
            '\n' => app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            _ => app.handle_key(k(ch)),
        }
    }
}

#[test]
fn goto_and_space_panels_show_helix_hints() {
    let mut app = app_with("abc\n", 100, 24);
    app.handle_key(k('g'));
    let buf = draw(&mut app, 100, 24);
    let screen = screen_text(&buf);
    assert!(screen.contains("Goto"));
    // Popup backgrounds inherit the terminal's own background and use
    // rounded corners.
    assert_eq!(cell(&buf, 50, 10).bg, Color::Reset);
    assert_eq!(cell(&buf, 1, 10).symbol(), "╭");
    assert_eq!(cell(&buf, 84, 10).symbol(), "╮");
    assert_eq!(cell(&buf, 1, 10).fg, Color::Rgb(0, 0, 0));
    assert_eq!(theme::POPUP_BORDER, Color::Rgb(0, 0, 0));
    assert!(screen.contains("file start"));
    assert!(screen.contains("line end"));
    assert!(!screen.contains("LSP"));
    assert!(!screen.contains("definition"));

    let mut app = app_with("abc\n", 100, 24);
    app.handle_key(k(' '));
    let buf = draw(&mut app, 100, 24);
    let screen = screen_text(&buf);
    assert!(screen.contains("Space"));
    assert!(screen.contains("file picker"));
    assert!(screen.contains("buffer picker"));
    assert!(!screen.contains("LSP"));
    assert!(!screen.contains("hover docs"));
    assert!(!screen.contains("jumplist"));
}

#[test]
fn goto_word_labels_are_drawn_over_the_first_two_cells_of_each_word() {
    let mut app = app_with("alpha beta gamma\ndelta epsilon\n", 80, 12);
    app.set_viewport(8, 80);
    app.buf_mut().set_cursor(Pos::new(0, 8)); // inside beta
    app.buf_mut().normalize();
    app.handle_key(k('g'));
    app.handle_key(k('w'));
    assert!(matches!(app.mode, Mode::GotoWord { .. }));

    let buf = draw(&mut app, 80, 12);
    // gamma gets "aa", alpha "ab", delta "ac" (next row), epsilon "ad".
    for (x, y, glyph) in [
        (11u16, 0u16, "a"),
        (12, 0, "a"),
        (0, 0, "a"),
        (1, 0, "b"),
        (0, 1, "a"),
        (1, 1, "c"),
        (6, 1, "a"),
        (7, 1, "d"),
    ] {
        let c = cell(&buf, x, y);
        assert_eq!(c.symbol(), glyph, "label cell ({x},{y})");
        assert_eq!(c.bg, theme::CURSOR_BG, "label background ({x},{y})");
        assert_eq!(c.fg, theme::CURSOR_FG, "label foreground ({x},{y})");
    }
    // The word under the cursor (beta) is not labelled.
    assert_eq!(cell(&buf, 6, 0).symbol(), "b");
    assert_eq!(cell(&buf, 7, 0).symbol(), "e");

    // Labels are transient: once the word is chosen the original text returns.
    app.handle_key(k('a'));
    app.handle_key(k('b'));
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.buf().primary_text(), "alpha");
    let buf = draw(&mut app, 80, 12);
    assert_eq!(cell(&buf, 0, 0).symbol(), "a");
    assert_eq!(cell(&buf, 1, 0).symbol(), "l");
    assert_eq!(cell(&buf, 11, 0).symbol(), "g");
    assert_eq!(cell(&buf, 12, 0).symbol(), "a");
}

#[test]
fn command_prompt_shows_prefix_and_suggestions() {
    let mut app = app_with("abc\n", 100, 20);
    app.handle_key(k(':'));
    app.handle_key(k('h'));
    app.handle_key(k('e'));
    let buf = draw(&mut app, 100, 20);
    let bottom = row_text(&buf, 19);
    assert!(bottom.starts_with(":he"), "bottom line was {bottom:?}");
    // Command suggestions popup lists matching commands with descriptions.
    let screen = screen_text(&buf);
    assert!(screen.contains("Commands"));
    assert!(screen.contains("help"));
    assert!(screen.contains("show keybinding help"));
    // The cursor block sits just after the typed text, inverted on the black bar.
    assert_eq!(cell(&buf, 3, 19).bg, theme::BAR_CURSOR_BG);
    assert_eq!(cell(&buf, 3, 19).fg, theme::BAR_CURSOR_FG);
    assert_eq!(cell(&buf, 0, 19).bg, Color::Reset);

    // A search prompt uses / and keeps the same input editing behaviour.
    let mut app = app_with("abc\n", 60, 12);
    app.handle_key(k('/'));
    app.handle_key(k('b'));
    let buf = draw(&mut app, 60, 12);
    assert!(row_text(&buf, 11).starts_with("/b"));
}

#[test]
fn picker_popup_renders_matches() {
    let dir = std::env::temp_dir().join(format!("soe-render-picker-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(dir.join("README.md"), "hello\n").unwrap();
    let mut app = Editor::scratch();
    app.cwd = dir.clone();
    app.handle_key(k(' '));
    app.handle_key(k('f'));
    let buf = draw(&mut app, 100, 24);
    let screen = screen_text(&buf);
    assert!(screen.contains("Open file"));
    assert!(screen.contains("README.md"));
    assert!(screen.contains("src/main.rs"));
    // Selected picker rows use black background with white text.
    let selected_y = (0..24u16)
        .find(|&y| row_text(&buf, y).contains("README.md"))
        .unwrap();
    let selected_x = row_text(&buf, selected_y).find("README.md").unwrap() as u16;
    assert_eq!(cell(&buf, selected_x, selected_y).bg, theme::PICKER_SELECTED_BG);
    assert_eq!(cell(&buf, selected_x, selected_y).fg, theme::PICKER_SELECTED_FG);
    assert!(cell(&buf, selected_x, selected_y)
        .modifier
        .contains(Modifier::BOLD));
    // Typing filters fuzzy-style and highlights the match.
    for c in "main".chars() {
        app.handle_key(k(c));
    }
    let buf = draw(&mut app, 100, 24);
    let screen = screen_text(&buf);
    assert!(screen.contains("src/main.rs"));
    assert!(!screen.contains("README.md"));
    assert_eq!(app.mode, Mode::Picker);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ctrl_c_comments_and_modified_marker() {
    let mut app = app_with("abc\n", 100, 12);
    app.buf_mut().doc.path = Some(std::path::PathBuf::from("/tmp/x.rs"));
    app.handle_key(ctrl('c'));
    let buf = draw(&mut app, 100, 12);
    assert!(row_text(&buf, 0).starts_with("// abc"));
    assert!(row_text(&buf, 10).contains("[+]"));
}

#[test]
fn scrolling_view_keeps_ruler_and_editor_rows_intact() {
    let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
    let mut app = app_with(&text, 100, 12);
    app.handle_key(k('Z'));
    for _ in 0..20 {
        app.handle_key(k('j'));
    }
    let buf = draw(&mut app, 100, 12);
    assert_eq!(app.buf().scroll_top, 20);
    assert_eq!(row_text(&buf, 0), "line 20");
    assert_eq!(cell(&buf, 79, 0).symbol(), " ");
    assert_eq!(cell(&buf, 79, 0).bg, theme::RULER_BG);
    assert_eq!(cell(&buf, 80, 0).symbol(), " ");
    assert_ne!(cell(&buf, 80, 0).bg, theme::RULER_BG);
}
