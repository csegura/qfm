//! The key list, shown as a popup over the screen.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph};

use crate::keys::{Action, Keymap};
use crate::{text, theme};

const COLUMN: u16 = 56;
/// The border and its padding.
const FRAME: u16 = 4;
const KEY_WIDTH: usize = 20;

/// The keys are `fixed` and those of the actions. With several actions, each shows one key.
struct Row {
    fixed: &'static str,
    actions: &'static [Action],
    text: &'static str,
}

const fn row(actions: &'static [Action], text: &'static str) -> Row {
    with_fixed("", actions, text)
}

const fn with_fixed(fixed: &'static str, actions: &'static [Action], text: &'static str) -> Row {
    Row {
        fixed,
        actions,
        text,
    }
}

type Section = (&'static str, &'static [Row]);

/// The sections before this one go in the left column of a wide screen.
const RIGHT_FROM: usize = 3;

const SECTIONS: &[Section] = &[
    (
        "Move",
        &[
            row(
                &[
                    Action::Move(-1),
                    Action::Move(1),
                    Action::Page(-1),
                    Action::Page(1),
                ],
                "move the cursor",
            ),
            row(&[Action::First, Action::Last], "first or last row"),
            with_fixed(
                "Enter",
                &[Action::Into],
                "open the folder, or edit the file",
            ),
            with_fixed("Backspace", &[Action::Parent], "parent folder"),
            row(&[Action::Jump], "jump to a folder that zoxide knows"),
        ],
    ),
    (
        "Change files",
        &[
            row(&[Action::New], "new file (end with / for a folder)"),
            row(&[Action::Rename], "rename"),
            row(
                &[Action::HoldCopy, Action::HoldMove],
                "take to copy, or to move",
            ),
            row(&[Action::Put], "put the taken items in this folder"),
            row(&[Action::Trash], "move to the trash (asks first)"),
            row(&[Action::FixPermissions], "fix permissions (asks first)"),
        ],
    ),
    (
        "Leave",
        &[
            with_fixed("Esc", &[], "cancel, close or clear; then quit"),
            row(&[Action::ChangeDir], "quit and cd to the current folder"),
            row(&[Action::Quit], "quit"),
        ],
    ),
    (
        "Select and use",
        &[
            row(&[Action::Mark], "mark or unmark, for all actions"),
            row(&[Action::MarkAll], "mark or unmark all rows shown"),
            row(&[Action::Edit], "edit in $EDITOR"),
            row(&[Action::Launch], "open with the default application"),
            row(&[Action::Code], "open the current folder in VS Code"),
            row(
                &[Action::CopyPath, Action::CopyWindowsPath],
                "copy the path, or the Windows path",
            ),
            row(&[Action::ToggleInfo], "file information (stat)"),
            row(&[Action::Measure], "size of the folder and its content"),
        ],
    ),
    (
        "Find",
        &[
            with_fixed("letters", &[], "filter the list"),
            row(
                &[Action::ListDirs, Action::ListFiles],
                "all folders or files below here",
            ),
            row(&[Action::Search], "search inside files"),
        ],
    ),
    (
        "View",
        &[
            with_fixed("?", &[Action::Help], "these keys"),
            row(&[Action::TogglePreview], "show or hide the preview"),
            row(
                &[Action::ScrollPreview(-1), Action::ScrollPreview(1)],
                "scroll the preview",
            ),
            row(&[Action::ToggleHidden], "hidden files: no .git, none, all"),
            row(&[Action::NextSort], "sort by name, size or date"),
        ],
    ),
];

impl Row {
    fn keys(&self, keymap: &Keymap) -> String {
        let mut labels = Vec::new();
        if !self.fixed.is_empty() {
            labels.push(self.fixed.to_owned());
        }
        match self.actions {
            [action] => labels.extend(keymap.labels(*action)),
            actions => labels.extend(actions.iter().map(|action| keymap.label(*action))),
        }
        if labels.is_empty() {
            return "(no key)".to_owned();
        }
        // One cell stays free before the text.
        format!("{} ", text::fit(&labels.join(" "), KEY_WIDTH - 1))
    }
}

/// Draws the popup. `scroll` is limited to what the screen size allows.
pub fn draw(frame: &mut Frame, keymap: &Keymap, scroll: &mut u16) {
    let screen = frame.area();
    let (left, right) = SECTIONS.split_at(RIGHT_FROM);
    let columns = if screen.width >= 2 * COLUMN + FRAME {
        vec![lines(left, keymap), lines(right, keymap)]
    } else {
        vec![lines(SECTIONS, keymap)]
    };
    let rows = columns.iter().map(Vec::len).max().unwrap_or(0) as u16;
    let width = (columns.len() as u16 * COLUMN + FRAME).min(screen.width);
    let height = (rows + 2).min(screen.height);
    let area = Rect {
        x: screen.x + (screen.width - width) / 2,
        y: screen.y + (screen.height - height) / 2,
        width,
        height,
    };
    let hidden = rows.saturating_sub(height.saturating_sub(2));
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
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let areas = Layout::horizontal(vec![Constraint::Fill(1); columns.len()]).split(inner);
    for (column, area) in columns.into_iter().zip(areas.iter()) {
        frame.render_widget(Paragraph::new(column).scroll((*scroll, 0)), *area);
    }
}

fn lines(sections: &[Section], keymap: &Keymap) -> Vec<Line<'static>> {
    let heading = Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD);
    let key_style = Style::new().fg(theme::ACCENT);
    sections
        .iter()
        .flat_map(|(title, keys)| {
            let rows = keys.iter().map(move |row| {
                Line::from(vec![
                    Span::styled(format!("{:<KEY_WIDTH$}", row.keys(keymap)), key_style),
                    Span::raw(row.text),
                ])
            });
            std::iter::once(Line::styled(*title, heading)).chain(rows)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::keys::TABLE;

    fn rows() -> impl Iterator<Item = &'static Row> {
        SECTIONS.iter().flat_map(|(_, rows)| *rows)
    }

    #[test]
    fn the_texts_fit_in_a_column() {
        let keymap = Keymap::default();
        for row in rows() {
            assert!(
                KEY_WIDTH + row.text.len() < usize::from(COLUMN),
                "{}",
                row.text
            );
            assert!(!row.keys(&keymap).contains('…'), "{}", row.text);
        }
    }

    #[test]
    fn every_action_with_a_key_is_listed_once() {
        for (name, action, _) in TABLE {
            let count = rows().filter(|row| row.actions.contains(action)).count();
            assert_eq!(count, 1, "{name}");
        }
    }

    #[test]
    fn the_keys_of_the_user_are_shown() {
        let (keymap, _) = Keymap::with_changes("sort = f5\nsearch = none");
        let shown: String = lines(SECTIONS, &keymap)
            .iter()
            .map(|line| format!("{line}\n"))
            .collect();
        assert!(
            shown.contains("F5                  sort by name"),
            "{shown}"
        );
        assert!(
            shown.contains("(no key)            search inside"),
            "{shown}"
        );
    }
}
