use crossterm::ExecutableCommand;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ipnetwork::Ipv4Network;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table, TableState};

use crate::clipboard;
use crate::scanner::Host;

pub enum AppState {
    Scanning { done: u32, total: u32 },
    Ready,
}

pub struct App {
    pub hosts: Vec<Host>,
    pub filter: String,
    pub filtering: bool,
    pub filtered_indices: Vec<usize>,
    pub table_state: TableState,
    pub state: AppState,
    pub interface_name: String,
    pub network: Ipv4Network,
    pub clipboard_cmd: Option<&'static str>,
    pub copied_flash: Option<String>,
}

impl App {
    pub fn new(
        interface_name: String,
        network: Ipv4Network,
        clipboard_cmd: Option<&'static str>,
    ) -> Self {
        let mut app = Self {
            hosts: Vec::new(),
            filter: String::new(),
            filtering: false,
            filtered_indices: Vec::new(),
            table_state: TableState::default(),
            state: AppState::Scanning { done: 0, total: 0 },
            interface_name,
            network,
            clipboard_cmd,
            copied_flash: None,
        };
        app.table_state.select(Some(0));
        app
    }

    pub fn apply_filter(&mut self) {
        let query = self.filter.to_lowercase();

        self.filtered_indices = self
            .hosts
            .iter()
            .enumerate()
            .filter(|(_, host)| {
                if query.is_empty() {
                    return true;
                }

                host.ip.to_string().to_lowercase().contains(&query)
                    || host.mac.to_lowercase().contains(&query)
                    || host.hostname.to_lowercase().contains(&query)
            })
            .map(|(index, _)| index)
            .collect();

        if let Some(selected) = self.table_state.selected()
            && selected >= self.filtered_indices.len()
        {
            self.table_state
                .select(if self.filtered_indices.is_empty() {
                    None
                } else {
                    Some(self.filtered_indices.len() - 1)
                });
        }
    }

    pub fn copy_selected_ip(&mut self) {
        let Some(cmd) = self.clipboard_cmd else {
            return;
        };

        let Some(selected) = self.table_state.selected() else {
            return;
        };

        let Some(&host_index) = self.filtered_indices.get(selected) else {
            return;
        };

        let ip = self.hosts[host_index].ip.to_string();

        if clipboard::copy(cmd, &ip) {
            self.copied_flash = Some(format!("Copied {ip}"));
        }
    }

    pub fn move_selection_up(&mut self) {
        let selected = self.table_state.selected().unwrap_or(0);
        self.table_state.select(Some(selected.saturating_sub(1)));
    }

    pub fn move_selection_down(&mut self) {
        let selected = self.table_state.selected().unwrap_or(0);
        let max = self.filtered_indices.len().saturating_sub(1);
        self.table_state.select(Some((selected + 1).min(max)));
    }
}

/// Interactive interface selector using ratatui.
pub fn select_interface(interfaces: &[(String, Ipv4Network)]) -> Option<usize> {
    enable_raw_mode().ok()?;
    let mut stdout = std::io::stdout();
    stdout.execute(EnterAlternateScreen).ok()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout)).ok()?;

    let mut selected: usize = 0;
    let result;

    loop {
        terminal
            .draw(|frame| {
                let area = frame.area();

                let rows: Vec<Row> = interfaces
                    .iter()
                    .enumerate()
                    .map(|(index, (name, network))| {
                        let style = if index == selected {
                            Style::default().bg(Color::DarkGray).fg(Color::White).bold()
                        } else {
                            Style::default()
                        };

                        Row::new(vec![
                            Cell::from(format!(" {name}")),
                            Cell::from(format!("{}/{}", network.ip(), network.prefix())),
                            Cell::from(format!("{} hosts", network.size() - 2)),
                        ])
                        .style(style)
                    })
                    .collect();

                let table = Table::new(
                    rows,
                    [
                        Constraint::Length(20),
                        Constraint::Length(20),
                        Constraint::Length(15),
                    ],
                )
                .header(
                    Row::new(vec![" Interface", "Network", "Hosts"])
                        .style(Style::default().fg(Color::Cyan).bold())
                        .bottom_margin(1),
                )
                .block(
                    Block::default()
                        .title(" Select Interface (↑↓ Enter) ")
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Cyan)),
                );

                frame.render_widget(table, area);
            })
            .ok()?;

        if let Ok(Event::Key(key)) = event::read() {
            if key.kind != KeyEventKind::Press {
                continue;
            }

            match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    selected = selected.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if selected + 1 < interfaces.len() {
                        selected += 1;
                    }
                }
                KeyCode::Enter => {
                    result = Some(selected);
                    break;
                }
                KeyCode::Esc | KeyCode::Char('q') => {
                    result = None;
                    break;
                }
                _ => {}
            }
        }
    }

    disable_raw_mode().ok();
    terminal.backend_mut().execute(LeaveAlternateScreen).ok();
    result
}

pub fn draw(frame: &mut Frame, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // header/filter
            Constraint::Min(5),    // table
            Constraint::Length(1), // status bar
        ])
        .split(frame.area());

    // Filter bar
    let (filter_text, filter_style) = if app.filtering {
        if app.filter.is_empty() {
            (" filter: _".to_string(), Style::default().fg(Color::Yellow))
        } else {
            (
                format!(" filter: {}_", app.filter),
                Style::default().fg(Color::Yellow),
            )
        }
    } else if !app.filter.is_empty() {
        (
            format!(" filter: {}", app.filter),
            Style::default().fg(Color::Yellow),
        )
    } else {
        (" ".to_string(), Style::default().fg(Color::DarkGray))
    };

    let filter_block = Paragraph::new(filter_text).style(filter_style).block(
        Block::default()
            .title(format!(
                " {} — {}/{} ",
                app.interface_name,
                app.network.ip(),
                app.network.prefix()
            ))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Cyan)),
    );
    frame.render_widget(filter_block, chunks[0]);

    // Table
    let header = Row::new(vec![" IP Address", "MAC Address", "Hostname"])
        .style(Style::default().fg(Color::Cyan).bold())
        .bottom_margin(1);

    let rows: Vec<Row> = app
        .filtered_indices
        .iter()
        .map(|&index| {
            let host = &app.hosts[index];
            Row::new(vec![
                Cell::from(format!(" {}", host.ip)),
                Cell::from(host.mac.clone()),
                Cell::from(host.hostname.clone()),
            ])
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Length(18),
            Constraint::Length(20),
            Constraint::Fill(1),
        ],
    )
    .header(header)
    .block(
        Block::default()
            .title(format!(" {} hosts found ", app.filtered_indices.len()))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::DarkGray)),
    )
    .row_highlight_style(Style::default().bg(Color::DarkGray).fg(Color::White));

    frame.render_stateful_widget(table, chunks[1], &mut app.table_state);

    // Status bar
    let (status, status_style) = if let Some(ref message) = app.copied_flash {
        (format!(" {message}"), Style::default().fg(Color::Green))
    } else {
        match &app.state {
            AppState::Scanning { done, total } => {
                let percent = if *total > 0 {
                    (*done as f64 / *total as f64 * 100.0) as u32
                } else {
                    0
                };

                (
                    format!(" Scanning... {done}/{total} ({percent}%)"),
                    Style::default().fg(Color::Yellow),
                )
            }
            AppState::Ready => {
                let copy_hint = if app.clipboard_cmd.is_some() {
                    " | enter copies ip"
                } else {
                    ""
                };

                if app.filtering {
                    (
                        format!(" type to filter | esc stop filtering{copy_hint}"),
                        Style::default().fg(Color::DarkGray),
                    )
                } else {
                    (
                        format!(
                            " ↑↓ navigate | f filter | r rescan | i interfaces{copy_hint} | q quit"
                        ),
                        Style::default().fg(Color::DarkGray),
                    )
                }
            }
        }
    };

    frame.render_widget(Paragraph::new(status).style(status_style), chunks[2]);
}
