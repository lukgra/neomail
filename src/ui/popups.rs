use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    text::Line,
    widgets::{Block, Clear, List, ListItem, ListState, Paragraph},
};

use crate::app::App;
use crate::config::keys::Key;
use crate::config::theme::Theme;

fn popup_area(area: Rect, height: u16) -> Rect {
    let [a] = Layout::horizontal([Constraint::Percentage(80)])
        .flex(Flex::Center)
        .areas(area);
    let [a] = Layout::vertical([Constraint::Length(height.min(area.height))])
        .flex(Flex::Center)
        .areas(a);
    a
}

fn draw_list(
    f: &mut Frame,
    area: Rect,
    title: &'static str,
    items: Vec<ListItem>,
    state: &mut ListState,
    theme: &Theme,
) {
    let height = u16::try_from(items.len())
        .unwrap_or(u16::MAX)
        .saturating_add(2);
    let a = popup_area(area, height);
    f.render_widget(Clear, a);
    let list = List::new(items)
        .block(
            Block::bordered()
                .title(title)
                .border_style(theme.border_style(true)),
        )
        .style(theme.base())
        .highlight_style(theme.selection());
    f.render_stateful_widget(list, a, state);
}

/// A small centered box with a few lines of text.
pub fn draw_message(f: &mut Frame, area: Rect, title: &str, lines: &[String], theme: &Theme) {
    let height = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .saturating_add(2);
    let a = popup_area(area, height);
    f.render_widget(Clear, a);
    let text: Vec<Line> = lines.iter().map(|l| Line::from(l.as_str())).collect();
    f.render_widget(
        Paragraph::new(text).style(theme.base()).block(
            Block::bordered()
                .title(title.to_owned())
                .border_style(theme.border_style(true)),
        ),
        a,
    );
}

/// The leader menu: what can be pressed next, listed above the status bar.
pub fn draw_which_key(app: &App, prefix: &[Key], f: &mut Frame, area: Rect) {
    let options = app.keymap.options(prefix);
    if options.is_empty() {
        return;
    }
    let cells: Vec<String> = options.iter().map(|(k, l)| format!("{k}  {l}")).collect();
    let cell_w = cells.iter().map(|c| c.chars().count()).max().unwrap_or(0) + 3;
    let inner_w = usize::from(area.width.saturating_sub(2)).max(1);
    let per_row = (inner_w / cell_w).max(1);
    let lines: Vec<Line> = cells
        .chunks(per_row)
        .map(|row| {
            Line::from(
                row.iter()
                    .map(|c| format!("{c:<cell_w$}"))
                    .collect::<String>(),
            )
        })
        .collect();
    let height = (lines.len() as u16 + 2).min(area.height);
    let a = Rect::new(
        area.x,
        area.bottom().saturating_sub(height),
        area.width,
        height,
    );
    let title = std::iter::once(app.keymap.leader.display())
        .chain(prefix.iter().map(Key::display))
        .collect::<Vec<_>>()
        .join(" ");
    f.render_widget(Clear, a);
    f.render_widget(
        Paragraph::new(lines).style(app.theme.base()).block(
            Block::bordered()
                .title(title)
                .border_style(app.theme.border_style(true)),
        ),
        a,
    );
}

pub fn draw_accounts(app: &mut App, f: &mut Frame, area: Rect) {
    let items = app
        .accounts
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let marker = if i == app.active { ">" } else { " " };
            let default = if app.default_account.as_deref() == Some(a.name.as_str()) {
                "  (default)"
            } else {
                ""
            };
            ListItem::new(format!("{marker} {}  ({}){default}", a.name, a.username))
        })
        .collect();
    draw_list(f, area, "Accounts", items, &mut app.popup, &app.theme);
}

pub fn draw_links(app: &mut App, f: &mut Frame, area: Rect) {
    let items = app
        .links()
        .iter()
        .enumerate()
        .map(|(i, u)| ListItem::new(format!("[{}] {u}", i + 1)))
        .collect();
    draw_list(f, area, "Links", items, &mut app.popup, &app.theme);
}

pub fn draw_attachments(app: &mut App, f: &mut Frame, area: Rect) {
    let Some(m) = &app.mail else { return };
    let items = m
        .attachments
        .iter()
        .map(|a| {
            ListItem::new(format!(
                "{}  ({}, {} KB)",
                a.name,
                a.mime,
                a.data.len().div_ceil(1024)
            ))
        })
        .collect();
    draw_list(f, area, "Attachments", items, &mut app.popup, &app.theme);
}
