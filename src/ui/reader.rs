use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::Line,
    widgets::{Block, Paragraph},
};

use crate::app::{App, CachedRender};
use crate::ui::body;

const HEADER_HEIGHT: u16 = 6;

pub fn draw(app: &mut App, f: &mut Frame, area: Rect) {
    let Some(m) = &app.mail else { return };
    let [head, body_area] =
        Layout::vertical([Constraint::Length(HEADER_HEIGHT), Constraint::Min(1)]).areas(area);

    let bold = Style::default().add_modifier(Modifier::BOLD);
    let head_lines = vec![
        Line::from(vec!["From:    ".into(), m.from.clone().into()]),
        Line::from(vec!["To:      ".into(), m.to.clone().into()]),
        Line::from(vec!["Date:    ".into(), m.date.clone().into()]),
        Line::styled(format!("Subject: {}", m.subject), bold),
    ];
    f.render_widget(Paragraph::new(head_lines).block(Block::bordered()), head);

    // Re-wrap only when the width changes.
    let width = body_area.width.saturating_sub(2) as usize;
    let cached = match &mut app.rendered {
        Some(c) if c.width == width => c,
        slot => slot.insert(CachedRender {
            width,
            body: body::render(m, width, &app.theme),
        }),
    };
    let rendered = &cached.body;

    let visible = body_area.height.saturating_sub(2);
    let total = u16::try_from(rendered.lines.len()).unwrap_or(u16::MAX);
    app.scroll = app.scroll.min(total.saturating_sub(visible));

    let title = format!(
        "{} attachment(s), {} link(s)",
        m.attachments.len(),
        rendered.links.len()
    );
    f.render_widget(
        Paragraph::new(rendered.lines.clone())
            .block(Block::bordered().title(title))
            .scroll((app.scroll, 0)),
        body_area,
    );
}
