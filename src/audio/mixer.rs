use crate::audio::dsp::{BuiltinKit, ClickTier, DspVoice};
use crate::domain::Accent;

/// Fixed polyphony limit for the pre-allocated voice pool on the audio thread.
pub const VOICE_POOL_SIZE: usize = 16;

/// Pre-allocated polyphonic voice mixer with master soft-clipping.
///
/// Never allocates heap memory; safe to run inside a real-time audio callback.
#[derive(Debug, Clone)]
pub struct VoicePool {
    voices: [Option<DspVoice>; VOICE_POOL_SIZE],
    master_gain: f32,
    muted: bool,
}

impl VoicePool {
    pub const fn new() -> Self {
        Self {
            voices: [None; VOICE_POOL_SIZE],
            master_gain: 1.0,
            muted: false,
        }
    }

    /// Triggers a voice for `accent` into a free slot, or steals the quietest slot if full.
    pub fn trigger(&mut self, accent: Accent, sample_rate: u32) {
        let Some(tier) = ClickTier::from_pulse(accent, false) else {
            return;
        };
        let voice = DspVoice::trigger(BuiltinKit::Woodblock, tier, sample_rate);

        if let Some(slot) = self.voices.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(voice);
            return;
        }

        // All slots occupied: steal the quietest active voice.
        let mut quietest_idx = 0;
        let mut quietest_level = f32::INFINITY;
        for (idx, slot) in self.voices.iter().enumerate() {
            if let Some(active) = slot {
                let level = active.envelope_level();
                if level < quietest_level {
                    quietest_level = level;
                    quietest_idx = idx;
                }
            }
        }
        self.voices[quietest_idx] = Some(voice);
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    pub fn set_master_gain(&mut self, gain: f32) {
        self.master_gain = gain.clamp(0.0, 2.0);
    }

    /// Returns the number of currently active voices.
    pub fn active_count(&self) -> usize {
        self.voices.iter().filter(|slot| slot.is_some()).count()
    }

    /// Mixes all active voices for the next frame and applies master soft-clipping.
    #[inline]
    pub fn next_sample(&mut self) -> f32 {
        let mut sum = 0.0_f32;
        for slot in &mut self.voices {
            if let Some(voice) = slot {
                sum += voice.next_sample();
                if !voice.is_active() {
                    *slot = None;
                }
            }
        }

        if self.muted {
            0.0
        } else {
            soft_clip(sum * self.master_gain)
        }
    }
}

impl Default for VoicePool {
    fn default() -> Self {
        Self::new()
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

    #[test]
    fn pool_supports_full_polyphony_and_retires_voices() {
        let mut pool = VoicePool::new();
        for _ in 0..VOICE_POOL_SIZE {
            pool.trigger(Accent::Strong, 48_000);
        }
        assert_eq!(pool.active_count(), VOICE_POOL_SIZE);

        // Triggering one more steals a voice without panicking or exceeding capacity.
        pool.trigger(Accent::Soft, 48_000);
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
        let mut pool = VoicePool::new();
        pool.set_master_gain(2.0);
        for _ in 0..VOICE_POOL_SIZE {
            pool.trigger(Accent::Strong, 48_000);
        }

        let mut max_abs = 0.0_f32;
        for _ in 0..512 {
            let s = pool.next_sample();
            assert!(s.is_finite());
            assert!(
                (-1.0..=1.0).contains(&s),
                "tanh soft-clipper must stay within [-1.0, 1.0], got {s}"
            );
            if s.abs() > max_abs {
                max_abs = s.abs();
            }
        }
        assert!(max_abs > 0.9);
    }

    #[test]
    fn muted_pool_outputs_silence_while_still_retiring_voices() {
        let mut pool = VoicePool::new();
        pool.set_muted(true);
        pool.trigger(Accent::Strong, 48_000);
        assert_eq!(pool.active_count(), 1);

        for _ in 0..48_000 {
            assert_eq!(pool.next_sample(), 0.0);
        }
        assert_eq!(pool.active_count(), 0);
    }
}
