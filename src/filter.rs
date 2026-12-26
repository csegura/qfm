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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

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
