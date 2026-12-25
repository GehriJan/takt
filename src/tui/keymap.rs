use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Semantic user actions dispatched by the TUI keymap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    TogglePlay,
    TempoUp,
    TempoDown,
    TempoUpCoarse,
    TempoDownCoarse,
    TempoUpFine,
    TempoDownFine,
    EnterTempo,
    TapTempo,
    ToggleMute,
    TogglePendulum,
    FocusMetronome,
    FocusRhythm,
    FocusSound,
    NextPane,
    PrevPane,
    PaneLeft,
    PaneDown,
    PaneUp,
    PaneRight,
    ToggleHelp,
    Quit,
}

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

    /// Normalizes a raw `crossterm` [`KeyEvent`] into a lookup [`KeyBinding`].
    ///
    /// Printable characters ignore the `SHIFT` modifier bit because terminals vary on
    /// whether shifted characters like `'K'`, `'?'`, or `'+'` report `KeyModifiers::SHIFT`.
    /// `BackTab` also strips `SHIFT` for consistency across terminals.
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
}

/// Maps normalized key bindings to semantic [`Action`]s.
#[derive(Debug, Clone)]
pub struct Keymap {
    bindings: HashMap<KeyBinding, Action>,
}

impl Keymap {
    /// Looks up the semantic [`Action`] bound to `event`, if any.
    pub fn resolve(&self, event: KeyEvent) -> Option<Action> {
        let key = KeyBinding::from_event(event);
        self.bindings.get(&key).copied()
    }

    /// Rebinds a [`KeyBinding`] to an [`Action`].
    pub fn bind(&mut self, binding: KeyBinding, action: Action) {
        self.bindings.insert(binding, action);
    }
}

impl Default for Keymap {
    fn default() -> Self {
        let mut bindings = HashMap::new();

        // Transport
        bindings.insert(KeyBinding::char(' '), Action::TogglePlay);
        bindings.insert(KeyBinding::char('m'), Action::ToggleMute);
        bindings.insert(KeyBinding::char('t'), Action::TapTempo);

        // Tempo ±1 BPM (also local j/k navigation in secondary panes)
        bindings.insert(KeyBinding::char('k'), Action::TempoUp);
        bindings.insert(KeyBinding::char('j'), Action::TempoDown);
        bindings.insert(
            KeyBinding::new(KeyCode::Up, KeyModifiers::NONE),
            Action::TempoUp,
        );
        bindings.insert(
            KeyBinding::new(KeyCode::Down, KeyModifiers::NONE),
            Action::TempoDown,
        );

        // Tempo ±5 BPM (Shift)
        bindings.insert(KeyBinding::char('K'), Action::TempoUpCoarse);
        bindings.insert(KeyBinding::char('J'), Action::TempoDownCoarse);
        bindings.insert(
            KeyBinding::new(KeyCode::Up, KeyModifiers::SHIFT),
            Action::TempoUpCoarse,
        );
        bindings.insert(
            KeyBinding::new(KeyCode::Down, KeyModifiers::SHIFT),
            Action::TempoDownCoarse,
        );

        // Tempo fine-tune ±0.1 BPM
        bindings.insert(KeyBinding::char(']'), Action::TempoUpFine);
        bindings.insert(KeyBinding::char('['), Action::TempoDownFine);
        bindings.insert(KeyBinding::char('+'), Action::TempoUpFine);
        bindings.insert(KeyBinding::char('='), Action::TempoUpFine);
        bindings.insert(KeyBinding::char('-'), Action::TempoDownFine);
        bindings.insert(
            KeyBinding::new(KeyCode::Char('k'), KeyModifiers::ALT),
            Action::TempoUpFine,
        );
        bindings.insert(
            KeyBinding::new(KeyCode::Char('j'), KeyModifiers::ALT),
            Action::TempoDownFine,
        );
        bindings.insert(
            KeyBinding::new(KeyCode::Up, KeyModifiers::ALT),
            Action::TempoUpFine,
        );
        bindings.insert(
            KeyBinding::new(KeyCode::Down, KeyModifiers::ALT),
            Action::TempoDownFine,
        );

        // Direct Tempo entry
        bindings.insert(KeyBinding::char('b'), Action::EnterTempo);

        // Rehearsal View numbered panes & Vim directional pane movement
        bindings.insert(KeyBinding::char('1'), Action::FocusMetronome);
        bindings.insert(KeyBinding::char('2'), Action::FocusRhythm);
        bindings.insert(KeyBinding::char('4'), Action::FocusSound);
        bindings.insert(
            KeyBinding::new(KeyCode::Tab, KeyModifiers::NONE),
            Action::NextPane,
        );
        bindings.insert(
            KeyBinding::new(KeyCode::BackTab, KeyModifiers::NONE),
            Action::PrevPane,
        );
        bindings.insert(
            KeyBinding::new(KeyCode::Char('h'), KeyModifiers::CONTROL),
            Action::PaneLeft,
        );
        bindings.insert(
            KeyBinding::new(KeyCode::Char('j'), KeyModifiers::CONTROL),
            Action::PaneDown,
        );
        bindings.insert(
            KeyBinding::new(KeyCode::Char('k'), KeyModifiers::CONTROL),
            Action::PaneUp,
        );
        bindings.insert(
            KeyBinding::new(KeyCode::Char('l'), KeyModifiers::CONTROL),
            Action::PaneRight,
        );

        // Visual & overlays
        bindings.insert(KeyBinding::char('P'), Action::TogglePendulum);
        bindings.insert(KeyBinding::char('?'), Action::ToggleHelp);

        // Exit
        bindings.insert(KeyBinding::char('q'), Action::Quit);
        bindings.insert(
            KeyBinding::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
            Action::Quit,
        );

        Self { bindings }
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
            km.resolve(key(KeyCode::Char('K'), KeyModifiers::NONE)),
            Some(Action::TempoUpCoarse)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Up, KeyModifiers::SHIFT)),
            Some(Action::TempoUpCoarse)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char(']'), KeyModifiers::NONE)),
            Some(Action::TempoUpFine)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char('['), KeyModifiers::NONE)),
            Some(Action::TempoDownFine)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char('1'), KeyModifiers::NONE)),
            Some(Action::FocusMetronome)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char('2'), KeyModifiers::NONE)),
            Some(Action::FocusRhythm)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char('4'), KeyModifiers::NONE)),
            Some(Action::FocusSound)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Tab, KeyModifiers::NONE)),
            Some(Action::NextPane)
        );
        assert_eq!(
            km.resolve(key(KeyCode::BackTab, KeyModifiers::SHIFT)),
            Some(Action::PrevPane)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char('h'), KeyModifiers::CONTROL)),
            Some(Action::PaneLeft)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char('?'), KeyModifiers::SHIFT)),
            Some(Action::ToggleHelp)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char('P'), KeyModifiers::SHIFT)),
            Some(Action::TogglePendulum)
        );
        assert_eq!(
            km.resolve(key(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(Action::Quit)
        );
    }
}
