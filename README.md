# neomail

A terminal IMAP email client built with [ratatui](https://ratatui.rs).

## Install

```sh
cargo install --path .     # from a checkout
```

Runs on macOS, Linux and Windows. Passwords go in the OS keychain (macOS
Keychain, Windows Credential Manager, or a Secret Service provider such as GNOME
Keyring or KeePassXC on Linux, which must be running and unlocked).
Configuration lives in `~/.config/neomail/` (or `$XDG_CONFIG_HOME`), and on
Windows in `%APPDATA%\neomail\config`.

## Accounts

Accounts are added inside the app. On the first start neomail opens the
account form; later, press `A` to open the account list and use:

| Key | Action |
|---|---|
| `Enter` | switch to the account |
| `a` | add an account |
| `e` | edit the account (the name can't be changed) |
| `d` | remove the account and its stored password |
| `*` | open this account on start |

Pick a provider and fill in the form; `Ctrl-S` tests the IMAP and SMTP logins
and only saves if both work. The SMTP server is filled in for you (known for
Gmail and Proton Bridge, otherwise guessed from the IMAP host, so
`imap.example.org` becomes `smtp.example.org`), and you can change it. Editing
an account lets you fix a wrong server later; leave the password empty to keep
the current one.

Two files live in `~/.config/neomail/` (or under `$XDG_CONFIG_HOME`):

- `config.toml`: your settings (`[display]`, `[behavior]`, `[theme]`, `[keys]`). Edited by hand; neomail never rewrites it. Unknown keys and invalid values are reported at startup with the file and section.
- `accounts.toml`: the account list and default account. Managed by neomail.

`NEOMAIL_CONFIG` points at another `config.toml`; `accounts.toml` is then
looked up next to it. Accounts found in an older `config.toml`, or a config in
the old platform-specific location, are copied over on first run.
**Passwords are stored in the OS keychain**, never in files, so you only log in
once.

| Provider | Notes |
|----------|-------|
| Gmail | `imap.gmail.com:993`. Needs 2-Step Verification and an **app password** (Google Account → Security → App passwords). |
| Proton | Requires the [Proton Mail Bridge](https://proton.me/mail/bridge) app (paid plan) running locally. Use the IMAP username/password from the Bridge settings. The wizard shows the Bridge's self-signed certificate fingerprint and pins it. |
| Other | Any IMAP server with TLS (993) or STARTTLS (143). |

## Message list

The list is sorted by each message's `Date` header, newest first. In the list:
`s` switches between date and server-arrival order, `S` reverses the order and
`u` shows unread messages only. Defaults can be set in `config.toml`:

```toml
[display]
sort = "date"      # or "arrival"
order = "newest"   # or "oldest"
unread_only = false
```

## Working with the list

| Key | Action |
|---|---|
| `Enter` | read |
| `d` | delete: asks "are you sure?", then moves to Trash |
| `D` | delete for good, immediately, no questions asked |
| `e` / `!` | archive / spam (inside Junk, `!` moves back to the Inbox) |
| `m` | mark read / unread |
| `*` | star / unstar |
| `x` / `X` | mark the message and move down / mark all visible |
| `/` | search |
| `Esc` | clear marks, then leave search results |

Inside the Trash folder (or on an account with no Trash) `d` deletes for good
after the same confirmation. Archive moves to the folder the server marks as
Archive (Gmail's "All Mail" counts). If any messages are marked with `x`,
delete, archive, spam, read and star apply to all of them, otherwise to the
message under the cursor (or the open one). The same actions are on the space
menu (`space d`, `space D`, `space e`, `space !`, `space m`, `space *`, `space /`), and
`space v f` shows starred mail only.

Opening a message marks it read; press `m` to mark it unread again. Set
`mark_read_on_open = false` under `[behavior]` to stop that.

**Search** looks in the open folder on the server. Plain words match From, To
or Subject; add `from:`, `to:`, `subject:` or `body:` to narrow it, and
`unread`, `starred`, `since:2026-01-31`, `before:2026-02-01` as filters. All
terms must match, e.g. `from:ann invoice since:2026-01-01`. Quote phrases:
`body:"big cat"`. Searching message bodies can be slow on some servers.

**New mail** is checked every 60 seconds (a cheap server query; the list only
reloads when something changed). Configure it under `[behavior]`:

```toml
[behavior]
refresh_interval = 60    # seconds, 0 turns it off
bell = false             # ring the terminal bell on new mail
mark_read_on_open = true
```

## Writing mail

Press `space` to open the key menu (it lists what each key does), then `c` to
compose, `r` to reply, `a` to reply to all and `f` to forward. Reply and forward
work on the open message or the one under the cursor in the list. Messages are
plain text; long lines are wrapped at 72 columns when sent.

In the editor: `Tab` / `Shift-Tab` move between To, Cc, Bcc, Subject, Attach and the
message, `Ctrl-S` sends (after a confirmation), `Esc` discards (asks first if
you typed something), `Ctrl-Z` undoes. Emacs-style keys work too (`Ctrl-A/E`
line start/end, `Ctrl-W` delete word, `Ctrl-K` delete to end of line, `Alt-B/F`
word left/right). If a send fails the text stays in the editor.

To attach files, type their paths in the Attach field, separated by commas
(`~` works, quote paths that contain commas); `Tab` completes paths. The send
confirmation lists the files and sizes. Forwarding keeps the original's
attachments; `Ctrl-X` drops them.

Sending needs an outgoing (SMTP) server. Gmail and Proton Bridge are known;
for anything else neomail guesses from the IMAP settings (`imap.example.org`
becomes `smtp.example.org`, port 465). If the guess is wrong, the send error
says so; fix the server by editing the account (`A`, then `e`). For servers
that don't file sent mail themselves, a copy is saved to the Sent folder.

The menu is configurable in `config.toml`:

```toml
[keys]
leader = "space"          # or e.g. "ctrl-x", ","

[keys.bindings]           # key sequence = action ("none" removes a default)
"c" = "compose"
"m n" = "compose"         # sequences of several keys open sub-menus
"v s" = "sort"
"q" = "none"
```

Actions: `compose`, `reply`, `reply_all`, `forward`, `delete`, `archive`,
`spam`, `toggle_read`, `toggle_star`, `search`, `refresh`, `accounts`, `quit`,
`sort`, `reverse`, `unread`, `starred`. Defaults: `c` compose, `r` reply, `a`
reply all, `f` forward, `d` delete, `D` delete for good, `e` archive, `!` spam, `m` read/unread,
`*` star, `/` search, `g` refresh, `A` accounts, `q` quit, and `v s` / `v o` /
`v u` / `v f` for sort, order, unread-only and starred-only. Refresh is also on `F5`, and the reader
pages with `Ctrl-D` / `Ctrl-U` (space is the menu key now).

## Themes

Pick a preset and optionally override single colours in `config.toml`:

```toml
[theme]
name = "catppuccin-mocha"
# optional overrides
accent = "#f5c2e7"
border_focused = "blue"
bg = "none"          # keep the terminal's own (e.g. transparent) background
```

Presets: `default` (plain terminal colours), `catppuccin-mocha`,
`catppuccin-macchiato`, `catppuccin-frappe`, `catppuccin-latte`, `nord`,
`gruvbox`, `dracula`, `tokyo-night`.

Overridable colours: `bg`, `text`, `text_dim`, `accent`, `border`,
`border_focused`, `selection_bg`, `selection_fg`, `code`, `image`. Values are
`#rrggbb`, a 0-255 palette index, or an ANSI name (`blue`, `lightcyan`, ...).
Without truecolor support (`COLORTERM`), RGB colours fall back to the nearest
256-colour entry.

Pages of 50 are cut from the whole folder sorted by date, so the newest mail
is always on the first page (the server's own order is not date order, e.g.
after a Proton Bridge sync). Opening or refreshing a folder fetches a small
`UID INTERNALDATE` list for every message in it first, which takes a moment on
very large folders.

## Run

```sh
cargo run --release   # the first start asks for an account
```

## Layout

```
src/
  main.rs          entry point: config, worker, terminal setup
  account/         Account type, provider presets, accounts.toml store
    auth.rs          keychain password storage
    setup.rs         validating the form, IMAP/SMTP/certificate checks
    store.rs         accounts.toml
  config/          config.toml: [display], [behavior], [theme], [keys]; validated into `Settings`
    theme/           colour presets (presets.rs), parsing and fallbacks (color.rs)
    keys.rs          leader-key menu and bindings
    display.rs       list sort/filter options
  mail/            talking to servers and building messages (runs in a background task)
    imap/            client.rs connect + login, folders.rs, messages/ (headers,
                     read, search, actions, format)
    compose/         reply/forward drafts, address parsing (address.rs),
                     attachments (attach.rs), MIME building (build.rs)
    smtp.rs          sending
    net.rs, tls.rs   TCP/TLS shared by IMAP and SMTP; public-root or pinned-certificate trust
    worker.rs        command/event loop, channel handle
    model.rs         Command / Event and data types
    error.rs         MailError (thiserror)
  app/             UI state and behaviour (no drawing)
    mod.rs           App state, event handling, main loop
    input.rs         key bindings per mode
    actions.rs       operations: open, save attachment, browser, ...
    accounts/        account list and form: wizard.rs (state machine), row.rs,
                     manage.rs (inside the app), onboarding.rs (first start)
    triage/          delete/archive/spam (remove.rs), flags and marks, search, polling
    compose.rs       the compose screen's state and sending
  ui/              pure rendering from App state
    mod.rs           frame layout and screen dispatch
    screens/         one file per screen: folders, messages, reader, compose, image, accounts
    widgets/         shared pieces: editor/ (soft-wrapping text editor), body.rs
                     (HTML/text -> styled lines + links), popups.rs
```

The UI and the IMAP worker communicate only through `mail::Command` and
`mail::Event` messages over channels.

## Development

```sh
cargo fmt && cargo clippy --all-targets && cargo test
```
