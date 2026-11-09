# Changelog

## Unreleased

- Windows and Linux support: native config directory on Windows, `~\` expansion
  in the Attach field, clearer errors when the system keyring is unavailable.
- Portable builds: pure-Rust Secret Service client on Linux (no libdbus) and
  the `ring` TLS backend (no C toolchain needed beyond the platform default).
