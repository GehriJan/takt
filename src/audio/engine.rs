use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rtrb::{Consumer, Producer, RingBuffer};
use thiserror::Error;

use crate::audio::dsp::BuiltinKit;
use crate::audio::kit::{KitError, SampleKitData, SoundKit, load_kit};
use crate::audio::mixer::{MixVolumes, VoicePool};
use crate::domain::{Accent, Bar, PlaybackSnapshot, ScheduledPulse, Scheduler, Tempo};

const COMMAND_QUEUE_CAPACITY: usize = 64;
const RENDER_CHUNK_FRAMES: usize = 512;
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
#[derive(Debug, Default)]
pub struct AtomicPlaybackState {
    playing: AtomicBool,
    bar_index: AtomicU64,
    pulse_index: AtomicU8,
    bar_phase_bits: AtomicU64,
    pulse_phase_bits: AtomicU64,
    change_pending: AtomicBool,
    stream_errored: AtomicBool,
}

impl AtomicPlaybackState {
    pub fn store_snapshot(&self, snap: PlaybackSnapshot) {
        self.playing.store(snap.playing, Ordering::Relaxed);
        self.bar_index.store(snap.bar_index, Ordering::Relaxed);
        self.pulse_index.store(snap.pulse_index, Ordering::Relaxed);
        self.bar_phase_bits
            .store(snap.bar_phase.to_bits(), Ordering::Relaxed);
        self.pulse_phase_bits
            .store(snap.pulse_phase.to_bits(), Ordering::Relaxed);
        self.change_pending
            .store(snap.change_pending, Ordering::Relaxed);
    }

    pub fn load_snapshot(&self) -> PlaybackSnapshot {
        PlaybackSnapshot {
            playing: self.playing.load(Ordering::Relaxed),
            bar_index: self.bar_index.load(Ordering::Relaxed),
            pulse_index: self.pulse_index.load(Ordering::Relaxed),
            bar_phase: f64::from_bits(self.bar_phase_bits.load(Ordering::Relaxed)),
            pulse_phase: f64::from_bits(self.pulse_phase_bits.load(Ordering::Relaxed)),
            change_pending: self.change_pending.load(Ordering::Relaxed),
        }
    }

    pub fn mark_stream_error(&self) {
        self.stream_errored.store(true, Ordering::Release);
    }

    pub fn has_stream_error(&self) -> bool {
        self.stream_errored.load(Ordering::Acquire)
    }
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
        Self::with_kit_and_mix(
            sample_rate,
            tempo,
            bar,
            SoundKit::default(),
            MixVolumes::default(),
            commands,
            state,
        )
    }

    pub fn with_kit_and_mix(
        sample_rate: u32,
        tempo: Tempo,
        bar: Bar,
        kit: SoundKit,
        mix: MixVolumes,
        commands: Consumer<AudioCommand>,
        state: Arc<AtomicPlaybackState>,
    ) -> Self {
        Self {
            scheduler: Scheduler::new(sample_rate, tempo, bar),
            mixer: VoicePool::with_kit_and_mix(sample_rate, kit, mix),
            pending_kit: None,
            pending_mix: None,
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
                } => {
                    self.scheduler.change_bar(bar, tempo);
                    self.pending_kit = kit;
                    self.pending_mix = mix;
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

        let mut frame_cursor = 0usize;
        while frame_cursor < total_frames {
            let chunk_frames = (total_frames - frame_cursor).min(RENDER_CHUNK_FRAMES);

            let mut events = [ScheduledPulse {
                frame_offset: 0,
                bar_index: 0,
                pulse_index: 0,
                subdivision_index: 0,
                accent: Accent::Mute,
                applied_pending: false,
            }; MAX_CHUNK_EVENTS];
            let mut event_count = 0usize;

            self.scheduler.advance_block(chunk_frames, |ev| {
                if event_count < MAX_CHUNK_EVENTS {
                    events[event_count] = ev;
                    event_count += 1;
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

            frame_cursor += chunk_frames;
        }

        self.state.store_snapshot(self.scheduler.snapshot());
    }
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
    kit_name: String,
    active_kit: SoundKit,
    /// Control-thread references to custom kits sent to the audio thread so the callback
    /// never drops the final `Arc` (zero real-time deallocations).
    retained_kits: Vec<Arc<SampleKitData>>,
    tempo: Tempo,
    bar: Bar,
    mix: MixVolumes,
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
        let (device, active_device_name) = resolve_output_device(cfg.device_name.as_deref())?;
        let supported_config = device.default_output_config()?;
        let sample_format = supported_config.sample_format();
        let stream_config: cpal::StreamConfig = supported_config.into();
        let sample_rate = stream_config.sample_rate.0;
        let channels = usize::from(stream_config.channels);

        let kit = load_kit(&cfg.kit_name, sample_rate, cfg.config_dir.as_deref())?;
        let mix = cfg.mix.clamped();
        let mut retained_kits = Vec::new();
        if let Some(data) = kit.custom_data() {
            retained_kits.push(Arc::clone(data));
        }

        let (producer, consumer) = RingBuffer::<AudioCommand>::new(COMMAND_QUEUE_CAPACITY);
        let state = Arc::new(AtomicPlaybackState::default());
        let processor = AudioProcessor::with_kit_and_mix(
            sample_rate,
            cfg.tempo,
            cfg.bar,
            kit.clone(),
            mix,
            consumer,
            Arc::clone(&state),
        );
        let stream = open_cpal_stream(
            &device,
            &stream_config,
            sample_format,
            channels,
            processor,
            Arc::clone(&state),
        )?;

        Ok(Self {
            stream: Some(stream),
            commands: producer,
            state,
            sample_rate,
            device_query: cfg.device_name,
            active_device_name,
            config_dir: cfg.config_dir,
            kit_name: cfg.kit_name,
            active_kit: kit,
            retained_kits,
            tempo: cfg.tempo,
            bar: cfg.bar,
            mix,
            muted: false,
            playing: false,
        })
    }

    pub fn send(&mut self, command: AudioCommand) -> bool {
        self.reclaim_retired_kits();
        self.commands.push(command).is_ok()
    }

    pub fn start(&mut self) -> bool {
        self.playing = true;
        self.send(AudioCommand::Start)
    }

    pub fn stop(&mut self) -> bool {
        self.playing = false;
        self.send(AudioCommand::Stop)
    }

    pub fn set_tempo(&mut self, tempo: Tempo) -> bool {
        self.tempo = tempo;
        self.send(AudioCommand::SetTempo(tempo))
    }

    pub fn set_muted(&mut self, muted: bool) -> bool {
        self.muted = muted;
        self.send(AudioCommand::SetMuted(muted))
    }

    pub fn set_accent(&mut self, pulse_index: u8, accent: Accent) -> bool {
        self.bar.set_accent(pulse_index, accent);
        self.send(AudioCommand::SetAccent {
            pulse_index,
            accent,
        })
    }

    /// See [`AudioCommand::ChangeBar`].
    pub fn change_bar(&mut self, bar: Bar, tempo: Option<Tempo>) -> bool {
        self.bar = bar;
        if let Some(t) = tempo {
            self.tempo = t;
        }
        self.send(AudioCommand::ChangeBar {
            bar,
            tempo,
            kit: None,
            mix: None,
        })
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
        let clamped_mix = mix.clamped();
        let loaded_kit = match kit_name {
            Some(name) if !name.eq_ignore_ascii_case(&self.kit_name) => {
                let kit = load_kit(name, self.sample_rate, self.config_dir.as_deref())?;
                if let Some(data) = kit.custom_data() {
                    self.retained_kits.push(Arc::clone(data));
                }
                self.kit_name = kit.id().to_owned();
                self.active_kit = kit.clone();
                Some(kit)
            }
            _ => None,
        };

        self.bar = bar;
        self.tempo = tempo;
        self.mix = clamped_mix;
        self.send(AudioCommand::ChangeBar {
            bar,
            tempo: Some(tempo),
            kit: loaded_kit.clone(),
            mix: Some(clamped_mix),
        });
        Ok(loaded_kit)
    }

    pub fn set_master_gain(&mut self, gain: f32) -> bool {
        self.mix.master = gain.clamp(MixVolumes::MIN_GAIN, MixVolumes::MAX_GAIN);
        self.send(AudioCommand::SetMasterGain(self.mix.master))
    }

    pub fn set_beat_gain(&mut self, gain: f32) -> bool {
        self.mix.beat = gain.clamp(MixVolumes::MIN_GAIN, MixVolumes::MAX_GAIN);
        self.send(AudioCommand::SetBeatGain(self.mix.beat))
    }

    pub fn set_subdivision_gain(&mut self, gain: f32) -> bool {
        self.mix.subdivision = gain.clamp(MixVolumes::MIN_GAIN, MixVolumes::MAX_GAIN);
        self.send(AudioCommand::SetSubdivisionGain(self.mix.subdivision))
    }

    /// Loads a built-in or custom **Sound Kit** off the audio thread and swaps it
    /// atomically into playback.
    pub fn load_and_set_kit(&mut self, name: &str) -> Result<(), AudioError> {
        let kit = load_kit(name, self.sample_rate, self.config_dir.as_deref())?;
        self.kit_name = name.to_owned();
        self.set_kit(kit);
        Ok(())
    }

    /// Swaps an already-loaded [`SoundKit`] into playback without real-time allocations.
    pub fn set_kit(&mut self, kit: SoundKit) -> bool {
        if let Some(data) = kit.custom_data() {
            self.retained_kits.push(Arc::clone(data));
        }
        self.active_kit = kit.clone();
        self.send(AudioCommand::SetKit(kit))
    }

    /// Frees custom sample kits that are no longer referenced by the audio thread.
    pub fn reclaim_retired_kits(&mut self) {
        let active_ptr = self.active_kit.custom_data().map(Arc::as_ptr);
        self.retained_kits.retain(|kit| {
            let is_active = active_ptr == Some(Arc::as_ptr(kit));
            is_active || Arc::strong_count(kit) > 1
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
    /// On failure, the engine stays alive in [`AudioStatus::Disconnected`] without crashing.
    pub fn reconnect(&mut self) -> Result<(), AudioError> {
        // Drop any dead stream first so its callback stops cleanly.
        self.stream = None;
        self.reclaim_retired_kits();

        let (device, active_device_name) = resolve_output_device(self.device_query.as_deref())?;
        let supported_config = device.default_output_config()?;
        let sample_format = supported_config.sample_format();
        let stream_config: cpal::StreamConfig = supported_config.into();
        let new_sample_rate = stream_config.sample_rate.0;
        let channels = usize::from(stream_config.channels);

        // If the reconnected device uses a different sample rate, resample custom kits off-thread.
        if new_sample_rate != self.sample_rate && self.active_kit.custom_data().is_some() {
            let reloaded = load_kit(&self.kit_name, new_sample_rate, self.config_dir.as_deref())?;
            if let Some(data) = reloaded.custom_data() {
                self.retained_kits.push(Arc::clone(data));
            }
            self.active_kit = reloaded;
        }

        let (mut producer, consumer) = RingBuffer::<AudioCommand>::new(COMMAND_QUEUE_CAPACITY);
        let state = Arc::new(AtomicPlaybackState::default());
        let mut processor = AudioProcessor::with_kit_and_mix(
            new_sample_rate,
            self.tempo,
            self.bar,
            self.active_kit.clone(),
            self.mix,
            consumer,
            Arc::clone(&state),
        );
        if self.muted {
            processor.mixer.set_muted(true);
        }
        if self.playing {
            let _ = producer.push(AudioCommand::Start);
        }

        let stream = open_cpal_stream(
            &device,
            &stream_config,
            sample_format,
            channels,
            processor,
            Arc::clone(&state),
        )?;

        self.stream = Some(stream);
        self.commands = producer;
        self.state = state;
        self.sample_rate = new_sample_rate;
        self.active_device_name = active_device_name;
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
        cpal::SampleFormat::I16 => {
            build_stream::<i16>(device, config, channels, processor, err_state)?
        }
        cpal::SampleFormat::U16 => {
            build_stream::<u16>(device, config, channels, processor, err_state)?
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
}
