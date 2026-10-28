use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, List, ListItem},
};

use crate::app::{App, Mode};
use crate::config::theme::Theme;
use crate::mail::Folder;

pub fn draw(app: &mut App, f: &mut Frame, area: Rect) {
    let width = area.width.saturating_sub(2) as usize;
    let items: Vec<ListItem> = app
        .folders
        .iter()
        .map(|fo| item(fo, width, &app.theme))
        .collect();
    let (border, highlight) = app.theme.pane_styles(app.mode == Mode::Folders);
    let list = List::new(items)
        .block(
            Block::bordered()
                .title(app.account().name.clone())
                .border_style(border),
        )
        .highlight_style(highlight);
    f.render_stateful_widget(list, area, &mut app.folder_state);
}

fn item(fo: &Folder, width: usize, theme: &Theme) -> ListItem<'static> {
    let count = match fo.unseen {
        Some(n) if n > 0 => n.to_string(),
        _ => String::new(),
    };
    let room = width.saturating_sub(count.chars().count() + 1);
    let label: String = format!("{}{}", "  ".repeat(fo.depth), fo.label)
        .chars()
        .take(room)
        .collect();
    let pad = width.saturating_sub(label.chars().count() + count.chars().count());
    let name_style = if fo.unseen.unwrap_or(0) > 0 {
        Style::default().add_modifier(Modifier::BOLD)
    } else {
        Style::default()
    };
    ListItem::new(Line::from(vec![
        Span::styled(label, name_style),
        Span::raw(" ".repeat(pad)),
        Span::styled(count, theme.accent().add_modifier(Modifier::BOLD)),
    ]))
}
