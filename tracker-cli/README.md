# Path Tracker CLI (Rust TUI)

Keyboard-centric + mouse-clickable terminal tracker backed by local DuckDB.

## Run

```bash
cd tracker-cli
cargo run
```

## Controls

- Views: click sidebar or top bar (`Tab` / `Shift+Tab` cycle, `F1` Dashboard, `F2` Board, `Esc` Detail → Board)
- Mouse: click tabs, range buttons, cards, `[ ]`, `[edit]`, `[del]`, modal buttons
- Dashboard: `1-5` range (Dashboard only), `h/l` change range, `r` refresh, `Enter` → Board
- Board: `h/l` column, `j/k` topic, `Enter` open, `a` add, `e` edit, `d` delete
- Detail: `s` add subtopic, `a` add task, `e/E` edit, `d/D` delete, `Space` toggle done
- Global: `p` pause/resume clock, `b` backup, `?` help, `q` quit

## Data

- DuckDB: `tracker-cli/data/path_tracker.duckdb`
- Daily auto-backup to `data/backups/` (keeps 7). Manual backup with `b`.
- Corrupt DB is preserved and restored from backup/fresh automatically.

## Notes

Built with `ratatui` + `crossterm` + `duckdb` (bundled). The first build compiles DuckDB and may take a few minutes.
