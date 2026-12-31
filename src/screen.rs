//! A tiny cell-buffer screen used by both the renderer and the terminal front
//! end. It carries only what soe needs: colours, bold/italic modifiers, and a
//! grid of character cells.

use std::ops::{BitOr, BitOrAssign};

/// A terminal colour. soe only uses RGB greys plus the terminal defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    Reset,
    Rgb(u8, u8, u8),
}

/// Text modifiers supported by the renderer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifier(u8);

impl Modifier {
    const BOLD_BIT: u8 = 1 << 0;
    const ITALIC_BIT: u8 = 1 << 1;

    pub const BOLD: Modifier = Modifier(Modifier::BOLD_BIT);
    pub const ITALIC: Modifier = Modifier(Modifier::ITALIC_BIT);

    pub const fn empty() -> Self {
        Modifier(0)
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn add_modifier(self, other: Self) -> Self {
        Modifier(self.0 | other.0)
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

impl BitOr for Modifier {
    type Output = Modifier;

    fn bitor(self, rhs: Self) -> Self::Output {
        self.add_modifier(rhs)
    }
}

impl BitOrAssign for Modifier {
    fn bitor_assign(&mut self, rhs: Self) {
        self.insert(rhs);
    }
}

/// A cell style. Unset colours keep the cell's existing colour, matching the
/// patching behaviour the renderer relies on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub fg: Option<Color>,
    pub bg: Option<Color>,
    pub add_modifier: Modifier,
}

impl Style {
    pub fn fg(mut self, color: Color) -> Self {
        self.fg = Some(color);
        self
    }

    pub fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self
    }

    pub fn add_modifier(mut self, modifier: Modifier) -> Self {
        self.add_modifier.insert(modifier);
        self
    }
}

/// One screen cell. `symbol` may hold a base glyph plus combining marks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    symbol: String,
    pub fg: Color,
    pub bg: Color,
    pub modifier: Modifier,
}

impl Cell {
    fn blank() -> Self {
        Cell {
            symbol: " ".to_string(),
            fg: Color::Reset,
            bg: Color::Reset,
            modifier: Modifier::empty(),
        }
    }

    pub fn symbol(&self) -> &str {
        &self.symbol
    }

    pub fn set_symbol(&mut self, symbol: &str) {
        self.symbol.clear();
        self.symbol.push_str(symbol);
    }

    pub fn set_style(&mut self, style: Style) {
        if let Some(fg) = style.fg {
            self.fg = fg;
        }
        if let Some(bg) = style.bg {
            self.bg = bg;
        }
        self.modifier.insert(style.add_modifier);
    }
}

/// A small rectangle in cell coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl Rect {
    pub const fn new(x: u16, y: u16, width: u16, height: u16) -> Self {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn right(self) -> u16 {
        self.x.saturating_add(self.width)
    }

    pub const fn bottom(self) -> u16 {
        self.y.saturating_add(self.height)
    }
}

/// A rectangular grid of cells.
#[derive(Clone, Debug)]
pub struct Buffer {
    pub area: Rect,
    content: Vec<Cell>,
}

impl Buffer {
    pub fn empty(area: Rect) -> Self {
        let len = area.width as usize * area.height as usize;
        Buffer {
            area,
            content: vec![Cell::blank(); len],
        }
    }

    pub fn reset(&mut self) {
        for cell in &mut self.content {
            *cell = Cell::blank();
        }
    }

    fn index(&self, x: u16, y: u16) -> Option<usize> {
        if x < self.area.x
            || y < self.area.y
            || x >= self.area.right()
            || y >= self.area.bottom()
        {
            return None;
        }
        Some((y - self.area.y) as usize * self.area.width as usize + (x - self.area.x) as usize)
    }

    pub fn cell(&self, position: (u16, u16)) -> Option<&Cell> {
        let (x, y) = position;
        self.index(x, y).map(|i| &self.content[i])
    }

    pub fn cell_mut(&mut self, position: (u16, u16)) -> Option<&mut Cell> {
        let (x, y) = position;
        self.index(x, y).map(|i| &mut self.content[i])
    }
}

/// A drawing surface around one frame's cell buffer.
pub struct Frame {
    buffer: Buffer,
    cursor: Option<(u16, u16)>,
}

impl Frame {
    pub fn new(area: Rect) -> Self {
        Frame {
            buffer: Buffer::empty(area),
            cursor: None,
        }
    }

    pub fn area(&self) -> Rect {
        self.buffer.area
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    pub fn buffer_mut(&mut self) -> &mut Buffer {
        &mut self.buffer
    }

    pub fn set_cursor_position(&mut self, position: (u16, u16)) {
        self.cursor = Some(position);
    }

    pub fn cursor_position(&self) -> Option<(u16, u16)> {
        self.cursor
    }

    pub fn into_parts(self) -> (Buffer, Option<(u16, u16)>) {
        (self.buffer, self.cursor)
    }
}
