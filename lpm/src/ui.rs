// Shows processes to the user (the "Display" layer).
use crate::collector::{self, Snapshot};
use crate::process::Process;
use crate::users::Users;

use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Cell, Paragraph, Row, Table};
use ratatui::Frame;

use crate::app::{App, REFRESH_EVERY};



const USER_WIDTH: usize = 9;

// Prints one scan as a table, busiest first, followed by a summary.
pub fn print_table(snapshot: &Snapshot, users: &Users) {
    let ticks_per_sec = collector::ticks_per_second();
    let mut rows: Vec<&Process> = snapshot.processes.iter().collect();
    rows.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent));

    println!(
        "{:>7} {:<9} {:>3} {:>3} {:<9} {:>5} {:>9} {:>10}  {}",
        "PID", "USER", "PRI", "NI", "STATE", "CPU%", "RES(KB)", "TIME+", "COMMAND"
    );
    for p in rows {
        println!(
            "{:>7} {:<9} {:>3} {:>3} {:<9} {:>5.1} {:>9} {:>10}  {}",
            p.pid,
            fit(&users.name(p.uid), USER_WIDTH),
            p.priority,
            p.nice,
            p.state.word(),
            p.cpu_percent,
            p.rss_kb,
            cpu_time(p.cpu_ticks, ticks_per_sec),
            p.command
        );
    }
    println!(
        "{} processes ({} unreadable, {} vanished during scan)",
        snapshot.processes.len(),
        snapshot.problems.len(),
        snapshot.vanished
    );
    for problem in &snapshot.problems {
        println!("  ! {problem}");
    }
}

// Draws the whole interactive screen: header line, process table, key hints.
pub fn draw(frame: &mut Frame, app: &mut App) {
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(1), // header: one line
        Constraint::Min(3),    // table: everything in between
        Constraint::Length(1), // key hints: one line
    ])
    .areas(frame.area());

    let snap = &app.snapshot;
    let summary = format!(
        " LPM · {} processes · {} unreadable · {} vanished · refresh every {} s",
        snap.processes.len(),
        snap.problems.len(),
        snap.vanished,
        REFRESH_EVERY.as_secs()
    );
    frame.render_widget(Paragraph::new(summary), header);

    let ticks = collector::ticks_per_second();
    let titles = Row::new(["PID", "USER", "PRI", "NI", "STATE", "CPU%", "RES(KB)", "TIME+", "COMMAND"])
        .style(Style::new().add_modifier(Modifier::BOLD | Modifier::REVERSED));

    let rows = app.rows.iter().map(|&i| {
        let p = &app.snapshot.processes[i];
        Row::new(vec![
            Cell::from(p.pid.to_string()),
            Cell::from(fit(&app.users.name(p.uid), USER_WIDTH)),
            Cell::from(p.priority.to_string()),
            Cell::from(p.nice.to_string()),
            Cell::from(p.state.word()),
            Cell::from(format!("{:.1}", p.cpu_percent)),
            Cell::from(p.rss_kb.to_string()),
            Cell::from(cpu_time(p.cpu_ticks, ticks)),
            Cell::from(p.command.as_str()),
        ])
    });

    let widths = [
        Constraint::Length(7),  // PID
        Constraint::Length(9),  // USER
        Constraint::Length(3),  // PRI
        Constraint::Length(3),  // NI
        Constraint::Length(9),  // STATE
        Constraint::Length(5),  // CPU%
        Constraint::Length(9),  // RES(KB)
        Constraint::Length(10), // TIME+
        Constraint::Min(10),    // COMMAND: takes the remaining width, cut at the edge
    ];

    let table = Table::new(rows, widths)
        .header(titles)
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED))
        .highlight_symbol("▶ ");
    frame.render_stateful_widget(table, body, &mut app.table);

    let hints = " ↑↓ move · PgUp/PgDn page · Home/End first/last · q quit";
    frame.render_widget(Paragraph::new(hints), footer);
}
// Like ps: text longer than the column is cut and ends with "+".
fn fit(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        text.to_string()
    } else {
        let mut cut: String = text.chars().take(width - 1).collect();
        cut.push('+');
        cut
    }
}

// Like top/htop TIME+: minutes:seconds.hundredths of CPU time used so far.
fn cpu_time(ticks: u64, ticks_per_sec: f64) -> String {
    let hundredths = (ticks as f64 / ticks_per_sec * 100.0) as u64;
    format!("{}:{:02}.{:02}", hundredths / 6000, (hundredths / 100) % 60, hundredths % 100)
}

#[cfg(test)]
mod tests;