// System-wide information for the header: memory, load average, uptime.
// Read once per refresh (not per process).
use std::fs;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct CpuTimes {
    pub busy: u64,
    pub total: u64,
}

#[derive(Debug, Default, Clone, PartialEq)] // without copy as a list (Vec) can't be copied implicitly.

pub struct SystemInfo {
    pub mem_total_kb: u64,
    pub mem_available_kb: u64,
    pub swap_total_kb: u64, //
    pub swap_free_kb: u64,  //
    pub load: [f64; 3],
    pub uptime_secs: f64,
    pub cpus: Vec<CpuTimes>,          // : one entry per core, in order
    pub mem_cached_kb: u64,           // Cached + Buffers (given back when programs need memory)
    pub net_rx_bytes: u64,            // bytes received, all interfaces except "lo"
    pub net_tx_bytes: u64,            // bytes sent
    pub pressure_cpu: Option<f64>,    // % of the last 10 s that programs waited for a CPU
    pub pressure_memory: Option<f64>, // … waited for memory
}

impl SystemInfo {
    /// Used memory, the way htop and free count it: total − available.
    pub fn mem_used_kb(&self) -> u64 {
        self.mem_total_kb.saturating_sub(self.mem_available_kb)
    }
    pub fn swap_used_kb(&self) -> u64 {
        self.swap_total_kb.saturating_sub(self.swap_free_kb)
    }
}

/// Reads the three system files. A value that can't be read stays 0
/// (the header still shows everything else).
pub fn load() -> SystemInfo {
    let mut info = SystemInfo::default();
    if let Ok(text) = fs::read_to_string("/proc/meminfo") {
        info.mem_cached_kb =
            meminfo_kb(&text, "Cached:").unwrap_or(0) + meminfo_kb(&text, "Buffers:").unwrap_or(0);
        info.mem_total_kb = meminfo_kb(&text, "MemTotal:").unwrap_or(0);
        info.mem_available_kb = meminfo_kb(&text, "MemAvailable:").unwrap_or(0);
        info.swap_total_kb = meminfo_kb(&text, "SwapTotal:").unwrap_or(0);
        info.swap_free_kb = meminfo_kb(&text, "SwapFree:").unwrap_or(0);
    }
    if let Ok(text) = fs::read_to_string("/proc/loadavg") {
        info.load = parse_loadavg(&text).unwrap_or([0.0; 3]);
    }
    if let Ok(text) = fs::read_to_string("/proc/uptime") {
        info.uptime_secs = parse_uptime(&text).unwrap_or(0.0);
    }
    if let Ok(text) = fs::read_to_string("/proc/stat") {
        info.cpus = parse_cpu_lines(&text);
    }
    if let Ok(text) = fs::read_to_string("/proc/net/dev") {
        (info.net_rx_bytes, info.net_tx_bytes) = parse_net_dev(&text);
    }
    info.pressure_cpu = fs::read_to_string("/proc/pressure/cpu")
        .ok()
        .and_then(|t| parse_pressure(&t));
    info.pressure_memory = fs::read_to_string("/proc/pressure/memory")
        .ok()
        .and_then(|t| parse_pressure(&t));
    info
}

// "MemTotal:       16303732 kB" → 16303732
fn meminfo_kb(text: &str, key: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.starts_with(key))?;
    line.strip_prefix(key)?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

// "0.12 0.08 0.05 1/312 4567" → [0.12, 0.08, 0.05]
fn parse_loadavg(text: &str) -> Option<[f64; 3]> {
    let mut parts = text.split_whitespace();
    Some([
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ])
}

// "11523.45 90210.11" → 11523.45 (seconds since boot; the 2nd number is idle time)
fn parse_uptime(text: &str) -> Option<f64> {
    text.split_whitespace().next()?.parse().ok()
}
// The "cpu0", "cpu1", … lines of /proc/stat (not the combined "cpu " line).
// Fields: user nice system idle iowait irq softirq steal (guest values are already inside user).
fn parse_cpu_lines(text: &str) -> Vec<CpuTimes> {
    text.lines()
        .filter(|line| line.starts_with("cpu") && !line.starts_with("cpu "))
        .filter_map(|line| {
            let values: Vec<u64> = line
                .split_whitespace()
                .skip(1)
                .take(8)
                .filter_map(|v| v.parse().ok())
                .collect();
            if values.len() < 5 {
                return None;
            }
            let total: u64 = values.iter().sum();
            let idle = values[3] + values[4]; // idle + iowait
            Some(CpuTimes {
                busy: total.saturating_sub(idle),
                total,
            })
        })
        .collect()
}

/// Per-core CPU % between two readings: Δbusy ÷ Δtotal × 100.
pub fn cpu_usage(before: &SystemInfo, after: &SystemInfo) -> Vec<f64> {
    before
        .cpus
        .iter()
        .zip(&after.cpus)
        .map(|(b, a)| {
            let total = a.total.saturating_sub(b.total);
            if total == 0 {
                0.0
            } else {
                a.busy.saturating_sub(b.busy) as f64 / total as f64 * 100.0
            }
        })
        .collect()
}
/// A part of a total, as a percentage (0 if the total is unknown).
pub fn percent(part: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        part as f64 / total as f64 * 100.0
    }
}

// /proc/net/dev: 2 header lines, then "  eth0: <8 receive numbers> <8 transmit numbers>".
// Bytes received = 1st number, bytes sent = 9th. "lo" (traffic inside this machine) is skipped.
fn parse_net_dev(text: &str) -> (u64, u64) {
    let (mut rx, mut tx) = (0, 0);
    for line in text.lines().skip(2) {
        let Some((name, data)) = line.split_once(':') else {
            continue;
        };
        if name.trim() == "lo" {
            continue;
        }
        let n: Vec<u64> = data
            .split_whitespace()
            .filter_map(|v| v.parse().ok())
            .collect();
        if n.len() >= 9 {
            rx += n[0];
            tx += n[8];
        }
    }
    (rx, tx)
}

// "some avg10=1.23 avg60=0.50 avg300=0.10 total=…" → 1.23
fn parse_pressure(text: &str) -> Option<f64> {
    let line = text.lines().find(|l| l.starts_with("some"))?;
    line.split_whitespace()
        .find_map(|w| w.strip_prefix("avg10="))?
        .parse()
        .ok()
}
#[cfg(test)]
mod tests;
