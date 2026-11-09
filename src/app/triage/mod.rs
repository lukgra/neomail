//! Acting on messages: delete, archive, spam, flags, multi-select, search and new-mail polling.

mod flags;
mod poll;
mod remove;
mod search;

use crate::app::{App, Mode};
use crate::mail::Role;

/// The messages an action applies to.
pub(super) struct Targets {
    folder: String,
    uids: Vec<u32>,
    /// What to call them in messages: the subject, or "3 messages".
    label: String,
}

impl App {
    /// The marked messages, else the one under the cursor, else the open one.
    fn targets(&self) -> Option<Targets> {
        match self.mode {
            Mode::Read => self.reader.mail.as_ref().map(|mail_item| Targets {
                folder: mail_item.folder.clone(),
                uids: vec![mail_item.uid],
                label: mail_item.subject.clone(),
            }),
            Mode::List => {
                let folder = self.folders.loaded.clone()?;
                if self.messages.selected.is_empty() {
                    let header = self.selected_header()?;
                    return Some(Targets {
                        folder,
                        uids: vec![header.uid],
                        label: header.subject.clone(),
                    });
                }
                let uids: Vec<u32> = self
                    .messages
                    .view
                    .iter()
                    .map(|&index| self.messages.headers[index].uid)
                    .filter(|uid| self.messages.selected.contains(uid))
                    .collect();
                let label = match uids.len() {
                    1 => "1 message".to_owned(),
                    count => format!("{count} messages"),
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
            .items
            .iter()
            .find(|folder| folder.role == role)
            .map(|folder| folder.name.clone())
    }

    fn role_of(&self, folder: &str) -> Option<Role> {
        self.folders
            .items
            .iter()
            .find(|folder_entry| folder_entry.name == folder)
            .map(|folder_entry| folder_entry.role)
    }

    fn need_targets(&mut self) -> Option<Targets> {
        let targets = self.targets().filter(|targets| !targets.uids.is_empty());
        if targets.is_none() {
            self.status = "select a message first".into();
        }
        targets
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
        app.folders.items = vec![
            folder("INBOX", Role::Inbox),
            folder("Trash", Role::Trash),
            folder("Archive", Role::Archive),
            folder("Junk", Role::Junk),
        ];
        app.folders.loaded = Some(open.into());
        app.messages.headers = (1..=3)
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
        app.messages.cursor.select(Some(1));
        app.mode = Mode::List;
        app.outbox.clear();
        app
    }

    fn press(app: &mut App, character: char) {
        app.handle_key(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE));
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
        assert_eq!(app.messages.view.len(), 2);
        assert_eq!(app.messages.cursor.selected(), Some(1));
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
        assert_eq!(app.messages.view.len(), 3);

        press(&mut app, 'd');
        press(&mut app, 'y');
        assert!(matches!(&app.outbox[0], Command::Expunge { uids, .. } if uids == &[2]));
        assert_eq!(app.messages.view.len(), 2);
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
        assert_eq!(app.messages.view.len(), 3);
    }

    #[test]
    fn shift_d_deletes_for_good_without_asking() {
        let mut app = mailbox("INBOX");
        press(&mut app, 'D');
        assert_eq!(app.mode, Mode::List);
        assert!(matches!(&app.outbox[0], Command::Expunge { uids, .. } if uids == &[2]));
        assert_eq!(app.messages.view.len(), 2);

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
        assert!(
            app.messages
                .headers
                .iter()
                .find(|header| header.uid == 2)
                .unwrap()
                .seen
        );
        assert_eq!(app.folders.items[0].unseen, Some(2));
        assert!(matches!(
            &app.outbox[0],
            Command::SetFlag { uids, flag: MailFlag::Seen, on: true, .. } if uids == &[2]
        ));
        press(&mut app, 'm');
        assert!(
            !app.messages
                .headers
                .iter()
                .find(|header| header.uid == 2)
                .unwrap()
                .seen
        );
        assert_eq!(app.folders.items[0].unseen, Some(3));

        press(&mut app, '*');
        assert!(
            app.messages
                .headers
                .iter()
                .find(|header| header.uid == 2)
                .unwrap()
                .flagged
        );
        press(&mut app, '*');
        assert!(
            !app.messages
                .headers
                .iter()
                .find(|header| header.uid == 2)
                .unwrap()
                .flagged
        );
    }

    #[test]
    fn bulk_selection_applies_to_every_marked_message() {
        let mut app = mailbox("INBOX");
        app.messages.cursor.select(Some(0));
        press(&mut app, 'x');
        press(&mut app, 'x');
        assert_eq!(app.messages.selected.len(), 2);
        press(&mut app, 'e');
        match &app.outbox[0] {
            Command::Move { uids, dest, .. } => {
                assert_eq!(uids.len(), 2);
                assert_eq!(dest, "Archive");
            }
            _ => panic!("expected a move"),
        }
        assert_eq!(app.messages.view.len(), 1);
        assert!(app.messages.selected.is_empty());
    }

    #[test]
    fn select_all_and_escape() {
        let mut app = mailbox("INBOX");
        press(&mut app, 'X');
        assert_eq!(app.messages.selected.len(), 3);
        press_code(&mut app, KeyCode::Esc);
        assert!(app.messages.selected.is_empty());
        assert_eq!(app.mode, Mode::List);
    }

    #[test]
    fn starred_filter_via_leader_menu() {
        let mut app = mailbox("INBOX");
        app.messages.headers[0].flagged = true;
        press(&mut app, ' ');
        press(&mut app, 'v');
        press(&mut app, 'f');
        assert!(app.messages.options.starred_only);
        assert_eq!(app.messages.view.len(), 1);
    }

    #[test]
    fn search_runs_and_clears() {
        let mut app = mailbox("INBOX");
        press(&mut app, '/');
        assert_eq!(app.mode, Mode::Search);
        for character in "from:ann".chars() {
            press(&mut app, character);
        }
        press_code(&mut app, KeyCode::Enter);
        assert_eq!(app.mode, Mode::List);
        assert!(matches!(
            &app.outbox[0],
            Command::Search { query, .. } if query == "from:ann"
        ));
        assert!(app.messages.view.is_empty());

        app.on_event(Event::Headers {
            folder: "INBOX".into(),
            page: 0,
            headers: vec![],
            has_more: false,
        });
        assert!(app.status.contains("no results"));

        app.outbox.clear();
        press_code(&mut app, KeyCode::Esc);
        assert!(app.messages.search.is_none());
        assert!(matches!(
            &app.outbox[0],
            Command::FetchHeaders { page: 0, .. }
        ));
    }

    #[test]
    fn refresh_repeats_the_search() {
        let mut app = mailbox("INBOX");
        app.messages.search = Some("x".into());
        app.refresh();
        assert!(
            app.outbox
                .iter()
                .any(|command| matches!(command, Command::Search { .. }))
        );
        assert!(
            !app.outbox
                .iter()
                .any(|command| matches!(command, Command::FetchHeaders { .. }))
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
                .any(|command| matches!(command, Command::FetchHeaders { page: 0, .. }))
        );
        assert!(
            app.outbox
                .iter()
                .any(|command| matches!(command, Command::ListFolders))
        );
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
        app.settings.behavior.refresh_interval = 0;
        app.poll();
        assert!(app.outbox.is_empty());
    }

    #[test]
    fn next_page_follows_what_is_loaded() {
        let app = mailbox("INBOX");
        assert_eq!(app.next_page(), 0);
    }
}
