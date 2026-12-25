mod header;
mod live;
mod modals;
mod panes;
mod rehearsal;
#[cfg(test)]
mod tests;

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::config::ViewMode;
use crate::domain::Bar;
use crate::tui::app::{App, Pane};
use crate::tui::backend::PlaybackController;
use crate::tui::theme::Theme;

/// Minimum supported terminal dimensions before showing the resize notice.
pub const MIN_TERMINAL_WIDTH: u16 = 40;
pub const MIN_TERMINAL_HEIGHT: u16 = 12;

/// Renders the active `takt` view (**Rehearsal View** or **Live View**).
pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let theme = app.theme();

    if theme.background != Color::Reset {
        frame.render_widget(
            Block::default().style(Style::default().bg(theme.background).fg(theme.text)),
            area,
        );
    }

    if area.width < MIN_TERMINAL_WIDTH || area.height < MIN_TERMINAL_HEIGHT {
        render_too_small(frame, area, theme);
        return;
    }

    let snapshot = app.snapshot();
    let footer_height: u16 = if area.height >= 15 { 2 } else { 1 };

    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(8), Constraint::Length(footer_height)])
        .split(area);

    let main_area = outer[0];
    let footer_area = outer[1];

    match app.view_mode() {
        ViewMode::Rehearsal => rehearsal::render_rehearsal_view(frame, main_area, app, &snapshot),
        ViewMode::Live => live::render_live_view(frame, main_area, app, &snapshot),
    }

    header::render_footer(frame, footer_area, app);

    if app.text_input().is_some() {
        modals::render_text_input_modal(frame, area, app);
    }
    if app.theme_picker().is_some() {
        modals::render_theme_picker_modal(frame, area, app);
    }
    if app.show_help() {
        modals::render_help_modal(frame, area, app);
    }
}

fn pending_banner_text(ctrl: &PlaybackController) -> Option<String> {
    if let Some(name) = ctrl.pending_preset_name() {
        return Some(format!("· NEXT BAR: {name}"));
    }
    ctrl.pending_bar()
        .map(|pending| format!("· NEXT BAR: {}", describe_bar_short(pending)))
}

fn describe_bar_short(bar: &Bar) -> String {
    let mut out = bar.meter().to_string();
    if !bar.grouping().is_simple() {
        out.push_str(&format!(" [{}]", bar.grouping()));
    }
    if bar.subdivision().count() > 1 {
        out.push_str(&format!(" ×{}", bar.subdivision()));
    }
    if !bar.effective_swing().is_straight() {
        out.push_str(&format!(" {}", bar.effective_swing()));
    }
    out
}

fn pane_block(pane: Pane, focused: bool, suffix: Option<&str>, theme: &Theme) -> Block<'static> {
    let border_color = if focused {
        theme.border_focused
    } else {
        theme.border
    };
    let mut title_spans = vec![Span::styled(
        format!(" [{}] {} ", pane.number(), pane.title()),
        Style::default()
            .fg(if focused {
                theme.border_focused
            } else {
                theme.text_muted
            })
            .add_modifier(if focused {
                Modifier::BOLD
            } else {
                Modifier::empty()
            }),
    )];
    if let Some(extra) = suffix {
        title_spans.push(Span::styled(
            format!("{extra} "),
            Style::default()
                .fg(theme.pending)
                .add_modifier(Modifier::BOLD),
        ));
    }
    Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
        .title(Line::from(title_spans))
}

fn render_too_small(frame: &mut Frame, area: Rect, theme: &Theme) {
    let lines = vec![
        Line::from(Span::styled(
            "Terminal too small",
            Style::default()
                .fg(theme.status_warn)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!(
                "{}x{} (min {}x{})",
                area.width, area.height, MIN_TERMINAL_WIDTH, MIN_TERMINAL_HEIGHT
            ),
            Style::default().fg(theme.text_muted),
        )),
    ];
    let top_pad = area.height.saturating_sub(2) / 2;
    let centered = Rect {
        x: area.x,
        y: area.y.saturating_add(top_pad),
        width: area.width,
        height: area.height.saturating_sub(top_pad),
    };
    let widget = Paragraph::new(lines).alignment(Alignment::Center);
    frame.render_widget(widget, centered);
}
