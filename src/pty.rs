use std::env;
use std::io;

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

pub struct PtySession {
    pub master: Box<dyn MasterPty + Send>,
    pub reader: Option<Box<dyn io::Read + Send>>,
    pub writer: Option<Box<dyn io::Write + Send>>,
    pub child: Option<Box<dyn Child + Send + Sync>>,
}

fn default_shell() -> String {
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
    pub fn new() -> io::Result<Self> {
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

        let mut command = CommandBuilder::new(default_shell());
        if let Ok(directory) = env::current_dir() {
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
