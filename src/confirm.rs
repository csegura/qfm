//! The popup that shows a permission fix before it runs.

use std::path::Path;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph, Wrap};

use crate::perms::Plan;
use crate::{text, theme};

const WIDTH: u16 = 70;
const EXAMPLES: usize = 5;

pub fn draw(frame: &mut Frame, plan: &Plan, roots: &[std::path::PathBuf], dir: &Path) {
    let shown = |path: &Path| {
        let relative = path.strip_prefix(dir).unwrap_or(path);
        text::sanitize(&relative.to_string_lossy())
    };
    let mut lines = vec![Line::styled(
        format!(
            "Change the permissions of {} items?  y = yes, n = no",
            plan.changes.len()
        ),
        Style::new().fg(theme::MARKED).add_modifier(Modifier::BOLD),
    )];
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
    lines.extend(
        roots
            .iter()
            .take(EXAMPLES)
            .map(|root| Line::raw(format!("  {}", text::sanitize(&root.to_string_lossy())))),
    );
    if roots.len() > EXAMPLES {
        lines.push(Line::raw(format!("  and {} more", roots.len() - EXAMPLES)));
    }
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

    let screen = frame.area();
    let width = WIDTH.min(screen.width);
    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false });
    let inside = width.saturating_sub(4);
    let height = (paragraph.line_count(inside) as u16 + 2).min(screen.height);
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
        .title(" Fix permissions ");
    frame.render_widget(Clear, area);
    frame.render_widget(paragraph.block(block), area);
}
