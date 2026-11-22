// Shows processes to the user (the "Display" layer).
use crate::collector::Snapshot;
use crate::process::Process;
use crate::users::Users;

const USER_WIDTH: usize = 9;

// Prints one scan as a table, busiest first, followed by a summary.
pub fn print_table(snapshot: &Snapshot, users: &Users) {
    let mut rows: Vec<&Process> = snapshot.processes.iter().collect();
    rows.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent));

    println!(
        "{:>7} {:<9} {:>7} {:<12} {:>6} {:>9}  {}",
        "PID", "USER", "PPID", "STATE", "CPU%", "RSS(KB)", "NAME"
    );
    for p in rows {
        println!(
            "{:>7} {:<9} {:>7} {:<12} {:>6.1} {:>9}  {}",
            p.pid,
            fit(&users.name(p.uid), USER_WIDTH),
            p.ppid,
            p.state.word(),
            p.cpu_percent,
            p.rss_kb,
            p.name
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