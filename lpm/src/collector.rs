// collect process infromation from /proc
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io;
use std::time::Instant;

use crate::process::{ProcState, Process};

// Error number 3, "No such process": the process ended after its file was
//Rust has no named ErrorKind for it.
const ESRCH: i32 = 3;
// Field positions in /proc/<pid>/stat, numbered from 1 as in `man 5 proc`.
const FIELD_STATE: usize = 3;
const FIELD_PPID: usize = 4;
const FIELD_UTIME: usize = 14; // NEW: CPU time running its own code (ticks)
const FIELD_STIME: usize = 15; // NEW: CPU time the kernel spent for it (ticks)
const FIELD_STARTTIME: usize = 22; // NEW: when it started, in ticks after boot
const FIELD_PRIORITY: usize = 18;
const FIELD_NICE: usize = 19;
const FIELD_FLAGS: usize = 9; // kernel flags (bit PF_KTHREAD marks kernel threads)
// Everything one scan of /proc found.
pub struct Snapshot {
    pub processes: Vec<Process>, // sorted by PID
    pub problems: Vec<Problem>,  // unexpected failures only
    pub vanished: usize,         // processes that ended mid-scan: normal, only counted
    pub taken_at: Instant,       // NEW: when the scan started (needed for CPU %)
}

// Something unexpected that stopped us reading a process.
// The collector never prints these; the interface decides how to show them.
#[derive(Debug)]
pub enum Problem {
    Unreadable {
        pid: i32,
        file: &'static str,
        error: io::Error,
    }, // e.g. permission denied
    BadFormat {
        pid: i32,
        file: &'static str,
    }, // our parser didn't understand it
    ListEntry {
        error: io::Error,
    }, // an entry of /proc itself failed
}

// The human-readable message, so the interface can just print "{problem}".
// The human-readable message, so the interface can just print "{problem}".
impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Problem::Unreadable { pid, file, error } => {
                write!(f, "PID {pid}: cannot read /proc/{pid}/{file}: {error}")
            }
            Problem::BadFormat { pid, file } => {
                write!(f, "PID {pid}: unexpected format in /proc/{pid}/{file}")
            }
            Problem::ListEntry { error } => write!(f, "cannot read an entry of /proc: {error}"),
        }
    }
}

// Why reading one process did not give a Process. Only the collector uses it.
enum ReadError {
    Gone,             // the process ended while we read it: normal, count it
    Problem(Problem), // something unexpected: report it
}

// Returns every running process sorted by PID, plus any problems met on the way.
// Err only when /proc itself cannot be opened.
pub fn load() -> io::Result<Snapshot> {
    let taken_at = Instant::now(); //note time of this reading
    let mut processes = Vec::new();
    let mut problems = Vec::new();
    let mut vanished = 0;

    for entry in fs::read_dir("/proc")? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                problems.push(Problem::ListEntry { error });
                continue;
            }
        };
        let folder: std::ffi::OsString = entry.file_name();
        let Some(pid) = folder.to_str().and_then(|s| s.parse::<i32>().ok()) else {
            continue;
        };
        match read_process(pid) {
            Ok(p) => processes.push(p),
            Err(ReadError::Gone) => vanished += 1,
            Err(ReadError::Problem(problem)) => problems.push(problem),
        }
    }

    processes.sort_by_key(|p| p.pid);
    Ok(Snapshot {
        processes,
        problems,
        vanished,
        taken_at,
    })
}

// Fills cpu_percent in `current` by comparing it with `previous`.
// Processes are matched by (PID, start time), so a reused PID is never mixed up.
pub fn calculate_cpu(previous: &Snapshot, current: &mut Snapshot) {
    let elapsed = current
        .taken_at
        .duration_since(previous.taken_at)
        .as_secs_f64();
    if elapsed <= 0.0 {
        return;
    }
    let ticks_per_sec = ticks_per_second();

    let before: HashMap<(i32, u64), u64> = previous
        .processes
        .iter()
        .map(|p| ((p.pid, p.start_time), p.cpu_ticks))
        .collect();

    for p in &mut current.processes {
        if let Some(old_ticks) = before.get(&(p.pid, p.start_time)) {
            let used_secs = p.cpu_ticks.saturating_sub(*old_ticks) as f64 / ticks_per_sec;
            p.cpu_percent = used_secs / elapsed * 100.0;
        }
    }
}

pub fn ticks_per_second() -> f64 {
    // sysconf is a C function from the system library; `unsafe` because Rust can't check C code.
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if ticks > 0 { ticks as f64 } else { 100.0 }
}

// the values we take from one stat line.
struct StatFields {
    name: String,
    state: ProcState,
    ppid: i32,
    cpu_ticks: u64, // utime + stime
    start_time: u64,
    priority: i64,
    nice: i64,
    flags: u64,
}

// Reads /proc/<pid>/stat (name, state, parent) and /proc/<pid>/status (memory).
fn read_process(pid: i32) -> Result<Process, ReadError> {
    let stat = read_file(pid, "stat")?;
    let status = read_file(pid, "status")?;
    let cmdline = read_file(pid, "cmdline")?;

    let fields = parse_stat(&stat).ok_or_else(|| bad_format(pid, "stat"))?;

    let rss_kb = match vmrss_field(&status) {
        None => 0, // no VmRSS line: zombie or kernel thread, it has no memory
        Some(value) => value
            .split_whitespace()
            .next()
            .and_then(|n| n.parse().ok())
            .ok_or_else(|| bad_format(pid, "status"))?,
    };
    // Every process has a Uid line (even zombies), so a missing one is unexpected.
    let uid = effective_uid(&status).ok_or_else(|| bad_format(pid, "status"))?;
    let command = command_line(&cmdline, &fields.name);
    Ok(Process {
        pid,
        ppid: fields.ppid,
        uid,
        state: fields.state,
        name: fields.name,
        rss_kb,
        cpu_ticks: fields.cpu_ticks,   // NEW
        start_time: fields.start_time, // NEW
        cpu_percent: 0.0,
        priority: fields.priority,
        nice: fields.nice,
        command, // NEW: filled later by calculate_cpu
    })
}
// Reads one file of a process and sorts the failure into "gone" or "problem".
fn read_file(pid: i32, file: &'static str) -> Result<String, ReadError> {
    match fs::read(format!("/proc/{pid}/{file}")) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        // gone before open (NotFound) or after open, before read (ESRCH)
        Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(ESRCH) => {
            Err(ReadError::Gone)
        }
        Err(error) => Err(ReadError::Problem(Problem::Unreadable { pid, file, error })),
    }
}

// cmdline holds the program and its arguments separated by invisible NUL characters ('\0').
// Kernel threads and zombies have an empty one: show [name] instead, like ps.
fn command_line(raw: &str, name: &str) -> String {
    let parts: Vec<&str> = raw.split('\0').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        format!("[{name}]")
    } else {
        parts.join(" ")
    }
}
fn bad_format(pid: i32, file: &'static str) -> ReadError {
    ReadError::Problem(Problem::BadFormat { pid, file })
}

// Splits a stat line into the fields we use. None if the text is not as expected.
fn parse_stat(text: &str) -> Option<StatFields> {
    let open = text.find('(')?;
    let close = text.rfind(')')?; // LAST ')': names can contain ')'
    let name = text.get(open + 1..close)?.to_string();
    let rest: Vec<&str> = text.get(close + 2..)?.split_whitespace().collect();

    let state = ProcState::from_letter(field(&rest, FIELD_STATE)?.chars().next()?);
    let ppid = field(&rest, FIELD_PPID)?.parse().ok()?;
    let utime: u64 = field(&rest, FIELD_UTIME)?.parse().ok()?; // NEW
    let stime: u64 = field(&rest, FIELD_STIME)?.parse().ok()?; // NEW
    let start_time = field(&rest, FIELD_STARTTIME)?.parse().ok()?; // NEW
    let priority = field(&rest, FIELD_PRIORITY)?.parse().ok()?;
    let nice = field(&rest, FIELD_NICE)?.parse().ok()?;
    let flags: u64 = field(&rest, FIELD_FLAGS)?.parse().ok()?;
    Some(StatFields {
        name,
        state,
        ppid,
        cpu_ticks: utime + stime,
        start_time,
        priority,
        nice,
        flags,
    })
}

// `rest` starts at field 3, so field N is rest[N - 3]. Fields 1–2 aren't in `rest` → None.
fn field<'a>(rest: &[&'a str], n: usize) -> Option<&'a str> {
    rest.get(n.checked_sub(3)?).copied()
}

fn effective_uid(status: &str) -> Option<u32> {
    let line = status.lines().find(|l| l.starts_with("Uid:"))?;
    line.split_whitespace().nth(2)?.parse().ok()
}

// The text after "VmRSS:" in a status file, e.g. "    8092 kB". None if the line is missing.
fn vmrss_field(status: &str) -> Option<&str> {
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("VmRSS:") {
            return Some(value);
        }
    }
    None
}

/// Is this exact process (PID + start time) still alive?
/// A zombie counts as ended: it has finished, only its parent's bookkeeping remains.
pub fn still_running(pid: i32, start_time: u64) -> bool {
    match read_file(pid, "stat") {
        Ok(text) => match parse_stat(&text) {
            Some(f) => f.start_time == start_time && f.state != ProcState::Zombie,
            None => false,
        },
        Err(_) => false, // gone (or unreadable): treat as not running
    }
}
/// A fresh look at one process, taken right before acting on it.
pub struct Fresh {
    pub state: ProcState,
    pub ppid: i32,
    pub start_time: u64,
    pub flags: u64,
}

/// Re-reads /proc/<pid>/stat now. None if the process is gone or unreadable.
pub fn fresh(pid: i32) -> Option<Fresh> {
    let text = read_file(pid, "stat").ok()?;
    let f = parse_stat(&text)?;
    Some(Fresh {
        state: f.state,
        ppid: f.ppid,
        start_time: f.start_time,
        flags: f.flags,
    })
}

#[cfg(test)]
mod tests;
