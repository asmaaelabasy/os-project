// Unit tests for actions.rs (no real signals are sent).
use super::*;

#[test]
fn permission_error_is_explained() {
    let msg = explain_error(io::Error::from_raw_os_error(libc::EPERM), "SIGTERM");
    assert!(msg.contains("Permission denied"));
}

#[test]
fn missing_process_is_explained() {
    let msg = explain_error(io::Error::from_raw_os_error(libc::ESRCH), "SIGTERM");
    assert!(msg.contains("no longer exists"));
}

#[test]
fn renice_without_root_is_explained() {
    let msg = explain_error(
        io::Error::from_raw_os_error(libc::EACCES),
        "changing the priority",
    );
    assert!(msg.contains("only root"));
}

#[test]
fn signals_have_the_right_numbers() {
    assert_eq!(Signal::Kill.number(), 9);
    assert_eq!(Signal::Term.number(), 15);
    assert_eq!(Signal::Term.name(), "SIGTERM");
}

#[test]
fn renice_reaches_every_thread() {
    // This test process with a second thread. Raising your own nice value is always allowed.
    let (tid_tx, tid_rx) = std::sync::mpsc::channel();
    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
    let worker = std::thread::spawn(move || {
        tid_tx.send(unsafe { libc::gettid() }).unwrap();
        let _ = stop_rx.recv();
    });
    let worker_tid = tid_rx.recv().unwrap();
    let pid = std::process::id() as i32;
    let target = (nice_of_task(pid, pid) + 1).min(19);

    assert!(set_nice(pid, target).unwrap() >= 2);
    // Only these two threads are checked: other tests may start threads at the same time.
    assert_eq!(nice_of_task(pid, pid), target);
    assert_eq!(nice_of_task(pid, worker_tid), target);

    stop_tx.send(()).unwrap();
    worker.join().unwrap();
}

#[test]
fn renice_of_a_missing_process_is_explained() {
    let msg = set_nice(i32::MAX, 10).unwrap_err();
    assert!(msg.contains("no longer exists"));
}

// Field 19 (nice) of /proc/<pid>/task/<tid>/stat.
fn nice_of_task(pid: i32, tid: i32) -> i32 {
    let s = std::fs::read_to_string(format!("/proc/{pid}/task/{tid}/stat")).unwrap();
    let after = &s[s.rfind(')').unwrap() + 2..]; // fields from 3 on
    after.split_whitespace().nth(16).unwrap().parse().unwrap()
}

#[test]
fn signals_reach_a_real_child() {
    let mut child = std::process::Command::new("sleep").arg("300").spawn().unwrap();
    let pid = child.id() as i32;
    send_signal(pid, Signal::Stop).unwrap();
    send_signal(pid, Signal::Cont).unwrap();
    send_signal(pid, Signal::Term).unwrap();
    let status = child.wait().unwrap();
    assert_eq!(std::os::unix::process::ExitStatusExt::signal(&status), Some(libc::SIGTERM));
    assert!(send_signal(i32::MAX, Signal::Kill).unwrap_err().contains("no longer exists"));
    for s in [Signal::Term, Signal::Kill, Signal::Stop, Signal::Cont] {
        assert!(s.name().starts_with("SIG"));
    }
}
