use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::Deserialize;
use thiserror::Error;

use crate::config::keymap::{Action, KeySpec};
use crate::config::paths::{config_file, expand_tilde};
use crate::config::theme::{ThemeOverride, ThemePalette, builtin_themes, resolve_themes};

/// Top-level TUI view mode: **Rehearsal View** (numbered workbench) or **Live View**.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    #[default]
    Rehearsal,
    Live,
}

impl ViewMode {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Rehearsal => Self::Live,
            Self::Live => Self::Rehearsal,
        }
    }
}

impl FromStr for ViewMode {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "rehearsal" => Ok(Self::Rehearsal),
            "live" => Ok(Self::Live),
            _ => Err(format!(
                "invalid default_view '{raw}': expected 'rehearsal' or 'live'"
            )),
        }
    }
}

/// Initial visualizer style configured in `config.toml` or via `--visualizer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VisualizerStyle {
    /// Continuous sweep playhead + Unicode Braille pendulum arc.
    #[default]
    Pendulum,
    /// Continuous sweep playhead without the pendulum arc (still toggleable live).
    Sweep,
}

impl VisualizerStyle {
    pub const fn shows_pendulum(self) -> bool {
        matches!(self, Self::Pendulum)
    }
}

impl FromStr for VisualizerStyle {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pendulum" => Ok(Self::Pendulum),
            "sweep" => Ok(Self::Sweep),
            _ => Err(format!(
                "invalid visualizer '{raw}': expected 'pendulum' or 'sweep'"
            )),
        }
    }
}

/// Errors produced while reading, parsing, or validating `config.toml` or CLI `--theme`.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read configuration file '{path}': {source}")]
    ReadFile {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("invalid TOML in '{origin}' at {location}: {message}")]
    ParseToml {
        origin: String,
        location: String,
        message: String,
    },

    #[error("invalid configuration in '{origin}' ({field}): {detail}")]
    InvalidField {
        origin: String,
        field: String,
        detail: String,
    },

    #[error("unknown theme '{name}' ({origin}); available themes: {available}")]
    UnknownTheme {
        name: String,
        origin: String,
        available: String,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum KeybindValue {
    Single(String),
    Multiple(Vec<String>),
}

impl KeybindValue {
    fn into_vec(self) -> Vec<String> {
        match self {
            Self::Single(s) => vec![s],
            Self::Multiple(v) => v,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    theme: Option<String>,
    kit: Option<String>,
    device: Option<String>,
    visualizer: Option<String>,
    default_view: Option<String>,
    #[serde(default)]
    setlist_dirs: Vec<String>,
    #[serde(default)]
    themes: BTreeMap<String, ThemeOverride>,
    #[serde(default)]
    keymap: BTreeMap<String, KeybindValue>,
}

/// Resolved user configuration loaded read-only from `config.toml` (or built-in defaults).
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub theme: String,
    pub themes: Vec<ThemePalette>,
    pub kit: Option<String>,
    pub device: Option<String>,
    pub visualizer: VisualizerStyle,
    pub default_view: ViewMode,
    pub setlist_dirs: Vec<PathBuf>,
    pub keymap: BTreeMap<Action, Vec<KeySpec>>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: "default".to_owned(),
            themes: builtin_themes(),
            kit: None,
            device: None,
            visualizer: VisualizerStyle::default(),
            default_view: ViewMode::default(),
            setlist_dirs: Vec::new(),
            keymap: BTreeMap::new(),
        }
    }
}

impl AppConfig {
    /// Resolves the active [`ThemePalette`], giving `cli_theme` precedence over `config.toml`.
    pub fn resolve_theme(&self, cli_theme: Option<&str>) -> Result<ThemePalette, ConfigError> {
        let (requested, source) = match cli_theme {
            Some(name) => (name.trim(), "--theme"),
            None => (self.theme.as_str(), "config.toml (theme)"),
        };

        if let Some(found) = self
            .themes
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(requested))
        {
            return Ok(found.clone());
        }

        let available = self
            .themes
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        Err(ConfigError::UnknownTheme {
            name: requested.to_owned(),
            origin: source.to_owned(),
            available,
        })
    }
}

/// Loads `<config_dir>/config.toml` if present, or returns defaults when no file exists.
///
/// Strictly read-only: never creates directories, creates files, or modifies `config.toml`.
pub fn load_config(config_dir: Option<&Path>) -> Result<AppConfig, ConfigError> {
    let Some(dir) = config_dir else {
        return Ok(AppConfig::default());
    };
    let path = config_file(dir);
    if !path.exists() {
        return Ok(AppConfig::default());
    }

    let source = path.display().to_string();
    let content = fs::read_to_string(&path).map_err(|err| ConfigError::ReadFile {
        path: source.clone(),
        source: err,
    })?;
    parse_config_toml(&content, &source)
}

/// Pure parser & validator for `config.toml` contents (testable without filesystem I/O).
pub fn parse_config_toml(content: &str, source: &str) -> Result<AppConfig, ConfigError> {
    let raw: RawConfig = toml::from_str(content).map_err(|err| {
        let location = err
            .span()
            .map(|span| offset_to_line_col(content, span.start))
            .unwrap_or_else(|| "unknown position".to_owned());
        ConfigError::ParseToml {
            origin: source.to_owned(),
            location,
            message: err.message().to_owned(),
        }
    })?;

    let themes = resolve_themes(&raw.themes, source)?;

    let visualizer = match raw.visualizer.as_deref() {
        Some(v) => v
            .parse::<VisualizerStyle>()
            .map_err(|detail| ConfigError::InvalidField {
                origin: source.to_owned(),
                field: "visualizer".to_owned(),
                detail,
            })?,
        None => VisualizerStyle::default(),
    };

    let default_view = match raw.default_view.as_deref() {
        Some(v) => v
            .parse::<ViewMode>()
            .map_err(|detail| ConfigError::InvalidField {
                origin: source.to_owned(),
                field: "default_view".to_owned(),
                detail,
            })?,
        None => ViewMode::default(),
    };

    let setlist_dirs: Vec<PathBuf> = raw
        .setlist_dirs
        .into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(|s| expand_tilde(&s))
        .collect();

    let mut keymap = BTreeMap::new();
    for (action_name, binding_val) in raw.keymap {
        let Some(action) = Action::from_config_name(&action_name) else {
            return Err(ConfigError::InvalidField {
                origin: source.to_owned(),
                field: format!("keymap.{action_name}"),
                detail: format!(
                    "unknown keymap action '{action_name}' (valid actions: {})",
                    Action::valid_names_list()
                ),
            });
        };
        let raw_keys = binding_val.into_vec();
        if raw_keys.is_empty() {
            return Err(ConfigError::InvalidField {
                origin: source.to_owned(),
                field: format!("keymap.{action_name}"),
                detail: "expected at least one key binding".to_owned(),
            });
        }
        let mut parsed_keys = Vec::with_capacity(raw_keys.len());
        for raw_key in raw_keys {
            let spec = KeySpec::parse(&raw_key).map_err(|detail| ConfigError::InvalidField {
                origin: source.to_owned(),
                field: format!("keymap.{action_name}"),
                detail,
            })?;
            parsed_keys.push(spec);
        }
        keymap.insert(action, parsed_keys);
    }

    let theme = raw
        .theme
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "default".to_owned());

    let cfg = AppConfig {
        theme,
        themes,
        kit: raw
            .kit
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
        device: raw
            .device
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
        visualizer,
        default_view,
        setlist_dirs,
        keymap,
    };

    // Validate configured `theme` name immediately so bad config fails clearly on startup.
    cfg.resolve_theme(None)?;
    Ok(cfg)
}

fn offset_to_line_col(text: &str, byte_offset: usize) -> String {
    let clamped = byte_offset.min(text.len());
    let prefix = &text[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let col = prefix
        .rsplit_once('\n')
        .map(|(_, tail)| tail.chars().count() + 1)
        .unwrap_or_else(|| prefix.chars().count() + 1);
    format!("line {line}, column {col}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::theme::{AnsiColor, ThemeColor};

    #[test]
    fn missing_config_file_loads_defaults_without_creating_anything() {
        let dir = std::env::temp_dir().join("takt-test-missing-config-dir-never-created");
        let _ = fs::remove_dir_all(&dir);
        let cfg = load_config(Some(&dir)).unwrap();
        assert_eq!(cfg.theme, "default");
        assert_eq!(cfg.themes.len(), 5);
        assert_eq!(cfg.visualizer, VisualizerStyle::Pendulum);
        assert!(!dir.exists());
    }

    #[test]
    fn parses_full_config_with_custom_theme_inheritance_and_keymap_overrides() {
        let toml_text = r##"
theme = "my-gig"
kit = "percussion"
device = "USB Audio"
visualizer = "sweep"
default_view = "live"
setlist_dirs = ["~/notes/setlists", "/tmp/gigs"]

[themes.my-gig]
base = "gruvbox-dark"
bg = "#101218"
playhead = "#39d353"
muted = "dark-gray"

[keymap]
toggle_play = "p"
tempo_up = ["w", "up"]
open_theme_picker = "ctrl+t"
"##;
        let cfg = parse_config_toml(toml_text, "config.toml").unwrap();
        assert_eq!(cfg.kit.as_deref(), Some("percussion"));
        assert_eq!(cfg.device.as_deref(), Some("USB Audio"));
        assert_eq!(cfg.visualizer, VisualizerStyle::Sweep);
        assert_eq!(cfg.default_view, ViewMode::Live);
        assert_eq!(cfg.setlist_dirs.len(), 2);
        assert!(cfg.setlist_dirs[0].ends_with("notes/setlists"));
        assert_eq!(cfg.setlist_dirs[1], PathBuf::from("/tmp/gigs"));

        let theme = cfg.resolve_theme(None).unwrap();
        assert_eq!(theme.name, "my-gig");
        assert_eq!(theme.bg, ThemeColor::Rgb(0x10, 0x12, 0x18));
        assert_eq!(theme.playhead, ThemeColor::Rgb(0x39, 0xd3, 0x53));
        assert_eq!(theme.muted, ThemeColor::Ansi(AnsiColor::DarkGray));

        // CLI --theme overrides config.toml
        let cli_override = cfg.resolve_theme(Some("tokyonight")).unwrap();
        assert_eq!(cli_override.name, "tokyonight");

        assert_eq!(cfg.keymap[&Action::TogglePlay].len(), 1);
        assert_eq!(cfg.keymap[&Action::TempoUp].len(), 2);
        assert_eq!(cfg.keymap[&Action::OpenThemePicker][0].to_string(), "C-t");
    }

    #[test]
    fn malformed_toml_unknown_theme_bad_color_and_bad_keymap_report_clear_context() {
        let syntax_err = parse_config_toml("theme = \"default\"\nkit = [unclosed", "my.toml")
            .unwrap_err()
            .to_string();
        assert!(syntax_err.contains("my.toml"));
        assert!(syntax_err.contains("line 2"));

        let unknown_theme = parse_config_toml("theme = \"neon-9000\"", "my.toml")
            .unwrap_err()
            .to_string();
        assert!(unknown_theme.contains("neon-9000"));
        assert!(unknown_theme.contains("gruvbox-dark"));

        let bad_color = parse_config_toml("[themes.broken]\nplayhead = \"#nothex\"", "my.toml")
            .unwrap_err()
            .to_string();
        assert!(bad_color.contains("themes.broken.playhead"));

        let bad_action = parse_config_toml("[keymap]\nlaunch_missiles = \"x\"", "my.toml")
            .unwrap_err()
            .to_string();
        assert!(bad_action.contains("keymap.launch_missiles"));

        let bad_key = parse_config_toml("[keymap]\ntoggle_play = \"hyper+z\"", "my.toml")
            .unwrap_err()
            .to_string();
        assert!(bad_key.contains("keymap.toggle_play"));
    }
}
