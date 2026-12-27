use chrono::{Local, NaiveDate, NaiveDateTime, Timelike};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct UsageTracker {
    pub paused: bool,
    last: NaiveDateTime,
    launch_day: NaiveDate,
    base_today: i64,          // DB value at launch for launch_day
    pending: BTreeMap<NaiveDate, i64>, // not-yet-flushed seconds by day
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
        if self.paused { self.last = now; return; }
        let mut delta = (now - self.last).num_seconds();
        if delta <= 0 { self.last = now; return; }
        let mut cursor = self.last;
        while delta > 0 {
            let next_midnight = (cursor.date() + chrono::Duration::days(1)).and_hms_opt(0,0,0).unwrap();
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
        let out: Vec<_> = self.pending.iter().map(|(d,s)| (*d,*s)).filter(|(_,s)| *s>0).collect();
        // after draining, move baseline forward so we don't double count
        let today = Local::now().date_naive();
        if let Some(secs) = self.pending.remove(&today) {
            if self.launch_day == today { self.base_today += secs; } 
            else { self.launch_day = today; self.base_today = secs; }
        } else if self.launch_day != today {
            self.launch_day = today;
            self.base_today = 0;
        }
        // non-today days were flushed fully
        self.pending.clear();
        // keep today's baseline only (already folded)
        // but if we flushed today's seconds, they are in DB now: base_today reflects it
        out
    }

    pub fn has_unflushed(&self) -> bool { self.pending.values().any(|s| *s > 0) }
}

pub fn format_hms(total: i64) -> String {
    let total = total.max(0);
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

pub fn render_analog_clock(total_seconds: i64) -> Vec<String> {
    let w = 21usize; let h = 11usize;
    let mut grid = vec![vec![' '; w]; h];
    let cx = (w as f64) / 2.0;
    let cy = (h as f64) / 2.0;
    let rx = 9.2f64; let ry = 4.6f64;
    for deg in (0..360).step_by(2) {
        let a = (deg as f64).to_radians();
        let x = (cx + rx * a.cos()).round() as isize;
        let y = (cy + ry * a.sin()).round() as isize;
        if x>=0 && y>=0 && (x as usize)<w && (y as usize)<h { grid[y as usize][x as usize] = '·'; }
    }
    for hour in 0..12 {
        let a = ((hour as f64) * 30.0 - 90.0).to_radians();
        let (x,y) = ((cx + rx*a.cos()).round() as isize, (cy + ry*a.sin()).round() as isize);
        if x>=0 && y>=0 && (x as usize)<w && (y as usize)<h {
            match hour { 0 => { if (x as usize)+1 < w { grid[y as usize][x as usize]='1'; grid[y as usize][x as usize+1]='2'; } },
                         3 => grid[y as usize][x as usize]='3',
                         6 => grid[y as usize][x as usize]='6',
                         9 => grid[y as usize][x as usize]='9',
                         _ => grid[y as usize][x as usize]='•' }
        }
    }
    let sec = (total_seconds % 60) as f64;
    let min = (((total_seconds / 60) % 60) as f64) + sec/60.0;
    let hour = (((total_seconds / 3600) % 12) as f64) + min/60.0;
    let hand = |fraction:f64,len_r:f64,ch:char,grid:&mut [Vec<char>]| {
        let a = (fraction * 360.0 - 90.0).to_radians();
        for i in 1..=24 { let t=(i as f64)/24.0*len_r; let x=(cx+rx*t*a.cos()).round() as isize; let y=(cy+ry*t*a.sin()).round() as isize; if x>=0&&y>=0&&(x as usize)<w&&(y as usize)<h { grid[y as usize][x as usize]=ch; } }
    };
    hand(hour/12.0, 0.45, '▪', &mut grid);
    hand(min/60.0, 0.72, '•', &mut grid);
    hand(sec/60.0, 0.90, '·', &mut grid);
    grid[cy as usize][cx as usize] = '◉';
    grid.into_iter().map(|row| row.into_iter().collect()).collect()
}
