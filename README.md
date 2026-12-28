# Path Tracker

A keyboard-centric + mouse-clickable terminal (TUI) learning-path tracker, backed by local DuckDB.

<img width="1919" height="1045" alt="image" src="https://github.com/user-attachments/assets/3ff992ab-b99d-4ca9-99b9-75c757e50986" />


## Run

```bash
cd tracker-cli
cargo run
```

First build compiles bundled DuckDB and can take a few minutes (DuckDB is built optimized even in dev mode so the UI stays responsive).

## Features

- Dashboard (first page): Daily / Weekly / Monthly / Yearly / Custom range (`h/l` or `1-5`). KPI: 3 category rows (Theoretical / Technical / Soft Skills) with 5 cards each: Total topics (open), Total subtopics (open), Total tasks (open), Overdue (open), Focus hours (weekly/monthly show average hours/day). Colored charts with numeric labels (daily view splits Completions into Theory/Tech/Soft category bars with subheadings: upper = By topics, lower = By tasks, both as completed/total (percentage); plus a growing focus-hours donut filling across the 24-hour day; category share counts open topics with raw numbers in the legend), and three category boxes each showing a scrollable Today tree (topic -> subtopic -> task) with its scrollable Overdue list on the right
- Board: 3 segments — Theoretical / Technical / Soft Skills; arrow-key topic navigation, add/edit/delete, open detail
- Detail: subtopics + daywise tasks, `←/→` pane focus and `↑/↓` navigation across subtopics and tasks
- Modals always show a visible text cursor in the active topic/subtopic/task field
- Left sidebar always shows context-aware keyboard shortcuts, plus the ticking analog focus clock (persisted to DuckDB)
- Mouse + keyboard controls (`?` for help inside the app)

## Data

Stored locally at `tracker-cli/data/path_tracker.duckdb` with automatic daily backups in `tracker-cli/data/backups/`.
