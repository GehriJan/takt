use std::time::Duration;

use crate::domain::rhythm::{Accent, Bar, Tempo};
use crate::domain::scheduler::{PlaybackSnapshot, Scheduler};

/// Monotonic-clock rhythmic driver for `--visual-only` mode and no-audio fallback.
///
/// Wraps [`Scheduler`] at a 1 MHz virtual sample rate (1 µs per sample) with exact
/// nanosecond remainder tracking, so visual phase, Bar-boundary queuing, and mid-Bar
/// Tempo changes match the audio-callback engine without needing an audio device or
/// wall-clock sleeps.
#[derive(Debug, Clone)]
pub struct VisualClock {
    scheduler: Scheduler,
    remainder_ns: u64,
}

impl VisualClock {
    /// Virtual sample rate: 1,000,000 samples per second (1 microsecond per sample).
    pub const VIRTUAL_SAMPLE_RATE: u32 = 1_000_000;
    const NS_PER_SAMPLE: u128 = 1_000;
    const MAX_CHUNK_SAMPLES: usize = 1_000_000;

    pub fn new(tempo: Tempo, bar: Bar) -> Self {
        Self {
            scheduler: Scheduler::new(Self::VIRTUAL_SAMPLE_RATE, tempo, bar),
            remainder_ns: 0,
        }
    }

    pub fn start(&mut self) {
        self.scheduler.start();
    }

    pub fn stop(&mut self) {
        self.scheduler.stop();
    }

    pub fn set_tempo(&mut self, tempo: Tempo) {
        self.scheduler.set_tempo(tempo);
    }

    pub fn set_accent(&mut self, pulse_index: u8, accent: Accent) {
        self.scheduler.set_accent(pulse_index, accent);
    }

    pub fn change_bar(&mut self, bar: Bar, tempo: Option<Tempo>) {
        self.scheduler.change_bar(bar, tempo);
    }

    /// Advances the clock by `elapsed`, carrying sub-microsecond remainder across frames
    /// for zero cumulative drift.
    pub fn advance_by(&mut self, elapsed: Duration) {
        let total_ns = elapsed.as_nanos() + u128::from(self.remainder_ns);
        let mut samples = total_ns / Self::NS_PER_SAMPLE;
        self.remainder_ns = (total_ns % Self::NS_PER_SAMPLE) as u64;

        while samples > 0 {
            let chunk = samples.min(Self::MAX_CHUNK_SAMPLES as u128) as usize;
            self.scheduler.advance_block(chunk, |_| {});
            samples -= chunk as u128;
        }
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        self.scheduler.snapshot()
    }

    #[inline]
    pub const fn tempo(&self) -> Tempo {
        self.scheduler.tempo()
    }

    #[inline]
    pub const fn bar(&self) -> &Bar {
        self.scheduler.bar()
    }

    #[inline]
    pub const fn is_playing(&self) -> bool {
        self.scheduler.is_playing()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopped_clock_reports_zero_phase() {
        let mut clock = VisualClock::new(Tempo::default(), Bar::four_four());
        clock.advance_by(Duration::from_secs(2));
        let snap = clock.snapshot();
        assert!(!snap.playing);
        assert_eq!(snap.bar_index, 0);
        assert_eq!(snap.pulse_index, 0);
        assert_eq!(snap.bar_phase, 0.0);
    }

    #[test]
    fn phase_progresses_accurately_across_sixty_fps_frames_without_drift() {
        // 120 BPM in 4/4: 1 beat = 500 ms, 1 Bar = 2000 ms.
        let mut clock = VisualClock::new(Tempo::new(120.0).unwrap(), Bar::four_four());
        clock.start();

        // Advance 1.25 seconds in 75 frames of 16_666_667 ns (exact 60 FPS with sub-us fractions).
        let frame = Duration::from_nanos(16_666_667);
        for _ in 0..75 {
            clock.advance_by(frame);
        }
        // 75 * 16_666_667 ns = 1,250,000,025 ns -> 2.5 beats -> bar 0, pulse 2, bar_phase 0.625.
        let snap = clock.snapshot();
        assert!(snap.playing);
        assert_eq!(snap.bar_index, 0);
        assert_eq!(snap.pulse_index, 2);
        assert!(
            (snap.bar_phase - 0.625).abs() < 1e-5,
            "got {}",
            snap.bar_phase
        );
        assert!(
            (snap.pulse_phase - 0.5).abs() < 1e-4,
            "got {}",
            snap.pulse_phase
        );

        // Advance another 100 full Bars (200 seconds) in 16 ms frames and verify bar_index.
        for _ in 0..12_500 {
            clock.advance_by(Duration::from_millis(16));
        }
        let later = clock.snapshot();
        assert_eq!(later.bar_index, 100);
        assert_eq!(later.pulse_index, 2);
        assert!((later.bar_phase - 0.625).abs() < 1e-5);
    }

    #[test]
    fn mid_bar_tempo_change_preserves_phase_and_bar_change_queues_to_boundary() {
        let mut clock = VisualClock::new(Tempo::new(60.0).unwrap(), Bar::four_four());
        clock.start();

        // Halfway through Beat 1 at 60 BPM = 500 ms.
        clock.advance_by(Duration::from_millis(500));
        assert!((clock.snapshot().bar_phase - 0.125).abs() < 1e-6);

        // Double Tempo to 120 BPM immediately; phase must stay at 0.125.
        clock.set_tempo(Tempo::new(120.0).unwrap());
        assert!((clock.snapshot().bar_phase - 0.125).abs() < 1e-6);

        // Queue a 3/4 Meter change mid-Bar.
        clock.change_bar(Bar::new("3/4".parse().unwrap()), None);
        assert!(clock.snapshot().change_pending);
        assert_eq!(clock.bar().pulse_count(), 4);

        // Remaining 7/8 of a 4/4 Bar at 120 BPM = 1750 ms; advance 1800 ms to cross Bar 1.
        clock.advance_by(Duration::from_millis(1_800));
        let snap = clock.snapshot();
        assert!(!snap.change_pending);
        assert_eq!(clock.bar().pulse_count(), 3);
        assert_eq!(snap.bar_index, 1);
    }
}
