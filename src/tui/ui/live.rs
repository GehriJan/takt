use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::domain::PlaybackSnapshot;
use crate::tui::app::App;

use super::pending_banner_text;
use super::rehearsal::render_metronome_body;

pub(super) fn render_live_view(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    snapshot: &PlaybackSnapshot,
) {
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
