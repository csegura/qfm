use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Modified,
    Added,
    Deleted,
    Untracked,
    Conflict,
}

impl Mark {
    pub fn symbol(self) -> char {
        match self {
            Self::Modified => 'M',
            Self::Added => 'A',
            Self::Deleted => 'D',
            Self::Untracked => '?',
            Self::Conflict => 'U',
        }
    }

    fn from_code(code: &[u8]) -> Self {
        match code {
            b"??" => Self::Untracked,
            b"DD" | b"AA" => Self::Conflict,
            _ if code.contains(&b'U') => Self::Conflict,
            _ if code.contains(&b'D') => Self::Deleted,
            _ if code.contains(&b'A') => Self::Added,
            _ => Self::Modified,
        }
    }
}

#[derive(Default, Debug)]
pub struct Status {
    pub branch: String,
    marks: HashMap<PathBuf, Mark>,
    /// git reports an untracked folder without its contents.
    untracked_dirs: Vec<PathBuf>,
    /// Set when the current folder is itself inside an untracked folder.
    all: Option<Mark>,
}

impl Status {
    /// `name` is a path relative to the folder that was queried.
    pub fn mark(&self, name: &str) -> Option<Mark> {
        let path = Path::new(name);
        let inside_untracked = || {
            self.untracked_dirs
                .iter()
                .any(|dir| path.starts_with(dir))
                .then_some(Mark::Untracked)
        };
        self.marks
            .get(path)
            .copied()
            .or_else(inside_untracked)
            .or(self.all)
    }

    fn parse(porcelain: &[u8], prefix: &str) -> Self {
        let mut status = Self::default();
        let mut records = porcelain.split(|&b| b == 0);
        while let Some(record) = records.next() {
            if record.len() < 4 {
                continue;
            }
            let (code, path) = (&record[..2], String::from_utf8_lossy(&record[3..]));
            if code.contains(&b'R') || code.contains(&b'C') {
                records.next();
            }
            let mark = Mark::from_code(code);
            match path.strip_prefix(prefix) {
                Some(relative) if !relative.is_empty() => {
                    if mark == Mark::Untracked && relative.ends_with('/') {
                        status.untracked_dirs.push(relative.into());
                    }
                    status.add(Path::new(relative), mark);
                }
                _ if prefix.starts_with(path.as_ref()) => status.all = Some(mark),
                _ => {}
            }
        }
        status
    }

    /// A folder takes the mark of its changes, or "modified" when they differ.
    fn add(&mut self, path: &Path, mark: Mark) {
        for part in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
            self.marks
                .entry(part.components().collect())
                .and_modify(|old| {
                    if *old != mark {
                        *old = Mark::Modified;
                    }
                })
                .or_insert(mark);
        }
    }
}

/// `Ok(None)` means that the folder is not in a git work tree.
pub fn status(dir: &Path) -> Result<Option<Status>, String> {
    let prefix = match run(dir, &["rev-parse", "--show-prefix"]) {
        Ok(out) => String::from_utf8_lossy(&out).trim_end().to_owned(),
        // A broken worktree link also says "not a git repository", but names the path.
        Err(e)
            if e.contains("not a git repository (or any")
                || e.contains("must be run in a work tree") =>
        {
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    let args = [
        "status",
        "--porcelain",
        "-z",
        "--untracked-files=normal",
        "--",
        ".",
    ];
    let porcelain = run(dir, &args)?;
    let mut status = Status::parse(&porcelain, &prefix);
    status.branch = run(dir, &["symbolic-ref", "--short", "-q", "HEAD"]).map_or_else(
        |_| "detached".into(),
        |out| String::from_utf8_lossy(&out).trim_end().to_owned(),
    );
    Ok(Some(status))
}

fn run(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new("git")
        // Without this, `git status` can write to `.git`, which looks like a change.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let error = String::from_utf8_lossy(&output.stderr);
    Err(format!("git: {}", error.lines().next().unwrap_or("failed")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_files_and_their_folders() {
        let status = Status::parse(b" M sub/a.rs\0?? sub/deep/\0R  new\0old\0A  top\0", "");
        assert_eq!(status.mark("sub/a.rs"), Some(Mark::Modified));
        assert_eq!(status.mark("sub/deep"), Some(Mark::Untracked));
        assert_eq!(status.mark("sub"), Some(Mark::Modified));
        assert_eq!(status.mark("top"), Some(Mark::Added));
        assert_eq!(status.mark("sub/deep/file"), Some(Mark::Untracked));
        assert_eq!(status.mark("old"), None);
    }

    #[test]
    fn paths_are_relative_to_the_queried_folder() {
        let status = Status::parse(b" M sub/a.rs\0", "sub/");
        assert_eq!(status.mark("a.rs"), Some(Mark::Modified));
    }

    #[test]
    fn everything_is_untracked_inside_an_untracked_folder() {
        let status = Status::parse(b"?? new/\0", "new/inner/");
        assert_eq!(status.mark("any"), Some(Mark::Untracked));
    }
}
