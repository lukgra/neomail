//! How the message list is sorted and filtered.

use serde::{Deserialize, Serialize};

use crate::mail::Header;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortKey {
    /// By the message's `Date` header.
    #[default]
    Date,
    /// By message UID, i.e. the order the server stored them in.
    Arrival,
}

impl SortKey {
    pub fn next(self) -> Self {
        match self {
            Self::Date => Self::Arrival,
            Self::Arrival => Self::Date,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Date => "date",
            Self::Arrival => "arrival",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Order {
    #[default]
    Newest,
    Oldest,
}

impl Order {
    pub fn toggled(self) -> Self {
        match self {
            Self::Newest => Self::Oldest,
            Self::Oldest => Self::Newest,
        }
    }

    pub fn arrow(self) -> &'static str {
        match self {
            Self::Newest => "↓",
            Self::Oldest => "↑",
        }
    }
}

fn yes() -> bool {
    true
}

fn default_refresh() -> u64 {
    60
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewOptions {
    #[serde(default)]
    pub sort: SortKey,
    #[serde(default)]
    pub order: Order,
    #[serde(default)]
    pub unread_only: bool,
    #[serde(default)]
    pub starred_only: bool,
    /// Mark a message as read when it is opened.
    #[serde(default = "yes")]
    pub mark_read_on_open: bool,
    /// Seconds between checks for new mail; 0 turns it off.
    #[serde(default = "default_refresh")]
    pub refresh_interval: u64,
    /// Ring the terminal bell when new mail arrives.
    #[serde(default)]
    pub bell: bool,
}

impl Default for ViewOptions {
    fn default() -> Self {
        Self {
            sort: SortKey::default(),
            order: Order::default(),
            unread_only: false,
            starred_only: false,
            mark_read_on_open: true,
            refresh_interval: default_refresh(),
            bell: false,
        }
    }
}

impl ViewOptions {
    /// Indices into `headers`, filtered and ordered for display.
    pub fn apply(&self, headers: &[Header]) -> Vec<usize> {
        // `headers` arrives newest first and the sort is stable, so messages
        // with equal dates keep that order.
        let mut idx: Vec<usize> = (0..headers.len())
            .filter(|&i| !self.unread_only || !headers[i].seen)
            .filter(|&i| !self.starred_only || headers[i].flagged)
            .collect();
        match self.sort {
            SortKey::Date => idx.sort_by_key(|&i| std::cmp::Reverse(headers[i].timestamp)),
            SortKey::Arrival => idx.sort_by_key(|&i| std::cmp::Reverse(headers[i].uid)),
        }
        if self.order == Order::Oldest {
            idx.reverse();
        }
        idx
    }

    /// Short description for the list title, e.g. "date ↓ · unread".
    pub fn summary(&self) -> String {
        let mut s = format!("{} {}", self.sort.label(), self.order.arrow());
        if self.unread_only {
            s.push_str(" · unread");
        }
        if self.starred_only {
            s.push_str(" · starred");
        }
        s
    }
}
