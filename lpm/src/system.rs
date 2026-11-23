// System-wide information for the header: memory, load average, uptime.
// Read once per refresh (not per process).
use std::fs;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct SystemInfo {
    pub mem_total_kb: u64,
    pub mem_available_kb: u64,
    pub load: [f64; 3], // average number of runnable tasks over 1, 5 and 15 minutes
    pub uptime_secs: f64,
}

impl SystemInfo {
    /// Used memory, the way htop and free count it: total − available.
    pub fn mem_used_kb(&self) -> u64 {
        self.mem_total_kb.saturating_sub(self.mem_available_kb)
    }
}

/// Reads the three system files. A value that can't be read stays 0
/// (the header still shows everything else).
pub fn load() -> SystemInfo {
    let mut info = SystemInfo::default();
    if let Ok(text) = fs::read_to_string("/proc/meminfo") {
        info.mem_total_kb = meminfo_kb(&text, "MemTotal:").unwrap_or(0);
        info.mem_available_kb = meminfo_kb(&text, "MemAvailable:").unwrap_or(0);
    }
    if let Ok(text) = fs::read_to_string("/proc/loadavg") {
        info.load = parse_loadavg(&text).unwrap_or([0.0; 3]);
    }
    if let Ok(text) = fs::read_to_string("/proc/uptime") {
        info.uptime_secs = parse_uptime(&text).unwrap_or(0.0);
    }
    info
}

// "MemTotal:       16303732 kB" → 16303732
fn meminfo_kb(text: &str, key: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.starts_with(key))?;
    line.strip_prefix(key)?.split_whitespace().next()?.parse().ok()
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

#[cfg(test)]
mod tests;