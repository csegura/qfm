//! The bottom bar: mode, position, the selection or a message, and how to get help.

use std::fs::Metadata;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::{App, Fix, Mode};
use crate::keys::Action;
use crate::listing::{Entry, Kind};
use crate::ops::Task;
use crate::{text, theme};

const MARK_HINT_FROM_WIDTH: u16 = 100;

pub fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let help = if app.question_mark_is_help() {
        "?".to_owned()
    } else {
        app.keys.label(Action::Help)
    };
    let mut hint = format!(" {help} help ");
    if area.width >= MARK_HINT_FROM_WIDTH && app.mode != Mode::Search {
        hint.insert_str(0, &format!(" {} mark ", app.keys.label(Action::Mark)));
    }
    let room = Line::raw(&hint).width() as u16;
    let [left, right] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(room)]).areas(area);
    let bar = Style::new().bg(theme::BAR);
    frame.render_widget(
        Paragraph::new(status_line(app, usize::from(left.width))).style(bar),
        left,
    );
    let help = Style::new().fg(Color::Cyan).bg(theme::SEGMENT);
    frame.render_widget(Paragraph::new(hint).style(help), right);
}

fn status_line(app: &App, width: usize) -> Line<'static> {
    let (mode, color) = match app.mode {
        Mode::Browse => ("BROWSE", theme::ACCENT),
        Mode::Recursive(Kind::Dirs) => ("FOLDERS", Color::Yellow),
        Mode::Recursive(Kind::Files) => ("FILES", Color::Green),
        Mode::Search => ("SEARCH", Color::Magenta),
        Mode::Jump => ("JUMP", Color::Cyan),
    };
    let row = app.list.selected().map_or(0, |row| row + 1);
    let mut spans = vec![
        Span::styled(
            format!(" {mode} "),
            Style::new()
                .fg(Color::Black)
                .bg(color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" {row}/{} ", app.row_count()),
            Style::new().fg(Color::White).bg(theme::SEGMENT),
        ),
    ];
    if !app.marked.is_empty() {
        spans.push(Span::styled(
            match app.marked_out_of_sight() {
                0 => format!(" {} marked ", app.marked.len()),
                hidden => format!(" {} marked, {hidden} not shown ", app.marked.len()),
            },
            Style::new().fg(Color::Black).bg(theme::MARKED),
        ));
    }
    if let Some(held) = &app.held {
        let verb = if held.task == Task::Move {
            "move"
        } else {
            "copy"
        };
        spans.push(Span::styled(
            format!(" {} to {verb} ", held.paths.len()),
            Style::new().fg(Color::Black).bg(theme::ACCENT),
        ));
    }
    if let Some(work) = working(app).filter(|_| app.message.is_none()) {
        spans.push(warning(&work));
        return Line::from(spans);
    }
    let lasting: Vec<&str> = [&app.notice, &app.git_error]
        .into_iter()
        .filter_map(Option::as_deref)
        .collect();
    // The answer to the last key comes before the warnings that stay.
    if let Some(message) = &app.message {
        spans.push(warning(message));
    } else if let Some(done) = &app.done {
        spans.push(Span::styled(
            format!("  {}", text::sanitize(done)),
            Style::new().fg(Color::Green),
        ));
    } else if !lasting.is_empty() {
        spans.push(warning(&lasting.join("; ")));
    } else if let Some(entry) = app.selected_entry().filter(|_| app.mode != Mode::Search) {
        let used: usize = spans.iter().map(Span::width).sum();
        let room = width.saturating_sub(used + 2);
        let details = text::fit(&details(entry), room);
        spans.push(Span::styled(
            format!("  {}", details.trim_end()),
            Style::new().fg(Color::Gray),
        ));
    }
    Line::from(spans)
}

/// What runs in the background.
fn working(app: &App) -> Option<String> {
    match (&app.fix, &app.running) {
        (Some(Fix::Scanning { .. }), _) => Some("Checking permissions... Esc cancels".into()),
        (Some(Fix::Applying), _) => Some("Changing permissions...".into()),
        (_, Some(running)) => Some(format!("{}... Esc cancels", running.task.working())),
        _ if app.is_measuring() => Some("Adding up sizes... Esc cancels".into()),
        _ => None,
    }
}

fn warning(message: &str) -> Span<'static> {
    Span::styled(
        format!("  ! {}", text::sanitize(message)),
        Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD),
    )
}

/// Permissions, size, date and name of the selected item.
fn details(entry: &Entry) -> String {
    let permissions = entry
        .link_meta
        .as_ref()
        .map_or_else(|| "??????????".to_owned(), permissions);
    let size = if entry.is_dir {
        "folder".to_owned()
    } else if entry.unknown {
        "?".to_owned()
    } else {
        text::size(entry.size)
    };
    format!(
        "{permissions}  {size}  {}  {}",
        text::date(entry.modified),
        text::sanitize(&entry.name)
    )
}

/// The `ls -l` form, for example `-rwxr-xr-x`.
fn permissions(meta: &Metadata) -> String {
    let file_type = meta.file_type();
    let kind = [
        (file_type.is_symlink(), 'l'),
        (file_type.is_dir(), 'd'),
        (file_type.is_fifo(), 'p'),
        (file_type.is_socket(), 's'),
        (file_type.is_block_device(), 'b'),
        (file_type.is_char_device(), 'c'),
    ]
    .iter()
    .find_map(|&(is, letter)| is.then_some(letter))
    .unwrap_or('-');
    let mode = meta.permissions().mode();
    let mut bits: Vec<char> = (0..9)
        .map(|i| {
            if mode & (0o400 >> i) == 0 {
                '-'
            } else {
                ['r', 'w', 'x'][i % 3]
            }
        })
        .collect();
    // setuid, setgid and sticky replace an execute letter.
    for (bit, at, letter) in [(0o4000, 2, 's'), (0o2000, 5, 's'), (0o1000, 8, 't')] {
        if mode & bit != 0 {
            bits[at] = if bits[at] == 'x' {
                letter
            } else {
                letter.to_ascii_uppercase()
            };
        }
    }
    std::iter::once(kind).chain(bits).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_look_like_ls() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("f");
        std::fs::write(&file, "").unwrap();
        std::fs::set_permissions(&file, PermissionsExt::from_mode(0o640)).unwrap();
        assert_eq!(permissions(&file.metadata().unwrap()), "-rw-r-----");
        let shown = |mode| {
            std::fs::set_permissions(&file, PermissionsExt::from_mode(mode)).unwrap();
            permissions(&file.metadata().unwrap())
        };
        assert_eq!(shown(0o4755), "-rwsr-xr-x");
        assert_eq!(shown(0o1776), "-rwxrwxrwT");
    }
}
