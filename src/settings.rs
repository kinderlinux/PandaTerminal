use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use crate::config::Config;
use crate::font::available_font_families;

const SAVE_ROW: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    None,
    Changed,
    Close,
    Save,
}

pub struct SettingsView {
    pub draft: Config,
    selected: usize,
    pub message: Option<String>,
}

impl SettingsView {
    pub fn new(config: Config) -> Self {
        Self {
            draft: config,
            selected: 0,
            message: None,
        }
    }

    pub fn handle_key(&mut self, event: &KeyEvent) -> SettingsAction {
        if event.state != winit::event::ElementState::Pressed || event.repeat {
            return SettingsAction::None;
        }
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => return SettingsAction::Close,
            Key::Named(NamedKey::ArrowUp) => {
                self.selected = self.selected.saturating_sub(1);
                return SettingsAction::None;
            }
            Key::Named(NamedKey::ArrowDown) => {
                self.selected = (self.selected + 1).min(SAVE_ROW);
                return SettingsAction::None;
            }
            Key::Named(NamedKey::ArrowLeft) => {
                return if self.adjust(-1) {
                    SettingsAction::Changed
                } else {
                    SettingsAction::None
                };
            }
            Key::Named(NamedKey::ArrowRight | NamedKey::Enter) => {
                if self.selected == SAVE_ROW {
                    return SettingsAction::Save;
                }
                return if self.adjust(1) {
                    SettingsAction::Changed
                } else {
                    SettingsAction::None
                };
            }
            Key::Character(text) if text.eq_ignore_ascii_case("s") => {
                return SettingsAction::Save;
            }
            _ => {}
        }
        SettingsAction::None
    }

    pub fn lines(&self) -> Vec<String> {
        let rows = [
            format!("Start fullscreen: {}", on_off(self.draft.start_fullscreen)),
            format!("Start maximized:  {}", on_off(self.draft.start_maximized)),
            format!(
                "Font family:      {}",
                self.draft
                    .font_family
                    .as_deref()
                    .unwrap_or("System Default")
            ),
            format!("Font size:        {:.1}", self.draft.font_size),
            format!("Padding:          {:.1}", self.draft.padding),
            format!("Scrollback lines: {}", self.draft.scrollback_lines),
            format!(
                "Shell:            {}",
                self.draft.shell.as_deref().unwrap_or("automatic")
            ),
            "Save and return".to_owned(),
        ];
        let mut lines = vec!["PandaTerminal settings".to_owned(), String::new()];
        lines.extend(rows.into_iter().enumerate().map(|(index, row)| {
            format!("{} {row}", if index == self.selected { ">" } else { " " })
        }));
        lines.push(String::new());
        lines.push("↑/↓ select   ←/→ change   S save   Esc cancel".to_owned());
        if let Some(message) = &self.message {
            lines.push(message.clone());
        }
        lines
    }

    fn adjust(&mut self, direction: i8) -> bool {
        let before = self.draft.clone();
        match self.selected {
            0 => self.draft.start_fullscreen = !self.draft.start_fullscreen,
            1 => self.draft.start_maximized = !self.draft.start_maximized,
            2 => self.cycle_font_family(direction),
            3 => {
                self.draft.font_size =
                    (self.draft.font_size + f32::from(direction) * 0.5).clamp(8.0, 48.0)
            }
            4 => {
                self.draft.padding =
                    (self.draft.padding + f32::from(direction) * 2.0).clamp(0.0, 64.0)
            }
            5 => {
                self.draft.scrollback_lines = if direction > 0 {
                    self.draft.scrollback_lines.saturating_add(500).min(100_000)
                } else {
                    self.draft.scrollback_lines.saturating_sub(500)
                };
            }
            6 => self.cycle_shell(direction),
            _ => {}
        }
        self.draft != before
    }

    fn cycle_font_family(&mut self, direction: i8) {
        let families = available_font_families();
        if families.is_empty() {
            return;
        }
        let current = families
            .iter()
            .position(|family| family == &self.draft.font_family);
        let next = match (current, direction > 0) {
            (None, true) => Some(0),
            (None, false) => Some(families.len() - 1),
            (Some(index), true) => Some((index + 1) % families.len()),
            (Some(0), false) => Some(families.len() - 1),
            (Some(index), false) => Some(index - 1),
        };
        self.draft.font_family = next.and_then(|index| families[index].clone());
    }

    fn cycle_shell(&mut self, direction: i8) {
        let shells = available_shells();
        if shells.is_empty() {
            return;
        }
        let current = self
            .draft
            .shell
            .as_ref()
            .and_then(|shell| shells.iter().position(|candidate| candidate == shell));
        let next = match (current, direction > 0) {
            (None, true) => Some(0),
            (None, false) => Some(shells.len() - 1),
            (Some(index), true) if index + 1 == shells.len() => None,
            (Some(index), true) => Some(index + 1),
            (Some(0), false) => None,
            (Some(index), false) => Some(index - 1),
        };
        self.draft.shell = next.map(|index| shells[index].clone());
    }
}

fn on_off(value: bool) -> &'static str {
    if value {
        "on"
    } else {
        "off"
    }
}

#[cfg(windows)]
fn available_shells() -> Vec<String> {
    ["powershell.exe", "pwsh.exe", "cmd.exe"]
        .into_iter()
        .filter(|shell| shell_exists(shell))
        .map(str::to_owned)
        .collect()
}

#[cfg(not(windows))]
fn available_shells() -> Vec<String> {
    ["bash", "zsh", "fish", "sh"]
        .into_iter()
        .filter(|shell| shell_exists(shell))
        .map(str::to_owned)
        .collect()
}

fn shell_exists(shell: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|directory| {
            let candidate = directory.join(shell);
            candidate.is_file()
        })
    })
}
