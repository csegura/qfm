//! Adds up the size of everything in a folder.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use walkdir::WalkDir;

use crate::text;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Total {
    pub bytes: u64,
    /// Items that could not be read, so the real size is larger.
    pub unreadable: usize,
}

impl Total {
    pub fn label(self) -> String {
        let more = if self.unreadable > 0 { ">" } else { "" };
        format!("{more}{}", text::size(self.bytes))
    }
}

pub fn total(dir: &Path, cancel: &AtomicBool) -> Total {
    let mut total = Total::default();
    let mut linked = HashSet::new();
    for item in WalkDir::new(dir) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let meta = item
            .map_err(std::io::Error::from)
            .and_then(|item| fs::symlink_metadata(item.path()));
        match meta {
            // A file with several names is counted once.
            Ok(meta) if meta.is_file() => {
                if meta.nlink() == 1 || linked.insert((meta.dev(), meta.ino())) {
                    total.bytes += meta.len();
                }
            }
            Ok(_) => {}
            Err(_) => total.unreadable += 1,
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_deep_files_and_hard_links_once() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("deep")).unwrap();
        fs::write(tmp.path().join("deep/a"), "12345").unwrap();
        fs::write(tmp.path().join("b"), "123").unwrap();
        fs::hard_link(tmp.path().join("b"), tmp.path().join("c")).unwrap();
        let total = total(tmp.path(), &AtomicBool::new(false));
        assert_eq!((total.bytes, total.unreadable), (8, 0));
    }
}
