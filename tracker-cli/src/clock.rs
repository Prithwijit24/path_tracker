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

    pub fn tick(&mut self, now: NaiveDateTime) {
        if self.paused {
            self.last = now;
            return;
        }
        let mut delta = (now - self.last).num_seconds();
        if delta <= 0 {
            self.last = now;
            return;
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

/// Draw a round analog clock with 12 hour ticks + distinct hands using
/// ratatui's half-block Canvas, plus digital readout and session stats.
/// `area` should be at least 11 rows tall; nothing is clipped.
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
        .constraints([Constraint::Min(5), Constraint::Length(1), Constraint::Length(1), Constraint::Length(1)])
        .split(inner);

    if rows[0].height >= 3 && rows[0].width >= 8 {
        let w = rows[0].width as f64;
        let h = (rows[0].height * 2) as f64; // half-block vertical resolution
        let cx = (w - 1.0) / 2.0;
        let cy = (h - 1.0) / 2.0;
        let r = ((w.min(h) - 1.0) / 2.0).max(2.0);

        let canvas = Canvas::default()
            .background_color(theme::panel())
            .marker(symbols::Marker::Braille)
            .x_bounds([0.0, w - 1.0])
            .y_bounds([0.0, h - 1.0])
            .paint(move |ctx| {
                let pt = |deg: f64, frac: f64| {
                    let a = (deg - 90.0).to_radians();
                    // Canvas y grows upward; negate sin so 12 o'clock is at the top.
                    (cx + r * frac * a.cos(), cy - r * frac * a.sin())
                };
                // dial ring + hour ticks
                let mut prev = pt(0.0, 1.0);
                for deg in 3..=360 {
                    let next = pt(deg as f64, 1.0);
                    ctx.draw(&ratatui::widgets::canvas::Line {
                        x1: prev.0, y1: prev.1, x2: next.0, y2: next.1,
                        color: theme::border(),
                    });
                    prev = next;
                }
                for hour in 0..12 {
                    let (x1, y1) = pt((hour * 30) as f64, if hour % 3 == 0 { 0.72 } else { 0.82 });
                    let (x2, y2) = pt((hour * 30) as f64, 1.0);
                    ctx.draw(&ratatui::widgets::canvas::Line {
                        x1, y1, x2, y2, color: if hour % 3 == 0 { theme::accent() } else { theme::muted() },
                    });
                }
                let sec = (total % 60) as f64;
                let min = ((total / 60) % 60) as f64 + sec / 60.0;
                let hour = ((total / 3600) % 12) as f64 + min / 60.0;
                let mut hand = |deg: f64, frac: f64, color: Color| {
                    let (x2, y2) = pt(deg, frac);
                    ctx.draw(&ratatui::widgets::canvas::Line { x1: cx, y1: cy, x2, y2, color });
                };
                hand(hour * 30.0, 0.48, theme::text());                 // hour: white
                hand(min * 6.0, 0.74, theme::accent());                 // minute: blue
                hand(sec * 6.0, 0.92, theme::good());                   // second: green
                ctx.draw(&ratatui::widgets::canvas::Points {
                    coords: &[(cx, cy)],
                    color: theme::good(),
                });
            });
        f.render_widget(canvas, rows[0]);
    }

    let state = if tracker.paused { "PAUSED" } else { "running" };
    let digital = Paragraph::new(Line::from(vec![
        Span::styled(format!("{} ", format_hms(total)), Style::default().fg(theme::text()).add_modifier(Modifier::BOLD)),
        Span::styled(state, Style::default().fg(if tracker.paused { theme::warn() } else { theme::good() })),
    ])).alignment(Alignment::Center);
    f.render_widget(digital, rows[1]);

    let sub = Paragraph::new(Line::from(Span::styled(format!("today  {}", format_hms(total)), Style::default().fg(theme::muted()))))
        .alignment(Alignment::Center);
    f.render_widget(sub, rows[2]);
    f.render_widget(Paragraph::new(Span::styled(format!("sess   {}", format_hms(tracker.session_seconds)), Style::default().fg(theme::muted())))
        .alignment(Alignment::Center), rows[3]);
}
