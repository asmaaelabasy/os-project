// The data our LPM knows about one process.

// Every state Linux can report for a process (see `man 5 proc`, field 3 of stat).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ProcState {
    Running,     // R: running, or ready to run
    Sleeping,    // S: waiting for something (normal)
    DiskSleep,   // D: waiting for disk/device, can't be interrupted
    Stopped,     // T: paused by a signal
    TracingStop, // t: paused by a debugger
    Zombie,      // Z: finished, parent hasn't collected it
    Dead,        // X: being removed (rarely seen)
    Idle,        // I: idle kernel thread
    Other(char), // any letter we don't know yet
}

impl ProcState {
    // Turns the letter from /proc into a ProcState.
    pub fn from_letter(c: char) -> Self {
        match c {
            'R' => Self::Running,
            'S' => Self::Sleeping,
            'D' => Self::DiskSleep,
            'T' => Self::Stopped,
            't' => Self::TracingStop,
            'Z' => Self::Zombie,
            'X' | 'x' => Self::Dead,
            'I' => Self::Idle,
            other => Self::Other(other),
        }
    }

    // The short word shown in the table.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Sleeping => "sleeping",
            Self::DiskSleep => "disk-wait",
            Self::Stopped => "stopped",
            Self::TracingStop => "traced",
            Self::Zombie => "zombie",
            Self::Dead => "dead",
            Self::Idle => "idle",
            Self::Other(_) => "other",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Process {
    pub pid: i32,
    pub ppid: i32,
    pub uid: u32, //owner's user number
    pub state: ProcState,
    pub name: String,
    pub rss_kb: u64,
    pub cpu_ticks: u64,   // utime + stime: total CPU time so far (fields 14 + 15)
    pub start_time: u64,  // when it started, in ticks after boot (field 22)
    pub cpu_percent: f64, // calculated from two snapshots; 0 until then
    pub priority: i64,    // stat field 18 (20 = normal)
    pub nice: i64,        // stat field 19 (−20 … 19)
    pub command: String,  // full command line, or [name] for kernel threads/zombies
}

#[cfg(test)]
mod tests;
