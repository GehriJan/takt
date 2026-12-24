use std::sync::Arc;

use crate::audio::dsp::{ClickTier, DspVoice};
use crate::audio::kit::{SampleKitData, SoundKit};
use crate::domain::Accent;

/// Fixed polyphony limit for the pre-allocated voice pool on the audio thread.
pub const VOICE_POOL_SIZE: usize = 16;

/// Exponential gain-smoothing time constant (5 ms prevents audible clicks/pops on gain steps).
const GAIN_SMOOTH_TAU_SECS: f32 = 0.005;

/// Independent linear gain levels for the metronome mix buses (`0.0..=2.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MixVolumes {
    pub master: f32,
    pub beat: f32,
    pub subdivision: f32,
}

impl MixVolumes {
    pub const MIN_GAIN: f32 = 0.0;
    pub const MAX_GAIN: f32 = 2.0;

    pub fn clamped(self) -> Self {
        Self {
            master: clamp_gain(self.master),
            beat: clamp_gain(self.beat),
            subdivision: clamp_gain(self.subdivision),
        }
    }
}

impl Default for MixVolumes {
    fn default() -> Self {
        Self {
            master: 1.0,
            beat: 1.0,
            subdivision: 1.0,
        }
    }
}

#[inline]
fn clamp_gain(gain: f32) -> f32 {
    if gain.is_finite() {
        gain.clamp(MixVolumes::MIN_GAIN, MixVolumes::MAX_GAIN)
    } else {
        1.0
    }
}

#[derive(Debug, Clone, Copy)]
struct SmoothedGain {
    current: f32,
    target: f32,
    coeff: f32,
}

impl SmoothedGain {
    fn new(initial: f32, sample_rate: u32) -> Self {
        let sr = sample_rate.max(1) as f32;
        let coeff = 1.0 - (-1.0 / (GAIN_SMOOTH_TAU_SECS * sr)).exp();
        Self {
            current: initial,
            target: initial,
            coeff,
        }
    }

    #[inline]
    fn set_target(&mut self, value: f32, snap: bool) {
        self.target = value;
        if snap {
            self.current = value;
        }
    }

    #[inline]
    fn next(&mut self) -> f32 {
        let diff = self.target - self.current;
        if diff.abs() < 1e-6 {
            self.current = self.target;
        } else {
            self.current += diff * self.coeff;
        }
        self.current
    }
}

#[derive(Debug, Clone)]
struct SampleVoice {
    kit: Arc<SampleKitData>,
    tier: ClickTier,
    position: usize,
}

impl SampleVoice {
    fn trigger(kit: &Arc<SampleKitData>, tier: ClickTier) -> Option<Self> {
        if kit.samples_for(tier).is_empty() {
            return None;
        }
        Some(Self {
            kit: Arc::clone(kit),
            tier,
            position: 0,
        })
    }

    #[inline]
    fn next_sample(&mut self) -> f32 {
        let samples = self.kit.samples_for(self.tier);
        if self.position < samples.len() {
            let s = samples[self.position];
            self.position += 1;
            s
        } else {
            0.0
        }
    }

    #[inline]
    fn is_active(&self) -> bool {
        self.position < self.kit.samples_for(self.tier).len()
    }

    #[inline]
    fn envelope_level(&self) -> f32 {
        let len = self.kit.samples_for(self.tier).len().max(1);
        len.saturating_sub(self.position) as f32 / len as f32
    }
}

#[derive(Debug, Clone)]
enum VoiceSource {
    Dsp(DspVoice),
    Sample(SampleVoice),
}

impl VoiceSource {
    #[inline]
    fn next_sample(&mut self) -> f32 {
        match self {
            Self::Dsp(v) => v.next_sample(),
            Self::Sample(v) => v.next_sample(),
        }
    }

    #[inline]
    fn is_active(&self) -> bool {
        match self {
            Self::Dsp(v) => v.is_active(),
            Self::Sample(v) => v.is_active(),
        }
    }

    #[inline]
    fn envelope_level(&self) -> f32 {
        match self {
            Self::Dsp(v) => v.envelope_level(),
            Self::Sample(v) => v.envelope_level(),
        }
    }
}

#[derive(Debug, Clone)]
struct ActiveVoice {
    source: VoiceSource,
    is_subdivision: bool,
}

/// Pre-allocated polyphonic voice mixer with smoothed Master / Beat / Subdivision buses
/// and master soft-clipping.
///
/// Never allocates heap memory; safe to run inside a real-time audio callback (provided
/// any custom [`SampleKitData`] `Arc` is also retained on the control thread so the
/// audio callback never drops the final reference).
#[derive(Debug, Clone)]
pub struct VoicePool {
    voices: [Option<ActiveVoice>; VOICE_POOL_SIZE],
    kit: SoundKit,
    sample_rate: u32,
    master_gain: SmoothedGain,
    beat_gain: SmoothedGain,
    subdivision_gain: SmoothedGain,
    mute_gain: SmoothedGain,
}

impl VoicePool {
    pub fn new(sample_rate: u32) -> Self {
        Self::with_kit_and_mix(sample_rate, SoundKit::default(), MixVolumes::default())
    }

    pub fn with_kit_and_mix(sample_rate: u32, kit: SoundKit, mix: MixVolumes) -> Self {
        let mix = mix.clamped();
        Self {
            voices: std::array::from_fn(|_| None),
            kit,
            sample_rate: sample_rate.max(1),
            master_gain: SmoothedGain::new(mix.master, sample_rate),
            beat_gain: SmoothedGain::new(mix.beat, sample_rate),
            subdivision_gain: SmoothedGain::new(mix.subdivision, sample_rate),
            mute_gain: SmoothedGain::new(1.0, sample_rate),
        }
    }

    /// Replaces the active **Sound Kit** immediately for all subsequent pulses.
    /// Already-ringing voices finish decaying cleanly without abrupt truncation.
    pub fn set_kit(&mut self, kit: SoundKit) {
        self.kit = kit;
    }

    pub fn kit(&self) -> &SoundKit {
        &self.kit
    }

    /// Triggers a voice for `(accent, is_subdivision)` into a free slot,
    /// stealing the quietest active slot if the pool is full.
    pub fn trigger(&mut self, accent: Accent, is_subdivision: bool) {
        let Some(tier) = ClickTier::from_pulse(accent, is_subdivision) else {
            return;
        };

        let source = match &self.kit {
            SoundKit::Builtin(kit) => {
                VoiceSource::Dsp(DspVoice::trigger(*kit, tier, self.sample_rate))
            }
            SoundKit::Custom(data) => match SampleVoice::trigger(data, tier) {
                Some(voice) => VoiceSource::Sample(voice),
                None => return,
            },
        };
        let voice = ActiveVoice {
            source,
            is_subdivision,
        };

        if let Some(slot) = self.voices.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(voice);
            return;
        }

        // All slots occupied: steal the quietest active voice.
        let mut quietest_idx = 0;
        let mut quietest_level = f32::INFINITY;
        for (idx, slot) in self.voices.iter().enumerate() {
            if let Some(active) = slot {
                let level = active.source.envelope_level();
                if level < quietest_level {
                    quietest_level = level;
                    quietest_idx = idx;
                }
            }
        }
        self.voices[quietest_idx] = Some(voice);
    }

    pub fn set_muted(&mut self, muted: bool) {
        let snap = self.active_count() == 0;
        self.mute_gain
            .set_target(if muted { 0.0 } else { 1.0 }, snap);
    }

    pub fn set_master_gain(&mut self, gain: f32) {
        let snap = self.active_count() == 0;
        self.master_gain.set_target(clamp_gain(gain), snap);
    }

    pub fn set_beat_gain(&mut self, gain: f32) {
        let snap = self.active_count() == 0;
        self.beat_gain.set_target(clamp_gain(gain), snap);
    }

    pub fn set_subdivision_gain(&mut self, gain: f32) {
        let snap = self.active_count() == 0;
        self.subdivision_gain.set_target(clamp_gain(gain), snap);
    }

    /// Returns the number of currently active voices.
    pub fn active_count(&self) -> usize {
        self.voices.iter().filter(|slot| slot.is_some()).count()
    }

    /// Mixes all active voices for the next frame with smoothed Master / Beat / Subdivision
    /// gains and master soft-clipping.
    #[inline]
    pub fn next_sample(&mut self) -> f32 {
        let mut beat_sum = 0.0_f32;
        let mut sub_sum = 0.0_f32;
        for slot in &mut self.voices {
            if let Some(voice) = slot {
                let s = voice.source.next_sample();
                if voice.is_subdivision {
                    sub_sum += s;
                } else {
                    beat_sum += s;
                }
                if !voice.source.is_active() {
                    *slot = None;
                }
            }
        }

        let beat_g = self.beat_gain.next();
        let sub_g = self.subdivision_gain.next();
        let master_g = self.master_gain.next();
        let mute_g = self.mute_gain.next();

        let mixed = (beat_sum * beat_g + sub_sum * sub_g) * master_g * mute_g;
        if mixed == 0.0 { 0.0 } else { soft_clip(mixed) }
    }
}

/// Smooth hyperbolic-tangent soft-clipper bounded to `[-1.0, 1.0]`.
#[inline]
pub fn soft_clip(sample: f32) -> f32 {
    sample.tanh()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dc_custom_kit(level: f32, frames: usize) -> SoundKit {
        let buf = vec![level; frames].into_boxed_slice();
        SoundKit::Custom(Arc::new(SampleKitData {
            id: "dc".to_owned(),
            display_name: "DC".to_owned(),
            sample_rate: 48_000,
            strong: buf.clone(),
            medium: buf.clone(),
            soft: buf.clone(),
            subdivision: Some(buf),
        }))
    }

    #[test]
    fn pool_supports_full_polyphony_and_retires_voices() {
        let mut pool = VoicePool::new(48_000);
        for _ in 0..VOICE_POOL_SIZE {
            pool.trigger(Accent::Strong, false);
        }
        assert_eq!(pool.active_count(), VOICE_POOL_SIZE);

        // Triggering one more steals a voice without panicking or exceeding capacity.
        pool.trigger(Accent::Soft, false);
        assert_eq!(pool.active_count(), VOICE_POOL_SIZE);

        for _ in 0..48_000 {
            let s = pool.next_sample();
            assert!(
                (-1.0..=1.0).contains(&s),
                "soft-clipped output must stay within [-1.0, 1.0], got {s}"
            );
        }
        assert_eq!(pool.active_count(), 0);
    }

    #[test]
    fn soft_clipper_prevents_harsh_clipping_under_heavy_stacking() {
        let mut pool = VoicePool::new(48_000);
        pool.set_master_gain(2.0);
        for _ in 0..VOICE_POOL_SIZE {
            pool.trigger(Accent::Strong, false);
        }

        let mut max_abs = 0.0_f32;
        for _ in 0..512 {
            let s = pool.next_sample();
            assert!(s.is_finite());
            assert!(
                (-1.0..=1.0).contains(&s),
                "tanh soft-clipper must stay within [-1.0, 1.0], got {s}"
            );
            max_abs = max_abs.max(s.abs());
        }
        assert!(max_abs > 0.9);
    }

    #[test]
    fn muted_pool_outputs_silence_while_still_retiring_voices() {
        let mut pool = VoicePool::new(48_000);
        pool.set_muted(true);
        pool.trigger(Accent::Strong, false);
        assert_eq!(pool.active_count(), 1);

        for _ in 0..48_000 {
            assert_eq!(pool.next_sample(), 0.0);
        }
        assert_eq!(pool.active_count(), 0);
    }

    #[test]
    fn beat_subdivision_and_master_volumes_scale_independently() {
        let kit = dc_custom_kit(0.5, 512);

        // Beat muted, Subdivision audible.
        let mut pool = VoicePool::with_kit_and_mix(
            48_000,
            kit.clone(),
            MixVolumes {
                master: 1.0,
                beat: 0.0,
                subdivision: 0.5,
            },
        );
        pool.trigger(Accent::Strong, false);
        assert_eq!(pool.next_sample(), 0.0);
        pool.trigger(Accent::Soft, true);
        let s = pool.next_sample();
        assert!((s - soft_clip(0.25)).abs() < 1e-5, "got {s}");

        // Master scales both buses.
        let mut pool2 = VoicePool::with_kit_and_mix(
            48_000,
            kit,
            MixVolumes {
                master: 0.5,
                beat: 1.0,
                subdivision: 0.0,
            },
        );
        pool2.trigger(Accent::Strong, false);
        pool2.trigger(Accent::Soft, true);
        let s2 = pool2.next_sample();
        assert!((s2 - soft_clip(0.25)).abs() < 1e-5, "got {s2}");
    }

    #[test]
    fn real_time_volume_changes_ramp_smoothly_without_clicks_or_pops() {
        let mut pool =
            VoicePool::with_kit_and_mix(48_000, dc_custom_kit(0.8, 4_000), MixVolumes::default());
        pool.trigger(Accent::Strong, false);
        let before = pool.next_sample();
        assert!(before > 0.6);

        // Slam master gain to zero mid-voice.
        pool.set_master_gain(0.0);
        let mut prev = before;
        let mut max_step = 0.0_f32;
        for _ in 0..2_500 {
            let cur = pool.next_sample();
            max_step = max_step.max((cur - prev).abs());
            prev = cur;
        }
        assert!(
            max_step < 0.01,
            "sudden gain step produced click/pop delta {max_step}"
        );
        assert!(
            prev.abs() < 1e-4,
            "gain ramp should settle near silence, got {prev}"
        );
    }
}
