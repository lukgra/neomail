//! State-changing operations triggered by key handling.

use std::path::{Path, PathBuf};

use ratatui::widgets::ListState;

use crate::app::{App, Mode};
use crate::config::display::ViewOptions;
use crate::mail::Command;

impl App {
    pub(super) fn open_folder(&mut self, idx: usize) {
        let Some(folder) = self.folders.items.get(idx) else {
            return;
        };
        self.folders.loaded = Some(folder.name.clone());
        self.status = format!("loading {}...", folder.label);
        self.outbox.push(Command::FetchHeaders {
            folder: folder.name.clone(),
            page: 0,
        });
        self.messages.headers.clear();
        self.messages.view.clear();
        self.messages.has_more = false;
        self.messages.loading_more = false;
        self.messages.search = None;
        self.messages.selected.clear();
        self.messages.poll_baseline = None;
        self.messages.cursor.select(None);
        self.mode = Mode::List;
    }

    pub(super) fn open_accounts(&mut self) {
        self.reader.popup.select(Some(self.accounts.active));
        self.mode = Mode::Accounts;
    }

    /// Switches to another account; the run loop then starts a new worker.
    pub(super) fn switch_account(&mut self, idx: usize) {
        self.mode = Mode::List;
        if idx >= self.accounts.list.len() || idx == self.accounts.active {
            return;
        }
        self.accounts.active = idx;
        self.reconnect();
    }

    /// Drops everything loaded from the current account and starts a fresh worker for it.
    pub(super) fn reconnect(&mut self) {
        self.folders.items.clear();
        self.folders.cursor = ListState::default();
        self.folders.loaded = None;
        self.messages.headers.clear();
        self.messages.view.clear();
        self.messages.cursor.select(None);
        self.messages.has_more = false;
        self.messages.loading_more = false;
        self.messages.search = None;
        self.messages.selected.clear();
        self.messages.poll_baseline = None;
        self.reader.mail = None;
        self.reader.rendered = None;
        self.reader.scroll = 0;
        self.reader.image = None;
        self.outbox = vec![Command::ListFolders];
        self.status = format!("connecting to {}...", self.account().name);
        self.accounts.switch_pending = true;
    }

    pub(super) fn refresh(&mut self) {
        self.status = "refreshing...".into();
        self.outbox.push(Command::ListFolders);
        if let Some(folder) = self.folders.loaded.clone() {
            self.outbox.push(match self.messages.search.clone() {
                Some(query) => Command::Search { folder, query },
                None => Command::FetchHeaders { folder, page: 0 },
            });
        }
    }

    /// Requests the next page of older messages, if there is one and none is in flight.
    pub(super) fn load_more(&mut self) {
        if !self.messages.has_more || self.messages.loading_more {
            return;
        }
        let Some(folder) = self.folders.loaded.clone() else {
            return;
        };
        self.messages.loading_more = true;
        self.status = "loading more...".into();
        self.outbox.push(Command::FetchHeaders {
            folder,
            page: self.next_page(),
        });
    }

    pub(super) fn cycle_sort(&mut self) {
        self.change_view(|options| options.sort = options.sort.next());
    }

    pub(super) fn reverse_order(&mut self) {
        self.change_view(|options| options.order = options.order.toggled());
    }

    pub(super) fn toggle_unread_only(&mut self) {
        self.change_view(|options| options.unread_only = !options.unread_only);
    }

    pub(super) fn toggle_starred_only(&mut self) {
        self.change_view(|options| options.starred_only = !options.starred_only);
    }

    fn change_view(&mut self, change: impl FnOnce(&mut ViewOptions)) {
        change(&mut self.messages.options);
        // The order changed, so go back to the top rather than following the old cursor.
        self.rebuild_view(None);
        *self.messages.cursor.offset_mut() = 0;
        self.status = format!("showing: {}", self.messages.options.summary());
    }

    pub(super) fn open_selected_mail(&mut self) {
        let (Some(folder), Some(header)) = (self.folders.loaded.clone(), self.selected_header())
        else {
            return;
        };
        let uid = header.uid;
        self.status = "loading...".into();
        let mark_read = self.settings.behavior.mark_read_on_open;
        self.outbox.push(Command::FetchMail {
            folder,
            uid,
            mark_read,
        });
    }

    pub(super) fn close_mail(&mut self) {
        // Drop the body: nothing is kept in memory.
        self.reader.mail = None;
        self.reader.rendered = None;
        self.mode = Mode::List;
    }

    pub(super) fn open_popup(&mut self, mode: Mode, len: usize) {
        if len == 0 {
            self.status = "nothing to show".into();
            return;
        }
        self.reader.popup.select(Some(0));
        self.mode = mode;
    }

    pub(super) fn open_selected_link(&mut self) {
        let url = self
            .reader
            .popup
            .selected()
            .and_then(|position| self.links().get(position).cloned());
        if let Some(url) = url {
            self.status = match open::that(&url) {
                Ok(()) => format!("opened {url}"),
                Err(error) => format!("open failed: {error}"),
            };
        }
        self.mode = Mode::Read;
    }

    fn image_indices(&self) -> Vec<usize> {
        self.reader
            .mail
            .as_ref()
            .map(|mail_item| {
                mail_item
                    .attachments
                    .iter()
                    .enumerate()
                    .filter(|(_, attachment)| attachment.is_image())
                    .map(|(position, _)| position)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Shows the image `step` positions away from the current one (0 = current).
    pub(super) fn load_image(&mut self, step: isize) {
        let idxs = self.image_indices();
        if idxs.is_empty() {
            self.status = "no images in this message".into();
            self.mode = Mode::Read;
            return;
        }
        let pos = idxs
            .iter()
            .position(|&position| position == self.reader.image_idx)
            .unwrap_or(0) as isize;
        let next = idxs[(pos + step).rem_euclid(idxs.len() as isize) as usize];
        self.reader.image_idx = next;
        let Some(mail) = &self.reader.mail else {
            return;
        };
        match image::load_from_memory(&mail.attachments[next].data) {
            Ok(img) => {
                self.reader.image = Some(self.picker.new_resize_protocol(img));
                self.mode = Mode::Image;
            }
            Err(error) => {
                self.status = format!("cannot decode image: {error}");
                self.mode = Mode::Read;
            }
        }
    }

    pub(super) fn save_attachment(&mut self, idx: usize) {
        let Some(attachment) = self
            .reader
            .mail
            .as_ref()
            .and_then(|mail_item| mail_item.attachments.get(idx))
        else {
            return;
        };
        let dir = directories::UserDirs::new()
            .and_then(|dirs| dirs.download_dir().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        let path = unique_path(&dir, &sanitize_filename(&attachment.name));
        self.status = match std::fs::write(&path, &attachment.data) {
            Ok(()) => format!("saved {}", path.display()),
            Err(error) => format!("save failed: {error}"),
        };
    }

    pub(super) fn open_in_browser(&mut self) {
        let Some(mail_item) = &self.reader.mail else {
            return;
        };
        let (body, ext) = match mail_item.html_for_browser() {
            Some(html) => (html, "html"),
            None => (mail_item.text.clone().unwrap_or_default(), "txt"),
        };
        let path = std::env::temp_dir().join(format!(
            "neomail-{}-{}.{ext}",
            std::process::id(),
            mail_item.uid
        ));
        self.status = match std::fs::write(&path, body).and_then(|()| open::that(&path)) {
            Ok(()) => "opened in browser (temp file removed on quit)".into(),
            Err(error) => format!("open failed: {error}"),
        };
        self.temp_files.track(path);
    }
}

/// Replaces path separators and control characters so an attacker-controlled
/// attachment name can't escape the download directory.
fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|character| {
            if matches!(character, '/' | '\\') || character.is_control() {
                '_'
            } else {
                character
            }
        })
        .collect()
}

/// `dir/name`, or `dir/N-name` with the smallest free N if it already exists.
fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let mut path = dir.join(name);
    let mut attempt = 1;
    while path.exists() {
        path = dir.join(format!("{attempt}-{name}"));
        attempt += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use crate::app::actions::{sanitize_filename, unique_path};

    #[test]
    fn sanitizes_hostile_names() {
        assert_eq!(sanitize_filename("../../etc/passwd"), ".._.._etc_passwd");
        assert_eq!(sanitize_filename("a\\b\nc"), "a_b_c");
        assert_eq!(sanitize_filename("report.pdf"), "report.pdf");
    }

    #[test]
    fn picks_free_name() {
        let dir = std::env::temp_dir().join(format!("neomail-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "").unwrap();
        assert_eq!(unique_path(&dir, "a.txt"), dir.join("1-a.txt"));
        assert_eq!(unique_path(&dir, "b.txt"), dir.join("b.txt"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
