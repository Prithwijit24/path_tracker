use anyhow::{anyhow, bail, Result};
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime};
use duckdb::{params, Connection, OptionalExt};
use uuid::Uuid;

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
pub struct Task {
    pub id: String,
    pub title: String,
    pub notes: String,
    pub task_date: NaiveDate,
    pub status: String,
}

#[derive(Clone, Debug, Default)]
pub struct DashboardStats {
    pub total_seconds: i64,
    pub tasks_scheduled: i64,
    pub completed_scheduled: i64,
    pub completions_in_range: i64,
    pub streak_days: i64,
    pub overdue_count: i64,
    pub series: Vec<DayPoint>,
    pub category_stats: Vec<CategoryStat>,
    pub topic_progress: Vec<TopicProgress>,
    pub overdue: Vec<Task>,
    pub today_tasks: Vec<Task>,
}

#[derive(Clone, Debug)]
pub struct DayPoint { pub date: NaiveDate, pub seconds: i64, pub completed: i64 }
#[derive(Clone, Debug)]
pub struct CategoryStat { pub category: String, pub scheduled: i64, pub completed_scheduled: i64 }
#[derive(Clone, Debug)]
pub struct TopicProgress { pub category: String, pub title: String, pub scheduled: i64, pub completed_scheduled: i64 }

pub const CATEGORIES: [&str; 3] = ["theoretical", "technical", "soft_skills"];
pub fn category_label(cat: &str) -> &str {
    match cat { "theoretical" => "Theoretical", "technical" => "Technical", "soft_skills" => "Soft Skills", _ => cat }
}

fn now_str() -> String { Local::now().naive_local().format("%Y-%m-%d %H:%M:%S").to_string() }
fn today() -> NaiveDate { Local::now().date_naive() }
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
            (SELECT COUNT(*) FROM subtopics s WHERE s.topic_id=t.id),
            (SELECT COUNT(*) FROM tasks tk JOIN subtopics s2 ON s2.id=tk.subtopic_id WHERE s2.topic_id=t.id),
            (SELECT COUNT(*) FROM tasks tk JOIN subtopics s2 ON s2.id=tk.subtopic_id WHERE s2.topic_id=t.id AND tk.status='completed')
            FROM topics t";
        let mut out = Vec::new();
        if let Some(cat) = category {
            let mut stmt = self.con.prepare(&format!("{base} WHERE t.category=? ORDER BY t.created_at,t.title"))?;
            let rows = stmt.query_map([cat], |r| Ok(Topic{ id:r.get(0)?, category:r.get(1)?, title:r.get(2)?, description:r.get(3)?, subtopic_count:r.get(4)?, task_total:r.get(5)?, task_completed:r.get(6)? }))?;
            for r in rows { out.push(r?); }
        } else {
            let mut stmt = self.con.prepare(&format!("{base} ORDER BY t.created_at,t.title"))?;
            let rows = stmt.query_map([], |r| Ok(Topic{ id:r.get(0)?, category:r.get(1)?, title:r.get(2)?, description:r.get(3)?, subtopic_count:r.get(4)?, task_total:r.get(5)?, task_completed:r.get(6)? }))?;
            for r in rows { out.push(r?); }
        }
        Ok(out)
    }
    pub fn get_topic(&self, id: &str) -> Result<Option<Topic>> {
        let mut stmt = self.con.prepare("SELECT t.id,t.category,t.title,t.description,
            (SELECT COUNT(*) FROM subtopics s WHERE s.topic_id=t.id),
            (SELECT COUNT(*) FROM tasks tk JOIN subtopics s2 ON s2.id=tk.subtopic_id WHERE s2.topic_id=t.id),
            (SELECT COUNT(*) FROM tasks tk JOIN subtopics s2 ON s2.id=tk.subtopic_id WHERE s2.topic_id=t.id AND tk.status='completed')
            FROM topics t WHERE t.id=?")?;
        let row = stmt.query_row([id], |r| Ok(Topic{ id:r.get(0)?, category:r.get(1)?, title:r.get(2)?, description:r.get(3)?, subtopic_count:r.get(4)?, task_total:r.get(5)?, task_completed:r.get(6)? })).optional()?;
        Ok(row)
    }
    pub fn update_topic(&self, id: &str, title: &str, description: &str, category: &str) -> Result<()> {
        if !CATEGORIES.contains(&category) { bail!("Unknown category: {category}"); }
        self.con.execute("UPDATE topics SET title=?, description=?, category=?, updated_at=? WHERE id=?",
            params![clean_title(title)?, description.trim(), category, now_str(), id])?;
        Ok(())
    }
    pub fn topic_child_counts(&self, id: &str) -> Result<(i64,i64)> {
        let subs: i64 = self.con.query_row("SELECT COUNT(*) FROM subtopics WHERE topic_id=?", [id], |r| r.get(0))?;
        let tasks: i64 = self.con.query_row("SELECT COUNT(*) FROM tasks tk JOIN subtopics s ON s.id=tk.subtopic_id WHERE s.topic_id=?", [id], |r| r.get(0))?;
        Ok((subs,tasks))
    }
    pub fn delete_topic(&self, id: &str) -> Result<()> {
        // manual child-first (duckdb FK behavior)
        let mut stmt = self.con.prepare("SELECT id FROM subtopics WHERE topic_id=?")?;
        let sub_ids: Vec<String> = stmt.query_map([id], |r| r.get(0))?.collect::<std::result::Result<_,_>>()?;
        for sid in sub_ids { self.con.execute("DELETE FROM tasks WHERE subtopic_id=?", [&sid])?; }
        self.con.execute("DELETE FROM subtopics WHERE topic_id=?", [id])?;
        self.con.execute("DELETE FROM topics WHERE id=?", [id])?;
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
            (SELECT COUNT(*) FROM tasks tk WHERE tk.subtopic_id=s.id),
            (SELECT COUNT(*) FROM tasks tk WHERE tk.subtopic_id=s.id AND tk.status='completed')
            FROM subtopics s WHERE s.topic_id=? ORDER BY s.sort_order,s.created_at")?;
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
    fn map_task_row(r: &duckdb::Row<'_>) -> duckdb::Result<Task> {
        let date_s: String = r.get(4)?;
        Ok(Task {
            id:r.get(0)?, title:r.get(2)?, notes:r.get(3)?,
            task_date: NaiveDate::parse_from_str(&date_s, "%Y-%m-%d").unwrap_or_else(|_| Local::now().date_naive()),
            status:r.get(5)?,
        })
    }
    const TASK_SELECT: &'static str = "SELECT tk.id,tk.subtopic_id,tk.title,tk.notes,CAST(tk.task_date AS VARCHAR),tk.status,CAST(tk.completed_at AS VARCHAR),s.title,s.topic_id,t.title,t.category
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
    pub fn list_tasks(&self, subtopic_id: &str) -> Result<Vec<Task>> {
        let q = format!("{} WHERE tk.subtopic_id=? ORDER BY tk.task_date, tk.created_at", Self::TASK_SELECT);
        let mut stmt = self.con.prepare(&q)?;
        let rows = stmt.query_map([subtopic_id], Self::map_task_row)?;
        let mut out=Vec::new(); for r in rows { out.push(r?); } Ok(out)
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
        let now = Local::now().naive_local();
        self.con.execute("INSERT INTO usage_sessions VALUES (?,?,?,NULL,0)",
            params![id, now.date().format("%Y-%m-%d").to_string(), now.format("%Y-%m-%d %H:%M:%S").to_string()])?;
        Ok(id)
    }
    pub fn close_session(&self, session_id: &str) -> Result<()> {
        self.con.execute("UPDATE usage_sessions SET ended_at=? WHERE id=? AND ended_at IS NULL", params![now_str(), session_id])?;
        Ok(())
    }
    pub fn recover_orphan_sessions(&self) -> Result<i64> {
        let mut stmt = self.con.prepare("SELECT id, CAST(started_at AS VARCHAR), seconds FROM usage_sessions WHERE ended_at IS NULL")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_,String>(0)?, r.get::<_,String>(1)?, r.get::<_,i64>(2)?)))?;
        let mut n = 0i64;
        for row in rows {
            let (id, started_s, seconds) = row?;
            let started = parse_dt(&started_s).unwrap_or_else(|_| Local::now().naive_local());
            let end = started + Duration::seconds(seconds.max(0));
            self.con.execute("UPDATE usage_sessions SET ended_at=? WHERE id=? AND ended_at IS NULL", params![end.format("%Y-%m-%d %H:%M:%S").to_string(), id])?;
            n += 1;
        }
        Ok(n)
    }

    // ---------- dashboard ----------
    pub fn dashboard_stats(&self, start: NaiveDate, end: NaiveDate) -> Result<DashboardStats> {
        let today = today();
        let (s,e) = (start.format("%Y-%m-%d").to_string(), end.format("%Y-%m-%d").to_string());

        // ONE UNION ALL query for daily usage + daily completions across the whole range.
        let mut usage_by_day: std::collections::HashMap<String,i64> = std::collections::HashMap::new();
        let mut completions_by_day: std::collections::HashMap<String,i64> = std::collections::HashMap::new();
        {
            let mut stmt = self.con.prepare(
                "SELECT 'u' AS k, CAST(usage_date AS VARCHAR) AS d, total_seconds AS v                  FROM daily_usage WHERE usage_date BETWEEN CAST(? AS DATE) AND CAST(? AS DATE)                  UNION ALL                  SELECT 'c', CAST(CAST(completed_at AS DATE) AS VARCHAR), COUNT(*)                  FROM tasks WHERE completed_at IS NOT NULL                  AND CAST(completed_at AS DATE) BETWEEN CAST(? AS DATE) AND CAST(? AS DATE) GROUP BY 2")?;
            let rows = stmt.query_map(params![s,e,s,e], |r| Ok((r.get::<_,String>(0)?, r.get::<_,String>(1)?, r.get::<_,i64>(2)?)))?;
            for r in rows {
                let (k,d,v) = r?;
                if k == "u" { usage_by_day.insert(d,v); } else { completions_by_day.insert(d,v); }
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
                    COUNT(*) FILTER (WHERE completed_at IS NOT NULL AND CAST(completed_at AS DATE) BETWEEN CAST(? AS DATE) AND CAST(? AS DATE))
             FROM tasks WHERE task_date BETWEEN CAST(? AS DATE) AND CAST(? AS DATE)",
            params![s,e,s,e],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;

        // One grouped query for all categories instead of 3 per category.
        let mut by_cat: std::collections::HashMap<String,(i64,i64)> = std::collections::HashMap::new();
        {
            let mut stmt = self.con.prepare(
                "SELECT t.category, COUNT(tk.id), COUNT(tk.id) FILTER (WHERE tk.status='completed')
                 FROM topics t JOIN subtopics s ON s.topic_id=t.id
                 JOIN tasks tk ON tk.subtopic_id=s.id AND tk.task_date BETWEEN CAST(? AS DATE) AND CAST(? AS DATE)
                 GROUP BY t.category")?;
            let rows = stmt.query_map(params![s,e], |r| Ok((r.get::<_,String>(0)?, r.get::<_,i64>(1)?, r.get::<_,i64>(2)?)))?;
            for r in rows { let (c,n,done)=r?; by_cat.insert(c,(n,done)); }
        }
        let mut category_stats = Vec::new();
        for cat in CATEGORIES {
            let (scheduled, completed_scheduled) = by_cat.get(cat).copied().unwrap_or((0,0));
            category_stats.push(CategoryStat { category: cat.to_string(), scheduled, completed_scheduled });
        }

        let mut topic_progress = Vec::new();
        {
            let mut stmt = self.con.prepare("SELECT t.category,t.title,COUNT(tk.id),COUNT(tk.id) FILTER (WHERE tk.status='completed')
                FROM topics t JOIN subtopics s ON s.topic_id=t.id JOIN tasks tk ON tk.subtopic_id=s.id AND tk.task_date BETWEEN CAST(? AS DATE) AND CAST(? AS DATE)
                GROUP BY t.id,t.category,t.title ORDER BY t.title")?;
            let rows = stmt.query_map(params![s,e], |r| Ok(TopicProgress{ category:r.get(0)?, title:r.get(1)?, scheduled:r.get(2)?, completed_scheduled:r.get(3)? }))?;
            for r in rows { topic_progress.push(r?); }
        }

        // ONE query fetching today's tasks and overdue tasks together.
        let mut overdue = Vec::new();
        let mut today_tasks = Vec::new();
        {
            let td = today.format("%Y-%m-%d").to_string();
            let select_bucket = Self::TASK_SELECT.replace(
                " FROM tasks tk",
                ", CASE WHEN tk.task_date=CAST(? AS DATE) THEN 'today' ELSE 'overdue' END FROM tasks tk");
            let q = format!("{} WHERE tk.task_date=CAST(? AS DATE) OR (tk.status='pending' AND tk.task_date<CAST(? AS DATE)) ORDER BY tk.task_date, tk.created_at", select_bucket);
            let mut stmt = self.con.prepare(&q)?;
            let rows = stmt.query_map(params![td,td,td], |r| Ok((Self::map_task_row(r)?, r.get::<_,String>(11)?)))?;
            for r in rows {
                let (task, bucket) = r?;
                if bucket == "today" { today_tasks.push(task); } else { overdue.push(task); }
            }
            overdue.truncate(30);
        }

        // streak: consecutive days ending today/yesterday with any completion
        let mut stmt = self.con.prepare("SELECT DISTINCT CAST(CAST(completed_at AS DATE) AS VARCHAR) AS d FROM tasks WHERE completed_at IS NOT NULL ORDER BY d DESC LIMIT 400")?;
        let mut done_days: Vec<NaiveDate> = Vec::new();
        let rows = stmt.query_map([], |r| { let s:String=r.get(0)?; Ok(NaiveDate::parse_from_str(&s, "%Y-%m-%d").unwrap_or(today)) })?;
        for r in rows { done_days.push(r?); }
        let mut streak_days = 0i64;
        let mut cursor = if done_days.first().copied() == Some(today) { today } else { today - Duration::days(1) };
        for _ in 0..400 {
            if done_days.contains(&cursor) { streak_days += 1; cursor -= Duration::days(1); } else { break; }
        }

        Ok(DashboardStats { total_seconds, tasks_scheduled, completed_scheduled, completions_in_range, streak_days, overdue_count: overdue.len() as i64, series, category_stats, topic_progress, overdue, today_tasks })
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
