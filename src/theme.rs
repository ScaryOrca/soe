//! The single, deliberately small monochrome light palette used by soe.
//!
//! There is no syntax highlighting and no theme engine: text is drawn in the
//! terminal's own foreground colour on its (light) background, and editor
//! structure (selection, cursor, current line, ruler, popups) uses neutral
//! greys. The status line uses pure black and white only, and the
//! prompt/message row is transparent (terminal default) with no hue anywhere.

use crate::screen::{Color, Modifier, Style};

/// The vertical ruler marks this one-based display column of the document
/// text (zero-based column `RULER_COLUMN - 1`). It scrolls horizontally with
/// the text rather than staying pinned to a screen column.
pub const RULER_COLUMN: usize = 80;

// Editor surface (neutral greys on a light terminal)
pub const CURRENT_LINE_BG: Color = Color::Rgb(235, 235, 235);
pub const SELECTION_BG: Color = Color::Rgb(202, 202, 202);
pub const SELECTION_FG: Color = Color::Rgb(18, 18, 18);
pub const CURSOR_BG: Color = Color::Rgb(32, 32, 32);
pub const CURSOR_FG: Color = Color::Rgb(250, 250, 250);
pub const RULER_BG: Color = Color::Rgb(214, 214, 214);
pub const RULER_FG: Color = Color::Rgb(108, 108, 108);
pub const RULER_CURSOR_BG: Color = Color::Rgb(54, 54, 54);

// Bottom bar: status line, prompts and messages are pure black and white only.
pub const STATUS_BG: Color = Color::Rgb(0, 0, 0);
pub const STATUS_FG: Color = Color::Rgb(255, 255, 255);
pub const STATUS_FILE_FG: Color = Color::Rgb(255, 255, 255);
pub const MODIFIED_FG: Color = Color::Rgb(255, 255, 255);
// The mode label sits on the same black bar as the rest of the status line.
pub const BADGE_BG: Color = Color::Rgb(0, 0, 0);
pub const BADGE_FG: Color = Color::Rgb(255, 255, 255);
// Prompt cursor is the only block on the transparent prompt/message row.
pub const BAR_CURSOR_BG: Color = CURSOR_BG;
pub const BAR_CURSOR_FG: Color = CURSOR_FG;

// Prompts and messages sit on the terminal's own (transparent) background.
pub const MESSAGE_FG: Color = Color::Reset;
pub const MESSAGE_ERROR_FG: Color = Color::Reset;
pub const PROMPT_FG: Color = Color::Reset;

// Popups and pickers inherit the terminal's own background so they blend with
// the editor surface; borders and unselected text are black for contrast.
pub const POPUP_BG: Color = Color::Reset;
pub const POPUP_BORDER: Color = Color::Rgb(0, 0, 0);
pub const POPUP_KEY_FG: Color = Color::Rgb(0, 0, 0);
pub const POPUP_DESC_FG: Color = Color::Rgb(0, 0, 0);
pub const POPUP_TITLE_FG: Color = Color::Rgb(0, 0, 0);

pub const PICKER_SELECTED_BG: Color = Color::Rgb(0, 0, 0);
pub const PICKER_SELECTED_FG: Color = Color::Rgb(255, 255, 255);
pub const PICKER_MATCH_FG: Color = Color::Rgb(0, 0, 0);

pub fn current_line_style() -> Style {
    Style::default().bg(CURRENT_LINE_BG)
}

pub fn selection_style() -> Style {
    Style::default().fg(SELECTION_FG).bg(SELECTION_BG)
}

pub fn goto_word_label_style() -> Style {
    Style::default()
        .fg(CURSOR_FG)
        .bg(CURSOR_BG)
        .add_modifier(Modifier::BOLD)
}

pub fn cursor_style() -> Style {
    Style::default().fg(CURSOR_FG).bg(CURSOR_BG)
}

pub fn mode_badge_style(_mode: &str) -> Style {
    // White bold text directly on the black bottom bar; no separate badge block.
    Style::default()
        .fg(BADGE_FG)
        .bg(BADGE_BG)
        .add_modifier(Modifier::BOLD)
}

/// Text cursor inside a prompt on the black bottom bar.
pub fn bar_cursor_style() -> Style {
    Style::default()
        .fg(BAR_CURSOR_FG)
        .bg(BAR_CURSOR_BG)
        .add_modifier(Modifier::BOLD)
}
