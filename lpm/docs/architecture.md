# LPM architecture

Status of the code on 2026-11-28. Source: every file in `lpm/src` (2833 lines in total, tests included).
**Partial update 2026-12-03 (commit `aabd7b6`):** only the rows for the four bug fixes (pause safety, same-process re-check, `--once` closed pipe, network rate) carry current line numbers. Everything else still describes the 2026-11-28 code, before the Tabs, Alerts and Help commits.
Conventions referred to below are in `lab/notes/conventions.md`.

---

## 1. Overview

LPM is a Linux process manager written in Rust. It shows every process on the machine in a live, full-screen table that refreshes every 2 seconds ([app.rs:18](../src/app.rs#L18)).
It reads everything from `/proc`, a folder the kernel fills in on the fly, and works out CPU % by comparing two readings ([collector.rs:95](../src/collector.rs#L95)).
You can sort, filter, switch to a tree view, end a process (politely, then by force), pause or resume it, change its priority, and stop the systemd service it belongs to.
Before ending anything it checks safety rules ([safety.rs:25](../src/safety.rs#L25)) and the consequences: services, open ports and files being written ([consequences.rs:32](../src/consequences.rs#L32)).
Administrator rights are decided **once, at launch**: LPM runs as root for the whole session, or as a normal user for the whole session ([main.rs:26-34](../src/main.rs#L26-L34)). The administrator password is typed into a box inside LPM's own screen, never at a raw terminal prompt.

**Milestone:** the "decide at launch" administrator model. The old model (per-action `sudo`, the `a` key offering to repeat a refused action as administrator, and handing the terminal to sudo mid-session) has been removed. `lpm --once` still prints a single text table ([main.rs:22](../src/main.rs#L22)).

---

## 2. Module map

Rust terms used here:
- A **module** (`mod`) is one source file, a named part of the program. `main.rs` declares all ten with `mod …;` ([main.rs:1-10](../src/main.rs#L1-L10)).
- **`pub`** means "visible to other modules". Anything without `pub` is private to its file.
- A **struct** is a record with named fields. An **enum** is a type that is exactly one of a fixed list of variants.
- `#[cfg(test)] mod tests;` at the end of a file pulls in `<file>/tests.rs`, compiled only for `cargo test`.

| File | Its single job | Layer | Public items |
|---|---|---|---|
| `main.rs` | Start-up: choose the rights (start screen, password box), relaunch through sudo if asked, run the key/refresh loop | Glue | (none; `main` is the entry point) |
| `process.rs` | What LPM knows about one process | Read (data model) | `ProcState`, `ProcState::from_letter`, `ProcState::word`, `Process` |
| `collector.rs` | Read `/proc/<pid>/*`, compute CPU %, re-check one process | Read + Calculate | `Snapshot`, `Problem`, `load`, `calculate_cpu`, `ticks_per_second`, `still_running`, `Fresh`, `fresh` |
| `system.rs` | Memory, load average, uptime for the header | Read | `SystemInfo`, `SystemInfo::mem_used_kb`, `load` |
| `users.rs` | UID → user name, from `/etc/passwd` | Read | `Users`, `Users::load`, `Users::name` |
| `tree.rs` | Parent → children relations; tree rows and families | Calculate | `children_map`, `descendants`, `tree_rows` |
| `app.rs` | Screen state, modes and what each key does | Calculate + Act (decides) | `REFRESH_EVERY`, `GRACE`, `SortBy`, `Target`, `EndBox`, `Mode`, `App` (+ `new`, `refresh`, `tick`, `on_key`, `selected_process`), `needs_admin`, `describe` |
| `actions.rs` | Send signals, change nice value, tell who LPM runs as | Act | `Signal`, `Signal::name`, `send_signal`, `set_nice`, `my_uid` |
| `safety.rs` | Refuse or warn just before ending a process | Protect | `Verdict`, `assess` |
| `consequences.rs` | What ending it would affect outside itself; stop a service | Protect (+ Act for `stop_service`) | `Service`, `Findings`, `assess`, `stop_service` |
| `ui.rs` | Draw the start screen, password box, table, header, footer, boxes; print `--once` table | Display | `print_table`, `draw`, `draw_start`, `draw_password`, `tries_left_text` |

Outside `src/`:
- `lpm.desktop` (`Exec=/usr/local/bin/lpm --user`) and `lpm-admin.desktop` (`Exec=/usr/local/bin/lpm --admin`). Both have `Terminal=true`, so an app-menu launcher opens LPM in a terminal window. The absolute path means they work only once the program is installed there.
- `README.md`: what LPM is, the install commands, and the four ways to run it.
- `docs/release.md`: build, install the program and the launchers, update, uninstall.

```mermaid
graph LR
    main --> app
    main --> ui
    main --> actions
    main --> collector
    main --> users
    app --> collector
    app --> actions
    app --> safety
    app --> consequences
    app --> tree
    app --> system
    app --> users
    safety --> collector
    safety --> app
    consequences --> actions
    collector --> process
    tree --> process
    ui --> app
    ui --> collector
    ui --> actions
    ui --> users
```

Note: `safety.rs` imports `app::Target` ([safety.rs:5](../src/safety.rs#L5)) while `app.rs` calls `safety::assess`: two modules that use each other. Rust allows this.

---

## 3. Function flow

```mermaid
flowchart TD
    S(["main()"]) --> U["Users::load (/etc/passwd)"]
    U --> O{"--once given?"}
    O -- yes --> ONCE["run_once: load, wait 1 s, load, CPU %, print_table"] --> E(["exit"])
    O -- no --> R{"my_uid() == 0 (already root)?"}
    R -- yes --> NEW
    R -- no --> FU{"--user given?"}
    FU -- yes --> NEW
    FU -- no --> CR["choose_rights: ratatui::init"]
    CR -. "terminal restored on every way out, errors too" .-> NEW
    CR --> FA{"--admin given?"}
    FA -- no --> K{"start screen key (start_screen_keys)"}
    K -- "q / Esc / Ctrl+C" --> E
    K -- "u / Enter" --> NEW
    K -- a --> SR
    FA -- yes --> SR{"sudo_ready: sudo -n true works?"}
    SR -- yes --> RL
    SR -- no --> PB["password_box: dots only"]
    PB --> PK{"key"}
    PK -- "Esc / Ctrl+C" --> FB0["notice: No password entered"] --> NEW
    PK -- "character / Backspace" --> PB
    PK -- "Enter (not empty)" --> SA["sudo_accepts: password piped to sudo -S -p '' -v; Secret wiped"]
    SA -- "could not start sudo" --> FB1["notice: Could not start sudo"] --> NEW
    SA -- refused --> TL{"tries left?"}
    TL -- yes --> NOTE["note: ✗ Wrong password (N tries left)"] --> PB
    TL -- "no (3 wrong)" --> FB["notice: Wrong password 3 times"] --> NEW
    SA -- accepted --> RL["relaunch_as_admin (after restore)"]
    RL --> X{"current_exe() found?"}
    X -- no --> FB2["notice: could not find program file"] --> NEW
    X -- yes --> N{"sudo -n EXE --admin could start?"}
    N -- no --> FB3["notice: could not start LPM as administrator"] --> NEW
    N -- yes --> CHILD["child LPM runs as root (enters at R = yes)"] --> CODE{"child's exit code 0?"}
    CODE -- yes --> EXIT["parent exits with 0"] --> E
    CODE -- no --> ERR["stderr: LPM (administrator) ended with an error (code N)"] --> EXIT2["parent exits with N"] --> E
    NEW["App::new: two readings 0.5 s apart"] --> MSG["app.message = notice"] --> LOOP
    LOOP{"app.running?"} -- no --> E
    LOOP -- yes --> D["draw if needed"] --> P{"key within 250 ms?"}
    P -- "Ctrl+C" --> Q["running = false"] --> LOOP
    P -- "other key" --> OK["App::on_key (depends on Mode)"] --> T
    P -- "no key" --> T["App::tick: Waiting mode? check targets"]
    T --> RF{"2 s since last refresh?"}
    RF -- yes --> REF["App::refresh"] --> LOOP
    RF -- no --> LOOP
```

Ending a process (key `k`), the most guarded path:

```mermaid
flowchart TD
    K(["k"]) --> SEL{"a row selected?"} -- no --> Z(["nothing"])
    SEL -- yes --> MAY{"root, or my own process?"}
    MAY -- no --> REFUSE["status: ✗ NAME (PID) needs administrator rights: restart LPM as administrator"]
    MAY -- yes --> SA{"safety::assess"}
    SA -- Block --> BL["status: ✗ reason (maybe highlight the parent)"]
    SA -- Allow --> CQ["consequences::assess + family_of"] --> BOX["End box (Mode::ConfirmEnd)"]
    BOX --> NY{"needs_yes (🔒)?"}
    NY -- yes --> TY{"typed word + Enter"}
    TY -- yes --> TERM
    TY -- "stop (and can_stop)" --> STOP["consequences::stop_service"]
    NY -- no --> KEY{"key"}
    KEY -- Enter --> TERM["send_term: re-check, SIGTERM"]
    KEY -- "t / c (family)" --> GS{"end_group: safety::assess on each member"}
    GS -- "any member needs yes" --> PF["status: ✗ This family contains protected processes (names): end them one by one; nothing sent"]
    GS -- "otherwise (Block members skipped)" --> GROUP["SIGTERM deepest first"]
    KEY -- "s (can_stop)" --> STOP
    KEY -- "r (paused)" --> CONT["SIGCONT then send_term"]
    KEY -- p --> PAUSE["pause_or_resume"]
    KEY -- Esc --> CANCEL["Cancelled"]
    TERM --> W["Mode::Waiting"]
    GROUP --> W
    W --> G{"all ended within GRACE (5 s)?"}
    G -- yes --> DONE["✓ closed politely"]
    G -- no --> F["Mode::ConfirmForce: f = SIGKILL"]
```

Walk-through in plain words:

1. `main` reads `/etc/passwd` once ([main.rs:19](../src/main.rs#L19)).
2. With `--once`, it takes two readings one second apart, prints one table and exits ([main.rs:22-24](../src/main.rs#L22-L24), [main.rs:246-253](../src/main.rs#L246-L253)).
3. If LPM already runs as root (effective UID 0), or `--user` is given, nothing is asked ([main.rs:28](../src/main.rs#L28)).
4. Otherwise `choose_rights` takes over the screen. It keeps the result of `start_screens`, restores the terminal, and only then returns it, so the terminal is given back on every way out, errors included ([main.rs:60-65](../src/main.rs#L60-L65)). `ask` is true unless `--admin` was given ([main.rs:29](../src/main.rs#L29)).
5. With no flag, the start screen asks: `a` administrator, `u`/Enter normal user, `q`/Esc/Ctrl+C quit ([main.rs:81-97](../src/main.rs#L81-L97)). It is drawn by `ui::draw_start` ([ui.rs:262](../src/ui.rs#L262)).
6. Administrator: `sudo_ready` first runs `sudo -n true` with all input and output discarded. `-n` means "never ask". If it works (password entered recently, or a `NOPASSWD` rule), the box is skipped ([main.rs:75-77](../src/main.rs#L75-L77), [main.rs:162-170](../src/main.rs#L162-L170)).
7. Otherwise `password_box` shows the box. Each typed character appears as `•`; Backspace deletes; Esc or Ctrl+C gives up with the notice "No password entered" ([main.rs:114-158](../src/main.rs#L114-L158), [ui.rs:276](../src/ui.rs#L276)).
8. Enter shows "Checking…" and calls `sudo_accepts`. It starts `sudo -S -p "" -v` and writes the password and a newline into its standard input through a pipe. `-S` = read the password from standard input; `-p ""` = no prompt; `-v` = only check it and remember it for a few minutes. sudo's own output is discarded, so it cannot draw over the screen ([main.rs:177-190](../src/main.rs#L177-L190)). The password buffer is then replaced, which wipes the old one ([main.rs:137-139](../src/main.rs#L137-L139)).
9. A refused password shows "✗ Wrong password (N tries left)" in the box. After 3 refusals, LPM continues as a normal user ([main.rs:142-150](../src/main.rs#L142-L150)).
10. Accepted: `choose_rights` restores the terminal and `main` calls `relaunch_as_admin`. It runs `sudo -n <this program> --admin`; `-n` cannot prompt, because the password was just remembered by `-v` ([main.rs:32](../src/main.rs#L32), [main.rs:200](../src/main.rs#L200)). The original LPM waits for that root copy. If the copy's exit code is not 0, it prints `LPM (administrator) ended with an error (code N)` to the error output. It then exits with the same code ([main.rs:204-208](../src/main.rs#L204-L208)). The root copy starts again at step 1 and, being root, skips to step 12.
11. If giving up, 3 wrong passwords, starting sudo, `current_exe` or starting the root copy fails, LPM carries on as a normal user with the reason in the status line ([main.rs:31](../src/main.rs#L31), [main.rs:37](../src/main.rs#L37)).
12. `App::new` takes two readings 0.5 s apart, so CPU % is right on the first screen ([app.rs:107-134](../src/app.rs#L107-L134)).
13. The loop redraws only when something changed, waits up to 250 ms for a key, lets the app check waiting kills (`tick`) and refreshes every 2 s ([main.rs:212-243](../src/main.rs#L212-L243)).
14. A key goes to `App::on_key`, which picks a handler by the current `Mode` ([app.rs:189-199](../src/app.rs#L189-L199)).
15. For `k`: permission ([app.rs:361-368](../src/app.rs#L361-L368)), then safety ([app.rs:376](../src/app.rs#L376)), then consequences and family ([app.rs:384-386](../src/app.rs#L384-L386)), then the End box. Ending a whole family (`t`/`c`) runs safety again on every member before anything is sent ([app.rs:441-456](../src/app.rs#L441-L456)).
16. Every signal is preceded by a fresh check that the process is still the same one (PID + start time) ([app.rs:413](../src/app.rs#L413), [app.rs:463](../src/app.rs#L463), [app.rs:488](../src/app.rs#L488)).

---

## 4. Function reference

Rust terms used here:
- **`Option<T>`**: `Some(value)` or `None` ("there may be no value").
- **`Result<T, E>`**: `Ok(value)` or `Err(error)`. `io::Result<T>` is `Result<T, io::Error>`.
- **`?`** after an expression: "if this is `None`/`Err`, return it from this function now".
- **`&`**: a borrow; the function looks at data without taking it. **`&mut`**: a borrow that may change it.
- **`&'static str`**: text built into the program.
- **`unsafe`**: a block calling C functions that Rust cannot check.

"/proc" lists files read directly by that function. "—" means none.

### main.rs

| Function | File:line | Purpose | Inputs | Output | /proc | Errors handled | Called by |
|---|---|---|---|---|---|---|---|
| `main` | [main.rs:18](../src/main.rs#L18) | Choose rights, build the app, run the loop | command-line flags | `io::Result<()>`. **Err**: `/proc` unreadable in `App::new`, or a terminal error; Rust prints `Error: …` | — | `?` passes errors up; terminal is restored after `run` even if it failed ([main.rs:40](../src/main.rs#L40)) | the OS |
| `has_flag` | [main.rs:44](../src/main.rs#L44) | Is this exact flag on the command line? | `flag: &str` | `bool` | — | — | `main` |
| `choose_rights` | [main.rs:60](../src/main.rs#L60) | Take the terminal, run the start screens, give the terminal back | `ask: bool` (show the start screen?) | `io::Result<Start>`. **Ok(Quit)**, **Ok(User(reason))**, **Ok(Admin)**; **Err**: drawing/reading the terminal failed | — | The result is kept in a variable, `ratatui::restore()` runs, then it is returned ([main.rs:61-64](../src/main.rs#L61-L64)), so even an **Err** leaves a normal terminal | `main` |
| `start_screens` | [main.rs:67](../src/main.rs#L67) | Start screen (if `ask`), then `sudo_ready`, then the password box | terminal, `ask` | `io::Result<Start>` as above | — | `?` passes terminal errors up | `choose_rights` |
| `start_screen_keys` | [main.rs:81](../src/main.rs#L81) | Draw the start screen and wait for `a`, `u`/Enter, `q`/Esc/Ctrl+C | `&mut DefaultTerminal` | `io::Result<Option<bool>>`. **Some(true)** admin, **Some(false)** user, **None** quit | — | `?` on `draw`/`read`; key releases and other keys ignored ([main.rs:85-87](../src/main.rs#L85-L87)) | `start_screens` |
| `Secret::drop` | [main.rs:104](../src/main.rs#L104) | Overwrite the password's bytes with zeros when it is dropped | `&mut self` | — | — | `write_volatile` so the compiler cannot skip the writes; runs on every way out, errors included | Rust, when a `Secret` goes out of scope or is replaced |
| `password_box` | [main.rs:114](../src/main.rs#L114) | The password box: dots, Backspace, Enter, Esc; up to 3 tries | terminal | `io::Result<Start>`. **Admin** = accepted. **User(reason)** = gave up, 3 wrong, or sudo could not start | — | Characters beyond the 256-byte capacity are refused, so the buffer never moves ([main.rs:130](../src/main.rs#L130)); Enter on an empty field does nothing; `?` on draw/read | `start_screens` |
| `sudo_ready` | [main.rs:162](../src/main.rs#L162) | Does `sudo -n true` work without a password right now? | none | `bool` | — | any failure, including no sudo → false | `start_screens` |
| `sudo_accepts` | [main.rs:177](../src/main.rs#L177) | Pipe the password to `sudo -S -p "" -v` | `password: &str` | `io::Result<bool>`. **Ok(true)** accepted, **Ok(false)** refused, **Err** sudo could not be started | — | write errors ignored (sudo already ended; its exit status decides) ([main.rs:185-187](../src/main.rs#L185-L187)); input closed so a second prompt reads end-of-input | `password_box` |
| `relaunch_as_admin` | [main.rs:195](../src/main.rs#L195) | `sudo -n EXE --admin`, then exit with its code | none | Does not return once the root copy ran: exits with its code (1 if ended by a signal). Otherwise a `String` notice | — | `current_exe` error → notice ([main.rs:196-199](../src/main.rs#L196-L199)); `sudo -n EXE` could not start → notice ([main.rs:200-203](../src/main.rs#L200-L203)); child code ≠ 0 → message on stderr, then exit ([main.rs:204-208](../src/main.rs#L204-L208)) | `main` |
| `run` | [main.rs:212](../src/main.rs#L212) | The key/refresh loop | terminal, app | `io::Result<()>`; **Err** from draw/poll/read | — (through `App`) | `?` | `main` |
| `run_once` | [main.rs:270](../src/main.rs#L270) | Text mode | `&Users` | `io::Result<()>`; **Err** if `/proc` cannot be listed or stdout fails; **Ok** also when the reader closed the pipe early | through `collector::load` | `?`; `BrokenPipe` from `print_table` → `Ok` ([main.rs:277](../src/main.rs#L277)) | `main` |

### process.rs

| Function | File:line | Purpose | Inputs | Output | /proc | Errors | Called by |
|---|---|---|---|---|---|---|---|
| `ProcState::from_letter` | [process.rs:18](../src/process.rs#L18) | State letter → `ProcState` | `c: char` | `ProcState`, never fails | — | unknown letter → `Other(c)` ([process.rs:28](../src/process.rs#L28)) | `parse_stat` ([collector.rs:202](../src/collector.rs#L202)) |
| `ProcState::word` | [process.rs:33](../src/process.rs#L33) | Word for the table | `&self` | `&'static str` | — | — | `print_table`, `draw` |

### collector.rs

| Function | File:line | Purpose | Inputs | Output | /proc | Errors | Called by |
|---|---|---|---|---|---|---|---|
| `Problem::fmt` | [collector.rs:43](../src/collector.rs#L43) | Human message for a problem (`Display`) | `&self`, formatter | `fmt::Result` | — | — | `{problem}` in `ui.rs` |
| `load` | [collector.rs:64](../src/collector.rs#L64) | Scan all processes | none | `io::Result<Snapshot>`. **Ok**: processes sorted by PID, problems, vanished count, time. **Err**: `/proc` cannot be listed | `/proc` listing | bad entry → `ListEntry` ([collector.rs:73-75](../src/collector.rs#L73-L75)); non-number → skipped ([collector.rs:79-81](../src/collector.rs#L79-L81)); `Gone` → `vanished += 1` ([collector.rs:84](../src/collector.rs#L84)); problem → list ([collector.rs:85](../src/collector.rs#L85)) | `App::new`, `App::refresh`, `run_once` |
| `calculate_cpu` | [collector.rs:95](../src/collector.rs#L95) | Fill `cpu_percent` from two snapshots | `previous`, `&mut current` | — (changes `current`) | — | elapsed ≤ 0 → nothing ([collector.rs:97](../src/collector.rs#L97)); new process → stays 0; counter going back → `saturating_sub` gives 0 | same as `load` |
| `ticks_per_second` | [collector.rs:116](../src/collector.rs#L116) | Clock ticks per second (`sysconf(_SC_CLK_TCK)`) | none | `f64`; falls back to 100 | — | error (≤ 0) → 100 | `calculate_cpu`, `ui` |
| `read_process` | [collector.rs:136](../src/collector.rs#L136) | Build one `Process` | `pid` | `Result<Process, ReadError>`. **Err(Gone)**: ended mid-read. **Err(Problem)**: unexpected | `stat`, `status`, `cmdline` | `stat` unparsable → `BadFormat` ([collector.rs:141](../src/collector.rs#L141)); no `VmRSS` → 0 ([collector.rs:144](../src/collector.rs#L144)); bad `VmRSS` → `BadFormat` ([collector.rs:149](../src/collector.rs#L149)); no `Uid:` → `BadFormat` ([collector.rs:152](../src/collector.rs#L152)) | `load` |
| `read_file` | [collector.rs:170](../src/collector.rs#L170) | Read one file, classify failure | `pid`, `file` | `Result<String, ReadError>`. **Ok**: text (invalid UTF-8 replaced). **Gone**: errno 2 or 3. **Problem(Unreadable)**: anything else | `/proc/<pid>/<file>` | ([collector.rs:174-177](../src/collector.rs#L174-L177)) | `read_process`, `still_running`, `fresh` |
| `command_line` | [collector.rs:183](../src/collector.rs#L183) | NUL-separated cmdline → text; empty → `[name]` | `raw`, `name` | `String` | — | — | `read_process` |
| `bad_format` | [collector.rs:191](../src/collector.rs#L191) | Shortcut for a `BadFormat` error | `pid`, `file` | `ReadError` | — | — | `read_process` |
| `parse_stat` | [collector.rs:196](../src/collector.rs#L196) | Split a `stat` line | `text` | `Option<StatFields>`; **None** if not as expected | — | every `?` → None | `read_process`, `still_running`, `fresh` |
| `field` | [collector.rs:214](../src/collector.rs#L214) | Field N of `stat` from the part after `)` | `rest`, `n` | `Option<&str>`; **None** for N < 3 or past the end | — | — | `parse_stat` |
| `effective_uid` | [collector.rs:218](../src/collector.rs#L218) | Second number of the `Uid:` line | `status` | `Option<u32>` | — | — | `read_process` |
| `vmrss_field` | [collector.rs:224](../src/collector.rs#L224) | Text after `VmRSS:` | `status` | `Option<&str>`; **None** if missing | — | — | `read_process` |
| `still_running` | [collector.rs:235](../src/collector.rs#L235) | Same PID, same start time, not a zombie? | `pid`, `start_time` | `bool` | `stat` | any read/parse failure → false | `App::tick`, `send_term`, `end_group`, `force`, `still_same` |
| `fresh` | [collector.rs:253](../src/collector.rs#L253) | Re-read state, parent, start time, flags now | `pid` | `Option<Fresh>`; **None** gone/unreadable | `stat` | → None | `safety::assess` |

### system.rs

| Function | File:line | Purpose | Inputs | Output | /proc | Errors | Called by |
|---|---|---|---|---|---|---|---|
| `SystemInfo::mem_used_kb` | [system.rs:15](../src/system.rs#L15) | total − available | `&self` | `u64` | — | `saturating_sub` | `ui::draw` |
| `load` | [system.rs:22](../src/system.rs#L22) | Read the header values | none | `SystemInfo`; unreadable values stay 0 | `meminfo`, `loadavg`, `uptime` | file or parse error → 0 | `App::new`, `App::refresh` |
| `meminfo_kb` | [system.rs:38](../src/system.rs#L38) | Number after a `meminfo` key | `text`, `key` | `Option<u64>` | — | — | `load` |
| `parse_loadavg` | [system.rs:44](../src/system.rs#L44) | First three numbers | `text` | `Option<[f64; 3]>` | — | — | `load` |
| `parse_uptime` | [system.rs:54](../src/system.rs#L54) | First number | `text` | `Option<f64>` | — | — | `load` |

### users.rs

| Function | File:line | Purpose | Inputs | Output | Files | Errors | Called by |
|---|---|---|---|---|---|---|---|
| `Users::load` | [users.rs:14](../src/users.rs#L14) | Read `/etc/passwd` once | none | `Users` | `/etc/passwd` | unreadable → empty table | `main` |
| `Users::name` | [users.rs:20](../src/users.rs#L20) | UID → name, or the number | `uid` | `String` | — | — | `ui`, `App::target_of` |
| `parse_passwd` | [users.rs:29](../src/users.rs#L29) | `name:x:uid:…` lines → map | `text` | `HashMap<u32, String>` | — | bad lines skipped | `Users::load` |

### tree.rs

| Function | File:line | Purpose | Inputs | Output | Errors | Called by |
|---|---|---|---|---|---|---|
| `children_map` | [tree.rs:10](../src/tree.rs#L10) | PID → indexes of direct children, PID order | `procs` | `HashMap<i32, Vec<usize>>` | self-parent ignored ([tree.rs:13](../src/tree.rs#L13)) | `App::family_of`, `tree_rows` |
| `descendants` | [tree.rs:25](../src/tree.rs#L25) | All below a PID with depth (1 = child), tree order | `procs`, `map`, `pid` | `Vec<(usize, usize)>` | depth capped at 64 | `App::family_of` |
| `collect` | [tree.rs:31](../src/tree.rs#L31) | Recursive helper of `descendants` | … | — | stops past `MAX_DEPTH` | `descendants` |
| `tree_rows` | [tree.rs:45](../src/tree.rs#L45) | Rows + branch prefixes; keeps matches and their ancestors | `procs`, `keep` | `Vec<(usize, String)>` | — | `App::order_rows` |
| `kept` | [tree.rs:65](../src/tree.rs#L65) | Does it or anything below match? | … | `bool` | depth cap | `tree_rows`, `add_subtree` |
| `add_subtree` | [tree.rs:75](../src/tree.rs#L75) | Push a row, then its kept children with `├─`/`└─` | … | — | depth cap | `tree_rows` |

### app.rs

| Function | File:line | Purpose | Inputs | Output | /proc (via) | Errors / refusals | Called by |
|---|---|---|---|---|---|---|---|
| `SortBy::next` | [app.rs:33](../src/app.rs#L33) | Next sort column (cycle of 5) | `self` | `SortBy` | — | — | `key_normal` (`s`) |
| `SortBy::default_descending` | [app.rs:44](../src/app.rs#L44) | Usage columns highest first | `self` | `bool` | — | — | `key_normal` |
| `App::new` | [app.rs:107](../src/app.rs#L107) | Two readings, initial state | `Users` | `io::Result<App>`; **Err** `/proc` unreadable | `collector::load` ×2, `system::load` | `?` | `main` |
| `App::refresh` | [app.rs:210](../src/app.rs#L210) | New reading, keep selection; network rate = bytes ÷ time since the last system reading (`system_at`, [app.rs:213-214](../src/app.rs#L213-L214)) | `&mut self` | — | `load` | **Err** → `refresh_error` text, old data kept ([app.rs:147-150](../src/app.rs#L147-L150)) | `run` |
| `App::tick` | [app.rs:156](../src/app.rs#L156) | In `Waiting`: all ended? grace over? | `&mut self` | `bool` "redraw" | `still_running` | after `GRACE`: not forced → `ConfirmForce`; forced → "probably state D" ([app.rs:174-183](../src/app.rs#L174-L183)) | `run` |
| `App::on_key` | [app.rs:189](../src/app.rs#L189) | Dispatch by `Mode` | `KeyCode` | — | — | — | `run` |
| `key_normal` | [app.rs:202](../src/app.rs#L202) | `q / Esc s S t k p + = - ↑ ↓ PgUp PgDn Home End` | key | — | — | — | `on_key` |
| `key_filtering` | [app.rs:249](../src/app.rs#L249) | Type the filter; Enter keep, Esc clear | key | — | — | — | `on_key` |
| `key_confirm_end` | [app.rs:267](../src/app.rs#L267) | End box keys (typed word if 🔒; else Enter v t c s r p Esc) | key, `EndBox` | — | — | `stop` / `s` only if `can_stop` ([app.rs:277](../src/app.rs#L277), [app.rs:298](../src/app.rs#L298)); `SIGCONT` error shown ([app.rs:306-309](../src/app.rs#L306-L309)) | `on_key` |
| `key_waiting` | [app.rs:321](../src/app.rs#L321) | `f` force now, Esc stop waiting | key, targets, forced | — | — | — | `on_key` |
| `key_confirm_force` | [app.rs:332](../src/app.rs#L332) | `f` force, Esc leave | key, targets | — | — | — | `on_key` |
| `key_confirm_renice` | [app.rs:343](../src/app.rs#L343) | Enter apply, Esc cancel | key, target, nice | — | — | — | `on_key` |
| `may_act_on` | [app.rs:361](../src/app.rs#L361) | Root, or my own process? | `&Target` | `bool`; **false** also sets the refusal message | — | → `needs_admin` | `key_normal` (`p`), `start_end`, `ask_renice` |
| `start_end` | [app.rs:371](../src/app.rs#L371) | `k`: permission, safety, consequences, family, box | — | — | through `safety`, `consequences` | `Block` → message, maybe select parent ([app.rs:377-382](../src/app.rs#L377-L382)) | `key_normal` |
| `send_term` | [app.rs:412](../src/app.rs#L412) | SIGTERM one process after re-check | `Target` | — | `still_running` | changed/ended → "nothing was sent"; signal error → message ([app.rs:425-428](../src/app.rs#L425-L428)) | `key_confirm_end` |
| `end_group` | [app.rs:434](../src/app.rs#L434) | Safety on every member, then SIGTERM the family, deepest first, parent last or not at all | family, `Option<Target>` | — | `still_running`; `safety::assess` per member | non-root + someone else's member → refusal, nothing sent ([app.rs:436-440](../src/app.rs#L436-L440)); member `Block` → skipped ([app.rs:447](../src/app.rs#L447)); any member needs "yes" → `protected_family` refusal, nothing sent ([app.rs:448](../src/app.rs#L448), [app.rs:452-456](../src/app.rs#L452-L456)); per-member signal error → message, continues ([app.rs:471](../src/app.rs#L471)) | `key_confirm_end` (`t`, `c`) |
| `force` | [app.rs:485](../src/app.rs#L485) | SIGKILL all still alive | targets | — | `still_running` | per-target error → message | `key_waiting`, `key_confirm_force` |
| `cancel` | [app.rs:504](../src/app.rs#L504) | Back to Normal, "nothing was sent" | — | — | — | — | box keys |
| `stop_service` | [app.rs:510](../src/app.rs#L510) | Ask systemd to stop the unit | `Service` | — | — | **Err** → "✗ Could not stop …" | `key_confirm_end` |
| `pause_or_resume` | [app.rs:771](../src/app.rs#L771) | SIGSTOP or SIGCONT, after `still_same`; pausing also passes `safety::assess` | `&Target` | — | `stat` (via `still_same`, `safety::assess`) | changed/ended → "nothing was sent"; pausing: `Block` → its message, needs "yes" → "is protected… Press k to see why"; resuming is never blocked; signal error → message | `key_normal`, `key_confirm_end` |
| `ask_renice` | [app.rs:528](../src/app.rs#L528) | `+`/`-`: limits, permission, confirm if one-way | `delta` | — | — | at limit → nothing; not mine → refusal; lowering nice as non-root → refusal ([app.rs:538-542](../src/app.rs#L538-L542)) | `key_normal` |
| `apply_renice` | [app.rs:834](../src/app.rs#L834) | `setpriority`, after `still_same` | target, nice | — | `stat` (via `still_same`) | changed/ended → "nothing was sent"; error → message | `ask_renice`, `key_confirm_renice` |
| `still_same` | [app.rs:849](../src/app.rs#L849) | Is the target still the same process (PID + start time)? | `&Target` | `bool`; **false** also sets "changed or ended: nothing was sent" and asks for a refresh | `stat` (via `still_running`) | unreadable counts as ended | `pause_or_resume`, `apply_renice` |
| `refresh_soon` | [app.rs:558](../src/app.rs#L558) | Make the next loop pass refresh | — | — | — | `checked_sub` None → unchanged | after actions |
| `selected_process` | [app.rs:566](../src/app.rs#L566) | Highlighted process | — | `Option<&Process>`; **None** if empty | — | — | `selected_target`, `move_to` |
| `target_of` | [app.rs:572](../src/app.rs#L572) | `Process` → `Target` | `&Process` | `Target` | — | — | several |
| `selected_target` | [app.rs:584](../src/app.rs#L584) | Highlighted as `Target` | — | `Option<Target>` | — | — | `start_end`, `ask_renice`, `key_normal` |
| `family_of` | [app.rs:588](../src/app.rs#L588) | Descendants as targets with depth | `&Target` | `Vec<(Target, usize)>` | — | — | `start_end` |
| `order_rows` | [app.rs:597](../src/app.rs#L597) | Filter + sort, or tree rows | — | — | — | ties broken by PID | `new`, `refresh`, `reorder` |
| `reorder` | [app.rs:618](../src/app.rs#L618) | `order_rows` + keep selection | — | — | — | — | key handlers |
| `move_by` / `move_to` | [app.rs:623](../src/app.rs#L623), [app.rs:632](../src/app.rs#L632) | Move highlight (clamped) | delta / row | — | — | empty list → no selection | keys, `restore_selection`, `select_pid` |
| `restore_selection` | [app.rs:642](../src/app.rs#L642) | Find the same (PID, start time) again | — | — | — | gone → same row number | `refresh`, `reorder` |
| `select_pid` | [app.rs:655](../src/app.rs#L655) | Highlight a PID (e.g. a zombie's parent) | `pid` | — | — | not shown → nothing | `start_end` |
| `needs_admin` | [app.rs:663](../src/app.rs#L663) | The one refusal sentence | `&Target` | `" ✗ NAME (PID) needs administrator rights: restart LPM as administrator"` | — | — | `may_act_on`, `end_group`, `ask_renice` |
| `protected_family` | [app.rs:668](../src/app.rs#L668) | The family refusal sentence | `&[String]` (member names) | `" ✗ This family contains protected processes (NAME, NAME): end them one by one"` | — | — | `end_group` |
| `describe` | [app.rs:677](../src/app.rs#L677) | "bash (812)" / "… and N other processes" | `&[Target]` | `String` | — | — | `tick`, `ui` |
| `matches` | [app.rs:691](../src/app.rs#L691) | Filter test: name, command, or exact PID | process, filter | `bool` | — | — | `order_rows` |
| `compare` | [app.rs:698](../src/app.rs#L698) | Ascending order for a column | a, b, `SortBy` | `Ordering` | — | `total_cmp` for floats | `order_rows` |

### actions.rs

| Function | File:line | Purpose | Inputs | Output | Errors | Called by |
|---|---|---|---|---|---|---|
| `Signal::number` | [actions.rs:14](../src/actions.rs#L14) | libc signal number | `self` | `c_int` | — | `send_signal` |
| `Signal::name` | [actions.rs:23](../src/actions.rs#L23) | "SIGTERM" etc. | `self` | `&'static str` | — | `send_signal` |
| `send_signal` | [actions.rs:35](../src/actions.rs#L35) | `kill()` system call | `pid`, `Signal` | `Result<(), String>`; **Ok** = delivered, not obeyed | → `explain_error` | `app.rs` |
| `set_nice` | [actions.rs:45](../src/actions.rs#L45) | `setpriority()` | `pid`, `nice` | `Result<(), String>` | → `explain_error` | `apply_renice` |
| `my_uid` | [actions.rs:56](../src/actions.rs#L56) | Effective UID of LPM (`geteuid`) | none | `u32`, 0 = root | cannot fail | `main`, `app`, `consequences`, `ui` |
| `explain_error` | [actions.rs:60](../src/actions.rs#L60) | errno → sentence | `io::Error`, what | `String` | EPERM, EACCES, ESRCH, other ([actions.rs:62-70](../src/actions.rs#L62-L70)) | `send_signal`, `set_nice` |

### safety.rs

| Function | File:line | Purpose | Inputs | Output | Files | Errors | Called by |
|---|---|---|---|---|---|---|---|
| `assess` | [safety.rs:25](../src/safety.rs#L25) | Block or warn before ending | `&Target`, `&Snapshot` | `Verdict`. **Block** (+ PID to select) or **Allow** (warnings, `needs_yes`) | `stat` (fresh), `cgroup`, `/etc/login.defs` | gone → Block; start time differs → Block; zombie → Block + select parent; LPM itself → Block ([safety.rs:27-53](../src/safety.rs#L27-L53)) | `start_end` |
| `block` | [safety.rs:90](../src/safety.rs#L90) | `Block` with no selection | message | `Verdict` | — | — | `assess` |
| `name_of` / `command_of` | [safety.rs:94](../src/safety.rs#L94), [safety.rs:98](../src/safety.rs#L98) | Look up in the snapshot | snap, pid | `String` ("?" / "" if absent) | — | — | `assess` |
| `ancestors` | [safety.rs:103](../src/safety.rs#L103) | LPM's parent chain, stops before PID 1 | snap, pid | `Vec<i32>` | — | loop guard ([safety.rs:107](../src/safety.rs#L107)) | `assess` |
| `is_interactive_shell` | [safety.rs:118](../src/safety.rs#L118) | Shell with only options (no script, no `-c`) | name, command | `bool` | — | — | `assess` |
| `system_reason` | [safety.rs:131](../src/safety.rs#L131) | Why it is a system process | target, flags, cgroup, UID_MIN | `Option<String>`; **None** = not system | — | — | `assess` |
| `system_service` | [safety.rs:148](../src/safety.rs#L148) | `/system.slice/X.service` → `X.service` | cgroup | `Option<String>` | — | — | `system_reason` |
| `read_cgroup` | [safety.rs:156](../src/safety.rs#L156) | Read `/proc/<pid>/cgroup` | pid | `String` ("" on error) | `cgroup` | → "" | `assess` |
| `first_normal_uid` | [safety.rs:162](../src/safety.rs#L162) | UID_MIN, default 1000 | none | `u32` | `/etc/login.defs` | → 1000 | `assess` |
| `parse_uid_min` | [safety.rs:168](../src/safety.rs#L168) | Find `UID_MIN n` | text | `Option<u32>` | — | — | `first_normal_uid` |

### consequences.rs

| Function | File:line | Purpose | Inputs | Output | /proc | Errors | Called by |
|---|---|---|---|---|---|---|---|
| `assess` | [consequences.rs:32](../src/consequences.rs#L32) | Service, ports, files being written | `pid`, `owner: &str` (the process owner's user name, from `Users` through `Target.owner`) | `Findings` (warnings + `Option<Service>`) | `cgroup`, `fd/`, `fdinfo/`, `net/tcp`, `net/tcp6` | cgroup unreadable → no service; `fd` unreadable → "Can't check…" warning ([consequences.rs:50-53](../src/consequences.rs#L50-L53)) | `start_end` ([app.rs:384](../src/app.rs#L384)) |
| `service_of` | [consequences.rs:87](../src/consequences.rs#L87) | cgroup → (unit, is user service) | cgroup text | `Option<(String, bool)>` | — | — | `assess` |
| `systemctl` | [consequences.rs:96](../src/consequences.rs#L96) | `systemctl` aimed at the manager that runs this service | `&Service` | `Command` | — | — | `restart_policy`, `stop_service` |
| `manager_args` | [consequences.rs:104](../src/consequences.rs#L104) | `[]` (system service), `["--user"]` (normal user), or `["--user", "--machine=OWNER@"]` (user service, LPM is root) | `user`, `root`, `owner` | `Vec<String>` | — | — | `systemctl` |
| `restart_policy` | [consequences.rs:113](../src/consequences.rs#L113) | `systemctl show -p Restart --value` | `&Service` | `Option<String>`; **None** if it failed or was empty | — | → None | `assess` |
| `service_warning` | [consequences.rs:120](../src/consequences.rs#L120) | The box sentence (keys, not commands) | unit, restart, can_stop | `String` | — | — | `assess` |
| `stop_service` | [consequences.rs:138](../src/consequences.rs#L138) | `systemctl [--user [--machine=OWNER@]] --no-block --no-ask-password stop UNIT` | `&Service` | `Result<(), String>`; **Err** "could not run systemctl" or "needs administrator rights" | — | any non-zero exit → the rights sentence ([consequences.rs:146](../src/consequences.rs#L146)) | `App::stop_service` |
| `open_files` | [consequences.rs:153](../src/consequences.rs#L153) | List fds with their targets and write access | pid | `Option<Vec<OpenFile>>`; **None** if `fd/` unreadable | `fd/`, `fdinfo/<n>` | fd closed meanwhile → skipped | `assess` |
| `parse_flags` | [consequences.rs:173](../src/consequences.rs#L173) | Octal `flags:` from fdinfo | text | `Option<u32>` | — | — | `open_files` |
| `is_writable` | [consequences.rs:179](../src/consequences.rs#L179) | Access mode ≠ read-only | flags | `bool` | — | — | `open_files` |
| `written_paths` | [consequences.rs:184](../src/consequences.rs#L184) | Real files open for writing, no duplicates | files | `Vec<String>` | — | — | `assess` |
| `short_path` | [consequences.rs:199](../src/consequences.rs#L199) | Paths > 50 chars → `…/folder/file` | path | `String` | — | — | `assess` |
| `socket_inode` | [consequences.rs:214](../src/consequences.rs#L214) | `socket:[N]` → N | target | `Option<u64>` | — | — | `assess` |
| `listening_ports` | [consequences.rs:219](../src/consequences.rs#L219) | Ports in LISTEN owned by these inodes | inodes | `Vec<u16>` sorted, unique | `net/tcp`, `net/tcp6` | unreadable → "" | `assess` |
| `parse_listening` | [consequences.rs:234](../src/consequences.rs#L234) | Parse those tables | text, inodes | `Vec<u16>` | — | bad lines skipped | `listening_ports` |

### ui.rs

| Function | File:line | Purpose | Inputs | Output | Called by |
|---|---|---|---|---|---|
| `print_table` | [ui.rs:30](../src/ui.rs#L30) | `--once` table, busiest first, summary, problems | snapshot, users | `io::Result<()>`; **Err** = a write to stdout failed (e.g. closed pipe), returned instead of the panic `println!` would cause | `run_once` |
| `draw` | [ui.rs:53](../src/ui.rs#L53) | Header (with ` ⚠ ROOT` as root, [ui.rs:69](../src/ui.rs#L69)), table, status line ([ui.rs:153](../src/ui.rs#L153)), key hints ([ui.rs:178](../src/ui.rs#L178)), box | frame, app | screen | `run` |
| `popup_text` | [ui.rs:189](../src/ui.rs#L189) | Title and lines of the current box | app | `Option<(String, Vec<String>)>`; **None** = no box | `draw` |
| `draw_start` | [ui.rs:262](../src/ui.rs#L262) | Start screen box | frame | screen | `start_screen_keys` |
| `draw_password` | [ui.rs:276](../src/ui.rs#L276) | Password box: one dot per typed character, an optional note ("Checking…", "Wrong password…") | frame, `typed: usize`, `note: Option<&str>` | screen. It receives only the COUNT of characters, never the password | `password_box` |
| `password_dots` | [ui.rs:291](../src/ui.rs#L291) | `n` → `n` × `•` | `typed: usize` | `String` | `draw_password` |
| `tries_left_text` | [ui.rs:296](../src/ui.rs#L296) | "✗ Wrong password (2 tries left)" / "(1 try left)" | `left: u32` | `String` | `password_box` |
| `draw_popup` | [ui.rs:301](../src/ui.rs#L301) | Centred bordered box | frame, title, lines | screen | `draw`, `draw_start`, `draw_password` |
| `fit` | [ui.rs:320](../src/ui.rs#L320) | Cut with `+` like ps | text, width | `String` | tables |
| `cpu_time` | [ui.rs:331](../src/ui.rs#L331) | ticks → `m:ss.hh` | ticks, ticks/s | `String` | tables |
| `mem_percent` | [ui.rs:336](../src/ui.rs#L336) | part / total × 100; 0 if total 0 | kB, kB | `f64` | `draw` |
| `human_kb` | [ui.rs:341](../src/ui.rs#L341) | kB → "293 MB" / "2.1 GB" | kB | `String` | `draw` |
| `uptime_text` | [ui.rs:347](../src/ui.rs#L347) | seconds → "1d 3h 46m" | secs | `String` | `draw` |

---

## 5. Data structures

`#[derive(...)]` asks the compiler to write standard abilities: `Debug` (print with `{:?}`), `Clone` (explicit copy), `Copy` (automatic copy, small types), `PartialEq` (`==`), `Default` (all-zero value).

### `Process` ([process.rs:49](../src/process.rs#L49)), `Debug, Clone`

| Field | Type | Source | Why this type |
|---|---|---|---|
| `pid` | `i32` | folder name `/proc/<pid>` | the kernel's `pid_t` is 32-bit signed |
| `ppid` | `i32` | `stat` field 4 | same kind as `pid` |
| `uid` | `u32` | `status` `Uid:` 2nd number (effective) | the kernel's `uid_t` is 32-bit unsigned |
| `state` | `ProcState` | `stat` field 3 | named states, checked by `match` |
| `name` | `String` | `stat` field 2, between first `(` and last `)` | owned text; kernel cuts it to 15 chars |
| `rss_kb` | `u64` | `status` `VmRSS:` (0 if missing) | never negative |
| `cpu_ticks` | `u64` | `stat` fields 14 + 15 | ticks only grow |
| `start_time` | `u64` | `stat` field 22 | with `pid`, identifies a process across PID reuse |
| `cpu_percent` | `f64` | computed by `calculate_cpu` | a fraction; can exceed 100 on several cores |
| `priority` | `i64` | `stat` field 18 | can be negative for real-time |
| `nice` | `i64` | `stat` field 19 | −20…19 |
| `command` | `String` | `cmdline` joined with spaces, or `[name]` | full command for display and filter |

### `ProcState` ([process.rs:4](../src/process.rs#L4)), `Debug, Clone, Copy, PartialEq`

`Running` R · `Sleeping` S · `DiskSleep` D · `Stopped` T · `TracingStop` t · `Zombie` Z · `Dead` X/x · `Idle` I · `Other(char)` any other letter. Words: [process.rs:33-44](../src/process.rs#L33-L44).

### `Snapshot` ([collector.rs:24](../src/collector.rs#L24)), no derives

| Field | Type | Meaning |
|---|---|---|
| `processes` | `Vec<Process>` | sorted by PID |
| `problems` | `Vec<Problem>` | unexpected failures only |
| `vanished` | `usize` | ended mid-scan (normal, counted) |
| `taken_at` | `Instant` | start of the scan, for CPU % |

### `Problem` ([collector.rs:34](../src/collector.rs#L34)), `Debug` + `Display`

`Unreadable { pid, file, error: io::Error }` · `BadFormat { pid, file }` · `ListEntry { error }`. `file` is `&'static str` because it is always a fixed name. `error` keeps the original message.

### `ReadError` ([collector.rs:57](../src/collector.rs#L57)), private

`Gone` (counted as vanished) · `Problem(Problem)` (reported).

### `StatFields` ([collector.rs:123](../src/collector.rs#L123)) and `Fresh` ([collector.rs:245](../src/collector.rs#L245))

`StatFields`: name, state, ppid, cpu_ticks, start_time, priority, nice, flags, the values taken from one `stat` line. `Fresh`: state, ppid, start_time, flags, a just-now look used by `safety::assess`.

Constants: `ESRCH = 3` ([collector.rs:13](../src/collector.rs#L13)); field positions 3, 4, 9, 14, 15, 18, 19, 22 ([collector.rs:15-22](../src/collector.rs#L15-L22)).

### `SystemInfo` ([system.rs:6](../src/system.rs#L6)), `Debug, Default, Clone, Copy, PartialEq`

`mem_total_kb`, `mem_available_kb` (`/proc/meminfo`), `load: [f64; 3]` (`/proc/loadavg`), `uptime_secs` (`/proc/uptime`). `Default` gives all zeros, the value shown when a file can't be read.

### `Users` ([users.rs:7](../src/users.rs#L7))

`names: HashMap<u32, String>`, a cache read once.

### `SortBy` ([app.rs:24](../src/app.rs#L24)), `Debug, Clone, Copy, PartialEq`

`Cpu`, `Mem`, `Time`, `Pid`, `Name`.

### `Target` ([app.rs:51](../src/app.rs#L51)), `Debug, Clone, PartialEq`

| Field | Type | Why |
|---|---|---|
| `pid`, `start_time` | `i32`, `u64` | identify the exact process later |
| `name`, `owner` | `String` | for messages and box titles |
| `uid` | `u32` | permission check (`may_act_on`, `end_group`) |
| `nice` | `i64` | renice from/to |
| `paused` | `bool` | state was `Stopped` |

### `EndBox` ([app.rs:63](../src/app.rs#L63)), `Debug, Clone, PartialEq`

| Field | Type | Meaning |
|---|---|---|
| `target` | `Target` | the selected process |
| `warnings` | `Vec<String>` | safety + consequences + family sentences |
| `needs_yes` | `bool` | 🔒: a word must be typed |
| `typed` | `String` | typed so far |
| `family` | `Vec<(Target, usize)>` | descendants and depth, tree order |
| `show_family` | `bool` | `v` toggles the list |
| `service` | `Option<Service>` | `Some` + `can_stop` → `s` / "stop" |

There is no `admin` field any more: whether LPM is root is a fact of the whole session.

### `Mode` ([app.rs:75](../src/app.rs#L75)), `Debug, Clone, PartialEq`

`Normal` · `Filtering` · `ConfirmEnd(EndBox)` · `Waiting { targets, since: Instant, forced }` · `ConfirmForce(Vec<Target>)` · `ConfirmRenice { target, new_nice }`. Exactly one is active; the mode decides what a key means.

### `App` ([app.rs:86](../src/app.rs#L86))

`snapshot`, `system`, `rows` (indexes into `snapshot.processes`), `prefixes` (tree lines), `table` (ratatui selection), `selected` (private: (PID, start time)), `users`, `last_refresh`, `running`, `refresh_error`, `sort_by`, `descending`, `filter`, `tree`, `mode`, `message`. Nothing holds a pending administrator action any more.

### `Signal` ([actions.rs:6](../src/actions.rs#L6)), `Debug, Clone, Copy, PartialEq`

`Term` (15), `Kill` (9), `Stop`, `Cont`.

### `Verdict` ([safety.rs:18](../src/safety.rs#L18))

`Block { message, select: Option<i32> }` · `Allow { warnings, needs_yes }`. Safety constants: `PF_KTHREAD` 0x200000, `NOBODY_UID` 65534, `DYNAMIC_UIDS` 61184–65519, `SHELLS` ([safety.rs:10-15](../src/safety.rs#L10-L15)).

### `Service` ([consequences.rs:12](../src/consequences.rs#L12)), `Debug, Clone, PartialEq`

| Field | Type | Source |
|---|---|---|
| `unit` | `String` | last `*.service` in the cgroup path (not `user@…`) |
| `user` | `bool` | the path contains `/user@` |
| `can_stop` | `bool` | `user \|\| my_uid() == 0` ([consequences.rs:38](../src/consequences.rs#L38)) |
| `owner` | `String` | the process owner's user name, passed in by `start_end` from `Target.owner` ([consequences.rs:41](../src/consequences.rs#L41), [app.rs:384](../src/app.rs#L384)); `Target.owner` comes from `Users::name(uid)`. A name, not a UID, because `--machine=NAME@` takes a user name |

### `Findings` ([consequences.rs:20](../src/consequences.rs#L20)) and `OpenFile` ([consequences.rs:26](../src/consequences.rs#L26))

`Findings { warnings, service }`. `OpenFile { target, writable }`: where `/proc/<pid>/fd/<n>` points, and whether it was opened for writing.

### `Start` ([main.rs:52](../src/main.rs#L52)), private, no derives

What the start screens decided.

| Variant | Meaning |
|---|---|
| `Quit` | `q` on the start screen: LPM ends |
| `User(Option<String>)` | Normal-user session. `Some(reason)` when administrator was wanted but not obtained (shown in the status line); `None` when `u` was chosen |
| `Admin` | sudo accepted the password (or needed none): relaunch as root |

Why an enum: the three outcomes carry different data, and `main` must handle each one (`match` checks this).

### `Secret` ([main.rs:101](../src/main.rs#L101)), private

A **tuple struct** (a struct whose one field has no name, reached as `.0`) holding the password as it is typed. It implements the **`Drop`** trait: Rust calls `drop` automatically when the value is thrown away, on every path, including `?` and `return` ([main.rs:103-111](../src/main.rs#L103-L111)). There it overwrites every byte with 0. Zero bytes are valid UTF-8, so the `String` stays valid. `ptr::write_volatile` stops the compiler from removing writes to memory that is about to be freed.

It is created with room for 256 bytes ([main.rs:116](../src/main.rs#L116)), and typing beyond that is refused ([main.rs:130](../src/main.rs#L130)). So the text never moves to a bigger buffer, which would leave an unwiped copy behind.

---

## 6. Data flow from the kernel to the screen

```mermaid
flowchart LR
    DIR["/proc listing"] -->|"parse::<i32>"| PID
    STAT["/proc/PID/stat"] -->|"read_file, parse_stat"| SF["StatFields"]
    STATUS["/proc/PID/status"] -->|"vmrss_field, effective_uid"| MU["rss_kb, uid"]
    CMD["/proc/PID/cmdline"] -->|"command_line"| C["command"]
    PID --> P["Process"]
    SF --> P
    MU --> P
    C --> P
    P --> S1["Snapshot (now)"]
    S0["Snapshot (previous)"] --> CPU["calculate_cpu"]
    S1 --> CPU --> APP["App.snapshot"]
    APP -->|"order_rows (filter, sort or tree)"| ROWS["App.rows"]
    PW["/etc/passwd"] -->|"Users::name"| ROWS
    ROWS -->|"ui::draw: fit, cpu_time, mem_percent"| SCREEN["table row"]
```

### Worked example: `sleep 100000`, PID 182952 (lab process)

Read from the real machine on 2026-11-28.

**1. `stat`** (beginning):
```
182952 (sleep) S 13725 182952 13725 34821 13725 4194304 518 0 0 0 0 0 0 0 20 0 1 0 3413471 18075648 2000 …
```
`parse_stat` ([collector.rs:196](../src/collector.rs#L196)) finds `(` and the last `)` → name `sleep`. `rest` starts at field 3, so field N is `rest[N-3]` ([collector.rs:214](../src/collector.rs#L214)):

| Field | Value | Becomes |
|---|---|---|
| 3 state | `S` | `ProcState::Sleeping` |
| 4 ppid | `13725` | `ppid` |
| 9 flags | `4194304` (0x400000) | PF_KTHREAD (0x200000) not set → not a kernel thread |
| 14 + 15 utime + stime | `0 + 0` | `cpu_ticks = 0` |
| 18 priority | `20` | `priority` |
| 19 nice | `0` | `nice` |
| 22 starttime | `3413471` | `start_time` |

**2. `status`**: `Uid: 1000 1000 1000 1000` → `uid = 1000`; `VmRSS: 8116 kB` → `rss_kb = 8116`.

**3. `cmdline`**: `sleep\0100000\0` → `"sleep 100000"`.

**4. CPU %**: ticks did not change between readings, so 0.0 ([collector.rs:110-111](../src/collector.rs#L110-L111)). `CLK_TCK` is 100 here.

**5. Display** (`lpm --once`):
```
    PID USER      PRI  NI STATE      CPU%   RES(KB)      TIME+  COMMAND
 182952 osasmaa    20   0 sleeping    0.0      8116    0:00.00  sleep 100000
```
`ps -o pid,ppid,user,pri,ni,s,rss,time,args -p 182952` gives `182952 13725 osasmaa 19 0 S 8116 00:00:00 sleep 100000`. Everything matches except PRI: ps's `pri` column uses a different scale from `stat` field 18 (see §10).

**6. If you pressed `k` on it** (as its owner): `safety::assess` finds no block. It is not paused, not LPM's shell, its cgroup `0::/non-systemd` names no service, and UID 1000 ≥ UID_MIN. `consequences::assess` finds no service and no listening port. Its fds 0–2 are `/dev/pts/5`, which is skipped as a terminal, so no warning; `needs_yes` is false.

---

## 7. Error handling

| Situation | errno / kind | Outcome group | What the code does | Where |
|---|---|---|---|---|
| `/proc` cannot be listed at start | any `io::Error` | Fatal | `App::new` returns `Err`; `main` returns it; Rust prints `Error: …` | [collector.rs:70](../src/collector.rs#L70), [main.rs:36](../src/main.rs#L36) |
| `/proc` cannot be listed on refresh | any | Unexpected | old data kept; status "⚠ Refresh failed" | [app.rs:147-150](../src/app.rs#L147-L150) |
| A `/proc` entry fails | any | Unexpected | `Problem::ListEntry` | [collector.rs:73-75](../src/collector.rs#L73-L75) |
| Process ended before open / after open | 2 ENOENT / 3 ESRCH | Gone | counted in `vanished` | [collector.rs:174-176](../src/collector.rs#L174-L176), [collector.rs:84](../src/collector.rs#L84) |
| Other read error (e.g. 13 EACCES) | other | Unexpected | `Problem::Unreadable` | [collector.rs:177](../src/collector.rs#L177) |
| `stat` unparsable / `Uid:` missing / bad `VmRSS` | parse | Unexpected | `Problem::BadFormat` | [collector.rs:141](../src/collector.rs#L141), [collector.rs:149](../src/collector.rs#L149), [collector.rs:152](../src/collector.rs#L152) |
| No `VmRSS` line | — | Field missing | `rss_kb = 0` | [collector.rs:144](../src/collector.rs#L144) |
| Header file unreadable | any | Field missing | value 0 | [system.rs:22-34](../src/system.rs#L22-L34) |
| `/etc/passwd` unreadable | any | Field missing | numbers shown instead of names | [users.rs:15](../src/users.rs#L15) |
| Start screen or password box: drawing or reading a key fails | `io::Error` | Fatal | terminal restored first, then the error goes up to `main` | [main.rs:61-64](../src/main.rs#L61-L64) |
| sudo works without a password (`sudo -n true` succeeds) | exit 0 | (accepted) | password box skipped | [main.rs:75-77](../src/main.rs#L75-L77) |
| Esc or Ctrl+C in the password box | not an error | Fallback | normal-user mode + notice "No password entered" | [main.rs:128-129](../src/main.rs#L128-L129) |
| Wrong password, tries left | `sudo -S -v` exit ≠ 0 | Retry | note "✗ Wrong password (N tries left)", field cleared | [main.rs:142-149](../src/main.rs#L142-L149) |
| Wrong password 3 times | exit ≠ 0 | Fallback | normal-user mode + notice "Wrong password 3 times" | [main.rs:144-148](../src/main.rs#L144-L148) |
| sudo cannot be started (not installed) | spawn error | Fallback | normal-user mode + notice "Could not start sudo (…)" | [main.rs:151-153](../src/main.rs#L151-L153) |
| Writing the password into sudo's pipe fails | `io::Error` (e.g. broken pipe) | Ignored | sudo's exit status decides | [main.rs:185-187](../src/main.rs#L185-L187) |
| `current_exe` fails | `io::Error` | Fallback | normal-user mode + notice | [main.rs:196-199](../src/main.rs#L196-L199) |
| `sudo -n EXE --admin` cannot start | spawn error | Fallback | normal-user mode + notice "Could not start LPM as administrator" | [main.rs:200-203](../src/main.rs#L200-L203) |
| Root copy exits with code ≠ 0 (or by a signal → 1) | child exit code | Exit | stderr "LPM (administrator) ended with an error (code N)"; parent exits with N; no fallback | [main.rs:204-208](../src/main.rs#L204-L208) |
| Acting on another user's process as non-root | (checked before the call) | Refusal | `needs_admin` sentence, nothing sent | [app.rs:361-368](../src/app.rs#L361-L368) |
| Lowering nice as non-root | (checked before) | Refusal | `needs_admin` sentence | [app.rs:538-542](../src/app.rs#L538-L542) |
| Family has another user's member, non-root | (checked before) | Refusal | `needs_admin`, nothing sent to anyone | [app.rs:436-440](../src/app.rs#L436-L440) |
| Family member that safety blocks (gone, zombie, LPM itself…) | (checked before) | Gone / skipped | that member is left out; the rest are ended | [app.rs:447](../src/app.rs#L447) |
| Family member that needs "yes" (protected) | (checked before) | Refusal | `protected_family` sentence, nothing sent to anyone | [app.rs:448](../src/app.rs#L448), [app.rs:452-456](../src/app.rs#L452-L456) |
| Process changed/ended while the box was open | start time differs | Gone | "nothing was sent" | [app.rs:413-419](../src/app.rs#L413-L419) |
| Process changed/ended before pause, resume or priority change | start time differs, or `stat` unreadable | Gone | "changed or ended: nothing was sent", refresh soon | [app.rs:849-859](../src/app.rs#L849-L859) |
| Pausing a process that safety blocks (LPM itself, zombie, gone) | (checked before) | Refusal | safety's message, nothing sent | [app.rs:778-782](../src/app.rs#L778-L782) |
| Pausing a protected process (LPM's shell/terminal, PID 1, kernel thread, system process) | (checked before) | Refusal | "is protected… Press k to see why", nothing sent | [app.rs:783-791](../src/app.rs#L783-L791) |
| `kill` / `setpriority` fails | 1 EPERM, 13 EACCES, 3 ESRCH, other | Unexpected | sentence via `explain_error` | [actions.rs:60-72](../src/actions.rs#L60-L72) |
| Still there 5 s after SIGTERM | — | — | `ConfirmForce` | [app.rs:181-183](../src/app.rs#L181-L183) |
| Still there 5 s after SIGKILL | — | — | "probably waiting for the disk (state D)" | [app.rs:175-180](../src/app.rs#L175-L180) |
| `fd/` unreadable | any | Unexpected (shown) | warning "Can't check its open files…" | [consequences.rs:50-53](../src/consequences.rs#L50-L53) |
| `systemctl show` fails | exit ≠ 0 | Field missing | no Restart= detail in the warning | [consequences.rs:113-117](../src/consequences.rs#L113-L117) |
| `systemctl stop` fails | exit ≠ 0 | Unexpected | "Stopping X needs administrator rights" | [consequences.rs:143-147](../src/consequences.rs#L143-L147) |
| `--once` output into a pipe the reader closed (`lpm --once \| head`) | 32 EPIPE / `BrokenPipe` | Normal end | stop printing, exit 0 (before: panic, exit 101) | [ui.rs:30](../src/ui.rs#L30), [main.rs:277](../src/main.rs#L277) |
| `--once` other write error | other `io::Error` | Fatal | returned to `main`, Rust prints `Error: …` | [main.rs:278](../src/main.rs#L278) |

### Match with `lab/notes/conventions.md`

Matches:
- Errno 2 and 3 both mean "gone" (conventions lines 6-11): [collector.rs:174](../src/collector.rs#L174).
- Gone processes are counted as "vanished" (line 16): [collector.rs:84](../src/collector.rs#L84), shown in the header and the `--once` summary.
- Field missing → 0 (line 17); unexpected → skipped and recorded (lines 18-19).
- The collector never prints (line 22): `collector.rs` has no `print!`/`println!`/`eprint!`.
- The UI shows a summary like "(1 unreadable)" (line 24): `--once` prints `N processes (M unreadable, K vanished during scan)` ([ui.rs:41-46](../src/ui.rs#L41-L46)).
- PID reuse before a kill is handled with (PID, start time) (lines 31-32): [collector.rs:235](../src/collector.rs#L235), [safety.rs:30](../src/safety.rs#L30).

Mismatches:
1. **Line 25**: "main prints the message". `main` returns the error and Rust's runtime prints it in debug form (`Error: Os { … }`). There is no friendly message ([main.rs:36](../src/main.rs#L36)).
2. **Line 33**: "error entries are skipped (`.flatten()`)". The code records them as `Problem::ListEntry` ([collector.rs:73-75](../src/collector.rs#L73-L75)). Here the conventions file is out of date.
3. The conventions cover only reading `/proc`. They say nothing about errors from acting (signals, sudo, systemctl), so §7 rows from "Start screen" down have no convention to compare with.

---

## 8. Concurrency model

- **One thread.** No threads and no async code. The loop in `run` does everything in turn: draw, wait ≤ 250 ms for a key, `tick`, refresh ([main.rs:212-243](../src/main.rs#L212-L243)).
- **Blocking calls freeze the screen briefly.** `App::new` sleeps 0.5 s ([app.rs:109](../src/app.rs#L109)). `consequences::assess` runs `systemctl show` and waits for it ([consequences.rs:114](../src/consequences.rs#L114)). `stop_service` uses `--no-block`, so it does not wait for the stop itself ([consequences.rs:140](../src/consequences.rs#L140)). Ending a family runs `safety::assess` on each member first, one after another ([app.rs:445-451](../src/app.rs#L445-L451)).
- **Two LPM processes in administrator mode.** After the relaunch, the original (non-root) LPM waits inside `status()` for the root copy, which owns the terminal ([main.rs:200](../src/main.rs#L200)). They never run at the same time in any useful sense: the parent only waits.
- **The system changes while LPM looks.** A snapshot is not an instant photo; that is why every action re-checks PID + start time first.
- **Waiting for a kill is polling.** `tick` re-reads `stat` of each target on every loop pass, about 4 times a second ([app.rs:160-164](../src/app.rs#L160-L164)).

---

## 9. Design decisions and alternatives

| Decision | Reason | Alternative rejected |
|---|---|---|
| **Rights decided at launch**, fixed for the session ([main.rs:26-34](../src/main.rs#L26-L34)) | Simple to reason about: one fact (`my_uid() == 0`) instead of per-box `admin` flags, offers and pending sudo actions. Suits people who start LPM from an app menu | The old model: per-action `sudo`, the `a` key repeating a refused action as administrator, and lending the terminal to sudo mid-session (`AdminAction`, `Offer`, `admin_request`, `run_as_admin`, all removed) |
| **Password box inside LPM's screen, piped to `sudo -S -p "" -v`** ([main.rs:114-158](../src/main.rs#L114-L158), [main.rs:177-190](../src/main.rs#L177-L190)) | People who start LPM from an app menu never see a raw terminal prompt, and sudo's messages cannot draw over the screen. The pipe keeps the password off the command line and out of the environment. `sudo -v` remembers it, so `sudo -n EXE --admin` then starts without a second prompt. `sudo` keeps `TERM`, so the root copy draws correctly | sudo's own prompt in the terminal (`sudo -v` before the TUI; the earlier design, where LPM never saw the password): breaks the screen for launcher users; `pkexec` (graphical dialog): no polkit agent on WSL, and it clears `TERM`; passing the password as an argument or environment variable: readable by other programs in `/proc/<pid>/cmdline` or `/proc/<pid>/environ` |
| `sudo -n true` first, box only if needed ([main.rs:162-170](../src/main.rs#L162-L170)) | No pointless password request when sudo would not ask (recent use, `NOPASSWD`) | Always showing the box |
| The password is wiped on drop and never reallocated (`Secret`, [main.rs:101-111](../src/main.rs#L101-L111), [main.rs:116](../src/main.rs#L116)) | It lives in LPM's memory only as long as needed, and leaves no copies in freed memory | A plain `String` (freed but not cleared); an extra crate such as `zeroize`: one more dependency for a few lines |
| `ui::draw_password` gets the character COUNT, not the text ([ui.rs:276](../src/ui.rs#L276)) | The drawing code never touches the password | Passing the password and masking inside the UI |
| 3 tries, then normal user ([main.rs:49](../src/main.rs#L49), [main.rs:144-148](../src/main.rs#L144-L148)) | Same as sudo's own default; a mistake should not close LPM | Unlimited tries; exiting on refusal |
| Parent exits with the child's status, and says so if it is not 0 ([main.rs:204-208](../src/main.rs#L204-L208)) | Scripts and launchers see the real result; a person sees why the window ended | Ignoring the child's status; exiting silently |
| Fallback to normal user with a notice ([main.rs:31](../src/main.rs#L31), [main.rs:37](../src/main.rs#L37)) | A wrong password should not close LPM | Exiting on refusal |
| The start screens restore the terminal before returning their result ([main.rs:60-65](../src/main.rs#L60-L65)) | An error on the start screen must not leave the terminal raw for sudo or the shell | `?` inside the same function as `restore()`, which skips the restore on error |
| **One refusal sentence**, `needs_admin` ([app.rs:663](../src/app.rs#L663)) | Same wording everywhere; tells the user the one thing that works | Different texts per action; offering `a` |
| **Safety on every family member** ([app.rs:441-456](../src/app.rs#L441-L456)) | As root, ownership no longer limits a family, so each member must pass the same checks as a single process. A protected member (needs "yes") refuses the whole family, because one "yes" per member cannot be asked in this box | Ownership check only (the previous code); skipping protected members silently |
| **`--machine={owner}@` for user services under root** ([consequences.rs:104-110](../src/consequences.rs#L104-L110)) | As root, plain `systemctl --user` reaches root's own manager. The owner comes from the process's UID through `Users`, so another user's service reaches that user's manager | `$SUDO_USER` (the previous code): wrong for another user's service, and missing on a direct root login; `runuser -u USER systemctl --user …` |
| `can_stop = user \|\| root` ([consequences.rs:38](../src/consequences.rs#L38)) | Users may stop their own user services; system services need root | Always offering `s` and letting systemctl fail |
| Absolute `Exec=/usr/local/bin/lpm` in the launchers | Desktop sessions often lack `~/.cargo/bin` on PATH; a root-owned copy is safer to relaunch as root. Install steps in `README.md` and `docs/release.md` | `Exec=lpm`, relying on PATH |
| `--no-ask-password` on `systemctl stop` ([consequences.rs:140](../src/consequences.rs#L140)) | No polkit prompt may appear inside the TUI | Letting systemctl prompt |
| Header tag ` ⚠ ROOT` ([ui.rs:69](../src/ui.rs#L69)) | The user always sees the session's power | No indicator |
| Identify by (PID, start time) ([collector.rs:235](../src/collector.rs#L235)) | PIDs are reused | PID alone |
| Polite SIGTERM, then offer SIGKILL after 5 s ([app.rs:19](../src/app.rs#L19)) | Lets programs save | SIGKILL at once |
| Family ended deepest first, parent last ([app.rs:457-459](../src/app.rs#L457-L459)) | Children are not re-parented mid-operation | Parent first |
| Safety blocks/warnings in a separate module ([safety.rs:25](../src/safety.rs#L25)) | Protect layer kept apart from key handling | Checks inline in `app.rs` |
| CPU % from two snapshots matched by (PID, start time) ([collector.rs:95-114](../src/collector.rs#L95-L114)) | Same method as top | Using total CPU time since start |
| `VmRSS` for memory | Matches `ps` | `stat` field 24 × page size |
| Name up to the **last** `)` ([collector.rs:198](../src/collector.rs#L198)) | Names may contain `)` | First `)` |
| Collector returns problems, never prints | A full-screen UI would be corrupted | `eprintln!` in the collector |

---

## 10. Known limitations and open issues

Reported, not fixed.

1. **`stop_service` blames rights for every failure.** Any non-zero exit becomes "needs administrator rights", even when the real cause is e.g. no running manager for that owner ([consequences.rs:146](../src/consequences.rs#L146)).
2. **The original LPM stays as a waiting parent.** After the relaunch, the non-root process waits until the root copy ends ([main.rs:200](../src/main.rs#L200)). It is visible in the table as a second `lpm`.
3. **A root copy that cannot start does not fall back.** `sudo` exits with 1 both when it cannot run the program (e.g. sudoers forbids that file, or the file is gone) and when LPM itself ends with an error. The parent cannot tell these apart. So in the first case it prints "ended with an error (code 1)" and exits instead of continuing as a normal user ([main.rs:204-208](../src/main.rs#L204-L208)). Only a failure to start `sudo` itself falls back ([main.rs:200-203](../src/main.rs#L200-L203)).
4. **The password is briefly in LPM's memory.** `Secret` wipes LPM's own copy ([main.rs:103-111](../src/main.rs#L103-L111)), but not the copies that pass through the terminal and crossterm's key-event handling, or the pipe buffer in the kernel.
5. **Protected family members are named, not identified.** `protected_family` lists names only, so two members with the same name appear twice with no PID ([app.rs:448](../src/app.rs#L448), [app.rs:668-673](../src/app.rs#L668-L673)).
6. **Blocked family members are skipped silently.** A member that safety blocks is left out with no message ([app.rs:447](../src/app.rs#L447)).
7. **A user service under root whose owner has no name** gets `--machine=<number>@`, because `Users::name` falls back to the UID as text ([users.rs:20](../src/users.rs#L20), [consequences.rs:107](../src/consequences.rs#L107)). Whether systemctl accepts a number there was not checked.
8. **The launchers work only after installation.** `Exec=/usr/local/bin/lpm` fails if the program was not installed there (`docs/release.md`).
9. **`--admin` and `--user` together:** `--user` wins silently, because it is checked first ([main.rs:28-29](../src/main.rs#L28-L29)). An unknown flag is ignored.
10. **Command lines containing a newline break the table.** `command_line` joins on NUL only ([collector.rs:183-189](../src/collector.rs#L183-L189)). A `python3 -c "…\n…"` process printed an extra line (`time.sleep(100000)`) in `lpm --once` on this machine.
11. **PRI differs from `ps`.** LPM shows `stat` field 18 (20 for nice 0), `ps -o pri` shows 19 for the same process (§6).
12. **`collector/users.rs` is never compiled.** It contains a test (`effective_uid_is_the_second_number`), but no `mod users;` inside `collector.rs` includes it; only `mod tests;` does ([collector.rs:259-260](../src/collector.rs#L259-L260)).
13. **`App.message` stays until replaced or Esc** ([app.rs:206-210](../src/app.rs#L206-L210)), so an old fallback notice or refusal can linger.
14. **`assess` blocks on `systemctl show`** while the box is being prepared ([consequences.rs:113-117](../src/consequences.rs#L113-L117)).
15. **Cosmetic:** "infromation" typo ([collector.rs:1](../src/collector.rs#L1)); duplicated comment lines ([collector.rs:40-41](../src/collector.rs#L40-L41), [ui.rs:151-152](../src/ui.rs#L151-L152)).
16. **The key-hint line does not change with the session's rights** ([ui.rs:178](../src/ui.rs#L178)); as a normal user, `k` on someone else's process is listed but always refused.
17. **`timestamp_timeout=0` breaks the relaunch.** If sudo is set to remember nothing, `sudo -S -v` accepts the password but `sudo -n EXE --admin` then needs it again and fails. The user sees "LPM (administrator) ended with an error (code 1)" after typing the right password ([main.rs:200](../src/main.rs#L200)).
18. **Failed attempts count like any sudo failure.** sudo and PAM log them, and on systems with `pam_faillock` three wrong passwords may lock the account for a while.
19. **Graph points are not always 2 s apart.** After an action, `refresh_soon` makes the next refresh come early ([app.rs:861](../src/app.rs#L861)), but each graph point is still counted as 2 s, so "last N min" is approximate. The network RATE itself is correct since 2026-12-03 ([app.rs:213](../src/app.rs#L213)).
20. **`hidepid` would fool the re-checks.** `still_running` treats an unreadable `stat` as ended ([collector.rs:265](../src/collector.rs#L265)), so with `/proc` mounted `hidepid` a running process would be reported as closed or changed.

---

## 11. How to test it

Run from `lpm/`:

| Command | What it does | Expected |
|---|---|---|
| `cargo build` | Compile | no errors, no warnings |
| `cargo test` | Unit tests | `test result: ok. 49 passed; 0 failed` |
| `cargo run -- --once` | One text table | header `PID USER PRI NI STATE CPU% RES(KB) TIME+ COMMAND`, rows busiest first, `N processes (M unreadable, K vanished during scan)` |
| `cargo run` | Start screen | box "Start LPM" with `[a]`, `[u]`, `[q]` |
| `cargo run -- --user` | Normal-user session | no start screen, no `⚠ ROOT`; `k` on a root process → "✗ NAME (PID) needs administrator rights: restart LPM as administrator" |
| `cargo run`, then `a` | Password box | box "Administrator password", typing shows `•`; skipped if sudo needs no password right now |
| `cargo run -- --admin`, wrong password ×3 | Fallback | "✗ Wrong password (2 tries left)", then "(1 try left)", then a normal session with "⚠ Wrong password 3 times: running as a normal user" |
| `cargo run -- --admin`, Esc in the box | Fallback | normal session with "⚠ No password entered: running as a normal user" |
| "LPM (Administrator)" from the app menu: wrong password twice, then the right one | Launcher + retries | two "Wrong password" notes, then a root session (`LPM ⚠ ROOT`); no text ever appears outside the box |
| `t` on a family with a protected member (e.g. a terminal's shell with children) | Family safety | "✗ This family contains protected processes (…): end them one by one"; nothing ended |
| Install per `docs/release.md`, then open "LPM" from the app menu | Launchers | a terminal window with LPM as a normal user |
| `cargo run -- --admin`, right password | Root session | header shows `LPM ⚠ ROOT`; `ps -o pid,user,args -C lpm` shows a user `lpm` (waiting parent) and a root `lpm --admin` |
| `bash ../lab/tests/01_stat_vs_status.sh` … `05_htop_btop.sh` | Lab checks on `/proc` | see `../lab/tests/README.md` |

Unit tests (`#[test]`), by file:
- `app/tests.rs`: `filter_matches_name_command_or_pid`, `filter_ignores_case_and_empty_matches_all`, `cpu_comparison_is_ascending`, `sort_cycle_returns_to_cpu`, `refusal_says_restart_as_administrator`, `protected_family_names_every_member`.
- `collector/tests.rs`: `name_with_brackets_and_cpu_fields_are_parsed`, `truncated_stat_is_rejected`, `field_below_three_is_none`, `vmrss_is_found`, `vmrss_is_missing_for_a_zombie`, `command_line_joins_arguments`, `empty_command_line_shows_name_in_brackets`, `still_running_checks_pid_and_start_time`.
- `actions/tests.rs`: `permission_error_is_explained`, `missing_process_is_explained`, `renice_without_root_is_explained`, `signals_have_the_right_numbers`.
- `consequences/tests.rs`: `fdinfo_flags_show_write_access`, `only_real_files_count_as_written`, `socket_inode_is_extracted`, `listening_ports_are_matched_by_inode`, `services_are_found_in_cgroup`, `service_warning_points_to_keys_not_commands`, `long_paths_are_shortened`, `user_services_under_root_name_the_owner` (replaces the removed `user_services_under_root_name_the_sudo_user`).
- `safety/tests.rs`: `terminal_shells_are_interactive_but_scripts_are_not`, `system_service_is_read_from_cgroup`, `system_reasons_come_from_kernel_facts`, `ancestors_follow_ppid_and_stop_before_pid_1`, `uid_min_is_read_from_login_defs`, `a_system_starting_at_500_is_respected`.
- `tree/tests.rs`: `descendants_have_depths_in_tree_order`, `full_tree_has_branch_lines`, `filter_keeps_the_ancestors_of_a_match`.
- `ui/tests.rs`: `cpu_time_matches_top`, `long_names_are_cut_like_ps`, `memory_is_human_readable`, `uptime_is_human_readable`, `mem_percent_handles_unknown_total`, `password_shows_only_dots`, `wrong_password_counts_tries`.
- `system/tests.rs`: `meminfo_values_are_found`, `loadavg_takes_three_numbers`, `uptime_takes_the_first_number`, `used_memory_is_total_minus_available`.
- `users/tests.rs`: `passwd_lines_are_parsed`, `bad_lines_are_skipped`, `unknown_uid_shows_the_number`.
- `collector/users.rs` holds one more test that never runs (§10, item 12).

**Pure functions** (same input → same output, no files), easy to test: `parse_stat`, `field`, `effective_uid`, `vmrss_field`, `command_line`, `ProcState::from_letter/word`, `meminfo_kb`, `parse_loadavg`, `parse_uptime`, `parse_passwd`, `children_map`, `descendants`, `tree_rows`, `matches`, `compare`, `describe`, `needs_admin`, `protected_family`, `SortBy::next`, `is_interactive_shell`, `system_reason`, `system_service`, `parse_uid_min`, `ancestors`, `service_of`, `manager_args` (given its three inputs), `service_warning`, `parse_flags`, `is_writable`, `written_paths`, `short_path`, `socket_inode`, `parse_listening`, `explain_error`, `fit`, `cpu_time`, `mem_percent`, `human_kb`, `uptime_text`, `password_dots`, `tries_left_text`.

Not pure: anything reading `/proc` or `/etc`, running `sudo`/`systemctl`, sending signals, or drawing.

---

## Questions the code cannot answer

1. **Should a root copy that sudo cannot start fall back to normal-user mode?** It cannot be told apart from LPM failing by the exit code alone (§10, item 3).
2. **Should the waiting parent be replaced** (e.g. `exec`) so only one `lpm` remains?
3. **Should skipped (blocked) family members be reported** in the status line (§10, item 6)?
4. **Is `collector/users.rs` meant to be a test module** (then it needs a `mod`) or a leftover?
5. **Should the hint line differ** between a root and a normal-user session?
6. **Should conventions.md gain rules for acting errors** (signals, sudo, systemctl), and drop the `.flatten()` line?
