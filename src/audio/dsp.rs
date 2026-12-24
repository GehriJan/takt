use std::f32::consts::TAU;

use crate::domain::Accent;

/// Threshold below which a decaying voice is considered silent and retired.
const SILENCE_THRESHOLD: f32 = 1e-4;

/// A single synthesized **Woodblock** voice rendered purely with damped resonant
/// modes and a brief mallet-strike transient.
///
/// `Copy` and stack-allocated so triggering or retiring voices never allocates.
#[derive(Debug, Clone, Copy)]
pub struct WoodblockVoice {
    phase1: f32,
    inc1: f32,
    env1: f32,
    decay1: f32,

    phase2: f32,
    inc2: f32,
    env2: f32,
    decay2: f32,

    trans_phase: f32,
    trans_inc: f32,
    trans_env: f32,
    trans_decay: f32,

    attack_pos: u32,
    attack_len: u32,
    gain: f32,
}

impl WoodblockVoice {
    /// Creates a new Woodblock voice for the given audible [`Accent`] and sample rate.
    /// Returns `None` for [`Accent::Mute`].
    pub fn trigger(accent: Accent, sample_rate: u32) -> Option<Self> {
        let sr = sample_rate.max(1) as f32;
        let (f1, f2, f_trans, tau1_ms, tau2_ms, tau_trans_ms, overtone_mix, trans_mix, gain) =
            match accent {
                Accent::Strong => (
                    1180.0_f32, 1785.0_f32, 3400.0_f32, 26.0, 14.0, 1.2, 0.35, 0.28, 0.90,
                ),
                Accent::Medium => (
                    940.0_f32, 1420.0_f32, 2800.0_f32, 23.0, 12.0, 1.1, 0.32, 0.22, 0.72,
                ),
                Accent::Soft => (
                    780.0_f32, 1180.0_f32, 2300.0_f32, 20.0, 10.0, 1.0, 0.28, 0.18, 0.56,
                ),
                Accent::Mute => return None,
            };

        let decay1 = (-1000.0 / (tau1_ms * sr)).exp();
        let decay2 = (-1000.0 / (tau2_ms * sr)).exp();
        let trans_decay = (-1000.0 / (tau_trans_ms * sr)).exp();
        // Short 0.4 ms linear attack avoids harsh step clicks while preserving percussive snap.
        let attack_len = ((sr * 0.0004).round() as u32).max(1);

        Some(Self {
            phase1: 0.0,
            inc1: TAU * f1 / sr,
            env1: 1.0,
            decay1,
            phase2: 0.0,
            inc2: TAU * f2 / sr,
            env2: overtone_mix,
            decay2,
            trans_phase: 0.0,
            trans_inc: TAU * f_trans / sr,
            trans_env: trans_mix,
            trans_decay,
            attack_pos: 0,
            attack_len,
            gain,
        })
    }

    /// Generates the next audio sample and advances internal oscillator/envelope state.
    #[inline]
    pub fn next_sample(&mut self) -> f32 {
        let attack = if self.attack_pos < self.attack_len {
            let ramp = self.attack_pos as f32 / self.attack_len as f32;
            self.attack_pos += 1;
            ramp
        } else {
            1.0
        };

        let body = self.phase1.sin() * self.env1 + self.phase2.sin() * self.env2;
        let transient = self.trans_phase.sin() * self.trans_env;

        self.phase1 = wrap_phase(self.phase1 + self.inc1);
        self.phase2 = wrap_phase(self.phase2 + self.inc2);
        self.trans_phase = wrap_phase(self.trans_phase + self.trans_inc);

        self.env1 *= self.decay1;
        self.env2 *= self.decay2;
        self.trans_env *= self.trans_decay;

        (body + transient) * attack * self.gain
    }

    /// Returns `true` while the voice still has audible energy.
    #[inline]
    pub fn is_active(&self) -> bool {
        self.env1 > SILENCE_THRESHOLD
            || self.env2 > SILENCE_THRESHOLD
            || self.trans_env > SILENCE_THRESHOLD
    }

    /// Approximate remaining amplitude, used to pick the quietest voice when stealing.
    #[inline]
    pub fn envelope_level(&self) -> f32 {
        (self.env1 + self.env2 + self.trans_env) * self.gain
    }
}

#[inline]
fn wrap_phase(phase: f32) -> f32 {
    if phase >= TAU { phase - TAU } else { phase }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mute_does_not_spawn_voice() {
        assert!(WoodblockVoice::trigger(Accent::Mute, 48_000).is_none());
    }

    #[test]
    fn woodblock_voice_produces_energy_and_decays_to_silence() {
        let mut voice = WoodblockVoice::trigger(Accent::Strong, 48_000).unwrap();
        let mut peak = 0.0_f32;
        let mut samples = 0usize;

        while voice.is_active() && samples < 48_000 {
            let s = voice.next_sample().abs();
            if s > peak {
                peak = s;
            }
            samples += 1;
        }

        assert!(peak > 0.5, "expected audible woodblock peak, got {peak}");
        assert!(
            !voice.is_active(),
            "voice should decay below threshold within 1 second"
        );
    }

    #[test]
    fn strong_accent_is_louder_than_soft_accent() {
        let peak_for = |accent: Accent| {
            let mut v = WoodblockVoice::trigger(accent, 48_000).unwrap();
            (0..2048)
                .map(|_| v.next_sample().abs())
                .fold(0.0_f32, f32::max)
        };

        assert!(peak_for(Accent::Strong) > peak_for(Accent::Medium));
        assert!(peak_for(Accent::Medium) > peak_for(Accent::Soft));
    }
}
