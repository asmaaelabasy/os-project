// Acts on processes: sends signals and changes priority.
use std::io;

/// The signals the LPM can send.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Signal {
    Term, // polite: "please close" (can be caught or ignored)
    Kill, // forced: cannot be caught or ignored
    Stop, // pause: cannot be caught or ignored
    Cont, // resume a paused process
}

impl Signal {
    fn number(self) -> libc::c_int {
        match self {
            Self::Term => libc::SIGTERM,
            Self::Kill => libc::SIGKILL,
            Self::Stop => libc::SIGSTOP,
            Self::Cont => libc::SIGCONT,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Term => "SIGTERM",
            Self::Kill => "SIGKILL",
            Self::Stop => "SIGSTOP",
            Self::Cont => "SIGCONT",
        }
    }
}

/// Sends `signal` to `pid` with the kill() system call.
/// Ok only means "delivered", not "obeyed": the caller checks what happens next.
pub fn send_signal(pid: i32, signal: Signal) -> Result<(), String> {
    // SAFETY: kill() only takes two numbers; it cannot touch our memory.
    let rc = unsafe { libc::kill(pid, signal.number()) };
    if rc == 0 {
        Ok(())
    } else {
        Err(explain_error(io::Error::last_os_error(), signal.name()))
    }
}
/// Sets the nice value (−20 … 19) with the setpriority() system call.
pub fn set_nice(pid: i32, nice: i32) -> Result<(), String> {
    // SAFETY: setpriority() only takes numbers.
    let rc = unsafe { libc::setpriority(libc::PRIO_PROCESS, pid as libc::id_t, nice) };
    if rc == 0 {
        Ok(())
    } else {
        Err(explain_error(
            io::Error::last_os_error(),
            "changing the priority",
        ))
    }
}

/// The effective user ID of the LPM itself (0 = root).
pub fn my_uid() -> u32 {
    // SAFETY: geteuid() takes no arguments and cannot fail.
    unsafe { libc::geteuid() }
}
fn explain_error(error: io::Error, what: &str) -> String {
    match error.raw_os_error() {
        Some(libc::EPERM) => {
            format!(
                "Permission denied: {what} is only allowed on your own processes (or as administrator)"
            )
        }
        Some(libc::EACCES) => {
            "Permission denied: only root can raise a process's priority (lower its nice value)"
                .to_string()
        }
        Some(libc::ESRCH) => "The process no longer exists".to_string(),
        _ => format!("{what} failed: {error}"),
    }
}

#[cfg(test)]
mod tests;
