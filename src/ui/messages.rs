use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Block, List, ListItem},
};

use super::pane_styles;
use crate::app::{App, Mode};
use crate::mail::Role;

pub fn draw(app: &mut App, f: &mut Frame, area: Rect) {
    let outgoing = matches!(app.loaded_role(), Role::Sent | Role::Drafts);
    let title = app
        .loaded_folder()
        .map_or_else(|| "Messages".to_string(), |f| f.label.clone());
    let items: Vec<ListItem> = app
        .headers
        .iter()
        .map(|h| {
            let style = if h.seen {
                Style::default()
            } else {
                Style::default().add_modifier(Modifier::BOLD)
            };
            let who = if outgoing { &h.to } else { &h.from };
            ListItem::new(format!("{}  {:<22.22}  {}", h.date, who, h.subject)).style(style)
        })
        .collect();
    let (border, highlight) = pane_styles(app.mode == Mode::List);
    let list = List::new(items)
        .block(Block::bordered().title(title).border_style(border))
        .highlight_style(highlight);
    f.render_stateful_widget(list, area, &mut app.list);
}
