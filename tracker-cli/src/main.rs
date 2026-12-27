mod app;
mod clock;
mod db;
mod repo;
mod theme;
mod ui;

use anyhow::Result;
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io;
use std::time::{Duration, Instant};

use app::{App, Hitboxes};
use db::Database;
use repo::Repo;

fn main() -> Result<()> {
    let data_dir = std::env::current_dir()?.join("data");
    std::fs::create_dir_all(&data_dir)?;
    let db = Database::open(data_dir.join("path_tracker.duckdb"))?;
    let _ = db.backup_if_needed_today();
    let _ = Repo::new(&db.con).recover_orphan_sessions();

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout))?;

    let mut app = App::new(&db)?;
    let mut hits = Hitboxes::default();
    let tick_rate = Duration::from_secs(1);
    let mut last_tick = Instant::now();
    let res = run(&mut terminal, &db, &mut app, &mut hits, tick_rate, &mut last_tick);

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture)?;
    terminal.show_cursor()?;

    // graceful shutdown: persist final seconds and close the session
    let repo = Repo::new(&db.con);
    for (day, secs) in app.tracker.drain_unflushed() { let _ = repo.add_usage(day, secs); }
    let _ = repo.close_session(&app.session_id);

    if let Err(err) = res { eprintln!("Error: {err:?}"); }
    Ok(())
}

fn run(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    db: &Database,
    app: &mut App,
    hits: &mut Hitboxes,
    tick_rate: Duration,
    last_tick: &mut Instant,
) -> Result<()> {
    loop {
        terminal.draw(|f| ui::draw(f, app, hits))?;
        if event::poll(tick_rate.saturating_sub(last_tick.elapsed()))? {
            match event::read()? {
                Event::Key(key) => app.handle_key(db, key),
                Event::Mouse(me) => app.handle_mouse(db, me, hits),
                Event::Resize(_, _) => {}
                _ => {}
            }
        }
        if last_tick.elapsed() >= tick_rate {
            app.tick(db);
            *last_tick = Instant::now();
        }
        if app.should_quit { return Ok(()); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Local;
    use crossterm::event::{KeyCode, KeyModifiers};
    use ratatui::backend::TestBackend;
    use repo::{range_bounds, Repo};

    fn temp_db() -> Database {
        let dir = std::env::temp_dir().join(format!("path_tracker_test_{}_{}", std::process::id(), uuid::Uuid::new_v4()));
        Database::open(dir.join("test.duckdb")).unwrap()
    }

    fn render(app: &mut App, w: u16, h: u16) -> (String, Hitboxes) {
        let backend = TestBackend::new(w, h);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut hits = Hitboxes::default();
        terminal.draw(|f| ui::draw(f, app, &mut hits)).unwrap();
        let buf = terminal.backend().buffer().clone();
        let text: String = (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>()).collect::<Vec<_>>().join("\n");
        (text, hits)
    }

    #[test]
    fn tabs_render_and_switch_without_dashboard_recompute() {
        let db = temp_db();
        Repo::new(&db.con).create_topic("technical", "Rust", "").unwrap();
        let mut app = App::new(&db).unwrap();
        let (text, hits) = render(&mut app, 100, 30);
        assert!(text.contains("Dashboard") && text.contains("Board"));
        assert!(!text.contains("Detail"), "Detail tab should not appear in tab bar");
        assert_eq!(hits.tabs.len(), 2);
        assert_eq!(hits.sidebar_tabs.len(), 2);
        assert!(hits.range_tabs.len() == 5);

        // switch to Board via Tab; dashboard_dirty must stay false (no wasted query)
        app.dashboard_dirty = false;
        app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.page, app::Page::Board);
        assert!(!app.dashboard_dirty, "Board nav must not recompute dashboard");
        let (_, hits2) = render(&mut app, 100, 30);
        assert!(hits2.range_tabs.is_empty(), "stale dashboard range hitboxes must be cleared on Board");
        assert!(!hits2.topic_cards.is_empty());

        // Sidebar Board item is clickable
        let board_rect = hits2.sidebar_tabs.iter().find(|(_, p)| *p == app::Page::Board).unwrap().0;
        app.handle_mouse(&db, crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: board_rect.x + 1,
            row: board_rect.y,
            modifiers: KeyModifiers::NONE,
        }, &hits2);
        assert_eq!(app.page, app::Page::Board);

        // Shift+Tab back to Dashboard
        app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
        assert_eq!(app.page, app::Page::Dashboard);
    }

    #[test]
    fn compact_terminal_keeps_clock_digital_and_buttons_visible() {
        let db = temp_db();
        let mut app = App::new(&db).unwrap();
        let (text, hits) = render(&mut app, 80, 24);
        assert!(text.contains("Focus Clock"), "clock title missing");
        assert!(text.contains("00:00:00"), "digital time clipped");
        assert!(text.contains("today"), "today line clipped");
        assert!(hits.pause_btn.width > 0 && hits.backup_btn.width > 0);
    }

    #[test]
    fn full_crud_and_detail_flow() {
        let db = temp_db();
        let repo = Repo::new(&db.con);
        let tid = repo.create_topic("technical", "Rust", "systems").unwrap();
        let sid = repo.create_subtopic(&tid, "Ownership", "").unwrap();
        let today = Local::now().date_naive();
        repo.create_task(&sid, "Read book", today, "").unwrap();
        let mut app = App::new(&db).unwrap();
        app.open_detail(&db, tid.clone());
        assert_eq!(app.page, app::Page::Detail);
        let (_, hits) = render(&mut app, 100, 30);
        assert_eq!(hits.task_toggle.len(), 1);
        assert_eq!(hits.task_edit.len(), 1);
        assert_eq!(hits.task_del.len(), 1);

        app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        assert_eq!(Repo::new(&db.con).list_tasks(&sid).unwrap()[0].status, "completed");
        assert!(app.dashboard_dirty, "completion must invalidate dashboard");
    }

    #[test]
    fn dashboard_aggregates_match_and_bucket_long_ranges() {
        let db = temp_db();
        let repo = Repo::new(&db.con);
        let today = Local::now().date_naive();
        let tid = repo.create_topic("theoretical", "Algorithms", "").unwrap();
        let sid = repo.create_subtopic(&tid, "Sorting", "").unwrap();
        let t = repo.create_task(&sid, "Merge sort", today, "").unwrap();
        repo.set_task_completed(&t, true).unwrap();
        repo.add_usage(today, 3600).unwrap();

        let (s, e) = range_bounds("yearly", None, None, today).unwrap();
        let started = std::time::Instant::now();
        let stats = repo.dashboard_stats(s, e).unwrap();
        assert!(started.elapsed() < std::time::Duration::from_millis(1000),
            "yearly dashboard_stats took {:?}; range aggregates must stay fast", started.elapsed());
        assert_eq!(stats.total_seconds, 3600);
        assert_eq!(stats.completed_scheduled, 1);
        assert_eq!(stats.series.len(), (e - s).num_days() as usize + 1);
        let buckets = repo::bucket_series(&stats.series, 10);
        assert!(buckets.len() <= 10);
        assert_eq!(buckets.iter().map(|(_, v)| *v).sum::<i64>(), 3600);
    }

    #[test]
    fn corrupt_backup_falls_back_to_fresh_db() {
        let dir = std::env::temp_dir().join(format!("pt_corrupt_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("backups")).unwrap();
        std::fs::write(dir.join("backups/garbage.duckdb"), b"not a database").unwrap();
        std::fs::write(dir.join("app.duckdb"), b"corrupt main database").unwrap();
        let db = Database::open(dir.join("app.duckdb")).unwrap();
        assert!(db.recovered_message.is_some());
        assert!(Repo::new(&db.con).list_topics(None).unwrap().is_empty());
    }
}

#[cfg(test)]
mod visual_dump {
    use super::*;
    use crossterm::event::{KeyCode, KeyModifiers};
    use ratatui::backend::TestBackend;
    use repo::Repo;

    fn frame(app: &mut App, w: u16, h: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        let mut hits = Hitboxes::default();
        terminal.draw(|f| ui::draw(f, app, &mut hits)).unwrap();
        let buf = terminal.backend().buffer().clone();
        (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    #[ignore = "diagnostic: renders sample frames to /tmp/opencode"]
    fn dump_sample_frames() {
        let dir = std::env::temp_dir().join(format!("pt_visual_{}", uuid::Uuid::new_v4()));
        let db = Database::open(dir.join("test.duckdb")).unwrap();
        let repo = Repo::new(&db.con);
        let today = chrono::Local::now().date_naive();
        for (cat, title) in [("theoretical", "Operating Systems"), ("technical", "Rust Systems"), ("soft_skills", "Communication")] {
            let tid = repo.create_topic(cat, title, "").unwrap();
            let sid = repo.create_subtopic(&tid, "Core concepts", "").unwrap();
            let t1 = repo.create_task(&sid, "Read chapter 1", today, "").unwrap();
            repo.set_task_completed(&t1, true).unwrap();
            repo.create_task(&sid, "Practice exercises", today, "").unwrap();
            repo.create_task(&sid, "Overdue review", today - chrono::Duration::days(2), "").unwrap();
            repo.add_usage(today, 5475).unwrap();
        }
        let mut app = App::new(&db).unwrap();
        std::fs::create_dir_all("/tmp/opencode").unwrap();
        for (name, w, h) in [("tui_dashboard", 100, 30), ("tui_dashboard_small", 80, 24)] {
            std::fs::write(format!("/tmp/opencode/{name}.txt"), frame(&mut app, w, h)).unwrap();
        }
        app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::F(2), KeyModifiers::NONE));
        std::fs::write("/tmp/opencode/tui_board.txt", frame(&mut app, 100, 30)).unwrap();
        let tid = app.topics.iter().find(|t| t.category == "technical").unwrap().id.clone();
        app.open_detail(&db, tid);
        std::fs::write("/tmp/opencode/tui_detail.txt", frame(&mut app, 100, 30)).unwrap();
    }
}
