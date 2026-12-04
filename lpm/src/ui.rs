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
use ratatui::widgets::{
    BarChart, Block, Borders, Cell, Clear, Paragraph, Row, Sparkline, Table, Tabs, Wrap,
};

use std::collections::VecDeque;
use std::io::Write;

use crate::alerts::Level;
use crate::app::View;

const USER_WIDTH: usize = 9;
const FAMILY_SHOWN: usize = 12; // longest family list inside the End box

// Prints one scan as a table, busiest first, followed by a summary, into `out` (stdout in --once).
// Returns write errors (e.g. a closed pipe in `lpm --once | head`) instead of panicking like println!.
pub fn print_table(out: &mut impl Write, snapshot: &Snapshot, users: &Users) -> std::io::Result<()> {
    let ticks_per_sec = collector::ticks_per_second();
    let mut rows: Vec<&Process> = snapshot.processes.iter().collect();
    rows.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent));

    writeln!(
        out,
        "{:>7} {:<9} {:>3} {:>3} {:<9} {:>5} {:>9} {:>10}  {}",
        "PID", "USER", "PRI", "NI", "STATE", "CPU%", "RES(KB)", "TIME+", "COMMAND"
    )?;
    for p in rows {
        writeln!(
            out,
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
        )?;
    }
    writeln!(
        out,
        "{} processes ({} unreadable, {} vanished during scan)",
        snapshot.processes.len(),
        snapshot.problems.len(),
        snapshot.vanished
    )?;
    for problem in &snapshot.problems {
        writeln!(out, "  ! {problem}")?;
    }
    Ok(())
}

// Draws the whole interactive screen: System Info panel, process table, status line and keys.
// Draws the whole interactive screen: System Info, tab bar, the current view, status line and keys.
pub fn draw(frame: &mut Frame, app: &mut App) {
    // 1. The System Info panel: meters on the left, summary on the right.
    let inner_width = frame.area().width.saturating_sub(2);
    let left_width = inner_width * 62 / 100;
    let meters = meter_lines(app, left_width);
    let summary = summary_lines(app);
    let header_height = meters.len().max(summary.len()) as u16 + 2;

    let [header, tabs_area, body, footer] = Layout::vertical([
        Constraint::Length(header_height), // System Info
        Constraint::Length(1),             // the tab bar
        Constraint::Min(3),                // the current view
        Constraint::Length(2),             // status line + key hints
    ])
    .areas(frame.area());

    let title = if crate::actions::my_uid() == 0 {
        " System Info · ⚠ ROOT "
    } else {
        " System Info "
    };
    let block = Block::default().borders(Borders::ALL).title(title);
    let inner = block.inner(header);
    frame.render_widget(block, header);
    let [left, right] =
        Layout::horizontal([Constraint::Length(left_width), Constraint::Min(20)]).areas(inner);
    frame.render_widget(Paragraph::new(meters), left);
    frame.render_widget(Paragraph::new(summary), right);

    // 2. The tab bar.
    let tabs = Tabs::new(tab_titles(app))
        .select(app.view.index())
        .highlight_style(Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD))
        .divider("│")
        .padding(" ", " ");
    frame.render_widget(tabs, tabs_area);

    // 3. The current view.
    match app.view {
        View::Processes => draw_processes(frame, app, body),
        View::Groups => draw_groups(frame, app, body),
        View::Performance => draw_performance(frame, app, body),
        View::Alerts => draw_alerts(frame, app, body),
    }

    // 4. The status line, in order of importance, and the key hints for this view.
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
    } else if !app.filter.is_empty() || app.group.is_some() {
        format!(
            " Showing {} · {} of {} · / edit filter · Esc show all",
            shown_label(app),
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
    let hints = match app.view {
        View::Processes => {
            " ↑↓ move · k end · p pause · =/- priority · t tree · / filter · s/S sort · Tab/1-4 views · h help · q quit"
        }
        View::Groups => " ↑↓ move · Enter show its processes · Tab/1-4 views · q quit",
        View::Performance => " Tab/1-4 views · q quit",
        View::Alerts => " ↑↓ move · Enter show the process · Tab/1-4 views · q quit",
    };
    frame.render_widget(Paragraph::new(format!("{status}\n{hints}")), footer);

    // 5. A confirmation box, drawn on top of everything when a mode needs one.
    if let Some((title, lines)) = popup_text(app) {
        draw_popup(frame, &title, &lines);
    }
}
/// The help box: every key, then what each state and number means.
/// Lines are kept within 74 characters so they never wrap inside the box.
pub(crate) fn help_lines() -> Vec<String> {
    [
        "Move       ↑ ↓  PgUp PgDn  Home End",
        "Tabs       Tab / Shift+Tab, or 1 Processes · 2 Groups · 3 Performance",
        "           · 4 Alerts",
        "View       / filter (Enter keep, Esc clear) · s sort · S reverse · t tree",
        "Act        k end · p pause/resume · = less priority · - more priority",
        "End box    Enter this only · v family · t whole family · c children only",
        "           s stop service · r resume, then end · p pause · Esc cancel",
        "Locked     type yes (or stop, for a service), then Enter",
        "Countdown  f force now · Esc stop waiting",
        "Groups     Enter shows the program's processes",
        "Alerts     Enter jumps to the process",
        "Quit       q or Ctrl+C",
        "",
        "States     running    using the CPU, or ready to",
        "           sleeping   waiting for something (input, a timer, a program)",
        "           disk-wait  waiting for the disk; cannot be interrupted",
        "           stopped    paused (p resumes it)",
        "           zombie     finished; its parent has not collected it",
        "           idle       an idle kernel thread",
        "Numbers    CPU% 100 = one full core · NI -20 most priority, 19 least",
        "Rights     chosen at start: lpm --admin or lpm --user",
        "",
        "[Esc] or [h] close",
    ]
    .iter()
    .map(|line| line.to_string())
    .collect()
}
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
        Mode::Help => Some((" Help ".to_string(), help_lines())),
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
// If it doesn't fit, lines are dropped from the TOP first; the last two lines
// (the keys, or the "type yes" field + keys) are always kept visible.
fn draw_popup(frame: &mut Frame, title: &str, lines: &[String]) {
    let area = frame.area();
    let width = 76.min(area.width.saturating_sub(4));
    let inner = width.saturating_sub(2).max(1) as usize; // text width inside the border
    let rows_of = |l: &String| l.chars().count().max(1).div_ceil(inner);
    let total = |ls: &[String]| ls.iter().map(|l| rows_of(l)).sum::<usize>();
    let max_rows = area.height.saturating_sub(2) as usize; // rows available inside the border

    let mut body: Vec<String> = lines.to_vec();
    if total(&body) > max_rows && body.len() > 2 {
        let tail = body.split_off(body.len() - 2); // the last two lines: always kept
        let marker = "… (some lines hidden: enlarge the terminal to see them all)".to_string();
        while !body.is_empty() && total(&body) + total(&tail) + rows_of(&marker) > max_rows {
            body.remove(0); // drop the general explanation first, then the oldest warnings
        }
        body.insert(0, marker);
        body.extend(tail);
    }

    let height = (total(&body) as u16 + 2).min(area.height);
    let popup = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    let text = Paragraph::new(body.join("\n"))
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

// "1 running": the number AND its word, always in the state's colour.
// Above 0 also bold, so real counts stand out a little more.
fn count_word(n: usize, word: &str, color: Color) -> Span<'static> {
    let style = if n > 0 {
        tint(color).add_modifier(Modifier::BOLD)
    } else {
        tint(color)
    };
    Span::styled(format!("{n} {word}"), style)
}
// ---- System Info meters ----

const BAR: usize = 20; // width of the CPU / Mem / Swap bars
const MINI: usize = 6; // width of each core's bar
const CELL: usize = 18; // width of one core in the grid

/// "██████░░░░░░": a percentage drawn with `width` characters.
fn bar(percent: f64, width: usize) -> String {
    let filled = ((percent.clamp(0.0, 100.0) / 100.0) * width as f64).round() as usize;
    format!("{}{}", "█".repeat(filled), "░".repeat(width - filled))
}

/// Green → yellow above 50 % → red above 80 %.
fn level_color(percent: f64) -> Color {
    if percent > 80.0 {
        Color::Red
    } else if percent > 50.0 {
        Color::Yellow
    } else {
        Color::Green
    }
}

/// One meter line: label, coloured bar, percentage, detail.
fn meter(name: &str, percent: f64, detail: String) -> Line<'static> {
    Line::from(vec![
        label(&format!("{name:<4} ")),
        Span::styled(bar(percent, BAR), tint(level_color(percent))),
        Span::raw(format!(" {percent:>5.1}%  {detail}")),
    ])
}

/// Left column: overall CPU, memory and swap bars, then the per-core grid.
fn meter_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let sys = &app.system;
    let cores = app.cpu_percent.len();
    let cpu_avg = if cores == 0 {
        0.0
    } else {
        app.cpu_percent.iter().sum::<f64>() / cores as f64
    };

    let mut lines = vec![
        meter("CPU", cpu_avg, format!("average of {cores} cores")),
        meter(
            "Mem",
            mem_percent(sys.mem_used_kb(), sys.mem_total_kb),
            format!(
                "{:.2} / {:.2} GB",
                gb(sys.mem_used_kb()),
                gb(sys.mem_total_kb)
            ),
        ),
        meter(
            "Swap",
            mem_percent(sys.swap_used_kb(), sys.swap_total_kb),
            format!(
                "{:.2} / {:.2} GB",
                gb(sys.swap_used_kb()),
                gb(sys.swap_total_kb)
            ),
        ),
    ];

    // The per-core grid: as many cores per row as the width allows.
    let per_row = (width as usize / CELL).max(1);
    for (row, chunk) in app.cpu_percent.chunks(per_row).enumerate() {
        let mut spans = Vec::new();
        for (i, pct) in chunk.iter().enumerate() {
            let core = row * per_row + i + 1;
            spans.push(Span::raw(format!("{core:>3} ")));
            spans.push(Span::styled(bar(*pct, MINI), tint(level_color(*pct))));
            spans.push(Span::raw(format!(" {pct:>5.1}% ")));
        }
        lines.push(Line::from(spans));
    }
    lines
}

/// Right column: tasks by state, load, uptime, and how the last reading went.
fn summary_lines(app: &App) -> Vec<Line<'static>> {
    let sys = &app.system;
    let snap = &app.snapshot;
    let procs = &snap.processes;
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
    let pad = || Span::raw("       ");

    vec![
        Line::from(vec![
            label("Tasks  "),
            Span::raw(format!("{} total", procs.len())),
        ]),
        Line::from(vec![
            pad(),
            count_word(running, "running", Color::Green),
            Span::raw(" · "),
            count_word(sleeping, "sleeping", Color::LightBlue),
        ]),
        Line::from(vec![
            pad(),
            count_word(stopped, "stopped", Color::Yellow),
            Span::raw(" · "),
            count_word(zombie, "zombie", Color::Red),
        ]),
        Line::from(vec![
            label("Load   "),
            Span::raw(format!(
                "{:.2} {:.2} {:.2} (1/5/15m)",
                sys.load[0], sys.load[1], sys.load[2]
            )),
        ]),
        Line::from(vec![
            label("Uptime "),
            Span::raw(uptime_text(sys.uptime_secs)),
        ]),
        Line::from(vec![
            label("Read   "),
            Span::raw(format!(
                "{} unreadable · {} vanished",
                snap.problems.len(),
                snap.vanished
            )),
        ]),
        Line::from(vec![
            pad(),
            Span::raw(format!("every {} s", REFRESH_EVERY.as_secs())),
        ]),
    ]
}
// ---- Tabs and views ----

/// Tab titles: a number to press, a live count, and the alert badge.
fn tab_titles(app: &App) -> Vec<Line<'static>> {
    let badge = if app.alerts.is_empty() {
        Span::styled(" ✓", tint(Color::Green))
    } else {
        let critical = app.alerts.iter().any(|a| a.level == Level::Critical);
        let color = if critical { Color::Red } else { Color::Yellow };
        Span::styled(
            format!(" ⚠ {}", app.alerts.len()),
            tint(color).add_modifier(Modifier::BOLD),
        )
    };
    vec![
        Line::from(vec![
            Span::raw("1 Processes "),
            Span::styled(app.rows.len().to_string(), tint(Color::Cyan)),
        ]),
        Line::from(vec![
            Span::raw("2 Groups "),
            Span::styled(app.groups().len().to_string(), tint(Color::Cyan)),
        ]),
        Line::from("3 Performance"),
        Line::from(vec![Span::raw("4 Alerts"), badge]),
    ]
}

/// Tab 1: the process table, framed, with a live title and state / heat colours.
fn draw_processes(frame: &mut Frame, app: &mut App, area: Rect) {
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
    let titles = Row::new(columns.iter().map(|(name, by)| {
        if *name == "COMMAND" && app.tree {
            "COMMAND (tree)".to_string()
        } else if !app.tree && *by == Some(app.sort_by) {
            format!("{name}{arrow}")
        } else {
            name.to_string()
        }
    }))
    .style(Style::new().add_modifier(Modifier::BOLD | Modifier::REVERSED));

    let rows = app.rows.iter().enumerate().map(|(n, &i)| {
        let p = &app.snapshot.processes[i];
        let prefix = app.prefixes.get(n).map(String::as_str).unwrap_or("");
        let mem = mem_percent(p.rss_kb, app.system.mem_total_kb);
        Row::new(vec![
            Cell::from(p.pid.to_string()),
            Cell::from(fit(&app.users.name(p.uid), USER_WIDTH)),
            Cell::from(p.priority.to_string()),
            Cell::from(p.nice.to_string()),
            Cell::from(p.state.word()).style(state_style(p.state)),
            Cell::from(format!("{:.1}", p.cpu_percent)).style(heat(p.cpu_percent)),
            Cell::from(format!("{mem:.1}")).style(heat(mem)),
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
        Constraint::Min(10),    // COMMAND
    ];

    let view = if app.tree {
        "tree view".to_string()
    } else {
        format!("sorted by {} {arrow}", sort_label(app.sort_by))
    };
    let table_title = format!(
        " Processes · {} shown · {view}{} ",
        app.rows.len(),
        match shown_label(app).as_str() {
            "" => String::new(),
            label => format!(" · {label}"),
        }
    );

    let table = Table::new(rows, widths)
        .header(titles)
        .block(Block::default().borders(Borders::ALL).title(table_title))
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD))
        .highlight_symbol("▶ ");
    frame.render_stateful_widget(table, area, &mut app.table);
}

/// Tab 2: one row per program.
fn draw_groups(frame: &mut Frame, app: &mut App, area: Rect) {
    let groups = app.groups();
    let total_kb = app.system.mem_total_kb;
    let header = Row::new(["PROGRAM", "PROCESSES", "CPU%", "MEMORY", "SHARE OF RAM"])
        .style(Style::new().add_modifier(Modifier::BOLD | Modifier::REVERSED));
    let rows: Vec<Row> = groups
        .iter()
        .map(|g| {
            let mem = mem_percent(g.rss_kb, total_kb);
            Row::new(vec![
                Cell::from(g.name.clone()),
                Cell::from(g.count.to_string()),
                Cell::from(format!("{:.1}", g.cpu)).style(heat(g.cpu)),
                Cell::from(human_kb(g.rss_kb)),
                Cell::from(Line::from(vec![
                    Span::styled(bar(mem, 20), tint(level_color(mem))),
                    Span::raw(format!(" {mem:.1}%")),
                ])),
            ])
        })
        .collect();
    let widths = [
        Constraint::Min(16),
        Constraint::Length(10),
        Constraint::Length(7),
        Constraint::Length(9),
        Constraint::Length(28),
    ];
    let title = format!(
        " Groups · {} programs · {} processes · busiest first ",
        groups.len(),
        app.snapshot.processes.len()
    );
    let table = Table::new(rows, widths)
        .header(header)
        .block(Block::default().borders(Borders::ALL).title(title))
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD))
        .highlight_symbol("▶ ");
    frame.render_stateful_widget(table, area, &mut app.group_table);
}

/// Tab 3: history graphs, like a desktop task manager's Performance page.
fn draw_performance(frame: &mut Frame, app: &App, area: Rect) {
    let [cpu_area, cores_area, mem_area, net_area] = Layout::vertical([
        Constraint::Length(7),
        Constraint::Length(8),
        Constraint::Length(9),
        Constraint::Min(5),
    ])
    .areas(area);
    let sys = &app.system;
    let window = short_secs(app.cpu_history.len() as u64 * REFRESH_EVERY.as_secs());

    // CPU: history of the average over all cores.
    let cores = app.cpu_percent.len().max(1) as f64;
    let cpu_now = app.cpu_percent.iter().sum::<f64>() / cores;
    let cpu_data = last(&app.cpu_history, cpu_area.width.saturating_sub(2));
    frame.render_widget(
        Sparkline::default()
            .block(Block::default().borders(Borders::ALL).title(format!(
                " CPU {cpu_now:.1}% · last {window} · 100% = every core busy "
            )))
            .data(&cpu_data)
            .max(100)
            .style(tint(level_color(cpu_now))),
        cpu_area,
    );

    // Each core as a bar; pressure (how long programs waited) in the title.
    let labels: Vec<String> = (1..=app.cpu_percent.len()).map(|c| c.to_string()).collect();
    let bars: Vec<(&str, u64)> = labels
        .iter()
        .zip(&app.cpu_percent)
        .map(|(l, p)| (l.as_str(), p.round() as u64))
        .collect();
    let pressure = match (sys.pressure_cpu, sys.pressure_memory) {
        (Some(c), Some(m)) => format!(" · waited for CPU {c:.1}% · for memory {m:.1}% (last 10 s)"),
        _ => String::new(),
    };
    frame.render_widget(
        BarChart::default()
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!(" Each core (%){pressure} ")),
            )
            .data(bars.as_slice())
            .bar_width(3)
            .bar_gap(1)
            .max(100)
            .bar_style(tint(Color::Cyan)),
        cores_area,
    );

    // Memory: history graph + composition (in use / cache / free).
    let [mem_graph, mem_split] =
        Layout::vertical([Constraint::Min(3), Constraint::Length(4)]).areas(mem_area);
    let total = sys.mem_total_kb.max(1);
    let used = sys.mem_used_kb();
    let mem_now = mem_percent(used, total);
    let mem_data = last(&app.mem_history, mem_graph.width.saturating_sub(2));
    frame.render_widget(
        Sparkline::default()
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!(" Memory {mem_now:.0}% in use · last {window} ")),
            )
            .data(&mem_data)
            .max(100)
            .style(tint(level_color(mem_now))),
        mem_graph,
    );
    let width = mem_split.width.saturating_sub(2) as usize;
    let cached = sys.mem_cached_kb.min(total.saturating_sub(used));
    let used_w = (used as f64 / total as f64 * width as f64).round() as usize;
    let cached_w = (cached as f64 / total as f64 * width as f64).round() as usize;
    let free_w = width.saturating_sub(used_w + cached_w);
    let composition = Line::from(vec![
        Span::styled("█".repeat(used_w), tint(Color::Yellow)),
        Span::styled("▓".repeat(cached_w), tint(Color::Cyan)),
        Span::raw("░".repeat(free_w)),
    ]);
    let legend = Line::from(format!(
        "█ in use {}  ▓ cache {} (given back when needed)  ░ free {}  · swap {} / {}",
        human_kb(used),
        human_kb(cached),
        human_kb(total.saturating_sub(used + cached)),
        human_kb(sys.swap_used_kb()),
        human_kb(sys.swap_total_kb)
    ));
    frame.render_widget(
        Paragraph::new(vec![composition, legend]).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Memory composition "),
        ),
        mem_split,
    );

    // Network: received and sent, side by side.
    let [rx_area, tx_area] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
            .areas(net_area);
    let rx = last(&app.rx_history, rx_area.width.saturating_sub(2));
    let tx = last(&app.tx_history, tx_area.width.saturating_sub(2));
    frame.render_widget(
        Sparkline::default()
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!(" ↓ Received {} ", human_rate(app.net_rate.0))),
            )
            .data(&rx)
            .style(tint(Color::Green)),
        rx_area,
    );
    frame.render_widget(
        Sparkline::default()
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!(" ↑ Sent {} ", human_rate(app.net_rate.1))),
            )
            .data(&tx)
            .style(tint(Color::Magenta)),
        tx_area,
    );
}

/// Tab 4: the alerts; Enter jumps to the process concerned.
fn draw_alerts(frame: &mut Frame, app: &mut App, area: Rect) {
    if app.alerts.is_empty() {
        let calm = Paragraph::new(
            " ✓ No alerts: memory, CPU and memory pressure, long-running busy processes and zombies all look normal.",
        )
        .wrap(Wrap { trim: true })
        .block(Block::default().borders(Borders::ALL).title(" Alerts "));
        frame.render_widget(calm, area);
        return;
    }
    let header = Row::new(["LEVEL", "MESSAGE", "ACTION"])
        .style(Style::new().add_modifier(Modifier::BOLD | Modifier::REVERSED));
    let rows: Vec<Row> = app
        .alerts
        .iter()
        .map(|a| {
            let (level, style) = match a.level {
                Level::Critical => ("‼ critical", tint(Color::Red).add_modifier(Modifier::BOLD)),
                Level::Warning => ("⚠ warning", tint(Color::Yellow)),
            };
            let action = if a.pid.is_some() { "Enter: show" } else { "" };
            Row::new(vec![
                Cell::from(level).style(style),
                Cell::from(a.text.clone()),
                Cell::from(action),
            ])
        })
        .collect();
    let widths = [
        Constraint::Length(11),
        Constraint::Min(30),
        Constraint::Length(12),
    ];
    let title = format!(" Alerts · {} · Enter shows the process ", app.alerts.len());
    let table = Table::new(rows, widths)
        .header(header)
        .block(Block::default().borders(Borders::ALL).title(title))
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD))
        .highlight_symbol("▶ ");
    frame.render_stateful_widget(table, area, &mut app.alert_table);
}

// ---- Small helpers for the views ----

/// What limits the list: "group \"sh\" · filter \"x\"", or "" when everything is shown.
fn shown_label(app: &App) -> String {
    let mut parts = Vec::new();
    if let Some(g) = &app.group {
        parts.push(format!("group \"{g}\""));
    }
    if !app.filter.is_empty() {
        parts.push(format!("filter \"{}\"", app.filter));
    }
    parts.join(" · ")
}

/// The newest points that fit the width (a Sparkline draws from the left).
fn last(history: &VecDeque<u64>, width: u16) -> Vec<u64> {
    let skip = history.len().saturating_sub(width as usize);
    history.iter().skip(skip).copied().collect()
}

fn human_rate(bytes_per_sec: u64) -> String {
    let b = bytes_per_sec as f64;
    if b >= 1024.0 * 1024.0 {
        format!("{:.1} MB/s", b / 1024.0 / 1024.0)
    } else if b >= 1024.0 {
        format!("{:.1} KB/s", b / 1024.0)
    } else {
        format!("{b:.0} B/s")
    }
}

fn short_secs(s: u64) -> String {
    if s >= 60 {
        format!("{} min", s / 60)
    } else {
        format!("{s} s")
    }
}

// ---- Process table colours (skip these three if you already added them) ----

/// A state's colour. Sleeping stays plain: it's the normal state, so the others stand out.
fn state_style(state: ProcState) -> Style {
    match state {
        ProcState::Running => tint(Color::Green),
        ProcState::DiskSleep => tint(Color::Magenta),
        ProcState::Stopped | ProcState::TracingStop => tint(Color::Yellow),
        ProcState::Zombie | ProcState::Dead => tint(Color::Red),
        _ => Style::new(),
    }
}

/// CPU % / MEM % cells: plain when low, yellow above 50 %, bold red above 80 %.
fn heat(percent: f64) -> Style {
    if percent > 80.0 {
        tint(Color::Red).add_modifier(Modifier::BOLD)
    } else if percent > 50.0 {
        tint(Color::Yellow)
    } else {
        Style::new()
    }
}

/// The sort column's name, for the table title.
fn sort_label(by: SortBy) -> &'static str {
    match by {
        SortBy::Cpu => "CPU%",
        SortBy::Mem => "MEM%",
        SortBy::Time => "CPU time",
        SortBy::Pid => "PID",
        SortBy::Name => "name",
    }
}

#[cfg(test)]
mod tests;
