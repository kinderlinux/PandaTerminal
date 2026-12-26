use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub shell: Option<String>,
    pub start_fullscreen: bool,
    pub start_maximized: bool,
    pub font_family: Option<String>,
    pub font_size: f32,
    pub padding: f32,
    pub scrollback_lines: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            shell: None,
            start_fullscreen: false,
            start_maximized: false,
            font_family: None,
            font_size: 14.0,
            padding: 10.0,
            scrollback_lines: 3000,
        }
    }
}

impl Config {
    pub fn load() -> Self {
        let Some(path) = config_path() else {
            eprintln!("warning: cannot determine config directory; using defaults");
            return Self::default();
        };
        Self::load_from_path(&path)
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = config_path().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "config directory is unavailable",
            )
        })?;
        self.save_to_path(&path)
    }

    fn load_from_path(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(contents) => match toml::from_str::<Self>(&contents) {
                Ok(config) => config.normalized(),
                Err(error) => {
                    eprintln!(
                        "warning: invalid config at {}: {error}; using defaults",
                        path.display()
                    );
                    Self::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let config = Self::default();
                if let Err(error) = config.save_to_path(path) {
                    eprintln!(
                        "warning: cannot create config at {}: {error}",
                        path.display()
                    );
                }
                config
            }
            Err(error) => {
                eprintln!(
                    "warning: cannot read config at {}: {error}; using defaults",
                    path.display()
                );
                Self::default()
            }
        }
    }

    fn save_to_path(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let serialized = toml::to_string_pretty(&self.clone().normalized())
            .map_err(|error| std::io::Error::other(format!("cannot serialize config: {error}")))?;
        std::fs::write(path, serialized)
    }

    fn normalized(mut self) -> Self {
        if !self.font_size.is_finite() {
            self.font_size = 14.0;
        }
        self.font_size = self.font_size.clamp(8.0, 48.0);
        if !self.padding.is_finite() {
            self.padding = 10.0;
        }
        self.padding = self.padding.clamp(0.0, 64.0);
        self.scrollback_lines = self.scrollback_lines.min(100_000);
        self.shell = self.shell.and_then(nonempty);
        self.font_family = self.font_family.and_then(nonempty);
        self
    }
}

fn nonempty(value: String) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

pub fn config_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(app_data) = std::env::var_os("APPDATA").filter(|value| !value.is_empty()) {
            return Some(PathBuf::from(app_data).join("pandaterminal/config.toml"));
        }
        return std::env::var_os("USERPROFILE")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .map(|home| home.join(".config/pandaterminal/config.toml"));
    }

    #[cfg(not(windows))]
    {
        if let Some(config_home) =
            std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty())
        {
            return Some(PathBuf::from(config_home).join("pandaterminal/config.toml"));
        }
        std::env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .map(|home| home.join(".config/pandaterminal/config.toml"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_path(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir()
            .join(format!(
                "pandaterminal-config-{}-{nonce}",
                std::process::id()
            ))
            .join(name)
    }

    #[test]
    fn creates_defaults_and_round_trips_saved_config() {
        let path = test_path("config.toml");
        let defaults = Config::load_from_path(&path);
        assert_eq!(defaults, Config::default());
        assert!(path.is_file());

        let saved = Config {
            shell: Some("zsh".to_owned()),
            font_size: 18.0,
            ..Config::default()
        };
        saved.save_to_path(&path).unwrap();
        assert_eq!(Config::load_from_path(&path), saved);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn malformed_or_unknown_fields_use_defaults() {
        let path = test_path("config.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "font_size = [broken\n").unwrap();
        assert_eq!(Config::load_from_path(&path), Config::default());
        std::fs::write(&path, "unknown_setting = true\n").unwrap();
        assert_eq!(Config::load_from_path(&path), Config::default());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
