use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Resolves the `takt` configuration directory using XDG conventions:
/// 1. `$TAKT_CONFIG_DIR` (if set and non-empty)
/// 2. `$XDG_CONFIG_HOME/takt` (if set and non-empty)
/// 3. `$HOME/.config/takt` (or `%APPDATA%\takt` on Windows if `$HOME` is unset)
///
/// Never creates directories or modifies files on disk.
pub fn config_dir() -> Option<PathBuf> {
    resolve_config_dir(
        std::env::var_os("TAKT_CONFIG_DIR"),
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME"),
        std::env::var_os("APPDATA"),
    )
}

/// Path to the user's `config.toml` file (`<config_dir>/config.toml`).
pub fn config_file(config_dir: &Path) -> PathBuf {
    config_dir.join("config.toml")
}

/// Path to the user's global **Presets** file (`<config_dir>/presets.yaml`).
pub fn presets_file(config_dir: &Path) -> PathBuf {
    config_dir.join("presets.yaml")
}

/// Directory containing custom **Sound Kit** folders (`<config_dir>/kits`).
pub fn kits_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("kits")
}

/// Expands a leading `~` or `~/` using `$HOME` (or `%USERPROFILE%` on Windows).
pub fn expand_tilde(raw: &str) -> PathBuf {
    expand_tilde_with_home(
        raw,
        std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")),
    )
}

fn expand_tilde_with_home(raw: &str, home: Option<OsString>) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(home) = non_empty_path(home) {
        if trimmed == "~" {
            return home;
        }
        if let Some(rest) = trimmed
            .strip_prefix("~/")
            .or_else(|| trimmed.strip_prefix("~\\"))
        {
            return home.join(rest);
        }
    }
    PathBuf::from(trimmed)
}

fn non_empty_path(value: Option<OsString>) -> Option<PathBuf> {
    value.filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn resolve_config_dir(
    takt_config_dir: Option<OsString>,
    xdg_config_home: Option<OsString>,
    home: Option<OsString>,
    appdata: Option<OsString>,
) -> Option<PathBuf> {
    if let Some(dir) = non_empty_path(takt_config_dir) {
        return Some(dir);
    }
    if let Some(xdg) = non_empty_path(xdg_config_home) {
        return Some(xdg.join("takt"));
    }
    if let Some(home) = non_empty_path(home) {
        return Some(home.join(".config").join("takt"));
    }
    non_empty_path(appdata).map(|dir| dir.join("takt"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(s: &str) -> Option<OsString> {
        Some(OsString::from(s))
    }

    #[test]
    fn takt_config_dir_takes_highest_precedence() {
        let dir = resolve_config_dir(os("/custom/takt"), os("/xdg"), os("/home/u"), None);
        assert_eq!(dir, Some(PathBuf::from("/custom/takt")));
    }

    #[test]
    fn empty_takt_config_dir_falls_back_to_xdg_config_home() {
        let dir = resolve_config_dir(os(""), os("/xdg"), os("/home/u"), None);
        assert_eq!(dir, Some(PathBuf::from("/xdg/takt")));
    }

    #[test]
    fn falls_back_to_home_dot_config_and_appdata() {
        let home = resolve_config_dir(None, os(""), os("/home/u"), os("/appdata"));
        assert_eq!(home, Some(PathBuf::from("/home/u/.config/takt")));

        let win = resolve_config_dir(None, None, None, os("/appdata"));
        assert_eq!(win, Some(PathBuf::from("/appdata/takt")));

        assert_eq!(resolve_config_dir(None, None, None, None), None);
    }

    #[test]
    fn kits_dir_appends_kits_subdirectory() {
        assert_eq!(
            kits_dir(Path::new("/home/u/.config/takt")),
            PathBuf::from("/home/u/.config/takt/kits")
        );
    }
}
