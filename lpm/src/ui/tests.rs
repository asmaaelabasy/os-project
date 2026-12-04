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

// ---- Drawing whole screens into memory (ratatui's TestBackend), no terminal needed. ----

use crate::app::{EndBox, Target, View};
use ratatui::{Terminal, backend::TestBackend};

fn screen(width: u16, height: u16, draw_fn: impl FnOnce(&mut Frame)) -> String {
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    term.draw(draw_fn).unwrap();
    let buf = term.backend().buffer().clone();
    buf.content().iter().map(|c| c.symbol()).collect()
}

fn app() -> App {
    App::new(Users::load()).unwrap()
}

fn me() -> Target {
    Target {
        pid: 4242,
        start_time: 1,
        name: "demo".into(),
        owner: "user".into(),
        uid: 1000,
        nice: 0,
        paused: true,
    }
}

#[test]
fn every_view_is_drawn() {
    let mut app = app();
    for (view, title) in [
        (View::Processes, "COMMAND"),
        (View::Groups, "PROGRAM"),
        (View::Performance, "Each core"),
        (View::Alerts, "Alerts"),
    ] {
        app.view = view;
        let s = screen(120, 40, |f| draw(f, &mut app));
        assert!(s.contains("System Info"), "{title}");
        assert!(s.contains(title), "{title} missing");
    }
    app.view = View::Processes;
    app.tree = true;
    app.on_key(ratatui::crossterm::event::KeyCode::Char('t')); // back to the list, rebuilds rows
    app.on_key(ratatui::crossterm::event::KeyCode::Char('t')); // tree again
    assert!(screen(120, 40, |f| draw(f, &mut app)).contains("(tree)"));
}

#[test]
fn every_box_is_drawn() {
    let mut app = app();
    let boxes = [
        (Mode::Help, "Help"),
        (Mode::Filtering, "Filter"),
        (
            Mode::ConfirmEnd(EndBox {
                target: me(),
                warnings: vec!["⚠ a warning".into()],
                needs_yes: true,
                typed: "ye".into(),
                family: vec![(me(), 1), (me(), 2)],
                show_family: true,
                service: None,
            }),
            "End demo",
        ),
        (
            Mode::Waiting {
                targets: vec![me()],
                since: std::time::Instant::now(),
                forced: false,
            },
            "Asking",
        ),
        (
            Mode::Waiting {
                targets: vec![me(), me()],
                since: std::time::Instant::now(),
                forced: true,
            },
            "Forcing",
        ),
        (Mode::ConfirmForce(vec![me()]), "didn't close"),
        (
            Mode::ConfirmRenice {
                target: me(),
                new_nice: 1,
            },
            "demo",
        ),
    ];
    for (mode, expect) in boxes {
        app.mode = mode;
        let s = screen(120, 40, |f| draw(f, &mut app));
        assert!(s.contains(expect), "{expect} missing");
    }
}

#[test]
fn status_line_shows_errors_and_messages() {
    let mut app = app();
    app.message = Some(" ✓ done".into());
    assert!(screen(120, 40, |f| draw(f, &mut app)).contains("done"));
    app.refresh_error = Some(" ⚠ Refresh failed".into());
    assert!(screen(120, 40, |f| draw(f, &mut app)).contains("Refresh failed"));
}

#[test]
fn tiny_screens_do_not_crash() {
    let mut app = app();
    for (w, h) in [(40, 10), (20, 5), (1, 1)] {
        for view in [View::Processes, View::Groups, View::Performance, View::Alerts] {
            app.view = view;
            screen(w, h, |f| draw(f, &mut app));
        }
    }
}

#[test]
fn start_screen_and_password_box_are_drawn() {
    assert!(screen(80, 20, draw_start).contains("administrator"));
    let s = screen(80, 20, |f| draw_password(f, 3, Some("✗ Wrong password (2 tries left)")));
    assert!(s.contains("•••"));
    assert!(s.contains("2 tries left"));
}

#[test]
fn once_table_is_printed() {
    let snap = collector::load().unwrap();
    let mut out = Vec::new();
    print_table(&mut out, &snap, &Users::load()).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.starts_with("    PID USER"));
    assert!(text.contains(&format!(" {} ", std::process::id()))); // this test's own process
    assert!(text.contains("vanished during scan"));
}

#[test]
fn formatting_helpers() {
    assert_eq!(human_rate(500), "500 B/s");
    assert_eq!(human_rate(2048), "2.0 KB/s");
    assert_eq!(human_rate(3 * 1024 * 1024), "3.0 MB/s");
    assert_eq!(short_secs(30), "30 s");
    assert_eq!(short_secs(600), "10 min");
    assert_eq!(bar(50.0, 4), "██░░");
    assert_eq!(level_color(90.0), Color::Red);
    assert_eq!(level_color(60.0), Color::Yellow);
    assert_eq!(level_color(10.0), Color::Green);
    for by in [SortBy::Cpu, SortBy::Mem, SortBy::Time, SortBy::Pid, SortBy::Name] {
        assert!(!sort_label(by).is_empty());
    }
}
