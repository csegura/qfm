//! Removes the excess permissions that files often have when they come from Windows.
//! Folders and programs are limited to 755, other files to 644. Nothing is ever added.

use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use walkdir::WalkDir;

pub const LIMIT: usize = 50_000;

#[derive(Debug, PartialEq, Eq)]
pub struct Change {
    pub path: PathBuf,
    pub old: u32,
    pub new: u32,
}

#[derive(Default, Debug)]
pub struct Plan {
    pub changes: Vec<Change>,
    pub unreadable: usize,
    /// Files with another name elsewhere, which a change would also affect.
    pub hard_linked: usize,
    /// There is more to change than one run accepts.
    pub too_many: bool,
}

/// Lists what would change under `roots`. Links and the inside of `.git` are left alone.
pub fn plan(roots: &[PathBuf], cancel: &AtomicBool) -> Plan {
    let mut plan = Plan::default();
    for root in outermost(roots) {
        let items = WalkDir::new(root)
            .follow_root_links(false)
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || e.file_name() != ".git");
        for item in items {
            if cancel.load(Ordering::Relaxed) || plan.too_many {
                return plan;
            }
            match item.map_err(io::Error::from).and_then(|i| check(i.path())) {
                Ok(Found::Change(_)) if plan.changes.len() == LIMIT => plan.too_many = true,
                Ok(Found::Change(change)) => plan.changes.push(change),
                Ok(Found::HardLinked) => plan.hard_linked += 1,
                Ok(Found::Nothing) => {}
                Err(_) => plan.unreadable += 1,
            }
        }
    }
    plan
}

/// Drops the roots that are inside another one, so that nothing is counted twice.
fn outermost(roots: &[PathBuf]) -> Vec<&PathBuf> {
    let mut sorted: Vec<&PathBuf> = roots.iter().collect();
    sorted.sort();
    sorted.dedup_by(|inner, outer| inner.starts_with(outer));
    sorted
}

enum Found {
    Change(Change),
    HardLinked,
    Nothing,
}

fn check(path: &Path) -> io::Result<Found> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() && !meta.is_file() {
        return Ok(Found::Nothing);
    }
    let old = meta.permissions().mode() & 0o7777;
    let new = wanted(path, &meta)?;
    Ok(if old == new {
        Found::Nothing
    } else if meta.is_file() && meta.nlink() > 1 {
        Found::HardLinked
    } else {
        Found::Change(Change {
            path: path.to_owned(),
            old,
            new,
        })
    })
}

fn wanted(path: &Path, meta: &Metadata) -> io::Result<u32> {
    let old = meta.permissions().mode() & 0o7777;
    // All Windows files look executable, so the content decides.
    let limit = if meta.is_dir() || is_program(path)? {
        0o755
    } else {
        0o644
    };
    // setgid and sticky mean something on folders only.
    let special = if meta.is_dir() { old & 0o7000 } else { 0 };
    Ok(special | (old & limit))
}

/// A script with `#!`, or a Linux program.
fn is_program(path: &Path) -> io::Result<bool> {
    let mut start = Vec::new();
    File::open(path)?.take(4).read_to_end(&mut start)?;
    Ok(start.starts_with(b"#!") || start == b"\x7fELF")
}

pub struct Outcome {
    pub changed: usize,
    pub failed: usize,
    pub first_error: Option<String>,
}

pub fn apply(changes: &[Change]) -> Outcome {
    let mut outcome = Outcome {
        changed: 0,
        failed: 0,
        first_error: None,
    };
    // Deepest first, so that a folder that loses access still has its content changed.
    for change in changes.iter().rev() {
        match set(change) {
            Ok(()) => outcome.changed += 1,
            Err(e) => {
                outcome.failed += 1;
                outcome
                    .first_error
                    .get_or_insert_with(|| format!("{}: {e}", change.path.display()));
            }
        }
    }
    outcome
}

fn set(change: &Change) -> io::Result<()> {
    // `chmod` follows links. A link at the path, or above it, means another target now.
    if fs::canonicalize(&change.path)? != change.path {
        return Err(io::Error::other("the path now goes through a link"));
    }
    let current = fs::symlink_metadata(&change.path)?.permissions().mode() & 0o7777;
    if current != change.old {
        return Err(io::Error::other(
            "the permissions changed after they were shown",
        ));
    }
    fs::set_permissions(&change.path, PermissionsExt::from_mode(change.new))?;
    // A Windows drive without `metadata` accepts `chmod` and ignores it.
    let now = fs::metadata(&change.path)?.permissions().mode() & 0o777;
    if now != change.new & 0o777 {
        return Err(io::Error::other(
            "the mode did not change (drive mounted without metadata?)",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, content: &str, mode: u32) {
        fs::write(path, content).unwrap();
        chmod(path, mode);
    }

    fn chmod(path: &Path, mode: u32) {
        fs::set_permissions(path, PermissionsExt::from_mode(mode)).unwrap();
    }

    fn mode(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
    }

    #[test]
    fn fixes_open_files_and_keeps_private_ones_private() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap().join("r");
        fs::create_dir_all(root.join(".git")).unwrap();
        chmod(&root, 0o777);
        put(&root.join("text"), "x", 0o777);
        put(&root.join("script"), "#!/bin/sh\n", 0o777);
        put(&root.join("key"), "secret", 0o600);
        put(&root.join("open_key"), "secret", 0o700);
        put(&root.join(".git/inside"), "x", 0o777);
        put(&tmp.path().join("outside"), "x", 0o777);
        std::os::unix::fs::symlink("../outside", root.join("link")).unwrap();

        let plan = plan(std::slice::from_ref(&root), &AtomicBool::new(false));
        let outcome = apply(&plan.changes);

        assert_eq!(outcome.failed, 0);
        assert_eq!(mode(&root), 0o755);
        assert_eq!(mode(&root.join("text")), 0o644);
        assert_eq!(mode(&root.join("script")), 0o755);
        assert_eq!(mode(&root.join("key")), 0o600);
        assert_eq!(mode(&root.join("open_key")), 0o600);
        assert_eq!(mode(&root.join(".git/inside")), 0o777);
        assert_eq!(mode(&tmp.path().join("outside")), 0o777);
    }

    #[test]
    fn never_adds_a_permission_and_skips_hard_links() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let root = base.join("r");
        fs::create_dir_all(root.join("a/b")).unwrap();
        chmod(&root, 0o750);
        chmod(&root.join("a"), 0o777);
        chmod(&root.join("a/b"), 0o777);
        for (name, mode_) in [("group", 0o640), ("read_only", 0o400), ("closed", 0o440)] {
            put(&root.join(name), "secret", mode_);
        }
        put(&base.join("outside"), "x", 0o777);
        fs::hard_link(base.join("outside"), root.join("twin")).unwrap();

        let roots = [root.clone(), root.join("a"), root.join("a/b")];
        let plan = plan(&roots, &AtomicBool::new(false));

        assert_eq!((plan.changes.len(), plan.hard_linked), (2, 1));
        assert!(plan.changes.iter().all(|c| c.new & !c.old == 0));
    }

    #[test]
    fn refuses_what_changed_after_the_check() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        fs::create_dir_all(base.join("r/s")).unwrap();
        fs::create_dir(base.join("out")).unwrap();
        put(&base.join("r/tightened"), "x", 0o777);
        put(&base.join("r/s/f"), "x", 0o777);
        put(&base.join("out/f"), "x", 0o777);
        let plan = plan(&[base.join("r")], &AtomicBool::new(false));

        chmod(&base.join("r/tightened"), 0o600);
        fs::rename(base.join("r/s"), base.join("moved")).unwrap();
        std::os::unix::fs::symlink("../out", base.join("r/s")).unwrap();
        let outcome = apply(&plan.changes);

        assert_eq!(mode(&base.join("r/tightened")), 0o600);
        assert_eq!(mode(&base.join("out/f")), 0o777);
        assert!(outcome.failed >= 2);
    }
}
