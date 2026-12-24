use std::time::Duration;

use crate::audio::{AudioEngine, AudioError, AudioStatus, EngineConfig};
use crate::domain::{Accent, Bar, PlaybackSnapshot, Tempo, VisualClock};

const RECONNECT_INTERVAL: Duration = Duration::from_secs(1);

/// Describes how playback is currently driven and surfaced in the TUI status line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputMode {
    Audio {
        device_name: String,
        kit_name: String,
    },
    VisualOnly,
    AudioUnavailable {
        reason: String,
    },
}

enum Driver {
    Audio {
        engine: Box<AudioEngine>,
        reconnect_elapsed: Duration,
    },
    Visual(Box<VisualClock>),
}

/// Unified playback controller backing the TUI with either the real-time [`AudioEngine`]
/// or the monotonic [`VisualClock`] fallback.
pub struct PlaybackController {
    driver: Driver,
    mode: OutputMode,
    tempo: Tempo,
    bar: Bar,
    playing: bool,
    muted: bool,
}

impl PlaybackController {
    /// Opens either an audio-backed controller or a monotonic visual-only controller.
    ///
    /// When `visual_only` is `false` and the system has no usable audio output device,
    /// this automatically falls back to [`VisualClock`] with [`OutputMode::AudioUnavailable`]
    /// instead of failing. Explicit `--kit` or `--device` lookup errors still propagate.
    pub fn open(cfg: EngineConfig, visual_only: bool) -> Result<Self, AudioError> {
        let tempo = cfg.tempo;
        let bar = cfg.bar;

        if visual_only {
            return Ok(Self::visual_only(tempo, bar, None));
        }

        match AudioEngine::open(cfg) {
            Ok(engine) => Ok(Self::from_audio(engine, tempo, bar)),
            Err(
                err @ (AudioError::Kit(_)
                | AudioError::DeviceNotFound { .. }
                | AudioError::AmbiguousDevice { .. }),
            ) => Err(err),
            Err(err) => Ok(Self::visual_only(tempo, bar, Some(err.to_string()))),
        }
    }

    /// Creates a controller driven by a live [`AudioEngine`].
    pub fn from_audio(engine: AudioEngine, tempo: Tempo, bar: Bar) -> Self {
        let mode = OutputMode::Audio {
            device_name: engine.active_device_name().to_owned(),
            kit_name: engine.active_kit().display_name().to_owned(),
        };
        Self {
            driver: Driver::Audio {
                engine: Box::new(engine),
                reconnect_elapsed: RECONNECT_INTERVAL,
            },
            mode,
            tempo,
            bar,
            playing: false,
            muted: false,
        }
    }

    /// Creates a monotonic-clock visual-only controller (zero audio hardware required).
    pub fn visual_only(tempo: Tempo, bar: Bar, unavailable_reason: Option<String>) -> Self {
        let mode = match unavailable_reason {
            Some(reason) => OutputMode::AudioUnavailable { reason },
            None => OutputMode::VisualOnly,
        };
        Self {
            driver: Driver::Visual(Box::new(VisualClock::new(tempo, bar))),
            mode,
            tempo,
            bar,
            playing: false,
            muted: false,
        }
    }

    /// Advances the visual clock or polls audio disconnect recovery by `elapsed`.
    pub fn tick(&mut self, elapsed: Duration) {
        match &mut self.driver {
            Driver::Visual(clock) => clock.advance_by(elapsed),
            Driver::Audio {
                engine,
                reconnect_elapsed,
            } => {
                if engine.status() == AudioStatus::Disconnected {
                    *reconnect_elapsed = reconnect_elapsed.saturating_add(elapsed);
                    if *reconnect_elapsed >= RECONNECT_INTERVAL {
                        *reconnect_elapsed = Duration::ZERO;
                        if engine.reconnect().is_ok() {
                            self.mode = OutputMode::Audio {
                                device_name: engine.active_device_name().to_owned(),
                                kit_name: engine.active_kit().display_name().to_owned(),
                            };
                        }
                    }
                } else {
                    *reconnect_elapsed = RECONNECT_INTERVAL;
                }
            }
        }
    }

    pub fn start(&mut self) {
        self.playing = true;
        match &mut self.driver {
            Driver::Audio { engine, .. } => {
                engine.start();
            }
            Driver::Visual(clock) => clock.start(),
        }
    }

    pub fn stop(&mut self) {
        self.playing = false;
        match &mut self.driver {
            Driver::Audio { engine, .. } => {
                engine.stop();
            }
            Driver::Visual(clock) => clock.stop(),
        }
    }

    pub fn toggle_play(&mut self) {
        if self.playing {
            self.stop();
        } else {
            self.start();
        }
    }

    pub fn set_tempo(&mut self, tempo: Tempo) {
        self.tempo = tempo;
        match &mut self.driver {
            Driver::Audio { engine, .. } => {
                engine.set_tempo(tempo);
            }
            Driver::Visual(clock) => clock.set_tempo(tempo),
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if let Driver::Audio { engine, .. } = &mut self.driver {
            engine.set_muted(muted);
        }
    }

    pub fn toggle_mute(&mut self) {
        self.set_muted(!self.muted);
    }

    pub fn set_accent(&mut self, pulse_index: u8, accent: Accent) {
        self.bar.set_accent(pulse_index, accent);
        match &mut self.driver {
            Driver::Audio { engine, .. } => {
                engine.set_accent(pulse_index, accent);
            }
            Driver::Visual(clock) => clock.set_accent(pulse_index, accent),
        }
    }

    pub fn change_bar(&mut self, bar: Bar, tempo: Option<Tempo>) {
        self.bar = bar;
        if let Some(t) = tempo {
            self.tempo = t;
        }
        match &mut self.driver {
            Driver::Audio { engine, .. } => {
                engine.change_bar(bar, tempo);
            }
            Driver::Visual(clock) => clock.change_bar(bar, tempo),
        }
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        match &self.driver {
            Driver::Audio { engine, .. } => engine.snapshot(),
            Driver::Visual(clock) => clock.snapshot(),
        }
    }

    pub const fn tempo(&self) -> Tempo {
        self.tempo
    }

    pub const fn bar(&self) -> &Bar {
        &self.bar
    }

    pub const fn is_playing(&self) -> bool {
        self.playing
    }

    pub const fn is_muted(&self) -> bool {
        self.muted
    }

    pub const fn output_mode(&self) -> &OutputMode {
        &self.mode
    }

    pub fn is_disconnected(&self) -> bool {
        match &self.driver {
            Driver::Audio { engine, .. } => engine.status() == AudioStatus::Disconnected,
            Driver::Visual(_) => false,
        }
    }
}
