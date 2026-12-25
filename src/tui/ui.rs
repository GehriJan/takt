use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::config::ViewMode;
use crate::domain::{Bar, PlaybackSnapshot};
use crate::tui::app::{App, InputKind, Pane, RhythmField, SoundField};
use crate::tui::backend::OutputMode;
use crate::tui::keymap::Action;
use crate::tui::theme::Theme;
use crate::tui::widgets::{
    BIG_FONT_HEIGHT, accent_glyph, accent_tier_color, big_text_width, render_bar_timeline,
    render_big_text, render_pendulum,
};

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
        ViewMode::Rehearsal => render_rehearsal_view(frame, main_area, app, &snapshot),
        ViewMode::Live => render_live_view(frame, main_area, app, &snapshot),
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

fn render_rehearsal_view(frame: &mut Frame, area: Rect, app: &App, snapshot: &PlaybackSnapshot) {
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

fn render_live_view(frame: &mut Frame, area: Rect, app: &App, snapshot: &PlaybackSnapshot) {
    let theme = app.theme();
    let ctrl = app.controller();

    let strip_height: u16 = if area.height >= 18 {
        4
    } else if area.height >= 13 {
        3
    } else {
        2
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(6), Constraint::Length(strip_height)])
        .split(area);

    let pending_suffix = pending_banner_text(ctrl);
    let mut title_spans = vec![Span::styled(
        " LIVE VIEW ",
        Style::default()
            .fg(theme.border_focused)
            .add_modifier(Modifier::BOLD),
    )];
    if let Some(extra) = pending_suffix {
        title_spans.push(Span::styled(
            format!("{extra} "),
            Style::default()
                .fg(theme.pending)
                .add_modifier(Modifier::BOLD),
        ));
    }
    let hero_block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border_focused))
        .title(Line::from(title_spans));
    let hero_inner = hero_block.inner(chunks[0]);
    frame.render_widget(hero_block, chunks[0]);
    render_metronome_body(frame, hero_inner, app, snapshot);

    render_live_setlist_strip(frame, chunks[1], app);
}

fn render_live_setlist_strip(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme();
    let setlist = app.active_setlist();
    let active_idx = app.active_preset_index();
    let pending_idx = app.pending_preset_index();

    let mut title = format!(" Setlist: {} ", setlist.name);
    if app.is_setlist_dirty() {
        title.push_str("* ");
    }

    let lines = build_live_strip_lines(app, area.width, area.height);
    if area.height >= 3 {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(if pending_idx.is_some() {
                theme.pending
            } else {
                theme.border
            }))
            .title(Span::styled(
                title,
                Style::default().fg(if active_idx.is_some() {
                    theme.text
                } else {
                    theme.text_muted
                }),
            ));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        frame.render_widget(Paragraph::new(lines), inner);
    } else {
        frame.render_widget(Paragraph::new(lines), area);
    }
}

fn build_live_strip_lines(app: &App, width: u16, height: u16) -> Vec<Line<'static>> {
    let theme = app.theme();
    let setlist = app.active_setlist();
    let active_idx = app.active_preset_index();
    let pending_idx = app.pending_preset_index();

    if setlist.is_empty() {
        return vec![Line::from(Span::styled(
            " No Setlist loaded — press v for Rehearsal View or pass --setlist <file.yaml>",
            Style::default().fg(theme.text_muted),
        ))];
    }

    let total = setlist.len();
    let mut now_spans = vec![Span::raw(" ")];
    if let Some(idx) = active_idx
        && let Some(p) = setlist.get(idx)
    {
        now_spans.push(Span::styled(
            format!("NOW [{}/{}] ", idx + 1, total),
            Style::default()
                .fg(theme.active_beat)
                .add_modifier(Modifier::BOLD),
        ));
        now_spans.push(Span::styled(
            p.name.clone(),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ));
        if width >= 54 {
            now_spans.push(Span::styled(
                format!(" ({} BPM · {})", p.tempo, p.bar.meter()),
                Style::default().fg(theme.text_muted),
            ));
        }
    } else {
        now_spans.push(Span::styled(
            format!(
                "Setlist: {} ({total} Presets) · press n to start",
                setlist.name
            ),
            Style::default().fg(theme.text_muted),
        ));
    }

    if let Some(p_idx) = pending_idx
        && let Some(next_p) = setlist.get(p_idx)
    {
        now_spans.push(Span::styled(
            format!("  ⇒ NEXT BAR: {}", next_p.name),
            Style::default()
                .fg(theme.pending)
                .add_modifier(Modifier::BOLD),
        ));
    }

    let mut lines = vec![Line::from(now_spans)];

    // Second line: upcoming Presets preview when height allows.
    let inner_rows = if height >= 3 { height - 2 } else { height };
    if inner_rows >= 2 {
        let start_next = pending_idx.or(active_idx).map(|i| i + 1).unwrap_or(0);
        let mut next_spans = vec![Span::styled(
            " NEXT: ",
            Style::default()
                .fg(theme.border_focused)
                .add_modifier(Modifier::BOLD),
        )];
        if start_next >= total {
            next_spans.push(Span::styled(
                "End of Setlist",
                Style::default().fg(theme.text_muted),
            ));
        } else {
            let preview_count = if width >= 88 {
                3
            } else if width >= 56 {
                2
            } else {
                1
            };
            for (offset, p) in setlist.presets[start_next..]
                .iter()
                .take(preview_count)
                .enumerate()
            {
                if offset > 0 {
                    next_spans.push(Span::styled("  ·  ", Style::default().fg(theme.border)));
                }
                let num = start_next + offset + 1;
                next_spans.push(Span::styled(
                    format!("{num}. {}", p.name),
                    Style::default().fg(if offset == 0 {
                        theme.text
                    } else {
                        theme.text_muted
                    }),
                ));
                if width >= 52 {
                    next_spans.push(Span::styled(
                        format!(" ({} · {})", p.tempo, p.bar.meter()),
                        Style::default().fg(theme.text_muted),
                    ));
                }
            }
        }
        lines.push(Line::from(next_spans));
    }
    lines
}

fn pending_banner_text(ctrl: &crate::tui::backend::PlaybackController) -> Option<String> {
    if let Some(name) = ctrl.pending_preset_name() {
        return Some(format!("· NEXT BAR: {name}"));
    }
    ctrl.pending_bar()
        .map(|pending| format!("· NEXT BAR: {}", describe_bar_short(pending)))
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

fn render_metronome_body(frame: &mut Frame, inner: Rect, app: &App, snapshot: &PlaybackSnapshot) {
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

fn render_setlist_pane(frame: &mut Frame, area: Rect, app: &App) {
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

fn modal_block(title: &str, theme: &Theme) -> Block<'static> {
    let mut style = Style::default().fg(theme.text);
    if theme.surface != Color::Reset {
        style = style.bg(theme.surface);
    }
    Block::default()
        .borders(Borders::ALL)
        .style(style)
        .border_style(Style::default().fg(theme.border_focused))
        .title(Span::styled(
            title.to_owned(),
            Style::default()
                .fg(theme.border_focused)
                .add_modifier(Modifier::BOLD),
        ))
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
        InputKind::PresetName => (
            " New Preset Name (kept in memory until Save) ",
            "Type Preset name".to_owned(),
        ),
    };

    let modal_w = area.width.saturating_sub(4).clamp(32, 50);
    let modal_h = if input.error.is_some() { 6 } else { 5 };
    let modal = centered_rect(area, modal_w, modal_h);

    frame.render_widget(Clear, modal);
    let block = modal_block(title, theme);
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
    let block = modal_block(" Color Theme (live preview) ", theme);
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
    let block = modal_block(" takt — Keyboard Controls ", theme);
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let key_style = Style::default()
        .fg(theme.border_focused)
        .add_modifier(Modifier::BOLD);
    let text_style = Style::default().fg(theme.text);

    let play = km.primary_key(Action::TogglePlay);
    let panes = format!(
        "{}/{}/{}/{}",
        km.primary_key(Action::FocusMetronome),
        km.primary_key(Action::FocusRhythm),
        km.primary_key(Action::FocusSetlist),
        km.primary_key(Action::FocusSound),
    );
    let cycle_panes = format!(
        "{}/{}",
        km.primary_key(Action::NextPane),
        km.primary_key(Action::PrevPane),
    );
    let dir_panes = format!(
        "{}/{}/{}/{}",
        km.primary_key(Action::PaneLeft),
        km.primary_key(Action::PaneDown),
        km.primary_key(Action::PaneUp),
        km.primary_key(Action::PaneRight),
    );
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
    let view_key = km.primary_key(Action::ToggleView);
    let theme_key = km.primary_key(Action::OpenThemePicker);
    let step_presets = format!(
        "{}/{}",
        km.primary_key(Action::NextPreset),
        km.primary_key(Action::PrevPreset),
    );
    let save_key = km.primary_key(Action::SaveSetlist);
    let help = km.primary_key(Action::ToggleHelp);
    let quit = km.keys_label(Action::Quit, 2);

    let lines: Vec<Line<'static>> = if compact {
        let rows: Vec<(String, String)> = vec![
            (play, "Play / Stop".to_owned()),
            (panes, format!("Panes ({cycle_panes}) · {view_key} Live")),
            (
                format!(
                    "{}/{}",
                    km.primary_key(Action::TempoUp),
                    km.primary_key(Action::TempoDown)
                ),
                format!("BPM ±1 · {step_presets} Preset · {save_key} Save"),
            ),
            (
                format!("{coarse} {fine}"),
                format!("±5 / ±0.1 · {bpm} BPM · {tap} Tap"),
            ),
            (
                format!("{mute}/{pendulum}/{theme_key}"),
                "Mute / Pendulum / Theme".to_owned(),
            ),
            (format!("{help} / {quit}"), "Help / Quit".to_owned()),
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
        let rows: Vec<(String, String)> = vec![
            (play, "Play / Stop".to_owned()),
            (
                panes,
                "Focus Metronome / Rhythm / Setlist / Sound".to_owned(),
            ),
            (cycle_panes, format!("Cycle panes (move: {dir_panes})")),
            (
                format!("{step_presets}  {save_key}"),
                "Next/Prev Preset (next Bar) · Explicit Save".to_owned(),
            ),
            (
                format!("{tempo_up}  {tempo_down}"),
                "Tempo ±1 BPM (Pane 1/Live) · j/k row (2–4)".to_owned(),
            ),
            (
                "h/l  Enter".to_owned(),
                "Adjust / edit / load · </> move · a add".to_owned(),
            ),
            (
                format!("{coarse}  {fine}"),
                "Tempo ±5 / ±0.1 BPM (global)".to_owned(),
            ),
            (
                format!("{bpm} / {tap}"),
                "Enter exact Tempo / Tap Tempo (2.5s reset)".to_owned(),
            ),
            (
                format!("{mute} / R"),
                "Mute audio / Reconnect audio device (Pane 4)".to_owned(),
            ),
            (
                format!("{view_key} / {pendulum} / {theme_key}"),
                "Live View / Pendulum arc / Color Theme".to_owned(),
            ),
            (format!("{help} / {quit}"), "Help / Quit".to_owned()),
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
        assert!(screen.contains("[3] Setlist & Presets"));
        assert!(screen.contains("[4] Sound Kit & Mix"));
        assert!(screen.contains("NEXT BAR"));
        assert!(screen.contains("PLAYING"));
        assert!(screen.contains("Woodblock"));
        assert!(screen.contains("Visual only"));
    }

    #[test]
    fn renders_live_view_full_and_40x12_with_upcoming_presets_and_pending_transition() {
        use crate::domain::{Preset, Setlist};
        use crate::tui::app::{SetlistSession, TuiOptions};

        let setlist = Setlist::new(
            "Friday Gig",
            vec![
                Preset::new("Opener", Tempo::new(124.0).unwrap(), Bar::four_four()),
                Preset::new(
                    "Balkan 7/8",
                    Tempo::new(144.0).unwrap(),
                    Bar::new("7/8".parse().unwrap()),
                ),
                Preset::new(
                    "Encore",
                    Tempo::new(156.0).unwrap(),
                    Bar::new("3/4".parse().unwrap()),
                ),
            ],
        );
        let controller =
            PlaybackController::visual_only(setlist.presets[0].tempo, setlist.presets[0].bar, None);
        let mut app = App::with_options(
            controller,
            TuiOptions {
                view_mode: ViewMode::Live,
                setlist: SetlistSession {
                    active_setlist: setlist,
                    active_preset_index: Some(0),
                    ..SetlistSession::default()
                },
                ..TuiOptions::default()
            },
        );
        app.controller_mut().start();
        app.tick(Duration::from_millis(300));
        // Queue next Preset while playing.
        app.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));

        let full = render_to_string(&app, 100, 28);
        assert!(full.contains("LIVE VIEW"));
        assert!(!full.contains("[2] Rhythm & Accents"));
        assert!(full.contains("Opener"));
        assert!(full.contains("NEXT BAR: Balkan 7/8"));
        assert!(full.contains("Encore"));

        // Live View degrades gracefully at 40x12 keeping Tempo, Meter, and active Preset legible.
        let compact = render_to_string(&app, 40, 12);
        assert!(!compact.contains("Terminal too small"));
        assert!(compact.contains("124.0 BPM"));
        assert!(compact.contains("Opener"));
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
        overrides.insert(Action::TogglePlay, vec![KeySpec::parse("p").unwrap()]);
        overrides.insert(Action::ToggleHelp, vec![KeySpec::parse("H").unwrap()]);
        overrides.insert(Action::PaneRight, vec![KeySpec::parse("alt+l").unwrap()]);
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
        assert!(help_screen.contains("A-l"));
    }
}
