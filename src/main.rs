mod app;
mod config;
mod font;
mod grid;
mod input;
mod parser;
mod pty;
mod renderer;
mod settings;

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = config::Config::load();
    let cwd = parse_cwd(std::env::args().skip(1));
    let event_loop = winit::event_loop::EventLoop::<app::UserEvent>::with_user_event().build()?;
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
    let proxy = event_loop.create_proxy();
    let mut app = app::App::new(proxy, config, cwd);
    event_loop.run_app(&mut app)?;
    Ok(())
}

fn parse_cwd(args: impl Iterator<Item = String>) -> Option<PathBuf> {
    let mut args = args;
    while let Some(argument) = args.next() {
        if argument == "--cwd" || argument == "--dir" {
            let Some(directory) = args.next().map(PathBuf::from) else {
                eprintln!(
                    "warning: {argument} requires a directory; using the default start directory"
                );
                return None;
            };
            if directory.is_dir() {
                return Some(directory);
            }
            eprintln!(
                "warning: {} is not a directory; using the default start directory",
                directory.display()
            );
            return None;
        }
    }
    None
}
