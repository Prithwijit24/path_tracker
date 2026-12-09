# Path Tracker

A local learning-path tracker for a 1-year curriculum: three tracks
(**Theoretical · Technical · Soft Skills**), topics → subtopics →
daywise tasks, an analog focussed-time clock, and a dashboard.

## Run

```bash
python3 -m venv .venv           # add --system-site-packages if PySide6/duckdb are already installed system-wide
.venv/bin/pip install -r requirements.txt
.venv/bin/python app.py
```

Tests (headless GUI smoke uses the offscreen platform):

```bash
.venv/bin/pip install pytest
QT_QPA_PLATFORM=offscreen .venv/bin/python -m pytest tests -q
```

## How it works

- **First page — Dashboard** (sidebar): KPI cards (focussed time,
  completion %, streak, overdue), completion trend, time-per-day,
  category donut/bars, topic progress, today/overdue lists.
  Toggle **Daily · Weekly (last 7 days) · Monthly · Yearly · Custom**
  (date range). Yearly adds a focused-time heatmap.
  *Counting rules:* trend counts a task on the day you tick it
  complete; completion % counts tasks by scheduled date.
- **Board:** three vertical columns (Theoretical / Technical /
  Soft Skills). `+` adds a topic. Double-click a card (or `Open →`)
  to open its pane: add **subtopics**, and inside each subtopic add
  **daywise tasks** with a date.
- **Tasks:** every task can be added, edited, deleted (with confirm),
  and marked complete (checkbox timestamps when you completed it).
- **Analog clock** (sidebar): starts-ticking elapsed app-open time
  with a digital `HH:MM:SS` readout. It resumes today's total if you
  reopen the same day, splits correctly across midnight, flushes to
  the database every 15 s, and can be paused (leaving it open
  overnight would otherwise inflate the total).

## Data & fault tolerance

- Database: local DuckDB file `data/path_tracker.duckdb`
  (created automatically; see "Backup now" in the sidebar).
- Auto-backup once per day into `data/backups/` (last 7 kept).
- If the DB file is ever unreadable, the app preserves it as
  `*.corrupt-*`, restores the latest backup (or starts fresh), and
  tells you in a banner instead of crashing.
- Only one copy can run at a time (protects the DuckDB file).
- Content of `data/` is yours — back the folder up to keep your year.

## Layout

`app.py` entrypoint · `path_tracker/` — `db.py` (DuckDB+migrations+
recovery), `repository.py` (all SQL + aggregates), `clock.py`
(elapsed-time logic + analog widget), `board.py`, `detail.py`,
`dashboard.py`, `dialogs.py`, `theme.py`, `main_window.py`.

Design/plan docs: `docs/superpowers/`.
