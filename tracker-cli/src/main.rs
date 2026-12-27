mod clock;
mod db;
mod repo;

use anyhow::Result;
use chrono::{Local, NaiveDate};
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap};
use ratatui::Terminal;
use std::io;
use std::time::{Duration, Instant};

use clock::{format_hms, render_analog_clock, UsageTracker};
use db::Database;
use repo::{category_label, range_bounds, DashboardStats, Repo, Subtopic, Task, Topic, CATEGORIES};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page { Dashboard, Board, Detail }
#[derive(Clone, Copy, PartialEq, Eq)]
enum RangeKind { Daily, Weekly, Monthly, Yearly, Custom }
impl RangeKind {
    fn key(&self)->&'static str { match self { Self::Daily=>"daily",Self::Weekly=>"weekly",Self::Monthly=>"monthly",Self::Yearly=>"yearly",Self::Custom=>"custom" } }
    fn label(&self)->&'static str { match self { Self::Daily=>"Daily",Self::Weekly=>"Weekly",Self::Monthly=>"Monthly",Self::Yearly=>"Yearly",Self::Custom=>"Custom" } }
    const ALL: [RangeKind;5]=[Self::Daily,Self::Weekly,Self::Monthly,Self::Yearly,Self::Custom];
}

#[derive(Clone, Debug)]
enum Modal {
    AddTopic { category: String, title: String, desc: String, field: usize },
    EditTopic { id: String, category: String, title: String, desc: String, field: usize },
    AddSubtopic { topic_id: String, title: String, desc: String, field: usize },
    EditSubtopic { id: String, title: String, desc: String, field: usize },
    AddTask { subtopic_id: String, title: String, date: String, notes: String, field: usize },
    EditTask { id: String, title: String, date: String, notes: String, field: usize },
    ConfirmDelete { kind: String, id: String, label: String, detail: String },
    CustomRange { start: String, end: String, field: usize },
    Help,
    Info { title: String, body: String },
}

struct App {
    page: Page,
    range: RangeKind,
    custom_start: NaiveDate,
    custom_end: NaiveDate,
    topics: Vec<Topic>,
    sel_col: usize,
    sel_topic: [usize;3],
    detail_topic: Option<Topic>,
    subtopics: Vec<Subtopic>,
    tasks_by_sub: Vec<Vec<Task>>,
    sel_sub: usize,
    sel_task: usize,
    dashboard: DashboardStats,
    tracker: UsageTracker,
    session_id: String,
    last_flush: Instant,
    status: String,
    modal: Option<Modal>,
    should_quit: bool,
    last_click: Option<(Instant, u16, u16)>,
    // hitboxes
    nav_dashboard: Rect, nav_board: Rect, pause_btn: Rect, backup_btn: Rect,
    range_hits: Vec<(Rect, RangeKind)>,
    add_topic_hits: Vec<(Rect, String)>,
    topic_hits: Vec<(Rect, String)>, // topic id
    sub_add_hit: Rect,
    back_hit: Rect,
    task_toggle_hits: Vec<(Rect, String)>,
    task_edit_hits: Vec<(Rect, String)>,
    task_del_hits: Vec<(Rect, String)>,
    sub_action_btns: Vec<(Rect, String, String)>,
}

fn cat_color(cat: &str) -> Color {
    match cat { "theoretical"=>Color::Rgb(108,99,255), "technical"=>Color::Rgb(0,170,160), "soft_skills"=>Color::Rgb(220,140,30), _=>Color::Gray }
}
fn accent() -> Color { Color::Rgb(70,140,255) }
fn bg() -> Color { Color::Rgb(245,247,251) }
fn panel() -> Color { Color::Rgb(255,255,255) }
fn panel_alt() -> Color { Color::Rgb(236,242,250) }
fn text() -> Color { Color::Rgb(35,40,55) }
fn muted() -> Color { Color::Rgb(110,118,135) }
fn good() -> Color { Color::Rgb(40,160,90) }
fn bad() -> Color { Color::Rgb(210,70,85) }

impl App {
    fn new(db: &Database) -> Result<Self> {
        let repo = Repo::new(&db.con);
        let today = Local::now().date_naive();
        let base = repo.get_usage(today).unwrap_or(0);
        let session_id = repo.start_session().unwrap_or_else(|_| uuid::Uuid::new_v4().to_string());
        let mut app = Self {
            page: Page::Dashboard, range: RangeKind::Weekly,
            custom_start: today - chrono::Duration::days(6), custom_end: today,
            topics: vec![], sel_col: 1, sel_topic: [0,0,0],
            detail_topic: None, subtopics: vec![], tasks_by_sub: vec![], sel_sub: 0, sel_task: 0,
            dashboard: DashboardStats::default(),
            tracker: UsageTracker::new(base), session_id, last_flush: Instant::now(),
            status: "Ready. Mouse click works. Keys: Tab/j/k move  Enter open  a add  e edit  d delete  Space done  p pause  b backup  1-5 range  ? help  q quit".into(),
            modal: db.recovered_message.as_ref().map(|m| Modal::Info{title:"Recovered database".into(), body:m.clone()}),
            should_quit:false, last_click:None,
            nav_dashboard:Rect::default(), nav_board:Rect::default(), pause_btn:Rect::default(), backup_btn:Rect::default(),
            range_hits:vec![], add_topic_hits:vec![], topic_hits:vec![], sub_add_hit:Rect::default(), back_hit:Rect::default(),
            task_toggle_hits:vec![], task_edit_hits:vec![], task_del_hits:vec![], sub_action_btns:vec![],
        };
        app.refresh(&db.con);
        Ok(app)
    }

    fn refresh(&mut self, con: &duckdb::Connection) {
        let repo = Repo::new(con);
        self.topics = repo.list_topics(None).unwrap_or_default();
        let (s,e) = self.current_range();
        self.dashboard = repo.dashboard_stats(s,e).unwrap_or_default();
        self.refresh_detail(con);
    }
    fn refresh_detail(&mut self, con: &duckdb::Connection) {
        if let Some(t) = &self.detail_topic {
            let repo = Repo::new(con);
            self.detail_topic = repo.get_topic(&t.id).ok().flatten();
            if let Some(dt) = &self.detail_topic {
                self.subtopics = repo.list_subtopics(&dt.id).unwrap_or_default();
                self.tasks_by_sub = self.subtopics.iter().map(|s| repo.list_tasks(&s.id).unwrap_or_default()).collect();
                if self.sel_sub >= self.subtopics.len() { self.sel_sub = self.subtopics.len().saturating_sub(1); }
                let tlen = self.tasks_by_sub.get(self.sel_sub).map(|v| v.len()).unwrap_or(0);
                if self.sel_task >= tlen { self.sel_task = tlen.saturating_sub(1); }
            } else {
                self.subtopics.clear(); self.tasks_by_sub.clear(); self.page = Page::Board;
            }
        }
    }

    fn current_range(&self) -> (NaiveDate, NaiveDate) {
        let today = Local::now().date_naive();
        range_bounds(self.range.key(), Some(self.custom_start), Some(self.custom_end), today).unwrap_or((today,today))
    }

    fn flush_clock(&mut self, con: &duckdb::Connection) {
        let repo = Repo::new(con);
        for (day, secs) in self.tracker.drain_unflushed() {
            let _ = repo.add_usage(day, secs);
        }
        let _ = repo.heartbeat_session(&self.session_id, 0); // keep alive marker
        self.last_flush = Instant::now();
    }

    fn tick(&mut self, con: &duckdb::Connection) {
        self.tracker.tick(Local::now().naive_local());
        if self.last_flush.elapsed() >= Duration::from_secs(15) {
            self.flush_clock(con);
        }
    }

    fn selected_topic_id(&self) -> Option<String> {
        let cat = CATEGORIES[self.sel_col];
        let list: Vec<&Topic> = self.topics.iter().filter(|t| t.category==cat).collect();
        list.get(self.sel_topic[self.sel_col]).map(|t| t.id.clone())
    }

    fn open_detail(&mut self, con: &duckdb::Connection, topic_id: String) {
        let repo = Repo::new(con);
        self.detail_topic = repo.get_topic(&topic_id).ok().flatten();
        self.sel_sub = 0; self.sel_task = 0;
        self.page = Page::Detail;
        self.refresh_detail(con);
    }

    fn handle_key(&mut self, con: &duckdb::Connection, key: crossterm::event::KeyEvent) {
        if key.kind != KeyEventKind::Press { return; }
        if let Some(modal) = self.modal.clone() { self.handle_modal_key(con, key, modal); return; }
        match key.code {
            KeyCode::Char('q') => { self.should_quit = true; }
            KeyCode::Char('?') => { self.modal = Some(Modal::Help); }
            KeyCode::Char('p') => { self.tracker.toggle_pause(); self.status = if self.tracker.paused {"Clock paused.".into()} else {"Clock resumed.".into()}; }
            KeyCode::Char('b') => { self.do_backup(con); }
            KeyCode::Tab => { self.page = match self.page { Page::Dashboard=>Page::Board, Page::Board=>Page::Dashboard, Page::Detail=>Page::Dashboard }; self.refresh(con); }
            KeyCode::Esc => { if self.page==Page::Detail { self.page=Page::Board; self.refresh(con);} }
            KeyCode::Char('1') => { self.range=RangeKind::Daily; self.refresh(con); }
            KeyCode::Char('2') => { self.range=RangeKind::Weekly; self.refresh(con); }
            KeyCode::Char('3') => { self.range=RangeKind::Monthly; self.refresh(con); }
            KeyCode::Char('4') => { self.range=RangeKind::Yearly; self.refresh(con); }
            KeyCode::Char('5') => { self.modal = Some(Modal::CustomRange{ start:self.custom_start.to_string(), end:self.custom_end.to_string(), field:0 }); }
            _ => match self.page {
                Page::Dashboard => self.handle_dashboard_key(con, key),
                Page::Board => self.handle_board_key(con, key),
                Page::Detail => self.handle_detail_key(con, key),
            }
        }
    }

    fn handle_dashboard_key(&mut self, con:&duckdb::Connection, key:crossterm::event::KeyEvent) {
        match key.code {
            KeyCode::Char('r') => { self.refresh(con); self.status="Dashboard refreshed.".into(); }
            KeyCode::Right | KeyCode::Char('l') => { let idx = RangeKind::ALL.iter().position(|r|*r==self.range).unwrap_or(0); self.range = RangeKind::ALL[(idx+1)%5]; if self.range==RangeKind::Custom { self.modal=Some(Modal::CustomRange{start:self.custom_start.to_string(),end:self.custom_end.to_string(),field:0}); } else { self.refresh(con);} }
            KeyCode::Left | KeyCode::Char('h') => { let idx = RangeKind::ALL.iter().position(|r|*r==self.range).unwrap_or(0); self.range = RangeKind::ALL[(idx+4)%5]; self.refresh(con); }
            _ => {}
        }
    }

    fn handle_board_key(&mut self, con:&duckdb::Connection, key:crossterm::event::KeyEvent) {
        let cat = CATEGORIES[self.sel_col].to_string();
        let count = self.topics.iter().filter(|t| t.category==cat).count();
        match key.code {
            KeyCode::Left | KeyCode::Char('h') => { self.sel_col = (self.sel_col + 3 - 1) % 3; }
            KeyCode::Right | KeyCode::Char('l') => { self.sel_col = (self.sel_col + 1) % 3; }
            KeyCode::Up | KeyCode::Char('k') => { if count>0 { let i=&mut self.sel_topic[self.sel_col]; *i = (*i + count - 1) % count; } }
            KeyCode::Down | KeyCode::Char('j') => { if count>0 { let i=&mut self.sel_topic[self.sel_col]; *i = (*i + 1) % count; } }
            KeyCode::Enter => { if let Some(id)=self.selected_topic_id() { self.open_detail(con,id); } }
            KeyCode::Char('a') => { self.modal = Some(Modal::AddTopic{ category:cat, title:String::new(), desc:String::new(), field:0 }); }
            KeyCode::Char('e') => { if let Some(id)=self.selected_topic_id() { if let Ok(Some(t))=Repo::new(con).get_topic(&id) { self.modal=Some(Modal::EditTopic{id, category:t.category, title:t.title, desc:t.description, field:0}); } } }
            KeyCode::Char('d') => { if let Some(id)=self.selected_topic_id() { if let Ok(Some(t))=Repo::new(con).get_topic(&id) { let (s,tk)=Repo::new(con).topic_child_counts(&id).unwrap_or((0,0)); self.modal=Some(Modal::ConfirmDelete{kind:"topic".into(), id, label:t.title, detail:format!("Deletes {s} subtopic(s) and {tk} task(s).")}); } } }
            _ => {}
        }
    }

    fn handle_detail_key(&mut self, con:&duckdb::Connection, key:crossterm::event::KeyEvent) {
        match key.code {
            KeyCode::Char('a') => {
                // add task if subtopic exists, else add subtopic
                if let Some(sub) = self.subtopics.get(self.sel_sub) {
                    self.modal = Some(Modal::AddTask{ subtopic_id: sub.id.clone(), title:String::new(), date: Local::now().date_naive().to_string(), notes:String::new(), field:0 });
                } else if let Some(t)=&self.detail_topic {
                    self.modal = Some(Modal::AddSubtopic{ topic_id: t.id.clone(), title:String::new(), desc:String::new(), field:0 });
                }
            }
            KeyCode::Char('s') => { if let Some(t)=&self.detail_topic { self.modal = Some(Modal::AddSubtopic{ topic_id:t.id.clone(), title:String::new(), desc:String::new(), field:0 }); } }
            KeyCode::Char('e') => {
                if let Some(task) = self.current_task() { self.modal = Some(Modal::EditTask{ id:task.id.clone(), title:task.title.clone(), date:task.task_date.to_string(), notes:task.notes.clone(), field:0 }); }
            }
            KeyCode::Char('d') => {
                if let Some(task) = self.current_task() { self.modal = Some(Modal::ConfirmDelete{ kind:"task".into(), id:task.id.clone(), label:task.title.clone(), detail:"This cannot be undone.".into() }); }
            }
            KeyCode::Char('x') | KeyCode::Char(' ') => {
                if let Some(task) = self.current_task() { let done = task.status!="completed"; let _=Repo::new(con).set_task_completed(&task.id, done); self.status = if done {"Task marked completed.".into()} else {"Task marked pending.".into()}; self.refresh_detail(con); self.refresh_dashboard_only(con); }
            }
            KeyCode::Up | KeyCode::Char('k') => { self.move_task_sel(-1); }
            KeyCode::Down | KeyCode::Char('j') => { self.move_task_sel(1); }
            KeyCode::Left | KeyCode::Char('h') => { if self.sel_sub>0 { self.sel_sub-=1; self.sel_task=0; } }
            KeyCode::Right | KeyCode::Char('l') => { if self.sel_sub+1 < self.subtopics.len() { self.sel_sub+=1; self.sel_task=0; } }
            KeyCode::Char('E') => { if let Some(sub)=self.subtopics.get(self.sel_sub) { self.modal=Some(Modal::EditSubtopic{ id:sub.id.clone(), title:sub.title.clone(), desc:sub.description.clone(), field:0 }); } }
            KeyCode::Char('D') => { if let Some(sub)=self.subtopics.get(self.sel_sub) { self.modal=Some(Modal::ConfirmDelete{ kind:"subtopic".into(), id:sub.id.clone(), label:sub.title.clone(), detail:format!("Deletes {} task(s).", sub.task_total) }); } }
            _ => {}
        }
    }
    fn current_task(&self) -> Option<Task> { self.tasks_by_sub.get(self.sel_sub).and_then(|v| v.get(self.sel_task)).cloned() }
    fn move_task_sel(&mut self, delta:i32) {
        let len = self.tasks_by_sub.get(self.sel_sub).map(|v| v.len()).unwrap_or(0);
        if len==0 { self.sel_task=0; return; }
        let cur = self.sel_task as i32;
        let next = (cur + delta).clamp(0, (len as i32)-1) as usize;
        self.sel_task = next;
    }
    fn refresh_dashboard_only(&mut self, con:&duckdb::Connection){ let (s,e)=self.current_range(); self.dashboard = Repo::new(con).dashboard_stats(s,e).unwrap_or_default(); }

    fn do_backup(&mut self, con:&duckdb::Connection) {
        // backup via db object not here; we signal with status; actual backup done in main loop helper
        let _ = con;
        self.status = "__BACKUP__".into();
    }

    fn handle_modal_key(&mut self, con:&duckdb::Connection, key:crossterm::event::KeyEvent, modal:Modal) {
        match key.code {
            KeyCode::Esc => { self.modal=None; self.status="Cancelled.".into(); return; }
            _ => {}
        }
        match modal {
            Modal::Help | Modal::Info{..} => { if matches!(key.code, KeyCode::Enter | KeyCode::Esc | KeyCode::Char(' ')) { self.modal=None; } }
            Modal::ConfirmDelete{kind,id,label,detail} => {
                match key.code {
                    KeyCode::Char('y') | KeyCode::Enter => {
                        let repo = Repo::new(con);
                        let res = match kind.as_str() { "topic"=>repo.delete_topic(&id), "subtopic"=>repo.delete_subtopic(&id), "task"=>repo.delete_task(&id), _=>Ok(()) };
                        match res { Ok(_)=>{ self.status=format!("Deleted {kind} '{label}'."); self.modal=None; self.refresh(con); if self.page==Page::Detail { self.refresh_detail(con);} },
                                    Err(e)=>{ self.status=format!("Delete failed: {e}"); self.modal=None; } }
                    }
                    KeyCode::Char('n') => { self.modal=None; self.status="Delete cancelled.".into(); }
                    _ => { self.modal=Some(Modal::ConfirmDelete{kind,id,label,detail}); }
                }
            }
            Modal::CustomRange{mut start, mut end, mut field} => {
                match key.code {
                    KeyCode::Tab => { field = (field+1)%2; self.modal=Some(Modal::CustomRange{start,end,field}); }
                    KeyCode::Backspace => { if field==0 { start.pop(); } else { end.pop(); } self.modal=Some(Modal::CustomRange{start,end,field}); }
                    KeyCode::Char(c) => { if c.is_ascii_digit() || c=='-' { if field==0 { start.push(c);} else { end.push(c);} } self.modal=Some(Modal::CustomRange{start,end,field}); }
                    KeyCode::Enter => {
                        match (NaiveDate::parse_from_str(start.trim(), "%Y-%m-%d"), NaiveDate::parse_from_str(end.trim(), "%Y-%m-%d")) {
                            (Ok(s),Ok(e)) if e>=s => { self.custom_start=s; self.custom_end=e; self.range=RangeKind::Custom; self.modal=None; self.refresh(con); self.status="Custom range applied.".into(); }
                            (Ok(_),Ok(_)) => { self.status="End date must be >= start date.".into(); self.modal=Some(Modal::CustomRange{start,end,field}); }
                            _ => { self.status="Use YYYY-MM-DD for both dates.".into(); self.modal=Some(Modal::CustomRange{start,end,field}); }
                        }
                    }
                    _ => { self.modal=Some(Modal::CustomRange{start,end,field}); }
                }
            }
            Modal::AddTopic{category, mut title, mut desc, mut field} => {
                match key.code {
                    KeyCode::Tab => { field=(field+1)%2; self.modal=Some(Modal::AddTopic{category,title,desc,field}); }
                    KeyCode::Backspace => { if field==0 { title.pop(); } else { desc.pop(); } self.modal=Some(Modal::AddTopic{category,title,desc,field}); }
                    KeyCode::Char(c) => { if field==0 { title.push(c);} else { desc.push(c);} self.modal=Some(Modal::AddTopic{category,title,desc,field}); }
                    KeyCode::Enter => { match Repo::new(con).create_topic(&category, &title, &desc) { Ok(_)=>{ self.status="Topic added.".into(); self.modal=None; self.refresh(con);} Err(e)=>{ self.status=format!("{e}"); self.modal=Some(Modal::AddTopic{category,title,desc,field}); } } }
                    _ => { self.modal=Some(Modal::AddTopic{category,title,desc,field}); }
                }
            }
            Modal::EditTopic{id, category, mut title, mut desc, mut field} => {
                match key.code {
                    KeyCode::Tab => { field=(field+1)%2; self.modal=Some(Modal::EditTopic{id,category,title,desc,field}); }
                    KeyCode::Backspace => { if field==0 { title.pop(); } else { desc.pop(); } self.modal=Some(Modal::EditTopic{id,category,title,desc,field}); }
                    KeyCode::Char(c) => { if field==0 { title.push(c);} else { desc.push(c);} self.modal=Some(Modal::EditTopic{id,category,title,desc,field}); }
                    KeyCode::Enter => { match Repo::new(con).update_topic(&id, &title, &desc, &category) { Ok(_)=>{ self.status="Topic updated.".into(); self.modal=None; self.refresh(con);} Err(e)=>{ self.status=format!("{e}"); self.modal=Some(Modal::EditTopic{id,category,title,desc,field}); } } }
                    _ => { self.modal=Some(Modal::EditTopic{id,category,title,desc,field}); }
                }
            }
            Modal::AddSubtopic{topic_id, mut title, mut desc, mut field} => {
                match key.code {
                    KeyCode::Tab => { field=(field+1)%2; self.modal=Some(Modal::AddSubtopic{topic_id,title,desc,field}); }
                    KeyCode::Backspace => { if field==0 { title.pop(); } else { desc.pop(); } self.modal=Some(Modal::AddSubtopic{topic_id,title,desc,field}); }
                    KeyCode::Char(c) => { if field==0 { title.push(c);} else { desc.push(c);} self.modal=Some(Modal::AddSubtopic{topic_id,title,desc,field}); }
                    KeyCode::Enter => { match Repo::new(con).create_subtopic(&topic_id, &title, &desc) { Ok(_)=>{ self.status="Subtopic added.".into(); self.modal=None; self.refresh(con);} Err(e)=>{ self.status=format!("{e}"); self.modal=Some(Modal::AddSubtopic{topic_id,title,desc,field}); } } }
                    _ => { self.modal=Some(Modal::AddSubtopic{topic_id,title,desc,field}); }
                }
            }
            Modal::EditSubtopic{id, mut title, mut desc, mut field} => {
                match key.code {
                    KeyCode::Tab => { field=(field+1)%2; self.modal=Some(Modal::EditSubtopic{id,title,desc,field}); }
                    KeyCode::Backspace => { if field==0 { title.pop(); } else { desc.pop(); } self.modal=Some(Modal::EditSubtopic{id,title,desc,field}); }
                    KeyCode::Char(c) => { if field==0 { title.push(c);} else { desc.push(c);} self.modal=Some(Modal::EditSubtopic{id,title,desc,field}); }
                    KeyCode::Enter => { match Repo::new(con).update_subtopic(&id, &title, &desc) { Ok(_)=>{ self.status="Subtopic updated.".into(); self.modal=None; self.refresh(con);} Err(e)=>{ self.status=format!("{e}"); self.modal=Some(Modal::EditSubtopic{id,title,desc,field}); } } }
                    _ => { self.modal=Some(Modal::EditSubtopic{id,title,desc,field}); }
                }
            }
            Modal::AddTask{subtopic_id, mut title, mut date, mut notes, mut field} => {
                match key.code {
                    KeyCode::Tab => { field=(field+1)%4; self.modal=Some(Modal::AddTask{subtopic_id,title,date,notes,field}); }
                    KeyCode::Backspace => { match field {0=>{title.pop();},1=>{date.pop();},2=>{notes.pop();},_=>{}} self.modal=Some(Modal::AddTask{subtopic_id,title,date,notes,field}); }
                    KeyCode::Char(c) => { match field {0=>title.push(c),1=>{ if c.is_ascii_digit()||c=='-' {date.push(c)} },2=>notes.push(c),_=>{}} self.modal=Some(Modal::AddTask{subtopic_id,title,date,notes,field}); }
                    KeyCode::Enter => {
                        match NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d") {
                            Ok(d) => match Repo::new(con).create_task(&subtopic_id,&title,d,&notes) { Ok(_)=>{ self.status="Task added.".into(); self.modal=None; self.refresh(con);} Err(e)=>{ self.status=format!("{e}"); self.modal=Some(Modal::AddTask{subtopic_id,title,date,notes,field}); } },
                            Err(_) => { self.status="Date must be YYYY-MM-DD.".into(); self.modal=Some(Modal::AddTask{subtopic_id,title,date,notes,field}); }
                        }
                    }
                    _ => { self.modal=Some(Modal::AddTask{subtopic_id,title,date,notes,field}); }
                }
            }
            Modal::EditTask{id, mut title, mut date, mut notes, mut field} => {
                match key.code {
                    KeyCode::Tab => { field=(field+1)%4; self.modal=Some(Modal::EditTask{id,title,date,notes,field}); }
                    KeyCode::Backspace => { match field {0=>{title.pop();},1=>{date.pop();},2=>{notes.pop();},_=>{}} self.modal=Some(Modal::EditTask{id,title,date,notes,field}); }
                    KeyCode::Char(c) => { match field {0=>title.push(c),1=>{ if c.is_ascii_digit()||c=='-' {date.push(c)} },2=>notes.push(c),_=>{}} self.modal=Some(Modal::EditTask{id,title,date,notes,field}); }
                    KeyCode::Enter => {
                        match NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d") {
                            Ok(d) => match Repo::new(con).update_task(&id,&title,d,&notes) { Ok(_)=>{ self.status="Task updated.".into(); self.modal=None; self.refresh(con);} Err(e)=>{ self.status=format!("{e}"); self.modal=Some(Modal::EditTask{id,title,date,notes,field}); } },
                            Err(_) => { self.status="Date must be YYYY-MM-DD.".into(); self.modal=Some(Modal::EditTask{id,title,date,notes,field}); }
                        }
                    }
                    _ => { self.modal=Some(Modal::EditTask{id,title,date,notes,field}); }
                }
            }
        }
    }

    fn handle_mouse(&mut self, con:&duckdb::Connection, me: crossterm::event::MouseEvent) {
        if self.modal.is_some() {
            // simple modal click: click outside or on buttons not implemented; use keyboard
            return;
        }
        let (col,row) = (me.column, me.row);
        match me.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let now = Instant::now();
                let double = self.last_click.map(|(t,c,r)| now.duration_since(t) < Duration::from_millis(400) && c==col && r==row).unwrap_or(false);
                self.last_click = Some((now,col,row));

                if in_rect(self.nav_dashboard,col,row) { self.page=Page::Dashboard; self.refresh(con); return; }
                if in_rect(self.nav_board,col,row) { self.page=Page::Board; self.refresh(con); return; }
                if in_rect(self.pause_btn,col,row) { self.tracker.toggle_pause(); self.status = if self.tracker.paused {"Clock paused.".into()} else {"Clock resumed.".into()}; return; }
                if in_rect(self.backup_btn,col,row) { self.status="__BACKUP__".into(); return; }
                if in_rect(self.back_hit,col,row) && self.page==Page::Detail { self.page=Page::Board; self.refresh(con); return; }

                for (r, kind) in self.range_hits.clone() { if in_rect(r,col,row) {
                    if *&kind == RangeKind::Custom { self.modal = Some(Modal::CustomRange{ start:self.custom_start.to_string(), end:self.custom_end.to_string(), field:0 }); }
                    else { self.range=kind; self.refresh(con); }
                    return;
                }}
                for (r, cat) in self.add_topic_hits.clone() { if in_rect(r,col,row) { self.modal=Some(Modal::AddTopic{category:cat, title:String::new(), desc:String::new(), field:0}); return; } }
                for (r, id) in self.topic_hits.clone() { if in_rect(r,col,row) {
                    // select col based on topic
                    if let Some(t)=self.topics.iter().find(|t|t.id==id) { self.sel_col = CATEGORIES.iter().position(|c|*c==t.category).unwrap_or(0); let list:Vec<_>=self.topics.iter().filter(|x|x.category==t.category).collect(); if let Some(pos)=list.iter().position(|x|x.id==id){ self.sel_topic[self.sel_col]=pos; } }
                    if double || self.page==Page::Detail { self.open_detail(con,id.clone()); } else { self.open_detail(con,id.clone()); } // click opens
                    return;
                }}
                if in_rect(self.sub_add_hit,col,row) { if let Some(t)=&self.detail_topic { self.modal=Some(Modal::AddSubtopic{topic_id:t.id.clone(), title:String::new(), desc:String::new(), field:0}); } return; }
                for (r, id) in self.task_toggle_hits.clone() { if in_rect(r,col,row) {
                    if let Ok(Some(done)) = Repo::new(con).con.query_row("SELECT status FROM tasks WHERE id=?", [&id], |r| r.get::<_,String>(0)).map(Some) { let _=Repo::new(con).set_task_completed(&id, done!="completed"); self.refresh(con); self.status="Task toggled.".into(); }
                    return;
                }}
                for (r, id) in self.task_edit_hits.clone() { if in_rect(r,col,row) {
                    if let Ok(task) = Repo::new(con).con.query_row("SELECT id,title,CAST(task_date AS VARCHAR),notes FROM tasks WHERE id=?", [&id], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?))) {
                        self.modal=Some(Modal::EditTask{id:task.0,title:task.1,date:task.2,notes:task.3,field:0});
                    }
                    return;
                }}
                for (r, id) in self.task_del_hits.clone() { if in_rect(r,col,row) {
                    let label = Repo::new(con).con.query_row("SELECT title FROM tasks WHERE id=?", [&id], |r| r.get::<_,String>(0)).unwrap_or_else(|_| "task".into());
                    self.modal=Some(Modal::ConfirmDelete{kind:"task".into(), id, label, detail:"This cannot be undone.".into()}); return;
                }}
            }
            _ => {}
        }
    }
}

fn in_rect(r:Rect, col:u16, row:u16) -> bool { r.width>0 && r.height>0 && col>=r.x && col < r.x+r.width && row>=r.y && row < r.y+r.height }

fn centered(area: Rect, w:u16, h:u16) -> Rect {
    let x = area.x + area.width.saturating_sub(w)/2;
    let y = area.y + area.height.saturating_sub(h)/2;
    Rect::new(x,y,w.min(area.width), h.min(area.height))
}

fn draw(f: &mut ratatui::Frame, app: &mut App) {
    let size = f.area();
    let bg_block = Block::default().style(Style::default().bg(bg()).fg(text()));
    f.render_widget(bg_block, size);

    let root = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Length(28), Constraint::Min(40)]).split(size);
    draw_sidebar(f, app, root[0]);
    let main = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Min(5), Constraint::Length(2)]).split(root[1]);
    match app.page {
        Page::Dashboard => draw_dashboard(f, app, main[0]),
        Page::Board => draw_board(f, app, main[0]),
        Page::Detail => draw_detail(f, app, main[0]),
    }
    draw_status(f, app, main[1]);
    if let Some(modal) = app.modal.clone() { draw_modal(f, app, size, modal); }
}

fn draw_sidebar(f:&mut ratatui::Frame, app:&mut App, area:Rect) {
    let block = Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(200,215,235)))
        .style(Style::default().bg(panel()).fg(text())).title(Span::styled(" Path Tracker ", Style::default().fg(accent()).add_modifier(Modifier::BOLD)));
    f.render_widget(block.clone(), area);
    let inner = block.inner(area);
    let chunks = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Length(3), Constraint::Length(3), Constraint::Length(13), Constraint::Length(2), Constraint::Length(3), Constraint::Length(3), Constraint::Min(2)]).split(inner);
    f.render_widget(Paragraph::new(vec![Line::from(Span::styled("1-year learning path", Style::default().fg(muted()))) ]), chunks[0]);

    app.nav_dashboard = chunks[1];
    app.nav_board = chunks[2];
    let nav_btn = |label:&str, active:bool, hint:&str| {
        let style = if active { Style::default().fg(Color::White).bg(accent()).add_modifier(Modifier::BOLD) } else { Style::default().fg(text()).bg(panel_alt()) };
        Paragraph::new(vec![Line::from(Span::styled(format!(" {label} "), style)), Line::from(Span::styled(format!(" {hint}"), Style::default().fg(muted())) )]).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(if active{accent()} else {Color::Rgb(210,220,235)})).style(Style::default().bg(if active{Color::Rgb(225,238,255)} else {panel()})))
    };
    f.render_widget(nav_btn("Dashboard", app.page==Page::Dashboard, "(Tab/1)"), chunks[1]);
    f.render_widget(nav_btn("Board", app.page==Page::Board || app.page==Page::Detail, "(Tab)"), chunks[2]);

    // clock
    let clock_lines = render_analog_clock(app.tracker.display_seconds_today());
    let mut lines: Vec<Line> = clock_lines.into_iter().map(|s| Line::from(Span::styled(s, Style::default().fg(accent())))).collect();
    lines.push(Line::from(Span::styled(format!("  {}", format_hms(app.tracker.display_seconds_today())), Style::default().fg(text()).add_modifier(Modifier::BOLD))));
    lines.push(Line::from(Span::styled("  focused today", Style::default().fg(muted()))));
    lines.push(Line::from(Span::styled(format!("  session {}", format_hms(app.tracker.session_seconds)), Style::default().fg(muted()))));
    f.render_widget(Paragraph::new(lines).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(200,215,235))).title(Span::styled(" Analog Clock ", Style::default().fg(muted())))).alignment(Alignment::Left), chunks[3]);

    app.pause_btn = chunks[5];
    let p_label = if app.tracker.paused { " ▶ Resume clock (p) " } else { " ⏸ Pause clock (p) " };
    f.render_widget(Paragraph::new(p_label).style(Style::default().fg(text()).bg(Color::Rgb(232,240,252))).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(180,200,230)))), chunks[5]);

    app.backup_btn = chunks[6];
    f.render_widget(Paragraph::new(" 💾 Backup now (b) ").style(Style::default().fg(text()).bg(Color::Rgb(232,245,238))).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(180,215,195)))), chunks[6]);

    let footer = Paragraph::new(vec![Line::from(Span::styled("Local DuckDB storage", Style::default().fg(muted()))), Line::from(Span::styled("data/path_tracker.duckdb", Style::default().fg(muted())))])
        .wrap(Wrap{trim:true});
    f.render_widget(footer, chunks[7]);
}

fn draw_status(f:&mut ratatui::Frame, app:&mut App, area:Rect) {
    let msg = Paragraph::new(app.status.clone()).style(Style::default().fg(text()).bg(Color::Rgb(235,240,248)))
        .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(200,215,235))).title(" Status "));
    f.render_widget(msg, area);
}

fn draw_dashboard(f:&mut ratatui::Frame, app:&mut App, area:Rect) {
    let chunks = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Length(5), Constraint::Min(10)]).split(area);
    // header + range
    let header = Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(200,215,235)))
        .style(Style::default().bg(panel())).title(Span::styled(" Dashboard ", Style::default().fg(accent()).add_modifier(Modifier::BOLD)));
    f.render_widget(header.clone(), chunks[0]);
    let inner = header.inner(chunks[0]);
    let cols = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Length(16), Constraint::Length(10),Constraint::Length(10),Constraint::Length(10),Constraint::Length(10),Constraint::Length(10), Constraint::Min(10)]).split(inner);
    f.render_widget(Paragraph::new(Span::styled("Progress overview", Style::default().fg(muted()))), cols[0]);
    app.range_hits.clear();
    for (i, rk) in RangeKind::ALL.iter().enumerate() {
        let rect = cols[i+1];
        app.range_hits.push((rect, *rk));
        let active = app.range == *rk;
        let style = if active { Style::default().fg(Color::White).bg(accent()).add_modifier(Modifier::BOLD) } else { Style::default().fg(text()).bg(panel_alt()) };
        f.render_widget(Paragraph::new(format!(" {} ", rk.label())).style(style).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(if active{accent()} else {Color::Rgb(210,220,235)}))), rect);
    }
    let (s,e)=app.current_range();
    f.render_widget(Paragraph::new(format!(" {} → {} ", s, e)).style(Style::default().fg(muted())), cols[6]);

    // KPIs
    let k = &app.dashboard;
    let pct = if k.tasks_scheduled>0 { (k.completed_scheduled*100)/k.tasks_scheduled } else {0};
    let kpis = Layout::default().direction(Direction::Horizontal).constraints([Constraint::Ratio(1,5);5]).split(chunks[1]);
    let cards = [
        ("Focused time", format_hms(k.total_seconds), muted()),
        ("Completion", format!("{}%", pct), good()),
        ("Completed", format!("{}", k.completions_in_range), accent()),
        ("Streak", format!("{} days", k.streak_days), Color::Rgb(220,140,30)),
        ("Overdue", format!("{}", k.overdue_count), bad()),
    ];
    for (i,(label,val,color)) in cards.iter().enumerate() {
        let block = Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(215,225,240))).style(Style::default().bg(panel()));
        let p = Paragraph::new(vec![Line::from(Span::styled(label.to_string(), Style::default().fg(muted()))), Line::from(Span::styled(val.clone(), Style::default().fg(*color).add_modifier(Modifier::BOLD)))]).block(block);
        f.render_widget(p, kpis[i]);
    }

    // bottom: charts + lists
    let bottom = Layout::default().direction(Direction::Horizontal).constraints([Constraint::Percentage(62), Constraint::Percentage(38)]).split(chunks[2]);
    draw_charts(f, app, bottom[0]);
    draw_lists(f, app, bottom[1]);
}

fn draw_bar_lines(series: &[(String,i64)], max_label:&str, color:Color, width:usize) -> Vec<Line<'static>> {
    let maxv = series.iter().map(|(_,v)|*v).max().unwrap_or(1).max(1);
    let mut out = Vec::new();
    out.push(Line::from(Span::styled(max_label.to_string(), Style::default().fg(muted()))));
    for (label,v) in series.iter().take(10) { // keep compact
        let n = ((*v as f64 / maxv as f64) * width as f64).round() as usize;
        let bar = "█".repeat(n);
        let pad = "░".repeat(width.saturating_sub(n));
        out.push(Line::from(vec![Span::styled(format!("{label:>6} "), Style::default().fg(muted())), Span::styled(bar, Style::default().fg(color)), Span::styled(pad, Style::default().fg(Color::Rgb(225,232,242))), Span::styled(format!(" {v}"), Style::default().fg(text()))]));
    }
    out
}

fn draw_charts(f:&mut ratatui::Frame, app:&mut App, area:Rect) {
    let rows = Layout::default().direction(Direction::Vertical).constraints([Constraint::Percentage(50), Constraint::Percentage(50)]).split(area);
    let top = Layout::default().direction(Direction::Horizontal).constraints([Constraint::Percentage(50), Constraint::Percentage(50)]).split(rows[0]);

    // completions chart
    let comp: Vec<(String,i64)> = app.dashboard.series.iter().map(|p| (p.date.format("%d%b").to_string(), p.completed)).collect();
    let comp_lines = draw_bar_lines(&comp, "Completions / day", good(), 18);
    f.render_widget(Paragraph::new(comp_lines).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(215,225,240))).style(Style::default().bg(panel())).title(Span::styled(" Completions ", Style::default().fg(good()).add_modifier(Modifier::BOLD)))), top[0]);

    // time chart
    let time: Vec<(String,i64)> = app.dashboard.series.iter().map(|p| (p.date.format("%d%b").to_string(), p.seconds/60)).collect();
    let time_lines = draw_bar_lines(&time, "Focused minutes / day", accent(), 18);
    f.render_widget(Paragraph::new(time_lines).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(215,225,240))).style(Style::default().bg(panel())).title(Span::styled(" Focused time ", Style::default().fg(accent()).add_modifier(Modifier::BOLD)))), top[1]);

    // category + topic progress
    let bottom = Layout::default().direction(Direction::Horizontal).constraints([Constraint::Percentage(50), Constraint::Percentage(50)]).split(rows[1]);
    let mut cat_lines = Vec::new();
    for c in &app.dashboard.category_stats {
        let pct = if c.scheduled>0 { (c.completed_scheduled*100)/c.scheduled } else {0};
        let n = (pct as usize / 5).min(20);
        cat_lines.push(Line::from(vec![Span::styled(format!("{:<12}", category_label(&c.category)), Style::default().fg(cat_color(&c.category)).add_modifier(Modifier::BOLD)), Span::styled("█".repeat(n), Style::default().fg(cat_color(&c.category))), Span::styled("░".repeat(20-n), Style::default().fg(Color::Rgb(225,232,242))), Span::styled(format!(" {}/{} {}%", c.completed_scheduled,c.scheduled,pct), Style::default().fg(muted()))]));
    }
    f.render_widget(Paragraph::new(cat_lines).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(215,225,240))).style(Style::default().bg(panel())).title(Span::styled(" Category progress ", Style::default().fg(text()).add_modifier(Modifier::BOLD)))), bottom[0]);

    let mut tp_lines = Vec::new();
    if app.dashboard.topic_progress.is_empty() { tp_lines.push(Line::from(Span::styled("No scheduled tasks in this range.", Style::default().fg(muted())))); }
    for tp in app.dashboard.topic_progress.iter().take(8) {
        let pct = if tp.scheduled>0 { (tp.completed_scheduled*100)/tp.scheduled } else {0};
        let n = (pct as usize / 5).min(20);
        tp_lines.push(Line::from(vec![Span::styled(format!("{} ", tp.title), Style::default().fg(cat_color(&tp.category))), Span::styled(format!("{pct}% "), Style::default().fg(muted())), Span::styled("█".repeat(n), Style::default().fg(cat_color(&tp.category))), Span::styled("░".repeat(20-n), Style::default().fg(Color::Rgb(225,232,242)))]));
    }
    f.render_widget(Paragraph::new(tp_lines).wrap(Wrap{trim:true}).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(215,225,240))).style(Style::default().bg(panel())).title(Span::styled(" Topic progress ", Style::default().fg(text()).add_modifier(Modifier::BOLD)))), bottom[1]);
}

fn draw_lists(f:&mut ratatui::Frame, app:&mut App, area:Rect) {
    let rows = Layout::default().direction(Direction::Vertical).constraints([Constraint::Percentage(50), Constraint::Percentage(50)]).split(area);
    let mut today_lines = Vec::new();
    if app.dashboard.today_tasks.is_empty() { today_lines.push(Line::from(Span::styled("Nothing scheduled for today.", Style::default().fg(muted())))); }
    for t in app.dashboard.today_tasks.iter().take(10) {
        let mark = if t.status=="completed" {"✓"} else {"○"};
        let color = if t.status=="completed" { good() } else { muted() };
        today_lines.push(Line::from(vec![Span::styled(format!("{mark} "), Style::default().fg(color)), Span::styled(t.title.clone(), Style::default().fg(text())), Span::styled(format!("  ({})", t.subtopic_title), Style::default().fg(muted()))]));
    }
    f.render_widget(Paragraph::new(today_lines).wrap(Wrap{trim:true}).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(215,225,240))).style(Style::default().bg(panel())).title(Span::styled(" Today ", Style::default().fg(accent()).add_modifier(Modifier::BOLD)))), rows[0]);

    let mut od = Vec::new();
    if app.dashboard.overdue.is_empty() { od.push(Line::from(Span::styled("No overdue tasks. Nice.", Style::default().fg(good())))); }
    for t in app.dashboard.overdue.iter().take(10) {
        od.push(Line::from(vec![Span::styled("! ", Style::default().fg(bad()).add_modifier(Modifier::BOLD)), Span::styled(t.title.clone(), Style::default().fg(text())), Span::styled(format!("  {}  {}", t.task_date, t.topic_title), Style::default().fg(muted()))]));
    }
    f.render_widget(Paragraph::new(od).wrap(Wrap{trim:true}).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(215,225,240))).style(Style::default().bg(panel())).title(Span::styled(" Overdue ", Style::default().fg(bad()).add_modifier(Modifier::BOLD)))), rows[1]);
}

fn draw_board(f:&mut ratatui::Frame, app:&mut App, area:Rect) {
    let cols = Layout::default().direction(Direction::Horizontal).constraints([Constraint::Ratio(1,3);3]).split(area);
    app.add_topic_hits.clear();
    app.topic_hits.clear();
    for (i, cat) in CATEGORIES.iter().enumerate() {
        let color = cat_color(cat);
        let block = Block::default().borders(Borders::ALL).border_style(Style::default().fg(color))
            .style(Style::default().bg(Color::Rgb(252,253,255)))
            .title(Span::styled(format!(" {} ", category_label(cat)), Style::default().fg(color).add_modifier(Modifier::BOLD)));
        f.render_widget(block.clone(), cols[i]);
        let inner = block.inner(cols[i]);
        let rows = Layout::default().direction(Direction::Vertical).constraints([Constraint::Length(3), Constraint::Min(3)]).split(inner);
        // add button
        let add_rect = rows[0];
        app.add_topic_hits.push((add_rect, cat.to_string()));
        f.render_widget(Paragraph::new("  + Add topic (a)").style(Style::default().fg(color).bg(Color::Rgb(245,248,255))).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(210,220,235)))), add_rect);

        let list_area = rows[1];
        let mut y = list_area.y;
        let list: Vec<&Topic> = app.topics.iter().filter(|t| t.category==*cat).collect();
        if list.is_empty() {
            f.render_widget(Paragraph::new("No topics yet.\nClick + Add topic.").style(Style::default().fg(muted())).wrap(Wrap{trim:true}), list_area);
        }
        for (idx, t) in list.iter().enumerate() {
            if y + 5 > list_area.y + list_area.height { break; }
            let rect = Rect::new(list_area.x, y, list_area.width, 5);
            let selected = app.sel_col==i && app.sel_topic[i]==idx;
            let border = if selected { color } else { Color::Rgb(215,225,240) };
            let bgc = if selected { Color::Rgb(238,244,255) } else { panel() };
            let pct = if t.task_total>0 { (t.task_completed*100)/t.task_total } else {0};
            let lines = vec![
                Line::from(vec![Span::styled(t.title.clone(), Style::default().fg(text()).add_modifier(Modifier::BOLD))]),
                Line::from(Span::styled(format!("{} subtopics · {}/{} done", t.subtopic_count, t.task_completed, t.task_total), Style::default().fg(muted()))),
                Line::from(vec![Span::styled("█".repeat((pct as usize/10).min(10)), Style::default().fg(color)), Span::styled("░".repeat(10usize.saturating_sub((pct as usize/10).min(10))), Style::default().fg(Color::Rgb(225,232,242))), Span::styled(format!(" {pct}%"), Style::default().fg(muted()))]),
            ];
            f.render_widget(Paragraph::new(lines).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(border)).style(Style::default().bg(bgc))), rect);
            app.topic_hits.push((rect, t.id.clone()));
            y += 5;
        }
    }
}

fn draw_detail(f:&mut ratatui::Frame, app:&mut App, area:Rect) {
    app.task_toggle_hits.clear(); app.task_edit_hits.clear(); app.task_del_hits.clear(); app.add_topic_hits.clear(); app.topic_hits.clear(); app.range_hits.clear();
    let topic = match &app.detail_topic { Some(t)=>t.clone(), None=>{ f.render_widget(Paragraph::new("No topic selected. Esc to go back.").block(Block::default().borders(Borders::ALL)), area); return; } };
    let chunks = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Length(5), Constraint::Min(6)]).split(area);
    // header
    let header = Block::default().borders(Borders::ALL).border_style(Style::default().fg(cat_color(&topic.category))).style(Style::default().bg(panel()))
        .title(Span::styled(format!(" {} ", topic.title), Style::default().fg(cat_color(&topic.category)).add_modifier(Modifier::BOLD)));
    f.render_widget(header.clone(), chunks[0]);
    let inner = header.inner(chunks[0]);
    let hcols = Layout::default().direction(Direction::Horizontal).constraints([Constraint::Length(10), Constraint::Min(20), Constraint::Length(18), Constraint::Length(18)]).split(inner);
    app.back_hit = hcols[0];
    f.render_widget(Paragraph::new(" ← Back ").style(Style::default().fg(accent()).bg(Color::Rgb(232,242,255))).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(180,205,235)))), hcols[0]);
    let pct = if topic.task_total>0 { (topic.task_completed*100)/topic.task_total } else {0};
    f.render_widget(Paragraph::new(vec![Line::from(vec![Span::styled(category_label(&topic.category), Style::default().fg(cat_color(&topic.category))), Span::styled(format!("   {}/{} tasks done ({pct}%)", topic.task_completed, topic.task_total), Style::default().fg(muted()))]), Line::from(Span::styled(topic.description.clone(), Style::default().fg(muted())))]).wrap(Wrap{trim:true}), hcols[1]);
    app.sub_add_hit = hcols[2];
    f.render_widget(Paragraph::new(" + Subtopic (s) ").style(Style::default().fg(text()).bg(Color::Rgb(240,248,242))).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(180,215,190)))), hcols[2]);
    f.render_widget(Paragraph::new(" a add task  e edit\nd delete  Space done").style(Style::default().fg(muted())), hcols[3]);

    // body: subtopics list + selected subtopic tasks
    let body = Layout::default().direction(Direction::Horizontal).constraints([Constraint::Percentage(30), Constraint::Percentage(70)]).split(chunks[1]);
    // subtopics
    let mut sub_items: Vec<ListItem> = Vec::new();
    for (i, s) in app.subtopics.iter().enumerate() {
        let marker = if i==app.sel_sub { "▸ " } else { "  " };
        let line = Line::from(vec![Span::styled(marker, Style::default().fg(accent())), Span::styled(s.title.clone(), Style::default().fg(if i==app.sel_sub {text()} else {muted()}).add_modifier(if i==app.sel_sub{Modifier::BOLD}else{Modifier::empty()})), Span::styled(format!("  {}/{}", s.task_completed, s.task_total), Style::default().fg(muted()))]);
        sub_items.push(ListItem::new(line));
    }
    if sub_items.is_empty() { sub_items.push(ListItem::new(Line::from(Span::styled("No subtopics yet. Press s or click + Subtopic.", Style::default().fg(muted()))))); }
    f.render_widget(List::new(sub_items).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(210,220,235))).style(Style::default().bg(panel())).title(Span::styled(" Subtopics ", Style::default().fg(text()).add_modifier(Modifier::BOLD)))), body[0]);

    // tasks
    let task_block = Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Rgb(210,220,235))).style(Style::default().bg(panel()))
        .title(Span::styled(format!(" Tasks {} ", app.subtopics.get(app.sel_sub).map(|s|format!("— {}",s.title)).unwrap_or_default()), Style::default().fg(text()).add_modifier(Modifier::BOLD)));
    f.render_widget(task_block.clone(), body[1]);
    let inner = task_block.inner(body[1]);
    let tasks = app.tasks_by_sub.get(app.sel_sub).cloned().unwrap_or_default();
    if tasks.is_empty() {
        f.render_widget(Paragraph::new("No tasks yet. Press 'a' to add a daywise task.\nEach task: add / edit (e) / delete (d) / mark complete (Space or click).").style(Style::default().fg(muted())).wrap(Wrap{trim:true}), inner);
        return;
    }
    let mut y = inner.y;
    let mut last_date: Option<NaiveDate> = None;
    for (i, t) in tasks.iter().enumerate() {
        if y + 2 > inner.y + inner.height { break; }
        if last_date != Some(t.task_date) {
            if y + 1 > inner.y + inner.height { break; }
            let dh = Rect::new(inner.x, y, inner.width, 1);
            let label = t.task_date.format("%a, %d %b %Y").to_string();
            f.render_widget(Paragraph::new(Span::styled(label, Style::default().fg(accent()).add_modifier(Modifier::BOLD))), dh);
            y += 1; last_date = Some(t.task_date);
        }
        if y + 2 > inner.y + inner.height { break; }
        let rect = Rect::new(inner.x, y, inner.width, 2);
        let selected = i == app.sel_task;
        let bgc = if selected { Color::Rgb(238,244,255) } else { panel() };
        let mark = if t.status=="completed" { "[✓]" } else { "[ ]" };
        let mark_color = if t.status=="completed" { good() } else { muted() };
        let title_style = if t.status=="completed" { Style::default().fg(muted()).add_modifier(Modifier::CROSSED_OUT) } else { Style::default().fg(text()) };
        // hit regions: checkbox, edit, delete
        let cols = Layout::default().direction(Direction::Horizontal).constraints([Constraint::Length(5), Constraint::Min(10), Constraint::Length(8), Constraint::Length(8)]).split(rect);
        app.task_toggle_hits.push((cols[0], t.id.clone()));
        app.task_edit_hits.push((cols[2], t.id.clone()));
        app.task_del_hits.push((cols[3], t.id.clone()));
        f.render_widget(Paragraph::new(mark).style(Style::default().fg(mark_color).bg(bgc)), cols[0]);
        let marker = if selected { "  ◂" } else { "" };
        let mut lines = vec![Line::from(vec![Span::styled(t.title.clone(), title_style), Span::styled(marker, Style::default().fg(accent()))])];
        if !t.notes.is_empty() { lines.push(Line::from(Span::styled(t.notes.clone(), Style::default().fg(muted())))); }
        f.render_widget(Paragraph::new(lines).style(Style::default().bg(bgc)), cols[1]);
        f.render_widget(Paragraph::new("[edit]").style(Style::default().fg(accent()).bg(bgc)), cols[2]);
        f.render_widget(Paragraph::new("[del]").style(Style::default().fg(bad()).bg(bgc)), cols[3]);
        y += 2;
    }
}

fn draw_modal(f:&mut ratatui::Frame, _app:&mut App, area:Rect, modal:Modal) {
    let (title, lines, hint) = match modal {
        Modal::Help => ("Help".to_string(), vec![
            Line::from("Mouse: click nav/buttons/cards/checkboxes/[edit]/[del]."),
            Line::from("Keyboard: Tab switch view, j/k or arrows move, Enter open/confirm."),
            Line::from("Board: h/l column, a add topic, e edit, d delete, Enter open."),
            Line::from("Detail: s add subtopic, a add task, e edit task, d delete task, Space toggle done, E/D subtopic edit/delete."),
            Line::from("Global: 1-5 range, p pause clock, b backup, r refresh, ? help, q quit, Esc back/cancel."),
        ], "Press Enter/Esc to close"),
        Modal::Info{title, body} => (title, vec![Line::from(body)], "Enter/Esc to close"),
        Modal::ConfirmDelete{kind,label,detail,..} => (format!("Delete {kind}"), vec![Line::from(format!("Delete '{label}'?")), Line::from(detail), Line::from(""), Line::from(Span::styled("Press y/Enter to delete, n/Esc to cancel.", Style::default().fg(bad())))], "y = delete, n = cancel"),
        Modal::CustomRange{start,end,field} => ("Custom range".to_string(), vec![
            Line::from(vec![Span::styled("Start (YYYY-MM-DD): ", Style::default().fg(muted())), Span::styled(start, Style::default().fg(if field==0 {accent()} else {text()}).add_modifier(if field==0{Modifier::UNDERLINED}else{Modifier::empty()}))]),
            Line::from(vec![Span::styled("End   (YYYY-MM-DD): ", Style::default().fg(muted())), Span::styled(end, Style::default().fg(if field==1 {accent()} else {text()}).add_modifier(if field==1{Modifier::UNDERLINED}else{Modifier::empty()}))]),
        ], "Tab switch field · Enter apply · Esc cancel"),
        Modal::AddTopic{category,title,desc,field} => (format!("Add topic ({})", category_label(&category)), vec![
            Line::from(vec![Span::styled("Title: ", Style::default().fg(muted())), Span::styled(title, Style::default().fg(if field==0 {accent()} else {text()}).add_modifier(if field==0{Modifier::UNDERLINED}else{Modifier::empty()}))]),
            Line::from(vec![Span::styled("Desc:  ", Style::default().fg(muted())), Span::styled(desc, Style::default().fg(if field==1 {accent()} else {text()}).add_modifier(if field==1{Modifier::UNDERLINED}else{Modifier::empty()}))]),
        ], "Tab switch · Enter save · Esc cancel"),
        Modal::EditTopic{category,title,desc,field,..} => (format!("Edit topic ({})", category_label(&category)), vec![
            Line::from(vec![Span::styled("Title: ", Style::default().fg(muted())), Span::styled(title, Style::default().fg(if field==0 {accent()} else {text()}).add_modifier(if field==0{Modifier::UNDERLINED}else{Modifier::empty()}))]),
            Line::from(vec![Span::styled("Desc:  ", Style::default().fg(muted())), Span::styled(desc, Style::default().fg(if field==1 {accent()} else {text()}).add_modifier(if field==1{Modifier::UNDERLINED}else{Modifier::empty()}))]),
        ], "Tab switch · Enter save · Esc cancel"),
        Modal::AddSubtopic{title,desc,field,..} => ("Add subtopic".into(), vec![
            Line::from(vec![Span::styled("Title: ", Style::default().fg(muted())), Span::styled(title, Style::default().fg(if field==0 {accent()} else {text()}).add_modifier(if field==0{Modifier::UNDERLINED}else{Modifier::empty()}))]),
            Line::from(vec![Span::styled("Desc:  ", Style::default().fg(muted())), Span::styled(desc, Style::default().fg(if field==1 {accent()} else {text()}).add_modifier(if field==1{Modifier::UNDERLINED}else{Modifier::empty()}))]),
        ], "Tab switch · Enter save · Esc cancel"),
        Modal::EditSubtopic{title,desc,field,..} => ("Edit subtopic".into(), vec![
            Line::from(vec![Span::styled("Title: ", Style::default().fg(muted())), Span::styled(title, Style::default().fg(if field==0 {accent()} else {text()}).add_modifier(if field==0{Modifier::UNDERLINED}else{Modifier::empty()}))]),
            Line::from(vec![Span::styled("Desc:  ", Style::default().fg(muted())), Span::styled(desc, Style::default().fg(if field==1 {accent()} else {text()}).add_modifier(if field==1{Modifier::UNDERLINED}else{Modifier::empty()}))]),
        ], "Tab switch · Enter save · Esc cancel"),
        Modal::AddTask{title,date,notes,field,..} => ("Add task".into(), vec![
            Line::from(vec![Span::styled("Title: ", Style::default().fg(muted())), Span::styled(title, Style::default().fg(if field==0 {accent()} else {text()}).add_modifier(if field==0{Modifier::UNDERLINED}else{Modifier::empty()}))]),
            Line::from(vec![Span::styled("Date:  ", Style::default().fg(muted())), Span::styled(date, Style::default().fg(if field==1 {accent()} else {text()}).add_modifier(if field==1{Modifier::UNDERLINED}else{Modifier::empty()}))]),
            Line::from(vec![Span::styled("Notes: ", Style::default().fg(muted())), Span::styled(notes, Style::default().fg(if field==2 {accent()} else {text()}).add_modifier(if field==2{Modifier::UNDERLINED}else{Modifier::empty()}))]),
        ], "Tab switch · Enter save · Esc cancel"),
        Modal::EditTask{title,date,notes,field,..} => ("Edit task".into(), vec![
            Line::from(vec![Span::styled("Title: ", Style::default().fg(muted())), Span::styled(title, Style::default().fg(if field==0 {accent()} else {text()}).add_modifier(if field==0{Modifier::UNDERLINED}else{Modifier::empty()}))]),
            Line::from(vec![Span::styled("Date:  ", Style::default().fg(muted())), Span::styled(date, Style::default().fg(if field==1 {accent()} else {text()}).add_modifier(if field==1{Modifier::UNDERLINED}else{Modifier::empty()}))]),
            Line::from(vec![Span::styled("Notes: ", Style::default().fg(muted())), Span::styled(notes, Style::default().fg(if field==2 {accent()} else {text()}).add_modifier(if field==2{Modifier::UNDERLINED}else{Modifier::empty()}))]),
        ], "Tab switch · Enter save · Esc cancel"),
    };
    let area = centered(area, 72, (lines.len() as u16 + 5).max(8));
    f.render_widget(Clear, area);
    let mut all = lines;
    all.push(Line::from(""));
    all.push(Line::from(Span::styled(hint, Style::default().fg(muted()))));
    let block = Block::default().borders(Borders::ALL).border_style(Style::default().fg(accent())).style(Style::default().bg(Color::Rgb(250,252,255)).fg(text()))
        .title(Span::styled(format!(" {title} "), Style::default().fg(accent()).add_modifier(Modifier::BOLD)));
    f.render_widget(Paragraph::new(all).block(block).wrap(Wrap{trim:false}), area);
}

fn main() -> Result<()> {
    let base = std::env::current_dir()?;
    let data_dir = base.join("data");
    std::fs::create_dir_all(&data_dir)?;
    let db = Database::open(data_dir.join("path_tracker.duckdb"))?;
    // startup backup best-effort
    let _ = db.backup_if_needed_today();
    {
        let repo = Repo::new(&db.con);
        let _ = repo.recover_orphan_sessions();
    }

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new(&db)?;
    let tick_rate = Duration::from_secs(1);
    let mut last_tick = Instant::now();

    let res = run_app(&mut terminal, &db, &mut app, tick_rate, &mut last_tick);

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture)?;
    terminal.show_cursor()?;

    // graceful shutdown
    {
        let repo = Repo::new(&db.con);
        for (day, secs) in app.tracker.drain_unflushed() { let _ = repo.add_usage(day, secs); }
        let _ = repo.close_session(&app.session_id);
    }

    if let Err(err) = res { eprintln!("Error: {err:?}"); }
    Ok(())
}

fn run_app(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>, db: &Database, app: &mut App, tick_rate: Duration, last_tick: &mut Instant) -> Result<()> {
    loop {
        terminal.draw(|f| draw(f, app))?;

        if app.status == "__BACKUP__" {
            match db.backup() {
                Ok(path) => { app.status = format!("Backup saved: {}", path.display()); }
                Err(e) => { app.status = format!("Backup failed: {e}"); }
            }
        }

        let timeout = tick_rate.saturating_sub(last_tick.elapsed());
        if event::poll(timeout)? {
            match event::read()? {
                Event::Key(key) => app.handle_key(&db.con, key),
                Event::Mouse(me) => app.handle_mouse(&db.con, me),
                Event::Resize(_,_) => {}
                _ => {}
            }
        }
        if last_tick.elapsed() >= tick_rate {
            app.tick(&db.con);
            *last_tick = Instant::now();
        }
        if app.should_quit { return Ok(()); }
    }
}
