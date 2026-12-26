use std::time::SystemTime;

use chrono::{DateTime, Datelike, Local};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Replaces control and text-direction characters, which can disguise a file name.
pub fn sanitize(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' => '?',
            c if c.is_control() => '?',
            c => c,
        })
        .collect()
}

/// Cuts or pads `text` to exactly `width` terminal cells.
pub fn fit(text: &str, width: usize) -> String {
    if text.width() <= width {
        return format!("{text}{}", " ".repeat(width - text.width()));
    }
    let mut out = String::new();
    let mut used = 0;
    for grapheme in text.graphemes(true) {
        if used + grapheme.width() >= width {
            break;
        }
        used += grapheme.width();
        out.push_str(grapheme);
    }
    if width > 0 {
        out.push('…');
        used += 1;
    }
    out.push_str(&" ".repeat(width - used));
    out
}

pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["K", "M", "G", "T"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

pub fn date(time: Option<SystemTime>) -> String {
    time.map_or_else(String::new, |time| {
        DateTime::<Local>::from(time)
            .format("%Y-%m-%d %H:%M")
            .to_string()
    })
}

/// Like `ls`: month, day and time for this year, else the full day.
pub fn short_date(time: Option<SystemTime>) -> String {
    time.map_or_else(String::new, |time| {
        let time = DateTime::<Local>::from(time);
        let format = if time.year() == Local::now().year() {
            "%m-%d %H:%M"
        } else {
            "%Y-%m-%d"
        };
        time.format(format).to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_uses_terminal_cells() {
        for text in ["abc", "漢字漢字漢字", "❤️❤️❤️❤️", "👩‍👩‍👧 family"]
        {
            for width in 0..12 {
                assert_eq!(fit(text, width).width(), width, "{text} at {width}");
            }
        }
    }

    #[test]
    fn sanitize_removes_escapes_and_direction_overrides() {
        assert_eq!(sanitize("a\x1b[31m\u{202E}b"), "a?[31m?b");
    }

    #[test]
    fn size_is_short() {
        assert_eq!(size(999), "999 B");
        assert_eq!(size(1536), "1.5 K");
    }
}
