//! Creates, renames, copies, moves and trashes items. Nothing here replaces an existing item.

use std::ffi::{CString, OsString};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::listing::outermost;
use crate::trash;

const CHUNK: usize = 1024 * 1024;
const NAME_TRIES: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Copy,
    Move,
    Trash,
}

impl Task {
    pub fn working(self) -> &'static str {
        match self {
            Self::Copy => "Copying",
            Self::Move => "Moving",
            Self::Trash => "Moving to the trash",
        }
    }

    fn finished(self) -> &'static str {
        match self {
            Self::Copy => "Copied",
            Self::Move => "Moved",
            Self::Trash => "Moved to the trash:",
        }
    }
}

pub struct Report {
    task: Task,
    done: usize,
    failed: usize,
    first_error: Option<String>,
    cancelled: bool,
    /// Items that were copied to another drive, with the original now in the trash.
    originals_in_trash: usize,
    /// The last item that was put in the folder.
    pub last: Option<PathBuf>,
}

impl Report {
    pub fn is_clean(&self) -> bool {
        self.failed == 0 && !self.cancelled
    }

    pub fn is_trash(&self) -> bool {
        self.task == Task::Trash
    }

    pub fn summary(&self) -> String {
        let mut text = format!("{} {} items", self.task.finished(), self.done);
        if self.originals_in_trash > 0 {
            text.push_str(" to another drive; the originals are in the trash");
        }
        if self.cancelled {
            text.push_str(", then cancelled");
        }
        if let Some(error) = &self.first_error {
            text.push_str(&format!(", failed {}: {error}", self.failed));
        }
        text
    }
}

/// Runs `task` on each source. `dir` receives the items; the trash does not use it.
pub fn run(task: Task, sources: &[PathBuf], dir: &Path, cancel: &AtomicBool) -> Report {
    let mut report = Report {
        task,
        done: 0,
        failed: 0,
        first_error: None,
        cancelled: false,
        originals_in_trash: 0,
        last: None,
    };
    for source in outermost(sources) {
        if cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }
        let result = match task {
            Task::Copy => copy_into(source, dir, cancel).map(Some),
            Task::Move => move_into(source, dir, cancel).map(|moved| {
                report.originals_in_trash += usize::from(moved.original_in_trash);
                Some(moved.target)
            }),
            Task::Trash => trash::put(source).map(|()| None),
        };
        match result {
            Ok(target) => {
                report.done += 1;
                report.last = target.or(report.last);
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {
                report.cancelled = true;
                break;
            }
            Err(e) => {
                report.failed += 1;
                report
                    .first_error
                    .get_or_insert_with(|| format!("{}: {e}", source.display()));
            }
        }
    }
    report
}

/// Creates a file, or a folder when `input` ends with `/`.
pub fn create(dir: &Path, input: &str) -> io::Result<PathBuf> {
    let name = input.strip_suffix('/').unwrap_or(input);
    let path = dir.join(checked_name(name)?);
    if input.ends_with('/') {
        fs::create_dir(&path)?;
    } else {
        File::create_new(&path)?;
    }
    Ok(path)
}

pub fn rename(path: &Path, name: &str) -> io::Result<PathBuf> {
    let target = path.with_file_name(checked_name(name)?);
    if target == path {
        return Ok(target);
    }
    match rename_new(path, &target) {
        // On a drive that ignores case, `a` and `A` are the same item.
        Err(e) if e.kind() == ErrorKind::AlreadyExists && is_other_case(path, &target) => {
            fs::rename(path, &target)?;
        }
        result => result?,
    }
    Ok(target)
}

fn checked_name(name: &str) -> io::Result<&str> {
    let wrong = match name {
        "" => "the name is empty",
        "." | ".." => "this name is reserved",
        _ if name.contains(['/', '\0']) => "a name cannot contain /",
        _ => return Ok(name),
    };
    Err(io::Error::new(ErrorKind::InvalidInput, wrong))
}

/// Both names are one item. Two hard links are two items, also when they share the content.
fn is_other_case(a: &Path, b: &Path) -> bool {
    let lower = |path: &Path| path.to_string_lossy().to_lowercase();
    let single = fs::symlink_metadata(a).is_ok_and(|meta| meta.is_dir() || meta.nlink() == 1);
    single && lower(a) == lower(b) && is_same(a, b)
}

fn is_same(a: &Path, b: &Path) -> bool {
    match (fs::symlink_metadata(a), fs::symlink_metadata(b)) {
        (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
        _ => false,
    }
}

/// Renames without replacing an item that has the new name.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    const NO_REPLACE: libc::c_uint = 1;
    let (c_from, c_to) = (
        CString::new(from.as_os_str().as_bytes())?,
        CString::new(to.as_os_str().as_bytes())?,
    );
    // SAFETY: both pointers are valid C strings during the call.
    let result = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            c_from.as_ptr(),
            libc::AT_FDCWD,
            c_to.as_ptr(),
            NO_REPLACE,
        )
    };
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    // Some file systems, such as Windows drives in WSL, do not know the flag.
    if !matches!(
        error.raw_os_error(),
        Some(libc::EINVAL | libc::ENOSYS | libc::EOPNOTSUPP)
    ) {
        return Err(error);
    }
    match fs::symlink_metadata(to) {
        Ok(_) => Err(ErrorKind::AlreadyExists.into()),
        Err(e) if e.kind() == ErrorKind::NotFound => fs::rename(from, to),
        Err(e) => Err(e),
    }
}

fn copy_into(source: &Path, dir: &Path, cancel: &AtomicBool) -> io::Result<PathBuf> {
    refuse_inside_itself(source, dir)?;
    let part = copy_to_part(source, dir, cancel)?;
    let result = (0..NAME_TRIES)
        .map(|n| dir.join(numbered(source, n)))
        .find_map(|target| match rename_new(&part, &target) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => None,
            result => Some(result.map(|()| target)),
        })
        .unwrap_or_else(|| Err(ErrorKind::AlreadyExists.into()));
    clean_up(&part, result)
}

struct Moved {
    target: PathBuf,
    original_in_trash: bool,
}

fn move_into(source: &Path, dir: &Path, cancel: &AtomicBool) -> io::Result<Moved> {
    if source.parent() == Some(dir) {
        return Err(io::Error::other("is already in this folder"));
    }
    refuse_inside_itself(source, dir)?;
    let target = dir.join(source.file_name().ok_or(ErrorKind::InvalidInput)?);
    match rename_new(source, &target) {
        Err(e) if e.kind() == ErrorKind::CrossesDevices => {}
        result => {
            return result.map(|()| Moved {
                target,
                original_in_trash: false,
            });
        }
    }
    // Another drive. The original goes to the trash and is not deleted, because it can have
    // files that came during the copy, or attributes that the other drive cannot keep.
    if fs::symlink_metadata(&target).is_ok() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    let part = copy_to_part(source, dir, cancel)?;
    let placed = rename_new(&part, &target);
    clean_up(&part, placed)?;
    trash::put(source)
        .map_err(|e| io::Error::other(format!("copied, but the original is still there: {e}")))?;
    Ok(Moved {
        target,
        original_in_trash: true,
    })
}

fn refuse_inside_itself(source: &Path, dir: &Path) -> io::Result<()> {
    if dir.ancestors().any(|folder| is_same(folder, source)) {
        return Err(io::Error::other("a folder cannot go into itself"));
    }
    Ok(())
}

/// Copies to a temporary name in `dir`, so that an incomplete copy never has the final name.
fn copy_to_part(source: &Path, dir: &Path, cancel: &AtomicBool) -> io::Result<PathBuf> {
    let part = dir.join(format!(".qfm-part-{}", std::process::id()));
    if fs::symlink_metadata(&part).is_ok() {
        return Err(io::Error::other(format!(
            "{} is in the way",
            part.display()
        )));
    }
    let result = copy_item(source, &part, cancel);
    clean_up(&part, result)?;
    Ok(part)
}

/// Removes the incomplete copy after a failure.
fn clean_up<T>(part: &Path, result: io::Result<T>) -> io::Result<T> {
    let Err(error) = result else {
        return result;
    };
    match remove(part) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(io::Error::other(format!(
            "{error}; {} was left: {e}",
            part.display()
        ))),
        _ => Err(error),
    }
}

fn remove(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// `a.txt`, then `a (2).txt`, `a (3).txt` and so on.
fn numbered(source: &Path, tries: usize) -> OsString {
    let name = source.file_name().unwrap_or_default();
    if tries == 0 {
        return name.to_owned();
    }
    let (stem, extension) = if source.is_dir() {
        (name, None)
    } else {
        (source.file_stem().unwrap_or(name), source.extension())
    };
    let mut numbered = stem.to_owned();
    numbered.push(format!(" ({})", tries + 1));
    if let Some(extension) = extension {
        numbered.push(".");
        numbered.push(extension);
    }
    numbered
}

fn copy_item(from: &Path, to: &Path, cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(ErrorKind::Interrupted.into());
    }
    let named = |e: io::Error| match e.kind() {
        ErrorKind::Interrupted => e,
        kind => io::Error::new(kind, format!("{}: {e}", from.display())),
    };
    let meta = fs::symlink_metadata(from).map_err(named)?;
    let kind = meta.file_type();
    if kind.is_symlink() {
        return fs::read_link(from)
            .and_then(|target| symlink(target, to))
            .map_err(named);
    }
    // A private item stays private while it is copied.
    let copy = if kind.is_dir() {
        DirBuilder::new().mode(0o700).create(to).map_err(named)?;
        for item in fs::read_dir(from).map_err(named)? {
            let item = item.map_err(named)?;
            copy_item(&item.path(), &to.join(item.file_name()), cancel)?;
        }
        File::open(to).map_err(named)?
    } else if kind.is_file() {
        copy_bytes(from, to, cancel).map_err(named)?
    } else {
        return Err(named(io::Error::other("is a special file")));
    };
    let mode = PermissionsExt::from_mode(meta.permissions().mode() & 0o777);
    meta.modified()
        .and_then(|time| copy.set_modified(time))
        .and_then(|()| copy.set_permissions(mode))
        .map_err(named)
}

fn copy_bytes(from: &Path, to: &Path, cancel: &AtomicBool) -> io::Result<File> {
    let mut input = File::open(from)?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(to)?;
    let mut buffer = vec![0; CHUNK];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(ErrorKind::Interrupted.into());
        }
        match input.read(&mut buffer) {
            Ok(0) => return Ok(output),
            Ok(count) => output.write_all(&buffer[..count])?,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("from/deep")).unwrap();
        fs::create_dir(root.join("to")).unwrap();
        fs::write(root.join("from/deep/a.txt"), "new").unwrap();
        fs::write(root.join("a.txt"), "new").unwrap();
        fs::write(root.join("to/a.txt"), "old").unwrap();
        (tmp, root)
    }

    fn go(task: Task, sources: &[PathBuf], dir: &Path) -> Report {
        run(task, sources, dir, &AtomicBool::new(false))
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn nothing_replaces_an_existing_item() {
        let (_tmp, root) = tree();
        let (source, to) = (root.join("a.txt"), root.join("to"));
        assert!(go(Task::Copy, std::slice::from_ref(&source), &to).is_clean());
        assert_eq!(names(&to), ["a (2).txt", "a.txt"]);
        assert_eq!(go(Task::Move, std::slice::from_ref(&source), &to).failed, 1);
        assert_eq!(fs::read_to_string(to.join("a.txt")).unwrap(), "old");
        assert!(source.exists());
        assert!(rename(&source, "to").is_err() && create(&root, "a.txt").is_err());
        assert_eq!(fs::read_to_string(&source).unwrap(), "new");
    }

    #[test]
    fn a_copy_keeps_content_mode_time_and_links() {
        let (_tmp, root) = tree();
        let from = root.join("from");
        symlink("nowhere", from.join("link")).unwrap();
        let file = from.join("deep/a.txt");
        fs::set_permissions(&file, PermissionsExt::from_mode(0o640)).unwrap();
        fs::set_permissions(from.join("deep"), PermissionsExt::from_mode(0o750)).unwrap();
        assert!(go(Task::Copy, &[from], &root.join("to")).is_clean());
        let copy = root.join("to/from/deep/a.txt");
        let (old, new) = (file.metadata().unwrap(), copy.metadata().unwrap());
        assert_eq!(new.permissions().mode() & 0o777, 0o640);
        assert_eq!(new.modified().unwrap(), old.modified().unwrap());
        let folder = root.join("to/from/deep").metadata().unwrap();
        assert_eq!(folder.permissions().mode() & 0o777, 0o750);
        let link = fs::read_link(root.join("to/from/link")).unwrap();
        assert_eq!(link, Path::new("nowhere"));
    }

    #[test]
    fn a_failed_copy_leaves_nothing_behind() {
        let (_tmp, root) = tree();
        let from = root.join("from");
        let _socket = std::os::unix::net::UnixListener::bind(from.join("socket")).unwrap();
        let report = go(Task::Copy, std::slice::from_ref(&from), &root.join("to"));
        assert_eq!((report.done, report.failed), (0, 1));
        assert!(report.summary().contains("special file"));
        assert_eq!(names(&root.join("to")), ["a.txt"]);
        let report = run(Task::Copy, &[from], &root, &AtomicBool::new(true));
        assert!(!report.is_clean());
    }

    #[test]
    fn a_folder_cannot_go_into_itself() {
        let (_tmp, root) = tree();
        let from = [root.join("from")];
        assert_eq!(go(Task::Copy, &from, &root.join("from/deep")).failed, 1);
        assert_eq!(go(Task::Move, &from, &root.join("from")).failed, 1);
        assert!(root.join("from/deep/a.txt").exists());
    }

    #[test]
    fn create_and_rename_check_the_name() {
        let (_tmp, root) = tree();
        assert!(create(&root, "folder/").unwrap().is_dir());
        assert!(create(&root, "file").unwrap().is_file());
        for bad in ["", "/", ".", "..", "a/b"] {
            assert!(create(&root, bad).is_err(), "{bad}");
            assert!(rename(&root.join("file"), bad).is_err(), "{bad}");
        }
        let file = rename(&root.join("file"), "File").unwrap();
        fs::hard_link(&file, root.join("twin")).unwrap();
        assert!(
            rename(&file, "twin").is_err(),
            "a hard link is another item"
        );
    }
}
