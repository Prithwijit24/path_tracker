mod app;
mod clock;
mod db;
mod repo;
mod theme;
mod ui;

use anyhow::Result;
use crossterm::event::{self, Event};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io::{self, Write};
use std::time::{Duration, Instant};

use app::{App, Hitboxes};
use db::Database;
use repo::Repo;

fn main() -> Result<()> {
    let data_dir = std::env::current_dir()?.join("data");
    std::fs::create_dir_all(&data_dir)?;
    let db = Database::open(data_dir.join("path_tracker.sqlite"))?;
    let _ = db.backup_if_needed_today();
    let _ = Repo::new(&db.con).recover_orphan_sessions();

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    // Enable only click/wheel reports (mode 1000) with SGR coordinates (1006).
    // Do not use EnableMouseCapture: it turns on motion modes 1002/1003, and
    // turning 1003 off later disables mouse tracking entirely in many terminals.
    write!(stdout, "\x1b[?1000h\x1b[?1006h")?;
    stdout.flush()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout))?;

    let mut app = App::new(&db)?;
    let mut hits = Hitboxes::default();
    let tick_rate = Duration::from_secs(1);
    let mut last_tick = Instant::now();
    let res = run(&mut terminal, &db, &mut app, &mut hits, tick_rate, &mut last_tick);

    disable_raw_mode()?;
    write!(terminal.backend_mut(), "\x1b[?1006l\x1b[?1000l")?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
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
    let mut redraw = true;
    loop {
        if redraw {
            terminal.draw(|f| ui::draw(f, app, hits))?;
            redraw = false;
        }
        let timeout = tick_rate.saturating_sub(last_tick.elapsed());
        if event::poll(timeout)? {
            match event::read()? {
                // Ignore releases, repeats and mouse-move events: redrawing on
                // every move would burn CPU while the pointer crosses the screen.
                Event::Key(key) if key.kind == crossterm::event::KeyEventKind::Press => {
                    app.handle_key(db, key);
                    redraw = true;
                }
                Event::Mouse(me) if !matches!(me.kind, crossterm::event::MouseEventKind::Moved) => {
                    app.handle_mouse(db, me, hits);
                    redraw = true;
                }
                Event::Resize(_, _) => { redraw = true; }
                _ => {}
            }
        }
        if last_tick.elapsed() >= tick_rate {
            redraw |= app.tick(db);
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
        Database::open(dir.join("test.sqlite")).unwrap()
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
        assert_eq!(hits.tabs.len(), 2, "only Dashboard and Board tabs");
        assert!(hits.range_tabs.len() == 5);

        // switch to Board via Tab; dashboard_dirty must stay false (no wasted query)
        app.dashboard_dirty = false;
        app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.page, app::Page::Board);
        assert!(!app.dashboard_dirty, "Board nav must not recompute dashboard");
        let (_, hits2) = render(&mut app, 100, 30);
        assert!(hits2.range_tabs.is_empty(), "stale dashboard range hitboxes must be cleared on Board");
        assert!(!hits2.topic_cards.is_empty());

        // Top-bar Board tab is clickable
        let board_rect = hits2.tabs.iter().find(|(_, p)| *p == app::Page::Board).unwrap().0;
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
        assert!(text.contains("Shortcuts"), "keyboard shortcuts panel must stay visible");
        assert!(text.contains("switch view"), "shortcut hint missing at 80x24");
    }

    #[test]
    fn arrow_navigation_moves_topics_subtopics_and_tasks() {
        let db = temp_db();
        let repo = Repo::new(&db.con);
        let rust = repo.create_topic("technical", "Rust", "").unwrap();
        repo.create_topic("technical", "Go", "").unwrap();
        let s1 = repo.create_subtopic(&rust, "Ownership", "").unwrap();
        let s2 = repo.create_subtopic(&rust, "Lifetimes", "").unwrap();
        let today = Local::now().date_naive();
        repo.create_task(&s1, "A", today, "").unwrap();
        repo.create_task(&s1, "B", today, "").unwrap();
        repo.create_task(&s2, "C", today, "").unwrap();
        let mut app = App::new(&db).unwrap();
        let key = |code: KeyCode| crossterm::event::KeyEvent::new(code, KeyModifiers::NONE);

        // Board: Up/Down navigate topics in the selected column (no wrap).
        app.set_page(&db, app::Page::Board);
        assert_eq!(app.sel_col, 1);
        app.handle_key(&db, key(KeyCode::Down));
        assert_eq!(app.sel_topic[1], 1);
        app.handle_key(&db, key(KeyCode::Down));
        assert_eq!(app.sel_topic[1], 1, "Down clamps at last topic");
        app.handle_key(&db, key(KeyCode::Up));
        assert_eq!(app.sel_topic[1], 0);
        let (board_text, _) = render(&mut app, 80, 24);
        assert!(board_text.contains("Shortcuts") && board_text.contains("topic (j/k)"), "board shortcuts missing at 80x24");

        // Detail: default focus is tasks; arrows navigate tasks.
        app.open_detail(&db, rust.clone());
        assert_eq!(app.detail_focus, app::DetailFocus::Tasks);
        app.handle_key(&db, key(KeyCode::Down));
        assert_eq!(app.sel_task, 1);
        app.handle_key(&db, key(KeyCode::Up));
        assert_eq!(app.sel_task, 0);

        // Left/Right switch panes; Up/Down navigate subtopics; selection syncs tasks.
        app.handle_key(&db, key(KeyCode::Left));
        assert_eq!(app.detail_focus, app::DetailFocus::Subtopics);
        app.handle_key(&db, key(KeyCode::Down));
        assert_eq!(app.sel_sub, 1);
        assert_eq!(app.sel_task, 0);
        assert_eq!(app.tasks_by_sub[app.sel_sub][0].title, "C");
        app.handle_key(&db, key(KeyCode::Up));
        assert_eq!(app.sel_sub, 0);

        // Enter on a subtopic moves focus to tasks.
        app.handle_key(&db, key(KeyCode::Enter));
        assert_eq!(app.detail_focus, app::DetailFocus::Tasks);

        // Shortcuts panel follows context on Detail, even at 80x24.
        let (text, _) = render(&mut app, 80, 24);
        assert!(text.contains("move in pane") && text.contains("Esc back"), "detail shortcuts missing");
    }

    #[test]
    fn dashboard_kpi_grid_has_two_rows_and_extra_metrics() {
        let db = temp_db();
        let repo = Repo::new(&db.con);
        let today = Local::now().date_naive();
        let theory = repo.create_topic("theoretical", "Math", "").unwrap();
        let th_s = repo.create_subtopic(&theory, "Algebra", "").unwrap();
        let t1 = repo.create_task(&th_s, "Read", today, "").unwrap();
        repo.create_task(&th_s, "Practice", today, "").unwrap();
        repo.set_task_completed(&t1, true).unwrap();
        let tech = repo.create_topic("technical", "Rust", "").unwrap();
        let te_s = repo.create_subtopic(&tech, "Ownership", "").unwrap();
        repo.create_task(&te_s, "Borrow", today, "").unwrap();
        let soft = repo.create_topic("soft_skills", "Comms", "").unwrap();
        let so_s = repo.create_subtopic(&soft, "Writing", "").unwrap();
        repo.create_task(&so_s, "Draft", today - chrono::Duration::days(1), "").unwrap();
        repo.add_usage(today, 3600).unwrap();
        let mut app = App::new(&db).unwrap();

        let (text, _) = render(&mut app, 120, 40);
        // Only the 3 category KPI rows remain.
        for label in ["Theoretical", "Technical", "Soft Skills"] {
            assert!(text.contains(label), "category row '{label}' missing at 120x40:\n{text}");
        }
        for label in ["Topics", "Overdue"] {
            assert!(text.contains(label), "category KPI '{label}' missing at 120x40:\n{text}");
        }
        let tl = text.to_lowercase();
        assert!(tl.contains("subtopic"), "category KPI 'Subtopics' missing at 120x40:\n{text}");
        assert!(tl.contains("tasks") && tl.contains("open"), "category KPI 'Open tasks' missing at 120x40:\n{text}");
        assert!(tl.contains("focus"), "category KPI 'Focus hours' missing at 120x40:\n{text}");
        assert!(tl.contains("streak"), "KPI summary 'Streak' missing at 120x40:\n{text}");
        for stale in ["Done %", "Avg/day", " 1/7 ", "Pending"] {
            assert!(!text.contains(stale), "stale overview KPI '{stale}' should be removed:\n{text}");
        }

        // Weekly/monthly focus uses average aggregator.
        app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
        let (weekly, _) = render(&mut app, 120, 40);
        assert!(weekly.contains("h/day") || weekly.contains("h/d"),
            "weekly category focus must use average hours/day:\n{weekly}");
        app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE));
        let (monthly, _) = render(&mut app, 120, 40);
        assert!(monthly.contains("h/day") || monthly.contains("h/d"),
            "monthly category focus must use average hours/day:\n{monthly}");

        // Compact terminal still shows all three category rows.
        app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE));
        let (small, _) = render(&mut app, 100, 30);
        for label in ["Theoretical", "Technical", "Soft Skills"] {
            assert!(small.contains(label), "category row '{label}' missing at 100x30:\n{small}");
        }
        for label in ["Topics", "Subs", "Tasks", "Overdue", "Focus"] {
            assert!(small.contains(label), "category KPI '{label}' missing at 100x30:\n{small}");
        }
    }

    #[test]
    fn dashboard_splits_categories_with_today_tree_and_overdue_side_by_side() {
        let db = temp_db();
        let repo = Repo::new(&db.con);
        let today = Local::now().date_naive();
        let algos = repo.create_topic("theoretical", "Algorithms", "").unwrap();
        let sorting = repo.create_subtopic(&algos, "Sorting", "").unwrap();
        let task = repo.create_task(&sorting, "Merge sort", today, "").unwrap();
        repo.set_task_completed(&task, true).unwrap();
        repo.create_task(&sorting, "Quick sort", today, "").unwrap();
        repo.create_task(&sorting, "Overdue reading", today - chrono::Duration::days(2), "").unwrap();
        let rel = repo.create_topic("theoretical", "Relativity", "").unwrap();
        let frames = repo.create_subtopic(&rel, "Frames", "").unwrap();
        repo.create_task(&frames, "Lorentz", today, "").unwrap();
        let rust = repo.create_topic("technical", "Rust", "").unwrap();
        let ownership = repo.create_subtopic(&rust, "Ownership", "").unwrap();
        repo.create_task(&ownership, "Borrow rules", today, "").unwrap();
        let comms = repo.create_topic("soft_skills", "Comms", "").unwrap();
        let listening = repo.create_subtopic(&comms, "Listening", "").unwrap();
        repo.create_task(&listening, "Practice", today, "").unwrap();
        let mut app = App::new(&db).unwrap();

        let (text, hits) = render(&mut app, 140, 42);
        assert!(!text.contains("By weekday"), "By weekday panel must be removed");
        for label in ["Theoretical", "Technical", "Soft Skills"] {
            assert!(text.contains(label), "category box '{label}' missing:\n{text}");
        }
        // Six panes: Today and Overdue on the right side of the same category box.
        assert_eq!(hits.dash_panes.len(), 6);
        for cat in 0..3 {
            let today_rect = hits.dash_panes.iter()
                .find(|(_, c, p)| *c == cat && *p == app::DashPane::Today).unwrap().0;
            let overdue_rect = hits.dash_panes.iter()
                .find(|(_, c, p)| *c == cat && *p == app::DashPane::Overdue).unwrap().0;
            assert!(overdue_rect.x > today_rect.x, "overdue must be right of today in category {cat}");
            assert_eq!(overdue_rect.y, today_rect.y);
            assert_eq!(overdue_rect.height, today_rect.height);
            // Both panes sit inside the same box (gap is just the divider column).
            assert_eq!(overdue_rect.x, today_rect.x + today_rect.width + 1);
        }

        let lines: Vec<&str> = text.lines().collect();
        let row = |needle: &str| lines.iter().position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("missing '{needle}' in dashboard:\n{text}"));
        let topic1 = row("▾ Algorithms");
        let sub1 = row("Sorting");
        let task_done = row("✓ Merge sort");
        let task_open = row("○ Quick sort");
        let topic2 = row("▾ Relativity");
        let sub2 = row("Frames");
        let task3 = row("Lorentz");
        assert!(
            topic1 < sub1 && sub1 < task_done && sub1 < task_open
                && task_done < topic2 && task_open < topic2
                && topic2 < sub2 && sub2 < task3,
            "Theoretical box must render topic -> subtopic -> task order:\n{text}"
        );
        assert!(lines[task_done].contains('✓'), "completed task mark missing");
        assert!(lines[task_open].contains('○'), "pending task mark missing");
        assert!(text.contains("▾ Rust") && text.contains("Borrow rules"));
        assert!(text.contains("▾ Comms") && text.contains("Practice"));

        // Overdue task sits to the right of the Today tree, inside Theoretical's box.
        let overdue_row = row("! Overdue");
        let overdue_col = lines[overdue_row].find("! Overdue")
            .map(|byte| lines[overdue_row][..byte].chars().count()).unwrap();
        let today0 = hits.dash_panes.iter()
            .find(|(_, c, p)| *c == 0 && *p == app::DashPane::Today).unwrap().0;
        let overdue0 = hits.dash_panes.iter()
            .find(|(_, c, p)| *c == 0 && *p == app::DashPane::Overdue).unwrap().0;
        assert!(overdue_col >= overdue0.x as usize && overdue_col < (overdue0.x + overdue0.width) as usize,
            "overdue text must be inside the right-hand pane of Theoretical: col {overdue_col}\n{text}");
        assert!(today0.x < overdue0.x);

        // Compact terminal keeps all three category boxes and the tree markers.
        let (small, hits_small) = render(&mut app, 80, 24);
        assert!(!small.contains("By weekday"));
        assert_eq!(hits_small.dash_panes.len(), 6);
        for label in ["Theoretical", "Technical", "Soft Skills"] {
            assert!(small.contains(label), "category box '{label}' missing at 80x24:\n{small}");
        }
        assert!(small.contains("Today") && small.contains("Overdue"), "pane headers missing at 80x24");
        assert!(small.contains('▾') && small.contains('└') && small.contains('✓') && small.contains('○'),
            "tree markers missing at 80x24:\n{small}");
    }

    #[test]
    fn dashboard_category_panes_scroll_by_keyboard_and_mouse() {
        let db = temp_db();
        let repo = Repo::new(&db.con);
        let today = Local::now().date_naive();
        let tid = repo.create_topic("theoretical", "Algorithms", "").unwrap();
        let sid = repo.create_subtopic(&tid, "Sorting", "").unwrap();
        for i in 1..=15 {
            repo.create_task(&sid, &format!("Task {i:02}"), today, "").unwrap();
        }
        for i in 1..=8 {
            repo.create_task(&sid, &format!("L-{i:02}"), today - chrono::Duration::days(1), "").unwrap();
        }
        let rid = repo.create_topic("technical", "Rust", "").unwrap();
        let rsid = repo.create_subtopic(&rid, "Ownership", "").unwrap();
        repo.create_task(&rsid, "Borrow rules", today, "").unwrap();
        let mut app = App::new(&db).unwrap();
        let key = |code: KeyCode| crossterm::event::KeyEvent::new(code, KeyModifiers::NONE);
        let task_titles: Vec<String> = app.dashboard.today_tasks.iter()
            .filter(|t| t.topic_id == tid).map(|t| t.title.clone()).collect();
        let late_titles: Vec<String> = app.dashboard.overdue.iter()
            .filter(|t| t.topic_id == tid).map(|t| t.title.clone()).collect();
        assert_eq!(task_titles.len(), 15);
        assert_eq!(late_titles.len(), 8);

        let (initial, _) = render(&mut app, 100, 30);
        assert!(initial.contains(&task_titles[0]));
        assert!(initial.contains("▸ Today 0/15"), "active Today header/count missing:\n{initial}");
        assert!(initial.contains("Overdue 8"), "overdue count missing:\n{initial}");

        // Default focus is Theoretical -> Today. PageDown scrolls the tree.
        app.handle_key(&db, key(KeyCode::PageDown));
        let (paged, _) = render(&mut app, 100, 30);
        assert_eq!(app.dash_today_scroll[0], 5);
        assert!(!paged.contains(&task_titles[0]), "scrolled view should hide early tasks:\n{paged}");
        assert!(paged.contains(&task_titles[5]), "scrolled view should reveal later tasks:\n{paged}");

        // End goes to the bottom and clamps to the content height on draw.
        app.handle_key(&db, key(KeyCode::End));
        let (bottom, _) = render(&mut app, 100, 30);
        assert!(app.dash_today_scroll[0] > 0, "End should scroll down");
        assert!(bottom.contains(&task_titles[14]), "End should reveal the last task:\n{bottom}");
        assert!(!bottom.contains(&task_titles[0]), "End should hide the first task:\n{bottom}");
        app.handle_key(&db, key(KeyCode::Home));
        let _ = render(&mut app, 100, 30);
        assert_eq!(app.dash_today_scroll[0], 0);

        // ']' moves focus to Theoretical -> Overdue in the same box.
        app.handle_key(&db, key(KeyCode::Char(']')));
        assert_eq!(app.dash_focus_pane, app::DashPane::Overdue);
        let (focused, hits) = render(&mut app, 100, 30);
        assert!(focused.contains("▸ Theoretical") && focused.contains("Overdue 8"),
            "focused overdue pane header missing:\n{focused}");

        // Mouse wheel over the overdue pane focuses and scrolls it (clamped).
        let overdue_rect = hits.dash_panes.iter()
            .find(|(_, c, p)| *c == 0 && *p == app::DashPane::Overdue).unwrap().0;
        app.handle_mouse(&db, crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: overdue_rect.x,
            row: overdue_rect.y + 1,
            modifiers: KeyModifiers::NONE,
        }, &hits);
        let _ = render(&mut app, 100, 30);
        assert_eq!(app.dash_overdue_scroll[0], 1);
        assert_eq!(app.dash_today_scroll[0], 0, "scrolling overdue must not move Today");
        for _ in 0..20 {
            app.handle_mouse(&db, crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: overdue_rect.x,
                row: overdue_rect.y + 1,
                modifiers: KeyModifiers::NONE,
            }, &hits);
        }
        let (overdue_bottom, _) = render(&mut app, 100, 30);
        assert!(overdue_bottom.contains(&late_titles[7]),
            "overdue list should scroll to its last item:\n{overdue_bottom}");
        assert!(!overdue_bottom.contains(&late_titles[0]),
            "overdue scroll should hide the first item:\n{overdue_bottom}");

        // Clicking another category's pane focuses it; '[' wraps back.
        let tech_today = hits.dash_panes.iter()
            .find(|(_, c, p)| *c == 1 && *p == app::DashPane::Today).unwrap().0;
        app.handle_mouse(&db, crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: tech_today.x,
            row: tech_today.y,
            modifiers: KeyModifiers::NONE,
        }, &hits);
        assert_eq!(app.dash_focus_cat, 1);
        assert_eq!(app.dash_focus_pane, app::DashPane::Today);
        app.handle_key(&db, key(KeyCode::Char('[')));
        assert_eq!(app.dash_focus_cat, 0);
        assert_eq!(app.dash_focus_pane, app::DashPane::Overdue);
    }

    #[test]
    fn category_share_counts_open_topics_with_raw_numbers() {
        let db = temp_db();
        let repo = Repo::new(&db.con);
        let today = Local::now().date_naive();
        // 1 open Theoretical topic (with both an open and a completed task).
        let theory = repo.create_topic("theoretical", "Theory", "").unwrap();
        let ts = repo.create_subtopic(&theory, "Core", "").unwrap();
        repo.create_task(&ts, "Open today", today, "").unwrap();
        let done = repo.create_task(&ts, "Done task", today, "").unwrap();
        repo.set_task_completed(&done, true).unwrap();
        // 2 open Technical topics (multiple tasks still count each topic once).
        let tech1 = repo.create_topic("technical", "Rust", "").unwrap();
        let rs = repo.create_subtopic(&tech1, "Core", "").unwrap();
        repo.create_task(&rs, "Open overdue", today - chrono::Duration::days(3), "").unwrap();
        repo.create_task(&rs, "Open future", today + chrono::Duration::days(5), "").unwrap();
        let tech2 = repo.create_topic("technical", "Go", "").unwrap();
        let gs = repo.create_subtopic(&tech2, "Core", "").unwrap();
        repo.create_task(&gs, "Open today", today, "").unwrap();
        // A fully completed Technical topic is not open.
        let closed = repo.create_topic("technical", "Closed", "").unwrap();
        let cs = repo.create_subtopic(&closed, "Core", "").unwrap();
        let closed_task = repo.create_task(&cs, "Done", today, "").unwrap();
        repo.set_task_completed(&closed_task, true).unwrap();
        // 1 open Soft Skills topic.
        let soft = repo.create_topic("soft_skills", "Comms", "").unwrap();
        let ss = repo.create_subtopic(&soft, "Core", "").unwrap();
        repo.create_task(&ss, "Open today", today, "").unwrap();

        let open_topics = |stats: &repo::DashboardStats, cat: &str| stats.category_stats.iter()
            .find(|c| c.category == cat).unwrap().open_topics;
        for range in ["daily", "yearly"] {
            let (s, e) = range_bounds(range, None, None, today).unwrap();
            let stats = repo.dashboard_stats(s, e).unwrap();
            assert_eq!(open_topics(&stats, "theoretical"), 1);
            assert_eq!(open_topics(&stats, "technical"), 2,
                "open topics count topics with pending tasks once, regardless of task count or date");
            assert_eq!(open_topics(&stats, "soft_skills"), 1);
        }

        let mut app = App::new(&db).unwrap();
        app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE));
        let (text, _) = render(&mut app, 100, 30);
        // Raw open-topic counts: 1 Theory / 2 Tech / 1 Soft (no percentages).
        for needle in ["●Th 1", "●Te 2", "●So 1"] {
            assert!(text.contains(needle),
                "category share legend must show category + raw count ({needle}):\n{text}");
        }
        assert!(!text.contains("●Th 25%") && !text.contains("●Te 50%"),
            "category share legend must not show percentages:\n{text}");
    }

    #[test]
    fn dashboard_h_and_l_cycle_time_ranges() {
        let db = temp_db();
        let mut app = App::new(&db).unwrap();
        let key = |code: KeyCode| crossterm::event::KeyEvent::new(code, KeyModifiers::NONE);
        app.handle_key(&db, key(KeyCode::Char('1')));
        assert_eq!(app.range, app::RangeKind::Daily);
        let (text, _) = render(&mut app, 100, 30);
        assert!(text.contains("h/l") && text.contains("range · r refresh"),
            "dashboard shortcuts should advertise h/l range navigation:\n{text}");
        app.handle_key(&db, key(KeyCode::Char('l')));
        assert_eq!(app.range, app::RangeKind::Weekly);
        app.handle_key(&db, key(KeyCode::Char('l')));
        assert_eq!(app.range, app::RangeKind::Monthly);
        app.handle_key(&db, key(KeyCode::Char('h')));
        assert_eq!(app.range, app::RangeKind::Weekly);
        app.handle_key(&db, key(KeyCode::Char('h')));
        assert_eq!(app.range, app::RangeKind::Daily);
    }

    #[test]
    fn daily_charts_split_topics_tasks_and_show_24h_focus_hours() {
        let db = temp_db();
        let repo = Repo::new(&db.con);
        let today = Local::now().date_naive();
        // Theory: 2 topics (one complete, one incomplete) and 2/3 tasks done.
        let theory = repo.create_topic("theoretical", "Algorithms", "").unwrap();
        let ts = repo.create_subtopic(&theory, "Sorting", "").unwrap();
        let done = repo.create_task(&ts, "Merge sort", today, "").unwrap();
        repo.set_task_completed(&done, true).unwrap();
        repo.create_task(&ts, "Quick sort", today, "").unwrap();
        let rel = repo.create_topic("theoretical", "Relativity", "").unwrap();
        let rf = repo.create_subtopic(&rel, "Frames", "").unwrap();
        let lorentz = repo.create_task(&rf, "Lorentz", today, "").unwrap();
        repo.set_task_completed(&lorentz, true).unwrap();
        // Tech: 1 open topic with 1/2 tasks done.
        let tech = repo.create_topic("technical", "Rust", "").unwrap();
        let rs = repo.create_subtopic(&tech, "Ownership", "").unwrap();
        repo.create_task(&rs, "Borrow rules", today, "").unwrap();
        let cargo = repo.create_task(&rs, "Cargo", today, "").unwrap();
        repo.set_task_completed(&cargo, true).unwrap();
        // Soft: 1 complete topic and 1/1 task done.
        let soft = repo.create_topic("soft_skills", "Comms", "").unwrap();
        let ss = repo.create_subtopic(&soft, "Listening", "").unwrap();
        let listen = repo.create_task(&ss, "Practice", today, "").unwrap();
        repo.set_task_completed(&listen, true).unwrap();
        repo.add_usage(today, 21600).unwrap(); // 6 hours = 25% of the 24h day

        let mut app = App::new(&db).unwrap();
        app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE));
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        let mut hits = Hitboxes::default();
        terminal.draw(|f| ui::draw(f, &mut app, &mut hits)).unwrap();
        let buf = terminal.backend().buffer().clone();
        let text: String = (0..30).map(|y| (0..100).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>().join("\n");
        let lines: Vec<&str> = text.lines().collect();
        let comp_row = lines.iter().position(|l| l.contains("┌ Completions"))
            .unwrap_or_else(|| panic!("Completions panel missing in daily view:\n{text}"));
        let box_x = lines[comp_row].chars().position(|c| c == '┌').unwrap();
        let comp_end = (comp_row + 1..lines.len())
            .find(|&y| lines[y].chars().nth(box_x) == Some('└'))
            .unwrap_or(lines.len());
        let comp_lines: Vec<&str> = lines[comp_row + 1..comp_end].to_vec();
        let comp_panel = comp_lines.join("\n");
        assert!(lines[comp_row].contains("By topics") || comp_panel.contains("By topics"),
            "Completions must show 'By topics' subheading:\n{text}");
        let divider = comp_lines.iter().position(|l| l.contains("By tasks"))
            .unwrap_or_else(|| panic!("Completions box must have 'By tasks' subheading:\n{text}"));
        let upper = &comp_lines[..divider];
        let lower = &comp_lines[divider + 1..];
        let urow = |cat: &str| -> &str {
            upper.iter().find(|l| l.contains(cat))
                .unwrap_or_else(|| panic!("upper half missing {cat}:\n{text}"))
        };
        let lrow = |cat: &str| -> &str {
            lower.iter().find(|l| l.contains(cat))
                .unwrap_or_else(|| panic!("lower half missing {cat}:\n{text}"))
        };
        // Upper half: categories labelled the same, numbers based on topics.
        assert!(urow("Theory").contains("1/2 (50%)"), "Theory topics 1/2:\n{text}");
        assert!(urow("Tech").contains("0/1 (0%)"), "Tech topics 0/1:\n{text}");
        assert!(urow("Soft").contains("1/1 (100%)"), "Soft topics 1/1:\n{text}");
        // Lower half: same category labels, numbers based on tasks.
        assert!(lrow("Theory").contains("2/3 (67%)"), "Theory tasks 2/3:\n{text}");
        assert!(lrow("Tech").contains("1/2 (50%)"), "Tech tasks 1/2:\n{text}");
        assert!(lrow("Soft").contains("1/1 (100%)"), "Soft tasks 1/1:\n{text}");

        assert!(text.contains("Focus hours") && !text.contains("Focused minutes"),
            "daily focus panel must be titled Focus hours:\n{text}");
        assert!(text.contains("6.0h/24h · 25%") || text.contains("6.0h / 24h · 25%"),
            "daily focus donut must show hours across the 24h day and percent:\n{text}");
        assert!(!text.contains("360m"), "focus panel must not show minutes:\n{text}");

        // Horizontal bars: gray track + green completion overlay, and longer bars.
        let track = crate::theme::track();
        let good = crate::theme::good();
        let mut overlapped_rows = 0;
        let mut bar_rows = 0;
        for y in 0..30 {
            let has_track = (0..100).any(|x| buf[(x, y)].symbol() == "█" && buf[(x, y)].fg == track);
            let has_good = (0..100).any(|x| buf[(x, y)].symbol() == "█" && buf[(x, y)].fg == good);
            if has_track && has_good { overlapped_rows += 1; }
            if has_track || has_good { bar_rows += 1; }
        }
        assert!(overlapped_rows >= 2,
            "partial category bars must overlap gray track with green fill");
        assert!(bar_rows >= 6, "both halves must render three category bars ({bar_rows})");
        let longest_bar = comp_lines.iter()
            .map(|l| l.split(|c| c != '█').map(|s| s.chars().count()).max().unwrap_or(0))
            .max()
            .unwrap_or(0);
        assert!(longest_bar >= 4, "completion bars must be visible ({longest_bar} cols)");

        // The focus-hours gauge draws a filled braille arc (25% of the 24h ring).
        let accent = crate::theme::accent();
        let has_focus_arc = (0..30).any(|y| (0..100).any(|x| {
            let cell = &buf[(x, y)];
            cell.fg == accent && cell.symbol().chars().next()
                .map(|ch| ('\u{2800}'..='\u{28ff}').contains(&ch)).unwrap_or(false)
        }));
        assert!(has_focus_arc, "focus-hours panel must render a filled donut arc:\n{text}");
    }

    #[test]
    fn category_share_centres_pie_and_puts_legend_on_top() {
        let db = temp_db();
        let repo = Repo::new(&db.con);
        let today = Local::now().date_naive();
        for (cat, title) in [("theoretical", "Theory"), ("technical", "Rust"), ("soft_skills", "Comms")] {
            let tid = repo.create_topic(cat, title, "").unwrap();
            let sid = repo.create_subtopic(&tid, "Core", "").unwrap();
            repo.create_task(&sid, "Read", today, "").unwrap(); // open topic -> share value 1
        }
        let mut app = App::new(&db).unwrap();
        for (w, h) in [(100u16, 30u16), (80, 24)] {
            let (text, _) = render(&mut app, w, h);
            let lines: Vec<Vec<char>> = text.lines().map(|l| l.chars().collect()).collect();
            let title_row = lines.iter().position(|l| l.iter().collect::<String>().contains("Category share"))
                .unwrap_or_else(|| panic!("Category share panel missing at {w}x{h}"));
            let title_col = lines[title_row].windows(14)
                .position(|w| w.iter().collect::<String>() == "Category share")
                .unwrap();
            let left = lines[title_row][..title_col].iter().rposition(|c| *c == '┌')
                .unwrap_or_else(|| panic!("left border missing at {w}x{h}"));
            let right = title_col + lines[title_row][title_col..].iter().position(|c| *c == '┐')
                .unwrap_or_else(|| panic!("right border missing at {w}x{h}"));
            let mut legend = String::new();
            let mut legend_rows = 0;
            let mut pie_rows = 0;
            for row in &lines[title_row + 1..] {
                if row.get(left) == Some(&'└') { break; }
                let seg = &row[left + 1..right];
                let has_braille = seg.iter().any(|c| ('\u{2800}'..='\u{28ff}').contains(c));
                if !has_braille && pie_rows == 0 {
                    let seg_s: String = seg.iter().collect();
                    let lead = seg_s.chars().take_while(|c| *c == ' ').count();
                    let trail = seg_s.chars().rev().take_while(|c| *c == ' ').count();
                    assert!(lead.abs_diff(trail) <= 1,
                        "legend not centred at {w}x{h}: {seg_s:?}");
                    legend.push_str(&seg_s);
                    legend.push(' ');
                    legend_rows += 1;
                    continue;
                }
                let cols: Vec<usize> = seg.iter().enumerate()
                    .filter(|(_, c)| ('\u{2800}'..='\u{28ff}').contains(c))
                    .map(|(i, _)| i).collect();
                if cols.is_empty() { continue; }
                pie_rows += 1;
                let lo = *cols.iter().min().unwrap();
                let right_gap = seg.len() - 1 - cols.iter().max().unwrap();
                assert!(lo.abs_diff(right_gap) <= 1,
                    "donut off-centre at {w}x{h}: left gap {lo}, right gap {right_gap}");
            }
            assert!(legend_rows >= 1 && pie_rows >= 1,
                "donut and legend must both render at {w}x{h}: legend_rows={legend_rows}, pie_rows={pie_rows}");
            assert_eq!(legend.matches('●').count(), 3,
                "all categories in legend at {w}x{h}: {legend:?}");
            assert_eq!(legend.matches(|c: char| c.is_ascii_digit()).count(), 3,
                "legend must show raw counts per category at {w}x{h}: {legend:?}");
            assert!(!legend.contains('%'),
                "legend must not show percentages at {w}x{h}: {legend:?}");
            if h >= 30 {
                assert!(pie_rows >= 2, "donut must render below the legend at {w}x{h}");
            }
        }
    }

    #[test]
    fn modal_text_fields_show_visible_cursor() {
        use ratatui::backend::Backend;
        let db = temp_db();
        let mut app = App::new(&db).unwrap();
        app.set_page(&db, app::Page::Board);
        let key = |code: KeyCode| crossterm::event::KeyEvent::new(code, KeyModifiers::NONE);
        app.handle_key(&db, key(KeyCode::Char('a')));
        for c in "Rust".chars() { app.handle_key(&db, key(KeyCode::Char(c))); }
        assert!(app.modal.is_some());

        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        let mut hits = Hitboxes::default();
        terminal.draw(|f| ui::draw(f, &mut app, &mut hits)).unwrap();
        let buf = terminal.backend().buffer().clone();
        let text: String = (0..30).map(|y| (0..100).map(|x| buf[(x, y)].symbol()).collect::<String>()).collect::<Vec<_>>().join("\n");
        assert!(text.contains("Title: Rust▌"), "active field cursor glyph missing");
        assert!(text.contains("next field") && text.contains("save / apply"), "modal shortcuts missing");
        let pos = terminal.backend_mut().get_cursor_position().unwrap();
        assert_eq!((pos.x, pos.y), (26, 12), "terminal cursor must be placed on the active field");

        // Tab moves the visible cursor to the next field and it follows typing.
        app.handle_key(&db, key(KeyCode::Tab));
        for c in "note".chars() { app.handle_key(&db, key(KeyCode::Char(c))); }
        terminal.draw(|f| ui::draw(f, &mut app, &mut hits)).unwrap();
        let buf = terminal.backend().buffer().clone();
        let text: String = (0..30).map(|y| (0..100).map(|x| buf[(x, y)].symbol()).collect::<String>()).collect::<Vec<_>>().join("\n");
        assert!(text.contains("Desc : note▌"), "cursor must follow Tab to the next field");
        assert!(!text.contains("Title: Rust▌"), "previous field must lose the cursor");
        let pos = terminal.backend_mut().get_cursor_position().unwrap();
        assert_eq!((pos.x, pos.y), (26, 13), "terminal cursor must move with the active field");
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
        let tasks = Repo::new(&db.con).list_tasks_for_topic(&tid).unwrap();
        assert_eq!(tasks.iter().find(|(sub, t)| sub == &sid && t.title == "Read book").unwrap().1.status, "completed");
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
        assert_eq!(stats.today_seconds, 3600);
        assert_eq!(stats.completed_scheduled, 1);
        assert_eq!(stats.series.len(), (e - s).num_days() as usize + 1);
        let buckets = repo::bucket_series(&stats.series, 10);
        assert!(buckets.len() <= 10);
        assert_eq!(buckets.iter().map(|(_, v)| *v).sum::<i64>(), 3600);
    }

    #[test]
    #[ignore = "diagnostic: prints per-operation timings"]
    fn perf_probe() {
        use std::time::Instant;
        let db = temp_db();
        let repo = Repo::new(&db.con);
        let today = Local::now().date_naive();
        for i in 0..12 {
            let cat = ["theoretical", "technical", "soft_skills"][i % 3];
            let tid = repo.create_topic(cat, &format!("Topic {i}"), "").unwrap();
            for j in 0..3 {
                let sid = repo.create_subtopic(&tid, &format!("Sub {j}"), "").unwrap();
                for k in 0..4 {
                    let t = repo.create_task(&sid, &format!("Task {k}"), today - chrono::Duration::days((i + k) as i64 % 9), "").unwrap();
                    if k % 2 == 0 { repo.set_task_completed(&t, true).unwrap(); }
                }
            }
            repo.add_usage(today - chrono::Duration::days(i as i64 % 20), 1800 + i as i64 * 300).unwrap();
        }
        let t0 = Instant::now();
        let mut app = App::new(&db).unwrap();
        println!("App::new: {:?}", t0.elapsed());
        let key = |code: KeyCode| crossterm::event::KeyEvent::new(code, KeyModifiers::NONE);
        // draw timings
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        let mut hits = Hitboxes::default();
        let t = Instant::now();
        for _ in 0..20 { terminal.draw(|f| ui::draw(f, &mut app, &mut hits)).unwrap(); }
        println!("draw dashboard x20: {:?}", t.elapsed());
        // range switches
        for r in [KeyCode::Char('4'), KeyCode::Char('3'), KeyCode::Char('2'), KeyCode::Char('1')] {
            let t = Instant::now();
            app.handle_key(&db, key(r));
            println!("range {:?}: {:?}", r, t.elapsed());
        }
        let t = Instant::now();
        app.handle_key(&db, key(KeyCode::F(2)));
        println!("open Board: {:?}", t.elapsed());
        let t = Instant::now();
        for _ in 0..10 { app.handle_key(&db, key(KeyCode::Down)); }
        println!("10x board nav: {:?}", t.elapsed());
        let t = Instant::now();
        let tid = app.topics.iter().find(|t| t.category == "technical").unwrap().id.clone();
        app.open_detail(&db, tid);
        println!("open Detail: {:?}", t.elapsed());
        let t = Instant::now();
        for _ in 0..10 { app.handle_key(&db, key(KeyCode::Down)); }
        println!("10x detail nav: {:?}", t.elapsed());
        let t = Instant::now();
        app.handle_key(&db, key(KeyCode::Char(' ')));
        println!("toggle task: {:?}", t.elapsed());
        let t = Instant::now();
        app.handle_key(&db, key(KeyCode::Esc));
        app.handle_key(&db, key(KeyCode::Char('a')));
        for c in "some topic title".chars() { app.handle_key(&db, key(KeyCode::Char(c))); }
        println!("open modal + type: {:?}", t.elapsed());
        let t = Instant::now();
        terminal.draw(|f| ui::draw(f, &mut app, &mut hits)).unwrap();
        app.handle_key(&db, key(KeyCode::Enter));
        println!("save topic: {:?}", t.elapsed());
        let t = Instant::now();
        for _ in 0..20 { terminal.draw(|f| ui::draw(f, &mut app, &mut hits)).unwrap(); }
        println!("draw board x20: {:?}", t.elapsed());
    }

    #[test]
    fn corrupt_backup_falls_back_to_fresh_db() {
        let dir = std::env::temp_dir().join(format!("pt_corrupt_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("backups")).unwrap();
        std::fs::write(dir.join("backups/garbage.sqlite"), b"not a database").unwrap();
        std::fs::write(dir.join("app.sqlite"), b"corrupt main database").unwrap();
        let db = Database::open(dir.join("app.sqlite")).unwrap();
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
        let db = Database::open(dir.join("test.sqlite")).unwrap();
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
        app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE));
        for (name, w, h) in [("tui_dashboard_daily", 100, 30), ("tui_dashboard_daily_small", 80, 24)] {
            std::fs::write(format!("/tmp/opencode/{name}.txt"), frame(&mut app, w, h)).unwrap();
        }
        app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::F(2), KeyModifiers::NONE));
        std::fs::write("/tmp/opencode/tui_board.txt", frame(&mut app, 100, 30)).unwrap();
        let tid = app.topics.iter().find(|t| t.category == "technical").unwrap().id.clone();
        app.open_detail(&db, tid);
        std::fs::write("/tmp/opencode/tui_detail.txt", frame(&mut app, 100, 30)).unwrap();
        std::fs::write("/tmp/opencode/tui_detail_small.txt", frame(&mut app, 80, 24)).unwrap();
        app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
        for c in "Distributed Systems".chars() {
            app.handle_key(&db, crossterm::event::KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        std::fs::write("/tmp/opencode/tui_modal.txt", frame(&mut app, 100, 30)).unwrap();
        std::fs::write("/tmp/opencode/tui_modal_small.txt", frame(&mut app, 80, 24)).unwrap();
    }
}
