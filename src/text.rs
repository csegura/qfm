use std::time::SystemTime;

use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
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

/// Cuts the start, because the end of a path says more. Also returns how many letters are gone.
pub fn keep_end(text: &str, width: usize) -> (String, usize) {
    if text.width() <= width {
        return (text.to_owned(), 0);
    }
    let graphemes: Vec<&str> = text.graphemes(true).collect();
    let mut used = 1;
    let mut start = graphemes.len();
    while start > 0 && used + graphemes[start - 1].width() <= width {
        start -= 1;
        used += graphemes[start].width();
    }
    (format!("…{}", graphemes[start..].concat()), start)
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

/// `None` for a date outside the years that can be shown.
fn local(time: SystemTime) -> Option<ZonedDateTime> {
    let time = Timestamp::try_from(time).ok()?;
    Some(time.to_zoned_datetime(TimeZone::system()))
}

pub fn date(time: Option<SystemTime>) -> String {
    time.and_then(local).map_or_else(String::new, |time| {
        time.strftime("%Y-%m-%d %H:%M").to_string()
    })
}

pub fn iso_date(time: SystemTime) -> String {
    local(time).map_or_else(String::new, |time| {
        time.strftime("%Y-%m-%dT%H:%M:%S").to_string()
    })
}

/// Like `ls`: month, day and time for this year, else the full day.
pub fn short_date(time: Option<SystemTime>) -> String {
    time.and_then(local).map_or_else(String::new, |time| {
        let this_year = local(SystemTime::now()).map(|now| now.year());
        let format = if this_year == Some(time.year()) {
            "%m-%d %H:%M"
        } else {
            "%Y-%m-%d"
        };
        time.strftime(format).to_string()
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
    fn keep_end_shows_the_end_of_a_path() {
        assert_eq!(keep_end("/a/b/end", 5), ("…/end".into(), 4));
        assert_eq!(keep_end("/a", 5), ("/a".into(), 0));
        for width in 1..12 {
            assert!(keep_end("/漢字/👩‍👩‍👧/x", width).0.width() <= width);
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
