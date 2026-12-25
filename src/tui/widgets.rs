use std::f64::consts::PI;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use crate::domain::{Accent, Bar, PlaybackSnapshot};
use crate::tui::theme::Theme;

/// Height in terminal rows of the large Unicode block-digit readout.
pub const BIG_FONT_HEIGHT: u16 = 5;

const PARTIAL_BLOCKS: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];

/// Returns the 5-row block glyph for a digit, `.`, `/`, or space.
fn big_glyph(ch: char) -> &'static [&'static str; 5] {
    match ch {
        '0' => &["███", "█ █", "█ █", "█ █", "███"],
        '1' => &["▄█ ", " █ ", " █ ", " █ ", "███"],
        '2' => &["███", "  █", "███", "█  ", "███"],
        '3' => &["███", "  █", "███", "  █", "███"],
        '4' => &["█ █", "█ █", "███", "  █", "  █"],
        '5' => &["███", "█  ", "███", "  █", "███"],
        '6' => &["███", "█  ", "███", "█ █", "███"],
        '7' => &["███", "  █", "  █", "  █", "  █"],
        '8' => &["███", "█ █", "███", "█ █", "███"],
        '9' => &["███", "█ █", "███", "  █", "███"],
        '.' => &[" ", " ", " ", " ", "▄"],
        '/' => &["  █", "  █", " █ ", "█  ", "█  "],
        _ => &["  ", "  ", "  ", "  ", "  "],
    }
}

/// Computes the rendered width in terminal columns of `text` in the 5-row big font.
pub fn big_text_width(text: &str) -> u16 {
    let mut width = 0usize;
    for (i, ch) in text.chars().enumerate() {
        if i > 0 {
            width += 1;
        }
        width += big_glyph(ch)[0].chars().count();
    }
    width as u16
}

/// Renders `text` (digits, `.`, `/`) in 5-row Unicode block characters into `buf` at `(x, y)`.
pub fn render_big_text(buf: &mut Buffer, area: Rect, x: u16, y: u16, text: &str, style: Style) {
    if area.width == 0 || area.height < BIG_FONT_HEIGHT {
        return;
    }
    let max_x = area.x.saturating_add(area.width);
    let mut cursor_x = x;
    for (i, ch) in text.chars().enumerate() {
        if i > 0 {
            cursor_x = cursor_x.saturating_add(1);
        }
        let glyph = big_glyph(ch);
        let glyph_w = glyph[0].chars().count() as u16;
        if cursor_x.saturating_add(glyph_w) > max_x {
            break;
        }
        for (row_idx, row) in glyph.iter().enumerate() {
            let py = y + row_idx as u16;
            if py >= area.y.saturating_add(area.height) {
                break;
            }
            for (col_idx, cell_ch) in row.chars().enumerate() {
                if cell_ch != ' ' {
                    let px = cursor_x + col_idx as u16;
                    if let Some(cell) = buf.cell_mut((px, py)) {
                        cell.set_char(cell_ch).set_style(style);
                    }
                }
            }
        }
        cursor_x = cursor_x.saturating_add(glyph_w);
    }
}

/// Minimal 2×4 dot-matrix Unicode Braille canvas with background (arc) and foreground (rod/bob)
/// layers so both can share cells cleanly.
struct BrailleCanvas {
    cols: usize,
    rows: usize,
    bg_bits: Vec<u8>,
    fg_bits: Vec<u8>,
}

impl BrailleCanvas {
    fn new(cols: usize, rows: usize) -> Self {
        let len = cols.saturating_mul(rows);
        Self {
            cols,
            rows,
            bg_bits: vec![0; len],
            fg_bits: vec![0; len],
        }
    }

    fn pixel_width(&self) -> usize {
        self.cols * 2
    }

    fn pixel_height(&self) -> usize {
        self.rows * 4
    }

    fn set_pixel(bits: &mut [u8], cols: usize, rows: usize, px: i32, py: i32) {
        if px < 0 || py < 0 {
            return;
        }
        let px = px as usize;
        let py = py as usize;
        let cx = px / 2;
        let cy = py / 4;
        if cx >= cols || cy >= rows {
            return;
        }
        let mask: u8 = match (px % 2, py % 4) {
            (0, 0) => 0x01,
            (0, 1) => 0x02,
            (0, 2) => 0x04,
            (0, 3) => 0x40,
            (1, 0) => 0x08,
            (1, 1) => 0x10,
            (1, 2) => 0x20,
            (1, 3) => 0x80,
            _ => 0,
        };
        bits[cy * cols + cx] |= mask;
    }

    fn set_bg(&mut self, px: i32, py: i32) {
        Self::set_pixel(&mut self.bg_bits, self.cols, self.rows, px, py);
    }

    fn set_fg(&mut self, px: i32, py: i32) {
        Self::set_pixel(&mut self.fg_bits, self.cols, self.rows, px, py);
    }

    fn draw_fg_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let mut x = x0;
        let mut y = y0;
        loop {
            self.set_fg(x, y);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    fn draw_fg_disc(&mut self, cx: i32, cy: i32, radius: i32) {
        let r2 = radius * radius;
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dy * dy <= r2 {
                    self.set_fg(cx + dx, cy + dy);
                }
            }
        }
    }

    fn flush(&self, buf: &mut Buffer, area: Rect, bg_style: Style, fg_style: Style) {
        for r in 0..self.rows.min(usize::from(area.height)) {
            for c in 0..self.cols.min(usize::from(area.width)) {
                let idx = r * self.cols + c;
                let combined = self.bg_bits[idx] | self.fg_bits[idx];
                if combined == 0 {
                    continue;
                }
                let ch = char::from_u32(0x2800 + u32::from(combined)).unwrap_or(' ');
                let style = if self.fg_bits[idx] != 0 {
                    fg_style
                } else {
                    bg_style
                };
                if let Some(cell) = buf.cell_mut((area.x + c as u16, area.y + r as u16)) {
                    cell.set_char(ch).set_style(style);
                }
            }
        }
    }
}

/// Computes the normalized pendulum swing angle in `-1.0..=1.0` synced to the active **Beat**.
///
/// Reverses smoothly on every Beat boundary (including odd Meters and additive Groupings)
/// so the bob reaches an endpoint cleanly on each Beat impact without ever jumping.
pub fn pendulum_swing_position(bar: &Bar, snapshot: &PlaybackSnapshot) -> (f64, bool) {
    if !snapshot.playing {
        return (0.0, false);
    }
    let (beat_idx, beat_phase) = bar.grouping().beat_position(snapshot.bar_phase);
    let beats_per_bar = u64::from(bar.grouping().beat_count().max(1));
    let global_beat = snapshot
        .bar_index
        .saturating_mul(beats_per_bar)
        .saturating_add(u64::from(beat_idx));
    let direction = if global_beat.is_multiple_of(2) {
        -1.0
    } else {
        1.0
    };
    let pos = direction * (PI * beat_phase).cos();
    let impact = beat_phase < 0.16 && bar.accent_at(snapshot.pulse_index).is_audible();
    (pos, impact)
}

/// Renders the Unicode Braille swinging pendulum arc inside `area`.
pub fn render_pendulum(
    buf: &mut Buffer,
    area: Rect,
    bar: &Bar,
    snapshot: &PlaybackSnapshot,
    theme: &Theme,
) {
    if area.width < 12 || area.height < 3 {
        return;
    }

    let mut canvas = BrailleCanvas::new(usize::from(area.width), usize::from(area.height));
    let pw = canvas.pixel_width() as f64;
    let ph = canvas.pixel_height() as f64;

    let pivot_x = pw * 0.5;
    let pivot_y = (ph - 2.0).max(2.0);
    // Keep horizontal sweep comfortably inside the canvas while maximizing vertical legibility.
    let max_angle = 0.90_f64;
    let max_r_y = (pivot_y - 3.0).max(4.0);
    let max_r_x = ((pw * 0.5 - 4.0) / max_angle.sin()).max(4.0);
    let radius = max_r_y.min(max_r_x);

    // Subtle dotted arc path along the pendulum sweep.
    let arc_steps = 48usize;
    for i in 0..=arc_steps {
        if i % 2 == 1 && i != arc_steps {
            continue;
        }
        let frac = i as f64 / arc_steps as f64;
        let a = -max_angle + frac * 2.0 * max_angle;
        let ax = (pivot_x + radius * a.sin()).round() as i32;
        let ay = (pivot_y - radius * a.cos()).round() as i32;
        canvas.set_bg(ax, ay);
    }

    // Center & left/right apex reference ticks on the arc.
    for tick_angle in [-max_angle, 0.0, max_angle] {
        for dr in [-1.5, 0.0, 1.5] {
            let r = radius + dr;
            let tx = (pivot_x + r * tick_angle.sin()).round() as i32;
            let ty = (pivot_y - r * tick_angle.cos()).round() as i32;
            canvas.set_bg(tx, ty);
        }
    }

    // Pendulum rod and bob.
    let (norm_pos, impact) = pendulum_swing_position(bar, snapshot);
    let angle = norm_pos * max_angle;
    let bob_x = (pivot_x + radius * angle.sin()).round() as i32;
    let bob_y = (pivot_y - radius * angle.cos()).round() as i32;

    canvas.draw_fg_line(pivot_x.round() as i32, pivot_y.round() as i32, bob_x, bob_y);
    canvas.draw_fg_disc(pivot_x.round() as i32, pivot_y.round() as i32, 1);
    canvas.draw_fg_disc(bob_x, bob_y, if impact { 3 } else { 2 });

    let bg_style = Style::default().fg(theme.pendulum_arc);
    let fg_color = if !snapshot.playing {
        theme.text_muted
    } else if impact {
        theme.flash
    } else {
        theme.pendulum_bob
    };
    let fg_style = Style::default().fg(fg_color).add_modifier(Modifier::BOLD);
    canvas.flush(buf, area, bg_style, fg_style);
}

/// Shared context for Bar timeline rendering helpers.
struct TimelineCtx<'a> {
    bar: &'a Bar,
    snapshot: &'a PlaybackSnapshot,
    theme: &'a Theme,
}

/// Renders the proportional Bar / Beat / Grouping / 4-tier Accent timeline, Subdivision ticks,
/// and smooth continuous sweep playhead inside `area`.
pub fn render_bar_timeline(
    buf: &mut Buffer,
    area: Rect,
    bar: &Bar,
    snapshot: &PlaybackSnapshot,
    theme: &Theme,
) {
    if area.width < 8 || area.height < 2 {
        return;
    }

    let ctx = TimelineCtx {
        bar,
        snapshot,
        theme,
    };
    let has_grouping = !bar.grouping().is_simple();
    let has_subdivision = bar.subdivision().count() > 1;

    // Allocate rows cleanly according to available height so 40×12 degrades gracefully.
    let mut y = area.y;
    let bottom = area.y.saturating_add(area.height);

    // Decide vertical budget.
    let h = area.height;
    let show_grouping_row = has_grouping && h >= 5;
    let accent_rows: u16 = if h >= 6 {
        3
    } else if h >= 4 {
        2
    } else {
        1
    };
    let show_sub_row =
        has_subdivision && (y + u16::from(show_grouping_row) + accent_rows + 2 <= bottom);
    let show_numbers_row =
        y + u16::from(show_grouping_row) + accent_rows + u16::from(show_sub_row) + 2 <= bottom;

    // 1. Optional Grouping bracket header (e.g. "2", "2", "3" for 7/8).
    if show_grouping_row && y < bottom {
        render_grouping_row(buf, Rect::new(area.x, y, area.width, 1), &ctx);
        y += 1;
    }

    // 2. Proportional 4-tier Accent blocks with active highlight and impact flash.
    if y < bottom {
        let block_h = accent_rows.min(bottom - y);
        render_accent_blocks(buf, Rect::new(area.x, y, area.width, block_h), &ctx);
        y += block_h;
    }

    // 3. Optional Subdivision markers (including exact swung offbeat positions).
    if show_sub_row && y < bottom {
        render_subdivision_row(buf, Rect::new(area.x, y, area.width, 1), &ctx);
        y += 1;
    }

    // 4. Smooth continuous sweep playhead across the Bar (always shown).
    if y < bottom {
        render_sweep_playhead(buf, Rect::new(area.x, y, area.width, 1), &ctx);
        y += 1;
    }

    // 5. Pulse index labels / playhead caret.
    if show_numbers_row && y < bottom {
        render_pulse_labels(buf, Rect::new(area.x, y, area.width, 1), &ctx);
    }
}

fn pulse_span(pulse_index: usize, pulse_count: usize, width: usize) -> (usize, usize) {
    let x0 = (pulse_index * width) / pulse_count;
    let x1 = ((pulse_index + 1) * width) / pulse_count;
    let x1 = x1.max(x0.saturating_add(1)).min(width);
    (x0, x1)
}

fn render_grouping_row(buf: &mut Buffer, row: Rect, ctx: &TimelineCtx<'_>) {
    let width = usize::from(row.width);
    let total_pulses = usize::from(ctx.bar.pulse_count().max(1));
    let active_beat = if ctx.snapshot.playing {
        Some(ctx.bar.grouping().beat_position(ctx.snapshot.bar_phase).0 as usize)
    } else {
        None
    };

    let mut pulse_cursor = 0usize;
    for (beat_idx, len) in ctx.bar.grouping().beat_lengths().enumerate() {
        let len_usize = usize::from(len);
        let x0 = (pulse_cursor * width) / total_pulses;
        let x1 = ((pulse_cursor + len_usize) * width) / total_pulses;
        let span_end = x1.saturating_sub(if x1.saturating_sub(x0) >= 3 { 1 } else { 0 });
        let span_w = span_end.saturating_sub(x0);

        let is_active = active_beat == Some(beat_idx);
        let style = if is_active {
            Style::default()
                .fg(ctx.theme.active_beat)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(ctx.theme.text_muted)
        };

        if span_w >= 3 {
            let label = format!(" {len} ");
            let label_w = label.len();
            let mid = x0 + span_w / 2;
            let label_start = mid.saturating_sub(label_w / 2);

            for x in x0..span_end {
                let ch = if x == x0 {
                    '├'
                } else if x + 1 == span_end {
                    '┤'
                } else {
                    '─'
                };
                if let Some(cell) = buf.cell_mut((row.x + x as u16, row.y)) {
                    cell.set_char(ch).set_style(style);
                }
            }
            if span_w >= label_w + 2 {
                for (i, ch) in label.chars().enumerate() {
                    if let Some(cell) = buf.cell_mut((row.x + (label_start + i) as u16, row.y)) {
                        cell.set_char(ch).set_style(style);
                    }
                }
            }
        } else if span_w >= 1 {
            let text = len.to_string();
            if let Some(ch) = text.chars().next()
                && let Some(cell) = buf.cell_mut((row.x + x0 as u16, row.y))
            {
                cell.set_char(ch).set_style(style);
            }
        }

        pulse_cursor += len_usize;
    }
}

fn render_accent_blocks(buf: &mut Buffer, area: Rect, ctx: &TimelineCtx<'_>) {
    let width = usize::from(area.width);
    let height = area.height;
    let pulse_count = usize::from(ctx.bar.pulse_count().max(1));

    for p in 0..pulse_count {
        let (x0, x1) = pulse_span(p, pulse_count, width);
        let raw_w = x1.saturating_sub(x0);
        // Leave a 1-column separator between pulse blocks when width allows.
        let fill_end = if raw_w >= 3 && p + 1 < pulse_count {
            x1 - 1
        } else {
            x1
        };

        let accent = ctx.bar.accent_at(p as u8);
        let is_active = ctx.snapshot.playing && usize::from(ctx.snapshot.pulse_index) == p;
        let is_flash = is_active && ctx.snapshot.pulse_phase < 0.18 && accent.is_audible();

        let color = accent_color(accent, is_active, is_flash, ctx.theme);
        let mut style = Style::default().fg(color);
        if is_active || accent == Accent::Strong {
            style = style.add_modifier(Modifier::BOLD);
        }

        if height == 1 {
            let ch = accent_glyph(accent);
            for x in x0..fill_end {
                if let Some(cell) = buf.cell_mut((area.x + x as u16, area.y)) {
                    cell.set_char(ch).set_style(style);
                }
            }
            continue;
        }

        // Preserve 4 distinct visual tier heights in both 2-row and 3-row layouts:
        //   2-row: Strong = █/█ (2.0), Medium = ▄/█ (1.5), Soft =  /█ (1.0), Mute =  /· (0)
        //   3-row: Strong = 3 full,    Medium = 2 full,    Soft = 1 full,    Mute =  /· (0)
        let (full_rows, has_half_cap): (u16, bool) = if height == 2 {
            match accent {
                Accent::Strong => (2, false),
                Accent::Medium => (1, true),
                Accent::Soft => (1, false),
                Accent::Mute => (0, false),
            }
        } else {
            match accent {
                Accent::Strong => (height, false),
                Accent::Medium => (height.saturating_sub(1), false),
                Accent::Soft => (1, false),
                Accent::Mute => (0, false),
            }
        };

        for r in 0..height {
            let py = area.y + r;
            let row_from_bottom = height - 1 - r;

            for x in x0..fill_end {
                let (ch, cell_style) = if row_from_bottom < full_rows {
                    ('█', style)
                } else if has_half_cap && row_from_bottom == full_rows {
                    ('▄', style)
                } else if row_from_bottom == 0 && accent == Accent::Mute {
                    let mute_color = if is_active {
                        ctx.theme.playhead
                    } else {
                        ctx.theme.accent_mute
                    };
                    ('·', Style::default().fg(mute_color))
                } else if is_flash && !has_half_cap && row_from_bottom == full_rows {
                    // Subtle top impact halo above audible pulses that have headroom.
                    ('▄', Style::default().fg(ctx.theme.flash))
                } else {
                    continue;
                };
                if let Some(cell) = buf.cell_mut((area.x + x as u16, py)) {
                    cell.set_char(ch).set_style(cell_style);
                }
            }
        }
    }
}

/// Canonical compact single-cell glyph for each [`Accent`] tier.
pub const fn accent_glyph(accent: Accent) -> char {
    match accent {
        Accent::Strong => '█',
        Accent::Medium => '▆',
        Accent::Soft => '▃',
        Accent::Mute => '·',
    }
}

/// Canonical resting theme color for each [`Accent`] tier.
pub const fn accent_tier_color(accent: Accent, theme: &Theme) -> Color {
    match accent {
        Accent::Strong => theme.accent_strong,
        Accent::Medium => theme.accent_medium,
        Accent::Soft => theme.accent_soft,
        Accent::Mute => theme.accent_mute,
    }
}

fn accent_color(accent: Accent, is_active: bool, is_flash: bool, theme: &Theme) -> Color {
    if is_flash {
        return theme.flash;
    }
    if is_active {
        return if accent.is_audible() {
            theme.active_beat
        } else {
            theme.playhead
        };
    }
    accent_tier_color(accent, theme)
}

fn render_subdivision_row(buf: &mut Buffer, row: Rect, ctx: &TimelineCtx<'_>) {
    let width = usize::from(row.width);
    let pulse_count = usize::from(ctx.bar.pulse_count().max(1));
    let sub_count = ctx.bar.subdivision().count();
    let active_bar_pulses = ctx.snapshot.bar_phase * pulse_count as f64;

    for p in 0..pulse_count {
        for s in 0..sub_count {
            let offset = ctx.bar.pulse_offset(p as u8, s);
            let next_offset = if s + 1 < sub_count {
                ctx.bar.pulse_offset(p as u8, s + 1)
            } else {
                (p + 1) as f64
            };
            let norm = offset / pulse_count as f64;
            let col = ((norm * width as f64).floor() as usize).min(width.saturating_sub(1));
            let is_current = ctx.snapshot.playing
                && active_bar_pulses >= offset
                && active_bar_pulses < next_offset;

            let ch = if s == 0 { '◆' } else { '•' };
            let style = if is_current {
                Style::default()
                    .fg(ctx.theme.flash)
                    .add_modifier(Modifier::BOLD)
            } else if s == 0 {
                Style::default().fg(ctx.theme.text_muted)
            } else {
                Style::default().fg(ctx.theme.border)
            };
            if let Some(cell) = buf.cell_mut((row.x + col as u16, row.y)) {
                cell.set_char(ch).set_style(style);
            }
        }
    }
}

fn render_sweep_playhead(buf: &mut Buffer, row: Rect, ctx: &TimelineCtx<'_>) {
    let width = usize::from(row.width);
    let pulse_count = usize::from(ctx.bar.pulse_count().max(1));
    let phase = if ctx.snapshot.playing {
        ctx.snapshot.bar_phase.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let total_eighths = (phase * (width * 8) as f64).round() as usize;
    let full_cells = total_eighths / 8;
    let partial_eighths = total_eighths % 8;

    let fill_style = Style::default().fg(ctx.theme.playhead);
    let track_style = Style::default().fg(ctx.theme.border);
    let beat_tick_style = Style::default().fg(ctx.theme.text_muted);

    // Draw background sweep track with Beat-start notches.
    for x in 0..width {
        if let Some(cell) = buf.cell_mut((row.x + x as u16, row.y)) {
            cell.set_char('─').set_style(track_style);
        }
    }
    for p in 0..pulse_count {
        if ctx.bar.grouping().is_beat_start(p as u8) {
            let x = (p * width) / pulse_count;
            if let Some(cell) = buf.cell_mut((row.x + x as u16, row.y)) {
                cell.set_char('┼').set_style(beat_tick_style);
            }
        }
    }

    // Overlay continuous sub-cell filled sweep bar.
    for x in 0..full_cells.min(width) {
        if let Some(cell) = buf.cell_mut((row.x + x as u16, row.y)) {
            cell.set_char('█').set_style(fill_style);
        }
    }
    if partial_eighths > 0 && full_cells < width {
        if let Some(cell) = buf.cell_mut((row.x + full_cells as u16, row.y)) {
            cell.set_char(PARTIAL_BLOCKS[partial_eighths])
                .set_style(fill_style);
        }
    } else if ctx.snapshot.playing
        && full_cells == 0
        && width > 0
        && let Some(cell) = buf.cell_mut((row.x, row.y))
    {
        cell.set_char(PARTIAL_BLOCKS[1]).set_style(fill_style);
    }
}

fn render_pulse_labels(buf: &mut Buffer, row: Rect, ctx: &TimelineCtx<'_>) {
    let width = usize::from(row.width);
    let pulse_count = usize::from(ctx.bar.pulse_count().max(1));

    for p in 0..pulse_count {
        let (x0, x1) = pulse_span(p, pulse_count, width);
        let span_w = x1.saturating_sub(x0);
        let label = (p + 1).to_string();
        if span_w < label.len() {
            continue;
        }
        let is_active = ctx.snapshot.playing && usize::from(ctx.snapshot.pulse_index) == p;
        let is_beat_start = ctx.bar.grouping().is_beat_start(p as u8);
        let mut style = if is_active {
            Style::default()
                .fg(ctx.theme.active_beat)
                .add_modifier(Modifier::BOLD)
        } else if is_beat_start {
            Style::default()
                .fg(ctx.theme.text)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(ctx.theme.text_muted)
        };
        if ctx.bar.accent_at(p as u8) == Accent::Mute && !is_active {
            style = Style::default().fg(ctx.theme.accent_mute);
        }

        for (i, ch) in label.chars().enumerate() {
            if let Some(cell) = buf.cell_mut((row.x + (x0 + i) as u16, row.y)) {
                cell.set_char(ch).set_style(style);
            }
        }
    }

    // Playhead caret beneath the continuous sweep bar while playing.
    if ctx.snapshot.playing && width > 0 {
        let caret_col = ((ctx.snapshot.bar_phase.clamp(0.0, 0.9999) * width as f64).floor()
            as usize)
            .min(width - 1);
        if let Some(cell) = buf.cell_mut((row.x + caret_col as u16, row.y)) {
            cell.set_char('▲').set_style(
                Style::default()
                    .fg(ctx.theme.playhead)
                    .add_modifier(Modifier::BOLD),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pendulum_swing_is_continuous_across_odd_meter_bar_boundaries() {
        let bar = Bar::new("3/4".parse().unwrap());
        let end_of_bar0 = PlaybackSnapshot {
            playing: true,
            bar_index: 0,
            pulse_index: 2,
            bar_phase: 0.99999,
            pulse_phase: 0.99997,
            change_pending: false,
        };
        let start_of_bar1 = PlaybackSnapshot {
            playing: true,
            bar_index: 1,
            pulse_index: 0,
            bar_phase: 0.0,
            pulse_phase: 0.0,
            change_pending: false,
        };
        let (pos0, _) = pendulum_swing_position(&bar, &end_of_bar0);
        let (pos1, impact1) = pendulum_swing_position(&bar, &start_of_bar1);
        assert!(
            (pos0 - pos1).abs() < 1e-3,
            "expected continuous swing across 3/4 bar boundary, got {pos0} -> {pos1}"
        );
        assert!(impact1);
    }

    #[test]
    fn big_text_width_matches_glyph_columns() {
        assert_eq!(big_text_width("120.0"), 3 + 1 + 3 + 1 + 3 + 1 + 1 + 1 + 3);
        assert_eq!(big_text_width("4/4"), 3 + 1 + 3 + 1 + 3);
    }

    #[test]
    fn two_row_accent_blocks_keep_all_four_tiers_visually_distinct() {
        let bar = Bar::four_four()
            .with_accents(&[Accent::Strong, Accent::Medium, Accent::Soft, Accent::Mute])
            .unwrap();
        let snap = PlaybackSnapshot::default();
        let theme = Theme::default();
        let area = Rect::new(0, 0, 20, 2);
        let mut buf = Buffer::empty(area);
        let ctx = TimelineCtx {
            bar: &bar,
            snapshot: &snap,
            theme: &theme,
        };
        render_accent_blocks(&mut buf, area, &ctx);

        // Columns 0, 5, 10, 15 are the starts of pulses 0..3.
        assert_eq!((buf[(0, 0)].symbol(), buf[(0, 1)].symbol()), ("█", "█"));
        assert_eq!((buf[(5, 0)].symbol(), buf[(5, 1)].symbol()), ("▄", "█"));
        assert_eq!((buf[(10, 0)].symbol(), buf[(10, 1)].symbol()), (" ", "█"));
        assert_eq!((buf[(15, 0)].symbol(), buf[(15, 1)].symbol()), (" ", "·"));
    }
}
