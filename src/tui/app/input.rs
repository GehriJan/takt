use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::config::ViewMode;
use crate::domain::{Grouping, Meter, Tempo};
use crate::tui::keymap::Action;

use super::{App, InputKind, Pane, TextInputModal, ThemePickerState};

impl App {
    /// Processes a single keyboard event.
    pub fn handle_key(&mut self, key: KeyEvent) {
        // Ctrl-C always exits cleanly, even when an overlay or input prompt is open.
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.should_quit = true;
            return;
        }

        if self.text_input.is_some() {
            self.handle_text_input_key(key);
            return;
        }

        if self.theme_picker.is_some() {
            self.handle_theme_picker_key(key);
            return;
        }

        if self.show_help {
            if key.code == KeyCode::Esc
                || matches!(self.keymap.resolve(key), Some(Action::ToggleHelp))
            {
                self.show_help = false;
            } else if matches!(self.keymap.resolve(key), Some(Action::Quit)) {
                self.should_quit = true;
            }
            return;
        }

        // First handle global keymap actions that work consistently across views and panes.
        if let Some(action) = self.keymap.resolve(key) {
            match action {
                Action::TogglePlay => {
                    self.controller.toggle_play();
                    if !self.controller.is_playing()
                        && let Some(idx) = self.pending_preset_index.take()
                    {
                        self.setlist.active_preset_index = Some(idx);
                    }
                    return;
                }
                Action::TempoUpCoarse => {
                    self.adjust_tempo(5.0);
                    return;
                }
                Action::TempoDownCoarse => {
                    self.adjust_tempo(-5.0);
                    return;
                }
                Action::TempoUpFine => {
                    self.adjust_tempo(0.1);
                    return;
                }
                Action::TempoDownFine => {
                    self.adjust_tempo(-0.1);
                    return;
                }
                Action::EnterTempo => {
                    self.text_input = Some(TextInputModal::new(InputKind::Tempo));
                    return;
                }
                Action::TapTempo => {
                    // Tap Tempo never auto-starts playback when stopped.
                    if let Some(tapped) = self.tap_tempo.tap(self.elapsed) {
                        self.controller.set_tempo(tapped);
                    }
                    return;
                }
                Action::ToggleMute => {
                    self.controller.toggle_mute();
                    return;
                }
                Action::TogglePendulum => {
                    self.show_pendulum = !self.show_pendulum;
                    return;
                }
                Action::ToggleView => {
                    self.view_mode = self.view_mode.toggle();
                    return;
                }
                Action::OpenThemePicker => {
                    self.theme_picker = Some(ThemePickerState {
                        selected: self.active_theme_index,
                        previous: self.active_theme_index,
                    });
                    return;
                }
                Action::NextPreset => {
                    self.step_preset(1);
                    return;
                }
                Action::PrevPreset => {
                    self.step_preset(-1);
                    return;
                }
                Action::SaveSetlist => {
                    self.save_active_setlist();
                    return;
                }
                Action::FocusMetronome
                | Action::FocusRhythm
                | Action::FocusSetlist
                | Action::FocusSound
                | Action::NextPane
                | Action::PrevPane
                | Action::PaneLeft
                | Action::PaneRight
                | Action::PaneUp
                | Action::PaneDown => {
                    if self.view_mode == ViewMode::Rehearsal {
                        self.handle_pane_navigation(action);
                    }
                    return;
                }
                Action::ToggleHelp => {
                    self.show_help = true;
                    return;
                }
                Action::Quit => {
                    self.should_quit = true;
                    return;
                }
                // In Rehearsal secondary panes (2/3/4), bare j/k/↑/↓ navigate rows even if the
                // user remapped TempoUp/TempoDown; in Live View and Pane 1 they adjust Tempo ±1.
                Action::TempoUp => {
                    if self.view_mode == ViewMode::Rehearsal
                        && self.focused_pane != Pane::Metronome
                        && matches!(key.code, KeyCode::Char('k') | KeyCode::Up)
                    {
                        self.move_pane_row_prev();
                    } else {
                        self.adjust_tempo(1.0);
                    }
                    return;
                }
                Action::TempoDown => {
                    if self.view_mode == ViewMode::Rehearsal
                        && self.focused_pane != Pane::Metronome
                        && matches!(key.code, KeyCode::Char('j') | KeyCode::Down)
                    {
                        self.move_pane_row_next();
                    } else {
                        self.adjust_tempo(-1.0);
                    }
                    return;
                }
            }
        }

        // In Live View, no editing panes are focused.
        if self.view_mode == ViewMode::Live {
            return;
        }

        // Pane-local Vim/arrow navigation & editing controls in Rehearsal View.
        match self.focused_pane {
            Pane::Metronome => self.handle_metronome_local_key(key),
            Pane::Rhythm => match key.code {
                KeyCode::Char('k') | KeyCode::Up => self.move_pane_row_prev(),
                KeyCode::Char('j') | KeyCode::Down => self.move_pane_row_next(),
                _ => self.handle_rhythm_local_key(key),
            },
            Pane::Setlist => match key.code {
                KeyCode::Char('k') | KeyCode::Up => self.move_pane_row_prev(),
                KeyCode::Char('j') | KeyCode::Down => self.move_pane_row_next(),
                _ => self.handle_setlist_local_key(key),
            },
            Pane::Sound => match key.code {
                KeyCode::Char('k') | KeyCode::Up => self.move_pane_row_prev(),
                KeyCode::Char('j') | KeyCode::Down => self.move_pane_row_next(),
                _ => self.handle_sound_local_key(key),
            },
        }
    }

    fn handle_pane_navigation(&mut self, action: Action) {
        match action {
            Action::FocusMetronome => self.focused_pane = Pane::Metronome,
            Action::FocusRhythm => self.focused_pane = Pane::Rhythm,
            Action::FocusSetlist => self.focused_pane = Pane::Setlist,
            Action::FocusSound => self.focused_pane = Pane::Sound,
            Action::NextPane => self.focused_pane = self.focused_pane.next(),
            Action::PrevPane => self.focused_pane = self.focused_pane.prev(),
            Action::PaneLeft => self.move_pane_left(),
            Action::PaneRight => self.move_pane_right(),
            Action::PaneUp => self.move_pane_up(),
            Action::PaneDown => self.move_pane_down(),
            _ => {}
        }
    }

    fn move_pane_row_prev(&mut self) {
        match self.focused_pane {
            Pane::Rhythm => self.rhythm_field = self.rhythm_field.prev(),
            Pane::Setlist => {
                if !self.setlist.active_setlist.is_empty() {
                    let len = self.setlist.active_setlist.len();
                    self.setlist_cursor = (self.setlist_cursor + len - 1) % len;
                }
            }
            Pane::Sound => self.sound_field = self.sound_field.prev(),
            Pane::Metronome => {}
        }
    }

    fn move_pane_row_next(&mut self) {
        match self.focused_pane {
            Pane::Rhythm => self.rhythm_field = self.rhythm_field.next(),
            Pane::Setlist => {
                if !self.setlist.active_setlist.is_empty() {
                    self.setlist_cursor =
                        (self.setlist_cursor + 1) % self.setlist.active_setlist.len();
                }
            }
            Pane::Sound => self.sound_field = self.sound_field.next(),
            Pane::Metronome => {}
        }
    }

    fn move_pane_left(&mut self) {
        self.focused_pane = Pane::Metronome;
    }

    fn move_pane_right(&mut self) {
        if self.focused_pane == Pane::Metronome {
            self.focused_pane = Pane::Rhythm;
        }
    }

    fn move_pane_up(&mut self) {
        self.focused_pane = match self.focused_pane {
            Pane::Sound => Pane::Setlist,
            Pane::Setlist => Pane::Rhythm,
            other => other,
        };
    }

    fn move_pane_down(&mut self) {
        self.focused_pane = match self.focused_pane {
            Pane::Rhythm => Pane::Setlist,
            Pane::Setlist => Pane::Sound,
            other => other,
        };
    }

    fn handle_metronome_local_key(&mut self, key: KeyEvent) {
        if matches!(key.code, KeyCode::Char('l') | KeyCode::Right) {
            self.move_pane_right();
        }
    }

    fn handle_text_input_key(&mut self, key: KeyEvent) {
        let Some(input) = self.text_input.as_mut() else {
            return;
        };

        match key.code {
            KeyCode::Esc => {
                self.text_input = None;
            }
            KeyCode::Enter => {
                let kind = input.kind;
                let raw = input.buffer.trim().to_owned();
                if raw.is_empty() {
                    self.text_input = None;
                    return;
                }
                match kind {
                    InputKind::Tempo => match raw.parse::<Tempo>() {
                        Ok(tempo) => {
                            self.controller.set_tempo(tempo);
                            self.text_input = None;
                        }
                        Err(err) => {
                            if let Some(m) = self.text_input.as_mut() {
                                m.error = Some(err.to_string());
                            }
                        }
                    },
                    InputKind::Meter => match raw.parse::<Meter>() {
                        Ok(meter) => {
                            let next_bar = self
                                .controller
                                .edited_bar()
                                .with_meter_preserving_feel(meter);
                            self.queue_bar_edit(next_bar);
                            self.text_input = None;
                        }
                        Err(err) => {
                            if let Some(m) = self.text_input.as_mut() {
                                m.error = Some(err.to_string());
                            }
                        }
                    },
                    InputKind::Grouping => match raw.parse::<Grouping>() {
                        Ok(grouping) => {
                            let cur = *self.controller.edited_bar();
                            match cur.with_grouping(grouping) {
                                Ok(next_bar) => {
                                    self.queue_bar_edit(next_bar);
                                    self.text_input = None;
                                }
                                Err(err) => {
                                    if let Some(m) = self.text_input.as_mut() {
                                        m.error = Some(err.to_string());
                                    }
                                }
                            }
                        }
                        Err(err) => {
                            if let Some(m) = self.text_input.as_mut() {
                                m.error = Some(err.to_string());
                            }
                        }
                    },
                    InputKind::PresetName => {
                        self.add_current_as_preset(raw);
                        self.text_input = None;
                    }
                }
            }
            KeyCode::Backspace => {
                input.buffer.pop();
                input.error = None;
            }
            KeyCode::Char(c) => {
                let accepted = match input.kind {
                    InputKind::Tempo => {
                        if c.is_ascii_digit() {
                            if let Some((_, frac)) = input.buffer.split_once('.') {
                                frac.is_empty()
                            } else {
                                input.buffer.len() < 3
                            }
                        } else {
                            c == '.' && !input.buffer.contains('.') && !input.buffer.is_empty()
                        }
                    }
                    InputKind::Meter => {
                        input.buffer.len() < 7
                            && (c.is_ascii_digit() || (c == '/' && !input.buffer.contains('/')))
                    }
                    InputKind::Grouping => {
                        input.buffer.len() < 32 && (c.is_ascii_digit() || c == '+')
                    }
                    InputKind::PresetName => input.buffer.len() < 48 && !c.is_control(),
                };
                if accepted {
                    input.buffer.push(c);
                    input.error = None;
                }
            }
            _ => {}
        }
    }

    fn handle_theme_picker_key(&mut self, key: KeyEvent) {
        let Some(mut picker) = self.theme_picker else {
            return;
        };
        let len = self.themes.len();
        if len == 0 {
            self.theme_picker = None;
            return;
        }

        match key.code {
            KeyCode::Esc => {
                self.active_theme_index = picker.previous.min(len - 1);
                self.theme_picker = None;
            }
            KeyCode::Enter => {
                self.active_theme_index = picker.selected.min(len - 1);
                let name = self.themes[self.active_theme_index].name.clone();
                self.status_notice = Some(format!("Theme: {name}"));
                self.theme_picker = None;
            }
            KeyCode::Char('j') | KeyCode::Down => {
                picker.selected = (picker.selected + 1) % len;
                self.active_theme_index = picker.selected;
                self.theme_picker = Some(picker);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                picker.selected = (picker.selected + len - 1) % len;
                self.active_theme_index = picker.selected;
                self.theme_picker = Some(picker);
            }
            _ if matches!(self.keymap.resolve(key), Some(Action::OpenThemePicker)) => {
                self.active_theme_index = picker.previous.min(len - 1);
                self.theme_picker = None;
            }
            _ => {}
        }
    }
}
