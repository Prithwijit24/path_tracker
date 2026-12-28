use anyhow::{anyhow, bail, Result};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use crate::clock::{ist_now_naive, ist_today};

#[derive(Clone, Debug)]
pub struct Topic {
    pub id: String,
    pub category: String,
    pub title: String,
    pub description: String,
    pub subtopic_count: i64,
    pub task_total: i64,
    pub task_completed: i64,
}

#[derive(Clone, Debug)]
pub struct Subtopic {
    pub id: String,
    pub title: String,
    pub description: String,
    pub task_total: i64,
    pub task_completed: i64,
}

#[derive(Clone, Debug)]
pub struct Book {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug)]
pub struct Task {
    pub id: String,
    pub subtopic_id: String,
    pub title: String,
    pub notes: String,
    pub task_date: NaiveDate,
    pub status: String,
    pub topic_id: String,
    pub topic_title: String,
    pub subtopic_title: String,
    pub category: String,
}

#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct DashboardStats {
    pub total_seconds: i64,
    pub today_seconds: i64,
    pub tasks_scheduled: i64,
    pub completed_scheduled: i64,
    pub completions_in_range: i64,
    pub streak_days: i64,
    pub overdue_count: i64,
    pub series: Vec<DayPoint>,
    pub category_stats: Vec<CategoryStat>,
    pub overdue: Vec<Task>,
    pub today_tasks: Vec<Task>,
}

#[derive(Clone, Debug)]
pub struct DayPoint { pub date: NaiveDate, pub seconds: i64, pub completed: i64 }
#[derive(Clone, Debug, Default)]
pub struct CategoryStat {
    pub category: String,
    pub open_topics: i64,
    pub open_subtopics: i64,
    pub open_tasks: i64,
    pub overdue_open: i64,
}

pub const CATEGORIES: [&str; 3] = ["theoretical", "technical", "soft_skills"];
pub fn category_label(cat: &str) -> &str {
    match cat { "theoretical" => "Theoretical", "technical" => "Technical", "soft_skills" => "Soft Skills", _ => cat }
}

fn now_str() -> String { ist_now_naive().format("%Y-%m-%d %H:%M:%S").to_string() }
fn today() -> NaiveDate { ist_today() }
fn clean_title(s: &str) -> Result<String> {
    let t = s.trim().to_string();
    if t.is_empty() { bail!("Title cannot be empty."); }
    Ok(t)
}
fn parse_dt(s: &str) -> Result<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S"))
        .map_err(Into::into)
}

pub fn range_bounds(kind: &str, start: Option<NaiveDate>, end: Option<NaiveDate>, today: NaiveDate) -> Result<(NaiveDate, NaiveDate)> {
    match kind {
        "daily" => Ok((today, today)),
        "weekly" => Ok((today - Duration::days(6), today)),
        "monthly" => {
            let start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).ok_or_else(|| anyhow!("bad month"))?;
            let (ny, nm) = if today.month() == 12 { (today.year() + 1, 1) } else { (today.year(), today.month() + 1) };
            let end = NaiveDate::from_ymd_opt(ny, nm, 1).unwrap() - Duration::days(1);
            Ok((start, end))
        }
        "yearly" => Ok((NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap(), NaiveDate::from_ymd_opt(today.year(), 12, 31).unwrap())),
        "custom" => {
            let s = start.ok_or_else(|| anyhow!("Custom range needs a start date"))?;
            let e = end.ok_or_else(|| anyhow!("Custom range needs an end date"))?;
            if e < s { bail!("Custom range end date is before start date."); }
            Ok((s, e))
        }
        _ => bail!("Unknown range: {kind}"),
    }
}

pub struct Repo<'a> { pub con: &'a Connection }
impl<'a> Repo<'a> {
    pub fn new(con: &'a Connection) -> Self { Self { con } }

    // ---------- topics ----------
    pub fn create_topic(&self, category: &str, title: &str, description: &str) -> Result<String> {
        if !CATEGORIES.contains(&category) { bail!("Unknown category: {category}"); }
        let id = Uuid::new_v4().to_string();
        let now = now_str();
        self.con.execute(
            "INSERT INTO topics VALUES (?,?,?,?,?,?)",
            params![id, category, clean_title(title)?, description.trim(), now, now],
        )?;
        Ok(id)
    }
    pub fn list_topics(&self, category: Option<&str>) -> Result<Vec<Topic>> {
        let base = "SELECT t.id,t.category,t.title,t.description,
            COUNT(DISTINCT s.id),
            COUNT(tk.id),
            COUNT(tk.id) FILTER (WHERE tk.status='completed')
            FROM topics t
            LEFT JOIN subtopics s ON s.topic_id=t.id
            LEFT JOIN tasks tk ON tk.subtopic_id=s.id";
        let group = " GROUP BY t.id,t.category,t.title,t.description,t.created_at ORDER BY t.created_at,t.title";
        let mut out = Vec::new();
        if let Some(cat) = category {
            let mut stmt = self.con.prepare(&format!("{base} WHERE t.category=?{group}"))?;
            let rows = stmt.query_map([cat], |r| Ok(Topic{ id:r.get(0)?, category:r.get(1)?, title:r.get(2)?, description:r.get(3)?, subtopic_count:r.get(4)?, task_total:r.get(5)?, task_completed:r.get(6)? }))?;
            for r in rows { out.push(r?); }
        } else {
            let mut stmt = self.con.prepare(&format!("{base}{group}"))?;
            let rows = stmt.query_map([], |r| Ok(Topic{ id:r.get(0)?, category:r.get(1)?, title:r.get(2)?, description:r.get(3)?, subtopic_count:r.get(4)?, task_total:r.get(5)?, task_completed:r.get(6)? }))?;
            for r in rows { out.push(r?); }
        }
        Ok(out)
    }
    pub fn get_topic(&self, id: &str) -> Result<Option<Topic>> {
        let mut stmt = self.con.prepare("SELECT t.id,t.category,t.title,t.description,
            COUNT(DISTINCT s.id),
            COUNT(tk.id),
            COUNT(tk.id) FILTER (WHERE tk.status='completed')
            FROM topics t
            LEFT JOIN subtopics s ON s.topic_id=t.id
            LEFT JOIN tasks tk ON tk.subtopic_id=s.id
            WHERE t.id=?
            GROUP BY t.id,t.category,t.title,t.description")?;
        let row = stmt.query_row([id], |r| Ok(Topic{ id:r.get(0)?, category:r.get(1)?, title:r.get(2)?, description:r.get(3)?, subtopic_count:r.get(4)?, task_total:r.get(5)?, task_completed:r.get(6)? })).optional()?;
        Ok(row)
    }
    pub fn update_topic(&self, id: &str, title: &str, description: &str, category: &str) -> Result<()> {
        if !CATEGORIES.contains(&category) { bail!("Unknown category: {category}"); }
        self.con.execute("UPDATE topics SET title=?, description=?, category=?, updated_at=? WHERE id=?",
            params![clean_title(title)?, description.trim(), category, now_str(), id])?;
        Ok(())
    }
    pub fn delete_topic(&self, id: &str) -> Result<()> {
        // manual child-first delete
        let mut stmt = self.con.prepare("SELECT id FROM subtopics WHERE topic_id=?")?;
        let sub_ids: Vec<String> = stmt.query_map([id], |r| r.get(0))?.collect::<std::result::Result<_,_>>()?;
        for sid in sub_ids { self.con.execute("DELETE FROM tasks WHERE subtopic_id=?", [&sid])?; }
        self.con.execute("DELETE FROM subtopics WHERE topic_id=?", [id])?;
        self.con.execute("DELETE FROM topics WHERE id=?", [id])?;
        Ok(())
    }

    // ---------- books ----------
    pub fn create_book(&self, title: &str) -> Result<String> {
        let id = Uuid::new_v4().to_string();
        self.con.execute("INSERT INTO books VALUES (?,?,?)",
            params![id, clean_title(title)?, now_str()])?;
        Ok(id)
    }
    pub fn list_books(&self) -> Result<Vec<Book>> {
        let mut stmt = self.con.prepare("SELECT id, title FROM books ORDER BY created_at, title")?;
        let rows = stmt.query_map([], |r| Ok(Book { id: r.get(0)?, title: r.get(1)? }))?;
        let mut out = Vec::new();
        for r in rows { out.push(r?); }
        Ok(out)
    }
    pub fn update_book(&self, id: &str, title: &str) -> Result<()> {
        self.con.execute("UPDATE books SET title=? WHERE id=?", params![clean_title(title)?, id])?;
        Ok(())
    }
    pub fn delete_book(&self, id: &str) -> Result<()> {
        self.con.execute("DELETE FROM books WHERE id=?", [id])?;
        Ok(())
    }

    // ---------- subtopics ----------
    pub fn create_subtopic(&self, topic_id: &str, title: &str, description: &str) -> Result<String> {
        if self.get_topic(topic_id)?.is_none() { bail!("Topic not found."); }
        let id = Uuid::new_v4().to_string();
        let now = now_str();
        let order: i64 = self.con.query_row("SELECT COALESCE(MAX(sort_order),-1)+1 FROM subtopics WHERE topic_id=?", [topic_id], |r| r.get(0))?;
        self.con.execute("INSERT INTO subtopics VALUES (?,?,?,?,?,?,?)",
            params![id, topic_id, clean_title(title)?, description.trim(), order, now, now])?;
        Ok(id)
    }
    pub fn list_subtopics(&self, topic_id: &str) -> Result<Vec<Subtopic>> {
        let mut stmt = self.con.prepare("SELECT s.id,s.topic_id,s.title,s.description,s.sort_order,
            COUNT(tk.id),
            COUNT(tk.id) FILTER (WHERE tk.status='completed')
            FROM subtopics s
            LEFT JOIN tasks tk ON tk.subtopic_id=s.id
            WHERE s.topic_id=?
            GROUP BY s.id,s.topic_id,s.title,s.description,s.sort_order,s.created_at
            ORDER BY s.sort_order,s.created_at")?;
        let rows = stmt.query_map([topic_id], |r| Ok(Subtopic{ id:r.get(0)?, title:r.get(2)?, description:r.get(3)?, task_total:r.get(5)?, task_completed:r.get(6)? }))?;
        let mut out = Vec::new(); for r in rows { out.push(r?); } Ok(out)
    }
    pub fn update_subtopic(&self, id: &str, title: &str, description: &str) -> Result<()> {
        self.con.execute("UPDATE subtopics SET title=?, description=?, updated_at=? WHERE id=?",
            params![clean_title(title)?, description.trim(), now_str(), id])?;
        Ok(())
    }
    pub fn delete_subtopic(&self, id: &str) -> Result<()> {
        self.con.execute("DELETE FROM tasks WHERE subtopic_id=?", [id])?;
        self.con.execute("DELETE FROM subtopics WHERE id=?", [id])?;
        Ok(())
    }

    // ---------- tasks ----------
    fn map_task_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
        let date_s: String = r.get(4)?;
        Ok(Task {
            id:r.get(0)?, subtopic_id:r.get(1)?, title:r.get(2)?, notes:r.get(3)?,
            task_date: NaiveDate::parse_from_str(&date_s, "%Y-%m-%d").unwrap_or_else(|_| ist_today()),
            status:r.get(5)?,
            subtopic_title:r.get(7)?, topic_id:r.get(8)?, topic_title:r.get(9)?, category:r.get(10)?,
        })
    }
    const TASK_SELECT: &'static str = "SELECT tk.id,tk.subtopic_id,tk.title,tk.notes,tk.task_date,tk.status,tk.completed_at,s.title,s.topic_id,t.title,t.category
        FROM tasks tk JOIN subtopics s ON s.id=tk.subtopic_id JOIN topics t ON t.id=s.topic_id";

    pub fn create_task(&self, subtopic_id: &str, title: &str, task_date: NaiveDate, notes: &str) -> Result<String> {
        let exists: i64 = self.con.query_row("SELECT COUNT(*) FROM subtopics WHERE id=?", [subtopic_id], |r| r.get(0))?;
        if exists == 0 { bail!("Subtopic not found."); }
        let id = Uuid::new_v4().to_string();
        let now = now_str();
        self.con.execute("INSERT INTO tasks VALUES (?,?,?,?,?, 'pending', NULL, ?, ?)",
            params![id, subtopic_id, clean_title(title)?, notes.trim(), task_date.format("%Y-%m-%d").to_string(), now, now])?;
        Ok(id)
    }
    /// Fetch every task for a topic in one query, keyed by subtopic id (avoids N+1 on Detail).
    pub fn list_tasks_for_topic(&self, topic_id: &str) -> Result<Vec<(String, Task)>> {
        let q = format!("{} WHERE s.topic_id=? ORDER BY tk.task_date, tk.created_at", Self::TASK_SELECT);
        let mut stmt = self.con.prepare(&q)?;
        let rows = stmt.query_map([topic_id], |r| Ok((r.get::<_, String>(1)?, Self::map_task_row(r)?)))?;
        let mut out = Vec::new();
        for r in rows { out.push(r?); }
        Ok(out)
    }
    pub fn update_task(&self, id: &str, title: &str, task_date: NaiveDate, notes: &str) -> Result<()> {
        self.con.execute("UPDATE tasks SET title=?, task_date=?, notes=?, updated_at=? WHERE id=?",
            params![clean_title(title)?, task_date.format("%Y-%m-%d").to_string(), notes.trim(), now_str(), id])?;
        Ok(())
    }
    pub fn set_task_completed(&self, id: &str, completed: bool) -> Result<()> {
        if completed {
            self.con.execute("UPDATE tasks SET status='completed', completed_at=?, updated_at=? WHERE id=?", params![now_str(), now_str(), id])?;
        } else {
            self.con.execute("UPDATE tasks SET status='pending', completed_at=NULL, updated_at=? WHERE id=?", params![now_str(), id])?;
        }
        Ok(())
    }
    pub fn delete_task(&self, id: &str) -> Result<()> { self.con.execute("DELETE FROM tasks WHERE id=?", [id])?; Ok(()) }

    // ---------- usage ----------
    pub fn add_usage(&self, day: NaiveDate, seconds: i64) -> Result<()> {
        if seconds < 0 { bail!("seconds cannot be negative"); }
        if seconds == 0 { return Ok(()); }
        self.con.execute(
            "INSERT INTO daily_usage VALUES (?,?,?) ON CONFLICT (usage_date) DO UPDATE SET total_seconds = daily_usage.total_seconds + excluded.total_seconds, updated_at=excluded.updated_at",
            params![day.format("%Y-%m-%d").to_string(), seconds, now_str()],
        )?;
        Ok(())
    }
    pub fn get_usage(&self, day: NaiveDate) -> Result<i64> {
        let v: Option<i64> = self.con.query_row("SELECT total_seconds FROM daily_usage WHERE usage_date=?", [day.format("%Y-%m-%d").to_string()], |r| r.get(0)).optional()?;
        Ok(v.unwrap_or(0))
    }
    pub fn start_session(&self) -> Result<String> {
        let id = Uuid::new_v4().to_string();
        let now = ist_now_naive();
        self.con.execute("INSERT INTO usage_sessions VALUES (?,?,?,NULL,0)",
            params![id, now.date().format("%Y-%m-%d").to_string(), now.format("%Y-%m-%d %H:%M:%S").to_string()])?;
        Ok(id)
    }
    pub fn close_session(&self, session_id: &str) -> Result<()> {
        self.con.execute("UPDATE usage_sessions SET ended_at=? WHERE id=? AND ended_at IS NULL", params![now_str(), session_id])?;
        Ok(())
    }
    pub fn recover_orphan_sessions(&self) -> Result<i64> {
        let mut stmt = self.con.prepare("SELECT id, started_at, seconds FROM usage_sessions WHERE ended_at IS NULL")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_,String>(0)?, r.get::<_,String>(1)?, r.get::<_,i64>(2)?)))?;
        let mut n = 0i64;
        for row in rows {
            let (id, started_s, seconds) = row?;
            let started = parse_dt(&started_s).unwrap_or_else(|_| ist_now_naive());
            let end = started + Duration::seconds(seconds.max(0));
            self.con.execute("UPDATE usage_sessions SET ended_at=? WHERE id=? AND ended_at IS NULL", params![end.format("%Y-%m-%d %H:%M:%S").to_string(), id])?;
            n += 1;
        }
        Ok(n)
    }

    // ---------- dashboard ----------
    pub fn dashboard_stats(&self, start: NaiveDate, end: NaiveDate) -> Result<DashboardStats> {
        let today = today();
        let td = today.format("%Y-%m-%d").to_string();
        let (s,e) = (start.format("%Y-%m-%d").to_string(), end.format("%Y-%m-%d").to_string());

        // ONE UNION ALL query for daily usage + daily completions across the whole range,
        // plus today's usage even when today is outside a custom range.
        let mut usage_by_day: std::collections::HashMap<String,i64> = std::collections::HashMap::new();
        let mut completions_by_day: std::collections::HashMap<String,i64> = std::collections::HashMap::new();
        let mut today_seconds = 0i64;
        {
            let mut stmt = self.con.prepare(
                "SELECT 'u' AS k, usage_date AS d, total_seconds AS v                  FROM daily_usage WHERE (usage_date BETWEEN ? AND ? OR usage_date = ?)                  UNION ALL                  SELECT 'c', substr(completed_at, 1, 10), COUNT(*)                  FROM tasks WHERE completed_at IS NOT NULL                  AND substr(completed_at, 1, 10) BETWEEN ? AND ? GROUP BY 2")?;
            let rows = stmt.query_map(params![s,e,td,s,e], |r| Ok((r.get::<_,String>(0)?, r.get::<_,String>(1)?, r.get::<_,i64>(2)?)))?;
            for r in rows {
                let (k,d,v) = r?;
                if k == "u" {
                    if d == td { today_seconds = v; }
                    usage_by_day.insert(d,v);
                } else { completions_by_day.insert(d,v); }
            }
        }
        let mut series = Vec::new();
        let mut d = start;
        while d <= end {
            let ds = d.format("%Y-%m-%d").to_string();
            series.push(DayPoint {
                date: d,
                seconds: usage_by_day.get(&ds).copied().unwrap_or(0),
                completed: completions_by_day.get(&ds).copied().unwrap_or(0),
            });
            d += Duration::days(1);
        }
        let total_seconds = series.iter().map(|p| p.seconds).sum();

        let (tasks_scheduled, completed_scheduled, completions_in_range): (i64,i64,i64) = self.con.query_row(
            "SELECT COUNT(*), COUNT(*) FILTER (WHERE status='completed'),
                    COUNT(*) FILTER (WHERE completed_at IS NOT NULL AND substr(completed_at, 1, 10) BETWEEN ? AND ?)
             FROM tasks WHERE task_date BETWEEN ? AND ?",
            params![s,e,s,e],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;

        // One grouped query for all per-category open-state KPIs: open topics,
        // subtopics and tasks are current-board snapshots (no range filter), and
        // overdue counts pending tasks dated before today.
        let mut by_cat: std::collections::HashMap<String, CategoryStat> = std::collections::HashMap::new();
        {
            let mut stmt = self.con.prepare(
                "SELECT t.category,
                        COUNT(DISTINCT t.id) FILTER (WHERE tk.status <> 'completed'),
                        COUNT(DISTINCT s.id) FILTER (WHERE tk.status <> 'completed'),
                        COUNT(*) FILTER (WHERE tk.status <> 'completed'),
                        COUNT(*) FILTER (WHERE tk.status <> 'completed' AND tk.task_date < ?)
                 FROM topics t
                 LEFT JOIN subtopics s ON s.topic_id=t.id
                 LEFT JOIN tasks tk ON tk.subtopic_id=s.id
                 GROUP BY t.category")?;
            let rows = stmt.query_map([&td], |r| Ok(CategoryStat {
                category: r.get(0)?,
                open_topics: r.get(1)?,
                open_subtopics: r.get(2)?,
                open_tasks: r.get(3)?,
                overdue_open: r.get(4)?,
            }))?;
            for r in rows { let stat = r?; by_cat.insert(stat.category.clone(), stat); }
        }
        let mut category_stats = Vec::new();
        for cat in CATEGORIES {
            let mut stat = by_cat.remove(cat).unwrap_or_default();
            stat.category = cat.to_string();
            category_stats.push(stat);
        }

        // ONE query fetching today's tasks and overdue tasks together.
        let mut overdue = Vec::new();
        let mut today_tasks = Vec::new();
        {
            let select_bucket = Self::TASK_SELECT.replace(
                " FROM tasks tk",
                ", CASE WHEN tk.task_date=? THEN 'today' ELSE 'overdue' END FROM tasks tk");
            let q = format!("{} WHERE tk.task_date=? OR (tk.status='pending' AND tk.task_date<?) ORDER BY tk.task_date, tk.created_at", select_bucket);
            let mut stmt = self.con.prepare(&q)?;
            let rows = stmt.query_map(params![td,td,td], |r| Ok((Self::map_task_row(r)?, r.get::<_,String>(11)?)))?;
            for r in rows {
                let (task, bucket) = r?;
                if bucket == "today" { today_tasks.push(task); } else { overdue.push(task); }
            }
        }

        // streak: consecutive days ending today/yesterday with any completion
        let mut stmt = self.con.prepare("SELECT DISTINCT substr(completed_at, 1, 10) AS d FROM tasks WHERE completed_at IS NOT NULL ORDER BY d DESC LIMIT 400")?;
        let mut done_days: Vec<NaiveDate> = Vec::new();
        let rows = stmt.query_map([], |r| { let s:String=r.get(0)?; Ok(NaiveDate::parse_from_str(&s, "%Y-%m-%d").unwrap_or(today)) })?;
        for r in rows { done_days.push(r?); }
        let mut streak_days = 0i64;
        let mut cursor = if done_days.first().copied() == Some(today) { today } else { today - Duration::days(1) };
        for _ in 0..400 {
            if done_days.contains(&cursor) { streak_days += 1; cursor -= Duration::days(1); } else { break; }
        }

        Ok(DashboardStats { total_seconds, today_seconds, tasks_scheduled, completed_scheduled, completions_in_range, streak_days, overdue_count: overdue.len() as i64, series, category_stats, overdue, today_tasks })
    }
}

/// Downsample a daily series into at most `max_buckets` labelled bars.
pub fn bucket_series(series: &[DayPoint], max_buckets: usize) -> Vec<(String, i64)> {
    if series.is_empty() { return Vec::new(); }
    if series.len() <= max_buckets {
        return series.iter().map(|p| (p.date.format("%d %b").to_string(), p.seconds)).collect();
    }
    let chunk = (series.len() + max_buckets - 1) / max_buckets;
    series.chunks(chunk).map(|c| {
        let label = if c.len() >= 28 { c[0].date.format("%b %Y").to_string() } else { c[0].date.format("%d %b").to_string() };
        (label, c.iter().map(|p| p.seconds).sum())
    }).collect()
}

pub fn bucket_completions(series: &[DayPoint], max_buckets: usize) -> Vec<(String, i64)> {
    if series.is_empty() { return Vec::new(); }
    if series.len() <= max_buckets {
        return series.iter().map(|p| (p.date.format("%d %b").to_string(), p.completed)).collect();
    }
    let chunk = (series.len() + max_buckets - 1) / max_buckets;
    series.chunks(chunk).map(|c| {
        let label = if c.len() >= 28 { c[0].date.format("%b %Y").to_string() } else { c[0].date.format("%d %b").to_string() };
        (label, c.iter().map(|p| p.completed).sum())
    }).collect()
}
