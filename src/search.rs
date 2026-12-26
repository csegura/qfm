use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

pub const MATCH_LIMIT: usize = 2_000;
const BATCH: usize = 100;
const TEXT_LIMIT: usize = 300;

#[derive(Debug, PartialEq, Eq)]
pub struct Match {
    pub path: PathBuf,
    pub line: usize,
    pub text: String,
}

pub enum Update {
    Matches(Vec<Match>),
    Done { note: Option<String> },
}

/// A running `rg` process. Dropping it stops the process.
pub struct Search(Arc<Mutex<Child>>);

impl Drop for Search {
    fn drop(&mut self) {
        let mut child = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // It fails only when the process already ended.
        let _ = child.kill();
        let _ = child.wait();
    }
}

pub fn start(
    root: &Path,
    pattern: &str,
    hidden: bool,
    send: impl Fn(Update) + Send + 'static,
) -> Result<Search, String> {
    let mut command = Command::new("rg");
    command.args([
        "--null",
        "--line-number",
        "--no-heading",
        "--color=never",
        "--smart-case",
        "--max-columns=500",
        "--max-columns-preview",
        "--glob=!.git",
    ]);
    if hidden {
        command.arg("--hidden");
    }
    let mut child = command
        .arg("--regexp")
        .arg(pattern)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("rg: {e}"))?;
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let child = Arc::new(Mutex::new(child));
    let (process, root) = (Arc::clone(&child), root.to_owned());

    thread::spawn(move || {
        let errors = thread::spawn(move || {
            let mut text = String::new();
            if let Some(mut pipe) = stderr {
                // A read error only shortens the message.
                let _ = pipe.read_to_string(&mut text);
            }
            text
        });
        let mut batch = Vec::new();
        let mut count = 0;
        let mut truncated = false;
        let mut partial = false;
        if let Some(pipe) = stdout {
            for line in BufReader::new(pipe).split(b'\n').map_while(Result::ok) {
                let Some(found) = parse(&root, &line) else {
                    partial |= is_binary_warning(&line);
                    continue;
                };
                if count == MATCH_LIMIT {
                    truncated = true;
                    break;
                }
                count += 1;
                batch.push(found);
                if batch.len() == BATCH {
                    send(Update::Matches(std::mem::take(&mut batch)));
                }
            }
        }
        send(Update::Matches(batch));

        let mut child = process.lock().unwrap_or_else(PoisonError::into_inner);
        if truncated {
            let _ = child.kill();
        }
        let exit = child.wait();
        drop(child);
        let note = if truncated {
            Some(format!("Only the first {MATCH_LIMIT} matches are shown"))
        } else if exit.is_ok_and(|s| s.code() == Some(2)) {
            let text = errors.join().unwrap_or_default();
            Some(format!("rg: {}", text.lines().next().unwrap_or("failed")))
        } else {
            partial.then(|| "Some binary files were only partly searched".to_owned())
        };
        send(Update::Done { note });
    });
    Ok(Search(child))
}

fn is_binary_warning(line: &[u8]) -> bool {
    String::from_utf8_lossy(line).contains("WARNING: stopped searching binary file")
}

/// Reads one `path NUL line:text` record.
fn parse(root: &Path, record: &[u8]) -> Option<Match> {
    let split = record.iter().position(|&b| b == 0)?;
    let rest = String::from_utf8_lossy(&record[split + 1..]);
    let (line, text) = rest.split_once(':')?;
    Some(Match {
        path: root.join(std::ffi::OsStr::new(unix_str(&record[..split]))),
        line: line.parse().ok()?,
        text: text.trim().chars().take(TEXT_LIMIT).collect(),
    })
}

fn unix_str(bytes: &[u8]) -> &std::ffi::OsStr {
    std::os::unix::ffi::OsStrExt::from_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_record_with_colons_in_the_path() {
        let found = parse(Path::new("/r"), b"a:b.txt\x0012:  x: y").unwrap();
        assert_eq!(found.path, Path::new("/r/a:b.txt"));
        assert_eq!((found.line, found.text.as_str()), (12, "x: y"));
    }
}
