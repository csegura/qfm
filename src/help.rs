//! The key list, shown as a popup over the screen.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph};

use crate::theme;

const WIDTH: u16 = 62;
const KEY_WIDTH: usize = 20;

const SECTIONS: &[(&str, &[(&str, &str)])] = &[
    (
        "Move",
        &[
            ("Up Down PgUp PgDn", "move the cursor"),
            ("Enter Right", "open the folder, or edit the file"),
            ("Left Backspace", "parent folder"),
        ],
    ),
    (
        "File",
        &[
            ("^E", "edit in $EDITOR"),
            ("^O", "open with the default application"),
            ("Alt+c", "open the current folder in VS Code"),
            ("^Y  Alt+y", "copy the path, or the Windows path"),
            ("Alt+i", "file information (stat)"),
            ("Tab", "mark items, for copy and permissions"),
            ("Alt+m", "fix permissions (asks first)"),
        ],
    ),
    (
        "Find",
        &[
            ("letters", "filter the list"),
            ("^D  ^F", "all folders, or all files, below here"),
            ("^G", "search inside files"),
        ],
    ),
    (
        "View",
        &[
            ("Alt+p", "show or hide the preview"),
            ("Alt+Up Alt+Down", "scroll the preview"),
            ("Alt+h", "show or hide hidden files"),
            ("^S", "sort by name, size or date"),
        ],
    ),
    (
        "Leave",
        &[
            ("Esc", "close, clear the filter, then quit"),
            ("^X", "quit and cd to the current folder"),
            ("^Q", "quit"),
        ],
    ),
];

/// Draws the popup. `scroll` is limited to what the screen size allows.
pub fn draw(frame: &mut Frame, scroll: &mut u16) {
    let lines = lines();
    let screen = frame.area();
    let width = WIDTH.min(screen.width);
    let height = (lines.len() as u16 + 2).min(screen.height);
    let area = Rect {
        x: screen.x + (screen.width - width) / 2,
        y: screen.y + (screen.height - height) / 2,
        width,
        height,
    };
    let hidden = (lines.len() as u16).saturating_sub(height.saturating_sub(2));
    *scroll = (*scroll).min(hidden);
    let close = if hidden > 0 {
        " Up/Down scroll, any other key closes "
    } else {
        " any key closes "
    };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(theme::ACCENT))
        .style(Style::new().bg(theme::POPUP).fg(theme::BAR_TEXT))
        .padding(Padding::horizontal(1))
        .title(" Keys ")
        .title_bottom(Line::from(close).right_aligned());
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(lines).block(block).scroll((*scroll, 0)),
        area,
    );
}

fn lines() -> Vec<Line<'static>> {
    let heading = Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD);
    let key_style = Style::new().fg(theme::ACCENT);
    SECTIONS
        .iter()
        .flat_map(|(title, keys)| {
            let rows = keys.iter().map(move |(key, action)| {
                Line::from(vec![
                    Span::styled(format!("{key:<KEY_WIDTH$}"), key_style),
                    Span::raw(*action),
                ])
            });
            std::iter::once(Line::styled(*title, heading)).chain(rows)
        })
        .collect()
}
