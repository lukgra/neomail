# neomail

A terminal IMAP email client built with [ratatui](https://ratatui.rs).

## Accounts

Accounts are added with a CLI wizard that tests the login before saving.
The account list lives in `config.toml` (`neomail account list` prints its
path); **passwords are stored in the OS keychain**, never in files, so you only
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
  config.rs      config file (accounts, display defaults)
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
