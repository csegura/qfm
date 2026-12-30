//! Which key does what: the defaults, and the changes from the user's file.

use std::fmt;
use std::io::{self, ErrorKind};
use std::path::PathBuf;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::dirs;
use crate::viewers::{self, Viewers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Type(char),
    Erase,
    Move(isize),
    Page(isize),
    First,
    Last,
    /// Enter, which also confirms a name.
    Open,
    /// The right arrow.
    Into,
    Parent,
    Edit,
    ChangeDir,
    ListDirs,
    ListFiles,
    Search,
    Launch,
    CopyPath,
    CopyWindowsPath,
    Code,
    ToggleInfo,
    TogglePreview,
    Help,
    Mark,
    MarkAll,
    FixPermissions,
    New,
    Rename,
    HoldCopy,
    HoldMove,
    Put,
    Trash,
    Jump,
    Measure,
    ToggleHidden,
    NextSort,
    ScrollPreview(isize),
    Back,
    Quit,
}

/// The name in the user's file, the action and its default keys.
pub const TABLE: &[(&str, Action, &str)] = &[
    ("up", Action::Move(-1), "up"),
    ("down", Action::Move(1), "down"),
    ("page-up", Action::Page(-1), "pageup"),
    ("page-down", Action::Page(1), "pagedown"),
    ("first", Action::First, "home"),
    ("last", Action::Last, "end"),
    ("into", Action::Into, "right"),
    ("parent", Action::Parent, "left"),
    ("jump", Action::Jump, "alt+z"),
    ("mark", Action::Mark, "tab, insert"),
    ("mark-all", Action::MarkAll, "ctrl+a"),
    ("new", Action::New, "ctrl+n"),
    ("rename", Action::Rename, "f2, alt+r"),
    ("take-to-copy", Action::HoldCopy, "alt+w"),
    ("take-to-move", Action::HoldMove, "alt+x"),
    ("put", Action::Put, "alt+v"),
    ("trash", Action::Trash, "delete"),
    ("permissions", Action::FixPermissions, "alt+m"),
    ("edit", Action::Edit, "ctrl+e"),
    ("open-with-default", Action::Launch, "ctrl+o"),
    ("vscode", Action::Code, "alt+c"),
    ("copy-path", Action::CopyPath, "ctrl+y"),
    ("copy-windows-path", Action::CopyWindowsPath, "alt+y"),
    ("info", Action::ToggleInfo, "alt+i"),
    ("folder-size", Action::Measure, "alt+s"),
    ("list-folders", Action::ListDirs, "ctrl+d"),
    ("list-files", Action::ListFiles, "ctrl+f"),
    ("search", Action::Search, "ctrl+g"),
    // Some terminals keep F1, so it is not the first one, which the footer shows.
    ("help", Action::Help, "alt+k, f1"),
    ("preview", Action::TogglePreview, "alt+p"),
    // Windows Terminal and tmux often keep Alt with an arrow for their panes.
    ("preview-up", Action::ScrollPreview(-1), "shift+up, alt+up"),
    (
        "preview-down",
        Action::ScrollPreview(1),
        "shift+down, alt+down",
    ),
    ("hidden", Action::ToggleHidden, "alt+h"),
    ("sort", Action::NextSort, "ctrl+s"),
    ("change-dir", Action::ChangeDir, "ctrl+x"),
    ("quit", Action::Quit, "ctrl+q, ctrl+c"),
];

const NAMED: &[(&str, &str, KeyCode)] = &[
    ("up", "Up", KeyCode::Up),
    ("down", "Down", KeyCode::Down),
    ("left", "Left", KeyCode::Left),
    ("right", "Right", KeyCode::Right),
    ("pageup", "PgUp", KeyCode::PageUp),
    ("pagedown", "PgDn", KeyCode::PageDown),
    ("home", "Home", KeyCode::Home),
    ("end", "End", KeyCode::End),
    ("insert", "Ins", KeyCode::Insert),
    ("delete", "Del", KeyCode::Delete),
    ("tab", "Tab", KeyCode::Tab),
    ("space", "Space", KeyCode::Char(' ')),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    code: KeyCode,
    modifiers: KeyModifiers,
}

impl Key {
    fn parse(text: &str) -> Result<Self, String> {
        let mut rest = text;
        let mut modifiers = KeyModifiers::NONE;
        'prefix: loop {
            for (name, modifier) in [
                ("ctrl+", KeyModifiers::CONTROL),
                ("alt+", KeyModifiers::ALT),
                ("shift+", KeyModifiers::SHIFT),
            ] {
                let start = rest.get(..name.len()).unwrap_or_default();
                if start.eq_ignore_ascii_case(name) {
                    modifiers |= modifier;
                    rest = &rest[name.len()..];
                    continue 'prefix;
                }
            }
            break;
        }
        let lower = rest.to_ascii_lowercase();
        let named = NAMED.iter().find(|(name, ..)| *name == lower);
        let mut letters = rest.chars();
        let code = match (named, letters.next(), letters.next()) {
            (Some((_, _, code)), ..) => *code,
            (_, Some(letter), None) => KeyCode::Char(letter),
            _ => lower
                .strip_prefix('f')
                .and_then(|number| number.parse().ok())
                .filter(|number| (1..=12).contains(number))
                .map(KeyCode::F)
                .ok_or_else(|| format!("unknown key '{text}'"))?,
        };
        let ctrl = modifiers.contains(KeyModifiers::CONTROL);
        let code = match code {
            KeyCode::Char(letter) if ctrl => KeyCode::Char(letter.to_ascii_lowercase()),
            code => code,
        };
        let key = Self { code, modifiers };
        match key.problem() {
            Some(problem) => Err(format!("'{text}' {problem}")),
            None => Ok(key),
        }
    }

    /// Why a terminal cannot send this key, or sends it as another one.
    fn problem(self) -> Option<&'static str> {
        let has = |modifier| self.modifiers.contains(modifier);
        let (ctrl, alt) = (has(KeyModifiers::CONTROL), has(KeyModifiers::ALT));
        match self.code {
            KeyCode::Char(_) if has(KeyModifiers::SHIFT) => {
                Some("needs a capital letter instead of shift")
            }
            KeyCode::Char(_) if !ctrl && !alt => Some("needs ctrl or alt, because letters filter"),
            KeyCode::Char('i' | 'm' | '[') if ctrl => Some("arrives as Tab, Enter or Esc"),
            KeyCode::Char(letter) if ctrl && !letter.is_ascii_lowercase() && letter != ' ' => {
                Some("does not work: ctrl needs a letter from a to z")
            }
            KeyCode::Char('[' | 'O') => Some("is the start of other keys"),
            KeyCode::Tab if ctrl || alt => Some("does not arrive, or arrives as Tab"),
            KeyCode::F(3) if !self.modifiers.is_empty() => Some("is misread; use f3 alone"),
            _ => None,
        }
    }

    fn from_event(event: KeyEvent) -> Self {
        let used = KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT;
        let mut modifiers = event.modifiers & used;
        let code = match event.code {
            // The letter itself says if it is a capital.
            KeyCode::Char(letter) => {
                modifiers.remove(KeyModifiers::SHIFT);
                KeyCode::Char(if modifiers.contains(KeyModifiers::CONTROL) {
                    letter.to_ascii_lowercase()
                } else {
                    letter
                })
            }
            KeyCode::BackTab => {
                modifiers |= KeyModifiers::SHIFT;
                KeyCode::Tab
            }
            code => code,
        };
        Self { code, modifiers }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (modifier, name) in [
            (KeyModifiers::CONTROL, "Ctrl+"),
            (KeyModifiers::ALT, "Alt+"),
            (KeyModifiers::SHIFT, "Shift+"),
        ] {
            if self.modifiers.contains(modifier) {
                f.write_str(name)?;
            }
        }
        if let Some((_, label, _)) = NAMED.iter().find(|(.., code)| *code == self.code) {
            return f.write_str(label);
        }
        match self.code {
            KeyCode::Char(letter) if self.modifiers.contains(KeyModifiers::CONTROL) => {
                write!(f, "{}", letter.to_ascii_uppercase())
            }
            code => write!(f, "{code}"),
        }
    }
}

pub struct Keymap {
    bound: Vec<(Key, Action)>,
}

impl Default for Keymap {
    fn default() -> Self {
        Self::with_changes("").0
    }
}

impl Keymap {
    /// Applies the lines `action = key, key` of the user's file to the defaults. A wrong line
    /// changes nothing and is reported.
    pub fn with_changes(text: &str) -> (Self, Vec<String>) {
        let mut changes: Vec<(Action, Vec<Key>)> = Vec::new();
        let mut problems = Vec::new();
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || Viewers::is_line(line) {
                continue;
            }
            match change(line, &changes) {
                Ok(change) => changes.push(change),
                Err(e) => problems.push(format!("line {}: {e}", number + 1)),
            }
        }
        let taken: Vec<Key> = changes.iter().flat_map(|(_, keys)| keys.clone()).collect();
        let bound = TABLE
            .iter()
            .flat_map(|&(_, action, defaults)| {
                let changed = changes.iter().find(|(changed, _)| *changed == action);
                let keys = match changed {
                    Some((_, keys)) => keys.clone(),
                    // A key that the user gave to another action is no longer a default.
                    None => parse_keys(defaults)
                        .into_iter()
                        .flatten()
                        .filter(|key| !taken.contains(key))
                        .collect(),
                };
                keys.into_iter().map(move |key| (key, action))
            })
            .collect();
        (Self { bound }, problems)
    }

    pub fn action(&self, event: KeyEvent) -> Option<Action> {
        if event.kind == KeyEventKind::Release {
            return None;
        }
        // These also answer questions, so they always work.
        match event.code {
            KeyCode::Enter => return Some(Action::Open),
            KeyCode::Esc => return Some(Action::Back),
            KeyCode::Backspace => return Some(Action::Erase),
            _ => {}
        }
        let key = Key::from_event(event);
        let find = |key: Key| {
            let found = self.bound.iter().find(|(bound, _)| *bound == key);
            found.map(|(_, action)| *action)
        };
        find(key).or_else(|| match key.code {
            KeyCode::Char(letter) if key.modifiers.is_empty() => Some(Action::Type(letter)),
            KeyCode::Char(_) => None,
            // For example, Ctrl+Up works like Up.
            code => find(Key {
                code,
                modifiers: KeyModifiers::NONE,
            }),
        })
    }

    /// The keys of an action as text, the preferred one first.
    pub fn labels(&self, action: Action) -> Vec<String> {
        self.bound
            .iter()
            .filter(|(_, bound)| *bound == action)
            .map(|(key, _)| key.to_string())
            .collect()
    }

    pub fn label(&self, action: Action) -> String {
        let first = self.labels(action).into_iter().next();
        first.unwrap_or_else(|| "(no key)".to_owned())
    }
}

fn change(line: &str, earlier: &[(Action, Vec<Key>)]) -> Result<(Action, Vec<Key>), String> {
    let (name, keys) = line.split_once('=').ok_or("write: action = key, key")?;
    let name = name.trim();
    let (_, action, _) = TABLE
        .iter()
        .find(|(known, ..)| *known == name)
        .ok_or_else(|| format!("unknown action '{name}'"))?;
    if earlier.iter().any(|(changed, _)| changed == action) {
        return Err(format!("'{name}' is there twice"));
    }
    let keys = keys.trim();
    let keys = if keys.eq_ignore_ascii_case("none") {
        Vec::new()
    } else {
        parse_keys(keys)
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?
    };
    if let Some(key) = keys
        .iter()
        .find(|key| earlier.iter().any(|(_, used)| used.contains(key)))
    {
        return Err(format!("{key} already has another action"));
    }
    Ok((*action, keys))
}

fn parse_keys(text: &str) -> Vec<Result<Key, String>> {
    text.split(',').map(|key| Key::parse(key.trim())).collect()
}

pub fn file() -> Option<PathBuf> {
    dirs::base("XDG_CONFIG_HOME", ".config").map(|dir| dir.join("qfm/keys.conf"))
}

/// Reads the user's file. The text describes what is wrong with it.
pub fn load() -> (Keymap, Viewers, Option<String>) {
    let none = |problem| (Keymap::default(), Viewers::default(), problem);
    let Some(path) = file() else {
        return none(None);
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        // A link to a file that is gone is a mistake, and no file is not.
        Err(e) if e.kind() == ErrorKind::NotFound && path.symlink_metadata().is_err() => {
            return none(None);
        }
        Err(e) => return none(Some(unreadable(&path.display(), &e))),
    };
    let (keymap, mut problems) = Keymap::with_changes(&text);
    let (viewers, wrong) = Viewers::parse(&text);
    problems.extend(wrong.iter().map(|(line, e)| format!("line {line}: {e}")));
    let more = match problems.len() {
        0 => return (keymap, viewers, None),
        1 => String::new(),
        count => format!(" (and {} more)", count - 1),
    };
    let problem = format!("keys.conf {}{more}", problems[0]);
    (keymap, viewers, Some(problem))
}

fn unreadable(path: &dyn fmt::Display, error: &io::Error) -> String {
    format!("Cannot read {path}: {error}")
}

/// A file with all defaults as comments, to start from.
pub fn template() -> String {
    let path = file().map_or_else(
        || "~/.config/qfm/keys.conf".to_owned(),
        |path| path.display().to_string(),
    );
    let mut text = format!(
        "# Keys of qfm. Save this as {path}, then remove the # of a line to change it.
#
# action = key, key     replaces the default keys of the action
# action = none         takes its keys away
#
# Keys: a letter with ctrl+ or alt+, tab, shift+tab, and with or without ctrl+, alt+ or shift+:
# f1 to f12, up, down, left, right, pageup, pagedown, home, end, insert, delete.
# Enter, Esc, Backspace and ? cannot be changed.

",
    );
    for (name, _, keys) in TABLE {
        text.push_str(&format!("# {name} = {keys}\n"));
    }
    text.push_str(viewers::TEMPLATE);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(keymap: &Keymap, code: KeyCode, modifiers: KeyModifiers) -> Option<Action> {
        keymap.action(KeyEvent::new(code, modifiers))
    }

    #[test]
    fn all_defaults_are_valid_and_different() {
        let keymap = Keymap::default();
        let count: usize = TABLE.iter().map(|(.., keys)| keys.split(',').count()).sum();
        assert_eq!(keymap.bound.len(), count);
        for (i, (key, _)) in keymap.bound.iter().enumerate() {
            assert!(keymap.bound[i + 1..].iter().all(|(k, _)| k != key), "{key}");
        }
    }

    #[test]
    fn the_template_with_its_lines_active_gives_the_defaults() {
        let active: String = template()
            .replace(viewers::TEMPLATE, "")
            .lines()
            .skip_while(|line| !line.is_empty())
            .map(|line| format!("{}\n", line.trim_start_matches("# ")))
            .collect();
        let (keymap, problems) = Keymap::with_changes(&active);
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(keymap.bound, Keymap::default().bound);
    }

    #[test]
    fn a_change_takes_the_key_from_its_old_action() {
        let (keymap, problems) =
            Keymap::with_changes("# note\nrename = ctrl+n, Alt+R\ntrash = none\n");
        assert!(problems.is_empty(), "{problems:?}");
        let (n, ctrl, alt) = (KeyCode::Char('n'), KeyModifiers::CONTROL, KeyModifiers::ALT);
        assert_eq!(press(&keymap, n, ctrl), Some(Action::Rename));
        let capital = press(&keymap, KeyCode::Char('R'), alt | KeyModifiers::SHIFT);
        assert_eq!(capital, Some(Action::Rename));
        assert_eq!(press(&keymap, KeyCode::Char('r'), alt), None);
        assert_eq!(press(&keymap, KeyCode::Delete, KeyModifiers::NONE), None);
        assert_eq!(keymap.labels(Action::Rename), ["Ctrl+N", "Alt+R"]);
        assert_eq!(keymap.label(Action::New), "(no key)");
    }

    #[test]
    fn wrong_lines_are_reported_and_change_nothing() {
        let wrong =
            "rename\nfly = f3\nsort = x\nsort = ctrl+i\nsort = f13\nsort = \nsort = alt+é+\n";
        let (keymap, problems) = Keymap::with_changes(wrong);
        assert_eq!(problems.len(), 7, "{problems:?}");
        assert_eq!(keymap.bound, Keymap::default().bound);
        let (keymap, problems) = Keymap::with_changes("sort = f3\nhidden = f3\nsort = f4");
        assert_eq!(problems.len(), 2);
        assert_eq!(keymap.labels(Action::ToggleHidden), ["Alt+h"]);
    }

    #[test]
    fn keys_that_arrive_as_another_key_are_refused() {
        for key in [
            "ctrl+alt+m",
            "ctrl+alt+[",
            "ctrl+alt+i",
            "ctrl+tab",
            "alt+tab",
            "ctrl+1",
            "ctrl+/",
            "shift+f3",
            "alt+O",
            "alt+[",
            "alt+shift+a",
        ] {
            assert!(Key::parse(key).is_err(), "{key}");
        }
        for key in [
            "ctrl+space",
            "shift+tab",
            "shift+f5",
            "alt+o",
            "alt+1",
            "ctrl+alt+k",
        ] {
            assert!(Key::parse(key).is_ok(), "{key}");
        }
    }

    #[test]
    fn letters_and_question_keys_always_work() {
        let keymap = Keymap::default();
        let none = KeyModifiers::NONE;
        let typed = press(&keymap, KeyCode::Char('Ñ'), KeyModifiers::SHIFT);
        assert_eq!(typed, Some(Action::Type('Ñ')));
        assert_eq!(press(&keymap, KeyCode::Enter, none), Some(Action::Open));
        let ctrl_up = press(&keymap, KeyCode::Up, KeyModifiers::CONTROL);
        assert_eq!(ctrl_up, Some(Action::Move(-1)));
    }
}
