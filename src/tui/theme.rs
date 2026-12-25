use ratatui::style::Color;

use crate::config::{AnsiColor, ThemeColor, ThemePalette};

/// Semantic color palette for the `takt` TUI.
///
/// Built-in and user-configured Color Themes map into these semantic slots so widgets
/// never hardcode raw terminal colors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub is_builtin: bool,
    pub background: Color,
    pub surface: Color,
    pub border: Color,
    pub border_focused: Color,
    pub text: Color,
    pub text_muted: Color,
    pub accent_strong: Color,
    pub accent_medium: Color,
    pub accent_soft: Color,
    pub accent_mute: Color,
    pub active_beat: Color,
    pub flash: Color,
    pub playhead: Color,
    pub pendulum_arc: Color,
    pub pendulum_bob: Color,
    pub status_ok: Color,
    pub status_warn: Color,
    pub status_error: Color,
    pub pending: Color,
}

impl Theme {
    /// Converts a backend-agnostic [`ThemePalette`] into a `ratatui` [`Theme`].
    pub fn from_palette(palette: &ThemePalette) -> Self {
        Self {
            name: palette.name.clone(),
            is_builtin: palette.is_builtin,
            background: to_ratatui_color(palette.bg),
            surface: to_ratatui_color(palette.surface),
            border: to_ratatui_color(palette.border),
            border_focused: to_ratatui_color(palette.border_focused),
            text: to_ratatui_color(palette.text),
            text_muted: to_ratatui_color(palette.muted),
            accent_strong: to_ratatui_color(palette.accent_strong),
            accent_medium: to_ratatui_color(palette.accent_medium),
            accent_soft: to_ratatui_color(palette.accent_soft),
            accent_mute: to_ratatui_color(palette.accent_mute),
            active_beat: to_ratatui_color(palette.active_beat),
            flash: to_ratatui_color(palette.flash),
            playhead: to_ratatui_color(palette.playhead),
            pendulum_arc: to_ratatui_color(palette.pendulum_arc),
            pendulum_bob: to_ratatui_color(palette.pendulum_bob),
            status_ok: to_ratatui_color(palette.status_ok),
            status_warn: to_ratatui_color(palette.status_warn),
            status_error: to_ratatui_color(palette.status_error),
            pending: to_ratatui_color(palette.pending),
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::from_palette(&ThemePalette::default())
    }
}

fn to_ratatui_color(color: ThemeColor) -> Color {
    match color {
        ThemeColor::Reset => Color::Reset,
        ThemeColor::Rgb(r, g, b) => Color::Rgb(r, g, b),
        ThemeColor::Ansi(ansi) => match ansi {
            AnsiColor::Black => Color::Black,
            AnsiColor::Red => Color::Red,
            AnsiColor::Green => Color::Green,
            AnsiColor::Yellow => Color::Yellow,
            AnsiColor::Blue => Color::Blue,
            AnsiColor::Magenta => Color::Magenta,
            AnsiColor::Cyan => Color::Cyan,
            AnsiColor::Gray => Color::Gray,
            AnsiColor::DarkGray => Color::DarkGray,
            AnsiColor::LightRed => Color::LightRed,
            AnsiColor::LightGreen => Color::LightGreen,
            AnsiColor::LightYellow => Color::LightYellow,
            AnsiColor::LightBlue => Color::LightBlue,
            AnsiColor::LightMagenta => Color::LightMagenta,
            AnsiColor::LightCyan => Color::LightCyan,
            AnsiColor::White => Color::White,
        },
    }
}
