// Alerts: short, plain messages when something deserves attention.
// A pure function of the data, so it can be tested with made-up processes.
use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::process::{ProcState, Process};
use crate::system::{self, SystemInfo};

pub const BUSY_PERCENT: f64 = 90.0; // at or above this CPU %, a process counts as "very busy"
const BUSY_FOR: Duration = Duration::from_secs(60); // …for at least this long → alert
const MAX_ALERTS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Level {
    Warning,
    Critical,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub level: Level,
    pub text: String,
    pub pid: Option<i32>, // the process to act on (None for system-wide alerts)
}

/// `busy_since`: when each (PID, start time) became very busy (kept by the App between refreshes).
pub fn check(
    procs: &[Process],
    sys: &SystemInfo,
    busy_since: &HashMap<(i32, u64), Instant>,
    now: Instant,
) -> Vec<Alert> {
    let mut alerts = Vec::new();
    let warn = |text: String, pid: Option<i32>| Alert {
        level: Level::Warning,
        text,
        pid,
    };

    // 1. Memory almost full.
    if sys.mem_total_kb > 0 {
        let available = system::percent(sys.mem_available_kb, sys.mem_total_kb);
        if available < 10.0 {
            alerts.push(Alert {
                level: Level::Critical,
                text: format!("Memory almost full: only {available:.0}% available"),
                pid: None,
            });
        } else if available < 20.0 {
            alerts.push(warn(
                format!("Memory getting low: {available:.0}% available"),
                None,
            ));
        }
    }

    // 2. Programs waiting for memory or CPU (Linux pressure stall information).
    if let Some(m) = sys.pressure_memory.filter(|&m| m > 10.0) {
        alerts.push(warn(
            format!("Memory pressure: programs waited {m:.0}% of the last 10 s for memory"),
            None,
        ));
    }
    if let Some(c) = sys.pressure_cpu.filter(|&c| c > 50.0) {
        alerts.push(warn(
            format!("CPU pressure: programs waited {c:.0}% of the last 10 s for a CPU"),
            None,
        ));
    }

    // 3. A process that has been very busy for a long time.
    for p in procs {
        if let Some(since) = busy_since.get(&(p.pid, p.start_time)) {
            let busy = now.saturating_duration_since(*since);
            if busy >= BUSY_FOR {
                alerts.push(warn(
                    format!(
                        "{} ({}) has used ~{:.0}% CPU for {} min",
                        p.name,
                        p.pid,
                        p.cpu_percent,
                        busy.as_secs() / 60
                    ),
                    Some(p.pid),
                ));
            }
        }
    }

    // 4. Zombies, with the parent that should collect them (the process you can act on).
    let zombies: Vec<&Process> = procs
        .iter()
        .filter(|p| p.state == ProcState::Zombie)
        .collect();
    if let Some(first) = zombies.first() {
        let parent = procs
            .iter()
            .find(|p| p.pid == first.ppid)
            .map(|p| p.name.as_str())
            .unwrap_or("?");
        let n = zombies.len();
        alerts.push(warn(
            format!(
                "{n} zombie process{}: parent {parent} ({}) hasn't collected {}",
                if n == 1 { "" } else { "es" },
                first.ppid,
                if n == 1 { "it" } else { "them" }
            ),
            Some(first.ppid),
        ));
    }

    alerts.sort_by_key(|a| a.level != Level::Critical); // critical first (false sorts before true)
    alerts.truncate(MAX_ALERTS);
    alerts
}

#[cfg(test)]
mod tests;
