// Shows processes to the user (the "Display" layer).
use crate::collector::{self, Snapshot};
use crate::process::Process;
use crate::users::Users;
use crate::app::{App, SortBy, REFRESH_EVERY};

use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Cell, Paragraph, Row, Table};
use ratatui::Frame;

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
        Constraint::Length(2), // header: two lines
        Constraint::Min(3),    // table: everything in between
        Constraint::Length(2), // footer: status line+key hints: one line
    ])
    .areas(frame.area());

    let snap = &app.snapshot;
    let sys = &app.system;
    let running = snap
        .processes
        .iter()
        .filter(|p| p.state == crate::process::ProcState::Running)
        .count();
    let line1 = format!(
        " LPM · Tasks: {} total, {} running · Load: {:.2} {:.2} {:.2} · Up: {}",
        snap.processes.len(),
        running,
        sys.load[0],
        sys.load[1],
        sys.load[2],
        uptime_text(sys.uptime_secs)
    );
    let line2 = format!(
        " Mem: {} / {} used ({:.0}%) · {} unreadable · {} vanished · refresh every {} s",
        human_kb(sys.mem_used_kb()),
        human_kb(sys.mem_total_kb),
        mem_percent(sys.mem_used_kb(), sys.mem_total_kb),
        snap.problems.len(),
        snap.vanished,
        REFRESH_EVERY.as_secs()
    );
    frame.render_widget(Paragraph::new(format!("{line1}\n{line2}")), header);
    let ticks = collector::ticks_per_second();
    // Column titles; the sorted one gets ▼ (highest first) or ▲ (lowest first).
    let columns: [(&str, Option<SortBy>); 10] = [
        ("PID", Some(SortBy::Pid)),
        ("USER", None),
        ("PRI", None),
        ("NI", None),
        ("STATE", None),
        ("CPU%", Some(SortBy::Cpu)),
        ("MEM%", Some(SortBy::Mem)),
        ("RES(KB)", None),
        ("TIME+", Some(SortBy::Time)),
        ("COMMAND", Some(SortBy::Name)),
    ];
    let arrow = if app.descending { "▼" } else { "▲" };
    let titles = Row::new(columns.iter().map(|(label, by)| {
        if *by == Some(app.sort_by) {
            format!("{label}{arrow}")
        } else {
            label.to_string()
        }
    }))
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
            Cell::from(format!("{:.1}", mem_percent(p.rss_kb, app.system.mem_total_kb))),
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
        Constraint::Length(5),  // MEM%
        Constraint::Length(9),  // RES(KB)
        Constraint::Length(10), // TIME+
        Constraint::Min(10),    // COMMAND: takes the remaining width, cut at the edge
    ];

    let table = Table::new(rows, widths)
        .header(titles)
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED))
        .highlight_symbol("▶ ");
    frame.render_stateful_widget(table, body, &mut app.table);

    // Status line, in order of importance.
    let status = if let Some(error) = &app.refresh_error {
        error.clone()
    } else if app.editing_filter {
        format!(" Filter: {}█   (Enter keep · Esc clear)", app.filter)
    } else if !app.filter.is_empty() {
        format!(
            " Filter: \"{}\" · {} of {} shown · / edit · Esc clear",
            app.filter,
            app.rows.len(),
            app.snapshot.processes.len()
        )
    } else if let Some(first) = app.snapshot.problems.first() {
        format!(" ⚠ {} unreadable · first: {first}", app.snapshot.problems.len())
    } else {
        format!(" ✓ All {} processes read", app.snapshot.processes.len())
    };
    let hints = " ↑↓ move · / filter · s sort column · S reverse · Home/End · q quit";
    frame.render_widget(Paragraph::new(format!("{status}\n{hints}")), footer);}
    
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
// A part of the total, as a percentage. 0 if the total is unknown.
fn mem_percent(part_kb: u64, total_kb: u64) -> f64 {
    if total_kb == 0 { 0.0 } else { part_kb as f64 / total_kb as f64 * 100.0 }
}

// 2_200_000 KB → "2.1 GB"; 300_000 KB → "293 MB"
fn human_kb(kb: u64) -> String {
    let mb = kb as f64 / 1024.0;
    if mb >= 1024.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{mb:.0} MB") }
}

// 11523 s → "3h 12m"; 100000 s → "1d 3h 46m"
fn uptime_text(secs: f64) -> String {
    let total = secs as u64;
    let (days, hours, minutes) = (total / 86_400, (total % 86_400) / 3_600, (total % 3_600) / 60);
    if days > 0 { format!("{days}d {hours}h {minutes}m") } else { format!("{hours}h {minutes}m") }
}

#[cfg(test)]
mod tests;