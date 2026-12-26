//! File name colors from `LS_COLORS`, the same as `ls` uses.

use lscolors::{Color as LsColor, LsColors};
use ratatui::style::{Color, Modifier, Style};

use crate::listing::Entry;

pub struct Colors(LsColors);

impl Colors {
    pub fn from_env() -> Self {
        Self(LsColors::from_env().unwrap_or_default())
    }

    pub fn style(&self, entry: &Entry) -> Style {
        let found = self
            .0
            .style_for_path_with_metadata(&entry.path, entry.link_meta.as_ref());
        let Some(found) = found else {
            return Style::new();
        };
        let mut style = Style::new();
        // Backgrounds are left out: they make blocks in the list. A black or missing text
        // color was made for that background, which then gives the color.
        style.fg = match (found.foreground, found.background) {
            (None | Some(LsColor::Black), Some(background)) => Some(color(background)),
            (foreground, _) => foreground.map(color),
        };
        let font = &found.font_style;
        for (on, modifier) in [
            (font.bold, Modifier::BOLD),
            (font.dimmed, Modifier::DIM),
            (font.italic, Modifier::ITALIC),
            (font.underline, Modifier::UNDERLINED),
            (font.reverse, Modifier::REVERSED),
            (font.strikethrough, Modifier::CROSSED_OUT),
            (font.hidden, Modifier::HIDDEN),
            (font.slow_blink, Modifier::SLOW_BLINK),
            (font.rapid_blink, Modifier::RAPID_BLINK),
        ] {
            if on {
                style = style.add_modifier(modifier);
            }
        }
        style
    }
}

fn color(color: LsColor) -> Color {
    match color {
        LsColor::Black => Color::Black,
        LsColor::Red => Color::Red,
        LsColor::Green => Color::Green,
        LsColor::Yellow => Color::Yellow,
        LsColor::Blue => Color::Blue,
        LsColor::Magenta => Color::Magenta,
        LsColor::Cyan => Color::Cyan,
        LsColor::White => Color::Gray,
        LsColor::BrightBlack => Color::DarkGray,
        LsColor::BrightRed => Color::LightRed,
        LsColor::BrightGreen => Color::LightGreen,
        LsColor::BrightYellow => Color::LightYellow,
        LsColor::BrightBlue => Color::LightBlue,
        LsColor::BrightMagenta => Color::LightMagenta,
        LsColor::BrightCyan => Color::LightCyan,
        LsColor::BrightWhite => Color::White,
        LsColor::Fixed(index) => Color::Indexed(index),
        LsColor::RGB(r, g, b) => Color::Rgb(r, g, b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_rules_for_folders_and_extensions() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("d")).unwrap();
        std::fs::write(tmp.path().join("a.rs"), "").unwrap();
        let colors = Colors(LsColors::from_string("di=34:*.rs=38;5;208"));
        let style = |name: &str| colors.style(&Entry::new(tmp.path(), tmp.path().join(name)));
        assert_eq!(style("d").fg, Some(Color::Blue));
        assert_eq!(style("a.rs").fg, Some(Color::Indexed(208)));
        let colors = Colors(LsColors::from_string("di=30;42"));
        let folder = colors.style(&Entry::new(tmp.path(), tmp.path().join("d")));
        assert_eq!((folder.fg, folder.bg), (Some(Color::Green), None));
    }
}
