mod app;
mod collector;
mod process;
mod ui;
mod users;
mod system;
mod actions;
mod safety;
mod tree;


use std::time::Duration;

use ratatui::crossterm::event::{self, Event, KeyEventKind};

fn main() -> std::io::Result<()> {
    let users = users::Users::load(); // read /etc/passwd once

    // Text mode: `lpm --once` prints one table and exits
    // (for scripts, benchmarks and screen-reader users).
    if std::env::args().any(|arg| arg == "--once") {
        return run_once(&users);
    }

    let mut app = app::App::new(users)?;
    let mut terminal = ratatui::init(); // take over the terminal: full screen, raw key presses
    let result = run(&mut terminal, &mut app);
    ratatui::restore(); // always give the terminal back, even after an error
    result
}

// The interactive loop. Redraws only when something changed (accessibility rule).
fn run(terminal: &mut ratatui::DefaultTerminal, app: &mut app::App) -> std::io::Result<()> {
    let mut needs_redraw = true;
    while app.running {
        if needs_redraw {
            terminal.draw(|frame| ui::draw(frame, app))?; // 1. draw
            needs_redraw = false;
        }
        if event::poll(Duration::from_millis(250))? {     // 2. wait up to 0.25 s for a key
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    app.on_key(key.code);                 // 3. act on it
                    needs_redraw = true;
                }
                Event::Resize(_, _) => needs_redraw = true, // window size changed
                _ => {}
            }
        }
        if app.tick() {
            needs_redraw = true;                          // countdown, or a process just ended
        }

        if app.last_refresh.elapsed() >= app::REFRESH_EVERY {
            app.refresh();                                // 4. new data every 2 s
            needs_redraw = true;
        }
    }
    Ok(())
}

// Text mode: two readings one second apart, print once, exit.
fn run_once(users: &users::Users) -> std::io::Result<()> {
    let first = collector::load()?;
    std::thread::sleep(Duration::from_secs(1));
    let mut second = collector::load()?;
    collector::calculate_cpu(&first, &mut second);
    ui::print_table(&second, users);
    Ok(())
}