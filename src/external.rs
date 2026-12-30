use std::io::{self, stdout};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};

use ratatui::DefaultTerminal;
use ratatui::backend::Backend;
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use signal_hook::consts::{SIGINT, SIGQUIT};

/// Gives the terminal to another program and takes it back afterwards.
/// The outer error is a terminal failure, the inner one a failure of the program.
pub fn run(terminal: &mut DefaultTerminal, program: Command) -> io::Result<io::Result<()>> {
    survive_interrupts()?;
    disable_raw_mode()?;
    execute!(stdout(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    let result = wait_for(program);
    enable_raw_mode()?;
    execute!(stdout(), EnterAlternateScreen)?;
    // `Terminal::clear` asks for the cursor position and fails if no reply comes.
    terminal.backend_mut().clear()?;
    terminal.swap_buffers();
    Ok(result)
}

/// Ctrl+C in the other program also reaches qfm. A handler, unlike an ignored signal, is not
/// passed on to that program. It stays, because the raw mode of qfm sends no signals.
fn survive_interrupts() -> io::Result<()> {
    static REGISTERED: OnceLock<()> = OnceLock::new();
    if REGISTERED.get().is_none() {
        let unused = Arc::new(AtomicBool::new(false));
        for signal in [SIGINT, SIGQUIT] {
            signal_hook::flag::register(signal, unused.clone())?;
        }
        let _ = REGISTERED.set(());
    }
    Ok(())
}

/// `$EDITOR`, or else `vim`.
pub fn editor(path: &Path, line: Option<usize>) -> Command {
    let editor = std::env::var("EDITOR").unwrap_or_default();
    let mut words = editor.split_whitespace();
    let mut command = Command::new(words.next().unwrap_or("vim"));
    command.args(words);
    if let Some(line) = line {
        command.arg(format!("+{line}"));
    }
    command.arg(path);
    command
}

/// The words of a `view` line, then the file.
pub fn viewer(words: &[String], path: &Path) -> Command {
    let mut command = Command::new(&words[0]);
    command.args(&words[1..]).arg(path);
    command
}

fn wait_for(mut command: Command) -> io::Result<()> {
    let program = command.get_program().to_string_lossy().into_owned();
    let status = command
        .status()
        .map_err(|e| io::Error::new(e.kind(), format!("{program}: {e}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("{program} ended with {status}")))
    }
}
