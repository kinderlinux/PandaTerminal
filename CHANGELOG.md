# PandaTerminal Changelog

## [0.3.1] - 2026-12-26

### Fixed

- Added explicit Space, Shift+Tab, Ctrl+Space, and modifier-aware terminal key encoding with input regression tests.
- Made settings and window shortcuts use physical key codes, including the comma key on Turkish layouts.
- Switched unset font preferences to the platform monospace default and added live font family selection.
- Aligned glyphs and the underline cursor to font metrics, and resized the PTY after live layout changes.

## [0.3.0] - 2026-12-26

### Added

- Removed the custom title strip and added Alt-drag window movement while keeping frameless resizing.
- Added home-directory startup and `--cwd` / `--dir` startup directory options.
- Added a TOML config file with safe defaults, validation fallback, and runtime settings overlay.
- Added configurable shell, fullscreen, maximize, font size, padding, and scrollback settings.
- Improved monospace font discovery and HiDPI font metrics.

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
