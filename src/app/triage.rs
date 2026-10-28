//! Acting on messages: delete, archive, spam, flags, multi-select, search and new-mail polling.

use crate::app::{App, Mode, PendingDelete};
use crate::mail::{Command, HEADER_PAGE, MailFlag, Role};
use crate::ui::editor::Editor;

/// The messages an action applies to.
struct Targets {
    folder: String,
    uids: Vec<u32>,
    /// What to call them in messages: the subject, or "3 messages".
    label: String,
}

impl App {
    /// The marked messages, else the one under the cursor, else the open one.
    fn targets(&self) -> Option<Targets> {
        match self.mode {
            Mode::Read => self.mail.as_ref().map(|m| Targets {
                folder: m.folder.clone(),
                uids: vec![m.uid],
                label: m.subject.clone(),
            }),
            Mode::List => {
                let folder = self.loaded.clone()?;
                if self.selected.is_empty() {
                    let h = self.selected_header()?;
                    return Some(Targets {
                        folder,
                        uids: vec![h.uid],
                        label: h.subject.clone(),
                    });
                }
                let uids: Vec<u32> = self
                    .view
                    .iter()
                    .map(|&i| self.headers[i].uid)
                    .filter(|u| self.selected.contains(u))
                    .collect();
                let label = match uids.len() {
                    1 => "1 message".to_owned(),
                    n => format!("{n} messages"),
                };
                Some(Targets {
                    folder,
                    uids,
                    label,
                })
            }
            _ => None,
        }
    }

    fn folder_with_role(&self, role: Role) -> Option<String> {
        self.folders
            .iter()
            .find(|f| f.role == role)
            .map(|f| f.name.clone())
    }

    fn role_of(&self, folder: &str) -> Option<Role> {
        self.folders
            .iter()
            .find(|f| f.name == folder)
            .map(|f| f.role)
    }

    fn need_targets(&mut self) -> Option<Targets> {
        let t = self.targets().filter(|t| !t.uids.is_empty());
        if t.is_none() {
            self.status = "select a message first".into();
        }
        t
    }

    pub(super) fn archive_message(&mut self) {
        let Some(t) = self.need_targets() else { return };
        if self.role_of(&t.folder) == Some(Role::Archive) {
            self.status = "already in the archive".into();
            return;
        }
        let Some(dest) = self.folder_with_role(Role::Archive) else {
            self.status = "no Archive folder found on this account".into();
            return;
        };
        self.move_messages(t, dest, "archived");
    }

    /// Moves to Junk; inside Junk it moves back to the Inbox instead.
    pub(super) fn spam_message(&mut self) {
        let Some(t) = self.need_targets() else { return };
        if self.role_of(&t.folder) == Some(Role::Junk) {
            match self.folder_with_role(Role::Inbox) {
                Some(inbox) => self.move_messages(t, inbox, "not spam: moved to Inbox"),
                None => self.status = "no Inbox folder found".into(),
            }
            return;
        }
        match self.folder_with_role(Role::Junk) {
            Some(junk) => self.move_messages(t, junk, "marked as spam"),
            None => self.status = "no Junk/Spam folder found on this account".into(),
        }
    }

    /// Asks first, then moves to Trash. Inside Trash (or without one) it deletes for good.
    pub(super) fn delete_message(&mut self) {
        let Some(t) = self.need_targets() else { return };
        let dest = self
            .folder_with_role(Role::Trash)
            .filter(|_| self.role_of(&t.folder) != Some(Role::Trash));
        self.pending_delete = Some(PendingDelete {
            folder: t.folder,
            uids: t.uids,
            dest,
            label: t.label,
            return_to: self.mode,
        });
        self.mode = Mode::ConfirmDelete;
    }

    /// Deletes for good right away, skipping Trash and the confirmation.
    pub(super) fn force_delete(&mut self) {
        let Some(t) = self.need_targets() else { return };
        self.expunge(t.folder, t.uids);
    }

    pub(super) fn finish_delete(&mut self, confirmed: bool) {
        let Some(p) = self.pending_delete.take() else {
            self.mode = Mode::List;
            return;
        };
        self.mode = p.return_to;
        if !confirmed {
            return;
        }
        match p.dest {
            Some(dest) => {
                let t = Targets {
                    folder: p.folder,
                    uids: p.uids,
                    label: p.label,
                };
                self.move_messages(t, dest, "moved to Trash");
            }
            None => self.expunge(p.folder, p.uids),
        }
    }

    fn expunge(&mut self, folder: String, uids: Vec<u32>) {
        self.outbox.push(Command::Expunge {
            folder,
            uids: uids.clone(),
        });
        self.outbox.push(Command::ListFolders);
        self.remove_from_list(&uids);
        self.status = "deleted".into();
    }

    fn move_messages(&mut self, t: Targets, dest: String, done: &str) {
        self.outbox.push(Command::Move {
            folder: t.folder,
            uids: t.uids.clone(),
            dest,
        });
        self.outbox.push(Command::ListFolders);
        self.remove_from_list(&t.uids);
        self.status = done.into();
    }

    /// Drops messages from the visible list and closes the reader, keeping the cursor in place.
    fn remove_from_list(&mut self, uids: &[u32]) {
        let at = self.list.selected();
        let unseen = self
            .headers
            .iter()
            .filter(|h| uids.contains(&h.uid) && !h.seen)
            .count();
        let removed = self.headers.len();
        self.headers.retain(|h| !uids.contains(&h.uid));
        let removed = removed - self.headers.len();
        self.adjust_unseen(-(unseen as i64));
        if let Some(b) = &mut self.poll_baseline {
            b.0 = b.0.saturating_sub(removed as u32);
        }
        self.selected.retain(|u| !uids.contains(u));
        self.rebuild_view(None);
        if !self.view.is_empty() {
            self.list
                .select(Some(at.unwrap_or(0).min(self.view.len() - 1)));
        }
        self.mail = None;
        self.rendered = None;
        self.mode = Mode::List;
    }

    fn adjust_unseen(&mut self, delta: i64) {
        if let Some(n) = self
            .loaded
            .as_ref()
            .and_then(|l| self.folders.iter_mut().find(|f| &f.name == l))
            .and_then(|f| f.unseen.as_mut())
        {
            *n = u32::try_from((i64::from(*n) + delta).max(0)).unwrap_or(u32::MAX);
        }
    }

    /// Marks everything read, or (if everything already is) unread.
    pub(super) fn toggle_read(&mut self) {
        let Some(t) = self.need_targets() else { return };
        let any_unread = self
            .headers
            .iter()
            .any(|h| t.uids.contains(&h.uid) && !h.seen);
        self.set_flag(&t, MailFlag::Seen, any_unread);
        self.status = if any_unread {
            "marked as read"
        } else {
            "marked as unread"
        }
        .into();
    }

    /// Stars everything, or (if everything is starred already) removes the star.
    pub(super) fn toggle_star(&mut self) {
        let Some(t) = self.need_targets() else { return };
        let any_plain = t.uids.iter().any(|u| {
            self.headers
                .iter()
                .find(|h| h.uid == *u)
                .is_none_or(|h| !h.flagged)
        });
        self.set_flag(&t, MailFlag::Flagged, any_plain);
        self.status = if any_plain { "starred" } else { "star removed" }.into();
    }

    fn set_flag(&mut self, t: &Targets, flag: MailFlag, on: bool) {
        let keep = self.selected_header().map(|h| h.uid);
        let mut changed = 0i64;
        for h in self.headers.iter_mut().filter(|h| t.uids.contains(&h.uid)) {
            let slot = match flag {
                MailFlag::Seen => &mut h.seen,
                MailFlag::Flagged => &mut h.flagged,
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
            folder: t.folder.clone(),
            uids: t.uids.clone(),
            flag,
            on,
        });
        self.rebuild_view(keep);
    }

    // ---- multi-select ----

    /// Marks or unmarks the message under the cursor and moves down.
    pub(super) fn toggle_select(&mut self) {
        let Some(uid) = self.selected_header().map(|h| h.uid) else {
            return;
        };
        if !self.selected.remove(&uid) {
            self.selected.insert(uid);
        }
        self.list.select_next();
        self.status = format!("{} selected", self.selected.len());
    }

    /// Marks every visible message, or clears the marks if they are all marked already.
    pub(super) fn select_all(&mut self) {
        let all: Vec<u32> = self.view.iter().map(|&i| self.headers[i].uid).collect();
        if !all.is_empty() && all.iter().all(|u| self.selected.contains(u)) {
            self.selected.clear();
        } else {
            self.selected.extend(all);
        }
        self.status = format!("{} selected", self.selected.len());
    }

    // ---- search ----

    pub(super) fn open_search(&mut self) {
        if self.loaded.is_none() {
            return;
        }
        if self.mode == Mode::Read {
            self.close_mail();
        }
        let text = self.search.clone().unwrap_or_default();
        self.search_input = Some(Editor::new(false).with_text(&text));
        self.mode = Mode::Search;
    }

    pub(super) fn run_search(&mut self) {
        let query = self
            .search_input
            .take()
            .map(|e| e.text().trim().to_owned())
            .unwrap_or_default();
        self.mode = Mode::List;
        if query.is_empty() {
            return self.clear_search();
        }
        let Some(folder) = self.loaded.clone() else {
            return;
        };
        self.search = Some(query.clone());
        self.selected.clear();
        self.headers.clear();
        self.view.clear();
        self.list.select(None);
        self.has_more = false;
        self.status = "searching...".into();
        self.outbox.push(Command::Search { folder, query });
    }

    /// Leaves search results and shows the whole folder again.
    pub(super) fn clear_search(&mut self) {
        if self.search.take().is_none() {
            return;
        }
        self.selected.clear();
        if let Some(folder) = self.loaded.clone() {
            self.status = "loading...".into();
            self.outbox.push(Command::FetchHeaders { folder, page: 0 });
        }
    }

    pub(super) fn cancel_search_input(&mut self) {
        self.search_input = None;
        self.mode = Mode::List;
    }

    // ---- new mail ----

    /// Asks the server whether the open folder changed. Called on a timer.
    pub fn poll(&mut self) {
        let Some(folder) = self.loaded.clone() else {
            return;
        };
        if self.behavior.refresh_interval == 0
            || !self.outbox.is_empty()
            || self.loading_more
            || self.mode == Mode::Compose
        {
            return;
        }
        self.outbox.push(Command::Poll { folder });
    }

    pub(super) fn on_polled(&mut self, folder: String, exists: u32, uid_next: u32, unseen: u32) {
        if self.loaded.as_deref() != Some(folder.as_str()) {
            return;
        }
        if let Some(f) = self.folders.iter_mut().find(|f| f.name == folder) {
            f.unseen = Some(unseen);
        }
        let Some(prev) = self.poll_baseline.replace((exists, uid_next)) else {
            return; // the first answer is only the baseline
        };
        if prev == (exists, uid_next) {
            return;
        }
        self.outbox.push(Command::ListFolders);
        if self.search.is_none() {
            self.outbox.push(Command::FetchHeaders { folder, page: 0 });
        }
        let new = uid_next.saturating_sub(prev.1);
        if new > 0 {
            self.notice = Some(if new == 1 {
                "1 new message".into()
            } else {
                format!("{new} new messages")
            });
            self.ring = self.behavior.bell;
        }
    }

    /// Page number to request so that the next batch continues after what is loaded.
    pub(super) fn next_page(&self) -> u32 {
        u32::try_from(self.headers.len() / HEADER_PAGE).unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use crate::app::{App, Mode, test_app};
    use crate::mail::{Command, Event, Folder, Header, MailFlag, Role};

    fn folder(name: &str, role: Role) -> Folder {
        Folder {
            name: name.into(),
            label: name.into(),
            role,
            depth: 0,
            unseen: Some(3),
        }
    }

    fn mailbox(open: &str) -> App {
        let mut app = test_app();
        app.folders = vec![
            folder("INBOX", Role::Inbox),
            folder("Trash", Role::Trash),
            folder("Archive", Role::Archive),
            folder("Junk", Role::Junk),
        ];
        app.loaded = Some(open.into());
        app.headers = (1..=3)
            .map(|uid| Header {
                uid,
                seen: false,
                flagged: false,
                from: "a".into(),
                to: "b".into(),
                subject: format!("msg {uid}"),
                date: String::new(),
                timestamp: i64::from(10 - uid),
            })
            .collect();
        app.rebuild_view(None);
        app.list.select(Some(1));
        app.mode = Mode::List;
        app.outbox.clear();
        app
    }

    fn press(app: &mut App, c: char) {
        app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }

    fn press_code(app: &mut App, code: KeyCode) {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    #[test]
    fn delete_moves_to_trash_and_keeps_cursor() {
        let mut app = mailbox("INBOX");
        press(&mut app, 'd');
        assert_eq!(app.mode, Mode::ConfirmDelete);
        assert!(app.outbox.is_empty(), "nothing happens before confirming");
        press(&mut app, 'y');
        assert!(matches!(
            &app.outbox[0],
            Command::Move { folder, uids, dest }
                if folder == "INBOX" && uids == &[2] && dest == "Trash"
        ));
        assert_eq!(app.view.len(), 2);
        assert_eq!(app.list.selected(), Some(1));
        assert_eq!(app.selected_header().unwrap().uid, 3);
    }

    #[test]
    fn archive_moves_to_archive_folder() {
        let mut app = mailbox("INBOX");
        press(&mut app, 'e');
        assert!(matches!(
            &app.outbox[0],
            Command::Move { dest, .. } if dest == "Archive"
        ));
        let mut app = mailbox("Archive");
        press(&mut app, 'e');
        assert!(app.outbox.is_empty());
        assert!(app.status.contains("already"));
    }

    #[test]
    fn deleting_inside_trash_is_permanent() {
        let mut app = mailbox("Trash");
        press(&mut app, 'd');
        assert_eq!(app.mode, Mode::ConfirmDelete);
        assert!(app.outbox.is_empty());
        press(&mut app, 'n');
        assert_eq!(app.mode, Mode::List);
        assert_eq!(app.view.len(), 3);

        press(&mut app, 'd');
        press(&mut app, 'y');
        assert!(matches!(&app.outbox[0], Command::Expunge { uids, .. } if uids == &[2]));
        assert_eq!(app.view.len(), 2);
        assert_eq!(app.mode, Mode::List);
    }

    #[test]
    fn leader_menu_reaches_delete() {
        let mut app = mailbox("INBOX");
        press(&mut app, ' ');
        press(&mut app, 'd');
        assert_eq!(app.mode, Mode::ConfirmDelete);
        press(&mut app, 'y');
        assert!(matches!(&app.outbox[0], Command::Move { .. }));
    }

    #[test]
    fn cancelling_the_confirmation_changes_nothing() {
        let mut app = mailbox("INBOX");
        press(&mut app, 'd');
        press_code(&mut app, KeyCode::Esc);
        assert_eq!(app.mode, Mode::List);
        assert!(app.outbox.is_empty());
        assert_eq!(app.view.len(), 3);
    }

    #[test]
    fn shift_d_deletes_for_good_without_asking() {
        let mut app = mailbox("INBOX");
        press(&mut app, 'D');
        assert_eq!(app.mode, Mode::List);
        assert!(matches!(&app.outbox[0], Command::Expunge { uids, .. } if uids == &[2]));
        assert_eq!(app.view.len(), 2);

        let mut app = mailbox("INBOX");
        press(&mut app, ' ');
        press(&mut app, 'D');
        assert!(matches!(&app.outbox[0], Command::Expunge { .. }));
    }

    #[test]
    fn spam_goes_to_junk_and_back() {
        let mut app = mailbox("INBOX");
        press(&mut app, '!');
        assert!(matches!(&app.outbox[0], Command::Move { dest, .. } if dest == "Junk"));
        let mut app = mailbox("Junk");
        press(&mut app, '!');
        assert!(matches!(&app.outbox[0], Command::Move { dest, .. } if dest == "INBOX"));
    }

    #[test]
    fn toggling_read_and_star_updates_list_and_counts() {
        let mut app = mailbox("INBOX");
        press(&mut app, 'm');
        assert!(app.headers.iter().find(|h| h.uid == 2).unwrap().seen);
        assert_eq!(app.folders[0].unseen, Some(2));
        assert!(matches!(
            &app.outbox[0],
            Command::SetFlag { uids, flag: MailFlag::Seen, on: true, .. } if uids == &[2]
        ));
        press(&mut app, 'm');
        assert!(!app.headers.iter().find(|h| h.uid == 2).unwrap().seen);
        assert_eq!(app.folders[0].unseen, Some(3));

        press(&mut app, '*');
        assert!(app.headers.iter().find(|h| h.uid == 2).unwrap().flagged);
        press(&mut app, '*');
        assert!(!app.headers.iter().find(|h| h.uid == 2).unwrap().flagged);
    }

    #[test]
    fn bulk_selection_applies_to_every_marked_message() {
        let mut app = mailbox("INBOX");
        app.list.select(Some(0));
        press(&mut app, 'x');
        press(&mut app, 'x');
        assert_eq!(app.selected.len(), 2);
        press(&mut app, 'e');
        match &app.outbox[0] {
            Command::Move { uids, dest, .. } => {
                assert_eq!(uids.len(), 2);
                assert_eq!(dest, "Archive");
            }
            _ => panic!("expected a move"),
        }
        assert_eq!(app.view.len(), 1);
        assert!(app.selected.is_empty());
    }

    #[test]
    fn select_all_and_escape() {
        let mut app = mailbox("INBOX");
        press(&mut app, 'X');
        assert_eq!(app.selected.len(), 3);
        press_code(&mut app, KeyCode::Esc);
        assert!(app.selected.is_empty());
        assert_eq!(app.mode, Mode::List);
    }

    #[test]
    fn starred_filter_via_leader_menu() {
        let mut app = mailbox("INBOX");
        app.headers[0].flagged = true;
        press(&mut app, ' ');
        press(&mut app, 'v');
        press(&mut app, 'f');
        assert!(app.options.starred_only);
        assert_eq!(app.view.len(), 1);
    }

    #[test]
    fn search_runs_and_clears() {
        let mut app = mailbox("INBOX");
        press(&mut app, '/');
        assert_eq!(app.mode, Mode::Search);
        for c in "from:ann".chars() {
            press(&mut app, c);
        }
        press_code(&mut app, KeyCode::Enter);
        assert_eq!(app.mode, Mode::List);
        assert!(matches!(
            &app.outbox[0],
            Command::Search { query, .. } if query == "from:ann"
        ));
        assert!(app.view.is_empty());

        app.on_event(Event::Headers {
            folder: "INBOX".into(),
            page: 0,
            headers: vec![],
            has_more: false,
        });
        assert!(app.status.contains("no results"));

        app.outbox.clear();
        press_code(&mut app, KeyCode::Esc);
        assert!(app.search.is_none());
        assert!(matches!(
            &app.outbox[0],
            Command::FetchHeaders { page: 0, .. }
        ));
    }

    #[test]
    fn refresh_repeats_the_search() {
        let mut app = mailbox("INBOX");
        app.search = Some("x".into());
        app.refresh();
        assert!(
            app.outbox
                .iter()
                .any(|c| matches!(c, Command::Search { .. }))
        );
        assert!(
            !app.outbox
                .iter()
                .any(|c| matches!(c, Command::FetchHeaders { .. }))
        );
    }

    #[test]
    fn polling_reloads_only_when_something_changed() {
        let mut app = mailbox("INBOX");
        app.poll();
        assert!(matches!(&app.outbox[0], Command::Poll { .. }));
        app.outbox.clear();

        app.on_polled("INBOX".into(), 3, 10, 3);
        assert!(app.outbox.is_empty(), "first answer is the baseline");
        app.on_polled("INBOX".into(), 3, 10, 3);
        assert!(app.outbox.is_empty(), "nothing changed");

        app.on_polled("INBOX".into(), 4, 11, 4);
        assert!(
            app.outbox
                .iter()
                .any(|c| matches!(c, Command::FetchHeaders { page: 0, .. }))
        );
        assert!(app.outbox.iter().any(|c| matches!(c, Command::ListFolders)));
        app.on_event(Event::Headers {
            folder: "INBOX".into(),
            page: 0,
            headers: vec![],
            has_more: false,
        });
        assert_eq!(app.status, "1 new message");
    }

    #[test]
    fn own_deletions_do_not_look_like_new_mail() {
        let mut app = mailbox("INBOX");
        app.on_polled("INBOX".into(), 3, 10, 3);
        press(&mut app, 'd');
        press(&mut app, 'y');
        app.outbox.clear();
        app.on_polled("INBOX".into(), 2, 10, 2);
        assert!(app.outbox.is_empty());
    }

    #[test]
    fn polling_is_off_when_the_interval_is_zero() {
        let mut app = mailbox("INBOX");
        app.behavior.refresh_interval = 0;
        app.poll();
        assert!(app.outbox.is_empty());
    }

    #[test]
    fn next_page_follows_what_is_loaded() {
        let app = mailbox("INBOX");
        assert_eq!(app.next_page(), 0);
    }
}
