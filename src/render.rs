//! Terminal rendering. soe draws no line numbers and no syntax highlighting:
//! text is plain, the current line has a quiet background, and a vertical ruler
//! is drawn at column 80.

use unicode_width::UnicodeWidthChar;

use crate::screen::{Buffer, Frame, Modifier, Rect, Style};

use crate::document::Pos;
use crate::editor::{Editor, Mode, PromptKind};
use crate::picker::{fuzzy_match, PickerKind};
use crate::theme;

/// Render the whole editor UI into `frame`.
pub fn render(frame: &mut Frame, app: &mut Editor) {
    let area = frame.area();
    let width = area.width as usize;
    let height = area.height as usize;
    let (editor_h, status_y, bottom_y) = layout_rows(area);
    app.set_viewport(editor_h, width);

    // Keep the primary cursor visible unless the user explicitly scrolled the
    // view away (view mode / Ctrl-e / Ctrl-y).
    if app.scroll_follow && editor_h > 0 {
        ensure_cursor_visible(app, editor_h, width);
    }
    // Clamp the view if needed.
    {
        let max_top = app.buf().doc.line_count().saturating_sub(1);
        if app.buf().scroll_top > max_top {
            app.buf_mut().scroll_top = max_top;
        }
    }
    if let Some(picker) = app.picker.as_mut() {
        let results_h = picker_popup_rect(area, bottom_y).1.saturating_sub(4) as usize;
        picker.ensure_selected_visible(results_h);
    }

    if editor_h > 0 {
        let editor_area = Rect::new(area.x, area.y, area.width, editor_h as u16);
        let insert_cursor = insert_cursor_position(app, editor_area);
        {
            let buf = frame.buffer_mut();
            render_editor(buf, app, editor_area);
        }
        // In Insert mode the real terminal cursor is shown at the insertion
        // point as a beam (shape set by the front end); Normal/Select keep the
        // custom block cursor drawn into the cells instead.
        if let Some((x, y)) = insert_cursor {
            frame.set_cursor_position((x, y));
        }
    }

    // Popups that sit above the bottom line.
    render_mode_panels(frame, app, editor_h, status_y, bottom_y);
    render_picker(frame, app, area, bottom_y);
    render_command_suggestions(frame, app, bottom_y);

    let buf = frame.buffer_mut();
    if status_y < height {
        render_status_line(
            buf,
            app,
            Rect::new(area.x, area.y + status_y as u16, area.width, 1),
        );
    }
    if bottom_y < height {
        render_bottom_line(
            buf,
            app,
            Rect::new(area.x, area.y + bottom_y as u16, area.width, 1),
        );
    }
}

/// Returns (editor rows, status row, bottom row) in screen-relative coordinates.
fn layout_rows(area: Rect) -> (usize, usize, usize) {
    let h = area.height as usize;
    match h {
        0 => (0, 0, 0),
        1 => (0, 0, 0),
        2 => (0, 0, 1),
        _ => (h - 2, h - 2, h - 1),
    }
}

pub fn ensure_cursor_visible(app: &mut Editor, height: usize, width: usize) {
    if height == 0 {
        return;
    }
    let cursor = app.buf().cursor();
    let line = app.buf().doc.line(cursor.line);
    let view_col = visual_col(line, cursor.col);
    // A wide character or a tab under the cursor must fit completely on
    // screen, not just its first cell. At end-of-line the cursor occupies one
    // cell (block/beam/EOL position).
    let cursor_width = line
        .chars()
        .nth(cursor.col)
        .map(|c| char_width(c, view_col).max(1))
        .unwrap_or(1);
    let buf = app.buf_mut();
    if cursor.line < buf.scroll_top {
        buf.scroll_top = cursor.line;
    } else if cursor.line >= buf.scroll_top + height {
        buf.scroll_top = cursor.line + 1 - height;
    }
    if view_col < buf.scroll_left {
        buf.scroll_left = view_col;
    } else if view_col + cursor_width > buf.scroll_left + width {
        buf.scroll_left = view_col + cursor_width - width;
    }
}

/// Screen position of the primary insertion cursor when it should be shown as
/// the terminal's beam cursor, or `None` outside Insert mode / off screen.
pub fn insert_cursor_position(app: &Editor, area: Rect) -> Option<(u16, u16)> {
    if !matches!(app.mode, Mode::Insert) || area.width == 0 || area.height == 0 {
        return None;
    }
    let cursor = app.buf().primary().head;
    let top = app.buf().scroll_top;
    let height = area.height as usize;
    if cursor.line < top || cursor.line >= top + height {
        return None;
    }
    let view_col = visual_col(app.buf().doc.line(cursor.line), cursor.col);
    let x = view_col as isize - app.buf().scroll_left as isize;
    if x < 0 || x >= area.width as isize {
        return None;
    }
    Some((area.x + x as u16, area.y + (cursor.line - top) as u16))
}

fn visual_col(line: &str, char_col: usize) -> usize {
    let mut col = 0usize;
    for (i, c) in line.chars().enumerate() {
        if i >= char_col {
            break;
        }
        col += char_width(c, col);
    }
    col
}

pub fn char_width(c: char, col: usize) -> usize {
    if c == '\t' {
        4 - (col % 4)
    } else {
        UnicodeWidthChar::width(c).unwrap_or(0)
    }
}

/// Inclusive character-column spans of every selection on a given line.
fn selection_spans_on_line(app: &Editor, line: usize) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    for sel in &app.buf().selections {
        let start = sel.start();
        let end = sel.end();
        if line < start.line || line > end.line {
            continue;
        }
        let sc = if line == start.line { start.col } else { 0 };
        let ec = if line == end.line {
            end.col
        } else {
            usize::MAX
        };
        spans.push((sc, ec));
    }
    spans
}

fn is_selected(spans: &[(usize, usize)], col: usize) -> bool {
    spans.iter().any(|&(s, e)| col >= s && col <= e)
}

fn render_editor(buf: &mut Buffer, app: &Editor, area: Rect) {
    let width = area.width as usize;
    let height = area.height as usize;
    if width == 0 || height == 0 {
        return;
    }
    let doc = &app.buf().doc;
    let scroll_top = app.buf().scroll_top;
    let scroll_left = app.buf().scroll_left;
    // The ruler marks display column 80 of the text, so it scrolls with the
    // document and disappears when that column is off screen.
    let ruler_screen_x = app.ruler_x() as isize - scroll_left as isize;
    let (has_ruler, ruler_x) = if ruler_screen_x >= 0 && (ruler_screen_x as usize) < width {
        (true, ruler_screen_x as usize)
    } else {
        (false, 0)
    };
    let primary = app.buf().primary();
    let primary_head = primary.head;
    let primary_line = primary_head.line;
    let is_normal_like = !matches!(app.mode, Mode::Picker);
    // Insert mode has no selection highlight (its selections are insertion
    // points). The primary insertion point is drawn by the terminal's beam
    // cursor; only secondary multi-cursors are drawn as block cells here.
    let beam_mode = matches!(app.mode, Mode::Insert);
    let show_selection = !beam_mode;
    let goto_word_active = matches!(app.mode, Mode::GotoWord { .. });
    let goto_word_first = match app.mode {
        Mode::GotoWord {
            first: Some(idx), ..
        } if idx < 26 => Some((b'a' + idx as u8) as char),
        _ => None,
    };

    for row in 0..height {
        let y = area.y + row as u16;
        let line_idx = scroll_top + row;

        // Blank row fills. Current line highlight spans the full width.
        let base_style = if is_normal_like && line_idx == primary_line {
            theme::current_line_style()
        } else {
            Style::default()
        };
        for x in 0..width {
            set_cell(buf, area.x + x as u16, y, " ", base_style);
        }

        if line_idx < doc.line_count() {
            let line = doc.line(line_idx);
            let spans = selection_spans_on_line(app, line_idx);
            let cursor_cols: Vec<usize> = if is_normal_like {
                app.buf()
                    .selections
                    .iter()
                    .filter(|s| s.head.line == line_idx)
                    .map(|s| s.head.col)
                    .collect()
            } else {
                Vec::new()
            };
            let mut vis_col = 0usize;
            let mut last_screen_x: Option<usize> = None;

            for (ci, ch) in line.chars().enumerate() {
                let cw = char_width(ch, vis_col);
                if cw == 0 {
                    // Combining mark: append to the previous visible cell. If
                    // the cursor/selection is on the combining character, style
                    // the combined cell so the cursor never becomes invisible.
                    if let Some(px) = last_screen_x {
                        let cursor = cursor_cols.contains(&ci);
                        let native_beam_cell =
                            beam_mode && cursor && Pos::new(line_idx, ci) == primary_head;
                        let selected = show_selection && is_selected(&spans, ci);
                        if let Some(cell) = buf.cell_mut((area.x + px as u16, y)) {
                            let combined = format!("{}{}", cell.symbol(), ch);
                            cell.set_symbol(&combined);
                            if cursor && !native_beam_cell {
                                cell.set_style(theme::cursor_style());
                            } else if selected {
                                cell.set_style(theme::selection_style());
                            }
                        }
                    }
                    continue;
                }
                let selected = show_selection && is_selected(&spans, ci);
                let cursor = cursor_cols.contains(&ci);
                let native_beam_cell =
                    beam_mode && cursor && Pos::new(line_idx, ci) == primary_head;
                let mut style = base_style;
                if selected {
                    style = theme::selection_style();
                }
                if cursor && !native_beam_cell {
                    style = theme::cursor_style();
                }

                if ch == '\t' {
                    for k in 0..cw {
                        let vc = vis_col + k;
                        let sx = vc as isize - scroll_left as isize;
                        if sx >= 0 && (sx as usize) < width {
                            draw_ruler_aware(
                                buf,
                                area.x + sx as u16,
                                y,
                                " ",
                                style,
                                has_ruler,
                                ruler_x,
                                sx as usize,
                            );
                            last_screen_x = Some(sx as usize);
                        }
                    }
                } else {
                    let sx = vis_col as isize - scroll_left as isize;
                    // A multi-cell glyph only fits when all of its cells fit;
                    // never place half of a wide character in the last column.
                    if sx >= 0 && (sx as usize) + cw <= width {
                        let sx = sx as usize;
                        let glyph = ch.to_string();
                        draw_char_cell(
                            buf,
                            area.x + sx as u16,
                            y,
                            &glyph,
                            style,
                            cw,
                            has_ruler,
                            ruler_x,
                            sx,
                        );
                        last_screen_x = Some(sx);
                        // A wide glyph owns the following cell; blank it so
                        // stale content from the previous frame cannot peek out.
                        if cw > 1 {
                            for k in 1..cw {
                                let ex = sx + k;
                                if ex < width {
                                    let c = buf.cell_mut((area.x + ex as u16, y));
                                    if let Some(c) = c {
                                        if !(has_ruler && ex == ruler_x) {
                                            c.set_symbol(" ");
                                            c.set_style(style);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                vis_col += cw;
            }

            // Virtual end-of-line cell when a cursor or selection covers the
            // newline position (col == line length). The primary insert cursor
            // at EOL is drawn by the terminal beam instead of a block cell.
            let line_len = line.chars().count();
            let eol_selected = show_selection && is_selected(&spans, line_len);
            let primary_beam_at_eol =
                beam_mode && primary_head.line == line_idx && primary_head.col == line_len;
            let eol_cursor = cursor_cols.contains(&line_len) && !primary_beam_at_eol;
            if eol_selected || eol_cursor {
                let sx = vis_col as isize - scroll_left as isize;
                if sx >= 0 && (sx as usize) < width {
                    let sx = sx as usize;
                    let mut style = base_style;
                    if eol_selected {
                        style = theme::selection_style();
                    }
                    if eol_cursor {
                        style = theme::cursor_style();
                    }
                    draw_ruler_aware(
                        buf,
                        area.x + sx as u16,
                        y,
                        " ",
                        style,
                        has_ruler,
                        ruler_x,
                        sx,
                    );
                }
            }

            // Cursors can theoretically sit at EOL only (handled above). A
            // multi-line selection also covers the virtual newline cell on its
            // final line only, which is handled by the same EOL check.
        }

        // The ruler is drawn for every row, including rows past end of file.
        // Selected text keeps its selection colours over the ruler stripe.
        if has_ruler {
            let x = area.x + ruler_x as u16;
            if let Some(cell) = buf.cell_mut((x, y)) {
                if cell.bg != theme::SELECTION_BG {
                    let was_cursor =
                        cell.bg == theme::CURSOR_BG || cell.bg == theme::RULER_CURSOR_BG;
                    let mut ruler_bg = theme::RULER_BG;
                    if was_cursor {
                        ruler_bg = theme::RULER_CURSOR_BG;
                    }
                    // The ruler is just a block (background highlight) in the
                    // 80th column: leave whatever glyph is there alone—a space on
                    // blank cells, or the real character when text reaches it.
                    cell.set_style(
                        Style::default()
                            .fg(if was_cursor {
                                theme::CURSOR_FG
                            } else {
                                theme::RULER_FG
                            })
                            .bg(ruler_bg),
                    );
                }
            }
        }

        // Goto-word labels are drawn last, over text and ruler alike, so a
        // label is always readable. Once the first label letter has been
        // typed, only matching labels remain visible.
        if goto_word_active && line_idx < doc.line_count() {
            let line = doc.line(line_idx);
            for candidate in &app.goto_word_candidates {
                if candidate.start.line != line_idx {
                    continue;
                }
                if let Some(first) = goto_word_first {
                    if candidate.label[0] != first {
                        continue;
                    }
                }
                let start_vis = visual_col(line, candidate.start.col);
                let sx = start_vis as isize - scroll_left as isize;
                for (offset, glyph) in candidate.label.iter().enumerate() {
                    let x = sx + offset as isize;
                    if x >= 0 && (x as usize) < width {
                        set_cell(
                            buf,
                            area.x + x as u16,
                            y,
                            &glyph.to_string(),
                            theme::goto_word_label_style(),
                        );
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_char_cell(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    glyph: &str,
    style: Style,
    width: usize,
    has_ruler: bool,
    ruler_x: usize,
    sx: usize,
) {
    // The ruler is a background block through real text; the character itself
    // stays readable. It never draws a bar glyph of its own.
    let on_ruler =
        has_ruler && width == 1 && sx == ruler_x && style.bg != Some(theme::SELECTION_BG);
    if on_ruler {
        let is_cursor = style.bg == Some(theme::CURSOR_BG);
        let ruler_style = Style::default()
            .fg(if is_cursor {
                theme::CURSOR_FG
            } else {
                theme::RULER_FG
            })
            .bg(if is_cursor {
                theme::RULER_CURSOR_BG
            } else {
                theme::RULER_BG
            })
            .add_modifier(if style.add_modifier.contains(Modifier::BOLD) {
                Modifier::BOLD
            } else {
                Modifier::empty()
            });
        set_cell(buf, x, y, glyph, ruler_style);
    } else {
        set_cell(buf, x, y, glyph, style);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_ruler_aware(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    glyph: &str,
    style: Style,
    has_ruler: bool,
    ruler_x: usize,
    sx: usize,
) {
    if has_ruler && sx == ruler_x && style.bg != Some(theme::SELECTION_BG) {
        let is_cursor = style.bg == Some(theme::CURSOR_BG);
        let ruler_style = Style::default()
            .fg(if is_cursor {
                theme::CURSOR_FG
            } else {
                theme::RULER_FG
            })
            .bg(if is_cursor {
                theme::RULER_CURSOR_BG
            } else {
                theme::RULER_BG
            });
        set_cell(buf, x, y, glyph, ruler_style);
    } else {
        set_cell(buf, x, y, glyph, style);
    }
}

fn set_cell(buf: &mut Buffer, x: u16, y: u16, symbol: &str, style: Style) {
    if let Some(cell) = buf.cell_mut((x, y)) {
        cell.set_symbol(symbol);
        cell.set_style(style);
    }
}

/// Write text at (x,y) clipped to `max_x` (exclusive), using at most
/// `max_width` terminal cells. Returns the next x coordinate.
fn put_clipped(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    max_x: u16,
    max_width: usize,
    text: &str,
    style: Style,
) -> u16 {
    let mut cx = x as usize;
    let mut used = 0usize;
    let max_x = max_x as usize;
    for ch in text.chars() {
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0).max(1);
        if cx + cw > max_x || used + cw > max_width {
            break;
        }
        set_cell(buf, cx as u16, y, &ch.to_string(), style);
        cx += cw;
        used += cw;
    }
    cx as u16
}

fn render_status_line(buf: &mut Buffer, app: &Editor, area: Rect) {
    let width = area.width as usize;
    if width == 0 {
        return;
    }
    let y = area.y;
    for x in 0..width {
        set_cell(
            buf,
            area.x + x as u16,
            y,
            " ",
            Style::default().fg(theme::STATUS_FG).bg(theme::STATUS_BG),
        );
    }
    let max_x = area.x + area.width;
    let label = app.mode_label();
    let badge = format!(" {label} ");
    let mut x = put_clipped(
        buf,
        area.x,
        y,
        max_x,
        width,
        &badge,
        theme::mode_badge_style(label),
    );

    // Right-hand info: cursor position, selection count, file format.
    let doc = &app.buf().doc;
    let sel_count = app.selection_count();
    let info = format!(
        " {}  {} sel  spaces:4  {}  {} ",
        app.status_position(),
        sel_count,
        if doc.line_ending == crate::document::LineEnding::Crlf {
            "dos"
        } else {
            "unix"
        },
        "utf-8"
    );
    let info_w = info.chars().count();
    let right_start = (max_x as usize).saturating_sub(info_w);
    let mut left_limit = max_x;
    if (x as usize) + 12 < right_start {
        let mut ix = right_start.max(area.x as usize) as u16;
        for ch in info.chars() {
            let cw = UnicodeWidthChar::width(ch).unwrap_or(0).max(1);
            if ix as usize + cw > max_x as usize {
                break;
            }
            if ix as usize >= area.x as usize {
                set_cell(
                    buf,
                    ix,
                    y,
                    &ch.to_string(),
                    Style::default().fg(theme::STATUS_FG).bg(theme::STATUS_BG),
                );
            }
            ix += cw as u16;
        }
        left_limit = ((right_start as u16).saturating_sub(1)).max(x);
    }

    // File name, modified marker, buffer index.
    let name = doc.name();
    x = put_clipped(
        buf,
        x + 1,
        y,
        left_limit,
        left_limit.saturating_sub(x + 1) as usize,
        &name,
        Style::default()
            .fg(theme::STATUS_FILE_FG)
            .bg(theme::STATUS_BG)
            .add_modifier(Modifier::BOLD),
    );
    if doc.modified {
        x = put_clipped(
            buf,
            x + 1,
            y,
            left_limit,
            left_limit.saturating_sub(x + 1) as usize,
            "[+]",
            Style::default()
                .fg(theme::MODIFIED_FG)
                .bg(theme::STATUS_BG)
                .add_modifier(Modifier::BOLD),
        );
    }
    if app.buffers.len() > 1 {
        let idx = format!(" ({}/{})", app.active + 1, app.buffers.len());
        let _ = put_clipped(
            buf,
            x + 1,
            y,
            left_limit,
            left_limit.saturating_sub(x + 1) as usize,
            &idx,
            Style::default().fg(theme::STATUS_FG).bg(theme::STATUS_BG),
        );
    }
}

fn render_bottom_line(buf: &mut Buffer, app: &Editor, area: Rect) {
    let width = area.width as usize;
    if width == 0 {
        return;
    }
    let y = area.y;
    // Clear to the terminal's default style: prompts and messages are
    // transparent rather than painted on the black status bar.
    let transparent = Style::default();
    let max_x = area.x + area.width;

    if let Mode::Prompt(kind) = app.mode {
        for x in 0..width {
            set_cell(buf, area.x + x as u16, y, " ", transparent);
        }
        render_prompt(buf, area, kind, app);
        return;
    }

    if let Some(msg) = &app.message {
        for x in 0..width {
            set_cell(buf, area.x + x as u16, y, " ", transparent);
        }
        // Errors are distinguished by weight rather than hue.
        let style = Style::default()
            .fg(if app.message_is_error {
                theme::MESSAGE_ERROR_FG
            } else {
                theme::MESSAGE_FG
            })
            .add_modifier(if app.message_is_error {
                Modifier::BOLD
            } else {
                Modifier::empty()
            });
        let text = format!(" {msg}");
        let _ = put_clipped(buf, area.x, y, max_x, width, &text, style);
    }

    // No persistent keybinding guide: the bottom line stays blank until there
    // is a prompt or a message to show.
}

fn render_prompt(buf: &mut Buffer, area: Rect, kind: PromptKind, app: &Editor) {
    let width = area.width as usize;
    let y = area.y;
    let max_x = area.x + area.width;
    let prefix = kind.prefix();
    let prefix_style = Style::default()
        .fg(theme::PROMPT_FG)
        .add_modifier(Modifier::BOLD);
    let x = put_clipped(buf, area.x, y, max_x, width, prefix, prefix_style);
    let prefix_w = prefix.chars().count();
    let avail = width.saturating_sub(prefix_w);
    if avail == 0 {
        return;
    }
    let chars: Vec<char> = app.input.text.chars().collect();
    let cursor = app.input.cursor.min(chars.len());
    // Scroll the input horizontally so the cursor stays visible.
    let start = if cursor >= avail {
        cursor + 1 - avail
    } else {
        0
    };
    let end = (start + avail).min(chars.len());
    let text_style = Style::default().fg(theme::PROMPT_FG);
    let cursor_style = theme::bar_cursor_style();
    let mut cx = x;
    let mut i = start;
    while i < end {
        let ch = chars[i];
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0).max(1) as u16;
        if cx + cw > max_x {
            break;
        }
        if i == cursor {
            // Draw the cursor as a block over the character at the cursor;
            // if the cursor is at the end of the text, draw a blank block.
            let glyph = if ch == '\t' { ' ' } else { ch };
            set_cell(buf, cx, y, &glyph.to_string(), cursor_style);
            for k in 1..cw {
                if cx + k < max_x {
                    set_cell(buf, cx + k, y, " ", cursor_style);
                }
            }
        } else {
            set_cell(buf, cx, y, &ch.to_string(), text_style);
            for k in 1..cw {
                if cx + k < max_x {
                    set_cell(buf, cx + k, y, " ", text_style);
                }
            }
        }
        cx += cw;
        i += 1;
    }
    if cursor >= chars.len() && cx < max_x {
        set_cell(buf, cx, y, " ", cursor_style);
    }
}

// ---- floating panels ----------------------------------------------------

fn fill_rect(buf: &mut Buffer, rect: Rect, symbol: &str, style: Style) {
    for y in rect.y..rect.bottom() {
        for x in rect.x..rect.right() {
            set_cell(buf, x, y, symbol, style);
        }
    }
}

fn draw_box(
    buf: &mut Buffer,
    rect: Rect,
    title: &str,
    title_style: Style,
    border_style: Style,
    fill_style: Style,
) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    fill_rect(buf, rect, " ", fill_style);
    if rect.width < 2 || rect.height < 2 {
        return;
    }
    let right = rect.right() - 1;
    let bottom = rect.bottom() - 1;
    for x in rect.x..=right {
        set_cell(buf, x, rect.y, "─", border_style);
        set_cell(buf, x, bottom, "─", border_style);
    }
    for y in rect.y..=bottom {
        set_cell(buf, rect.x, y, "│", border_style);
        set_cell(buf, right, y, "│", border_style);
    }
    set_cell(buf, rect.x, rect.y, "╭", border_style);
    set_cell(buf, right, rect.y, "╮", border_style);
    set_cell(buf, rect.x, bottom, "╰", border_style);
    set_cell(buf, right, bottom, "╯", border_style);
    if rect.width > 2 {
        let _ = put_clipped(
            buf,
            rect.x + 1,
            rect.y,
            right,
            rect.width as usize - 2,
            title,
            title_style,
        );
    }
}

struct PanelEntry {
    key: &'static str,
    desc: &'static str,
}

fn draw_panel(
    frame: &mut Frame,
    x: u16,
    y: u16,
    width: u16,
    height: u16,
    title: &str,
    columns: &[&[PanelEntry]],
) {
    if width < 4 || height < 3 {
        return;
    }
    let rect = Rect::new(x, y, width, height);
    let buf = frame.buffer_mut();
    draw_box(
        buf,
        rect,
        &format!(" {title} "),
        Style::default()
            .fg(theme::POPUP_TITLE_FG)
            .bg(theme::POPUP_BG)
            .add_modifier(Modifier::BOLD),
        Style::default().fg(theme::POPUP_BORDER).bg(theme::POPUP_BG),
        Style::default().bg(theme::POPUP_BG),
    );
    let col_count = columns.len().max(1) as u16;
    let inner_w = width.saturating_sub(2);
    let col_w = inner_w / col_count;
    for (ci, entries) in columns.iter().enumerate() {
        let cx = x + 1 + ci as u16 * col_w;
        for (ri, entry) in entries.iter().enumerate() {
            let ry = y + 1 + ri as u16;
            if ry + 1 >= y + height {
                break;
            }
            let mut tx = cx;
            tx = put_clipped(
                buf,
                tx,
                ry,
                cx + col_w.saturating_sub(1),
                entry.key.chars().count() + 1,
                entry.key,
                Style::default()
                    .fg(theme::POPUP_KEY_FG)
                    .bg(theme::POPUP_BG)
                    .add_modifier(Modifier::BOLD),
            );
            let _ = put_clipped(
                buf,
                tx + 1,
                ry,
                cx + col_w.saturating_sub(1),
                col_w.saturating_sub(entry.key.chars().count() as u16 + 2) as usize,
                entry.desc,
                Style::default()
                    .fg(theme::POPUP_DESC_FG)
                    .bg(theme::POPUP_BG),
            );
        }
    }
}

fn render_mode_panels(
    frame: &mut Frame,
    app: &Editor,
    editor_h: usize,
    _status_y: usize,
    bottom_y: usize,
) {
    let area = frame.area();
    if editor_h < 3 || bottom_y == 0 {
        return;
    }
    let (title, cols): (&str, Vec<Vec<PanelEntry>>) = match app.mode {
        Mode::Goto { .. } => (
            "Goto",
            vec![
                vec![
                    PanelEntry {
                        key: "g",
                        desc: "file start",
                    },
                    PanelEntry {
                        key: "e",
                        desc: "file end",
                    },
                    PanelEntry {
                        key: "h",
                        desc: "line start",
                    },
                    PanelEntry {
                        key: "l",
                        desc: "line end",
                    },
                    PanelEntry {
                        key: "s",
                        desc: "first non-blank",
                    },
                    PanelEntry {
                        key: "|",
                        desc: "go to column",
                    },
                    PanelEntry {
                        key: "t",
                        desc: "view top",
                    },
                    PanelEntry {
                        key: "c",
                        desc: "view center",
                    },
                    PanelEntry {
                        key: "b",
                        desc: "view bottom",
                    },
                    PanelEntry {
                        key: ".",
                        desc: "last modification",
                    },
                    PanelEntry {
                        key: "j / k",
                        desc: "textual line down/up",
                    },
                ],
                vec![
                    PanelEntry {
                        key: "n",
                        desc: "next buffer",
                    },
                    PanelEntry {
                        key: "p",
                        desc: "previous buffer",
                    },
                    PanelEntry {
                        key: "a / m",
                        desc: "alternate buffer",
                    },
                    PanelEntry {
                        key: "f",
                        desc: "file under selection",
                    },
                    PanelEntry {
                        key: "w",
                        desc: "word labels",
                    },
                    PanelEntry {
                        key: "Esc",
                        desc: "cancel",
                    },
                ],
            ],
        ),
        Mode::Space => (
            "Space",
            vec![
                vec![
                    PanelEntry {
                        key: "f",
                        desc: "file picker",
                    },
                    PanelEntry {
                        key: "F",
                        desc: "file picker (cwd)",
                    },
                    PanelEntry {
                        key: "b",
                        desc: "buffer picker",
                    },
                    PanelEntry {
                        key: "'",
                        desc: "last picker",
                    },
                    PanelEntry {
                        key: "w",
                        desc: "window mode",
                    },
                    PanelEntry {
                        key: "c",
                        desc: "toggle comments",
                    },
                    PanelEntry {
                        key: "C",
                        desc: "toggle block comment",
                    },
                    PanelEntry {
                        key: "y / Y",
                        desc: "yank to clipboard",
                    },
                    PanelEntry {
                        key: "p / P",
                        desc: "paste clipboard",
                    },
                    PanelEntry {
                        key: "R",
                        desc: "replace with clipboard",
                    },
                ],
                vec![
                    PanelEntry {
                        key: "/",
                        desc: "global search",
                    },
                    PanelEntry {
                        key: "?",
                        desc: "command palette",
                    },
                    PanelEntry {
                        key: "g",
                        desc: "changed files",
                    },
                    PanelEntry {
                        key: "Esc",
                        desc: "cancel",
                    },
                ],
            ],
        ),
        Mode::Window => (
            "Window",
            vec![vec![
                PanelEntry {
                    key: "w",
                    desc: "next window",
                },
                PanelEntry {
                    key: "v",
                    desc: "vertical split",
                },
                PanelEntry {
                    key: "s",
                    desc: "horizontal split",
                },
                PanelEntry {
                    key: "f / F",
                    desc: "file under selection",
                },
                PanelEntry {
                    key: "h j k l",
                    desc: "move focus",
                },
                PanelEntry {
                    key: "q",
                    desc: "close window",
                },
                PanelEntry {
                    key: "o",
                    desc: "only this window",
                },
                PanelEntry {
                    key: "H J K L",
                    desc: "swap window",
                },
                PanelEntry {
                    key: "Esc",
                    desc: "cancel",
                },
            ]],
        ),
        Mode::Match => (
            "Match",
            vec![vec![
                PanelEntry {
                    key: "m",
                    desc: "matching bracket",
                },
                PanelEntry {
                    key: "s",
                    desc: "add surround",
                },
                PanelEntry {
                    key: "r",
                    desc: "replace surround",
                },
                PanelEntry {
                    key: "d",
                    desc: "delete surround",
                },
                PanelEntry {
                    key: "a",
                    desc: "around text object",
                },
                PanelEntry {
                    key: "i",
                    desc: "inside text object",
                },
                PanelEntry {
                    key: "Esc",
                    desc: "cancel",
                },
            ]],
        ),
        _ => return,
    };
    let max_rows = cols.iter().map(Vec::len).max().unwrap_or(0);
    let desired_w = match app.mode {
        Mode::Goto { .. } => 84u16,
        Mode::Space => 78,
        Mode::Window => 44,
        _ => 40,
    };
    let w = desired_w.min(area.width.saturating_sub(2)).max(4);
    let h = (max_rows as u16 + 2).min(bottom_y as u16).max(3);
    let x = area.x + if area.width > w + 1 { 1 } else { 0 };
    let y = area.y + bottom_y.saturating_sub(h as usize) as u16;
    let col_slices: Vec<&[PanelEntry]> = cols.iter().map(Vec::as_slice).collect();
    draw_panel(frame, x, y, w, h, title, &col_slices);
}

fn render_command_suggestions(frame: &mut Frame, app: &Editor, bottom_y: usize) {
    let suggestions = app.command_suggestions();
    if suggestions.is_empty() || bottom_y < 4 {
        return;
    }
    let area = frame.area();
    let shown: Vec<Vec<PanelEntry>> = suggestions
        .iter()
        .take(8)
        .map(|(cmd, desc)| vec![PanelEntry { key: cmd, desc }])
        .collect();
    // Lay suggestions out vertically (command, description) in a single
    // column; keys may be wider than two characters.
    let rows = shown.len();
    let h = (rows as u16 + 2).min(bottom_y as u16 - 2).max(3);
    let w = 72u16.min(area.width.saturating_sub(2)).max(4);
    let x = area.x + if area.width > w + 1 { 1 } else { 0 };
    let y = area.y + bottom_y.saturating_sub(h as usize) as u16;
    let rect = Rect::new(x, y, w, h);
    let buf = frame.buffer_mut();
    draw_box(
        buf,
        rect,
        " Commands ",
        Style::default()
            .fg(theme::POPUP_TITLE_FG)
            .bg(theme::POPUP_BG)
            .add_modifier(Modifier::BOLD),
        Style::default().fg(theme::POPUP_BORDER).bg(theme::POPUP_BG),
        Style::default().bg(theme::POPUP_BG),
    );
    for (i, (cmd, desc)) in suggestions.iter().take(rows).enumerate() {
        let ry = y + 1 + i as u16;
        if ry + 1 >= y + h {
            break;
        }
        let key_w = 14usize;
        let _ = put_clipped(
            buf,
            x + 1,
            ry,
            x + w - 1,
            key_w,
            cmd,
            Style::default()
                .fg(theme::POPUP_KEY_FG)
                .bg(theme::POPUP_BG)
                .add_modifier(Modifier::BOLD),
        );
        let _ = put_clipped(
            buf,
            x + 1 + key_w as u16,
            ry,
            x + w - 1,
            (w as usize).saturating_sub(key_w + 2),
            desc,
            Style::default()
                .fg(theme::POPUP_DESC_FG)
                .bg(theme::POPUP_BG),
        );
    }
}

fn picker_popup_rect(area: Rect, bottom_y: usize) -> (u16, u16) {
    let avail_h = bottom_y.max(1);
    let h = avail_h.saturating_sub(2).clamp(5, 18).min(avail_h);
    let w = area.width.saturating_sub(4).clamp(20, 100).min(area.width);
    (w, h as u16)
}

fn render_picker(frame: &mut Frame, app: &Editor, area: Rect, bottom_y: usize) {
    let Some(picker) = app.picker.as_ref() else {
        return;
    };
    let (w, h) = picker_popup_rect(area, bottom_y);
    if w < 8 || h < 5 {
        return;
    }
    let x = area.x + (area.width.saturating_sub(w)) / 2;
    let y = area.y + bottom_y.saturating_sub(h as usize) as u16 / 2;
    let rect = Rect::new(x, y, w, h);
    let kind_title = match picker.kind {
        PickerKind::Files => "Open file",
        PickerKind::Buffers => "Buffers",
        PickerKind::ChangedFiles => "Changed files",
    };
    let title = format!(
        " {}  {}/{} ",
        kind_title,
        if picker.filtered.is_empty() {
            0
        } else {
            picker.selected + 1
        },
        picker.filtered.len()
    );
    let buf = frame.buffer_mut();
    draw_box(
        buf,
        rect,
        &title,
        Style::default()
            .fg(theme::POPUP_TITLE_FG)
            .bg(theme::POPUP_BG)
            .add_modifier(Modifier::BOLD),
        Style::default().fg(theme::POPUP_BORDER).bg(theme::POPUP_BG),
        Style::default().bg(theme::POPUP_BG),
    );
    let inner_x = x + 1;
    let inner_w = w.saturating_sub(2) as usize;
    let inner_right = x + w - 1;

    // Query line.
    let qy = y + 1;
    let prompt_style = Style::default()
        .fg(theme::POPUP_KEY_FG)
        .bg(theme::POPUP_BG)
        .add_modifier(Modifier::BOLD);
    let px = put_clipped(
        buf,
        inner_x,
        qy,
        inner_right,
        inner_w,
        picker.prompt,
        prompt_style,
    );
    let prompt_w = picker.prompt.chars().count();
    let avail = inner_w.saturating_sub(prompt_w);
    let qchars: Vec<char> = picker.query.chars().collect();
    let qcursor = picker.cursor.min(qchars.len());
    let qstart = if qcursor >= avail && avail > 0 {
        qcursor + 1 - avail
    } else {
        0
    };
    let qend = (qstart + avail).min(qchars.len());
    let text_style = Style::default().fg(theme::PROMPT_FG).bg(theme::POPUP_BG);
    let cursor_style = Style::default()
        .fg(theme::CURSOR_FG)
        .bg(theme::CURSOR_BG)
        .add_modifier(Modifier::BOLD);
    let mut cx = px;
    for (i, &ch) in qchars.iter().enumerate().take(qend).skip(qstart) {
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0).max(1) as u16;
        if cx + cw > inner_right {
            break;
        }
        let style = if i == qcursor {
            cursor_style
        } else {
            text_style
        };
        set_cell(
            buf,
            cx,
            qy,
            &if ch == '\t' { ' ' } else { ch }.to_string(),
            style,
        );
        cx += cw;
    }
    if qcursor >= qchars.len() && cx < inner_right {
        set_cell(buf, cx, qy, " ", cursor_style);
    }

    // Separator.
    let sep_y = y + 2;
    let sep_style = Style::default().fg(theme::POPUP_BORDER).bg(theme::POPUP_BG);
    let _ = put_clipped(
        buf,
        inner_x,
        sep_y,
        inner_right,
        inner_w,
        &"─".repeat(inner_w),
        sep_style,
    );

    // Results.
    let list_y = y + 3;
    let list_h = h.saturating_sub(4) as usize;
    if picker.filtered.is_empty() {
        let _ = put_clipped(
            buf,
            inner_x + 1,
            list_y,
            inner_right,
            inner_w.saturating_sub(1),
            "No matches",
            Style::default()
                .fg(theme::POPUP_DESC_FG)
                .bg(theme::POPUP_BG)
                .add_modifier(Modifier::ITALIC),
        );
        return;
    }
    let scroll = picker.scroll.min(picker.filtered.len().saturating_sub(1));
    for row in 0..list_h {
        let fi = scroll + row;
        if fi >= picker.filtered.len() {
            break;
        }
        let filtered = &picker.filtered[fi];
        let item = &picker.items[filtered.index];
        let ry = list_y + row as u16;
        let selected = fi == picker.selected;
        let row_style = if selected {
            Style::default()
                .fg(theme::PICKER_SELECTED_FG)
                .bg(theme::PICKER_SELECTED_BG)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(theme::POPUP_DESC_FG)
                .bg(theme::POPUP_BG)
        };
        for cxx in 0..inner_w {
            set_cell(buf, inner_x + cxx as u16, ry, " ", row_style);
        }
        let mut tx = inner_x + 1;
        let limit = inner_right.saturating_sub(1);
        // Label with fuzzy-matched characters in the accent colour.
        for (bi, ch) in item.label.char_indices() {
            let cw = UnicodeWidthChar::width(ch).unwrap_or(0).max(1) as u16;
            if tx + cw > limit {
                break;
            }
            let mut st = row_style;
            if filtered.positions.contains(&bi) {
                st = st
                    .fg(if selected {
                        theme::PICKER_SELECTED_FG
                    } else {
                        theme::PICKER_MATCH_FG
                    })
                    .add_modifier(Modifier::BOLD);
            }
            set_cell(buf, tx, ry, &ch.to_string(), st);
            tx += cw;
        }
        if item.modified && tx + 4 <= limit {
            tx = put_clipped(
                buf,
                tx + 1,
                ry,
                limit,
                3,
                "[+]",
                Style::default()
                    .fg(theme::MODIFIED_FG)
                    .bg(if selected {
                        theme::PICKER_SELECTED_BG
                    } else {
                        theme::POPUP_BG
                    })
                    .add_modifier(Modifier::BOLD),
            );
        }
        if !item.detail.is_empty() && tx + 3 < limit {
            let detail_style = Style::default()
                .fg(if selected {
                    theme::PICKER_SELECTED_FG
                } else {
                    theme::POPUP_DESC_FG
                })
                .bg(if selected {
                    theme::PICKER_SELECTED_BG
                } else {
                    theme::POPUP_BG
                })
                .add_modifier(if selected {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                });
            let _ = put_clipped(
                buf,
                tx + 2,
                ry,
                limit,
                (limit - tx - 2) as usize,
                &item.detail,
                detail_style,
            );
        }
    }
}

/// Expose picker matching for tests without duplicating the algorithm.
#[allow(dead_code)]
pub fn picker_match(text: &str, query: &str) -> Option<(i32, Vec<usize>)> {
    fuzzy_match(text, query)
}
