// Shows processes to the user (the "Display" layer).
use crate::collector::{self, Snapshot};
use crate::process::Process;
use crate::users::Users;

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