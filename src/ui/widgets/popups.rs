use std::fmt::Write;

use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    text::Line,
    widgets::{Block, Clear, List, ListItem, ListState, Paragraph},
};

use crate::app::App;
use crate::config::keys::Key;
use crate::config::theme::Theme;

/// A small centered box with a few lines of text.
pub fn draw_message(frame: &mut Frame, area: Rect, title: &str, lines: &[String], theme: &Theme) {
    let height = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .saturating_add(2);
    let popup = popup_area(area, height);
    frame.render_widget(Clear, popup);
    let text: Vec<Line> = lines.iter().map(|line| Line::from(line.as_str())).collect();
    frame.render_widget(
        Paragraph::new(text).style(theme.base()).block(
            Block::bordered()
                .title(title.to_owned())
                .border_style(theme.border_style(true)),
        ),
        popup,
    );
}

/// The leader menu: what can be pressed next, listed above the status bar.
pub fn draw_which_key(app: &App, prefix: &[Key], frame: &mut Frame, area: Rect) {
    let options = app.settings.keymap.options(prefix);
    if options.is_empty() {
        return;
    }
    let cells: Vec<String> = options
        .iter()
        .map(|(key, label)| format!("{key}  {label}"))
        .collect();
    let cell_width = cells
        .iter()
        .map(|cell| cell.chars().count())
        .max()
        .unwrap_or(0)
        + 3;
    let inner_width = usize::from(area.width.saturating_sub(2)).max(1);
    let per_row = (inner_width / cell_width).max(1);
    let lines: Vec<Line> = cells
        .chunks(per_row)
        .map(|row| {
            Line::from(row.iter().fold(String::new(), |mut text, cell| {
                let _ = write!(text, "{cell:<cell_width$}");
                text
            }))
        })
        .collect();
    let height = (lines.len() as u16 + 2).min(area.height);
    let popup = Rect::new(
        area.x,
        area.bottom().saturating_sub(height),
        area.width,
        height,
    );
    let title = std::iter::once(app.settings.keymap.leader.display())
        .chain(prefix.iter().map(Key::display))
        .collect::<Vec<_>>()
        .join(" ");
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(lines)
            .style(app.settings.theme.base())
            .block(
                Block::bordered()
                    .title(title)
                    .border_style(app.settings.theme.border_style(true)),
            ),
        popup,
    );
}

pub fn draw_accounts(app: &mut App, frame: &mut Frame, area: Rect) {
    let items = app
        .accounts
        .list
        .iter()
        .enumerate()
        .map(|(index, account)| {
            let marker = if index == app.accounts.active {
                ">"
            } else {
                " "
            };
            let default = if app.accounts.default.as_deref() == Some(account.name.as_str()) {
                "  (default)"
            } else {
                ""
            };
            ListItem::new(format!(
                "{marker} {}  ({}){default}",
                account.name, account.username
            ))
        })
        .collect();
    draw_list(
        frame,
        area,
        "Accounts",
        items,
        &mut app.reader.popup,
        &app.settings.theme,
    );
}

pub fn draw_links(app: &mut App, frame: &mut Frame, area: Rect) {
    let items = app
        .links()
        .iter()
        .enumerate()
        .map(|(index, url)| ListItem::new(format!("[{}] {url}", index + 1)))
        .collect();
    draw_list(
        frame,
        area,
        "Links",
        items,
        &mut app.reader.popup,
        &app.settings.theme,
    );
}

pub fn draw_attachments(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(mail) = &app.reader.mail else { return };
    let items = mail
        .attachments
        .iter()
        .map(|attachment| {
            ListItem::new(format!(
                "{}  ({}, {} KB)",
                attachment.name,
                attachment.mime,
                attachment.data.len().div_ceil(1024)
            ))
        })
        .collect();
    draw_list(
        frame,
        area,
        "Attachments",
        items,
        &mut app.reader.popup,
        &app.settings.theme,
    );
}

fn popup_area(area: Rect, height: u16) -> Rect {
    let [centered] = Layout::horizontal([Constraint::Percentage(80)])
        .flex(Flex::Center)
        .areas(area);
    let [centered] = Layout::vertical([Constraint::Length(height.min(area.height))])
        .flex(Flex::Center)
        .areas(centered);
    centered
}

fn draw_list(
    frame: &mut Frame,
    area: Rect,
    title: &'static str,
    items: Vec<ListItem>,
    state: &mut ListState,
    theme: &Theme,
) {
    let height = u16::try_from(items.len())
        .unwrap_or(u16::MAX)
        .saturating_add(2);
    let popup = popup_area(area, height);
    frame.render_widget(Clear, popup);
    let list = List::new(items)
        .block(
            Block::bordered()
                .title(title)
                .border_style(theme.border_style(true)),
        )
        .style(theme.base())
        .highlight_style(theme.selection());
    frame.render_stateful_widget(list, popup, state);
}
