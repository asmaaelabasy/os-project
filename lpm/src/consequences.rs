// What ending a process would affect OUTSIDE itself: a service that restarts it,
// network ports it serves, and files it is writing.
// Reads /proc only (plus `systemctl show`/`stop`). Never sends signals itself.
use std::collections::HashSet;
use std::fs;
use std::process::Command;

const MAX_FILES_SHOWN: usize = 5;
/// Socket states in /proc/net/*: a TCP server waits in LISTEN; a UDP server stays "not connected".
const TCP_LISTEN: &str = "0A";
const UDP_UNCONNECTED: &str = "07";

/// A systemd service that a process belongs to.
#[derive(Debug, Clone, PartialEq)]
pub struct Service {
    pub unit: String,   // e.g. "lpm-demo.service"
    pub user: bool,     // true = a user service (systemctl --user, no sudo)
    pub can_stop: bool, // true → the End box offers [s] / "stop"
    pub owner: String,  // user name of the process (whose manager runs a user service)
}

/// Everything assess() found: sentences for the box, and the service (so the box can offer [s]).
pub struct Findings {
    pub warnings: Vec<String>,
    pub service: Option<Service>,
}

/// One open file or connection of a process.
struct OpenFile {
    target: String, // where /proc/<pid>/fd/<n> points: a path, "socket:[…]", "pipe:[…]"…
    writable: bool, // opened for writing (write-only or read-write)
}

/// What ending this process would affect. `owner` = the process owner's user name.
pub fn assess(pid: i32, owner: &str) -> Findings {
    let mut warnings = Vec::new();

    // 1. A systemd service?
    let cgroup = fs::read_to_string(format!("/proc/{pid}/cgroup")).unwrap_or_default();
    let service = service_of(&cgroup).map(|(unit, user)| Service {
        can_stop: user || crate::actions::my_uid() == 0,
        unit,
        user,
        owner: owner.to_string(),
    });
    if let Some(s) = &service {
        let restart = restart_policy(s);
        warnings.push(service_warning(&s.unit, restart.as_deref(), s.can_stop));
    }

    // 2 and 3. Ports and files, from its open file list.
    match open_files(pid) {
        None => warnings.push(
            "⚠ Can't check its open files and network connections (no permission to read them)."
                .to_string(),
        ),
        Some(files) => {
            let inodes: HashSet<u64> = files
                .iter()
                .filter_map(|f| socket_inode(&f.target))
                .collect();
            let tcp = ports_of(pid, &inodes, ["tcp", "tcp6"], TCP_LISTEN);
            if !tcp.is_empty() {
                warnings.push(format!(
                    "⚠ It's listening on port {} (TCP): programs connected to it will lose their connection.",
                    port_list(&tcp)
                ));
            }
            let udp = ports_of(pid, &inodes, ["udp", "udp6"], UDP_UNCONNECTED);
            if !udp.is_empty() {
                warnings.push(format!(
                    "⚠ It's receiving on UDP port {}: programs sending to it will get no answer.",
                    port_list(&udp)
                ));
            }

            let writing = written_paths(&files);
            if !writing.is_empty() {
                let shown: Vec<String> = writing
                    .iter()
                    .take(MAX_FILES_SHOWN)
                    .map(|p| short_path(p))
                    .collect();
                let more = writing.len().saturating_sub(MAX_FILES_SHOWN);
                let tail = if more > 0 {
                    format!(" and {more} more")
                } else {
                    String::new()
                };
                warnings.push(format!(
                    "⚠ It has {} file{} open for writing: {}{tail}. Ending it may lose unsaved data.",
                    writing.len(),
                    if writing.len() == 1 { "" } else { "s" },
                    shown.join(", ")
                ));
            }
        }
    }
    Findings { warnings, service }
}

// ---- services ----

/// "0::/system.slice/cron.service" → ("cron.service", false: a system service)
/// "0::/user.slice/…/user@1000.service/app.slice/lpm-demo.service" → ("lpm-demo.service", true)
fn service_of(cgroup: &str) -> Option<(String, bool)> {
    let path = cgroup.lines().find_map(|line| line.strip_prefix("0::"))?;
    let unit = path
        .rsplit('/')
        .find(|part| part.ends_with(".service") && !part.starts_with("user@"))?;
    Some((unit.to_string(), path.contains("/user@")))
}

/// `systemctl` aimed at the manager that runs this service.
fn systemctl(s: &Service) -> Command {
    let mut cmd = Command::new("systemctl");
    cmd.args(manager_args(
        s.user,
        crate::actions::my_uid() == 0,
        &s.owner,
    ));
    cmd
}

/// A user service lives in its owner's own manager. As root, plain `--user` would reach
/// ROOT's manager, so name the owner's: --machine=<owner>@.
fn manager_args(user: bool, root: bool, owner: &str) -> Vec<String> {
    match (user, root) {
        (false, _) => Vec::new(),
        (true, true) => vec!["--user".into(), format!("--machine={owner}@")],
        (true, false) => vec!["--user".into()],
    }
}

/// Asks systemd for the unit's Restart= setting ("always", "on-failure", "no"…).
fn restart_policy(s: &Service) -> Option<String> {
    let out = systemctl(s)
        .args(["show", &s.unit, "-p", "Restart", "--value"])
        .output()
        .ok()?;
    let value = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !value.is_empty()).then_some(value)
}

/// The box's sentence. It points to KEYS, never to commands the user would have to type.
fn service_warning(unit: &str, restart: Option<&str>, can_stop: bool) -> String {
    let how = if can_stop {
        "Press s to stop the whole service properly."
    } else {
        "Stopping the whole service needs administrator rights: restart LPM as administrator."
    };
    match restart {
        Some(r) if r != "no" => format!(
            "⚠ Part of {unit}, which systemd restarts automatically (Restart={r}): \
             ending only this process may just restart it. {how}"
        ),
        _ => format!("⚠ Part of {unit}, managed by systemd. {how}"),
    }
}

/// Asks systemd to stop the whole service (all its processes; no restart).
/// --no-block: don't wait here (the screen keeps working).
/// --no-ask-password: never ask for a password inside the TUI (rights are decided at launch).
pub fn stop_service(s: &Service) -> Result<(), String> {
    let out = systemctl(s)
        .args(["--no-block", "--no-ask-password", "stop", &s.unit])
        .output()
        .map_err(|e| format!("could not run systemctl: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("Stopping {} needs administrator rights", s.unit))
    }
}

// ---- open files ----

/// Lists /proc/<pid>/fd. None if it can't be read (another user's process, or it ended).
fn open_files(pid: i32) -> Option<Vec<OpenFile>> {
    let entries = fs::read_dir(format!("/proc/{pid}/fd")).ok()?;
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let fd = entry.file_name().to_string_lossy().to_string();
        let Ok(link) = fs::read_link(entry.path()) else {
            continue; // closed while we were looking
        };
        let flags = fs::read_to_string(format!("/proc/{pid}/fdinfo/{fd}"))
            .ok()
            .and_then(|text| parse_flags(&text));
        files.push(OpenFile {
            target: link.to_string_lossy().to_string(),
            writable: flags.is_some_and(is_writable),
        });
    }
    Some(files)
}

/// "flags:\t0100001" in fdinfo → 0o100001 (the number is written in octal).
fn parse_flags(fdinfo: &str) -> Option<u32> {
    let value = fdinfo
        .lines()
        .find_map(|line| line.strip_prefix("flags:"))?;
    u32::from_str_radix(value.trim(), 8).ok()
}

/// The lowest two bits are the access mode: 0 = read-only, 1 = write-only, 2 = read+write.
fn is_writable(flags: u32) -> bool {
    flags & 0o3 != 0
}

/// Regular files opened for writing (no terminals, /dev/null, pipes or sockets), without duplicates.
fn written_paths(files: &[OpenFile]) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for f in files.iter().filter(|f| f.writable) {
        let real_file = f.target.starts_with('/')
            && !f.target.starts_with("/dev/")
            && !f.target.starts_with("/proc/")
            && !f.target.starts_with("/sys/");
        if real_file && !paths.contains(&f.target) {
            paths.push(f.target.clone());
        }
    }
    paths
}

/// Long paths keep only their last folder and file name: "…/20261127T123954/remoteTelemetry.log".
fn short_path(path: &str) -> String {
    const MAX: usize = 50;
    if path.chars().count() <= MAX {
        return path.to_string();
    }
    let parts: Vec<&str> = path.rsplit('/').take(2).collect(); // [file, its folder]
    match parts.as_slice() {
        [file, folder] => format!("…/{folder}/{file}"),
        _ => path.to_string(),
    }
}

// ---- network ----

/// "socket:[123456]" → 123456
fn socket_inode(target: &str) -> Option<u64> {
    target
        .strip_prefix("socket:[")?
        .strip_suffix(']')?
        .parse()
        .ok()
}

/// The ports where this process waits for others: its socket inodes, matched in two tables
/// (IPv4 and IPv6) in the given state. /proc/<pid>/net/ shows the network namespace of the
/// PROCESS (a container's, for example); /proc/net/ would show LPM's own.
fn ports_of(pid: i32, inodes: &HashSet<u64>, tables: [&str; 2], state: &str) -> Vec<u16> {
    if inodes.is_empty() {
        return Vec::new();
    }
    let mut ports = Vec::new();
    for table in tables {
        // Missing or unreadable (process ended, no IPv6): nothing found there, not an error.
        let text = fs::read_to_string(format!("/proc/{pid}/net/{table}")).unwrap_or_default();
        ports.extend(parse_listening(&text, inodes, state));
    }
    ports.sort_unstable();
    ports.dedup();
    ports
}

fn port_list(ports: &[u16]) -> String {
    let list: Vec<String> = ports.iter().map(|p| p.to_string()).collect();
    list.join(", ")
}

/// One line per socket: column 1 = local address:port (hex), column 3 = state, column 9 = inode.
/// Same layout for tcp, tcp6, udp and udp6. Port 0 = not bound to a port yet: skipped.
fn parse_listening(text: &str, inodes: &HashSet<u64>, state: &str) -> Vec<u16> {
    text.lines()
        .skip(1) // the header line
        .filter_map(|line| {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if *cols.get(3)? != state {
                return None;
            }
            let inode: u64 = cols.get(9)?.parse().ok()?;
            if !inodes.contains(&inode) {
                return None;
            }
            let port_hex = cols.get(1)?.rsplit(':').next()?;
            u16::from_str_radix(port_hex, 16).ok().filter(|&port| port != 0)
        })
        .collect()
}

#[cfg(test)]
mod tests;
