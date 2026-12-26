use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Type(char),
    Erase,
    Move(isize),
    Page(isize),
    First,
    Last,
    Open,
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
    FixPermissions,
    ToggleHidden,
    NextSort,
    ScrollPreview(isize),
    Back,
    Quit,
}

pub fn action(key: KeyEvent) -> Option<Action> {
    if key.kind == KeyEventKind::Release {
        return None;
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    Some(match key.code {
        KeyCode::Char(c) if ctrl => match c {
            'e' => Action::Edit,
            'x' => Action::ChangeDir,
            'd' => Action::ListDirs,
            'f' => Action::ListFiles,
            'g' => Action::Search,
            'o' => Action::Launch,
            'y' => Action::CopyPath,
            's' => Action::NextSort,
            'q' | 'c' => Action::Quit,
            _ => return None,
        },
        KeyCode::Char('h') if alt => Action::ToggleHidden,
        KeyCode::Char('y') if alt => Action::CopyWindowsPath,
        KeyCode::Char('c') if alt => Action::Code,
        KeyCode::Char('k') if alt => Action::Help,
        KeyCode::Char('m') if alt => Action::FixPermissions,
        KeyCode::Char('i') if alt => Action::ToggleInfo,
        KeyCode::Char('p') if alt => Action::TogglePreview,
        KeyCode::Char(c) if !alt => Action::Type(c),
        KeyCode::Up if alt => Action::ScrollPreview(-1),
        KeyCode::Down if alt => Action::ScrollPreview(1),
        KeyCode::Up => Action::Move(-1),
        KeyCode::Down => Action::Move(1),
        KeyCode::PageUp => Action::Page(-1),
        KeyCode::PageDown => Action::Page(1),
        KeyCode::Home => Action::First,
        KeyCode::End => Action::Last,
        KeyCode::Enter | KeyCode::Right => Action::Open,
        KeyCode::Left => Action::Parent,
        KeyCode::Backspace => Action::Erase,
        KeyCode::Esc => Action::Back,
        KeyCode::F(1) => Action::Help,
        KeyCode::Tab => Action::Mark,
        _ => return None,
    })
}
