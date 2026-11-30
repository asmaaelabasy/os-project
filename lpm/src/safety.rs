// Checks a target just BEFORE acting on it: should we refuse, or warn?
// This module only reads; it never sends signals (that's actions.rs).
use std::fs;

use crate::app::Target;
use crate::collector::{self, Snapshot};
use crate::process::ProcState;

/// Kernel-thread bit in /proc/<pid>/stat field 9 (called PF_KTHREAD in the kernel).
const PF_KTHREAD: u64 = 0x0020_0000;
/// UID of the special "nobody" account.
const NOBODY_UID: u32 = 65534;
/// UIDs that systemd hands out to services on the fly ("dynamic users").
const DYNAMIC_UIDS: std::ops::RangeInclusive<u32> = 61184..=65519;
const SHELLS: [&str; 6] = ["bash", "sh", "zsh", "fish", "dash", "ksh"];

/// The result of examining a target.
pub enum Verdict {
    /// Don't act. `select` = a PID to highlight instead (e.g. a zombie's parent).
    Block {
        message: String,
        select: Option<i32>,
    },
    /// Acting is allowed; show these warnings. `needs_yes` = the user must type "yes".
    Allow {
        warnings: Vec<String>,
        needs_yes: bool,
    },
}

pub fn assess(t: &Target, snap: &Snapshot) -> Verdict {
    // 1. Is it still the same process?
    let Some(now) = collector::fresh(t.pid) else {
        return block(format!(
            "{} ({}) has already ended: nothing was sent",
            t.name, t.pid
        ));
    };
    if now.start_time != t.start_time {
        return block(format!(
            "PID {} now belongs to a different process: nothing was sent",
            t.pid
        ));
    }

    // 2. A zombie has already finished; only its parent can clean it up.
    if now.state == ProcState::Zombie {
        return Verdict::Block {
            message: format!(
                "{} ({}) has already finished (zombie), so signals can't affect it. \
                 Its parent {} ({}) hasn't collected it: end the parent instead (now highlighted)",
                t.name,
                t.pid,
                name_of(snap, now.ppid),
                now.ppid
            ),
            select: Some(now.ppid),
        };
    }

    // 3. LPM itself.
    let me = std::process::id() as i32;
    if t.pid == me {
        return block("This is LPM itself: press q to quit".to_string());
    }

    let mut warnings = Vec::new();
    let mut needs_yes = false;

    // 4. Paused: a polite SIGTERM would wait until it resumes.
    if now.state == ProcState::Stopped {
        warnings.push(
            "⚠ It is paused: a polite request would wait until it resumes. Press r to resume, then end it."
                .to_string(),
        );
    }

    // 5. LPM's own shell/terminal, or another interactive shell.
    if ancestors(snap, me).contains(&t.pid) {
        warnings.push(
            "🔒 This is running LPM itself (its shell or terminal): ending it closes this terminal and LPM."
                .to_string(),
        );
        needs_yes = true;
    } else if is_interactive_shell(&t.name, &command_of(snap, t.pid)) {
        warnings.push(
            "⚠ Interactive terminal shell: ending it closes that terminal tab and everything in it. \
             Shells ignore the polite request, so it would need forcing."
                .to_string(),
        );
    }

    // 6. System process.
    if let Some(reason) = system_reason(t, now.flags, &read_cgroup(t.pid), first_normal_uid()) {
        warnings.push(format!(
            "🔒 System process ({reason}): ending it may disrupt the operating system."
        ));
        needs_yes = true;
    }

    Verdict::Allow {
        warnings,
        needs_yes,
    }
}

fn block(message: String) -> Verdict {
    Verdict::Block {
        message,
        select: None,
    }
}

fn name_of(snap: &Snapshot, pid: i32) -> String {
    snap.processes
        .iter()
        .find(|p| p.pid == pid)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "?".to_string())
}

fn command_of(snap: &Snapshot, pid: i32) -> String {
    snap.processes
        .iter()
        .find(|p| p.pid == pid)
        .map(|p| p.command.clone())
        .unwrap_or_default()
}

/// LPM's chain of parents (its shell, terminal, editor...), stopping before PID 1.
fn ancestors(snap: &Snapshot, start: i32) -> Vec<i32> {
    let mut chain = Vec::new();
    let mut pid = start;
    while let Some(p) = snap.processes.iter().find(|p| p.pid == pid) {
        if p.ppid <= 1 || chain.contains(&p.ppid) {
            break; // reached PID 1, or a loop (shouldn't happen, but never loop forever)
        }
        chain.push(p.ppid);
        pid = p.ppid;
    }
    chain
}

/// A shell used as a terminal: only options, no script (e.g. "-bash", "bash --init-file …").
/// "bash -c '…'" runs a command and is NOT a terminal shell.
fn is_interactive_shell(name: &str, command: &str) -> bool {
    if !SHELLS.contains(&name) {
        return false;
    }
    if command.contains("--init-file") || command.contains("--rcfile") {
        return true;
    }
    command
        .split_whitespace()
        .skip(1)
        .all(|arg| arg.starts_with('-'))
        && !command.contains(" -c ")
}

/// CHANGED: why this is a system process, from kernel facts first, the owner's UID last.
/// `first_normal` = where human users start on THIS system (UID_MIN).
fn system_reason(t: &Target, flags: u64, cgroup: &str, first_normal: u32) -> Option<String> {
    if t.pid == 1 {
        return Some("PID 1, the first process: everything else depends on it".to_string());
    }
    if flags & PF_KTHREAD != 0 {
        return Some("a kernel thread".to_string());
    }
    if let Some(service) = system_service(cgroup) {
        return Some(format!("part of {service}"));
    }
    if t.uid < first_normal || t.uid == NOBODY_UID || DYNAMIC_UIDS.contains(&t.uid) {
        return Some(format!("owned by the system account {}", t.owner));
    }
    None
}

/// "0::/system.slice/cron.service" → Some("cron.service"); anything else → None.
fn system_service(cgroup: &str) -> Option<String> {
    let path = cgroup.lines().find_map(|line| line.strip_prefix("0::"))?;
    if !path.starts_with("/system.slice/") {
        return None;
    }
    path.split('/')
        .find(|part| part.ends_with(".service"))
        .map(str::to_string)
}

fn read_cgroup(pid: i32) -> String {
    fs::read_to_string(format!("/proc/{pid}/cgroup")).unwrap_or_default()
}

/// NEW: the first UID for human users on this system, from /etc/login.defs (UID_MIN).
/// Falls back to 1000 (the usual default) if the file or line is missing.
fn first_normal_uid() -> u32 {
    let text = fs::read_to_string("/etc/login.defs").unwrap_or_default();
    parse_uid_min(&text).unwrap_or(1000)
}

/// NEW: finds a line like "UID_MIN   1000". Commented lines ("#…") never match.
fn parse_uid_min(text: &str) -> Option<u32> {
    for line in text.lines() {
        let mut words = line.split_whitespace();
        if words.next() == Some("UID_MIN") {
            return words.next()?.parse().ok();
        }
    }
    None
}

#[cfg(test)]
mod tests;
