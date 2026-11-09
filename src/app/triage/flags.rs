//! Read and star flags, and multi-select marks.

use super::Targets;
use crate::app::App;
use crate::mail::{Command, MailFlag};

impl App {
    pub(super) fn adjust_unseen(&mut self, delta: i64) {
        if let Some(unseen) = self
            .folders
            .loaded
            .as_ref()
            .and_then(|loaded| {
                self.folders
                    .items
                    .iter_mut()
                    .find(|folder| &folder.name == loaded)
            })
            .and_then(|folder| folder.unseen.as_mut())
        {
            *unseen = u32::try_from((i64::from(*unseen) + delta).max(0)).unwrap_or(u32::MAX);
        }
    }

    /// Marks everything read, or (if everything already is) unread.
    pub(in crate::app) fn toggle_read(&mut self) {
        let Some(targets) = self.need_targets() else {
            return;
        };
        let any_unread = self
            .messages
            .headers
            .iter()
            .any(|header| targets.uids.contains(&header.uid) && !header.seen);
        self.set_flag(&targets, MailFlag::Seen, any_unread);
        self.status = if any_unread {
            "marked as read"
        } else {
            "marked as unread"
        }
        .into();
    }

    /// Stars everything, or (if everything is starred already) removes the star.
    pub(in crate::app) fn toggle_star(&mut self) {
        let Some(targets) = self.need_targets() else {
            return;
        };
        let any_plain = targets.uids.iter().any(|uid| {
            self.messages
                .headers
                .iter()
                .find(|header| header.uid == *uid)
                .is_none_or(|header| !header.flagged)
        });
        self.set_flag(&targets, MailFlag::Flagged, any_plain);
        self.status = if any_plain { "starred" } else { "star removed" }.into();
    }

    pub(super) fn set_flag(&mut self, targets: &Targets, flag: MailFlag, on: bool) {
        let keep = self.selected_header().map(|header| header.uid);
        let mut changed = 0i64;
        for header in self
            .messages
            .headers
            .iter_mut()
            .filter(|header| targets.uids.contains(&header.uid))
        {
            let slot = match flag {
                MailFlag::Seen => &mut header.seen,
                MailFlag::Flagged => &mut header.flagged,
            };
            if *slot != on {
                *slot = on;
                changed += 1;
            }
        }
        if flag == MailFlag::Seen {
            self.adjust_unseen(if on { -changed } else { changed });
        }
        self.outbox.push(Command::SetFlag {
            folder: targets.folder.clone(),
            uids: targets.uids.clone(),
            flag,
            on,
        });
        self.rebuild_view(keep);
    }

    // ---- multi-select ----

    /// Marks or unmarks the message under the cursor and moves down.
    pub(in crate::app) fn toggle_select(&mut self) {
        let Some(uid) = self.selected_header().map(|header| header.uid) else {
            return;
        };
        if !self.messages.selected.remove(&uid) {
            self.messages.selected.insert(uid);
        }
        self.messages.cursor.select_next();
        self.status = format!("{} selected", self.messages.selected.len());
    }

    /// Marks every visible message, or clears the marks if they are all marked already.
    pub(in crate::app) fn select_all(&mut self) {
        let all: Vec<u32> = self
            .messages
            .view
            .iter()
            .map(|&index| self.messages.headers[index].uid)
            .collect();
        if !all.is_empty() && all.iter().all(|uid| self.messages.selected.contains(uid)) {
            self.messages.selected.clear();
        } else {
            self.messages.selected.extend(all);
        }
        self.status = format!("{} selected", self.messages.selected.len());
    }

    // ---- search ----
}
