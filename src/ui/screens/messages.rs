use std::fmt::Write;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, List, ListItem},
};

use crate::app::{App, Mode};
use crate::mail::Role;

pub fn draw(app: &mut App, frame: &mut Frame, area: Rect) {
    let outgoing = matches!(app.loaded_role(), Role::Sent | Role::Drafts);
    let folder = app
        .loaded_folder()
        .map_or_else(|| "Messages".to_string(), |loaded| loaded.label.clone());
    let mut title = format!("{folder} ({})", app.messages.options.summary());
    if let Some(query) = &app.messages.search {
        title = format!("{folder}: search \"{query}\"");
    }
    if !app.messages.selected.is_empty() {
        let _ = write!(title, " [{} selected]", app.messages.selected.len());
    }
    let items: Vec<ListItem> = app
        .messages
        .view
        .iter()
        .map(|&index| {
            let header = &app.messages.headers[index];
            let style = if header.seen {
                Style::default()
            } else {
                Style::default().add_modifier(Modifier::BOLD)
            };
            let who = if outgoing { &header.to } else { &header.from };
            let mark = if app.messages.selected.contains(&header.uid) {
                "● "
            } else {
                "  "
            };
            let star = if header.flagged { "★ " } else { "  " };
            ListItem::new(Line::from(vec![
                Span::styled(mark, app.settings.theme.accent()),
                Span::styled(star, app.settings.theme.accent()),
                Span::raw(format!(
                    "{}  {:<22.22}  {}",
                    header.date, who, header.subject
                )),
            ]))
            .style(style)
        })
        .collect();
    let (border, highlight) = app.settings.theme.pane_styles(app.mode == Mode::List);
    let list = List::new(items)
        .block(Block::bordered().title(title).border_style(border))
        .highlight_style(highlight);
    frame.render_stateful_widget(list, area, &mut app.messages.cursor);
}
