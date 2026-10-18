//! Rendering. Each submodule draws one screen or widget from `App` state.

pub mod body;
mod folders;
mod image;
mod messages;
mod popups;
mod reader;

use ratatui::{
    Frame,
    layout::{Constraint, Layout},
    style::{Color, Modifier, Style},
    widgets::Paragraph,
};

use crate::app::{App, Mode};

const SIDEBAR_WIDTH: u16 = 26;
const MIN_LIST_WIDTH: u16 = 20;

pub fn draw(app: &mut App, f: &mut Frame) {
    let [main, bar] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(f.area());
    match app.mode {
        Mode::Folders | Mode::List | Mode::Accounts => {
            let [side, rest] = Layout::horizontal([
                Constraint::Length(SIDEBAR_WIDTH),
                Constraint::Min(MIN_LIST_WIDTH),
            ])
            .areas(main);
            folders::draw(app, f, side);
            messages::draw(app, f, rest);
            if app.mode == Mode::Accounts {
                popups::draw_accounts(app, f, main);
            }
        }
        Mode::Image => image::draw(app, f, main),
        Mode::Read | Mode::Links | Mode::Attachments => {
            reader::draw(app, f, main);
            match app.mode {
                Mode::Links => popups::draw_links(app, f, main),
                Mode::Attachments => popups::draw_attachments(app, f, main),
                _ => {}
            }
        }
    }

    let help = help_text(app.mode);
    let text = if app.status.is_empty() {
        help.to_string()
    } else {
        format!("{}  |  {help}", app.status)
    };
    f.render_widget(
        Paragraph::new(text).style(Style::default().fg(Color::DarkGray)),
        bar,
    );
}

fn help_text(mode: Mode) -> &'static str {
    match mode {
        Mode::Folders => "j/k move  Enter open folder  Tab messages  A accounts  r refresh  q quit",
        Mode::List => {
            "j/k move  Enter read  s sort  S reverse  u unread  Tab/h folders  A accounts  r refresh  q quit"
        }
        Mode::Accounts => "j/k move  Enter switch account  q close",
        Mode::Read => {
            "j/k scroll  space/b page  l links  a attachments  i images  o browser  q back"
        }
        Mode::Links => "j/k move  Enter open link  q close",
        Mode::Attachments => "j/k move  Enter save to Downloads  v view image  q close",
        Mode::Image => "n/p next/prev  q back",
    }
}

/// (border, highlight) styles for a pane, depending on whether it has focus.
fn pane_styles(focused: bool) -> (Style, Style) {
    if focused {
        (
            Style::default().fg(Color::Cyan),
            Style::default().add_modifier(Modifier::REVERSED),
        )
    } else {
        (
            Style::default(),
            Style::default().add_modifier(Modifier::UNDERLINED),
        )
    }
}
