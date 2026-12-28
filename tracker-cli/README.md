# Path Tracker CLI (Rust TUI)

Keyboard-centric + mouse-clickable terminal tracker backed by local SQLite.

## Run

```bash
cd tracker-cli
cargo run            # or: cargo run --release
```

The first build compiles bundled SQLite and can take a while. SQLite is built
optimized even in the dev profile (see `Cargo.toml`) so key presses stay
responsive; incremental rebuilds of the app itself stay fast.

## Controls

The left sidebar always shows the shortcuts for the current page or modal.
Text fields show a visible cursor while editing.

- Views: top bar only (`Tab` / `Shift+Tab` cycle, `F1` Dashboard, `F2` Board, `Esc` Detail → Board)
- Mouse: click tabs, range buttons, dashboard category panes, topic cards, subtopics, `[ ]`, `[edit]`, `[del]`, modal buttons
- Dashboard: `h/l` or `1-5` change range (Daily → Weekly → Monthly → Yearly → Custom), `r` refresh, `Enter` → Board
- Dashboard daily charts: Completions is split horizontally into two Theory / Tech / Soft category charts with subheadings — upper `By topics`, lower `By tasks` — both labelled `completed/total (percentage)` (gray = due, green = completed); Focus hours is a donut filling across the full 24-hour day and labelled in hours
- Category share donut counts open topics (topics with at least one pending task) per category and shows the raw count in the legend
- Dashboard KPIs include per-category rows (Theoretical / Technical / Soft Skills): Total topics (open), Total subtopics (open), Total tasks (open), Overdue (open), Focus hours (weekly/monthly = average hours/day)
- Dashboard category boxes: `[` / `]` cycle focus across the 6 Today/Overdue panes, `↑/↓` or `j/k` scroll, `PgUp/PgDn` page, `Home/End` jump; click or mouse-wheel over a pane to focus and scroll it
- Board: `←/→` or `h/l` column, `↑/↓` or `j/k` topic, `Home/End`, `Enter` open, `a` add topic, `e` edit, `d` delete
- Detail: `←/→` or `h/l` switch pane (Subtopics ↔ Tasks), `↑/↓` or `j/k` move in focused pane, `Home/End`
- Detail: `Enter` on a subtopic jumps to Tasks, `a` adds a task (or subtopic if none exist), `s` adds a subtopic
- Detail: `Space`/`x` toggle done, `e` edit focused item, `d` delete focused item
- Global: `p` pause/resume clock, `b` backup, `?` help, `q` quit

## Data

- SQLite: `tracker-cli/data/path_tracker.sqlite`
- Daily auto-backup to `data/backups/` (keeps 7). Manual backup with `b`.
- Corrupt DB is preserved and restored from backup/fresh automatically.

## Notes

Built with `ratatui` + `crossterm` + `rusqlite` (bundled SQLite).
