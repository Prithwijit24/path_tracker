# Path Tracker — Design / Plan (DRAFT, awaiting approval)

> Learning-path tracker for 1 year. Local-first. Status: **plan only — no code until approved.**

## 1. Assumptions (explicit, correctable)

1. Hierarchy: **Category → Topic (card) → Subtopic → Daywise Task**.
   - Categories are fixed: `Theoretical`, `Technical`, `Soft Skills` (3 board columns).
   - `+` on a column adds a Topic. Double-click (or explicit `Open →` button) opens the Topic detail pane, where Subtopics are added; inside each Subtopic, dated Tasks are added.
2. Analog clock = **elapsed app-open time** (stopwatch-like), not wall-clock time-of-day.
   - Starts on app open; resumes today's cumulative total on same-day reopen.
   - Digital readout `HH:MM:SS` alongside (analog alone is ambiguous).
   - Pause/Resume button (idle-open inflation guard). Auto-rollover at local midnight.
   - Heartbeat flush to DuckDB every 15s → crash loses ≤15s.
3. Single user, local only. No auth/sync/cloud in v1 (YAGNI).
4. Double-click never the only path: every card also has `Open`, `Edit`, `Delete` actions.

## 2. Approaches compared

| | A. PySide6 desktop (recommended) | B. Streamlit | C. Flask + HTML/JS |
|---|---|---|---|
| Clock | Native QPainter 1s ticks | Polling/fragments hack | SVG/JS good |
| Double-click | Native | Custom-component hack | JS good |
| DuckDB | Single-process writer, natural | Multi-session lock fragile | Connection mgmt needed |
| Charts | QtCharts/matplotlib/custom | Plotly excellent | Chart.js excellent |
| Deps | PySide6 already installed ✓ | pip install | pip install, most code |

**Recommendation: A.** Matches installed stack (Python 3.14, duckdb, PySide6 present; no streamlit/flask), local-file requirement, and lowest fault surface.

## 3. UX / IA

### Shell
- Left **sidebar**: nav `Dashboard` (first page) · `Board`; analog clock widget pinned at sidebar bottom (+ today total, Pause/Resume); footer: DB status/backup indicator.
- Main area swaps Dashboard ⇄ Board ⇄ Topic detail.

### Dashboard (first page)
- Range toggle: **Daily** (today) · **Weekly** (last 7 days) · **Monthly** (current month) · **Yearly** (current year, heatmap) · **Custom** (start–end date pickers, end≥start validated).
- Widgets, all recomputed for selected range from DuckDB aggregates:
  - KPI cards: total focused time, tasks completed/total + %, current streak (days with ≥1 completion), pending, overdue.
  - Tasks-completed trend (bar per day) · Time-spent per day (bar) · Category share (donut) · Completion % per category (bars) · Per-topic progress list · Overdue & today-task list.
  - Empty-range state ("No data in this range yet") — never blank panels.

### Board
- Three vertical columns: Theoretical / Technical / Soft Skills, each with header (`+` = add Topic) and its topic cards.
- Card: title, subtopic/task counts, progress bar (% tasks completed), Open / Edit / Delete.
- Double-click card (or `Open →`) → **detail pane**: topic title/description edit, subtopic list; `+ Subtopic`; each subtopic expandable with its tasks grouped by date (date picker default today).

### Tasks (every level: add / update / delete / complete)
- Task row: checkbox (complete ↔ pending, sets/clears `completed_at`), title, date, Edit, Delete.
- Inline validation: empty title rejected with message; delete always confirms (task / subtopic / topic, warning counts of children).

## 4. Data model (local DuckDB: `data/path_tracker.duckdb`)

```sql
topics      (id UUID PK, category TEXT CHECK IN ('theoretical','technical','soft_skills'),
             title TEXT NOT NULL, description TEXT, created_at, updated_at)
subtopics   (id UUID PK, topic_id FK→topics, title TEXT NOT NULL,
             description TEXT, sort_order INT, created_at, updated_at)
tasks       (id UUID PK, subtopic_id FK→subtopics, title TEXT NOT NULL,
             notes TEXT, task_date DATE NOT NULL, status TEXT CHECK IN ('pending','completed'),
             completed_at TIMESTAMP NULL, created_at, updated_at)
daily_usage (usage_date DATE PK, total_seconds INT NOT NULL DEFAULT 0, updated_at)
usage_sessions(id UUID PK, session_date DATE, started_at, ended_at NULL, seconds INT)
schema_meta (key TEXT PK, value TEXT)   -- schema_version etc.
```
Indexes: `tasks(task_date)`, `tasks(status)`, `tasks(subtopic_id)`, `subtopics(topic_id)`.
`daily_usage` is the dashboard source of truth; `usage_sessions` is the audit trail enabling crash recovery (orphan session closed on next launch).

## 5. Colour system

Base: deep slate `#0F172A` bg / `#1E293B` panels / `#E2E8F0` text.
Theoretical `#818CF8` (indigo) · Technical `#2DD4BF` (teal) · Soft Skills `#FBBF24` (amber) · Completed `#34D399` · Overdue `#FB7185` · Pending `#94A3B8`.
Status always has icon/text label too — never colour alone. Single QSS theme module, no per-widget hard-coded colours.

## 6. Fault tolerance

- **DB missing/corrupt/locked:** create+migrate fresh DB automatically; on corruption error, banner + offer restore latest backup; backup-before-migration; daily backup to `data/backups/` (keep last 7).
- **Single instance:** `QLockFile` — second launch shows "already running" instead of DuckDB lock crash.
- **Crash safety:** clock heartbeat flush 15s; orphan `usage_sessions` row recovered at startup; all mutations in transactions.
- **Input:** non-empty titles, valid dates, custom-range end≥start, duplicate-title warning (allow, don't block).
- **Deletes:** confirmation dialogs stating child counts; repository deletes children manually in one transaction first (verified: this DuckDB build rejects `ON DELETE CASCADE`).
- **Isolation:** a failing dashboard chart/query shows an inline error card, app/board keep working; rotating log `logs/app.log`; top-level handler converts unexpected errors to a dialog (no silent blank window).
- **Clock edges:** pause state, midnight rollover splits seconds across both days, clock going backwards (system time change) clamped ≥0 delta.

## 7. Proposed file structure

```
app.py                  # entrypoint, single-instance guard
path_tracker/
  db.py                 # DuckDB connection, migrations, backups
  repository.py         # CRUD + aggregate queries (range-filtered)
  clock.py              # QTimer + AnalogClock widget (QPainter)
  dashboard.py          # sidebar shell + dashboard page + charts
  board.py              # 3-column board + topic cards
  detail.py             # topic pane: subtopics + daywise tasks
  theme.py              # QSS colours
  dialogs.py            # add/edit/confirm dialogs
tests/
  test_repository.py    # CRUD, cascade, range aggregates, usage rollover
  test_db_recovery.py   # fresh/corrupt DB, backup restore
requirements.txt  README.md (run instructions)
```

## 8. Implementation slices (each verified before next)

1. DB layer + migrations + repository CRUD + pytest (fresh-DB boot).
2. Shell/sidebar + Board + Topic CRUD (add/edit/delete, double-click → placeholder pane).
3. Detail pane: Subtopics + daywise Tasks (full CRUD + complete toggle).
4. Analog clock widget + heartbeat persistence + pause + midnight rollover.
5. Dashboard: range toggle (incl. Custom) + all charts from aggregate queries.
6. Theme polish, backups/restore UI, fault-tolerance pass, README; full test + manual GUI checklist (fresh DB, corrupt DB, reopen-same-day clock, custom range, delete cascade).

## 9. Out of scope v1

Auth, cloud sync, mobile/web access, notifications/reminders, task priority/tags, export/import (possible v2).

## 10. Open decisions for approval

1. Stack: **A PySide6 (recommended)** vs B Streamlit vs C Flask.
2. Clock semantics: elapsed-today cumulative with Pause (proposed) vs wall-clock face vs pure per-session stopwatch.
3. Hierarchy reading in §1.1 correct?
