use std::env;
use std::io;
use std::path::{Path, PathBuf};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

pub struct PtySession {
    pub master: Box<dyn MasterPty + Send>,
    pub reader: Option<Box<dyn io::Read + Send>>,
    pub writer: Option<Box<dyn io::Write + Send>>,
    pub child: Option<Box<dyn Child + Send + Sync>>,
}

fn default_shell(config_shell: Option<&str>) -> String {
    if let Some(shell) = env::var("PANDA_SHELL")
        .ok()
        .filter(|shell| !shell.trim().is_empty())
    {
        return shell;
    }
    if let Some(shell) = config_shell
        .map(str::trim)
        .filter(|shell| !shell.is_empty())
    {
        return shell.to_owned();
    }

    #[cfg(windows)]
    {
        env::var("COMSPEC").unwrap_or_else(|_| "powershell.exe".to_owned())
    }

    #[cfg(unix)]
    {
        if let Ok(shell) = env::var("PANDA_SHELL") {
            return shell;
        }
        if std::path::Path::new("/bin/bash").is_file() {
            return "/bin/bash".to_owned();
        }
        if let Some(path) = env::var_os("PATH") {
            for directory in env::split_paths(&path) {
                let candidate = directory.join("bash");
                if candidate.is_file() {
                    return candidate.to_string_lossy().into_owned();
                }
            }
        }
        env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned())
    }
}

impl PtySession {
    pub fn new(config_shell: Option<&str>, requested_cwd: Option<&Path>) -> io::Result<Self> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(io::Error::other)?;

        let reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let writer = pair.master.take_writer().map_err(io::Error::other)?;

        let mut command = CommandBuilder::new(default_shell(config_shell));
        if let Some(directory) = requested_cwd
            .filter(|path| path.is_dir())
            .map(Path::to_path_buf)
            .or_else(default_start_directory)
        {
            command.cwd(directory);
        }
        #[cfg(unix)]
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");

        let child = pair
            .slave
            .spawn_command(command)
            .map_err(io::Error::other)?;
        drop(pair.slave);

        Ok(Self {
            master: pair.master,
            reader: Some(reader),
            writer: Some(writer),
            child: Some(child),
        })
    }

    pub fn resize(&self, rows: u16, cols: u16) -> io::Result<()> {
        self.master
            .resize(PtySize {
                rows: rows.max(1),
                cols: cols.max(1),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(io::Error::other)
    }
}

fn default_start_directory() -> Option<PathBuf> {
    #[cfg(windows)]
    let home = env::var_os("USERPROFILE");
    #[cfg(not(windows))]
    let home = env::var_os("HOME");

    home.map(PathBuf::from)
        .filter(|path| path.is_dir())
        .or_else(|| env::current_dir().ok())
}
