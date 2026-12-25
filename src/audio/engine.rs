use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering, fence};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rtrb::{Consumer, Producer, RingBuffer};
use thiserror::Error;

use crate::audio::dsp::BuiltinKit;
use crate::audio::kit::{KitError, SampleKitData, SoundKit, load_kit};
use crate::audio::mixer::{MixVolumes, VoicePool};
use crate::domain::{Accent, Bar, PlaybackSnapshot, ScheduledPulse, Scheduler, Tempo};

const COMMAND_QUEUE_CAPACITY: usize = 64;
const RENDER_CHUNK_FRAMES: usize = 128;
const LOW_RATE_CHUNK_FRAMES: usize = 16;
const MAX_CHUNK_EVENTS: usize = 64;

/// Commands sent from the control/UI thread to the real-time audio callback.
///
/// Pushing or popping commands never allocates on the audio thread. `ChangeBar`
/// stores `Bar` inline (rather than `Box<Bar>`) so popping/dropping commands in
/// the audio callback never frees heap memory. For custom [`SoundKit::Custom`]
/// values, [`AudioEngine`] retains a reference on the control thread so the audio
/// callback never drops the final `Arc`.
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum AudioCommand {
    Start,
    Stop,
    /// Applies immediately, preserving the phase within the current [`Bar`].
    SetTempo(Tempo),
    SetMuted(bool),
    /// Applies immediately to one base pulse of the current [`Bar`].
    SetAccent {
        pulse_index: u8,
        accent: Accent,
    },
    /// Replaces the [`Bar`] structure (and optionally **Tempo**, **Sound Kit**, and mix balance
    /// for a **Preset** switch). Immediate when stopped; queued for the next Bar boundary while
    /// playing (last write wins).
    ChangeBar {
        bar: Bar,
        tempo: Option<Tempo>,
        kit: Option<SoundKit>,
        mix: Option<MixVolumes>,
        generation: u64,
    },
    /// Swaps the active **Sound Kit** immediately for subsequent pulses.
    SetKit(SoundKit),
    SetMasterGain(f32),
    SetBeatGain(f32),
    SetSubdivisionGain(f32),
}

/// Connection health of the active audio output stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioStatus {
    Connected,
    Disconnected,
}

/// Summary of an available OS audio output device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

/// Startup parameters for opening an [`AudioEngine`].
#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub device_name: Option<String>,
    pub kit_name: String,
    pub config_dir: Option<PathBuf>,
    pub tempo: Tempo,
    pub bar: Bar,
    pub mix: MixVolumes,
}

impl EngineConfig {
    pub fn new(tempo: Tempo, bar: Bar) -> Self {
        Self {
            device_name: None,
            kit_name: BuiltinKit::default().id().to_owned(),
            config_dir: None,
            tempo,
            bar,
            mix: MixVolumes::default(),
        }
    }
}

/// Errors produced while listing devices, loading kits, or opening the audio output stream.
#[derive(Debug, Error)]
pub enum AudioError {
    #[error("no default audio output device available")]
    NoDefaultOutputDevice,

    #[error("failed to enumerate audio output devices: {0}")]
    ListDevices(#[from] cpal::DevicesError),

    #[error("audio output device '{query}' not found (available: {available})")]
    DeviceNotFound { query: String, available: String },

    #[error("audio output device '{query}' matches multiple devices: {matches}")]
    AmbiguousDevice { query: String, matches: String },

    #[error("failed to query default audio output configuration: {0}")]
    DefaultConfig(#[from] cpal::DefaultStreamConfigError),

    #[error("unsupported audio sample format: {0:?}")]
    UnsupportedSampleFormat(cpal::SampleFormat),

    #[error("audio output device reported an invalid sample rate of 0 Hz")]
    InvalidSampleRate,

    #[error("failed to build audio output stream: {0}")]
    BuildStream(#[from] cpal::BuildStreamError),

    #[error("failed to start audio output stream: {0}")]
    PlayStream(#[from] cpal::PlayStreamError),

    #[error(transparent)]
    Kit(#[from] KitError),
}

/// Lists all available audio output devices on the system, marking the default device.
pub fn list_output_devices() -> Result<Vec<OutputDeviceInfo>, AudioError> {
    let host = cpal::default_host();
    let default_name = host.default_output_device().and_then(|dev| dev.name().ok());

    let mut devices = Vec::new();
    for dev in host.output_devices()? {
        if let Ok(name) = dev.name() {
            let is_default = default_name.as_deref() == Some(name.as_str());
            devices.push(OutputDeviceInfo { name, is_default });
        }
    }
    Ok(devices)
}

/// Lock-free atomic state published by the audio callback for UI/control observers.
///
/// Uses a single-writer wait-free seqlock (`seq`) so multi-field [`PlaybackSnapshot`] reads
/// never observe torn cross-field combinations across a Bar boundary.
///
/// # Concurrency invariant
/// [`Self::store_state`] MUST only be called from a single writer thread (the audio callback
/// thread); concurrent writers would corrupt `seq` parity.
#[derive(Debug, Default)]
pub struct AtomicPlaybackState {
    seq: AtomicU64,
    playing: AtomicBool,
    bar_index: AtomicU64,
    pulse_index: AtomicU8,
    bar_phase_bits: AtomicU64,
    pulse_phase_bits: AtomicU64,
    change_pending: AtomicBool,
    applied_generation: AtomicU64,
    stream_errored: AtomicBool,
}

impl AtomicPlaybackState {
    pub fn store_state(&self, snap: PlaybackSnapshot, applied_generation: u64) {
        let seq = self.seq.load(Ordering::Relaxed);
        self.seq.store(seq.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        self.playing.store(snap.playing, Ordering::Relaxed);
        self.bar_index.store(snap.bar_index, Ordering::Relaxed);
        self.pulse_index.store(snap.pulse_index, Ordering::Relaxed);
        self.bar_phase_bits
            .store(snap.bar_phase.to_bits(), Ordering::Relaxed);
        self.pulse_phase_bits
            .store(snap.pulse_phase.to_bits(), Ordering::Relaxed);
        self.change_pending
            .store(snap.change_pending, Ordering::Relaxed);
        self.applied_generation
            .store(applied_generation, Ordering::Relaxed);
        self.seq.store(seq.wrapping_add(2), Ordering::Release);
    }

    pub fn load_state(&self) -> (PlaybackSnapshot, u64) {
        loop {
            let seq1 = self.seq.load(Ordering::Acquire);
            if seq1 & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let snap = PlaybackSnapshot {
                playing: self.playing.load(Ordering::Relaxed),
                bar_index: self.bar_index.load(Ordering::Relaxed),
                pulse_index: self.pulse_index.load(Ordering::Relaxed),
                bar_phase: f64::from_bits(self.bar_phase_bits.load(Ordering::Relaxed)),
                pulse_phase: f64::from_bits(self.pulse_phase_bits.load(Ordering::Relaxed)),
                change_pending: self.change_pending.load(Ordering::Relaxed),
            };
            let applied_generation = self.applied_generation.load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            let seq2 = self.seq.load(Ordering::Relaxed);
            if seq1 == seq2 {
                return (snap, applied_generation);
            }
            std::hint::spin_loop();
        }
    }

    pub fn load_snapshot(&self) -> PlaybackSnapshot {
        self.load_state().0
    }

    pub fn applied_generation(&self) -> u64 {
        self.load_state().1
    }

    pub fn mark_stream_error(&self) {
        self.stream_errored.store(true, Ordering::Release);
    }

    pub fn has_stream_error(&self) -> bool {
        self.stream_errored.load(Ordering::Acquire)
    }
}

/// Initial playback settings used to construct an [`AudioProcessor`].
#[derive(Debug, Clone)]
pub struct AudioProcessorConfig {
    pub sample_rate: u32,
    pub tempo: Tempo,
    pub bar: Bar,
    pub kit: SoundKit,
    pub mix: MixVolumes,
    pub muted: bool,
}

/// Real-time audio processor executed strictly inside the audio callback thread.
///
/// Owns the master sample-clock [`Scheduler`], the pre-allocated [`VoicePool`], and
/// the consumer end of the lock-free [`AudioCommand`] ring buffer.
pub struct AudioProcessor {
    scheduler: Scheduler,
    mixer: VoicePool,
    pending_kit: Option<SoundKit>,
    pending_mix: Option<MixVolumes>,
    pending_generation: u64,
    applied_generation: u64,
    commands: Consumer<AudioCommand>,
    state: Arc<AtomicPlaybackState>,
}

impl AudioProcessor {
    pub fn new(
        sample_rate: u32,
        tempo: Tempo,
        bar: Bar,
        commands: Consumer<AudioCommand>,
        state: Arc<AtomicPlaybackState>,
    ) -> Self {
        Self::from_config(
            AudioProcessorConfig {
                sample_rate,
                tempo,
                bar,
                kit: SoundKit::default(),
                mix: MixVolumes::default(),
                muted: false,
            },
            commands,
            state,
        )
    }

    pub fn from_config(
        cfg: AudioProcessorConfig,
        commands: Consumer<AudioCommand>,
        state: Arc<AtomicPlaybackState>,
    ) -> Self {
        let mut mixer = VoicePool::with_kit_and_mix(cfg.sample_rate, cfg.kit, cfg.mix);
        if cfg.muted {
            mixer.set_muted(true);
        }
        Self {
            scheduler: Scheduler::new(cfg.sample_rate, cfg.tempo, cfg.bar),
            mixer,
            pending_kit: None,
            pending_mix: None,
            pending_generation: 0,
            applied_generation: 0,
            commands,
            state,
        }
    }

    fn apply_pending_audio(&mut self) {
        if let Some(kit) = self.pending_kit.take() {
            self.mixer.set_kit(kit);
        }
        if let Some(mix) = self.pending_mix.take() {
            self.mixer.set_master_gain(mix.master);
            self.mixer.set_beat_gain(mix.beat);
            self.mixer.set_subdivision_gain(mix.subdivision);
        }
        self.applied_generation = self.applied_generation.max(self.pending_generation);
    }

    fn drain_commands(&mut self) {
        while let Ok(cmd) = self.commands.pop() {
            match cmd {
                AudioCommand::Start => {
                    self.apply_pending_audio();
                    self.scheduler.start();
                }
                AudioCommand::Stop => {
                    self.apply_pending_audio();
                    self.scheduler.stop();
                }
                AudioCommand::SetTempo(tempo) => self.scheduler.set_tempo(tempo),
                AudioCommand::SetMuted(muted) => self.mixer.set_muted(muted),
                AudioCommand::SetAccent {
                    pulse_index,
                    accent,
                } => self.scheduler.set_accent(pulse_index, accent),
                AudioCommand::ChangeBar {
                    bar,
                    tempo,
                    kit,
                    mix,
                    generation,
                } => {
                    self.scheduler.change_bar(bar, tempo);
                    self.pending_kit = kit;
                    self.pending_mix = mix;
                    self.pending_generation = generation;
                    if !self.scheduler.is_playing() {
                        self.apply_pending_audio();
                    }
                }
                AudioCommand::SetKit(kit) => self.mixer.set_kit(kit),
                AudioCommand::SetMasterGain(gain) => self.mixer.set_master_gain(gain),
                AudioCommand::SetBeatGain(gain) => self.mixer.set_beat_gain(gain),
                AudioCommand::SetSubdivisionGain(gain) => self.mixer.set_subdivision_gain(gain),
            }
        }
    }

    /// Renders interleaved audio samples for `output` with zero heap allocations and zero locks.
    pub fn render_interleaved<T>(&mut self, output: &mut [T], channels: usize)
    where
        T: cpal::SizedSample + cpal::FromSample<f32>,
    {
        self.drain_commands();

        let channels = channels.max(1);
        let total_frames = output.len() / channels;
        let max_chunk = if self.scheduler.sample_rate() >= 8_000 {
            RENDER_CHUNK_FRAMES
        } else {
            LOW_RATE_CHUNK_FRAMES
        };

        let mut frame_cursor = 0usize;
        while frame_cursor < total_frames {
            let chunk_frames = (total_frames - frame_cursor).min(max_chunk);

            let mut events = [ScheduledPulse {
                frame_offset: 0,
                bar_index: 0,
                pulse_index: 0,
                subdivision_index: 0,
                accent: Accent::Mute,
                applied_pending: false,
            }; MAX_CHUNK_EVENTS];
            let mut event_count = 0usize;
            let mut overflow_applied_pending = false;

            self.scheduler.advance_block(chunk_frames, |ev| {
                if event_count < MAX_CHUNK_EVENTS {
                    events[event_count] = ev;
                    event_count += 1;
                } else {
                    overflow_applied_pending |= ev.applied_pending;
                }
            });

            let mut event_idx = 0usize;
            for local_frame in 0..chunk_frames {
                while event_idx < event_count && events[event_idx].frame_offset == local_frame {
                    let event = events[event_idx];
                    if event.applied_pending {
                        self.apply_pending_audio();
                    }
                    self.mixer.trigger(event.accent, event.is_subdivision());
                    event_idx += 1;
                }

                let sample = T::from_sample(self.mixer.next_sample());
                let base = (frame_cursor + local_frame) * channels;
                for ch in 0..channels {
                    output[base + ch] = sample;
                }
            }

            if overflow_applied_pending {
                self.apply_pending_audio();
            }

            frame_cursor += chunk_frames;
        }

        self.state
            .store_state(self.scheduler.snapshot(), self.applied_generation);
    }
}

#[derive(Debug, Clone)]
struct PendingBarUpdate {
    bar: Bar,
    tempo: Option<Tempo>,
    kit: Option<SoundKit>,
    mix: Option<MixVolumes>,
    generation: u64,
}

impl PendingBarUpdate {
    fn to_command(&self) -> AudioCommand {
        AudioCommand::ChangeBar {
            bar: self.bar,
            tempo: self.tempo,
            kit: self.kit.clone(),
            mix: self.mix,
            generation: self.generation,
        }
    }
}

#[derive(Debug, Clone)]
struct ResolvedPlaybackState {
    bar: Bar,
    tempo: Tempo,
    kit: SoundKit,
    mix: MixVolumes,
}

/// Live `cpal` audio output handle controlled lock-free from the UI or CLI thread.
///
/// Field drop order invariant: `stream` MUST be declared before `retained_kits` so
/// the real-time audio callback thread stops before any custom kit sample buffers are freed.
pub struct AudioEngine {
    stream: Option<cpal::Stream>,
    commands: Producer<AudioCommand>,
    state: Arc<AtomicPlaybackState>,
    sample_rate: u32,
    device_query: Option<String>,
    active_device_name: String,
    config_dir: Option<PathBuf>,
    active_kit: SoundKit,
    /// Control-thread references to custom kits sent to the audio thread so the callback
    /// never drops the final `Arc` (zero real-time deallocations).
    retained_kits: Vec<Arc<SampleKitData>>,
    tempo: Tempo,
    bar: Bar,
    mix: MixVolumes,
    pending: Option<PendingBarUpdate>,
    next_change_generation: u64,
    muted: bool,
    playing: bool,
}

impl AudioEngine {
    /// Opens the OS default audio output device with the default Woodblock kit.
    ///
    /// Playback begins in a stopped state until [`Self::start`] is called.
    pub fn open_default(tempo: Tempo, bar: Bar) -> Result<Self, AudioError> {
        Self::open(EngineConfig::new(tempo, bar))
    }

    /// Opens an audio output stream according to `cfg`, loading and resampling any custom
    /// **Sound Kit** off the audio thread before starting the stream.
    pub fn open(cfg: EngineConfig) -> Result<Self, AudioError> {
        let resolved = resolve_stream_target(cfg.device_name.as_deref())?;
        let kit = load_kit(
            &cfg.kit_name,
            resolved.sample_rate,
            cfg.config_dir.as_deref(),
        )?;
        let mix = cfg.mix.clamped();
        let mut retained_kits = Vec::new();
        if let Some(data) = kit.custom_data() {
            retained_kits.push(Arc::clone(data));
        }

        let (stream, producer, state) = start_stream_session(
            &resolved,
            AudioProcessorConfig {
                sample_rate: resolved.sample_rate,
                tempo: cfg.tempo,
                bar: cfg.bar,
                kit: kit.clone(),
                mix,
                muted: false,
            },
            false,
        )?;

        Ok(Self {
            stream: Some(stream),
            commands: producer,
            state,
            sample_rate: resolved.sample_rate,
            device_query: cfg.device_name,
            active_device_name: resolved.device_name,
            config_dir: cfg.config_dir,
            active_kit: kit,
            retained_kits,
            tempo: cfg.tempo,
            bar: cfg.bar,
            mix,
            pending: None,
            next_change_generation: 0,
            muted: false,
            playing: false,
        })
    }

    fn resolved_playback_state(&self) -> ResolvedPlaybackState {
        let mut state = ResolvedPlaybackState {
            bar: self.bar,
            tempo: self.tempo,
            kit: self.active_kit.clone(),
            mix: self.mix,
        };
        if let Some(pending) = &self.pending {
            state.bar = pending.bar;
            if let Some(tempo) = pending.tempo {
                state.tempo = tempo;
            }
            if let Some(kit) = &pending.kit {
                state.kit = kit.clone();
            }
            if let Some(mix) = pending.mix {
                state.mix = mix;
            }
        }
        state
    }

    fn commit_resolved_state(&mut self, state: ResolvedPlaybackState) {
        self.bar = state.bar;
        self.tempo = state.tempo;
        self.active_kit = state.kit;
        self.mix = state.mix;
        self.pending = None;
    }

    fn sync_pending(&mut self) {
        let applied = self.state.applied_generation();
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| applied >= pending.generation)
        {
            let resolved = self.resolved_playback_state();
            self.commit_resolved_state(resolved);
        }
    }

    fn queue_or_apply_bar_update(
        &mut self,
        bar: Bar,
        tempo: Option<Tempo>,
        kit: Option<SoundKit>,
        mix: Option<MixVolumes>,
    ) -> bool {
        let generation = self.next_change_generation + 1;
        let update = PendingBarUpdate {
            bar,
            tempo,
            kit,
            mix,
            generation,
        };
        if !self.send(update.to_command()) {
            return false;
        }
        self.next_change_generation = generation;
        self.pending = Some(update);
        if !self.playing {
            let resolved = self.resolved_playback_state();
            self.commit_resolved_state(resolved);
        }
        true
    }

    fn retain_custom_kit(&mut self, kit: &SoundKit) {
        if let Some(data) = kit.custom_data()
            && !self
                .retained_kits
                .iter()
                .any(|existing| Arc::ptr_eq(existing, data))
        {
            self.retained_kits.push(Arc::clone(data));
        }
    }

    fn send(&mut self, command: AudioCommand) -> bool {
        self.reclaim_retired_kits();
        self.commands.push(command).is_ok()
    }

    pub fn start(&mut self) -> bool {
        self.sync_pending();
        if self.pending.is_some() {
            let resolved = self.resolved_playback_state();
            self.commit_resolved_state(resolved);
        }
        self.playing = true;
        self.send(AudioCommand::Start)
    }

    pub fn stop(&mut self) -> bool {
        self.sync_pending();
        if self.pending.is_some() {
            let resolved = self.resolved_playback_state();
            self.commit_resolved_state(resolved);
        }
        self.playing = false;
        self.send(AudioCommand::Stop)
    }

    pub fn set_tempo(&mut self, tempo: Tempo) -> bool {
        self.sync_pending();
        self.tempo = tempo;
        self.send(AudioCommand::SetTempo(tempo))
    }

    pub fn set_muted(&mut self, muted: bool) -> bool {
        self.sync_pending();
        self.muted = muted;
        self.send(AudioCommand::SetMuted(muted))
    }

    pub fn set_accent(&mut self, pulse_index: u8, accent: Accent) -> bool {
        self.sync_pending();
        self.bar.set_accent(pulse_index, accent);
        self.send(AudioCommand::SetAccent {
            pulse_index,
            accent,
        })
    }

    /// Updates a pulse's [`Accent`] while preserving any queued next-Bar **Preset**'s
    /// **Tempo**, **Sound Kit**, and mix balance.
    pub fn set_accent_preserving_pending(&mut self, pulse_index: u8, accent: Accent) -> bool {
        self.sync_pending();
        let Some(existing) = self.pending.clone() else {
            return self.set_accent(pulse_index, accent);
        };
        let mut updated_bar = existing.bar;
        updated_bar.set_accent(pulse_index, accent);
        let same_len = updated_bar.pulse_count() == self.bar.pulse_count();
        if same_len {
            self.bar.set_accent(pulse_index, accent);
            let _ = self.send(AudioCommand::SetAccent {
                pulse_index,
                accent,
            });
        }
        self.queue_or_apply_bar_update(updated_bar, existing.tempo, existing.kit, existing.mix)
    }

    /// See [`AudioCommand::ChangeBar`].
    pub fn change_bar(&mut self, bar: Bar, tempo: Option<Tempo>) -> bool {
        self.sync_pending();
        self.queue_or_apply_bar_update(bar, tempo, None, None)
    }

    /// Applies or queues a full **Preset** transition (Bar, Tempo, pre-decoded Sound Kit, and
    /// mix balance) atomically on the real-time audio thread at the next Bar boundary.
    ///
    /// Custom sample kits are decoded and resampled off the audio thread before queuing and
    /// retained on the control thread so the audio callback performs zero allocations or frees.
    pub fn change_bar_with_preset(
        &mut self,
        bar: Bar,
        tempo: Tempo,
        kit_name: Option<&str>,
        mix: MixVolumes,
    ) -> Result<Option<SoundKit>, AudioError> {
        self.sync_pending();
        let clamped_mix = mix.clamped();
        let loaded_kit = match kit_name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(name) => {
                let kit = if name.eq_ignore_ascii_case(self.active_kit.id()) {
                    self.active_kit.clone()
                } else if let Some(existing) = self
                    .pending
                    .as_ref()
                    .and_then(|p| p.kit.as_ref())
                    .filter(|k| k.id().eq_ignore_ascii_case(name))
                {
                    existing.clone()
                } else {
                    load_kit(name, self.sample_rate, self.config_dir.as_deref())?
                };
                self.retain_custom_kit(&kit);
                Some(kit)
            }
            None => None,
        };

        self.queue_or_apply_bar_update(bar, Some(tempo), loaded_kit.clone(), Some(clamped_mix));
        Ok(loaded_kit)
    }

    pub fn set_master_gain(&mut self, gain: f32) -> bool {
        self.sync_pending();
        self.mix.master = MixVolumes::clamp_gain(gain);
        self.send(AudioCommand::SetMasterGain(self.mix.master))
    }

    pub fn set_beat_gain(&mut self, gain: f32) -> bool {
        self.sync_pending();
        self.mix.beat = MixVolumes::clamp_gain(gain);
        self.send(AudioCommand::SetBeatGain(self.mix.beat))
    }

    pub fn set_subdivision_gain(&mut self, gain: f32) -> bool {
        self.sync_pending();
        self.mix.subdivision = MixVolumes::clamp_gain(gain);
        self.send(AudioCommand::SetSubdivisionGain(self.mix.subdivision))
    }

    /// Loads a built-in or custom **Sound Kit** off the audio thread and swaps it
    /// atomically into playback.
    pub fn load_and_set_kit(&mut self, name: &str) -> Result<(), AudioError> {
        self.sync_pending();
        let kit = load_kit(name, self.sample_rate, self.config_dir.as_deref())?;
        self.set_kit(kit);
        Ok(())
    }

    /// Swaps an already-loaded [`SoundKit`] into playback without real-time allocations.
    pub fn set_kit(&mut self, kit: SoundKit) -> bool {
        self.sync_pending();
        self.retain_custom_kit(&kit);
        self.active_kit = kit.clone();
        self.send(AudioCommand::SetKit(kit))
    }

    /// Frees custom sample kits that are no longer referenced by the audio thread.
    pub fn reclaim_retired_kits(&mut self) {
        self.sync_pending();
        let active_ptr = self.active_kit.custom_data().map(Arc::as_ptr);
        let pending_ptr = self
            .pending
            .as_ref()
            .and_then(|p| p.kit.as_ref())
            .and_then(SoundKit::custom_data)
            .map(Arc::as_ptr);
        self.retained_kits.retain(|kit| {
            let ptr = Arc::as_ptr(kit);
            active_ptr == Some(ptr) || pending_ptr == Some(ptr) || Arc::strong_count(kit) > 1
        });
    }

    /// Current connection status of the audio output stream.
    pub fn status(&self) -> AudioStatus {
        if self.stream.is_none() || self.state.has_stream_error() {
            AudioStatus::Disconnected
        } else {
            AudioStatus::Connected
        }
    }

    /// Attempts to reopen the audio stream after a disconnect, preserving Tempo, Bar,
    /// Sound Kit, mix balance, and playback state.
    ///
    /// On failure, the engine stays alive in [`AudioStatus::Disconnected`] without crashing
    /// and without corrupting its committed kit or sample-rate metadata.
    pub fn reconnect(&mut self) -> Result<(), AudioError> {
        // Drop any dead stream first so its callback stops cleanly before syncing state.
        self.stream = None;
        self.reclaim_retired_kits();

        let resolved = resolve_stream_target(self.device_query.as_deref())?;

        // Build target state without mutating `self` until stream open succeeds.
        let mut target = self.resolved_playback_state();
        target.kit = prepare_kit_for_sample_rate(
            target.kit,
            resolved.sample_rate,
            self.config_dir.as_deref(),
        );

        let (stream, producer, state) = start_stream_session(
            &resolved,
            AudioProcessorConfig {
                sample_rate: resolved.sample_rate,
                tempo: target.tempo,
                bar: target.bar,
                kit: target.kit.clone(),
                mix: target.mix,
                muted: self.muted,
            },
            self.playing,
        )?;

        self.retain_custom_kit(&target.kit);
        self.stream = Some(stream);
        self.commands = producer;
        self.state = state;
        self.sample_rate = resolved.sample_rate;
        self.active_device_name = resolved.device_name;
        self.commit_resolved_state(target);
        self.reclaim_retired_kits();
        Ok(())
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        self.state.load_snapshot()
    }

    pub fn has_stream_error(&self) -> bool {
        self.state.has_stream_error()
    }

    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn active_device_name(&self) -> &str {
        &self.active_device_name
    }

    pub fn active_kit(&self) -> &SoundKit {
        &self.active_kit
    }
}

fn prepare_kit_for_sample_rate(
    kit: SoundKit,
    target_sample_rate: u32,
    config_dir: Option<&std::path::Path>,
) -> SoundKit {
    if let Some(data) = kit.custom_data()
        && data.sample_rate != target_sample_rate
    {
        return load_kit(kit.id(), target_sample_rate, config_dir)
            .unwrap_or_else(|_| SoundKit::Custom(Arc::new(data.resampled(target_sample_rate))));
    }
    kit
}

struct ResolvedStreamTarget {
    device: cpal::Device,
    device_name: String,
    stream_config: cpal::StreamConfig,
    sample_format: cpal::SampleFormat,
    sample_rate: u32,
    channels: usize,
}

fn resolve_stream_target(device_query: Option<&str>) -> Result<ResolvedStreamTarget, AudioError> {
    let (device, device_name) = resolve_output_device(device_query)?;
    let supported_config = device.default_output_config()?;
    let sample_format = supported_config.sample_format();
    let stream_config: cpal::StreamConfig = supported_config.into();
    let sample_rate = stream_config.sample_rate.0;
    if sample_rate == 0 {
        return Err(AudioError::InvalidSampleRate);
    }
    let channels = usize::from(stream_config.channels);
    Ok(ResolvedStreamTarget {
        device,
        device_name,
        stream_config,
        sample_format,
        sample_rate,
        channels,
    })
}

fn start_stream_session(
    target: &ResolvedStreamTarget,
    processor_cfg: AudioProcessorConfig,
    auto_start: bool,
) -> Result<
    (
        cpal::Stream,
        Producer<AudioCommand>,
        Arc<AtomicPlaybackState>,
    ),
    AudioError,
> {
    let (mut producer, consumer) = RingBuffer::<AudioCommand>::new(COMMAND_QUEUE_CAPACITY);
    let state = Arc::new(AtomicPlaybackState::default());
    let processor = AudioProcessor::from_config(processor_cfg, consumer, Arc::clone(&state));
    if auto_start {
        let _ = producer.push(AudioCommand::Start);
    }
    let stream = open_cpal_stream(
        &target.device,
        &target.stream_config,
        target.sample_format,
        target.channels,
        processor,
        Arc::clone(&state),
    )?;
    Ok((stream, producer, state))
}

fn resolve_output_device(query: Option<&str>) -> Result<(cpal::Device, String), AudioError> {
    let host = cpal::default_host();
    let Some(query) = query.map(str::trim).filter(|q| !q.is_empty()) else {
        let device = host
            .default_output_device()
            .ok_or(AudioError::NoDefaultOutputDevice)?;
        let name = device.name().unwrap_or_else(|_| "Default".to_owned());
        return Ok((device, name));
    };

    let mut named_devices: Vec<(cpal::Device, String)> = Vec::new();
    for dev in host.output_devices()? {
        if let Ok(name) = dev.name() {
            named_devices.push((dev, name));
        }
    }

    let names: Vec<&str> = named_devices.iter().map(|(_, n)| n.as_str()).collect();
    let idx = match_device_name(query, &names)?;
    Ok(named_devices.swap_remove(idx))
}

/// Pure device name matcher: prefers exact case-insensitive match, then unique substring match.
fn match_device_name(query: &str, available: &[&str]) -> Result<usize, AudioError> {
    let q_lower = query.to_ascii_lowercase();

    if let Some(idx) = available
        .iter()
        .position(|name| name.to_ascii_lowercase() == q_lower)
    {
        return Ok(idx);
    }

    let matches: Vec<usize> = available
        .iter()
        .enumerate()
        .filter(|(_, name)| name.to_ascii_lowercase().contains(&q_lower))
        .map(|(idx, _)| idx)
        .collect();

    match matches.as_slice() {
        [idx] => Ok(*idx),
        [] => Err(AudioError::DeviceNotFound {
            query: query.to_owned(),
            available: if available.is_empty() {
                "none".to_owned()
            } else {
                available.join(", ")
            },
        }),
        many => Err(AudioError::AmbiguousDevice {
            query: query.to_owned(),
            matches: many
                .iter()
                .map(|&i| available[i])
                .collect::<Vec<_>>()
                .join(", "),
        }),
    }
}

fn open_cpal_stream(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    sample_format: cpal::SampleFormat,
    channels: usize,
    processor: AudioProcessor,
    err_state: Arc<AtomicPlaybackState>,
) -> Result<cpal::Stream, AudioError> {
    let stream = match sample_format {
        cpal::SampleFormat::F32 => {
            build_stream::<f32>(device, config, channels, processor, err_state)?
        }
        cpal::SampleFormat::F64 => {
            build_stream::<f64>(device, config, channels, processor, err_state)?
        }
        cpal::SampleFormat::I32 => {
            build_stream::<i32>(device, config, channels, processor, err_state)?
        }
        cpal::SampleFormat::U32 => {
            build_stream::<u32>(device, config, channels, processor, err_state)?
        }
        cpal::SampleFormat::I16 => {
            build_stream::<i16>(device, config, channels, processor, err_state)?
        }
        cpal::SampleFormat::U16 => {
            build_stream::<u16>(device, config, channels, processor, err_state)?
        }
        cpal::SampleFormat::I8 => {
            build_stream::<i8>(device, config, channels, processor, err_state)?
        }
        cpal::SampleFormat::U8 => {
            build_stream::<u8>(device, config, channels, processor, err_state)?
        }
        other => return Err(AudioError::UnsupportedSampleFormat(other)),
    };
    stream.play()?;
    Ok(stream)
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    mut processor: AudioProcessor,
    err_state: Arc<AtomicPlaybackState>,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    device.build_output_stream(
        config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            processor.render_interleaved(data, channels);
        },
        move |_err| {
            err_state.mark_stream_error();
        },
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Subdivision;

    #[test]
    fn processor_renders_silent_until_start_and_triggers_click_at_frame_zero() {
        let (mut tx, rx) = RingBuffer::new(16);
        let state = Arc::new(AtomicPlaybackState::default());
        let mut proc = AudioProcessor::new(
            48_000,
            Tempo::new(120.0).unwrap(),
            Bar::four_four(),
            rx,
            Arc::clone(&state),
        );

        let mut buf = vec![0.0_f32; 512 * 2];
        proc.render_interleaved(&mut buf, 2);
        assert!(buf.iter().all(|&s| s == 0.0));
        assert!(!state.load_snapshot().playing);

        tx.push(AudioCommand::Start).unwrap();
        proc.render_interleaved(&mut buf, 2);
        assert!(state.load_snapshot().playing);

        // Stereo channels must match identically and contain audible Woodblock energy.
        let peak = buf.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
        assert!(
            peak > 0.3,
            "expected audible click after Start, got peak {peak}"
        );
        for pair in buf.as_chunks::<2>().0 {
            assert_eq!(pair[0], pair[1]);
        }
    }

    #[test]
    fn processor_stops_scheduling_future_beats_after_stop_command() {
        let (mut tx, rx) = RingBuffer::new(16);
        let state = Arc::new(AtomicPlaybackState::default());
        let mut proc = AudioProcessor::new(
            48_000,
            Tempo::new(120.0).unwrap(),
            Bar::four_four(),
            rx,
            Arc::clone(&state),
        );

        tx.push(AudioCommand::Start).unwrap();
        let mut buf = vec![0.0_f32; 1024];
        proc.render_interleaved(&mut buf, 1);

        tx.push(AudioCommand::Stop).unwrap();
        // Render 1 second so the initial click decays completely; no new beat should fire.
        let mut tail = vec![0.0_f32; 48_000];
        proc.render_interleaved(&mut tail, 1);
        assert!(!state.load_snapshot().playing);

        // Second half of the 1-second tail should be strictly silent.
        assert!(tail[24_000..].iter().all(|&s| s == 0.0));
    }

    #[test]
    fn processor_queues_bar_change_while_playing_and_publishes_pending_state() {
        let (mut tx, rx) = RingBuffer::new(16);
        let state = Arc::new(AtomicPlaybackState::default());
        let mut proc = AudioProcessor::new(
            48_000,
            Tempo::new(120.0).unwrap(),
            Bar::four_four(),
            rx,
            Arc::clone(&state),
        );

        tx.push(AudioCommand::Start).unwrap();
        let mut buf = vec![0.0_f32; 1024];
        proc.render_interleaved(&mut buf, 1);

        let seven_eight = Bar::new("7/8".parse().unwrap());
        let custom_kit = SoundKit::Custom(Arc::new(SampleKitData {
            id: "boundary-test".to_owned(),
            display_name: "Boundary Test".to_owned(),
            sample_rate: 48_000,
            strong: vec![0.5_f32; 128].into_boxed_slice(),
            medium: vec![0.3_f32; 128].into_boxed_slice(),
            soft: vec![0.2_f32; 128].into_boxed_slice(),
            subdivision: None,
        }));
        tx.push(AudioCommand::ChangeBar {
            bar: seven_eight,
            tempo: None,
            kit: Some(custom_kit),
            mix: Some(MixVolumes {
                master: 0.5,
                beat: 1.0,
                subdivision: 1.0,
            }),
            generation: 1,
        })
        .unwrap();
        proc.render_interleaved(&mut buf, 1);
        assert!(state.load_snapshot().change_pending);
        assert_eq!(proc.scheduler.bar().meter().numerator(), 4);

        // Cross the 4/4 Bar boundary at exactly sample 96,000 (currently at sample 2,048).
        let mut until_boundary = vec![0.0_f32; 96_000 - 2_048];
        proc.render_interleaved(&mut until_boundary, 1);
        assert!(state.load_snapshot().change_pending);

        // Beat 1 of Bar 1 starts at sample 96,000 with the new Sound Kit & mix immediately!
        let mut downbeat = vec![0.0_f32; 64];
        proc.render_interleaved(&mut downbeat, 1);
        assert!(!state.load_snapshot().change_pending);
        assert_eq!(proc.scheduler.bar().meter().numerator(), 7);
        // Custom kit strong sample (0.5) rendered on exact downbeat frame 0 of Bar 1.
        assert!(
            downbeat[0] > 0.1,
            "expected new Sound Kit click on exact downbeat of Bar 1, got {}",
            downbeat[0]
        );
    }

    #[test]
    fn processor_swaps_custom_kit_atomically_without_dropping_last_arc_on_audio_thread() {
        let (mut tx, rx) = RingBuffer::new(16);
        let state = Arc::new(AtomicPlaybackState::default());
        let mut proc = AudioProcessor::new(
            48_000,
            Tempo::new(120.0).unwrap(),
            Bar::four_four(),
            rx,
            Arc::clone(&state),
        );

        let custom = Arc::new(SampleKitData {
            id: "test".to_owned(),
            display_name: "Test".to_owned(),
            sample_rate: 48_000,
            strong: vec![0.6_f32; 256].into_boxed_slice(),
            medium: vec![0.4_f32; 256].into_boxed_slice(),
            soft: vec![0.2_f32; 256].into_boxed_slice(),
            subdivision: None,
        });
        // Control thread retains `custom` while sending a clone to the audio thread.
        tx.push(AudioCommand::SetKit(SoundKit::Custom(Arc::clone(&custom))))
            .unwrap();
        tx.push(AudioCommand::Start).unwrap();

        let mut buf = vec![0.0_f32; 128];
        proc.render_interleaved(&mut buf, 1);
        // Custom kit sample is playing, so audio thread + active voice hold extra refs.
        assert!(Arc::strong_count(&custom) >= 3);
        assert!((buf[0] - 0.6_f32.tanh()).abs() < 1e-5);

        // Swap back to a built-in kit while the custom voice finishes decaying.
        tx.push(AudioCommand::SetKit(SoundKit::Builtin(BuiltinKit::Digital)))
            .unwrap();
        let mut rest = vec![0.0_f32; 512];
        proc.render_interleaved(&mut rest, 1);
        // Once the voice retires and the kit is swapped, only the control thread holds `custom`.
        assert_eq!(Arc::strong_count(&custom), 1);
    }

    #[test]
    fn processor_independently_scales_beat_and_subdivision_pulses() {
        let bar = Bar::four_four().with_subdivision(Subdivision::new(2).unwrap());
        let (mut tx, rx) = RingBuffer::new(16);
        let state = Arc::new(AtomicPlaybackState::default());
        let mut proc = AudioProcessor::new(
            48_000,
            Tempo::new(120.0).unwrap(),
            bar,
            rx,
            Arc::clone(&state),
        );

        // Mute Beats, keep Subdivisions audible.
        tx.push(AudioCommand::SetBeatGain(0.0)).unwrap();
        tx.push(AudioCommand::SetSubdivisionGain(1.0)).unwrap();
        tx.push(AudioCommand::Start).unwrap();

        // At 120 BPM 48 kHz: beat 1 at 0, subdivision at 12,000.
        let mut first_half = vec![0.0_f32; 12_000];
        proc.render_interleaved(&mut first_half, 1);
        assert!(
            first_half.iter().all(|&s| s == 0.0),
            "muted beat bus must output silence"
        );

        let mut sub_window = vec![0.0_f32; 1_024];
        proc.render_interleaved(&mut sub_window, 1);
        let sub_peak = sub_window.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
        assert!(
            sub_peak > 0.1,
            "subdivision bus must remain audible, got peak {sub_peak}"
        );
    }

    #[test]
    fn device_name_matcher_handles_exact_substring_ambiguous_and_missing() {
        let devices = ["MacBook Pro Speakers", "USB Audio Interface", "USB Headset"];
        assert_eq!(
            match_device_name("macbook pro speakers", &devices).unwrap(),
            0
        );
        assert_eq!(match_device_name("Headset", &devices).unwrap(), 2);

        let amb = match_device_name("USB", &devices).unwrap_err();
        assert!(amb.to_string().contains("matches multiple devices"));

        let missing = match_device_name("HDMI", &devices).unwrap_err();
        assert!(missing.to_string().contains("not found"));
        assert!(missing.to_string().contains("MacBook Pro Speakers"));
    }

    #[test]
    fn stream_error_flag_surfaces_disconnected_status() {
        let state = AtomicPlaybackState::default();
        assert!(!state.has_stream_error());
        state.mark_stream_error();
        assert!(state.has_stream_error());
    }

    fn new_engine_processor_pair(
        sample_rate: u32,
        tempo: Tempo,
        bar: Bar,
    ) -> (AudioEngine, AudioProcessor) {
        let (producer, consumer) = RingBuffer::<AudioCommand>::new(COMMAND_QUEUE_CAPACITY);
        let state = Arc::new(AtomicPlaybackState::default());
        let kit = SoundKit::default();
        let mix = MixVolumes::default();
        let processor = AudioProcessor::from_config(
            AudioProcessorConfig {
                sample_rate,
                tempo,
                bar,
                kit: kit.clone(),
                mix,
                muted: false,
            },
            consumer,
            Arc::clone(&state),
        );
        let engine = AudioEngine {
            stream: None,
            commands: producer,
            state,
            sample_rate,
            device_query: None,
            active_device_name: "Test".to_owned(),
            config_dir: None,
            active_kit: kit,
            retained_kits: Vec::new(),
            tempo,
            bar,
            mix,
            pending: None,
            next_change_generation: 0,
            muted: false,
            playing: false,
        };
        (engine, processor)
    }

    #[test]
    fn seqlock_prevents_torn_snapshots_under_concurrent_updates() {
        let state = Arc::new(AtomicPlaybackState::default());
        let writer_state = Arc::clone(&state);
        let done = Arc::new(AtomicBool::new(false));
        let writer_done = Arc::clone(&done);

        let writer = std::thread::spawn(move || {
            for i in 0..20_000u64 {
                let snap = if i % 2 == 0 {
                    PlaybackSnapshot {
                        playing: true,
                        bar_index: 10,
                        pulse_index: 0,
                        bar_phase: 0.125,
                        pulse_phase: 0.25,
                        change_pending: true,
                    }
                } else {
                    PlaybackSnapshot {
                        playing: true,
                        bar_index: 11,
                        pulse_index: 3,
                        bar_phase: 0.875,
                        pulse_phase: 0.75,
                        change_pending: false,
                    }
                };
                writer_state.store_state(snap, i % 2);
            }
            writer_done.store(true, Ordering::Release);
        });

        while !done.load(Ordering::Acquire) {
            let (snap, applied_gen) = state.load_state();
            if snap.playing {
                if snap.bar_index == 10 {
                    assert_eq!(snap.pulse_index, 0);
                    assert_eq!(snap.bar_phase, 0.125);
                    assert_eq!(snap.pulse_phase, 0.25);
                    assert!(snap.change_pending);
                    assert_eq!(applied_gen, 0);
                } else {
                    assert_eq!(snap.bar_index, 11);
                    assert_eq!(snap.pulse_index, 3);
                    assert_eq!(snap.bar_phase, 0.875);
                    assert_eq!(snap.pulse_phase, 0.75);
                    assert!(!snap.change_pending);
                    assert_eq!(applied_gen, 1);
                }
            }
        }
        writer.join().unwrap();
    }

    #[test]
    fn low_sample_rate_high_density_preserves_applied_pending_kit_and_mix() {
        use crate::domain::BeatUnit;

        // Worst-case pulse density at 8 kHz: 400 BPM, Whole beat unit, 4/32 meter, 8x subdivision
        // (~1,707 pulses/sec -> ~4.69 frames/pulse).
        let bar = Bar::new("4/32".parse().unwrap())
            .with_beat_unit(BeatUnit::Whole)
            .with_subdivision(Subdivision::new(8).unwrap());
        let (mut tx, rx) = RingBuffer::new(16);
        let state = Arc::new(AtomicPlaybackState::default());
        let mut proc = AudioProcessor::new(
            8_000,
            Tempo::new(400.0).unwrap(),
            bar,
            rx,
            Arc::clone(&state),
        );

        tx.push(AudioCommand::Start).unwrap();
        let mut init = vec![0.0_f32; 32];
        proc.render_interleaved(&mut init, 1);

        let target_mix = MixVolumes {
            master: 0.4,
            beat: 0.8,
            subdivision: 0.5,
        };
        tx.push(AudioCommand::ChangeBar {
            bar,
            tempo: None,
            kit: Some(SoundKit::Builtin(BuiltinKit::Digital)),
            mix: Some(target_mix),
            generation: 1,
        })
        .unwrap();

        // Render a single large 1024-frame callback crossing multiple Bars.
        let mut block = vec![0.0_f32; 1024];
        proc.render_interleaved(&mut block, 1);

        assert!(!state.load_snapshot().change_pending);
        assert_eq!(state.applied_generation(), 1);
        assert_eq!(proc.mixer.kit().id(), "digital");
        assert!(proc.pending_kit.is_none());
        assert!(proc.pending_mix.is_none());
    }

    #[test]
    fn engine_preset_reselection_cancellation_and_accent_edit_preserve_state() {
        let (mut engine, mut proc) =
            new_engine_processor_pair(48_000, Tempo::new(120.0).unwrap(), Bar::four_four());
        assert_eq!(engine.status(), AudioStatus::Disconnected);
        assert_eq!(engine.active_kit().id(), "woodblock");

        engine.start();
        let mut buf = vec![0.0_f32; 1_024];
        proc.render_interleaved(&mut buf, 1);

        // 1. Queue Preset A (percussion), then before Bar boundary queue Preset B (also percussion).
        let bar_34 = Bar::new("3/4".parse().unwrap());
        let mix_a = MixVolumes {
            master: 0.5,
            beat: 1.0,
            subdivision: 0.5,
        };
        let loaded_a = engine
            .change_bar_with_preset(
                bar_34,
                Tempo::new(150.0).unwrap(),
                Some("percussion"),
                mix_a,
            )
            .unwrap();
        assert_eq!(loaded_a.unwrap().id(), "percussion");
        // Committed kit must still be woodblock until Bar boundary!
        assert_eq!(engine.active_kit().id(), "woodblock");

        let mix_b = MixVolumes {
            master: 0.8,
            beat: 1.0,
            subdivision: 0.7,
        };
        let loaded_b = engine
            .change_bar_with_preset(
                bar_34,
                Tempo::new(140.0).unwrap(),
                Some("percussion"),
                mix_b,
            )
            .unwrap();
        assert_eq!(
            loaded_b.unwrap().id(),
            "percussion",
            "re-queuing a second Preset with the same pending kit must still send the kit swap"
        );

        // Advance across the 4/4 Bar boundary (96,000 samples total).
        let mut rest = vec![0.0_f32; 96_000];
        proc.render_interleaved(&mut rest, 1);
        assert_eq!(proc.mixer.kit().id(), "percussion");
        assert_eq!(proc.scheduler.tempo().bpm(), 140.0);

        // 2. Queue Preset C (digital), then cancel via manual change_bar before Bar boundary.
        let loaded_c = engine
            .change_bar_with_preset(
                Bar::new("5/4".parse().unwrap()),
                Tempo::new(180.0).unwrap(),
                Some("digital"),
                MixVolumes {
                    master: 0.3,
                    beat: 1.0,
                    subdivision: 1.0,
                },
            )
            .unwrap();
        assert_eq!(loaded_c.unwrap().id(), "digital");
        // Sync happened inside change_bar_with_preset -> committed kit is now percussion.
        assert_eq!(engine.active_kit().id(), "percussion");

        let manual_bar = Bar::new("6/8".parse().unwrap());
        engine.change_bar(manual_bar, None);

        // Cross the Bar boundary -> manual bar applies, cancelled Preset's kit/tempo do NOT.
        let mut bar_buf = vec![0.0_f32; 96_000];
        proc.render_interleaved(&mut bar_buf, 1);
        assert_eq!(proc.scheduler.bar().meter().to_string(), "6/8");
        assert_eq!(proc.mixer.kit().id(), "percussion");
        assert_eq!(proc.scheduler.tempo().bpm(), 140.0);

        // Re-selecting Preset C (digital) after cancellation MUST still load and swap to digital!
        let reloaded_c = engine
            .change_bar_with_preset(
                Bar::four_four(),
                Tempo::new(110.0).unwrap(),
                Some("digital"),
                MixVolumes::default(),
            )
            .unwrap();
        assert_eq!(reloaded_c.unwrap().id(), "digital");

        // 3. Editing an Accent while Preset C is pending must preserve digital kit & tempo.
        engine.set_accent_preserving_pending(1, Accent::Mute);
        proc.render_interleaved(&mut bar_buf, 1);
        assert_eq!(proc.mixer.kit().id(), "digital");
        assert_eq!(proc.scheduler.tempo().bpm(), 110.0);
        assert_eq!(proc.scheduler.bar().accent_at(1), Accent::Mute);
    }

    #[test]
    fn retained_kits_deduplicates_arcs_and_reclaims_retired_custom_kits() {
        let (mut engine, mut proc) =
            new_engine_processor_pair(48_000, Tempo::new(120.0).unwrap(), Bar::four_four());

        let custom = Arc::new(SampleKitData {
            id: "dedup".to_owned(),
            display_name: "Dedup".to_owned(),
            sample_rate: 48_000,
            strong: vec![0.5_f32; 64].into_boxed_slice(),
            medium: vec![0.3_f32; 64].into_boxed_slice(),
            soft: vec![0.2_f32; 64].into_boxed_slice(),
            subdivision: None,
        });

        // Calling set_kit repeatedly with the same Arc must not push duplicate entries.
        engine.set_kit(SoundKit::Custom(Arc::clone(&custom)));
        engine.set_kit(SoundKit::Custom(Arc::clone(&custom)));
        engine.set_kit(SoundKit::Custom(Arc::clone(&custom)));
        assert_eq!(engine.retained_kits.len(), 1);
        assert_eq!(engine.active_kit().id(), "dedup");

        // Process on audio thread, then switch back to built-in kit and drain voices.
        let mut buf = vec![0.0_f32; 256];
        proc.render_interleaved(&mut buf, 1);
        engine.set_kit(SoundKit::Builtin(BuiltinKit::Woodblock));
        proc.render_interleaved(&mut buf, 1);

        // Drop our local test handle and verify reclaim_retired_kits drops the retired Arc.
        let weak = Arc::downgrade(&custom);
        drop(custom);
        engine.reclaim_retired_kits();
        assert!(engine.retained_kits.is_empty());
        assert!(
            weak.upgrade().is_none(),
            "retired custom kit Arc leaked in retained_kits"
        );
    }

    #[test]
    fn engine_gain_setters_sanitize_non_finite_values() {
        let (mut engine, _proc) =
            new_engine_processor_pair(48_000, Tempo::new(120.0).unwrap(), Bar::four_four());
        engine.set_master_gain(f32::NAN);
        engine.set_beat_gain(f32::INFINITY);
        engine.set_subdivision_gain(f32::NEG_INFINITY);
        assert_eq!(engine.mix.master, 1.0);
        assert_eq!(engine.mix.beat, 1.0);
        assert_eq!(engine.mix.subdivision, 1.0);
    }

    #[test]
    fn same_len_accent_edit_and_explicit_same_kit_preset_preserve_kit_and_mix() {
        let (mut engine, mut proc) =
            new_engine_processor_pair(48_000, Tempo::new(120.0).unwrap(), Bar::four_four());
        engine.start();
        let mut buf = vec![0.0_f32; 1_024];
        proc.render_interleaved(&mut buf, 1);

        // With no pending change, set_accent_preserving_pending updates active Bar immediately.
        engine.set_accent_preserving_pending(2, Accent::Mute);
        proc.render_interleaved(&mut buf, 1);
        assert_eq!(proc.scheduler.bar().accent_at(2), Accent::Mute);

        // Queue a 4/4 Preset that explicitly specifies "woodblock" (same as active kit) and a
        // custom mix (0.5 master), then manually switch live kit to "digital" AND toggle an
        // Accent on the same-length Bar before the boundary.
        let custom_mix = MixVolumes {
            master: 0.5,
            beat: 0.9,
            subdivision: 0.4,
        };
        engine
            .change_bar_with_preset(
                Bar::four_four(),
                Tempo::new(130.0).unwrap(),
                Some("woodblock"),
                custom_mix,
            )
            .unwrap();
        engine.load_and_set_kit("digital").unwrap();
        engine.set_accent_preserving_pending(1, Accent::Medium);
        proc.render_interleaved(&mut buf, 1);
        // Active Bar (same length) updates immediately while Preset waits for Bar 1.
        assert_eq!(proc.scheduler.bar().accent_at(1), Accent::Medium);
        assert_eq!(proc.mixer.kit().id(), "digital");

        // Cross Bar 1 boundary: Preset's explicit "woodblock" kit, 130 BPM, mix, and edited
        // accent MUST all take effect atomically.
        let mut bar_buf = vec![0.0_f32; 96_000];
        proc.render_interleaved(&mut bar_buf, 1);
        assert_eq!(proc.mixer.kit().id(), "woodblock");
        assert_eq!(proc.scheduler.tempo().bpm(), 130.0);
        assert_eq!(proc.scheduler.bar().accent_at(1), Accent::Medium);
        engine.sync_pending();
        assert_eq!(engine.mix, custom_mix);
    }

    #[test]
    fn reconnect_helpers_promote_pending_state_and_resample_in_memory_fallback() {
        let (mut engine, _proc) =
            new_engine_processor_pair(48_000, Tempo::new(120.0).unwrap(), Bar::four_four());
        let custom = SoundKit::Custom(Arc::new(SampleKitData {
            id: "deleted-on-disk".to_owned(),
            display_name: "Deleted On Disk".to_owned(),
            sample_rate: 44_100,
            strong: vec![0.5_f32; 441].into_boxed_slice(),
            medium: vec![0.3_f32; 441].into_boxed_slice(),
            soft: vec![0.2_f32; 441].into_boxed_slice(),
            subdivision: None,
        }));
        engine.set_kit(custom);
        engine.start();
        engine.change_bar(
            Bar::new("5/4".parse().unwrap()),
            Some(Tempo::new(135.0).unwrap()),
        );

        let target = engine.resolved_playback_state();
        assert_eq!(target.bar.meter().to_string(), "5/4");
        assert_eq!(target.tempo.bpm(), 135.0);

        // Missing on disk -> falls back to resampling the in-memory SampleKitData to 48 kHz.
        let resampled = prepare_kit_for_sample_rate(target.kit, 48_000, None);
        let data = resampled.custom_data().unwrap();
        assert_eq!(data.sample_rate, 48_000);
        assert_eq!(data.strong.len(), 480);
    }

    #[test]
    fn processor_renders_i32_samples_and_handles_chunk_event_overflow_cleanly() {
        use crate::domain::BeatUnit;

        // Pathological 100 Hz sample rate at 400 BPM / Whole / 4/32 / 8x subdivision
        // (~1,707 pulses/sec -> ~273 pulses per 16-frame chunk > MAX_CHUNK_EVENTS = 64)
        // exercises the `overflow_applied_pending` fallback and `i32` sample rendering.
        let bar = Bar::new("4/32".parse().unwrap())
            .with_beat_unit(BeatUnit::Whole)
            .with_subdivision(Subdivision::new(8).unwrap());
        let (mut tx, rx) = RingBuffer::new(16);
        let state = Arc::new(AtomicPlaybackState::default());
        let mut proc =
            AudioProcessor::new(100, Tempo::new(400.0).unwrap(), bar, rx, Arc::clone(&state));

        tx.push(AudioCommand::Start).unwrap();
        tx.push(AudioCommand::ChangeBar {
            bar,
            tempo: None,
            kit: Some(SoundKit::Builtin(BuiltinKit::Percussion)),
            mix: Some(MixVolumes::default()),
            generation: 1,
        })
        .unwrap();

        let mut out_i32 = vec![0_i32; 64 * 2];
        proc.render_interleaved(&mut out_i32, 2);
        assert_eq!(state.applied_generation(), 1);
        assert_eq!(proc.mixer.kit().id(), "percussion");
        assert!(out_i32.iter().any(|&s| s != 0));
    }
}
