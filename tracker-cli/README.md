# Path Tracker CLI (Rust TUI)

Keyboard-centric + mouse-clickable terminal tracker backed by local DuckDB.

## Run

```bash
cd tracker-cli
cargo run
```

## Controls

- Mouse: click nav, range buttons, cards, checkboxes, `[edit]`/`[del]`
- Keyboard: `Tab` switch view, `j/k` or arrows move, `Enter` open/confirm
- Board: `h/l` column, `a` add topic, `e` edit, `d` delete, `Enter` open
- Detail: `s` add subtopic, `a` add task, `e` edit task, `d` delete, `Space` toggle done, `E/D` subtopic edit/delete
- Global: `1-5` range, `p` pause/resume clock, `b` backup, `r` refresh, `?` help, `q` quit, `Esc` back/cancel

## Data

- DuckDB: `tracker-cli/data/path_tracker.duckdb`
- Daily auto-backup to `data/backups/` (keeps 7). Manual backup with `b`.
- Corrupt DB is preserved and restored from backup/fresh automatically.

## Notes

Built with `ratatui` + `crossterm` + `duckdb` (bundled). The first build compiles DuckDB and may take a few minutes.
