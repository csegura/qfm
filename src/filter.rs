use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::listing::Entry;

/// Returns the indexes of the matching entries, best match first.
pub fn fuzzy(query: &str, entries: &[Entry]) -> Vec<usize> {
    if query.is_empty() {
        return (0..entries.len()).collect();
    }
    let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let mut buffer = Vec::new();
    let mut scored: Vec<(u32, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let haystack = Utf32Str::new(&entry.name, &mut buffer);
            pattern
                .score(haystack, &mut matcher)
                .map(|score| (score, index))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, index)| index).collect()
}

/// Finds which letters of a name matched, to show them on screen.
pub struct Highlighter {
    matcher: Matcher,
    pattern: Pattern,
}

impl Highlighter {
    pub fn new(query: &str) -> Self {
        Self {
            matcher: Matcher::new(Config::DEFAULT.match_paths()),
            pattern: Pattern::parse(query, CaseMatching::Smart, Normalization::Smart),
        }
    }

    /// Positions in `name`, counted in graphemes.
    pub fn positions(&mut self, name: &str) -> Vec<u32> {
        let mut buffer = Vec::new();
        let mut found = Vec::new();
        let name = Utf32Str::new(name, &mut buffer);
        self.pattern.indices(name, &mut self.matcher, &mut found);
        found.sort_unstable();
        found.dedup();
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_dollar_sign_selects_by_the_end_of_the_name() {
        let root = Path::new("/r");
        let entries: Vec<Entry> = ["app.log", "notes.long-page.txt", "photo.large_original.png"]
            .iter()
            .map(|n| Entry::new(root, root.join(n)))
            .collect();
        assert_eq!(fuzzy(".log", &entries).len(), 3);
        assert_eq!(fuzzy(".log$", &entries), [0]);
    }

    #[test]
    fn positions_count_graphemes() {
        assert_eq!(Highlighter::new("mrs").positions("main.rs"), [0, 5, 6]);
        assert_eq!(Highlighter::new("ab").positions("👩‍👩‍👧ab"), [1, 2]);
        assert!(Highlighter::new("").positions("main.rs").is_empty());
    }

    #[test]
    fn matches_scattered_letters_and_drops_the_rest() {
        let root = Path::new("/r");
        let entries: Vec<Entry> = ["readme.md", "main.rs", "Makefile"]
            .iter()
            .map(|n| Entry::new(root, root.join(n)))
            .collect();
        assert_eq!(fuzzy("mnrs", &entries), [1]);
        assert_eq!(fuzzy("", &entries), [0, 1, 2]);
        assert!(fuzzy("qqq", &entries).is_empty());
    }
}
