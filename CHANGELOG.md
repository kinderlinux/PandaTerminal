# PandaTerminal Changelog

## [0.2.1] - 2026-12-26

### Fixed

- Avoided redundant Wayland surface configuration and made `wgpu` present mode selection capability safe.
- Updated the parser to pass byte slices directly to `vte` 0.15.0.

## [0.2.0] - 2026-12-26

### Added

- Bash-first PTY startup, terminal color environment variables, and dynamic PTY resizing.
- ANSI/VT grid with scrollback, alternate screen, cursor controls, colors, styles, and OSC titles.
- Borderless winit window with a custom PandaTerminal title strip and GPU-rendered terminal cells.
- Font discovery and glyph atlas rendering, plus keyboard shortcuts and scrollback navigation.

## [0.1.0] - 2026-12-26

### Added

- Cross-platform headless PTY bridge using `portable-pty`.
- Separate `std::thread` workers for PTY output and stdin input.
- `TERM_DEBUG_RAW=1` mode for debug-formatted PTY output.
- Clean handling of Linux PTY `EIO` when the shell exits.
