# LPM

A Linux process manager for the terminal, written in Rust.

LPM lists every process on the machine and refreshes every 2 seconds. It can end, pause or re-prioritise a process. Before it ends anything, it checks what that would affect: a service that will restart it, network ports it serves, files it is writing, child processes left behind.

LPM reads everything from `/proc`. It needs Linux, and nothing else is installed with it.

## Deliverables

| Deliverable | Where |
|---|---|
| Source code | [src/](src/) (Rust, one module per file; unit tests in `src/<module>/tests.rs`) |
| Build and run instructions | This file: [Quick start](#quick-start), [Build from source](#build-from-source), [Run](#run) |
| Stand-alone executable | `lpm-0.1.0-linux-x86_64.tar.gz`: one compiled program. It needs only the system C library (glibc), no Rust and no other packages. Build it with `packaging/build-release.sh` (see [Build the release package](#build-the-release-package)) |
| Test scripts | [run_tests.sh](run_tests.sh), [bench.sh](bench.sh), [lab.sh](lab.sh) (see [Testing](#testing)) |

## Requirements

| To | You need |
|---|---|
| Run the executable | Linux on x86_64, glibc the same as or newer than the build machine's (`ldd --version`), a terminal (80 × 24 characters or larger recommended) |
| Build from source | The above, plus Rust 1.88 or newer (`cargo --version`). Install it from <https://rustup.rs> |
| Use administrator mode | `sudo` rights on the machine |

Windows users can run LPM inside WSL 2 (for example Ubuntu).

## Quick start

With the release package:

```sh
tar xzf lpm-0.1.0-linux-x86_64.tar.gz
cd lpm
sudo ./install.sh      # copies the program to /usr/local/bin/lpm
lpm                    # start it, then choose normal user or administrator
```

From source:

```sh
git clone https://github.com/asmaaelabasy/os-project.git
cd os-project/lpm
cargo build --release
./target/release/lpm --user
```

Press `h` inside LPM for help and `q` to quit.

## Features

### Standard features and what LPM adds

LPM covers what Linux users expect from `top` and `htop`. On top of that, it adds features that explain the system and protect it from mistakes.

**Standard features (as in `top` and `htop`)**

| Feature | In LPM |
|---|---|
| Process list with PID, user, priority, nice, state, CPU %, memory %, resident memory, CPU time, command | Processes view, refreshed every 2 seconds |
| CPU, memory and swap bars, a bar per core, task counts, load average, uptime | System Info panel |
| Sort by any column, reverse the order | `s` / `S` |
| Filter by name or PID | `/` |
| Parent/child tree | `t` |
| End a process (SIGTERM, SIGKILL) | `k`, then `f` to force |
| Pause and resume (SIGSTOP, SIGCONT) | `p` |
| Change priority (nice) | `=` / `-` |
| One-shot text output for scripts | `lpm --once` (like `top -b -n 1`) |

**What LPM adds**

| Feature | What it does |
|---|---|
| **Checks before ending a process** | Before any signal is sent, LPM shows what would be affected: a systemd service that will restart the process, TCP/UDP ports it serves, files it has open for writing, and child processes that would be left behind. |
| **Refuses dangerous or wrong targets** | It won't end LPM itself, a process that has already ended, or a PID now reused by a different program. For PID 1, kernel threads, system processes and LPM's own shell or terminal, you must type `yes`. |
| **Clear handling of zombies** | Instead of sending a signal that a zombie ignores, LPM points to the parent, which is the only process that can clear it. |
| **Stop the service instead** | When systemd would just restart the process, `s` stops the whole service. |
| **End a whole process family** | `t` ends the children deepest first, then the parent. `c` ends only the children. |
| **Ending in two steps** | SIGTERM first with a 5-second countdown, and SIGKILL only if the process is still there. |
| **Groups view** | One row per program, with its total CPU and memory (`python3: 3 processes, 320 MB`). |
| **Performance view** | 10 minutes of history graphs for CPU, each core, memory (in use, cache, free) and network (received, sent). |
| **Alerts view** | Flags memory almost full, programs waiting for CPU or memory, a process very busy for over a minute, and zombies. `Enter` jumps to the process. |
| **Rights chosen once, safely** | Normal user or administrator is chosen at start. The password is typed inside LPM, never shown or placed on a command line, and wiped from memory after use. |
| **Reports what it couldn't read** | The System Info panel counts processes that were unreadable or vanished during a refresh, so the list is never silently incomplete. |
| **Built-in help** | `h` explains every key and what each state and number means. |

### Four views

Press `Tab`, or `1` to `4`:

| View | What it shows |
|---|---|
| **1 Processes** | Every process: PID, user, priority, nice, state, CPU %, memory %, memory in KB, CPU time, command. Switch between a sorted list and a **tree** (each process under its parent). |
| **2 Groups** | One row per program (`python3: 3 processes, 320 MB`), busiest first. `Enter` lists exactly that program's processes. |
| **3 Performance** | History graphs for CPU, each core, memory (in use, cache, free) and network (received, sent), over the last 10 minutes. |
| **4 Alerts** | Memory almost full, programs waiting for CPU or memory, a process very busy for over a minute, zombie processes. `Enter` jumps to the process concerned. |

A **System Info** panel above every view shows CPU, memory and swap bars, a bar per core, the number of tasks in each state, load average and uptime.

The Processes view:

![The LPM Processes view](screenshots/processes-view.png)

### Find a process

- `/` filters by name, command line or exact PID, as you type.
- `s` changes the sort column (CPU %, memory, CPU time, PID, name). `S` reverses the order.
- `t` switches between the list and the tree.

The highlight stays on the same process across refreshes, even when the rows move.

### End a process safely

`k` opens an **End** box. Before anything is sent, LPM checks the process and tells you what would happen.

- **It refuses** when the target is LPM itself, a process that has already ended, or a PID now used by a different program. For a zombie, it highlights the parent: only the parent can clear a zombie.
- **It asks you to type `yes`** for LPM's own shell or terminal, PID 1, kernel threads and system processes.
- **It warns about:**
  - a systemd service that will restart the process (and offers `s` to stop the whole service instead)
  - TCP and UDP ports it serves
  - files it has open for writing
  - child processes that would survive
  - a paused process (`r` resumes it first)

Ending is polite first: SIGTERM, then a 5-second countdown. If the process is still there, LPM offers to force it with SIGKILL. With children, `t` ends the whole family (deepest first, then the parent) and `c` ends only the children.

### Pause and priority

- `p` pauses or resumes a process. Pausing gets the same safety checks as ending. Resuming is always allowed.
- `=` lowers a process's priority (higher nice) and `-` raises it (lower nice). Raising priority needs administrator rights. A normal user is asked to confirm before lowering it, because they can't undo that.

### Rights chosen once, at start

LPM runs either as a normal user (it acts only on your own processes) or as administrator (it acts on any process). It asks once at start. The administrator password is typed inside LPM's own screen and passed to `sudo`. It is never shown, never placed on a command line, and LPM wipes its own copy from memory after use. To switch, quit and start LPM again.

### Other

- `lpm --once` prints one table and exits, for scripts or screen readers.
- `h` opens the help: every key, and what each state and number means.
- Colours are turned off when the `NO_COLOR` environment variable is set.

## Build from source

Run every command from the `lpm/` folder.

1. Check the Rust version (1.88 or newer):

   ```sh
   cargo --version
   ```

2. Run the unit tests. All of them must pass:

   ```sh
   cargo test
   ```

3. Build the optimised program:

   ```sh
   cargo build --release
   ```

   The executable is `target/release/lpm`. Symbol names are stripped and link-time optimisation is on (see `Cargo.toml`).

4. Check it works:

   ```sh
   ./target/release/lpm --version      # prints: lpm 0.1.0
   ./target/release/lpm --once | head  # prints the table header and the first processes
   ```

### Build the release package

```sh
packaging/build-release.sh
```

The script runs the tests, builds the optimised program and writes `target/release-pkg/lpm-<version>-linux-<arch>.tar.gz`. The package contains:

| File | Purpose |
|---|---|
| `lpm` | The stand-alone executable |
| `install.sh` | Copies `lpm` to `/usr/local/bin/` and the launchers to the app menu |
| `uninstall.sh` | Removes exactly those three files |
| `lpm.desktop`, `lpm-admin.desktop` | App-menu launchers: "LPM" (normal user) and "LPM (Administrator)" |

It contains no source code. Rebuild the package after every source change, so the executable matches the code.

## Run

### Installed from the package

```sh
tar xzf lpm-0.1.0-linux-x86_64.tar.gz
cd lpm
sudo ./install.sh      # program → /usr/local/bin/lpm, launchers → app menu
lpm                    # start it
```

You can also start it from the app menu: **LPM** or **LPM (Administrator)**.

To remove it, run `sudo ./uninstall.sh` from the same folder.

### Without installing

```sh
./target/release/lpm --user     # normal user
./target/release/lpm --once     # one table, then exit
```

Administrator mode and the app-menu launchers expect the program at `/usr/local/bin/lpm`. To put a build from source there:

```sh
sudo install -m 755 target/release/lpm /usr/local/bin/lpm
/usr/local/bin/lpm --once | head -3    # check: prints the table header and the first processes
```

In administrator mode LPM restarts itself through `sudo` using its own program file, so a root-owned copy in `/usr/local/bin` is safer than one in your home folder.

### Troubleshooting

| Problem | Fix |
|---|---|
| `GLIBC_2.xx not found` when starting the package's `lpm` | The target machine's C library is older than the build machine's. Build from source on that machine |
| The screen looks broken or cut off | Make the terminal larger (80 × 24 characters or more) |
| Administrator password refused | LPM continues as a normal user and says so in the status line. Check that your account can use `sudo` |
| `Permission denied: … only allowed on your own processes` | As a normal user you can act only on your own processes. Start `lpm --admin` |

## Command-line options

| Command | What it does |
|---|---|
| `lpm` | Shows a start screen: run as administrator or as a normal user |
| `lpm --user` | Normal user: you can act only on your own processes |
| `lpm --admin` | Administrator: asks for your password once, then can act on any process |
| `lpm --once` | Prints one table and exits |
| `lpm --help` | Lists these options (`-h`) |
| `lpm --version` | Shows the version (`-V`) |

An unknown option, or `--admin` together with `--user`, is refused with exit code 2.

## Keys

| Key | Action |
|---|---|
| `↑ ↓ PgUp PgDn Home End` | Move |
| `Tab` / `Shift+Tab`, `1`–`4` | Change view |
| `/` | Filter (`Enter` keeps it, `Esc` clears it) |
| `s` / `S` | Next sort column / reverse order |
| `t` | Tree view on or off |
| `k` | End the process (opens the End box) |
| `p` | Pause or resume |
| `=` or `+` / `-` | Lower / raise priority |
| `h` or `F1` | Help |
| `q` or `Ctrl+C` | Quit |

Inside the End box:

| Key | Action |
|---|---|
| `t` / `c` | End the whole family (deepest first) / only the children |
| `v` | Show or hide the list of children |
| `s` | Stop the systemd service instead |
| `r` | Resume a paused process first |
| `Esc` | Cancel |

During the 5-second countdown, or when LPM offers it afterwards, `f` forces the process to end with SIGKILL.

## Testing

| Part | Command | Result |
|---|---|---|
| Unit tests | `cargo test` | Pass/fail per test, in the terminal |
| Latency, stress and robustness tests (about 10 minutes) | `bash run_tests.sh` | `test-results/<date-time>/report.md`, `.csv`, `.tex` |
| CPU and memory cost compared with `top` and `htop` | `bash bench.sh 60 ./target/release/lpm` | `bench-results.csv` |
| Manual on-screen checks | `source lab.sh`, then try each action on the lab processes in LPM | What LPM shows on screen |

Build the release program (`cargo build --release`) before `run_tests.sh` and `bench.sh`. Close any other LPM, `top` or `htop` while they run.

`lab.sh` starts a set of test processes to act on: a CPU hog, a sleeper, a parent with two children, a zombie, a paused process, a 300 MB memory user, processes blocked on a FIFO and a file lock, and a web server on port 8080. It prints their PIDs. Run `lab_cleanup` in the same shell to stop them all.

## Project layout

```
lpm/
├── Cargo.toml            package name, version, dependencies (ratatui, libc)
├── src/
│   ├── main.rs           start-up, main loop, key handling
│   ├── cli.rs            command-line options
│   ├── collector.rs      reads /proc/<pid>/stat, status, cmdline; CPU %
│   ├── system.rs         whole-machine CPU, memory, swap, load, network
│   ├── process.rs        the Process record
│   ├── app.rs            application state between refreshes
│   ├── ui.rs             drawing every view (ratatui)
│   ├── tree.rs           parent/child tree view
│   ├── groups.rs         one row per program
│   ├── alerts.rs         alert rules
│   ├── safety.rs         refuse / confirm / warn rules before acting
│   ├── consequences.rs   services, ports, open files, children
│   ├── actions.rs        sending signals, changing priority
│   ├── users.rs          user names from UIDs
│   └── <module>/tests.rs unit tests for each module
├── packaging/            build-release.sh, install.sh, uninstall.sh
├── lpm.desktop, lpm-admin.desktop   app-menu launchers
└── run_tests.sh, bench.sh, lab.sh   testing
```
