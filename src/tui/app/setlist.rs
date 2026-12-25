use crossterm::event::{KeyCode, KeyEvent};

use crate::config::{load_setlist, presets_file, save_global_presets, save_setlist};
use crate::domain::Setlist;

use super::{App, InputKind, SetlistSource, TextInputModal};

impl App {
    pub(super) fn handle_setlist_local_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => {
                if !self.setlist.active_setlist.is_empty() {
                    let idx = self
                        .setlist_cursor
                        .min(self.setlist.active_setlist.len() - 1);
                    self.apply_preset_at(idx);
                }
            }
            KeyCode::Char('<') => self.reorder_selected_preset(-1),
            KeyCode::Char('>') => self.reorder_selected_preset(1),
            KeyCode::Char('a') => {
                self.text_input = Some(TextInputModal::new(InputKind::PresetName));
            }
            KeyCode::Char('u') => self.update_selected_preset_from_current(),
            KeyCode::Char('s') => self.save_active_setlist(),
            KeyCode::Char('h') | KeyCode::Left => self.cycle_setlist_source(-1),
            KeyCode::Char('l') | KeyCode::Right => self.cycle_setlist_source(1),
            _ => {}
        }
    }

    pub(super) fn step_preset(&mut self, delta: isize) {
        let len = self.setlist.active_setlist.len();
        if len == 0 {
            self.status_notice = Some("No Presets in active Setlist".to_owned());
            return;
        }

        let reference = self
            .pending_preset_index
            .or(self.setlist.active_preset_index);
        let next_idx = match reference {
            None => {
                if delta >= 0 {
                    0
                } else {
                    len - 1
                }
            }
            Some(cur) => {
                let target = cur as isize + delta;
                if target < 0 {
                    self.status_notice = Some("Already at first Preset".to_owned());
                    return;
                }
                if target >= len as isize {
                    self.status_notice = Some("Already at last Preset".to_owned());
                    return;
                }
                target as usize
            }
        };

        self.setlist_cursor = next_idx;
        self.apply_preset_at(next_idx);
    }

    fn apply_preset_at(&mut self, index: usize) {
        let Some(preset) = self.setlist.active_setlist.get(index).cloned() else {
            return;
        };
        match self.controller.apply_preset(&preset) {
            Ok(()) => {
                if self.controller.is_playing() {
                    self.pending_preset_index = Some(index);
                    self.status_notice = Some(format!("Next Bar: {}", preset.name));
                } else {
                    self.setlist.active_preset_index = Some(index);
                    self.pending_preset_index = None;
                    self.status_notice = Some(format!("Preset: {}", preset.name));
                }
                self.clamp_accent_cursor();
            }
            Err(err) => {
                self.status_notice = Some(format!("Preset error: {err}"));
            }
        }
    }

    fn reorder_selected_preset(&mut self, delta: isize) {
        if self.setlist.active_setlist.len() < 2 {
            return;
        }
        let old = self
            .setlist_cursor
            .min(self.setlist.active_setlist.len() - 1);
        let moved = if delta < 0 {
            self.setlist.active_setlist.move_up(old)
        } else {
            self.setlist.active_setlist.move_down(old)
        };
        if let Some(new_idx) = moved {
            self.setlist_cursor = new_idx;
            remap_index_after_swap(&mut self.setlist.active_preset_index, old, new_idx);
            remap_index_after_swap(&mut self.pending_preset_index, old, new_idx);
            self.setlist_dirty = true;
            self.status_notice = Some("Reordered in memory (press s to save)".to_owned());
        }
    }

    pub(super) fn add_current_as_preset(&mut self, name: String) {
        let preset = self.controller.snapshot_as_preset(name.clone());
        self.setlist.active_setlist.presets.push(preset);
        let new_idx = self.setlist.active_setlist.len() - 1;
        self.setlist_cursor = new_idx;
        self.setlist.active_preset_index = Some(new_idx);
        self.setlist_dirty = true;
        self.status_notice = Some(format!("Added Preset '{name}' in memory (press s to save)"));
    }

    fn update_selected_preset_from_current(&mut self) {
        if self.setlist.active_setlist.is_empty() {
            self.status_notice = Some("No Preset selected (press a to add)".to_owned());
            return;
        }
        let idx = self
            .setlist_cursor
            .min(self.setlist.active_setlist.len() - 1);
        let existing = &self.setlist.active_setlist.presets[idx];
        let name = existing.name.clone();
        let base_preset = existing.base_preset.clone();
        let mut updated = self.controller.snapshot_as_preset(name.clone());
        updated.base_preset = base_preset;
        self.setlist.active_setlist.presets[idx] = updated;
        self.setlist_dirty = true;
        self.status_notice = Some(format!(
            "Updated Preset '{name}' in memory (press s to save)"
        ));
    }

    /// Writes the active Setlist or global Presets to disk ONLY on explicit user Save.
    pub(super) fn save_active_setlist(&mut self) {
        match &self.setlist.active_source {
            SetlistSource::ExternalFile { path } => {
                match save_setlist(
                    path,
                    &self.setlist.active_setlist,
                    &self.setlist.global_presets,
                ) {
                    Ok(()) => {
                        self.setlist_dirty = false;
                        self.status_notice = Some(format!("Saved Setlist: {}", path.display()));
                    }
                    Err(err) => {
                        self.status_notice = Some(format!("Save failed: {err}"));
                    }
                }
            }
            SetlistSource::GlobalPresets { path } => {
                let target = path
                    .clone()
                    .or_else(|| self.config_dir.as_deref().map(presets_file));
                let Some(dest) = target else {
                    self.status_notice =
                        Some("Cannot save: no config directory resolved".to_owned());
                    return;
                };
                match save_global_presets(&dest, &self.setlist.active_setlist.presets) {
                    Ok(()) => {
                        self.setlist.global_presets = self.setlist.active_setlist.presets.clone();
                        self.setlist.active_source = SetlistSource::GlobalPresets {
                            path: Some(dest.clone()),
                        };
                        self.setlist_dirty = false;
                        self.status_notice = Some(format!("Saved Presets: {}", dest.display()));
                    }
                    Err(err) => {
                        self.status_notice = Some(format!("Save failed: {err}"));
                    }
                }
            }
        }
    }

    /// Switches between Global Presets and discovered external YAML Setlists, skipping past
    /// any invalid YAML file rather than getting stuck on it.
    fn cycle_setlist_source(&mut self, delta: isize) {
        if self.setlist.discovered_setlists.is_empty() {
            return;
        }
        if self.setlist_dirty {
            self.status_notice =
                Some("Unsaved Setlist changes: press s to save before switching".to_owned());
            return;
        }

        // Slot 0 = Global Presets; slots 1..=N = discovered external Setlist files.
        let total = 1 + self.setlist.discovered_setlists.len();
        let current_slot = match &self.setlist.active_source {
            SetlistSource::GlobalPresets { .. } => 0,
            SetlistSource::ExternalFile { path } => self
                .setlist
                .discovered_setlists
                .iter()
                .position(|info| &info.path == path)
                .map(|i| i + 1)
                .unwrap_or(0),
        };

        let step = if delta >= 0 { 1isize } else { -1isize };
        let mut skipped_error: Option<String> = None;

        for offset in 1..=total {
            let candidate = (current_slot as isize + step * offset as isize)
                .rem_euclid(total as isize) as usize;
            if candidate == 0 {
                self.setlist.active_setlist =
                    Setlist::new("Global Presets", self.setlist.global_presets.clone());
                self.setlist.active_source = SetlistSource::GlobalPresets {
                    path: self.config_dir.as_deref().map(presets_file),
                };
                self.setlist.active_preset_index = None;
                self.pending_preset_index = None;
                self.setlist_cursor = 0;
                self.status_notice = Some(match skipped_error {
                    Some(err) => format!("Switched to Global Presets (skipped broken file: {err})"),
                    None => "Switched to Global Presets".to_owned(),
                });
                return;
            }

            let info = self.setlist.discovered_setlists[candidate - 1].clone();
            match load_setlist(&info.path, &self.setlist.global_presets) {
                Ok(loaded) => {
                    let name = loaded.name.clone();
                    self.setlist.active_setlist = loaded;
                    self.setlist.active_source = SetlistSource::ExternalFile { path: info.path };
                    self.setlist.active_preset_index = None;
                    self.pending_preset_index = None;
                    self.setlist_cursor = 0;
                    self.status_notice = Some(match skipped_error {
                        Some(err) => format!("Loaded Setlist: {name} (skipped: {err})"),
                        None => format!("Loaded Setlist: {name}"),
                    });
                    return;
                }
                Err(err) => {
                    skipped_error = Some(err.to_string());
                }
            }
        }

        if let Some(err) = skipped_error {
            self.status_notice = Some(format!("Setlist load failed: {err}"));
        }
    }
}

fn remap_index_after_swap(slot: &mut Option<usize>, a: usize, b: usize) {
    if let Some(idx) = *slot {
        if idx == a {
            *slot = Some(b);
        } else if idx == b {
            *slot = Some(a);
        }
    }
}
