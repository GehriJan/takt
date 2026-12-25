use std::fmt;

/// Canonical semantic actions remappable in `config.toml` `[keymap]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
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
    ToggleView,
    OpenThemePicker,
    NextPreset,
    PrevPreset,
    SaveSetlist,
    FocusMetronome,
    FocusRhythm,
    FocusSetlist,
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

impl Action {
    /// All supported actions in canonical order.
    pub const ALL: [Self; 28] = [
        Self::TogglePlay,
        Self::TempoUp,
        Self::TempoDown,
        Self::TempoUpCoarse,
        Self::TempoDownCoarse,
        Self::TempoUpFine,
        Self::TempoDownFine,
        Self::EnterTempo,
        Self::TapTempo,
        Self::ToggleMute,
        Self::TogglePendulum,
        Self::ToggleView,
        Self::OpenThemePicker,
        Self::NextPreset,
        Self::PrevPreset,
        Self::SaveSetlist,
        Self::FocusMetronome,
        Self::FocusRhythm,
        Self::FocusSetlist,
        Self::FocusSound,
        Self::NextPane,
        Self::PrevPane,
        Self::PaneLeft,
        Self::PaneDown,
        Self::PaneUp,
        Self::PaneRight,
        Self::ToggleHelp,
        Self::Quit,
    ];

    /// Canonical `config.toml` `[keymap]` field name for this action.
    pub const fn config_name(self) -> &'static str {
        match self {
            Self::TogglePlay => "toggle_play",
            Self::TempoUp => "tempo_up",
            Self::TempoDown => "tempo_down",
            Self::TempoUpCoarse => "tempo_up_coarse",
            Self::TempoDownCoarse => "tempo_down_coarse",
            Self::TempoUpFine => "tempo_up_fine",
            Self::TempoDownFine => "tempo_down_fine",
            Self::EnterTempo => "enter_tempo",
            Self::TapTempo => "tap_tempo",
            Self::ToggleMute => "toggle_mute",
            Self::TogglePendulum => "toggle_pendulum",
            Self::ToggleView => "toggle_view",
            Self::OpenThemePicker => "open_theme_picker",
            Self::NextPreset => "next_preset",
            Self::PrevPreset => "prev_preset",
            Self::SaveSetlist => "save_setlist",
            Self::FocusMetronome => "focus_metronome",
            Self::FocusRhythm => "focus_rhythm",
            Self::FocusSetlist => "focus_setlist",
            Self::FocusSound => "focus_sound",
            Self::NextPane => "next_pane",
            Self::PrevPane => "prev_pane",
            Self::PaneLeft => "pane_left",
            Self::PaneDown => "pane_down",
            Self::PaneUp => "pane_up",
            Self::PaneRight => "pane_right",
            Self::ToggleHelp => "toggle_help",
            Self::Quit => "quit",
        }
    }

    /// Parses a `config.toml` `[keymap]` action name (case-insensitive).
    pub fn from_config_name(name: &str) -> Option<Self> {
        let lower = name.trim().to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|action| action.config_name() == lower)
    }

    /// Comma-separated list of all valid action names for error diagnostics.
    pub fn valid_names_list() -> String {
        Self::ALL
            .iter()
            .map(|a| a.config_name())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Backend-agnostic key code parsed from `config.toml` `[keymap]` entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeySpecCode {
    Char(char),
    Enter,
    Esc,
    Tab,
    BackTab,
    Backspace,
    Up,
    Down,
    Left,
    Right,
}

/// Backend-agnostic normalized key combination parsed from `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeySpec {
    pub code: KeySpecCode,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl KeySpec {
    /// Parses a human-friendly key specification such as `"space"`, `"k"`, `"K"`,
    /// `"shift+up"`, `"ctrl+h"`, `"alt+j"`, `"shift+tab"`, `"+"`, or `"ctrl+c"`.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("empty key binding".to_owned());
        }

        // Bare "+" is the plus character itself; "ctrl++" / "alt++" has "+" as the key.
        let (mod_part, key_part) = if trimmed == "+" {
            ("", "+")
        } else if let Some(prefix) = trimmed.strip_suffix("++") {
            (prefix, "+")
        } else if let Some((mods, key)) = trimmed.rsplit_once('+') {
            (mods, key)
        } else {
            ("", trimmed)
        };

        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        if !mod_part.is_empty() {
            for part in mod_part.split('+') {
                match part.trim().to_ascii_lowercase().as_str() {
                    "ctrl" | "control" | "c" => ctrl = true,
                    "alt" | "meta" | "a" => alt = true,
                    "shift" | "s" => shift = true,
                    other => {
                        return Err(format!(
                            "unknown modifier '{other}' in '{raw}': expected ctrl, alt, or shift"
                        ));
                    }
                }
            }
        }

        let key_trimmed = key_part.trim();
        let lower = key_trimmed.to_ascii_lowercase();
        let mut code = match lower.as_str() {
            "space" => KeySpecCode::Char(' '),
            "enter" | "return" => KeySpecCode::Enter,
            "esc" | "escape" => KeySpecCode::Esc,
            "tab" => KeySpecCode::Tab,
            "backtab" => KeySpecCode::BackTab,
            "backspace" | "bs" => KeySpecCode::Backspace,
            "up" => KeySpecCode::Up,
            "down" => KeySpecCode::Down,
            "left" => KeySpecCode::Left,
            "right" => KeySpecCode::Right,
            _ => {
                let mut chars = key_trimmed.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => KeySpecCode::Char(c),
                    _ => {
                        return Err(format!(
                            "unknown key '{key_trimmed}' in '{raw}': expected a single character or space/enter/esc/tab/backtab/backspace/up/down/left/right"
                        ));
                    }
                }
            }
        };

        // Normalize shift+tab -> BackTab and strip shift on printable characters to match crossterm.
        if code == KeySpecCode::Tab && shift {
            code = KeySpecCode::BackTab;
            shift = false;
        } else if code == KeySpecCode::BackTab {
            shift = false;
        } else if let KeySpecCode::Char(c) = code {
            if shift && c.is_ascii_lowercase() {
                code = KeySpecCode::Char(c.to_ascii_uppercase());
            }
            shift = false;
        }

        Ok(Self {
            code,
            ctrl,
            alt,
            shift,
        })
    }
}

impl fmt::Display for KeySpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            f.write_str("C-")?;
        }
        if self.alt {
            f.write_str("A-")?;
        }
        if self.shift {
            f.write_str("S-")?;
        }
        match self.code {
            KeySpecCode::Char(' ') => f.write_str("Space"),
            KeySpecCode::Char(c) => write!(f, "{c}"),
            KeySpecCode::Enter => f.write_str("Enter"),
            KeySpecCode::Esc => f.write_str("Esc"),
            KeySpecCode::Tab => f.write_str("Tab"),
            KeySpecCode::BackTab => f.write_str("S-Tab"),
            KeySpecCode::Backspace => f.write_str("Bksp"),
            KeySpecCode::Up => f.write_str("↑"),
            KeySpecCode::Down => f.write_str("↓"),
            KeySpecCode::Left => f.write_str("←"),
            KeySpecCode::Right => f.write_str("→"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_key_specs_with_modifiers_and_special_keys() {
        let sp = KeySpec::parse("space").unwrap();
        assert_eq!(sp.code, KeySpecCode::Char(' '));
        assert_eq!(sp.to_string(), "Space");

        let shifted_up = KeySpec::parse("shift+up").unwrap();
        assert_eq!(shifted_up.code, KeySpecCode::Up);
        assert!(shifted_up.shift);
        assert_eq!(shifted_up.to_string(), "S-↑");

        let backtab = KeySpec::parse("shift+tab").unwrap();
        assert_eq!(backtab.code, KeySpecCode::BackTab);
        assert!(!backtab.shift);

        let plus = KeySpec::parse("+").unwrap();
        assert_eq!(plus.code, KeySpecCode::Char('+'));

        let upper = KeySpec::parse("shift+k").unwrap();
        assert_eq!(upper.code, KeySpecCode::Char('K'));
        assert!(!upper.shift);

        let ctrl_h = KeySpec::parse("ctrl+h").unwrap();
        assert_eq!(ctrl_h.code, KeySpecCode::Char('h'));
        assert!(ctrl_h.ctrl);
        assert_eq!(ctrl_h.to_string(), "C-h");

        assert!(KeySpec::parse("hyper+x").is_err());
        assert!(KeySpec::parse("f99").is_err());
    }

    #[test]
    fn action_roundtrips_with_config_name() {
        for action in Action::ALL {
            assert_eq!(Action::from_config_name(action.config_name()), Some(action));
        }
    }
}
