# Rust TUI Path Tracker — Plan

## Goal
Replace the Python GUI with a Rust terminal (TUI) app that is both clickable (mouse) and keyboard-centric, using local DuckDB storage.

## Stack
- Rust (`path_tracker_cli`, `tracker-cli/`)
- `ratatui` + `crossterm` (mouse capture + keyboard)
- `duckdb` (bundled) — same domain model
- `chrono`, `uuid`, `anyhow`

## UX / interaction model
- **Clickable + keyboard**: every nav/button/list item/card/check is clickable; all actions also have keys.
- **Sidebar (left):** app name, nav `Dashboard` / `Board`, analog ASCII clock (ticking) + digital `HH:MM:SS`, Pause/Resume, Backup now, status.
- **Dashboard (first page):** range toggles Daily/Weekly/Monthly/Yearly/Custom (keys `1-5`/click), custom start/end inputs; KPI blocks; unicode bar charts (completions/day, focused time/day); category breakdown; topic progress; today & overdue lists.
- **Board:** 3 vertical segments Theoretical / Technical / Soft Skills. `[+]` adds topic. Topic cards show counts/progress. Enter/click/double-click opens detail.
- **Detail pane:** topic header, `[+ Subtopic]`, subtopics with daywise task groups. Task actions: add/edit/delete/mark complete (space/click checkbox). Esc/back returns.
- **Keys:** `Tab/↑↓/j/k` move, `Enter` open/activate, `a` add, `e` edit, `d` delete, `Space` toggle done, `p` pause clock, `b` backup, `1-5` range, `Esc` back/close modal, `q` quit, `?` help.

## Data model (DuckDB)
Same tables: `topics(category,title,...)`, `subtopics(topic_id,...)`, `tasks(subtopic_id,title,task_date,status,completed_at,...)`, `daily_usage`, `usage_sessions`, `schema_meta`. Manual child-first deletes (FK-safe). Corrupt DB => preserve + restore backup/fresh.

## Fault tolerance
- transactional writes, input validation (non-empty title, valid custom range)
- delete confirmation modal with child counts
- clock flush every 15s + on quit; orphan session recovery
- daily auto-backup (keep 7) + manual backup; corrupt recovery banner
- DB/query errors surfaced in status bar, never panic-crash UI

## Execution slices
1. DB layer + migrations + repo + tests
2. TUI shell, navigation, mouse+key handling, theme
3. Board/detail CRUD + modals
4. Clock + persistence
5. Dashboard ranges + charts
6. Polish + README + build/test verification
