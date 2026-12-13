use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Modifier,
    text::Line,
    widgets::{Block, Paragraph, Wrap},
};

use crate::app::accounts::{Row, Stage, Wizard};
use crate::config::theme::Theme;
use crate::ui::widgets::popups;

const LABEL_WIDTH: u16 = 18;

pub fn draw_form(frame: &mut Frame, wizard: &mut Wizard, theme: &Theme, area: Rect) {
    frame.render_widget(Block::new().style(theme.base()), area);
    let block = Block::bordered()
        .title(wizard.title())
        .border_style(theme.border_style(true));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [rows_area, foot] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(3)]).areas(inner);

    let visible = usize::from(rows_area.height).max(1);
    let start = (wizard.focus + 1).saturating_sub(visible);
    let editing = wizard.stage == Stage::Editing;
    for (index, &row) in wizard.rows().iter().enumerate().skip(start).take(visible) {
        let row_y = rows_area.y + u16::try_from(index - start).unwrap_or(0);
        let line = Rect::new(rows_area.x, row_y, rows_area.width, 1);
        let [label, value] =
            Layout::horizontal([Constraint::Length(LABEL_WIDTH), Constraint::Min(1)]).areas(line);
        let focused = index == wizard.focus;
        let locked = wizard.is_locked(row);
        let label_style = if focused && !locked {
            theme.accent().add_modifier(Modifier::BOLD)
        } else {
            theme.dim()
        };
        frame.render_widget(Paragraph::new(row.label()).style(label_style), label);

        if let Some(text_index) = row.text_index() {
            let view = wizard.text[text_index].view(value.width, 1);
            let mut text = view.lines.concat();
            if row == Row::Password {
                text = text.chars().map(|_| '*').collect();
            }
            let style = if locked { theme.dim() } else { theme.base() };
            frame.render_widget(Paragraph::new(text).style(style), value);
            if editing && focused && !locked {
                frame.set_cursor_position((value.x + view.cursor.0, value.y));
            }
        } else {
            let text = match row {
                Row::Preset => wizard.preset.label().to_owned(),
                Row::Security => wizard.security.label().to_owned(),
                Row::SmtpSecurity => wizard.smtp_security.label().to_owned(),
                _ => if wizard.save_to_sent { "yes" } else { "no" }.to_owned(),
            };
            frame.render_widget(Paragraph::new(choice(&text, focused && editing)), value);
        }
    }

    let hint = if wizard.editing.is_some() && wizard.row() == Row::Password {
        "Leave the password empty to keep the current one."
    } else if wizard.row() == Row::Password && wizard.preset == crate::account::Preset::Gmail {
        "Gmail needs an app password (Google Account > Security > App passwords)."
    } else if wizard.row() == Row::Password && wizard.preset == crate::account::Preset::ProtonBridge
    {
        "Use the IMAP password shown in the Bridge settings, not your Proton password."
    } else {
        "Tab/Shift-Tab move  Left/Right change  Ctrl-S test and save  Esc cancel"
    };
    let mut lines = vec![Line::styled(hint, theme.dim())];
    if let Some(error) = &wizard.error {
        lines.insert(0, Line::styled(error.clone(), theme.accent()));
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), foot);

    match &wizard.stage {
        Stage::Editing => {}
        Stage::Probing => popups::draw_message(
            frame,
            area,
            "Checking certificate",
            &[
                "Connecting...".to_owned(),
                String::new(),
                "Esc cancels".into(),
            ],
            theme,
        ),
        Stage::Checking(what) => popups::draw_message(
            frame,
            area,
            "Checking",
            &[what.clone(), String::new(), "Esc cancels".into()],
            theme,
        ),
        Stage::ConfirmCert(hex) => {
            let half = hex.len() / 2;
            let lines = [
                "The server uses a self-signed certificate. Its SHA-256 fingerprint:".to_owned(),
                hex[..half].to_owned(),
                hex[half..].to_owned(),
                "neomail will only connect to a server showing exactly this one.".into(),
                String::new(),
                "y trust it | any other key cancels".into(),
            ];
            popups::draw_message(frame, area, "Trust this certificate?", &lines, theme);
        }
    }
}

fn choice(value: &str, focused: bool) -> String {
    if focused {
        format!("< {value} >")
    } else {
        value.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend};

    use super::*;
    use crate::config::Settings;

    fn render(wizard: &mut Wizard, width: u16, height: u16) -> String {
        let theme = Settings::default().theme;
        let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
        term.draw(|frame| draw_form(frame, wizard, &theme, frame.area()))
            .unwrap();
        let buffer = term.backend().buffer().clone();
        (0..height)
            .map(|row| {
                (0..width)
                    .map(|column| buffer[(column, row)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn shows_the_form_with_a_masked_password() {
        let mut wizard = Wizard::add(vec![]);
        wizard.text[2].set_text("hunter2");
        let out = render(&mut wizard, 70, 22);
        println!("{out}");
        assert!(out.contains("Add account"));
        assert!(out.contains("imap.gmail.com"));
        assert!(out.contains("smtp.gmail.com"));
        assert!(out.contains("*******"));
        assert!(!out.contains("hunter2"));
    }

    #[test]
    fn scrolls_to_keep_the_focused_row_visible() {
        let mut wizard = Wizard::add(vec![]);
        wizard.focus = 12;
        let out = render(&mut wizard, 70, 8);
        assert!(out.contains("Copy to Sent"));
    }
}
