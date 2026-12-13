//! Deleting, archiving and moving messages to spam.

use super::Targets;
use crate::app::{App, Mode, PendingDelete};
use crate::mail::{Command, Role};

impl App {
    pub(in crate::app) fn archive_message(&mut self) {
        let Some(targets) = self.need_targets() else {
            return;
        };
        if self.role_of(&targets.folder) == Some(Role::Archive) {
            self.status = "already in the archive".into();
            return;
        }
        let Some(dest) = self.folder_with_role(Role::Archive) else {
            self.status = "no Archive folder found on this account".into();
            return;
        };
        self.move_messages(targets, dest, "archived");
    }

    /// Moves to Junk; inside Junk it moves back to the Inbox instead.
    pub(in crate::app) fn spam_message(&mut self) {
        let Some(targets) = self.need_targets() else {
            return;
        };
        if self.role_of(&targets.folder) == Some(Role::Junk) {
            match self.folder_with_role(Role::Inbox) {
                Some(inbox) => self.move_messages(targets, inbox, "not spam: moved to Inbox"),
                None => self.status = "no Inbox folder found".into(),
            }
            return;
        }
        match self.folder_with_role(Role::Junk) {
            Some(junk) => self.move_messages(targets, junk, "marked as spam"),
            None => self.status = "no Junk/Spam folder found on this account".into(),
        }
    }

    /// Asks first, then moves to Trash. Inside Trash (or without one) it deletes for good.
    pub(in crate::app) fn delete_message(&mut self) {
        let Some(targets) = self.need_targets() else {
            return;
        };
        let dest = self
            .folder_with_role(Role::Trash)
            .filter(|_| self.role_of(&targets.folder) != Some(Role::Trash));
        self.pending_delete = Some(PendingDelete {
            folder: targets.folder,
            uids: targets.uids,
            dest,
            label: targets.label,
            return_to: self.mode,
        });
        self.mode = Mode::ConfirmDelete;
    }

    /// Deletes for good right away, skipping Trash and the confirmation.
    pub(in crate::app) fn force_delete(&mut self) {
        let Some(targets) = self.need_targets() else {
            return;
        };
        self.expunge(targets.folder, &targets.uids);
    }

    pub(in crate::app) fn finish_delete(&mut self, confirmed: bool) {
        let Some(pending) = self.pending_delete.take() else {
            self.mode = Mode::List;
            return;
        };
        self.mode = pending.return_to;
        if !confirmed {
            return;
        }
        match pending.dest {
            Some(dest) => {
                let targets = Targets {
                    folder: pending.folder,
                    uids: pending.uids,
                    label: pending.label,
                };
                self.move_messages(targets, dest, "moved to Trash");
            }
            None => self.expunge(pending.folder, &pending.uids),
        }
    }

    pub(super) fn expunge(&mut self, folder: String, uids: &[u32]) {
        self.outbox.push(Command::Expunge {
            folder,
            uids: uids.to_vec(),
        });
        self.outbox.push(Command::ListFolders);
        self.remove_from_list(uids);
        self.status = "deleted".into();
    }

    pub(super) fn move_messages(&mut self, targets: Targets, dest: String, done: &str) {
        self.outbox.push(Command::Move {
            folder: targets.folder,
            uids: targets.uids.clone(),
            dest,
        });
        self.outbox.push(Command::ListFolders);
        self.remove_from_list(&targets.uids);
        self.status = done.into();
    }

    /// Drops messages from the visible list and closes the reader, keeping the cursor in place.
    pub(super) fn remove_from_list(&mut self, uids: &[u32]) {
        let position = self.messages.cursor.selected();
        let unseen = self
            .messages
            .headers
            .iter()
            .filter(|header| uids.contains(&header.uid) && !header.seen)
            .count();
        let removed = self.messages.headers.len();
        self.messages
            .headers
            .retain(|header| !uids.contains(&header.uid));
        let removed = removed - self.messages.headers.len();
        self.adjust_unseen(-(unseen as i64));
        if let Some(baseline) = &mut self.messages.poll_baseline {
            baseline.0 = baseline.0.saturating_sub(removed as u32);
        }
        self.messages.selected.retain(|uid| !uids.contains(uid));
        self.rebuild_view(None);
        if !self.messages.view.is_empty() {
            self.messages.cursor.select(Some(
                position.unwrap_or(0).min(self.messages.view.len() - 1),
            ));
        }
        self.reader.mail = None;
        self.reader.rendered = None;
        self.mode = Mode::List;
    }
}
