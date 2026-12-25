pub mod keymap;
pub mod paths;
pub mod presets;
pub mod settings;
pub mod theme;

pub use keymap::{Action, KeySpec, KeySpecCode};
pub use paths::{config_dir, config_file, expand_tilde, kits_dir, presets_file};
pub use presets::{
    PresetError, SetlistFileInfo, discover_setlists, find_global_preset, load_global_presets,
    load_setlist, parse_global_presets_yaml, parse_setlist_yaml, save_global_presets, save_setlist,
};
pub use settings::{
    AppConfig, ConfigError, ViewMode, VisualizerStyle, load_config, parse_config_toml,
};
pub use theme::{
    AnsiColor, ThemeColor, ThemeOverride, ThemePalette, builtin_theme, builtin_themes,
};
