//! Elapsed-time tracking (pure, testable) + proper analog clock rendering.

use chrono::{Local, NaiveDate, NaiveDateTime};
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::Canvas;
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::{Frame, symbols};
use std::collections::BTreeMap;

use crate::theme;

#[derive(Clone, Debug)]
pub struct UsageTracker {
    pub paused: bool,
    last: NaiveDateTime,
    launch_day: NaiveDate,
    base_today: i64,
    pending: BTreeMap<NaiveDate, i64>,
    pub session_seconds: i64,
}

impl UsageTracker {
    pub fn new(today_seconds: i64) -> Self {
        let now = Local::now().naive_local();
        Self {
            paused: false,
            last: now,
            launch_day: now.date(),
            base_today: today_seconds.max(0),
            pending: BTreeMap::new(),
            session_seconds: 0,
        }
    }

    /// Advance the timer. Returns true when displayed time changed (needs redraw).
    pub fn tick(&mut self, now: NaiveDateTime) -> bool {
        if self.paused {
            self.last = now;
            return false;
        }
        let mut delta = (now - self.last).num_seconds();
        if delta <= 0 {
            self.last = now;
            return false;
        }
        let mut cursor = self.last;
        while delta > 0 {
            let next_midnight = (cursor.date() + chrono::Duration::days(1))
                .and_hms_opt(0, 0, 0)
                .unwrap();
            let take = delta.min((next_midnight - cursor).num_seconds().max(1));
            *self.pending.entry(cursor.date()).or_insert(0) += take;
            self.session_seconds += take;
            cursor += chrono::Duration::seconds(take);
            delta -= take;
        }
        self.last = now;
        true
    }

    pub fn pause(&mut self) { self.paused = true; self.last = Local::now().naive_local(); }
    pub fn resume(&mut self) { self.paused = false; self.last = Local::now().naive_local(); }
    pub fn toggle_pause(&mut self) { if self.paused { self.resume(); } else { self.pause(); } }

    pub fn display_seconds_today(&self) -> i64 {
        let today = Local::now().date_naive();
        let base = if today == self.launch_day { self.base_today } else { 0 };
        base + self.pending.get(&today).copied().unwrap_or(0)
    }

    pub fn drain_unflushed(&mut self) -> Vec<(NaiveDate, i64)> {
        let out: Vec<_> = self.pending.iter()
            .map(|(d, s)| (*d, *s))
            .filter(|(_, s)| *s > 0)
            .collect();
        let today = Local::now().date_naive();
        if let Some(secs) = self.pending.remove(&today) {
            if self.launch_day == today { self.base_today += secs; }
            else { self.launch_day = today; self.base_today = secs; }
        } else if self.launch_day != today {
            self.launch_day = today;
            self.base_today = 0;
        }
        self.pending.clear();
        out
    }

}

pub fn format_hms(total: i64) -> String {
    let total = total.max(0);
    format!("{:02}:{:02}:{:02}", total / 3600, (total % 3600) / 60, total % 60)
}

/// Draw a round analog clock with hour labels, 12 ticks, thick hour/minute
/// hands and a sweeping second hand using ratatui's Braille Canvas.
pub fn draw_clock(f: &mut Frame, area: Rect, tracker: &UsageTracker) {
    let total = tracker.display_seconds_today();
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme::border()))
        .style(theme::surface())
        .title(Span::styled(" Focus Clock ", Style::default().fg(theme::muted())));
    f.render_widget(block.clone(), area);
    let inner = block.inner(area);
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(4), Constraint::Length(1), Constraint::Length(1), Constraint::Length(1)])
        .split(inner);

    if rows[0].height >= 4 && rows[0].width >= 10 {
        let w = rows[0].width as f64;
        let h = (rows[0].height * 2) as f64; // Braille: 2 vertical dots per row
        let cx = (w - 1.0) / 2.0;
        let cy = (h - 1.0) / 2.0;
        let r = ((w.min(h) - 2.0) / 2.0).max(3.0);

        let canvas = Canvas::default()
            .background_color(theme::panel())
            .marker(symbols::Marker::Braille)
            .x_bounds([0.0, w - 1.0])
            .y_bounds([0.0, h - 1.0])
            .paint(move |ctx| {
                use ratatui::widgets::canvas::{Circle, Line as CanvasLine, Points};
                ctx.draw(&Circle { x: cx, y: cy, radius: r, color: theme::border() });
                let pt = |deg: f64, frac: f64| {
                    let a = (deg - 90.0).to_radians();
                    // Canvas y grows upward; negate sin so 12 o'clock is at top.
                    (cx + r * frac * a.cos(), cy - r * frac * a.sin())
                };
                for hour in 0..12 {
                    let deg = (hour * 30) as f64;
                    let major = hour % 3 == 0;
                    let (x1, y1) = pt(deg, if major { 0.74 } else { 0.86 });
                    let (x2, y2) = pt(deg, 0.98);
                    ctx.draw(&CanvasLine { x1, y1, x2, y2, color: if major { theme::accent() } else { theme::muted() } });
                }
                let sec = (total % 60) as f64;
                let min = ((total / 60) % 60) as f64 + sec / 60.0;
                let hour = ((total / 3600) % 12) as f64 + min / 60.0;
                let mut hand = |deg: f64, frac: f64, color: Color, thick: bool| {
                    let offsets: &[f64] = if thick { &[-1.2, 0.0, 1.2] } else { &[0.0] };
                    for &off in offsets {
                        let (x2, y2) = pt(deg + off, frac);
                        ctx.draw(&CanvasLine { x1: cx, y1: cy, x2, y2, color });
                    }
                };
                hand(hour * 30.0, 0.45, theme::text(), true);
                hand(min * 6.0, 0.68, theme::accent(), true);
                hand(sec * 6.0, 0.88, theme::good(), false);
                ctx.draw(&Points { coords: &[(cx, cy)], color: theme::good() });

                let label_style = Style::default().fg(theme::muted()).add_modifier(Modifier::BOLD);
                ctx.print(cx - 0.6, cy + r * 0.56, Line::from(Span::styled("12", label_style)));
                ctx.print(cx - 0.6, cy - r * 0.72, Line::from(Span::styled("6", label_style)));
                ctx.print(cx + r * 0.56, cy, Line::from(Span::styled("3", label_style)));
                ctx.print(cx - r * 0.76, cy, Line::from(Span::styled("9", label_style)));
            });
        f.render_widget(canvas, rows[0]);
    }

    let state = if tracker.paused { "PAUSED" } else { "running" };
    f.render_widget(Paragraph::new(Line::from(vec![
        Span::styled(format!("{} ", format_hms(total)), Style::default().fg(theme::text()).add_modifier(Modifier::BOLD)),
        Span::styled(state, Style::default().fg(if tracker.paused { theme::warn() } else { theme::good() })),
    ])).alignment(Alignment::Center), rows[1]);
    f.render_widget(Paragraph::new(Line::from(Span::styled(format!("today  {}", format_hms(total)), Style::default().fg(theme::muted()))))
        .alignment(Alignment::Center), rows[2]);
    f.render_widget(Paragraph::new(Line::from(Span::styled(format!("sess   {}", format_hms(tracker.session_seconds)), Style::default().fg(theme::muted()))))
        .alignment(Alignment::Center), rows[3]);
}
