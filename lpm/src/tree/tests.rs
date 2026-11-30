// Unit tests for tree.rs, with a small made-up process family.
use super::*;
use crate::process::ProcState;

fn proc(pid: i32, ppid: i32, name: &str) -> Process {
    Process {
        pid,
        ppid,
        uid: 1000,
        state: ProcState::Sleeping,
        name: name.to_string(),
        rss_kb: 0,
        cpu_ticks: 0,
        start_time: 0,
        cpu_percent: 0.0,
        priority: 20,
        nice: 0,
        command: name.to_string(),
    }
}

//  systemd(1) ─┬─ bash(10) ─┬─ sleep(11)
//              │            └─ sleep(12)
//              └─ cron(20)
fn family() -> Vec<Process> {
    vec![
        proc(1, 0, "systemd"),
        proc(10, 1, "bash"),
        proc(11, 10, "sleep"),
        proc(12, 10, "sleep"),
        proc(20, 1, "cron"),
    ]
}

#[test]
fn descendants_have_depths_in_tree_order() {
    let procs = family();
    let map = children_map(&procs);
    let pids: Vec<(i32, usize)> = descendants(&procs, &map, 1)
        .iter()
        .map(|&(i, d)| (procs[i].pid, d))
        .collect();
    assert_eq!(pids, vec![(10, 1), (11, 2), (12, 2), (20, 1)]);
}

#[test]
fn full_tree_has_branch_lines() {
    let procs = family();
    let rows: Vec<(i32, String)> = tree_rows(&procs, &|_| true)
        .into_iter()
        .map(|(i, pre)| (procs[i].pid, pre))
        .collect();
    assert_eq!(
        rows,
        vec![
            (1, "".to_string()),
            (10, "├─ ".to_string()),
            (11, "│  ├─ ".to_string()),
            (12, "│  └─ ".to_string()),
            (20, "└─ ".to_string()),
        ]
    );
}

#[test]
fn filter_keeps_the_ancestors_of_a_match() {
    let procs = family();
    let rows: Vec<(i32, String)> = tree_rows(&procs, &|p| p.pid == 12)
        .into_iter()
        .map(|(i, pre)| (procs[i].pid, pre))
        .collect();
    assert_eq!(
        rows,
        vec![
            (1, "".to_string()),
            (10, "└─ ".to_string()),
            (12, "   └─ ".to_string())
        ]
    );
}
