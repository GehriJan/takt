pub mod keymap;
pub mod paths;
pub mod settings;
pub mod theme;

pub use keymap::{KNOWN_ACTIONS, KeySpec, KeySpecCode};
pub use paths::{config_dir, config_file, kits_dir};
pub use settings::{AppConfig, ConfigError, VisualizerStyle, load_config, parse_config_toml};
pub use theme::{
    AnsiColor, ThemeColor, ThemeOverride, ThemePalette, builtin_theme, builtin_themes,
};
