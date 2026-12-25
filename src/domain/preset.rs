use crate::domain::rhythm::{Accent, Bar, DomainError, Tempo};

/// Independent linear gain controls for Master, Beat, and Subdivision audio channels
/// (`0.0..=2.0`, where `1.0` is `100%`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MixVolumes {
    pub master: f32,
    pub beat: f32,
    pub subdivision: f32,
}

impl MixVolumes {
    pub const MIN_GAIN: f32 = 0.0;
    pub const MAX_GAIN: f32 = 2.0;

    /// Clamps a single linear gain value to [`Self::MIN_GAIN`]..=[`Self::MAX_GAIN`],
    /// replacing non-finite (`NaN`/`Inf`) inputs with `1.0`.
    #[inline]
    pub fn clamp_gain(gain: f32) -> f32 {
        if gain.is_finite() {
            gain.clamp(Self::MIN_GAIN, Self::MAX_GAIN)
        } else {
            1.0
        }
    }

    /// Clamps every channel to [`Self::MIN_GAIN`]..=[`Self::MAX_GAIN`], replacing non-finite
    /// values with `1.0`.
    #[must_use]
    pub fn clamped(self) -> Self {
        Self {
            master: Self::clamp_gain(self.master),
            beat: Self::clamp_gain(self.beat),
            subdivision: Self::clamp_gain(self.subdivision),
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

/// Named, reusable metronome configuration capturing **Tempo**, **Beat Unit**, **Bar**
/// structure, **Sound Kit**, and mix balance.
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    pub name: String,
    /// Optional global Preset name this Setlist entry inherits from (`preset:` in YAML).
    pub base_preset: Option<String>,
    pub tempo: Tempo,
    pub bar: Bar,
    pub kit: Option<String>,
    pub mix: MixVolumes,
}

impl Preset {
    pub fn new(name: impl Into<String>, tempo: Tempo, bar: Bar) -> Self {
        Self {
            name: name.into(),
            base_preset: None,
            tempo,
            bar,
            kit: None,
            mix: MixVolumes::default(),
        }
    }
}

/// Ordered sequence of [`Preset`]s stepped through during rehearsal or performance.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Setlist {
    pub name: String,
    pub presets: Vec<Preset>,
}

impl Setlist {
    pub fn new(name: impl Into<String>, presets: Vec<Preset>) -> Self {
        Self {
            name: name.into(),
            presets,
        }
    }

    pub fn len(&self) -> usize {
        self.presets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.presets.is_empty()
    }

    pub fn get(&self, index: usize) -> Option<&Preset> {
        self.presets.get(index)
    }

    /// Finds the index of the first [`Preset`] matching `name` (case-insensitive).
    pub fn index_of(&self, name: &str) -> Option<usize> {
        let query = name.trim();
        self.presets
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(query))
    }

    /// Moves the [`Preset`] at `index` one slot earlier, returning its new index if moved.
    pub fn move_up(&mut self, index: usize) -> Option<usize> {
        if index == 0 || index >= self.presets.len() {
            return None;
        }
        self.presets.swap(index, index - 1);
        Some(index - 1)
    }

    /// Moves the [`Preset`] at `index` one slot later, returning its new index if moved.
    pub fn move_down(&mut self, index: usize) -> Option<usize> {
        if index + 1 >= self.presets.len() {
            return None;
        }
        self.presets.swap(index, index + 1);
        Some(index + 1)
    }
}

/// Parses an accent digit pattern (`3` Strong, `2` Medium, `1` Soft, `0` Mute).
pub fn parse_accent_pattern(raw: &str) -> Result<Vec<Accent>, DomainError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DomainError::AccentSyntax(raw.to_owned()));
    }
    trimmed
        .chars()
        .map(|c| match c {
            '3' => Ok(Accent::Strong),
            '2' => Ok(Accent::Medium),
            '1' => Ok(Accent::Soft),
            '0' => Ok(Accent::Mute),
            _ => Err(DomainError::AccentSyntax(raw.to_owned())),
        })
        .collect()
}

/// Encodes a slice of [`Accent`]s as a compact digit string (`3` Strong .. `0` Mute).
pub fn format_accent_pattern(accents: &[Accent]) -> String {
    accents
        .iter()
        .map(|a| match a {
            Accent::Strong => '3',
            Accent::Medium => '2',
            Accent::Soft => '1',
            Accent::Mute => '0',
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_pattern_roundtrips_and_rejects_invalid_chars() {
        let parsed = parse_accent_pattern("3210").unwrap();
        assert_eq!(
            parsed,
            [Accent::Strong, Accent::Medium, Accent::Soft, Accent::Mute]
        );
        assert_eq!(format_accent_pattern(&parsed), "3210");
        assert!(parse_accent_pattern("").is_err());
        assert!(parse_accent_pattern("3410").is_err());
    }

    #[test]
    fn setlist_reordering_and_lookup_work_cleanly() {
        let mut list = Setlist::new(
            "Friday Gig",
            vec![
                Preset::new("Opener", Tempo::default(), Bar::four_four()),
                Preset::new("Ballad", Tempo::new(72.0).unwrap(), Bar::four_four()),
                Preset::new("Encore", Tempo::new(150.0).unwrap(), Bar::four_four()),
            ],
        );

        assert_eq!(list.index_of("ballad"), Some(1));
        assert_eq!(list.move_up(0), None);
        assert_eq!(list.move_up(1), Some(0));
        assert_eq!(list.presets[0].name, "Ballad");
        assert_eq!(list.move_down(2), None);
        assert_eq!(list.move_down(0), Some(1));
        assert_eq!(list.presets[1].name, "Ballad");
    }

    #[test]
    fn mix_volumes_clamp_gain_bounds_and_resets_non_finite() {
        assert_eq!(MixVolumes::clamp_gain(-0.5), MixVolumes::MIN_GAIN);
        assert_eq!(MixVolumes::clamp_gain(3.5), MixVolumes::MAX_GAIN);
        assert_eq!(MixVolumes::clamp_gain(0.75), 0.75);
        assert_eq!(MixVolumes::clamp_gain(f32::NAN), 1.0);
        assert_eq!(MixVolumes::clamp_gain(f32::INFINITY), 1.0);
        assert_eq!(MixVolumes::clamp_gain(f32::NEG_INFINITY), 1.0);
    }
}
