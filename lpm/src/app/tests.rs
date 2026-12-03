// Unit tests for app.rs (filtering and sorting).
use super::*;
use crate::process::ProcState;

// A made-up process with only the fields these tests care about.
fn proc(pid: i32, name: &str, command: &str, cpu: f64) -> Process {
    Process {
        pid,
        ppid: 1,
        uid: 1000,
        state: ProcState::Sleeping,
        name: name.to_string(),
        rss_kb: 0,
        cpu_ticks: 0,
        start_time: 0,
        cpu_percent: cpu,
        priority: 20,
        nice: 0,
        command: command.to_string(),
    }
}

#[test]
fn filter_matches_name_command_or_pid() {
    let web = proc(4516, "python3", "python3 -m http.server 8080", 0.0);
    assert!(matches(&web, "python")); // name
    assert!(matches(&web, "8080")); // command line
    assert!(matches(&web, "4516")); // exact PID
    assert!(!matches(&web, "sleep"));
}

#[test]
fn filter_ignores_case_and_empty_matches_all() {
    let p = proc(1, "Firefox", "firefox", 0.0);
    assert!(matches(&p, "firefox")); // the filter is lower-cased by order_rows
    assert!(matches(&p, ""));
}

#[test]
fn cpu_comparison_is_ascending() {
    let low = proc(1, "a", "a", 1.0);
    let high = proc(2, "b", "b", 99.0);
    assert_eq!(compare(&low, &high, SortBy::Cpu), Ordering::Less);
}

#[test]
fn sort_cycle_returns_to_cpu() {
    let mut by = SortBy::Cpu;
    for _ in 0..5 {
        by = by.next();
    }
    assert_eq!(by, SortBy::Cpu);
}
#[test]
fn refusal_says_restart_as_administrator() {
    let t = Target {
        pid: 207,
        start_time: 1,
        name: "cron".into(),
        owner: "root".into(),
        uid: 0,
        nice: 0,
        paused: false,
    };
    assert_eq!(
        needs_admin(&t),
        " ✗ cron (207) needs administrator rights: restart LPM as administrator"
    );
}

#[test]
fn protected_family_names_every_member() {
    let names = vec!["sshd".to_string(), "bash".to_string()];
    assert_eq!(
        protected_family(&names),
        " ✗ This family contains protected processes (sshd, bash): end them one by one"
    );
}

#[test]
fn group_is_the_exact_program_name() {
    let sh = proc(10, "sh", "sh -c true", 0.0);
    let bash = proc(11, "bash", "-bash", 0.0);
    let ssh = proc(12, "ssh", "ssh host", 0.0);
    assert!(in_group(&sh, Some("sh")));
    assert!(!in_group(&bash, Some("sh"))); // "sh" is inside "bash", but it's another program
    assert!(!in_group(&ssh, Some("sh")));
    assert!(in_group(&bash, None)); // no group: everything is shown
}
