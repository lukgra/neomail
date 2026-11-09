use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::Line,
    widgets::{Block, Paragraph},
};

use crate::app::{App, CachedRender};
use crate::ui::widgets::body;

const HEADER_HEIGHT: u16 = 6;

pub fn draw(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(mail) = &app.reader.mail else { return };
    let [head, body_area] =
        Layout::vertical([Constraint::Length(HEADER_HEIGHT), Constraint::Min(1)]).areas(area);

    let bold = Style::default().add_modifier(Modifier::BOLD);
    let head_lines = vec![
        Line::from(vec!["From:    ".into(), mail.from.clone().into()]),
        Line::from(vec!["To:      ".into(), mail.to.clone().into()]),
        Line::from(vec!["Date:    ".into(), mail.date.clone().into()]),
        Line::styled(format!("Subject: {}", mail.subject), bold),
    ];
    frame.render_widget(Paragraph::new(head_lines).block(Block::bordered()), head);

    // Re-wrap only when the width changes.
    let width = body_area.width.saturating_sub(2) as usize;
    let cached = match &mut app.reader.rendered {
        Some(cached) if cached.width == width => cached,
        slot => slot.insert(CachedRender {
            width,
            body: body::render(mail, width, &app.settings.theme),
        }),
    };
    let rendered = &cached.body;

    let visible = body_area.height.saturating_sub(2);
    let total = u16::try_from(rendered.lines.len()).unwrap_or(u16::MAX);
    app.reader.scroll = app.reader.scroll.min(total.saturating_sub(visible));

    let title = format!(
        "{} attachment(s), {} link(s)",
        mail.attachments.len(),
        rendered.links.len()
    );
    frame.render_widget(
        Paragraph::new(rendered.lines.clone())
            .block(Block::bordered().title(title))
            .scroll((app.reader.scroll, 0)),
        body_area,
    );
}
