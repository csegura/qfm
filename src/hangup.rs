//! crossterm loops for ever when the terminal closes, so a second thread ends the process.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use signal_hook::consts::{SIGHUP, SIGTERM};

const POLL_MS: i32 = 250;
const GRACE: Duration = Duration::from_secs(2);

/// The returned flag is set on SIGHUP, SIGTERM or terminal loss.
pub fn watch() -> io::Result<Arc<AtomicBool>> {
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGHUP, SIGTERM] {
        signal_hook::flag::register(signal, Arc::clone(&stop))?;
    }
    let flag = Arc::clone(&stop);
    thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) && !hung_up() {
            thread::sleep(Duration::from_millis(POLL_MS as u64));
        }
        flag.store(true, Ordering::Relaxed);
        thread::sleep(GRACE);
        std::process::exit(1);
    });
    Ok(stop)
}

fn hung_up() -> bool {
    let mut stdin = libc::pollfd {
        fd: libc::STDIN_FILENO,
        events: 0,
        revents: 0,
    };
    // SAFETY: the pointer refers to one valid pollfd and the count is 1.
    let ready = unsafe { libc::poll(&mut stdin, 1, 0) };
    ready > 0 && stdin.revents & libc::POLLHUP != 0
}
