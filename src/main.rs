mod pty;

use std::io::{self, Read, Write};
use std::thread;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = pty::PtySession::new()?;
    let debug_raw = matches!(std::env::var("TERM_DEBUG_RAW").as_deref(), Ok("1"));

    let reader = session.reader;
    let reader_thread = thread::spawn(move || -> io::Result<()> {
        let mut reader = reader;
        let mut stdout = io::stdout().lock();
        let mut buffer = [0_u8; 4096];

        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) if debug_raw => {
                    writeln!(stdout, "{:?}", String::from_utf8_lossy(&buffer[..count]))?;
                    stdout.flush()?;
                }
                Ok(count) => {
                    stdout.write_all(&buffer[..count])?;
                    stdout.flush()?;
                }
                Err(error) if error.raw_os_error() == Some(5) => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        Ok(())
    });

    let mut writer = session.writer;
    thread::spawn(move || -> io::Result<()> {
        let mut stdin = io::stdin().lock();
        let mut buffer = [0_u8; 4096];
        loop {
            let count = stdin.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            writer.write_all(&buffer[..count])?;
            writer.flush()?;
        }
        Ok(())
    });

    let status = session.child.wait()?;
    if let Err(error) = reader_thread.join().unwrap_or_else(|_| {
        Err(io::Error::other("PTY reader thread panicked"))
    }) {
        return Err(error.into());
    }

    eprintln!("shell exited with status: {status}");
    Ok(())
}
