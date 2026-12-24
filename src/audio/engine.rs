use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rtrb::{Consumer, Producer, RingBuffer};
use thiserror::Error;

use crate::audio::mixer::VoicePool;
use crate::domain::{Accent, Bar, PlaybackSnapshot, ScheduledPulse, Scheduler, Tempo};

const COMMAND_QUEUE_CAPACITY: usize = 64;
const RENDER_CHUNK_FRAMES: usize = 512;
const MAX_CHUNK_EVENTS: usize = 64;

/// Commands sent from the control/UI thread to the real-time audio callback.
///
/// Every variant is `Copy` and stack-allocated so pushing or popping commands
/// never allocates or frees heap memory on the audio thread.
#[derive(Debug, Clone, Copy, PartialEq)]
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
    /// Replaces the [`Bar`] structure (and optionally the [`Tempo`], for a **Preset** switch).
    /// Immediate when stopped; queued for the next Bar boundary while playing.
    ChangeBar {
        bar: Bar,
        tempo: Option<Tempo>,
    },
}

/// Errors produced while opening or starting the audio output stream.
#[derive(Debug, Error)]
pub enum AudioError {
    #[error("no default audio output device available")]
    NoDefaultOutputDevice,

    #[error("failed to query default audio output configuration: {0}")]
    DefaultConfig(#[from] cpal::DefaultStreamConfigError),

    #[error("unsupported audio sample format: {0:?}")]
    UnsupportedSampleFormat(cpal::SampleFormat),

    #[error("failed to build audio output stream: {0}")]
    BuildStream(#[from] cpal::BuildStreamError),

    #[error("failed to start audio output stream: {0}")]
    PlayStream(#[from] cpal::PlayStreamError),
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
        self.stream_errored.store(true, Ordering::Relaxed);
    }

    pub fn has_stream_error(&self) -> bool {
        self.stream_errored.load(Ordering::Relaxed)
    }
}

/// Real-time audio processor executed strictly inside the audio callback thread.
///
/// Owns the master sample-clock [`Scheduler`], the pre-allocated [`VoicePool`], and
/// the consumer end of the lock-free [`AudioCommand`] ring buffer.
pub struct AudioProcessor {
    scheduler: Scheduler,
    mixer: VoicePool,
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
        Self {
            scheduler: Scheduler::new(sample_rate, tempo, bar),
            mixer: VoicePool::new(),
            commands,
            state,
        }
    }

    fn drain_commands(&mut self) {
        while let Ok(cmd) = self.commands.pop() {
            match cmd {
                AudioCommand::Start => self.scheduler.start(),
                AudioCommand::Stop => self.scheduler.stop(),
                AudioCommand::SetTempo(tempo) => self.scheduler.set_tempo(tempo),
                AudioCommand::SetMuted(muted) => self.mixer.set_muted(muted),
                AudioCommand::SetAccent {
                    pulse_index,
                    accent,
                } => self.scheduler.set_accent(pulse_index, accent),
                AudioCommand::ChangeBar { bar, tempo } => self.scheduler.change_bar(bar, tempo),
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
        let sample_rate = self.scheduler.sample_rate();

        let mut frame_cursor = 0usize;
        while frame_cursor < total_frames {
            let chunk_frames = (total_frames - frame_cursor).min(RENDER_CHUNK_FRAMES);

            let mut events = [ScheduledPulse {
                frame_offset: 0,
                bar_index: 0,
                pulse_index: 0,
                subdivision_index: 0,
                accent: Accent::Mute,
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
                    let accent = if event.is_subdivision() {
                        Accent::Soft
                    } else {
                        event.accent
                    };
                    self.mixer.trigger(accent, sample_rate);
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
pub struct AudioEngine {
    _stream: cpal::Stream,
    commands: Producer<AudioCommand>,
    state: Arc<AtomicPlaybackState>,
    sample_rate: u32,
}

impl AudioEngine {
    /// Opens the OS default audio output device and starts the real-time callback stream.
    ///
    /// Playback begins in a stopped state until [`Self::start`] is called.
    pub fn open_default(tempo: Tempo, bar: Bar) -> Result<Self, AudioError> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or(AudioError::NoDefaultOutputDevice)?;
        let supported_config = device.default_output_config()?;
        let sample_format = supported_config.sample_format();
        let config: cpal::StreamConfig = supported_config.into();
        let sample_rate = config.sample_rate.0;
        let channels = usize::from(config.channels);

        let (producer, consumer) = RingBuffer::<AudioCommand>::new(COMMAND_QUEUE_CAPACITY);
        let state = Arc::new(AtomicPlaybackState::default());
        let processor = AudioProcessor::new(sample_rate, tempo, bar, consumer, Arc::clone(&state));
        let err_state = Arc::clone(&state);

        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                build_stream::<f32>(&device, &config, channels, processor, err_state)?
            }
            cpal::SampleFormat::I16 => {
                build_stream::<i16>(&device, &config, channels, processor, err_state)?
            }
            cpal::SampleFormat::U16 => {
                build_stream::<u16>(&device, &config, channels, processor, err_state)?
            }
            other => return Err(AudioError::UnsupportedSampleFormat(other)),
        };

        stream.play()?;

        Ok(Self {
            _stream: stream,
            commands: producer,
            state,
            sample_rate,
        })
    }

    pub fn send(&mut self, command: AudioCommand) -> bool {
        self.commands.push(command).is_ok()
    }

    pub fn start(&mut self) -> bool {
        self.send(AudioCommand::Start)
    }

    pub fn stop(&mut self) -> bool {
        self.send(AudioCommand::Stop)
    }

    pub fn set_tempo(&mut self, tempo: Tempo) -> bool {
        self.send(AudioCommand::SetTempo(tempo))
    }

    pub fn set_muted(&mut self, muted: bool) -> bool {
        self.send(AudioCommand::SetMuted(muted))
    }

    pub fn set_accent(&mut self, pulse_index: u8, accent: Accent) -> bool {
        self.send(AudioCommand::SetAccent {
            pulse_index,
            accent,
        })
    }

    /// See [`AudioCommand::ChangeBar`].
    pub fn change_bar(&mut self, bar: Bar, tempo: Option<Tempo>) -> bool {
        self.send(AudioCommand::ChangeBar { bar, tempo })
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
        tx.push(AudioCommand::ChangeBar {
            bar: seven_eight,
            tempo: None,
        })
        .unwrap();
        proc.render_interleaved(&mut buf, 1);
        assert!(state.load_snapshot().change_pending);
        assert_eq!(proc.scheduler.bar().meter().numerator(), 4);

        // Cross the 4/4 Bar boundary at 96,000 samples.
        let mut long = vec![0.0_f32; 96_000];
        proc.render_interleaved(&mut long, 1);
        assert!(!state.load_snapshot().change_pending);
        assert_eq!(proc.scheduler.bar().meter().numerator(), 7);
    }
}
