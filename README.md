# Path Tracker

A keyboard-centric + mouse-clickable terminal (TUI) learning-path tracker, backed by local DuckDB.

## Run

```bash
cd tracker-cli
cargo run
```

First build compiles bundled DuckDB and can take a few minutes.

## Features

- Dashboard (first page): Daily / Weekly / Monthly / Yearly / Custom range, KPIs, completion/time charts, category + topic progress, today/overdue lists
- Board: 3 segments — Theoretical / Technical / Soft Skills; add topics, open detail
- Detail: subtopics + daywise tasks (add / edit / delete / mark completed)
- Analog ticking clock (session-focused time) with pause/resume, persisted to DuckDB
- Mouse + keyboard controls (`?` for help inside the app)

## Data

Stored locally at `tracker-cli/data/path_tracker.duckdb` with automatic daily backups in `tracker-cli/data/backups/`.
