pub mod app;
pub mod backend;
pub mod keymap;
pub mod terminal;
pub mod theme;
pub mod ui;
pub mod widgets;

use std::io;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyEventKind};

use crate::tui::app::{App, TuiOptions};
use crate::tui::backend::PlaybackController;
use crate::tui::terminal::{TerminalGuard, install_panic_hook};

/// Target render interval (~60 FPS).
const FRAME_INTERVAL: Duration = Duration::from_millis(16);

/// Launches the interactive TUI event loop and always restores terminal state on exit or panic.
pub fn run_tui(controller: PlaybackController, options: TuiOptions) -> io::Result<()> {
    install_panic_hook();
    let mut guard = TerminalGuard::enter()?;
    let mut app = App::with_options(controller, options);
    let mut last_tick = Instant::now();

    while !app.should_quit() {
        let now = Instant::now();
        app.tick(now.saturating_duration_since(last_tick));
        last_tick = now;

        guard.terminal_mut().draw(|frame| ui::render(frame, &app))?;

        let frame_elapsed = last_tick.elapsed();
        let timeout = FRAME_INTERVAL.saturating_sub(frame_elapsed);
        if event::poll(timeout)? {
            // Advance elapsed to the exact moment the input arrived so Tap Tempo
            // has sub-millisecond precision instead of 16 ms frame quantization.
            let event_time = Instant::now();
            app.tick(event_time.saturating_duration_since(last_tick));
            last_tick = event_time;

            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => {
                    app.handle_key(key);
                }
                Event::Resize(_, _) | Event::FocusGained | Event::FocusLost => {}
                _ => {}
            }
            // Drain any additional queued key events before the next draw for snappy input.
            while !app.should_quit() && event::poll(Duration::ZERO)? {
                let queued_time = Instant::now();
                app.tick(queued_time.saturating_duration_since(last_tick));
                last_tick = queued_time;
                if let Event::Key(key) = event::read()?
                    && key.kind != KeyEventKind::Release
                {
                    app.handle_key(key);
                }
            }
        }
    }

    app.controller_mut().stop();
    Ok(())
}
