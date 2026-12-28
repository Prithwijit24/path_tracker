use anyhow::Result;
use chrono::NaiveDate;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use std::time::{Duration, Instant};

use crate::clock::{ist_now_naive, ist_today, UsageTracker};
use crate::db::Database;
use crate::repo::{range_bounds, Book, DashboardStats, Repo, Subtopic, Task, Topic, CATEGORIES};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DetailFocus { Subtopics, Tasks }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DashPane { Today, Overdue }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page { Dashboard, Board, Detail }
impl Page {
    pub const ALL: [Page; 2] = [Page::Dashboard, Page::Board];
    pub fn label(&self) -> &'static str {
        match self { Page::Dashboard => "Dashboard", Page::Board => "Board", Page::Detail => "Detail" }
    }
    pub fn key_hint(&self) -> &'static str {
        match self { Page::Dashboard => "F1", Page::Board => "F2", Page::Detail => "" }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RangeKind { Daily, Weekly, Monthly, Yearly, Custom }
impl RangeKind {
    pub const ALL: [RangeKind; 5] = [Self::Daily, Self::Weekly, Self::Monthly, Self::Yearly, Self::Custom];
    pub fn key(&self) -> &'static str {
        match self { Self::Daily=>"daily", Self::Weekly=>"weekly", Self::Monthly=>"monthly", Self::Yearly=>"yearly", Self::Custom=>"custom" }
    }
    pub fn label(&self) -> &'static str {
        match self { Self::Daily=>"Daily", Self::Weekly=>"Weekly", Self::Monthly=>"Monthly", Self::Yearly=>"Yearly", Self::Custom=>"Custom" }
    }
}

#[derive(Clone, Debug)]
pub enum Modal {
    AddTopic { category: String, title: String, desc: String, field: usize },
    EditTopic { id: String, category: String, title: String, desc: String, field: usize },
    AddSubtopic { topic_id: String, title: String, desc: String, field: usize },
    EditSubtopic { id: String, title: String, desc: String, field: usize },
    AddTask { subtopic_id: String, title: String, date: String, notes: String, field: usize },
    EditTask { id: String, title: String, date: String, notes: String, field: usize },
    ConfirmDelete { kind: String, id: String, label: String, detail: String },
    AddBook { title: String },
    EditBook { id: String, title: String },
    CustomRange { start: String, end: String, field: usize },
    Help,
    Info { title: String, body: String },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModalAction { Save, Cancel, Confirm, Deny, Close }

/// Hit regions rebuilt every frame; cleared centrally by `ui::draw`.
#[derive(Default)]
pub struct Hitboxes {
    pub tabs: Vec<(Rect, Page)>,
    pub pause_btn: Rect,
    pub backup_btn: Rect,
    pub range_tabs: Vec<(Rect, RangeKind)>,
    pub column_headers: Vec<(Rect, usize)>,
    pub add_topic: Vec<(Rect, String)>,
    pub topic_cards: Vec<(Rect, String, usize)>,
    pub back_btn: Rect,
    pub add_sub_btn: Rect,
    pub sub_items: Vec<(Rect, usize)>,
    pub task_toggle: Vec<(Rect, String)>,
    pub task_edit: Vec<(Rect, String)>,
    pub task_del: Vec<(Rect, String)>,
    pub dash_panes: Vec<(Rect, usize, DashPane)>,
    pub blur_btn: Rect,
    pub book_add_btn: Rect,
    pub book_list: Rect,
    pub book_edit: Vec<(Rect, String)>,
    pub book_del: Vec<(Rect, String)>,
    pub modal_buttons: Vec<(Rect, ModalAction)>,
}

pub fn in_rect(r: Rect, col: u16, row: u16) -> bool {
    r.width > 0 && r.height > 0 && col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height
}

pub struct App {
    pub page: Page,
    pub range: RangeKind,
    pub custom_start: NaiveDate,
    pub custom_end: NaiveDate,
    pub topics: Vec<Topic>,
    pub books: Vec<Book>,
    pub book_scroll: usize,
    pub sel_col: usize,
    pub sel_topic: [usize; 3],
    pub board_scroll: [usize; 3],
    pub detail_topic: Option<Topic>,
    pub subtopics: Vec<Subtopic>,
    pub tasks_by_sub: Vec<Vec<Task>>,
    pub detail_focus: DetailFocus,
    pub sel_sub: usize,
    pub sub_scroll: usize,
    pub sel_task: usize,
    pub task_scroll: usize,
    pub dashboard: DashboardStats,
    pub dashboard_dirty: bool,
    pub dash_focus_cat: usize,
    pub dash_focus_pane: DashPane,
    pub dash_today_scroll: [usize; 3],
    pub dash_overdue_scroll: [usize; 3],
    pub tracker: UsageTracker,
    pub session_id: String,
    pub last_flush: Instant,
    pub status: String,
    pub modal: Option<Modal>,
    pub should_quit: bool,
    pub screen_blurred: bool,
    pub last_click: Option<(Instant, u16, u16)>,
}

impl App {
    pub fn new(db: &Database) -> Result<Self> {
        let repo = Repo::new(&db.con);
        let today = ist_today();
        let base = repo.get_usage(today).unwrap_or(0);
        let session_id = repo.start_session().unwrap_or_else(|_| uuid::Uuid::new_v4().to_string());
        let mut app = Self {
            page: Page::Dashboard,
            range: RangeKind::Daily,
            custom_start: today - chrono::Duration::days(6),
            custom_end: today,
            topics: Vec::new(), books: Vec::new(), book_scroll: 0, sel_col: 1, sel_topic: [0, 0, 0], board_scroll: [0, 0, 0],
            detail_topic: None, subtopics: Vec::new(), tasks_by_sub: Vec::new(),
            detail_focus: DetailFocus::Tasks,
            sel_sub: 0, sub_scroll: 0, sel_task: 0, task_scroll: 0,
            dashboard: DashboardStats::default(), dashboard_dirty: true,
            dash_focus_cat: 0, dash_focus_pane: DashPane::Today,
            dash_today_scroll: [0; 3], dash_overdue_scroll: [0; 3],
            tracker: UsageTracker::new(base), session_id, last_flush: Instant::now(),
            status: "Ready · Tab cycles views · ? shows all keys".into(),
            modal: db.recovered_message.as_ref().map(|m| Modal::Info { title: "Recovered database".into(), body: m.clone() }),
            should_quit: false, screen_blurred: false, last_click: None,
        };
        app.refresh_all(db);
        Ok(app)
    }

    // ---------- targeted refreshes (no wasted dashboard query on board nav) ----------
    pub fn refresh_all(&mut self, db: &Database) {
        self.refresh_topics(db);
        self.refresh_books(db);
        self.refresh_dashboard(db);
        self.refresh_detail(db);
    }
    pub fn refresh_books(&mut self, db: &Database) {
        match Repo::new(&db.con).list_books() {
            Ok(b) => {
                self.books = b;
                let max = self.books.len().saturating_sub(1);
                if self.book_scroll > max { self.book_scroll = max; }
            }
            Err(e) => self.status = format!("DB error loading books: {e}"),
        }
    }
    pub fn refresh_topics(&mut self, db: &Database) {
        match Repo::new(&db.con).list_topics(None) {
            Ok(t) => {
                self.topics = t;
                for col in 0..3 {
                    let count = self.topics.iter().filter(|t| t.category == CATEGORIES[col]).count();
                    if count == 0 { self.sel_topic[col] = 0; }
                    else if self.sel_topic[col] >= count { self.sel_topic[col] = count - 1; }
                }
            }
            Err(e) => self.status = format!("DB error loading topics: {e}"),
        }
    }
    pub fn refresh_dashboard(&mut self, db: &Database) {
        let (s, e) = self.current_range();
        match Repo::new(&db.con).dashboard_stats(s, e) {
            Ok(d) => { self.dashboard = d; self.dashboard_dirty = false; }
            Err(err) => self.status = format!("DB error loading dashboard: {err}"),
        }
    }
    pub fn refresh_detail(&mut self, db: &Database) {
        let Some(id) = self.detail_topic.as_ref().map(|t| t.id.clone()) else { return; };
        match Repo::new(&db.con).get_topic(&id) {
            Ok(Some(topic)) => {
                self.detail_topic = Some(topic);
                self.load_detail_children(db);
            }
            Ok(None) => { self.detail_topic = None; self.subtopics.clear(); self.tasks_by_sub.clear(); self.page = Page::Board; }
            Err(e) => self.status = format!("DB error loading detail: {e}"),
        }
    }

    pub fn current_range(&self) -> (NaiveDate, NaiveDate) {
        let today = ist_today();
        range_bounds(self.range.key(), Some(self.custom_start), Some(self.custom_end), today)
            .unwrap_or((today, today))
    }

    pub fn flush_clock(&mut self, db: &Database) {
        let repo = Repo::new(&db.con);
        let (range_start, range_end) = self.current_range();
        for (day, secs) in self.tracker.drain_unflushed() {
            if repo.add_usage(day, secs).is_ok() {
                // Keep the dashboard live in memory instead of re-running queries on the UI thread.
                if day >= range_start && day <= range_end {
                    self.dashboard.total_seconds += secs;
                    if let Some(p) = self.dashboard.series.iter_mut().find(|p| p.date == day) {
                        p.seconds += secs;
                    }
                }
            }
        }
        self.last_flush = Instant::now();
    }

    /// Advance clock and periodic flush. Returns true if the screen needs a redraw.
    pub fn tick(&mut self, db: &Database) -> bool {
        let changed = self.tracker.tick(ist_now_naive());
        if self.last_flush.elapsed() >= Duration::from_secs(15) {
            self.flush_clock(db);
        }
        changed
    }

    fn selected_topic_id(&self) -> Option<String> {
        self.selected_topic().map(|t| t.id.clone())
    }
    fn selected_topic(&self) -> Option<Topic> {
        let cat = CATEGORIES[self.sel_col];
        let list: Vec<&Topic> = self.topics.iter().filter(|t| t.category == cat).collect();
        list.get(self.sel_topic[self.sel_col]).map(|t| (*t).clone())
    }

    pub fn open_detail(&mut self, db: &Database, topic_id: String) {
        // Prefer the already-loaded topic card; only hit the DB if it isn't cached.
        self.detail_topic = self.topics.iter().find(|t| t.id == topic_id).cloned()
            .or_else(|| Repo::new(&db.con).get_topic(&topic_id).ok().flatten());
        self.sel_sub = 0; self.sub_scroll = 0; self.sel_task = 0; self.task_scroll = 0;
        self.detail_focus = DetailFocus::Tasks;
        self.page = Page::Detail;
        self.load_detail_children(db);
    }

    fn load_detail_children(&mut self, db: &Database) {
        let Some(id) = self.detail_topic.as_ref().map(|t| t.id.clone()) else { return; };
        let repo = Repo::new(&db.con);
        self.subtopics = repo.list_subtopics(&id).unwrap_or_default();
        let mut by_sub: std::collections::HashMap<String, Vec<Task>> = std::collections::HashMap::new();
        for (sid, task) in repo.list_tasks_for_topic(&id).unwrap_or_default() {
            by_sub.entry(sid).or_default().push(task);
        }
        self.tasks_by_sub = self.subtopics.iter()
            .map(|s| by_sub.remove(&s.id).unwrap_or_default()).collect();
        if self.subtopics.is_empty() {
            self.sel_sub = 0;
            self.detail_focus = DetailFocus::Subtopics;
        } else if self.sel_sub >= self.subtopics.len() {
            self.sel_sub = self.subtopics.len() - 1;
        }
        let tlen = self.tasks_by_sub.get(self.sel_sub).map(|v| v.len()).unwrap_or(0);
        if self.sel_task >= tlen { self.sel_task = tlen.saturating_sub(1); }
    }

    pub fn set_page(&mut self, db: &Database, page: Page) {
        if page == Page::Detail && self.detail_topic.is_none() { return; }
        self.page = page;
        match page {
            Page::Dashboard => { if self.dashboard_dirty { self.refresh_dashboard(db); } }
            Page::Board => {} // topics are kept current by every mutation
            Page::Detail => self.refresh_detail(db),
        }
    }

    fn cycle_page(&mut self, db: &Database, forward: bool) {
        let idx = Page::ALL.iter().position(|p| *p == self.page).unwrap_or(0);
        let next = if forward { (idx + 1) % 2 } else { (idx + 1) % 2 };
        self.set_page(db, Page::ALL[next]);
    }

    // ---------- keyboard ----------
    pub fn handle_key(&mut self, db: &Database, key: KeyEvent) {
        if key.kind != KeyEventKind::Press { return; }
        if self.screen_blurred {
            if key.code == KeyCode::Char('g') { self.screen_blurred = false; }
            return;
        }
        if let Some(modal) = self.modal.clone() {
            self.handle_modal_key(db, key, modal);
            return;
        }
        match key.code {
            KeyCode::Char('g') => { self.screen_blurred = true; }
            KeyCode::Char('q') | KeyCode::Esc => {
                if key.code == KeyCode::Esc && self.page == Page::Detail { self.set_page(db, Page::Board); }
                else if key.code == KeyCode::Char('q') { self.should_quit = true; }
            }
            KeyCode::Char('?') => { self.modal = Some(Modal::Help); }
            KeyCode::Char('p') => { self.tracker.toggle_pause(); self.status = if self.tracker.paused { "Clock paused.".into() } else { "Clock resumed.".into() }; }
            KeyCode::Char('b') => self.do_backup(db),
            KeyCode::Tab => self.cycle_page(db, true),
            KeyCode::BackTab => self.cycle_page(db, false),
            KeyCode::F(1) => self.set_page(db, Page::Dashboard),
            KeyCode::F(2) => self.set_page(db, Page::Board),
            KeyCode::Char('1') if self.page == Page::Dashboard => self.set_range(db, RangeKind::Daily),
            KeyCode::Char('2') if self.page == Page::Dashboard => self.set_range(db, RangeKind::Weekly),
            KeyCode::Char('3') if self.page == Page::Dashboard => self.set_range(db, RangeKind::Monthly),
            KeyCode::Char('4') if self.page == Page::Dashboard => self.set_range(db, RangeKind::Yearly),
            KeyCode::Char('5') if self.page == Page::Dashboard => self.open_custom_range(),
            _ => match self.page {
                Page::Dashboard => self.handle_dashboard_key(db, key),
                Page::Board => self.handle_board_key(db, key),
                Page::Detail => self.handle_detail_key(db, key),
            },
        }
    }

    fn set_range(&mut self, db: &Database, rk: RangeKind) {
        self.range = rk;
        self.refresh_dashboard(db);
    }
    fn open_custom_range(&mut self) {
        self.modal = Some(Modal::CustomRange { start: self.custom_start.to_string(), end: self.custom_end.to_string(), field: 0 });
    }

    fn handle_dashboard_key(&mut self, db: &Database, key: KeyEvent) {
        match key.code {
            KeyCode::Char('a') => self.modal = Some(Modal::AddBook { title: String::new() }),
            KeyCode::Char('r') => { self.refresh_dashboard(db); self.status = "Dashboard refreshed.".into(); }
            KeyCode::Char('l') => {
                let i = RangeKind::ALL.iter().position(|r| *r == self.range).unwrap_or(0);
                let next = RangeKind::ALL[(i + 1) % 5];
                if next == RangeKind::Custom { self.open_custom_range(); } else { self.set_range(db, next); }
            }
            KeyCode::Char('h') => {
                let i = RangeKind::ALL.iter().position(|r| *r == self.range).unwrap_or(0);
                self.set_range(db, RangeKind::ALL[(i + 4) % 5]);
            }
            KeyCode::Right => {
                self.dash_focus_cat = (self.dash_focus_cat + 1) % CATEGORIES.len();
            }
            KeyCode::Left => {
                self.dash_focus_cat = (self.dash_focus_cat + CATEGORIES.len() - 1) % CATEGORIES.len();
            }
            KeyCode::Enter => self.set_page(db, Page::Board),
            KeyCode::Char('[') => self.cycle_dash_focus(false),
            KeyCode::Char(']') => self.cycle_dash_focus(true),
            KeyCode::Up | KeyCode::Char('k') => self.scroll_dashboard(-1),
            KeyCode::Down | KeyCode::Char('j') => self.scroll_dashboard(1),
            KeyCode::PageUp => self.scroll_dashboard(-5),
            KeyCode::PageDown => self.scroll_dashboard(5),
            KeyCode::Home => *self.dash_scroll_mut() = 0,
            KeyCode::End => *self.dash_scroll_mut() = usize::MAX / 2,
            _ => {}
        }
    }

    fn dash_scroll_mut(&mut self) -> &mut usize {
        match self.dash_focus_pane {
            DashPane::Today => &mut self.dash_today_scroll[self.dash_focus_cat],
            DashPane::Overdue => &mut self.dash_overdue_scroll[self.dash_focus_cat],
        }
    }

    fn scroll_dashboard(&mut self, delta: i32) {
        let slot = self.dash_scroll_mut();
        if delta < 0 {
            *slot = slot.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            *slot = slot.saturating_add(delta as usize);
        }
    }

    fn cycle_dash_focus(&mut self, forward: bool) {
        let pane_idx = usize::from(self.dash_focus_pane == DashPane::Overdue);
        let total = CATEGORIES.len() * 2;
        let cur = self.dash_focus_cat * 2 + pane_idx;
        let next = if forward { (cur + 1) % total } else { (cur + total - 1) % total };
        self.dash_focus_cat = next / 2;
        self.dash_focus_pane = if next % 2 == 0 { DashPane::Today } else { DashPane::Overdue };
    }

    fn focus_dash_pane(&mut self, cat: usize, pane: DashPane) {
        self.dash_focus_cat = cat.min(CATEGORIES.len() - 1);
        self.dash_focus_pane = pane;
    }

    fn handle_board_key(&mut self, db: &Database, key: KeyEvent) {
        let cat = CATEGORIES[self.sel_col].to_string();
        let count = self.topics.iter().filter(|t| t.category == cat).count();
        match key.code {
            KeyCode::Left | KeyCode::Char('h') => {
                self.sel_col = (self.sel_col + 2) % 3;
                self.clamp_board_sel();
            }
            KeyCode::Right | KeyCode::Char('l') => {
                self.sel_col = (self.sel_col + 1) % 3;
                self.clamp_board_sel();
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if count > 0 {
                    let i = &mut self.sel_topic[self.sel_col];
                    *i = i.saturating_sub(1);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if count > 0 {
                    let i = &mut self.sel_topic[self.sel_col];
                    *i = (*i + 1).min(count - 1);
                }
            }
            KeyCode::Home => { self.sel_topic[self.sel_col] = 0; }
            KeyCode::End => { self.sel_topic[self.sel_col] = count.saturating_sub(1); }
            KeyCode::Enter => { if let Some(id) = self.selected_topic_id() { self.open_detail(db, id); } }
            KeyCode::Char('a') => self.modal = Some(Modal::AddTopic { category: cat, title: String::new(), desc: String::new(), field: 0 }),
            KeyCode::Char('e') => {
                if let Some(t) = self.selected_topic() {
                    self.modal = Some(Modal::EditTopic { id: t.id, category: t.category, title: t.title, desc: t.description, field: 0 });
                }
            }
            KeyCode::Char('d') => {
                if let Some(t) = self.selected_topic() {
                    self.modal = Some(Modal::ConfirmDelete {
                        kind: "topic".into(), id: t.id, label: t.title,
                        detail: format!("Deletes {} subtopic(s) and {} task(s).", t.subtopic_count, t.task_total),
                    });
                }
            }
            _ => {}
        }
    }

    fn handle_detail_key(&mut self, db: &Database, key: KeyEvent) {
        match key.code {
            KeyCode::Char('a') => {
                if let Some(sub) = self.subtopics.get(self.sel_sub) {
                    self.modal = Some(Modal::AddTask { subtopic_id: sub.id.clone(), title: String::new(), date: ist_today().to_string(), notes: String::new(), field: 0 });
                } else if let Some(t) = &self.detail_topic {
                    self.modal = Some(Modal::AddSubtopic { topic_id: t.id.clone(), title: String::new(), desc: String::new(), field: 0 });
                }
            }
            KeyCode::Char('s') => {
                if let Some(t) = &self.detail_topic {
                    self.modal = Some(Modal::AddSubtopic { topic_id: t.id.clone(), title: String::new(), desc: String::new(), field: 0 });
                }
            }
            KeyCode::Char('e') | KeyCode::Char('E') => match self.detail_focus {
                DetailFocus::Subtopics => {
                    if let Some(sub) = self.subtopics.get(self.sel_sub) {
                        self.modal = Some(Modal::EditSubtopic { id: sub.id.clone(), title: sub.title.clone(), desc: sub.description.clone(), field: 0 });
                    }
                }
                DetailFocus::Tasks => {
                    if let Some(task) = self.current_task() {
                        self.modal = Some(Modal::EditTask { id: task.id.clone(), title: task.title.clone(), date: task.task_date.to_string(), notes: task.notes.clone(), field: 0 });
                    }
                }
            },
            KeyCode::Char('d') | KeyCode::Char('D') => match self.detail_focus {
                DetailFocus::Subtopics => {
                    if let Some(sub) = self.subtopics.get(self.sel_sub) {
                        self.modal = Some(Modal::ConfirmDelete { kind: "subtopic".into(), id: sub.id.clone(), label: sub.title.clone(), detail: format!("Deletes {} task(s).", sub.task_total) });
                    }
                }
                DetailFocus::Tasks => {
                    if let Some(task) = self.current_task() {
                        self.modal = Some(Modal::ConfirmDelete { kind: "task".into(), id: task.id.clone(), label: task.title.clone(), detail: "This cannot be undone.".into() });
                    }
                }
            },
            KeyCode::Char(' ') | KeyCode::Char('x') => {
                if let Some(task) = self.current_task() {
                    let done = task.status != "completed";
                    match Repo::new(&db.con).set_task_completed(&task.id, done) {
                        Ok(_) => {
                            self.status = if done { "Task marked completed.".into() } else { "Task marked pending.".into() };
                            self.dashboard_dirty = true;
                            self.refresh_detail(db);
                            self.refresh_topics(db);
                        }
                        Err(e) => self.status = format!("Could not update task: {e}"),
                    }
                }
            }
            KeyCode::Up | KeyCode::Char('k') => match self.detail_focus {
                DetailFocus::Subtopics => self.move_sub_sel(-1),
                DetailFocus::Tasks => self.move_task_sel(-1),
            },
            KeyCode::Down | KeyCode::Char('j') => match self.detail_focus {
                DetailFocus::Subtopics => self.move_sub_sel(1),
                DetailFocus::Tasks => self.move_task_sel(1),
            },
            KeyCode::Home => match self.detail_focus {
                DetailFocus::Subtopics => { self.sel_sub = 0; self.sel_task = 0; self.task_scroll = 0; }
                DetailFocus::Tasks => self.sel_task = 0,
            },
            KeyCode::End => match self.detail_focus {
                DetailFocus::Subtopics => {
                    self.sel_sub = self.subtopics.len().saturating_sub(1);
                    self.sel_task = 0; self.task_scroll = 0;
                }
                DetailFocus::Tasks => {
                    self.sel_task = self.tasks_by_sub.get(self.sel_sub).map(|v| v.len()).unwrap_or(0).saturating_sub(1);
                }
            },
            KeyCode::Left | KeyCode::Char('h') => { self.detail_focus = DetailFocus::Subtopics; }
            KeyCode::Right | KeyCode::Char('l') => { self.detail_focus = DetailFocus::Tasks; }
            KeyCode::Enter => match self.detail_focus {
                DetailFocus::Subtopics => self.detail_focus = DetailFocus::Tasks,
                DetailFocus::Tasks => {}
            },
            _ => {}
        }
    }

    fn clamp_board_sel(&mut self) {
        let cat = CATEGORIES[self.sel_col];
        let count = self.topics.iter().filter(|t| t.category == cat).count();
        if count == 0 { self.sel_topic[self.sel_col] = 0; }
        else if self.sel_topic[self.sel_col] >= count { self.sel_topic[self.sel_col] = count - 1; }
    }

    fn move_sub_sel(&mut self, delta: i32) {
        let len = self.subtopics.len();
        if len == 0 { self.sel_sub = 0; return; }
        let next = (self.sel_sub as i32 + delta).clamp(0, len as i32 - 1) as usize;
        if next != self.sel_sub {
            self.sel_sub = next;
            self.sel_task = 0;
            self.task_scroll = 0;
        }
    }

    fn current_task(&self) -> Option<Task> {
        self.tasks_by_sub.get(self.sel_sub).and_then(|v| v.get(self.sel_task)).cloned()
    }
    fn current_subtask_by_id(&self, id: &str) -> Option<Task> {
        self.tasks_by_sub.iter().flatten().find(|t| t.id == id).cloned()
    }
    fn move_task_sel(&mut self, delta: i32) {
        let len = self.tasks_by_sub.get(self.sel_sub).map(|v| v.len()).unwrap_or(0);
        if len == 0 { self.sel_task = 0; return; }
        self.sel_task = (self.sel_task as i32 + delta).clamp(0, (len as i32) - 1) as usize;
        if self.sel_task < self.task_scroll { self.task_scroll = self.sel_task; }
    }

    pub fn do_backup(&mut self, db: &Database) {
        match db.backup() {
            Ok(path) => self.status = format!("Backup saved: {}", path.display()),
            Err(e) => self.status = format!("Backup failed: {e}"),
        }
    }

    // ---------- modal keyboard ----------
    fn handle_modal_key(&mut self, db: &Database, key: KeyEvent, modal: Modal) {
        // Single-line fields must stay on one modal row so the visible cursor stays accurate.
        const MAX_FIELD: usize = 60;
        const MAX_DATE: usize = 10;
        fn push_capped(s: &mut String, c: char, max: usize) {
            if s.chars().count() < max { s.push(c); }
        }
        if key.code == KeyCode::Esc { self.modal = None; self.status = "Cancelled.".into(); return; }
        match modal {
            Modal::Help | Modal::Info { .. } => {
                if matches!(key.code, KeyCode::Enter | KeyCode::Char(' ')) { self.modal = None; }
            }
            Modal::ConfirmDelete { kind, id, label, detail } => match key.code {
                KeyCode::Char('y') | KeyCode::Enter => self.apply_delete(db, &kind, &id, &label),
                KeyCode::Char('n') => { self.modal = None; self.status = "Delete cancelled.".into(); }
                _ => self.modal = Some(Modal::ConfirmDelete { kind, id, label, detail }),
            },
            Modal::AddBook { mut title } => match key.code {
                KeyCode::Backspace => { title.pop(); self.modal = Some(Modal::AddBook { title }); }
                KeyCode::Char(c) => { push_capped(&mut title, c, MAX_FIELD); self.modal = Some(Modal::AddBook { title }); }
                KeyCode::Enter => match Repo::new(&db.con).create_book(&title) {
                    Ok(_) => {
                        self.modal = None;
                        self.refresh_books(db);
                        self.status = "Book added.".into();
                    }
                    Err(e) => { self.status = e.to_string(); self.modal = Some(Modal::AddBook { title }); }
                },
                _ => self.modal = Some(Modal::AddBook { title }),
            },
            Modal::EditBook { id, mut title } => match key.code {
                KeyCode::Backspace => { title.pop(); self.modal = Some(Modal::EditBook { id, title }); }
                KeyCode::Char(c) => { push_capped(&mut title, c, MAX_FIELD); self.modal = Some(Modal::EditBook { id, title }); }
                KeyCode::Enter => match Repo::new(&db.con).update_book(&id, &title) {
                    Ok(_) => {
                        self.modal = None;
                        self.refresh_books(db);
                        self.status = "Book updated.".into();
                    }
                    Err(e) => { self.status = e.to_string(); self.modal = Some(Modal::EditBook { id, title }); }
                },
                _ => self.modal = Some(Modal::EditBook { id, title }),
            },
            Modal::CustomRange { mut start, mut end, mut field } => match key.code {
                KeyCode::Tab => { field = (field + 1) % 2; self.modal = Some(Modal::CustomRange { start, end, field }); }
                KeyCode::Backspace => { if field == 0 { start.pop(); } else { end.pop(); } self.modal = Some(Modal::CustomRange { start, end, field }); }
                KeyCode::Char(c) if c.is_ascii_digit() || c == '-' => {
                    if field == 0 { push_capped(&mut start, c, MAX_DATE); } else { push_capped(&mut end, c, MAX_DATE); }
                    self.modal = Some(Modal::CustomRange { start, end, field });
                }
                KeyCode::Enter => match (NaiveDate::parse_from_str(start.trim(), "%Y-%m-%d"), NaiveDate::parse_from_str(end.trim(), "%Y-%m-%d")) {
                    (Ok(s), Ok(e)) if e >= s => {
                        self.custom_start = s; self.custom_end = e;
                        self.modal = None; self.set_range(db, RangeKind::Custom);
                        self.status = "Custom range applied.".into();
                    }
                    (Ok(_), Ok(_)) => { self.status = "End date must be >= start date.".into(); self.modal = Some(Modal::CustomRange { start, end, field }); }
                    _ => { self.status = "Use YYYY-MM-DD for both dates.".into(); self.modal = Some(Modal::CustomRange { start, end, field }); }
                },
                _ => self.modal = Some(Modal::CustomRange { start, end, field }),
            },
            Modal::AddTopic { category, mut title, mut desc, mut field } => match key.code {
                KeyCode::Tab => { field = (field + 1) % 2; self.modal = Some(Modal::AddTopic { category, title, desc, field }); }
                KeyCode::Backspace => { if field == 0 { title.pop(); } else { desc.pop(); } self.modal = Some(Modal::AddTopic { category, title, desc, field }); }
                KeyCode::Char(c) => { if field == 0 { push_capped(&mut title, c, MAX_FIELD); } else { push_capped(&mut desc, c, MAX_FIELD); } self.modal = Some(Modal::AddTopic { category, title, desc, field }); }
                KeyCode::Enter => match Repo::new(&db.con).create_topic(&category, &title, &desc) {
                    Ok(_) => { self.after_mutation(db); self.status = "Topic added.".into(); }
                    Err(e) => { self.status = e.to_string(); self.modal = Some(Modal::AddTopic { category, title, desc, field }); }
                },
                _ => self.modal = Some(Modal::AddTopic { category, title, desc, field }),
            },
            Modal::EditTopic { id, category, mut title, mut desc, mut field } => match key.code {
                KeyCode::Tab => { field = (field + 1) % 2; self.modal = Some(Modal::EditTopic { id, category, title, desc, field }); }
                KeyCode::Backspace => { if field == 0 { title.pop(); } else { desc.pop(); } self.modal = Some(Modal::EditTopic { id, category, title, desc, field }); }
                KeyCode::Char(c) => { if field == 0 { push_capped(&mut title, c, MAX_FIELD); } else { push_capped(&mut desc, c, MAX_FIELD); } self.modal = Some(Modal::EditTopic { id, category, title, desc, field }); }
                KeyCode::Enter => match Repo::new(&db.con).update_topic(&id, &title, &desc, &category) {
                    Ok(_) => { self.after_mutation(db); self.status = "Topic updated.".into(); }
                    Err(e) => { self.status = e.to_string(); self.modal = Some(Modal::EditTopic { id, category, title, desc, field }); }
                },
                _ => self.modal = Some(Modal::EditTopic { id, category, title, desc, field }),
            },
            Modal::AddSubtopic { topic_id, mut title, mut desc, mut field } => match key.code {
                KeyCode::Tab => { field = (field + 1) % 2; self.modal = Some(Modal::AddSubtopic { topic_id, title, desc, field }); }
                KeyCode::Backspace => { if field == 0 { title.pop(); } else { desc.pop(); } self.modal = Some(Modal::AddSubtopic { topic_id, title, desc, field }); }
                KeyCode::Char(c) => { if field == 0 { push_capped(&mut title, c, MAX_FIELD); } else { push_capped(&mut desc, c, MAX_FIELD); } self.modal = Some(Modal::AddSubtopic { topic_id, title, desc, field }); }
                KeyCode::Enter => match Repo::new(&db.con).create_subtopic(&topic_id, &title, &desc) {
                    Ok(_) => { self.after_mutation(db); self.status = "Subtopic added.".into(); }
                    Err(e) => { self.status = e.to_string(); self.modal = Some(Modal::AddSubtopic { topic_id, title, desc, field }); }
                },
                _ => self.modal = Some(Modal::AddSubtopic { topic_id, title, desc, field }),
            },
            Modal::EditSubtopic { id, mut title, mut desc, mut field } => match key.code {
                KeyCode::Tab => { field = (field + 1) % 2; self.modal = Some(Modal::EditSubtopic { id, title, desc, field }); }
                KeyCode::Backspace => { if field == 0 { title.pop(); } else { desc.pop(); } self.modal = Some(Modal::EditSubtopic { id, title, desc, field }); }
                KeyCode::Char(c) => { if field == 0 { push_capped(&mut title, c, MAX_FIELD); } else { push_capped(&mut desc, c, MAX_FIELD); } self.modal = Some(Modal::EditSubtopic { id, title, desc, field }); }
                KeyCode::Enter => match Repo::new(&db.con).update_subtopic(&id, &title, &desc) {
                    Ok(_) => { self.after_mutation(db); self.status = "Subtopic updated.".into(); }
                    Err(e) => { self.status = e.to_string(); self.modal = Some(Modal::EditSubtopic { id, title, desc, field }); }
                },
                _ => self.modal = Some(Modal::EditSubtopic { id, title, desc, field }),
            },
            Modal::AddTask { subtopic_id, mut title, mut date, mut notes, mut field } => match key.code {
                KeyCode::Tab => { field = (field + 1) % 3; self.modal = Some(Modal::AddTask { subtopic_id, title, date, notes, field }); }
                KeyCode::Backspace => { match field { 0 => { title.pop(); }, 1 => { date.pop(); }, 2 => { notes.pop(); }, _ => {} } self.modal = Some(Modal::AddTask { subtopic_id, title, date, notes, field }); }
                KeyCode::Char(c) => { match field { 0 => push_capped(&mut title, c, MAX_FIELD), 1 => { if c.is_ascii_digit() || c == '-' { push_capped(&mut date, c, MAX_DATE); } }, 2 => push_capped(&mut notes, c, MAX_FIELD), _ => {} } self.modal = Some(Modal::AddTask { subtopic_id, title, date, notes, field }); }
                KeyCode::Enter => {
                    let parsed = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d");
                    if let Ok(d) = parsed {
                        match Repo::new(&db.con).create_task(&subtopic_id, &title, d, &notes) {
                            Ok(_) => { self.after_mutation(db); self.status = "Task added.".into(); }
                            Err(e) => { self.status = e.to_string(); self.modal = Some(Modal::AddTask { subtopic_id, title, date, notes, field }); }
                        }
                    } else { self.status = "Date must be YYYY-MM-DD.".into(); self.modal = Some(Modal::AddTask { subtopic_id, title, date, notes, field }); }
                }
                _ => self.modal = Some(Modal::AddTask { subtopic_id, title, date, notes, field }),
            },
            Modal::EditTask { id, mut title, mut date, mut notes, mut field } => match key.code {
                KeyCode::Tab => { field = (field + 1) % 3; self.modal = Some(Modal::EditTask { id, title, date, notes, field }); }
                KeyCode::Backspace => { match field { 0 => { title.pop(); }, 1 => { date.pop(); }, 2 => { notes.pop(); }, _ => {} } self.modal = Some(Modal::EditTask { id, title, date, notes, field }); }
                KeyCode::Char(c) => { match field { 0 => push_capped(&mut title, c, MAX_FIELD), 1 => { if c.is_ascii_digit() || c == '-' { push_capped(&mut date, c, MAX_DATE); } }, 2 => push_capped(&mut notes, c, MAX_FIELD), _ => {} } self.modal = Some(Modal::EditTask { id, title, date, notes, field }); }
                KeyCode::Enter => {
                    let parsed = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d");
                    if let Ok(d) = parsed {
                        match Repo::new(&db.con).update_task(&id, &title, d, &notes) {
                            Ok(_) => { self.after_mutation(db); self.status = "Task updated.".into(); }
                            Err(e) => { self.status = e.to_string(); self.modal = Some(Modal::EditTask { id, title, date, notes, field }); }
                        }
                    } else { self.status = "Date must be YYYY-MM-DD.".into(); self.modal = Some(Modal::EditTask { id, title, date, notes, field }); }
                }
                _ => self.modal = Some(Modal::EditTask { id, title, date, notes, field }),
            },
        }
    }

    fn after_mutation(&mut self, db: &Database) {
        self.modal = None;
        self.dashboard_dirty = true;
        self.refresh_topics(db);
        if self.page == Page::Detail { self.refresh_detail(db); }
    }
    pub fn apply_delete(&mut self, db: &Database, kind: &str, id: &str, label: &str) {
        let repo = Repo::new(&db.con);
        let res = match kind {
            "topic" => repo.delete_topic(id),
            "subtopic" => repo.delete_subtopic(id),
            "task" => repo.delete_task(id),
            "book" => repo.delete_book(id),
            _ => Ok(()),
        };
        match res {
            Ok(_) => {
                self.modal = None;
                self.status = format!("Deleted {kind} '{label}'.");
                self.dashboard_dirty = true;
                self.refresh_topics(db);
                if kind == "book" { self.refresh_books(db); }
                if self.page == Page::Detail { self.refresh_detail(db); }
            }
            Err(e) => { self.status = format!("Delete failed: {e}"); self.modal = None; }
        }
    }
    pub fn action_modal(&mut self, db: &Database, action: ModalAction) {
        match action {
            ModalAction::Save | ModalAction::Confirm => {
                if let Some(m) = self.modal.clone() {
                    let key = KeyEvent::new(KeyCode::Enter, crossterm::event::KeyModifiers::NONE);
                    self.handle_modal_key(db, key, m);
                }
            }
            ModalAction::Cancel | ModalAction::Deny | ModalAction::Close => {
                self.modal = None;
                self.status = "Cancelled.".into();
            }
        }
    }

    // ---------- mouse ----------
    pub fn handle_mouse(&mut self, db: &Database, me: MouseEvent, hits: &Hitboxes) {
        if self.screen_blurred {
            if me.kind == MouseEventKind::Down(MouseButton::Left)
                && in_rect(hits.blur_btn, me.column, me.row)
            {
                self.screen_blurred = false;
            }
            return;
        }
        if matches!(me.kind, MouseEventKind::ScrollUp | MouseEventKind::ScrollDown) {
            if self.modal.is_none() {
                if in_rect(hits.book_list, me.column, me.row) {
                    let visible = hits.book_list.height as usize;
                    let max = self.books.len().saturating_sub(visible);
                    if me.kind == MouseEventKind::ScrollUp {
                        self.book_scroll = self.book_scroll.saturating_sub(1);
                    } else {
                        self.book_scroll = (self.book_scroll + 1).min(max);
                    }
                    return;
                }
                if let Some((cat, pane)) = hits.dash_panes.iter()
                    .find(|(r, _, _)| in_rect(*r, me.column, me.row))
                    .map(|(_, c, p)| (*c, *p))
                {
                    self.focus_dash_pane(cat, pane);
                    self.scroll_dashboard(if me.kind == MouseEventKind::ScrollUp { -1 } else { 1 });
                }
            }
            return;
        }
        if me.kind != MouseEventKind::Down(MouseButton::Left) { return; }
        let (col, row) = (me.column, me.row);
        self.last_click = Some((Instant::now(), col, row));

        if let Some(action) = hits.modal_buttons.iter().find(|(r, _)| in_rect(*r, col, row)).map(|(_, a)| *a) {
            self.action_modal(db, action);
            return;
        }
        if self.modal.is_some() { return; }

        for (r, page) in &hits.tabs {
            if in_rect(*r, col, row) { self.set_page(db, *page); return; }
        }
        if in_rect(hits.pause_btn, col, row) { self.tracker.toggle_pause(); self.status = if self.tracker.paused { "Clock paused.".into() } else { "Clock resumed.".into() }; return; }
        if in_rect(hits.backup_btn, col, row) { self.do_backup(db); return; }
        if in_rect(hits.book_add_btn, col, row) { self.modal = Some(Modal::AddBook { title: String::new() }); return; }
        for (r, id) in &hits.book_edit { if in_rect(*r, col, row) {
            if let Some(b) = self.books.iter().find(|b| &b.id == id) {
                self.modal = Some(Modal::EditBook { id: b.id.clone(), title: b.title.clone() });
            }
            return;
        }}
        for (r, id) in &hits.book_del { if in_rect(*r, col, row) {
            if let Some(b) = self.books.iter().find(|b| &b.id == id) {
                self.modal = Some(Modal::ConfirmDelete { kind: "book".into(), id: b.id.clone(), label: b.title.clone(), detail: "This cannot be undone.".into() });
            }
            return;
        }}
        if in_rect(hits.blur_btn, col, row) { self.screen_blurred = true; return; }
        for (r, rk) in &hits.range_tabs { if in_rect(*r, col, row) {
            if *rk == RangeKind::Custom { self.open_custom_range(); } else { self.set_range(db, *rk); }
            return;
        }}
        for (r, cat, pane) in &hits.dash_panes { if in_rect(*r, col, row) {
            self.focus_dash_pane(*cat, *pane);
            return;
        }}
        for (r, idx) in &hits.column_headers { if in_rect(*r, col, row) { self.sel_col = *idx; return; } }
        for (r, cat) in &hits.add_topic { if in_rect(*r, col, row) {
            self.modal = Some(Modal::AddTopic { category: cat.clone(), title: String::new(), desc: String::new(), field: 0 });
            return;
        }}
        for (r, id, c) in &hits.topic_cards { if in_rect(*r, col, row) {
            self.sel_col = *c;
            if let Some(pos) = self.topics.iter().filter(|t| t.category == CATEGORIES[*c]).position(|t| &t.id == id) {
                self.sel_topic[*c] = pos;
            }
            self.open_detail(db, id.clone());
            return;
        }}
        if in_rect(hits.back_btn, col, row) || in_rect(hits.add_sub_btn, col, row) {
            if in_rect(hits.back_btn, col, row) { self.set_page(db, Page::Board); }
            else if let Some(t) = &self.detail_topic {
                self.modal = Some(Modal::AddSubtopic { topic_id: t.id.clone(), title: String::new(), desc: String::new(), field: 0 });
            }
            return;
        }
        for (r, idx) in &hits.sub_items { if in_rect(*r, col, row) {
            if self.sel_sub != *idx { self.sel_sub = *idx; self.sel_task = 0; self.task_scroll = 0; }
            self.detail_focus = DetailFocus::Tasks;
            return;
        } }
        for (r, id) in &hits.task_toggle { if in_rect(*r, col, row) {
            if let Some(task) = self.current_subtask_by_id(id) {
                if Repo::new(&db.con).set_task_completed(id, task.status != "completed").is_ok() {
                    self.dashboard_dirty = true;
                    self.refresh_detail(db);
                    self.refresh_topics(db);
                    self.status = "Task toggled.".into();
                }
            }
            return;
        }}
        for (r, id) in &hits.task_edit { if in_rect(*r, col, row) {
            if let Some(task) = self.current_subtask_by_id(id) {
                self.modal = Some(Modal::EditTask { id: id.clone(), title: task.title, date: task.task_date.to_string(), notes: task.notes, field: 0 });
            }
            return;
        }}
        for (r, id) in &hits.task_del { if in_rect(*r, col, row) {
            let label = self.current_subtask_by_id(id).map(|t| t.title).unwrap_or_else(|| "task".into());
            self.modal = Some(Modal::ConfirmDelete { kind: "task".into(), id: id.clone(), label, detail: "This cannot be undone.".into() });
            return;
        }}
    }
}
