// Unit tests for system.rs, using made-up file contents.
use super::*;

#[test]
fn meminfo_values_are_found() {
    let text = "MemTotal:       16303732 kB\nMemFree:  100 kB\nMemAvailable:   12000000 kB\n";
    assert_eq!(meminfo_kb(text, "MemTotal:"), Some(16303732));
    assert_eq!(meminfo_kb(text, "MemAvailable:"), Some(12000000));
    assert_eq!(meminfo_kb(text, "SwapTotal:"), None);
}

#[test]
fn loadavg_takes_three_numbers() {
    assert_eq!(parse_loadavg("0.12 0.08 0.05 1/312 4567\n"), Some([0.12, 0.08, 0.05]));
    assert_eq!(parse_loadavg("0.12 0.08\n"), None);
}

#[test]
fn uptime_takes_the_first_number() {
    assert_eq!(parse_uptime("11523.45 90210.11\n"), Some(11523.45));
}

#[test]
fn used_memory_is_total_minus_available() {
    let info = SystemInfo { mem_total_kb: 1000, mem_available_kb: 300, ..Default::default() };
    assert_eq!(info.mem_used_kb(), 700);
}