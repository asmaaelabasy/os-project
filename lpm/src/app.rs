// The state of the interactive screen: the latest data, the selected row,
// and when to refresh. It knows nothing about drawing (that's ui.rs).
use std::time::{Duration, Instant};

use ratatui::crossterm::event::KeyCode;
use ratatui::widgets::TableState;

use crate::collector::{self, Snapshot};
use crate::process::Process;
use crate::users::Users;
use crate::system::{self, SystemInfo};

pub const REFRESH_EVERY: Duration = Duration::from_secs(2);
const PAGE: i64 = 10; // rows moved by PageUp / PageDown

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
    pub fn on_key(&mut self, key: KeyCode) {
        match key {
            KeyCode::Char('q') | KeyCode::Esc => self.running = false,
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
    fn order_rows(&mut self) {
        let procs = &self.snapshot.processes;
        let mut rows: Vec<usize> = (0..procs.len()).collect();
        rows.sort_by(|&a, &b| procs[b].cpu_percent.total_cmp(&procs[a].cpu_percent));
        self.rows = rows;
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