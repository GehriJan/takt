use std::collections::{BTreeMap, HashMap};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub use crate::config::Action;
use crate::config::{KeySpec, KeySpecCode};

/// Normalized key combination used as a lookup key in [`Keymap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyBinding {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
}

impl KeyBinding {
    pub const fn new(code: KeyCode, modifiers: KeyModifiers) -> Self {
        Self { code, modifiers }
    }

    pub const fn char(c: char) -> Self {
        Self::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    /// Converts a backend-agnostic [`KeySpec`] parsed from `config.toml` into a [`KeyBinding`].
    pub fn from_spec(spec: KeySpec) -> Self {
        let mut modifiers = KeyModifiers::NONE;
        if spec.ctrl {
            modifiers.insert(KeyModifiers::CONTROL);
        }
        if spec.alt {
            modifiers.insert(KeyModifiers::ALT);
        }
        if spec.shift {
            modifiers.insert(KeyModifiers::SHIFT);
        }
        let code = match spec.code {
            KeySpecCode::Char(c) => KeyCode::Char(c),
            KeySpecCode::Enter => KeyCode::Enter,
            KeySpecCode::Esc => KeyCode::Esc,
            KeySpecCode::Tab => KeyCode::Tab,
            KeySpecCode::BackTab => KeyCode::BackTab,
            KeySpecCode::Backspace => KeyCode::Backspace,
            KeySpecCode::Up => KeyCode::Up,
            KeySpecCode::Down => KeyCode::Down,
            KeySpecCode::Left => KeyCode::Left,
            KeySpecCode::Right => KeyCode::Right,
        };
        if matches!(code, KeyCode::Char(_) | KeyCode::BackTab) {
            modifiers.remove(KeyModifiers::SHIFT);
        }
        Self { code, modifiers }
    }

    /// Converts this [`KeyBinding`] back to a [`KeySpec`] when representable.
    pub fn to_spec(self) -> Option<KeySpec> {
        let code = match self.code {
            KeyCode::Char(c) => KeySpecCode::Char(c),
            KeyCode::Enter => KeySpecCode::Enter,
            KeyCode::Esc => KeySpecCode::Esc,
            KeyCode::Tab => KeySpecCode::Tab,
            KeyCode::BackTab => KeySpecCode::BackTab,
            KeyCode::Backspace => KeySpecCode::Backspace,
            KeyCode::Up => KeySpecCode::Up,
            KeyCode::Down => KeySpecCode::Down,
            KeyCode::Left => KeySpecCode::Left,
            KeyCode::Right => KeySpecCode::Right,
            _ => return None,
        };
        Some(KeySpec {
            code,
            ctrl: self.modifiers.contains(KeyModifiers::CONTROL),
            alt: self.modifiers.contains(KeyModifiers::ALT),
            shift: self.modifiers.contains(KeyModifiers::SHIFT),
        })
    }

    /// Normalizes a raw `crossterm` [`KeyEvent`] into a lookup [`KeyBinding`].
    ///
    /// Printable characters and `BackTab` ignore `SHIFT` because terminals vary on whether
    /// shifted characters like `'K'`, `'?'`, or `'+'` report `KeyModifiers::SHIFT`.
    pub fn from_event(event: KeyEvent) -> Self {
        let mut modifiers = event.modifiers;
        if matches!(event.code, KeyCode::Char(_) | KeyCode::BackTab) {
            modifiers.remove(KeyModifiers::SHIFT);
        }
        Self {
            code: event.code,
            modifiers,
        }
    }

    /// Concise human-readable label for help overlays and footer key hints.
    pub fn display_label(self) -> String {
        match self.to_spec() {
            Some(spec) => spec.to_string(),
            None => format!("{:?}", self.code),
        }
    }
}

/// Maps normalized key bindings to semantic [`Action`]s and tracks active labels for help/hints.
#[derive(Debug, Clone)]
pub struct Keymap {
    bindings: HashMap<KeyBinding, Action>,
    action_keys: HashMap<Action, Vec<KeyBinding>>,
}

impl Keymap {
    /// Builds a [`Keymap`] starting from built-in defaults and applying user overrides from `config.toml`.
    pub fn from_config(overrides: &BTreeMap<Action, Vec<KeySpec>>) -> Self {
        let mut km = Self::default();
        for (&action, specs) in overrides {
            let keys: Vec<KeyBinding> = specs.iter().copied().map(KeyBinding::from_spec).collect();
            km.set_action_keys(action, keys);
        }
        km
    }

    /// Looks up the semantic [`Action`] bound to `event`, if any.
    pub fn resolve(&self, event: KeyEvent) -> Option<Action> {
        let key = KeyBinding::from_event(event);
        self.bindings.get(&key).copied()
    }

    /// Replaces all bindings for `action` with `keys`, clearing any previous conflicts.
    pub fn set_action_keys(&mut self, action: Action, keys: Vec<KeyBinding>) {
        if let Some(old_keys) = self.action_keys.remove(&action) {
            for old in old_keys {
                if self.bindings.get(&old) == Some(&action) {
                    self.bindings.remove(&old);
                }
            }
        }

        let mut deduped = Vec::with_capacity(keys.len());
        for key in keys {
            if let Some(prev_action) = self.bindings.insert(key, action)
                && prev_action != action
                && let Some(prev_list) = self.action_keys.get_mut(&prev_action)
            {
                prev_list.retain(|&k| k != key);
            }
            if !deduped.contains(&key) {
                deduped.push(key);
            }
        }
        self.action_keys.insert(action, deduped);
    }

    /// Returns up to `max_keys` formatted labels for `action`, joined with `"/"`.
    pub fn keys_label(&self, action: Action, max_keys: usize) -> String {
        match self.action_keys.get(&action) {
            Some(keys) if !keys.is_empty() => keys
                .iter()
                .take(max_keys.max(1))
                .map(|k| k.display_label())
                .collect::<Vec<_>>()
                .join("/"),
            _ => "—".to_owned(),
        }
    }

    /// Returns the primary (first) key label bound to `action`.
    pub fn primary_key(&self, action: Action) -> String {
        self.keys_label(action, 1)
    }

    fn insert_default(&mut self, action: Action, keys: &[KeyBinding]) {
        self.set_action_keys(action, keys.to_vec());
    }
}

impl Default for Keymap {
    fn default() -> Self {
        let mut km = Self {
            bindings: HashMap::new(),
            action_keys: HashMap::new(),
        };

        // Transport
        km.insert_default(Action::TogglePlay, &[KeyBinding::char(' ')]);
        km.insert_default(Action::ToggleMute, &[KeyBinding::char('m')]);
        km.insert_default(Action::TapTempo, &[KeyBinding::char('t')]);

        // Tempo ±1 BPM
        km.insert_default(
            Action::TempoUp,
            &[
                KeyBinding::char('k'),
                KeyBinding::new(KeyCode::Up, KeyModifiers::NONE),
            ],
        );
        km.insert_default(
            Action::TempoDown,
            &[
                KeyBinding::char('j'),
                KeyBinding::new(KeyCode::Down, KeyModifiers::NONE),
            ],
        );

        // Tempo ±5 BPM (Shift)
        km.insert_default(
            Action::TempoUpCoarse,
            &[
                KeyBinding::char('K'),
                KeyBinding::new(KeyCode::Up, KeyModifiers::SHIFT),
            ],
        );
        km.insert_default(
            Action::TempoDownCoarse,
            &[
                KeyBinding::char('J'),
                KeyBinding::new(KeyCode::Down, KeyModifiers::SHIFT),
            ],
        );

        // Tempo fine-tune ±0.1 BPM
        km.insert_default(
            Action::TempoUpFine,
            &[
                KeyBinding::char(']'),
                KeyBinding::char('+'),
                KeyBinding::char('='),
                KeyBinding::new(KeyCode::Char('k'), KeyModifiers::ALT),
                KeyBinding::new(KeyCode::Up, KeyModifiers::ALT),
            ],
        );
        km.insert_default(
            Action::TempoDownFine,
            &[
                KeyBinding::char('['),
                KeyBinding::char('-'),
                KeyBinding::new(KeyCode::Char('j'), KeyModifiers::ALT),
                KeyBinding::new(KeyCode::Down, KeyModifiers::ALT),
            ],
        );

        // Direct Tempo entry
        km.insert_default(Action::EnterTempo, &[KeyBinding::char('b')]);

        // Rehearsal View numbered panes & Vim directional pane movement
        km.insert_default(Action::FocusMetronome, &[KeyBinding::char('1')]);
        km.insert_default(Action::FocusRhythm, &[KeyBinding::char('2')]);
        km.insert_default(Action::FocusSetlist, &[KeyBinding::char('3')]);
        km.insert_default(Action::FocusSound, &[KeyBinding::char('4')]);
        km.insert_default(
            Action::NextPane,
            &[KeyBinding::new(KeyCode::Tab, KeyModifiers::NONE)],
        );
        km.insert_default(
            Action::PrevPane,
            &[KeyBinding::new(KeyCode::BackTab, KeyModifiers::NONE)],
        );
        km.insert_default(
            Action::PaneLeft,
            &[KeyBinding::new(KeyCode::Char('h'), KeyModifiers::CONTROL)],
        );
        km.insert_default(
            Action::PaneDown,
            &[KeyBinding::new(KeyCode::Char('j'), KeyModifiers::CONTROL)],
        );
        km.insert_default(
            Action::PaneUp,
            &[KeyBinding::new(KeyCode::Char('k'), KeyModifiers::CONTROL)],
        );
        km.insert_default(
            Action::PaneRight,
            &[KeyBinding::new(KeyCode::Char('l'), KeyModifiers::CONTROL)],
        );

        // Setlist & Preset controls
        km.insert_default(Action::NextPreset, &[KeyBinding::char('n')]);
        km.insert_default(Action::PrevPreset, &[KeyBinding::char('p')]);
        km.insert_default(
            Action::SaveSetlist,
            &[KeyBinding::new(KeyCode::Char('s'), KeyModifiers::CONTROL)],
        );

        // Visual, Live View toggle, Theme Picker & overlays
        km.insert_default(Action::TogglePendulum, &[KeyBinding::char('P')]);
        km.insert_default(Action::ToggleView, &[KeyBinding::char('v')]);
        km.insert_default(Action::OpenThemePicker, &[KeyBinding::char('T')]);
        km.insert_default(Action::ToggleHelp, &[KeyBinding::char('?')]);

        // Exit
        km.insert_default(
            Action::Quit,
            &[
                KeyBinding::char('q'),
                KeyBinding::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
            ],
        );

        km
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn default_keymap_resolves_core_transport_tempo_and_pane_keys() {
        let km = Keymap::default();
        assert_eq!(
            km.resolve(key(KeyCode::Char(' '), KeyModifiers::NONE)),
            Some(Action::TogglePlay)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char('k'), KeyModifiers::NONE)),
            Some(Action::TempoUp)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Down, KeyModifiers::NONE)),
            Some(Action::TempoDown)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char('K'), KeyModifiers::SHIFT)),
            Some(Action::TempoUpCoarse)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char('T'), KeyModifiers::SHIFT)),
            Some(Action::OpenThemePicker)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char('1'), KeyModifiers::NONE)),
            Some(Action::FocusMetronome)
        );
        assert_eq!(
            km.resolve(key(KeyCode::BackTab, KeyModifiers::SHIFT)),
            Some(Action::PrevPane)
        );
        assert_eq!(km.keys_label(Action::TempoUp, 2), "k/↑");
    }

    #[test]
    fn config_overrides_remap_actions_and_update_display_labels() {
        let mut overrides = BTreeMap::new();
        overrides.insert(Action::TogglePlay, vec![KeySpec::parse("p").unwrap()]);
        overrides.insert(
            Action::OpenThemePicker,
            vec![KeySpec::parse("ctrl+t").unwrap()],
        );
        overrides.insert(Action::Quit, vec![KeySpec::parse("Q").unwrap()]);

        let km = Keymap::from_config(&overrides);
        assert_eq!(
            km.resolve(key(KeyCode::Char(' '), KeyModifiers::NONE)),
            None
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char('p'), KeyModifiers::NONE)),
            Some(Action::TogglePlay)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char('t'), KeyModifiers::CONTROL)),
            Some(Action::OpenThemePicker)
        );
        assert_eq!(km.primary_key(Action::TogglePlay), "p");
        assert_eq!(km.primary_key(Action::OpenThemePicker), "C-t");
        assert_eq!(km.primary_key(Action::Quit), "Q");
    }
}
