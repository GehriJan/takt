use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::domain::{Bar, PlaybackSnapshot};
use crate::tui::app::App;
use crate::tui::backend::OutputMode;
use crate::tui::theme::Theme;
use crate::tui::widgets::{
    BIG_FONT_HEIGHT, big_text_width, render_bar_timeline, render_big_text, render_pendulum,
};

/// Minimum supported terminal dimensions before showing the resize notice.
pub const MIN_TERMINAL_WIDTH: u16 = 40;
pub const MIN_TERMINAL_HEIGHT: u16 = 12;

/// Renders the entire `takt` TUI frame.
pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let theme = app.theme();

    if area.width < MIN_TERMINAL_WIDTH || area.height < MIN_TERMINAL_HEIGHT {
        render_too_small(frame, area, theme);
        return;
    }

    let snapshot = app.snapshot();
    let bar = app.controller().bar();

    let use_big_header = area.height >= 21 && area.width >= 60;
    let show_pendulum = app.show_pendulum()
        && ((use_big_header && area.height >= 24) || (!use_big_header && area.height >= 17));
    let footer_height: u16 = if area.height >= 15 { 2 } else { 1 };

    let header_height = if use_big_header {
        BIG_FONT_HEIGHT + 3
    } else if area.height >= 14 {
        3
    } else {
        1
    };

    let constraints = if show_pendulum {
        vec![
            Constraint::Length(header_height),
            Constraint::Min(5),
            Constraint::Length(if area.height >= 26 { 9 } else { 7 }),
            Constraint::Length(footer_height),
        ]
    } else {
        vec![
            Constraint::Length(header_height),
            Constraint::Min(4),
            Constraint::Length(footer_height),
        ]
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);

    if use_big_header {
        render_big_header(frame, chunks[0], app, &snapshot);
    } else {
        render_compact_header(frame, chunks[0], app, &snapshot);
    }

    if show_pendulum {
        render_pendulum_panel(frame, chunks[1], bar, &snapshot, theme);
        render_timeline_panel(frame, chunks[2], bar, &snapshot, theme);
        render_footer(frame, chunks[3], app);
    } else {
        render_timeline_panel(frame, chunks[1], bar, &snapshot, theme);
        render_footer(frame, chunks[2], app);
    }

    if app.tempo_input().is_some() {
        render_tempo_input_modal(frame, area, app);
    }
    if app.show_help() {
        render_help_modal(frame, area, theme);
    }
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

fn takt_header_block(theme: &Theme) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .title(Span::styled(
            " takt ",
            Style::default()
                .fg(theme.border_focused)
                .add_modifier(Modifier::BOLD),
        ))
}

fn append_rhythm_meta(
    spans: &mut Vec<Span<'static>>,
    bar: &Bar,
    snapshot: &PlaybackSnapshot,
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
    if snapshot.change_pending {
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

    let block = takt_header_block(theme);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.height < BIG_FONT_HEIGHT || inner.width < 20 {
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
    let left_x = inner.x.saturating_add(1);
    render_big_text(buf, inner, left_x, inner.y, &tempo_str, tempo_style);

    // Draw Meter digits right-aligned when space permits.
    let label_x = left_x.saturating_add(tempo_w).saturating_add(2);
    let right_x = inner
        .x
        .saturating_add(inner.width)
        .saturating_sub(meter_w)
        .saturating_sub(1);

    if right_x > label_x.saturating_add(2) {
        render_big_text(buf, inner, right_x, inner.y, &meter_str, meter_style);
    }

    // Metadata strip along the bottom row inside the header block.
    let meta_y = inner.y.saturating_add(BIG_FONT_HEIGHT);
    if meta_y < inner.y.saturating_add(inner.height) {
        let mut spans = vec![
            Span::raw(" "),
            state_badge(app, snapshot),
            Span::styled("  BPM ", Style::default().fg(theme.text_muted)),
            Span::styled(
                format!("({})", bar.beat_unit()),
                Style::default().fg(theme.text),
            ),
        ];
        append_rhythm_meta(&mut spans, bar, snapshot, false, theme);
        let meta_rect = Rect {
            x: inner.x,
            y: meta_y,
            width: inner.width,
            height: 1,
        };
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

    append_rhythm_meta(&mut spans, bar, snapshot, true, theme);

    if area.height >= 3 {
        let widget = Paragraph::new(Line::from(spans)).block(takt_header_block(theme));
        frame.render_widget(widget, area);
    } else {
        frame.render_widget(Paragraph::new(Line::from(spans)), area);
    }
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

fn render_pendulum_panel(
    frame: &mut Frame,
    area: Rect,
    bar: &Bar,
    snapshot: &PlaybackSnapshot,
    theme: &Theme,
) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
        .title(Span::styled(
            " Pendulum ",
            Style::default().fg(theme.text_muted),
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    render_pendulum(frame.buffer_mut(), inner, bar, snapshot, theme);
}

fn render_timeline_panel(
    frame: &mut Frame,
    area: Rect,
    bar: &Bar,
    snapshot: &PlaybackSnapshot,
    theme: &Theme,
) {
    let title = if snapshot.playing {
        format!(
            " Bar {} · Pulse {}/{} ",
            snapshot.bar_index + 1,
            snapshot.pulse_index + 1,
            bar.pulse_count()
        )
    } else {
        format!(" Bar · {} ", bar.meter())
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border))
        .title(Span::styled(title, Style::default().fg(theme.text_muted)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    render_bar_timeline(frame.buffer_mut(), inner, bar, snapshot, theme);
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

    let hints = if area.width >= 76 {
        "Space Play/Stop  j/k ±1  J/K ±5  [/] ±0.1  b BPM  t Tap  m Mute  P Arc  ? Help  q Quit"
    } else if area.width >= 52 {
        "Space Play  j/k ±1  b BPM  t Tap  m Mute  ? Help  q Quit"
    } else {
        "Space Play  j/k BPM  t Tap  ? Help  q Quit"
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

fn render_tempo_input_modal(frame: &mut Frame, area: Rect, app: &App) {
    let Some(input) = app.tempo_input() else {
        return;
    };
    let theme = app.theme();
    let modal_w = area.width.saturating_sub(4).clamp(30, 48);
    let modal_h = if input.error.is_some() { 6 } else { 5 };
    let modal = centered_rect(area, modal_w, modal_h);

    frame.render_widget(Clear, modal);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .title(Span::styled(
            " Enter Tempo (20.0–400.0 BPM) ",
            Style::default()
                .fg(theme.border_focused)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let display = if input.buffer.is_empty() {
        Span::styled(
            format!("{} (type new BPM)", app.controller().tempo()),
            Style::default().fg(theme.text_muted),
        )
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

fn render_help_modal(frame: &mut Frame, area: Rect, theme: &Theme) {
    let compact = area.height < 16 || area.width < 60;
    let modal_w = if compact {
        area.width.saturating_sub(2).clamp(36, 54)
    } else {
        area.width.saturating_sub(4).clamp(36, 62)
    };
    let modal_h = if compact {
        area.height.min(10)
    } else {
        area.height.saturating_sub(2).clamp(12, 16)
    };
    let modal = centered_rect(area, modal_w, modal_h);

    frame.render_widget(Clear, modal);
    let block = Block::default()
        .borders(Borders::ALL)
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

    let lines: Vec<Line<'static>> = if compact {
        let rows = [
            ("Space", "Play / Stop"),
            ("k/j ↑/↓", "Tempo ±1   K/J ±5"),
            ("]/[ +/-", "Fine ±0.1 (Alt+j/k)"),
            ("b", "Enter Tempo (20-400)"),
            ("t", "Tap Tempo (2.5s reset)"),
            ("m / P", "Mute audio / Pendulum"),
            ("? / q", "Help / Quit (Ctrl-C)"),
        ];
        let mut out: Vec<Line<'static>> = rows
            .into_iter()
            .map(|(keys, desc)| {
                Line::from(vec![
                    Span::styled(format!(" {:<8}", keys), key_style),
                    Span::styled(desc, text_style),
                ])
            })
            .collect();
        out.push(Line::from(Span::styled(
            " Press ? or Esc to close",
            Style::default().fg(theme.text_muted),
        )));
        out
    } else {
        let rows = [
            ("Space", "Play / Stop"),
            ("k / ↑   j / ↓", "Tempo +1 / -1 BPM"),
            ("K / S-↑ J / S-↓", "Tempo +5 / -5 BPM"),
            ("] / +   [ / -", "Tempo +0.1 / -0.1 BPM (also Alt+j/k)"),
            ("b", "Enter exact Tempo (20.0–400.0)"),
            ("t", "Tap Tempo (rolling average, 2.5s reset)"),
            ("m", "Mute / unmute audio (visuals keep running)"),
            ("P", "Toggle Braille pendulum arc"),
            ("?", "Toggle this help overlay"),
            ("q / Ctrl-C", "Quit and restore terminal"),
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
            " Press ? or Esc to close",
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
    fn renders_full_layout_with_pendulum_timeline_and_visual_only_indicator() {
        let bar = Bar::new("7/8".parse().unwrap())
            .with_grouping("2+2+3".parse().unwrap())
            .unwrap()
            .with_subdivision(Subdivision::new(2).unwrap())
            .with_swing(Swing::from_percent(60.0).unwrap());
        let controller = PlaybackController::visual_only(Tempo::new(128.5).unwrap(), bar, None);
        let mut app = App::new(controller, None);
        app.controller_mut().start();
        app.tick(Duration::from_millis(300));

        let screen = render_to_string(&app, 90, 28);
        assert!(screen.contains("takt"));
        assert!(screen.contains("Pendulum"));
        assert!(screen.contains("PLAYING"));
        assert!(screen.contains("Grouping 2+2+3"));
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
        assert!(compact_help.contains("Tap Tempo"));
        assert!(compact_help.contains("Mute"));
        assert!(compact_help.contains("Quit"));
        assert!(compact_help.contains("Esc to close"));

        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('9'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('5'), KeyModifiers::NONE));
        let input_screen = render_to_string(&app, 80, 24);
        assert!(input_screen.contains("Enter Tempo"));
        assert!(input_screen.contains("95█"));
    }
}
