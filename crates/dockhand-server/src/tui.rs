use crate::cli_client::{format_bytes_short, urlencoding, CliConfig, RemoteClient, RemoteProfile};
use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Borders, Cell, Clear, Paragraph, Row, Sparkline, Table, TableState, Tabs, Wrap,
};
use ratatui::{Frame, Terminal};
use serde_json::{json, Value};
use std::io;
use std::time::{Duration, Instant};

// Ubuntu / Yaru dark palette matching the Dockhand web UI
const UBUNTU: Color = Color::Rgb(233, 84, 32);
const OK: Color = Color::Rgb(63, 185, 80);
const DANGER: Color = Color::Rgb(217, 72, 59);
const CYAN: Color = Color::Rgb(78, 161, 211);
const MUTED: Color = Color::Rgb(154, 147, 144);
const BG_SEL: Color = Color::Rgb(58, 36, 28);
const BORDER: Color = Color::Rgb(65, 59, 59);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Containers,
    Images,
    Hosts,
    Logs,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Containers, Tab::Images, Tab::Hosts, Tab::Logs];
    fn title(self) -> &'static str {
        match self {
            Tab::Containers => "1 Containers",
            Tab::Images => "2 Images",
            Tab::Hosts => "3 Hosts",
            Tab::Logs => "4 Logs",
        }
    }
    fn index(self) -> usize {
        match self {
            Tab::Containers => 0,
            Tab::Images => 1,
            Tab::Hosts => 2,
            Tab::Logs => 3,
        }
    }
    fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }
    fn prev(self) -> Self {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

enum Popup {
    None,
    Connect {
        url: String,
        token: String,
        field: usize,
    },
    NewContainer {
        name: String,
        image: String,
        port: String,
        field: usize,
    },
    PullImage {
        image: String,
    },
    Filter,
    ConfirmDelete {
        kind: &'static str,
        id: String,
        label: String,
    },
}

struct TuiApp {
    remote_name: String,
    profile: Option<RemoteProfile>,
    active_host: String,
    tab: Tab,
    popup: Popup,
    status_msg: String,
    status_err: bool,
    filter: String,
    daemon_version: String,

    containers: Vec<Value>,
    images: Vec<Value>,
    hosts: Vec<Value>,
    logs_lines: Vec<String>,
    log_scroll: u16,
    logs_target: Option<(String, String)>,

    c_state: TableState,
    i_state: TableState,
    h_state: TableState,

    last_refresh: Instant,
    should_quit: bool,
}

impl TuiApp {
    fn new(profile_override: Option<(String, RemoteProfile)>) -> Self {
        let resolved = profile_override.or_else(|| {
            let cfg = CliConfig::load().ok()?;
            cfg.resolve(None).ok()
        });
        let (remote_name, profile, active_host, popup) = match resolved {
            Some((name, p)) => {
                let h = p.default_host.clone();
                (name, Some(p), h, Popup::None)
            }
            None => (
                "not connected".into(),
                None,
                "local".into(),
                Popup::Connect {
                    url: "http://127.0.0.1:8080".into(),
                    token: String::new(),
                    field: 1,
                },
            ),
        };
        Self {
            remote_name,
            profile,
            active_host,
            tab: Tab::Containers,
            popup,
            status_msg: "Ready".into(),
            status_err: false,
            filter: String::new(),
            daemon_version: String::new(),
            containers: Vec::new(),
            images: Vec::new(),
            hosts: Vec::new(),
            logs_lines: Vec::new(),
            log_scroll: 0,
            logs_target: None,
            c_state: TableState::default(),
            i_state: TableState::default(),
            h_state: TableState::default(),
            last_refresh: Instant::now() - Duration::from_secs(10),
            should_quit: false,
        }
    }

    fn set_ok(&mut self, msg: impl Into<String>) {
        self.status_msg = msg.into();
        self.status_err = false;
    }

    fn set_err(&mut self, msg: impl Into<String>) {
        self.status_msg = msg.into();
        self.status_err = true;
    }

    fn client(&self) -> Option<RemoteClient> {
        self.profile.as_ref().map(RemoteClient::new)
    }

    fn filtered_containers(&self) -> Vec<&Value> {
        let q = self.filter.trim().to_lowercase();
        self.containers
            .iter()
            .filter(|c| {
                if q.is_empty() {
                    return true;
                }
                let name = c["name"].as_str().unwrap_or("").to_lowercase();
                let img = c["image"].as_str().unwrap_or("").to_lowercase();
                name.contains(&q) || img.contains(&q)
            })
            .collect()
    }

    fn selected_container(&self) -> Option<Value> {
        let idx = self.c_state.selected()?;
        self.filtered_containers().get(idx).map(|v| (*v).clone())
    }

    fn selected_image(&self) -> Option<Value> {
        let idx = self.i_state.selected()?;
        self.images.get(idx).cloned()
    }

    fn selected_host(&self) -> Option<Value> {
        let idx = self.h_state.selected()?;
        self.hosts.get(idx).cloned()
    }

    async fn refresh(&mut self) {
        let Some(client) = self.client() else {
            return;
        };
        self.last_refresh = Instant::now();
        let h = urlencoding(&self.active_host);

        if let Ok(info) = client.get(&format!("/api/v1/system/info?host={h}")).await {
            self.daemon_version = info["daemon_version"].as_str().unwrap_or("").to_string();
        }
        match client.get(&format!("/api/v1/containers?host={h}")).await {
            Ok(v) => {
                self.containers = v.as_array().cloned().unwrap_or_default();
                let len = self.filtered_containers().len();
                if len == 0 {
                    self.c_state.select(None);
                } else if self.c_state.selected().map(|i| i >= len).unwrap_or(true) {
                    self.c_state.select(Some(0));
                }
            }
            Err(e) => self.set_err(format!("Refresh failed: {e}")),
        }
        if let Ok(v) = client.get(&format!("/api/v1/images?host={h}")).await {
            self.images = v.as_array().cloned().unwrap_or_default();
            if self.images.is_empty() {
                self.i_state.select(None);
            } else if self
                .i_state
                .selected()
                .map(|i| i >= self.images.len())
                .unwrap_or(true)
            {
                self.i_state.select(Some(0));
            }
        }
        if let Ok(v) = client.get("/api/v1/hosts").await {
            self.hosts = v.as_array().cloned().unwrap_or_default();
            if self.hosts.is_empty() {
                self.h_state.select(None);
            } else if self
                .h_state
                .selected()
                .map(|i| i >= self.hosts.len())
                .unwrap_or(true)
            {
                self.h_state.select(Some(0));
            }
        }
    }

    async fn fetch_logs(&mut self, id: &str, name: &str) {
        let Some(client) = self.client() else {
            return;
        };
        let path = format!(
            "/api/v1/containers/{}/logs?host={}&tail=200&timestamps=true",
            urlencoding(id),
            urlencoding(&self.active_host)
        );
        match client.get(&path).await {
            Ok(v) => {
                let txt = v["logs"].as_str().unwrap_or("");
                self.logs_lines = txt.lines().map(String::from).collect();
                self.logs_target = Some((id.to_string(), name.to_string()));
                self.log_scroll = self.logs_lines.len().saturating_sub(25) as u16;
                self.tab = Tab::Logs;
                self.set_ok(format!("Loaded logs for {name}"));
            }
            Err(e) => self.set_err(format!("Logs error: {e}")),
        }
    }

    async fn container_action(&mut self, op: &str) {
        let Some(c) = self.selected_container() else {
            return;
        };
        let Some(client) = self.client() else {
            return;
        };
        let id = c["id"].as_str().unwrap_or("").to_string();
        let name = c["name"].as_str().unwrap_or("").to_string();
        let path = format!(
            "/api/v1/containers/{}/{}?host={}",
            urlencoding(&id),
            op,
            urlencoding(&self.active_host)
        );
        match client.post(&path, json!({})).await {
            Ok(_) => {
                self.set_ok(format!("{op}: {name}"));
                self.refresh().await;
            }
            Err(e) => self.set_err(format!("{op} failed: {e}")),
        }
    }

    async fn handle_key(&mut self, code: KeyCode, mods: KeyModifiers) {
        if mods.contains(KeyModifiers::CONTROL) && code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }

        // Modal popup key handling first
        match &mut self.popup {
            Popup::None => {}
            Popup::Filter => {
                match code {
                    KeyCode::Esc | KeyCode::Enter => self.popup = Popup::None,
                    KeyCode::Backspace => {
                        self.filter.pop();
                    }
                    KeyCode::Char(c) => self.filter.push(c),
                    _ => {}
                }
                return;
            }
            Popup::Connect { url, token, field } => {
                match code {
                    KeyCode::Esc => {
                        if self.profile.is_some() {
                            self.popup = Popup::None;
                        } else {
                            self.should_quit = true;
                        }
                    }
                    KeyCode::Tab | KeyCode::Down | KeyCode::Up => {
                        *field = if *field == 0 { 1 } else { 0 };
                    }
                    KeyCode::Backspace => {
                        if *field == 0 {
                            url.pop();
                        } else {
                            token.pop();
                        }
                    }
                    KeyCode::Enter => {
                        let u = url.trim().trim_end_matches('/').to_string();
                        let t = token.trim().to_string();
                        if !u.is_empty() {
                            let prof = RemoteProfile {
                                url: u.clone(),
                                token: t,
                                default_host: "local".into(),
                            };
                            let mut cfg = CliConfig::load().unwrap_or_default();
                            cfg.remotes.insert("default".into(), prof.clone());
                            cfg.default_remote = Some("default".into());
                            let _ = cfg.save();
                            self.remote_name = "default".into();
                            self.profile = Some(prof);
                            self.active_host = "local".into();
                            self.popup = Popup::None;
                            self.set_ok(format!("Connected to {u}"));
                            self.refresh().await;
                        }
                    }
                    KeyCode::Char(c) => {
                        if *field == 0 {
                            url.push(c);
                        } else {
                            token.push(c);
                        }
                    }
                    _ => {}
                }
                return;
            }
            Popup::PullImage { image } => {
                match code {
                    KeyCode::Esc => self.popup = Popup::None,
                    KeyCode::Backspace => {
                        image.pop();
                    }
                    KeyCode::Enter => {
                        let img = image.trim().to_string();
                        self.popup = Popup::None;
                        if !img.is_empty() {
                            if let Some(client) = self.client() {
                                self.set_ok(format!("Pulling {img}..."));
                                let path = format!(
                                    "/api/v1/images/pull?host={}",
                                    urlencoding(&self.active_host)
                                );
                                match client
                                    .request(
                                        http::Method::POST,
                                        &path,
                                        Some(json!({ "image": img })),
                                        300,
                                    )
                                    .await
                                {
                                    Ok(r) => {
                                        self.set_ok(r["status"].as_str().unwrap_or("Pulled image"));
                                        self.refresh().await;
                                    }
                                    Err(e) => self.set_err(format!("Pull failed: {e}")),
                                }
                            }
                        }
                    }
                    KeyCode::Char(c) => image.push(c),
                    _ => {}
                }
                return;
            }
            Popup::NewContainer {
                name,
                image,
                port,
                field,
            } => {
                match code {
                    KeyCode::Esc => self.popup = Popup::None,
                    KeyCode::Tab | KeyCode::Down => *field = (*field + 1) % 3,
                    KeyCode::Up => *field = (*field + 2) % 3,
                    KeyCode::Backspace => match *field {
                        0 => {
                            name.pop();
                        }
                        1 => {
                            image.pop();
                        }
                        _ => {
                            port.pop();
                        }
                    },
                    KeyCode::Enter => {
                        let n = name.trim().to_string();
                        let img = image.trim().to_string();
                        let p = port.trim().to_string();
                        self.popup = Popup::None;
                        if !n.is_empty() && !img.is_empty() {
                            if let Some(client) = self.client() {
                                let ports = if p.is_empty() { vec![] } else { vec![p] };
                                let path = format!(
                                    "/api/v1/containers?host={}",
                                    urlencoding(&self.active_host)
                                );
                                match client
                                    .post(
                                        &path,
                                        json!({
                                            "name": n,
                                            "image": img,
                                            "ports": ports,
                                            "auto_pull": true,
                                            "start_immediately": true,
                                        }),
                                    )
                                    .await
                                {
                                    Ok(_) => {
                                        self.set_ok(format!("Created & started {n}"));
                                        self.refresh().await;
                                    }
                                    Err(e) => self.set_err(format!("Create failed: {e}")),
                                }
                            }
                        }
                    }
                    KeyCode::Char(c) => match *field {
                        0 => name.push(c),
                        1 => image.push(c),
                        _ => port.push(c),
                    },
                    _ => {}
                }
                return;
            }
            Popup::ConfirmDelete { kind, id, label } => {
                match code {
                    KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                        let kind = *kind;
                        let id = id.clone();
                        let label = label.clone();
                        self.popup = Popup::None;
                        if let Some(client) = self.client() {
                            let path = format!(
                                "/api/v1/{kind}/{}?host={}&force=true",
                                urlencoding(&id),
                                urlencoding(&self.active_host)
                            );
                            match client.delete(&path).await {
                                Ok(_) => {
                                    self.set_ok(format!("Deleted {label}"));
                                    self.refresh().await;
                                }
                                Err(e) => self.set_err(format!("Delete failed: {e}")),
                            }
                        }
                    }
                    KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                        self.popup = Popup::None;
                        self.set_ok("Cancelled");
                    }
                    _ => {}
                }
                return;
            }
        }

        // Main view keybindings
        match code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Tab => self.tab = self.tab.next(),
            KeyCode::BackTab => self.tab = self.tab.prev(),
            KeyCode::Char('1') => self.tab = Tab::Containers,
            KeyCode::Char('2') => self.tab = Tab::Images,
            KeyCode::Char('3') => self.tab = Tab::Hosts,
            KeyCode::Char('4') => self.tab = Tab::Logs,
            KeyCode::Char('c') => {
                let (u, t) = match &self.profile {
                    Some(p) => (p.url.clone(), p.token.clone()),
                    None => ("http://127.0.0.1:8080".into(), String::new()),
                };
                self.popup = Popup::Connect {
                    url: u,
                    token: t,
                    field: 0,
                };
            }
            KeyCode::Char('i') => {
                self.popup = Popup::PullImage {
                    image: String::new(),
                };
            }
            KeyCode::Char('n') => {
                self.popup = Popup::NewContainer {
                    name: String::new(),
                    image: "nginx:alpine".into(),
                    port: "8080:80".into(),
                    field: 0,
                };
            }
            KeyCode::Char('/') if self.tab == Tab::Containers => self.popup = Popup::Filter,
            KeyCode::Char('r') => match self.tab {
                Tab::Containers => self.container_action("restart").await,
                Tab::Logs => {
                    if let Some((id, name)) = self.logs_target.clone() {
                        self.fetch_logs(&id, &name).await;
                    }
                }
                _ => {
                    self.refresh().await;
                    self.set_ok("Refreshed");
                }
            },
            KeyCode::Char('R') => {
                self.refresh().await;
                self.set_ok("Refreshed");
            }
            KeyCode::Down | KeyCode::Char('j') => match self.tab {
                Tab::Containers => {
                    let len = self.filtered_containers().len();
                    move_state(&mut self.c_state, len, 1);
                }
                Tab::Images => move_state(&mut self.i_state, self.images.len(), 1),
                Tab::Hosts => move_state(&mut self.h_state, self.hosts.len(), 1),
                Tab::Logs => self.log_scroll = self.log_scroll.saturating_add(3),
            },
            KeyCode::Up | KeyCode::Char('k') => match self.tab {
                Tab::Containers => {
                    let len = self.filtered_containers().len();
                    move_state(&mut self.c_state, len, -1);
                }
                Tab::Images => move_state(&mut self.i_state, self.images.len(), -1),
                Tab::Hosts => move_state(&mut self.h_state, self.hosts.len(), -1),
                Tab::Logs => self.log_scroll = self.log_scroll.saturating_sub(3),
            },
            KeyCode::Char('s') if self.tab == Tab::Containers => {
                self.container_action("start").await
            }
            KeyCode::Char('x') if self.tab == Tab::Containers => {
                self.container_action("stop").await
            }
            KeyCode::Char('p') if self.tab == Tab::Containers => {
                if let Some(c) = self.selected_container() {
                    let op = if c["state"].as_str() == Some("paused") {
                        "unpause"
                    } else {
                        "pause"
                    };
                    self.container_action(op).await;
                }
            }
            KeyCode::Char('l') | KeyCode::Enter if self.tab == Tab::Containers => {
                if let Some(c) = self.selected_container() {
                    let id = c["id"].as_str().unwrap_or("").to_string();
                    let name = c["name"].as_str().unwrap_or("").to_string();
                    self.fetch_logs(&id, &name).await;
                }
            }
            KeyCode::Enter if self.tab == Tab::Hosts => {
                if let Some(h) = self.selected_host() {
                    let id = h["id"].as_str().unwrap_or("local").to_string();
                    let name = h["name"].as_str().unwrap_or(&id).to_string();
                    self.active_host = id;
                    self.set_ok(format!("Switched host to {name}"));
                    self.tab = Tab::Containers;
                    self.refresh().await;
                }
            }
            KeyCode::Char('d') if self.tab == Tab::Containers => {
                if let Some(c) = self.selected_container() {
                    self.popup = Popup::ConfirmDelete {
                        kind: "containers",
                        id: c["id"].as_str().unwrap_or("").to_string(),
                        label: c["name"].as_str().unwrap_or("").to_string(),
                    };
                }
            }
            KeyCode::Char('d') if self.tab == Tab::Images => {
                if let Some(img) = self.selected_image() {
                    let tag = img["repo_tags"]
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(|v| v.as_str())
                        .unwrap_or("<none>")
                        .to_string();
                    self.popup = Popup::ConfirmDelete {
                        kind: "images",
                        id: img["id"].as_str().unwrap_or("").to_string(),
                        label: tag,
                    };
                }
            }
            KeyCode::Esc if self.tab == Tab::Logs => self.tab = Tab::Containers,
            _ => {}
        }
    }
}

fn move_state(state: &mut TableState, len: usize, delta: isize) {
    if len == 0 {
        state.select(None);
        return;
    }
    let cur = state.selected().unwrap_or(0) as isize;
    let next = (cur + delta).clamp(0, (len - 1) as isize) as usize;
    state.select(Some(next));
}

struct TerminalGuard;
impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

pub async fn run_tui(profile_override: Option<(String, RemoteProfile)>) -> Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let _guard = TerminalGuard;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    let mut app = TuiApp::new(profile_override);
    app.refresh().await;

    loop {
        terminal.draw(|f| draw_ui(f, &mut app))?;

        if event::poll(Duration::from_millis(120))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    app.handle_key(key.code, key.modifiers).await;
                }
            }
        }
        if app.should_quit {
            break;
        }
        if matches!(app.popup, Popup::None)
            && app.profile.is_some()
            && app.last_refresh.elapsed() >= Duration::from_secs(2)
        {
            app.refresh().await;
        }
    }

    Ok(())
}

fn draw_ui(f: &mut Frame, app: &mut TuiApp) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(8),
            Constraint::Length(2),
        ])
        .split(f.area());

    // Header + tabs
    let running = app
        .containers
        .iter()
        .filter(|c| c["state"].as_str() == Some("running"))
        .count();
    let header_title = format!(
        " Dockhand TUI  •  {}  •  host: {}  •  v{}  •  {}/{} running ",
        app.remote_name,
        app.active_host,
        if app.daemon_version.is_empty() {
            "?"
        } else {
            &app.daemon_version
        },
        running,
        app.containers.len()
    );
    let titles: Vec<Line> = Tab::ALL
        .iter()
        .map(|t| Line::from(Span::raw(t.title())))
        .collect();
    let tabs = Tabs::new(titles)
        .select(app.tab.index())
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(BORDER))
                .title(Span::styled(
                    header_title,
                    Style::default().fg(UBUNTU).add_modifier(Modifier::BOLD),
                )),
        )
        .highlight_style(Style::default().fg(UBUNTU).add_modifier(Modifier::BOLD));
    f.render_widget(tabs, chunks[0]);

    // Body
    match app.tab {
        Tab::Containers => draw_containers(f, app, chunks[1]),
        Tab::Images => draw_images(f, app, chunks[1]),
        Tab::Hosts => draw_hosts(f, app, chunks[1]),
        Tab::Logs => draw_logs(f, app, chunks[1]),
    }

    // Footer status & key hints
    let msg_style = if app.status_err {
        Style::default().fg(DANGER)
    } else {
        Style::default().fg(OK)
    };
    let footer = Paragraph::new(vec![
        Line::from(vec![
            Span::styled(" ↑↓", Style::default().fg(UBUNTU)),
            Span::styled(" Move  ", Style::default().fg(MUTED)),
            Span::styled("s", Style::default().fg(OK)),
            Span::styled(" Start  ", Style::default().fg(MUTED)),
            Span::styled("x", Style::default().fg(DANGER)),
            Span::styled(" Stop  ", Style::default().fg(MUTED)),
            Span::styled("r", Style::default().fg(CYAN)),
            Span::styled(" Restart  ", Style::default().fg(MUTED)),
            Span::styled("d", Style::default().fg(DANGER)),
            Span::styled(" Delete  ", Style::default().fg(MUTED)),
            Span::styled("l", Style::default().fg(CYAN)),
            Span::styled(" Logs  ", Style::default().fg(MUTED)),
            Span::styled("n", Style::default().fg(UBUNTU)),
            Span::styled(" New  ", Style::default().fg(MUTED)),
            Span::styled("i", Style::default().fg(UBUNTU)),
            Span::styled(" Pull  ", Style::default().fg(MUTED)),
            Span::styled("c", Style::default().fg(UBUNTU)),
            Span::styled(" Connect  ", Style::default().fg(MUTED)),
            Span::styled("Tab", Style::default().fg(UBUNTU)),
            Span::styled(" Views  ", Style::default().fg(MUTED)),
            Span::styled("q", Style::default().fg(UBUNTU)),
            Span::styled(" Quit", Style::default().fg(MUTED)),
        ]),
        Line::from(Span::styled(format!(" {}", app.status_msg), msg_style)),
    ]);
    f.render_widget(footer, chunks[2]);

    // Popups
    draw_popup(f, app);
}

fn draw_containers(f: &mut Frame, app: &mut TuiApp, area: Rect) {
    let panes = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(68), Constraint::Percentage(32)])
        .split(area);

    let list = app.filtered_containers();
    let rows: Vec<Row> = list
        .iter()
        .map(|c| {
            let st = c["state"].as_str().unwrap_or("?");
            let st_color = if st == "running" { OK } else { MUTED };
            let ports = c["ports"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|p| {
                            p["public_port"].as_u64().map(|pp| {
                                format!("{pp}:{}", p["private_port"].as_u64().unwrap_or(0))
                            })
                        })
                        .take(2)
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .unwrap_or_default();
            Row::new(vec![
                Cell::from(st.to_string()).style(Style::default().fg(st_color)),
                Cell::from(c["name"].as_str().unwrap_or("").to_string())
                    .style(Style::default().add_modifier(Modifier::BOLD)),
                Cell::from(c["image"].as_str().unwrap_or("").to_string())
                    .style(Style::default().fg(MUTED)),
                Cell::from(format!("{:.1}%", c["cpu_percent"].as_f64().unwrap_or(0.0)))
                    .style(Style::default().fg(CYAN)),
                Cell::from(format_bytes_short(
                    c["mem_used_bytes"].as_u64().unwrap_or(0),
                )),
                Cell::from(if ports.is_empty() { "-".into() } else { ports }),
            ])
        })
        .collect();

    let title = if app.filter.is_empty() {
        " Containers ".into()
    } else {
        format!(" Containers (filter: {}) ", app.filter)
    };
    let table = Table::new(
        rows,
        [
            Constraint::Length(9),
            Constraint::Min(16),
            Constraint::Min(16),
            Constraint::Length(7),
            Constraint::Length(9),
            Constraint::Length(13),
        ],
    )
    .header(
        Row::new(vec!["STATUS", "NAME", "IMAGE", "CPU", "RAM", "PORTS"])
            .style(Style::default().fg(MUTED).add_modifier(Modifier::BOLD)),
    )
    .block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(BORDER))
            .title(title),
    )
    .row_highlight_style(Style::default().bg(BG_SEL).add_modifier(Modifier::BOLD))
    .highlight_symbol("▌ ");

    f.render_stateful_widget(table, panes[0], &mut app.c_state);

    // Inspector pane
    let insp_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(8), Constraint::Length(6)])
        .split(panes[1]);

    if let Some(c) = app.selected_container() {
        let name = c["name"].as_str().unwrap_or("");
        let short = c["short_id"].as_str().unwrap_or("");
        let img = c["image"].as_str().unwrap_or("");
        let st = c["state"].as_str().unwrap_or("");
        let status_txt = c["status"].as_str().unwrap_or("");
        let cpu = c["cpu_percent"].as_f64().unwrap_or(0.0);
        let mem = format_bytes_short(c["mem_used_bytes"].as_u64().unwrap_or(0));

        let info = Paragraph::new(vec![
            Line::from(Span::styled(
                name.to_string(),
                Style::default().fg(UBUNTU).add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(short.to_string(), Style::default().fg(MUTED))),
            Line::from(""),
            Line::from(vec![
                Span::styled(
                    st.to_string(),
                    Style::default().fg(if st == "running" { OK } else { MUTED }),
                ),
                Span::styled(format!(" • {status_txt}"), Style::default().fg(MUTED)),
            ]),
            Line::from(format!("Image: {img}")),
            Line::from(format!("CPU:   {cpu:.1}%")),
            Line::from(format!("RAM:   {mem}")),
            Line::from(""),
            Line::from(Span::styled(
                "Enter / l → open logs",
                Style::default().fg(MUTED),
            )),
        ])
        .wrap(Wrap { trim: true })
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(BORDER))
                .title(" Inspector "),
        );
        f.render_widget(info, insp_chunks[0]);

        let hist: Vec<u64> = c["cpu_history"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|v| (v.as_f64().unwrap_or(0.0) * 10.0) as u64)
                    .collect()
            })
            .unwrap_or_default();
        let spark = Sparkline::default()
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(BORDER))
                    .title(" CPU Trend "),
            )
            .data(&hist)
            .style(Style::default().fg(UBUNTU));
        f.render_widget(spark, insp_chunks[1]);
    } else {
        let empty = Paragraph::new("No container selected.")
            .style(Style::default().fg(MUTED))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(BORDER))
                    .title(" Inspector "),
            );
        f.render_widget(empty, panes[1]);
    }
}

fn draw_images(f: &mut Frame, app: &mut TuiApp, area: Rect) {
    let rows: Vec<Row> = app
        .images
        .iter()
        .map(|i| {
            let tag = i["repo_tags"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .unwrap_or("<none>");
            Row::new(vec![
                Cell::from(i["short_id"].as_str().unwrap_or("").to_string())
                    .style(Style::default().fg(MUTED)),
                Cell::from(tag.to_string()).style(Style::default().add_modifier(Modifier::BOLD)),
                Cell::from(format_bytes_short(i["size_bytes"].as_u64().unwrap_or(0))),
                Cell::from(i["containers"].as_i64().unwrap_or(0).to_string()),
            ])
        })
        .collect();
    let table = Table::new(
        rows,
        [
            Constraint::Length(14),
            Constraint::Min(28),
            Constraint::Length(12),
            Constraint::Length(12),
        ],
    )
    .header(
        Row::new(vec!["ID", "TAG", "SIZE", "CONTAINERS"])
            .style(Style::default().fg(MUTED).add_modifier(Modifier::BOLD)),
    )
    .block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(BORDER))
            .title(" Images (i = Pull, d = Delete) "),
    )
    .row_highlight_style(Style::default().bg(BG_SEL).add_modifier(Modifier::BOLD))
    .highlight_symbol("▌ ");
    f.render_stateful_widget(table, area, &mut app.i_state);
}

fn draw_hosts(f: &mut Frame, app: &mut TuiApp, area: Rect) {
    let rows: Vec<Row> = app
        .hosts
        .iter()
        .map(|h| {
            let online = h["connected"].as_bool().unwrap_or(false);
            Row::new(vec![
                Cell::from(h["name"].as_str().unwrap_or("").to_string())
                    .style(Style::default().add_modifier(Modifier::BOLD)),
                Cell::from(h["kind"].as_str().unwrap_or("").to_string())
                    .style(Style::default().fg(CYAN)),
                Cell::from(h["endpoint"].as_str().unwrap_or("").to_string())
                    .style(Style::default().fg(MUTED)),
                Cell::from(if online { "online" } else { "offline" })
                    .style(Style::default().fg(if online { OK } else { DANGER })),
            ])
        })
        .collect();
    let table = Table::new(
        rows,
        [
            Constraint::Min(18),
            Constraint::Length(10),
            Constraint::Min(24),
            Constraint::Length(10),
        ],
    )
    .header(
        Row::new(vec!["NAME", "KIND", "ENDPOINT", "STATUS"])
            .style(Style::default().fg(MUTED).add_modifier(Modifier::BOLD)),
    )
    .block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(BORDER))
            .title(" Managed Docker Hosts (Enter = Switch) "),
    )
    .row_highlight_style(Style::default().bg(BG_SEL).add_modifier(Modifier::BOLD))
    .highlight_symbol("▌ ");
    f.render_stateful_widget(table, area, &mut app.h_state);
}

fn draw_logs(f: &mut Frame, app: &TuiApp, area: Rect) {
    let title = match &app.logs_target {
        Some((_, name)) => format!(" Logs: {name} (↑↓ scroll, r refresh, Esc back) "),
        None => " Logs (select a container and press l) ".into(),
    };
    let text: Vec<Line> = app
        .logs_lines
        .iter()
        .map(|l| Line::from(Span::raw(l.as_str())))
        .collect();
    let p = Paragraph::new(text)
        .scroll((app.log_scroll, 0))
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(BORDER))
                .title(title),
        );
    f.render_widget(p, area);
}

fn centered(pct_x: u16, height: u16, r: Rect) -> Rect {
    let v = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Fill(1),
            Constraint::Length(height),
            Constraint::Fill(1),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - pct_x) / 2),
            Constraint::Percentage(pct_x),
            Constraint::Percentage((100 - pct_x) / 2),
        ])
        .split(v[1])[1]
}

fn draw_popup(f: &mut Frame, app: &TuiApp) {
    match &app.popup {
        Popup::None => {}
        Popup::Filter => {
            let area = centered(50, 5, f.area());
            f.render_widget(Clear, area);
            let p = Paragraph::new(app.filter.as_str()).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(UBUNTU))
                    .title(" Filter Containers (Enter/Esc) "),
            );
            f.render_widget(p, area);
        }
        Popup::Connect { url, token, field } => {
            let area = centered(64, 9, f.area());
            f.render_widget(Clear, area);
            let masked = "*".repeat(token.len());
            let p = Paragraph::new(vec![
                Line::from(vec![
                    Span::styled(
                        if *field == 0 {
                            "▸ URL:   "
                        } else {
                            "  URL:   "
                        },
                        Style::default().fg(UBUNTU),
                    ),
                    Span::raw(url),
                ]),
                Line::from(""),
                Line::from(vec![
                    Span::styled(
                        if *field == 1 {
                            "▸ Token: "
                        } else {
                            "  Token: "
                        },
                        Style::default().fg(UBUNTU),
                    ),
                    Span::raw(if token.is_empty() {
                        "(paste dhk_... PAT token)"
                    } else {
                        &masked
                    }),
                ]),
                Line::from(""),
                Line::from(Span::styled(
                    "Tab switch field • Enter connect & save • Esc cancel",
                    Style::default().fg(MUTED),
                )),
            ])
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(UBUNTU))
                    .title(" Connect to Dockhand Server "),
            );
            f.render_widget(p, area);
        }
        Popup::PullImage { image } => {
            let area = centered(55, 6, f.area());
            f.render_widget(Clear, area);
            let p = Paragraph::new(vec![
                Line::from(format!("▸ {image}")),
                Line::from(""),
                Line::from(Span::styled(
                    "Enter to pull • Esc cancel",
                    Style::default().fg(MUTED),
                )),
            ])
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(UBUNTU))
                    .title(" Pull Docker Image "),
            );
            f.render_widget(p, area);
        }
        Popup::NewContainer {
            name,
            image,
            port,
            field,
        } => {
            let area = centered(60, 10, f.area());
            f.render_widget(Clear, area);
            let p = Paragraph::new(vec![
                Line::from(vec![
                    Span::styled(
                        if *field == 0 {
                            "▸ Name:  "
                        } else {
                            "  Name:  "
                        },
                        Style::default().fg(UBUNTU),
                    ),
                    Span::raw(name),
                ]),
                Line::from(vec![
                    Span::styled(
                        if *field == 1 {
                            "▸ Image: "
                        } else {
                            "  Image: "
                        },
                        Style::default().fg(UBUNTU),
                    ),
                    Span::raw(image),
                ]),
                Line::from(vec![
                    Span::styled(
                        if *field == 2 {
                            "▸ Port:  "
                        } else {
                            "  Port:  "
                        },
                        Style::default().fg(UBUNTU),
                    ),
                    Span::raw(port),
                ]),
                Line::from(""),
                Line::from(Span::styled(
                    "Tab next field • Enter deploy & start • Esc cancel",
                    Style::default().fg(MUTED),
                )),
            ])
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(UBUNTU))
                    .title(" New Container "),
            );
            f.render_widget(p, area);
        }
        Popup::ConfirmDelete { label, .. } => {
            let area = centered(50, 6, f.area());
            f.render_widget(Clear, area);
            let p = Paragraph::new(vec![
                Line::from(format!("Delete '{label}'?")),
                Line::from(""),
                Line::from(Span::styled(
                    "y = confirm   n / Esc = cancel",
                    Style::default().fg(DANGER),
                )),
            ])
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(DANGER))
                    .title(" Confirm Delete "),
            );
            f.render_widget(p, area);
        }
    }
}
