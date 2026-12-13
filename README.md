# neomail

A fast, keyboard-driven email client for the terminal, built with [ratatui](https://ratatui.rs).

> [!WARNING]
> **neomail is in a very, very early stage and has not been properly tested yet.**
> Expect bugs and rough edges, and don't rely on it as your only way to read
> mail. It was developed on macOS; Linux and Windows are untested.

## Features

- IMAP and SMTP with multiple accounts, set up from inside the app
- Passwords stored in your OS keychain, never in files
- Gmail, Proton Mail (via Proton Mail Bridge) and any standard IMAP server
- Folder list, message reader with HTML rendering, links, attachments and inline images
- Compose, reply, reply all, forward and attachments
- Delete, archive, spam, star, multi-select and server-side search
- Leader-key menu, remappable keys and colour themes

## Install

```sh
cargo install neomail
```

Requires a recent [Rust toolchain](https://rustup.rs) (1.88 or newer).

## Usage

Run `neomail`. The first start opens the account form, and `space` opens a menu
of available keys. See [docs/USAGE.md](docs/USAGE.md) for accounts, keys,
search, themes and configuration.

## License

Licensed under either of [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
