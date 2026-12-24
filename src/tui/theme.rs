use ratatui::style::Color;

/// Semantic color palette for the `takt` TUI.
///
/// Built-in and user-configured Color Themes map into these semantic slots so widgets
/// never hardcode raw terminal colors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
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

impl Default for Theme {
    fn default() -> Self {
        Self {
            name: "default".to_owned(),
            background: Color::Reset,
            surface: Color::DarkGray,
            border: Color::DarkGray,
            border_focused: Color::Cyan,
            text: Color::White,
            text_muted: Color::Gray,
            accent_strong: Color::LightRed,
            accent_medium: Color::Yellow,
            accent_soft: Color::Cyan,
            accent_mute: Color::DarkGray,
            active_beat: Color::LightGreen,
            flash: Color::LightYellow,
            playhead: Color::LightCyan,
            pendulum_arc: Color::DarkGray,
            pendulum_bob: Color::LightCyan,
            status_ok: Color::Green,
            status_warn: Color::Yellow,
            status_error: Color::Red,
            pending: Color::Magenta,
        }
    }
}
