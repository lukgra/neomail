# neomail

A terminal IMAP email client built with [ratatui](https://ratatui.rs).

## Accounts

Accounts are added with a CLI wizard that tests the login before saving.
The account list lives in `~/.config/neomail/config.toml` (or under
`$XDG_CONFIG_HOME`; `NEOMAIL_CONFIG` points at another file, and
`neomail account list` prints the path in use). A config from the old
platform-specific location is copied over on first run; **passwords are stored in the OS keychain**, never in files, so you only
log in once.

```sh
neomail account add            # interactive; or --preset gmail|proton-bridge|generic
neomail account list
neomail account default <name> # account opened on start
neomail account remove <name>  # also deletes the keychain entry
```

| Provider | Notes |
|----------|-------|
| Gmail | `imap.gmail.com:993`. Needs 2-Step Verification and an **app password** (Google Account → Security → App passwords). |
| Proton | Requires the [Proton Mail Bridge](https://proton.me/mail/bridge) app (paid plan) running locally. Use the IMAP username/password from the Bridge settings. The wizard shows the Bridge's self-signed certificate fingerprint and pins it. |
| Other | Any IMAP server with TLS (993) or STARTTLS (143). |

Inside the app press `A` to switch accounts.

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

## Writing mail

Press `space` to open the key menu (it lists what each key does), then `c` to
compose, `r` to reply, `a` to reply to all and `f` to forward. Reply and forward
work on the open message or the one under the cursor in the list. Messages are
plain text; long lines are wrapped at 72 columns when sent.

In the editor: `Tab` / `Shift-Tab` move between To, Cc, Bcc, Subject and the
message, `Ctrl-S` sends (after a confirmation), `Esc` discards (asks first if
you typed something), `Ctrl-Z` undoes. Emacs-style keys work too (`Ctrl-A/E`
line start/end, `Ctrl-W` delete word, `Ctrl-K` delete to end of line, `Alt-B/F`
word left/right). If a send fails the text stays in the editor.

Sending needs an outgoing (SMTP) server. Gmail and Proton Bridge are known;
for anything else neomail guesses from the IMAP settings (`imap.example.org`
becomes `smtp.example.org`, port 465). If the guess is wrong, the send error
says so; set the right server with `neomail account smtp <name>`. For servers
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

Actions: `compose`, `reply`, `reply_all`, `forward`, `refresh`, `accounts`,
`quit`, `sort`, `reverse`, `unread`. Defaults: `c` compose, `r` reply, `a`
reply all, `f` forward, `g` refresh, `A` accounts, `q` quit, `v s` / `v o` /
`v u` for sort, order and unread-only. Refresh is also on `F5`, and the reader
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
cargo run --release -- account add   # first time
cargo run --release
```

## Layout

```
src/
  main.rs        entry point: config, worker, terminal setup
  account.rs     Account type and provider presets
  config.rs      config file (accounts, display defaults, theme)
  theme.rs       colour presets and overrides
  keys.rs        leader-key menu and bindings
  compose.rs     replies, forwards, address parsing, message building
  editor.rs      the soft-wrapping text editor
  mail/smtp.rs   sending
  display.rs     list sort/filter options
  auth.rs        keychain password storage
  cli/           clap commands and the `account` wizard
  mail/          IMAP layer (runs in a background task)
    client.rs      TLS / STARTTLS connect + login
    error.rs       MailError (thiserror)
    tls.rs         public-root or pinned-certificate trust
    folders.rs     folder listing, UTF-7 decoding, roles
    messages.rs    date-ordered folder index, paged header / body fetching
    worker.rs      command/event loop, channel handle
    model.rs       Command / Event and data types
  app/           UI state and behaviour (no drawing)
    mod.rs         App state, event handling, main loop
    input.rs       key bindings per mode
    actions.rs     operations: open, save attachment, browser, ...
  ui/            pure rendering from App state
    body.rs        HTML/text -> styled lines + link extraction
```

The UI and the IMAP worker communicate only through `mail::Command` and
`mail::Event` messages over channels.

## Development

```sh
cargo fmt && cargo clippy --all-targets && cargo test
```
