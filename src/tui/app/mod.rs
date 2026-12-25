mod input;
mod rhythm;
mod setlist;
mod sound;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::time::Duration;

use crate::config::{SetlistFileInfo, ViewMode, builtin_themes};
use crate::domain::{PlaybackSnapshot, Preset, Setlist, TapTempo};
use crate::tui::backend::PlaybackController;
use crate::tui::keymap::Keymap;
use crate::tui::theme::Theme;

/// Numbered panes in **Rehearsal View**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    /// `[1]` Visual Metronome (largest prominent pane).
    Metronome,
    /// `[2]` Live Rhythm & Accents editor.
    Rhythm,
    /// `[3]` Setlist & Presets browser/editor.
    Setlist,
    /// `[4]` Sound Kit & Mix panel.
    Sound,
}

impl Pane {
    pub const ALL: [Self; 4] = [Self::Metronome, Self::Rhythm, Self::Setlist, Self::Sound];

    pub const fn number(self) -> u8 {
        match self {
            Self::Metronome => 1,
            Self::Rhythm => 2,
            Self::Setlist => 3,
            Self::Sound => 4,
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Metronome => "Metronome",
            Self::Rhythm => "Rhythm & Accents",
            Self::Setlist => "Setlist & Presets",
            Self::Sound => "Sound Kit & Mix",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Metronome => Self::Rhythm,
            Self::Rhythm => Self::Setlist,
            Self::Setlist => Self::Sound,
            Self::Sound => Self::Metronome,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Metronome => Self::Sound,
            Self::Rhythm => Self::Metronome,
            Self::Setlist => Self::Rhythm,
            Self::Sound => Self::Setlist,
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

    pub(super) fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub(super) fn prev(self) -> Self {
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

    pub(super) fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub(super) fn prev(self) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Backing source for the currently loaded list in Pane `[3] Setlist & Presets`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetlistSource {
    /// Global Presets (`~/.config/takt/presets.yaml`).
    GlobalPresets { path: Option<PathBuf> },
    /// Standalone external YAML Setlist file anywhere on disk.
    ExternalFile { path: PathBuf },
}

/// Bundled Setlist & Presets state passed from startup into the TUI.
#[derive(Debug, Clone)]
pub struct SetlistSession {
    pub global_presets: Vec<Preset>,
    pub discovered_setlists: Vec<SetlistFileInfo>,
    pub active_setlist: Setlist,
    pub active_source: SetlistSource,
    pub active_preset_index: Option<usize>,
}

impl Default for SetlistSession {
    fn default() -> Self {
        Self {
            global_presets: Vec::new(),
            discovered_setlists: Vec::new(),
            active_setlist: Setlist::new("Global Presets", Vec::new()),
            active_source: SetlistSource::GlobalPresets { path: None },
            active_preset_index: None,
        }
    }
}

/// Kind of inline text/numeric input modal currently open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    Tempo,
    Meter,
    Grouping,
    PresetName,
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

/// Live Color Theme picker overlay state (`T` by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePickerState {
    pub selected: usize,
    pub previous: usize,
}

/// Startup configuration passed into the TUI from `config.toml`, YAML Setlists, and CLI flags.
#[derive(Debug, Clone)]
pub struct TuiOptions {
    pub themes: Vec<Theme>,
    pub active_theme_index: usize,
    pub keymap: Keymap,
    pub show_pendulum: bool,
    pub view_mode: ViewMode,
    pub setlist: SetlistSession,
    pub config_dir: Option<PathBuf>,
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
            view_mode: ViewMode::Rehearsal,
            setlist: SetlistSession::default(),
            config_dir: None,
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
    view_mode: ViewMode,
    focused_pane: Pane,
    rhythm_field: RhythmField,
    accent_cursor: u8,
    sound_field: SoundField,
    setlist: SetlistSession,
    pending_preset_index: Option<usize>,
    setlist_cursor: usize,
    setlist_dirty: bool,
    config_dir: Option<PathBuf>,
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
        let setlist_cursor = options
            .setlist
            .active_preset_index
            .unwrap_or(0)
            .min(options.setlist.active_setlist.len().saturating_sub(1));

        Self {
            controller,
            themes: options.themes,
            active_theme_index,
            keymap: options.keymap,
            tap_tempo: TapTempo::new(),
            elapsed: Duration::ZERO,
            view_mode: options.view_mode,
            focused_pane: Pane::Metronome,
            rhythm_field: RhythmField::Meter,
            accent_cursor: 0,
            sound_field: SoundField::SoundKit,
            setlist: options.setlist,
            pending_preset_index: None,
            setlist_cursor,
            setlist_dirty: false,
            config_dir: options.config_dir,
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
        if self.controller.tick(dt)
            && let Some(idx) = self.pending_preset_index.take()
        {
            self.setlist.active_preset_index = Some(idx);
        }
        self.clamp_accent_cursor();
    }

    pub(super) fn adjust_tempo(&mut self, delta_bpm: f64) {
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

    pub const fn view_mode(&self) -> ViewMode {
        self.view_mode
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

    pub fn active_setlist(&self) -> &Setlist {
        &self.setlist.active_setlist
    }

    pub fn discovered_setlists(&self) -> &[SetlistFileInfo] {
        &self.setlist.discovered_setlists
    }

    pub const fn active_preset_index(&self) -> Option<usize> {
        self.setlist.active_preset_index
    }

    pub const fn pending_preset_index(&self) -> Option<usize> {
        self.pending_preset_index
    }

    pub const fn setlist_cursor(&self) -> usize {
        self.setlist_cursor
    }

    pub const fn is_setlist_dirty(&self) -> bool {
        self.setlist_dirty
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
