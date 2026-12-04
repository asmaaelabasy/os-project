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

// ---- Whole workflows on real processes. Each test starts its own child and acts only on it. ----

use std::process::{Child, Command};

/// A child process that is always ended and collected, also when the test fails.
struct Kid(Child);

impl Kid {
    fn run(program: &str, args: &[&str]) -> Kid {
        Kid(Command::new(program).args(args).spawn().expect("start child"))
    }
    fn sleep() -> Kid {
        Kid::run("sleep", &["300"])
    }
    fn pid(&self) -> i32 {
        self.0.id() as i32
    }
}

impl Drop for Kid {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A fresh App with only `pid` shown and selected.
fn app_on(pid: i32) -> App {
    let mut app = App::new(Users::load()).expect("read /proc");
    app.filter = pid.to_string();
    app.reorder();
    assert!(app.select_pid(pid), "PID {pid} is not shown");
    app
}

fn keys(app: &mut App, list: &[KeyCode]) {
    for &k in list {
        app.on_key(k);
    }
}

fn text(app: &mut App, s: &str) {
    for c in s.chars() {
        app.on_key(KeyCode::Char(c));
    }
}

/// Confirms the End box: types "yes" if it asks for it, then Enter.
fn confirm(app: &mut App) {
    if matches!(&app.mode, Mode::ConfirmEnd(b) if b.needs_yes) {
        text(app, "yes");
    }
    app.on_key(KeyCode::Enter);
}

/// Calls tick() like the main loop until the mode is Normal again (at most 5 s).
fn wait_until_normal(app: &mut App) {
    for _ in 0..100 {
        app.tick();
        if app.mode == Mode::Normal {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("still waiting: {:?}", app.message);
}

/// Field 3 (state) and 19 (nice) of /proc/<pid>/stat, once the state is `want` (at most 2 s).
fn state_becomes(pid: i32, want: char) -> bool {
    for _ in 0..40 {
        if stat_field(pid, 3).starts_with(want) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

fn stat_field(pid: i32, n: usize) -> String {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let Some(close) = s.rfind(')') else {
        return String::new();
    };
    s[close + 2..].split_whitespace().nth(n - 3).unwrap_or("").to_string()
}

#[test]
fn end_box_then_sigterm_closes_the_process() {
    let kid = Kid::sleep();
    let mut app = app_on(kid.pid());
    app.on_key(KeyCode::Char('k'));
    assert!(matches!(app.mode, Mode::ConfirmEnd(_)));
    confirm(&mut app);
    assert!(matches!(app.mode, Mode::Waiting { forced: false, .. }));
    wait_until_normal(&mut app);
    assert!(app.message.as_deref().unwrap().contains("closed politely"));
}

#[test]
fn ignored_sigterm_is_offered_force_then_killed() {
    let kid = Kid::run("sh", &["-c", "trap '' TERM; sleep 30"]);
    std::thread::sleep(Duration::from_millis(200));
    let mut app = app_on(kid.pid());
    app.on_key(KeyCode::Char('k'));
    confirm(&mut app);
    // Skip the 5 s grace period instead of waiting for it.
    if let Mode::Waiting { since, .. } = &mut app.mode {
        *since = Instant::now() - GRACE - Duration::from_millis(10);
    }
    app.tick();
    assert!(matches!(app.mode, Mode::ConfirmForce(_)), "{:?}", app.mode);
    app.on_key(KeyCode::Char('f'));
    wait_until_normal(&mut app);
    assert!(app.message.as_deref().unwrap().contains("forced with SIGKILL"));
}

#[test]
fn escape_cancels_and_sends_nothing() {
    let kid = Kid::sleep();
    let mut app = app_on(kid.pid());
    keys(&mut app, &[KeyCode::Char('k'), KeyCode::Esc]);
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.message.as_deref().unwrap().contains("nothing was sent"));
    assert!(collector::still_running(kid.pid(), stat_field(kid.pid(), 22).parse().unwrap()));
}

#[test]
fn process_that_ended_while_the_box_was_open_gets_nothing() {
    let mut kid = Kid::sleep();
    let mut app = app_on(kid.pid());
    app.on_key(KeyCode::Char('k'));
    kid.0.kill().unwrap();
    kid.0.wait().unwrap();
    confirm(&mut app);
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.message.as_deref().unwrap().contains("nothing was sent"));
}

#[test]
fn pause_then_resume() {
    let kid = Kid::sleep();
    let mut app = app_on(kid.pid());
    app.on_key(KeyCode::Char('p'));
    assert!(state_becomes(kid.pid(), 'T'), "not paused");
    app.refresh(); // LPM learns it is paused
    app.on_key(KeyCode::Char('p'));
    assert!(state_becomes(kid.pid(), 'S'), "not resumed");
    assert!(app.message.as_deref().unwrap().contains("Resumed"));
}

#[test]
fn lower_priority_changes_nice_by_one() {
    let kid = Kid::sleep();
    let before: i64 = stat_field(kid.pid(), 19).parse().unwrap();
    let mut app = app_on(kid.pid());
    app.on_key(KeyCode::Char('='));
    if matches!(app.mode, Mode::ConfirmRenice { .. }) {
        app.on_key(KeyCode::Enter); // normal user: confirm, it can't be undone
    }
    let after: i64 = stat_field(kid.pid(), 19).parse().unwrap();
    assert_eq!(after, (before + 1).min(19));
    if actions::my_uid() != 0 {
        app.refresh();
        app.on_key(KeyCode::Char('-'));
        assert!(app.message.as_deref().unwrap().contains("administrator"));
    }
}

#[test]
fn whole_family_is_ended_children_first() {
    let kid = Kid::run("sh", &["-c", "sleep 300 & sleep 300 & wait"]);
    std::thread::sleep(Duration::from_millis(300));
    let mut app = app_on(kid.pid());
    app.on_key(KeyCode::Char('k'));
    let Mode::ConfirmEnd(b) = &app.mode else {
        panic!("no End box: {:?}", app.message)
    };
    let children: Vec<Target> = b.family.iter().map(|(t, _)| t.clone()).collect();
    assert_eq!(children.len(), 2);
    keys(&mut app, &[KeyCode::Char('v'), KeyCode::Char('t')]);
    wait_until_normal(&mut app);
    for c in &children {
        assert!(!collector::still_running(c.pid, c.start_time));
    }
}

#[test]
fn children_only_leaves_the_parent() {
    let kid = Kid::run("sh", &["-c", "sleep 300 & sleep 300 & exec sleep 300"]);
    std::thread::sleep(Duration::from_millis(300));
    let mut app = app_on(kid.pid());
    app.on_key(KeyCode::Char('k'));
    app.on_key(KeyCode::Char('c'));
    wait_until_normal(&mut app);
    assert!(state_becomes(kid.pid(), 'S'), "the parent should still run");
}

#[test]
fn zombie_is_refused() {
    let kid = Kid::run("true", &[]);
    assert!(state_becomes(kid.pid(), 'Z'));
    let mut app = app_on(kid.pid());
    app.on_key(KeyCode::Char('k'));
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.message.as_deref().unwrap().contains("zombie"));
}

#[test]
fn lpm_itself_is_refused() {
    let mut app = app_on(std::process::id() as i32);
    app.on_key(KeyCode::Char('k'));
    assert!(app.message.as_deref().unwrap().contains("LPM itself"));
    app.on_key(KeyCode::Char('p'));
    assert!(app.message.as_deref().unwrap().contains("LPM itself"));
}

#[test]
fn another_users_process_needs_administrator() {
    if actions::my_uid() == 0 {
        return; // root may act on anything
    }
    let mut app = app_on(1);
    for k in ['k', 'p', '='] {
        app.on_key(KeyCode::Char(k));
        assert!(app.message.as_deref().unwrap().contains("administrator"), "{k}");
    }
}

#[test]
fn keys_move_sort_filter_and_switch_views() {
    let mut app = App::new(Users::load()).unwrap();
    keys(&mut app, &[KeyCode::Down, KeyCode::PageDown, KeyCode::End, KeyCode::PageUp, KeyCode::Up, KeyCode::Home]);
    assert_eq!(app.table.selected(), Some(0));
    for _ in 0..5 {
        app.on_key(KeyCode::Char('s'));
    }
    assert_eq!(app.sort_by, SortBy::Cpu);
    app.on_key(KeyCode::Char('S'));
    assert!(!app.descending);
    app.on_key(KeyCode::Char('t'));
    assert!(app.tree && !app.prefixes.is_empty());
    app.on_key(KeyCode::Char('t'));
    app.on_key(KeyCode::Char('/'));
    text(&mut app, "zzq");
    keys(&mut app, &[KeyCode::Backspace, KeyCode::Down, KeyCode::Up, KeyCode::Enter]);
    assert_eq!(app.filter, "zz");
    app.on_key(KeyCode::Char('/'));
    app.on_key(KeyCode::Esc);
    assert!(app.filter.is_empty());
    keys(&mut app, &[KeyCode::Tab, KeyCode::Tab, KeyCode::BackTab, KeyCode::Char('4')]);
    assert_eq!(app.view, View::Alerts);
    keys(&mut app, &[KeyCode::Down, KeyCode::Up, KeyCode::Enter, KeyCode::Char('3'), KeyCode::Char('x')]);
    keys(&mut app, &[KeyCode::Char('h')]);
    assert_eq!(app.mode, Mode::Help);
    keys(&mut app, &[KeyCode::Char('x'), KeyCode::Esc]);
    assert_eq!(app.mode, Mode::Normal);
    app.on_key(KeyCode::Char('q'));
    assert!(!app.running);
}

#[test]
fn group_enter_shows_only_that_program() {
    let mut app = App::new(Users::load()).unwrap();
    keys(&mut app, &[KeyCode::Char('2'), KeyCode::Down, KeyCode::Up, KeyCode::Enter]);
    assert_eq!(app.view, View::Processes);
    let group = app.group.clone().expect("a group is chosen");
    assert!(app.rows.iter().all(|&i| app.snapshot.processes[i].name == group));
    app.on_key(KeyCode::Esc);
    assert!(app.group.is_none());
}

#[test]
fn refresh_keeps_the_selected_process() {
    let kid = Kid::sleep();
    let mut app = app_on(kid.pid());
    app.filter.clear();
    app.reorder();
    app.refresh();
    app.refresh_soon();
    assert_eq!(app.selected_process().map(|p| p.pid), Some(kid.pid()));
    assert_eq!(app.cpu_history.len(), 1);
}
