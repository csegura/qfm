//! What qfm remembers between sessions: sort, hidden files, preview and cursor positions.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::dirs;
use crate::listing::{Show, Sort};

const FOLDERS: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub sort: Sort,
    pub show: Show,
    pub preview: bool,
    /// Folder and the name under the cursor, the newest last.
    cursors: Vec<(String, String)>,
    /// Folders whose cursor changed in this session. Only these are saved.
    changed: BTreeSet<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            sort: Sort::Name,
            show: Show::Hidden,
            preview: true,
            cursors: Vec::new(),
            changed: BTreeSet::new(),
        }
    }
}

pub fn file() -> Option<PathBuf> {
    dirs::base("XDG_STATE_HOME", ".local/state").map(|dir| dir.join("qfm/state"))
}

impl State {
    /// A file that does not exist yet gives the defaults.
    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => Ok(Self::parse(&text)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// Keeps the cursor positions that another qfm saved in the meantime.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut merged = Self::load(path)?;
        for (dir, name) in self
            .cursors
            .iter()
            .filter(|(dir, _)| self.changed.contains(dir))
        {
            merged.put(dir.clone(), name.clone());
        }
        let state = Self {
            cursors: merged.cursors,
            ..self.clone()
        };
        let dir = path.parent().ok_or(ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let part = path.with_extension(std::process::id().to_string());
        fs::write(&part, state.to_text())?;
        fs::rename(&part, path)
    }

    pub fn cursor(&self, dir: &Path) -> Option<PathBuf> {
        let key = dir.to_str()?;
        let (_, name) = self.cursors.iter().rfind(|(d, _)| d == key)?;
        Some(dir.join(name))
    }

    /// Names that do not fit in a line of the file are not remembered.
    pub fn remember(&mut self, dir: &Path, name: &str) {
        let usable = |text: &str| !text.contains(['\t', '\n']);
        if let Some(dir) = dir.to_str().filter(|dir| usable(dir) && usable(name)) {
            self.changed.insert(dir.to_owned());
            self.put(dir.to_owned(), name.to_owned());
        }
    }

    fn put(&mut self, dir: String, name: String) {
        self.cursors.retain(|(d, _)| *d != dir);
        self.cursors.push((dir, name));
        let extra = self.cursors.len().saturating_sub(FOLDERS);
        self.cursors.drain(..extra);
    }

    fn parse(text: &str) -> Self {
        let mut state = Self::default();
        for line in text.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            match fields[..] {
                ["sort", value] => state.sort = Sort::from_label(value).unwrap_or(state.sort),
                ["show", value] => state.show = Show::from_label(value).unwrap_or(state.show),
                ["preview", value] => state.preview = value != "off",
                ["cursor", dir, name] => state.put(dir.to_owned(), name.to_owned()),
                _ => {}
            }
        }
        state
    }

    fn to_text(&self) -> String {
        let preview = if self.preview { "on" } else { "off" };
        let mut text = format!(
            "sort\t{}\nshow\t{}\npreview\t{preview}\n",
            self.sort.label(),
            self.show.label()
        );
        for (dir, name) in &self.cursors {
            text.push_str(&format!("cursor\t{dir}\t{name}\n"));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_merges_and_loads() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("qfm/state");
        let mut other = State::default();
        other.remember(Path::new("/other"), "kept");
        other.save(&file).unwrap();
        let mut state = State {
            sort: Sort::Date,
            show: Show::NoHidden,
            preview: false,
            ..State::default()
        };
        state.remember(Path::new("/dir"), "old");
        state.remember(Path::new("/dir"), "a b");
        state.remember(Path::new("/dir"), "not\nthis");
        state.save(&file).unwrap();

        let loaded = State::load(&file).unwrap();
        assert_eq!(loaded.sort, Sort::Date);
        assert_eq!((loaded.show, loaded.preview), (Show::NoHidden, false));
        assert_eq!(loaded.cursor(Path::new("/dir")), Some("/dir/a b".into()));
        assert_eq!(
            loaded.cursor(Path::new("/other")),
            Some("/other/kept".into())
        );
    }

    #[test]
    fn a_newer_position_from_another_session_stays() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("state");
        let dir = Path::new("/x");
        let mut first = State::default();
        first.remember(dir, "old");
        first.save(&file).unwrap();
        let (idle, mut busy) = (State::load(&file).unwrap(), State::load(&file).unwrap());
        busy.remember(dir, "new");
        busy.save(&file).unwrap();
        idle.save(&file).unwrap();
        assert_eq!(
            State::load(&file).unwrap().cursor(dir),
            Some("/x/new".into())
        );
    }

    #[test]
    fn a_damaged_file_gives_the_defaults() {
        assert_eq!(
            State::parse("sort\tcolor\nnoise\n\t\t\t\n"),
            State::default()
        );
    }
}
