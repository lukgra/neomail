use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Modifier,
    text::Line,
    widgets::{Block, Paragraph},
};

use crate::app::App;
use crate::app::compose::{BODY, LABELS, Stage};
use crate::mail::compose::Kind;
use crate::ui::popups;

const LABEL_WIDTH: u16 = 9;

pub fn draw(app: &mut App, f: &mut Frame, area: Rect) {
    let theme = app.theme.clone();
    let Some(c) = &mut app.compose else { return };
    let editing = c.stage == Stage::Editing;

    let [head, body] = Layout::vertical([
        Constraint::Length(LABELS.len() as u16 + 2),
        Constraint::Min(3),
    ])
    .areas(area);
    let title = match c.kind {
        Kind::New => "New message",
        Kind::Reply => "Reply",
        Kind::ReplyAll => "Reply all",
        Kind::Forward => "Forward",
    };
    let mut head_block = Block::bordered()
        .title(title)
        .border_style(theme.border_style(c.focus < BODY));
    if !c.carried.is_empty() {
        let state = if c.keep_carried { "kept" } else { "dropped" };
        head_block = head_block.title_bottom(
            Line::from(format!(
                " {} forwarded file(s) {state} | Ctrl-X toggles ",
                c.carried.len()
            ))
            .right_aligned(),
        );
    }
    let head_inner = head_block.inner(head);
    f.render_widget(head_block, head);

    for (i, label) in LABELS.iter().enumerate() {
        let row = Rect::new(head_inner.x, head_inner.y + i as u16, head_inner.width, 1);
        let [l, input] =
            Layout::horizontal([Constraint::Length(LABEL_WIDTH), Constraint::Min(1)]).areas(row);
        let label_style = if c.focus == i {
            theme.accent().add_modifier(Modifier::BOLD)
        } else {
            theme.dim()
        };
        f.render_widget(Paragraph::new(*label).style(label_style), l);
        let view = c.fields[i].view(input.width, 1);
        f.render_widget(Paragraph::new(view.lines.concat()), input);
        if editing && c.focus == i {
            f.set_cursor_position((input.x + view.cursor.0, input.y));
        }
    }

    let body_block = Block::bordered()
        .title("Message")
        .title_bottom(Line::from(" Ctrl-S send | Esc discard ").right_aligned())
        .border_style(theme.border_style(c.focus == BODY));
    let inner = body_block.inner(body);
    f.render_widget(body_block, body);
    let view = c.body.view(inner.width, inner.height);
    let lines: Vec<Line> = view.lines.into_iter().map(Line::from).collect();
    f.render_widget(Paragraph::new(lines), inner);
    if editing && c.focus == BODY {
        f.set_cursor_position((inner.x + view.cursor.0, inner.y + view.cursor.1));
    }

    match c.stage {
        Stage::Editing => {}
        Stage::ConfirmSend => {
            let mut lines = c.summary.clone();
            lines.push(String::new());
            lines.push("Enter send | Esc keep editing".into());
            popups::draw_message(f, area, "Send this message?", &lines, &theme);
        }
        Stage::ConfirmDiscard => {
            let lines = [
                "Your changes will be lost.".to_owned(),
                String::new(),
                "y discard | any other key keeps editing".into(),
            ];
            popups::draw_message(f, area, "Discard this message?", &lines, &theme);
        }
        Stage::Sending => {
            popups::draw_message(f, area, "Sending", &["Sending...".to_owned()], &theme);
        }
    }
}
