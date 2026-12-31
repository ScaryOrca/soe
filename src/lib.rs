//! soe (ScaryOrca's Editor) - a modal terminal editor with Helix keybindings.

pub mod buffer;
pub mod document;
pub mod editor;
pub mod motions;
pub mod picker;
pub mod render;
pub mod screen;
pub mod theme;

pub use editor::{Editor, Mode};
