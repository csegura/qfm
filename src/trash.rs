//! The trash of the freedesktop.org specification, which desktops and `gio trash` also use.
//! An item goes to the trash on its own drive, so that nothing has to be copied.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::{dirs, text};

const NAME_TRIES: usize = 10_000;

struct Trash {
    root: PathBuf,
    /// Paths in this trash are relative to this folder. `None` for the trash in the home folder.
    top: Option<PathBuf>,
}

pub fn put(path: &Path) -> io::Result<()> {
    put_in(path, home_trash().as_deref())
}

fn put_in(path: &Path, home: Option<&Path>) -> io::Result<()> {
    let trash = Trash::find(path, home)?;
    if path.starts_with(&trash.root) {
        return Err(io::Error::other("is already in the trash"));
    }
    if trash.root.starts_with(path) {
        return Err(io::Error::other("contains the trash"));
    }
    trash.prepare()?;
    trash.receive(path)
}

fn home_trash() -> Option<PathBuf> {
    dirs::base("XDG_DATA_HOME", ".local/share").map(|data| data.join("Trash"))
}

impl Trash {
    fn find(path: &Path, home: Option<&Path>) -> io::Result<Self> {
        let parent = path.parent().ok_or(ErrorKind::InvalidInput)?;
        let drive = fs::metadata(parent)?.dev();
        if let Some(home) = home
            && home
                .ancestors()
                .find_map(|p| fs::metadata(p).ok())
                .map(|m| m.dev())
                == Some(drive)
        {
            return Ok(Self {
                root: home.to_owned(),
                top: None,
            });
        }
        let top = parent
            .ancestors()
            .take_while(|p| fs::metadata(p).is_ok_and(|m| m.dev() == drive))
            .last()
            .unwrap_or(parent);
        Ok(Self {
            root: top.join(format!(".Trash-{}", user())),
            top: Some(top.to_owned()),
        })
    }

    fn prepare(&self) -> io::Result<()> {
        let context = |e: io::Error| {
            io::Error::new(
                e.kind(),
                format!("no trash at {}: {e}", self.root.display()),
            )
        };
        for name in ["files", "info"] {
            DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(self.root.join(name))
                .map_err(context)?;
        }
        // On a shared drive, another user could have put a link here.
        let meta = fs::symlink_metadata(&self.root).map_err(context)?;
        if self.top.is_some() && (!meta.is_dir() || meta.uid() != user()) {
            return Err(context(io::Error::other("it belongs to another user")));
        }
        Ok(())
    }

    fn receive(&self, path: &Path) -> io::Result<()> {
        let name = path.file_name().ok_or(ErrorKind::InvalidInput)?;
        let original = self
            .top
            .as_ref()
            .and_then(|top| path.strip_prefix(top).ok())
            .unwrap_or(path);
        let note = format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            encoded(original),
            text::iso_date(SystemTime::now())
        );
        for n in 1..=NAME_TRIES {
            let mut stored = name.to_owned();
            if n > 1 {
                stored.push(format!(".{n}"));
            }
            let mut info_name = stored.clone();
            info_name.push(".trashinfo");
            let info = self.root.join("info").join(info_name);
            // The information file reserves the name, so it comes first.
            let mut file = match OpenOptions::new().write(true).create_new(true).open(&info) {
                Ok(file) => file,
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            };
            let result = file
                .write_all(note.as_bytes())
                .and_then(|()| crate::ops::rename_new(path, &self.root.join("files").join(stored)));
            let Err(error) = result else {
                return Ok(());
            };
            fs::remove_file(&info)?;
            if error.kind() != ErrorKind::AlreadyExists {
                return Err(error);
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }
}

fn user() -> u32 {
    // SAFETY: getuid has no arguments and cannot fail.
    unsafe { libc::getuid() }
}

fn encoded(path: &Path) -> String {
    path.as_os_str()
        .as_bytes()
        .iter()
        .map(|&b| match b {
            b'/' | b'-' | b'_' | b'.' | b'~' => char::from(b).to_string(),
            _ if b.is_ascii_alphanumeric() => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_keep_their_origin_and_equal_names_do_not_collide() {
        let tmp = tempfile::tempdir().unwrap();
        let trash = tmp.path().join("data/Trash");
        let path = tmp.path().join("a ñ.txt");
        for content in ["one", "two"] {
            fs::write(&path, content).unwrap();
            put_in(&path, Some(&trash)).unwrap();
            assert!(!path.exists());
        }
        let stored = |name: &str| fs::read_to_string(trash.join(name)).unwrap();
        assert_eq!(stored("files/a ñ.txt"), "one");
        assert_eq!(stored("files/a ñ.txt.2"), "two");
        let note = stored("info/a ñ.txt.2.trashinfo");
        assert!(note.contains("/a%20%C3%B1.txt\nDeletionDate=2"), "{note}");
    }

    #[test]
    fn the_trash_itself_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let trash = tmp.path().join("data/Trash");
        fs::create_dir_all(trash.join("files")).unwrap();
        fs::write(trash.join("files/x"), "").unwrap();
        assert!(put_in(&trash.join("files/x"), Some(&trash)).is_err());
        assert!(put_in(&tmp.path().join("data"), Some(&trash)).is_err());
        assert!(trash.join("files/x").exists());
    }

    #[test]
    fn a_missing_item_leaves_no_note() {
        let tmp = tempfile::tempdir().unwrap();
        let trash = tmp.path().join("Trash");
        assert!(put_in(&tmp.path().join("gone"), Some(&trash)).is_err());
        assert_eq!(fs::read_dir(trash.join("info")).unwrap().count(), 0);
    }
}
