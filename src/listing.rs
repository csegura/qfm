use std::cmp::Reverse;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use walkdir::WalkDir;

pub const WALK_LIMIT: usize = 50_000;
const WALK_BATCH: usize = 500;

#[derive(Clone, Debug)]
pub struct Entry {
    /// Path relative to the current folder, for display and filtering.
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// The type, size and date could not be read.
    pub unknown: bool,
    /// Data of the entry itself, not of a link target. Used for colors.
    pub link_meta: Option<fs::Metadata>,
}

impl Entry {
    pub fn new(root: &Path, path: PathBuf) -> Self {
        let link = fs::symlink_metadata(&path).ok();
        // A broken link has no target, so it keeps the data of the link itself.
        let meta = fs::metadata(&path).ok().or_else(|| link.clone());
        Self {
            unknown: meta.is_none(),
            link_meta: link,
            name: path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned(),
            is_dir: meta.as_ref().is_some_and(fs::Metadata::is_dir),
            size: meta.as_ref().map_or(0, fs::Metadata::len),
            modified: meta.and_then(|m| m.modified().ok()),
            path,
        }
    }

    /// Whether both look the same on screen.
    pub fn is_unchanged(&self, other: &Self) -> bool {
        let shown = |e: &Self| (e.is_dir, e.size, e.modified, e.unknown);
        let mode = |e: &Self| e.link_meta.as_ref().map(MetadataExt::mode);
        self.path == other.path && shown(self) == shown(other) && mode(self) == mode(other)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Name,
    Size,
    Date,
}

impl Sort {
    pub fn next(self) -> Self {
        match self {
            Self::Name => Self::Size,
            Self::Size => Self::Date,
            Self::Date => Self::Name,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Size => "size",
            Self::Date => "date",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        [Self::Name, Self::Size, Self::Date]
            .into_iter()
            .find(|sort| sort.label() == label)
    }

    /// Folders come first. Size and date put the largest and newest on top.
    pub fn apply(self, entries: &mut [Entry]) {
        let name = |e: &Entry| e.name.to_lowercase();
        match self {
            Self::Name => entries.sort_by_cached_key(|e| (!e.is_dir, name(e))),
            Self::Size => entries.sort_by_cached_key(|e| (!e.is_dir, Reverse(e.size), name(e))),
            Self::Date => entries.sort_by_cached_key(|e| (!e.is_dir, Reverse(e.modified), name(e))),
        }
    }
}

/// Which hidden items are listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    /// All hidden items, except `.git`.
    Hidden,
    NoHidden,
    All,
}

impl Show {
    pub fn next(self) -> Self {
        match self {
            Self::Hidden => Self::NoHidden,
            Self::NoHidden => Self::All,
            Self::All => Self::Hidden,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Hidden => "hidden",
            Self::NoHidden => "no hidden",
            Self::All => "with .git",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        [Self::Hidden, Self::NoHidden, Self::All]
            .into_iter()
            .find(|show| show.label() == label)
    }

    pub fn hidden(self) -> bool {
        self != Self::NoHidden
    }

    fn accepts(self, name: &OsStr) -> bool {
        self == Self::All || (name != ".git" && (self.hidden() || !is_hidden(name)))
    }
}

/// Drops the paths that are inside another one, so that nothing is done twice.
pub fn outermost(paths: &[PathBuf]) -> Vec<&PathBuf> {
    let mut sorted: Vec<&PathBuf> = paths.iter().collect();
    sorted.sort();
    sorted.dedup_by(|inner, outer| inner.starts_with(outer));
    sorted
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dirs,
    Files,
}

pub struct Folder {
    pub entries: Vec<Entry>,
    pub unreadable: usize,
}

pub fn read_folder(dir: &Path, show: Show) -> io::Result<Folder> {
    let mut entries = Vec::new();
    let mut unreadable = 0;
    for item in fs::read_dir(dir)? {
        match item {
            Ok(item) if show.accepts(&item.file_name()) => {
                let entry = Entry::new(dir, item.path());
                unreadable += usize::from(entry.unknown);
                entries.push(entry);
            }
            Ok(_) => {}
            Err(_) => unreadable += 1,
        }
    }
    Ok(Folder {
        entries,
        unreadable,
    })
}

#[derive(Default)]
pub struct WalkSummary {
    pub unreadable: usize,
    pub truncated: bool,
}

pub fn walk(
    root: &Path,
    kind: Kind,
    hidden: bool,
    cancel: &AtomicBool,
    mut emit: impl FnMut(Vec<Entry>),
) -> WalkSummary {
    let mut summary = WalkSummary::default();
    let mut batch = Vec::new();
    let mut count = 0;
    let items = WalkDir::new(root)
        .min_depth(1)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| e.file_name() != ".git" && (hidden || !is_hidden(e.file_name())));
    for item in items {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(item) = item else {
            summary.unreadable += 1;
            continue;
        };
        let is_dir = item.file_type().is_dir() || (item.path_is_symlink() && item.path().is_dir());
        let wanted = match kind {
            Kind::Dirs => is_dir,
            Kind::Files => !is_dir,
        };
        if !wanted {
            continue;
        }
        if count == WALK_LIMIT {
            summary.truncated = true;
            break;
        }
        count += 1;
        let entry = Entry::new(root, item.into_path());
        summary.unreadable += usize::from(entry.unknown);
        batch.push(entry);
        if batch.len() == WALK_BATCH {
            emit(std::mem::take(&mut batch));
        }
    }
    emit(batch);
    summary
}

fn is_hidden(name: &OsStr) -> bool {
    name.as_encoded_bytes().starts_with(b".")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("zdir")).unwrap();
        fs::write(tmp.path().join("big"), "123456").unwrap();
        fs::write(tmp.path().join("Alpha"), "1").unwrap();
        fs::write(tmp.path().join(".hidden"), "").unwrap();
        fs::write(tmp.path().join("zdir/inner"), "").unwrap();
        tmp
    }

    fn names(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn hidden_files_are_optional() {
        let tmp = tree();
        fs::create_dir(tmp.path().join(".git")).unwrap();
        for (show, count) in [(Show::Hidden, 4), (Show::NoHidden, 3), (Show::All, 5)] {
            assert_eq!(read_folder(tmp.path(), show).unwrap().entries.len(), count);
        }
    }

    #[test]
    fn sorts_folders_first() {
        let tmp = tree();
        let mut entries = read_folder(tmp.path(), Show::NoHidden).unwrap().entries;
        Sort::Name.apply(&mut entries);
        assert_eq!(names(&entries), ["zdir", "Alpha", "big"]);
        Sort::Size.apply(&mut entries);
        assert_eq!(names(&entries), ["zdir", "big", "Alpha"]);
    }

    #[test]
    fn walk_returns_relative_paths_of_one_kind() {
        let tmp = tree();
        let mut found = Vec::new();
        walk(
            tmp.path(),
            Kind::Files,
            false,
            &AtomicBool::new(false),
            |b| found.extend(b),
        );
        assert_eq!(names(&found), ["Alpha", "big", "zdir/inner"]);
    }

    #[test]
    fn linked_folders_are_folders() {
        let tmp = tree();
        std::os::unix::fs::symlink("zdir", tmp.path().join("link")).unwrap();
        let mut found = Vec::new();
        walk(
            tmp.path(),
            Kind::Dirs,
            false,
            &AtomicBool::new(false),
            |b| found.extend(b),
        );
        assert_eq!(names(&found), ["link", "zdir"]);
    }

    #[test]
    fn missing_folder_is_an_error() {
        assert!(read_folder(Path::new("/no/such/folder"), Show::All).is_err());
    }
}
