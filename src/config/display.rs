//! `[display]`: how the message list is sorted and filtered.

use serde::Deserialize;

use crate::mail::Header;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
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

/// Starting values for the list view; all can be changed while running.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ViewOptions {
    pub sort: SortKey,
    pub order: Order,
    pub unread_only: bool,
    pub starred_only: bool,
}

impl ViewOptions {
    /// Indices into `headers`, filtered and ordered for display.
    pub fn apply(&self, headers: &[Header]) -> Vec<usize> {
        // `headers` arrives newest first and the sort is stable, so messages
        // with equal dates keep that order.
        let mut idx: Vec<usize> = (0..headers.len())
            .filter(|&index| !self.unread_only || !headers[index].seen)
            .filter(|&index| !self.starred_only || headers[index].flagged)
            .collect();
        match self.sort {
            SortKey::Date => idx.sort_by_key(|&index| std::cmp::Reverse(headers[index].timestamp)),
            SortKey::Arrival => idx.sort_by_key(|&index| std::cmp::Reverse(headers[index].uid)),
        }
        if self.order == Order::Oldest {
            idx.reverse();
        }
        idx
    }

    /// Short description for the list title, e.g. "date ↓ · unread".
    pub fn summary(&self) -> String {
        let mut summary = format!("{} {}", self.sort.label(), self.order.arrow());
        if self.unread_only {
            summary.push_str(" · unread");
        }
        if self.starred_only {
            summary.push_str(" · starred");
        }
        summary
    }
}
