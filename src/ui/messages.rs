use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, List, ListItem},
};

use crate::app::{App, Mode};
use crate::mail::Role;

pub fn draw(app: &mut App, f: &mut Frame, area: Rect) {
    let outgoing = matches!(app.loaded_role(), Role::Sent | Role::Drafts);
    let folder = app
        .loaded_folder()
        .map_or_else(|| "Messages".to_string(), |f| f.label.clone());
    let mut title = format!("{folder} ({})", app.options.summary());
    if let Some(q) = &app.search {
        title = format!("{folder}: search \"{q}\"");
    }
    if !app.selected.is_empty() {
        title.push_str(&format!(" [{} selected]", app.selected.len()));
    }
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
            let mark = if app.selected.contains(&h.uid) {
                "● "
            } else {
                "  "
            };
            let star = if h.flagged { "★ " } else { "  " };
            ListItem::new(Line::from(vec![
                Span::styled(mark, app.theme.accent()),
                Span::styled(star, app.theme.accent()),
                Span::raw(format!("{}  {:<22.22}  {}", h.date, who, h.subject)),
            ]))
            .style(style)
        })
        .collect();
    let (border, highlight) = app.theme.pane_styles(app.mode == Mode::List);
    let list = List::new(items)
        .block(Block::bordered().title(title).border_style(border))
        .highlight_style(highlight);
    f.render_stateful_widget(list, area, &mut app.list);
}
