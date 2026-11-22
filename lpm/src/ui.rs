// Shows processes to the user (the "Display" layer).
use crate::collector::Snapshot;

// Prints the process list as a table, then any problems the collector met.
pub fn print_table(snapshot: &Snapshot) {
    let processes = &snapshot.processes;
    println!("{:>7} {:>7} {:<9} {:>9}  {}", "PID", "PPID", "STATE", "RSS(KB)", "NAME");
    for p in processes {
        println!("{:>7} {:>7} {:<9} {:>9}  {}", p.pid, p.ppid, p.state.word(), p.rss_kb, p.name);
    }
    println!("{} processes", processes.len());
    for problem in &snapshot.problems {
        println!("warning: {problem}");
    }
}