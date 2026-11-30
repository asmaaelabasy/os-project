// Shows processes to the user (the "Display" layer).
use crate::app::{App, GRACE, Mode, REFRESH_EVERY, SortBy, describe};
use crate::collector::{self, Snapshot};
use crate::process::Process;
use crate::users::Users;

use ratatui::layout::Rect;
use ratatui::layout::{Constraint, Layout};

use crate::process::ProcState;
use ratatui::Frame;
use ratatui::style::Color;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, Wrap};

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
    // 1. The System Info panel. Its height depends on the width (the CPU line may wrap).
    let info = system_lines(app, frame.area().width.saturating_sub(2));
    let header_height = info.len() as u16 + 2; // + top and bottom border

    let [header, body, footer] = Layout::vertical([
        Constraint::Length(header_height), // the panel
        Constraint::Min(3),                // the process table
        Constraint::Length(2),             // status line + key hints
    ])
    .areas(frame.area());

    let title = if crate::actions::my_uid() == 0 {
        " System Info · ⚠ ROOT "
    } else {
        " System Info "
    };
    let panel = Paragraph::new(info).block(Block::default().borders(Borders::ALL).title(title));
    frame.render_widget(panel, header);

    // 2. The process table.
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
    }))
    .style(Style::new().add_modifier(Modifier::BOLD | Modifier::REVERSED));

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
            Cell::from(format!(
                "{:.1}",
                mem_percent(p.rss_kb, app.system.mem_total_kb)
            )),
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

    // 3. The status line, in order of importance, and the key hints.
    let status = if let Some(error) = &app.refresh_error {
        error.clone()
    } else if let Mode::Waiting {
        targets,
        since,
        forced,
    } = &app.mode
    {
        if *forced {
            format!(" Forcing {}…", describe(targets))
        } else {
            let left = GRACE.saturating_sub(since.elapsed()).as_secs() + 1;
            format!(
                " Asking {} to close… {left} s   (f force now · Esc stop waiting)",
                describe(targets)
            )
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
        format!(
            " ⚠ {} unreadable · first: {first}",
            app.snapshot.problems.len()
        )
    } else {
        format!(" ✓ All {} processes read", app.snapshot.processes.len())
    };
    let hints = " ↑↓ move · k end · p pause · =/- priority · t tree · / filter · s/S sort · q quit";
    frame.render_widget(Paragraph::new(format!("{status}\n{hints}")), footer);

    // 4. A confirmation box, drawn on top of everything when a mode needs one.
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
                format!(
                    "If it hasn't closed after {} s, you'll be offered to force it.",
                    GRACE.as_secs()
                ),
            ];
            lines.extend(b.warnings.iter().cloned());
            if b.show_family {
                lines.push(format!("Family of {} ({}):", t.name, t.pid));
                for (m, depth) in b.family.iter().take(FAMILY_SHOWN) {
                    lines.push(format!(
                        "  {}└─ {} ({})",
                        "   ".repeat(depth - 1),
                        m.name,
                        m.pid
                    ));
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
                    format!(
                        "[Enter] End only {}   [v] {view} family   [t] End whole family",
                        t.name
                    )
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
            Some((
                format!(" End {} (PID {}, owner {})? ", t.name, t.pid, t.owner),
                lines,
            ))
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
        Mode::ConfirmRenice {
            target: t,
            new_nice,
        } => Some((
            format!(" Lower the priority of {} (PID {})? ", t.name, t.pid),
            vec![
                format!(
                    "Nice {} → {new_nice}: it will get less CPU time when the CPU is busy.",
                    t.nice
                ),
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
    format!(
        "✗ Wrong password ({left} {} left)",
        if left == 1 { "try" } else { "tries" }
    )
}

// Draws a bordered box in the middle of the screen, clearing what's underneath.
fn draw_popup(frame: &mut Frame, title: &str, lines: &[String]) {
    let area = frame.area();
    let width = 76.min(area.width.saturating_sub(4));
    let inner = width.saturating_sub(2).max(1) as usize; // text width inside the border
    let rows: usize = lines
        .iter()
        .map(|l| l.chars().count().max(1).div_ceil(inner))
        .sum();
    let height = (rows as u16 + 2).min(area.height);
    let popup = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    let text = Paragraph::new(lines.join("\n"))
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(title.to_string()),
        );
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
    format!(
        "{}:{:02}.{:02}",
        hundredths / 6000,
        (hundredths / 100) % 60,
        hundredths % 100
    )
}
// A part of the total, as a percentage. 0 if the total is unknown.
fn mem_percent(part_kb: u64, total_kb: u64) -> f64 {
    if total_kb == 0 {
        0.0
    } else {
        part_kb as f64 / total_kb as f64 * 100.0
    }
}

// 2_200_000 KB → "2.1 GB"; 300_000 KB → "293 MB"
fn human_kb(kb: u64) -> String {
    let mb = kb as f64 / 1024.0;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{mb:.0} MB")
    }
}

// 11523 s → "3h 12m"; 100000 s → "1d 3h 46m"
fn uptime_text(secs: f64) -> String {
    let total = secs as u64;
    let (days, hours, minutes) = (
        total / 86_400,
        (total % 86_400) / 3_600,
        (total % 3_600) / 60,
    );
    if days > 0 {
        format!("{days}d {hours}h {minutes}m")
    } else {
        format!("{hours}h {minutes}m")
    }
}
// Colours are skipped when NO_COLOR is set (https://no-color.org).
fn tint(color: Color) -> Style {
    if std::env::var_os("NO_COLOR").is_some() {
        Style::new()
    } else {
        Style::new().fg(color)
    }
}

fn label(text: &str) -> Span<'static> {
    Span::styled(text.to_string(), Style::new().add_modifier(Modifier::BOLD))
}

fn gb(kb: u64) -> f64 {
    kb as f64 / 1024.0 / 1024.0
}

// A count in colour, but plain (and never red) when it's 0.
fn count(n: usize, color: Color) -> Span<'static> {
    let style = if n > 0 { tint(color) } else { Style::new() };
    Span::styled(n.to_string(), style)
}

// CPU % colour: calm, then yellow above 50 %, red above 80 %.
fn cpu_color(percent: f64) -> Color {
    if percent > 80.0 {
        Color::Red
    } else if percent > 50.0 {
        Color::Yellow
    } else {
        Color::Cyan
    }
}

/// The lines of the System Info panel, for a given panel width.
fn system_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let sys = &app.system;
    let procs = &app.snapshot.processes;
    let in_state = |f: fn(ProcState) -> bool| procs.iter().filter(|p| f(p.state)).count();
    let running = in_state(|s| s == ProcState::Running);
    let sleeping = in_state(|s| {
        matches!(
            s,
            ProcState::Sleeping | ProcState::DiskSleep | ProcState::Idle
        )
    });
    let stopped = in_state(|s| matches!(s, ProcState::Stopped | ProcState::TracingStop));
    let zombie = in_state(|s| s == ProcState::Zombie);

    let mut lines = vec![
        Line::from(vec![
            label("Memory: "),
            Span::raw(format!(
                "{:>6.2}/{:>6.2} GB",
                gb(sys.mem_used_kb()),
                gb(sys.mem_total_kb)
            )),
        ]),
        Line::from(vec![
            label("Swap:   "),
            Span::raw(format!(
                "{:>6.2}/{:>6.2} GB",
                gb(sys.swap_used_kb()),
                gb(sys.swap_total_kb)
            )),
        ]),
        Line::from(vec![
            label("Tasks:  "),
            Span::raw(format!("{} total, ", procs.len())),
            count(running, Color::Green),
            Span::raw(" running, "),
            count(sleeping, Color::Yellow),
            Span::raw(" sleeping, "),
            count(stopped, Color::Red),
            Span::raw(" stopped, "),
            count(zombie, Color::Red),
            Span::raw(" zombie"),
        ]),
    ];

    // CPU per core, wrapped to the panel width (about 11 characters per core).
    let per_line = ((width as usize).saturating_sub(10) / 11).max(1);
    for (row, chunk) in app.cpu_percent.chunks(per_line).enumerate() {
        let mut spans = vec![if row == 0 {
            label("CPU:   ")
        } else {
            Span::raw("       ")
        }];
        for (i, pct) in chunk.iter().enumerate() {
            let core = row * per_line + i + 1;
            spans.push(Span::raw(format!(" {core} ")));
            spans.push(Span::styled(format!("{pct:.1}%"), tint(cpu_color(*pct))));
        }
        lines.push(Line::from(spans));
    }

    let snap = &app.snapshot;
    lines.push(Line::from(format!(
        "Load {:.2} {:.2} {:.2} · Up {} · {} unreadable · {} vanished · every {} s",
        sys.load[0],
        sys.load[1],
        sys.load[2],
        uptime_text(sys.uptime_secs),
        snap.problems.len(),
        snap.vanished,
        REFRESH_EVERY.as_secs()
    )));
    lines
}

#[cfg(test)]
mod tests;
