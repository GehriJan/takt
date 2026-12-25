use std::f32::consts::TAU;
use std::fmt;

use crate::domain::Accent;

/// Threshold below which a decaying voice is considered silent and retired.
const SILENCE_THRESHOLD: f32 = 1e-4;

/// Audible role of a triggered pulse inside a **Sound Kit**.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClickTier {
    Strong,
    Medium,
    Soft,
    Subdivision,
}

impl ClickTier {
    /// Maps a scheduled pulse's [`Accent`] and subdivision flag to its [`ClickTier`].
    /// Returns `None` for muted base pulses.
    #[inline]
    pub const fn from_pulse(accent: Accent, is_subdivision: bool) -> Option<Self> {
        if is_subdivision {
            Some(Self::Subdivision)
        } else {
            match accent {
                Accent::Strong => Some(Self::Strong),
                Accent::Medium => Some(Self::Medium),
                Accent::Soft => Some(Self::Soft),
                Accent::Mute => None,
            }
        }
    }
}

/// Built-in zero-asset DSP **Sound Kits**.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BuiltinKit {
    #[default]
    Woodblock,
    Mechanical,
    Digital,
    Percussion,
}

impl BuiltinKit {
    /// All built-in DSP kits in presentation order.
    pub const ALL: [Self; 4] = [
        Self::Woodblock,
        Self::Mechanical,
        Self::Digital,
        Self::Percussion,
    ];

    /// Canonical lowercase identifier used in CLI flags and config files.
    #[inline]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Woodblock => "woodblock",
            Self::Mechanical => "mechanical",
            Self::Digital => "digital",
            Self::Percussion => "percussion",
        }
    }

    /// Human-readable display name.
    #[inline]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Woodblock => "Woodblock",
            Self::Mechanical => "Mechanical",
            Self::Digital => "Digital",
            Self::Percussion => "Percussion",
        }
    }

    /// Parses a built-in kit name case-insensitively.
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "woodblock" => Some(Self::Woodblock),
            "mechanical" => Some(Self::Mechanical),
            "digital" => Some(Self::Digital),
            "percussion" => Some(Self::Percussion),
            _ => None,
        }
    }
}

impl fmt::Display for BuiltinKit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

#[derive(Debug, Clone, Copy)]
struct VoiceParams {
    f1: f32,
    f2: f32,
    f_trans: f32,
    tau1_ms: f32,
    tau2_ms: f32,
    tau_trans_ms: f32,
    overtone_mix: f32,
    trans_mix: f32,
    noise_mix: f32,
    noise_tau_ms: f32,
    /// One-pole RC high-pass cutoff frequency on noise in Hz (`0.0` = unfiltered white noise).
    noise_hp_hz: f32,
    attack_ms: f32,
    gain: f32,
    noise_seed: u32,
}

impl VoiceParams {
    const fn for_kit(kit: BuiltinKit, tier: ClickTier) -> Self {
        match kit {
            BuiltinKit::Woodblock => match tier {
                ClickTier::Strong => Self {
                    f1: 1180.0,
                    f2: 1785.0,
                    f_trans: 3400.0,
                    tau1_ms: 26.0,
                    tau2_ms: 14.0,
                    tau_trans_ms: 1.2,
                    overtone_mix: 0.35,
                    trans_mix: 0.28,
                    noise_mix: 0.0,
                    noise_tau_ms: 1.0,
                    noise_hp_hz: 0.0,
                    attack_ms: 0.4,
                    gain: 0.90,
                    noise_seed: 1,
                },
                ClickTier::Medium => Self {
                    f1: 940.0,
                    f2: 1420.0,
                    f_trans: 2800.0,
                    tau1_ms: 23.0,
                    tau2_ms: 12.0,
                    tau_trans_ms: 1.1,
                    overtone_mix: 0.32,
                    trans_mix: 0.22,
                    noise_mix: 0.0,
                    noise_tau_ms: 1.0,
                    noise_hp_hz: 0.0,
                    attack_ms: 0.4,
                    gain: 0.72,
                    noise_seed: 2,
                },
                ClickTier::Soft => Self {
                    f1: 780.0,
                    f2: 1180.0,
                    f_trans: 2300.0,
                    tau1_ms: 20.0,
                    tau2_ms: 10.0,
                    tau_trans_ms: 1.0,
                    overtone_mix: 0.28,
                    trans_mix: 0.18,
                    noise_mix: 0.0,
                    noise_tau_ms: 1.0,
                    noise_hp_hz: 0.0,
                    attack_ms: 0.4,
                    gain: 0.56,
                    noise_seed: 3,
                },
                ClickTier::Subdivision => Self {
                    f1: 1480.0,
                    f2: 2240.0,
                    f_trans: 3800.0,
                    tau1_ms: 11.0,
                    tau2_ms: 6.0,
                    tau_trans_ms: 0.8,
                    overtone_mix: 0.22,
                    trans_mix: 0.16,
                    noise_mix: 0.0,
                    noise_tau_ms: 1.0,
                    noise_hp_hz: 0.0,
                    attack_ms: 0.35,
                    gain: 0.38,
                    noise_seed: 4,
                },
            },
            BuiltinKit::Mechanical => match tier {
                ClickTier::Strong => Self {
                    f1: 920.0,
                    f2: 2620.0,
                    f_trans: 4400.0,
                    tau1_ms: 9.5,
                    tau2_ms: 4.5,
                    tau_trans_ms: 0.9,
                    overtone_mix: 0.42,
                    trans_mix: 0.24,
                    noise_mix: 0.42,
                    noise_tau_ms: 2.0,
                    noise_hp_hz: 3200.0,
                    attack_ms: 0.25,
                    gain: 0.88,
                    noise_seed: 0x1A2B_3C4D,
                },
                ClickTier::Medium => Self {
                    f1: 760.0,
                    f2: 2210.0,
                    f_trans: 3800.0,
                    tau1_ms: 8.5,
                    tau2_ms: 4.0,
                    tau_trans_ms: 0.85,
                    overtone_mix: 0.36,
                    trans_mix: 0.20,
                    noise_mix: 0.36,
                    noise_tau_ms: 1.8,
                    noise_hp_hz: 2800.0,
                    attack_ms: 0.25,
                    gain: 0.70,
                    noise_seed: 0x2B3C_4D5E,
                },
                ClickTier::Soft => Self {
                    f1: 620.0,
                    f2: 1840.0,
                    f_trans: 3200.0,
                    tau1_ms: 7.5,
                    tau2_ms: 3.5,
                    tau_trans_ms: 0.8,
                    overtone_mix: 0.30,
                    trans_mix: 0.16,
                    noise_mix: 0.30,
                    noise_tau_ms: 1.5,
                    noise_hp_hz: 2400.0,
                    attack_ms: 0.25,
                    gain: 0.54,
                    noise_seed: 0x3C4D_5E6F,
                },
                ClickTier::Subdivision => Self {
                    f1: 1280.0,
                    f2: 3150.0,
                    f_trans: 4800.0,
                    tau1_ms: 4.5,
                    tau2_ms: 2.5,
                    tau_trans_ms: 0.6,
                    overtone_mix: 0.25,
                    trans_mix: 0.14,
                    noise_mix: 0.26,
                    noise_tau_ms: 1.2,
                    noise_hp_hz: 4500.0,
                    attack_ms: 0.2,
                    gain: 0.36,
                    noise_seed: 0x4D5E_6F70,
                },
            },
            BuiltinKit::Digital => match tier {
                ClickTier::Strong => Self {
                    f1: 1760.0,
                    f2: 0.0,
                    f_trans: 0.0,
                    tau1_ms: 16.0,
                    tau2_ms: 1.0,
                    tau_trans_ms: 1.0,
                    overtone_mix: 0.0,
                    trans_mix: 0.0,
                    noise_mix: 0.0,
                    noise_tau_ms: 1.0,
                    noise_hp_hz: 0.0,
                    attack_ms: 0.35,
                    gain: 0.82,
                    noise_seed: 1,
                },
                ClickTier::Medium => Self {
                    f1: 1318.5,
                    f2: 0.0,
                    f_trans: 0.0,
                    tau1_ms: 14.0,
                    tau2_ms: 1.0,
                    tau_trans_ms: 1.0,
                    overtone_mix: 0.0,
                    trans_mix: 0.0,
                    noise_mix: 0.0,
                    noise_tau_ms: 1.0,
                    noise_hp_hz: 0.0,
                    attack_ms: 0.35,
                    gain: 0.65,
                    noise_seed: 2,
                },
                ClickTier::Soft => Self {
                    f1: 880.0,
                    f2: 0.0,
                    f_trans: 0.0,
                    tau1_ms: 12.0,
                    tau2_ms: 1.0,
                    tau_trans_ms: 1.0,
                    overtone_mix: 0.0,
                    trans_mix: 0.0,
                    noise_mix: 0.0,
                    noise_tau_ms: 1.0,
                    noise_hp_hz: 0.0,
                    attack_ms: 0.35,
                    gain: 0.50,
                    noise_seed: 3,
                },
                ClickTier::Subdivision => Self {
                    f1: 1046.5,
                    f2: 0.0,
                    f_trans: 0.0,
                    tau1_ms: 8.5,
                    tau2_ms: 1.0,
                    tau_trans_ms: 1.0,
                    overtone_mix: 0.0,
                    trans_mix: 0.0,
                    noise_mix: 0.0,
                    noise_tau_ms: 1.0,
                    noise_hp_hz: 0.0,
                    attack_ms: 0.3,
                    gain: 0.34,
                    noise_seed: 4,
                },
            },
            BuiltinKit::Percussion => match tier {
                // Woody rimshot / sidestick punch + crisp snap
                ClickTier::Strong => Self {
                    f1: 410.0,
                    f2: 1850.0,
                    f_trans: 3100.0,
                    tau1_ms: 24.0,
                    tau2_ms: 11.0,
                    tau_trans_ms: 1.8,
                    overtone_mix: 0.45,
                    trans_mix: 0.25,
                    noise_mix: 0.48,
                    noise_tau_ms: 5.5,
                    noise_hp_hz: 2800.0,
                    attack_ms: 0.3,
                    gain: 0.90,
                    noise_seed: 0x5E6F_7081,
                },
                // Crisp rim tap
                ClickTier::Medium => Self {
                    f1: 640.0,
                    f2: 2150.0,
                    f_trans: 3500.0,
                    tau1_ms: 16.0,
                    tau2_ms: 8.5,
                    tau_trans_ms: 1.4,
                    overtone_mix: 0.38,
                    trans_mix: 0.18,
                    noise_mix: 0.35,
                    noise_tau_ms: 4.0,
                    noise_hp_hz: 3600.0,
                    attack_ms: 0.3,
                    gain: 0.70,
                    noise_seed: 0x6F70_8192,
                },
                // Soft warm muted tap
                ClickTier::Soft => Self {
                    f1: 320.0,
                    f2: 980.0,
                    f_trans: 1900.0,
                    tau1_ms: 14.0,
                    tau2_ms: 7.0,
                    tau_trans_ms: 1.0,
                    overtone_mix: 0.24,
                    trans_mix: 0.10,
                    noise_mix: 0.18,
                    noise_tau_ms: 3.0,
                    noise_hp_hz: 1600.0,
                    attack_ms: 0.4,
                    gain: 0.54,
                    noise_seed: 0x7081_92A3,
                },
                // Light closed-hat / shaker tick
                ClickTier::Subdivision => Self {
                    f1: 4200.0,
                    f2: 6100.0,
                    f_trans: 0.0,
                    tau1_ms: 5.0,
                    tau2_ms: 3.5,
                    tau_trans_ms: 1.0,
                    overtone_mix: 0.20,
                    trans_mix: 0.0,
                    noise_mix: 0.75,
                    noise_tau_ms: 9.0,
                    noise_hp_hz: 7000.0,
                    attack_ms: 0.4,
                    gain: 0.36,
                    noise_seed: 0x8192_A3B4,
                },
            },
        }
    }
}

/// A single synthesized DSP voice rendered purely with damped resonant modes,
/// a brief strike transient, and an optional high-passed noise burst.
///
/// `Copy` and stack-allocated so triggering or retiring voices never allocates.
#[derive(Debug, Clone, Copy)]
pub struct DspVoice {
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

    noise_env: f32,
    noise_decay: f32,
    noise_hp: f32,
    noise_prev_raw: f32,
    noise_prev_hp: f32,
    rng_state: u32,

    attack_pos: u32,
    attack_len: u32,
    gain: f32,
}

impl DspVoice {
    /// Creates a new DSP voice for the given [`BuiltinKit`], [`ClickTier`], and sample rate.
    pub fn trigger(kit: BuiltinKit, tier: ClickTier, sample_rate: u32) -> Self {
        let sr = sample_rate.max(1) as f32;
        let p = VoiceParams::for_kit(kit, tier);

        let decay1 = (-1000.0 / (p.tau1_ms * sr)).exp();
        let decay2 = (-1000.0 / (p.tau2_ms * sr)).exp();
        let trans_decay = (-1000.0 / (p.tau_trans_ms * sr)).exp();
        let noise_decay = (-1000.0 / (p.noise_tau_ms * sr)).exp();
        let noise_hp = if p.noise_hp_hz > 0.0 {
            sr / (sr + TAU * p.noise_hp_hz)
        } else {
            0.0
        };
        let attack_len = ((sr * p.attack_ms * 0.001).round() as u32).max(1);

        Self {
            phase1: 0.0,
            inc1: TAU * p.f1 / sr,
            env1: if p.f1 > 0.0 { 1.0 } else { 0.0 },
            decay1,
            phase2: 0.0,
            inc2: TAU * p.f2 / sr,
            env2: p.overtone_mix,
            decay2,
            trans_phase: 0.0,
            trans_inc: TAU * p.f_trans / sr,
            trans_env: p.trans_mix,
            trans_decay,
            noise_env: p.noise_mix,
            noise_decay,
            noise_hp,
            noise_prev_raw: 0.0,
            noise_prev_hp: 0.0,
            rng_state: p.noise_seed.max(1),
            attack_pos: 0,
            attack_len,
            gain: p.gain,
        }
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

        let mut sig = if self.env1 > SILENCE_THRESHOLD {
            let s = self.phase1.sin() * self.env1;
            self.phase1 = wrap_phase(self.phase1 + self.inc1);
            self.env1 *= self.decay1;
            if self.env1 <= SILENCE_THRESHOLD {
                self.env1 = 0.0;
            }
            s
        } else {
            0.0
        };
        if self.env2 > SILENCE_THRESHOLD {
            sig += self.phase2.sin() * self.env2;
            self.phase2 = wrap_phase(self.phase2 + self.inc2);
            self.env2 *= self.decay2;
            if self.env2 <= SILENCE_THRESHOLD {
                self.env2 = 0.0;
            }
        }
        if self.trans_env > SILENCE_THRESHOLD {
            sig += self.trans_phase.sin() * self.trans_env;
            self.trans_phase = wrap_phase(self.trans_phase + self.trans_inc);
            self.trans_env *= self.trans_decay;
            if self.trans_env <= SILENCE_THRESHOLD {
                self.trans_env = 0.0;
            }
        }
        if self.noise_env > SILENCE_THRESHOLD {
            let raw = next_white_noise(&mut self.rng_state);
            let noise = if self.noise_hp > 0.0 {
                let hp = self.noise_hp * (self.noise_prev_hp + raw - self.noise_prev_raw);
                self.noise_prev_raw = raw;
                self.noise_prev_hp = hp;
                hp
            } else {
                raw
            };
            sig += noise * self.noise_env;
            self.noise_env *= self.noise_decay;
            if self.noise_env <= SILENCE_THRESHOLD {
                self.noise_env = 0.0;
            }
        }

        sig * attack * self.gain
    }

    /// Returns `true` while the voice still has audible energy.
    #[inline]
    pub fn is_active(&self) -> bool {
        self.env1 > SILENCE_THRESHOLD
            || self.env2 > SILENCE_THRESHOLD
            || self.trans_env > SILENCE_THRESHOLD
            || self.noise_env > SILENCE_THRESHOLD
    }

    /// Approximate remaining amplitude, used to pick the quietest voice when stealing.
    #[inline]
    pub fn envelope_level(&self) -> f32 {
        (self.env1 + self.env2 + self.trans_env + self.noise_env) * self.gain
    }
}

#[inline]
fn wrap_phase(phase: f32) -> f32 {
    if phase >= TAU { phase - TAU } else { phase }
}

/// Deterministic xorshift32 white noise in `[-1.0, 1.0]`.
#[inline]
fn next_white_noise(state: &mut u32) -> f32 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    (x as f32 / (u32::MAX as f32 * 0.5)) - 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(kit: BuiltinKit, tier: ClickTier, len: usize) -> Vec<f32> {
        let mut voice = DspVoice::trigger(kit, tier, 48_000);
        (0..len).map(|_| voice.next_sample()).collect()
    }

    #[test]
    fn mute_base_pulse_produces_no_click_tier_while_subdivision_always_sounds() {
        assert_eq!(ClickTier::from_pulse(Accent::Mute, false), None);
        assert_eq!(
            ClickTier::from_pulse(Accent::Mute, true),
            Some(ClickTier::Subdivision)
        );
        assert_eq!(
            ClickTier::from_pulse(Accent::Strong, false),
            Some(ClickTier::Strong)
        );
    }

    #[test]
    fn all_four_builtin_kits_parse_and_decay_cleanly_across_all_tiers() {
        for kit in BuiltinKit::ALL {
            assert_eq!(BuiltinKit::from_name(kit.id()), Some(kit));
            assert_eq!(BuiltinKit::from_name(kit.display_name()), Some(kit));

            for tier in [
                ClickTier::Strong,
                ClickTier::Medium,
                ClickTier::Soft,
                ClickTier::Subdivision,
            ] {
                let mut voice = DspVoice::trigger(kit, tier, 48_000);
                let mut peak = 0.0_f32;
                let mut samples = 0usize;
                while voice.is_active() && samples < 48_000 {
                    let s = voice.next_sample();
                    assert!(s.is_finite(), "{kit} {tier:?} produced non-finite sample");
                    peak = peak.max(s.abs());
                    samples += 1;
                }
                assert!(peak > 0.15, "{kit} {tier:?} peak too quiet: {peak}");
                assert!(
                    !voice.is_active(),
                    "{kit} {tier:?} failed to decay within 1 second"
                );
            }
        }
    }

    #[test]
    fn accent_ordering_strong_gt_medium_gt_soft_holds_for_every_builtin_kit() {
        let peak_of = |kit, tier| {
            render(kit, tier, 2048)
                .into_iter()
                .map(f32::abs)
                .fold(0.0_f32, f32::max)
        };

        for kit in BuiltinKit::ALL {
            let strong = peak_of(kit, ClickTier::Strong);
            let medium = peak_of(kit, ClickTier::Medium);
            let soft = peak_of(kit, ClickTier::Soft);
            assert!(
                strong > medium && medium > soft,
                "{kit}: expected Strong ({strong}) > Medium ({medium}) > Soft ({soft})"
            );
        }
    }

    #[test]
    fn builtin_kits_produce_mutually_distinct_waveforms() {
        let waves: Vec<Vec<f32>> = BuiltinKit::ALL
            .iter()
            .map(|&kit| render(kit, ClickTier::Strong, 1024))
            .collect();

        for i in 0..waves.len() {
            for j in (i + 1)..waves.len() {
                let rms_diff = (waves[i]
                    .iter()
                    .zip(&waves[j])
                    .map(|(a, b)| (a - b) * (a - b))
                    .sum::<f32>()
                    / waves[i].len() as f32)
                    .sqrt();
                assert!(
                    rms_diff > 0.1,
                    "{} and {} waveforms are too similar (rms_diff={rms_diff})",
                    BuiltinKit::ALL[i],
                    BuiltinKit::ALL[j]
                );
            }
        }
    }

    #[test]
    fn dsp_voice_flushes_decayed_envelopes_without_subnormals() {
        for kit in BuiltinKit::ALL {
            for tier in [
                ClickTier::Strong,
                ClickTier::Medium,
                ClickTier::Soft,
                ClickTier::Subdivision,
            ] {
                let mut voice = DspVoice::trigger(kit, tier, 48_000);
                while voice.is_active() {
                    let _ = voice.next_sample();
                    assert!(
                        !voice.env1.is_subnormal()
                            && !voice.env2.is_subnormal()
                            && !voice.trans_env.is_subnormal()
                            && !voice.noise_env.is_subnormal(),
                        "{kit} {tier:?} entered subnormal envelope state"
                    );
                }
            }
        }
    }

    #[test]
    fn noise_high_pass_makes_percussion_subdivision_brighter_than_soft_and_sample_rate_consistent()
    {
        // Measure normalized mean-square slope of the noise filter's response by comparing
        // average zero-crossing frequency (Hz) of the noise-only contribution across tiers/rates.
        let noise_zcr_hz = |tier: ClickTier, sample_rate: u32| -> f32 {
            let mut voice = DspVoice::trigger(BuiltinKit::Percussion, tier, sample_rate);
            // Isolate the noise branch to measure the high-pass filter directly.
            voice.env1 = 0.0;
            voice.env2 = 0.0;
            voice.trans_env = 0.0;
            voice.noise_env = 1.0;
            voice.noise_decay = 1.0;
            voice.attack_len = 1;
            voice.attack_pos = 1;
            let n = sample_rate as usize / 4; // 250 ms of filtered noise
            let mut prev = 0.0_f32;
            let mut crossings = 0usize;
            for i in 0..n {
                let s = voice.next_sample();
                if i > 0 && (prev <= 0.0) != (s <= 0.0) {
                    crossings += 1;
                }
                prev = s;
            }
            (crossings as f32 / 2.0) / (n as f32 / sample_rate as f32)
        };

        let soft_zcr_48k = noise_zcr_hz(ClickTier::Soft, 48_000);
        let sub_zcr_48k = noise_zcr_hz(ClickTier::Subdivision, 48_000);
        assert!(
            sub_zcr_48k > soft_zcr_48k + 1_000.0,
            "expected Percussion Subdivision HPF ({sub_zcr_48k:.0} Hz) to be brighter than Soft ({soft_zcr_48k:.0} Hz)"
        );

        // At 96 kHz vs 48 kHz, a fixed sample-rate-independent RC cutoff should keep the
        // filter coefficient consistent with its cutoff frequency rather than shifting 2x.
        let v48 = DspVoice::trigger(BuiltinKit::Percussion, ClickTier::Subdivision, 48_000);
        let v96 = DspVoice::trigger(BuiltinKit::Percussion, ClickTier::Subdivision, 96_000);
        assert!(
            v96.noise_hp > v48.noise_hp,
            "expected 96 kHz RC HPF alpha ({}) > 48 kHz alpha ({}) for same cutoff Hz",
            v96.noise_hp,
            v48.noise_hp
        );
    }
}
