//! New-mail polling and paging.

use crate::app::{App, Mode};
use crate::mail::{Command, HEADER_PAGE};

impl App {
    /// Asks the server whether the open folder changed. Called on a timer.
    pub fn poll(&mut self) {
        let Some(folder) = self.folders.loaded.clone() else {
            return;
        };
        if self.settings.behavior.refresh_interval == 0
            || !self.outbox.is_empty()
            || self.messages.loading_more
            || self.mode == Mode::Compose
        {
            return;
        }
        self.outbox.push(Command::Poll { folder });
    }

    pub(in crate::app) fn on_polled(
        &mut self,
        folder: String,
        exists: u32,
        uid_next: u32,
        unseen: u32,
    ) {
        if self.folders.loaded.as_deref() != Some(folder.as_str()) {
            return;
        }
        if let Some(folder_entry) = self
            .folders
            .items
            .iter_mut()
            .find(|folder_entry| folder_entry.name == folder)
        {
            folder_entry.unseen = Some(unseen);
        }
        let Some(prev) = self.messages.poll_baseline.replace((exists, uid_next)) else {
            return; // the first answer is only the baseline
        };
        if prev == (exists, uid_next) {
            return;
        }
        self.outbox.push(Command::ListFolders);
        if self.messages.search.is_none() {
            self.outbox.push(Command::FetchHeaders { folder, page: 0 });
        }
        let new = uid_next.saturating_sub(prev.1);
        if new > 0 {
            self.messages.notice = Some(if new == 1 {
                "1 new message".into()
            } else {
                format!("{new} new messages")
            });
            self.ring = self.settings.behavior.bell;
        }
    }

    /// Page number to request so that the next batch continues after what is loaded.
    pub(in crate::app) fn next_page(&self) -> u32 {
        u32::try_from(self.messages.headers.len() / HEADER_PAGE).unwrap_or(u32::MAX)
    }
}
