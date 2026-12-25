use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::config::ViewMode;
use crate::domain::{Bar, PlaybackSnapshot};
use crate::tui::app::App;
use crate::tui::backend::OutputMode;
use crate::tui::keymap::Action;
use crate::tui::theme::Theme;
use crate::tui::widgets::{BIG_FONT_HEIGHT, big_text_width, render_big_text};

fn append_rhythm_meta(
    spans: &mut Vec<Span<'static>>,
    bar: &Bar,
    snapshot: &PlaybackSnapshot,
    pending_change: bool,
    compact: bool,
    theme: &Theme,
) {
    if !bar.grouping().is_simple() {
        let label = if compact {
            format!(" [{}]", bar.grouping())
        } else {
            format!("  Grouping {}", bar.grouping())
        };
        spans.push(Span::styled(label, Style::default().fg(theme.text)));
    }
    if bar.subdivision().count() > 1 {
        let label = if compact {
            format!(" ×{}", bar.subdivision())
        } else {
            format!("  Sub ×{}", bar.subdivision())
        };
        let color = if compact {
            theme.text_muted
        } else {
            theme.text
        };
        spans.push(Span::styled(label, Style::default().fg(color)));
    }
    if !bar.effective_swing().is_straight() {
        let label = if compact {
            format!(" {}", bar.effective_swing())
        } else {
            format!("  Swing {}", bar.effective_swing())
        };
        let color = if compact {
            theme.text_muted
        } else {
            theme.text
        };
        spans.push(Span::styled(label, Style::default().fg(color)));
    }
    if snapshot.playing {
        spans.push(Span::styled(
            format!("  Bar {}", snapshot.bar_index + 1),
            Style::default().fg(theme.text_muted),
        ));
    }
    if pending_change {
        spans.push(Span::styled(
            "  [NEXT BAR]",
            Style::default()
                .fg(theme.pending)
                .add_modifier(Modifier::BOLD),
        ));
    }
}

pub(super) fn render_big_header(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    snapshot: &PlaybackSnapshot,
) {
    let theme = app.theme();
    let ctrl = app.controller();
    let bar = ctrl.bar();

    if area.height < BIG_FONT_HEIGHT || area.width < 20 {
        return;
    }

    let tempo_str = format!("{}", ctrl.tempo());
    let meter_str = bar.meter().to_string();
    let tempo_w = big_text_width(&tempo_str);
    let meter_w = big_text_width(&meter_str);

    let tempo_style = Style::default()
        .fg(if snapshot.playing {
            theme.active_beat
        } else {
            theme.text
        })
        .add_modifier(Modifier::BOLD);
    let meter_style = Style::default()
        .fg(theme.border_focused)
        .add_modifier(Modifier::BOLD);

    let buf = frame.buffer_mut();
    let left_x = area.x.saturating_add(1);
    render_big_text(buf, area, left_x, area.y, &tempo_str, tempo_style);

    let label_x = left_x.saturating_add(tempo_w).saturating_add(2);
    let right_x = area
        .x
        .saturating_add(area.width)
        .saturating_sub(meter_w)
        .saturating_sub(1);

    if right_x > label_x.saturating_add(1) {
        render_big_text(buf, area, right_x, area.y, &meter_str, meter_style);
    }

    // Metadata strip below the big digits.
    let meta_y = area.y.saturating_add(BIG_FONT_HEIGHT).saturating_add(1);
    if meta_y < area.y.saturating_add(area.height) {
        let mut spans = vec![
            Span::raw(" "),
            state_badge(app, snapshot),
            Span::styled("  BPM ", Style::default().fg(theme.text_muted)),
            Span::styled(
                format!("({})", bar.beat_unit()),
                Style::default().fg(theme.text),
            ),
        ];
        append_rhythm_meta(
            &mut spans,
            bar,
            snapshot,
            ctrl.is_change_pending(),
            false,
            theme,
        );
        let meta_rect = Rect::new(area.x, meta_y, area.width, 1);
        frame.render_widget(Paragraph::new(Line::from(spans)), meta_rect);
    }
}

pub(super) fn render_compact_header(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    snapshot: &PlaybackSnapshot,
) {
    let theme = app.theme();
    let ctrl = app.controller();
    let bar = ctrl.bar();

    let mut spans = vec![
        state_badge(app, snapshot),
        Span::raw(" "),
        Span::styled(
            format!("{} BPM", ctrl.tempo()),
            Style::default()
                .fg(if snapshot.playing {
                    theme.active_beat
                } else {
                    theme.text
                })
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" ({})  ", bar.beat_unit()),
            Style::default().fg(theme.text_muted),
        ),
        Span::styled(
            bar.meter().to_string(),
            Style::default()
                .fg(theme.border_focused)
                .add_modifier(Modifier::BOLD),
        ),
    ];

    append_rhythm_meta(
        &mut spans,
        bar,
        snapshot,
        ctrl.is_change_pending(),
        true,
        theme,
    );

    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn state_badge(app: &App, snapshot: &PlaybackSnapshot) -> Span<'static> {
    let theme = app.theme();
    if snapshot.playing {
        if app.controller().is_muted() {
            Span::styled(
                "▶ MUTED",
                Style::default()
                    .fg(theme.status_warn)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::styled(
                "▶ PLAYING",
                Style::default()
                    .fg(theme.status_ok)
                    .add_modifier(Modifier::BOLD),
            )
        }
    } else {
        Span::styled(
            "■ STOPPED",
            Style::default()
                .fg(theme.text_muted)
                .add_modifier(Modifier::BOLD),
        )
    }
}

pub(super) fn render_footer(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme();
    let ctrl = app.controller();

    let mut status_spans: Vec<Span<'static>> = Vec::new();
    if ctrl.is_disconnected() {
        status_spans.push(Span::styled(
            "▲ Audio disconnected (reconnecting...)",
            Style::default()
                .fg(theme.status_error)
                .add_modifier(Modifier::BOLD),
        ));
    } else {
        match ctrl.output_mode() {
            OutputMode::Audio {
                device_name,
                kit_name,
            } => {
                if ctrl.is_muted() {
                    status_spans.push(Span::styled(
                        "● Audio muted",
                        Style::default()
                            .fg(theme.status_warn)
                            .add_modifier(Modifier::BOLD),
                    ));
                } else {
                    status_spans.push(Span::styled(
                        format!("● {kit_name}"),
                        Style::default().fg(theme.status_ok),
                    ));
                }
                status_spans.push(Span::styled(
                    format!(" ({device_name})"),
                    Style::default().fg(theme.text_muted),
                ));
            }
            OutputMode::VisualOnly => {
                status_spans.push(Span::styled(
                    "◌ Visual only (audio off)",
                    Style::default()
                        .fg(theme.status_warn)
                        .add_modifier(Modifier::BOLD),
                ));
            }
            OutputMode::AudioUnavailable { reason } => {
                status_spans.push(Span::styled(
                    format!("▲ Audio unavailable — visual fallback ({reason})"),
                    Style::default()
                        .fg(theme.status_warn)
                        .add_modifier(Modifier::BOLD),
                ));
            }
        }
    }

    let taps = app.active_tap_count();
    if taps > 0 {
        status_spans.push(Span::styled(
            format!("  TAP ({taps})"),
            Style::default()
                .fg(theme.flash)
                .add_modifier(Modifier::BOLD),
        ));
    }

    if let Some(notice) = app.status_notice() {
        status_spans.push(Span::styled(
            format!("  · {notice}"),
            Style::default().fg(theme.text_muted),
        ));
    }

    let km = app.keymap();
    let hints = if app.view_mode() == ViewMode::Live {
        if area.width >= 72 {
            format!(
                "{} Play  {}/{} BPM  {}/{} Preset  {} BPM  {} Tap  {} Mute  {} Arc  {} Rehearsal  {} Help  {} Quit",
                km.primary_key(Action::TogglePlay),
                km.primary_key(Action::TempoDown),
                km.primary_key(Action::TempoUp),
                km.primary_key(Action::NextPreset),
                km.primary_key(Action::PrevPreset),
                km.primary_key(Action::EnterTempo),
                km.primary_key(Action::TapTempo),
                km.primary_key(Action::ToggleMute),
                km.primary_key(Action::TogglePendulum),
                km.primary_key(Action::ToggleView),
                km.primary_key(Action::ToggleHelp),
                km.primary_key(Action::Quit),
            )
        } else {
            format!(
                "{} Play  {}/{} Preset  {} Rehearsal  {} Help  {}",
                km.primary_key(Action::TogglePlay),
                km.primary_key(Action::NextPreset),
                km.primary_key(Action::PrevPreset),
                km.primary_key(Action::ToggleView),
                km.primary_key(Action::ToggleHelp),
                km.primary_key(Action::Quit),
            )
        }
    } else if area.width >= 86 {
        format!(
            "{} Play  {}/{}/{}/{} Panes  {}/{} Preset  {} Live  {} BPM  {} Tap  {} Mute  {} Theme  {} Help  {} Quit",
            km.primary_key(Action::TogglePlay),
            km.primary_key(Action::FocusMetronome),
            km.primary_key(Action::FocusRhythm),
            km.primary_key(Action::FocusSetlist),
            km.primary_key(Action::FocusSound),
            km.primary_key(Action::NextPreset),
            km.primary_key(Action::PrevPreset),
            km.primary_key(Action::ToggleView),
            km.primary_key(Action::EnterTempo),
            km.primary_key(Action::TapTempo),
            km.primary_key(Action::ToggleMute),
            km.primary_key(Action::OpenThemePicker),
            km.primary_key(Action::ToggleHelp),
            km.primary_key(Action::Quit),
        )
    } else if area.width >= 56 {
        format!(
            "{} Play  {}-{}-{} Panes  {}/{} Preset  {} Live  {} Help  {} Quit",
            km.primary_key(Action::TogglePlay),
            km.primary_key(Action::FocusMetronome),
            km.primary_key(Action::FocusSetlist),
            km.primary_key(Action::FocusSound),
            km.primary_key(Action::NextPreset),
            km.primary_key(Action::PrevPreset),
            km.primary_key(Action::ToggleView),
            km.primary_key(Action::ToggleHelp),
            km.primary_key(Action::Quit),
        )
    } else {
        format!(
            "{} Play  1-4 Panes  {} Live  {} Help  {}",
            km.primary_key(Action::TogglePlay),
            km.primary_key(Action::ToggleView),
            km.primary_key(Action::ToggleHelp),
            km.primary_key(Action::Quit),
        )
    };

    if area.height >= 2 {
        let lines = vec![
            Line::from(status_spans),
            Line::from(Span::styled(hints, Style::default().fg(theme.text_muted))),
        ];
        frame.render_widget(Paragraph::new(lines), area);
    } else {
        frame.render_widget(Paragraph::new(Line::from(status_spans)), area);
    }
}
