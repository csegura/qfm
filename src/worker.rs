use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use ratatui_image::picker::Picker;

use crate::git;
use crate::listing::{self, Entry, Kind, WalkSummary};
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
}

/// Stops its walk or scan when it is dropped.
pub struct Walk(Arc<AtomicBool>);

impl Drop for Walk {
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
            while let Ok(mut target) = requests.recv() {
                // Only the newest request still matters.
                while let Ok(newer) = requests.try_recv() {
                    target = newer;
                }
                let content = preview::render(&target, &picker);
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

    pub fn plan_permissions(&self, id: u64, roots: Vec<PathBuf>) -> Walk {
        let cancel = Arc::new(AtomicBool::new(false));
        let (events, stop) = (self.events.clone(), Arc::clone(&cancel));
        thread::spawn(move || {
            let _ = events.send(Event::Planned(id, perms::plan(&roots, &stop)));
        });
        Walk(cancel)
    }

    pub fn fix_permissions(&self, changes: Vec<perms::Change>) {
        let events = self.events.clone();
        thread::spawn(move || {
            let _ = events.send(Event::Fixed(perms::apply(&changes)));
        });
    }

    pub fn walk(&self, id: u64, root: &Path, kind: Kind, hidden: bool) -> Walk {
        let cancel = Arc::new(AtomicBool::new(false));
        let (events, root, stop) = (self.events.clone(), root.to_owned(), Arc::clone(&cancel));
        thread::spawn(move || {
            let summary = listing::walk(&root, kind, hidden, &stop, |batch| {
                let _ = events.send(Event::Walked(id, batch));
            });
            let _ = events.send(Event::WalkDone(id, summary));
        });
        Walk(cancel)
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
