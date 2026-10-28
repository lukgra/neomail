//! Rendering. Each submodule draws one screen or widget from `App` state.

pub mod accounts;
pub mod body;
mod compose;
pub mod editor;
mod folders;
mod image;
mod messages;
mod popups;
mod reader;

use ratatui::{
    Frame,
    layout::{Constraint, Layout},
    text::{Line, Span},
    widgets::{Block, Paragraph},
};

use crate::app::{App, Mode};

const SIDEBAR_WIDTH: u16 = 26;
const MIN_LIST_WIDTH: u16 = 20;

pub fn draw(app: &mut App, f: &mut Frame) {
    f.render_widget(Block::new().style(app.theme.base()), f.area());
    let [main, bar] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(f.area());
    // The delete confirmation is drawn over whichever screen it was opened from.
    let screen = match (app.mode, &app.pending_delete) {
        (Mode::ConfirmDelete, Some(p)) => p.return_to,
        (Mode::ConfirmDelete, None) => Mode::List,
        (m, _) => m,
    };
    match screen {
        Mode::AccountForm => {
            let theme = app.theme.clone();
            if let Some(w) = &mut app.wizard {
                accounts::draw_form(f, w, &theme, main);
            }
        }
        Mode::Folders
        | Mode::List
        | Mode::Accounts
        | Mode::ConfirmRemove
        | Mode::ConfirmDelete
        | Mode::Search => {
            let [side, rest] = Layout::horizontal([
                Constraint::Length(SIDEBAR_WIDTH),
                Constraint::Min(MIN_LIST_WIDTH),
            ])
            .areas(main);
            folders::draw(app, f, side);
            messages::draw(app, f, rest);
            if matches!(app.mode, Mode::Accounts | Mode::ConfirmRemove) {
                popups::draw_accounts(app, f, main);
            }
        }
        Mode::Image => image::draw(app, f, main),
        Mode::Compose => compose::draw(app, f, main),
        Mode::Read | Mode::Links | Mode::Attachments => {
            reader::draw(app, f, main);
            match app.mode {
                Mode::Links => popups::draw_links(app, f, main),
                Mode::Attachments => popups::draw_attachments(app, f, main),
                _ => {}
            }
        }
    }

    if app.mode == Mode::ConfirmDelete
        && let Some(p) = &app.pending_delete
    {
        let (title, note) = if p.dest.is_some() {
            ("Delete this message?", "It will be moved to Trash.")
        } else {
            ("Delete permanently?", "This cannot be undone.")
        };
        let lines = [
            p.label.clone(),
            String::new(),
            note.to_owned(),
            "y delete | any other key cancels".into(),
        ];
        popups::draw_message(f, main, title, &lines, &app.theme);
    }

    if app.mode == Mode::ConfirmRemove
        && let Some(i) = app.pending_remove
        && let Some(a) = app.accounts.get(i)
    {
        let lines = [
            a.name.clone(),
            String::new(),
            "Its saved password is deleted too. Your mail stays on the server.".to_owned(),
            "y remove | any other key cancels".into(),
        ];
        popups::draw_message(f, main, "Remove this account?", &lines, &app.theme);
    }

    if let Some(prefix) = &app.which {
        popups::draw_which_key(app, prefix, f, main);
    }

    if app.mode == Mode::Search
        && let Some(input) = &mut app.search_input
    {
        let width = bar.width.saturating_sub(10).max(1);
        let view = input.view(width, 1);
        let line = Line::from(vec![
            Span::styled("search: ", app.theme.accent()),
            Span::raw(view.lines.concat()),
        ]);
        f.render_widget(Paragraph::new(line), bar);
        f.set_cursor_position((bar.x + 8 + view.cursor.0, bar.y));
        return;
    }

    let help = help_text(app.mode);
    let text = if app.status.is_empty() {
        help.to_string()
    } else {
        format!("{}  |  {help}", app.status)
    };
    f.render_widget(Paragraph::new(text).style(app.theme.dim()), bar);
}

fn help_text(mode: Mode) -> &'static str {
    match mode {
        Mode::Folders => "j/k move  Enter open  Tab messages  q quit",
        Mode::List => "j/k move  Enter read  x select  / search  d delete  e archive  q quit",
        Mode::Accounts => "j/k move  Enter switch  a add  e edit  d remove  * default  q close",
        Mode::AccountForm => "Tab next  Left/Right change  Ctrl-S test and save  Esc cancel",
        Mode::ConfirmRemove => "y remove  any other key cancel",
        Mode::Read => "j/k scroll  l links  a attach  d delete  e archive  m unread  q back",
        Mode::Links => "j/k move  Enter open link  q close",
        Mode::Attachments => "j/k move  Enter save to Downloads  v view image  q close",
        Mode::Image => "n/p next/prev  q back",
        Mode::ConfirmDelete => "y delete  any other key cancel",
        Mode::Search => "Enter search  Esc cancel  from: to: subject: body: unread starred since:",
        Mode::Compose => "Ctrl-S send  Esc discard  Tab/Shift-Tab field  Ctrl-Z undo",
    }
}
