# Rust TUI Review & Rebuild Plan (2026-12-28)

## Review — issues found

### 1. Performance: Dashboard ↔ Board slow (root cause)
- `App::refresh()` (main.rs:117) unconditionally runs `Repo::dashboard_stats()` on **every** navigation, modal save, and Tab press — even when leaving Dashboard for Board.
- `dashboard_stats()` (repo.rs:288-300) runs **3 `query_row` calls per day** in the selected range. Each `query_row` parses/plans a fresh DuckDB statement: weekly = 21, monthly = 93, **yearly = 1095** statements. Plus 9 separate category queries (repo.rs:307-312).
- `refresh_detail()` also re-queries every subtopic's tasks every time.
- No dirty tracking: board navigation pays the dashboard cost and vice versa.

### 2. Clock UI broken
- `draw_sidebar` (main.rs:453): clock block height 13, inner height 11, but 11 analog lines + 3 text lines = 14 → **digital readout, "focused today", and "session" are clipped off** on standard heights.
- `render_analog_clock` (clock.rs:62): 21×11 unicode dot grid; hand glyphs overwrite hour numbers `12/3/6/9`; `·` ticks + `·` second hand are visually indistinguishable. Not a real dial.
- Pause state not shown on the clock itself; sidebar fixed constraints (29 rows) also clip Pause/Backup on 24-row terminals.
- Clock `flush_clock` does a no-op `heartbeat_session(..., 0)`.

### 3. Tabs not proper
- `Tab` toggles Dashboard↔Board but from **Detail jumps to Dashboard** (Esc goes to Board) — inconsistent.
- No `Shift+Tab` backwards navigation, no direct jump keys, no clickable tab bar; sidebar "nav" are 3-line buttons with hints rather than tabs.
- Range buttons use fixed `Length(10)` widths (overflow on narrow terminals), and `range_hits` are **not cleared** when switching to Board/Detail → stale clickable rectangles on wrong page.
- Keys `1-5` (dashboard ranges) fire globally even on Board/Detail; confusing.
- Board has no clickable column header to focus a segment.

### 4. Other functional / robustness issues
- `handle_mouse` (main.rs:395): identical `if double || detail` / `else` branches; double-click detection is dead logic.
- `AddTask`/`EditTask` Tab cycles through 4 fields but only 3 exist (field 3 is a dead stop).
- `draw_bar_lines` takes `.take(10)`: Monthly/Yearly charts silently show only the first 10 days, not the range. Misleading.
- No scroll offset in Board cards or Detail tasks → items beyond screen height are unreachable by mouse, and keyboard selection can move off-screen.
- `App::refresh` swallows DB errors via `unwrap_or_default()` → silent empty UI on failure.
- `db.rs::recover()` fails hard if the latest backup is also corrupt (no fresh-DB fallback).
- `do_backup()` uses a `"__BACKUP__"` status-string sentinel as an RPC hack.
- `draw_modal` fixed width 72 overflows narrow terminals.
- Hitboxes are not cleared centrally at frame start; several stale across pages.
- 10 compiler warnings (unused fields/imports/functions).

## Rebuild plan

| Area | Change |
|---|---|
| `src/theme.rs` (new) | Central black-terminal palette + style constructors; remove inline `Color::Rgb` soup |
| `src/repo.rs` | Replace per-day loop with **3 GROUP BY aggregate queries** for the whole range; 1 query for category stats; remove unused fields/`parse_date`; add `bucket_series(&[DayPoint], usize)` for ≤10 meaningful chart buckets (months for Yearly, weeks for Monthly, days otherwise) |
| `src/clock.rs` | Keep `UsageTracker` logic; replace ASCII grid with **ratatui `Canvas`** analog dial (round outline, 12 ticks, distinct hour/minute/second hands, pause badge) |
| `src/main.rs` | Clean tab bar (clickable `Dashboard / Board / Detail`, `Tab` forward, `Shift+Tab` back, `F1/F2/F3` direct, `Esc` Detail→Board); separate `refresh_topics` / `refresh_dashboard` / `refresh_detail` with `dashboard_dirty` flag; responsive sidebar with unclipped clock + digital + session + pause/backup; scroll offsets for board cards and detail tasks; central hitbox reset; clickable modal action buttons; direct `db.backup()` via `&Database` (no sentinel); surface DB errors in status; fix Task field cycle; clamp modal width; clear compiler warnings |
| Tests | `#[cfg(test)]` with `ratatui::backend::TestBackend` + temp DuckDB: assert tab switching/hitboxes, clock rendering, bucket aggregation, CRUD via key events, no stale hitboxes |

## Verification
- `cargo build` + `cargo test` (0 warnings ideally)
- Render Dashboard, Board, Detail at 100×30 and 80×24 with TestBackend; assert key regions non-empty and no clipping
- Measure `dashboard_stats` for yearly range before/after (query count / time)
