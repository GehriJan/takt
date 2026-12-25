use std::fmt;
use std::str::FromStr;

use thiserror::Error;

/// Maximum number of base pulses in a single [`Bar`].
///
/// Storing pulses inline keeps [`Bar`] `Copy` and stack-allocated so passing a
/// [`Bar`] to the real-time audio thread never allocates or frees heap memory.
pub const MAX_BAR_PULSES: usize = 128;

/// Errors returned when constructing, parsing, or validating musical domain values.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum DomainError {
    #[error("tempo {bpm} BPM is out of range (must be between {min} and {max} BPM)")]
    TempoOutOfRange { bpm: f64, min: f64, max: f64 },

    #[error("invalid tempo '{0}': expected a number between {min} and {max}", min = Tempo::MIN_BPM, max = Tempo::MAX_BPM)]
    TempoSyntax(String),

    #[error(
        "invalid meter {numerator}/{denominator}: numerator must be 1..={max} and denominator a power of two (1..=32)"
    )]
    InvalidMeter {
        numerator: u8,
        denominator: u8,
        max: usize,
    },

    #[error("invalid meter '{0}': expected NUMERATOR/DENOMINATOR such as 4/4, 6/8, or 7/8")]
    MeterSyntax(String),

    #[error(
        "invalid beat unit '{0}': expected one of whole, half, dotted-half, quarter, dotted-quarter, eighth, dotted-eighth, sixteenth, thirty-second (or 1, 2, 2., 4, 4., 8, 8., 16, 32)"
    )]
    BeatUnitSyntax(String),

    #[error(
        "invalid grouping '{0}': expected Beat lengths in pulses joined by '+', such as 2+2+3 (total at most {max} pulses)",
        max = MAX_BAR_PULSES
    )]
    GroupingSyntax(String),

    #[error(
        "grouping {grouping} spans {grouping_pulses} pulses but meter {meter} has {meter_pulses}"
    )]
    GroupingMismatch {
        grouping: Grouping,
        grouping_pulses: u8,
        meter: Meter,
        meter_pulses: u8,
    },

    #[error(
        "invalid subdivision '{0}': expected pulses per base unit between 1 and {max}",
        max = Subdivision::MAX
    )]
    InvalidSubdivision(String),

    #[error(
        "invalid swing '{0}': expected a percentage between {min}% and {max}% (50% is straight)",
        min = Swing::MIN_PERCENT,
        max = Swing::MAX_PERCENT
    )]
    InvalidSwing(String),

    #[error("expected {expected} accents for this bar, got {actual}")]
    AccentCountMismatch { expected: u8, actual: usize },

    #[error(
        "invalid accent pattern '{0}': use digits 3 (Strong), 2 (Medium), 1 (Soft), or 0 (Mute)"
    )]
    AccentSyntax(String),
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

    /// Creates a [`Tempo`] rounded to `0.1` BPM precision and clamped to
    /// [`Self::MIN_BPM`]..=[`Self::MAX_BPM`].
    #[inline]
    pub fn from_bpm_clamped(bpm: f64) -> Self {
        if !bpm.is_finite() {
            return Self::default();
        }
        let rounded = (bpm * 10.0).round() / 10.0;
        Self(rounded.clamp(Self::MIN_BPM, Self::MAX_BPM))
    }

    /// Returns a new [`Tempo`] adjusted by `delta_bpm`, rounded to `0.1` BPM and clamped
    /// to [`Self::MIN_BPM`]..=[`Self::MAX_BPM`].
    #[inline]
    #[must_use]
    pub fn adjusted(self, delta_bpm: f64) -> Self {
        Self::from_bpm_clamped(self.0 + delta_bpm)
    }
}

impl FromStr for Tempo {
    type Err = DomainError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let trimmed = raw.trim();
        let bpm: f64 = trimmed
            .parse()
            .map_err(|_| DomainError::TempoSyntax(raw.to_owned()))?;
        // Validate range before rounding so values outside 20.0..=400.0 are never silently clamped.
        let validated = Self::new(bpm)?;
        let rounded = (validated.bpm() * 10.0).round() / 10.0;
        Ok(Self(rounded.clamp(Self::MIN_BPM, Self::MAX_BPM)))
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
    ThirtySecond,
}

impl BeatUnit {
    /// All supported [`BeatUnit`] note values ordered from longest to shortest.
    pub const ALL: [Self; 9] = [
        Self::Whole,
        Self::DottedHalf,
        Self::Half,
        Self::DottedQuarter,
        Self::Quarter,
        Self::DottedEighth,
        Self::Eighth,
        Self::Sixteenth,
        Self::ThirtySecond,
    ];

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
            Self::ThirtySecond => 0.125,
        }
    }

    /// Canonical lowercase name, as accepted by [`FromStr`].
    pub const fn name(self) -> &'static str {
        match self {
            Self::Whole => "whole",
            Self::Half => "half",
            Self::DottedHalf => "dotted-half",
            Self::Quarter => "quarter",
            Self::DottedQuarter => "dotted-quarter",
            Self::Eighth => "eighth",
            Self::DottedEighth => "dotted-eighth",
            Self::Sixteenth => "sixteenth",
            Self::ThirtySecond => "thirty-second",
        }
    }
}

impl fmt::Display for BeatUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for BeatUnit {
    type Err = DomainError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let unit = match raw.trim().to_ascii_lowercase().as_str() {
            "whole" | "1" => Self::Whole,
            "half" | "2" => Self::Half,
            "dotted-half" | "2." => Self::DottedHalf,
            "quarter" | "4" => Self::Quarter,
            "dotted-quarter" | "4." => Self::DottedQuarter,
            "eighth" | "8" => Self::Eighth,
            "dotted-eighth" | "8." => Self::DottedEighth,
            "sixteenth" | "16" => Self::Sixteenth,
            "thirty-second" | "32" => Self::ThirtySecond,
            _ => return Err(DomainError::BeatUnitSyntax(raw.to_owned())),
        };
        Ok(unit)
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

    /// Cycles to the next [`Accent`] tier: Strong → Medium → Soft → Mute → Strong.
    #[inline]
    pub const fn cycle_next(self) -> Self {
        match self {
            Self::Strong => Self::Medium,
            Self::Medium => Self::Soft,
            Self::Soft => Self::Mute,
            Self::Mute => Self::Strong,
        }
    }

    /// Cycles to the previous [`Accent`] tier: Strong → Mute → Soft → Medium → Strong.
    #[inline]
    pub const fn cycle_prev(self) -> Self {
        match self {
            Self::Strong => Self::Mute,
            Self::Medium => Self::Strong,
            Self::Soft => Self::Medium,
            Self::Mute => Self::Soft,
        }
    }

    /// Canonical display name for UI labels.
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Strong => "Strong",
            Self::Medium => "Medium",
            Self::Soft => "Soft",
            Self::Mute => "Mute",
        }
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
            16 if self.numerator >= 6 && self.numerator.is_multiple_of(3) => BeatUnit::DottedEighth,
            16 => BeatUnit::Sixteenth,
            32 => BeatUnit::ThirtySecond,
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

impl FromStr for Meter {
    type Err = DomainError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let syntax_err = || DomainError::MeterSyntax(raw.to_owned());
        let (num, den) = raw.trim().split_once('/').ok_or_else(syntax_err)?;
        let num = num.trim().parse().map_err(|_| syntax_err())?;
        let den = den.trim().parse().map_err(|_| syntax_err())?;
        Self::new(num, den)
    }
}

/// Partition of a [`Bar`]'s base pulses into **Beats**, such as `3+3`
/// in `6/8` or `2+2+3` in `7/8`.
///
/// Stored as a bitset of Beat start pulses so it stays `Copy` and allocation-free.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Grouping {
    beat_starts: u128,
    pulse_count: u8,
}

impl Grouping {
    /// Creates a [`Grouping`] from Beat lengths measured in base pulses.
    pub fn new(beat_lengths: &[u8]) -> Result<Self, DomainError> {
        let syntax_err = || {
            let text: Vec<String> = beat_lengths.iter().map(u8::to_string).collect();
            DomainError::GroupingSyntax(text.join("+"))
        };
        if beat_lengths.is_empty() {
            return Err(syntax_err());
        }

        let mut beat_starts = 0u128;
        let mut cursor = 0usize;
        for &len in beat_lengths {
            if len == 0 || cursor + usize::from(len) > MAX_BAR_PULSES {
                return Err(syntax_err());
            }
            beat_starts |= 1 << cursor;
            cursor += usize::from(len);
        }

        Ok(Self {
            beat_starts,
            // `cursor <= MAX_BAR_PULSES` (128) was checked above.
            pulse_count: cursor as u8,
        })
    }

    /// Beats of `beat_len` pulses each (a final shorter Beat if it does not divide evenly).
    fn uniform(pulse_count: u8, beat_len: u8) -> Self {
        let beat_len = beat_len.max(1);
        let mut beat_starts = 0u128;
        for start in (0..pulse_count).step_by(usize::from(beat_len)) {
            beat_starts |= 1 << start;
        }
        Self {
            beat_starts,
            pulse_count,
        }
    }

    /// Total number of base pulses spanned by this grouping.
    #[inline]
    pub const fn pulse_count(&self) -> u8 {
        self.pulse_count
    }

    /// Number of Beats in this grouping.
    #[inline]
    pub const fn beat_count(&self) -> u32 {
        self.beat_starts.count_ones()
    }

    /// Returns `true` if `pulse_index` is the first pulse of a Beat.
    #[inline]
    pub const fn is_beat_start(&self, pulse_index: u8) -> bool {
        pulse_index < self.pulse_count && (self.beat_starts >> pulse_index) & 1 == 1
    }

    /// Returns `true` if every Beat is exactly one base pulse long (no compound or additive Beats).
    #[inline]
    pub const fn is_simple(&self) -> bool {
        self.beat_count() == self.pulse_count as u32
    }

    /// Lengths of each Beat in base pulses, in order.
    pub fn beat_lengths(&self) -> impl Iterator<Item = u8> + '_ {
        let mut start = 0u8;
        std::iter::from_fn(move || {
            if start >= self.pulse_count {
                return None;
            }
            let mut end = start + 1;
            while end < self.pulse_count && !self.is_beat_start(end) {
                end += 1;
            }
            let len = end - start;
            start = end;
            Some(len)
        })
    }

    /// Given a normalized `bar_phase` in `0.0..1.0`, returns `(beat_index, beat_phase)` where
    /// `beat_index` is the zero-based Beat within the Bar and `beat_phase` is the normalized
    /// progress (`0.0..1.0`) through that Beat.
    pub fn beat_position(&self, bar_phase: f64) -> (u32, f64) {
        if !bar_phase.is_finite() {
            return (0, 0.0);
        }
        let clamped_phase = bar_phase.clamp(0.0, 1.0 - f64::EPSILON);
        let pulse_pos = clamped_phase * f64::from(self.pulse_count);
        let mut cursor = 0.0;
        for (beat_idx, len) in self.beat_lengths().enumerate() {
            let len_f = f64::from(len);
            if pulse_pos < cursor + len_f || beat_idx + 1 == self.beat_count() as usize {
                let phase = ((pulse_pos - cursor) / len_f).clamp(0.0, 1.0);
                return (beat_idx as u32, phase);
            }
            cursor += len_f;
        }
        (0, 0.0)
    }
}

impl fmt::Display for Grouping {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, len) in self.beat_lengths().enumerate() {
            if i > 0 {
                f.write_str("+")?;
            }
            write!(f, "{len}")?;
        }
        Ok(())
    }
}

impl FromStr for Grouping {
    type Err = DomainError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let lengths: Result<Vec<u8>, _> = raw.split('+').map(|part| part.trim().parse()).collect();
        let lengths = lengths.map_err(|_| DomainError::GroupingSyntax(raw.to_owned()))?;
        Self::new(&lengths).map_err(|_| DomainError::GroupingSyntax(raw.to_owned()))
    }
}

/// Uniform number of pulses that every base pulse of a [`Bar`] is divided into
/// (`1` = none, `2` = duplets, `3` = triplets, `4` = quadruplets, ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Subdivision(u8);

impl Subdivision {
    pub const NONE: Self = Self(1);
    pub const MAX: u8 = 8;

    pub fn new(pulses_per_base_unit: u8) -> Result<Self, DomainError> {
        if !(1..=Self::MAX).contains(&pulses_per_base_unit) {
            return Err(DomainError::InvalidSubdivision(
                pulses_per_base_unit.to_string(),
            ));
        }
        Ok(Self(pulses_per_base_unit))
    }

    /// Pulses per base unit (`1` means no subdivision).
    #[inline]
    pub const fn count(self) -> u8 {
        self.0
    }

    /// Returns `true` if pulses form even on/off pairs that [`Swing`] can apply to.
    #[inline]
    pub const fn is_swingable(self) -> bool {
        self.0 >= 2 && self.0.is_multiple_of(2)
    }
}

impl Default for Subdivision {
    fn default() -> Self {
        Self::NONE
    }
}

impl fmt::Display for Subdivision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for Subdivision {
    type Err = DomainError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let n = raw
            .trim()
            .parse()
            .map_err(|_| DomainError::InvalidSubdivision(raw.to_owned()))?;
        Self::new(n)
    }
}

/// Timing ratio of an even on/off **Subdivision** pair: the offbeat lands at
/// `ratio` of the pair's duration (`0.5` is straight, `2/3` is triplet swing).
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Swing(f64);

impl Swing {
    pub const STRAIGHT: Self = Self(0.5);
    pub const MIN_PERCENT: f64 = 50.0;
    pub const MAX_PERCENT: f64 = 75.0;

    /// Creates a [`Swing`] from a percentage between 50% (straight) and 75%.
    pub fn from_percent(percent: f64) -> Result<Self, DomainError> {
        if !percent.is_finite() || !(Self::MIN_PERCENT..=Self::MAX_PERCENT).contains(&percent) {
            return Err(DomainError::InvalidSwing(percent.to_string()));
        }
        Ok(Self(percent / 100.0))
    }

    /// Offbeat position within a pair, in `0.5..=0.75`.
    #[inline]
    pub const fn ratio(self) -> f64 {
        self.0
    }

    #[inline]
    pub fn percent(self) -> f64 {
        self.0 * 100.0
    }

    #[inline]
    pub fn is_straight(self) -> bool {
        self.0 == Self::STRAIGHT.0
    }
}

impl Default for Swing {
    fn default() -> Self {
        Self::STRAIGHT
    }
}

impl fmt::Display for Swing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.0}%", self.percent())
    }
}

impl FromStr for Swing {
    type Err = DomainError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let number = raw.trim().trim_end_matches('%').trim();
        let percent = number
            .parse()
            .map_err(|_| DomainError::InvalidSwing(raw.to_owned()))?;
        Self::from_percent(percent)
    }
}

/// One complete rhythmic cycle defined by a [`Meter`], [`BeatUnit`], [`Grouping`],
/// [`Subdivision`], [`Swing`], and per-pulse [`Accent`] pattern.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    meter: Meter,
    beat_unit: BeatUnit,
    grouping: Grouping,
    subdivision: Subdivision,
    swing: Swing,
    accents: [Accent; MAX_BAR_PULSES],
}

impl Bar {
    /// Constructs a [`Bar`] for `meter` with its natural [`BeatUnit`] and [`Grouping`]
    /// (for example `3+3` in `6/8`), no [`Subdivision`], straight [`Swing`], and default Accents.
    pub fn new(meter: Meter) -> Self {
        let beat_unit = meter.default_beat_unit();
        let grouping = default_grouping(meter, beat_unit);
        Self {
            meter,
            beat_unit,
            grouping,
            subdivision: Subdivision::NONE,
            swing: Swing::STRAIGHT,
            accents: default_accents(&grouping),
        }
    }

    /// Default `4/4` [`Bar`] with Strong on Beat 1 and Soft on Beats 2–4.
    pub fn four_four() -> Self {
        Self::new(Meter::FOUR_FOUR)
    }

    /// Returns a [`Bar`] with `meter`, preserving the current Bar if `meter` is unchanged or
    /// preserving **Subdivision** and **Swing** while adopting `meter`'s natural Beat Unit,
    /// Grouping, and default Accents when `meter` changes.
    #[must_use]
    pub fn with_meter_preserving_feel(self, meter: Meter) -> Self {
        if meter == self.meter {
            self
        } else {
            Self::new(meter)
                .with_subdivision(self.subdivision)
                .with_swing(self.swing)
        }
    }

    /// Overrides the [`BeatUnit`] that [`Tempo`] refers to. Keeps the [`Grouping`] and Accents.
    #[must_use]
    pub fn with_beat_unit(mut self, beat_unit: BeatUnit) -> Self {
        self.beat_unit = beat_unit;
        self
    }

    /// Replaces the [`Grouping`] and resets Accents to its defaults.
    pub fn with_grouping(mut self, grouping: Grouping) -> Result<Self, DomainError> {
        if grouping.pulse_count() != self.meter.numerator() {
            return Err(DomainError::GroupingMismatch {
                grouping,
                grouping_pulses: grouping.pulse_count(),
                meter: self.meter,
                meter_pulses: self.meter.numerator(),
            });
        }
        self.grouping = grouping;
        self.accents = default_accents(&grouping);
        Ok(self)
    }

    #[must_use]
    pub fn with_subdivision(mut self, subdivision: Subdivision) -> Self {
        self.subdivision = subdivision;
        self
    }

    #[must_use]
    pub fn with_swing(mut self, swing: Swing) -> Self {
        self.swing = swing;
        self
    }

    /// Replaces every base pulse [`Accent`]; `accents.len()` must equal [`Self::pulse_count`].
    pub fn with_accents(mut self, accents: &[Accent]) -> Result<Self, DomainError> {
        if accents.len() != usize::from(self.pulse_count()) {
            return Err(DomainError::AccentCountMismatch {
                expected: self.pulse_count(),
                actual: accents.len(),
            });
        }
        self.accents[..accents.len()].copy_from_slice(accents);
        Ok(self)
    }

    /// Sets the [`Accent`] of one base pulse. Out-of-range pulses are ignored.
    pub fn set_accent(&mut self, pulse_index: u8, accent: Accent) {
        if pulse_index < self.pulse_count() {
            self.accents[usize::from(pulse_index)] = accent;
        }
    }

    /// Resets all base pulse accents to the natural defaults for the current [`Grouping`].
    pub fn reset_accents(&mut self) {
        self.accents = default_accents(&self.grouping);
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
    pub const fn grouping(&self) -> Grouping {
        self.grouping
    }

    #[inline]
    pub const fn subdivision(&self) -> Subdivision {
        self.subdivision
    }

    /// The requested [`Swing`], which may be ignored; see [`Self::effective_swing`].
    #[inline]
    pub const fn swing(&self) -> Swing {
        self.swing
    }

    /// The [`Swing`] actually applied: straight unless the [`Subdivision`] forms even pairs.
    #[inline]
    pub const fn effective_swing(&self) -> Swing {
        if self.subdivision.is_swingable() {
            self.swing
        } else {
            Swing::STRAIGHT
        }
    }

    /// Number of base pulses (the [`Meter`] numerator).
    #[inline]
    pub const fn pulse_count(&self) -> u8 {
        self.meter.numerator()
    }

    #[inline]
    pub fn accents(&self) -> &[Accent] {
        &self.accents[..usize::from(self.pulse_count())]
    }

    #[inline]
    pub fn accent_at(&self, pulse_index: u8) -> Accent {
        if pulse_index < self.pulse_count() {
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

    /// Position of a pulse from the start of the Bar, measured in base pulses.
    ///
    /// `subdivision_index` selects the pulse within base pulse `pulse_index`
    /// (`0` is the base pulse itself). Offbeats of even pairs are delayed by [`Swing`].
    #[inline]
    pub fn pulse_offset(&self, pulse_index: u8, subdivision_index: u8) -> f64 {
        let n = f64::from(self.subdivision.count());
        let pair = f64::from(subdivision_index / 2);
        let within_pair = if subdivision_index % 2 == 1 {
            2.0 * self.effective_swing().ratio()
        } else {
            0.0
        };
        f64::from(pulse_index) + (2.0 * pair + within_pair) / n
    }
}

impl Default for Bar {
    fn default() -> Self {
        Self::four_four()
    }
}

/// Groups base pulses into compound Beats when the [`BeatUnit`] spans a whole number of them
/// (`6/8` with a dotted quarter becomes `3+3`); otherwise every base pulse is its own Beat.
fn default_grouping(meter: Meter, beat_unit: BeatUnit) -> Grouping {
    let pulses = meter.numerator();
    let pulses_per_beat = beat_unit.quarter_note_ratio() * f64::from(meter.denominator()) / 4.0;
    let is_whole = pulses_per_beat.fract() == 0.0 && pulses_per_beat >= 2.0;
    if is_whole && pulses_per_beat < f64::from(pulses) {
        let beat_len = pulses_per_beat as u8;
        if pulses.is_multiple_of(beat_len) {
            return Grouping::uniform(pulses, beat_len);
        }
    }
    Grouping::uniform(pulses, 1)
}

/// Strong on pulse 1, Medium on remaining Beat starts of compound or additive groupings,
/// and Soft elsewhere.
fn default_accents(grouping: &Grouping) -> [Accent; MAX_BAR_PULSES] {
    let mut accents = [Accent::Soft; MAX_BAR_PULSES];
    if !grouping.is_simple() {
        for pulse in 1..grouping.pulse_count() {
            if grouping.is_beat_start(pulse) {
                accents[usize::from(pulse)] = Accent::Medium;
            }
        }
    }
    accents[0] = Accent::Strong;
    accents
}

#[cfg(test)]
mod tests {
    use super::*;

    use Accent::{Medium as M, Soft as S, Strong as X};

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
        assert_eq!(bar.grouping().to_string(), "1+1+1+1");
        assert_eq!(bar.accents(), &[X, S, S, S]);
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

    #[test]
    fn meter_parses_from_text() {
        assert_eq!("7/8".parse::<Meter>().unwrap(), Meter::new(7, 8).unwrap());
        assert_eq!(" 11 / 8 ".parse::<Meter>().unwrap().numerator(), 11);
        assert!(matches!(
            "7-8".parse::<Meter>(),
            Err(DomainError::MeterSyntax(_))
        ));
        assert!(matches!(
            "7/6".parse::<Meter>(),
            Err(DomainError::InvalidMeter { .. })
        ));
    }

    #[test]
    fn beat_unit_parses_names_and_note_values() {
        assert_eq!(
            "dotted-quarter".parse::<BeatUnit>().unwrap(),
            BeatUnit::DottedQuarter
        );
        assert_eq!("4.".parse::<BeatUnit>().unwrap(), BeatUnit::DottedQuarter);
        assert_eq!("Eighth".parse::<BeatUnit>().unwrap(), BeatUnit::Eighth);
        assert!("crotchet".parse::<BeatUnit>().is_err());
    }

    #[test]
    fn compound_six_eight_defaults_to_dotted_quarter_and_three_plus_three() {
        let bar = Bar::new("6/8".parse().unwrap());
        assert_eq!(bar.beat_unit(), BeatUnit::DottedQuarter);
        assert_eq!(bar.grouping().to_string(), "3+3");
        assert_eq!(bar.accents(), &[X, S, S, M, S, S]);
        assert!((bar.beat_units_per_pulse() - 1.0 / 3.0).abs() < 1e-12);

        let eighth = bar.with_beat_unit(BeatUnit::Eighth);
        assert_eq!(eighth.beat_units_per_pulse(), 1.0);
        assert_eq!(eighth.grouping().to_string(), "3+3");
    }

    #[test]
    fn additive_seven_eight_grouping_accents_beat_starts() {
        let bar = Bar::new("7/8".parse().unwrap())
            .with_grouping("2+2+3".parse().unwrap())
            .unwrap();
        assert_eq!(bar.beat_unit(), BeatUnit::Eighth);
        assert_eq!(bar.grouping().beat_count(), 3);
        assert_eq!(bar.grouping().beat_lengths().collect::<Vec<_>>(), [2, 2, 3]);
        assert_eq!(bar.accents(), &[X, S, M, S, M, S, S]);
    }

    #[test]
    fn grouping_must_match_meter_and_reject_bad_syntax() {
        let err = Bar::new("7/8".parse().unwrap())
            .with_grouping("3+3".parse().unwrap())
            .unwrap_err();
        assert!(err.to_string().contains("spans 6 pulses"));
        assert!("2+0+3".parse::<Grouping>().is_err());
        assert!("2+x".parse::<Grouping>().is_err());
        assert!("".parse::<Grouping>().is_err());
    }

    #[test]
    fn subdivision_and_swing_validate_ranges() {
        assert!(Subdivision::new(0).is_err());
        assert!(Subdivision::new(9).is_err());
        assert!("3".parse::<Subdivision>().is_ok());
        assert_eq!("60%".parse::<Swing>().unwrap().ratio(), 0.6);
        assert_eq!("66.7".parse::<Swing>().unwrap().to_string(), "67%");
        assert!("49".parse::<Swing>().is_err());
        assert!("80%".parse::<Swing>().is_err());
    }

    #[test]
    fn uniform_subdivision_offsets_divide_each_base_pulse() {
        let bar = Bar::four_four().with_subdivision(Subdivision::new(3).unwrap());
        assert_eq!(bar.pulse_offset(0, 0), 0.0);
        assert!((bar.pulse_offset(0, 1) - 1.0 / 3.0).abs() < 1e-12);
        assert!((bar.pulse_offset(2, 2) - (2.0 + 2.0 / 3.0)).abs() < 1e-12);
    }

    #[test]
    fn swing_delays_offbeats_of_even_pairs_only() {
        let swing = Swing::from_percent(66.0).unwrap();
        let duplets = Bar::four_four()
            .with_subdivision(Subdivision::new(2).unwrap())
            .with_swing(swing);
        assert!((duplets.pulse_offset(1, 1) - 1.66).abs() < 1e-12);

        let sixteenths = duplets.with_subdivision(Subdivision::new(4).unwrap());
        // Pairs are (0,1) and (2,3), each spanning half a base pulse.
        assert!((sixteenths.pulse_offset(0, 1) - 0.33).abs() < 1e-12);
        assert!((sixteenths.pulse_offset(0, 2) - 0.5).abs() < 1e-12);
        assert!((sixteenths.pulse_offset(0, 3) - 0.83).abs() < 1e-12);

        let triplets = duplets.with_subdivision(Subdivision::new(3).unwrap());
        assert_eq!(triplets.swing(), swing);
        assert!(triplets.effective_swing().is_straight());
        assert!((triplets.pulse_offset(0, 1) - 1.0 / 3.0).abs() < 1e-12);
    }

    #[test]
    fn accents_support_all_four_levels() {
        let mut bar = Bar::four_four()
            .with_accents(&[X, M, S, Accent::Mute])
            .unwrap();
        assert_eq!(bar.accent_at(3), Accent::Mute);
        bar.set_accent(3, M);
        bar.set_accent(200, M);
        assert_eq!(bar.accents(), &[X, M, S, M]);
        assert!(bar.with_accents(&[X]).is_err());
    }

    #[test]
    fn tempo_from_str_parses_tenths_and_rejects_invalid_or_out_of_range() {
        assert_eq!("120".parse::<Tempo>().unwrap().bpm(), 120.0);
        assert_eq!(" 92.5 ".parse::<Tempo>().unwrap().bpm(), 92.5);
        assert_eq!("20.0".parse::<Tempo>().unwrap().bpm(), 20.0);
        assert_eq!("400".parse::<Tempo>().unwrap().bpm(), 400.0);
        assert_eq!("128.46".parse::<Tempo>().unwrap().bpm(), 128.5);

        assert!(matches!(
            "19.99".parse::<Tempo>(),
            Err(DomainError::TempoOutOfRange { .. })
        ));
        assert!(matches!(
            "400.01".parse::<Tempo>(),
            Err(DomainError::TempoOutOfRange { .. })
        ));
        assert!(matches!(
            "abc".parse::<Tempo>(),
            Err(DomainError::TempoSyntax(_))
        ));
        assert!(matches!(
            "".parse::<Tempo>(),
            Err(DomainError::TempoSyntax(_))
        ));
    }

    #[test]
    fn tempo_adjusted_rounds_to_tenths_and_clamps() {
        let t = Tempo::new(120.0).unwrap();
        assert_eq!(t.adjusted(0.1).adjusted(0.2).bpm(), 120.3);
        assert_eq!(t.adjusted(-200.0).bpm(), Tempo::MIN_BPM);
        assert_eq!(t.adjusted(500.0).bpm(), Tempo::MAX_BPM);
    }

    #[test]
    fn grouping_beat_position_tracks_unequal_beats() {
        let g: Grouping = "2+2+3".parse().unwrap();
        let (b0, p0) = g.beat_position(1.0 / 7.0);
        assert_eq!(b0, 0);
        assert!((p0 - 0.5).abs() < 1e-9);

        let (b1, p1) = g.beat_position(2.0 / 7.0);
        assert_eq!(b1, 1);
        assert!(p1.abs() < 1e-9);

        let (b2, p2) = g.beat_position(5.5 / 7.0);
        assert_eq!(b2, 2);
        assert!((p2 - 0.5).abs() < 1e-9);
    }

    #[test]
    fn grouping_beat_position_handles_non_finite_phase_safely() {
        let g: Grouping = "2+2+3".parse().unwrap();
        assert_eq!(g.beat_position(f64::NAN), (0, 0.0));
        assert_eq!(g.beat_position(f64::INFINITY), (0, 0.0));
        assert_eq!(g.beat_position(f64::NEG_INFINITY), (0, 0.0));
    }

    #[test]
    fn compound_sixteenth_and_thirty_second_meters_use_natural_defaults() {
        let six_sixteen = Bar::new("6/16".parse().unwrap());
        assert_eq!(six_sixteen.beat_unit(), BeatUnit::DottedEighth);
        assert_eq!(six_sixteen.grouping().to_string(), "3+3");
        assert_eq!(six_sixteen.accents(), &[X, S, S, M, S, S]);

        let twelve_sixteen = Bar::new("12/16".parse().unwrap());
        assert_eq!(twelve_sixteen.beat_unit(), BeatUnit::DottedEighth);
        assert_eq!(twelve_sixteen.grouping().to_string(), "3+3+3+3");

        let five_sixteen = Bar::new("5/16".parse().unwrap());
        assert_eq!(five_sixteen.beat_unit(), BeatUnit::Sixteenth);
        assert!(five_sixteen.grouping().is_simple());

        let seven_thirty_second = Bar::new("7/32".parse().unwrap());
        assert_eq!(seven_thirty_second.beat_unit().name(), "thirty-second");
        assert_eq!(seven_thirty_second.beat_units_per_pulse(), 1.0);
        assert!("32".parse::<BeatUnit>().is_ok());
        assert!("thirty-second".parse::<BeatUnit>().is_ok());
    }
}
