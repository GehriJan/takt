use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::tui::app::{App, InputKind};
use crate::tui::keymap::Action;
use crate::tui::theme::Theme;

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

pub(super) fn render_text_input_modal(frame: &mut Frame, area: Rect, app: &App) {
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

pub(super) fn render_theme_picker_modal(frame: &mut Frame, area: Rect, app: &App) {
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

pub(super) fn render_help_modal(frame: &mut Frame, area: Rect, app: &App) {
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
