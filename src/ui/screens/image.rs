use ratatui::{Frame, layout::Rect, widgets::Block};
use ratatui_image::StatefulImage;

use crate::app::App;

pub fn draw(app: &mut App, frame: &mut Frame, area: Rect) {
    let name = app
        .reader
        .mail
        .as_ref()
        .and_then(|mail| mail.attachments.get(app.reader.image_idx))
        .map(|attachment| attachment.name.clone())
        .unwrap_or_default();
    let block = Block::bordered().title(name);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if let Some(protocol) = &mut app.reader.image {
        frame.render_stateful_widget(StatefulImage::default(), inner, protocol);
    }
}
