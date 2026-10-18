use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Block, List, ListItem},
};

use crate::app::{App, Mode};
use crate::mail::Role;
use crate::ui;

pub fn draw(app: &mut App, f: &mut Frame, area: Rect) {
    let outgoing = matches!(app.loaded_role(), Role::Sent | Role::Drafts);
    let folder = app
        .loaded_folder()
        .map_or_else(|| "Messages".to_string(), |f| f.label.clone());
    let title = format!("{folder} ({})", app.options.summary());
    let items: Vec<ListItem> = app
        .view
        .iter()
        .map(|&i| {
            let h = &app.headers[i];
            let style = if h.seen {
                Style::default()
            } else {
                Style::default().add_modifier(Modifier::BOLD)
            };
            let who = if outgoing { &h.to } else { &h.from };
            ListItem::new(format!("{}  {:<22.22}  {}", h.date, who, h.subject)).style(style)
        })
        .collect();
    let (border, highlight) = ui::pane_styles(app.mode == Mode::List);
    let list = List::new(items)
        .block(Block::bordered().title(title).border_style(border))
        .highlight_style(highlight);
    f.render_stateful_widget(list, area, &mut app.list);
}
