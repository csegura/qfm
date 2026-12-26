mod app;
mod colors;
mod confirm;
mod desktop;
mod external;
mod filter;
mod footer;
mod git;
mod hangup;
mod help;
mod keys;
mod listing;
mod perms;
mod picture;
mod preview;
mod search;
mod text;
mod theme;
mod ui;
mod worker;

use std::io::{self, IsTerminal};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use ratatui::DefaultTerminal;
use ratatui::backend::Backend;
use ratatui::crossterm::event;
use ratatui_image::picker::Picker;

use app::{App, Effect};
use worker::{Event, Workers};

const TICK: Duration = Duration::from_millis(50);
const USAGE: &str = "Usage: qfm [DIR] [--cwd-file PATH]

  DIR               folder to open (default: current folder)
  --cwd-file PATH   on Ctrl+X, write the current folder to PATH
  -h, --help        show this help
  -V, --version     show the version";

struct Args {
    dir: PathBuf,
    cwd_file: Option<PathBuf>,
}

fn main() -> ExitCode {
    let mut args = Args {
        dir: PathBuf::from("."),
        cwd_file: None,
    };
    let mut input = std::env::args_os().skip(1);
    let mut has_dir = false;
    while let Some(arg) = input.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            Some("-V" | "--version") => {
                println!("qfm {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            Some("--cwd-file") => match input.next() {
                Some(path) => args.cwd_file = Some(path.into()),
                None => return usage_error("--cwd-file needs a path"),
            },
            Some(option) if option.starts_with('-') => {
                return usage_error(&format!("unknown option {option}"));
            }
            _ if has_dir => return usage_error("only one folder can be given"),
            _ => {
                args.dir = arg.into();
                has_dir = true;
            }
        }
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("qfm: {e}");
            ExitCode::FAILURE
        }
    }
}

fn usage_error(message: &str) -> ExitCode {
    eprintln!("qfm: {message}\n\n{USAGE}");
    ExitCode::from(2)
}

fn run(args: &Args) -> io::Result<()> {
    // Report a bad folder before the screen changes.
    std::fs::read_dir(&args.dir).map_err(|e| with_path(&args.dir, e))?;
    let stop = hangup::watch()?;
    let mut terminal = ratatui::try_init()?;
    let outcome = session(&mut terminal, &args.dir, &stop);
    ratatui::try_restore()?;
    if let (Some(cwd), Some(file)) = (outcome?, &args.cwd_file) {
        std::fs::write(file, cwd.as_os_str().as_bytes())?;
    }
    Ok(())
}

fn session(
    terminal: &mut DefaultTerminal,
    dir: &Path,
    stop: &AtomicBool,
) -> io::Result<Option<PathBuf>> {
    let (workers, events) = Workers::new(image_picker());
    let mut app = App::new(dir, workers).map_err(|e| with_path(dir, e))?;
    event_loop(terminal, &mut app, &events, stop)
}

/// Asks the terminal how it can show images. Without an answer, block characters are used.
fn image_picker() -> Picker {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Picker::halfblocks();
    }
    Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks())
}

fn with_path(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

/// Returns the folder to change to, if the user asked for it.
fn event_loop(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    events: &Receiver<Event>,
    stop: &AtomicBool,
) -> io::Result<Option<PathBuf>> {
    let mut dirty = true;
    while !stop.load(Ordering::Relaxed) {
        for event in events.try_iter() {
            app.apply(event);
            dirty = true;
        }
        app.sync_preview();
        if app.repaint {
            terminal.backend_mut().clear()?;
            terminal.swap_buffers();
            app.repaint = false;
            dirty = true;
        }
        if dirty {
            terminal.draw(|frame| ui::draw(frame, app))?;
            dirty = false;
        }
        if !event::poll(TICK)? {
            continue;
        }
        dirty = true;
        let event::Event::Key(key) = event::read()? else {
            continue;
        };
        let Some(action) = keys::action(key) else {
            continue;
        };
        match app.handle(action) {
            Effect::None => {}
            Effect::Quit { cwd } => return Ok(cwd),
            Effect::Open(path) => app.open_externally(&path),
            Effect::Code(dir) => app.open_in_code(&dir),
            Effect::Copy { paths, windows } => app.copy_paths(&paths, windows),
            Effect::Edit { path, line } => {
                let result = external::edit(terminal, &path, line)?;
                app.reload();
                if let Err(e) = result {
                    app.message = Some(e.to_string());
                }
            }
        }
    }
    Ok(None)
}
