use std::io::{self, Stdout};
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    BarChart, Block, Borders, Cell, Gauge, Paragraph, Row, Sparkline, Table, TableState, Tabs, Wrap,
};
use ratatui::{Frame, Terminal};

use crate::model::RepoReport;
use crate::output::format_bytes;
use crate::svg::render_repo_card_svg;

const TAB_TITLES: [&str; 5] = [
    "1 Overview",
    "2 Hotspots",
    "3 Contributors",
    "4 Languages",
    "5 Bloat",
];

struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalGuard {
    fn new() -> Result<Self> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen)?;
        let backend = CrosstermBackend::new(stdout);
        let terminal = Terminal::new(backend)?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(self.terminal.backend_mut(), LeaveAlternateScreen);
        let _ = self.terminal.show_cursor();
    }
}

struct AppState<'a> {
    report: &'a RepoReport,
    active_tab: usize,
    table_state: TableState,
    status_msg: String,
}

impl<'a> AppState<'a> {
    fn new(report: &'a RepoReport) -> Self {
        let mut table_state = TableState::default();
        table_state.select(Some(0));
        Self {
            report,
            active_tab: 0,
            table_state,
            status_msg: "Keys: [1-5 / Tab] Switch tab  [j/k] Scroll  [s] Export SVG  [j] Export JSON  [q] Quit".into(),
        }
    }

    fn current_row_len(&self) -> usize {
        match self.active_tab {
            1 => self.report.hotspots.len(),
            2 => self.report.contributors.len(),
            3 => self.report.languages.len(),
            4 => self.report.large_blobs.len(),
            _ => self.report.health.findings.len(),
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let len = self.current_row_len();
        if len == 0 {
            self.table_state.select(None);
            return;
        }
        let cur = self.table_state.selected().unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(len as isize) as usize;
        self.table_state.select(Some(next));
    }

    fn set_tab(&mut self, idx: usize) {
        self.active_tab = idx % TAB_TITLES.len();
        self.table_state.select(Some(0));
    }
}

/// Runs the interactive terminal dashboard until the user presses `q` or `Esc`.
pub fn run_tui(report: &RepoReport) -> Result<()> {
    let mut guard = TerminalGuard::new()?;
    let mut state = AppState::new(report);

    loop {
        guard.terminal.draw(|frame| render_ui(frame, &mut state))?;

        if event::poll(Duration::from_millis(200))? {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break,
                    KeyCode::Tab | KeyCode::Right | KeyCode::Char('l') => {
                        state.set_tab(state.active_tab + 1);
                    }
                    KeyCode::BackTab | KeyCode::Left | KeyCode::Char('h') => {
                        state.set_tab(state.active_tab + TAB_TITLES.len() - 1);
                    }
                    KeyCode::Char('1') => state.set_tab(0),
                    KeyCode::Char('2') => state.set_tab(1),
                    KeyCode::Char('3') => state.set_tab(2),
                    KeyCode::Char('4') => state.set_tab(3),
                    KeyCode::Char('5') => state.set_tab(4),
                    KeyCode::Down | KeyCode::Char('j') => state.move_selection(1),
                    KeyCode::Up | KeyCode::Char('k') => state.move_selection(-1),
                    KeyCode::Char('s') => {
                        let out = Path::new(&report.repo_path).join("gitpulse-card.svg");
                        let svg = render_repo_card_svg(report);
                        state.status_msg = match std::fs::write(&out, svg) {
                            Ok(_) => format!("Exported SVG card -> {}", out.display()),
                            Err(e) => format!("SVG export failed: {e}"),
                        };
                    }
                    KeyCode::Char('e') => {
                        let out = Path::new(&report.repo_path).join("gitpulse-report.json");
                        state.status_msg = match serde_json::to_string_pretty(report)
                            .map(|j| std::fs::write(&out, j))
                        {
                            Ok(Ok(_)) => format!("Exported JSON report -> {}", out.display()),
                            Ok(Err(e)) => format!("JSON write failed: {e}"),
                            Err(e) => format!("JSON serialize failed: {e}"),
                        };
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

fn render_ui(frame: &mut Frame, state: &mut AppState) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(10),
            Constraint::Length(2),
        ])
        .split(frame.area());

    render_header(frame, state.report, chunks[0]);
    render_tabs(frame, state.active_tab, chunks[1]);

    match state.active_tab {
        0 => render_overview(frame, state.report, chunks[2]),
        1 => render_hotspots(frame, state, chunks[2]),
        2 => render_contributors(frame, state, chunks[2]),
        3 => render_languages(frame, state, chunks[2]),
        _ => render_bloat(frame, state, chunks[2]),
    }

    let footer = Paragraph::new(Line::from(Span::styled(
        &state.status_msg,
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(footer, chunks[3]);
}

fn render_header(frame: &mut Frame, report: &RepoReport, area: Rect) {
    let grade_color = match report.health.grade.as_str() {
        "S" => Color::Yellow,
        "A+" | "A" => Color::Green,
        "A-" | "B+" => Color::Cyan,
        _ => Color::LightRed,
    };

    let title = Line::from(vec![
        Span::styled(
            " GITPULSE ",
            Style::default()
                .bg(Color::Cyan)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!("  {} ", report.repo_name)),
        Span::styled(
            format!("({})", report.branch),
            Style::default().fg(Color::Blue),
        ),
        Span::raw("   Health: "),
        Span::styled(
            format!("{} ({}/100)", report.health.grade, report.health.overall),
            Style::default()
                .fg(grade_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("   scanned in {} ms", report.analysis_ms),
            Style::default().fg(Color::DarkGray),
        ),
    ]);

    let block = Block::default().borders(Borders::ALL).title("Repository");
    frame.render_widget(Paragraph::new(title).block(block), area);
}

fn render_tabs(frame: &mut Frame, active: usize, area: Rect) {
    let titles: Vec<Line> = TAB_TITLES.iter().map(|t| Line::from(*t)).collect();
    let tabs = Tabs::new(titles)
        .select(active)
        .block(Block::default().borders(Borders::ALL).title("Views"))
        .highlight_style(
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        );
    frame.render_widget(tabs, area);
}

fn render_overview(frame: &mut Frame, report: &RepoReport, area: Rect) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(7),
            Constraint::Length(8),
            Constraint::Min(6),
        ])
        .split(area);

    // Top KPI row
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(25),
            Constraint::Percentage(25),
            Constraint::Percentage(25),
            Constraint::Percentage(25),
        ])
        .split(rows[0]);

    let kpis = [
        (
            "Commits & Streak",
            format!(
                "{} commits\n{} active days\nStreak: {}d (best {}d)",
                report.summary.total_commits,
                report.summary.active_days,
                report.summary.current_streak_days,
                report.summary.longest_streak_days
            ),
        ),
        (
            "Bus Factor",
            format!(
                "50% threshold: {}\n80% threshold: {}\nAuthors: {}",
                report.bus_factor.global_bus_factor_50,
                report.bus_factor.global_bus_factor_80,
                report.summary.contributor_count
            ),
        ),
        (
            "Codebase Size",
            format!(
                "{} files\n{} code LOC\n{} comments",
                report.summary.total_files,
                report.summary.total_code_lines,
                report.summary.total_comment_lines
            ),
        ),
        (
            "Commit Mix",
            format!(
                "feat: {}  fix: {}\nrefactor: {}  docs: {}\ntest: {}  chore: {}",
                report.commit_types.feat,
                report.commit_types.fix,
                report.commit_types.refactor,
                report.commit_types.docs,
                report.commit_types.test,
                report.commit_types.chore
            ),
        ),
    ];

    for (idx, (title, body)) in kpis.iter().enumerate() {
        let p = Paragraph::new(body.as_str())
            .block(Block::default().borders(Borders::ALL).title(*title));
        frame.render_widget(p, cols[idx]);
    }

    // Middle: Weekly Sparkline + Health Subscores
    let mid = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(rows[1]);

    let spark_data: Vec<u64> = report
        .weekly_activity
        .iter()
        .map(|w| w.commits as u64)
        .collect();
    let spark = Sparkline::default()
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("20-Week Commit Velocity"),
        )
        .data(&spark_data)
        .style(Style::default().fg(Color::Green));
    frame.render_widget(spark, mid[0]);

    let gauge_area = Block::default()
        .borders(Borders::ALL)
        .title("Health Score Breakdown");
    let inner = gauge_area.inner(mid[1]);
    frame.render_widget(gauge_area, mid[1]);
    let gauge_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(inner);

    let subscores = [
        ("Bus Factor", report.health.bus_factor_score, Color::Cyan),
        ("Activity  ", report.health.activity_score, Color::Green),
        ("Hygiene   ", report.health.hygiene_score, Color::Yellow),
        ("Modularity", report.health.modularity_score, Color::Magenta),
    ];
    for (i, (lbl, val, color)) in subscores.iter().enumerate() {
        if i < gauge_rows.len() {
            let g = Gauge::default()
                .gauge_style(Style::default().fg(*color))
                .percent((*val).min(100) as u16)
                .label(format!("{lbl}: {val}%"));
            frame.render_widget(g, gauge_rows[i]);
        }
    }

    // Bottom: Findings & Top Modules
    let bot = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(rows[2]);

    let findings_text = report
        .health
        .findings
        .iter()
        .map(|f| format!("• {f}"))
        .collect::<Vec<_>>()
        .join("\n");
    let findings = Paragraph::new(findings_text)
        .wrap(Wrap { trim: true })
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("Automated Findings"),
        );
    frame.render_widget(findings, bot[0]);

    let mod_rows: Vec<Row> = report
        .bus_factor
        .modules
        .iter()
        .take(6)
        .map(|m| {
            Row::new(vec![
                m.module.clone(),
                m.commits.to_string(),
                m.bus_factor_50.to_string(),
                format!("{} ({:.0}%)", m.lead_author, m.lead_share_percent),
            ])
        })
        .collect();
    let mod_table = Table::new(
        mod_rows,
        [
            Constraint::Percentage(30),
            Constraint::Length(8),
            Constraint::Length(5),
            Constraint::Percentage(45),
        ],
    )
    .header(
        Row::new(vec!["Module", "Commits", "BF50", "Lead Owner"])
            .style(Style::default().add_modifier(Modifier::BOLD)),
    )
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title("Module Ownership"),
    );
    frame.render_widget(mod_table, bot[1]);
}

fn render_hotspots(frame: &mut Frame, state: &mut AppState, area: Rect) {
    let rows: Vec<Row> = state
        .report
        .hotspots
        .iter()
        .map(|h| {
            Row::new(vec![
                Cell::from(h.path.clone()),
                Cell::from(h.commits.to_string()),
                Cell::from(format!("+{} / -{}", h.insertions, h.deletions)),
                Cell::from(h.lines.to_string()),
                Cell::from(format!("{:.1}", h.risk_score))
                    .style(Style::default().fg(Color::Yellow)),
                Cell::from(h.primary_author.clone()),
            ])
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Percentage(38),
            Constraint::Length(9),
            Constraint::Length(16),
            Constraint::Length(8),
            Constraint::Length(9),
            Constraint::Percentage(20),
        ],
    )
    .header(
        Row::new(vec![
            "File",
            "Commits",
            "Churn",
            "LOC",
            "Risk",
            "Lead Author",
        ])
        .style(
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
    )
    .row_highlight_style(Style::default().bg(Color::DarkGray))
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title("Code Churn x Complexity Hotspots"),
    );

    frame.render_stateful_widget(table, area, &mut state.table_state);
}

fn render_contributors(frame: &mut Frame, state: &mut AppState, area: Rect) {
    let rows: Vec<Row> = state
        .report
        .contributors
        .iter()
        .map(|c| {
            Row::new(vec![
                Cell::from(c.name.clone()),
                Cell::from(c.commits.to_string()),
                Cell::from(format!("{:.1}%", c.share_percent)),
                Cell::from(format!("+{} / -{}", c.insertions, c.deletions)),
                Cell::from(c.files_touched.to_string()),
            ])
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Percentage(28),
            Constraint::Length(10),
            Constraint::Length(9),
            Constraint::Length(20),
            Constraint::Length(12),
        ],
    )
    .header(
        Row::new(vec!["Author", "Commits", "Share", "Lines (+/-)", "Files"]).style(
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
    )
    .row_highlight_style(Style::default().bg(Color::DarkGray))
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title("Contributors & Ownership"),
    );

    frame.render_stateful_widget(table, area, &mut state.table_state);
}

fn render_languages(frame: &mut Frame, state: &mut AppState, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(area);

    let rows: Vec<Row> = state
        .report
        .languages
        .iter()
        .map(|l| {
            Row::new(vec![
                Cell::from(l.language.clone()),
                Cell::from(l.files.to_string()),
                Cell::from(l.code_lines.to_string()),
                Cell::from(format!("{:.1}%", l.share_percent)),
                Cell::from(format_bytes(l.bytes)),
            ])
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Percentage(30),
            Constraint::Length(8),
            Constraint::Length(10),
            Constraint::Length(9),
            Constraint::Length(12),
        ],
    )
    .header(
        Row::new(vec!["Language", "Files", "Code LOC", "Share", "Size"]).style(
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
    )
    .row_highlight_style(Style::default().bg(Color::DarkGray))
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title("Language Breakdown"),
    );
    frame.render_stateful_widget(table, cols[0], &mut state.table_state);

    let bars: Vec<(&str, u64)> = state
        .report
        .languages
        .iter()
        .take(8)
        .map(|l| (l.language.as_str(), l.code_lines as u64))
        .collect();
    let chart = BarChart::default()
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("Code Lines by Language"),
        )
        .data(&bars)
        .bar_width(9)
        .bar_gap(2)
        .bar_style(Style::default().fg(Color::Green));
    frame.render_widget(chart, cols[1]);
}

fn render_bloat(frame: &mut Frame, state: &mut AppState, area: Rect) {
    let rows: Vec<Row> = state
        .report
        .large_blobs
        .iter()
        .map(|b| {
            Row::new(vec![
                Cell::from(b.oid.clone()),
                Cell::from(format_bytes(b.size_bytes)).style(Style::default().fg(Color::LightRed)),
                Cell::from(b.path.clone()),
            ])
        })
        .collect();

    let title = if rows.is_empty() {
        "Historical Bloat Audit (No large blobs found above threshold)"
    } else {
        "Historical Bloat Audit (Largest Git Blobs)"
    };

    let table = Table::new(
        rows,
        [
            Constraint::Length(14),
            Constraint::Length(14),
            Constraint::Percentage(75),
        ],
    )
    .header(
        Row::new(vec!["Object ID", "Size", "Historical Path"]).style(
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
    )
    .row_highlight_style(Style::default().bg(Color::DarkGray))
    .block(Block::default().borders(Borders::ALL).title(title));

    frame.render_stateful_widget(table, area, &mut state.table_state);
}
