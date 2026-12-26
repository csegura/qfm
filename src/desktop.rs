//! Hands a path to the desktop: the default application or the clipboard.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread;

/// Starts the default application. `report` receives a failure that happens later.
pub fn open(path: &Path, report: impl FnOnce(String) + Send + 'static) -> Result<(), String> {
    // `wslpath` accepts a missing path, and Explorer then shows another folder.
    path.metadata()
        .map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
    match windows_path(path) {
        Ok(windows) => {
            // Explorer reads a comma as the start of another argument.
            if windows.contains(',') {
                return Err("Explorer cannot open a name that has a comma".into());
            }
            let mut command = Command::new("explorer.exe");
            let child = spawn(command.arg(windows).stderr(Stdio::piped()))?;
            // Explorer ends with code 1 even when it works, so only its messages count.
            watch(child, report, |output| {
                let error = String::from_utf8_lossy(&output.stderr);
                let line = error.lines().find(|line| !line.trim().is_empty())?;
                Some(format!("explorer.exe: {line}"))
            });
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // The application can keep a pipe open, so stderr is not read here.
            let mut command = Command::new("xdg-open");
            let child = spawn(command.arg(path).stderr(Stdio::null()))?;
            watch(child, report, |output| {
                (!output.status.success()).then(|| format!("xdg-open ended with {}", output.status))
            });
        }
        Err(e) => return Err(format!("wslpath: {e}")),
    }
    Ok(())
}

fn watch(
    child: Child,
    report: impl FnOnce(String) + Send + 'static,
    failure: impl FnOnce(&Output) -> Option<String> + Send + 'static,
) {
    thread::spawn(move || match child.wait_with_output() {
        Ok(output) => {
            if let Some(message) = failure(&output) {
                report(message);
            }
        }
        Err(e) => report(format!("Cannot wait for the application: {e}")),
    });
}

/// Opens the folder in Visual Studio Code.
pub fn code(dir: &Path, report: impl FnOnce(String) + Send + 'static) -> Result<(), String> {
    // `code` accepts a missing path and opens an empty window.
    dir.metadata()
        .map_err(|e| format!("Cannot open {}: {e}", dir.display()))?;
    let mut command = Command::new("code");
    let child = spawn(command.arg(dir).stderr(Stdio::null()))?;
    watch(child, report, |output| {
        (!output.status.success()).then(|| format!("code ended with {}", output.status))
    });
    Ok(())
}

/// Copies the paths, one per line, and returns the copied text.
pub fn copy(paths: &[PathBuf], as_windows: bool) -> Result<String, String> {
    let lines: Result<Vec<String>, String> = paths
        .iter()
        .map(|path| {
            if as_windows {
                windows_path(path).map_err(|e| format!("Windows paths need WSL: {e}"))
            } else {
                path.to_str()
                    .map(str::to_owned)
                    .ok_or_else(|| "A path is not valid UTF-8".to_owned())
            }
        })
        .collect();
    let text = lines?.join("\n");
    let tools: [(&str, &[&str], Vec<u8>); 3] = [
        ("clip.exe", &[], utf16(&text)),
        ("wl-copy", &[], text.clone().into_bytes()),
        (
            "xclip",
            &["-selection", "clipboard"],
            text.clone().into_bytes(),
        ),
    ];
    let mut failure = "No clipboard program found".to_owned();
    for (program, args, input) in tools {
        match feed(program, args, &input) {
            Ok(()) => return Ok(text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => failure = format!("{program}: {e}"),
        }
    }
    Err(failure)
}

fn windows_path(path: &Path) -> io::Result<String> {
    let output = Command::new("wslpath").arg("-w").arg(path).output()?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        return Err(io::Error::other(error.trim().to_owned()));
    }
    let text = String::from_utf8(output.stdout).map_err(io::Error::other)?;
    Ok(text.trim_end_matches('\n').to_owned())
}

fn spawn(command: &mut Command) -> Result<Child, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))
}

fn feed(program: &str, args: &[&str], input: &[u8]) -> io::Result<()> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let written = child.stdin.take().map(|mut pipe| pipe.write_all(input));
    let status = child.wait()?;
    written.transpose()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("ended with {status}")))
    }
}

/// `clip.exe` reads other encodings with the Windows code page, which breaks accents.
fn utf16(text: &str) -> Vec<u8> {
    std::iter::once(0xFEFF)
        .chain(text.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_is_not_opened() {
        let error = open(Path::new("/no/such/file"), |_| {}).unwrap_err();
        assert!(error.starts_with("Cannot open"));
    }

    #[test]
    fn a_missing_folder_is_not_sent_to_code() {
        let error = code(Path::new("/no/such/dir"), |_| {}).unwrap_err();
        assert!(error.starts_with("Cannot open"));
    }

    #[test]
    fn clipboard_text_for_windows_is_utf16_with_a_mark() {
        assert_eq!(utf16("á"), [0xFF, 0xFE, 0xE1, 0x00]);
    }
}
