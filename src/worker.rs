use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use ratatui_image::picker::Picker;

use crate::colors::Colors;
use crate::git;
use crate::jump;
use crate::listing::{self, Entry, Kind, Show, WalkSummary};
use crate::measure::{self, Total};
use crate::ops::{self, Task};
use crate::perms;
use crate::preview::{self, Content, Target};
use crate::search;

pub enum Event {
    Walked(u64, Vec<Entry>),
    WalkDone(u64, WalkSummary),
    Searched(u64, search::Update),
    Git(PathBuf, Result<Option<git::Status>, String>),
    Preview(Target, Content),
    Failed(String),
    Planned(u64, perms::Plan),
    Fixed(perms::Outcome),
    Refreshed(Refresh),
    Measured(u64, Vec<(PathBuf, Total)>),
    Folders(u64, Result<Vec<Entry>, String>),
    FilesDone(ops::Report),
}

/// The folder on screen, read again in the background.
pub struct Refresh {
    pub listing: u64,
    pub folder: io::Result<listing::Folder>,
    pub took: Duration,
}

/// Stops its task when it is dropped.
pub struct Cancel(Arc<AtomicBool>);

impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub struct Workers {
    events: Sender<Event>,
    previews: Sender<Target>,
}

impl Workers {
    pub fn new(picker: Picker) -> (Self, Receiver<Event>) {
        let (events, receiver) = channel();
        let (previews, requests) = channel::<Target>();
        let out = events.clone();
        thread::spawn(move || {
            let colors = Colors::from_env();
            while let Ok(mut target) = requests.recv() {
                // Only the newest request still matters.
                while let Ok(newer) = requests.try_recv() {
                    target = newer;
                }
                let content = preview::render(&target, &picker, &colors);
                if out.send(Event::Preview(target, content)).is_err() {
                    break;
                }
            }
        });
        (Self { events, previews }, receiver)
    }

    /// `false` when the preview thread is gone.
    pub fn preview(&self, target: Target) -> bool {
        self.previews.send(target).is_ok()
    }

    // The other sends fail only while the program ends, so their results are ignored.

    /// Lets a background task put a message on screen.
    pub fn reporter(&self) -> impl FnOnce(String) + Send + 'static {
        let events = self.events.clone();
        move |message| {
            let _ = events.send(Event::Failed(message));
        }
    }

    pub fn git(&self, dir: &Path) {
        let (events, dir) = (self.events.clone(), dir.to_owned());
        thread::spawn(move || {
            let status = git::status(&dir);
            let _ = events.send(Event::Git(dir, status));
        });
    }

    pub fn refresh(&self, listing: u64, dir: &Path, show: Show) {
        let (events, dir) = (self.events.clone(), dir.to_owned());
        thread::spawn(move || {
            let start = Instant::now();
            let folder = listing::read_folder(&dir, show);
            let _ = events.send(Event::Refreshed(Refresh {
                listing,
                folder,
                took: start.elapsed(),
            }));
        });
    }

    pub fn measure(&self, id: u64, dirs: Vec<PathBuf>) -> Cancel {
        let (events, cancel) = (self.events.clone(), Arc::new(AtomicBool::new(false)));
        let stop = Arc::clone(&cancel);
        thread::spawn(move || {
            let totals = dirs
                .into_iter()
                .map(|dir| {
                    let total = measure::total(&dir, &stop);
                    (dir, total)
                })
                .collect();
            let _ = events.send(Event::Measured(id, totals));
        });
        Cancel(cancel)
    }

    pub fn folders(&self, id: u64) {
        let events = self.events.clone();
        thread::spawn(move || {
            let _ = events.send(Event::Folders(id, jump::folders()));
        });
    }

    pub fn files(&self, task: Task, sources: Vec<PathBuf>, dir: &Path) -> Cancel {
        let (events, cancel) = (self.events.clone(), Arc::new(AtomicBool::new(false)));
        let (dir, stop) = (dir.to_owned(), Arc::clone(&cancel));
        thread::spawn(move || {
            let report = ops::run(task, &sources, &dir, &stop);
            let _ = events.send(Event::FilesDone(report));
        });
        Cancel(cancel)
    }

    pub fn plan_permissions(&self, id: u64, roots: Vec<PathBuf>) -> Cancel {
        let cancel = Arc::new(AtomicBool::new(false));
        let (events, stop) = (self.events.clone(), Arc::clone(&cancel));
        thread::spawn(move || {
            let _ = events.send(Event::Planned(id, perms::plan(&roots, &stop)));
        });
        Cancel(cancel)
    }

    pub fn fix_permissions(&self, changes: Vec<perms::Change>) {
        let events = self.events.clone();
        thread::spawn(move || {
            let _ = events.send(Event::Fixed(perms::apply(&changes)));
        });
    }

    pub fn walk(&self, id: u64, root: &Path, kind: Kind, hidden: bool) -> Cancel {
        let cancel = Arc::new(AtomicBool::new(false));
        let (events, root, stop) = (self.events.clone(), root.to_owned(), Arc::clone(&cancel));
        thread::spawn(move || {
            let summary = listing::walk(&root, kind, hidden, &stop, |batch| {
                let _ = events.send(Event::Walked(id, batch));
            });
            let _ = events.send(Event::WalkDone(id, summary));
        });
        Cancel(cancel)
    }

    pub fn search(
        &self,
        id: u64,
        root: &Path,
        pattern: &str,
        hidden: bool,
    ) -> Result<search::Search, String> {
        let events = self.events.clone();
        search::start(root, pattern, hidden, move |update| {
            let _ = events.send(Event::Searched(id, update));
        })
    }
}
