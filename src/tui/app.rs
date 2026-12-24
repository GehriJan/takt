use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::domain::{PlaybackSnapshot, TapTempo, Tempo};
use crate::tui::backend::PlaybackController;
use crate::tui::keymap::{Action, Keymap};
use crate::tui::theme::Theme;

/// Inline numeric Tempo entry prompt (`b`).
#[derive(Debug, Clone, Default)]
pub struct TempoInput {
    pub buffer: String,
    pub error: Option<String>,
}

/// Pure TUI application state and input handler.
///
/// Decoupled from TTY I/O and wall-clock calls so every interaction can be tested
/// deterministically with synthetic key events and `tick(Duration)` steps.
pub struct App {
    controller: PlaybackController,
    theme: Theme,
    keymap: Keymap,
    tap_tempo: TapTempo,
    elapsed: Duration,
    show_pendulum: bool,
    show_help: bool,
    tempo_input: Option<TempoInput>,
    status_notice: Option<String>,
    should_quit: bool,
}

impl App {
    pub fn new(controller: PlaybackController, initial_notice: Option<String>) -> Self {
        Self {
            controller,
            theme: Theme::default(),
            keymap: Keymap::default(),
            tap_tempo: TapTempo::new(),
            elapsed: Duration::ZERO,
            show_pendulum: true,
            show_help: false,
            tempo_input: None,
            status_notice: initial_notice,
            should_quit: false,
        }
    }

    /// Advances the internal session clock and playback controller by `dt`.
    pub fn tick(&mut self, dt: Duration) {
        self.elapsed = self.elapsed.saturating_add(dt);
        self.controller.tick(dt);
    }

    /// Processes a single keyboard event.
    pub fn handle_key(&mut self, key: KeyEvent) {
        // Ctrl-C always exits cleanly, even when an overlay or input prompt is open.
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.should_quit = true;
            return;
        }

        if self.tempo_input.is_some() {
            self.handle_tempo_input_key(key);
            return;
        }

        if self.show_help {
            match key.code {
                KeyCode::Esc | KeyCode::Char('?') => self.show_help = false,
                KeyCode::Char('q') => self.should_quit = true,
                _ => {}
            }
            return;
        }

        let Some(action) = self.keymap.resolve(key) else {
            return;
        };

        match action {
            Action::TogglePlay => self.controller.toggle_play(),
            Action::TempoUp => self.adjust_tempo(1.0),
            Action::TempoDown => self.adjust_tempo(-1.0),
            Action::TempoUpCoarse => self.adjust_tempo(5.0),
            Action::TempoDownCoarse => self.adjust_tempo(-5.0),
            Action::TempoUpFine => self.adjust_tempo(0.1),
            Action::TempoDownFine => self.adjust_tempo(-0.1),
            Action::EnterTempo => {
                self.tempo_input = Some(TempoInput::default());
            }
            Action::TapTempo => {
                // Tap Tempo never auto-starts playback when stopped.
                if let Some(tapped) = self.tap_tempo.tap(self.elapsed) {
                    self.controller.set_tempo(tapped);
                }
            }
            Action::ToggleMute => self.controller.toggle_mute(),
            Action::TogglePendulum => self.show_pendulum = !self.show_pendulum,
            Action::ToggleHelp => self.show_help = true,
            Action::Quit => self.should_quit = true,
        }
    }

    fn handle_tempo_input_key(&mut self, key: KeyEvent) {
        let Some(input) = self.tempo_input.as_mut() else {
            return;
        };

        match key.code {
            KeyCode::Esc => {
                self.tempo_input = None;
            }
            KeyCode::Enter => {
                if input.buffer.trim().is_empty() {
                    self.tempo_input = None;
                    return;
                }
                match input.buffer.parse::<Tempo>() {
                    Ok(tempo) => {
                        self.controller.set_tempo(tempo);
                        self.tempo_input = None;
                    }
                    Err(err) => {
                        input.error = Some(err.to_string());
                    }
                }
            }
            KeyCode::Backspace => {
                input.buffer.pop();
                input.error = None;
            }
            KeyCode::Char(c) if c.is_ascii_digit() => {
                // Allow up to 3 integer digits and at most 1 fractional digit (e.g. "400.0").
                if let Some((_, frac)) = input.buffer.split_once('.') {
                    if frac.is_empty() {
                        input.buffer.push(c);
                        input.error = None;
                    }
                } else if input.buffer.len() < 3 {
                    input.buffer.push(c);
                    input.error = None;
                }
            }
            KeyCode::Char('.') if !input.buffer.contains('.') && !input.buffer.is_empty() => {
                input.buffer.push('.');
                input.error = None;
            }
            _ => {}
        }
    }

    fn adjust_tempo(&mut self, delta_bpm: f64) {
        let next = self.controller.tempo().adjusted(delta_bpm);
        self.controller.set_tempo(next);
    }

    pub fn controller(&self) -> &PlaybackController {
        &self.controller
    }

    pub fn controller_mut(&mut self) -> &mut PlaybackController {
        &mut self.controller
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        self.controller.snapshot()
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    pub fn show_pendulum(&self) -> bool {
        self.show_pendulum
    }

    pub fn show_help(&self) -> bool {
        self.show_help
    }

    pub fn tempo_input(&self) -> Option<&TempoInput> {
        self.tempo_input.as_ref()
    }

    pub fn active_tap_count(&self) -> usize {
        self.tap_tempo.active_tap_count(self.elapsed)
    }

    pub fn status_notice(&self) -> Option<&str> {
        self.status_notice.as_deref()
    }

    pub const fn should_quit(&self) -> bool {
        self.should_quit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Bar;

    fn visual_app() -> App {
        let controller = PlaybackController::visual_only(Tempo::default(), Bar::four_four(), None);
        App::new(controller, None)
    }

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn transport_tempo_mute_pendulum_help_and_quit_keys_work() {
        let mut app = visual_app();
        assert!(!app.controller().is_playing());

        app.handle_key(press(KeyCode::Char(' ')));
        assert!(app.controller().is_playing());

        app.handle_key(press(KeyCode::Char('k')));
        assert_eq!(app.controller().tempo().bpm(), 121.0);

        app.handle_key(press(KeyCode::Char('K')));
        assert_eq!(app.controller().tempo().bpm(), 126.0);

        app.handle_key(press(KeyCode::Char('j')));
        assert_eq!(app.controller().tempo().bpm(), 125.0);

        app.handle_key(press(KeyCode::Char('J')));
        assert_eq!(app.controller().tempo().bpm(), 120.0);

        app.handle_key(press(KeyCode::Char(']')));
        assert_eq!(app.controller().tempo().bpm(), 120.1);

        app.handle_key(press(KeyCode::Char('[')));
        assert_eq!(app.controller().tempo().bpm(), 120.0);

        app.handle_key(press(KeyCode::Char('m')));
        assert!(app.controller().is_muted());
        assert!(app.controller().is_playing());

        assert!(app.show_pendulum());
        app.handle_key(press(KeyCode::Char('P')));
        assert!(!app.show_pendulum());

        app.handle_key(press(KeyCode::Char('?')));
        assert!(app.show_help());
        app.handle_key(press(KeyCode::Esc));
        assert!(!app.show_help());

        app.handle_key(press(KeyCode::Char('q')));
        assert!(app.should_quit());
    }

    #[test]
    fn tap_tempo_updates_tempo_without_auto_starting_playback() {
        let mut app = visual_app();
        assert!(!app.controller().is_playing());

        app.handle_key(press(KeyCode::Char('t')));
        app.tick(Duration::from_millis(400));
        app.handle_key(press(KeyCode::Char('t')));
        app.tick(Duration::from_millis(400));
        app.handle_key(press(KeyCode::Char('t')));

        assert_eq!(app.controller().tempo().bpm(), 150.0);
        assert!(!app.controller().is_playing());
        assert_eq!(app.active_tap_count(), 3);
    }

    #[test]
    fn inline_numeric_tempo_entry_validates_and_applies_at_tenth_precision() {
        let mut app = visual_app();
        app.handle_key(press(KeyCode::Char('b')));
        assert!(app.tempo_input().is_some());

        // Enter out-of-range value "999" -> stays open with error.
        for c in "999".chars() {
            app.handle_key(press(KeyCode::Char(c)));
        }
        app.handle_key(press(KeyCode::Enter));
        assert!(app.tempo_input().unwrap().error.is_some());
        assert_eq!(app.controller().tempo().bpm(), 120.0);

        // Clear via Backspace and enter "134.5" (extra decimal digit ignored).
        for _ in 0..3 {
            app.handle_key(press(KeyCode::Backspace));
        }
        for c in "134.59".chars() {
            app.handle_key(press(KeyCode::Char(c)));
        }
        assert_eq!(app.tempo_input().unwrap().buffer, "134.5");
        app.handle_key(press(KeyCode::Enter));
        assert!(app.tempo_input().is_none());
        assert_eq!(app.controller().tempo().bpm(), 134.5);

        // Esc cancels without altering tempo.
        app.handle_key(press(KeyCode::Char('b')));
        app.handle_key(press(KeyCode::Char('8')));
        app.handle_key(press(KeyCode::Char('0')));
        app.handle_key(press(KeyCode::Esc));
        assert!(app.tempo_input().is_none());
        assert_eq!(app.controller().tempo().bpm(), 134.5);
    }
}
