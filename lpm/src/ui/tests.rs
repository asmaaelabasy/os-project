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
#[test]
fn memory_is_human_readable() {
    assert_eq!(human_kb(2_200_000), "2.1 GB");
    assert_eq!(human_kb(300_000), "293 MB");
}

#[test]
fn uptime_is_human_readable() {
    assert_eq!(uptime_text(11_523.0), "3h 12m");
    assert_eq!(uptime_text(100_000.0), "1d 3h 46m");
}

#[test]
fn mem_percent_handles_unknown_total() {
    assert_eq!(mem_percent(500, 1000), 50.0);
    assert_eq!(mem_percent(500, 0), 0.0);
}
#[test]
fn password_shows_only_dots() {
    assert_eq!(password_dots(0), "");
    assert_eq!(password_dots(4), "••••");
}

#[test]
fn wrong_password_counts_tries() {
    assert_eq!(tries_left_text(2), "✗ Wrong password (2 tries left)");
    assert_eq!(tries_left_text(1), "✗ Wrong password (1 try left)");
}

#[test]
fn help_fits_the_box_without_wrapping() {
    for line in help_lines() {
        assert!(line.chars().count() <= 74, "help line too long: {line}");
    }
}

#[test]
fn help_ends_with_how_to_close_it() {
    let lines = help_lines();
    assert!(lines.last().unwrap().contains("Esc"));
}
