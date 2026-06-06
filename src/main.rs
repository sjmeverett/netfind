mod clipboard;
mod scanner;
mod ui;

use std::sync::Arc;
use std::time::Duration;

use crossterm::ExecutableCommand;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::prelude::*;
use tokio::sync::Mutex;

use scanner::Host;
use ui::{App, AppState};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let clipboard_cmd = clipboard::detect_cmd();

    loop {
        let interfaces = scanner::list_interfaces();

        if interfaces.is_empty() {
            eprintln!("No network interfaces with IPv4 addresses found.");
            return Ok(());
        }

        let idx = match ui::select_interface(&interfaces) {
            Some(index) => index,
            None => return Ok(()),
        };

        let (iface_name, network) = &interfaces[idx];

        // Set up TUI
        enable_raw_mode()?;
        let mut stdout = std::io::stdout();
        stdout.execute(EnterAlternateScreen)?;
        let mut terminal = Terminal::new(CrosstermBackend::new(stdout))?;

        // Start scanning in background
        let hosts: Arc<Mutex<Vec<Host>>> = Arc::new(Mutex::new(Vec::new()));
        let progress: Arc<Mutex<(u32, u32)>> = Arc::new(Mutex::new((0, 0)));

        let scan_hosts = hosts.clone();
        let scan_progress = progress.clone();
        let scan_network = *network;

        let scan_handle = tokio::spawn(async move {
            scanner::scan_subnet(scan_network, scan_hosts, scan_progress).await;
        });

        let iface_name = iface_name.clone();
        let network = *network;

        let mut app = App::new(iface_name, network, clipboard_cmd);
        let mut go_back = false;

        // Main event loop
        let tick_rate = Duration::from_millis(100);

        loop {
            // Update app state from scan
            {
                let hosts = hosts.lock().await;
                app.hosts = hosts.clone();
                app.apply_filter();

                let progress = progress.lock().await;

                if scan_handle.is_finished() {
                    app.state = AppState::Ready;
                } else {
                    app.state = AppState::Scanning {
                        done: progress.0,
                        total: progress.1,
                    };
                }
            }

            // Draw
            terminal.draw(|frame| ui::draw(frame, &mut app))?;

            // Handle input
            if event::poll(tick_rate)?
                && let Event::Key(key) = event::read()?
            {
                if key.kind != KeyEventKind::Press {
                    continue;
                }

                // Clear copy flash on any keypress
                if key.code != KeyCode::Enter {
                    app.copied_flash = None;
                }

                if app.filtering {
                    match key.code {
                        KeyCode::Esc => {
                            app.filtering = false;
                            app.filter.clear();
                            app.apply_filter();
                        }
                        KeyCode::Enter => {
                            app.copy_selected_ip();
                        }
                        KeyCode::Up => app.move_selection_up(),
                        KeyCode::Down => app.move_selection_down(),
                        KeyCode::Char(character) => {
                            app.filter.push(character);
                            app.apply_filter();
                            app.table_state.select(Some(0));
                        }
                        KeyCode::Backspace => {
                            app.filter.pop();
                            app.apply_filter();
                            app.table_state.select(Some(0));
                        }
                        _ => {}
                    }
                } else {
                    match key.code {
                        KeyCode::Esc | KeyCode::Char('q') => break,
                        KeyCode::Char('i') => {
                            go_back = true;
                            break;
                        }
                        KeyCode::Char('f') => {
                            app.filtering = true;
                        }
                        KeyCode::Char('r') => {
                            if matches!(app.state, AppState::Ready) {
                                app.hosts.clear();
                                app.filtered_indices.clear();

                                {
                                    let mut hosts = hosts.lock().await;
                                    hosts.clear();
                                }

                                {
                                    let mut progress = progress.lock().await;
                                    *progress = (0, 0);
                                }

                                let rescan_hosts = hosts.clone();
                                let rescan_progress = progress.clone();
                                let rescan_network = network;

                                tokio::spawn(async move {
                                    scanner::scan_subnet(
                                        rescan_network,
                                        rescan_hosts,
                                        rescan_progress,
                                    )
                                    .await;
                                });
                            }
                        }
                        KeyCode::Enter => {
                            app.copy_selected_ip();
                        }
                        KeyCode::Up => app.move_selection_up(),
                        KeyCode::Down => app.move_selection_down(),
                        _ => {}
                    }
                }
            }
        }

        // Cleanup TUI
        disable_raw_mode()?;
        terminal.backend_mut().execute(LeaveAlternateScreen)?;

        if !go_back {
            break;
        }
    }

    Ok(())
}
