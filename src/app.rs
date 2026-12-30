mod files;

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ratatui::layout::Size;
use ratatui::widgets::ListState;

use crate::colors::Colors;
use crate::desktop;
use crate::filter;
use crate::git;
use crate::keys::{Action, Keymap};
use crate::listing::{self, Entry, Kind, Show, Sort, WALK_LIMIT};
use crate::measure::Total;
use crate::ops::Task;
use crate::perms::{self, Plan};
use crate::picture;
use crate::preview::{Content, Target};
use crate::search::{self, Match, Search};
use crate::state::State;
use crate::viewers::Viewers;
use crate::worker::{Cancel, Event, Refresh, Workers};

pub use files::{Ask, Held, Running};

const MIN_PATTERN: usize = 2;
const REFRESH_EVERY: Duration = Duration::from_secs(2);
/// A slow folder is read less often.
const REFRESH_REST: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Browse,
    Recursive(Kind),
    Search,
    /// The folders that zoxide knows.
    Jump,
}

/// What the main loop must do after an action.
#[derive(Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    Edit { path: PathBuf, line: Option<usize> },
    View { command: Vec<String>, path: PathBuf },
    Quit { cwd: Option<PathBuf> },
    Open(PathBuf),
    Copy { paths: Vec<PathBuf>, windows: bool },
    Code(PathBuf),
}

/// The steps of a permission fix.
pub enum Fix {
    Scanning { roots: Vec<PathBuf>, _scan: Cancel },
    Confirm { roots: Vec<PathBuf>, plan: Plan },
    Applying,
}

pub struct App {
    /// Items chosen with Tab, for the actions on files.
    pub marked: BTreeSet<PathBuf>,
    pub fix: Option<Fix>,
    fix_job: u64,
    pub ask: Option<Ask>,
    /// The whole question is on screen, set while drawing.
    pub question_shown: bool,
    pub held: Option<Held>,
    pub running: Option<Running>,
    /// Folder sizes that were asked for. They go away when the folder changes.
    pub totals: HashMap<PathBuf, Total>,
    measuring: Option<Cancel>,
    measure_job: u64,
    /// Changes each time the folder is shown again, so that an old refresh is dropped.
    listing: u64,
    refreshing: bool,
    next_refresh: Instant,
    unreadable_folder: bool,
    state: State,
    pub dir: PathBuf,
    pub mode: Mode,
    pub query: String,
    pub show: Show,
    pub sort: Sort,
    pub entries: Vec<Entry>,
    pub visible: Vec<usize>,
    pub matches: Vec<Match>,
    pub list: ListState,
    /// Rows of the list on screen, set while drawing.
    pub page: usize,
    pub git: Option<git::Status>,
    pub preview: Content,
    pub preview_on: bool,
    /// The preview pane shows `stat` of the selection.
    pub info: bool,
    /// Scroll position of the key list, while it is open.
    pub help: Option<u16>,
    /// Size of the preview pane, set while drawing.
    pub preview_area: Size,
    /// Set when the screen must be cleared, to remove an image.
    pub repaint: bool,
    pub scroll: u16,
    pub busy: bool,
    /// Answer to the last action. The next key clears it.
    pub message: Option<String>,
    /// Why the list on screen is incomplete. It stays as long as the list does.
    pub notice: Option<String>,
    pub git_error: Option<String>,
    /// Confirmation of the last action.
    pub done: Option<String>,
    pub colors: Colors,
    pub keys: Keymap,
    pub viewers: Viewers,
    workers: Workers,
    previewed: Option<Target>,
    walk: Option<Cancel>,
    search: Option<Search>,
    job: u64,
}

impl App {
    pub fn new(dir: &Path, workers: Workers, state: State) -> io::Result<Self> {
        let mut app = Self {
            marked: BTreeSet::new(),
            fix: None,
            fix_job: 0,
            ask: None,
            question_shown: false,
            held: None,
            running: None,
            totals: HashMap::new(),
            measuring: None,
            measure_job: 0,
            listing: 0,
            refreshing: false,
            next_refresh: Instant::now() + REFRESH_EVERY,
            unreadable_folder: false,
            dir: PathBuf::new(),
            mode: Mode::Browse,
            query: String::new(),
            show: state.show,
            sort: state.sort,
            entries: Vec::new(),
            visible: Vec::new(),
            matches: Vec::new(),
            list: ListState::default(),
            page: 10,
            git: None,
            preview: Content::default(),
            preview_on: state.preview,
            info: false,
            help: None,
            preview_area: Size::ZERO,
            repaint: false,
            scroll: 0,
            busy: false,
            message: None,
            notice: None,
            git_error: None,
            done: None,
            colors: Colors::from_env(),
            keys: Keymap::default(),
            viewers: Viewers::default(),
            workers,
            previewed: None,
            walk: None,
            search: None,
            job: 0,
            state,
        };
        app.enter(dir.canonicalize()?, None)?;
        Ok(app)
    }

    /// What to remember for the next session.
    pub fn into_state(mut self) -> State {
        self.remember_cursor();
        self.state.sort = self.sort;
        self.state.show = self.show;
        self.state.preview = self.preview_on;
        self.state
    }

    fn remember_cursor(&mut self) {
        if self.mode == Mode::Browse
            && let Some(name) = self.selected_entry().map(|e| e.name.clone())
        {
            self.state.remember(&self.dir, &name);
        }
    }

    /// Runs often. It looks for changes of the folder on disk.
    pub fn tick(&mut self) {
        if self.mode == Mode::Browse && !self.refreshing && Instant::now() >= self.next_refresh {
            self.refreshing = true;
            self.workers.refresh(self.listing, &self.dir, self.show);
        }
    }

    fn refreshed(&mut self, refresh: Refresh) {
        self.refreshing = false;
        self.next_refresh = Instant::now() + REFRESH_EVERY.max(refresh.took * REFRESH_REST);
        if refresh.listing != self.listing || self.mode != Mode::Browse {
            return;
        }
        let mut folder = match refresh.folder {
            Ok(folder) => folder,
            Err(e) => {
                self.unreadable_folder = true;
                self.notice = Some(format!("Cannot read folder: {e}"));
                return;
            }
        };
        self.sort.apply(&mut folder.entries);
        let same = folder.entries.len() == self.entries.len()
            && folder
                .entries
                .iter()
                .zip(&self.entries)
                .all(|(new, old)| new.is_unchanged(old));
        if same && !self.unreadable_folder {
            return;
        }
        let keep = self.selected_path();
        let selected = self.selected_entry().cloned();
        self.show(folder, keep.as_deref());
        if let (Some(old), Some(new)) = (selected, self.selected_entry())
            && !new.is_unchanged(&old)
        {
            self.previewed = None;
        }
        self.workers.git(&self.dir);
    }

    pub fn handle(&mut self, action: Action) -> Effect {
        self.message = None;
        self.done = None;
        if matches!(action, Action::Quit | Action::ChangeDir) && self.refuse_while_running() {
            return Effect::None;
        }
        if self.help.is_some() {
            return self.handle_in_help(action);
        }
        if self.fix.is_some() {
            return self.handle_in_fix(action);
        }
        if self.ask.is_some() {
            return self.handle_in_ask(action);
        }
        match action {
            Action::Help => self.show_help(true),
            Action::Mark => self.toggle_mark(),
            Action::MarkAll => self.mark_all(),
            Action::FixPermissions => self.plan_fix(),
            Action::New => self.ask_new(),
            Action::Rename => self.ask_rename(),
            Action::HoldCopy => self.hold(Task::Copy),
            Action::HoldMove => self.hold(Task::Move),
            Action::Put => self.put_held(),
            Action::Trash => self.ask_trash(),
            Action::Measure => self.measure(),
            // `?` also opens the help, unless it is part of a filter or a search.
            Action::Type('?') if self.question_mark_is_help() => {
                self.show_help(true);
            }
            Action::Type(c) => {
                self.query.push(c);
                self.query_changed();
            }
            Action::Erase => {
                if self.query.pop().is_some() {
                    self.query_changed();
                } else {
                    self.parent();
                }
            }
            Action::Move(step) => self.select(self.position().saturating_add_signed(step)),
            Action::Page(step) => {
                let rows = step * self.page.max(1) as isize;
                self.select(self.position().saturating_add_signed(rows));
            }
            Action::First => self.select(0),
            Action::Last => self.select(usize::MAX),
            Action::Open | Action::Into => return self.open(),
            Action::Parent => self.parent(),
            Action::Edit => return self.edit(),
            Action::ChangeDir => {
                return Effect::Quit {
                    cwd: Some(self.dir.clone()),
                };
            }
            Action::ListDirs | Action::ListFiles => {
                self.marked.clear();
                let dirs = action == Action::ListDirs;
                self.list_recursive(if dirs { Kind::Dirs } else { Kind::Files });
            }
            Action::Search => {
                self.marked.clear();
                self.start_search_mode();
            }
            Action::Jump => {
                self.marked.clear();
                self.query.clear();
                self.list_jumps();
            }
            Action::Launch => return Effect::Open(self.current_path()),
            Action::CopyPath => return self.copy(false),
            Action::CopyWindowsPath => return self.copy(true),
            Action::Code => return Effect::Code(self.dir.clone()),
            Action::ToggleInfo => self.info = !self.info,
            Action::TogglePreview => self.toggle_preview(),
            Action::ToggleHidden => {
                self.show = self.show.next();
                // The new long list is not complete yet, so its marks cannot be checked.
                if self.mode != Mode::Browse {
                    self.marked.clear();
                }
                self.reload();
            }
            Action::NextSort => self.resort(),
            Action::ScrollPreview(step) => {
                let half = (self.page / 2).max(1) as i32 * step as i32;
                let height = match &self.preview {
                    Content::Text(text) => text.height(),
                    Content::Image { .. } => 0,
                };
                let last = height.saturating_sub(1) as i32;
                self.scroll = (i32::from(self.scroll) + half).clamp(0, last.max(0)) as u16;
            }
            Action::Back => return self.back(),
            Action::Quit => return Effect::Quit { cwd: None },
        }
        Effect::None
    }

    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Failed(message) => self.message = Some(message),
            Event::Planned(id, plan) if id == self.fix_job => self.planned(plan),
            Event::Fixed(outcome) => self.fixed(outcome),
            Event::FilesDone(report) => self.files_done(report),
            Event::Refreshed(refresh) => self.refreshed(refresh),
            Event::Measured(id, totals) if id == self.measure_job => self.measured(totals),
            Event::Folders(id, result) if id == self.job => {
                self.busy = false;
                match result {
                    Ok(folders) => {
                        self.entries = folders;
                        self.refilter(None);
                    }
                    Err(e) => self.notice = Some(e),
                }
            }
            Event::Walked(id, batch) if id == self.job => {
                let keep = self.selected_path();
                self.entries.extend(batch);
                self.refilter(keep.as_deref());
            }
            Event::WalkDone(id, summary) if id == self.job => {
                self.busy = false;
                let keep = self.selected_path();
                self.sort.apply(&mut self.entries);
                self.refilter(keep.as_deref());
                if summary.truncated {
                    self.notice = Some(format!("Only the first {WALK_LIMIT} items are listed"));
                } else {
                    self.report_unreadable(summary.unreadable);
                }
            }
            Event::Searched(id, update) if id == self.job => match update {
                search::Update::Matches(found) => {
                    self.matches.extend(found);
                    if self.list.selected().is_none() {
                        self.select(0);
                    }
                }
                search::Update::Done { note } => {
                    self.busy = false;
                    self.notice = note;
                }
            },
            Event::Git(dir, result) if dir == self.dir => match result {
                Ok(status) => {
                    self.git = status;
                    self.git_error = None;
                }
                Err(e) => self.git_error = Some(e),
            },
            Event::Preview(target, content) if Some(&target) == self.previewed.as_ref() => {
                self.show_preview(content);
            }
            _ => {}
        }
    }

    fn show_preview(&mut self, content: Content) {
        self.repaint |= matches!(self.preview, Content::Image { .. });
        self.preview = content;
    }

    /// Asks for a new preview when the selection changed.
    pub fn sync_preview(&mut self) {
        let wanted = self.preview_on || self.info;
        let target = self.selected_target().filter(|_| wanted);
        if target == self.previewed {
            return;
        }
        self.scroll = 0;
        self.show_preview(Content::default());
        if let Some(target) = &target
            && !self.workers.preview(target.clone())
        {
            self.message = Some("Previews stopped; restart qfm".into());
        }
        self.previewed = target;
    }

    /// Reads the folder again, for example after the editor closed.
    pub fn reload(&mut self) {
        let keep = self.selected_path();
        self.previewed = None;
        self.refresh_git();
        match self.mode {
            Mode::Browse => {
                if let Err(e) = self.load(keep.as_deref()) {
                    self.entries.clear();
                    self.refilter(None);
                    self.message = Some(format!("Cannot read folder: {e}"));
                }
            }
            Mode::Recursive(kind) => self.list_recursive(kind),
            Mode::Search => self.run_search(),
            Mode::Jump => self.list_jumps(),
        }
    }

    fn refresh_git(&mut self) {
        self.git = None;
        self.git_error = None;
        self.workers.git(&self.dir);
    }

    pub fn needs_more_text(&self) -> bool {
        self.mode == Mode::Search && self.query.chars().count() < MIN_PATTERN
    }

    pub fn open_externally(&mut self, path: &Path) {
        match desktop::open(path, self.workers.reporter()) {
            Ok(()) => self.done = Some(format!("Opening {}", path.display())),
            Err(e) => self.message = Some(e),
        }
    }

    pub fn open_in_code(&mut self, dir: &Path) {
        match desktop::code(dir, self.workers.reporter()) {
            Ok(()) => self.done = Some(format!("Opening VS Code on {}", dir.display())),
            Err(e) => self.message = Some(e),
        }
    }

    pub fn copy_paths(&mut self, paths: &[PathBuf], windows: bool) {
        match desktop::copy(paths, windows) {
            Ok(text) => self.done = Some(format!("Copied {text}")),
            Err(e) => self.message = Some(e),
        }
    }

    pub fn row_count(&self) -> usize {
        match self.mode {
            Mode::Search => self.matches.len(),
            _ => self.visible.len(),
        }
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        let index = *self.visible.get(self.list.selected()?)?;
        self.entries.get(index)
    }

    fn selected_match(&self) -> Option<&Match> {
        self.matches.get(self.list.selected()?)
    }

    fn selected_path(&self) -> Option<PathBuf> {
        self.selected_entry().map(|e| e.path.clone())
    }

    fn selected_target(&self) -> Option<Target> {
        let (path, line) = match self.mode {
            Mode::Search => {
                let found = self.selected_match()?;
                (found.path.clone(), Some(found.line))
            }
            _ => (self.selected_path()?, None),
        };
        let area = if !self.info && picture::is_image(&path) {
            self.preview_area
        } else {
            Size::ZERO
        };
        Some(Target {
            path,
            line,
            show: self.show,
            info: self.info,
            area,
        })
    }

    /// The selected item, or the current folder when the list is empty.
    fn current_path(&self) -> PathBuf {
        self.selected_target()
            .map_or_else(|| self.dir.clone(), |target| target.path)
    }

    fn copy(&self, windows: bool) -> Effect {
        let paths = if self.marked.is_empty() {
            vec![self.current_path()]
        } else {
            self.marked.iter().cloned().collect()
        };
        Effect::Copy { paths, windows }
    }

    /// The rows of a search are matches, not the entries of the folder list.
    fn can_mark(&mut self) -> bool {
        if self.mode == Mode::Search {
            self.message = Some("Marking is not available in content search".into());
        }
        self.mode != Mode::Search
    }

    /// Marks the rows that the filter shows, or takes their marks away when all have one.
    fn mark_all(&mut self) {
        if !self.can_mark() {
            return;
        }
        let shown: Vec<PathBuf> = self
            .visible
            .iter()
            .map(|&i| self.entries[i].path.clone())
            .collect();
        if shown.iter().all(|path| self.marked.contains(path)) {
            for path in &shown {
                self.marked.remove(path);
            }
        } else {
            self.marked.extend(shown);
        }
    }

    /// Marked items that the filter hides.
    pub fn marked_out_of_sight(&self) -> usize {
        if self.marked.is_empty() {
            return 0;
        }
        let shown = self.visible.iter().map(|&i| &self.entries[i].path);
        self.marked.len() - shown.filter(|path| self.marked.contains(*path)).count()
    }

    fn toggle_mark(&mut self) {
        if !self.can_mark() {
            return;
        }
        let Some(path) = self.selected_path() else {
            return;
        };
        if !self.marked.remove(&path) {
            self.marked.insert(path);
        }
        self.select(self.position() + 1);
    }

    /// Adds up the marked folders, or else the one under the cursor.
    fn measure(&mut self) {
        let chosen =
            |e: &&Entry| e.is_dir && (self.marked.contains(&e.path) || self.marked.is_empty());
        let dirs: Vec<PathBuf> = if self.mode == Mode::Search {
            Vec::new()
        } else if self.marked.is_empty() {
            self.selected_entry()
                .into_iter()
                .filter(chosen)
                .map(|e| e.path.clone())
                .collect()
        } else {
            let marked = self.entries.iter().filter(chosen);
            marked.map(|e| e.path.clone()).collect()
        };
        if dirs.is_empty() {
            self.message = Some("Select a folder to see its size".into());
            return;
        }
        self.measure_job += 1;
        self.measuring = Some(self.workers.measure(self.measure_job, dirs));
    }

    fn measured(&mut self, totals: Vec<(PathBuf, Total)>) {
        self.measuring = None;
        let unreadable: usize = totals.iter().map(|(_, total)| total.unreadable).sum();
        let sum = Total {
            bytes: totals.iter().map(|(_, total)| total.bytes).sum(),
            unreadable,
        };
        if unreadable > 0 {
            self.message = Some(format!(
                "{unreadable} items could not be read; the size is more than {}",
                sum.label()
            ));
        } else {
            self.done = Some(format!("{} in {} folders", sum.label(), totals.len()));
        }
        self.totals.extend(totals);
    }

    pub fn is_measuring(&self) -> bool {
        self.measuring.is_some()
    }

    fn stop_measuring(&mut self) {
        self.measure_job += 1;
        self.measuring = None;
    }

    fn list_jumps(&mut self) {
        self.remember_cursor();
        self.stop_jobs();
        self.mode = Mode::Jump;
        self.entries.clear();
        self.refilter(None);
        self.busy = true;
        self.workers.folders(self.job);
    }

    /// Works on the marked items, or else on the one under the cursor.
    fn plan_fix(&mut self) {
        if self.refuse_while_running() {
            return;
        }
        let roots: Vec<PathBuf> = if self.marked.is_empty() {
            self.selected_target()
                .map(|target| target.path)
                .into_iter()
                .collect()
        } else {
            self.marked.iter().cloned().collect()
        };
        if roots.is_empty() {
            self.message = Some("Nothing is selected".into());
            return;
        }
        self.fix_job += 1;
        let scan = self.workers.plan_permissions(self.fix_job, roots.clone());
        self.set_fix(Some(Fix::Scanning { roots, _scan: scan }));
    }

    fn planned(&mut self, plan: Plan) {
        let Some(Fix::Scanning { roots, .. }) = self.fix.take() else {
            return;
        };
        if plan.too_many {
            self.message = Some(format!(
                "More than {} items would change; choose a smaller folder",
                perms::LIMIT
            ));
        } else if !plan.changes.is_empty() {
            self.set_fix(Some(Fix::Confirm { roots, plan }));
        } else if plan.unreadable > 0 || plan.hard_linked > 0 {
            self.message = Some(format!(
                "Nothing changed: {} unreadable, {} hard-linked",
                plan.unreadable, plan.hard_linked
            ));
        } else {
            self.done = Some("Permissions are already right".into());
        }
    }

    /// A yes counts only when the user could read what it is for.
    fn is_unread_yes(&mut self, action: Action) -> bool {
        let unread = matches!(action, Action::Type('y' | 'Y')) && !self.question_shown;
        if unread {
            self.message = Some("Make the terminal larger to see the whole question".into());
        }
        unread
    }

    fn handle_in_fix(&mut self, action: Action) -> Effect {
        if matches!(self.fix, Some(Fix::Confirm { .. })) && self.is_unread_yes(action) {
            return Effect::None;
        }
        match (&self.fix, action) {
            (Some(Fix::Applying), _) => {
                self.message = Some("Wait until the permissions are changed".into());
            }
            (_, Action::Quit) => return Effect::Quit { cwd: None },
            (Some(Fix::Confirm { .. }), Action::Type('y' | 'Y')) => {
                if let Some(Fix::Confirm { plan, .. }) = self.fix.take() {
                    self.workers.fix_permissions(plan.changes);
                    self.set_fix(Some(Fix::Applying));
                }
            }
            (Some(Fix::Confirm { .. }), Action::Type('n' | 'N') | Action::Back)
            | (Some(Fix::Scanning { .. }), Action::Back) => {
                self.fix_job += 1;
                self.set_fix(None);
                self.done = Some("Nothing was changed".into());
            }
            _ => {}
        }
        Effect::None
    }

    fn set_fix(&mut self, fix: Option<Fix>) {
        self.fix = fix;
        self.popup_changed();
    }

    /// An image is not part of the cell grid, so the screen is cleared.
    fn popup_changed(&mut self) {
        self.repaint |= matches!(self.preview, Content::Image { .. });
    }

    /// A graphics protocol would draw the image over the popup.
    pub fn has_popup(&self) -> bool {
        self.help.is_some()
            || matches!(self.fix, Some(Fix::Confirm { .. }))
            || matches!(self.ask, Some(Ask::Trash(_)))
    }

    fn fixed(&mut self, outcome: perms::Outcome) {
        self.set_fix(None);
        self.marked.clear();
        self.reload();
        match outcome.first_error {
            Some(error) => {
                self.message = Some(format!(
                    "Changed {}, failed {}: {error}",
                    outcome.changed, outcome.failed
                ));
            }
            None => self.done = Some(format!("Changed {} items", outcome.changed)),
        }
    }

    fn position(&self) -> usize {
        self.list.selected().unwrap_or(0)
    }

    fn select(&mut self, row: usize) {
        let last = self.row_count().checked_sub(1);
        self.list.select(last.map(|last| row.min(last)));
    }

    fn select_path(&mut self, path: &Path) {
        let row = self
            .visible
            .iter()
            .position(|&i| self.entries[i].path == path);
        if let Some(row) = row {
            self.select(row);
        }
    }

    /// Shows `dir`. On failure the current folder stays on screen.
    fn enter(&mut self, dir: PathBuf, select: Option<&Path>) -> io::Result<()> {
        let folder = listing::read_folder(&dir, self.show)?;
        self.remember_cursor();
        self.stop_jobs();
        self.stop_measuring();
        self.marked.clear();
        self.dir = dir;
        self.mode = Mode::Browse;
        self.query.clear();
        self.refresh_git();
        let remembered = self.state.cursor(&self.dir);
        self.list.select(None);
        self.show(folder, select.or(remembered.as_deref()));
        Ok(())
    }

    fn load(&mut self, select: Option<&Path>) -> io::Result<()> {
        let folder = listing::read_folder(&self.dir, self.show)?;
        self.show(folder, select);
        Ok(())
    }

    fn show(&mut self, folder: listing::Folder, select: Option<&Path>) {
        self.listing += 1;
        self.unreadable_folder = false;
        self.totals.clear();
        self.entries = folder.entries;
        self.sort.apply(&mut self.entries);
        // An item that left the list loses its mark, so that no action works on it unseen.
        if !self.marked.is_empty() {
            let listed: BTreeSet<&PathBuf> = self.entries.iter().map(|e| &e.path).collect();
            self.marked.retain(|path| listed.contains(path));
        }
        self.refilter(select);
        self.notice = None;
        self.report_unreadable(folder.unreadable);
    }

    fn report_unreadable(&mut self, count: usize) {
        if count > 0 {
            self.notice = Some(format!("{count} items could not be read"));
        }
    }

    fn refilter(&mut self, select: Option<&Path>) {
        self.visible = filter::fuzzy(&self.query, &self.entries);
        // When the item is gone, the cursor stays on its row.
        self.select(select.map_or(0, |_| self.position()));
        if let Some(path) = select {
            self.select_path(path);
        }
    }

    fn query_changed(&mut self) {
        match self.mode {
            Mode::Search => self.run_search(),
            _ => self.refilter(None),
        }
    }

    fn stop_jobs(&mut self) {
        self.job += 1;
        self.walk = None;
        self.search = None;
        self.busy = false;
        self.notice = None;
        self.matches.clear();
    }

    fn open(&mut self) -> Effect {
        match self.selected_entry() {
            Some(entry) if entry.is_dir && self.mode != Mode::Search => {
                let path = entry.path.clone();
                let result = path.canonicalize().and_then(|dir| self.enter(dir, None));
                if let Err(e) = result {
                    self.message = Some(format!("Cannot open folder: {e}"));
                }
                Effect::None
            }
            _ => self.view(),
        }
    }

    /// The viewer of the file, or else the editor. A search result is a line for the editor.
    fn view(&mut self) -> Effect {
        if let Some(Target {
            path, line: None, ..
        }) = self.selected_target()
            && let Some(command) = self.viewers.command(&path)
            && path.is_file()
        {
            let command = command.to_vec();
            return Effect::View { command, path };
        }
        self.edit()
    }

    fn edit(&mut self) -> Effect {
        match self.selected_target() {
            Some(Target { path, line, .. }) if path.is_file() => Effect::Edit { path, line },
            Some(_) => {
                self.message = Some("Not a file".into());
                Effect::None
            }
            None => Effect::None,
        }
    }

    fn parent(&mut self) {
        if self.mode != Mode::Browse {
            self.leave_mode();
            return;
        }
        let Some(parent) = self.dir.parent().map(Path::to_owned) else {
            return;
        };
        let child = self.dir.clone();
        if let Err(e) = self.enter(parent, Some(&child)) {
            self.message = Some(format!("Cannot open folder: {e}"));
        }
    }

    pub fn question_mark_is_help(&self) -> bool {
        self.query.is_empty() && self.mode != Mode::Search
    }

    fn show_help(&mut self, open: bool) {
        self.help = open.then_some(0);
        self.popup_changed();
    }

    /// The popup takes all keys: the arrows scroll it, and any other key closes it.
    fn handle_in_help(&mut self, action: Action) -> Effect {
        match action {
            Action::Move(step) => {
                self.help = self.help.map(|row| row.saturating_add_signed(step as i16));
            }
            Action::Quit => return Effect::Quit { cwd: None },
            _ => self.show_help(false),
        }
        Effect::None
    }

    fn toggle_preview(&mut self) {
        self.preview_on = !self.preview_on;
        self.done = Some(if self.preview_on {
            "Preview on (needs 80 columns)".into()
        } else {
            "Preview off".into()
        });
    }

    fn back(&mut self) -> Effect {
        if self.running.is_some() {
            // The report comes when the task has stopped.
            self.cancel_running();
        } else if self.measuring.is_some() {
            self.stop_measuring();
        } else if self.info {
            self.info = false;
        } else if !self.marked.is_empty() {
            self.marked.clear();
        } else if self.mode != Mode::Browse {
            self.leave_mode();
        } else if !self.query.is_empty() {
            self.query.clear();
            self.refilter(None);
        } else if self.held.take().is_some() {
            self.done = Some("Nothing was copied or moved".into());
        } else {
            return Effect::Quit { cwd: None };
        }
        Effect::None
    }

    fn leave_mode(&mut self) {
        self.stop_jobs();
        self.marked.clear();
        self.mode = Mode::Browse;
        self.query.clear();
        self.entries.clear();
        self.visible.clear();
        self.reload();
        if let Some(path) = self.state.cursor(&self.dir) {
            self.select_path(&path);
        }
    }

    fn list_recursive(&mut self, kind: Kind) {
        self.remember_cursor();
        self.stop_jobs();
        if matches!(self.mode, Mode::Search | Mode::Jump) {
            self.query.clear();
        }
        self.mode = Mode::Recursive(kind);
        self.entries.clear();
        self.refilter(None);
        self.busy = true;
        self.walk = Some(
            self.workers
                .walk(self.job, &self.dir, kind, self.show.hidden()),
        );
    }

    fn start_search_mode(&mut self) {
        self.remember_cursor();
        self.stop_jobs();
        self.mode = Mode::Search;
        self.query.clear();
        self.list.select(None);
    }

    fn run_search(&mut self) {
        self.stop_jobs();
        self.list.select(None);
        self.previewed = None;
        if self.needs_more_text() {
            return;
        }
        match self
            .workers
            .search(self.job, &self.dir, &self.query, self.show.hidden())
        {
            Ok(search) => {
                self.search = Some(search);
                self.busy = true;
            }
            Err(e) => self.message = Some(e),
        }
    }

    fn resort(&mut self) {
        // These lists keep the order of `rg` and `zoxide`.
        if matches!(self.mode, Mode::Search | Mode::Jump) {
            return;
        }
        self.sort = self.sort.next();
        let keep = self.selected_path();
        self.sort.apply(&mut self.entries);
        self.refilter(keep.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc::Receiver;

    use ratatui_image::picker::Picker;

    use super::*;

    pub(super) fn app() -> (tempfile::TempDir, App) {
        let (tmp, app, _) = app_with_events();
        (tmp, app)
    }

    pub(super) fn app_with_events() -> (tempfile::TempDir, App, Receiver<Event>) {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("sub")).unwrap();
        fs::write(tmp.path().join("sub/inner.txt"), "x").unwrap();
        fs::write(tmp.path().join("a.txt"), "x").unwrap();
        let (workers, events) = Workers::new(Picker::halfblocks());
        let app = App::new(tmp.path(), workers, State::default()).unwrap();
        (tmp, app, events)
    }

    fn selected(app: &App) -> &str {
        &app.selected_entry().unwrap().name
    }

    #[test]
    fn parent_keeps_the_cursor_on_the_folder_left() {
        let (_tmp, mut app) = app();
        app.handle(Action::Open);
        assert_eq!(selected(&app), "inner.txt");
        app.handle(Action::Parent);
        assert_eq!(selected(&app), "sub");
    }

    #[test]
    fn open_on_a_file_asks_for_the_editor() {
        let (_tmp, mut app) = app();
        app.handle(Action::Last);
        let path = app.dir.join("a.txt");
        assert_eq!(app.handle(Action::Open), Effect::Edit { path, line: None });
    }

    #[test]
    fn back_clears_the_filter_before_it_quits() {
        let (_tmp, mut app) = app();
        app.handle(Action::Type('a'));
        assert_eq!(app.row_count(), 1);
        assert_eq!(app.handle(Action::Back), Effect::None);
        assert_eq!(app.row_count(), 2);
        assert_eq!(app.handle(Action::Back), Effect::Quit { cwd: None });
    }

    #[test]
    fn open_and_copy_use_the_selection() {
        let (_tmp, mut app) = app();
        let path = app.dir.join("sub");
        assert_eq!(app.handle(Action::Launch), Effect::Open(path));
        app.handle(Action::Type('#'));
        let path = app.dir.clone();
        let copy = Effect::Copy {
            paths: vec![path],
            windows: true,
        };
        assert_eq!(app.handle(Action::CopyWindowsPath), copy);
    }

    #[test]
    fn escape_closes_the_info_before_it_quits() {
        let (_tmp, mut app) = app();
        app.handle(Action::ToggleInfo);
        assert_eq!(app.handle(Action::Back), Effect::None);
        assert!(!app.info);
        let dir = app.dir.clone();
        assert_eq!(app.handle(Action::Code), Effect::Code(dir));
    }

    #[test]
    fn the_help_takes_the_keys_until_it_closes() {
        let (_tmp, mut app) = app();
        app.handle(Action::Type('?'));
        assert_eq!(app.help, Some(0));
        app.handle(Action::Move(1));
        assert_eq!(app.help, Some(1));
        assert_eq!(app.handle(Action::Back), Effect::None);
        assert_eq!((app.help, app.query.as_str()), (None, ""));
        app.handle(Action::Type('a'));
        app.handle(Action::Type('?'));
        assert_eq!((app.help, app.query.as_str()), (None, "a?"));
    }

    #[test]
    fn a_search_row_cannot_be_marked() {
        let (_tmp, mut app) = app();
        app.handle(Action::Search);
        app.handle(Action::Mark);
        assert!(app.marked.is_empty() && app.message.is_some());
    }

    #[test]
    fn mark_all_follows_the_filter_and_toggles() {
        let (_tmp, mut app) = app();
        app.handle(Action::MarkAll);
        assert_eq!(app.marked.len(), 2);
        app.handle(Action::MarkAll);
        assert!(app.marked.is_empty());
        app.handle(Action::Type('a'));
        app.handle(Action::MarkAll);
        assert_eq!(app.marked, BTreeSet::from([app.dir.join("a.txt")]));
    }

    #[test]
    fn hidden_items_lose_their_mark_and_filtered_ones_are_counted() {
        let (tmp, mut app) = app();
        fs::write(tmp.path().join(".hid"), "").unwrap();
        app.reload();
        app.handle(Action::MarkAll);
        app.handle(Action::ToggleHidden);
        assert_eq!((app.marked.len(), app.marked_out_of_sight()), (2, 0));
        app.handle(Action::Type('a'));
        assert_eq!((app.marked.len(), app.marked_out_of_sight()), (2, 1));
    }

    #[test]
    fn marks_choose_the_paths_to_copy() {
        let (_tmp, mut app) = app();
        app.handle(Action::Mark);
        app.handle(Action::Mark);
        let paths = vec![app.dir.join("a.txt"), app.dir.join("sub")];
        let copy = Effect::Copy {
            paths,
            windows: false,
        };
        assert_eq!(app.handle(Action::CopyPath), copy);
        assert_eq!(app.handle(Action::Back), Effect::None);
        assert!(app.marked.is_empty());
    }

    #[test]
    fn change_dir_returns_the_current_folder() {
        let (_tmp, mut app) = app();
        app.handle(Action::Open);
        let cwd = Some(app.dir.clone());
        assert_eq!(app.handle(Action::ChangeDir), Effect::Quit { cwd });
    }

    #[test]
    fn incomplete_results_stay_reported_after_a_key() {
        let (_tmp, mut app) = app();
        app.message = Some("editor failed".into());
        let summary = listing::WalkSummary {
            unreadable: 1,
            truncated: false,
        };
        app.apply(Event::WalkDone(app.job, summary));
        assert_eq!(app.message.as_deref(), Some("editor failed"));
        app.handle(Action::Move(1));
        assert_eq!(app.notice.as_deref(), Some("1 items could not be read"));
    }

    #[test]
    fn a_change_on_disk_shows_and_keeps_the_cursor_and_the_marks() {
        let (tmp, mut app, events) = app_with_events();
        app.handle(Action::Mark);
        fs::write(tmp.path().join("0-first.txt"), "").unwrap();
        app.next_refresh = Instant::now();
        app.tick();
        while app.refreshing {
            app.apply(events.recv().unwrap());
        }
        assert_eq!((app.row_count(), selected(&app)), (3, "a.txt"));
        assert_eq!(app.marked.len(), 1);
        fs::remove_file(tmp.path().join("a.txt")).unwrap();
        app.reload();
        assert_eq!(selected(&app), "0-first.txt", "the cursor keeps its row");
    }

    #[test]
    fn an_old_refresh_does_not_undo_a_newer_list() {
        let (_tmp, mut app) = app();
        let old = Refresh {
            listing: app.listing,
            folder: Ok(listing::Folder {
                entries: Vec::new(),
                unreadable: 0,
            }),
            took: Duration::ZERO,
        };
        app.reload();
        app.apply(Event::Refreshed(old));
        assert_eq!(app.row_count(), 2);
    }

    #[test]
    fn folders_remember_their_cursor() {
        let (tmp, mut app) = app();
        app.handle(Action::Last);
        app.handle(Action::NextSort);
        app.handle(Action::ListFiles);
        let (workers, _) = Workers::new(Picker::halfblocks());
        let app = App::new(tmp.path(), workers, app.into_state()).unwrap();
        assert_eq!((selected(&app), app.sort), ("a.txt", Sort::Size));
    }

    #[test]
    fn measures_the_folder_under_the_cursor() {
        let (_tmp, mut app, events) = app_with_events();
        app.handle(Action::Measure);
        while app.is_measuring() {
            app.apply(events.recv().unwrap());
        }
        assert_eq!(app.totals[&app.dir.join("sub")].bytes, 1);
        app.handle(Action::Last);
        app.handle(Action::Measure);
        assert!(app.message.is_some() && !app.is_measuring());
    }

    #[test]
    fn a_folder_that_vanished_is_reported() {
        let (tmp, mut app) = app();
        fs::remove_dir_all(tmp.path().join("sub")).unwrap();
        app.handle(Action::Open);
        assert!(app.message.is_some());
    }
}
