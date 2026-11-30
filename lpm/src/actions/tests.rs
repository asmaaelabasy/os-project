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
