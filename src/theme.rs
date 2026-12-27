//! The fixed colors. They use the 256-color cube, which terminal themes do not remap.

use std::time::{Duration, SystemTime};

use ratatui::style::Color;

pub const BAR: Color = Color::Indexed(236);
pub const BAR_TEXT: Color = Color::Indexed(252);
pub const SEGMENT: Color = Color::Indexed(239);
pub const CURSOR: Color = Color::Indexed(24);
pub const CURSOR_TEXT: Color = Color::Indexed(231);
pub const ACCENT: Color = Color::Indexed(75);
pub const MARKED: Color = Color::Indexed(220);
pub const MATCH: Color = Color::Indexed(214);
pub const DIM: Color = Color::Indexed(244);
pub const POPUP: Color = Color::Indexed(235);

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Bytes are dim, and each larger unit is warmer.
pub fn size(bytes: u64) -> Color {
    Color::Indexed(match bytes {
        0..0x400 => 244,
        0x400..0x10_0000 => 108,
        0x10_0000..0x4000_0000 => 179,
        _ => 209,
    })
}

/// The newer, the brighter. A date in the future counts as new.
pub fn age(modified: Option<SystemTime>) -> Color {
    let Some(modified) = modified else {
        return DIM;
    };
    let age = modified.elapsed().unwrap_or_default();
    Color::Indexed(match age {
        _ if age < DAY => 117,
        _ if age < 7 * DAY => 110,
        _ if age < 30 * DAY => 67,
        _ => 244,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_change_with_unit_and_age() {
        let sizes = [1023, 1024, 1 << 20, 1 << 30].map(size);
        assert!(sizes.windows(2).all(|pair| pair[0] != pair[1]));
        let ages = [0, 2, 10, 100].map(|days| age(Some(SystemTime::now() - days * DAY)));
        assert!(ages.windows(2).all(|pair| pair[0] != pair[1]));
        assert_eq!(age(Some(SystemTime::now() + DAY)), ages[0]);
    }
}
