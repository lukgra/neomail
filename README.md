# neomail

A terminal IMAP email client built with [ratatui](https://ratatui.rs).

## Configuration

Set via environment variables (see `mise.toml`):

| Variable    | Required | Description                      |
|-------------|----------|----------------------------------|
| `IMAP_HOST` | yes      | IMAP server (TLS)                |
| `IMAP_PORT` | no       | Defaults to `993`                |
| `IMAP_USER` | yes      | Login                            |
| `IMAP_PASS` | yes      | Password                         |

Keep credentials in `mise.local.toml` (git-ignored).

## Run

```sh
cargo run --release
```

## Layout

```
src/
  main.rs        entry point: config, worker, terminal setup
  config.rs      environment configuration
  mail/          IMAP layer (runs in a background task)
    client.rs      TLS connect + login
    error.rs       MailError (thiserror)
    folders.rs     folder listing, UTF-7 decoding, roles
    messages.rs    paged header / body fetching and parsing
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
