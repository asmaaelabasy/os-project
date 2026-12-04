// Unit tests for safety.rs, using made-up processes.
use std::time::Instant;

use super::*;
use crate::process::Process;

fn target(pid: i32, uid: u32, owner: &str) -> Target {
    Target {
        pid,
        start_time: 100,
        name: "x".to_string(),
        owner: owner.to_string(),
        uid,
        nice: 0,
        paused: false,
    }
}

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

#[test]
fn terminal_shells_are_interactive_but_scripts_are_not() {
    assert!(is_interactive_shell("bash", "-bash"));
    assert!(is_interactive_shell(
        "bash",
        "/bin/bash --init-file /home/u/.vscode-server/x.sh"
    ));
    assert!(!is_interactive_shell(
        "bash",
        "bash -c trap \"\" TERM; sleep 100000"
    ));
    assert!(!is_interactive_shell("sh", "sh /mnt/c/script.sh"));
    assert!(!is_interactive_shell("sleep", "sleep 100000"));
}

#[test]
fn system_service_is_read_from_cgroup() {
    assert_eq!(
        system_service("0::/system.slice/cron.service\n"),
        Some("cron.service".to_string())
    );
    assert_eq!(
        system_service("0::/user.slice/user-1000.slice/session-1.scope\n"),
        None
    );
    assert_eq!(system_service("0::/non-systemd\n"), None);
}

#[test]
fn system_reasons_come_from_kernel_facts() {
    let first = 1000;
    assert!(system_reason(&target(1, 0, "root"), 0, "", first).is_some()); // PID 1
    assert!(system_reason(&target(50, 0, "root"), PF_KTHREAD, "", first).is_some()); // kernel thread
    assert!(system_reason(&target(60, 101, "syslog"), 0, "", first).is_some()); // system account
    assert!(system_reason(&target(80, 65534, "nobody"), 0, "", first).is_some()); // nobody
    assert!(system_reason(&target(90, 61200, "dyn"), 0, "", first).is_some()); // dynamic user
    assert!(system_reason(&target(70, 1000, "osasmaa"), 0, "0::/non-systemd", first).is_none()); // you
}
#[test]
fn ancestors_follow_ppid_and_stop_before_pid_1() {
    let snap = Snapshot {
        processes: vec![
            proc(1, 0, "systemd"),
            proc(500, 1, "node"),
            proc(600, 500, "bash"),
            proc(700, 600, "lpm"),
        ],
        problems: Vec::new(),
        vanished: 0,
        taken_at: Instant::now(),
    };
    assert_eq!(ancestors(&snap, 700), vec![600, 500]);
}
#[test]
fn uid_min_is_read_from_login_defs() {
    let text = "#UID_MIN 9\nUID_MIN\t\t\t 1000\nUID_MAX 60000\n";
    assert_eq!(parse_uid_min(text), Some(1000)); // the commented "#UID_MIN 9" is skipped
    assert_eq!(parse_uid_min("nothing here"), None);
}

#[test]
fn a_system_starting_at_500_is_respected() {
    // On such a system, UID 700 is a normal user, not a system account.
    assert!(system_reason(&target(70, 700, "alice"), 0, "", 500).is_none());
}

// ---- assess() on real processes ----

fn real_target(pid: i32) -> Target {
    let f = collector::fresh(pid).expect("process exists");
    Target {
        pid,
        start_time: f.start_time,
        name: "x".to_string(),
        owner: "someone".to_string(),
        uid: crate::actions::my_uid(),
        nice: 0,
        paused: false,
    }
}

#[test]
fn lpm_itself_is_blocked() {
    let snap = collector::load().unwrap();
    let t = real_target(std::process::id() as i32);
    assert!(matches!(assess(&t, &snap), Verdict::Block { message, .. } if message.contains("LPM itself")));
}

#[test]
fn ended_or_reused_pid_is_blocked() {
    let snap = collector::load().unwrap();
    let mut t = real_target(std::process::id() as i32);
    t.start_time += 1; // same PID, other start time
    assert!(matches!(assess(&t, &snap), Verdict::Block { message, .. } if message.contains("different process")));
    t.pid = 999_999_999;
    assert!(matches!(assess(&t, &snap), Verdict::Block { message, .. } if message.contains("already ended")));
}

#[test]
fn ordinary_child_is_allowed_and_paused_child_is_warned() {
    let mut child = std::process::Command::new("sleep").arg("300").spawn().unwrap();
    let pid = child.id() as i32;
    let snap = collector::load().unwrap();
    let verdict = assess(&real_target(pid), &snap);
    assert!(matches!(verdict, Verdict::Allow { .. }));
    unsafe { libc::kill(pid, libc::SIGSTOP) };
    std::thread::sleep(std::time::Duration::from_millis(100));
    let Verdict::Allow { warnings, .. } = assess(&real_target(pid), &snap) else {
        panic!("blocked")
    };
    assert!(warnings.iter().any(|w| w.contains("paused")));
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn pid_1_needs_yes() {
    let snap = collector::load().unwrap();
    let mut t = real_target(1);
    t.uid = 0;
    assert!(matches!(assess(&t, &snap), Verdict::Allow { needs_yes: true, .. }));
}
