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
    assert_eq!(
        parse_loadavg("0.12 0.08 0.05 1/312 4567\n"),
        Some([0.12, 0.08, 0.05])
    );
    assert_eq!(parse_loadavg("0.12 0.08\n"), None);
}

#[test]
fn uptime_takes_the_first_number() {
    assert_eq!(parse_uptime("11523.45 90210.11\n"), Some(11523.45));
}

#[test]
fn used_memory_is_total_minus_available() {
    let info = SystemInfo {
        mem_total_kb: 1000,
        mem_available_kb: 300,
        ..Default::default()
    };
    assert_eq!(info.mem_used_kb(), 700);
}
#[test]
fn per_core_lines_are_parsed_and_the_total_line_is_skipped() {
    let text = "cpu  10 0 10 80 0 0 0 0 0 0\ncpu0 5 0 5 40 0 0 0 0 0 0\ncpu1 5 0 5 40 0 0 0 0 0 0\nintr 123\n";
    let cpus = parse_cpu_lines(text);
    assert_eq!(cpus.len(), 2);
    assert_eq!(
        cpus[0],
        CpuTimes {
            busy: 10,
            total: 50
        }
    );
}

#[test]
fn cpu_usage_compares_two_readings() {
    let before = SystemInfo {
        cpus: vec![CpuTimes {
            busy: 100,
            total: 1000,
        }],
        ..Default::default()
    };
    let after = SystemInfo {
        cpus: vec![CpuTimes {
            busy: 150,
            total: 1100,
        }],
        ..Default::default()
    };
    assert_eq!(cpu_usage(&before, &after), vec![50.0]); // 50 busy of 100 ticks
}

#[test]
fn swap_used_is_total_minus_free() {
    let info = SystemInfo {
        swap_total_kb: 2000,
        swap_free_kb: 500,
        ..Default::default()
    };
    assert_eq!(info.swap_used_kb(), 1500);
}
#[test]
fn network_bytes_skip_loopback() {
    let text = "Inter-|   Receive\n face |bytes packets\n    lo: 500 5 0 0 0 0 0 0 500 5 0 0 0 0 0 0\n  eth0: 1000 10 0 0 0 0 0 0 300 3 0 0 0 0 0 0\n";
    assert_eq!(parse_net_dev(text), (1000, 300));
}

#[test]
fn pressure_reads_avg10() {
    let text = "some avg10=12.50 avg60=3.00 avg300=1.00 total=123\nfull avg10=1.00 avg60=0 avg300=0 total=1\n";
    assert_eq!(parse_pressure(text), Some(12.5));
}
