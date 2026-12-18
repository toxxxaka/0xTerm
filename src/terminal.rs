use crate::ipc;
use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Scroll;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::Processor;
use anyhow::{bail, Context, Result};
use portable_pty::CommandBuilder;
use std::ffi::OsString;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use xterm_core::transport::Stream;
pub use xterm_core::TerminalSize;
use xterm_core::{receive, send, CommandSpec, Input, Output, Reply, Request};

pub(crate) fn now_ms_u64() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Relays terminal-engine events to the UI thread.
pub struct EventProxy {
    sender: Sender<Event>,
    context: egui::Context,
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        // The daemon answers queries, including during replay.
        if !matches!(event, Event::Title(_) | Event::ResetTitle | Event::Bell) {
            return;
        }
        let _ = self.sender.send(event);
        self.context.request_repaint();
    }
}

/// A renderer-side replica. Disconnecting never ends the PTY.
pub struct TerminalBackend {
    pub blocks: Arc<Mutex<crate::blocks::History>>,
    pub search: crate::search::Search,
    pub revision: Arc<std::sync::atomic::AtomicU64>,
    view_revision: Arc<std::sync::atomic::AtomicU64>,
    term: Arc<Mutex<Term<EventProxy>>>,
    stream: Option<Stream>,
    pub handle: Option<u64>,
    pid: Option<u32>,
    status: Option<Receiver<String>>,
    command_label: String,
}

impl TerminalBackend {
    pub fn new(
        size: TerminalSize,
        context: &egui::Context,
        command_args: Vec<OsString>,
        prompt: &str,
        cwd: &std::path::Path,
        env: &crate::project::Env,
    ) -> Result<(Self, Receiver<Event>)> {
        let shell = command_args.is_empty();
        let (program, arguments, command_label) = build_command(command_args);
        let mut command = CommandBuilder::new(&program);
        for (k, v) in env {
            command.env(k, v);
        }
        if shell || arguments.is_empty() || !prompt.is_empty() {
            let hooks = arguments.is_empty()
                && !context.data(|d| {
                    d.get_temp::<bool>(egui::Id::unique("disable_hooks"))
                        .unwrap_or_default()
                });
            let path = std::path::Path::new(&program);
            crate::prompt::configure(&mut command, path, prompt, hooks)
                .context("configure shell prompt")?;
            if hooks {
                crate::shells::integrate(&mut command, path).context("inject shell integration")?;
            }
        }
        command.args(arguments);
        command.cwd(cwd);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        command.env("TERM_PROGRAM", "xTerm");
        command.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));

        let spec = CommandSpec::from_builder(&command);
        let Reply::Pane(info) = ipc::request(Request::Spawn(spec, size, command_label))
            .context("spawn shell through daemon")?
        else {
            bail!("Invalid spawn response")
        };
        Self::attach(context, info.id).inspect_err(|error| {
            xterm_core::platform::log_diagnostic(
                "terminal.attach",
                &xterm_core::platform::format_error(error),
            );
            let _ = ipc::request(Request::Close(info.id));
        })
    }

    pub fn attach(context: &egui::Context, id: u64) -> Result<(Self, Receiver<Event>)> {
        Self::subscribe(context, id, false)
    }
    pub fn attach_log(context: &egui::Context, id: u64) -> Result<(Self, Receiver<Event>)> {
        Self::subscribe(context, id, true)
    }
    fn subscribe(
        context: &egui::Context,
        id: u64,
        log_only: bool,
    ) -> Result<(Self, Receiver<Event>)> {
        let (info, stream) = ipc::attach(id).context("attach to terminal stream")?;
        let (mut backend, events) = Self::disconnected(info.size, context);
        if log_only {
            backend.with_term(|t| t.grid_mut().update_history(1000));
        }
        let mut reader = stream
            .try_clone()
            .context("duplicate IPC socket for terminal reader")?;
        let grid = backend.term.clone();
        let blocks = backend.blocks.clone();
        let revision = backend.revision.clone();
        let ctx = context.clone();
        let (tx, rx) = mpsc::channel();
        let last_wakeup = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let last_wakeup = last_wakeup.clone();
        std::thread::Builder::new()
            .name(format!("xterm-client-{id}"))
            .spawn(move || {
                let mut parser = Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new();
                let mut tracker = alacritty_terminal::vte::Parser::new();
                // Until the first escape byte plain output cannot contain
                // OSC boundaries. After that keep full parser state across reads.
                let mut tracking = false;
                let status = loop {
                    match receive::<Output>(&mut reader) {
                        Ok(Output::Bytes(bytes)) => {
                            if !log_only && (tracking || bytes.contains(&0x1b)) {
                                tracking = true;
                                tracker.advance(&mut *blocks.lock().unwrap(), &bytes);
                            }
                            parser.advance(&mut *grid.lock().unwrap(), &bytes)
                        }
                        Ok(Output::Resize(size)) => grid.lock().unwrap().resize(size),
                        Ok(Output::Exit(status)) => break status,
                        Err(e) => break format!("Нет связи с демоном: {e}"),
                    }
                    revision.fetch_add(1, std::sync::atomic::Ordering::Release);
                    // Пробуждение UI с коалесценцией: при потоке вывода
                    // запросы чаще 4 мс схлопываются в отложенный кадр —
                    // сокращает пробуждения и рендер без потери отклика.
                    // Свёрнутое окно ограничено 4 пробуждениями/с: сеансы,
                    // SSH и передачи продолжают работать в фоне.
                    let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
                    if minimized {
                        ctx.request_repaint_after(std::time::Duration::from_millis(250));
                    } else {
                        let now = now_ms_u64();
                        let last = last_wakeup.load(std::sync::atomic::Ordering::Relaxed);
                        if now.saturating_sub(last) > 4
                            && last_wakeup
                                .compare_exchange(
                                    last,
                                    now,
                                    std::sync::atomic::Ordering::Relaxed,
                                    std::sync::atomic::Ordering::Relaxed,
                                )
                                .is_ok()
                        {
                            ctx.request_repaint();
                        } else {
                            // Хвостовая гарантия: последний кусок будет отрисован.
                            ctx.request_repaint_after(std::time::Duration::from_millis(4));
                        }
                    }
                };
                let _ = tx.send(status);
                ctx.request_repaint();
            })
            .context("spawn terminal reader thread")?;
        backend.handle = Some(id);
        backend.pid = info.pid;
        backend.command_label = info.label;
        backend.stream = Some(stream);
        backend.status = Some(rx);
        Ok((backend, events))
    }

    pub fn terminate(&mut self) -> Result<()> {
        if let Some(id) = self.handle {
            ipc::request(Request::Close(id))?;
            self.handle = None;
        }
        Ok(())
    }

    pub fn disconnected(size: TerminalSize, context: &egui::Context) -> (Self, Receiver<Event>) {
        let (sender, events) = mpsc::channel();
        let proxy = EventProxy {
            sender,
            context: context.clone(),
        };

        let term = Arc::new(Mutex::new(Term::new(
            Config {
                osc52: alacritty_terminal::term::Osc52::Disabled,
                scrolling_history: context
                    .data(|d| d.get_temp::<usize>(egui::Id::unique("scrollback")))
                    .unwrap_or(10000)
                    .clamp(100, 10000),
                ..Config::default()
            },
            &size,
            proxy,
        )));

        (
            Self {
                blocks: Default::default(),
                search: Default::default(),
                revision: Default::default(),
                view_revision: Default::default(),
                term,
                stream: None,
                handle: None,
                pid: None,
                status: None,
                command_label: "offline".into(),
            },
            events,
        )
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    pub fn command_label(&self) -> &str {
        &self.command_label
    }

    pub fn mode(&self) -> TermMode {
        self.term
            .lock()
            .map(|term| *term.mode())
            .unwrap_or_default()
    }

    pub fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        let stream = self
            .stream
            .as_mut()
            .ok_or_else(|| std::io::Error::other("PTY disconnected"))?;
        for chunk in bytes.chunks(64 * 1024) {
            send(stream, &Input::Write(chunk.to_vec()))?;
        }
        Ok(())
    }

    pub fn paste(&mut self, text: &str, bracketed: bool) -> std::io::Result<()> {
        let payload = crate::input::paste_payload(text, bracketed);
        self.write(&payload)
    }

    pub fn resize(&mut self, size: TerminalSize) -> Result<()> {
        if let Some(stream) = self.stream.as_mut() {
            send(stream, &Input::Resize(size))?;
        }
        self.with_term(|t| t.resize(size));
        self.revision
            .fetch_add(1, std::sync::atomic::Ordering::Release);
        Ok(())
    }

    pub fn view_revision(&self) -> u64 {
        self.view_revision
            .load(std::sync::atomic::Ordering::Acquire)
    }

    /// Invalidate cached rendered frames without pretending new PTY output
    /// arrived (search, scroll and selection updates change only the view).
    pub fn touch_view(&self) {
        self.view_revision
            .fetch_add(1, std::sync::atomic::Ordering::Release);
    }

    pub fn scroll(&self, lines: i32) {
        if let Ok(mut term) = self.term.lock() {
            term.scroll_display(Scroll::Delta(lines));
        }
        self.touch_view();
    }

    pub fn scroll_to_bottom(&self) {
        if let Ok(mut term) = self.term.lock() {
            term.scroll_display(Scroll::Bottom);
        }
        self.touch_view();
    }

    pub fn select(
        &self,
        cell: alacritty_terminal::index::Point<usize>,
        side: alacritty_terminal::index::Side,
        start: Option<alacritty_terminal::selection::SelectionType>,
    ) {
        self.with_term(|term| {
            let point =
                alacritty_terminal::term::viewport_to_point(term.grid().display_offset(), cell);
            if let Some(kind) = start {
                term.selection = Some(alacritty_terminal::selection::Selection::new(
                    kind, point, side,
                ));
            } else if let Some(selection) = &mut term.selection {
                selection.update(point, side);
            }
        });
        self.touch_view();
    }

    pub fn with_term<R>(&self, callback: impl FnOnce(&mut Term<EventProxy>) -> R) -> R {
        let mut term = self.term.lock().expect("terminal state mutex was poisoned");
        callback(&mut term)
    }

    pub fn poll_child(&mut self) -> Option<String> {
        let status = self.status.as_ref()?.try_recv().ok()?;
        self.pid = None;
        self.stream.take();
        Some(status)
    }
}

impl Drop for TerminalBackend {
    fn drop(&mut self) {
        if let Some(socket) = &self.stream {
            let _ = socket.shutdown(std::net::Shutdown::Both);
        }
    }
}

fn build_command(command_args: Vec<OsString>) -> (OsString, Vec<OsString>, String) {
    if command_args.is_empty() {
        let shell = xterm_core::platform::default_shell();
        let label = shell.to_string_lossy().into_owned();
        return (shell, Vec::new(), label);
    }

    let program = command_args[0].clone();
    let arguments = command_args[1..].to_vec();
    let label = program.to_string_lossy().into_owned();
    (program, arguments, label)
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line};
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::{Color, NamedColor, Processor};

    use super::TerminalSize;

    #[test]
    fn size_reports_terminal_dimensions() {
        let size = TerminalSize::new(80, 24);
        assert_eq!(size.columns(), 80);
        assert_eq!(size.screen_lines(), 24);
    }

    #[test]
    fn ansi_processor_updates_grid_and_colors() {
        let size = TerminalSize::new(10, 2);
        let mut term = alacritty_terminal::Term::new(Config::default(), &size, VoidListener);
        let mut processor = Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new();

        processor.advance(&mut term, b"\x1b[31mred\x1b[0m");

        let cell = &term.grid()[Line(0)][Column(0)];
        assert_eq!(cell.c, 'r');
        assert_eq!(cell.fg, Color::Named(NamedColor::Red));
    }

    #[cfg(unix)]
    #[test]
    fn pty_selection_and_clipboard_policy() {
        use alacritty_terminal::event::Event;
        use alacritty_terminal::index::{Point, Side};
        use alacritty_terminal::selection::SelectionType;
        let command = vec![
            "/bin/sh".into(),
            "-c".into(),
            "printf '\\033]52;c;dGVzdA==\\007\\033]52;c;?\\007Привет!'".into(),
        ];
        let (mut backend, events) = super::TerminalBackend::new(
            TerminalSize::new(20, 3),
            &egui::Context::default(),
            command,
            "",
            std::path::Path::new("/"),
            &Default::default(),
        )
        .unwrap();
        assert_eq!(backend.command_label(), "/bin/sh");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while backend.poll_child().is_none() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        backend.select(
            Point::new(0, Column(0)),
            Side::Left,
            Some(SelectionType::Simple),
        );
        backend.select(Point::new(0, Column(5)), Side::Right, None);
        assert_eq!(
            backend.with_term(|t| t.selection_to_string()).as_deref(),
            Some("Привет")
        );
        assert!(!events
            .try_iter()
            .any(|e| matches!(e, Event::ClipboardStore(..) | Event::ClipboardLoad(..))));
    }
}
