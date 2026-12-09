"""All SQL: topics/subtopics/tasks CRUD, daily usage, dashboard aggregates.

Returns plain dicts. Deletes remove children manually in one transaction
(this DuckDB build rejects ON DELETE CASCADE, verified 2026-12-09).
"""

import calendar
import datetime as dt
import uuid

CATEGORIES = ("theoretical", "technical", "soft_skills")
CATEGORY_LABELS = {
    "theoretical": "Theoretical",
    "technical": "Technical",
    "soft_skills": "Soft Skills",
}


def _now():
    return dt.datetime.now()


def _as_date(value):
    if isinstance(value, dt.datetime):
        return value.date()
    if isinstance(value, dt.date):
        return value
    return dt.date.fromisoformat(str(value))


def _clean_title(title):
    title = (title or "").strip()
    if not title:
        raise ValueError("Title cannot be empty.")
    return title


def range_bounds(kind, start=None, end=None, today=None):
    """(start, end) inclusive dates for a dashboard range toggle."""
    today = _as_date(today) if today else dt.date.today()
    if kind == "daily":
        return today, today
    if kind == "weekly":
        return today - dt.timedelta(days=6), today
    if kind == "monthly":
        last = calendar.monthrange(today.year, today.month)[1]
        return today.replace(day=1), today.replace(day=last)
    if kind == "yearly":
        return today.replace(month=1, day=1), today.replace(month=12, day=31)
    if kind == "custom":
        if start is None or end is None:
            raise ValueError("Custom range needs both a start and an end date.")
        start, end = _as_date(start), _as_date(end)
        if end < start:
            raise ValueError("Custom range end date is before its start date.")
        return start, end
    raise ValueError(f"Unknown range: {kind!r}")


class Repository:
    def __init__(self, db):
        self.db = db

    @property
    def con(self):
        return self.db.con

    # -- helpers -------------------------------------------------------------
    def _rows(self, sql, params=()):
        cur = self.con.execute(sql, list(params))
        cols = [d[0] for d in cur.description]
        return [dict(zip(cols, r)) for r in cur.fetchall()]

    def _row(self, sql, params=()):
        rows = self._rows(sql, params)
        return rows[0] if rows else None

    def _delete_in_order(self, statements):
        """Delete child rows before parents, one autocommit statement at a time.

        A single explicit transaction cannot be used here: DuckDB checks FK
        constraints against the pre-transaction snapshot, so deleting the
        child rows first inside BEGIN still violates the FK (verified).
        Ordered child-first autocommit deletes avoid that; a mid-sequence
        failure leaves parents intact and deletable again.
        """
        for sql, params in statements:
            self.con.execute(sql, params)

    # -- topics ----------------------------------------------------------------
    _TOPIC_SELECT = """
        SELECT t.*, 
               (SELECT COUNT(*) FROM subtopics s WHERE s.topic_id=t.id) AS subtopic_count,
               (SELECT COUNT(*) FROM tasks tk JOIN subtopics s2 ON s2.id=tk.subtopic_id
                 WHERE s2.topic_id=t.id) AS task_total,
               (SELECT COUNT(*) FROM tasks tk JOIN subtopics s2 ON s2.id=tk.subtopic_id
                 WHERE s2.topic_id=t.id AND tk.status='completed') AS task_completed
        FROM topics t
    """

    def create_topic(self, category, title, description=""):
        if category not in CATEGORIES:
            raise ValueError(f"Unknown category: {category!r}")
        tid = str(uuid.uuid4())
        now = _now()
        self.con.execute(
            "INSERT INTO topics VALUES (?,?,?,?,?,?)",
            [tid, category, _clean_title(title), description or "", now, now],
        )
        return tid

    def list_topics(self, category=None):
        sql = self._TOPIC_SELECT
        params = []
        if category is not None:
            sql += " WHERE t.category=?"
            params.append(category)
        sql += " ORDER BY t.created_at, t.title"
        return self._rows(sql, params)

    def get_topic(self, topic_id):
        return self._row(self._TOPIC_SELECT + " WHERE t.id=?", [topic_id])

    def update_topic(self, topic_id, title, description="", category=None):
        if category is not None and category not in CATEGORIES:
            raise ValueError(f"Unknown category: {category!r}")
        if category is None:
            row = self.get_topic(topic_id)
            if row is None:
                raise ValueError("Topic not found.")
            category = row["category"]
        self.con.execute(
            "UPDATE topics SET title=?, description=?, category=?, updated_at=? WHERE id=?",
            [_clean_title(title), description or "", category, _now(), topic_id],
        )

    def topic_child_counts(self, topic_id):
        subs = self._row(
            "SELECT COUNT(*) AS n FROM subtopics WHERE topic_id=?", [topic_id]
        )["n"]
        tasks = self._row(
            "SELECT COUNT(*) AS n FROM tasks tk JOIN subtopics s ON s.id=tk.subtopic_id "
            "WHERE s.topic_id=?",
            [topic_id],
        )["n"]
        return {"subtopics": subs, "tasks": tasks}

    def delete_topic(self, topic_id):
        self._delete_in_order([
            ("DELETE FROM tasks WHERE subtopic_id IN "
             "(SELECT id FROM subtopics WHERE topic_id=?)", [topic_id]),
            ("DELETE FROM subtopics WHERE topic_id=?", [topic_id]),
            ("DELETE FROM topics WHERE id=?", [topic_id]),
        ])

    # -- subtopics ---------------------------------------------------------------
    _SUBTOPIC_SELECT = """
        SELECT s.*,
               (SELECT COUNT(*) FROM tasks tk WHERE tk.subtopic_id=s.id) AS task_total,
               (SELECT COUNT(*) FROM tasks tk WHERE tk.subtopic_id=s.id
                 AND tk.status='completed') AS task_completed
        FROM subtopics s
    """

    def create_subtopic(self, topic_id, title, description=""):
        if self.get_topic(topic_id) is None:
            raise ValueError("Topic not found.")
        sid = str(uuid.uuid4())
        now = _now()
        order = self._row(
            "SELECT COALESCE(MAX(sort_order),-1)+1 AS n FROM subtopics WHERE topic_id=?",
            [topic_id],
        )["n"]
        self.con.execute(
            "INSERT INTO subtopics VALUES (?,?,?,?,?,?,?)",
            [sid, topic_id, _clean_title(title), description or "", order, now, now],
        )
        return sid

    def list_subtopics(self, topic_id):
        return self._rows(
            self._SUBTOPIC_SELECT + " WHERE s.topic_id=? ORDER BY s.sort_order, s.created_at",
            [topic_id],
        )

    def get_subtopic(self, subtopic_id):
        return self._row(self._SUBTOPIC_SELECT + " WHERE s.id=?", [subtopic_id])

    def update_subtopic(self, subtopic_id, title, description=""):
        self.con.execute(
            "UPDATE subtopics SET title=?, description=?, updated_at=? WHERE id=?",
            [_clean_title(title), description or "", _now(), subtopic_id],
        )

    def delete_subtopic(self, subtopic_id):
        self._delete_in_order([
            ("DELETE FROM tasks WHERE subtopic_id=?", [subtopic_id]),
            ("DELETE FROM subtopics WHERE id=?", [subtopic_id]),
        ])

    # -- tasks ---------------------------------------------------------------------
    _TASK_SELECT = """
        SELECT tk.*, s.title AS subtopic_title, s.topic_id AS topic_id,
               t.title AS topic_title, t.category AS category
        FROM tasks tk
        JOIN subtopics s ON s.id=tk.subtopic_id
        JOIN topics t ON t.id=s.topic_id
    """

    def create_task(self, subtopic_id, title, task_date, notes=""):
        if self.get_subtopic(subtopic_id) is None:
            raise ValueError("Subtopic not found.")
        tid = str(uuid.uuid4())
        now = _now()
        self.con.execute(
            "INSERT INTO tasks VALUES (?,?,?,?,?, 'pending', NULL, ?, ?)",
            [tid, subtopic_id, _clean_title(title), notes or "",
             _as_date(task_date), now, now],
        )
        return tid

    def list_tasks(self, subtopic_id=None):
        sql, params = self._TASK_SELECT, []
        if subtopic_id is not None:
            sql += " WHERE tk.subtopic_id=?"
            params.append(subtopic_id)
        sql += " ORDER BY tk.task_date, tk.created_at"
        return self._rows(sql, params)

    def get_task(self, task_id):
        return self._row(self._TASK_SELECT + " WHERE tk.id=?", [task_id])

    def update_task(self, task_id, title, task_date, notes=""):
        self.con.execute(
            "UPDATE tasks SET title=?, task_date=?, notes=?, updated_at=? WHERE id=?",
            [_clean_title(title), _as_date(task_date), notes or "", _now(), task_id],
        )

    def set_task_completed(self, task_id, completed, when=None):
        if completed:
            self.con.execute(
                "UPDATE tasks SET status='completed', completed_at=?, updated_at=? WHERE id=?",
                [when or _now(), _now(), task_id],
            )
        else:
            self.con.execute(
                "UPDATE tasks SET status='pending', completed_at=NULL, updated_at=? WHERE id=?",
                [_now(), task_id],
            )

    def delete_task(self, task_id):
        self.con.execute("DELETE FROM tasks WHERE id=?", [task_id])

    # -- usage / clock persistence ---------------------------------------------------
    def add_usage(self, day, seconds):
        if seconds < 0:
            raise ValueError("seconds cannot be negative")
        if seconds == 0:
            return
        day = _as_date(day)
        self.con.execute(
            "INSERT INTO daily_usage VALUES (?,?,?) "
            "ON CONFLICT (usage_date) DO UPDATE SET "
            "total_seconds = daily_usage.total_seconds + excluded.total_seconds, "
            "updated_at = excluded.updated_at",
            [day, int(seconds), _now()],
        )

    def get_usage(self, day):
        row = self._row(
            "SELECT total_seconds FROM daily_usage WHERE usage_date=?", [_as_date(day)]
        )
        return int(row["total_seconds"]) if row else 0

    def usage_between(self, start, end):
        rows = self._rows(
            "SELECT usage_date, total_seconds FROM daily_usage "
            "WHERE usage_date BETWEEN ? AND ?",
            [_as_date(start), _as_date(end)],
        )
        return {r["usage_date"]: int(r["total_seconds"]) for r in rows}

    def start_session(self, started_at=None):
        sid = str(uuid.uuid4())
        started_at = started_at or _now()
        self.con.execute(
            "INSERT INTO usage_sessions VALUES (?,?,?,NULL,0)",
            [sid, _as_date(started_at), started_at],
        )
        return sid

    def heartbeat_session(self, session_id, add_seconds):
        if add_seconds:
            self.con.execute(
                "UPDATE usage_sessions SET seconds=seconds+? WHERE id=? AND ended_at IS NULL",
                [int(add_seconds), session_id],
            )

    def close_session(self, session_id, ended_at=None):
        self.con.execute(
            "UPDATE usage_sessions SET ended_at=? WHERE id=? AND ended_at IS NULL",
            [ended_at or _now(), session_id],
        )

    def recover_orphan_sessions(self):
        """Close sessions left open by a crash; their seconds are already in
        daily_usage (heartbeat flush), so this only stamps an end time."""
        orphans = self._rows(
            "SELECT id, started_at, seconds FROM usage_sessions WHERE ended_at IS NULL"
        )
        for s in orphans:
            end = s["started_at"] + dt.timedelta(seconds=int(s["seconds"] or 0))
            self.close_session(s["id"], ended_at=end)
        return len(orphans)

    # -- dashboard aggregates ---------------------------------------------------------
    def dashboard_stats(self, start, end, today=None):
        start, end = _as_date(start), _as_date(end)
        today = _as_date(today) if today else dt.date.today()

        usage = self.usage_between(start, end)
        scheduled = self._row(
            "SELECT COUNT(*) AS n FROM tasks WHERE task_date BETWEEN ? AND ?",
            [start, end],
        )["n"]
        completed_scheduled = self._row(
            "SELECT COUNT(*) AS n FROM tasks WHERE task_date BETWEEN ? AND ? "
            "AND status='completed'",
            [start, end],
        )["n"]
        completions = self._row(
            "SELECT COUNT(*) AS n FROM tasks WHERE completed_at IS NOT NULL "
            "AND CAST(completed_at AS DATE) BETWEEN ? AND ?",
            [start, end],
        )["n"]

        # per-day series (every day in range present, zeros filled)
        completed_by_day = {
            r["d"]: r["n"] for r in self._rows(
                "SELECT CAST(completed_at AS DATE) AS d, COUNT(*) AS n FROM tasks "
                "WHERE completed_at IS NOT NULL AND CAST(completed_at AS DATE) BETWEEN ? AND ? "
                "GROUP BY d", [start, end])
        }
        scheduled_by_day = {
            r["d"]: r["n"] for r in self._rows(
                "SELECT task_date AS d, COUNT(*) AS n FROM tasks "
                "WHERE task_date BETWEEN ? AND ? GROUP BY d", [start, end])
        }
        series, day = [], start
        while day <= end:
            series.append({
                "date": day,
                "seconds": usage.get(day, 0),
                "completed": int(completed_by_day.get(day, 0)),
                "scheduled": int(scheduled_by_day.get(day, 0)),
            })
            day += dt.timedelta(days=1)

        category_stats = []
        for cat in CATEGORIES:
            sched = self._row(
                "SELECT COUNT(*) AS n FROM tasks tk JOIN subtopics s ON s.id=tk.subtopic_id "
                "JOIN topics t ON t.id=s.topic_id WHERE t.category=? "
                "AND tk.task_date BETWEEN ? AND ?", [cat, start, end])["n"]
            comp_sched = self._row(
                "SELECT COUNT(*) AS n FROM tasks tk JOIN subtopics s ON s.id=tk.subtopic_id "
                "JOIN topics t ON t.id=s.topic_id WHERE t.category=? "
                "AND tk.task_date BETWEEN ? AND ? AND tk.status='completed'",
                [cat, start, end])["n"]
            comp = self._row(
                "SELECT COUNT(*) AS n FROM tasks tk JOIN subtopics s ON s.id=tk.subtopic_id "
                "JOIN topics t ON t.id=s.topic_id WHERE t.category=? "
                "AND tk.completed_at IS NOT NULL "
                "AND CAST(tk.completed_at AS DATE) BETWEEN ? AND ?",
                [cat, start, end])["n"]
            category_stats.append({
                "category": cat, "scheduled": sched, "completed_scheduled": comp_sched,
                "completions": comp,
                "pct": round(100.0 * comp_sched / sched, 1) if sched else 0.0,
            })

        topic_progress = self._rows(
            "SELECT t.id AS topic_id, t.title, t.category, "
            "COUNT(tk.id) AS scheduled, "
            "COUNT(tk.id) FILTER (WHERE tk.status='completed') AS completed_scheduled "
            "FROM topics t "
            "JOIN subtopics s ON s.topic_id=t.id "
            "JOIN tasks tk ON tk.subtopic_id=s.id AND tk.task_date BETWEEN ? AND ? "
            "GROUP BY t.id, t.title, t.category ORDER BY t.title",
            [start, end],
        )
        for tp in topic_progress:
            tp["pct"] = (round(100.0 * tp["completed_scheduled"] / tp["scheduled"], 1)
                         if tp["scheduled"] else 0.0)

        overdue = self._rows(
            self._TASK_SELECT + " WHERE tk.status='pending' AND tk.task_date < ? "
            "ORDER BY tk.task_date LIMIT 50", [today])
        today_tasks = self._rows(
            self._TASK_SELECT + " WHERE tk.task_date=? ORDER BY tk.created_at", [today])

        return {
            "kpis": {
                "total_seconds": sum(usage.values()),
                "tasks_scheduled": scheduled,
                "completed_scheduled": completed_scheduled,
                "completions_in_range": completions,
                "completion_pct": (round(100.0 * completed_scheduled / scheduled, 1)
                                   if scheduled else 0.0),
                "streak_days": self._streak(today),
                "overdue_count": len(overdue),
            },
            "time_series": series,
            "category_stats": category_stats,
            "topic_progress": topic_progress,
            "overdue_tasks": overdue,
            "today_tasks": today_tasks,
        }

    def _streak(self, today):
        days = {r["d"] for r in self._rows(
            "SELECT DISTINCT CAST(completed_at AS DATE) AS d FROM tasks "
            "WHERE completed_at IS NOT NULL")}
        anchor = today if today in days else today - dt.timedelta(days=1)
        streak = 0
        while anchor in days:
            streak += 1
            anchor -= dt.timedelta(days=1)
        return streak
