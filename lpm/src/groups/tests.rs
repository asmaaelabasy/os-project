use super::*;
use crate::process::ProcState;

fn proc(name: &str, cpu: f64, rss_kb: u64) -> Process {
    Process {
        pid: 1,
        ppid: 0,
        uid: 1000,
        state: ProcState::Sleeping,
        name: name.to_string(),
        rss_kb,
        cpu_ticks: 0,
        start_time: 0,
        cpu_percent: cpu,
        priority: 20,
        nice: 0,
        command: name.to_string(),
    }
}

#[test]
fn processes_are_summed_per_program_busiest_first() {
    let procs = vec![
        proc("python3", 1.0, 100),
        proc("yes", 99.0, 10),
        proc("python3", 2.0, 200),
    ];
    let groups = by_name(&procs);
    assert_eq!(groups[0].name, "yes");
    assert_eq!(
        groups[1],
        Group {
            name: "python3".into(),
            count: 2,
            cpu: 3.0,
            rss_kb: 300
        }
    );
}
