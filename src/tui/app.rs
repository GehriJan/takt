use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::config::builtin_themes;
use crate::domain::{
    Bar, BeatUnit, Grouping, Meter, PlaybackSnapshot, Subdivision, Swing, TapTempo, Tempo,
};
use crate::tui::backend::PlaybackController;
use crate::tui::keymap::{Action, Keymap};
use crate::tui::theme::Theme;

/// Numbered panes in **Rehearsal View** (`3` is reserved for Setlist & Presets).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    /// `[1]` Visual Metronome (largest prominent pane).
    Metronome,
    /// `[2]` Live Rhythm & Accents editor.
    Rhythm,
    /// `[4]` Sound Kit & Mix panel.
    Sound,
}

impl Pane {
    pub const fn number(self) -> u8 {
        match self {
            Self::Metronome => 1,
            Self::Rhythm => 2,
            Self::Sound => 4,
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Metronome => "Metronome",
            Self::Rhythm => "Rhythm & Accents",
            Self::Sound => "Sound Kit & Mix",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Metronome => Self::Rhythm,
            Self::Rhythm => Self::Sound,
            Self::Sound => Self::Metronome,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Metronome => Self::Sound,
            Self::Rhythm => Self::Metronome,
            Self::Sound => Self::Rhythm,
        }
    }
}

/// Editable fields in Pane `[2] Rhythm & Accents`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RhythmField {
    Meter,
    Grouping,
    BeatUnit,
    Subdivision,
    Swing,
    Accents,
}

impl RhythmField {
    pub const ALL: [Self; 6] = [
        Self::Meter,
        Self::Grouping,
        Self::BeatUnit,
        Self::Subdivision,
        Self::Swing,
        Self::Accents,
    ];

    fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    fn prev(self) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Editable fields in Pane `[4] Sound Kit & Mix`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundField {
    SoundKit,
    MasterVolume,
    BeatVolume,
    SubdivisionVolume,
    AudioDevice,
}

impl SoundField {
    pub const ALL: [Self; 5] = [
        Self::SoundKit,
        Self::MasterVolume,
        Self::BeatVolume,
        Self::SubdivisionVolume,
        Self::AudioDevice,
    ];

    fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    fn prev(self) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Kind of inline text/numeric input modal currently open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    Tempo,
    Meter,
    Grouping,
}

/// Active inline text/numeric input modal state.
#[derive(Debug, Clone)]
pub struct TextInputModal {
    pub kind: InputKind,
    pub buffer: String,
    pub error: Option<String>,
}

impl TextInputModal {
    pub fn new(kind: InputKind) -> Self {
        Self {
            kind,
            buffer: String::new(),
            error: None,
        }
    }
}

const COMMON_METERS: [(u8, u8); 14] = [
    (2, 4),
    (3, 4),
    (4, 4),
    (5, 4),
    (6, 4),
    (3, 8),
    (5, 8),
    (6, 8),
    (7, 8),
    (9, 8),
    (11, 8),
    (12, 8),
    (7, 16),
    (15, 16),
];

/// Live Color Theme picker overlay state (`T` by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePickerState {
    pub selected: usize,
    pub previous: usize,
}

/// Startup configuration passed into the TUI from `config.toml` and CLI flags.
#[derive(Debug, Clone)]
pub struct TuiOptions {
    pub themes: Vec<Theme>,
    pub active_theme_index: usize,
    pub keymap: Keymap,
    pub show_pendulum: bool,
    pub initial_notice: Option<String>,
}

impl Default for TuiOptions {
    fn default() -> Self {
        let themes: Vec<Theme> = builtin_themes().iter().map(Theme::from_palette).collect();
        Self {
            themes,
            active_theme_index: 0,
            keymap: Keymap::default(),
            show_pendulum: true,
            initial_notice: None,
        }
    }
}

/// Pure TUI application state and input handler.
///
/// Decoupled from TTY I/O and wall-clock calls so every interaction can be tested
/// deterministically with synthetic key events and `tick(Duration)` steps.
pub struct App {
    controller: PlaybackController,
    themes: Vec<Theme>,
    active_theme_index: usize,
    keymap: Keymap,
    tap_tempo: TapTempo,
    elapsed: Duration,
    focused_pane: Pane,
    rhythm_field: RhythmField,
    accent_cursor: u8,
    sound_field: SoundField,
    show_pendulum: bool,
    show_help: bool,
    theme_picker: Option<ThemePickerState>,
    text_input: Option<TextInputModal>,
    status_notice: Option<String>,
    should_quit: bool,
}

impl App {
    pub fn new(controller: PlaybackController, initial_notice: Option<String>) -> Self {
        Self::with_options(
            controller,
            TuiOptions {
                initial_notice,
                ..TuiOptions::default()
            },
        )
    }

    pub fn with_options(controller: PlaybackController, mut options: TuiOptions) -> Self {
        if options.themes.is_empty() {
            options.themes.push(Theme::default());
        }
        let active_theme_index = options
            .active_theme_index
            .min(options.themes.len().saturating_sub(1));

        Self {
            controller,
            themes: options.themes,
            active_theme_index,
            keymap: options.keymap,
            tap_tempo: TapTempo::new(),
            elapsed: Duration::ZERO,
            focused_pane: Pane::Metronome,
            rhythm_field: RhythmField::Meter,
            accent_cursor: 0,
            sound_field: SoundField::SoundKit,
            show_pendulum: options.show_pendulum,
            show_help: false,
            theme_picker: None,
            text_input: None,
            status_notice: options.initial_notice,
            should_quit: false,
        }
    }

    /// Advances the internal session clock and playback controller by `dt`.
    pub fn tick(&mut self, dt: Duration) {
        self.elapsed = self.elapsed.saturating_add(dt);
        self.controller.tick(dt);
        self.clamp_accent_cursor();
    }

    /// Processes a single keyboard event.
    pub fn handle_key(&mut self, key: KeyEvent) {
        // Ctrl-C always exits cleanly, even when an overlay or input prompt is open.
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.should_quit = true;
            return;
        }

        if self.text_input.is_some() {
            self.handle_text_input_key(key);
            return;
        }

        if self.theme_picker.is_some() {
            self.handle_theme_picker_key(key);
            return;
        }

        if self.show_help {
            if key.code == KeyCode::Esc
                || matches!(self.keymap.resolve(key), Some(Action::ToggleHelp))
            {
                self.show_help = false;
            } else if matches!(self.keymap.resolve(key), Some(Action::Quit)) {
                self.should_quit = true;
            }
            return;
        }

        // First handle global keymap actions that work consistently from every pane.
        if let Some(action) = self.keymap.resolve(key) {
            match action {
                Action::TogglePlay => {
                    self.controller.toggle_play();
                    return;
                }
                Action::TempoUpCoarse => {
                    self.adjust_tempo(5.0);
                    return;
                }
                Action::TempoDownCoarse => {
                    self.adjust_tempo(-5.0);
                    return;
                }
                Action::TempoUpFine => {
                    self.adjust_tempo(0.1);
                    return;
                }
                Action::TempoDownFine => {
                    self.adjust_tempo(-0.1);
                    return;
                }
                Action::EnterTempo => {
                    self.text_input = Some(TextInputModal::new(InputKind::Tempo));
                    return;
                }
                Action::TapTempo => {
                    // Tap Tempo never auto-starts playback when stopped.
                    if let Some(tapped) = self.tap_tempo.tap(self.elapsed) {
                        self.controller.set_tempo(tapped);
                    }
                    return;
                }
                Action::ToggleMute => {
                    self.controller.toggle_mute();
                    return;
                }
                Action::TogglePendulum => {
                    self.show_pendulum = !self.show_pendulum;
                    return;
                }
                Action::OpenThemePicker => {
                    self.theme_picker = Some(ThemePickerState {
                        selected: self.active_theme_index,
                        previous: self.active_theme_index,
                    });
                    return;
                }
                Action::FocusMetronome => {
                    self.focused_pane = Pane::Metronome;
                    return;
                }
                Action::FocusRhythm => {
                    self.focused_pane = Pane::Rhythm;
                    return;
                }
                Action::FocusSound => {
                    self.focused_pane = Pane::Sound;
                    return;
                }
                Action::NextPane => {
                    self.focused_pane = self.focused_pane.next();
                    return;
                }
                Action::PrevPane => {
                    self.focused_pane = self.focused_pane.prev();
                    return;
                }
                Action::PaneLeft => {
                    self.move_pane_left();
                    return;
                }
                Action::PaneRight => {
                    self.move_pane_right();
                    return;
                }
                Action::PaneUp => {
                    self.move_pane_up();
                    return;
                }
                Action::PaneDown => {
                    self.move_pane_down();
                    return;
                }
                Action::ToggleHelp => {
                    self.show_help = true;
                    return;
                }
                Action::Quit => {
                    self.should_quit = true;
                    return;
                }
                // In secondary panes (2/4), bare j/k/↑/↓ navigate rows even if the user
                // remapped TempoUp/TempoDown to other keys; any other key bound to
                // TempoUp/TempoDown still adjusts Tempo globally.
                Action::TempoUp => {
                    if self.focused_pane != Pane::Metronome
                        && matches!(key.code, KeyCode::Char('k') | KeyCode::Up)
                    {
                        self.move_pane_row_prev();
                    } else {
                        self.adjust_tempo(1.0);
                    }
                    return;
                }
                Action::TempoDown => {
                    if self.focused_pane != Pane::Metronome
                        && matches!(key.code, KeyCode::Char('j') | KeyCode::Down)
                    {
                        self.move_pane_row_next();
                    } else {
                        self.adjust_tempo(-1.0);
                    }
                    return;
                }
            }
        }

        // Pane-local Vim/arrow navigation & editing controls.
        match self.focused_pane {
            Pane::Metronome => self.handle_metronome_local_key(key),
            Pane::Rhythm => match key.code {
                KeyCode::Char('k') | KeyCode::Up => self.move_pane_row_prev(),
                KeyCode::Char('j') | KeyCode::Down => self.move_pane_row_next(),
                _ => self.handle_rhythm_local_key(key),
            },
            Pane::Sound => match key.code {
                KeyCode::Char('k') | KeyCode::Up => self.move_pane_row_prev(),
                KeyCode::Char('j') | KeyCode::Down => self.move_pane_row_next(),
                _ => self.handle_sound_local_key(key),
            },
        }
    }

    fn move_pane_row_prev(&mut self) {
        match self.focused_pane {
            Pane::Rhythm => self.rhythm_field = self.rhythm_field.prev(),
            Pane::Sound => self.sound_field = self.sound_field.prev(),
            Pane::Metronome => {}
        }
    }

    fn move_pane_row_next(&mut self) {
        match self.focused_pane {
            Pane::Rhythm => self.rhythm_field = self.rhythm_field.next(),
            Pane::Sound => self.sound_field = self.sound_field.next(),
            Pane::Metronome => {}
        }
    }

    fn move_pane_left(&mut self) {
        self.focused_pane = match self.focused_pane {
            Pane::Metronome => Pane::Metronome,
            Pane::Rhythm | Pane::Sound => Pane::Metronome,
        };
    }

    fn move_pane_right(&mut self) {
        self.focused_pane = match self.focused_pane {
            Pane::Metronome => Pane::Rhythm,
            Pane::Rhythm | Pane::Sound => self.focused_pane,
        };
    }

    fn move_pane_up(&mut self) {
        if self.focused_pane == Pane::Sound {
            self.focused_pane = Pane::Rhythm;
        }
    }

    fn move_pane_down(&mut self) {
        if self.focused_pane == Pane::Rhythm {
            self.focused_pane = Pane::Sound;
        }
    }

    fn handle_metronome_local_key(&mut self, key: KeyEvent) {
        if matches!(key.code, KeyCode::Char('l') | KeyCode::Right) {
            self.move_pane_right();
        }
    }

    fn handle_rhythm_local_key(&mut self, key: KeyEvent) {
        let coarse = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Char('h') | KeyCode::Left => self.step_rhythm_field(-1, coarse),
            KeyCode::Char('H') => self.step_rhythm_field(-1, true),
            KeyCode::Char('l') | KeyCode::Right => self.step_rhythm_field(1, coarse),
            KeyCode::Char('L') => self.step_rhythm_field(1, true),
            KeyCode::Enter => match self.rhythm_field {
                RhythmField::Meter => {
                    self.text_input = Some(TextInputModal::new(InputKind::Meter));
                }
                RhythmField::Grouping => {
                    self.text_input = Some(TextInputModal::new(InputKind::Grouping));
                }
                RhythmField::Accents => self.cycle_selected_accent(true),
                RhythmField::BeatUnit | RhythmField::Subdivision | RhythmField::Swing => {
                    self.step_rhythm_field(1, false);
                }
            },
            KeyCode::Char('a') if self.rhythm_field == RhythmField::Accents => {
                self.cycle_selected_accent(true);
            }
            KeyCode::Char('A') if self.rhythm_field == RhythmField::Accents => {
                self.cycle_selected_accent(false);
            }
            KeyCode::Char('r') if self.rhythm_field == RhythmField::Accents => {
                self.reset_accents_to_default();
            }
            _ => {}
        }
    }

    fn step_rhythm_field(&mut self, delta: isize, coarse: bool) {
        let current = *self.controller.edited_bar();
        match self.rhythm_field {
            RhythmField::Meter => {
                let current_pair = (current.meter().numerator(), current.meter().denominator());
                let idx = COMMON_METERS
                    .iter()
                    .position(|&m| m == current_pair)
                    .map(|i| i as isize)
                    .unwrap_or(2);
                let next_idx = (idx + delta).rem_euclid(COMMON_METERS.len() as isize) as usize;
                let (num, den) = COMMON_METERS[next_idx];
                if let Ok(meter) = Meter::new(num, den) {
                    let next_bar = Bar::new(meter)
                        .with_subdivision(current.subdivision())
                        .with_swing(current.swing());
                    self.controller.change_bar(next_bar);
                    self.clamp_accent_cursor();
                }
            }
            RhythmField::Grouping => {
                let candidates = grouping_candidates(current.pulse_count());
                if candidates.is_empty() {
                    return;
                }
                let idx = candidates
                    .iter()
                    .position(|&g| g == current.grouping())
                    .map(|i| i as isize)
                    .unwrap_or(0);
                let next_idx = (idx + delta).rem_euclid(candidates.len() as isize) as usize;
                if let Ok(next_bar) = current.with_grouping(candidates[next_idx]) {
                    self.controller.change_bar(next_bar);
                }
            }
            RhythmField::BeatUnit => {
                let idx = BeatUnit::ALL
                    .iter()
                    .position(|&u| u == current.beat_unit())
                    .map(|i| i as isize)
                    .unwrap_or(4);
                let next_idx = (idx + delta).rem_euclid(BeatUnit::ALL.len() as isize) as usize;
                let next_bar = current.with_beat_unit(BeatUnit::ALL[next_idx]);
                self.controller.change_bar(next_bar);
            }
            RhythmField::Subdivision => {
                let cur = i16::from(current.subdivision().count());
                let next = (cur + delta as i16).clamp(1, i16::from(Subdivision::MAX)) as u8;
                if next != current.subdivision().count()
                    && let Ok(sub) = Subdivision::new(next)
                {
                    let next_bar = current.with_subdivision(sub);
                    self.controller.change_bar(next_bar);
                }
            }
            RhythmField::Swing => {
                let step = if coarse { 5.0 } else { 1.0 };
                let pct = (current.swing().percent() + (delta as f64) * step)
                    .round()
                    .clamp(Swing::MIN_PERCENT, Swing::MAX_PERCENT);
                if let Ok(swing) = Swing::from_percent(pct)
                    && swing != current.swing()
                {
                    let next_bar = current.with_swing(swing);
                    self.controller.change_bar(next_bar);
                }
            }
            RhythmField::Accents => {
                let count = i16::from(current.pulse_count().max(1));
                let next = (i16::from(self.accent_cursor) + delta as i16).rem_euclid(count) as u8;
                self.accent_cursor = next;
            }
        }
    }

    fn cycle_selected_accent(&mut self, forward: bool) {
        self.clamp_accent_cursor();
        let current = self.controller.edited_bar().accent_at(self.accent_cursor);
        let next = if forward {
            current.cycle_next()
        } else {
            current.cycle_prev()
        };
        self.controller.set_accent(self.accent_cursor, next);
    }

    fn reset_accents_to_default(&mut self) {
        let mut reset_bar = *self.controller.edited_bar();
        reset_bar.reset_accents();
        for pulse in 0..reset_bar.pulse_count() {
            self.controller
                .set_accent(pulse, reset_bar.accent_at(pulse));
        }
    }

    fn clamp_accent_cursor(&mut self) {
        let max_idx = self.controller.edited_bar().pulse_count().saturating_sub(1);
        if self.accent_cursor > max_idx {
            self.accent_cursor = max_idx;
        }
    }

    fn handle_sound_local_key(&mut self, key: KeyEvent) {
        let coarse = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Char('h') | KeyCode::Left => self.step_sound_field(-1, coarse),
            KeyCode::Char('H') => self.step_sound_field(-1, true),
            KeyCode::Char('l') | KeyCode::Right => self.step_sound_field(1, coarse),
            KeyCode::Char('L') => self.step_sound_field(1, true),
            KeyCode::Enter => match self.sound_field {
                SoundField::SoundKit => self.step_sound_field(1, false),
                SoundField::AudioDevice => self.trigger_reconnect(),
                _ => {}
            },
            KeyCode::Char('R') => self.trigger_reconnect(),
            _ => {}
        }
    }

    fn step_sound_field(&mut self, delta: isize, coarse: bool) {
        let vol_step = if coarse { 0.10_f32 } else { 0.05_f32 };
        let mix = self.controller.mix();
        match self.sound_field {
            SoundField::SoundKit => match self.controller.cycle_kit(delta) {
                Ok(name) => self.status_notice = Some(format!("Sound Kit: {name}")),
                Err(err) => self.status_notice = Some(format!("Kit error: {err}")),
            },
            SoundField::MasterVolume => {
                let next = ((mix.master + delta as f32 * vol_step) * 100.0).round() / 100.0;
                self.controller.set_master_gain(next);
            }
            SoundField::BeatVolume => {
                let next = ((mix.beat + delta as f32 * vol_step) * 100.0).round() / 100.0;
                self.controller.set_beat_gain(next);
            }
            SoundField::SubdivisionVolume => {
                let next = ((mix.subdivision + delta as f32 * vol_step) * 100.0).round() / 100.0;
                self.controller.set_subdivision_gain(next);
            }
            SoundField::AudioDevice => {}
        }
    }

    fn trigger_reconnect(&mut self) {
        match self.controller.manual_reconnect() {
            Ok(msg) => self.status_notice = Some(msg),
            Err(err) => self.status_notice = Some(format!("Reconnect failed: {err}")),
        }
    }

    fn handle_text_input_key(&mut self, key: KeyEvent) {
        let Some(input) = self.text_input.as_mut() else {
            return;
        };

        match key.code {
            KeyCode::Esc => {
                self.text_input = None;
            }
            KeyCode::Enter => {
                let kind = input.kind;
                let raw = input.buffer.trim().to_owned();
                if raw.is_empty() {
                    self.text_input = None;
                    return;
                }
                match kind {
                    InputKind::Tempo => match raw.parse::<Tempo>() {
                        Ok(tempo) => {
                            self.controller.set_tempo(tempo);
                            self.text_input = None;
                        }
                        Err(err) => {
                            if let Some(m) = self.text_input.as_mut() {
                                m.error = Some(err.to_string());
                            }
                        }
                    },
                    InputKind::Meter => match raw.parse::<Meter>() {
                        Ok(meter) => {
                            let cur = *self.controller.edited_bar();
                            let next_bar = Bar::new(meter)
                                .with_subdivision(cur.subdivision())
                                .with_swing(cur.swing());
                            self.controller.change_bar(next_bar);
                            self.clamp_accent_cursor();
                            self.text_input = None;
                        }
                        Err(err) => {
                            if let Some(m) = self.text_input.as_mut() {
                                m.error = Some(err.to_string());
                            }
                        }
                    },
                    InputKind::Grouping => match raw.parse::<Grouping>() {
                        Ok(grouping) => {
                            let cur = *self.controller.edited_bar();
                            match cur.with_grouping(grouping) {
                                Ok(next_bar) => {
                                    self.controller.change_bar(next_bar);
                                    self.text_input = None;
                                }
                                Err(err) => {
                                    if let Some(m) = self.text_input.as_mut() {
                                        m.error = Some(err.to_string());
                                    }
                                }
                            }
                        }
                        Err(err) => {
                            if let Some(m) = self.text_input.as_mut() {
                                m.error = Some(err.to_string());
                            }
                        }
                    },
                }
            }
            KeyCode::Backspace => {
                input.buffer.pop();
                input.error = None;
            }
            KeyCode::Char(c) => {
                let accepted = match input.kind {
                    InputKind::Tempo => {
                        if c.is_ascii_digit() {
                            if let Some((_, frac)) = input.buffer.split_once('.') {
                                frac.is_empty()
                            } else {
                                input.buffer.len() < 3
                            }
                        } else {
                            c == '.' && !input.buffer.contains('.') && !input.buffer.is_empty()
                        }
                    }
                    InputKind::Meter => {
                        input.buffer.len() < 7
                            && (c.is_ascii_digit() || (c == '/' && !input.buffer.contains('/')))
                    }
                    InputKind::Grouping => {
                        input.buffer.len() < 32 && (c.is_ascii_digit() || c == '+')
                    }
                };
                if accepted {
                    input.buffer.push(c);
                    input.error = None;
                }
            }
            _ => {}
        }
    }

    fn handle_theme_picker_key(&mut self, key: KeyEvent) {
        let Some(mut picker) = self.theme_picker else {
            return;
        };
        let len = self.themes.len();
        if len == 0 {
            self.theme_picker = None;
            return;
        }

        match key.code {
            KeyCode::Esc => {
                self.active_theme_index = picker.previous.min(len - 1);
                self.theme_picker = None;
            }
            KeyCode::Enter => {
                self.active_theme_index = picker.selected.min(len - 1);
                let name = self.themes[self.active_theme_index].name.clone();
                self.status_notice = Some(format!("Theme: {name}"));
                self.theme_picker = None;
            }
            KeyCode::Char('j') | KeyCode::Down => {
                picker.selected = (picker.selected + 1) % len;
                self.active_theme_index = picker.selected;
                self.theme_picker = Some(picker);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                picker.selected = (picker.selected + len - 1) % len;
                self.active_theme_index = picker.selected;
                self.theme_picker = Some(picker);
            }
            _ if matches!(self.keymap.resolve(key), Some(Action::OpenThemePicker)) => {
                self.active_theme_index = picker.previous.min(len - 1);
                self.theme_picker = None;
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
        &self.themes[self.active_theme_index]
    }

    pub fn themes(&self) -> &[Theme] {
        &self.themes
    }

    pub fn theme_picker(&self) -> Option<ThemePickerState> {
        self.theme_picker
    }

    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    pub const fn focused_pane(&self) -> Pane {
        self.focused_pane
    }

    pub const fn rhythm_field(&self) -> RhythmField {
        self.rhythm_field
    }

    pub const fn accent_cursor(&self) -> u8 {
        self.accent_cursor
    }

    pub const fn sound_field(&self) -> SoundField {
        self.sound_field
    }

    pub fn show_pendulum(&self) -> bool {
        self.show_pendulum
    }

    pub fn show_help(&self) -> bool {
        self.show_help
    }

    pub fn text_input(&self) -> Option<&TextInputModal> {
        self.text_input.as_ref()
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

/// Returns curated musical [`Grouping`] options for a Bar of `pulse_count` base pulses.
fn grouping_candidates(pulse_count: u8) -> Vec<Grouping> {
    let common_groupings: &[&str] = match pulse_count {
        5 => &["3+2", "2+3"],
        6 => &["3+3", "2+2+2"],
        7 => &["2+2+3", "2+3+2", "3+2+2"],
        8 => &["3+3+2", "3+2+3", "2+3+3", "2+2+2+2"],
        9 => &["3+3+3", "2+2+2+3", "2+2+3+2", "2+3+2+2"],
        10 => &["3+3+2+2", "3+2+3+2", "2+2+3+3"],
        11 => &["3+3+3+2", "2+2+3+2+2", "3+2+3+3"],
        12 => &["3+3+3+3", "2+2+2+2+2+2"],
        _ => &[],
    };

    let mut out: Vec<Grouping> = common_groupings
        .iter()
        .filter_map(|raw| raw.parse().ok())
        .collect();
    let simple_parts = vec![1u8; usize::from(pulse_count.max(1))];
    if let Ok(simple) = Grouping::new(&simple_parts)
        && !out.contains(&simple)
    {
        out.push(simple);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Accent;

    fn visual_app() -> App {
        let controller = PlaybackController::visual_only(Tempo::default(), Bar::four_four(), None);
        App::new(controller, None)
    }

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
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
    fn numbered_panes_tab_and_vim_directional_navigation_switch_focus() {
        let mut app = visual_app();
        assert_eq!(app.focused_pane(), Pane::Metronome);

        app.handle_key(press(KeyCode::Char('2')));
        assert_eq!(app.focused_pane(), Pane::Rhythm);

        app.handle_key(ctrl('j'));
        assert_eq!(app.focused_pane(), Pane::Sound);

        app.handle_key(ctrl('k'));
        assert_eq!(app.focused_pane(), Pane::Rhythm);

        app.handle_key(ctrl('h'));
        assert_eq!(app.focused_pane(), Pane::Metronome);

        app.handle_key(press(KeyCode::Tab));
        assert_eq!(app.focused_pane(), Pane::Rhythm);

        app.handle_key(press(KeyCode::Tab));
        assert_eq!(app.focused_pane(), Pane::Sound);

        app.handle_key(press(KeyCode::Char('4')));
        assert_eq!(app.focused_pane(), Pane::Sound);

        // Global transport keys remain active even while Sound pane is focused.
        app.handle_key(press(KeyCode::Char(' ')));
        assert!(app.controller().is_playing());
        app.handle_key(press(KeyCode::Char('m')));
        assert!(app.controller().is_muted());
    }

    #[test]
    fn rhythm_pane_edits_meter_grouping_beat_unit_subdivision_swing_and_accents() {
        let mut app = visual_app();
        app.handle_key(press(KeyCode::Char('2')));

        // Enter custom Meter "7/8" inline.
        app.handle_key(press(KeyCode::Enter));
        for c in "7/8".chars() {
            app.handle_key(press(KeyCode::Char(c)));
        }
        app.handle_key(press(KeyCode::Enter));
        assert_eq!(app.controller().bar().meter().to_string(), "7/8");

        // Move to Grouping and cycle to 2+2+3.
        app.handle_key(press(KeyCode::Char('j')));
        assert_eq!(app.rhythm_field(), RhythmField::Grouping);
        app.handle_key(press(KeyCode::Char('l')));
        assert_eq!(app.controller().bar().grouping().to_string(), "2+2+3");

        // Move to BeatUnit and step.
        app.handle_key(press(KeyCode::Char('j')));
        assert_eq!(app.rhythm_field(), RhythmField::BeatUnit);
        let before_unit = app.controller().bar().beat_unit();
        app.handle_key(press(KeyCode::Char('h')));
        assert_ne!(app.controller().bar().beat_unit(), before_unit);

        // Move to Subdivision and increment to 2.
        app.handle_key(press(KeyCode::Char('j')));
        assert_eq!(app.rhythm_field(), RhythmField::Subdivision);
        app.handle_key(press(KeyCode::Char('l')));
        assert_eq!(app.controller().bar().subdivision().count(), 2);

        // Move to Swing and step +5%.
        app.handle_key(press(KeyCode::Char('j')));
        assert_eq!(app.rhythm_field(), RhythmField::Swing);
        app.handle_key(press(KeyCode::Char('L')));
        assert_eq!(app.controller().bar().swing().to_string(), "55%");

        // Start playback: structural edit queues pending next-Bar; Accent toggle is immediate!
        app.handle_key(press(KeyCode::Char(' ')));
        app.tick(Duration::from_millis(100));

        // Move to Accents, move cursor to pulse 2, cycle Strong/Medium/Soft/Mute immediately.
        app.handle_key(press(KeyCode::Char('j')));
        assert_eq!(app.rhythm_field(), RhythmField::Accents);
        app.handle_key(press(KeyCode::Char('l')));
        assert_eq!(app.accent_cursor(), 1);
        let before_accent = app.controller().bar().accent_at(1);
        app.handle_key(press(KeyCode::Enter));
        assert!(!app.controller().is_change_pending());
        assert_eq!(
            app.controller().bar().accent_at(1),
            before_accent.cycle_next()
        );

        // Move back up to Subdivision while playing -> queued as pending next Bar!
        app.handle_key(press(KeyCode::Char('k')));
        app.handle_key(press(KeyCode::Char('k')));
        assert_eq!(app.rhythm_field(), RhythmField::Subdivision);
        app.handle_key(press(KeyCode::Char('l')));
        assert!(app.controller().is_change_pending());
        assert_eq!(app.controller().bar().subdivision().count(), 2);
        assert_eq!(app.controller().edited_bar().subdivision().count(), 3);
    }

    #[test]
    fn sound_pane_cycles_kits_and_adjusts_mix_volumes() {
        let mut app = visual_app();
        app.handle_key(press(KeyCode::Char('4')));
        assert_eq!(app.sound_field(), SoundField::SoundKit);

        // Cycle Sound Kit.
        app.handle_key(press(KeyCode::Char('l')));
        assert_eq!(app.controller().active_kit_id(), "mechanical");

        // Adjust Master volume down 5%.
        app.handle_key(press(KeyCode::Char('j')));
        assert_eq!(app.sound_field(), SoundField::MasterVolume);
        app.handle_key(press(KeyCode::Char('h')));
        assert!((app.controller().mix().master - 0.95).abs() < 1e-5);

        // Adjust Beat volume up 10% (coarse).
        app.handle_key(press(KeyCode::Char('j')));
        assert_eq!(app.sound_field(), SoundField::BeatVolume);
        app.handle_key(press(KeyCode::Char('L')));
        assert!((app.controller().mix().beat - 1.10).abs() < 1e-5);

        // Adjust Subdivision volume down 5%.
        app.handle_key(press(KeyCode::Char('j')));
        assert_eq!(app.sound_field(), SoundField::SubdivisionVolume);
        app.handle_key(press(KeyCode::Char('h')));
        assert!((app.controller().mix().subdivision - 0.95).abs() < 1e-5);

        // Audio Device row reconnect reports visual-only status cleanly.
        app.handle_key(press(KeyCode::Char('j')));
        assert_eq!(app.sound_field(), SoundField::AudioDevice);
        app.handle_key(press(KeyCode::Enter));
        assert!(app.status_notice().unwrap().contains("visual-only"));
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
        assert!(app.text_input().is_some());

        // Enter out-of-range value "999" -> stays open with error.
        for c in "999".chars() {
            app.handle_key(press(KeyCode::Char(c)));
        }
        app.handle_key(press(KeyCode::Enter));
        assert!(app.text_input().unwrap().error.is_some());
        assert_eq!(app.controller().tempo().bpm(), 120.0);

        // Clear via Backspace and enter "134.5" (extra decimal digit ignored).
        for _ in 0..3 {
            app.handle_key(press(KeyCode::Backspace));
        }
        for c in "134.59".chars() {
            app.handle_key(press(KeyCode::Char(c)));
        }
        assert_eq!(app.text_input().unwrap().buffer, "134.5");
        app.handle_key(press(KeyCode::Enter));
        assert!(app.text_input().is_none());
        assert_eq!(app.controller().tempo().bpm(), 134.5);

        // Esc cancels without altering tempo.
        app.handle_key(press(KeyCode::Char('b')));
        app.handle_key(press(KeyCode::Char('8')));
        app.handle_key(press(KeyCode::Char('0')));
        app.handle_key(press(KeyCode::Esc));
        assert!(app.text_input().is_none());
        assert_eq!(app.controller().tempo().bpm(), 134.5);
    }

    #[test]
    fn accent_reset_restores_grouping_defaults() {
        let mut app = visual_app();
        app.handle_key(press(KeyCode::Char('2')));
        for _ in 0..5 {
            app.handle_key(press(KeyCode::Char('j')));
        }
        assert_eq!(app.rhythm_field(), RhythmField::Accents);
        app.handle_key(press(KeyCode::Enter));
        assert_eq!(app.controller().bar().accent_at(0), Accent::Medium);
        app.handle_key(press(KeyCode::Char('r')));
        assert_eq!(app.controller().bar().accent_at(0), Accent::Strong);
    }

    #[test]
    fn theme_picker_previews_live_applies_on_enter_and_reverts_on_esc() {
        let mut app = visual_app();
        assert_eq!(app.theme().name, "default");

        // Open picker, preview gruvbox-dark, then cancel with Esc -> reverts to default.
        app.handle_key(press(KeyCode::Char('T')));
        assert!(app.theme_picker().is_some());
        app.handle_key(press(KeyCode::Char('j')));
        assert_eq!(app.theme().name, "gruvbox-dark");
        app.handle_key(press(KeyCode::Esc));
        assert!(app.theme_picker().is_none());
        assert_eq!(app.theme().name, "default");

        // Open again, move to tokyonight, confirm with Enter -> stays applied.
        app.handle_key(press(KeyCode::Char('T')));
        app.handle_key(press(KeyCode::Char('j')));
        app.handle_key(press(KeyCode::Char('j')));
        assert_eq!(app.theme().name, "tokyonight");
        app.handle_key(press(KeyCode::Enter));
        assert!(app.theme_picker().is_none());
        assert_eq!(app.theme().name, "tokyonight");
    }

    #[test]
    fn remapping_tempo_keys_preserves_pane_row_navigation() {
        use crate::config::KeySpec;
        use std::collections::BTreeMap;

        let mut overrides = BTreeMap::new();
        overrides.insert(Action::TempoUp, vec![KeySpec::parse("w").unwrap()]);
        overrides.insert(Action::TempoDown, vec![KeySpec::parse("s").unwrap()]);
        let keymap = Keymap::from_config(&overrides);
        let controller = PlaybackController::visual_only(Tempo::default(), Bar::four_four(), None);
        let mut app = App::with_options(
            controller,
            TuiOptions {
                keymap,
                ..TuiOptions::default()
            },
        );

        app.handle_key(press(KeyCode::Char('2')));
        assert_eq!(app.focused_pane(), Pane::Rhythm);
        assert_eq!(app.rhythm_field(), RhythmField::Meter);

        // j/k still navigate rows in Pane 2 even though TempoUp/Down were remapped to w/s.
        app.handle_key(press(KeyCode::Char('j')));
        assert_eq!(app.rhythm_field(), RhythmField::Grouping);
        app.handle_key(press(KeyCode::Char('k')));
        assert_eq!(app.rhythm_field(), RhythmField::Meter);

        // Remapped w/s adjust Tempo even while Pane 2 is focused.
        app.handle_key(press(KeyCode::Char('w')));
        assert_eq!(app.controller().tempo().bpm(), 121.0);
        app.handle_key(press(KeyCode::Char('s')));
        assert_eq!(app.controller().tempo().bpm(), 120.0);
    }
}
