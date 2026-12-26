use std::io::{self, stdout};
use std::path::Path;
use std::process::Command;

use ratatui::DefaultTerminal;
use ratatui::backend::Backend;
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};

/// Gives the terminal to `$EDITOR` and takes it back afterwards.
/// The outer error is a terminal failure, the inner one an editor failure.
pub fn edit(
    terminal: &mut DefaultTerminal,
    path: &Path,
    line: Option<usize>,
) -> io::Result<io::Result<()>> {
    disable_raw_mode()?;
    execute!(stdout(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    let result = run_editor(path, line);
    enable_raw_mode()?;
    execute!(stdout(), EnterAlternateScreen)?;
    // `Terminal::clear` asks for the cursor position and fails if no reply comes.
    terminal.backend_mut().clear()?;
    terminal.swap_buffers();
    Ok(result)
}

fn run_editor(path: &Path, line: Option<usize>) -> io::Result<()> {
    let editor = std::env::var("EDITOR").unwrap_or_default();
    let mut words = editor.split_whitespace();
    let program = words.next().unwrap_or("vim");
    let mut command = Command::new(program);
    command.args(words);
    if let Some(line) = line {
        command.arg(format!("+{line}"));
    }
    let status = command
        .arg(path)
        .status()
        .map_err(|e| io::Error::new(e.kind(), format!("{program}: {e}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("{program} ended with {status}")))
    }
}
