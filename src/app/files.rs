//! Create, rename, copy, move and trash: the questions, and the work in the background.

use std::path::PathBuf;

use super::{App, Effect, Mode};
use crate::keys::Action;
use crate::ops::{self, Report, Task};
use crate::worker::Cancel;

/// A question that takes all keys until it is answered.
pub enum Ask {
    New(String),
    Rename { path: PathBuf, input: String },
    Trash(Vec<PathBuf>),
}

/// Items that wait for a folder to go to.
pub struct Held {
    pub paths: Vec<PathBuf>,
    pub task: Task,
}

pub struct Running {
    pub task: Task,
    /// `None` after the user cancelled it.
    cancel: Option<Cancel>,
    /// Where the cursor was. The result is selected only if the user did not move on.
    cursor: Option<PathBuf>,
}

impl App {
    /// The marked items, or else the one under the cursor.
    fn chosen(&mut self) -> Option<Vec<PathBuf>> {
        if !matches!(self.mode, Mode::Browse | Mode::Recursive(_)) {
            self.message = Some("Open the folder first".into());
            return None;
        }
        let paths: Vec<PathBuf> = if self.marked.is_empty() {
            self.selected_path().into_iter().collect()
        } else {
            self.marked.iter().cloned().collect()
        };
        if paths.is_empty() {
            self.message = Some("Nothing is selected".into());
            return None;
        }
        Some(paths)
    }

    fn can_change_folder(&mut self) -> bool {
        if self.mode != Mode::Browse {
            self.message = Some("Leave this list first (Esc)".into());
        }
        self.mode == Mode::Browse
    }

    pub(super) fn ask_new(&mut self) {
        if self.can_change_folder() {
            self.ask = Some(Ask::New(String::new()));
        }
    }

    pub(super) fn ask_rename(&mut self) {
        if self.marked.len() > 1 {
            self.message = Some("Only one item can be renamed at a time".into());
            return;
        }
        let Some(path) = self.chosen().and_then(|paths| paths.into_iter().next()) else {
            return;
        };
        // A name that is not valid text cannot be edited, so the field starts empty.
        let input = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_owned();
        self.ask = Some(Ask::Rename { path, input });
    }

    pub(super) fn ask_trash(&mut self) {
        if self.refuse_while_running() {
            return;
        }
        if let Some(paths) = self.chosen() {
            self.ask = Some(Ask::Trash(paths));
            self.popup_changed();
        }
    }

    pub(super) fn hold(&mut self, task: Task) {
        if let Some(paths) = self.chosen() {
            let what = match &paths[..] {
                [path] => path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into(),
                _ => format!("{} items", paths.len()),
            };
            let put = self.keys.label(Action::Put);
            self.done = Some(format!("Took {what}; go to a folder and press {put}"));
            self.marked.clear();
            self.held = Some(Held { paths, task });
        }
    }

    pub(super) fn put_held(&mut self) {
        if self.refuse_while_running() || !self.can_change_folder() {
            return;
        }
        match self.held.take() {
            Some(held) => self.start(held.task, held.paths),
            None => {
                let copy = self.keys.label(Action::HoldCopy);
                let to_move = self.keys.label(Action::HoldMove);
                self.message = Some(format!("First press {copy} (copy) or {to_move} (move)"));
            }
        }
    }

    pub(super) fn refuse_while_running(&mut self) -> bool {
        if let Some(running) = &self.running {
            self.message = Some(format!("{}; Esc cancels", running.task.working()));
        }
        self.running.is_some()
    }

    fn start(&mut self, task: Task, paths: Vec<PathBuf>) {
        let cancel = self.workers.files(task, paths, &self.dir);
        // From here on, the marks are for the next action.
        self.marked.clear();
        self.running = Some(Running {
            task,
            cancel: Some(cancel),
            cursor: self.selected_path(),
        });
    }

    pub(super) fn cancel_running(&mut self) {
        if let Some(running) = &mut self.running {
            running.cancel = None;
        }
    }

    pub(super) fn files_done(&mut self, report: Report) {
        let cursor = self.running.take().and_then(|running| running.cursor);
        let stayed = self.mode == Mode::Browse && self.selected_path() == cursor;
        // A long list or a search that the user started in the meantime is left alone.
        if self.mode == Mode::Browse || report.is_trash() {
            self.reload();
        }
        if let Some(path) = report
            .last
            .as_ref()
            .filter(|_| stayed && self.marked.is_empty())
        {
            self.select_path(path);
        }
        if report.is_clean() {
            self.done = Some(report.summary());
        } else {
            self.message = Some(report.summary());
        }
    }

    pub(super) fn handle_in_ask(&mut self, action: Action) -> Effect {
        if matches!(self.ask, Some(Ask::Trash(_))) && self.is_unread_yes(action) {
            return Effect::None;
        }
        match (&mut self.ask, action) {
            (_, Action::Quit) => return Effect::Quit { cwd: None },
            (_, Action::Back) => self.close_ask(),
            (Some(Ask::Trash(_)), Action::Type('n' | 'N')) => self.close_ask(),
            (Some(Ask::Trash(paths)), Action::Type('y' | 'Y')) => {
                let paths = std::mem::take(paths);
                self.close_ask();
                self.start(Task::Trash, paths);
            }
            (Some(Ask::New(input) | Ask::Rename { input, .. }), Action::Type(c)) => input.push(c),
            (Some(Ask::New(input) | Ask::Rename { input, .. }), Action::Erase) => {
                input.pop();
            }
            (Some(Ask::New(input)), Action::Open) => {
                let result = ops::create(&self.dir, input);
                self.named(result, "Created");
            }
            (Some(Ask::Rename { path, input }), Action::Open) => {
                let result = ops::rename(path, input);
                self.named(result, "Renamed to");
            }
            _ => {}
        }
        Effect::None
    }

    /// After a failure the question stays open, so that the name can be corrected.
    fn named(&mut self, result: std::io::Result<PathBuf>, verb: &str) {
        match result {
            Ok(path) => {
                self.close_ask();
                self.marked.clear();
                self.query.clear();
                self.reload();
                self.select_path(&path);
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                self.done = Some(format!("{verb} {name}"));
            }
            Err(e) => self.message = Some(format!("Cannot do this: {e}")),
        }
    }

    fn close_ask(&mut self) {
        self.ask = None;
        self.popup_changed();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::tests::app;
    use super::*;
    use crate::worker::Event;

    fn typed(app: &mut App, text: &str) {
        for c in text.chars() {
            app.handle(Action::Type(c));
        }
    }

    #[test]
    fn new_and_rename_select_the_result() {
        let (_tmp, mut app) = app();
        app.handle(Action::New);
        typed(&mut app, "zoo?");
        app.handle(Action::Open);
        assert_eq!(app.selected_entry().unwrap().name, "zoo?");
        app.handle(Action::Rename);
        app.handle(Action::Erase);
        app.handle(Action::Into);
        assert!(app.ask.is_some(), "only Enter confirms");
        app.handle(Action::Open);
        assert_eq!(app.selected_entry().unwrap().name, "zoo");
    }

    #[test]
    fn a_wrong_name_keeps_the_question_open() {
        let (_tmp, mut app) = app();
        app.handle(Action::New);
        typed(&mut app, "a.txt");
        app.handle(Action::Open);
        assert!(app.ask.is_some() && app.message.is_some());
        assert_eq!(fs::read_to_string(app.dir.join("a.txt")).unwrap(), "x");
    }

    #[test]
    fn trash_waits_for_a_yes() {
        let (_tmp, mut app) = app();
        for answer in [Action::Open, Action::Back] {
            app.handle(Action::Trash);
            app.handle(answer);
            assert!(app.running.is_none());
        }
        app.handle(Action::Trash);
        app.handle(Action::Type('n'));
        assert!(app.ask.is_none() && app.running.is_none());
        assert_eq!(app.row_count(), 2);
    }

    #[test]
    fn marks_made_during_a_copy_stay() {
        let (_tmp, mut app, events) = super::super::tests::app_with_events();
        app.handle(Action::Last);
        app.handle(Action::HoldCopy);
        app.handle(Action::Put);
        app.handle(Action::First);
        app.handle(Action::Mark);
        while app.running.is_some() {
            app.apply(events.recv().unwrap());
        }
        assert!(app.dir.join("a (2).txt").exists());
        assert!(app.marked.contains(&app.dir.join("sub")));
    }

    #[test]
    fn held_items_go_to_the_folder_on_screen_and_quit_waits() {
        let (_tmp, mut app, events) = super::super::tests::app_with_events();
        app.handle(Action::Last);
        app.handle(Action::HoldCopy);
        app.handle(Action::First);
        app.handle(Action::Open);
        app.handle(Action::Put);
        assert_eq!(app.handle(Action::Quit), Effect::None);
        while app.running.is_some() {
            let event: Event = events.recv().unwrap();
            app.apply(event);
        }
        assert_eq!(app.selected_entry().unwrap().name, "a.txt");
        assert!(app.done.is_some() && app.held.is_none());
        assert_eq!(app.handle(Action::Quit), Effect::Quit { cwd: None });
    }
}
