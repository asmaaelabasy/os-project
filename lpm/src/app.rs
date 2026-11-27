// The state of the interactive screen: data, selection, sorting, filter,
// and which "mode" we are in (normal, typing a filter, a confirmation box...).
use std::cmp::Ordering;
use std::time::{Duration, Instant};

use ratatui::crossterm::event::KeyCode;
use ratatui::widgets::TableState;

use crate::actions::{self, Signal};
use crate::collector::{self, Snapshot};
use crate::process::{ProcState, Process};
use crate::system::{self, SystemInfo};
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

/// What the next key press means. Exactly one mode is active at a time.
#[derive(Debug, Clone, PartialEq)]
pub enum Mode {
    Normal,
    Filtering,                                                 // typing after `/`
    ConfirmEnd(Target),                                        // the "End …?" box
    Waiting { target: Target, since: Instant, forced: bool }, // signal sent, waiting for it to end
    ConfirmForce(Target),                                      // it ignored SIGTERM: "Force it?"
    ConfirmRenice { target: Target, new_nice: i64 },          // warning before an irreversible renice
}

pub struct App {
    pub snapshot: Snapshot,       // latest reading, with CPU % filled in
    pub system: SystemInfo,       // memory, load average, uptime (header)
    pub rows: Vec<usize>,         // display order: indexes into snapshot.processes
    pub table: TableState,        // which row is highlighted
    selected: Option<(i32, u64)>, // the highlighted process, by (PID, start time)
    pub users: Users,
    pub last_refresh: Instant,
    pub running: bool,
    pub refresh_error: Option<String>,
    pub sort_by: SortBy,
    pub descending: bool,
    pub filter: String,
    pub mode: Mode,
    pub message: Option<String>, // result of the last action, for the status line
}

impl App {
    /// Two quick readings, so CPU % is correct on the very first screen.
    pub fn new(users: Users) -> std::io::Result<App> {
        let first = collector::load()?;
        std::thread::sleep(Duration::from_millis(500));
        let mut snapshot = collector::load()?;
        collector::calculate_cpu(&first, &mut snapshot);

        let mut app = App {
            snapshot,
            system: system::load(),
            rows: Vec::new(),
            table: TableState::default(),
            selected: None,
            users,
            last_refresh: Instant::now(),
            running: true,
            refresh_error: None,
            sort_by: SortBy::Cpu,
            descending: true,
            filter: String::new(),
            mode: Mode::Normal,
            message: None,
        };
        app.order_rows();
        app.move_to(0);
        Ok(app)
    }

    /// New reading of /proc; keeps the highlight on the same process.
    pub fn refresh(&mut self) {
        self.system = system::load();
        match collector::load() {
            Ok(mut current) => {
                collector::calculate_cpu(&self.snapshot, &mut current);
                self.snapshot = current;
                self.order_rows();
                self.restore_selection();
                self.refresh_error = None;
            }
            Err(e) => {
                self.refresh_error =
                    Some(format!(" ⚠ Refresh failed ({e}): showing the previous data"));
            }
        }
        self.last_refresh = Instant::now();
    }

    /// Called on every pass of the main loop. Returns true if the screen should be redrawn.
    /// While waiting for a process to end, it checks whether it has ended or timed out.
    pub fn tick(&mut self) -> bool {
        let Mode::Waiting { target, since, forced } = self.mode.clone() else {
            return false;
        };
        if !collector::still_running(target.pid, target.start_time) {
            let how = if forced { "ended (forced with SIGKILL)" } else { "closed politely" };
            self.message = Some(format!(
                " ✓ {} ({}) {how} after {:.1} s",
                target.name,
                target.pid,
                since.elapsed().as_secs_f64()
            ));
            self.mode = Mode::Normal;
            self.refresh_soon();
        } else if since.elapsed() >= GRACE {
            if forced {
                self.message = Some(format!(
                    " ⚠ {} ({}) is still there after SIGKILL: it may be waiting for the disk (state D)",
                    target.name, target.pid
                ));
                self.mode = Mode::Normal;
            } else {
                self.mode = Mode::ConfirmForce(target);
            }
        }
        true // waiting: redraw so the countdown updates
    }

    /// Reacts to one key press. The current mode decides what the key means.
    pub fn on_key(&mut self, key: KeyCode) {
        // clone(): we look at the mode while the handlers may replace it.
        match self.mode.clone() {
            Mode::Normal => self.key_normal(key),
            Mode::Filtering => self.key_filtering(key),
            Mode::ConfirmEnd(target) => self.key_confirm_end(key, target),
            Mode::Waiting { target, forced, .. } => self.key_waiting(key, target, forced),
            Mode::ConfirmForce(target) => self.key_confirm_force(key, target),
            Mode::ConfirmRenice { target, new_nice } => {
                self.key_confirm_renice(key, target, new_nice)
            }
        }
    }

    fn key_normal(&mut self, key: KeyCode) {
        match key {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('/') => self.mode = Mode::Filtering,
            KeyCode::Esc => {
                self.filter.clear();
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
            KeyCode::Char('k') => {
                if let Some(t) = self.allowed_target("end") {
                    self.mode = Mode::ConfirmEnd(t);
                }
            }
            KeyCode::Char('p') => {
                if let Some(t) = self.allowed_target("pause") {
                    self.pause_or_resume(&t);
                }
            }
            KeyCode::Char('+') => self.ask_renice(1),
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
            KeyCode::Char(c) => self.filter.push(c),
            KeyCode::Backspace => {
                self.filter.pop();
            }
            KeyCode::Enter => self.mode = Mode::Normal, // keep the filter
            KeyCode::Esc => {
                self.filter.clear();
                self.mode = Mode::Normal;
            }
            _ => return,
        }
        self.reorder();
    }

    fn key_confirm_end(&mut self, key: KeyCode, t: Target) {
        match key {
            KeyCode::Enter => match actions::send_signal(t.pid, Signal::Term) {
                Ok(()) => {
                    self.mode = Mode::Waiting { target: t, since: Instant::now(), forced: false }
                }
                Err(e) => {
                    self.message = Some(format!(" ✗ {e}"));
                    self.mode = Mode::Normal;
                }
            },
            KeyCode::Char('p') => {
                self.mode = Mode::Normal;
                self.pause_or_resume(&t);
            }
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.message = Some(" Cancelled: nothing was sent".to_string());
            }
            _ => {}
        }
    }

    fn key_waiting(&mut self, key: KeyCode, t: Target, forced: bool) {
        match key {
            KeyCode::Char('f') if !forced => self.force(t),
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.message = Some(format!(
                    " Stopped waiting: {} ({}) may still be running",
                    t.name, t.pid
                ));
            }
            _ => {}
        }
    }

    fn key_confirm_force(&mut self, key: KeyCode, t: Target) {
        match key {
            KeyCode::Char('f') => self.force(t),
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.message = Some(format!(" Left running: {} ({})", t.name, t.pid));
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

    // The selected process as a Target, but only if we're allowed to act on it.
    // Checking the owner BEFORE sending anything gives a clear message instead of a bare error.
    fn allowed_target(&mut self, verb: &str) -> Option<Target> {
        let t = self.selected_target()?;
        let me = actions::my_uid();
        if me != 0 && t.uid != me {
            self.message = Some(format!(
                " ✗ {} ({}) belongs to {}: you can't {verb} it without sudo",
                t.name, t.pid, t.owner
            ));
            return None;
        }
        Some(t)
    }

    fn pause_or_resume(&mut self, t: &Target) {
        let (signal, verb) = if t.paused { (Signal::Cont, "Resumed") } else { (Signal::Stop, "Paused") };
        self.message = Some(match actions::send_signal(t.pid, signal) {
            Ok(()) => format!(" ✓ {verb} {} ({})", t.name, t.pid),
            Err(e) => format!(" ✗ {e}"),
        });
        self.refresh_soon();
    }

    fn force(&mut self, t: Target) {
        match actions::send_signal(t.pid, Signal::Kill) {
            Ok(()) => self.mode = Mode::Waiting { target: t, since: Instant::now(), forced: true },
            Err(e) => {
                self.message = Some(format!(" ✗ {e}"));
                self.mode = Mode::Normal;
            }
        }
    }

    fn ask_renice(&mut self, delta: i64) {
        let Some(t) = self.allowed_target("change the priority of") else { return };
        let new_nice = (t.nice + delta).clamp(-20, 19);
        if new_nice == t.nice {
            return; // already at the limit
        }
        if delta > 0 && actions::my_uid() != 0 {
            // Nicer is one-way for normal users: warn first.
            self.mode = Mode::ConfirmRenice { target: t, new_nice };
        } else {
            self.apply_renice(&t, new_nice);
        }
    }

    fn apply_renice(&mut self, t: &Target, new_nice: i64) {
        self.message = Some(match actions::set_nice(t.pid, new_nice as i32) {
            Ok(()) => format!(" ✓ {} ({}) priority: nice {} → {new_nice}", t.name, t.pid, t.nice),
            Err(e) => format!(" ✗ {e}"),
        });
        self.refresh_soon();
    }

    // Make the next loop pass refresh immediately, so the table shows the result.
    fn refresh_soon(&mut self) {
        if let Some(earlier) = Instant::now().checked_sub(REFRESH_EVERY) {
            self.last_refresh = earlier;
        }
    }

    // ---- selection, sorting, filtering ----

    /// The process under the highlight, if any.
    pub fn selected_process(&self) -> Option<&Process> {
        let row = self.table.selected()?;
        let index = *self.rows.get(row)?;
        self.snapshot.processes.get(index)
    }

    fn selected_target(&self) -> Option<Target> {
        let p = self.selected_process()?;
        Some(Target {
            pid: p.pid,
            start_time: p.start_time,
            name: p.name.clone(),
            owner: self.users.name(p.uid),
            uid: p.uid,
            nice: p.nice,
            paused: p.state == ProcState::Stopped,
        })
    }

    // Filter, then sort by the chosen column. Ties are ordered by PID so rows don't jump.
    fn order_rows(&mut self) {
        let procs = &self.snapshot.processes;
        let filter = self.filter.to_lowercase();
        let mut rows: Vec<usize> = (0..procs.len())
            .filter(|&i| matches(&procs[i], &filter))
            .collect();
        rows.sort_by(|&a, &b| {
            let order = compare(&procs[a], &procs[b], self.sort_by);
            let order = if self.descending { order.reverse() } else { order };
            order.then(procs[a].pid.cmp(&procs[b].pid))
        });
        self.rows = rows;
    }

    // After changing the filter or the sort: rebuild the order, keep the same process highlighted.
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

    // After a refresh: find the same (PID, start time) again. If it ended, stay on the same row number.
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
}

// Does this process match the filter (already lower-case)? An empty filter matches everything.
fn matches(p: &Process, filter: &str) -> bool {
    filter.is_empty()
        || p.name.to_lowercase().contains(filter)
        || p.command.to_lowercase().contains(filter)
        || p.pid.to_string() == filter
}

// The natural (ascending) order for one column. The caller reverses it for ▼.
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