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
use crate::ui::widgets::popups;

const LABEL_WIDTH: u16 = 9;

pub fn draw(app: &mut App, frame: &mut Frame, area: Rect) {
    let theme = app.settings.theme.clone();
    let Some(draft) = &mut app.compose else {
        return;
    };
    let editing = draft.stage == Stage::Editing;

    let [head, body] = Layout::vertical([
        Constraint::Length(LABELS.len() as u16 + 2),
        Constraint::Min(3),
    ])
    .areas(area);
    let title = match draft.kind {
        Kind::New => "New message",
        Kind::Reply => "Reply",
        Kind::ReplyAll => "Reply all",
        Kind::Forward => "Forward",
    };
    let mut head_block = Block::bordered()
        .title(title)
        .border_style(theme.border_style(draft.focus < BODY));
    if !draft.carried.is_empty() {
        let state = if draft.keep_carried {
            "kept"
        } else {
            "dropped"
        };
        head_block = head_block.title_bottom(
            Line::from(format!(
                " {} forwarded file(s) {state} | Ctrl-X toggles ",
                draft.carried.len()
            ))
            .right_aligned(),
        );
    }
    let head_inner = head_block.inner(head);
    frame.render_widget(head_block, head);

    for (index, label) in LABELS.iter().enumerate() {
        let row = Rect::new(
            head_inner.x,
            head_inner.y + index as u16,
            head_inner.width,
            1,
        );
        let [label_area, input] =
            Layout::horizontal([Constraint::Length(LABEL_WIDTH), Constraint::Min(1)]).areas(row);
        let label_style = if draft.focus == index {
            theme.accent().add_modifier(Modifier::BOLD)
        } else {
            theme.dim()
        };
        frame.render_widget(Paragraph::new(*label).style(label_style), label_area);
        let view = draft.fields[index].view(input.width, 1);
        frame.render_widget(Paragraph::new(view.lines.concat()), input);
        if editing && draft.focus == index {
            frame.set_cursor_position((input.x + view.cursor.0, input.y));
        }
    }

    let body_block = Block::bordered()
        .title("Message")
        .title_bottom(Line::from(" Ctrl-S send | Esc discard ").right_aligned())
        .border_style(theme.border_style(draft.focus == BODY));
    let inner = body_block.inner(body);
    frame.render_widget(body_block, body);
    let view = draft.body.view(inner.width, inner.height);
    let lines: Vec<Line> = view.lines.into_iter().map(Line::from).collect();
    frame.render_widget(Paragraph::new(lines), inner);
    if editing && draft.focus == BODY {
        frame.set_cursor_position((inner.x + view.cursor.0, inner.y + view.cursor.1));
    }

    match draft.stage {
        Stage::Editing => {}
        Stage::ConfirmSend => {
            let mut lines = draft.summary.clone();
            lines.push(String::new());
            lines.push("Enter send | Esc keep editing".into());
            popups::draw_message(frame, area, "Send this message?", &lines, &theme);
        }
        Stage::ConfirmDiscard => {
            let lines = [
                "Your changes will be lost.".to_owned(),
                String::new(),
                "y discard | any other key keeps editing".into(),
            ];
            popups::draw_message(frame, area, "Discard this message?", &lines, &theme);
        }
        Stage::Sending => {
            popups::draw_message(frame, area, "Sending", &["Sending...".to_owned()], &theme);
        }
    }
}
