use crate::domain::rhythm::{Accent, Bar, Tempo};

/// A single pulse scheduled within the current audio render block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledPulse {
    /// Sample offset inside the current audio buffer (`0..block_len`).
    pub frame_offset: usize,
    /// Zero-based index of the [`Bar`] since playback started.
    pub bar_index: u64,
    /// Zero-based pulse index within the [`Bar`].
    pub pulse_index: u8,
    /// [`Accent`] level for this pulse.
    pub accent: Accent,
}

/// Lock-free-friendly snapshot of playback position for UI synchronization.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaybackSnapshot {
    pub playing: bool,
    pub bar_index: u64,
    pub pulse_index: u8,
    pub bar_phase: f64,
    pub pulse_phase: f64,
}

/// Sample-accurate rhythmic scheduler with zero cumulative drift.
///
/// The scheduler anchors pulse timestamps to an exact floating-point sample origin
/// (`anchor_sample + pulse_count * samples_per_pulse`) rather than incrementally
/// rounding per beat, guaranteeing <= 0.5 sample error over arbitrarily long sessions.
#[derive(Debug, Clone)]
pub struct Scheduler {
    sample_rate: u32,
    tempo: Tempo,
    bar: Bar,
    playing: bool,
    /// Monotonic sample counter owned by the audio callback clock.
    current_sample: u64,
    /// Exact fractional sample index of the anchor pulse (`pulses_since_anchor == 0`).
    anchor_sample: f64,
    /// Index of the *next* pulse to fire relative to `anchor_sample`.
    pulses_since_anchor: u64,
    /// Bar index of the *next* pulse to fire.
    next_bar_index: u64,
    /// Pulse index within the bar of the *next* pulse to fire.
    next_pulse_index: u8,
    /// Last emitted bar index (for phase snapshots).
    last_bar_index: u64,
    /// Last emitted pulse index (for phase snapshots).
    last_pulse_index: u8,
}

impl Scheduler {
    /// Creates a new stopped [`Scheduler`] for the given sample rate, [`Tempo`], and [`Bar`].
    pub fn new(sample_rate: u32, tempo: Tempo, bar: Bar) -> Self {
        assert!(sample_rate > 0, "sample_rate must be non-zero");
        Self {
            sample_rate,
            tempo,
            bar,
            playing: false,
            current_sample: 0,
            anchor_sample: 0.0,
            pulses_since_anchor: 0,
            next_bar_index: 0,
            next_pulse_index: 0,
            last_bar_index: 0,
            last_pulse_index: 0,
        }
    }

    #[inline]
    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    #[inline]
    pub const fn tempo(&self) -> Tempo {
        self.tempo
    }

    #[inline]
    pub const fn bar(&self) -> &Bar {
        &self.bar
    }

    #[inline]
    pub const fn is_playing(&self) -> bool {
        self.playing
    }

    #[inline]
    pub const fn current_sample(&self) -> u64 {
        self.current_sample
    }

    /// Exact fractional samples per base pulse at the current [`Tempo`] and [`Bar`].
    #[inline]
    pub fn samples_per_pulse(&self) -> f64 {
        let samples_per_beat_unit = f64::from(self.sample_rate) * 60.0 / self.tempo.bpm();
        samples_per_beat_unit * self.bar.beat_units_per_pulse()
    }

    /// Starts playback from Beat 1 of Bar 0, firing immediately on the next frame.
    pub fn start(&mut self) {
        self.playing = true;
        self.anchor_sample = self.current_sample as f64;
        self.pulses_since_anchor = 0;
        self.next_bar_index = 0;
        self.next_pulse_index = 0;
        self.last_bar_index = 0;
        self.last_pulse_index = 0;
    }

    /// Stops playback immediately.
    pub fn stop(&mut self) {
        self.playing = false;
    }

    /// Updates [`Tempo`] immediately, preserving fractional phase within the current pulse.
    pub fn set_tempo(&mut self, new_tempo: Tempo) {
        if !self.playing || self.pulses_since_anchor == 0 {
            self.tempo = new_tempo;
            return;
        }

        let old_spp = self.samples_per_pulse();
        let prev_pulse_sample =
            self.anchor_sample + (self.pulses_since_anchor - 1) as f64 * old_spp;
        let phase = ((self.current_sample as f64 - prev_pulse_sample) / old_spp).clamp(0.0, 1.0);

        self.tempo = new_tempo;
        let new_spp = self.samples_per_pulse();
        self.anchor_sample = self.current_sample as f64 - phase * new_spp;
        self.pulses_since_anchor = 1;
    }

    /// Advances the scheduler by `block_len` frames, invoking `on_pulse` for every pulse
    /// landing within `[current_sample, current_sample + block_len)`.
    ///
    /// Performs zero heap allocations.
    pub fn advance_block<F>(&mut self, block_len: usize, mut on_pulse: F)
    where
        F: FnMut(ScheduledPulse),
    {
        let block_start = self.current_sample;
        let block_end = block_start.saturating_add(block_len as u64);

        if self.playing {
            let spp = self.samples_per_pulse();
            loop {
                let target_f = self.anchor_sample + self.pulses_since_anchor as f64 * spp;
                let target_sample = if target_f <= 0.0 {
                    0
                } else {
                    target_f.round() as u64
                };

                if target_sample >= block_end {
                    break;
                }

                let frame_offset = target_sample.saturating_sub(block_start) as usize;
                let bar_index = self.next_bar_index;
                let pulse_index = self.next_pulse_index;
                let accent = self.bar.accent_at(pulse_index);

                self.last_bar_index = bar_index;
                self.last_pulse_index = pulse_index;

                on_pulse(ScheduledPulse {
                    frame_offset,
                    bar_index,
                    pulse_index,
                    accent,
                });

                self.pulses_since_anchor += 1;
                if pulse_index + 1 >= self.bar.pulse_count() {
                    self.next_pulse_index = 0;
                    self.next_bar_index += 1;
                } else {
                    self.next_pulse_index = pulse_index + 1;
                }
            }
        }

        self.current_sample = block_end;
    }

    /// Returns the current normalized bar/pulse phase snapshot for visual rendering.
    pub fn snapshot(&self) -> PlaybackSnapshot {
        if !self.playing || self.pulses_since_anchor == 0 {
            return PlaybackSnapshot {
                playing: self.playing,
                bar_index: 0,
                pulse_index: 0,
                bar_phase: 0.0,
                pulse_phase: 0.0,
            };
        }

        let spp = self.samples_per_pulse();
        let prev_pulse_sample = self.anchor_sample + (self.pulses_since_anchor - 1) as f64 * spp;
        let pulse_phase = ((self.current_sample as f64 - prev_pulse_sample) / spp).clamp(0.0, 1.0);
        let pulse_count = f64::from(self.bar.pulse_count());
        let bar_phase =
            ((f64::from(self.last_pulse_index) + pulse_phase) / pulse_count).clamp(0.0, 1.0);

        PlaybackSnapshot {
            playing: true,
            bar_index: self.last_bar_index,
            pulse_index: self.last_pulse_index,
            bar_phase,
            pulse_phase,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopped_scheduler_emits_no_events() {
        let mut sched = Scheduler::new(48_000, Tempo::default(), Bar::four_four());
        let mut count = 0;
        sched.advance_block(48_000, |_| count += 1);
        assert_eq!(count, 0);
        assert_eq!(sched.current_sample(), 48_000);
    }

    #[test]
    fn four_four_at_120_bpm_48khz_fires_exact_24000_sample_intervals() {
        let mut sched = Scheduler::new(48_000, Tempo::new(120.0).unwrap(), Bar::four_four());
        sched.start();

        let mut events = Vec::new();
        // Process 2 seconds (1 full 4/4 bar + downbeat of bar 1) in 512-frame blocks.
        let mut sample_cursor = 0u64;
        while sample_cursor < 96_001 {
            let block = 512;
            sched.advance_block(block, |ev| {
                events.push((sample_cursor + ev.frame_offset as u64, ev));
            });
            sample_cursor += block as u64;
        }

        assert_eq!(events.len(), 5);
        assert_eq!(events[0].0, 0);
        assert_eq!(events[0].1.bar_index, 0);
        assert_eq!(events[0].1.pulse_index, 0);
        assert_eq!(events[0].1.accent, Accent::Strong);

        assert_eq!(events[1].0, 24_000);
        assert_eq!(events[1].1.pulse_index, 1);
        assert_eq!(events[1].1.accent, Accent::Soft);

        assert_eq!(events[2].0, 48_000);
        assert_eq!(events[2].1.pulse_index, 2);
        assert_eq!(events[2].1.accent, Accent::Soft);

        assert_eq!(events[3].0, 72_000);
        assert_eq!(events[3].1.pulse_index, 3);
        assert_eq!(events[3].1.accent, Accent::Soft);

        assert_eq!(events[4].0, 96_000);
        assert_eq!(events[4].1.bar_index, 1);
        assert_eq!(events[4].1.pulse_index, 0);
        assert_eq!(events[4].1.accent, Accent::Strong);
    }

    #[test]
    fn zero_cumulative_drift_across_thousands_of_bars_at_non_integer_interval() {
        // 44,100 Hz at 127.3 BPM gives non-integer ~20,785.54595... samples/beat.
        // Incremental integer rounding would drift by thousands of samples over 5,000 bars.
        let sample_rate = 44_100u32;
        let bpm = 127.3;
        let mut sched = Scheduler::new(sample_rate, Tempo::new(bpm).unwrap(), Bar::four_four());
        sched.start();

        let exact_spp = f64::from(sample_rate) * 60.0 / bpm;
        let target_bars = 5_000u64;
        let target_pulses = target_bars * 4;
        let total_samples = ((target_pulses as f64) * exact_spp).ceil() as u64 + 1024;

        let mut pulse_count = 0u64;
        let mut max_abs_error = 0.0f64;
        let mut cursor = 0u64;
        let block_len = 256usize;

        while cursor < total_samples {
            sched.advance_block(block_len, |ev| {
                let actual_sample = cursor + ev.frame_offset as u64;
                let expected_sample = pulse_count as f64 * exact_spp;
                let err = (actual_sample as f64 - expected_sample).abs();
                if err > max_abs_error {
                    max_abs_error = err;
                }
                assert_eq!(ev.bar_index, pulse_count / 4);
                assert_eq!(ev.pulse_index, (pulse_count % 4) as u8);
                pulse_count += 1;
            });
            cursor += block_len as u64;
        }

        assert!(pulse_count >= target_pulses);
        assert!(
            max_abs_error <= 0.500001,
            "expected <= 0.5 sample error across {target_bars} bars, got {max_abs_error}"
        );
    }

    #[test]
    fn mid_bar_tempo_change_preserves_phase_without_restarting_or_jumping() {
        let mut sched = Scheduler::new(48_000, Tempo::new(60.0).unwrap(), Bar::four_four());
        sched.start();

        // At 60 BPM (48,000 samples/beat), advance 24,000 samples (halfway through beat 1).
        let mut first_block = Vec::new();
        sched.advance_block(24_000, |ev| first_block.push(ev));
        assert_eq!(first_block.len(), 1);
        assert_eq!(first_block[0].pulse_index, 0);

        // Double tempo to 120 BPM (24,000 samples/beat). Remaining half-beat should be 12,000 samples.
        sched.set_tempo(Tempo::new(120.0).unwrap());

        let mut second_block = Vec::new();
        sched.advance_block(20_000, |ev| second_block.push(ev));
        assert_eq!(second_block.len(), 1);
        assert_eq!(second_block[0].bar_index, 0);
        assert_eq!(second_block[0].pulse_index, 1);
        assert_eq!(second_block[0].frame_offset, 12_000);
    }
}
