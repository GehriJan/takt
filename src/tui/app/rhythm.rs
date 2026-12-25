use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::domain::{Bar, BeatUnit, Grouping, Meter, Subdivision, Swing};

use super::{App, InputKind, RhythmField, TextInputModal};

const COMMON_METERS: [(u8, u8); 14] = [
    (2, 4),
    (3, 4),
    (4, 4),
    (5, 4),
    (6, 4),
    (3, 8),
    (5, 8),
    (6, 8),
    (7, 8),
    (9, 8),
    (11, 8),
    (12, 8),
    (7, 16),
    (15, 16),
];

impl App {
    pub(super) fn queue_bar_edit(&mut self, next_bar: Bar) {
        self.controller.change_bar(next_bar);
        self.pending_preset_index = None;
        self.clamp_accent_cursor();
    }

    pub(super) fn handle_rhythm_local_key(&mut self, key: KeyEvent) {
        let coarse = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Char('h') | KeyCode::Left => self.step_rhythm_field(-1, coarse),
            KeyCode::Char('H') => self.step_rhythm_field(-1, true),
            KeyCode::Char('l') | KeyCode::Right => self.step_rhythm_field(1, coarse),
            KeyCode::Char('L') => self.step_rhythm_field(1, true),
            KeyCode::Enter => match self.rhythm_field {
                RhythmField::Meter => {
                    self.text_input = Some(TextInputModal::new(InputKind::Meter));
                }
                RhythmField::Grouping => {
                    self.text_input = Some(TextInputModal::new(InputKind::Grouping));
                }
                RhythmField::Accents => self.cycle_selected_accent(true),
                RhythmField::BeatUnit | RhythmField::Subdivision | RhythmField::Swing => {
                    self.step_rhythm_field(1, false);
                }
            },
            KeyCode::Char('a') if self.rhythm_field == RhythmField::Accents => {
                self.cycle_selected_accent(true);
            }
            KeyCode::Char('A') if self.rhythm_field == RhythmField::Accents => {
                self.cycle_selected_accent(false);
            }
            KeyCode::Char('r') if self.rhythm_field == RhythmField::Accents => {
                self.reset_accents_to_default();
            }
            _ => {}
        }
    }

    fn step_rhythm_field(&mut self, delta: isize, coarse: bool) {
        let current = *self.controller.edited_bar();
        match self.rhythm_field {
            RhythmField::Meter => {
                let current_pair = (current.meter().numerator(), current.meter().denominator());
                let idx = COMMON_METERS
                    .iter()
                    .position(|&m| m == current_pair)
                    .map(|i| i as isize)
                    .unwrap_or(2);
                let next_idx = (idx + delta).rem_euclid(COMMON_METERS.len() as isize) as usize;
                let (num, den) = COMMON_METERS[next_idx];
                if let Ok(meter) = Meter::new(num, den) {
                    self.queue_bar_edit(current.with_meter_preserving_feel(meter));
                }
            }
            RhythmField::Grouping => {
                let candidates = grouping_candidates(current.pulse_count());
                if candidates.is_empty() {
                    return;
                }
                let idx = candidates
                    .iter()
                    .position(|&g| g == current.grouping())
                    .map(|i| i as isize)
                    .unwrap_or(0);
                let next_idx = (idx + delta).rem_euclid(candidates.len() as isize) as usize;
                if let Ok(next_bar) = current.with_grouping(candidates[next_idx]) {
                    self.queue_bar_edit(next_bar);
                }
            }
            RhythmField::BeatUnit => {
                let idx = BeatUnit::ALL
                    .iter()
                    .position(|&u| u == current.beat_unit())
                    .map(|i| i as isize)
                    .unwrap_or(4);
                let next_idx = (idx + delta).rem_euclid(BeatUnit::ALL.len() as isize) as usize;
                self.queue_bar_edit(current.with_beat_unit(BeatUnit::ALL[next_idx]));
            }
            RhythmField::Subdivision => {
                let cur = i16::from(current.subdivision().count());
                let next = (cur + delta as i16).clamp(1, i16::from(Subdivision::MAX)) as u8;
                if next != current.subdivision().count()
                    && let Ok(sub) = Subdivision::new(next)
                {
                    self.queue_bar_edit(current.with_subdivision(sub));
                }
            }
            RhythmField::Swing => {
                let step = if coarse { 5.0 } else { 1.0 };
                let pct = (current.swing().percent() + (delta as f64) * step)
                    .round()
                    .clamp(Swing::MIN_PERCENT, Swing::MAX_PERCENT);
                if let Ok(swing) = Swing::from_percent(pct)
                    && swing != current.swing()
                {
                    self.queue_bar_edit(current.with_swing(swing));
                }
            }
            RhythmField::Accents => {
                let count = i16::from(current.pulse_count().max(1));
                let next = (i16::from(self.accent_cursor) + delta as i16).rem_euclid(count) as u8;
                self.accent_cursor = next;
            }
        }
    }

    fn cycle_selected_accent(&mut self, forward: bool) {
        self.clamp_accent_cursor();
        let current = self.controller.edited_bar().accent_at(self.accent_cursor);
        let next = if forward {
            current.cycle_next()
        } else {
            current.cycle_prev()
        };
        self.controller.set_accent(self.accent_cursor, next);
    }

    fn reset_accents_to_default(&mut self) {
        let mut reset_bar = *self.controller.edited_bar();
        reset_bar.reset_accents();
        for pulse in 0..reset_bar.pulse_count() {
            self.controller
                .set_accent(pulse, reset_bar.accent_at(pulse));
        }
    }

    pub(super) fn clamp_accent_cursor(&mut self) {
        let max_idx = self.controller.edited_bar().pulse_count().saturating_sub(1);
        if self.accent_cursor > max_idx {
            self.accent_cursor = max_idx;
        }
    }
}

/// Returns curated musical [`Grouping`] options for a Bar of `pulse_count` base pulses.
fn grouping_candidates(pulse_count: u8) -> Vec<Grouping> {
    let common_groupings: &[&str] = match pulse_count {
        5 => &["3+2", "2+3"],
        6 => &["3+3", "2+2+2"],
        7 => &["2+2+3", "2+3+2", "3+2+2"],
        8 => &["3+3+2", "3+2+3", "2+3+3", "2+2+2+2"],
        9 => &["3+3+3", "2+2+2+3", "2+2+3+2", "2+3+2+2"],
        10 => &["3+3+2+2", "3+2+3+2", "2+2+3+3"],
        11 => &["3+3+3+2", "2+2+3+2+2", "3+2+3+3"],
        12 => &["3+3+3+3", "2+2+2+2+2+2"],
        _ => &[],
    };

    let mut out: Vec<Grouping> = common_groupings
        .iter()
        .filter_map(|raw| raw.parse().ok())
        .collect();
    let simple_parts = vec![1u8; usize::from(pulse_count.max(1))];
    if let Ok(simple) = Grouping::new(&simple_parts)
        && !out.contains(&simple)
    {
        out.push(simple);
    }
    out
}
