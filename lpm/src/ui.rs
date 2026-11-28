// Shows processes to the user (the "Display" layer).
use crate::collector::{self, Snapshot};
use crate::process::Process;
use crate::users::Users;
use crate::app::{App, SortBy, REFRESH_EVERY,Mode,GRACE,describe};

use ratatui::layout::{Constraint, Layout,};
use ratatui::layout::Rect;

use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Cell, Paragraph, Row, Table,Block, Borders, Clear, Wrap};
use ratatui::Frame;

const USER_WIDTH: usize = 9;
const FAMILY_SHOWN: usize = 12; // longest family list inside the End box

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
    // Rights are fixed for the whole session; as root, say so on every screen.
    let root = if crate::actions::my_uid() == 0 { " ⚠ ROOT" } else { "" };
    let line1 = format!(
        " LPM{root} · Tasks: {} total, {} running · Load: {:.2} {:.2} {:.2} · Up: {}",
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
        if *label == "COMMAND" && app.tree {
            "COMMAND (tree)".to_string()
        } else if !app.tree && *by == Some(app.sort_by) {
            format!("{label}{arrow}")
        } else {
            label.to_string()
        }
    }))    .style(Style::new().add_modifier(Modifier::BOLD | Modifier::REVERSED));


    let rows = app.rows.iter().enumerate().map(|(n, &i)| {
        let p = &app.snapshot.processes[i];
        let prefix = app.prefixes.get(n).map(String::as_str).unwrap_or("");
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
            Cell::from(format!("{prefix}{}", p.command)),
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
    // Status line, in order of importance.
    let status = if let Some(error) = &app.refresh_error {
        error.clone()
    } else if let Mode::Waiting { targets, since, forced } = &app.mode {
        if *forced {
            format!(" Forcing {}…", describe(targets))
        } else {
            let left = GRACE.saturating_sub(since.elapsed()).as_secs() + 1;
            format!(" Asking {} to close… {left} s   (f force now · Esc stop waiting)", describe(targets))
        }
        } else if app.mode == Mode::Filtering {
        format!(" Filter: {}█   (Enter keep · Esc clear)", app.filter)
    } else if let Some(msg) = &app.message {
        msg.clone()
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
    let hints = " ↑↓ move · k end · p pause · =/- priority · t tree · / filter · s/S sort · q quit";
        frame.render_widget(Paragraph::new(format!("{status}\n{hints}")), footer);

    // A confirmation box, drawn on top of everything when a mode needs one.
    if let Some((title, lines)) = popup_text(app) {
        draw_popup(frame, &title, &lines);
    }
} 

// The title and text of the confirmation box for the current mode (None = no box).
// The title and text of the confirmation box for the current mode (None = no box).
fn popup_text(app: &App) -> Option<(String, Vec<String>)> {
    match &app.mode {
        Mode::ConfirmEnd(b) => {
            let t = &b.target;
            let mut lines = vec![
                "It will be asked to close politely (SIGTERM).".to_string(),
                format!("If it hasn't closed after {} s, you'll be offered to force it.", GRACE.as_secs()),
            ];
            lines.extend(b.warnings.iter().cloned());
            if b.show_family {
                lines.push(format!("Family of {} ({}):", t.name, t.pid));
                for (m, depth) in b.family.iter().take(FAMILY_SHOWN) {
                    lines.push(format!("  {}└─ {} ({})", "   ".repeat(depth - 1), m.name, m.pid));
                }
                if b.family.len() > FAMILY_SHOWN {
                    lines.push(format!("  … and {} more", b.family.len() - FAMILY_SHOWN));
                }
            }
            lines.push(String::new());
            if b.needs_yes {
                let can_stop = b.service.as_ref().is_some_and(|s| s.can_stop);
                let ask = if can_stop {
                    "Type yes to end this process, or stop to stop the whole service"
                } else {
                    "Type yes to continue"
                };
                lines.push(format!("{ask}: {}█", b.typed));
                lines.push("[Enter] Confirm   [Esc] Cancel".to_string());
            } else {
                let mut keys = if b.family.is_empty() {
                    "[Enter] End".to_string()
                } else {
                    let view = if b.show_family { "Hide" } else { "View" };
                    format!("[Enter] End only {}   [v] {view} family   [t] End whole family", t.name)
                };
                if !b.family.is_empty() {
                    keys.push_str("   [c] End children only");
                }
                if b.service.as_ref().is_some_and(|s| s.can_stop) {
                    keys.push_str("   [s] Stop the whole service");
                }
                if t.paused {
                    keys.push_str("   [r] Resume, then end");
                }
                keys.push_str("   [p] Pause instead   [Esc] Cancel");
                lines.push(keys);
            }
            Some((format!(" End {} (PID {}, owner {})? ", t.name, t.pid, t.owner), lines))
        }
        Mode::ConfirmForce(targets) => Some((
            format!(" {} didn't close ", describe(targets)),
            vec![
                format!("It ignored the polite request for {} s.", GRACE.as_secs()),
                "Forcing (SIGKILL) ends it at once: it cannot save anything.".to_string(),
                String::new(),
                "[f] Force   [Esc] Leave it running".to_string(),
            ],
        )),
        Mode::ConfirmRenice { target: t, new_nice } => Some((
            format!(" Lower the priority of {} (PID {})? ", t.name, t.pid),
            vec![
                format!("Nice {} → {new_nice}: it will get less CPU time when the CPU is busy.", t.nice),
                "(nice 19 = lowest priority, −20 = highest)".to_string(),
                "As a normal user you can't undo this: normal users can only make processes nicer."
                    .to_string(),
                String::new(),
                "[Enter] Apply   [Esc] Cancel".to_string(),
            ],
        )),
        _ => None,
    }
}
// The start screen: how LPM runs is chosen once, before the process table appears.
pub fn draw_start(frame: &mut Frame) {
    let lines = [
        "How should LPM run? This stays fixed until you restart LPM.".to_string(),
        String::new(),
        "[a] As administrator: any process can be ended, paused or re-prioritised.".to_string(),
        "    Asks for your password once.".to_string(),
        "[u] As a normal user: only your own processes.".to_string(),
        String::new(),
        "[q] Quit".to_string(),
    ];
    draw_popup(frame, " Start LPM ", &lines);
}

// The administrator password box. Shows one dot per typed character, never the text.
pub fn draw_password(frame: &mut Frame, typed: usize, note: Option<&str>) {
    let mut lines = vec![
        "LPM needs your password to run as administrator.".to_string(),
        String::new(),
        format!("Password: {}█", password_dots(typed)),
    ];
    if let Some(note) = note {
        lines.push(String::new());
        lines.push(note.to_string());
    }
    lines.push(String::new());
    lines.push("[Enter] Continue   [Esc] Run as a normal user".to_string());
    draw_popup(frame, " Administrator password ", &lines);
}

fn password_dots(typed: usize) -> String {
    "•".repeat(typed)
}

/// The note after a wrong password.
pub fn tries_left_text(left: u32) -> String {
    format!("✗ Wrong password ({left} {} left)", if left == 1 { "try" } else { "tries" })
}

// Draws a bordered box in the middle of the screen, clearing what's underneath.
fn draw_popup(frame: &mut Frame, title: &str, lines: &[String]) {
    let area = frame.area();
    let width = 76.min(area.width.saturating_sub(4));
    let inner = width.saturating_sub(2).max(1) as usize; // text width inside the border
    let rows: usize = lines.iter().map(|l| l.chars().count().max(1).div_ceil(inner)).sum();
    let height = (rows as u16 + 2).min(area.height);    let popup = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    let text = Paragraph::new(lines.join("\n"))
        .wrap(Wrap { trim: false })
        .block(Block::default().borders(Borders::ALL).title(title.to_string()));
    frame.render_widget(Clear, popup); // erase the table under the box
    frame.render_widget(text, popup);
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