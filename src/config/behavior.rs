//! `[behavior]`: how the app reacts to mail, as opposed to how it looks.

use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Behavior {
    pub mark_read_on_open: bool,
    pub refresh_interval: u64,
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
