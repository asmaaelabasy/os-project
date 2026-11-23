// The state of the interactive screen: the latest data, the selected row,
// and when to refresh. It knows nothing about drawing (that's ui.rs).
use std::time::{Duration, Instant};

use ratatui::crossterm::event::KeyCode;
use ratatui::widgets::TableState;
use std::cmp::Ordering; // enum ordering in rust (less than, equal, greater than)
use crate::collector::{self, Snapshot};
use crate::process::Process;
use crate::users::Users;
use crate::system::{self, SystemInfo};

pub const REFRESH_EVERY: Duration = Duration::from_secs(2);
const PAGE: i64 = 10; // rows moved by PageUp / PageDown

// Which column the table is sorted by. `s` moves to the next one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SortBy {
    //The five sortable columns
    Cpu,
    Mem,
    Time,
    Pid,
    Name,
}

impl SortBy {
    fn next(self) -> SortBy {//The order s cycles through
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
pub struct App {
    pub snapshot: Snapshot,       // latest reading, with CPU % filled in
    pub system: SystemInfo,       // memory, load average, uptime (for the header)
    pub rows: Vec<usize>,         // display order: indexes into snapshot.processes, busiest first
    pub table: TableState,        // which row is highlighted
    selected: Option<(i32, u64)>, // the highlighted process, by (PID, start time)
    pub users: Users,
    pub last_refresh: Instant,
    pub running: bool,
    pub refresh_error: Option<String>, // set when re-reading /proc fails; None when fine
    pub sort_by: SortBy,
    pub descending: bool,      // true = (highest / Z first)
    pub filter: String,        // text typed after `/`; empty = show everything
    pub editing_filter: bool,  // true while the user is typing the filter
}

impl App {
    /// First reading of /proc. CPU % is 0 until the first refresh (it needs two readings).
    pub fn new(users: Users) -> std::io::Result<App> {
                // Two quick readings, so CPU % is correct on the very first screen.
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
            editing_filter: false,
        };
        app.order_rows();
        app.move_to(0);
        Ok(app)
    }

    /// Reads /proc again, computes CPU % against the previous reading,
    /// and keeps the highlight on the SAME process even if it moved in the list.
    pub fn refresh(&mut self) {
        self.system = system::load(); // NEW: memory, load average, uptime for the header
        match collector::load() {
            Ok(mut current) => {
                collector::calculate_cpu(&self.snapshot, &mut current);
                self.snapshot = current;
                self.order_rows();
                self.restore_selection();
                self.refresh_error = None; // fine again
            }
            Err(e) => {
                // Never silent: keep the old data on screen, and say so.
                self.refresh_error = Some(format!(" Refresh failed ({e}): showing the previous data"));
            }
        }
                self.last_refresh = Instant::now();
    }

    /// Reacts to one key press.
    /// Reacts to one key press. While typing a filter, keys edit the filter text.
    pub fn on_key(&mut self, key: KeyCode) {
        if self.editing_filter {
            match key {
                KeyCode::Char(c) => self.filter.push(c),
                KeyCode::Backspace => {
                    self.filter.pop();
                }
                KeyCode::Enter => self.editing_filter = false, // keep the filter
                KeyCode::Esc => {
                    self.filter.clear(); // cancel the filter
                    self.editing_filter = false;
                }
                _ => return,
            }
            self.reorder(); // the table shrinks or grows as you type
            return;
        }

        match key {
            KeyCode::Char('q') => self.running = false,
            KeyCode::Char('/') => self.editing_filter = true,
            KeyCode::Esc => {
                self.filter.clear();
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
            KeyCode::Down => self.move_by(1),
            KeyCode::Up => self.move_by(-1),
            KeyCode::PageDown => self.move_by(PAGE),
            KeyCode::PageUp => self.move_by(-PAGE),
            KeyCode::Home => self.move_to(0),
            KeyCode::End => self.move_to(self.rows.len().saturating_sub(1)),
            _ => {}
        }
    }
    /// The process under the highlight, if any.
    pub fn selected_process(&self) -> Option<&Process> {
        let row = self.table.selected()?;
        let index = *self.rows.get(row)?;
        self.snapshot.processes.get(index)
    }

    // Busiest first. Stores indexes, so the processes themselves are not copied.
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