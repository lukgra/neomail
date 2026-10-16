use ratatui::{Frame, layout::Rect, widgets::Block};
use ratatui_image::StatefulImage;

use crate::app::App;

pub fn draw(app: &mut App, f: &mut Frame, area: Rect) {
    let name = app
        .mail
        .as_ref()
        .and_then(|m| m.attachments.get(app.image_idx))
        .map(|a| a.name.clone())
        .unwrap_or_default();
    let block = Block::bordered().title(name);
    let inner = block.inner(area);
    f.render_widget(block, area);
    if let Some(p) = &mut app.image {
        f.render_stateful_widget(StatefulImage::default(), inner, p);
    }
}
