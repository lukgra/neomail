use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    widgets::{Block, Clear, List, ListItem, ListState},
};

use crate::app::App;
use crate::theme::Theme;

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

pub fn draw_accounts(app: &mut App, f: &mut Frame, area: Rect) {
    let items = app
        .accounts
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let marker = if i == app.active { "*" } else { " " };
            ListItem::new(format!("{marker} {}  ({})", a.name, a.username))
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
