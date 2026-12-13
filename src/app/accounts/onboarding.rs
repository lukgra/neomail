//! First start: the account form runs on its own until one account is saved.

use futures::StreamExt;
use ratatui::crossterm::event::{Event as TermEvent, EventStream, KeyEventKind};
use ratatui::{DefaultTerminal, Frame};

use super::{Outcome, Wizard};
use crate::config::theme::Theme;

/// Runs the form on its own, for the very first account. Returns whether one was saved.
pub async fn onboarding(term: &mut DefaultTerminal, theme: &Theme) -> anyhow::Result<bool> {
    let mut wizard = Wizard::add(Vec::new());
    let mut input = EventStream::new();
    loop {
        term.draw(|frame: &mut Frame| {
            crate::ui::screens::accounts::draw_form(frame, &mut wizard, theme, frame.area());
        })?;
        let outcome = tokio::select! {
            message = wizard.next_msg() => wizard.on_msg(message),
            ev = input.next() => match ev {
                Some(Ok(TermEvent::Key(key_event))) if key_event.kind == KeyEventKind::Press => wizard.key(key_event),
                Some(Ok(TermEvent::Paste(text))) => { wizard.paste(&text); Outcome::Pending }
                Some(Ok(_)) => Outcome::Pending,
                Some(Err(error)) => return Err(error.into()),
                None => Outcome::Cancelled,
            },
        };
        match outcome {
            Outcome::Pending => {}
            Outcome::Cancelled => return Ok(false),
            Outcome::Saved(_) => return Ok(true),
        }
    }
}
