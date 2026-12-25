use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::tui::app::{App, Pane, RhythmField, SoundField};
use crate::tui::backend::OutputMode;
use crate::tui::widgets::{accent_glyph, accent_tier_color};

use super::pane_block;

pub(super) fn render_rhythm_pane(frame: &mut Frame, area: Rect, app: &App) {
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
        let sym = accent_glyph(acc).to_string();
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

pub(super) fn render_setlist_pane(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme();
    let focused = app.focused_pane() == Pane::Setlist;
    let setlist = app.active_setlist();

    let suffix = if app.is_setlist_dirty() {
        Some("· *UNSAVED")
    } else if app.pending_preset_index().is_some() {
        Some("· NEXT BAR")
    } else {
        None
    };

    let block = pane_block(Pane::Setlist, focused, suffix, theme);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width < 12 || inner.height < 3 {
        return;
    }

    let mut lines: Vec<Line<'static>> = Vec::new();

    // Header row showing active Setlist name (and switch arrows if discovered setlists exist).
    let has_other_sources = !app.discovered_setlists().is_empty();
    let mut hdr_spans = vec![Span::raw(" ")];
    if has_other_sources && focused {
        hdr_spans.push(Span::styled(
            "◀ ",
            Style::default().fg(theme.border_focused),
        ));
    }
    hdr_spans.push(Span::styled(
        setlist.name.clone(),
        Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
    ));
    if app.is_setlist_dirty() {
        hdr_spans.push(Span::styled(
            " *",
            Style::default()
                .fg(theme.status_warn)
                .add_modifier(Modifier::BOLD),
        ));
    }
    if has_other_sources && focused {
        hdr_spans.push(Span::styled(
            " ▶",
            Style::default().fg(theme.border_focused),
        ));
    }
    lines.push(Line::from(hdr_spans));

    let show_tip = inner.height >= 4;
    let list_budget = usize::from(inner.height.saturating_sub(if show_tip { 2 } else { 1 })).max(1);

    if setlist.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (empty — press a to add current)",
            Style::default().fg(theme.text_muted),
        )));
    } else {
        let cursor = app.setlist_cursor().min(setlist.len() - 1);
        let scroll_start = if cursor >= list_budget {
            cursor + 1 - list_budget
        } else {
            0
        };
        let end = (scroll_start + list_budget).min(setlist.len());

        for (idx, preset) in setlist
            .presets
            .iter()
            .enumerate()
            .take(end)
            .skip(scroll_start)
        {
            let is_cursor = focused && idx == cursor;
            let is_active = app.active_preset_index() == Some(idx);
            let is_pending = app.pending_preset_index() == Some(idx);

            let prefix = if is_pending {
                "⇒"
            } else if is_active {
                "▶"
            } else if is_cursor {
                "▸"
            } else {
                " "
            };

            let name_color = if is_pending {
                theme.pending
            } else if is_cursor {
                theme.border_focused
            } else if is_active {
                theme.active_beat
            } else {
                theme.text
            };
            let name_style = Style::default().fg(name_color).add_modifier(
                if is_cursor || is_active || is_pending {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                },
            );

            let meta = format!(" {} {}", preset.tempo, preset.bar.meter());
            let max_name = usize::from(inner.width)
                .saturating_sub(meta.len() + 6)
                .max(6);
            let display_name = truncate_label(&preset.name, max_name);

            lines.push(Line::from(vec![
                Span::styled(format!(" {prefix} {}. ", idx + 1), name_style),
                Span::styled(display_name, name_style),
                Span::styled(meta, Style::default().fg(theme.text_muted)),
            ]));
        }
    }

    if show_tip {
        let tip = if app.is_setlist_dirty() {
            "  s Save · Enter load · </> move · a add"
        } else if has_other_sources {
            "  Enter load · </> move · a add · h/l list"
        } else {
            "  Enter load · </> move · a add · u upd"
        };
        lines.push(Line::from(Span::styled(
            tip,
            Style::default().fg(if app.is_setlist_dirty() {
                theme.status_warn
            } else {
                theme.text_muted
            }),
        )));
    }

    frame.render_widget(Paragraph::new(lines), inner);
}

fn truncate_label(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    if max_chars <= 1 {
        return "…".to_owned();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

pub(super) fn render_sound_pane(frame: &mut Frame, area: Rect, app: &App) {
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
    let bar_w = usize::from(inner.width.saturating_sub(23)).clamp(6, 16);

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
        (
            SoundField::SubdivisionVolume,
            "Subdivision",
            mix.subdivision,
        ),
    ];
    for (field, label, gain) in vol_rows {
        let is_sel = focused && selected == field;
        let pct = (gain * 100.0).round() as u16;
        let filled = ((gain / 2.0).clamp(0.0, 1.0) * bar_w as f32).round() as usize;
        let level_bar = format!("{}{}", "█".repeat(filled), "░".repeat(bar_w - filled));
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
            Span::styled(format!("{label:<12}"), label_style),
            Span::styled(level_bar, Style::default().fg(bar_color)),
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
