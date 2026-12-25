use crate::domain::rhythm::{Accent, Bar, Tempo};

/// A single pulse scheduled within the current audio render block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledPulse {
    /// Sample offset inside the current audio buffer (`0..block_len`).
    pub frame_offset: usize,
    /// Zero-based index of the [`Bar`] since playback started.
    pub bar_index: u64,
    /// Zero-based base pulse index within the [`Bar`].
    pub pulse_index: u8,
    /// Zero-based **Subdivision** pulse within the base pulse (`0` is the base pulse itself).
    pub subdivision_index: u8,
    /// [`Accent`] of the base pulse this pulse belongs to.
    pub accent: Accent,
    /// `true` on the exact downbeat where a queued next-Bar change took effect.
    pub applied_pending: bool,
}

impl ScheduledPulse {
    /// Returns `true` for in-between **Subdivision** pulses (not the base pulse itself).
    #[inline]
    pub const fn is_subdivision(&self) -> bool {
        self.subdivision_index > 0
    }
}

/// Lock-free-friendly snapshot of playback position for UI synchronization.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PlaybackSnapshot {
    pub playing: bool,
    pub bar_index: u64,
    /// Base pulse currently sounding.
    pub pulse_index: u8,
    /// Linear progress through the current [`Bar`] in `0.0..1.0`.
    pub bar_phase: f64,
    /// Linear progress through the current base pulse in `0.0..1.0`.
    pub pulse_phase: f64,
    /// `true` while a structural change waits for the next [`Bar`] boundary.
    pub change_pending: bool,
}

/// A structural change waiting for the next [`Bar`] boundary.
#[derive(Debug, Clone, Copy)]
struct PendingChange {
    bar: Bar,
    tempo: Option<Tempo>,
}

/// Sample-accurate rhythmic scheduler with zero cumulative drift.
///
/// Every pulse time is computed from an exact floating-point anchor at a [`Bar`] start:
/// `anchor + bars_since_anchor * bar_len + pulse_offset * samples_per_pulse`.
/// Nothing is accumulated incrementally, so rounding error stays `<= 0.5` samples
/// over arbitrarily long sessions.
#[derive(Debug, Clone)]
pub struct Scheduler {
    sample_rate: u32,
    tempo: Tempo,
    bar: Bar,
    pending: Option<PendingChange>,
    playing: bool,
    /// Monotonic sample counter owned by the audio callback clock.
    current_sample: u64,
    /// Exact fractional sample at which Bar `anchor_bar_index` starts.
    anchor_sample: f64,
    anchor_bar_index: u64,
    /// Position of the *next* pulse to fire.
    next_bar_index: u64,
    next_pulse_index: u8,
    next_subdivision_index: u8,
}

impl Scheduler {
    /// Creates a new stopped [`Scheduler`] for the given sample rate, [`Tempo`], and [`Bar`].
    pub fn new(sample_rate: u32, tempo: Tempo, bar: Bar) -> Self {
        assert!(sample_rate > 0, "sample_rate must be non-zero");
        Self {
            sample_rate,
            tempo,
            bar,
            pending: None,
            playing: false,
            current_sample: 0,
            anchor_sample: 0.0,
            anchor_bar_index: 0,
            next_bar_index: 0,
            next_pulse_index: 0,
            next_subdivision_index: 0,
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

    /// Returns `true` while a structural change waits for the next [`Bar`] boundary.
    #[inline]
    pub const fn has_pending_change(&self) -> bool {
        self.pending.is_some()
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

    #[inline]
    fn samples_per_bar(&self) -> f64 {
        self.samples_per_pulse() * f64::from(self.bar.pulse_count())
    }

    /// Starts playback from pulse 1 of Bar 0, firing immediately on the next frame.
    pub fn start(&mut self) {
        self.apply_pending();
        self.playing = true;
        self.anchor_sample = self.current_sample as f64;
        self.anchor_bar_index = 0;
        self.next_bar_index = 0;
        self.next_pulse_index = 0;
        self.next_subdivision_index = 0;
    }

    /// Stops playback immediately. A pending change is applied right away.
    pub fn stop(&mut self) {
        self.playing = false;
        self.apply_pending();
    }

    /// Updates [`Tempo`] immediately, preserving the phase within the current [`Bar`].
    pub fn set_tempo(&mut self, new_tempo: Tempo) {
        if !self.playing {
            self.tempo = new_tempo;
            return;
        }
        let bars_elapsed =
            (self.current_sample as f64 - self.anchor_sample) / self.samples_per_bar();
        let whole_bars = (bars_elapsed.floor().max(0.0) as u64)
            .min(self.next_bar_index.saturating_sub(self.anchor_bar_index));
        self.anchor_bar_index += whole_bars;
        let rem_bars = bars_elapsed - whole_bars as f64;
        self.tempo = new_tempo;
        self.anchor_sample = self.current_sample as f64 - rem_bars * self.samples_per_bar();
    }

    /// Sets the [`Accent`] of one base pulse immediately, without restarting the [`Bar`].
    pub fn set_accent(&mut self, pulse_index: u8, accent: Accent) {
        self.bar.set_accent(pulse_index, accent);
    }

    /// Replaces the [`Bar`] structure (and optionally the [`Tempo`], as a **Preset** switch does).
    ///
    /// Applies immediately when stopped. While playing, the change is queued for the next
    /// [`Bar`] boundary; a later call replaces an earlier pending one (last write wins).
    pub fn change_bar(&mut self, bar: Bar, tempo: Option<Tempo>) {
        self.pending = Some(PendingChange { bar, tempo });
        if !self.playing {
            self.apply_pending();
        }
    }

    fn apply_pending(&mut self) {
        if let Some(change) = self.pending.take() {
            self.bar = change.bar;
            if let Some(tempo) = change.tempo {
                self.tempo = tempo;
            }
        }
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

        while self.playing {
            let bars_since_anchor = (self.next_bar_index - self.anchor_bar_index) as f64;
            let offset = self
                .bar
                .pulse_offset(self.next_pulse_index, self.next_subdivision_index);
            let target_f = self.anchor_sample
                + bars_since_anchor * self.samples_per_bar()
                + offset * self.samples_per_pulse();
            let target_sample = if target_f <= 0.0 {
                0
            } else {
                target_f.round() as u64
            };
            if target_sample >= block_end {
                break;
            }

            let at_downbeat = self.next_pulse_index == 0 && self.next_subdivision_index == 0;
            let mut applied_pending = false;
            if at_downbeat && self.pending.is_some() {
                // The old Bar ends exactly here; the new structure starts from this anchor.
                self.apply_pending();
                self.anchor_sample = target_f;
                self.anchor_bar_index = self.next_bar_index;
                applied_pending = true;
            }

            on_pulse(ScheduledPulse {
                frame_offset: target_sample.saturating_sub(block_start) as usize,
                bar_index: self.next_bar_index,
                pulse_index: self.next_pulse_index,
                subdivision_index: self.next_subdivision_index,
                accent: self.bar.accent_at(self.next_pulse_index),
                applied_pending,
            });

            self.next_subdivision_index += 1;
            if self.next_subdivision_index >= self.bar.subdivision().count() {
                self.next_subdivision_index = 0;
                self.next_pulse_index += 1;
                if self.next_pulse_index >= self.bar.pulse_count() {
                    self.next_pulse_index = 0;
                    self.next_bar_index += 1;
                }
            }
        }

        self.current_sample = block_end;
    }

    /// Returns the current normalized Bar/pulse phase snapshot for visual rendering.
    pub fn snapshot(&self) -> PlaybackSnapshot {
        if !self.playing {
            return PlaybackSnapshot {
                change_pending: self.has_pending_change(),
                ..PlaybackSnapshot::default()
            };
        }

        let bars_elapsed =
            ((self.current_sample as f64 - self.anchor_sample) / self.samples_per_bar()).max(0.0);
        let bar_phase = bars_elapsed.fract();
        let pulse_position = bar_phase * f64::from(self.bar.pulse_count());
        let pulse_index = (pulse_position as u8).min(self.bar.pulse_count() - 1);

        PlaybackSnapshot {
            playing: true,
            bar_index: self.anchor_bar_index + bars_elapsed as u64,
            pulse_index,
            bar_phase,
            pulse_phase: pulse_position.fract(),
            change_pending: self.has_pending_change(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::rhythm::{BeatUnit, Meter, Subdivision, Swing};

    /// Runs the scheduler for `total` samples in `block`-sized chunks, returning
    /// every pulse before `total` with its absolute sample position.
    fn collect(sched: &mut Scheduler, total: u64, block: usize) -> Vec<(u64, ScheduledPulse)> {
        let mut events = Vec::new();
        let mut cursor = 0u64;
        while cursor < total {
            let start = sched.current_sample();
            sched.advance_block(block, |ev| {
                events.push((start + ev.frame_offset as u64, ev))
            });
            cursor += block as u64;
        }
        events.retain(|(time, _)| *time < total);
        events
    }

    fn meter(text: &str) -> Meter {
        text.parse().unwrap()
    }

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
        let events = collect(&mut sched, 96_001, 512);

        let times: Vec<u64> = events.iter().map(|(t, _)| *t).collect();
        assert_eq!(times, [0, 24_000, 48_000, 72_000, 96_000]);
        let accents: Vec<Accent> = events.iter().map(|(_, ev)| ev.accent).collect();
        assert_eq!(
            accents,
            [
                Accent::Strong,
                Accent::Soft,
                Accent::Soft,
                Accent::Soft,
                Accent::Strong
            ]
        );
        assert_eq!(events[4].1.bar_index, 1);
        assert_eq!(events[4].1.pulse_index, 0);
    }

    #[test]
    fn zero_cumulative_drift_across_thousands_of_bars_at_non_integer_interval() {
        // 44,100 Hz at 127.3 BPM gives non-integer ~20,785.54595... samples/beat.
        let sample_rate = 44_100u32;
        let bpm = 127.3;
        let mut sched = Scheduler::new(sample_rate, Tempo::new(bpm).unwrap(), Bar::four_four());
        sched.start();

        let exact_spp = f64::from(sample_rate) * 60.0 / bpm;
        let target_pulses = 5_000u64 * 4;
        let total_samples = ((target_pulses as f64) * exact_spp).ceil() as u64 + 1024;

        let mut pulse_count = 0u64;
        let mut max_abs_error = 0.0f64;
        let mut cursor = 0u64;
        while cursor < total_samples {
            sched.advance_block(256, |ev| {
                let actual = (cursor + ev.frame_offset as u64) as f64;
                max_abs_error = max_abs_error.max((actual - pulse_count as f64 * exact_spp).abs());
                assert_eq!(ev.bar_index, pulse_count / 4);
                assert_eq!(ev.pulse_index, (pulse_count % 4) as u8);
                pulse_count += 1;
            });
            cursor += 256;
        }

        assert!(pulse_count >= target_pulses);
        assert!(max_abs_error <= 0.500001, "max error {max_abs_error}");
    }

    #[test]
    fn mid_bar_tempo_change_preserves_phase_without_restarting_or_jumping() {
        let mut sched = Scheduler::new(48_000, Tempo::new(60.0).unwrap(), Bar::four_four());
        sched.start();

        // At 60 BPM (48,000 samples/beat), advance halfway through beat 1.
        let mut first = Vec::new();
        sched.advance_block(24_000, |ev| first.push(ev));
        assert_eq!(first.len(), 1);

        // At 120 BPM the remaining half-beat lasts 12,000 samples.
        sched.set_tempo(Tempo::new(120.0).unwrap());
        let mut second = Vec::new();
        sched.advance_block(20_000, |ev| second.push(ev));
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].bar_index, 0);
        assert_eq!(second[0].pulse_index, 1);
        assert_eq!(second[0].frame_offset, 12_000);
    }

    #[test]
    fn six_eight_tempo_follows_dotted_quarter_or_eighth_beat_unit() {
        let six_eight = Bar::new(meter("6/8"));
        // 120 dotted-quarters per minute: each eighth lasts 1/6 s = 8,000 samples.
        let mut sched = Scheduler::new(48_000, Tempo::new(120.0).unwrap(), six_eight);
        sched.start();
        let events = collect(&mut sched, 48_001, 512);
        let times: Vec<u64> = events.iter().map(|(t, _)| *t).collect();
        assert_eq!(times, [0, 8_000, 16_000, 24_000, 32_000, 40_000, 48_000]);
        assert_eq!(events[3].1.accent, Accent::Medium);

        // 120 eighths per minute: each eighth lasts 0.5 s = 24,000 samples.
        let eighths = six_eight.with_beat_unit(BeatUnit::Eighth);
        let mut sched = Scheduler::new(48_000, Tempo::new(120.0).unwrap(), eighths);
        sched.start();
        let times: Vec<u64> = collect(&mut sched, 48_001, 512)
            .iter()
            .map(|(t, _)| *t)
            .collect();
        assert_eq!(times, [0, 24_000, 48_000]);
    }

    #[test]
    fn additive_seven_eight_plays_grouped_accents() {
        let bar = Bar::new(meter("7/8"))
            .with_grouping("2+2+3".parse().unwrap())
            .unwrap();
        // 120 eighths per minute: 24,000 samples per pulse, 168,000 per Bar.
        let mut sched = Scheduler::new(48_000, Tempo::new(120.0).unwrap(), bar);
        sched.start();
        let events = collect(&mut sched, 168_001, 512);

        let accents: Vec<Accent> = events.iter().map(|(_, ev)| ev.accent).collect();
        use Accent::{Medium as M, Soft as S, Strong as X};
        assert_eq!(accents, [X, S, M, S, M, S, S, X]);
        assert_eq!(events[7].0, 168_000);
        assert_eq!(events[7].1.bar_index, 1);
    }

    #[test]
    fn subdivisions_divide_every_base_pulse_uniformly() {
        let bar = Bar::new(meter("7/8"))
            .with_grouping("2+2+3".parse().unwrap())
            .unwrap()
            .with_subdivision(Subdivision::new(3).unwrap());
        let mut sched = Scheduler::new(48_000, Tempo::new(120.0).unwrap(), bar);
        sched.start();
        let events = collect(&mut sched, 168_000, 512);

        assert_eq!(events.len(), 7 * 3);
        for (i, (time, ev)) in events.iter().enumerate() {
            assert_eq!(*time, i as u64 * 8_000);
            assert_eq!(ev.pulse_index, (i / 3) as u8);
            assert_eq!(ev.subdivision_index, (i % 3) as u8);
            assert_eq!(ev.is_subdivision(), i % 3 != 0);
        }
    }

    #[test]
    fn swing_delays_offbeat_of_even_pairs_by_ratio() {
        let swung = Bar::four_four()
            .with_subdivision(Subdivision::new(2).unwrap())
            .with_swing(Swing::from_percent(62.5).unwrap());
        let mut sched = Scheduler::new(48_000, Tempo::new(120.0).unwrap(), swung);
        sched.start();
        let times: Vec<u64> = collect(&mut sched, 48_000, 512)
            .iter()
            .map(|(t, _)| *t)
            .collect();
        // Beat = 24,000 samples; the offbeat lands at 62.5% of it.
        assert_eq!(times, [0, 15_000, 24_000, 39_000]);
    }

    #[test]
    fn swing_is_ignored_for_odd_tuplets() {
        let triplets = Bar::four_four()
            .with_subdivision(Subdivision::new(3).unwrap())
            .with_swing(Swing::from_percent(70.0).unwrap());
        let mut sched = Scheduler::new(48_000, Tempo::new(120.0).unwrap(), triplets);
        sched.start();
        let times: Vec<u64> = collect(&mut sched, 24_000, 512)
            .iter()
            .map(|(t, _)| *t)
            .collect();
        assert_eq!(times, [0, 8_000, 16_000]);
    }

    #[test]
    fn structural_change_while_playing_waits_for_bar_boundary_last_write_wins() {
        let mut sched = Scheduler::new(48_000, Tempo::new(120.0).unwrap(), Bar::four_four());
        sched.start();
        let mut events = collect(&mut sched, 30_000, 500);

        sched.change_bar(Bar::new(meter("3/4")), None);
        sched.change_bar(Bar::new(meter("7/8")), Some(Tempo::new(240.0).unwrap()));
        assert!(sched.has_pending_change());
        assert!(sched.snapshot().change_pending);
        assert_eq!(sched.bar().meter(), Meter::FOUR_FOUR);

        let mut cursor = 30_000u64;
        while cursor < 96_000 + 7 * 12_000 {
            sched.advance_block(500, |ev| events.push((cursor + ev.frame_offset as u64, ev)));
            cursor += 500;
        }

        // Bar 0 completes untouched in 4/4.
        let bar0: Vec<u64> = events
            .iter()
            .filter(|(_, ev)| ev.bar_index == 0)
            .map(|(t, _)| *t)
            .collect();
        assert_eq!(bar0, [0, 24_000, 48_000, 72_000]);

        // Bar 1 starts exactly on the boundary in 7/8 at 240 eighths per minute.
        let bar1: Vec<u64> = events
            .iter()
            .filter(|(_, ev)| ev.bar_index == 1)
            .map(|(t, _)| *t)
            .collect();
        assert_eq!(
            bar1,
            [96_000, 108_000, 120_000, 132_000, 144_000, 156_000, 168_000]
        );
        assert!(!sched.has_pending_change());
        assert_eq!(sched.bar().meter(), meter("7/8"));
        assert_eq!(sched.tempo().bpm(), 240.0);
    }

    #[test]
    fn structural_change_when_stopped_applies_immediately() {
        let mut sched = Scheduler::new(48_000, Tempo::default(), Bar::four_four());
        sched.change_bar(Bar::new(meter("5/4")), None);
        assert!(!sched.has_pending_change());
        assert_eq!(sched.bar().pulse_count(), 5);
    }

    #[test]
    fn accent_toggle_applies_immediately_mid_bar() {
        let mut sched = Scheduler::new(48_000, Tempo::new(120.0).unwrap(), Bar::four_four());
        sched.start();
        let mut events = collect(&mut sched, 12_000, 500);
        sched.set_accent(1, Accent::Mute);
        sched.set_accent(2, Accent::Medium);
        let mut cursor = 12_000u64;
        while cursor < 72_000 {
            sched.advance_block(500, |ev| events.push((cursor + ev.frame_offset as u64, ev)));
            cursor += 500;
        }
        let accents: Vec<Accent> = events.iter().map(|(_, ev)| ev.accent).collect();
        assert_eq!(accents, [Accent::Strong, Accent::Mute, Accent::Medium]);
    }

    #[test]
    fn snapshot_reports_bar_and_pulse_phase() {
        let mut sched = Scheduler::new(48_000, Tempo::new(120.0).unwrap(), Bar::four_four());
        sched.start();
        sched.advance_block(36_000, |_| {});
        let snap = sched.snapshot();
        assert!(snap.playing);
        assert_eq!(snap.bar_index, 0);
        assert_eq!(snap.pulse_index, 1);
        assert!((snap.bar_phase - 0.375).abs() < 1e-9);
        assert!((snap.pulse_phase - 0.5).abs() < 1e-9);
    }

    #[test]
    fn mid_bar_tempo_change_after_many_bars_preserves_phase_and_rebases_anchor() {
        let mut sched = Scheduler::new(48_000, Tempo::new(120.0).unwrap(), Bar::four_four());
        sched.start();
        // 100 full bars at 120 BPM (96_000 samples/bar) + quarter of bar 100 (24_000 samples).
        let advance = 100 * 96_000 + 24_000;
        let mut cursor = 0usize;
        while cursor < advance {
            let chunk = (advance - cursor).min(48_000);
            sched.advance_block(chunk, |_| {});
            cursor += chunk;
        }
        let before = sched.snapshot();
        assert_eq!(before.bar_index, 100);
        assert!((before.bar_phase - 0.25).abs() < 1e-9);

        // Double Tempo to 240 BPM; bar_index and phase must stay intact and anchor must rebase.
        sched.set_tempo(Tempo::new(240.0).unwrap());
        let after = sched.snapshot();
        assert_eq!(after.bar_index, 100);
        assert!((after.bar_phase - 0.25).abs() < 1e-9);
        assert!(
            sched.anchor_sample >= 0.0,
            "expected anchor_sample to stay non-negative after rebase, got {}",
            sched.anchor_sample
        );
        assert_eq!(sched.anchor_bar_index, 100);

        // Remaining 3 pulses of bar 100 at 240 BPM are 12_000 samples apart.
        let mut pulses = Vec::new();
        sched.advance_block(48_000, |ev| pulses.push(ev));
        let bar100: Vec<usize> = pulses
            .iter()
            .filter(|ev| ev.bar_index == 100)
            .map(|ev| ev.frame_offset)
            .collect();
        assert_eq!(bar100, [0, 12_000, 24_000]);
        let bar101_downbeat = pulses.iter().find(|ev| ev.bar_index == 101).unwrap();
        assert_eq!(bar101_downbeat.frame_offset, 36_000);

        // Now slow down from 240 BPM to 60 BPM after 101 bars: without anchor rebasing,
        // `anchor_sample` would drop deeply negative (~ -10M samples).
        sched.set_tempo(Tempo::new(60.0).unwrap());
        assert!(
            sched.anchor_sample >= 0.0,
            "expected anchor_sample to stay non-negative after slowdown rebase, got {}",
            sched.anchor_sample
        );
        assert_eq!(sched.anchor_bar_index, 101);
        assert_eq!(sched.snapshot().bar_index, 101);
    }
}
