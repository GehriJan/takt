use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::domain::PlaybackSnapshot;
use crate::tui::app::{App, Pane};
use crate::tui::theme::Theme;
use crate::tui::widgets::{BIG_FONT_HEIGHT, render_bar_timeline, render_pendulum};

use super::header::{render_big_header, render_compact_header};
use super::panes::{render_rhythm_pane, render_setlist_pane, render_sound_pane};
use super::pending_banner_text;

pub(super) fn render_rehearsal_view(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    snapshot: &PlaybackSnapshot,
) {
    // Wide multi-pane Rehearsal View workbench: [1] Metronome (largest) on left,
    // [2] Rhythm & Accents, [3] Setlist & Presets, and [4] Sound Kit & Mix on right.
    if area.width >= 78 && area.height >= 20 {
        let side_w = (area.width * 38 / 100).clamp(32, 48);
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(44), Constraint::Length(side_w)])
            .split(area);

        let right_panes = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Percentage(36),
                Constraint::Percentage(34),
                Constraint::Percentage(30),
            ])
            .split(cols[1]);

        render_metronome_pane(frame, cols[0], app, snapshot);
        render_rhythm_pane(frame, right_panes[0], app);
        render_setlist_pane(frame, right_panes[1], app);
        render_sound_pane(frame, right_panes[2], app);
    } else {
        // Responsive narrow/short layout: compact pane selector strip + focused pane.
        let stacked = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Min(6)])
            .split(area);

        render_pane_strip(frame, stacked[0], app);
        match app.focused_pane() {
            Pane::Metronome => render_metronome_pane(frame, stacked[1], app, snapshot),
            Pane::Rhythm => render_rhythm_pane(frame, stacked[1], app),
            Pane::Setlist => render_setlist_pane(frame, stacked[1], app),
            Pane::Sound => render_sound_pane(frame, stacked[1], app),
        }
    }
}

pub(super) fn pane_block(
    pane: Pane,
    focused: bool,
    suffix: Option<&str>,
    theme: &Theme,
) -> Block<'static> {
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

fn render_pane_strip(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme();
    let focused = app.focused_pane();
    let compact = area.width < 56;
    let mut spans = Vec::new();
    for (i, pane) in Pane::ALL.into_iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(
                if compact { " " } else { "  " },
                Style::default().fg(theme.border),
            ));
        }
        let label = if compact {
            match pane {
                Pane::Metronome => "[1]Met",
                Pane::Rhythm => "[2]Rhy",
                Pane::Setlist => "[3]Set",
                Pane::Sound => "[4]Snd",
            }
        } else {
            match pane {
                Pane::Metronome => "[1] Metronome",
                Pane::Rhythm => "[2] Rhythm",
                Pane::Setlist => "[3] Setlist",
                Pane::Sound => "[4] Sound",
            }
        };
        let style = if pane == focused {
            Style::default()
                .fg(theme.border_focused)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text_muted)
        };
        spans.push(Span::styled(label, style));
    }
    if app.controller().is_change_pending() {
        spans.push(Span::styled(
            " [NEXT]",
            Style::default()
                .fg(theme.pending)
                .add_modifier(Modifier::BOLD),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_metronome_pane(frame: &mut Frame, area: Rect, app: &App, snapshot: &PlaybackSnapshot) {
    let theme = app.theme();
    let ctrl = app.controller();
    let focused = app.focused_pane() == Pane::Metronome;
    let pending_suffix = pending_banner_text(ctrl);

    let block = pane_block(Pane::Metronome, focused, pending_suffix.as_deref(), theme);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    render_metronome_body(frame, inner, app, snapshot);
}

pub(super) fn render_metronome_body(
    frame: &mut Frame,
    inner: Rect,
    app: &App,
    snapshot: &PlaybackSnapshot,
) {
    let theme = app.theme();
    let bar = app.controller().bar();

    if inner.width < 12 || inner.height < 4 {
        return;
    }

    let use_big_header = inner.height >= 16 && inner.width >= 38;
    let show_pendulum = app.show_pendulum()
        && ((use_big_header && inner.height >= 20) || (!use_big_header && inner.height >= 13));

    let header_height = if use_big_header {
        BIG_FONT_HEIGHT + 2
    } else if inner.height >= 10 {
        2
    } else {
        1
    };

    let constraints = if show_pendulum {
        vec![
            Constraint::Length(header_height),
            Constraint::Min(4),
            Constraint::Length(if inner.height >= 22 { 7 } else { 5 }),
        ]
    } else {
        vec![Constraint::Length(header_height), Constraint::Min(3)]
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(inner);

    if use_big_header {
        render_big_header(frame, chunks[0], app, snapshot);
    } else {
        render_compact_header(frame, chunks[0], app, snapshot);
    }

    if show_pendulum {
        render_pendulum(frame.buffer_mut(), chunks[1], bar, snapshot, theme);
        render_bar_timeline(frame.buffer_mut(), chunks[2], bar, snapshot, theme);
    } else {
        render_bar_timeline(frame.buffer_mut(), chunks[1], bar, snapshot, theme);
    }
}
