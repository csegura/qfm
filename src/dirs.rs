//! The folders of the XDG specification.

use std::path::PathBuf;

/// The folder in `variable`, or else `fallback` in the home folder.
pub fn base(variable: &str, fallback: &str) -> Option<PathBuf> {
    let absolute = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    absolute(variable).or_else(|| absolute("HOME").map(|home| home.join(fallback)))
}
