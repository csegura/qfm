//! The popups that show a permission fix or a deletion before it runs.

use std::path::{Path, PathBuf};

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph, Wrap};

use crate::perms::Plan;
use crate::{text, theme};

const WIDTH: u16 = 70;
const EXAMPLES: usize = 5;

pub fn permissions(frame: &mut Frame, plan: &Plan, roots: &[PathBuf], dir: &Path) -> bool {
    let shown = |path: &Path| {
        let relative = path.strip_prefix(dir).unwrap_or(path);
        text::sanitize(&relative.to_string_lossy())
    };
    let mut lines = vec![question(format!(
        "Change the permissions of {} items?  y = yes, n = no",
        plan.changes.len()
    ))];
    lines.push(Line::raw(
        "Folders and programs: at most 755. Files: at most 644. Nothing is added.",
    ));
    if plan.unreadable > 0 {
        lines.push(Line::raw(format!(
            "{} items could not be read and are left out.",
            plan.unreadable
        )));
    }
    if plan.hard_linked > 0 {
        lines.push(Line::raw(format!(
            "{} hard-linked files are left out.",
            plan.hard_linked
        )));
    }
    lines.push(Line::raw(""));
    lines.push(Line::raw("In, with everything inside:"));
    lines.extend(examples(roots));
    lines.push(Line::raw(""));
    lines.extend(plan.changes.iter().take(EXAMPLES).map(|change| {
        Line::styled(
            format!(
                "  {:o} -> {:o}  {}",
                change.old,
                change.new,
                shown(&change.path)
            ),
            Style::new().fg(theme::DIM),
        )
    }));

    popup(frame, " Fix permissions ", lines)
}

pub fn trash(frame: &mut Frame, paths: &[PathBuf]) -> bool {
    let mut lines = vec![
        question(format!(
            "Move {} items to the trash?  y = yes, n = no",
            paths.len()
        )),
        Line::raw("Folders go with everything inside them."),
        Line::raw(""),
    ];
    lines.extend(examples(paths));
    popup(frame, " Trash ", lines)
}

fn question(text: String) -> Line<'static> {
    let style = Style::new().fg(theme::MARKED).add_modifier(Modifier::BOLD);
    Line::styled(text, style)
}

/// The first paths, and how many more there are.
fn examples(paths: &[PathBuf]) -> Vec<Line<'static>> {
    let shown = paths.iter().take(EXAMPLES);
    let mut lines: Vec<Line> = shown
        .map(|path| Line::raw(format!("  {}", text::sanitize(&path.to_string_lossy()))))
        .collect();
    if paths.len() > EXAMPLES {
        lines.push(Line::raw(format!("  and {} more", paths.len() - EXAMPLES)));
    }
    lines
}

/// Returns whether the whole question fits on the screen.
fn popup(frame: &mut Frame, title: &'static str, lines: Vec<Line<'static>>) -> bool {
    let screen = frame.area();
    let width = WIDTH.min(screen.width);
    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false });
    let inside = width.saturating_sub(4);
    let wanted = paragraph.line_count(inside) + 2;
    let height = wanted.min(usize::from(screen.height)) as u16;
    let area = Rect {
        x: screen.x + (screen.width - width) / 2,
        y: screen.y + (screen.height - height) / 2,
        width,
        height,
    };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(theme::MARKED))
        .style(Style::new().bg(theme::POPUP).fg(theme::BAR_TEXT))
        .padding(Padding::horizontal(1))
        .title(title);
    frame.render_widget(Clear, area);
    frame.render_widget(paragraph.block(block), area);
    wanted <= usize::from(height)
}
