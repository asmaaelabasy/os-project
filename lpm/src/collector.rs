// collect process infromation from /proc
use std::fmt;
use std::fs;
use std::io;


use crate::process::{ProcState, Process};

// Error number 3, "No such process": the process ended after its file was
// opened but before it was read. Rust has no named ErrorKind for it.
const ESRCH: i32 = 3;

// Everything one scan of /proc found.
pub struct Snapshot {
    pub processes: Vec<Process>, // sorted by PID
    pub problems: Vec<Problem>,  // unexpected failures only; vanished processes are not problems
}

// Something unexpected that stopped us reading a process.
// The collector never prints these; the interface decides how to show them.
#[derive(Debug)]
pub enum Problem {
    Unreadable { pid: i32, file: &'static str, error: io::Error }, // e.g. permission denied
    BadFormat { pid: i32, file: &'static str },                    // our parser didn't understand it
    ListEntry { error: io::Error },                                // an entry of /proc itself failed
}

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
    Gone,             // the process ended while we read it: normal, skip silently
    Problem(Problem), // something unexpected: report it
}

// Returns every running process sorted by PID, plus any problems met on the way.
// Err only when /proc itself cannot be opened.
pub fn load() -> io::Result<Snapshot> {
    let mut processes = Vec::new();
    let mut problems = Vec::new();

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
            Err(ReadError::Gone) => {}
            Err(ReadError::Problem(problem)) => problems.push(problem),
        }
    }

    processes.sort_by_key(|p| p.pid);
    Ok(Snapshot { processes, problems })
}

// Reads /proc/<pid>/stat (name, state, parent) and /proc/<pid>/status (memory).
fn read_process(pid: i32) -> Result<Process, ReadError> {
    let stat = read_file(pid, "stat")?;
    let status = read_file(pid, "status")?;

    let (name, state, ppid) = parse_stat(&stat).ok_or_else(|| bad_format(pid, "stat"))?;

    let rss_kb = match vmrss_field(&status) {
        None => 0, // no VmRSS line: zombie or kernel thread, it has no memory
        Some(value) => value
            .split_whitespace()
            .next()
            .and_then(|n| n.parse().ok())
            .ok_or_else(|| bad_format(pid, "status"))?,
    };

    Ok(Process { pid, ppid, state, name, rss_kb })
}

// Reads one file of a process and sorts the failure into "gone" or "problem".
fn read_file(pid: i32, file: &'static str) -> Result<String, ReadError> {
    match fs::read_to_string(format!("/proc/{pid}/{file}")) {
        Ok(text) => Ok(text),
        // gone before open (NotFound) or after open, before read (ESRCH)
        Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(ESRCH) => {
            Err(ReadError::Gone)
        }
        Err(error) => Err(ReadError::Problem(Problem::Unreadable { pid, file, error })),
    }
}

fn bad_format(pid: i32, file: &'static str) -> ReadError {
    ReadError::Problem(Problem::BadFormat { pid, file })
}

// Splits a stat line into name, state and parent. None if the text is not as expected.
fn parse_stat(text: &str) -> Option<(String, ProcState, i32)> {
    let open = text.find('(')?;
    let close = text.rfind(')')?; // LAST ')': names can contain ')'
    let name = text.get(open + 1..close)?.to_string();
    let rest: Vec<&str> = text.get(close + 2..)?.split_whitespace().collect();
    let state = ProcState::from_letter(rest.first()?.chars().next()?);
    let ppid = rest.get(1)?.parse().ok()?;
    Some((name, state, ppid))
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
