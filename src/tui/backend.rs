use std::path::PathBuf;
use std::time::Duration;

use crate::audio::{
    AudioEngine, AudioError, AudioStatus, EngineConfig, KitInfo, MixVolumes, list_kits,
};
use crate::domain::{Accent, Bar, PlaybackSnapshot, Preset, PresetMix, Tempo, VisualClock};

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

#[derive(Debug, Clone)]
struct PendingChange {
    bar: Bar,
    tempo: Option<Tempo>,
    preset_name: Option<String>,
    kit: Option<String>,
    mix: Option<MixVolumes>,
    queued_bar_index: u64,
    seen_pending: bool,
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
///
/// Tracks `active_bar` (currently sounding) separately from `pending` (queued for the next
/// Bar boundary while playing) so UI visuals, Rhythm edits, and Preset switches stay
/// consistent with the scheduler's mid-Bar edit semantics.
pub struct PlaybackController {
    driver: Driver,
    mode: OutputMode,
    tempo: Tempo,
    active_bar: Bar,
    pending: Option<PendingChange>,
    playing: bool,
    muted: bool,
    mix: MixVolumes,
    kit_id: String,
    available_kits: Vec<KitInfo>,
    device_query: Option<String>,
    config_dir: Option<PathBuf>,
    last_promotion_error: Option<String>,
}

impl PlaybackController {
    /// Opens either an audio-backed controller or a monotonic visual-only controller.
    ///
    /// When `visual_only` is `false` and the system has no usable audio output device,
    /// this automatically falls back to [`VisualClock`] with [`OutputMode::AudioUnavailable`]
    /// instead of failing. Explicit `--kit` or `--device` lookup errors still propagate.
    pub fn open(cfg: EngineConfig, visual_only: bool) -> Result<Self, AudioError> {
        let available_kits = list_kits(cfg.config_dir.as_deref());

        if visual_only {
            return Ok(Self::visual_from_config(cfg, available_kits, None));
        }

        let fallback_cfg = cfg.clone();
        match AudioEngine::open(cfg) {
            Ok(engine) => Ok(Self {
                mode: OutputMode::Audio {
                    device_name: engine.active_device_name().to_owned(),
                    kit_name: engine.active_kit().display_name().to_owned(),
                },
                kit_id: engine.active_kit().id().to_owned(),
                driver: Driver::Audio {
                    engine: Box::new(engine),
                    reconnect_elapsed: RECONNECT_INTERVAL,
                },
                tempo: fallback_cfg.tempo,
                active_bar: fallback_cfg.bar,
                pending: None,
                playing: false,
                muted: false,
                mix: fallback_cfg.mix.clamped(),
                available_kits,
                device_query: fallback_cfg.device_name,
                config_dir: fallback_cfg.config_dir,
                last_promotion_error: None,
            }),
            Err(
                err @ (AudioError::Kit(_)
                | AudioError::DeviceNotFound { .. }
                | AudioError::AmbiguousDevice { .. }),
            ) => Err(err),
            Err(err) => Ok(Self::visual_from_config(
                fallback_cfg,
                available_kits,
                Some(err.to_string()),
            )),
        }
    }

    /// Creates a monotonic-clock visual-only controller (zero audio hardware required).
    pub fn visual_only(tempo: Tempo, bar: Bar, unavailable_reason: Option<String>) -> Self {
        Self::visual_from_config(
            EngineConfig::new(tempo, bar),
            list_kits(None),
            unavailable_reason,
        )
    }

    fn visual_from_config(
        cfg: EngineConfig,
        available_kits: Vec<KitInfo>,
        unavailable_reason: Option<String>,
    ) -> Self {
        let mode = match unavailable_reason {
            Some(reason) => OutputMode::AudioUnavailable { reason },
            None => OutputMode::VisualOnly,
        };
        Self {
            driver: Driver::Visual(Box::new(VisualClock::new(cfg.tempo, cfg.bar))),
            mode,
            tempo: cfg.tempo,
            active_bar: cfg.bar,
            pending: None,
            playing: false,
            muted: false,
            mix: cfg.mix.clamped(),
            kit_id: cfg.kit_name,
            available_kits,
            device_query: cfg.device_name,
            config_dir: cfg.config_dir,
            last_promotion_error: None,
        }
    }

    /// Advances the visual clock or polls audio disconnect recovery, and reconciles any
    /// queued next-Bar change once the Bar boundary has been crossed.
    ///
    /// Returns `true` if a pending Bar/Preset change was just promoted on this tick.
    pub fn tick(&mut self, elapsed: Duration) -> bool {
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

        self.reconcile_pending()
    }

    fn reconcile_pending(&mut self) -> bool {
        let Some(mut pending) = self.pending.take() else {
            return false;
        };
        if !self.playing {
            self.promote_pending(pending);
            return true;
        }
        let snap = self.snapshot();
        if snap.change_pending {
            pending.seen_pending = true;
            self.pending = Some(pending);
            return false;
        }
        if pending.seen_pending || snap.bar_index > pending.queued_bar_index {
            self.promote_pending(pending);
            return true;
        }
        self.pending = Some(pending);
        false
    }

    fn promote_pending(&mut self, pending: PendingChange) {
        self.active_bar = pending.bar;
        if let Some(tempo) = pending.tempo {
            self.tempo = tempo;
        }
        if let Some(mix) = pending.mix {
            self.set_mix(mix);
        }
        if let Some(kit_id) = pending.kit.as_deref()
            && !kit_id.eq_ignore_ascii_case(&self.kit_id)
            && let Err(err) = self.select_kit(kit_id)
        {
            self.last_promotion_error = Some(err);
        }
    }

    pub fn take_promotion_error(&mut self) -> Option<String> {
        self.last_promotion_error.take()
    }

    pub fn start(&mut self) {
        if let Some(pending) = self.pending.take() {
            self.promote_pending(pending);
        }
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
        if let Some(pending) = self.pending.take() {
            self.promote_pending(pending);
        }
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

    /// Updates a single pulse's [`Accent`] immediately when no structural Bar change is pending.
    pub fn set_accent(&mut self, pulse_index: u8, accent: Accent) {
        if let Some(mut pending) = self.pending.take() {
            pending.bar.set_accent(pulse_index, accent);
            let same_len = pending.bar.pulse_count() == self.active_bar.pulse_count();
            if same_len {
                self.active_bar.set_accent(pulse_index, accent);
            }
            let bar = pending.bar;
            let tempo = pending.tempo;
            self.pending = Some(pending);
            match &mut self.driver {
                Driver::Audio { engine, .. } => {
                    if same_len {
                        engine.set_accent(pulse_index, accent);
                    }
                    engine.change_bar(bar, tempo);
                }
                Driver::Visual(clock) => {
                    if same_len {
                        clock.set_accent(pulse_index, accent);
                    }
                    clock.change_bar(bar, tempo);
                }
            }
            return;
        }

        self.active_bar.set_accent(pulse_index, accent);
        match &mut self.driver {
            Driver::Audio { engine, .. } => {
                engine.set_accent(pulse_index, accent);
            }
            Driver::Visual(clock) => clock.set_accent(pulse_index, accent),
        }
    }

    /// Applies a structural [`Bar`] edit: immediate when stopped, queued for the next Bar
    /// boundary while playing (last write wins).
    pub fn change_bar(&mut self, bar: Bar) {
        let preserved_tempo = self.pending.as_ref().and_then(|p| p.tempo);
        let preserved_kit = self.pending.as_ref().and_then(|p| p.kit.clone());
        let preserved_mix = self.pending.as_ref().and_then(|p| p.mix);

        if !self.playing {
            self.active_bar = bar;
            self.pending = None;
        } else {
            let queued_bar_index = self.snapshot().bar_index;
            self.pending = Some(PendingChange {
                bar,
                tempo: preserved_tempo,
                preset_name: None,
                kit: preserved_kit,
                mix: preserved_mix,
                queued_bar_index,
                seen_pending: false,
            });
        }

        match &mut self.driver {
            Driver::Audio { engine, .. } => {
                engine.change_bar(bar, preserved_tempo);
            }
            Driver::Visual(clock) => {
                clock.change_bar(bar, preserved_tempo);
                if let Some(pending) = &mut self.pending {
                    pending.seen_pending = clock.snapshot().change_pending;
                }
            }
        }
    }

    /// Loads a [`Preset`]: applies immediately when stopped, or queues the entire transition
    /// (Bar, Tempo, Sound Kit, and mix balance) for the next Bar boundary while playing
    /// (last write wins).
    pub fn apply_preset(&mut self, preset: &Preset) -> Result<(), String> {
        let target_mix = MixVolumes {
            master: preset.mix.master,
            beat: preset.mix.beat,
            subdivision: preset.mix.subdivision,
        }
        .clamped();

        if !self.playing {
            self.active_bar = preset.bar;
            self.tempo = preset.tempo;
            self.pending = None;
            match &mut self.driver {
                Driver::Audio { engine, .. } => {
                    engine.change_bar(preset.bar, Some(preset.tempo));
                }
                Driver::Visual(clock) => {
                    clock.change_bar(preset.bar, Some(preset.tempo));
                }
            }
            self.set_mix(target_mix);
            if let Some(kit_id) = preset.kit.as_deref()
                && !kit_id.eq_ignore_ascii_case(&self.kit_id)
            {
                self.select_kit(kit_id)?;
            }
            return Ok(());
        }

        let queued_bar_index = self.snapshot().bar_index;
        self.pending = Some(PendingChange {
            bar: preset.bar,
            tempo: Some(preset.tempo),
            preset_name: Some(preset.name.clone()),
            kit: preset.kit.clone(),
            mix: Some(target_mix),
            queued_bar_index,
            seen_pending: false,
        });

        match &mut self.driver {
            Driver::Audio { engine, .. } => {
                engine.change_bar(preset.bar, Some(preset.tempo));
            }
            Driver::Visual(clock) => {
                clock.change_bar(preset.bar, Some(preset.tempo));
                if let Some(pending) = &mut self.pending {
                    pending.seen_pending = clock.snapshot().change_pending;
                }
            }
        }
        Ok(())
    }

    /// Captures the current metronome parameters as a [`Preset`] in memory.
    pub fn snapshot_as_preset(&self, name: impl Into<String>) -> Preset {
        let tempo = self.pending_tempo().unwrap_or(self.tempo);
        let bar = *self.edited_bar();
        let mix = self
            .pending
            .as_ref()
            .and_then(|p| p.mix)
            .unwrap_or(self.mix);
        let kit = self
            .pending
            .as_ref()
            .and_then(|p| p.kit.clone())
            .unwrap_or_else(|| self.kit_id.clone());
        Preset {
            name: name.into(),
            tempo,
            bar,
            kit: Some(kit),
            mix: PresetMix {
                master: mix.master,
                beat: mix.beat,
                subdivision: mix.subdivision,
            }
            .clamped(),
        }
    }

    /// Switches the active **Sound Kit** live (built-in or custom).
    pub fn select_kit(&mut self, kit_id: &str) -> Result<(), String> {
        match &mut self.driver {
            Driver::Audio { engine, .. } => {
                engine
                    .load_and_set_kit(kit_id)
                    .map_err(|err| err.to_string())?;
                self.kit_id = engine.active_kit().id().to_owned();
                self.mode = OutputMode::Audio {
                    device_name: engine.active_device_name().to_owned(),
                    kit_name: engine.active_kit().display_name().to_owned(),
                };
                Ok(())
            }
            Driver::Visual(_) => {
                if let Some(info) = self
                    .available_kits
                    .iter()
                    .find(|k| k.id.eq_ignore_ascii_case(kit_id))
                {
                    self.kit_id = info.id.clone();
                    Ok(())
                } else {
                    Err(format!("unknown sound kit '{kit_id}'"))
                }
            }
        }
    }

    /// Cycles to the next (`delta > 0`) or previous (`delta < 0`) discovered **Sound Kit**.
    pub fn cycle_kit(&mut self, delta: isize) -> Result<String, String> {
        if self.available_kits.is_empty() {
            return Err("no sound kits available".to_owned());
        }
        let len = self.available_kits.len() as isize;
        let current = self
            .available_kits
            .iter()
            .position(|k| k.id.eq_ignore_ascii_case(&self.kit_id))
            .unwrap_or(0) as isize;
        let next = (current + delta).rem_euclid(len) as usize;
        let next_id = self.available_kits[next].id.clone();
        let next_name = self.available_kits[next].display_name.clone();
        self.select_kit(&next_id)?;
        Ok(next_name)
    }

    fn set_mix(&mut self, mix: MixVolumes) {
        let clamped = mix.clamped();
        self.set_master_gain(clamped.master);
        self.set_beat_gain(clamped.beat);
        self.set_subdivision_gain(clamped.subdivision);
    }

    pub fn set_master_gain(&mut self, gain: f32) {
        self.mix.master = gain.clamp(MixVolumes::MIN_GAIN, MixVolumes::MAX_GAIN);
        if let Driver::Audio { engine, .. } = &mut self.driver {
            engine.set_master_gain(self.mix.master);
        }
    }

    pub fn set_beat_gain(&mut self, gain: f32) {
        self.mix.beat = gain.clamp(MixVolumes::MIN_GAIN, MixVolumes::MAX_GAIN);
        if let Driver::Audio { engine, .. } = &mut self.driver {
            engine.set_beat_gain(self.mix.beat);
        }
    }

    pub fn set_subdivision_gain(&mut self, gain: f32) {
        self.mix.subdivision = gain.clamp(MixVolumes::MIN_GAIN, MixVolumes::MAX_GAIN);
        if let Driver::Audio { engine, .. } = &mut self.driver {
            engine.set_subdivision_gain(self.mix.subdivision);
        }
    }

    /// Manually triggers an audio output reconnect (or attempts to attach an audio device
    /// when currently running in automatic `AudioUnavailable` fallback).
    pub fn manual_reconnect(&mut self) -> Result<String, String> {
        match &mut self.driver {
            Driver::Audio {
                engine,
                reconnect_elapsed,
            } => {
                *reconnect_elapsed = Duration::ZERO;
                engine.reconnect().map_err(|err| err.to_string())?;
                let device = engine.active_device_name().to_owned();
                let kit = engine.active_kit().display_name().to_owned();
                self.mode = OutputMode::Audio {
                    device_name: device.clone(),
                    kit_name: kit,
                };
                Ok(format!("Connected to {device}"))
            }
            Driver::Visual(_) => match &self.mode {
                OutputMode::VisualOnly => Err("Audio disabled (--visual-only)".to_owned()),
                OutputMode::AudioUnavailable { .. } => {
                    let cfg = EngineConfig {
                        device_name: self.device_query.clone(),
                        kit_name: self.kit_id.clone(),
                        config_dir: self.config_dir.clone(),
                        tempo: self.tempo,
                        bar: *self.edited_bar(),
                        mix: self.mix,
                    };
                    let mut engine = AudioEngine::open(cfg).map_err(|err| err.to_string())?;
                    if self.muted {
                        engine.set_muted(true);
                    }
                    if self.playing {
                        engine.start();
                    }
                    let device = engine.active_device_name().to_owned();
                    let kit = engine.active_kit().display_name().to_owned();
                    self.active_bar = *self.edited_bar();
                    self.pending = None;
                    self.mode = OutputMode::Audio {
                        device_name: device.clone(),
                        kit_name: kit,
                    };
                    self.driver = Driver::Audio {
                        engine: Box::new(engine),
                        reconnect_elapsed: RECONNECT_INTERVAL,
                    };
                    Ok(format!("Connected to {device}"))
                }
                OutputMode::Audio { .. } => Ok("Audio connected".to_owned()),
            },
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

    /// The [`Bar`] currently sounding (matches the active playback phase).
    pub const fn bar(&self) -> &Bar {
        &self.active_bar
    }

    /// The [`Bar`] being edited: the pending next-Bar structure if one is queued, otherwise active.
    pub fn edited_bar(&self) -> &Bar {
        self.pending
            .as_ref()
            .map(|p| &p.bar)
            .unwrap_or(&self.active_bar)
    }

    /// Returns the queued next-Bar structure if a structural change is waiting for the downbeat.
    pub fn pending_bar(&self) -> Option<&Bar> {
        self.pending.as_ref().map(|p| &p.bar)
    }

    pub fn pending_tempo(&self) -> Option<Tempo> {
        self.pending.as_ref().and_then(|p| p.tempo)
    }

    pub fn pending_preset_name(&self) -> Option<&str> {
        self.pending.as_ref().and_then(|p| p.preset_name.as_deref())
    }

    pub fn is_change_pending(&self) -> bool {
        self.pending.is_some() || self.snapshot().change_pending
    }

    pub const fn is_playing(&self) -> bool {
        self.playing
    }

    pub const fn is_muted(&self) -> bool {
        self.muted
    }

    pub const fn mix(&self) -> MixVolumes {
        self.mix
    }

    pub fn active_kit_id(&self) -> &str {
        &self.kit_id
    }

    pub fn active_kit_display_name(&self) -> &str {
        if let OutputMode::Audio { kit_name, .. } = &self.mode {
            return kit_name;
        }
        self.available_kits
            .iter()
            .find(|k| k.id.eq_ignore_ascii_case(&self.kit_id))
            .map(|k| k.display_name.as_str())
            .unwrap_or(&self.kit_id)
    }

    pub fn available_kits(&self) -> &[KitInfo] {
        &self.available_kits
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_change_while_playing_queues_pending_until_boundary_then_promotes() {
        let mut ctrl = PlaybackController::visual_only(Tempo::default(), Bar::four_four(), None);
        ctrl.start();
        ctrl.tick(Duration::from_millis(500));

        let seven_eight = Bar::new("7/8".parse().unwrap());
        ctrl.change_bar(seven_eight);
        assert!(ctrl.is_change_pending());
        assert_eq!(ctrl.bar().meter().to_string(), "4/4");
        assert_eq!(ctrl.edited_bar().meter().to_string(), "7/8");

        let five_four = Bar::new("5/4".parse().unwrap());
        ctrl.change_bar(five_four);
        assert_eq!(ctrl.edited_bar().meter().to_string(), "5/4");
        assert_eq!(ctrl.bar().meter().to_string(), "4/4");

        ctrl.tick(Duration::from_millis(1_600));
        assert!(!ctrl.is_change_pending());
        assert_eq!(ctrl.bar().meter().to_string(), "5/4");
        assert_eq!(ctrl.pending_bar(), None);
    }

    #[test]
    fn preset_switch_queues_bar_tempo_kit_and_mix_to_next_bar_boundary() {
        let mut ctrl = PlaybackController::visual_only(Tempo::default(), Bar::four_four(), None);
        ctrl.start();
        ctrl.tick(Duration::from_millis(400));

        let mut next = Preset::new(
            "Balkan",
            Tempo::new(150.0).unwrap(),
            Bar::new("7/8".parse().unwrap()),
        );
        next.kit = Some("percussion".to_owned());
        next.mix.subdivision = 0.6;

        ctrl.apply_preset(&next).unwrap();
        assert!(ctrl.is_change_pending());
        assert_eq!(ctrl.pending_preset_name(), Some("Balkan"));
        assert_eq!(ctrl.tempo().bpm(), 120.0);
        assert_eq!(ctrl.bar().meter().to_string(), "4/4");
        assert_eq!(ctrl.active_kit_id(), "woodblock");

        // Cross the 4/4 Bar boundary at 2000 ms.
        let promoted = ctrl.tick(Duration::from_millis(1_700));
        assert!(promoted);
        assert!(!ctrl.is_change_pending());
        assert_eq!(ctrl.tempo().bpm(), 150.0);
        assert_eq!(ctrl.bar().meter().to_string(), "7/8");
        assert_eq!(ctrl.active_kit_id(), "percussion");
        assert!((ctrl.mix().subdivision - 0.6).abs() < 1e-6);
    }

    #[test]
    fn accent_toggle_applies_immediately_mid_bar_without_queuing() {
        let mut ctrl = PlaybackController::visual_only(Tempo::default(), Bar::four_four(), None);
        ctrl.start();
        ctrl.tick(Duration::from_millis(200));

        ctrl.set_accent(2, Accent::Mute);
        assert!(!ctrl.is_change_pending());
        assert_eq!(ctrl.bar().accent_at(2), Accent::Mute);
    }

    #[test]
    fn kit_cycling_and_mix_volume_clamping_work_in_visual_mode() {
        let mut ctrl = PlaybackController::visual_only(Tempo::default(), Bar::four_four(), None);
        assert_eq!(ctrl.active_kit_id(), "woodblock");

        let next = ctrl.cycle_kit(1).unwrap();
        assert_eq!(next, "Mechanical");
        assert_eq!(ctrl.active_kit_id(), "mechanical");

        ctrl.set_master_gain(2.5);
        ctrl.set_beat_gain(-0.2);
        ctrl.set_subdivision_gain(0.65);
        assert_eq!(ctrl.mix().master, MixVolumes::MAX_GAIN);
        assert_eq!(ctrl.mix().beat, MixVolumes::MIN_GAIN);
        assert!((ctrl.mix().subdivision - 0.65).abs() < 1e-6);
    }
}
