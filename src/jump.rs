//! The folders that zoxide knows, the most used first.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::listing::{self, Entry};

pub fn folders() -> Result<Vec<Entry>, String> {
    let output = Command::new("zoxide")
        .args(["query", "--list"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("zoxide: {e}"))?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let first = error.lines().next().unwrap_or("failed");
        return Err(format!("zoxide: {first}"));
    }
    let paths: Vec<PathBuf> = output
        .stdout
        .split(|&b| b == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| PathBuf::from(OsStr::from_bytes(line)))
        .collect();
    // No path is inside the empty root, so the names stay complete.
    let mut found = listing::entries(Path::new("\0"), &paths);
    found.retain(|entry| entry.is_dir);
    Ok(found)
}
