//! The fixed colors. They use the 256-color cube, which terminal themes do not remap.

use ratatui::style::Color;

pub const BAR: Color = Color::Indexed(236);
pub const BAR_TEXT: Color = Color::Indexed(252);
pub const SEGMENT: Color = Color::Indexed(239);
pub const CURSOR: Color = Color::Indexed(24);
pub const CURSOR_TEXT: Color = Color::Indexed(231);
pub const ACCENT: Color = Color::Indexed(75);
pub const MARKED: Color = Color::Indexed(220);
pub const DIM: Color = Color::Indexed(244);
pub const POPUP: Color = Color::Indexed(235);
