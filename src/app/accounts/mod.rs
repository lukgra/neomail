//! The add/edit account form, plus account management inside the app.
//!
//! `Wizard` is self-contained (it owns the channel its background checks report
//! on) so it can run inside `App` or on its own before the first account exists.

mod manage;
mod onboarding;
mod row;
mod wizard;

pub use onboarding::onboarding;
pub use row::Row;
pub use wizard::{MsgHandle, Outcome, Stage, Wizard};
