//! Searching the open folder.

use crate::app::{App, Mode};
use crate::mail::Command;
use crate::ui::widgets::editor::Editor;

impl App {
    pub(in crate::app) fn open_search(&mut self) {
        if self.folders.loaded.is_none() {
            return;
        }
        if self.mode == Mode::Read {
            self.close_mail();
        }
        let text = self.messages.search.clone().unwrap_or_default();
        self.messages.search_input = Some(Editor::new(false).with_text(&text));
        self.mode = Mode::Search;
    }

    pub(in crate::app) fn run_search(&mut self) {
        let query = self
            .messages
            .search_input
            .take()
            .map(|editor| editor.text().trim().to_owned())
            .unwrap_or_default();
        self.mode = Mode::List;
        if query.is_empty() {
            return self.clear_search();
        }
        let Some(folder) = self.folders.loaded.clone() else {
            return;
        };
        self.messages.search = Some(query.clone());
        self.messages.selected.clear();
        self.messages.headers.clear();
        self.messages.view.clear();
        self.messages.cursor.select(None);
        self.messages.has_more = false;
        self.status = "searching...".into();
        self.outbox.push(Command::Search { folder, query });
    }

    /// Leaves search results and shows the whole folder again.
    pub(in crate::app) fn clear_search(&mut self) {
        if self.messages.search.take().is_none() {
            return;
        }
        self.messages.selected.clear();
        if let Some(folder) = self.folders.loaded.clone() {
            self.status = "loading...".into();
            self.outbox.push(Command::FetchHeaders { folder, page: 0 });
        }
    }

    pub(in crate::app) fn cancel_search_input(&mut self) {
        self.messages.search_input = None;
        self.mode = Mode::List;
    }

    // ---- new mail ----
}
