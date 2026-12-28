//! Rendering + hitboxes. Zero application state mutation besides hitboxes.

use chrono::NaiveDate;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::Canvas;
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap};
use ratatui::symbols;
use ratatui::Frame;

use crate::app::{App, DashPane, DetailFocus, Hitboxes, Modal, ModalAction, Page, RangeKind};
use crate::clock::draw_clock;
use crate::repo::{bucket_completions, bucket_series, category_label, Task, CATEGORIES};
use crate::theme;

pub fn draw(f: &mut Frame, app: &mut App, hits: &mut Hitboxes) {
    *hits = Hitboxes::default();
    f.render_widget(Block::default().style(theme::base()), f.area());

    let root = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Length(28), Constraint::Min(45)]).split(f.area());
    draw_sidebar(f, app, hits, root[0]);

    let main = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(5), Constraint::Length(3)])
        .split(root[1]);
    draw_tabs(f, app, hits, main[0]);
    match app.page {
        Page::Dashboard => draw_dashboard(f, app, hits, main[1]),
        Page::Board => draw_board(f, app, hits, main[1]),
        Page::Detail => draw_detail(f, app, hits, main[1]),
    }
    draw_status(f, app, main[2]);

    if let Some(modal) = &app.modal {
        draw_modal(f, hits, f.area(), modal);
    }
    if app.screen_blurred {
        draw_blur_overlay(f);
    }
}

fn draw_blur_overlay(f: &mut Frame) {
    let area = f.area();
    {
        let buf = f.buffer_mut();
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                let cell = &mut buf[(x, y)];
                if cell.symbol() != " " {
                    cell.set_symbol("░").set_fg(theme::muted()).set_bg(theme::bg());
                }
            }
        }
    }
    let w = area.width.min(30);
    let h = area.height.min(4);
    let rect = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    };
    f.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme::border()))
        .style(theme::panel());
    f.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled("Screen blurred", Style::default().fg(theme::text()).add_modifier(Modifier::BOLD))),
            Line::from(Span::styled("Press g to show", Style::default().fg(theme::muted()))),
        ])
        .alignment(Alignment::Center)
        .block(block),
        rect,
    );
}

fn draw_sidebar(f: &mut Frame, app: &App, hits: &mut Hitboxes, area: Rect) {
    let clock_h = if area.height >= 28 { 14 } else { 11 };
    // Match the dashboard's bottom category row height, but keep the
    // shortcuts panel at least 5 rows tall.
    let main_h = area.height.saturating_sub(6); // tabs (3) + status (3)
    let kpi_h = if main_h < 26 { 3 } else { 11 };
    let bottom_h = charts_bottom_h(main_h.saturating_sub(1 + kpi_h));
    let max_books = area.height.saturating_sub(1 + clock_h + 3 + 5);
    let books_h = bottom_h.min(max_books).max(4);
    let rows = Layout::default().direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),       // title
            Constraint::Length(clock_h), // clock
            Constraint::Length(3),       // pause + backup side by side
            Constraint::Min(5),          // keyboard shortcuts (always visible)
            Constraint::Length(books_h), // books
        ]).split(area);

    f.render_widget(Paragraph::new(Line::from(vec![
        Span::styled(" Path Tracker", Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD)),
        Span::styled("  · 1y plan", Style::default().fg(theme::muted())),
    ])).style(theme::surface()), rows[0]);

    draw_clock(f, rows[1], &app.tracker);

    let actions = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 2), Constraint::Ratio(1, 2)]).split(rows[2]);
    hits.pause_btn = actions[0];
    hits.backup_btn = actions[1];
    let pause_style = if app.tracker.paused {
        Style::default().bg(theme::warn()).fg(theme::bg()).add_modifier(Modifier::BOLD)
    } else { theme::surface_alt() };
    let pause_label = if app.tracker.paused { "▶ Resume (p)" } else { "⏸ Pause (p)" };
    let block_style = Style::default().bg(theme::panel()).fg(theme::text());
    f.render_widget(Paragraph::new(pause_label).style(pause_style)
        .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(theme::border())).style(block_style))
        .alignment(Alignment::Center), actions[0]);
    f.render_widget(Paragraph::new("Backup (b)").style(theme::surface_alt())
        .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(theme::border())).style(block_style))
        .alignment(Alignment::Center), actions[1]);

    draw_shortcuts(f, app, rows[3]);
    draw_books(f, app, hits, rows[4]);
}

fn draw_books(f: &mut Frame, app: &App, hits: &mut Hitboxes, area: Rect) {
    let block = Block::default().borders(Borders::ALL)
        .border_style(Style::default().fg(theme::border_soft()))
        .style(theme::surface())
        .title(Span::styled(" Books ", Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD)));
    f.render_widget(block.clone(), area);
    let inner = block.inner(area);
    if inner.height == 0 || inner.width == 0 { return; }

    let btn = Rect { x: inner.x, y: inner.y, width: inner.width, height: 1 };
    hits.book_add_btn = btn;
    let label = if app.page == Page::Dashboard { " + Add book (a)" } else { " + Add book" };
    f.render_widget(Paragraph::new(label)
        .style(Style::default().bg(theme::naviblue()).fg(ratatui::style::Color::White).add_modifier(Modifier::BOLD))
        .alignment(Alignment::Center), btn);

    if inner.height < 2 { return; }
    let list = Rect { x: inner.x, y: inner.y + 1, width: inner.width, height: inner.height - 1 };
    hits.book_list = list;
    if app.books.is_empty() {
        f.render_widget(Paragraph::new(Span::styled(" no books yet", Style::default().fg(theme::muted()))).style(theme::surface()), list);
        return;
    }
    let visible = list.height as usize;
    let start = app.book_scroll.min(app.books.len().saturating_sub(visible));
    for (i, b) in app.books.iter().skip(start).take(visible).enumerate() {
        let row = Rect { x: list.x, y: list.y + i as u16, width: list.width, height: 1 };
        let cols = Layout::default().direction(Direction::Horizontal)
            .constraints([Constraint::Min(5), Constraint::Length(7), Constraint::Length(6)])
            .split(row);
        let title_w = cols[0].width as usize;
        let label = format!(" • {}", clip_text(&b.title, title_w.saturating_sub(3)));
        f.render_widget(Paragraph::new(Span::styled(label, Style::default().fg(theme::text()))).style(theme::surface()), cols[0]);
        hits.book_edit.push((cols[1], b.id.clone()));
        hits.book_del.push((cols[2], b.id.clone()));
        f.render_widget(Paragraph::new(Span::styled(" [edit]", Style::default().fg(theme::accent()))).style(theme::surface()), cols[1]);
        f.render_widget(Paragraph::new(Span::styled(" [del]", Style::default().fg(theme::bad()))).style(theme::surface()), cols[2]);
    }
}

fn shortcut(k: &'static str, d: &'static str) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!(" {k:<8}"), Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD)),
        Span::styled(d.to_string(), Style::default().fg(theme::text())),
    ])
}

fn global_shortcuts_line() -> Line<'static> {
    Line::from(vec![
        Span::styled(" p", Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD)),
        Span::styled(" pause  ", Style::default().fg(theme::text())),
        Span::styled("b", Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD)),
        Span::styled(" backup  ", Style::default().fg(theme::text())),
        Span::styled("q", Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD)),
        Span::styled(" quit", Style::default().fg(theme::text())),
    ])
}

fn shortcut_lines(app: &App) -> Vec<Line<'static>> {
    let dim = |s: &'static str| Line::from(Span::styled(s.to_string(), Style::default().fg(theme::muted())));
    if let Some(modal) = &app.modal {
        return match modal {
            Modal::ConfirmDelete { .. } => vec![
                shortcut("y/Enter", "delete"),
                shortcut("n/Esc", "cancel"),
            ],
            Modal::Help | Modal::Info { .. } => vec![
                shortcut("Enter", "close"),
                shortcut("Esc", "close"),
            ],
            _ => vec![
                shortcut("Tab", "next field"),
                shortcut("Enter", "save / apply"),
                shortcut("Esc", "cancel"),
                shortcut("Bksp", "delete char"),
            ],
        };
    }
    match app.page {
        Page::Dashboard => vec![
            shortcut("Tab", "switch view"),
            shortcut("1-5", "time range"),
            shortcut("h/l", "range · r refresh"),
            shortcut("↑/↓", "scroll · ←/→ box"),
            shortcut("g", "blur screen"),
            shortcut("PgUp/Dn", "page · Home/End"),
            shortcut("Enter", "open Board"),
            global_shortcuts_line(),
            shortcut("?", "all shortcuts"),
            dim(" click pane · wheel scroll"),
        ],
        Page::Board => vec![
            shortcut("←/→", "column (h/l)"),
            shortcut("↑/↓", "topic (j/k)"),
            shortcut("g", "blur screen"),
            shortcut("Enter", "open topic"),
            shortcut("a/e/d", "add/edit/del"),
            shortcut("Tab", "view · ? help"),
            global_shortcuts_line(),
            dim(" Click cards · Esc back"),
        ],
        Page::Detail => vec![
            shortcut("↑/↓", "move in pane"),
            Line::from(vec![
                Span::styled(" Esc", Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD)),
                Span::styled(" back · g blur", Style::default().fg(theme::text())),
            ]),
            shortcut("←/→", "switch pane"),
            shortcut("Enter", "subtopic → tasks"),
            shortcut("a/s", "task / subtopic"),
            shortcut("Space", "done · e edit"),
            Line::from(vec![
                Span::styled(" d", Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD)),
                Span::styled(" del  ", Style::default().fg(theme::text())),
                Span::styled("Esc", Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD)),
                Span::styled(" back  ", Style::default().fg(theme::text())),
                Span::styled("?", Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD)),
                Span::styled(" help", Style::default().fg(theme::text())),
            ]),
            global_shortcuts_line(),
            shortcut("Tab", "switch view"),
        ],
    }
}

fn draw_shortcuts(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default().borders(Borders::ALL)
        .border_style(Style::default().fg(theme::border_soft()))
        .style(theme::surface())
        .title(Span::styled(" Shortcuts ", Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD)));
    let lines = shortcut_lines(app);
    f.render_widget(Paragraph::new(lines).block(block).style(theme::surface()), area);
}

fn draw_tabs(f: &mut Frame, app: &App, hits: &mut Hitboxes, area: Rect) {
    let block = Block::default().borders(Borders::ALL)
        .border_style(Style::default().fg(theme::border_soft()))
        .style(theme::surface());
    f.render_widget(block.clone(), area);
    let inner = block.inner(area);
    let cols = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 1); 2]).split(inner);
    for (i, page) in Page::ALL.iter().enumerate() {
        hits.tabs.push((cols[i], *page));
        let active = app.page == *page || (*page == Page::Board && app.page == Page::Detail);
        let style = if active { theme::active_pill() } else { theme::inactive_pill() };
        let label = format!(" {}   {}\n", page.label(), page.key_hint());
        f.render_widget(Paragraph::new(label).style(style).alignment(Alignment::Center), cols[i]);
    }
}

fn draw_status(f: &mut Frame, app: &App, area: Rect) {
    let p = Paragraph::new(app.status.clone())
        .style(Style::default().bg(theme::panel_alt()).fg(theme::text()))
        .block(Block::default().borders(Borders::ALL)
            .border_style(Style::default().fg(theme::border_soft()))
            .title(Span::styled(" Status ", Style::default().fg(theme::muted()))));
    f.render_widget(p, area);
}

// ---------- dashboard ----------
fn draw_kpi_card(
    f: &mut Frame,
    rect: Rect,
    title: &str,
    value: &str,
    title_color: ratatui::style::Color,
    value_color: ratatui::style::Color,
) {
    let interior = rect.width.saturating_sub(2) as usize;
    let title_text = if title.chars().count() + 1 <= interior {
        format!(" {title}")
    } else {
        title.to_string()
    };
    let block = Block::default().borders(Borders::ALL)
        .border_style(Style::default().fg(theme::border_soft()))
        .style(theme::surface())
        .title(Span::styled(title_text, Style::default().fg(title_color).add_modifier(Modifier::BOLD)));
    f.render_widget(Paragraph::new(Span::styled(value.to_string(), Style::default().fg(value_color).add_modifier(Modifier::BOLD)))
        .alignment(Alignment::Center).block(block), rect);
}

fn pick_kpi_title(options: &[&str], card_width: u16) -> (String, bool) {
    let avail = card_width.saturating_sub(2) as usize;
    for opt in options {
        if opt.chars().count() <= avail {
            return (opt.to_string(), opt.to_ascii_lowercase().contains("open"));
        }
    }
    let last = options.last().copied().unwrap_or("");
    (clip_text(last, avail.max(1)), last.to_ascii_lowercase().contains("open"))
}

fn format_focus_hours_value_days(total_seconds: i64, range: RangeKind, range_days: i64, _value_width: u16) -> String {
    let total_hours = total_seconds.max(0) as f64 / 3600.0;
    match range {
        RangeKind::Weekly | RangeKind::Monthly => {
            let avg = total_hours / range_days.max(1) as f64;
            format!("{avg:.1}h/d")
        }
        _ => format!("{total_hours:.1}h"),
    }
}

fn draw_category_kpi_row(
    f: &mut Frame,
    rect: Rect,
    cat: &str,
    stat: &crate::repo::CategoryStat,
) {
    if rect.height == 0 || rect.width < 12 { return; }
    let color = theme::cat_color(cat);
    let label_w = if rect.width >= 64 { 12u16 } else { 6u16 };
    let full_label = category_label(cat);
    let short_label = match cat {
        "theoretical" => "Theory",
        "technical" => "Tech",
        "soft_skills" => "Soft",
        _ => cat,
    };
    let label = if full_label.chars().count() <= label_w as usize { full_label } else { short_label };
    let label_rect = Rect { x: rect.x, y: rect.y + rect.height.saturating_sub(1) / 2, width: label_w, height: 1 };
    f.render_widget(Paragraph::new(Span::styled(label.to_string(), Style::default().fg(color).add_modifier(Modifier::BOLD)))
        .alignment(Alignment::Center), label_rect);

    let full_cards_w = rect.width - label_w;
    let right_w = full_cards_w / 5;
    let cards_rect = Rect { x: rect.x + label_w, y: rect.y, width: full_cards_w - right_w, height: rect.height };
    let cols = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 4); 4]).split(cards_rect);

    // Compact mode for very short rows: single-line "Label: value" cells.
    if rect.height < 3 {
        let items: [(&str, String, ratatui::style::Color); 4] = [
            ("Topics", stat.open_topics.to_string(), color),
            ("Subs", stat.open_subtopics.to_string(), color),
            ("Tasks", stat.open_tasks.to_string(), color),
            ("Overdue", stat.overdue_open.to_string(), if stat.overdue_open > 0 { theme::bad() } else { theme::muted() }),
        ];
        for (i, (name, val, vcolor)) in items.iter().enumerate() {
            let text = clip_text(&format!("{name} {val}"), cols[i].width as usize);
            f.render_widget(
                Paragraph::new(Span::styled(text, Style::default().fg(*vcolor)))
                    .alignment(Alignment::Center),
                cols[i],
            );
        }
        return;
    }

    let metrics: [(&str, &[&str], i64, ratatui::style::Color); 4] = [
        ("topics", &["Total topics (open)", "Topics (open)", "Open topics", "Topics", "Top"], stat.open_topics, color),
        ("subtopics", &["Total subtopics (open)", "Subtopics (open)", "Open subtopics", "Subtopics", "Subs"], stat.open_subtopics, color),
        ("tasks", &["Total tasks (open)", "Tasks (open)", "Open tasks", "Tasks"], stat.open_tasks, color),
        ("overdue", &["Overdue (open)", "Overdue open", "Overdue", "Late"], stat.overdue_open,
            if stat.overdue_open > 0 { theme::bad() } else { theme::muted() }),
    ];
    for (i, (_key, title_options, count, value_color)) in metrics.iter().enumerate() {
        let (title, title_has_open) = pick_kpi_title(title_options, cols[i].width);
        let inner_w = cols[i].width.saturating_sub(2) as usize;
        let with_suffix = format!("{count} open");
        let value = if !title_has_open && with_suffix.chars().count() <= inner_w {
            with_suffix
        } else {
            count.to_string()
        };
        draw_kpi_card(f, cols[i], &title, &value, *value_color, *value_color);
    }
}

fn draw_kpi_summary(
    f: &mut Frame,
    app: &App,
    hits: &mut Hitboxes,
    rect: Rect,
    focus_value: &str,
) {
    if rect.width < 4 || rect.height == 0 { return; }
    let streak = app.dashboard.streak_days;
    let streak_text = if streak == 1 { "1 day".to_string() } else { format!("{streak} days") };

    if rect.height < 5 {
        // Compact single-line KPI rows: stack the three items across the rows.
        let lines = [
            (format!("Focus {focus_value}"), theme::accent()),
            (format!("Streak {streak}d"), theme::good()),
            ("Blur (g)".to_string(), theme::accent()),
        ];
        for (i, (text, color)) in lines.iter().enumerate() {
            if i as u16 >= rect.height { break; }
            let row = Rect { x: rect.x, y: rect.y + i as u16, width: rect.width, height: 1 };
            let label = clip_text(text, rect.width as usize);
            let style = if i == 2 {
                theme::active_pill()
            } else {
                Style::default().fg(*color)
            };
            f.render_widget(Paragraph::new(label).style(style).alignment(Alignment::Center), row);
            if i == 2 { hits.blur_btn = row; }
        }
        return;
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme::border_soft()))
        .style(theme::surface());
    f.render_widget(block.clone(), rect);
    let inner = block.inner(rect);
    if inner.height < 3 || inner.width < 4 { return; }
    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Ratio(1, 3); 3])
        .split(inner);
    let (focus_title, _) = pick_kpi_title(&["Focus Hours", "Focus hrs", "Focus"], inner.width);
    f.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled(focus_title, Style::default().fg(theme::muted()).add_modifier(Modifier::BOLD))),
            Line::from(Span::styled(focus_value.to_string(), Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD))),
        ]).alignment(Alignment::Center),
        parts[0],
    );
    f.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled("Streak", Style::default().fg(theme::muted()).add_modifier(Modifier::BOLD))),
            Line::from(Span::styled(streak_text, Style::default().fg(theme::good()).add_modifier(Modifier::BOLD))),
        ]).alignment(Alignment::Center),
        parts[1],
    );
    let btn_y = parts[2].y + parts[2].height.saturating_sub(1) / 2;
    let btn = Rect { x: inner.x, y: btn_y, width: inner.width, height: 1 };
    f.render_widget(
        Paragraph::new(clip_text(" Blur (g) ", inner.width as usize))
            .style(theme::active_pill())
            .alignment(Alignment::Center),
        btn,
    );
    hits.blur_btn = btn;
}

fn draw_dashboard(f: &mut Frame, app: &mut App, hits: &mut Hitboxes, area: Rect) {
    // Slim header (range tabs + date), 3 per-category KPI rows, then charts.
    let kpi_h = if area.height < 26 { 3 } else { 11 };
    let gap1 = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(kpi_h), Constraint::Min(1)])
        .split(area);

    let header = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(72), Constraint::Percentage(28)]).split(gap1[0]);
    let cols = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 5); 5]).split(header[0]);
    for (i, rk) in RangeKind::ALL.iter().enumerate() {
        let rect = cols[i];
        hits.range_tabs.push((rect, *rk));
        let active = app.range == *rk;
        let label = rk.label();
        let text = if rect.width as usize >= label.len() + 4 { format!("  {label}  ") } else { label.to_string() };
        let style = if active { theme::range_active_pill() } else { theme::inactive_pill() };
        f.render_widget(Paragraph::new(text).style(style).alignment(Alignment::Center), rect);
    }
    let (s_date, e_date) = app.current_range();
    let mut range_text = format!("{} → {}", s_date.format("%d %b"), e_date.format("%d %b"));
    let date_w = header[1].width as usize;
    if date_w >= range_text.chars().count() + 6 {
        range_text.push_str(" · h/l");
    }
    if date_w > range_text.chars().count() {
        range_text.push(' ');
    }
    f.render_widget(Paragraph::new(Span::styled(range_text, Style::default().fg(theme::muted())))
        .alignment(Alignment::Right), header[1]);

    let cat_row_h = if kpi_h == 3 { 1 } else { 3 };
    let kpi_rows: Vec<Rect> = if kpi_h == 3 {
        Layout::default().direction(Direction::Vertical)
            .constraints([Constraint::Length(cat_row_h); 3]).split(gap1[1]).to_vec()
    } else {
        Layout::default().direction(Direction::Vertical)
            .constraints([Constraint::Length(cat_row_h); 3]).split(gap1[1]).to_vec()
    };

    let focus_total = app.dashboard.total_seconds;
    let range_days = app.dashboard.series.len().max(1) as i64;
    let range = app.range;
    for (cat_idx, cat) in CATEGORIES.iter().enumerate() {
        let stat = app.dashboard.category_stats.iter()
            .find(|s| s.category == *cat).cloned().unwrap_or_default();
        let row = kpi_rows[cat_idx];
        draw_category_kpi_row(f, row, cat, &stat);
    }

    // Merge the rightmost KPI column of the three category rows into one box.
    if let (Some(first), Some(last)) = (kpi_rows.first(), kpi_rows.last()) {
        let rows_bottom = last.y + last.height;
        let summary_h = rows_bottom.saturating_sub(first.y);
        let label_w = if area.width >= 64 { 12u16 } else { 6u16 };
        let right_w = area.width.saturating_sub(label_w) / 5;
        let focus_value = format_focus_hours_value_days(
            focus_total, range, range_days, right_w.saturating_sub(2),
        );
        let summary = Rect {
            x: area.x + area.width.saturating_sub(right_w),
            y: first.y,
            width: right_w,
            height: summary_h,
        };
        draw_kpi_summary(f, app, hits, summary, &focus_value);
    }

    draw_charts(f, app, hits, gap1[2]);
}

/// Render bars that fill the panel width, with value labels above each bar
/// and x labels along the bottom. Drawn directly into the buffer so no space
/// is wasted on centered/undersized default widgets.
/// Render a dot plot: one dot per bucket at its value height, with the
/// numeric value above the dot and the bucket label along the bottom.
/// Used for non-daily Completions and Focus hours panels.
fn vertical_bars(f: &mut Frame, area: Rect, title: &str, data: &[(String, u64)], color: ratatui::style::Color) {
    let block = chart_block(title, color);
    f.render_widget(block.clone(), area);
    let inner = block.inner(area);
    if inner.height < 3 || inner.width < 3 || data.is_empty() { return; }
    let n = data.len();
    let slot = (inner.width as usize / n).max(1);
    let plot_h = (inner.height - 2) as u64; // rows for dots + one value label row above the tallest
    let max_v = data.iter().map(|(_, v)| *v).max().unwrap_or(1).max(1);
    let baseline = inner.y + inner.height - 2;
    let label_y = inner.y + inner.height - 1;
    let right = inner.x + inner.width;
    let buf = f.buffer_mut();
    for (i, (lbl, val)) in data.iter().enumerate() {
        let x0 = inner.x + (i * slot) as u16;
        if x0 >= right { break; }
        let cx = (x0 + (slot as u16).saturating_sub(1) / 2).min(right - 1);
        let bh = if *val == 0 { 0 } else { ((*val * plot_h) / max_v).max(1) as u16 };
        let dot_y = if bh == 0 { baseline } else { baseline.saturating_sub(bh.saturating_sub(1)) };
        let (dot, dot_color) = if *val == 0 { ("·", theme::muted()) } else { ("●", color) };
        buf[(cx, dot_y)].set_symbol(dot).set_fg(dot_color).set_bg(theme::panel());
        // numeric value directly above the dot, including zero
        let val_s = val.to_string();
        let vy = dot_y.saturating_sub(1);
        if vy >= inner.y {
            let vx = cx.saturating_sub(val_s.len() as u16 / 2);
            for (k, ch) in val_s.chars().enumerate() {
                let xx = vx + k as u16;
                if xx >= inner.x && xx < right {
                    buf[(xx, vy)].set_symbol(&ch.to_string()).set_fg(dot_color).set_bg(theme::panel());
                }
            }
        }
        // x label along the bottom
        let l: String = lbl.chars().take(slot.saturating_sub(1).max(1)).collect();
        let lx = x0 + ((slot as u16).saturating_sub(l.len() as u16)) / 2;
        for (k, ch) in l.chars().enumerate() {
            let xx = lx + k as u16;
            if xx < right {
                buf[(xx, label_y)].set_symbol(&ch.to_string()).set_fg(theme::muted());
            }
        }
    }
}

fn draw_centered_label(buf: &mut ratatui::buffer::Buffer, x0: u16, width: u16, y: u16, text: &str, fg: ratatui::style::Color) {
    let len = text.chars().count() as u16;
    if width == 0 || len > width { return; }
    let start = x0 + (width - len) / 2;
    for (i, ch) in text.chars().enumerate() {
        let x = start + i as u16;
        buf[(x, y)].set_symbol(&ch.to_string()).set_fg(fg);
    }
}

/// Draw one horizontal bar row: label on the left, gray track + green fill in
/// the middle, and a right-aligned data label. Positions are precomputed so
/// every row in a section lines up.
#[allow(clippy::too_many_arguments)]
fn draw_hbar_row(
    buf: &mut ratatui::buffer::Buffer,
    x: u16, y: u16, width: u16,
    label: &str, label_color: ratatui::style::Color,
    label_w: u16, bar_w: u16, stat_w: u16,
    fill: u64, total: u64,
    stat: &str, stat_color: ratatui::style::Color,
) {
    let lbl = clip_text(label, label_w as usize);
    for (i, ch) in lbl.chars().enumerate() {
        let xx = x + i as u16;
        if xx < x + width {
            buf[(xx, y)].set_symbol(&ch.to_string()).set_fg(label_color);
        }
    }
    let bar_x = x + label_w + 1;
    if bar_w > 0 && total > 0 && bar_x + bar_w <= x + width {
        for dx in 0..bar_w {
            buf[(bar_x + dx, y)].set_symbol("█").set_fg(theme::track());
        }
        let filled = if fill == 0 {
            0
        } else {
            ((fill.min(total) * bar_w as u64 + total / 2) / total) as u16
        };
        let filled = if fill > 0 { filled.max(1).min(bar_w) } else { 0 };
        for dx in 0..filled {
            buf[(bar_x + dx, y)].set_symbol("█").set_fg(theme::good());
        }
    }
    let stat_x = x + width.saturating_sub(stat_w);
    let stat_text = format!("{:>width$}", clip_text(stat, stat_w as usize), width = stat_w as usize);
    for (i, ch) in stat_text.chars().enumerate() {
        let xx = stat_x + i as u16;
        if (i as u16) < stat_w && xx < x + width {
            buf[(xx, y)].set_symbol(&ch.to_string()).set_fg(stat_color);
        }
    }
}

/// Draw a centered horizontal divider with an embedded sub-heading label,
/// e.g. `───────── By tasks ─────────`.
fn draw_divider_heading(buf: &mut ratatui::buffer::Buffer, x: u16, y: u16, width: u16, label: &str) {
    if width == 0 { return; }
    for dx in 0..width {
        let cell = &mut buf[(x + dx, y)];
        cell.set_symbol("─").set_fg(theme::border_soft()).set_bg(theme::panel());
    }
    let text = format!(" {label} ");
    let tlen = text.chars().count() as u16;
    if tlen + 4 <= width {
        let start = x + (width - tlen) / 2;
        for (i, ch) in text.chars().enumerate() {
            let xx = start + i as u16;
            let cell = &mut buf[(xx, y)];
            cell.set_symbol(&ch.to_string()).set_style(
                Style::default().fg(theme::muted()).bg(theme::panel()).add_modifier(Modifier::BOLD),
            );
        }
    }
}

/// Daily Completions chart: box split horizontally into two category charts.
/// Upper: category completion by topics (a topic counts as done when all of
/// its tasks due today are completed). Lower: category completion by tasks due
/// today. Both halves use the same category labels (Theory / Tech / Soft),
/// differing only in the completed/total (percentage) numbers and bar fill.
fn draw_daily_completions(f: &mut Frame, area: Rect, tasks: &[Task]) {
    let inner_h_guess = area.height.saturating_sub(2);
    let inner_w_guess = area.width.saturating_sub(2);
    let compact_title = inner_h_guess < 8;
    let title = if compact_title && inner_w_guess >= " Completions · By topics ".chars().count() as u16 {
        " Completions · By topics "
    } else {
        " Completions "
    };
    let block = chart_block(title, theme::good());
    f.render_widget(block.clone(), area);
    let inner = block.inner(area);
    if inner.height < 2 || inner.width < 8 { return; }

    if tasks.is_empty() {
        let msg = clip_text("No tasks due today", inner.width as usize);
        draw_centered_label(f.buffer_mut(), inner.x, inner.width, inner.y, &msg, theme::muted());
        return;
    }

    // Per-category topic completion (topics with tasks due today).
    let tree = group_today_tasks(tasks.iter());
    let mut topic_stats = [(0u64, 0u64); 3]; // (completed topics, total topics)
    for t in &tree {
        let Some(ci) = CATEGORIES.iter().position(|c| *c == t.category) else { continue };
        let total: usize = t.subtopics.iter().map(|s| s.tasks.len()).sum();
        let done: usize = t.subtopics.iter().flat_map(|s| &s.tasks)
            .filter(|tk| tk.status == "completed").count();
        topic_stats[ci].1 += 1;
        if total > 0 && done == total {
            topic_stats[ci].0 += 1;
        }
    }
    // Per-category task completion for today's tasks.
    let mut task_stats = [(0u64, 0u64); 3]; // (completed tasks, total tasks)
    for t in tasks {
        let Some(ci) = CATEGORIES.iter().position(|c| *c == t.category) else { continue };
        task_stats[ci].1 += 1;
        if t.status == "completed" {
            task_stats[ci].0 += 1;
        }
    }

    // Layout:
    // - inner height >= 8: dedicated "By topics" row, 3 topic bars, divider
    //   with "By tasks" label, 3 task bars.
    // - inner height == 7: "By topics" in the panel title, 3 topic bars,
    //   divider with "By tasks" label, 3 task bars.
    // - smaller: preserve the compact split with as many rows as fit.
    let (upper_y, upper_h, divider_y, lower_y, lower_h) = if inner.height >= 9 {
        // Split the panel into two equal halves, with the divider at the
        // exact midpoint. Each half holds its heading and three bars,
        // centred vertically inside its half.
        let remaining = inner.height - 1;
        let top_h = remaining / 2;
        let bottom_h = remaining - top_h;
        let divider_y = inner.y + top_h;
        let draw_heading = |f: &mut Frame, y: u16, text: &str| {
            f.render_widget(
                Paragraph::new(Span::styled(
                    text,
                    Style::default().fg(theme::muted()).add_modifier(Modifier::BOLD),
                )).alignment(Alignment::Center),
                Rect { x: inner.x, y, width: inner.width, height: 1 },
            );
        };
        let top_group_h = if top_h >= 4 { 4 } else { top_h.min(3) };
        let top_group_y = inner.y + (top_h - top_group_h) / 2;
        let (top_bars_y, top_bars_h) = if top_h >= 4 {
            draw_heading(f, top_group_y, "By topics");
            (top_group_y + 1, 3u16.min(top_h - 1))
        } else {
            (top_group_y, top_group_h)
        };
        let lower_region_y = divider_y + 1;
        let bottom_group_h = if bottom_h >= 4 { 4 } else { bottom_h.min(3) };
        let bottom_group_y = lower_region_y + (bottom_h - bottom_group_h) / 2;
        let (bottom_bars_y, bottom_bars_h) = if bottom_h >= 4 {
            draw_heading(f, bottom_group_y, "By tasks");
            (bottom_group_y + 1, 3u16.min(bottom_h - 1))
        } else {
            (bottom_group_y, bottom_group_h)
        };
        (top_bars_y, top_bars_h, divider_y, bottom_bars_y, bottom_bars_h)
    } else if inner.height == 7 {
        (inner.y, 3u16, inner.y + 3, inner.y + 4, 3u16)
    } else {
        let divider = inner.height >= 4;
        let usable = inner.height - divider as u16;
        let upper_h = (usable / 2).max(1);
        let lower_h = usable.saturating_sub(upper_h);
        let divider_y = inner.y + upper_h;
        let lower_y = divider_y + if divider { 1 } else { 0 };
        (inner.y, upper_h, divider_y, lower_y, lower_h)
    };
    if inner.height >= 4 {
        let label = if inner.height >= 9 {
            ""
        } else if inner.height >= 7 || inner.width >= 14 {
            "By tasks"
        } else {
            ""
        };
        draw_divider_heading(f.buffer_mut(), inner.x, divider_y, inner.width, label);
    }

    let pct_of = |done: u64, total: u64| if total > 0 { (done * 100 + total / 2) / total } else { 0 };
    let fmt_stat = |done: u64, total: u64, mode: u8| -> String {
        let pct = pct_of(done, total);
        match mode {
            0 => format!("{done}/{total} ({pct}%)"),
            1 => format!("{done}/{total}({pct}%)"),
            2 => format!("{done}/{total}"),
            _ => format!("{pct}%"),
        }
    };
    let label_modes: [([&str; 3], u16); 3] = [
        (["Theory", "Tech", "Soft"], 6),
        (["Theo", "Tech", "Soft"], 4),
        (["Th", "Te", "So"], 2),
    ];
    let candidates: [(usize, u8); 11] = [
        (0, 0), (0, 1), (1, 0), (1, 1), (2, 1),
        (0, 2), (1, 2), (2, 2), (0, 3), (1, 3), (2, 3),
    ];
    let mut chosen: Option<(usize, u8, u16, u16, u16)> = None;
    let mut fallback: Option<((usize, u8, u16, u16, u16), u16)> = None;
    for &(lm, sm) in &candidates {
        let label_w = label_modes[lm].1;
        let stat_w = topic_stats.iter().chain(task_stats.iter())
            .map(|&(d, t)| fmt_stat(d, t, sm).chars().count() as u16)
            .max()
            .unwrap_or(0);
        let bar_w = inner.width.saturating_sub(label_w + stat_w + 2);
        if fallback.as_ref().map(|(_, b)| bar_w > *b).unwrap_or(true) {
            fallback = Some(((lm, sm, label_w, stat_w, bar_w.max(1)), bar_w));
        }
        if bar_w >= 3 {
            chosen = Some((lm, sm, label_w, stat_w, bar_w));
            break;
        }
    }
    let (label_mode, stat_mode, label_w, stat_w, bar_w) =
        chosen.or_else(|| fallback.map(|(layout, _)| layout)).unwrap_or((2, 3, 2, 4, 1));
    let labels = &label_modes[label_mode].0;

    let buf = f.buffer_mut();
    for i in 0..3usize {
        if i as u16 >= upper_h { break; }
        let y = upper_y + i as u16;
        if y >= inner.y + inner.height { break; }
        let (done, total) = topic_stats[i];
        let stat = fmt_stat(done, total, stat_mode);
        let stat_color = if done > 0 { theme::good() } else { theme::muted() };
        draw_hbar_row(
            buf, inner.x, y, inner.width,
            labels[i], theme::cat_color(CATEGORIES[i]),
            label_w, bar_w, stat_w,
            done, total, &stat, stat_color,
        );
    }
    for i in 0..3usize {
        if i as u16 >= lower_h { break; }
        let y = lower_y + i as u16;
        if y >= inner.y + inner.height { break; }
        let (done, total) = task_stats[i];
        let stat = fmt_stat(done, total, stat_mode);
        let stat_color = if done > 0 { theme::good() } else { theme::muted() };
        draw_hbar_row(
            buf, inner.x, y, inner.width,
            labels[i], theme::cat_color(CATEGORIES[i]),
            label_w, bar_w, stat_w,
            done, total, &stat, stat_color,
        );
    }
}

/// Daily focus gauge: a donut whose ring fills across the 24-hour day.
const FOCUS_DAY_SECONDS: i64 = 24 * 3600;

fn format_focus_hours(total_seconds: i64) -> String {
    let hours = total_seconds.max(0) as f64 / 3600.0;
    format!("{hours:.1}h")
}

fn draw_focus_donut(f: &mut Frame, area: Rect, total_seconds: i64) {
    let block = chart_block(" Focus hours ", theme::accent());
    f.render_widget(block.clone(), area);
    let inner = block.inner(area);
    if inner.height == 0 || inner.width < 4 { return; }

    let seconds = total_seconds.max(0);
    let hours = format_focus_hours(seconds);
    let pct = (seconds * 100 + FOCUS_DAY_SECONDS / 2) / FOCUS_DAY_SECONDS;
    let progress = (seconds as f64 / FOCUS_DAY_SECONDS as f64).clamp(0.0, 1.0);
    let candidates = [
        format!("● {hours} / 24h · {pct}%"),
        format!("● {hours}/24h · {pct}%"),
        format!("● {hours} · {pct}%"),
        format!("{hours} · {pct}%"),
        format!("{hours}"),
    ];
    let label = candidates.iter()
        .find(|s| s.chars().count() <= inner.width as usize)
        .cloned()
        .unwrap_or_else(|| clip_text(&format!("{hours}"), inner.width as usize));

    let rows = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(1)]).split(inner);
    f.render_widget(
        Paragraph::new(Span::styled(label, Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD)))
            .alignment(Alignment::Center),
        rows[0],
    );
    let pie = rows[1];
    if pie.height == 0 || pie.width < 4 { return; }

    let w = pie.width as f64;
    let h = (pie.height * 2) as f64;
    let cx = (w - 1.0) / 2.0;
    let cy = (h - 1.0) / 2.0;
    let r = (((w.min(h) - 1.0) / 2.0) * 0.85).max(1.0);
    let r_inner = (r - 0.8).max(0.4);
    let arc_points = |span_deg: f64| -> Vec<(f64, f64)> {
        let mut coords = Vec::new();
        let mut d = 0.0;
        while d < span_deg {
            // Start at 12 o'clock and fill clockwise.
            let a = (90.0 - d).to_radians();
            coords.push((cx + r * a.cos(), cy + r * a.sin()));
            coords.push((cx + r_inner * a.cos(), cy + r_inner * a.sin()));
            d += 1.0;
        }
        coords
    };
    let track = arc_points(360.0);
    let fill = arc_points(progress * 360.0);
    let accent = theme::accent();
    let canvas = Canvas::default()
        .background_color(theme::panel())
        .marker(symbols::Marker::Braille)
        .x_bounds([0.0, w - 1.0])
        .y_bounds([0.0, h - 1.0])
        .paint(move |ctx| {
            use ratatui::widgets::canvas::Points;
            ctx.draw(&Points { coords: &track, color: theme::border() });
            if !fill.is_empty() {
                ctx.draw(&Points { coords: &fill, color: accent });
            }
        });
    f.render_widget(canvas, pie);
}

fn draw_donut(f: &mut Frame, area: Rect, app: &App) {
    let block = chart_block(" Category share ", theme::cat_color("theoretical"));
    f.render_widget(block.clone(), area);
    let inner = block.inner(area);
    if inner.height < 2 || inner.width < 8 { return; }

    let vals: Vec<(String, i64, ratatui::style::Color)> = app.dashboard.category_stats.iter()
        .map(|c| (c.category.clone(), c.open_topics, theme::cat_color(&c.category)))
        .collect();
    let total: i64 = vals.iter().map(|(_, v, _)| *v).sum();

    // Legend sits horizontally along the top with category + raw open-topic count.
    // Category order matches repo::CATEGORIES.
    let modes: [(&[&str; 3], &str, bool, bool); 5] = [
        (&["Theory", "Tech", "Soft"], "  ", true, true),
        (&["Theory", "Tech", "Soft"], " ", false, true),
        (&["Theo", "Tech", "Soft"], " ", false, true),
        (&["Th", "Te", "So"], " ", false, true),
        (&["Th", "Te", "So"], " ", false, false),
    ];
    let build_items = |labels: &[&str; 3], dot_space: bool, value_space: bool| -> Vec<String> {
        vals.iter().enumerate().map(|(i, (_, v, _))| {
            let dot = if dot_space { "● " } else { "●" };
            let gap = if value_space { " " } else { "" };
            format!("{dot}{}{gap}{}", labels[i], v)
        }).collect()
    };
    let (items, sep) = modes.iter()
        .map(|(labels, sep, dot_space, value_space)| (build_items(labels, *dot_space, *value_space), *sep))
        .find(|(items, sep)| {
            let width: usize = items.iter().map(|s| s.chars().count()).sum::<usize>()
                + sep.chars().count() * items.len().saturating_sub(1);
            width <= inner.width as usize
        })
        .unwrap_or_else(|| (build_items(&["Th", "Te", "So"], false, false), " "));

    // Greedy wrap into centered lines if even the shortest legend is too wide.
    let sep_w = sep.chars().count();
    let mut legend_lines_idx: Vec<Vec<usize>> = vec![Vec::new()];
    let mut line_w = 0usize;
    for (i, item) in items.iter().enumerate() {
        let w = item.chars().count();
        let extra = if line_w == 0 { w } else { sep_w + w };
        if line_w > 0 && line_w + extra > inner.width as usize {
            legend_lines_idx.push(Vec::new());
            line_w = 0;
        }
        let cur = legend_lines_idx.last_mut().unwrap();
        line_w += if cur.is_empty() { w } else { sep_w + w };
        cur.push(i);
    }
    let legend_h = (legend_lines_idx.len() as u16).clamp(1, inner.height.saturating_sub(1).max(1));
    let legend: Vec<Line<'static>> = legend_lines_idx.iter().take(legend_h as usize).map(|line| {
        let mut spans = Vec::new();
        for (k, &idx) in line.iter().enumerate() {
            if k > 0 { spans.push(Span::styled(sep.to_string(), Style::default().fg(theme::muted()))); }
            spans.push(Span::styled(items[idx].clone(), Style::default().fg(vals[idx].2).add_modifier(Modifier::BOLD)));
        }
        Line::from(spans)
    }).collect();
    let rows = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Length(legend_h), Constraint::Min(1)]).split(inner);
    f.render_widget(Paragraph::new(legend).alignment(Alignment::Center), rows[0]);

    let pie = rows[1];
    if pie.height < 1 || pie.width < 4 { return; }
    let w = pie.width as f64;
    let h = (pie.height * 2) as f64;
    let cx = (w - 1.0) / 2.0;
    let cy = (h - 1.0) / 2.0;
    let r = (((w.min(h) - 1.0) / 2.0) * 0.72).max(1.0);
    let canvas = Canvas::default()
        .background_color(theme::panel())
        .marker(symbols::Marker::Braille)
        .x_bounds([0.0, w - 1.0])
        .y_bounds([0.0, h - 1.0])
        .paint(move |ctx| {
            use ratatui::widgets::canvas::Points;
            if total == 0 {
                for d in 0..360 {
                    let a = (d as f64).to_radians();
                    ctx.draw(&Points { coords: &[(cx + r * a.cos(), cy + r * a.sin())], color: theme::border() });
                }
                return;
            }
            let mut start = 0.0f64;
            for (_, v, color) in &vals {
                let span = 360.0 * (*v as f64 / total as f64);
                let mut coords = Vec::new();
                let mut d = start;
                while d < start + span {
                    let a = d.to_radians();
                    coords.push((cx + r * a.cos(), cy + r * a.sin()));
                    coords.push((cx + (r - 0.6).max(1.0) * a.cos(), cy + (r - 0.6).max(1.0) * a.sin()));
                    d += 1.0;
                }
                ctx.draw(&Points { coords: &coords, color: *color });
                start += span;
            }
        });
    f.render_widget(canvas, pie);
}

struct TodayTopic<'a> {
    id: &'a str,
    title: &'a str,
    category: &'a str,
    subtopics: Vec<TodaySubtopic<'a>>,
}

struct TodaySubtopic<'a> {
    id: &'a str,
    title: &'a str,
    tasks: Vec<&'a Task>,
}

/// Group tasks into topic -> subtopic -> task, preserving first-seen order.
fn group_today_tasks<'a>(tasks: impl IntoIterator<Item = &'a Task>) -> Vec<TodayTopic<'a>> {
    let mut topics: Vec<TodayTopic<'a>> = Vec::new();
    for task in tasks {
        let ti = match topics.iter().position(|t| t.id == task.topic_id) {
            Some(i) => i,
            None => {
                topics.push(TodayTopic {
                    id: &task.topic_id,
                    title: &task.topic_title,
                    category: &task.category,
                    subtopics: Vec::new(),
                });
                topics.len() - 1
            }
        };
        let subtopics = &mut topics[ti].subtopics;
        let si = match subtopics.iter().position(|s| s.id == task.subtopic_id) {
            Some(i) => i,
            None => {
                subtopics.push(TodaySubtopic {
                    id: &task.subtopic_id,
                    title: &task.subtopic_title,
                    tasks: Vec::new(),
                });
                subtopics.len() - 1
            }
        };
        subtopics[si].tasks.push(task);
    }
    topics
}

fn clip_text(s: &str, max: usize) -> String {
    if max == 0 { return String::new(); }
    if s.chars().count() <= max { return s.to_string(); }
    if max == 1 { return "…".to_string(); }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

fn tree_line_count(tree: &[TodayTopic<'_>]) -> usize {
    tree.iter().map(|t| 1 + t.subtopics.iter().map(|s| 1 + s.tasks.len()).sum::<usize>()).sum()
}

/// Tree lines with indentation that adapts to the narrow category panes.
/// Every topic, subtopic and task stays on its own line; the pane scrolls when needed.
fn today_tree_lines(tree: &[TodayTopic<'_>], width: usize) -> Vec<Line<'static>> {
    let wide = width >= 18;
    let medium = width >= 10;
    let mut lines = Vec::new();
    for topic in tree {
        let color = theme::cat_color(topic.category);
        lines.push(Line::from(Span::styled(
            clip_text(&format!("▾ {}", topic.title), width),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )));
        let sub_count = topic.subtopics.len();
        for (si, sub) in topic.subtopics.iter().enumerate() {
            let last_sub = si + 1 == sub_count;
            let branch = if last_sub { "└" } else { "├" };
            let sub_prefix = if wide {
                format!("  {branch} ")
            } else if medium {
                format!(" {branch} ")
            } else {
                format!("{branch} ")
            };
            let sub_text = format!("{sub_prefix}{}", clip_text(sub.title, width.saturating_sub(sub_prefix.chars().count())));
            lines.push(Line::from(Span::styled(
                clip_text(&sub_text, width),
                Style::default().fg(theme::muted()).add_modifier(Modifier::BOLD),
            )));
            let task_prefix = if wide {
                if last_sub { "    " } else { "  │ " }
            } else if medium {
                " "
            } else {
                ""
            };
            let task_budget = width.saturating_sub(task_prefix.chars().count() + 2);
            for task in &sub.tasks {
                let (mark, mark_color) = if task.status == "completed" {
                    ("✓", theme::good())
                } else {
                    ("○", theme::muted())
                };
                let mut spans = Vec::new();
                if !task_prefix.is_empty() {
                    spans.push(Span::styled(task_prefix.to_string(), Style::default().fg(theme::border())));
                }
                spans.push(Span::styled(format!("{mark} "), Style::default().fg(mark_color)));
                spans.push(Span::styled(clip_text(&task.title, task_budget), Style::default().fg(theme::text())));
                lines.push(Line::from(spans));
            }
        }
    }
    lines
}

fn overdue_line(t: &Task, width: usize) -> Line<'static> {
    let suffix = if width >= 18 { format!(" {}", t.task_date.format("%d %b")) } else { String::new() };
    let title_budget = width.saturating_sub(2 + suffix.chars().count()).max(1);
    Line::from(vec![
        Span::styled("! ", Style::default().fg(theme::bad()).add_modifier(Modifier::BOLD)),
        Span::styled(clip_text(&t.title, title_budget), Style::default().fg(theme::text())),
        Span::styled(suffix, Style::default().fg(theme::muted())),
    ])
}

fn pane_header(label: &str, count: &str, width: usize, active: bool) -> String {
    let full = if count.is_empty() { label.to_string() } else { format!("{label} {count}") };
    let mut candidates = Vec::new();
    if active { candidates.push(format!("▸ {full}")); }
    candidates.push(full);
    candidates.push(label.to_string());
    for c in candidates {
        if c.chars().count() <= width { return c; }
    }
    clip_text(label, width)
}

fn render_scrollable(
    f: &mut Frame,
    area: Rect,
    lines: &[Line<'static>],
    scroll: &mut usize,
    thumb_color: ratatui::style::Color,
    show_scrollbar: bool,
) {
    if area.height == 0 || area.width == 0 { return; }
    let height = area.height as usize;
    let max_scroll = lines.len().saturating_sub(height);
    if *scroll > max_scroll { *scroll = max_scroll; }
    let start = *scroll;
    let end = (start + height).min(lines.len());
    if start < end {
        let text_w = area.width.saturating_sub(show_scrollbar as u16);
        let text_area = Rect { width: text_w, ..area };
        f.render_widget(Paragraph::new(lines[start..end].to_vec()), text_area);
    }
    if show_scrollbar && area.width >= 2 {
        let x = area.x + area.width - 1;
        let track_h = area.height as usize;
        let thumb_h = ((track_h * track_h) / lines.len().max(1)).clamp(1, track_h);
        let thumb_top = if max_scroll == 0 { 0 } else { (start * (track_h - thumb_h)) / max_scroll };
        let buf = f.buffer_mut();
        for dy in 0..track_h {
            let is_thumb = dy >= thumb_top && dy < thumb_top + thumb_h;
            let (symbol, fg) = if is_thumb { ("█", thumb_color) } else { ("│", theme::border_soft()) };
            buf[(x, area.y + dy as u16)].set_symbol(symbol).set_fg(fg).set_bg(theme::panel());
        }
    }
}

fn draw_category_box(
    f: &mut Frame,
    app: &mut App,
    hits: &mut Hitboxes,
    area: Rect,
    cat_idx: usize,
    cat: &str,
    focus_cat: usize,
    focus_pane: DashPane,
) {
    let focused_box = focus_cat == cat_idx;
    let color = theme::cat_color(cat);
    let title = if focused_box {
        format!(" ▸ {} ", category_label(cat))
    } else {
        format!(" {} ", category_label(cat))
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if focused_box { color } else { theme::border_soft() }))
        .style(theme::surface())
        .title(Span::styled(title, Style::default().fg(color).add_modifier(Modifier::BOLD)));
    f.render_widget(block.clone(), area);
    let inner = block.inner(area);
    if inner.height == 0 || inner.width < 5 { return; }

    // Today tree on the left, overdue list on the right of the same category box.
    let avail = inner.width - 1; // 1-column vertical divider
    let overdue_min = if avail >= 20 { 9 } else { 7 };
    let overdue_w = (((avail as u32 * 40 + 50) / 100) as u16)
        .max(overdue_min)
        .min(avail.saturating_sub(4))
        .max(1);
    let today_w = avail.saturating_sub(overdue_w);
    let today_area = Rect { x: inner.x, y: inner.y, width: today_w, height: inner.height };
    let div_x = inner.x + today_w;
    let overdue_area = Rect { x: div_x + 1, y: inner.y, width: overdue_w, height: inner.height };
    hits.dash_panes.push((today_area, cat_idx, DashPane::Today));
    hits.dash_panes.push((overdue_area, cat_idx, DashPane::Overdue));

    let content_h = inner.height.saturating_sub(1);
    let today_content = Rect { x: today_area.x, y: today_area.y + 1, width: today_area.width, height: content_h };
    let overdue_content = Rect { x: overdue_area.x, y: overdue_area.y + 1, width: overdue_area.width, height: content_h };

    // Build owned lines while borrowing dashboard data; scroll state is updated afterwards.
    let (today_lines, overdue_lines, today_sb, overdue_sb, today_done, today_total, overdue_n) = {
        let tree = group_today_tasks(app.dashboard.today_tasks.iter().filter(|t| t.category == cat));
        let (today_done, today_total) = if tree.is_empty() {
            (0, 0)
        } else {
            let total: usize = tree.iter().flat_map(|t| &t.subtopics).map(|s| s.tasks.len()).sum();
            let done: usize = tree.iter().flat_map(|t| &t.subtopics).flat_map(|s| &s.tasks)
                .filter(|t| t.status == "completed").count();
            (done, total)
        };
        let raw_today_lines = if tree.is_empty() { 1 } else { tree_line_count(&tree) };
        let today_sb = raw_today_lines > content_h as usize && today_area.width >= 6;
        let today_text_w = today_area.width.saturating_sub(today_sb as u16) as usize;
        let today_lines = if tree.is_empty() {
            vec![Line::from(Span::styled(
                clip_text("Nothing today.", today_text_w),
                Style::default().fg(theme::muted()),
            ))]
        } else {
            today_tree_lines(&tree, today_text_w)
        };

        let overdue_tasks: Vec<&Task> = app.dashboard.overdue.iter().filter(|t| t.category == cat).collect();
        let overdue_n = overdue_tasks.len();
        let overdue_sb = overdue_n.max(1) > content_h as usize && overdue_area.width >= 6;
        let overdue_text_w = overdue_area.width.saturating_sub(overdue_sb as u16) as usize;
        let overdue_lines = if overdue_tasks.is_empty() {
            vec![Line::from(Span::styled(
                clip_text("No overdue.", overdue_text_w),
                Style::default().fg(theme::good()),
            ))]
        } else {
            overdue_tasks.iter().map(|t| overdue_line(t, overdue_text_w)).collect()
        };
        (today_lines, overdue_lines, today_sb, overdue_sb, today_done, today_total, overdue_n)
    };

    let today_active = focused_box && focus_pane == DashPane::Today;
    let overdue_active = focused_box && focus_pane == DashPane::Overdue;
    let today_count = if today_total > 0 { format!("{today_done}/{today_total}") } else { String::new() };
    let overdue_count = if overdue_n > 0 { overdue_n.to_string() } else { String::new() };
    let today_hdr = Rect { x: today_area.x, y: inner.y, width: today_area.width, height: 1 };
    let overdue_hdr = Rect { x: overdue_area.x, y: inner.y, width: overdue_area.width, height: 1 };
    let header_style = |active: bool| if active {
        Style::default().bg(color).fg(theme::bg()).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::muted()).add_modifier(Modifier::BOLD)
    };
    f.render_widget(
        Paragraph::new(pane_header("Today", &today_count, today_area.width as usize, today_active))
            .style(header_style(today_active)),
        today_hdr,
    );
    f.render_widget(
        Paragraph::new(pane_header("Overdue", &overdue_count, overdue_area.width as usize, overdue_active))
            .style(header_style(overdue_active)),
        overdue_hdr,
    );

    {
        let buf = f.buffer_mut();
        let div_color = if focused_box { theme::border() } else { theme::border_soft() };
        for y in inner.y..inner.y + inner.height {
            buf[(div_x, y)].set_symbol("│").set_fg(div_color).set_bg(theme::panel());
        }
    }

    let today_thumb = if today_active { color } else { theme::muted() };
    let overdue_thumb = if overdue_active { color } else { theme::muted() };
    render_scrollable(f, today_content, &today_lines, &mut app.dash_today_scroll[cat_idx], today_thumb, today_sb);
    render_scrollable(f, overdue_content, &overdue_lines, &mut app.dash_overdue_scroll[cat_idx], overdue_thumb, overdue_sb);
}

fn draw_charts(f: &mut Frame, app: &mut App, hits: &mut Hitboxes, area: Rect) {
    let top_h = charts_top_h(area.height);
    let rows = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Length(top_h), Constraint::Length(1), Constraint::Min(1)]).split(area);

    let top = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 3); 3]).split(rows[0]);
    if app.range == RangeKind::Daily {
        draw_daily_completions(f, top[0], &app.dashboard.today_tasks);
        draw_focus_donut(f, top[1], app.dashboard.total_seconds);
    } else {
        let max_bars = top[0].height.saturating_sub(2).min(12).max(1) as usize;
        let comp: Vec<(String, u64)> = bucket_completions(&app.dashboard.series, max_bars).into_iter()
            .map(|(l, v)| (short_label(&l), v.max(0) as u64)).collect();
        vertical_bars(f, top[0], " Completions ", &comp, theme::good());
        let time: Vec<(String, u64)> = bucket_series(&app.dashboard.series, max_bars).into_iter()
            .map(|(l, v)| (short_label(&l), ((v.max(0) as f64) / 3600.0).round() as u64)).collect();
        vertical_bars(f, top[1], " Focus hours ", &time, theme::accent());
    }
    draw_donut(f, top[2], app);

    // 3 equal category boxes. 1-column breathing gaps between them are
    // drawn as subtle separator lines so the boxes stay maximally wide.
    let bottom = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 3); 3]).split(rows[2]);
    let focus_cat = app.dash_focus_cat;
    let focus_pane = app.dash_focus_pane;
    for (i, cat) in CATEGORIES.iter().enumerate() {
        draw_category_box(f, app, hits, bottom[i], i, cat, focus_cat, focus_pane);
    }

}

// Height of the charts row. The completions panel needs 10 rows for its two
// sub-headings plus three bars in each half; keep enough rows below for the
// category Today/Overdue panes when the terminal is tall enough. The row after
// the KPI tiles is 1.5x taller than its base size.
fn charts_top_h(area_h: u16) -> u16 {
    let base_top = if area_h >= 18 {
        10
    } else if area_h >= 15 {
        9
    } else if area_h >= 12 {
        7
    } else if area_h > 2 {
        (area_h / 2 + 1).min(area_h.saturating_sub(2).max(1))
    } else {
        area_h
    };
    let mut top_h = (base_top as f64 * 1.5).round() as u16;
    let min_bottom = if area_h >= 24 {
        10
    } else if area_h >= 10 {
        6
    } else if area_h >= 8 {
        4
    } else {
        2
    };
    let max_top = area_h.saturating_sub(1).saturating_sub(min_bottom);
    if area_h > min_bottom {
        top_h = top_h.min(max_top);
    }
    top_h
}

// Height of the bottom category row (Today/Overdue panes) under the charts.
fn charts_bottom_h(area_h: u16) -> u16 {
    area_h.saturating_sub(1).saturating_sub(charts_top_h(area_h))
}

fn short_label(label: &str) -> String {
    // "28 Dec" -> "28", "Dec 2026" -> "Dec"
    label.split_whitespace().next().unwrap_or(label).to_string()
}

fn chart_block(title: &str, title_color: ratatui::style::Color) -> Block<'static> {
    Block::default().borders(Borders::ALL)
        .border_style(Style::default().fg(theme::border_soft()))
        .style(theme::surface())
        .title(Span::styled(title.to_string(), Style::default().fg(title_color).add_modifier(Modifier::BOLD)))
}

// ---------- board ----------
fn draw_board(f: &mut Frame, app: &mut App, hits: &mut Hitboxes, area: Rect) {
    let cols = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 3); 3]).split(area);
    for (i, cat) in CATEGORIES.iter().enumerate() {
        let color = theme::cat_color(cat);
        let block = Block::default().borders(Borders::ALL)
            .border_style(Style::default().fg(if app.sel_col == i { color } else { theme::border_soft() }))
            .style(theme::surface())
            .title(Span::styled(format!(" {} ", category_label(cat)), Style::default().fg(color).add_modifier(Modifier::BOLD)));
        f.render_widget(block.clone(), cols[i]);
        let inner = block.inner(cols[i]);
        let rows = Layout::default().direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Length(3), Constraint::Min(1)])
            .split(inner);
        hits.column_headers.push((rows[0], i));
        f.render_widget(Paragraph::new(Span::styled(
            if app.sel_col == i { " ▸ selected (h/l)" } else { "   focus (h/l)" },
            Style::default().fg(if app.sel_col == i { color } else { theme::muted() }))), rows[0]);

        hits.add_topic.push((rows[1], cat.to_string()));
        f.render_widget(Paragraph::new(" + Add topic (a) ").style(theme::inactive_pill())
            .block(Block::default().borders(Borders::ALL)
                .border_style(Style::default().fg(theme::border_soft())).style(theme::surface()))
            .alignment(Alignment::Center), rows[1]);

        let list: Vec<&crate::repo::Topic> = app.topics.iter().filter(|t| t.category == *cat).collect();
        let visible = rows[2].height as usize / 5;
        let max_scroll = list.len().saturating_sub(visible);
        if app.board_scroll[i] > max_scroll { app.board_scroll[i] = max_scroll; }
        if app.sel_topic[i] < app.board_scroll[i] { app.board_scroll[i] = app.sel_topic[i]; }
        if app.sel_topic[i] >= app.board_scroll[i] + visible && visible > 0 {
            app.board_scroll[i] = app.sel_topic[i] + 1 - visible;
        }
        if list.is_empty() {
            f.render_widget(Paragraph::new("No topics yet.\nPress + or 'a'.").style(Style::default().fg(theme::muted()))
                .wrap(Wrap { trim: true }), rows[2]);
        }
        for (idx, t) in list.iter().skip(app.board_scroll[i]).take(visible).enumerate() {
            let real_idx = idx + app.board_scroll[i];
            let y = rows[2].y + (idx * 5) as u16;
            let rect = Rect::new(rows[2].x, y, rows[2].width, 5.min(rows[2].height.saturating_sub(y - rows[2].y)));
            if rect.height < 4 { break; }
            let selected = app.sel_col == i && app.sel_topic[i] == real_idx;
            let pct = if t.task_total > 0 { (t.task_completed * 100) / t.task_total } else { 0 };
            let n = (pct as usize / 10).min(10);
            let lines = vec![
                Line::from(Span::styled(t.title.clone(), Style::default().fg(theme::text()).add_modifier(Modifier::BOLD))),
                Line::from(Span::styled(format!("{} sub · {}/{} done", t.subtopic_count, t.task_completed, t.task_total), Style::default().fg(theme::muted()))),
                Line::from(vec![
                    Span::styled("█".repeat(n), Style::default().fg(color)),
                    Span::styled("░".repeat(10 - n), Style::default().fg(theme::border_soft())),
                    Span::styled(format!(" {pct}%"), Style::default().fg(theme::muted())),
                ]),
            ];
            f.render_widget(Paragraph::new(lines).block(Block::default().borders(Borders::ALL)
                .border_style(Style::default().fg(if selected { color } else { theme::border_soft() }))
                .style(if selected { theme::surface_alt() } else { theme::surface() })), rect);
            hits.topic_cards.push((rect, t.id.clone(), i));
        }
    }
}

// ---------- detail ----------
fn draw_detail(f: &mut Frame, app: &mut App, hits: &mut Hitboxes, area: Rect) {
    let Some(topic) = app.detail_topic.clone() else {
        f.render_widget(Paragraph::new("No topic selected.").style(theme::surface())
            .block(Block::default().borders(Borders::ALL)), area);
        return;
    };
    let rows = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Length(5), Constraint::Min(5)]).split(area);

    let color = theme::cat_color(&topic.category);
    let header = Block::default().borders(Borders::ALL)
        .border_style(Style::default().fg(color)).style(theme::surface())
        .title(Span::styled(format!(" {} ", topic.title), Style::default().fg(color).add_modifier(Modifier::BOLD)));
    f.render_widget(header.clone(), rows[0]);
    let inner = header.inner(rows[0]);
    let cols = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Length(10), Constraint::Min(10), Constraint::Length(18)])
        .split(inner);
    hits.back_btn = cols[0];
    hits.add_sub_btn = cols[2];
    let pct = if topic.task_total > 0 { (topic.task_completed * 100) / topic.task_total } else { 0 };
    f.render_widget(Paragraph::new(" ← Back ").style(theme::active_pill())
        .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(theme::border_soft())))
        .alignment(Alignment::Center), cols[0]);
    f.render_widget(Paragraph::new(vec![
        Line::from(vec![
            Span::styled(category_label(&topic.category), Style::default().fg(color).add_modifier(Modifier::BOLD)),
            Span::styled(format!("  {}/{} ({pct}%)", topic.task_completed, topic.task_total), Style::default().fg(theme::muted())),
        ]),
        Line::from(Span::styled(topic.description.clone(), Style::default().fg(theme::muted()))),
    ]).wrap(Wrap { trim: true }), cols[1]);
    f.render_widget(Paragraph::new("+ Subtopic (s)").style(theme::inactive_pill())
        .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(theme::border_soft())))
        .alignment(Alignment::Center), cols[2]);

    let body = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(30), Constraint::Percentage(70)]).split(rows[1]);
    let sub_focused = app.detail_focus == DetailFocus::Subtopics;
    let sub_block = Block::default().borders(Borders::ALL)
        .border_style(Style::default().fg(if sub_focused { theme::accent() } else { theme::border_soft() }))
        .style(theme::surface())
        .title(Span::styled(
            if sub_focused { " ▸ Subtopics " } else { " Subtopics " },
            Style::default().fg(if sub_focused { theme::accent() } else { theme::text() }).add_modifier(Modifier::BOLD)));
    f.render_widget(sub_block.clone(), body[0]);
    let sub_inner = sub_block.inner(body[0]);
    let sub_vis = sub_inner.height as usize;
    if sub_vis > 0 {
        let len = app.subtopics.len();
        if app.sel_sub < app.sub_scroll { app.sub_scroll = app.sel_sub; }
        if app.sel_sub >= app.sub_scroll + sub_vis { app.sub_scroll = app.sel_sub + 1 - sub_vis; }
        app.sub_scroll = app.sub_scroll.min(len.saturating_sub(sub_vis));
    }
    if app.subtopics.is_empty() {
        f.render_widget(Paragraph::new("No subtopics.\nPress s or a to add.")
            .style(Style::default().fg(theme::muted())).wrap(Wrap { trim: true }), sub_inner);
    } else {
        let mut sub_items = Vec::new();
        for (i, s) in app.subtopics.iter().enumerate().skip(app.sub_scroll).take(sub_vis) {
            let sel = i == app.sel_sub;
            sub_items.push(ListItem::new(Line::from(vec![
                Span::styled(if sel && sub_focused { "▸ " } else if sel { "• " } else { "  " },
                    Style::default().fg(if sub_focused { theme::accent() } else { theme::muted() })),
                Span::styled(s.title.clone(), Style::default().fg(if sel { theme::text() } else { theme::muted() })
                    .add_modifier(if sel { Modifier::BOLD } else { Modifier::empty() })),
                Span::styled(format!("  {}/{}", s.task_completed, s.task_total), Style::default().fg(theme::muted())),
            ])).style(if sel { Style::default().bg(theme::panel_alt()) } else { Style::default() }));
        }
        f.render_widget(List::new(sub_items), sub_inner);
        for vi in 0..app.subtopics.len().saturating_sub(app.sub_scroll).min(sub_vis) {
            hits.sub_items.push((Rect::new(sub_inner.x, sub_inner.y + vi as u16, sub_inner.width, 1), vi + app.sub_scroll));
        }
    }

    let task_focused = app.detail_focus == DetailFocus::Tasks;
    let sub_title = app.subtopics.get(app.sel_sub).map(|s| format!("— {}", s.title)).unwrap_or_default();
    let task_title = if task_focused { "▸ Tasks" } else { "Tasks" };
    let task_block = Block::default().borders(Borders::ALL)
        .border_style(Style::default().fg(if task_focused { theme::accent() } else { theme::border_soft() })).style(theme::surface())
        .title(Span::styled(format!(" {task_title} {sub_title} "),
            Style::default().fg(if task_focused { theme::accent() } else { theme::text() }).add_modifier(Modifier::BOLD)));
    f.render_widget(task_block.clone(), body[1]);
    let inner = task_block.inner(body[1]);
    let tasks = app.tasks_by_sub.get(app.sel_sub).cloned().unwrap_or_default();
    if tasks.is_empty() {
        f.render_widget(Paragraph::new("No tasks yet. Press 'a' to add a daywise task.\nThen add / edit / delete / mark completed.")
            .style(Style::default().fg(theme::muted())).wrap(Wrap { trim: true }), inner);
        return;
    }
    // compute rows needed (date headers + 2 rows per task) and scroll to selection
    let mut offsets: Vec<usize> = Vec::with_capacity(tasks.len());
    let mut height = 0usize;
    let mut last_date: Option<NaiveDate> = None;
    for t in &tasks {
        if last_date != Some(t.task_date) { height += 1; last_date = Some(t.task_date); }
        offsets.push(height);
        height += 2;
    }
    let vis_h = inner.height as usize;
    let max_scroll = height.saturating_sub(vis_h);
    if app.task_scroll > max_scroll { app.task_scroll = max_scroll; }
    if offsets[app.sel_task] < app.task_scroll { app.task_scroll = offsets[app.sel_task]; }
    if offsets[app.sel_task] + 2 > app.task_scroll + vis_h && vis_h >= 2 {
        app.task_scroll = (offsets[app.sel_task] + 2).saturating_sub(vis_h);
    }
    last_date = None;
    for (i, t) in tasks.iter().enumerate() {
        if offsets[i] < app.task_scroll { continue; }
        if offsets[i] >= app.task_scroll + vis_h { break; }
        let y = inner.y + (offsets[i] - app.task_scroll) as u16;
        if last_date != Some(t.task_date) {
            let label = t.task_date.format("%a, %d %b %Y").to_string();
            f.render_widget(Paragraph::new(Span::styled(label, Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD))),
                Rect::new(inner.x, y, inner.width, 1));
            last_date = Some(t.task_date);
        }
        let ry = y + 1;
        if ry + 1 > inner.y + inner.height { break; }
        let rect = Rect::new(inner.x, ry, inner.width, 2);
        let selected = i == app.sel_task;
        let bgc = if selected { theme::panel_alt() } else { theme::panel() };
        let cols = Layout::default().direction(Direction::Horizontal)
            .constraints([Constraint::Length(4), Constraint::Min(5), Constraint::Length(8), Constraint::Length(6)])
            .split(rect);
        hits.task_toggle.push((cols[0], t.id.clone()));
        hits.task_edit.push((cols[2], t.id.clone()));
        hits.task_del.push((cols[3], t.id.clone()));
        let (mark, mc) = if t.status == "completed" { ("[✓]", theme::good()) } else { ("[ ]", theme::muted()) };
        f.render_widget(Paragraph::new(format!("{mark} ")).style(Style::default().fg(mc).bg(bgc)), cols[0]);
        let title_style = if t.status == "completed" {
            Style::default().fg(theme::muted()).add_modifier(Modifier::CROSSED_OUT)
        } else { Style::default().fg(theme::text()) };
        let mut lines = vec![Line::from(vec![
            Span::styled(t.title.clone(), title_style),
            Span::styled(if selected { " ◂" } else { "" }, Style::default().fg(theme::accent())),
        ])];
        if !t.notes.is_empty() { lines.push(Line::from(Span::styled(t.notes.clone(), Style::default().fg(theme::muted())))); }
        f.render_widget(Paragraph::new(lines).style(Style::default().bg(bgc)), cols[1]);
        f.render_widget(Paragraph::new(" [edit]").style(Style::default().fg(theme::accent()).bg(bgc)), cols[2]);
        f.render_widget(Paragraph::new(" [del]").style(Style::default().fg(theme::bad()).bg(bgc)), cols[3]);
    }
}

// ---------- modal ----------
fn modal_parts(modal: &Modal) -> (String, Vec<Line<'static>>, &'static str, &'static str) {
    match modal {
        Modal::Help => ("Help".into(), vec![
            Line::from("Views: Tab / Shift+Tab cycle · F1 Dashboard · F2 Board · Esc back from Detail"),
            Line::from("Mouse: click tabs, range buttons, cards, [ ], [edit], [del]"),
            Line::from("Dashboard: h/l/1-5 range, ←/→ box, [ ] pane, ↑/↓ scroll, g blur, Enter → Board"),
            Line::from("Board: ←/→ (h/l) column, ↑/↓ (j/k) topic, Enter open, a add, e edit, d delete"),
            Line::from("Books: a add book (Dashboard), click [edit]/[del] on a book, wheel to scroll"),
            Line::from("Detail: ←/→ switch pane · ↑/↓ move item · Enter subtopic → tasks"),
            Line::from("Detail: a add task (or subtopic if none) · s subtopic · Space done · e/d edit/delete"),
            Line::from("Global: p pause clock, b backup, ? help, Esc back/cancel, q quit"),
        ], "Close", ""),
        Modal::Info { title, body } => (title.clone(), vec![Line::from(body.clone())], "Close", ""),
        Modal::ConfirmDelete { kind, label, detail, .. } => (
            format!("Delete {kind}"),
            vec![Line::from(format!("Delete '{label}'?")), Line::from(detail.clone())],
            "Yes (y)", "No (n)",
        ),
        Modal::AddBook { title } => ("Add book".into(), vec![
            Line::from(field_line("Title", title, true)),
        ], "Save", "Cancel"),
        Modal::EditBook { title, .. } => ("Edit book".into(), vec![
            Line::from(field_line("Title", title, true)),
        ], "Save", "Cancel"),
        Modal::CustomRange { start, end, field } => ("Custom range".into(), vec![
            Line::from(field_line("Start YYYY-MM-DD", start, *field == 0)),
            Line::from(field_line("End   YYYY-MM-DD", end, *field == 1)),
        ], "Apply", "Cancel"),
        Modal::AddTopic { category, title, desc, field } => (format!("Add topic · {}", category_label(category)), vec![
            Line::from(field_line("Title", title, *field == 0)),
            Line::from(field_line("Desc ", desc, *field == 1)),
        ], "Save", "Cancel"),
        Modal::EditTopic { category, title, desc, field, .. } => (format!("Edit topic · {}", category_label(category)), vec![
            Line::from(field_line("Title", title, *field == 0)),
            Line::from(field_line("Desc ", desc, *field == 1)),
        ], "Save", "Cancel"),
        Modal::AddSubtopic { title, desc, field, .. } => ("Add subtopic".into(), vec![
            Line::from(field_line("Title", title, *field == 0)),
            Line::from(field_line("Desc ", desc, *field == 1)),
        ], "Save", "Cancel"),
        Modal::EditSubtopic { title, desc, field, .. } => ("Edit subtopic".into(), vec![
            Line::from(field_line("Title", title, *field == 0)),
            Line::from(field_line("Desc ", desc, *field == 1)),
        ], "Save", "Cancel"),
        Modal::AddTask { title, date, notes, field, .. } => ("Add task".into(), vec![
            Line::from(field_line("Title", title, *field == 0)),
            Line::from(field_line("Date ", date, *field == 1)),
            Line::from(field_line("Notes", notes, *field == 2)),
        ], "Save", "Cancel"),
        Modal::EditTask { title, date, notes, field, .. } => ("Edit task".into(), vec![
            Line::from(field_line("Title", title, *field == 0)),
            Line::from(field_line("Date ", date, *field == 1)),
            Line::from(field_line("Notes", notes, *field == 2)),
        ], "Save", "Cancel"),
    }
}

fn field_line(label: &'static str, value: &str, active: bool) -> Line<'static> {
    let mut spans = vec![
        Span::styled(format!("{label}: "), Style::default().fg(theme::muted())),
        Span::styled(value.to_string(), Style::default().fg(if active { theme::accent() } else { theme::text() })
            .add_modifier(if active { Modifier::BOLD } else { Modifier::empty() })),
    ];
    if active {
        spans.push(Span::styled("▌", Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD)));
    }
    Line::from(spans)
}

fn active_modal_field(modal: &Modal) -> Option<usize> {
    match modal {
        Modal::AddBook { .. } | Modal::EditBook { .. } => Some(0),
        Modal::CustomRange { field, .. }
        | Modal::AddTopic { field, .. }
        | Modal::EditTopic { field, .. }
        | Modal::AddSubtopic { field, .. }
        | Modal::EditSubtopic { field, .. }
        | Modal::AddTask { field, .. }
        | Modal::EditTask { field, .. } => Some(*field),
        Modal::Help | Modal::Info { .. } | Modal::ConfirmDelete { .. } => None,
    }
}

fn draw_modal(f: &mut Frame, hits: &mut Hitboxes, area: Rect, modal: &Modal) {
    let (title, lines, ok, cancel) = modal_parts(modal);
    let w = 72.min(area.width.saturating_sub(4)).max(20);
    let h = (lines.len() as u16 + 6).min(area.height.saturating_sub(2)).max(7);
    let rect = Rect::new(
        area.x + area.width.saturating_sub(w) / 2,
        area.y + area.height.saturating_sub(h) / 2,
        w, h,
    );
    f.render_widget(Clear, rect);
    let block = Block::default().borders(Borders::ALL)
        .border_style(Style::default().fg(theme::accent()))
        .style(Style::default().bg(theme::panel()).fg(theme::text()))
        .title(Span::styled(format!(" {title} "), Style::default().fg(theme::accent()).add_modifier(Modifier::BOLD)));
    f.render_widget(block.clone(), rect);
    let inner = block.inner(rect);
    let rows = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(3)]).split(inner);
    let active_field = active_modal_field(modal);
    let cursor = active_field.and_then(|idx| lines.get(idx).map(|l| (idx, l.width())));
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), rows[0]);
    if let Some((idx, width)) = cursor {
        if rows[0].width > 0 && (idx as u16) < rows[0].height {
            // The trailing "▌" marks the insertion point; place the real terminal cursor on it too.
            let cx = rows[0].x + (width as u16).saturating_sub(1).min(rows[0].width - 1);
            let cy = rows[0].y + idx as u16;
            f.set_cursor_position((cx, cy));
        }
    }

    let btn_row = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 3), Constraint::Ratio(1, 3), Constraint::Ratio(1, 3)]).split(rows[1]);
    let primary = if matches!(modal, Modal::ConfirmDelete { .. }) { theme::bad() } else { theme::naviblue() };
    let primary_action = if matches!(modal, Modal::ConfirmDelete { .. } | Modal::Help | Modal::Info { .. }) {
        if matches!(modal, Modal::ConfirmDelete { .. }) { ModalAction::Confirm } else { ModalAction::Close }
    } else { ModalAction::Save };
    hits.modal_buttons.push((btn_row[0], primary_action));
    f.render_widget(Paragraph::new(format!(" {ok} ")).style(Style::default().bg(primary).fg(ratatui::style::Color::White).add_modifier(Modifier::BOLD))
        .alignment(Alignment::Center).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(primary))), btn_row[0]);
    if !cancel.is_empty() {
        let cancel_action = if matches!(modal, Modal::ConfirmDelete { .. }) { ModalAction::Deny } else { ModalAction::Cancel };
        hits.modal_buttons.push((btn_row[2], cancel_action));
        f.render_widget(Paragraph::new(format!(" {cancel} ")).style(theme::inactive_pill())
            .alignment(Alignment::Center).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(theme::border()))), btn_row[2]);
    }
}
