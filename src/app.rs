use std::io::{self, Read, Write};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use portable_pty::Child;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{CursorIcon, ResizeDirection, Window, WindowId};

use crate::config::Config;
use crate::grid::Grid;
use crate::input::{control_character, encode_key};
use crate::parser::TerminalParser;
use crate::pty::PtySession;
use crate::renderer::Renderer;
use crate::settings::{SettingsAction, SettingsView};

const BORDER: f64 = 6.0;

pub enum UserEvent {
    Output(Vec<u8>),
    ChildExited(String),
    ChildError(String),
}

pub struct App {
    proxy: EventLoopProxy<UserEvent>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    grid: Grid,
    parser: TerminalParser,
    config: Config,
    cwd: Option<std::path::PathBuf>,
    settings: Option<SettingsView>,
    notice: Option<String>,
    session: Option<PtySession>,
    writer: Option<Sender<Vec<u8>>>,
    killer: Option<Sender<()>>,
    modifiers: ModifiersState,
    cursor: PhysicalPosition<f64>,
    fullscreen: bool,
}

impl App {
    pub fn new(
        proxy: EventLoopProxy<UserEvent>,
        config: Config,
        cwd: Option<std::path::PathBuf>,
    ) -> Self {
        Self {
            proxy,
            window: None,
            renderer: None,
            grid: Grid::with_scrollback(80, 24, config.scrollback_lines),
            parser: TerminalParser::default(),
            config,
            cwd,
            settings: None,
            notice: None,
            session: None,
            writer: None,
            killer: None,
            modifiers: ModifiersState::empty(),
            cursor: PhysicalPosition::new(0.0, 0.0),
            fullscreen: false,
        }
    }

    fn launch_terminal(&mut self) -> Result<(), String> {
        let mut session = PtySession::new(self.config.shell.as_deref(), self.cwd.as_deref())
            .map_err(|error| format!("failed to start PTY shell: {error}"))?;
        let reader = session.reader.take().expect("new PTY session has a reader");
        let writer = session.writer.take().expect("new PTY session has a writer");
        let child = session.child.take().expect("new PTY session has a child");
        self.session = Some(session);

        let (write_tx, write_rx) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || {
            let mut writer = writer;
            for bytes in write_rx {
                if writer
                    .write_all(&bytes)
                    .and_then(|()| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        self.writer = Some(write_tx);

        let proxy = self.proxy.clone();
        thread::spawn(move || {
            let mut reader = reader;
            let mut buffer = [0_u8; 4096];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => {
                        if proxy
                            .send_event(UserEvent::Output(buffer[..count].to_vec()))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) if error.raw_os_error() == Some(5) => break,
                    Err(error) => {
                        let _ = proxy
                            .send_event(UserEvent::ChildError(format!("PTY read failed: {error}")));
                        break;
                    }
                }
            }
        });

        let (kill_tx, kill_rx) = mpsc::channel();
        let proxy = self.proxy.clone();
        thread::spawn(move || wait_for_child(child, kill_rx, proxy));
        self.killer = Some(kill_tx);
        Ok(())
    }

    fn write_input(&self, bytes: impl Into<Vec<u8>>) {
        if let Some(writer) = &self.writer {
            let _ = writer.send(bytes.into());
        }
    }

    fn resize_terminal(&mut self, size: PhysicalSize<u32>) {
        if let Some(renderer) = &mut self.renderer {
            renderer.resize(size);
        }
        if let Some(renderer) = &self.renderer {
            let (cols, rows) = renderer.grid_size();
            self.grid.resize(cols, rows);
            if let Some(session) = &self.session {
                let _ = session.resize(rows as u16, cols as u16);
            }
        }
        self.request_redraw();
    }

    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn toggle_maximize(&self) {
        if let Some(window) = &self.window {
            window.set_maximized(!window.is_maximized());
        }
    }

    fn scroll(&mut self, amount: isize) {
        let limit = self.grid.lines.len().saturating_sub(self.grid.rows);
        self.grid.scroll_offset = if amount >= 0 {
            self.grid
                .scroll_offset
                .saturating_add(amount as usize)
                .min(limit)
        } else {
            self.grid.scroll_offset.saturating_sub((-amount) as usize)
        };
        self.request_redraw();
    }

    fn handle_key(&mut self, event_loop: &ActiveEventLoop, event: &winit::event::KeyEvent) {
        if event.state != ElementState::Pressed || event.repeat {
            return;
        }
        let ctrl = self.modifiers.control_key();
        let shift = self.modifiers.shift_key();
        let settings_shortcut =
            ctrl && shift && event.physical_key == PhysicalKey::Code(KeyCode::Comma);
        if settings_shortcut {
            if self.settings.is_some() {
                self.settings = None;
                self.apply_config();
            } else {
                self.settings = Some(SettingsView::new(self.config.clone()));
            }
            self.notice = None;
            self.request_redraw();
            return;
        }
        if self.settings.is_some() {
            let action = self.settings.as_mut().unwrap().handle_key(event);
            match action {
                SettingsAction::None => {}
                SettingsAction::Changed => {
                    let draft = self.settings.as_ref().unwrap().draft.clone();
                    self.apply_config_values(&draft);
                }
                SettingsAction::Close => {
                    self.settings = None;
                    self.apply_config();
                }
                SettingsAction::Save => self.save_settings(),
            }
            self.request_redraw();
            return;
        }
        self.notice = None;
        if ctrl && shift {
            match event.physical_key {
                PhysicalKey::Code(KeyCode::KeyQ) => {
                    self.stop_child();
                    event_loop.exit();
                    return;
                }
                PhysicalKey::Code(KeyCode::KeyM) => {
                    self.toggle_maximize();
                    return;
                }
                _ => {}
            }
        }
        if event.logical_key == Key::Named(NamedKey::F11) {
            if let Some(window) = &self.window {
                self.fullscreen = !self.fullscreen;
                window.set_fullscreen(
                    self.fullscreen
                        .then_some(winit::window::Fullscreen::Borderless(None)),
                );
            }
            return;
        }
        if shift && event.logical_key == Key::Named(NamedKey::PageUp) {
            self.scroll(self.grid.rows as isize);
            return;
        }
        if shift && event.logical_key == Key::Named(NamedKey::PageDown) {
            self.scroll(-(self.grid.rows as isize));
            return;
        }
        if ctrl {
            if let Some(byte) = control_character(&event.logical_key) {
                self.write_input(vec![byte]);
                return;
            }
        }
        if let Some(bytes) = encode_key(event, self.grid.application_cursor, shift) {
            self.write_input(bytes);
            self.request_redraw();
        }
    }

    fn stop_child(&mut self) {
        if let Some(killer) = self.killer.take() {
            let _ = killer.send(());
        }
    }

    fn save_settings(&mut self) {
        let Some(view) = &self.settings else {
            return;
        };
        let next = view.draft.clone();
        let shell_changed = next.shell != self.config.shell;
        if let Err(error) = next.save() {
            if let Some(view) = &mut self.settings {
                view.message = Some(format!("Could not save config: {error}"));
            }
            return;
        }
        self.config = next;
        self.apply_config();
        self.settings = None;
        self.notice =
            shell_changed.then(|| "Shell selection applies to the next session".to_owned());
    }

    fn apply_config(&mut self) {
        let config = self.config.clone();
        self.apply_config_values(&config);
    }

    fn apply_config_values(&mut self, config: &Config) {
        self.grid.set_scrollback_limit(config.scrollback_lines);
        let scale_factor = self
            .window
            .as_ref()
            .map_or(1.0, |window| window.scale_factor());
        if let Some(renderer) = &mut self.renderer {
            if let Err(error) = renderer.set_font_options(
                config.font_size,
                config.font_family.clone(),
                scale_factor,
            ) {
                eprintln!("warning: cannot apply configured font: {error}");
            }
            renderer.set_padding(config.padding);
        }
        if let Some(window) = &self.window {
            window.set_maximized(config.start_maximized);
            self.fullscreen = config.start_fullscreen;
            window.set_fullscreen(
                self.fullscreen
                    .then_some(winit::window::Fullscreen::Borderless(None)),
            );
        }
        let size = self
            .window
            .as_ref()
            .map_or(PhysicalSize::new(0, 0), |window| window.inner_size());
        self.resize_terminal(size);
    }

    fn update_cursor_icon(&self) {
        let Some(window) = &self.window else {
            return;
        };
        let size = window.inner_size();
        let x = self.cursor.x;
        let y = self.cursor.y;
        let left = x < BORDER;
        let right = x >= size.width as f64 - BORDER;
        let top = y < BORDER;
        let bottom = y >= size.height as f64 - BORDER;
        let icon = match (top, bottom, left, right) {
            (true, _, true, _) | (_, true, _, true) => CursorIcon::NwseResize,
            (true, _, _, true) | (_, true, true, _) => CursorIcon::NeswResize,
            (true, _, _, _) => CursorIcon::NResize,
            (_, true, _, _) => CursorIcon::SResize,
            (_, _, true, _) => CursorIcon::WResize,
            (_, _, _, true) => CursorIcon::EResize,
            _ => CursorIcon::Default,
        };
        window.set_cursor(icon);
    }

    fn begin_resize(&self) -> bool {
        let Some(window) = &self.window else {
            return false;
        };
        let size = window.inner_size();
        let x = self.cursor.x;
        let y = self.cursor.y;
        let left = x < BORDER;
        let right = x >= size.width as f64 - BORDER;
        let top = y < BORDER;
        let bottom = y >= size.height as f64 - BORDER;
        let direction = match (top, bottom, left, right) {
            (true, _, true, _) => Some(ResizeDirection::NorthWest),
            (true, _, _, true) => Some(ResizeDirection::NorthEast),
            (_, true, true, _) => Some(ResizeDirection::SouthWest),
            (_, true, _, true) => Some(ResizeDirection::SouthEast),
            (true, _, _, _) => Some(ResizeDirection::North),
            (_, true, _, _) => Some(ResizeDirection::South),
            (_, _, true, _) => Some(ResizeDirection::West),
            (_, _, _, true) => Some(ResizeDirection::East),
            _ => None,
        };
        direction.is_some_and(|direction| window.drag_resize_window(direction).is_ok())
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("PandaTerminal")
            .with_decorations(false)
            .with_resizable(true)
            .with_inner_size(LogicalSize::new(1000.0, 680.0));
        let window = match event_loop.create_window(attrs) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                eprintln!("failed to create window: {error}");
                event_loop.exit();
                return;
            }
        };
        if let Err(error) = self.launch_terminal() {
            eprintln!("{error}");
            event_loop.exit();
            return;
        }
        if self.config.start_maximized {
            window.set_maximized(true);
        }
        if self.config.start_fullscreen {
            self.fullscreen = true;
            window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
        }
        let renderer = match pollster::block_on(Renderer::new(window.clone(), &self.config)) {
            Ok(renderer) => renderer,
            Err(error) => {
                eprintln!("failed to initialize renderer: {error}");
                self.stop_child();
                event_loop.exit();
                return;
            }
        };
        let (cols, rows) = renderer.grid_size();
        self.grid.resize(cols, rows);
        if let Some(session) = &self.session {
            let _ = session.resize(rows as u16, cols as u16);
        }
        self.renderer = Some(renderer);
        self.window = Some(window);
        self.request_redraw();
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Output(bytes) => {
                self.parser.advance(&mut self.grid, &bytes);
                self.grid.scroll_offset = 0;
                self.request_redraw();
            }
            UserEvent::ChildExited(status) => {
                eprintln!("shell exited with status: {status}");
                event_loop.exit();
            }
            UserEvent::ChildError(error) => {
                eprintln!("{error}");
                self.stop_child();
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.stop_child();
                event_loop.exit();
            }
            WindowEvent::Resized(size) => self.resize_terminal(size),
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(window) = self.window.clone() {
                    if let Some(renderer) = &mut self.renderer {
                        renderer.set_scale(window.scale_factor());
                    }
                    self.resize_terminal(window.inner_size());
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput { event, .. } => self.handle_key(event_loop, &event),
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.write_input(text.into_bytes());
                self.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = position;
                self.update_cursor_icon();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if self.begin_resize() {
                    return;
                }
                if self.modifiers.alt_key() {
                    if let Some(window) = &self.window {
                        let _ = window.drag_window();
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as isize * 3,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 30.0) as isize,
                };
                self.scroll(amount);
            }
            WindowEvent::RedrawRequested => {
                if let (Some(renderer), Some(window)) = (&mut self.renderer, &self.window) {
                    match renderer.render(
                        &self.grid,
                        self.settings.as_ref(),
                        self.notice.as_deref(),
                    ) {
                        Ok(()) => {}
                        Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                            renderer.resize(window.inner_size())
                        }
                        Err(wgpu::SurfaceError::OutOfMemory) => event_loop.exit(),
                        Err(wgpu::SurfaceError::Timeout) => {}
                    }
                }
            }
            _ => {}
        }
    }
}

fn wait_for_child(
    mut child: Box<dyn Child + Send + Sync>,
    kill_rx: mpsc::Receiver<()>,
    proxy: EventLoopProxy<UserEvent>,
) {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let _ = proxy.send_event(UserEvent::ChildExited(status.to_string()));
                return;
            }
            Ok(None) => {}
            Err(error) => {
                let _ = proxy.send_event(UserEvent::ChildError(format!(
                    "failed waiting for shell: {error}"
                )));
                return;
            }
        }
        match kill_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = child.kill();
                let status = child
                    .wait()
                    .map(|status| status.to_string())
                    .unwrap_or_else(|error| format!("unknown ({error})"));
                let _ = proxy.send_event(UserEvent::ChildExited(status));
                return;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}
