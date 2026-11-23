// Unit tests for ui.rs.
use super::*;

#[test]
fn cpu_time_matches_top() {
    // yes: 2,022,941 ticks at 100 ticks/s = 20,229.41 s → top showed 337:09.41
    assert_eq!(cpu_time(2_022_941, 100.0), "337:09.41");
}

#[test]
fn long_names_are_cut_like_ps() {
    assert_eq!(fit("systemd-resolve", 9), "systemd-+");
    assert_eq!(fit("root", 9), "root");
}