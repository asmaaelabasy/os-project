// The state of the interactive screen: data, selection, sorting, filter, tree view,
// and which "mode" we are in. Rights are decided at launch: LPM runs either as root or not.
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use ratatui::crossterm::event::KeyCode;
use ratatui::widgets::TableState;

use crate::actions::{self, Signal};
use crate::alerts::{self, Alert};
use crate::collector::{self, Snapshot};
use crate::consequences::{self, Service};
use crate::groups;
use crate::process::{ProcState, Process};
use crate::safety::{self, Verdict};
use crate::system::{self, SystemInfo};
use crate::tree;
use crate::users::Users;
pub const REFRESH_EVERY: Duration = Duration::from_secs(2);
pub const GRACE: Duration = Duration::from_secs(5); // how long a polite SIGTERM may take
const PAGE: i64 = 10; // rows moved by PageUp / PageDown

// Which column the table is sorted by. `s` moves to the next one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SortBy {
    Cpu,
    Mem,
    Time,
    Pid,
    Name,
}

impl SortBy {
    fn next(self) -> SortBy {
        match self {
            Self::Cpu => Self::Mem,
            Self::Mem => Self::Time,
            Self::Time => Self::Pid,
            Self::Pid => Self::Name,
            Self::Name => Self::Cpu,
        }
    }

    // Usage columns start highest-first; identifiers start smallest / A-first.
    fn default_descending(self) -> bool {
        matches!(self, Self::Cpu | Self::Mem | Self::Time)
    }
}

/// Everything needed to recognise one process later, even if its PID gets reused.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub pid: i32,
    pub start_time: u64,
    pub name: String,
    pub owner: String,
    pub uid: u32,
    pub nice: i64,
    pub paused: bool,
}

/// Everything the "End …?" box needs.
#[derive(Debug, Clone, PartialEq)]
pub struct EndBox {
    pub target: Target,
    pub warnings: Vec<String>,
    pub needs_yes: bool,              // 🔒: the user must type a word
    pub typed: String,                // what has been typed so far
    pub family: Vec<(Target, usize)>, // descendants with their depth (1 = child), in tree order
    pub show_family: bool,            // [v] shows or hides the family list
    pub service: Option<Service>,     // Some + can_stop → [s] / "stop"
}

/// What the next key press means. Exactly one mode is active at a time.
#[derive(Debug, Clone, PartialEq)]
pub enum Mode {
    Normal,
    Help, // the help box (h / F1)
    Filtering,
    ConfirmEnd(EndBox),
    /// Signals sent; waiting for ALL of these to end (one process, or a whole family).
    Waiting {
        targets: Vec<Target>,
        since: Instant,
        forced: bool,
    },
    /// Some ignored SIGTERM: "Force them?"
    ConfirmForce(Vec<Target>),
    ConfirmRenice {
        target: Target,
        new_nice: i64,
    },
}

const HISTORY: usize = 300; // points kept per graph (10 min at 2 s)

/// The four views (tabs). Tab / Shift+Tab move between them; 1–4 jump straight to one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum View {
    Processes,
    Groups,
    Performance,
    Alerts,
}

impl View {
    const ALL: [View; 4] = [
        View::Processes,
        View::Groups,
        View::Performance,
        View::Alerts,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&v| v == self).unwrap_or(0)
    }
    fn next(self) -> View {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }
    fn previous(self) -> View {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }
    /// '1' → Processes … '4' → Alerts
    fn from_digit(c: char) -> Option<View> {
        let n = c.to_digit(10)? as usize;
        Self::ALL.get(n.checked_sub(1)?).copied()
    }
}
pub struct App {
    pub snapshot: Snapshot,
    pub system: SystemInfo,
    system_at: Instant, // when `system` was read (for the network rate)
    pub rows: Vec<usize>,      // display order: indexes into snapshot.processes
    pub prefixes: Vec<String>, // tree lines for each row ("" in list view)
    pub table: TableState,
    selected: Option<(i32, u64)>, // the highlighted process, by (PID, start time)
    pub users: Users,
    pub last_refresh: Instant,
    pub running: bool,
    pub refresh_error: Option<String>,
    pub sort_by: SortBy,
    pub descending: bool,
    pub filter: String,
    pub group: Option<String>, // Groups → Enter: only processes with exactly this name
    pub tree: bool,
    pub mode: Mode,
    pub message: Option<String>,
    pub cpu_percent: Vec<f64>, // per-core CPU % (for the header)
    pub view: View,
    pub group_table: TableState,    // selection in the Groups view
    pub alert_table: TableState,    // selection in the Alerts view
    pub cpu_history: VecDeque<u64>, // average CPU %, one point per refresh
    pub mem_history: VecDeque<u64>, // memory in use %
    pub rx_history: VecDeque<u64>,  // bytes/s received
    pub tx_history: VecDeque<u64>,  // bytes/s sent
    pub net_rate: (u64, u64),       // current (received, sent) bytes/s
    pub alerts: Vec<Alert>,
    busy_since: HashMap<(i32, u64), Instant>, // when each process became very busy
}

impl App {
    /// Two quick readings, so CPU % is correct on the very first screen.
    pub fn new(users: Users) -> std::io::Result<App> {
        let first = collector::load()?;
        let first_sys = system::load();

        let mut snapshot = collector::load()?;
        let system_now = system::load();
        let system_at = Instant::now();

        collector::calculate_cpu(&first, &mut snapshot);
        let cpu_percent = system::cpu_usage(&first_sys, &system_now);
        let mut app = App {
            snapshot,
            rows: Vec::new(),
            prefixes: Vec::new(),
            table: TableState::default(),
            selected: None,
            users,
            last_refresh: Instant::now(),
            running: true,
            refresh_error: None,
            sort_by: SortBy::Cpu,
            descending: true,
            filter: String::new(),
            group: None,
            tree: false,
            mode: Mode::Normal,
            message: None,
            system: system_now,
            system_at,
            cpu_percent,
            view: View::Processes,
            group_table: TableState::default().with_selected(Some(0)),
            alert_table: TableState::default().with_selected(Some(0)),
            cpu_history: VecDeque::new(),
            mem_history: VecDeque::new(),
            rx_history: VecDeque::new(),
            tx_history: VecDeque::new(),
            net_rate: (0, 0),
            alerts: Vec::new(),
            busy_since: HashMap::new(),
        };
        app.order_rows();
        app.move_to(0);
        app.update_alerts();
        Ok(app)
    }

    /// New reading of /proc; keeps the highlight on the same process.
    pub fn refresh(&mut self) {
        let system_now = system::load();
        // Time since the LAST READING: last_refresh is moved back by refresh_soon(), so it can't be used here.
        let elapsed = self.system_at.elapsed().as_secs_f64().max(0.001);
        self.system_at = Instant::now();
        self.cpu_percent = system::cpu_usage(&self.system, &system_now);
        self.net_rate = (
            (system_now
                .net_rx_bytes
                .saturating_sub(self.system.net_rx_bytes) as f64
                / elapsed) as u64,
            (system_now
                .net_tx_bytes
                .saturating_sub(self.system.net_tx_bytes) as f64
                / elapsed) as u64,
        );
        self.system = system_now;
        self.record_history();
        match collector::load() {
            Ok(mut current) => {
                collector::calculate_cpu(&self.snapshot, &mut current);
                self.snapshot = current;
                self.order_rows();
                self.restore_selection();
                self.refresh_error = None;
            }
            Err(e) => {
                self.refresh_error = Some(format!(
                    " ⚠ Refresh failed ({e}): showing the previous data"
                ));
            }
        }
        self.last_refresh = Instant::now();
        self.update_alerts();
    }

    // One point per refresh for each Performance graph.
    fn record_history(&mut self) {
        let cores = self.cpu_percent.len().max(1) as f64;
        let cpu = self.cpu_percent.iter().sum::<f64>() / cores;
        let mem = system::percent(self.system.mem_used_kb(), self.system.mem_total_kb);
        push_point(&mut self.cpu_history, cpu.round() as u64);
        push_point(&mut self.mem_history, mem.round() as u64);
        push_point(&mut self.rx_history, self.net_rate.0);
        push_point(&mut self.tx_history, self.net_rate.1);
    }

    // Remembers since when each process is very busy, then asks the alert rules.
    fn update_alerts(&mut self) {
        let now = Instant::now();
        let busy: HashSet<(i32, u64)> = self
            .snapshot
            .processes
            .iter()
            .filter(|p| p.cpu_percent >= alerts::BUSY_PERCENT)
            .map(|p| (p.pid, p.start_time))
            .collect();
        self.busy_since.retain(|k, _| busy.contains(k)); // calm again (or gone) → forget
        for k in busy {
            self.busy_since.entry(k).or_insert(now); // newly busy → start the clock
        }
        self.alerts = alerts::check(
            &self.snapshot.processes,
            &self.system,
            &self.busy_since,
            now,
        );
    }

    /// The program groups (computed from the current snapshot).
    pub fn groups(&self) -> Vec<groups::Group> {
        groups::by_name(&self.snapshot.processes)
    }

    // Keys that work in every view. Returns true if the key was used.
    fn key_common(&mut self, key: KeyCode) -> bool {
        match key {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Tab => self.view = self.view.next(),
            KeyCode::Char('h') | KeyCode::F(1) => self.mode = Mode::Help,
            KeyCode::BackTab => self.view = self.view.previous(), // Shift + Tab
            KeyCode::Char(c @ '1'..='4') => {
                if let Some(view) = View::from_digit(c) {
                    self.view = view;
                }
            }
            _ => return false,
        }
        self.message = None;
        true
    }

    // Groups view: move, and Enter shows that program's processes.
    fn key_groups(&mut self, key: KeyCode) {
        let groups = self.groups();
        let last = groups.len().saturating_sub(1);
        let current = self.group_table.selected().unwrap_or(0);
        match key {
            KeyCode::Down => self.group_table.select(Some((current + 1).min(last))),
            KeyCode::Up => self.group_table.select(Some(current.saturating_sub(1))),
            KeyCode::Enter => {
                if let Some(g) = groups.get(current) {
                    self.group = Some(g.name.clone());
                    self.filter.clear();
                    self.view = View::Processes;
                    self.message = Some(format!(
                        " Showing the {} \"{}\" process{} · / filter inside · Esc = all",
                        g.count,
                        g.name,
                        if g.count == 1 { "" } else { "es" }
                    ));
                    self.reorder();
                    self.move_to(0);
                }
            }
            _ => {}
        }
    }

    // Alerts view: move, and Enter shows the process the alert is about.
    fn key_alerts(&mut self, key: KeyCode) {
        let last = self.alerts.len().saturating_sub(1);
        let current = self.alert_table.selected().unwrap_or(0);
        match key {
            KeyCode::Down => self.alert_table.select(Some((current + 1).min(last))),
            KeyCode::Up => self.alert_table.select(Some(current.saturating_sub(1))),
            KeyCode::Enter => {
                if let Some(pid) = self.alerts.get(current).and_then(|a| a.pid) {
                    self.view = View::Processes;
                    self.filter.clear(); // make sure a filter or group doesn't hide it
                    self.group = None;
                    self.reorder();
                    self.message = Some(if self.select_pid(pid) {
                        format!(" Showing PID {pid} from the alert · k to act on it")
                    } else {
                        format!(" ✗ PID {pid} has ended since the alert")
                    });
                }
            }
            _ => {}
        }
    }
    /// Called on every pass of the main loop. Returns true if the screen should be redrawn.
    pub fn tick(&mut self) -> bool {
        let Mode::Waiting {
            targets,
            since,
            forced,
        } = self.mode.clone()
        else {
            return false;
        };
        let alive: Vec<Target> = targets
            .iter()
            .filter(|t| collector::still_running(t.pid, t.start_time))
            .cloned()
            .collect();
        if alive.is_empty() {
            let how = if forced {
                "ended (forced with SIGKILL)"
            } else {
                "closed politely"
            };
            self.message = Some(format!(
                " ✓ {} {how} after {:.1} s",
                describe(&targets),
                since.elapsed().as_secs_f64()
            ));
            self.mode = Mode::Normal;
            self.refresh_soon();
        } else if since.elapsed() >= GRACE {
            if forced {
                self.message = Some(format!(
                    " ⚠ {} still there after SIGKILL: probably waiting for the disk (state D)",
                    describe(&alive)
                ));
                self.mode = Mode::Normal;
            } else {
                self.mode = Mode::ConfirmForce(alive);
            }
        }
        true
    }

    /// Reacts to one key press. The current mode decides what the key means.
    pub fn on_key(&mut self, key: KeyCode) {
        match self.mode.clone() {
            Mode::Normal => self.key_normal(key),
            Mode::Filtering => self.key_filtering(key),
            Mode::ConfirmEnd(b) => self.key_confirm_end(key, b),
            Mode::Waiting {
                targets, forced, ..
            } => self.key_waiting(key, targets, forced),
            Mode::ConfirmForce(targets) => self.key_confirm_force(key, targets),
            Mode::ConfirmRenice { target, new_nice } => {
                self.key_confirm_renice(key, target, new_nice)
            }
            Mode::Help => {
                // Any of these closes the help; other keys are ignored while it's open.
                if matches!(
                    key,
                    KeyCode::Esc | KeyCode::Char('h') | KeyCode::F(1) | KeyCode::Char('q')
                ) {
                    self.mode = Mode::Normal;
                }
            }
        }
    }

    fn key_normal(&mut self, key: KeyCode) {
        if self.key_common(key) {
            return;
        }
        match self.view {
            View::Groups => return self.key_groups(key),
            View::Alerts => return self.key_alerts(key),
            View::Performance => return, // only the common keys there
            View::Processes => {}
        }
        match key {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('/') => self.mode = Mode::Filtering,
            KeyCode::Esc => {
                self.filter.clear();
                self.group = None;
                self.message = None;
                self.reorder();
            }
            KeyCode::Char('s') => {
                self.sort_by = self.sort_by.next();
                self.descending = self.sort_by.default_descending();
                self.reorder();
            }
            KeyCode::Char('S') => {
                self.descending = !self.descending;
                self.reorder();
            }
            KeyCode::Char('t') => {
                self.tree = !self.tree;
                self.message = Some(if self.tree {
                    " Tree view: each process under its parent (sorting paused) · t = back to the list".to_string()
                } else {
                    " List view".to_string()
                });
                self.reorder();
            }
            KeyCode::Char('k') => self.start_end(),
            KeyCode::Char('p') => {
                if let Some(t) = self.selected_target() {
                    if self.may_act_on(&t) {
                        self.pause_or_resume(&t);
                    }
                }
            }
            KeyCode::Char('+') | KeyCode::Char('=') => self.ask_renice(1),
            KeyCode::Char('-') => self.ask_renice(-1),
            KeyCode::Down => self.move_by(1),
            KeyCode::Up => self.move_by(-1),
            KeyCode::PageDown => self.move_by(PAGE),
            KeyCode::PageUp => self.move_by(-PAGE),
            KeyCode::Home => self.move_to(0),
            KeyCode::End => self.move_to(self.rows.len().saturating_sub(1)),
            _ => {}
        }
    }

    fn key_filtering(&mut self, key: KeyCode) {
        match key {
            KeyCode::Down => return self.move_by(1),
            KeyCode::Up => return self.move_by(-1),
            KeyCode::Char(c) => self.filter.push(c),
            KeyCode::Backspace => {
                self.filter.pop();
            }
            KeyCode::Enter => self.mode = Mode::Normal,
            KeyCode::Esc => {
                self.filter.clear();
                self.mode = Mode::Normal;
            }
            _ => return,
        }
        self.reorder();
    }

    fn key_confirm_end(&mut self, key: KeyCode, mut b: EndBox) {
        if b.needs_yes {
            // 🔒: type a word, then Enter. "yes" = end this process; "stop" = stop its whole service.
            match key {
                KeyCode::Char(c) => b.typed.push(c),
                KeyCode::Backspace => {
                    b.typed.pop();
                }
                KeyCode::Enter if b.typed == "yes" => return self.send_term(b.target),
                KeyCode::Enter if b.typed == "stop" => {
                    if let Some(s) = b.service.filter(|s| s.can_stop) {
                        self.stop_service(s);
                    }
                    return;
                }
                KeyCode::Esc => return self.cancel(),
                _ => return,
            }
            self.mode = Mode::ConfirmEnd(b);
            return;
        }
        let has_family = !b.family.is_empty();
        match key {
            KeyCode::Enter => self.send_term(b.target), // ONLY the selected process
            KeyCode::Char('v') if has_family => {
                b.show_family = !b.show_family;
                self.mode = Mode::ConfirmEnd(b);
            }
            KeyCode::Char('t') if has_family => self.end_group(b.family, Some(b.target)),
            KeyCode::Char('c') if has_family => self.end_group(b.family, None),
            KeyCode::Char('s') => {
                if let Some(s) = b.service.filter(|s| s.can_stop) {
                    self.stop_service(s);
                }
            }
            KeyCode::Char('r') if b.target.paused => {
                // A polite SIGTERM to a paused process would wait forever: resume it first.
                match actions::send_signal(b.target.pid, Signal::Cont) {
                    Ok(()) => self.send_term(b.target),
                    Err(e) => {
                        self.message = Some(format!(" ✗ {e}"));
                        self.mode = Mode::Normal;
                    }
                }
            }
            KeyCode::Char('p') => {
                self.mode = Mode::Normal;
                self.pause_or_resume(&b.target);
            }
            KeyCode::Esc => self.cancel(),
            _ => {}
        }
    }

    fn key_waiting(&mut self, key: KeyCode, targets: Vec<Target>, forced: bool) {
        match key {
            KeyCode::Char('f') if !forced => self.force(targets),
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.message = Some(format!(
                    " Stopped waiting: {} may still be running",
                    describe(&targets)
                ));
            }
            _ => {}
        }
    }

    fn key_confirm_force(&mut self, key: KeyCode, targets: Vec<Target>) {
        match key {
            KeyCode::Char('f') => self.force(targets),
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.message = Some(format!(" Left running: {}", describe(&targets)));
            }
            _ => {}
        }
    }

    fn key_confirm_renice(&mut self, key: KeyCode, t: Target, new_nice: i64) {
        match key {
            KeyCode::Enter => {
                self.mode = Mode::Normal;
                self.apply_renice(&t, new_nice);
            }
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.message = Some(" Cancelled: priority unchanged".to_string());
            }
            _ => {}
        }
    }

    // ---- actions ----

    // Is LPM allowed to act on t? Root may act on any process; others only on their own.
    // If not, the status line says so (no switching mid-session: restart LPM as administrator).
    fn may_act_on(&mut self, t: &Target) -> bool {
        let me = actions::my_uid();
        if me == 0 || t.uid == me {
            return true;
        }
        self.message = Some(needs_admin(t));
        false
    }

    // k: permission, then safety (B1), consequences (B3) and family (B2), then the End box.
    fn start_end(&mut self) {
        let Some(t) = self.selected_target() else {
            return;
        };
        if !self.may_act_on(&t) {
            return;
        }
        match safety::assess(&t, &self.snapshot) {
            Verdict::Block { message, select } => {
                self.message = Some(format!(" ✗ {message}"));
                if let Some(pid) = select {
                    self.select_pid(pid);
                }
            }
            Verdict::Allow {
                mut warnings,
                needs_yes,
            } => {
                let found = consequences::assess(t.pid, &t.owner);
                warnings.extend(found.warnings);
                let family = self.family_of(&t);
                if !family.is_empty() {
                    let direct = family.iter().filter(|(_, depth)| *depth == 1).count();
                    let deeper = family.len() - direct;
                    let more = if deeper > 0 {
                        format!(", plus {deeper} further down")
                    } else {
                        String::new()
                    };
                    warnings.push(format!(
                        "⚠ It has {direct} child process{}{more}. Ending only {} will NOT end them: \
                         they keep running, adopted by PID 1 or a 'subreaper' (e.g. systemd --user).",
                        if direct == 1 { "" } else { "es" },
                        t.name
                    ));
                }
                self.mode = Mode::ConfirmEnd(EndBox {
                    target: t,
                    warnings,
                    needs_yes,
                    typed: String::new(),
                    family,
                    show_family: false,
                    service: found.service,
                });
            }
        }
    }

    // Sends SIGTERM to ONE process, after re-checking it's still the same one.
    fn send_term(&mut self, t: Target) {
        if !collector::still_running(t.pid, t.start_time) {
            self.message = Some(format!(
                " ✗ {} ({}) changed or ended while the box was open: nothing was sent",
                t.name, t.pid
            ));
            self.mode = Mode::Normal;
            return;
        }
        match actions::send_signal(t.pid, Signal::Term) {
            Ok(()) => {
                self.mode = Mode::Waiting {
                    targets: vec![t],
                    since: Instant::now(),
                    forced: false,
                }
            }
            Err(e) => {
                self.message = Some(format!(" ✗ {e}"));
                self.mode = Mode::Normal;
            }
        }
    }

    // Ends a family: deepest members first, then (if given) the selected parent last.
    // parent = None → "children only": the selected process keeps running.
    fn end_group(&mut self, family: Vec<(Target, usize)>, parent: Option<Target>) {
        let me = actions::my_uid();
        if let Some((other, _)) = family.iter().find(|(m, _)| me != 0 && m.uid != me) {
            self.message = Some(needs_admin(other)); // nothing was sent to anyone
            self.mode = Mode::Normal;
            return;
        }
        // Safety for EVERY member, before anything is sent: a protected member (needs "yes")
        // refuses the whole family; a blocked member (gone, zombie…) is just skipped.
        let mut members = Vec::new();
        let mut protected = Vec::new();
        for (m, depth) in family {
            match safety::assess(&m, &self.snapshot) {
                Verdict::Block { .. } => {}
                Verdict::Allow {
                    needs_yes: true, ..
                } => protected.push(m.name),
                Verdict::Allow {
                    needs_yes: false, ..
                } => members.push((m, depth)),
            }
        }
        if !protected.is_empty() {
            self.message = Some(protected_family(&protected));
            self.mode = Mode::Normal;
            return;
        }
        members.sort_by(|a, b| b.1.cmp(&a.1)); // deepest first (stable: tree order within a level)
        let mut order: Vec<Target> = members.into_iter().map(|(m, _)| m).collect();
        order.extend(parent); // adds the parent last, or nothing for "children only"

        let mut sent = Vec::new();
        for t in order {
            if !collector::still_running(t.pid, t.start_time) {
                continue;
            }
            if t.paused {
                let _ = actions::send_signal(t.pid, Signal::Cont);
            }
            match actions::send_signal(t.pid, Signal::Term) {
                Ok(()) => sent.push(t),
                Err(e) => self.message = Some(format!(" ⚠ {} ({}): {e}", t.name, t.pid)),
            }
        }
        if sent.is_empty() {
            self.mode = Mode::Normal;
            if self.message.is_none() {
                self.message = Some(" Nothing to end: they had already ended".to_string());
            }
        } else {
            self.mode = Mode::Waiting {
                targets: sent,
                since: Instant::now(),
                forced: false,
            };
        }
    }

    // SIGKILL to every target still alive (they all got SIGTERM from us, so we have the rights).
    fn force(&mut self, targets: Vec<Target>) {
        let alive: Vec<Target> = targets
            .into_iter()
            .filter(|t| collector::still_running(t.pid, t.start_time))
            .collect();
        let mut sent = Vec::new();
        for t in alive {
            match actions::send_signal(t.pid, Signal::Kill) {
                Ok(()) => sent.push(t),
                Err(e) => self.message = Some(format!(" ✗ {} ({}): {e}", t.name, t.pid)),
            }
        }
        self.mode = if sent.is_empty() {
            Mode::Normal
        } else {
            Mode::Waiting {
                targets: sent,
                since: Instant::now(),
                forced: true,
            }
        };
    }

    fn cancel(&mut self) {
        self.mode = Mode::Normal;
        self.message = Some(" Cancelled: nothing was sent".to_string());
    }

    // Asks systemd to stop the whole service: the proper way, with no automatic restart.
    fn stop_service(&mut self, service: Service) {
        self.mode = Mode::Normal;
        self.message = Some(match consequences::stop_service(&service) {
            Ok(()) => format!(
                " ✓ Asked systemd to stop {}: it won't restart",
                service.unit
            ),
            Err(e) => format!(" ✗ Could not stop {}: {e}", service.unit),
        });
        self.refresh_soon();
    }

    fn pause_or_resume(&mut self, t: &Target) {
        if !self.still_same(t) {
            return;
        }
        // Pausing gets the same safety check as ending (LPM itself, its shell, system processes).
        // Resuming is always allowed: it is how a paused process is rescued.
        if !t.paused {
            match safety::assess(t, &self.snapshot) {
                Verdict::Block { message, .. } => {
                    self.message = Some(format!(" ✗ {message}"));
                    return;
                }
                Verdict::Allow {
                    needs_yes: true, ..
                } => {
                    self.message = Some(format!(
                        " ✗ {} ({}) is protected: pausing it could freeze this terminal or the system. Press k to see why",
                        t.name, t.pid
                    ));
                    return;
                }
                Verdict::Allow { .. } => {}
            }
        }
        let (signal, verb) = if t.paused {
            (Signal::Cont, "Resumed")
        } else {
            (Signal::Stop, "Paused")
        };
        self.message = Some(match actions::send_signal(t.pid, signal) {
            Ok(()) => format!(" ✓ {verb} {} ({})", t.name, t.pid),
            Err(e) => format!(" ✗ {e}"),
        });
        self.refresh_soon();
    }

    fn ask_renice(&mut self, delta: i64) {
        let Some(t) = self.selected_target() else {
            return;
        };
        let new_nice = (t.nice + delta).clamp(-20, 19);
        if new_nice == t.nice {
            return; // already at the limit
        }
        if !self.may_act_on(&t) {
            return;
        }
        let root = actions::my_uid() == 0;
        if delta < 0 && !root {
            // Giving MORE priority (lower nice) is root-only, even on your own processes.
            self.message = Some(needs_admin(&t));
            return;
        }
        if delta > 0 && !root {
            self.mode = Mode::ConfirmRenice {
                target: t,
                new_nice,
            }; // one-way for normal users
        } else {
            self.apply_renice(&t, new_nice);
        }
    }

    fn apply_renice(&mut self, t: &Target, new_nice: i64) {
        if !self.still_same(t) {
            return;
        }
        self.message = Some(match actions::set_nice(t.pid, new_nice as i32) {
            Ok(()) => format!(
                " ✓ {} ({}) priority: nice {} → {new_nice}",
                t.name, t.pid, t.nice
            ),
            Err(e) => format!(" ✗ {e}"),
        });
        self.refresh_soon();
    }

    // Is t still the same process (PID + start time)? If not, says so and nothing is sent.
    fn still_same(&mut self, t: &Target) -> bool {
        if collector::still_running(t.pid, t.start_time) {
            return true;
        }
        self.message = Some(format!(
            " ✗ {} ({}) changed or ended: nothing was sent",
            t.name, t.pid
        ));
        self.refresh_soon();
        false
    }

    fn refresh_soon(&mut self) {
        if let Some(earlier) = Instant::now().checked_sub(REFRESH_EVERY) {
            self.last_refresh = earlier;
        }
    }

    // ---- selection, family, sorting, filtering ----

    pub fn selected_process(&self) -> Option<&Process> {
        let row = self.table.selected()?;
        let index = *self.rows.get(row)?;
        self.snapshot.processes.get(index)
    }

    fn target_of(&self, p: &Process) -> Target {
        Target {
            pid: p.pid,
            start_time: p.start_time,
            name: p.name.clone(),
            owner: self.users.name(p.uid),
            uid: p.uid,
            nice: p.nice,
            paused: p.state == ProcState::Stopped,
        }
    }

    fn selected_target(&self) -> Option<Target> {
        self.selected_process().map(|p| self.target_of(p))
    }

    fn family_of(&self, t: &Target) -> Vec<(Target, usize)> {
        let procs = &self.snapshot.processes;
        let map = tree::children_map(procs);
        tree::descendants(procs, &map, t.pid)
            .into_iter()
            .map(|(i, depth)| (self.target_of(&procs[i]), depth))
            .collect()
    }

    fn order_rows(&mut self) {
        let procs = &self.snapshot.processes;
        let filter = self.filter.to_lowercase();
        let group = self.group.as_deref();
        let shown = |p: &Process| in_group(p, group) && matches(p, &filter);
        if self.tree {
            let rows = tree::tree_rows(procs, &shown);
            self.prefixes = rows.iter().map(|(_, pre)| pre.clone()).collect();
            self.rows = rows.into_iter().map(|(i, _)| i).collect();
            return;
        }
        let mut rows: Vec<usize> = (0..procs.len())
            .filter(|&i| shown(&procs[i]))
            .collect();
        rows.sort_by(|&a, &b| {
            let order = compare(&procs[a], &procs[b], self.sort_by);
            let order = if self.descending {
                order.reverse()
            } else {
                order
            };
            order.then(procs[a].pid.cmp(&procs[b].pid))
        });
        self.rows = rows;
        self.prefixes.clear();
    }

    fn reorder(&mut self) {
        self.order_rows();
        self.restore_selection();
    }

    fn move_by(&mut self, delta: i64) {
        if self.rows.is_empty() {
            return;
        }
        let current = self.table.selected().unwrap_or(0) as i64;
        let last = self.rows.len() as i64 - 1;
        self.move_to((current + delta).clamp(0, last) as usize);
    }

    fn move_to(&mut self, row: usize) {
        if self.rows.is_empty() {
            self.table.select(None);
            self.selected = None;
            return;
        }
        self.table.select(Some(row.min(self.rows.len() - 1)));
        self.selected = self.selected_process().map(|p| (p.pid, p.start_time));
    }

    fn restore_selection(&mut self) {
        let found = self.selected.and_then(|(pid, start)| {
            self.rows.iter().position(|&i| {
                let p = &self.snapshot.processes[i];
                p.pid == pid && p.start_time == start
            })
        });
        match found {
            Some(row) => self.table.select(Some(row)),
            None => self.move_to(self.table.selected().unwrap_or(0)),
        }
    }

    // Highlights a PID. false = it isn't in the shown rows (ended, or hidden).
    fn select_pid(&mut self, pid: i32) -> bool {
        match self
            .rows
            .iter()
            .position(|&i| self.snapshot.processes[i].pid == pid)
        {
            Some(row) => {
                self.move_to(row);
                true
            }
            None => false,
        }
    }
}

/// The one refusal sentence for anything that needs root.
pub fn needs_admin(t: &Target) -> String {
    format!(
        " ✗ {} ({}) needs administrator rights: restart LPM as administrator",
        t.name, t.pid
    )
}

/// The refusal when a family has members that need "yes" (nothing is sent).
fn protected_family(names: &[String]) -> String {
    format!(
        " ✗ This family contains protected processes ({}): end them one by one",
        names.join(", ")
    )
}

/// "bash (812)" for one process; "bash (812) and 2 other processes" for a family
/// (the selected process is always last in the list).
pub fn describe(targets: &[Target]) -> String {
    match targets {
        [] => String::new(),
        [only] => format!("{} ({})", only.name, only.pid),
        [rest @ .., main] => format!(
            "{} ({}) and {} other process{}",
            main.name,
            main.pid,
            rest.len(),
            if rest.len() == 1 { "" } else { "es" }
        ),
    }
}
// Adds a point to a graph's history, dropping the oldest when it's full.
fn push_point(history: &mut VecDeque<u64>, value: u64) {
    if history.len() == HISTORY {
        history.pop_front();
    }
    history.push_back(value);
}
/// Exact program name, not a substring: the "sh" group never shows bash or ssh.
fn in_group(p: &Process, group: Option<&str>) -> bool {
    group.is_none_or(|g| p.name == g)
}

fn matches(p: &Process, filter: &str) -> bool {
    filter.is_empty()
        || p.name.to_lowercase().contains(filter)
        || p.command.to_lowercase().contains(filter)
        || p.pid.to_string() == filter
}

fn compare(a: &Process, b: &Process, by: SortBy) -> Ordering {
    match by {
        SortBy::Cpu => a.cpu_percent.total_cmp(&b.cpu_percent),
        SortBy::Mem => a.rss_kb.cmp(&b.rss_kb),
        SortBy::Time => a.cpu_ticks.cmp(&b.cpu_ticks),
        SortBy::Pid => a.pid.cmp(&b.pid),
        SortBy::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    }
}

#[cfg(test)]
mod tests;
