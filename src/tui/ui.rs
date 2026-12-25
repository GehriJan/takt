use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::domain::{Accent, Bar, PlaybackSnapshot};
use crate::tui::app::{App, InputKind, Pane, RhythmField, SoundField};
use crate::tui::backend::OutputMode;
use crate::tui::keymap::Action;
use crate::tui::theme::Theme;
use crate::tui::widgets::{
    BIG_FONT_HEIGHT, big_text_width, render_bar_timeline, render_big_text, render_pendulum,
};

/// Minimum supported terminal dimensions before showing the resize notice.
pub const MIN_TERMINAL_WIDTH: u16 = 40;
pub const MIN_TERMINAL_HEIGHT: u16 = 12;

/// Renders the entire `takt` Rehearsal View frame.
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

    // Wide multi-pane Rehearsal View workbench: [1] Metronome (largest) on left,
    // [2] Rhythm & Accents (top-right) and [4] Sound Kit & Mix (bottom-right).
    if main_area.width >= 78 && main_area.height >= 17 {
        let side_w = (main_area.width * 38 / 100).clamp(32, 46);
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(44), Constraint::Length(side_w)])
            .split(main_area);

        let right_panes = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(56), Constraint::Percentage(44)])
            .split(cols[1]);

        render_metronome_pane(frame, cols[0], app, &snapshot);
        render_rhythm_pane(frame, right_panes[0], app);
        render_sound_pane(frame, right_panes[1], app);
    } else {
        // Responsive narrow/short layout: compact pane selector strip + focused pane.
        let stacked = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Min(6)])
            .split(main_area);

        render_pane_strip(frame, stacked[0], app);
        match app.focused_pane() {
            Pane::Metronome => render_metronome_pane(frame, stacked[1], app, &snapshot),
            Pane::Rhythm => render_rhythm_pane(frame, stacked[1], app),
            Pane::Sound => render_sound_pane(frame, stacked[1], app),
        }
    }

    render_footer(frame, footer_area, app);

    if app.text_input().is_some() {
        render_text_input_modal(frame, area, app);
    }
    if app.theme_picker().is_some() {
        render_theme_picker_modal(frame, area, app);
    }
    if app.show_help() {
        render_help_modal(frame, area, app);
    }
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

fn render_pane_strip(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme();
    let focused = app.focused_pane();
    let mut spans = Vec::new();
    for (i, pane) in [Pane::Metronome, Pane::Rhythm, Pane::Sound]
        .into_iter()
        .enumerate()
    {
        if i > 0 {
            spans.push(Span::styled("  ", Style::default().fg(theme.border)));
        }
        let label = match pane {
            Pane::Metronome => "[1] Metronome",
            Pane::Rhythm => "[2] Rhythm",
            Pane::Sound => "[4] Sound",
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
            "  [NEXT BAR]",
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
    let bar = ctrl.bar();
    let focused = app.focused_pane() == Pane::Metronome;
    let pending_suffix = ctrl
        .pending_bar()
        .map(|pending| format!("· NEXT BAR: {} ", describe_bar_short(pending)));

    let block = pane_block(Pane::Metronome, focused, pending_suffix.as_deref(), theme);
    let inner = block.inner(area);
    frame.render_widget(block, area);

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

fn render_rhythm_pane(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme();
    let ctrl = app.controller();
    let bar = ctrl.edited_bar();
    let focused = app.focused_pane() == Pane::Rhythm;
    let suffix = if ctrl.is_change_pending() {
        Some("· NEXT BAR")
    } else {
        None
    };

    let block = pane_block(Pane::Rhythm, focused, suffix, theme);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width < 12 || inner.height < 4 {
        return;
    }

    let selected = app.rhythm_field();
    let rows = [
        (
            RhythmField::Meter,
            "Meter",
            bar.meter().to_string(),
            Some("Enter: type"),
        ),
        (
            RhythmField::Grouping,
            "Grouping",
            if bar.grouping().is_simple() {
                format!("{} (simple)", bar.grouping())
            } else {
                bar.grouping().to_string()
            },
            Some("Enter: type"),
        ),
        (
            RhythmField::BeatUnit,
            "Beat Unit",
            bar.beat_unit().to_string(),
            None,
        ),
        (
            RhythmField::Subdivision,
            "Subdivision",
            if bar.subdivision().count() == 1 {
                "×1 (none)".to_owned()
            } else {
                format!("×{}", bar.subdivision())
            },
            None,
        ),
        (
            RhythmField::Swing,
            "Swing",
            if bar.swing().is_straight() {
                "50% (straight)".to_owned()
            } else if bar.effective_swing().is_straight() {
                format!("{} (needs even sub)", bar.swing())
            } else {
                bar.swing().to_string()
            },
            None,
        ),
    ];

    let mut lines: Vec<Line<'static>> = Vec::with_capacity(9);
    for (field, label, value, hint) in rows {
        let is_sel = focused && selected == field;
        let marker = if is_sel { "▸ " } else { "  " };
        let label_style = if is_sel {
            Style::default()
                .fg(theme.border_focused)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text_muted)
        };
        let value_style = if is_sel {
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        let mut spans = vec![
            Span::styled(marker, label_style),
            Span::styled(format!("{label:<12}"), label_style),
        ];
        if is_sel {
            spans.push(Span::styled(
                "◀ ",
                Style::default().fg(theme.border_focused),
            ));
            spans.push(Span::styled(value, value_style));
            spans.push(Span::styled(
                " ▶",
                Style::default().fg(theme.border_focused),
            ));
            if let Some(h) = hint
                && inner.width >= 38
            {
                spans.push(Span::styled(
                    format!(" ({h})"),
                    Style::default().fg(theme.text_muted),
                ));
            }
        } else {
            spans.push(Span::styled(value, value_style));
        }
        lines.push(Line::from(spans));
    }

    // Accents interactive row (always immediate mid-Bar!).
    let accents_sel = focused && selected == RhythmField::Accents;
    let cursor =
        usize::from(app.accent_cursor()).min(usize::from(bar.pulse_count().saturating_sub(1)));
    let cursor_accent = bar.accent_at(cursor as u8);
    let accent_header_style = if accents_sel {
        Style::default()
            .fg(theme.border_focused)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    lines.push(Line::from(vec![
        Span::styled(if accents_sel { "▸ " } else { "  " }, accent_header_style),
        Span::styled("Accents     ", accent_header_style),
        Span::styled(
            format!("P{}: {}", cursor + 1, cursor_accent.label()),
            Style::default()
                .fg(accent_tier_color(cursor_accent, theme))
                .add_modifier(Modifier::BOLD),
        ),
    ]));

    // Visual per-pulse accent selector chips.
    let mut chip_spans = vec![Span::raw("  ")];
    let pulse_count = usize::from(bar.pulse_count());
    let max_chips = usize::from(inner.width.saturating_sub(3)) / 2;
    let start_pulse = if pulse_count > max_chips && cursor >= max_chips {
        cursor + 1 - max_chips
    } else {
        0
    };
    let end_pulse = (start_pulse + max_chips).min(pulse_count);
    for p in start_pulse..end_pulse {
        let acc = bar.accent_at(p as u8);
        let sym = match acc {
            Accent::Strong => "█",
            Accent::Medium => "▆",
            Accent::Soft => "▃",
            Accent::Mute => "·",
        };
        let is_cur = accents_sel && p == cursor;
        let mut style = Style::default().fg(accent_tier_color(acc, theme));
        if is_cur {
            style = style
                .add_modifier(Modifier::BOLD)
                .add_modifier(Modifier::REVERSED);
        }
        chip_spans.push(Span::styled(sym, style));
        chip_spans.push(Span::raw(" "));
    }
    lines.push(Line::from(chip_spans));

    if inner.height >= 9 {
        let tip = if accents_sel {
            "  h/l pulse · Enter/a cycle · r reset"
        } else if ctrl.is_change_pending() {
            "  Queued: applies on next Bar downbeat"
        } else {
            "  j/k field · h/l adjust · Enter edit"
        };
        lines.push(Line::from(Span::styled(
            tip,
            Style::default().fg(if ctrl.is_change_pending() && !accents_sel {
                theme.pending
            } else {
                theme.text_muted
            }),
        )));
    }

    frame.render_widget(Paragraph::new(lines), inner);
}

fn render_sound_pane(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme();
    let ctrl = app.controller();
    let mix = ctrl.mix();
    let focused = app.focused_pane() == Pane::Sound;

    let block = pane_block(Pane::Sound, focused, None, theme);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width < 12 || inner.height < 4 {
        return;
    }

    let selected = app.sound_field();
    let bar_w = usize::from(inner.width.saturating_sub(21)).clamp(6, 16);

    let mut lines: Vec<Line<'static>> = Vec::with_capacity(7);

    // 1. Sound Kit selector
    let kit_sel = focused && selected == SoundField::SoundKit;
    let kit_count = ctrl.available_kits().len();
    let kit_idx = ctrl
        .available_kits()
        .iter()
        .position(|k| k.id.eq_ignore_ascii_case(ctrl.active_kit_id()))
        .map(|i| i + 1)
        .unwrap_or(1);
    let kit_label_style = if kit_sel {
        Style::default()
            .fg(theme.border_focused)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let mut kit_spans = vec![
        Span::styled(if kit_sel { "▸ " } else { "  " }, kit_label_style),
        Span::styled("Sound Kit  ", kit_label_style),
    ];
    if kit_sel {
        kit_spans.push(Span::styled(
            "◀ ",
            Style::default().fg(theme.border_focused),
        ));
    }
    kit_spans.push(Span::styled(
        ctrl.active_kit_display_name().to_owned(),
        Style::default().fg(theme.text).add_modifier(if kit_sel {
            Modifier::BOLD
        } else {
            Modifier::empty()
        }),
    ));
    if kit_sel {
        kit_spans.push(Span::styled(
            " ▶",
            Style::default().fg(theme.border_focused),
        ));
    }
    if kit_count > 0 && inner.width >= 34 {
        kit_spans.push(Span::styled(
            format!(" ({kit_idx}/{kit_count})"),
            Style::default().fg(theme.text_muted),
        ));
    }
    lines.push(Line::from(kit_spans));

    // 2–4. Mix volume bars (Master, Beat, Subdivision)
    let vol_rows = [
        (SoundField::MasterVolume, "Master", mix.master),
        (SoundField::BeatVolume, "Beat", mix.beat),
        (SoundField::SubdivisionVolume, "Subdiv", mix.subdivision),
    ];
    for (field, label, gain) in vol_rows {
        let is_sel = focused && selected == field;
        let pct = (gain * 100.0).round() as u16;
        let filled = ((gain / 2.0).clamp(0.0, 1.0) * bar_w as f32).round() as usize;
        let meter = format!("{}{}", "█".repeat(filled), "░".repeat(bar_w - filled));
        let label_style = if is_sel {
            Style::default()
                .fg(theme.border_focused)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text_muted)
        };
        let bar_color = if ctrl.is_muted() {
            theme.text_muted
        } else if is_sel {
            theme.active_beat
        } else {
            theme.playhead
        };
        lines.push(Line::from(vec![
            Span::styled(if is_sel { "▸ " } else { "  " }, label_style),
            Span::styled(format!("{label:<11}"), label_style),
            Span::styled(meter, Style::default().fg(bar_color)),
            Span::styled(
                format!(" {pct:>3}%"),
                Style::default().fg(theme.text).add_modifier(if is_sel {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
            ),
        ]));
    }

    // 5. Audio Device & reconnect action
    let dev_sel = focused && selected == SoundField::AudioDevice;
    let dev_label_style = if dev_sel {
        Style::default()
            .fg(theme.border_focused)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let (dev_status, dev_color) = if ctrl.is_disconnected() {
        (
            "Disconnected [Enter: Reconnect]".to_owned(),
            theme.status_error,
        )
    } else {
        match ctrl.output_mode() {
            OutputMode::Audio { device_name, .. } => {
                if ctrl.is_muted() {
                    (format!("{device_name} (muted)"), theme.status_warn)
                } else {
                    (device_name.clone(), theme.status_ok)
                }
            }
            OutputMode::VisualOnly => ("Visual only (audio off)".to_owned(), theme.status_warn),
            OutputMode::AudioUnavailable { .. } => {
                ("Unavailable [Enter: Retry]".to_owned(), theme.status_warn)
            }
        }
    };
    lines.push(Line::from(vec![
        Span::styled(if dev_sel { "▸ " } else { "  " }, dev_label_style),
        Span::styled("Device     ", dev_label_style),
        Span::styled(
            dev_status,
            Style::default().fg(dev_color).add_modifier(if dev_sel {
                Modifier::BOLD
            } else {
                Modifier::empty()
            }),
        ),
    ]));

    if inner.height >= 7 {
        let tip = if dev_sel {
            "  Enter / R: reconnect audio device"
        } else {
            "  j/k field · h/l adjust · R reconnect"
        };
        lines.push(Line::from(Span::styled(
            tip,
            Style::default().fg(theme.text_muted),
        )));
    }

    frame.render_widget(Paragraph::new(lines), inner);
}

fn accent_tier_color(accent: Accent, theme: &Theme) -> Color {
    match accent {
        Accent::Strong => theme.accent_strong,
        Accent::Medium => theme.accent_medium,
        Accent::Soft => theme.accent_soft,
        Accent::Mute => theme.accent_mute,
    }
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

fn render_big_header(frame: &mut Frame, area: Rect, app: &App, snapshot: &PlaybackSnapshot) {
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

fn render_compact_header(frame: &mut Frame, area: Rect, app: &App, snapshot: &PlaybackSnapshot) {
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

fn render_footer(frame: &mut Frame, area: Rect, app: &App) {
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
    let hints = if area.width >= 82 {
        format!(
            "{} Play  {}/{}/{}/{} Panes  {} BPM  {} Tap  {} Mute  {} Arc  {} Theme  {} Help  {} Quit",
            km.primary_key(Action::TogglePlay),
            km.primary_key(Action::FocusMetronome),
            km.primary_key(Action::FocusRhythm),
            km.primary_key(Action::FocusSound),
            km.primary_key(Action::NextPane),
            km.primary_key(Action::EnterTempo),
            km.primary_key(Action::TapTempo),
            km.primary_key(Action::ToggleMute),
            km.primary_key(Action::TogglePendulum),
            km.primary_key(Action::OpenThemePicker),
            km.primary_key(Action::ToggleHelp),
            km.primary_key(Action::Quit),
        )
    } else if area.width >= 54 {
        format!(
            "{} Play  {}/{}/{} Panes  {} BPM  {} Tap  {} Theme  {} Help  {} Quit",
            km.primary_key(Action::TogglePlay),
            km.primary_key(Action::FocusMetronome),
            km.primary_key(Action::FocusRhythm),
            km.primary_key(Action::FocusSound),
            km.primary_key(Action::EnterTempo),
            km.primary_key(Action::TapTempo),
            km.primary_key(Action::OpenThemePicker),
            km.primary_key(Action::ToggleHelp),
            km.primary_key(Action::Quit),
        )
    } else {
        format!(
            "{} Play  {}/{}/{} Panes  {} Tap  {} Help  {}",
            km.primary_key(Action::TogglePlay),
            km.primary_key(Action::FocusMetronome),
            km.primary_key(Action::FocusRhythm),
            km.primary_key(Action::FocusSound),
            km.primary_key(Action::TapTempo),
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

fn render_text_input_modal(frame: &mut Frame, area: Rect, app: &App) {
    let Some(input) = app.text_input() else {
        return;
    };
    let theme = app.theme();
    let ctrl = app.controller();

    let (title, placeholder) = match input.kind {
        InputKind::Tempo => (
            " Enter Tempo (20.0–400.0 BPM) ",
            format!("{} (type new BPM)", ctrl.tempo()),
        ),
        InputKind::Meter => (
            " Enter Meter (e.g. 4/4, 7/8, 13/16) ",
            format!("{} (type NUMERATOR/DENOMINATOR)", ctrl.edited_bar().meter()),
        ),
        InputKind::Grouping => (
            " Enter Grouping (e.g. 2+2+3) ",
            format!(
                "{} (must sum to {})",
                ctrl.edited_bar().grouping(),
                ctrl.edited_bar().pulse_count()
            ),
        ),
    };

    let modal_w = area.width.saturating_sub(4).clamp(32, 50);
    let modal_h = if input.error.is_some() { 6 } else { 5 };
    let modal = centered_rect(area, modal_w, modal_h);

    frame.render_widget(Clear, modal);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .title(Span::styled(
            title,
            Style::default()
                .fg(theme.border_focused)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let display = if input.buffer.is_empty() {
        Span::styled(placeholder, Style::default().fg(theme.text_muted))
    } else {
        Span::styled(
            format!("{}█", input.buffer),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        )
    };

    let mut lines = vec![
        Line::from(vec![Span::raw(" "), display]),
        Line::from(Span::styled(
            " Enter apply · Esc cancel",
            Style::default().fg(theme.text_muted),
        )),
    ];
    if let Some(err) = &input.error {
        lines.push(Line::from(Span::styled(
            format!(" {err}"),
            Style::default().fg(theme.status_error),
        )));
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn render_theme_picker_modal(frame: &mut Frame, area: Rect, app: &App) {
    let Some(picker) = app.theme_picker() else {
        return;
    };
    let theme = app.theme();
    let themes = app.themes();
    let modal_w = area.width.saturating_sub(4).clamp(34, 52);
    let desired_h = (themes.len() as u16).saturating_add(4);
    let modal_h = desired_h.min(area.height.saturating_sub(2)).max(6);
    let modal = centered_rect(area, modal_w, modal_h);

    frame.render_widget(Clear, modal);
    let block = Block::default()
        .borders(Borders::ALL)
        .style(Style::default().bg(theme.background).fg(theme.text))
        .border_style(Style::default().fg(theme.border_focused))
        .title(Span::styled(
            " Color Theme (live preview) ",
            Style::default()
                .fg(theme.border_focused)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let list_rows = usize::from(inner.height.saturating_sub(1)).max(1);
    let scroll_start = if picker.selected >= list_rows {
        picker.selected + 1 - list_rows
    } else {
        0
    };
    let end = (scroll_start + list_rows).min(themes.len());

    let mut lines: Vec<Line<'static>> = Vec::with_capacity(list_rows + 1);
    for (idx, candidate) in themes.iter().enumerate().take(end).skip(scroll_start) {
        let is_sel = idx == picker.selected;
        let marker = if is_sel { "▸ " } else { "  " };
        let tag = if candidate.is_builtin {
            "built-in"
        } else {
            "custom"
        };
        let name_style = if is_sel {
            Style::default()
                .fg(theme.border_focused)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        let mut spans = vec![
            Span::styled(marker, name_style),
            Span::styled(format!("{:<18}", candidate.name), name_style),
            Span::styled("█", Style::default().fg(candidate.accent_strong)),
            Span::styled("█", Style::default().fg(candidate.accent_medium)),
            Span::styled("█", Style::default().fg(candidate.accent_soft)),
            Span::styled("█", Style::default().fg(candidate.playhead)),
        ];
        if inner.width >= 36 {
            spans.push(Span::styled(
                format!(" ({tag})"),
                Style::default().fg(theme.text_muted),
            ));
        }
        lines.push(Line::from(spans));
    }

    if inner.height >= 2 {
        lines.push(Line::from(Span::styled(
            " j/k preview · Enter apply · Esc cancel",
            Style::default().fg(theme.text_muted),
        )));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn render_help_modal(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme();
    let km = app.keymap();
    let compact = area.height < 18 || area.width < 64;
    let modal_w = if compact {
        area.width.saturating_sub(2).clamp(36, 54)
    } else {
        area.width.saturating_sub(4).clamp(36, 68)
    };
    let modal_h = if compact {
        area.height.min(10)
    } else {
        area.height.saturating_sub(2).clamp(15, 19)
    };
    let modal = centered_rect(area, modal_w, modal_h);

    frame.render_widget(Clear, modal);
    let block = Block::default()
        .borders(Borders::ALL)
        .style(Style::default().bg(theme.background).fg(theme.text))
        .border_style(Style::default().fg(theme.border_focused))
        .title(Span::styled(
            " takt — Keyboard Controls ",
            Style::default()
                .fg(theme.border_focused)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let key_style = Style::default()
        .fg(theme.border_focused)
        .add_modifier(Modifier::BOLD);
    let text_style = Style::default().fg(theme.text);

    let play = km.primary_key(Action::TogglePlay);
    let panes = format!(
        "{}/{}/{}",
        km.primary_key(Action::FocusMetronome),
        km.primary_key(Action::FocusRhythm),
        km.primary_key(Action::FocusSound),
    );
    let next_pane = km.primary_key(Action::NextPane);
    let tempo_up = km.keys_label(Action::TempoUp, 2);
    let tempo_down = km.keys_label(Action::TempoDown, 2);
    let coarse = format!(
        "{}/{}",
        km.primary_key(Action::TempoUpCoarse),
        km.primary_key(Action::TempoDownCoarse),
    );
    let fine = format!(
        "{}/{}",
        km.primary_key(Action::TempoDownFine),
        km.primary_key(Action::TempoUpFine),
    );
    let bpm = km.primary_key(Action::EnterTempo);
    let tap = km.primary_key(Action::TapTempo);
    let mute = km.primary_key(Action::ToggleMute);
    let pendulum = km.primary_key(Action::TogglePendulum);
    let theme_key = km.primary_key(Action::OpenThemePicker);
    let help = km.primary_key(Action::ToggleHelp);
    let quit = km.keys_label(Action::Quit, 2);

    let lines: Vec<Line<'static>> = if compact {
        let rows: Vec<(String, String)> = vec![
            (play, "Play / Stop".to_owned()),
            (panes, format!("Panes ({next_pane} / C-hjkl)")),
            (
                format!(
                    "{}/{}",
                    km.primary_key(Action::TempoUp),
                    km.primary_key(Action::TempoDown)
                ),
                "BPM/Nav · h/l Edit · Enter".to_owned(),
            ),
            (
                format!("{coarse} {fine}"),
                format!("±5 / ±0.1 · {bpm} BPM · {tap} Tap"),
            ),
            (
                format!("{mute}/{pendulum}/{theme_key}"),
                "Mute / Pendulum / Theme".to_owned(),
            ),
            (
                format!("{help} / {}", km.primary_key(Action::Quit)),
                "Help / Quit (Ctrl-C)".to_owned(),
            ),
        ];
        let mut out: Vec<Line<'static>> = rows
            .into_iter()
            .map(|(keys, desc)| {
                Line::from(vec![
                    Span::styled(format!(" {:<9}", keys), key_style),
                    Span::styled(desc, text_style),
                ])
            })
            .collect();
        out.push(Line::from(Span::styled(
            format!(" Press {help} or Esc to close"),
            Style::default().fg(theme.text_muted),
        )));
        out
    } else {
        let rows: Vec<(String, &'static str)> = vec![
            (play, "Play / Stop"),
            (panes, "Focus Metronome / Rhythm / Sound pane"),
            (
                format!("{next_pane} / {}", km.primary_key(Action::PaneLeft)),
                "Cycle or move between panes (C-h/j/k/l)",
            ),
            (
                format!("{tempo_up}  {tempo_down}"),
                "Tempo ±1 BPM (Pane 1) or select row (2/4)",
            ),
            (
                "h/←  l/→".to_owned(),
                "Adjust field / select Accent pulse (2/4)",
            ),
            (
                "Enter / a / r".to_owned(),
                "Edit Meter/Grouping · cycle/reset Accents",
            ),
            (format!("{coarse}  {fine}"), "Tempo ±5 / ±0.1 BPM (global)"),
            (
                format!("{bpm} / {tap}"),
                "Enter exact Tempo / Tap Tempo (2.5s reset)",
            ),
            (
                format!("{mute} / R"),
                "Mute audio / Reconnect audio device (Pane 4)",
            ),
            (
                format!("{pendulum} / {theme_key}"),
                "Toggle Pendulum arc / Open Color Theme picker",
            ),
            (format!("{help} / {quit}"), "Help / Quit"),
        ];
        let mut out: Vec<Line<'static>> = rows
            .into_iter()
            .map(|(keys, desc)| {
                Line::from(vec![
                    Span::styled(format!(" {:<16}", keys), key_style),
                    Span::styled(desc, text_style),
                ])
            })
            .collect();
        out.push(Line::from(""));
        out.push(Line::from(Span::styled(
            format!(" Press {help} or Esc to close"),
            Style::default().fg(theme.text_muted),
        )));
        out
    };

    frame.render_widget(Paragraph::new(lines), inner);
}

fn centered_rect(area: Rect, width: u16, height: u16) -> Rect {
    let w = width.min(area.width);
    let h = height.min(area.height);
    let x = area.x.saturating_add(area.width.saturating_sub(w) / 2);
    let y = area.y.saturating_add(area.height.saturating_sub(h) / 2);
    Rect {
        x,
        y,
        width: w,
        height: h,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::domain::{Subdivision, Swing, Tempo};
    use crate::tui::backend::PlaybackController;

    fn render_to_string(app: &App, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| render(f, app)).unwrap();
        let buf = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..height {
            for x in 0..width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn renders_rehearsal_view_with_numbered_panes_and_pending_indicator() {
        let bar = Bar::new("7/8".parse().unwrap())
            .with_grouping("2+2+3".parse().unwrap())
            .unwrap()
            .with_subdivision(Subdivision::new(2).unwrap())
            .with_swing(Swing::from_percent(60.0).unwrap());
        let controller = PlaybackController::visual_only(Tempo::new(128.5).unwrap(), bar, None);
        let mut app = App::new(controller, None);
        app.controller_mut().start();
        app.tick(Duration::from_millis(300));

        // Queue a Meter change mid-Bar while playing so NEXT BAR appears.
        app.handle_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE));

        let screen = render_to_string(&app, 110, 30);
        assert!(screen.contains("[1] Metronome"));
        assert!(screen.contains("[2] Rhythm & Accents"));
        assert!(screen.contains("[4] Sound Kit & Mix"));
        assert!(screen.contains("NEXT BAR"));
        assert!(screen.contains("PLAYING"));
        assert!(screen.contains("Woodblock"));
        assert!(screen.contains("Visual only"));
    }

    #[test]
    fn degrades_gracefully_at_minimum_40x12_and_warns_below() {
        let controller = PlaybackController::visual_only(
            Tempo::default(),
            Bar::four_four(),
            Some("no audio device".to_owned()),
        );
        let mut app = App::new(controller, None);
        app.controller_mut().start();
        app.tick(Duration::from_millis(250));

        // Exactly 40x12 renders usable compact UI without "too small".
        let compact = render_to_string(&app, 40, 12);
        assert!(!compact.contains("Terminal too small"));
        assert!(compact.contains("120.0 BPM"));
        assert!(compact.contains("Audio unavailable"));

        // Focusing Pane 2 at 40x12 renders Rhythm controls cleanly.
        app.handle_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
        let rhythm_compact = render_to_string(&app, 40, 12);
        assert!(rhythm_compact.contains("Meter"));
        assert!(rhythm_compact.contains("Accents"));

        // Below 40x12 shows clear resize notice.
        let tiny_w = render_to_string(&app, 39, 12);
        assert!(tiny_w.contains("Terminal too small"));
        assert!(tiny_w.contains("40x12"));

        let tiny_h = render_to_string(&app, 40, 11);
        assert!(tiny_h.contains("Terminal too small"));
    }

    #[test]
    fn renders_help_and_tempo_entry_overlays_cleanly() {
        let controller = PlaybackController::visual_only(Tempo::default(), Bar::four_four(), None);
        let mut app = App::new(controller, None);

        app.handle_key(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE));
        let help_screen = render_to_string(&app, 80, 24);
        assert!(help_screen.contains("Keyboard Controls"));
        assert!(help_screen.contains("Tap Tempo"));

        // Compact help at minimum 40x12 fits all controls and close hint without clipping.
        let compact_help = render_to_string(&app, 40, 12);
        assert!(compact_help.contains("Tap"));
        assert!(compact_help.contains("Mute"));
        assert!(compact_help.contains("Theme"));
        assert!(compact_help.contains("Quit"));
        assert!(compact_help.contains("Esc to close"));

        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('T'), KeyModifiers::NONE));
        let picker_screen = render_to_string(&app, 80, 24);
        assert!(picker_screen.contains("Color Theme"));
        assert!(picker_screen.contains("gruvbox-dark"));
        assert!(picker_screen.contains("tokyonight"));
        assert!(picker_screen.contains("catppuccin-mocha"));
        assert!(picker_screen.contains("high-contrast"));

        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('9'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('5'), KeyModifiers::NONE));
        let input_screen = render_to_string(&app, 80, 24);
        assert!(input_screen.contains("Enter Tempo"));
        assert!(input_screen.contains("95█"));
    }

    #[test]
    fn help_overlay_reflects_custom_keymap_overrides() {
        use crate::config::KeySpec;
        use crate::tui::app::TuiOptions;
        use crate::tui::keymap::Keymap;
        use std::collections::BTreeMap;

        let mut overrides = BTreeMap::new();
        overrides.insert("toggle_play".to_owned(), vec![KeySpec::parse("p").unwrap()]);
        overrides.insert("toggle_help".to_owned(), vec![KeySpec::parse("H").unwrap()]);
        let keymap = Keymap::from_config(&overrides);
        let controller = PlaybackController::visual_only(Tempo::default(), Bar::four_four(), None);
        let mut app = App::with_options(
            controller,
            TuiOptions {
                keymap,
                ..TuiOptions::default()
            },
        );

        app.handle_key(KeyEvent::new(KeyCode::Char('H'), KeyModifiers::NONE));
        let help_screen = render_to_string(&app, 80, 24);
        assert!(help_screen.contains("Press H or Esc to close"));
        assert!(help_screen.contains(" p "));
    }
}
