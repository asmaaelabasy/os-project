# LPM

A Linux process manager for the terminal, written in Rust.

LPM lists every process on the machine and refreshes every 2 seconds. It can end, pause or re-prioritise a process. Before it ends anything, it checks what that would affect: a service that will restart it, network ports it serves, files it is writing, child processes left behind.

LPM reads everything from `/proc`. It needs Linux, and nothing else is installed with it.

## Features

### Four views

Press `Tab`, or `1` to `4`:

| View | What it shows |
|---|---|
| **1 Processes** | Every process: PID, user, priority, nice, state, CPU %, memory %, memory in KB, CPU time, command. Switch between a sorted list and a **tree** (each process under its parent). |
| **2 Groups** | One row per program (`python3: 3 processes, 320 MB`), busiest first. `Enter` lists exactly that program's processes. |
| **3 Performance** | History graphs for CPU, each core, memory (in use, cache, free) and network (received, sent), over the last 10 minutes. |
| **4 Alerts** | Memory almost full, programs waiting for CPU or memory, a process very busy for over a minute, zombie processes. `Enter` jumps to the process concerned. |

A **System Info** panel above every view shows CPU, memory and swap bars, a bar per core, the number of tasks in each state, load average and uptime.

An illustration of the Processes view (the values are made up):

```
┌ System Info ──────────────────────────────────────────────────────────────────┐
│CPU  ████░░░░░░░░░░░░░░░░  18.2%  average of 8 cores │Tasks  214 total         │
│Mem  ██████████░░░░░░░░░░  49.6%  3.88 / 7.82 GB     │       2 running · 211 sl│
│Swap ░░░░░░░░░░░░░░░░░░░░   0.0%  0.00 / 2.00 GB     │Load   0.42 0.38 0.30    │
└───────────────────────────────────────────────────────────────────────────────┘
 1 Processes 214 │ 2 Groups 97 │ 3 Performance │ 4 Alerts ✓
┌ Processes · 214 shown · sorted by CPU% ▼ ─────────────────────────────────────┐
│  PID   USER      PRI NI  STATE     CPU%▼ MEM%  RES(KB)  TIME+     COMMAND     │
│▶ 4516  alex      20  0   running   87.3  1.2   98304    3:12.40   python3 train│
│  1203  alex      20  0   sleeping   4.1  3.9   312500   0:41.02   firefox     │
│     1  root      20  0   sleeping   0.0  0.2   13120    0:02.11   /sbin/init  │
└───────────────────────────────────────────────────────────────────────────────┘
 ✓ All 214 processes read
 ↑↓ move · k end · p pause · =/- priority · t tree · / filter · s/S sort · h help · q quit
```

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

## Run the release

### From the release package

The package is a file named `lpm-<version>-linux-<arch>.tar.gz`. It holds the compiled program, two app-menu launchers, and the install and uninstall scripts.

```sh
tar xzf lpm-0.1.0-linux-x86_64.tar.gz
cd lpm
sudo ./install.sh      # program → /usr/local/bin/lpm, launchers → app menu
lpm                    # start it
```

To remove it: `sudo ./uninstall.sh`, from the same folder.

The program is built against the build machine's C library (glibc). The target machine needs the same or a newer one; `ldd --version` shows it.

### Build the package yourself

You need Rust 1.88 or newer (`cargo --version`).

```sh
cd lpm
packaging/build-release.sh
```

The script runs the tests, builds an optimised program and writes `target/release-pkg/lpm-<version>-linux-<arch>.tar.gz`. Then install it as above.

### Run without installing

```sh
cd lpm
cargo build --release
./target/release/lpm --user
```

Administrator mode and the app-menu launchers expect the program at `/usr/local/bin/lpm`. Install it there for those: see [docs/release.md](docs/release.md).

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
| `=` / `-` | Lower / raise priority |
| `h` or `F1` | Help |
| `q` or `Ctrl+C` | Quit |

## More

- [docs/release.md](docs/release.md): building, packaging, installing, updating and uninstalling
- [docs/architecture.md](docs/architecture.md): how the code works, module by module
