# PandaTerminal Changelog

## [0.1.0] - 2026-12-26

### Added

- Cross-platform headless PTY bridge using `portable-pty`.
- Separate `std::thread` workers for PTY output and stdin input.
- `TERM_DEBUG_RAW=1` mode for debug-formatted PTY output.
- Clean handling of Linux PTY `EIO` when the shell exits.
