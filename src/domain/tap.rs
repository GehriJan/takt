use std::collections::VecDeque;
use std::time::Duration;

use crate::domain::rhythm::Tempo;

/// Rolling-average Tap Tempo calculator.
///
/// Tracks up to [`Self::MAX_TAPS`] recent tap timestamps (up to 7 intervals), resets
/// automatically after [`Self::IDLE_RESET`] of inactivity, and clamps results to
/// [`Tempo::MIN_BPM`]..=[`Tempo::MAX_BPM`] at `0.1` BPM precision.
///
/// Pure and deterministic: callers supply monotonic [`Duration`] timestamps so this type
/// needs no wall-clock calls and is trivially unit-testable.
#[derive(Debug, Clone)]
pub struct TapTempo {
    taps: VecDeque<Duration>,
    max_taps: usize,
    idle_reset: Duration,
}

impl TapTempo {
    /// Maximum number of recent taps averaged (4–8 taps window).
    pub const MAX_TAPS: usize = 8;
    /// Silence duration after which a new tap starts a fresh sequence.
    pub const IDLE_RESET: Duration = Duration::from_millis(2_500);

    pub fn new() -> Self {
        Self {
            taps: VecDeque::with_capacity(Self::MAX_TAPS),
            max_taps: Self::MAX_TAPS,
            idle_reset: Self::IDLE_RESET,
        }
    }

    /// Clears all recorded taps.
    pub fn reset(&mut self) {
        self.taps.clear();
    }

    /// Records a tap at monotonic timestamp `now` and returns the updated rolling-average
    /// [`Tempo`] once at least two taps have been recorded in the active window.
    pub fn tap(&mut self, now: Duration) -> Option<Tempo> {
        if let Some(&last) = self.taps.back() {
            if now < last || now.saturating_sub(last) > self.idle_reset {
                self.taps.clear();
            } else if now == last {
                return self.compute_tempo();
            }
        }

        if self.taps.len() == self.max_taps {
            self.taps.pop_front();
        }
        self.taps.push_back(now);
        self.compute_tempo()
    }

    /// Number of taps currently active at `now` (returns `0` once idle beyond [`Self::IDLE_RESET`]).
    pub fn active_tap_count(&self, now: Duration) -> usize {
        if self.is_idle(now) {
            0
        } else {
            self.taps.len()
        }
    }

    /// Returns the current rolling-average [`Tempo`] if the window is active and has >= 2 taps.
    pub fn current_tempo(&self, now: Duration) -> Option<Tempo> {
        if self.is_idle(now) {
            None
        } else {
            self.compute_tempo()
        }
    }

    fn is_idle(&self, now: Duration) -> bool {
        match self.taps.back() {
            Some(&last) => now < last || now.saturating_sub(last) > self.idle_reset,
            None => true,
        }
    }

    fn compute_tempo(&self) -> Option<Tempo> {
        if self.taps.len() < 2 {
            return None;
        }
        let first = *self.taps.front()?;
        let last = *self.taps.back()?;
        let span = last.checked_sub(first)?;
        let intervals = (self.taps.len() - 1) as f64;
        let mean_secs = span.as_secs_f64() / intervals;
        if mean_secs <= 0.0 {
            return None;
        }
        Some(Tempo::from_bpm_clamped(60.0 / mean_secs))
    }
}

impl Default for TapTempo {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    #[test]
    fn first_tap_returns_none_and_second_establishes_tempo() {
        let mut tap = TapTempo::new();
        assert_eq!(tap.tap(ms(0)), None);
        assert_eq!(tap.active_tap_count(ms(100)), 1);

        let tempo = tap.tap(ms(500)).unwrap();
        assert_eq!(tempo.bpm(), 120.0);
        assert_eq!(tap.active_tap_count(ms(600)), 2);
    }

    #[test]
    fn rolling_average_smooths_jitter_across_taps() {
        let mut tap = TapTempo::new();
        // Intervals: 480, 520, 490, 510 ms -> average 500 ms -> 120.0 BPM.
        let timestamps = [0, 480, 1000, 1490, 2000];
        let mut last = None;
        for t in timestamps {
            last = tap.tap(ms(t));
        }
        assert_eq!(last.unwrap().bpm(), 120.0);
        assert_eq!(tap.active_tap_count(ms(2100)), 5);
    }

    #[test]
    fn rolling_window_drops_old_taps_beyond_max_window() {
        let mut tap = TapTempo::new();
        // Tap 6 times at 100 BPM (600 ms interval).
        let mut now = 0u64;
        for _ in 0..6 {
            tap.tap(ms(now));
            now += 600;
        }
        assert_eq!(tap.current_tempo(ms(now)).unwrap().bpm(), 100.0);

        // Now switch to 150 BPM (400 ms interval) for MAX_TAPS taps so the old tempo rolls off.
        let mut latest = None;
        for _ in 0..TapTempo::MAX_TAPS {
            latest = tap.tap(ms(now));
            now += 400;
        }
        assert_eq!(latest.unwrap().bpm(), 150.0);
        assert_eq!(tap.active_tap_count(ms(now)), TapTempo::MAX_TAPS);
    }

    #[test]
    fn idle_gap_over_2_5_seconds_resets_tap_window() {
        let mut tap = TapTempo::new();
        tap.tap(ms(0));
        assert_eq!(tap.tap(ms(500)).unwrap().bpm(), 120.0);

        // Exactly at 2.5s boundary is still active; past 2.5s resets.
        assert_eq!(tap.active_tap_count(ms(3_000)), 2);
        assert_eq!(tap.active_tap_count(ms(3_001)), 0);
        assert_eq!(tap.current_tempo(ms(3_001)), None);

        // Next tap after 2.6s starts a brand new sequence.
        assert_eq!(tap.tap(ms(3_100)), None);
        assert_eq!(tap.active_tap_count(ms(3_100)), 1);
        assert_eq!(tap.tap(ms(3_500)).unwrap().bpm(), 150.0);
    }

    #[test]
    fn extreme_tap_speeds_clamp_to_valid_tempo_range() {
        let mut tap = TapTempo::new();
        tap.tap(ms(0));
        // 50 ms = 1200 BPM -> clamps to 400.0 BPM.
        assert_eq!(tap.tap(ms(50)).unwrap().bpm(), Tempo::MAX_BPM);

        // 2500 ms = 24.0 BPM (valid minimum within idle timeout).
        tap.reset();
        tap.tap(ms(0));
        assert_eq!(tap.tap(ms(2_500)).unwrap().bpm(), 24.0);
    }

    #[test]
    fn duplicate_timestamp_is_ignored_safely() {
        let mut tap = TapTempo::new();
        assert_eq!(tap.tap(ms(100)), None);
        assert_eq!(tap.tap(ms(100)), None);
        assert_eq!(tap.tap(ms(600)).unwrap().bpm(), 120.0);
        assert_eq!(tap.tap(ms(600)).unwrap().bpm(), 120.0);
    }
}
