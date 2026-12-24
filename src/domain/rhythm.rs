use std::fmt;
use thiserror::Error;

/// Maximum number of pulses in a single [`Bar`].
///
/// Storing pulses inline keeps [`Bar`] `Copy` and stack-allocated so passing a
/// [`Bar`] to the real-time audio thread never allocates or frees heap memory.
pub const MAX_BAR_PULSES: usize = 128;

/// Errors returned when constructing or validating musical domain values.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum DomainError {
    #[error("tempo {bpm} BPM is out of range (must be between {min} and {max} BPM)")]
    TempoOutOfRange { bpm: f64, min: f64, max: f64 },

    #[error(
        "invalid meter {numerator}/{denominator}: numerator must be 1..={max} and denominator a power of two (1..=32)"
    )]
    InvalidMeter {
        numerator: u8,
        denominator: u8,
        max: usize,
    },
}

/// Playback speed in beats per minute (BPM), always measured relative to a [`BeatUnit`].
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Tempo(f64);

impl Tempo {
    pub const MIN_BPM: f64 = 20.0;
    pub const MAX_BPM: f64 = 400.0;
    pub const DEFAULT_BPM: f64 = 120.0;

    /// Creates a validated [`Tempo`] within [`Self::MIN_BPM`]..=[`Self::MAX_BPM`].
    pub fn new(bpm: f64) -> Result<Self, DomainError> {
        if !bpm.is_finite() || !(Self::MIN_BPM..=Self::MAX_BPM).contains(&bpm) {
            return Err(DomainError::TempoOutOfRange {
                bpm,
                min: Self::MIN_BPM,
                max: Self::MAX_BPM,
            });
        }
        Ok(Self(bpm))
    }

    /// Returns the tempo value in beats per minute.
    #[inline]
    pub const fn bpm(self) -> f64 {
        self.0
    }
}

impl Default for Tempo {
    fn default() -> Self {
        Self(Self::DEFAULT_BPM)
    }
}

impl fmt::Display for Tempo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.1}", self.0)
    }
}

/// The note value to which [`Tempo`] applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BeatUnit {
    Whole,
    Half,
    DottedHalf,
    #[default]
    Quarter,
    DottedQuarter,
    Eighth,
    DottedEighth,
    Sixteenth,
}

impl BeatUnit {
    /// Duration of this beat unit measured in quarter notes.
    #[inline]
    pub const fn quarter_note_ratio(self) -> f64 {
        match self {
            Self::Whole => 4.0,
            Self::DottedHalf => 3.0,
            Self::Half => 2.0,
            Self::DottedQuarter => 1.5,
            Self::Quarter => 1.0,
            Self::DottedEighth => 0.75,
            Self::Eighth => 0.5,
            Self::Sixteenth => 0.25,
        }
    }
}

/// Dynamic emphasis of a single pulse inside a [`Bar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Accent {
    Strong,
    Medium,
    Soft,
    Mute,
}

impl Accent {
    /// Returns `true` if this accent level produces an audible click.
    #[inline]
    pub const fn is_audible(self) -> bool {
        !matches!(self, Self::Mute)
    }
}

/// Time signature of a [`Bar`] (for example `4/4`, `6/8`, or `7/8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Meter {
    numerator: u8,
    denominator: u8,
}

impl Meter {
    pub const FOUR_FOUR: Self = Self {
        numerator: 4,
        denominator: 4,
    };

    /// Creates a validated [`Meter`].
    pub fn new(numerator: u8, denominator: u8) -> Result<Self, DomainError> {
        let valid_num = numerator >= 1 && usize::from(numerator) <= MAX_BAR_PULSES;
        let valid_den = (1..=32).contains(&denominator) && denominator.is_power_of_two();
        if !valid_num || !valid_den {
            return Err(DomainError::InvalidMeter {
                numerator,
                denominator,
                max: MAX_BAR_PULSES,
            });
        }
        Ok(Self {
            numerator,
            denominator,
        })
    }

    #[inline]
    pub const fn numerator(self) -> u8 {
        self.numerator
    }

    #[inline]
    pub const fn denominator(self) -> u8 {
        self.denominator
    }

    /// Natural default [`BeatUnit`] for this meter.
    #[inline]
    pub const fn default_beat_unit(self) -> BeatUnit {
        match self.denominator {
            1 => BeatUnit::Whole,
            2 => BeatUnit::Half,
            4 => BeatUnit::Quarter,
            8 if self.numerator >= 6 && self.numerator.is_multiple_of(3) => BeatUnit::DottedQuarter,
            8 => BeatUnit::Eighth,
            16 => BeatUnit::Sixteenth,
            _ => BeatUnit::Quarter,
        }
    }
}

impl Default for Meter {
    fn default() -> Self {
        Self::FOUR_FOUR
    }
}

impl fmt::Display for Meter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.numerator, self.denominator)
    }
}

/// One complete rhythmic cycle defined by a [`Meter`], [`BeatUnit`], and per-pulse [`Accent`] pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bar {
    meter: Meter,
    beat_unit: BeatUnit,
    pulse_count: u8,
    accents: [Accent; MAX_BAR_PULSES],
}

impl Bar {
    /// Constructs a [`Bar`] for the given [`Meter`] with its default [`BeatUnit`] and
    /// Strong accent on Beat 1, Soft on all remaining Beats.
    pub fn new(meter: Meter) -> Self {
        let mut accents = [Accent::Soft; MAX_BAR_PULSES];
        accents[0] = Accent::Strong;
        Self {
            meter,
            beat_unit: meter.default_beat_unit(),
            pulse_count: meter.numerator(),
            accents,
        }
    }

    /// Default `4/4` [`Bar`] with Strong on Beat 1 and Soft on Beats 2–4.
    pub fn four_four() -> Self {
        Self::new(Meter::FOUR_FOUR)
    }

    #[inline]
    pub const fn meter(&self) -> Meter {
        self.meter
    }

    #[inline]
    pub const fn beat_unit(&self) -> BeatUnit {
        self.beat_unit
    }

    #[inline]
    pub const fn pulse_count(&self) -> u8 {
        self.pulse_count
    }

    #[inline]
    pub fn accents(&self) -> &[Accent] {
        &self.accents[..usize::from(self.pulse_count)]
    }

    #[inline]
    pub fn accent_at(&self, pulse_index: u8) -> Accent {
        if pulse_index < self.pulse_count {
            self.accents[usize::from(pulse_index)]
        } else {
            Accent::Mute
        }
    }

    /// Duration of one base pulse in [`BeatUnit`]s.
    #[inline]
    pub fn beat_units_per_pulse(&self) -> f64 {
        let quarter_notes_per_base_unit = 4.0 / f64::from(self.meter.denominator());
        quarter_notes_per_base_unit / self.beat_unit.quarter_note_ratio()
    }
}

impl Default for Bar {
    fn default() -> Self {
        Self::four_four()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tempo_accepts_valid_bounds_and_fractional_values() {
        assert_eq!(Tempo::new(20.0).unwrap().bpm(), 20.0);
        assert_eq!(Tempo::new(120.5).unwrap().bpm(), 120.5);
        assert_eq!(Tempo::new(400.0).unwrap().bpm(), 400.0);
    }

    #[test]
    fn tempo_rejects_out_of_range_and_non_finite_values() {
        assert!(Tempo::new(19.99).is_err());
        assert!(Tempo::new(400.01).is_err());
        assert!(Tempo::new(0.0).is_err());
        assert!(Tempo::new(-120.0).is_err());
        assert!(Tempo::new(f64::NAN).is_err());
        assert!(Tempo::new(f64::INFINITY).is_err());
    }

    #[test]
    fn default_four_four_bar_has_strong_downbeat_and_soft_remaining_beats() {
        let bar = Bar::four_four();
        assert_eq!(bar.meter(), Meter::FOUR_FOUR);
        assert_eq!(bar.beat_unit(), BeatUnit::Quarter);
        assert_eq!(
            bar.accents(),
            &[Accent::Strong, Accent::Soft, Accent::Soft, Accent::Soft]
        );
        assert_eq!(bar.beat_units_per_pulse(), 1.0);
    }

    #[test]
    fn meter_validation_rejects_invalid_values() {
        assert!(Meter::new(0, 4).is_err());
        assert!(Meter::new(4, 0).is_err());
        assert!(Meter::new(4, 3).is_err());
        assert!(Meter::new(4, 64).is_err());
        assert!(Meter::new(7, 8).is_ok());
    }
}
