//! Rendering, purely from `App` state. `screens` draws one screen per mode; `widgets`
//! holds the pieces they share (text editor, message body, popups).

pub mod screens;
pub mod widgets;

use ratatui::{
    Frame,
    layout::{Constraint, Layout},
    text::{Line, Span},
    widgets::{Block, Paragraph},
};

use crate::app::{App, Mode};
use crate::ui::screens::{accounts, compose, folders, image, messages, reader};
use crate::ui::widgets::popups;

const SIDEBAR_WIDTH: u16 = 26;
const MIN_LIST_WIDTH: u16 = 20;

pub fn draw(app: &mut App, frame: &mut Frame) {
    frame.render_widget(Block::new().style(app.settings.theme.base()), frame.area());
    let [main, bar] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(frame.area());
    // The delete confirmation is drawn over whichever screen it was opened from.
    let screen = match (app.mode, &app.pending_delete) {
        (Mode::ConfirmDelete, Some(pending)) => pending.return_to,
        (Mode::ConfirmDelete, None) => Mode::List,
        (mode, _) => mode,
    };
    match screen {
        Mode::AccountForm => {
            let theme = app.settings.theme.clone();
            if let Some(wizard) = &mut app.accounts.wizard {
                accounts::draw_form(frame, wizard, &theme, main);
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
            folders::draw(app, frame, side);
            messages::draw(app, frame, rest);
            if matches!(app.mode, Mode::Accounts | Mode::ConfirmRemove) {
                popups::draw_accounts(app, frame, main);
            }
        }
        Mode::Image => image::draw(app, frame, main),
        Mode::Compose => compose::draw(app, frame, main),
        Mode::Read | Mode::Links | Mode::Attachments => {
            reader::draw(app, frame, main);
            match app.mode {
                Mode::Links => popups::draw_links(app, frame, main),
                Mode::Attachments => popups::draw_attachments(app, frame, main),
                _ => {}
            }
        }
    }

    if app.mode == Mode::ConfirmDelete
        && let Some(pending) = &app.pending_delete
    {
        let (title, note) = if pending.dest.is_some() {
            ("Delete this message?", "It will be moved to Trash.")
        } else {
            ("Delete permanently?", "This cannot be undone.")
        };
        let lines = [
            pending.label.clone(),
            String::new(),
            note.to_owned(),
            "y delete | any other key cancels".into(),
        ];
        popups::draw_message(frame, main, title, &lines, &app.settings.theme);
    }

    if app.mode == Mode::ConfirmRemove
        && let Some(index) = app.accounts.pending_remove
        && let Some(account) = app.accounts.list.get(index)
    {
        let lines = [
            account.name.clone(),
            String::new(),
            "Its saved password is deleted too. Your mail stays on the server.".to_owned(),
            "y remove | any other key cancels".into(),
        ];
        popups::draw_message(
            frame,
            main,
            "Remove this account?",
            &lines,
            &app.settings.theme,
        );
    }

    if let Some(prefix) = &app.which {
        popups::draw_which_key(app, prefix, frame, main);
    }

    if app.mode == Mode::Search
        && let Some(input) = &mut app.messages.search_input
    {
        let width = bar.width.saturating_sub(10).max(1);
        let view = input.view(width, 1);
        let line = Line::from(vec![
            Span::styled("search: ", app.settings.theme.accent()),
            Span::raw(view.lines.concat()),
        ]);
        frame.render_widget(Paragraph::new(line), bar);
        frame.set_cursor_position((bar.x + 8 + view.cursor.0, bar.y));
        return;
    }

    let help = help_text(app.mode);
    let text = if app.status.is_empty() {
        help.to_string()
    } else {
        format!("{}  |  {help}", app.status)
    };
    frame.render_widget(Paragraph::new(text).style(app.settings.theme.dim()), bar);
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
