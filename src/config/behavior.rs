//! `[behavior]`: how the app reacts to mail, as opposed to how it looks.

use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Behavior {
    /// Mark a message as read when it is opened.
    pub mark_read_on_open: bool,
    /// Seconds between checks for new mail; 0 turns it off.
    pub refresh_interval: u64,
    /// Ring the terminal bell when new mail arrives.
    pub bell: bool,
}

impl Default for Behavior {
    fn default() -> Self {
        Self {
            mark_read_on_open: true,
            refresh_interval: 60,
            bell: false,
        }
    }
}
