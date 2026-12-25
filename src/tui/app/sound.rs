use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, SoundField};

impl App {
    pub(super) fn handle_sound_local_key(&mut self, key: KeyEvent) {
        let coarse = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Char('h') | KeyCode::Left => self.step_sound_field(-1, coarse),
            KeyCode::Char('H') => self.step_sound_field(-1, true),
            KeyCode::Char('l') | KeyCode::Right => self.step_sound_field(1, coarse),
            KeyCode::Char('L') => self.step_sound_field(1, true),
            KeyCode::Enter => match self.sound_field {
                SoundField::SoundKit => self.step_sound_field(1, false),
                SoundField::AudioDevice => self.trigger_reconnect(),
                _ => {}
            },
            KeyCode::Char('R') => self.trigger_reconnect(),
            _ => {}
        }
    }

    fn step_sound_field(&mut self, delta: isize, coarse: bool) {
        let vol_step = if coarse { 0.10_f32 } else { 0.05_f32 };
        let mix = self.controller.mix();
        match self.sound_field {
            SoundField::SoundKit => match self.controller.cycle_kit(delta) {
                Ok(name) => self.status_notice = Some(format!("Sound Kit: {name}")),
                Err(err) => self.status_notice = Some(format!("Kit error: {err}")),
            },
            SoundField::MasterVolume => {
                let next = ((mix.master + delta as f32 * vol_step) * 100.0).round() / 100.0;
                self.controller.set_master_gain(next);
            }
            SoundField::BeatVolume => {
                let next = ((mix.beat + delta as f32 * vol_step) * 100.0).round() / 100.0;
                self.controller.set_beat_gain(next);
            }
            SoundField::SubdivisionVolume => {
                let next = ((mix.subdivision + delta as f32 * vol_step) * 100.0).round() / 100.0;
                self.controller.set_subdivision_gain(next);
            }
            SoundField::AudioDevice => {}
        }
    }

    fn trigger_reconnect(&mut self) {
        match self.controller.manual_reconnect() {
            Ok(msg) => self.status_notice = Some(msg),
            Err(err) => self.status_notice = Some(format!("Reconnect failed: {err}")),
        }
    }
}
