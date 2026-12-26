use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect, Size};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, HighlightSpacing, List, ListItem, Paragraph, Wrap};
use ratatui_image::Image;

use crate::app::{App, Fix, Mode};
use crate::confirm;
use crate::footer;
use crate::git::Mark;
use crate::help;
use crate::listing::{Entry, Kind};
use crate::preview::Content;
use crate::search::Match;
use crate::{text, theme};

const MIN_WIDTH: u16 = 20;
const MIN_HEIGHT: u16 = 5;
const PREVIEW_FROM_WIDTH: u16 = 80;
const SIZE_WIDTH: usize = 8;
const DATE_WIDTH: usize = 16;
const SHORT_DATE_WIDTH: usize = 11;
/// The narrowest lists that have room for each column.
const SIZE_FROM_WIDTH: usize = 28;
const SHORT_DATE_FROM_WIDTH: usize = 40;
const DATE_FROM_WIDTH: usize = 56;

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        app.preview_area = Size::ZERO;
        frame.render_widget(Paragraph::new("Terminal too small"), area);
        return;
    }
    let [header, prompt, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(area);

    draw_header(frame, app, header);
    draw_prompt(frame, app, prompt);
    let wide = body.width >= PREVIEW_FROM_WIDTH;
    if wide && (app.preview_on || app.info) {
        let [list, preview] =
            Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)])
                .areas(body);
        draw_list(frame, app, list);
        draw_preview(frame, app, preview);
    } else if app.info {
        // The information was asked for, so a narrow screen shows it below the list.
        let [list, preview] =
            Layout::vertical([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(body);
        draw_list(frame, app, list);
        draw_preview(frame, app, preview);
    } else {
        app.preview_area = Size::ZERO;
        draw_list(frame, app, body);
    }
    footer::draw(frame, app, footer);
    if let Some(scroll) = &mut app.help {
        help::draw(frame, scroll);
    }
    if let Some(Fix::Confirm { roots, plan }) = &app.fix {
        confirm::draw(frame, plan, roots, &app.dir);
    }
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect) {
    let mut right = format!(" sort: {}", app.sort.label());
    if !app.hidden {
        right.push_str(" | no hidden");
    }
    if let Some(git) = &app.git {
        right.push_str(&format!(" | git: {}", text::sanitize(&git.branch)));
    }
    right.push(' ');
    let path = text::sanitize(&app.dir.to_string_lossy());
    let room = usize::from(area.width).saturating_sub(Line::raw(&right).width() + 1);
    let line = format!(" {}{right}", text::fit(&path, room));
    frame.render_widget(
        Paragraph::new(line).style(Style::new().fg(theme::BAR_TEXT).bg(theme::BAR)),
        area,
    );
}

fn draw_prompt(frame: &mut Frame, app: &App, area: Rect) {
    let label = match app.mode {
        Mode::Browse => "> ",
        Mode::Recursive(Kind::Dirs) => "Folders> ",
        Mode::Recursive(Kind::Files) => "Files> ",
        Mode::Search => "Search text (skips ignored files)> ",
    };
    let state = if app.busy { "  working..." } else { "" };
    let line = Line::from(vec![
        Span::styled(label, Style::new().fg(Color::Cyan)),
        Span::raw(text::sanitize(&app.query)),
        Span::styled(
            format!("  {}{state}", app.row_count()),
            Style::new().fg(Color::DarkGray),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), area);
    let column = Line::raw(format!("{label}{}", app.query)).width() as u16;
    frame.set_cursor_position((area.x + column.min(area.width.saturating_sub(1)), area.y));
}

fn draw_list(frame: &mut Frame, app: &mut App, area: Rect) {
    app.page = usize::from(area.height);
    // One cell is for the cursor pointer.
    let width = usize::from(area.width).saturating_sub(1);
    if app.row_count() == 0 {
        let empty = if app.needs_more_text() {
            "  (type 2 or more characters)"
        } else if app.busy {
            ""
        } else {
            "  (nothing to show)"
        };
        frame.render_widget(Paragraph::new(empty), area);
        return;
    }
    // Only the rows on screen are built, so long lists stay fast.
    let height = app.page;
    let selected = app.list.selected().unwrap_or(0);
    let offset = app
        .list
        .offset()
        .clamp((selected + 1).saturating_sub(height), selected);
    *app.list.offset_mut() = offset;
    let rows = offset..app.row_count().min(offset + height);
    let items: Vec<ListItem> = match app.mode {
        Mode::Search => app.matches[rows]
            .iter()
            .map(|found| match_row(app, found, width))
            .collect(),
        _ => app.visible[rows]
            .iter()
            .map(|&i| entry_row(app, &app.entries[i], width))
            .collect(),
    };
    // One color for the whole row, whatever the colors of its parts.
    let cursor = Style::new()
        .fg(theme::CURSOR_TEXT)
        .bg(theme::CURSOR)
        .add_modifier(Modifier::BOLD);
    let list = List::new(items)
        .highlight_style(cursor)
        .highlight_symbol(Line::styled("▌", Style::new().fg(theme::ACCENT)))
        .highlight_spacing(HighlightSpacing::Always);
    let mut window = ratatui::widgets::ListState::default().with_selected(Some(selected - offset));
    frame.render_stateful_widget(list, area, &mut window);
}

fn entry_row(app: &App, entry: &Entry, width: usize) -> ListItem<'static> {
    let mark = app.git.as_ref().and_then(|git| git.mark(&entry.name));
    let symbol = mark.map_or(' ', Mark::symbol);
    let mut name = text::sanitize(&entry.name);
    if entry.is_dir {
        name.push('/');
    }
    let columns = columns(entry, width);
    let room = width.saturating_sub(3 + columns.len());
    let marked = app.marked.contains(&entry.path);
    let style = if marked {
        Style::new().fg(theme::MARKED).add_modifier(Modifier::BOLD)
    } else {
        app.colors.style(entry)
    };
    // The color stops at the end of the name, as in `ls`, also when it has a background.
    let fitted = text::fit(&name, room);
    let shown = fitted.trim_end().to_owned();
    let padding = fitted[shown.len()..].to_owned();
    ListItem::new(Line::from(vec![
        Span::styled(
            if marked { "●" } else { " " },
            Style::new().fg(theme::MARKED),
        ),
        Span::styled(format!("{symbol} "), Style::new().fg(mark_color(mark))),
        Span::styled(shown, style),
        Span::raw(padding),
        Span::styled(columns, Style::new().fg(Color::DarkGray)),
    ]))
}

/// Size and date, shortened or left out as the list gets narrower.
fn columns(entry: &Entry, width: usize) -> String {
    if width < SIZE_FROM_WIDTH {
        return String::new();
    }
    let size = if entry.unknown {
        "?".to_owned()
    } else if entry.is_dir {
        String::new()
    } else {
        text::size(entry.size)
    };
    let date = if width >= DATE_FROM_WIDTH {
        format!(" {:>DATE_WIDTH$}", text::date(entry.modified))
    } else if width >= SHORT_DATE_FROM_WIDTH {
        format!(" {:>SHORT_DATE_WIDTH$}", text::short_date(entry.modified))
    } else {
        String::new()
    };
    format!(" {size:>SIZE_WIDTH$}{date}")
}

fn match_row(app: &App, found: &Match, width: usize) -> ListItem<'static> {
    let path = found.path.strip_prefix(&app.dir).unwrap_or(&found.path);
    let place = format!("{}:{}", text::sanitize(&path.to_string_lossy()), found.line);
    let room = width.saturating_sub(Line::raw(&place).width() + 2);
    ListItem::new(Line::from(vec![
        Span::styled(place, Style::new().fg(Color::Magenta)),
        Span::raw("  "),
        Span::raw(text::fit(&text::sanitize(&found.text), room)),
    ]))
}

fn mark_color(mark: Option<Mark>) -> Color {
    match mark {
        Some(Mark::Modified) => Color::Yellow,
        Some(Mark::Added) => Color::Green,
        Some(Mark::Deleted | Mark::Conflict) => Color::Red,
        Some(Mark::Untracked) => Color::Cyan,
        None => Color::Reset,
    }
}

fn draw_preview(frame: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::new()
        .borders(Borders::LEFT)
        .border_style(Style::new().fg(Color::DarkGray));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    // The first row of an image preview holds its description.
    app.preview_area = Size::new(inner.width, inner.height.saturating_sub(1));
    match &app.preview {
        Content::Text(text) => {
            let lines: Vec<Line> = text
                .lines
                .iter()
                .skip(usize::from(app.scroll))
                .take(usize::from(inner.height))
                .cloned()
                .collect();
            let mut paragraph = Paragraph::new(lines);
            if app.info {
                paragraph = paragraph.wrap(Wrap { trim: false });
            }
            frame.render_widget(paragraph, inner);
        }
        Content::Image { info, protocol } => {
            let [title, picture] =
                Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(inner);
            let style = Style::new().fg(Color::DarkGray);
            frame.render_widget(Paragraph::new(info.as_str()).style(style), title);
            // A graphics protocol would draw the image over the popup.
            if app.help.is_none() {
                frame.render_widget(Image::new(protocol), picture);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui_image::picker::Picker;

    use super::*;
    use crate::keys::Action;
    use crate::worker::Workers;

    fn screen(app: &mut App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    #[test]
    fn draws_at_any_size() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("漢字-very-long-name.txt"), "x").unwrap();
        let (workers, _) = Workers::new(Picker::halfblocks());
        let mut app = App::new(tmp.path(), workers).unwrap();
        for width in [1, 19, 20, 49, 50, 79, 80, 200] {
            for height in [1, 4, 5, 30] {
                screen(&mut app, width, height);
            }
        }
        assert!(screen(&mut app, 120, 10).contains("very-long-name.txt"));
    }

    #[test]
    fn the_help_fits_or_scrolls() {
        let tmp = tempfile::tempdir().unwrap();
        let (workers, _) = Workers::new(Picker::halfblocks());
        let mut app = App::new(tmp.path(), workers).unwrap();
        app.handle(Action::Help);
        let shown = screen(&mut app, 100, 40);
        assert!(shown.contains("search inside files") && shown.contains("any key closes"));
        app.handle(Action::Move(1000));
        let shown = screen(&mut app, 40, 10);
        assert!(
            shown.contains("quit") && shown.contains("Up/Down"),
            "{shown}"
        );
        assert!(app.help.unwrap() < 30, "scroll stops at the end");
    }

    #[test]
    fn size_and_date_stay_visible_in_narrow_lists() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("file"), "12345").unwrap();
        let (workers, _) = Workers::new(Picker::halfblocks());
        let mut app = App::new(tmp.path(), workers).unwrap();
        let entry = &app.entries[0];
        let full = text::date(entry.modified);
        let short = text::short_date(entry.modified);
        // 80 columns with the preview open leave 44 for the list.
        let shown = screen(&mut app, 80, 10);
        assert!(shown.contains("5 B") && shown.contains(&short));
        assert!(screen(&mut app, 120, 10).contains(&full));
        let shown = screen(&mut app, 35, 10);
        let row: String = shown.chars().skip(35 * 2).take(35).collect();
        assert!(row.contains("5 B") && !row.contains(&short), "{row}");
    }

    #[test]
    fn cut_names_keep_whole_emoji() {
        let tmp = tempfile::tempdir().unwrap();
        let name = format!("{}end", "❤️👩‍👩‍👧".repeat(8));
        fs::write(tmp.path().join(name), "").unwrap();
        let (workers, _) = Workers::new(Picker::halfblocks());
        let mut app = App::new(tmp.path(), workers).unwrap();
        let shown = screen(&mut app, 30, 10);
        assert!(shown.contains("❤️") && shown.contains("👩‍👩‍👧"));
        assert!(shown.contains('…'), "the cut is marked: {shown}");
    }

    #[test]
    fn long_lists_scroll_to_the_selection() {
        let tmp = tempfile::tempdir().unwrap();
        for i in 0..40 {
            fs::write(tmp.path().join(format!("file{i:02}")), "").unwrap();
        }
        let (workers, _) = Workers::new(Picker::halfblocks());
        let mut app = App::new(tmp.path(), workers).unwrap();
        app.handle(Action::Last);
        assert!(screen(&mut app, 60, 10).contains("file39"));
        app.handle(Action::First);
        assert!(screen(&mut app, 60, 10).contains("file00"));
    }
}
