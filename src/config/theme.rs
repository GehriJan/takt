use std::collections::{BTreeMap, HashSet};
use std::fmt;

use serde::Deserialize;

use crate::config::settings::ConfigError;

/// Named ANSI terminal color (independent of any TUI backend).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnsiColor {
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    Gray,
    DarkGray,
    LightRed,
    LightGreen,
    LightYellow,
    LightBlue,
    LightMagenta,
    LightCyan,
    White,
}

/// Backend-agnostic semantic color value parsed from `#RRGGBB` hex or ANSI color names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeColor {
    Reset,
    Ansi(AnsiColor),
    Rgb(u8, u8, u8),
}

impl ThemeColor {
    /// Parses a `#RRGGBB` hex string or a named ANSI color (case-insensitive).
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if let Some(hex) = trimmed.strip_prefix('#') {
            if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!(
                    "expected #RRGGBB hex (6 hex digits) or ANSI color name, got '{raw}'"
                ));
            }
            let r = u8::from_str_radix(&hex[0..2], 16).map_err(|_| raw.to_owned())?;
            let g = u8::from_str_radix(&hex[2..4], 16).map_err(|_| raw.to_owned())?;
            let b = u8::from_str_radix(&hex[4..6], 16).map_err(|_| raw.to_owned())?;
            return Ok(Self::Rgb(r, g, b));
        }

        let normalized: String = trimmed
            .chars()
            .filter(|c| *c != '-' && *c != '_' && !c.is_ascii_whitespace())
            .map(|c| c.to_ascii_lowercase())
            .collect();

        let color = match normalized.as_str() {
            "reset" | "default" => Self::Reset,
            "black" => Self::Ansi(AnsiColor::Black),
            "red" => Self::Ansi(AnsiColor::Red),
            "green" => Self::Ansi(AnsiColor::Green),
            "yellow" => Self::Ansi(AnsiColor::Yellow),
            "blue" => Self::Ansi(AnsiColor::Blue),
            "magenta" | "purple" => Self::Ansi(AnsiColor::Magenta),
            "cyan" => Self::Ansi(AnsiColor::Cyan),
            "gray" | "grey" => Self::Ansi(AnsiColor::Gray),
            "darkgray" | "darkgrey" | "brightblack" => Self::Ansi(AnsiColor::DarkGray),
            "lightred" | "brightred" => Self::Ansi(AnsiColor::LightRed),
            "lightgreen" | "brightgreen" => Self::Ansi(AnsiColor::LightGreen),
            "lightyellow" | "brightyellow" => Self::Ansi(AnsiColor::LightYellow),
            "lightblue" | "brightblue" => Self::Ansi(AnsiColor::LightBlue),
            "lightmagenta" | "brightmagenta" => Self::Ansi(AnsiColor::LightMagenta),
            "lightcyan" | "brightcyan" => Self::Ansi(AnsiColor::LightCyan),
            "white" | "brightwhite" => Self::Ansi(AnsiColor::White),
            _ => {
                return Err(format!(
                    "unknown color '{raw}': expected #RRGGBB hex or an ANSI color name (e.g. red, cyan, dark-gray, reset)"
                ));
            }
        };
        Ok(color)
    }
}

impl fmt::Display for ThemeColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Reset => f.write_str("reset"),
            Self::Ansi(c) => write!(f, "{c:?}"),
            Self::Rgb(r, g, b) => write!(f, "#{r:02x}{g:02x}{b:02x}"),
        }
    }
}

/// Complete resolved Color Theme palette with semantic roles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemePalette {
    pub name: String,
    pub is_builtin: bool,
    pub bg: ThemeColor,
    pub surface: ThemeColor,
    pub text: ThemeColor,
    pub muted: ThemeColor,
    pub border: ThemeColor,
    pub border_focused: ThemeColor,
    pub accent_strong: ThemeColor,
    pub accent_medium: ThemeColor,
    pub accent_soft: ThemeColor,
    pub accent_mute: ThemeColor,
    pub active_beat: ThemeColor,
    pub flash: ThemeColor,
    pub playhead: ThemeColor,
    pub pendulum_arc: ThemeColor,
    pub pendulum_bob: ThemeColor,
    pub status_ok: ThemeColor,
    pub status_warn: ThemeColor,
    pub status_error: ThemeColor,
    pub pending: ThemeColor,
}

impl Default for ThemePalette {
    fn default() -> Self {
        builtin_default()
    }
}

/// Returns all five built-in Color Themes in canonical display order.
pub fn builtin_themes() -> Vec<ThemePalette> {
    vec![
        builtin_default(),
        builtin_gruvbox_dark(),
        builtin_tokyonight(),
        builtin_catppuccin_mocha(),
        builtin_high_contrast(),
    ]
}

/// Looks up a built-in Color Theme by name (case-insensitive).
pub fn builtin_theme(name: &str) -> Option<ThemePalette> {
    let lower = name.trim().to_ascii_lowercase();
    builtin_themes().into_iter().find(|t| t.name == lower)
}

fn builtin_default() -> ThemePalette {
    use AnsiColor::*;
    ThemePalette {
        name: "default".to_owned(),
        is_builtin: true,
        bg: ThemeColor::Reset,
        surface: ThemeColor::Ansi(DarkGray),
        text: ThemeColor::Ansi(White),
        muted: ThemeColor::Ansi(Gray),
        border: ThemeColor::Ansi(DarkGray),
        border_focused: ThemeColor::Ansi(Cyan),
        accent_strong: ThemeColor::Ansi(LightRed),
        accent_medium: ThemeColor::Ansi(Yellow),
        accent_soft: ThemeColor::Ansi(Cyan),
        accent_mute: ThemeColor::Ansi(DarkGray),
        active_beat: ThemeColor::Ansi(LightGreen),
        flash: ThemeColor::Ansi(LightYellow),
        playhead: ThemeColor::Ansi(LightCyan),
        pendulum_arc: ThemeColor::Ansi(DarkGray),
        pendulum_bob: ThemeColor::Ansi(LightCyan),
        status_ok: ThemeColor::Ansi(Green),
        status_warn: ThemeColor::Ansi(Yellow),
        status_error: ThemeColor::Ansi(Red),
        pending: ThemeColor::Ansi(Magenta),
    }
}

fn builtin_gruvbox_dark() -> ThemePalette {
    const fn rgb(r: u8, g: u8, b: u8) -> ThemeColor {
        ThemeColor::Rgb(r, g, b)
    }
    ThemePalette {
        name: "gruvbox-dark".to_owned(),
        is_builtin: true,
        bg: rgb(0x28, 0x28, 0x28),
        surface: rgb(0x3c, 0x38, 0x36),
        text: rgb(0xeb, 0xdb, 0xb2),
        muted: rgb(0x92, 0x83, 0x74),
        border: rgb(0x50, 0x49, 0x45),
        border_focused: rgb(0xfe, 0x80, 0x19),
        accent_strong: rgb(0xfb, 0x49, 0x34),
        accent_medium: rgb(0xfa, 0xbd, 0x2f),
        accent_soft: rgb(0x83, 0xa5, 0x98),
        accent_mute: rgb(0x66, 0x5c, 0x54),
        active_beat: rgb(0xb8, 0xbb, 0x26),
        flash: rgb(0xfa, 0xbd, 0x2f),
        playhead: rgb(0x8e, 0xc0, 0x7c),
        pendulum_arc: rgb(0x66, 0x5c, 0x54),
        pendulum_bob: rgb(0xfe, 0x80, 0x19),
        status_ok: rgb(0xb8, 0xbb, 0x26),
        status_warn: rgb(0xfa, 0xbd, 0x2f),
        status_error: rgb(0xfb, 0x49, 0x34),
        pending: rgb(0xd3, 0x86, 0x9b),
    }
}

fn builtin_tokyonight() -> ThemePalette {
    const fn rgb(r: u8, g: u8, b: u8) -> ThemeColor {
        ThemeColor::Rgb(r, g, b)
    }
    ThemePalette {
        name: "tokyonight".to_owned(),
        is_builtin: true,
        bg: rgb(0x1a, 0x1b, 0x26),
        surface: rgb(0x24, 0x28, 0x3b),
        text: rgb(0xc0, 0xca, 0xf5),
        muted: rgb(0x56, 0x5f, 0x89),
        border: rgb(0x41, 0x48, 0x68),
        border_focused: rgb(0x7a, 0xa2, 0xf7),
        accent_strong: rgb(0xf7, 0x76, 0x8e),
        accent_medium: rgb(0xe0, 0xaf, 0x68),
        accent_soft: rgb(0x7a, 0xa2, 0xf7),
        accent_mute: rgb(0x41, 0x48, 0x68),
        active_beat: rgb(0x9e, 0xce, 0x6a),
        flash: rgb(0xff, 0x9e, 0x64),
        playhead: rgb(0x7d, 0xcf, 0xff),
        pendulum_arc: rgb(0x41, 0x48, 0x68),
        pendulum_bob: rgb(0x7d, 0xcf, 0xff),
        status_ok: rgb(0x9e, 0xce, 0x6a),
        status_warn: rgb(0xe0, 0xaf, 0x68),
        status_error: rgb(0xf7, 0x76, 0x8e),
        pending: rgb(0xbb, 0x9a, 0xf7),
    }
}

fn builtin_catppuccin_mocha() -> ThemePalette {
    const fn rgb(r: u8, g: u8, b: u8) -> ThemeColor {
        ThemeColor::Rgb(r, g, b)
    }
    ThemePalette {
        name: "catppuccin-mocha".to_owned(),
        is_builtin: true,
        bg: rgb(0x1e, 0x1e, 0x2e),
        surface: rgb(0x31, 0x32, 0x44),
        text: rgb(0xcd, 0xd6, 0xf4),
        muted: rgb(0x6c, 0x70, 0x86),
        border: rgb(0x45, 0x47, 0x5a),
        border_focused: rgb(0x89, 0xb4, 0xfa),
        accent_strong: rgb(0xf3, 0x8b, 0xa8),
        accent_medium: rgb(0xf9, 0xe2, 0xaf),
        accent_soft: rgb(0x89, 0xb4, 0xfa),
        accent_mute: rgb(0x58, 0x5b, 0x70),
        active_beat: rgb(0xa6, 0xe3, 0xa1),
        flash: rgb(0xfa, 0xb3, 0x87),
        playhead: rgb(0x94, 0xe2, 0xd5),
        pendulum_arc: rgb(0x58, 0x5b, 0x70),
        pendulum_bob: rgb(0x94, 0xe2, 0xd5),
        status_ok: rgb(0xa6, 0xe3, 0xa1),
        status_warn: rgb(0xf9, 0xe2, 0xaf),
        status_error: rgb(0xf3, 0x8b, 0xa8),
        pending: rgb(0xcb, 0xa6, 0xf7),
    }
}

fn builtin_high_contrast() -> ThemePalette {
    const fn rgb(r: u8, g: u8, b: u8) -> ThemeColor {
        ThemeColor::Rgb(r, g, b)
    }
    ThemePalette {
        name: "high-contrast".to_owned(),
        is_builtin: true,
        bg: rgb(0x00, 0x00, 0x00),
        surface: rgb(0x1a, 0x1a, 0x1a),
        text: rgb(0xff, 0xff, 0xff),
        muted: rgb(0xcc, 0xcc, 0xcc),
        border: rgb(0x80, 0x80, 0x80),
        border_focused: rgb(0x00, 0xff, 0xff),
        accent_strong: rgb(0xff, 0x33, 0x33),
        accent_medium: rgb(0xff, 0xff, 0x00),
        accent_soft: rgb(0x00, 0xff, 0xff),
        accent_mute: rgb(0x66, 0x66, 0x66),
        active_beat: rgb(0x00, 0xff, 0x00),
        flash: rgb(0xff, 0xff, 0xff),
        playhead: rgb(0x00, 0xff, 0x00),
        pendulum_arc: rgb(0x80, 0x80, 0x80),
        pendulum_bob: rgb(0xff, 0xff, 0x00),
        status_ok: rgb(0x00, 0xff, 0x00),
        status_warn: rgb(0xff, 0xff, 0x00),
        status_error: rgb(0xff, 0x33, 0x33),
        pending: rgb(0xff, 0x00, 0xff),
    }
}

/// Raw `[themes.<name>]` table parsed from `config.toml`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeOverride {
    pub base: Option<String>,
    pub bg: Option<String>,
    pub surface: Option<String>,
    pub text: Option<String>,
    pub muted: Option<String>,
    pub border: Option<String>,
    pub border_focused: Option<String>,
    pub accent_strong: Option<String>,
    pub accent_medium: Option<String>,
    pub accent_soft: Option<String>,
    pub accent_mute: Option<String>,
    pub active_beat: Option<String>,
    pub flash: Option<String>,
    pub playhead: Option<String>,
    pub pendulum_arc: Option<String>,
    pub pendulum_bob: Option<String>,
    pub status_ok: Option<String>,
    pub status_warn: Option<String>,
    pub status_error: Option<String>,
    pub pending: Option<String>,
}

/// Resolves all built-in themes plus custom `[themes.<name>]` definitions (including
/// multi-level `base` inheritance with cycle and color validation).
pub fn resolve_themes(
    custom: &BTreeMap<String, ThemeOverride>,
    source: &str,
) -> Result<Vec<ThemePalette>, ConfigError> {
    let mut resolved_map: BTreeMap<String, ThemePalette> = BTreeMap::new();
    for theme in builtin_themes() {
        resolved_map.insert(theme.name.clone(), theme);
    }

    let mut visiting = HashSet::new();
    for name in custom.keys() {
        resolve_one(name, custom, &mut resolved_map, &mut visiting, source)?;
    }

    // Preserve canonical built-in order first, then append custom themes alphabetically.
    let mut ordered = Vec::with_capacity(resolved_map.len());
    for builtin in builtin_themes() {
        if let Some(theme) = resolved_map.remove(&builtin.name) {
            ordered.push(theme);
        }
    }
    for (_, theme) in resolved_map {
        ordered.push(theme);
    }
    Ok(ordered)
}

fn resolve_one(
    name: &str,
    custom: &BTreeMap<String, ThemeOverride>,
    resolved: &mut BTreeMap<String, ThemePalette>,
    visiting: &mut HashSet<String>,
    source: &str,
) -> Result<ThemePalette, ConfigError> {
    let key = name.trim().to_ascii_lowercase();
    if let Some(done) = resolved.get(&key)
        && !custom.contains_key(name)
    {
        return Ok(done.clone());
    }
    if let Some(done) = resolved.get(&key)
        && !done.is_builtin
    {
        return Ok(done.clone());
    }

    let Some(spec) = custom.get(name).or_else(|| {
        custom
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(&key))
            .map(|(_, v)| v)
    }) else {
        return Err(ConfigError::InvalidField {
            origin: source.to_owned(),
            field: format!("themes.{name}"),
            detail: format!("unknown base theme '{name}'"),
        });
    };

    if !visiting.insert(key.clone()) {
        return Err(ConfigError::InvalidField {
            origin: source.to_owned(),
            field: format!("themes.{name}.base"),
            detail: format!("cyclic theme inheritance involving '{name}'"),
        });
    }

    let base_name = spec.base.as_deref().unwrap_or("default");
    let base_key = base_name.trim().to_ascii_lowercase();
    let mut palette = if base_key == key {
        visiting.remove(&key);
        return Err(ConfigError::InvalidField {
            origin: source.to_owned(),
            field: format!("themes.{name}.base"),
            detail: format!("theme '{name}' cannot inherit from itself"),
        });
    } else if custom.keys().any(|k| k.eq_ignore_ascii_case(&base_key)) {
        let exact_base = custom
            .keys()
            .find(|k| k.eq_ignore_ascii_case(&base_key))
            .cloned()
            .unwrap_or_else(|| base_key.clone());
        resolve_one(&exact_base, custom, resolved, visiting, source)?
    } else if let Some(b) = builtin_theme(&base_key) {
        b
    } else {
        visiting.remove(&key);
        let mut available: Vec<String> = builtin_themes().into_iter().map(|t| t.name).collect();
        for k in custom.keys() {
            if !available.iter().any(|a| a.eq_ignore_ascii_case(k)) {
                available.push(k.clone());
            }
        }
        return Err(ConfigError::InvalidField {
            origin: source.to_owned(),
            field: format!("themes.{name}.base"),
            detail: format!(
                "unknown base theme '{base_name}' (available: {})",
                available.join(", ")
            ),
        });
    };

    visiting.remove(&key);

    palette.name = name.to_owned();
    palette.is_builtin = false;

    apply_color(&mut palette.bg, &spec.bg, name, "bg", source)?;
    apply_color(&mut palette.surface, &spec.surface, name, "surface", source)?;
    apply_color(&mut palette.text, &spec.text, name, "text", source)?;
    apply_color(&mut palette.muted, &spec.muted, name, "muted", source)?;
    apply_color(&mut palette.border, &spec.border, name, "border", source)?;
    apply_color(
        &mut palette.border_focused,
        &spec.border_focused,
        name,
        "border_focused",
        source,
    )?;
    apply_color(
        &mut palette.accent_strong,
        &spec.accent_strong,
        name,
        "accent_strong",
        source,
    )?;
    apply_color(
        &mut palette.accent_medium,
        &spec.accent_medium,
        name,
        "accent_medium",
        source,
    )?;
    apply_color(
        &mut palette.accent_soft,
        &spec.accent_soft,
        name,
        "accent_soft",
        source,
    )?;
    apply_color(
        &mut palette.accent_mute,
        &spec.accent_mute,
        name,
        "accent_mute",
        source,
    )?;
    apply_color(
        &mut palette.active_beat,
        &spec.active_beat,
        name,
        "active_beat",
        source,
    )?;
    apply_color(&mut palette.flash, &spec.flash, name, "flash", source)?;
    apply_color(
        &mut palette.playhead,
        &spec.playhead,
        name,
        "playhead",
        source,
    )?;
    apply_color(
        &mut palette.pendulum_arc,
        &spec.pendulum_arc,
        name,
        "pendulum_arc",
        source,
    )?;
    apply_color(
        &mut palette.pendulum_bob,
        &spec.pendulum_bob,
        name,
        "pendulum_bob",
        source,
    )?;
    apply_color(
        &mut palette.status_ok,
        &spec.status_ok,
        name,
        "status_ok",
        source,
    )?;
    apply_color(
        &mut palette.status_warn,
        &spec.status_warn,
        name,
        "status_warn",
        source,
    )?;
    apply_color(
        &mut palette.status_error,
        &spec.status_error,
        name,
        "status_error",
        source,
    )?;
    apply_color(&mut palette.pending, &spec.pending, name, "pending", source)?;

    resolved.insert(key, palette.clone());
    Ok(palette)
}

fn apply_color(
    slot: &mut ThemeColor,
    raw: &Option<String>,
    theme_name: &str,
    field: &str,
    source: &str,
) -> Result<(), ConfigError> {
    if let Some(value) = raw {
        *slot = ThemeColor::parse(value).map_err(|detail| ConfigError::InvalidField {
            origin: source.to_owned(),
            field: format!("themes.{theme_name}.{field}"),
            detail,
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_and_ansi_colors_and_rejects_invalid() {
        assert_eq!(
            ThemeColor::parse("#1a2B3c").unwrap(),
            ThemeColor::Rgb(0x1a, 0x2b, 0x3c)
        );
        assert_eq!(
            ThemeColor::parse("dark-gray").unwrap(),
            ThemeColor::Ansi(AnsiColor::DarkGray)
        );
        assert_eq!(ThemeColor::parse("reset").unwrap(), ThemeColor::Reset);
        assert!(ThemeColor::parse("#12345").is_err());
        assert!(ThemeColor::parse("#zzzzzz").is_err());
        assert!(ThemeColor::parse("chartreuse").is_err());
    }

    #[test]
    fn five_builtin_themes_exist_with_expected_names() {
        let names: Vec<String> = builtin_themes().into_iter().map(|t| t.name).collect();
        assert_eq!(
            names,
            [
                "default",
                "gruvbox-dark",
                "tokyonight",
                "catppuccin-mocha",
                "high-contrast"
            ]
        );
    }

    #[test]
    fn custom_theme_inherits_from_builtin_and_custom_base_and_detects_cycles() {
        let mut custom = BTreeMap::new();
        custom.insert(
            "stage-base".to_owned(),
            ThemeOverride {
                base: Some("tokyonight".to_owned()),
                playhead: Some("#00ff88".to_owned()),
                ..ThemeOverride::default()
            },
        );
        custom.insert(
            "stage-bright".to_owned(),
            ThemeOverride {
                base: Some("stage-base".to_owned()),
                accent_strong: Some("light-red".to_owned()),
                ..ThemeOverride::default()
            },
        );

        let all = resolve_themes(&custom, "config.toml").unwrap();
        let bright = all.iter().find(|t| t.name == "stage-bright").unwrap();
        assert_eq!(bright.bg, builtin_tokyonight().bg);
        assert_eq!(bright.playhead, ThemeColor::Rgb(0x00, 0xff, 0x88));
        assert_eq!(bright.accent_strong, ThemeColor::Ansi(AnsiColor::LightRed));

        // Cycle detection
        let mut cyclic = BTreeMap::new();
        cyclic.insert(
            "a".to_owned(),
            ThemeOverride {
                base: Some("b".to_owned()),
                ..ThemeOverride::default()
            },
        );
        cyclic.insert(
            "b".to_owned(),
            ThemeOverride {
                base: Some("a".to_owned()),
                ..ThemeOverride::default()
            },
        );
        let err = resolve_themes(&cyclic, "config.toml").unwrap_err();
        assert!(err.to_string().contains("cyclic"));
    }
}
