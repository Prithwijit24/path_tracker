# Path Tracker Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Local PySide6 + DuckDB learning-path tracker: sidebar Dashboard (first page), 3-column Board (Theoretical/Technical/Soft Skills), Topic→Subtopic→daywise Task CRUD with completion, analog elapsed-time clock persisted daily, Daily/Weekly/Monthly/Yearly/Custom dashboard ranges.

**Architecture:** Single-process desktop app. `db.py` owns the DuckDB file (migrate/backup/corrupt-recovery), `repository.py` owns all SQL (CRUD + range aggregates, return dicts), pure clock logic in `clock.py` (midnight-split, pause) under a QPainter analog widget, UI pages (dashboard/board/detail) only call the repository. No web server; `app.py` is the entrypoint with a single-instance lock.

**Tech Stack:** Python 3.14, PySide6 6.12, duckdb, pytest (headless via `QT_QPA_PLATFORM=offscreen`).

## Global Constraints

- Local DuckDB file at `data/path_tracker.duckdb`; backups in `data/backups/` (keep 7, daily on startup, before migration).
- Hierarchy Category → Topic → Subtopic → Task; categories fixed enum `theoretical|technical|soft_skills`.
- Clock = elapsed app-open time, resumes today's total, Pause button, flush ≤15s, midnight rollover.
- Delete always confirms with child counts; empty titles rejected; corrupt DB recovers from backup or fresh, never blank-crashes.
- Status never conveyed by colour alone (labels/icons too).

---

### Task 1: DB + repository (data layer)
- Create: `path_tracker/db.py`, `path_tracker/repository.py`
- Test: `tests/test_repository.py`, `tests/test_db_recovery.py`
- Interfaces: `Database(path)` `.backup()` `.close()` `.recovered_message`; `Repository(db)` CRUD methods (create/list/get/update/delete for topic/subtopic/task), `set_task_completed`, `add_usage/get_usage`, `start_session/heartbeat_session/close_session/recover_orphan_sessions`, `range_bounds(kind,start,end,today)`, `dashboard_stats(start,end,today)`.
- Steps: failing tests (CRUD+cascade, usage upsert, fresh/corrupt DB recovery) → run FAIL → implement → run PASS.

### Task 2: Theme + dialogs + clock
- Create: `path_tracker/theme.py`, `path_tracker/dialogs.py`, `path_tracker/clock.py`
- Test: `tests/test_usage_tracker.py` (pause, flush buffer, midnight split), offscreen widget smoke test.
- Interfaces: `UsageTracker(on_flush)` `.advance(now)` `.pause/.resume` `.display_seconds`; `AnalogClock(QWidget).set_seconds(n)`.

### Task 3: Board + topic detail (CRUD UI)
- Create: `path_tracker/board.py`, `path_tracker/detail.py`
- Board: 3 columns, `+` per column, Topic cards (counts+progress), double-click AND `Open →`, edit/delete w/ confirm. Detail: subtopics, tasks grouped by date, complete checkbox, edit/delete everywhere.

### Task 4: Dashboard + range toggle + charts
- Create: `path_tracker/dashboard.py`
- Toggle Daily/Weekly/Monthly/Yearly/Custom (validated); KPI cards, completion trend, time/day bars, category donut+bars, topic progress, overdue/today lists, yearly heatmap. Custom QPainter chart widgets; per-widget error isolation.

### Task 5: Shell, entrypoint, hardening
- Create: `path_tracker/main_window.py`, `app.py`, `requirements.txt`; modify `README.md`, add `.gitignore`.
- Sidebar (Dashboard first), clock heartbeat flush 15s, session recovery on launch, single-instance `QLockFile`, logging, DB-status banner.
- Verify: full pytest, offscreen app smoke (create topic→subtopic→task→complete→dashboard), corrupt-DB recovery manual run.

## Self-review
Spec §3 UX→Tasks 3–5; §4 schema→Task 1; §5 colours→Task 2 theme; §6 fault tolerance→Tasks 1/5; clock §1.2→Task 2+5. No placeholders; names consistent across tasks.
