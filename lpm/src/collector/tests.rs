// Unit tests for collector.rs.
// As a child module, they can use the collector's private functions through `super`.
use super::*;

#[test]
fn name_with_brackets_and_cpu_fields_are_parsed() {
    let stat = "4321 (my (weird) app) S 1 4321 4321 0 -1 4194560 100 0 0 0 7 3 0 0 20 0 1 0 5000 1000000 250";
    let f = parse_stat(stat).expect("should parse");
    assert_eq!(f.name, "my (weird) app");
    assert_eq!(f.ppid, 1);
    assert_eq!(f.state, ProcState::Sleeping);
    assert_eq!(f.cpu_ticks, 10); // 7 + 3
    assert_eq!(f.start_time, 5000);
    assert_eq!(f.priority, 20);
    assert_eq!(f.nice, 0);
    assert_eq!(f.flags, 4194560); // field 9 of the sample line
}

#[test]
fn truncated_stat_is_rejected() {
    assert!(parse_stat("1 (bash) S 0").is_none());
}

#[test]
fn field_below_three_is_none() {
    let rest = vec!["S", "1"];
    assert_eq!(field(&rest, 1), None);
}

#[test]
fn vmrss_is_found() {
    let status = "Name:\tsleep\nVmRSS:\t    8092 kB\nThreads:\t1\n";
    assert_eq!(vmrss_field(status).map(str::trim), Some("8092 kB"));
}

#[test]
fn vmrss_is_missing_for_a_zombie() {
    let status = "Name:\tpython3\nState:\tZ (zombie)\n";
    assert_eq!(vmrss_field(status), None);
}
#[test]
fn command_line_joins_arguments() {
    assert_eq!(command_line("sleep\0100000\0", "sleep"), "sleep 100000");
}

#[test]
fn empty_command_line_shows_name_in_brackets() {
    assert_eq!(command_line("", "python3"), "[python3]");
}

#[test]
fn still_running_checks_pid_and_start_time() {
    let me = std::process::id() as i32;
    let stat = std::fs::read_to_string(format!("/proc/{me}/stat")).unwrap();
    let start = parse_stat(&stat).unwrap().start_time;
    assert!(still_running(me, start));          // this exact process: alive
    assert!(!still_running(me, start + 1));     // same PID, different start time: a different process
    assert!(!still_running(999_999_999, 0));    // no such PID
}