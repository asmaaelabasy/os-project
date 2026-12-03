use super::*;

fn proc(pid: i32, ppid: i32, name: &str, state: ProcState, cpu: f64) -> Process {
    Process {
        pid,
        ppid,
        uid: 1000,
        state,
        name: name.to_string(),
        rss_kb: 0,
        cpu_ticks: 0,
        start_time: 7,
        cpu_percent: cpu,
        priority: 20,
        nice: 0,
        command: name.to_string(),
    }
}

fn sys(total: u64, available: u64) -> SystemInfo {
    SystemInfo {
        mem_total_kb: total,
        mem_available_kb: available,
        ..Default::default()
    }
}

#[test]
fn low_memory_is_critical_and_listed_first() {
    let procs = vec![
        proc(5, 4, "x", ProcState::Zombie, 0.0),
        proc(4, 1, "parent", ProcState::Sleeping, 0.0),
    ];
    let alerts = check(&procs, &sys(1000, 50), &HashMap::new(), Instant::now());
    assert_eq!(alerts[0].level, Level::Critical); // 5 % available
    assert!(alerts[1].text.contains("zombie"));
    assert_eq!(alerts[1].pid, Some(4)); // points at the PARENT
}

#[test]
fn a_process_busy_for_a_minute_is_reported() {
    let now = Instant::now();
    let procs = vec![proc(4461, 1, "yes", ProcState::Running, 99.0)];
    let mut busy = HashMap::new();
    busy.insert((4461, 7), now.checked_sub(Duration::from_secs(61)).unwrap());
    let alerts = check(&procs, &sys(1000, 900), &busy, now);
    assert!(alerts[0].text.contains("yes (4461)"));
    assert_eq!(alerts[0].pid, Some(4461));
}

#[test]
fn a_calm_system_has_no_alerts() {
    let procs = vec![proc(1, 0, "x", ProcState::Sleeping, 1.0)];
    assert!(check(&procs, &sys(1000, 900), &HashMap::new(), Instant::now()).is_empty());
}
