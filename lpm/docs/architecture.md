# LPM architecture

Status of the code on 2026-11-22. Source: every file in `lpm/src` (210 lines in total).
Conventions referred to below are in `lab/notes/conventions.md`.

---

## 1. Overview

LPM is a Linux process manager written in Rust. Today it does one thing: it lists every process on the machine, once, and exits.
It finds processes by reading the numbered folders in `/proc`, a virtual folder that the kernel fills in on the fly.
For each process it reads two small files (`stat` and `status`). From them it takes the PID, the parent PID, the state, the name and the memory in use.
It prints these as a table, sorted by PID, followed by a count and any problems it met.
It never changes anything: it only reads `/proc` and writes to the terminal.

**Milestone:** Cycle 1, a "mini-`ps`". The program takes a single snapshot. It has no live refresh, no CPU %, no process tree, no searching and no actions such as kill.
Those are planned for later cycles, but none of them exist in the code.

---

## 2. Module map

Rust terms used here:
- A **module** (`mod`) is one source file, a named part of the program. `main.rs` declares the other three with `mod collector; mod process; mod ui;` ([main.rs:1-3](../src/main.rs#L1-L3)).
- **`pub`** means "visible to other modules". Anything without `pub` is private to its own file.
- A **struct** is a record with named fields.
- An **enum** is a type that is exactly one of a fixed list of variants.

| Module (file) | Its single job | Layer | Public functions and types |
|---|---|---|---|
| `main.rs` | Start the program: load the data and hand it to the interface | None (glue) | `main()` (the entry point) |
| `process.rs` | Define what the program knows about one process | Read (the data model the Read layer produces) | `ProcState` (enum), `ProcState::from_letter`, `ProcState::word`, `Process` (struct) |
| `collector.rs` | Read `/proc` and turn it into data, plus a list of problems | Read | `load()`, `Snapshot` (struct), `Problem` (enum, with a human-readable message through `Display`) |
| `ui.rs` | Show the data in the terminal | Display | `print_table()` |

The **Calculate, Act and Protect** layers have no code yet *(planned)*.

`ProcState::word` ([process.rs:34-46](../src/process.rs#L34-L46)) turns a state into display text, so it is a small piece of display logic that sits in the model file.

```mermaid
graph LR
    main["main.rs"] -->|"calls load()"| collector["collector.rs"]
    main -->|"calls print_table()"| ui["ui.rs"]
    collector -->|"builds Process, calls ProcState::from_letter"| process["process.rs"]
    ui -->|"reads Snapshot, Problem"| collector
    ui -->|"reads Process fields, calls ProcState::word"| process
```

Note: `ui.rs` imports only `Snapshot` ([ui.rs:2](../src/ui.rs#L2)). It reaches `Process` and `ProcState` through the snapshot's fields, without importing them by name.

---

## 3. Function flow

```mermaid
flowchart TD
    START(["program starts: main()"]) --> LOAD["collector::load()"]
    LOAD --> Q1{"/proc readable?"}
    Q1 -- no --> FATAL["main prints 'Cannot read /proc: ...' to stderr"] --> END(["exit"])
    Q1 -- yes --> Q2{"next entry in /proc?"}
    Q2 -- "entry is an error" --> LE["record Problem::ListEntry"] --> Q2
    Q2 -- "entry ok" --> Q3{"folder name is a number?"}
    Q3 -- "no (cpuinfo, self, ...)" --> Q2
    Q3 -- yes --> RS["read_file: stat"]
    RS --> Q4{"stat read ok?"}
    Q4 -- "process gone (NotFound / ESRCH)" --> GONE["skip silently"] --> Q2
    Q4 -- "other error" --> UNR["record Problem::Unreadable"] --> Q2
    Q4 -- ok --> RT["read_file: status"]
    RT --> Q5{"status read ok?"}
    Q5 -- "process gone (NotFound / ESRCH)" --> GONE
    Q5 -- "other error" --> UNR
    Q5 -- ok --> Q6{"stat text parses?"}
    Q6 -- no --> BF1["record Problem::BadFormat (stat)"] --> Q2
    Q6 -- yes --> Q7{"VmRSS line present?"}
    Q7 -- "no (zombie)" --> ZERO["rss_kb = 0"] --> PUSH["add Process to the list"]
    Q7 -- yes --> Q8{"VmRSS number parses?"}
    Q8 -- no --> BF2["record Problem::BadFormat (status)"] --> Q2
    Q8 -- yes --> PUSH
    PUSH --> Q2
    Q2 -- "no more entries" --> SORT["sort processes by PID"] --> SNAP["return Snapshot"]
    SNAP --> PRINT["ui::print_table: header, rows, count, warnings"] --> END
```

Walk-through in plain words:

1. The program starts in `main()` and calls `collector::load()` ([main.rs:6](../src/main.rs#L6)).
2. `load()` opens the `/proc` folder ([collector.rs:55](../src/collector.rs#L55)). If that fails, `load()` returns an error at once. `main` prints `Cannot read /proc: <reason>` to the error output and the program ends ([main.rs:8](../src/main.rs#L8)).
3. Otherwise `load()` goes through the entries of `/proc` one at a time.
   - If an entry itself cannot be read, it records a `ListEntry` problem and moves on ([collector.rs:58-61](../src/collector.rs#L58-L61)).
   - If the entry's name is not a whole number (for example `cpuinfo` or `self`), it is not a process, so it is skipped ([collector.rs:64-66](../src/collector.rs#L64-L66)).
4. For a number folder, `load()` calls `read_process(pid)` ([collector.rs:67](../src/collector.rs#L67)).
5. `read_process` reads `/proc/<pid>/stat`, then `/proc/<pid>/status` ([collector.rs:80-81](../src/collector.rs#L80-L81)). Each read can end three ways ([collector.rs:99-106](../src/collector.rs#L99-L106)):
   - **it worked**: carry on;
   - **the process is gone** (error 2 or 3): give up on this process quietly;
   - **any other error**: give up and report an `Unreadable` problem.
6. It splits the `stat` text into name, state and parent ([collector.rs:83](../src/collector.rs#L83)). If the text does not look as expected, it reports a `BadFormat` problem for `stat`.
7. It looks for the `VmRSS:` line in the `status` text ([collector.rs:85-92](../src/collector.rs#L85-L92)).
   - There is no such line (a zombie, for example): memory = 0.
   - The line is there but its number cannot be read: it reports a `BadFormat` problem for `status`.
8. It builds a `Process` and returns it ([collector.rs:94](../src/collector.rs#L94)). `load()` adds it to the list, drops "gone" results and adds problems to the problem list ([collector.rs:67-71](../src/collector.rs#L67-L71)).
9. When all entries are done, `load()` sorts the list by PID and returns a `Snapshot` ([collector.rs:74-75](../src/collector.rs#L74-L75)).
10. `main` passes the snapshot to `ui::print_table` ([main.rs:7](../src/main.rs#L7)). It prints a header, one row per process, the number of processes, then one `warning:` line per problem ([ui.rs:7-14](../src/ui.rs#L7-L14)). The program ends.

---

## 4. Function reference

Rust terms used here:
- **`Option<T>`** is either `Some(value)` or `None` ("there may be no value").
- **`Result<T, E>`** is either `Ok(value)` or `Err(error)` ("this may fail, and here is why"). `io::Result<T>` is short for `Result<T, io::Error>`.
- **`?`** after an expression means "if this is `None` or `Err`, return it from the current function right now".
- **`&`** means a borrow: the function looks at data without taking ownership of it.
- **`&'static str`** is text that is built into the program and lives for the whole run.

### main.rs

| Function | File:line | Purpose | Inputs | Output | /proc files | Errors handled and how | Called by |
|---|---|---|---|---|---|---|---|
| `main` | [main.rs:5-10](../src/main.rs#L5-L10) | Entry point: load the data, show it | none | none | none directly | `Err` from `load()` (`/proc` unreadable): prints the message to stderr with `eprintln!` | the operating system |

### process.rs

| Function | File:line | Purpose | Inputs | Output | /proc files | Errors handled and how | Called by |
|---|---|---|---|---|---|---|---|
| `ProcState::from_letter` | [process.rs:19-31](../src/process.rs#L19-L31) | Turn a state letter into a `ProcState` | `c: char` (one letter) | a `ProcState`; never fails | none | An unknown letter becomes `Other(letter)` ([process.rs:29](../src/process.rs#L29)) | `parse_stat` ([collector.rs:119](../src/collector.rs#L119)) |
| `ProcState::word` | [process.rs:34-46](../src/process.rs#L34-L46) | Give the word shown in the table | `&self` (the state) | `&'static str`, e.g. `"sleeping"`; `Other(_)` gives `"other"` | none | none needed | `print_table` ([ui.rs:9](../src/ui.rs#L9)) |

### collector.rs

| Function | File:line | Purpose | Inputs | Output | /proc files | Errors handled and how | Called by |
|---|---|---|---|---|---|---|---|
| `Problem::fmt` (the `Display` trait) | [collector.rs:29-41](../src/collector.rs#L29-L41) | The human-readable message for a problem | `&self`; `f`, where the text is written | `fmt::Result`: `Ok(())` when the text was written | none | none (it only formats) | Rust, whenever a `Problem` is printed with `{}` ([ui.rs:13](../src/ui.rs#L13)) |
| `load` | [collector.rs:51-76](../src/collector.rs#L51-L76) | Scan `/proc` and collect every process | none | `io::Result<Snapshot>`. **Ok**: processes sorted by PID, plus problems. **Err**: `/proc` itself could not be opened | the `/proc` folder listing | `/proc` unreadable: returned as `Err` (the `?` at [55](../src/collector.rs#L55)). Bad entry: `ListEntry` problem ([58-61](../src/collector.rs#L58-L61)). Name not a number: skipped ([64-66](../src/collector.rs#L64-L66)). `Gone`: dropped ([69](../src/collector.rs#L69)). Problem: added to the list ([70](../src/collector.rs#L70)) | `main` ([main.rs:6](../src/main.rs#L6)) |
| `read_process` | [collector.rs:79-95](../src/collector.rs#L79-L95) | Build one `Process` | `pid: i32` | `Result<Process, ReadError>`. **Ok**: the process. **Err(Gone)**: it ended while being read. **Err(Problem)**: something unexpected | `/proc/<pid>/stat`, `/proc/<pid>/status` (through `read_file`) | Read failures come from `read_file` (passed on by `?`). Unparsable `stat`: `BadFormat` ([83](../src/collector.rs#L83)). No `VmRSS` line: 0 ([86](../src/collector.rs#L86)). Unparsable `VmRSS` number: `BadFormat` ([87-91](../src/collector.rs#L87-L91)) | `load` ([67](../src/collector.rs#L67)) |
| `read_file` | [collector.rs:98-107](../src/collector.rs#L98-L107) | Read one file of a process and classify any failure | `pid: i32`, `file: &'static str` (`"stat"` or `"status"`) | `Result<String, ReadError>`. **Ok**: the file's text. **Err(Gone)**: errno 2 or 3. **Err(Problem(Unreadable))**: any other error | `/proc/<pid>/<file>` | NotFound or ESRCH: `Gone` ([102-104](../src/collector.rs#L102-L104)). Anything else: `Unreadable`, keeping the original error ([105](../src/collector.rs#L105)) | `read_process` ([80](../src/collector.rs#L80), [81](../src/collector.rs#L81)) |
| `bad_format` | [collector.rs:109-111](../src/collector.rs#L109-L111) | Shortcut that builds a `BadFormat` error | `pid: i32`, `file: &'static str` | `ReadError::Problem(Problem::BadFormat {...})` | none | none | `read_process` ([83](../src/collector.rs#L83), [91](../src/collector.rs#L91)) |
| `parse_stat` | [collector.rs:114-122](../src/collector.rs#L114-L122) | Split a `stat` line into name, state and parent | `text: &str` | `Option<(String, ProcState, i32)>`. **Some**: the three values. **None**: the text is not in the expected format | none (works on text it is given) | Every `?` turns a missing piece into `None` | `read_process` ([83](../src/collector.rs#L83)) |
| `vmrss_field` | [collector.rs:125-132](../src/collector.rs#L125-L132) | Find the text after `VmRSS:` | `status: &str` | `Option<&str>`. **Some**: e.g. `"    8092 kB"`. **None**: the line is missing | none (works on text it is given) | none | `read_process` ([85](../src/collector.rs#L85)) |

### ui.rs

| Function | File:line | Purpose | Inputs | Output | /proc files | Errors handled and how | Called by |
|---|---|---|---|---|---|---|---|
| `print_table` | [ui.rs:5-15](../src/ui.rs#L5-L15) | Print the table, the count and the warnings | `snapshot: &Snapshot` | none (writes to stdout) | none | none: it shows problems but does not create them | `main` ([main.rs:7](../src/main.rs#L7)) |

---

## 5. Data structures

`#[derive(...)]` asks the compiler to write standard abilities for a type automatically:
- `Debug`: it can be printed for developers with `{:?}`.
- `Clone`: it can be copied explicitly.
- `Copy`: it is copied automatically, because it is small.
- `PartialEq`: it can be compared with `==`.

### `Process` ([process.rs:49-56](../src/process.rs#L49-L56)): one process. Derives `Debug, Clone`.

| Field | Type | Where the value comes from | Why this type |
|---|---|---|---|
| `pid` | `i32` | The folder name `/proc/<pid>` ([collector.rs:64](../src/collector.rs#L64)); also `stat` field 1 | The kernel's `pid_t` is a 32-bit signed number |
| `ppid` | `i32` | `stat` field 4 ([collector.rs:120](../src/collector.rs#L120)) | Same kind of value as `pid`. 0 means "no parent in view" (e.g. PID 1) |
| `state` | `ProcState` | `stat` field 3, through `ProcState::from_letter` ([collector.rs:119](../src/collector.rs#L119)) | A named state is clearer and safer than a bare letter (see `ProcState`) |
| `name` | `String` | `stat` field 2: the text between the first `(` and the last `)` ([collector.rs:115-117](../src/collector.rs#L115-L117)) | Owned text (`String`), because the file text it is copied from is thrown away after reading. The kernel cuts it to 15 characters |
| `rss_kb` | `u64` | The `VmRSS:` line of `status`, in kB ([collector.rs:85-92](../src/collector.rs#L85-L92)); 0 if the line is missing | Memory cannot be negative, so the type is unsigned (`u`). 64 bits is far more than any real value |

### `ProcState` ([process.rs:4-15](../src/process.rs#L4-L15)): a process state. Derives `Debug, Clone, Copy, PartialEq`.

| Variant | Letter in `stat` | Meaning | Word shown |
|---|---|---|---|
| `Running` | `R` | Running, or ready to run | `running` |
| `Sleeping` | `S` | Waiting for something; can be woken by a signal | `sleeping` |
| `DiskSleep` | `D` | Waiting for disk or a device; cannot be interrupted | `disk-wait` |
| `Stopped` | `T` | Paused by a signal | `stopped` |
| `TracingStop` | `t` | Paused by a debugger | `traced` |
| `Zombie` | `Z` | Finished, but the parent has not collected its exit code | `zombie` |
| `Dead` | `X` or `x` | Being removed (rarely seen) | `dead` |
| `Idle` | `I` | Idle kernel thread | `idle` |
| `Other(char)` | any other letter | A letter the program does not know; the letter is kept | `other` |

Why an enum: each value has a name, and a `match` on it must handle every variant, so a forgotten state is a compile error. `Other(char)` means an unexpected letter never causes a failure.

### `Snapshot` ([collector.rs:14-17](../src/collector.rs#L14-L17)): the result of one scan. No derives.

| Field | Type | Where the value comes from | Why this type |
|---|---|---|---|
| `processes` | `Vec<Process>` | Every process read successfully, sorted by PID ([collector.rs:68](../src/collector.rs#L68), [74](../src/collector.rs#L74)) | `Vec` is a growable list; the number of processes is not known in advance |
| `problems` | `Vec<Problem>` | Unexpected failures met during the scan ([collector.rs:59](../src/collector.rs#L59), [70](../src/collector.rs#L70)) | Problems are returned to the caller, not printed, so the interface decides how to show them |

### `Problem` ([collector.rs:21-26](../src/collector.rs#L21-L26)): something unexpected. Derives `Debug`; implements `Display` ([collector.rs:29-41](../src/collector.rs#L29-L41)).

| Variant | Fields and types | Where it comes from | Message shown |
|---|---|---|---|
| `Unreadable` | `pid: i32`, `file: &'static str`, `error: io::Error` | A `stat` or `status` read failed with an error other than 2 or 3 ([collector.rs:105](../src/collector.rs#L105)) | `PID <pid>: cannot read /proc/<pid>/<file>: <error>` |
| `BadFormat` | `pid: i32`, `file: &'static str` | `stat` text or the `VmRSS` number could not be parsed ([collector.rs:83](../src/collector.rs#L83), [91](../src/collector.rs#L91)) | `PID <pid>: unexpected format in /proc/<pid>/<file>` |
| `ListEntry` | `error: io::Error` | An entry of the `/proc` listing failed ([collector.rs:58-59](../src/collector.rs#L58-L59)) | `cannot read an entry of /proc: <error>` |

Why these types:
- `file` is `&'static str` because it is always one of two fixed names written in the code.
- `error` keeps the original `io::Error`, so its message (e.g. "Permission denied (os error 13)") is not lost.
- `ListEntry` has no `pid`, because a failed entry has no readable name. That is why it is a separate variant rather than `pid: Option<i32>`.
- **Display** is a **trait**: a promise that a type can do something. Here the promise is "can be shown to a person with `{}`". It lets the interface print a problem without knowing its variants.

### `ReadError` ([collector.rs:44-47](../src/collector.rs#L44-L47)): private, used only inside `collector.rs`. No derives.

| Variant | Meaning | What `load` does with it |
|---|---|---|
| `Gone` | The process ended while being read (normal) | Drops it silently ([collector.rs:69](../src/collector.rs#L69)) |
| `Problem(Problem)` | Something unexpected | Adds it to `Snapshot.problems` ([collector.rs:70](../src/collector.rs#L70)) |

Why it exists: it lets `read_process` say *why* it gave no process, so `load` can treat "gone" and "problem" differently. It is private because the outside world only ever sees `Problem`.

### `ESRCH` ([collector.rs:11](../src/collector.rs#L11)): a constant

`const ESRCH: i32 = 3`, the error number for "No such process". Rust has no named `ErrorKind` for it, so it is compared by number. The name makes the code readable.

---

## 6. Data flow from the kernel to the screen

```mermaid
flowchart LR
    DIR["/proc folder listing"] -->|"read_dir, parse::<i32>"| PID["pid"]
    STAT["/proc/PID/stat"] -->|"read_file"| T1["String"] -->|"parse_stat"| F1["name, state letter, ppid"]
    F1 -->|"ProcState::from_letter"| ST["ProcState"]
    STATUS["/proc/PID/status"] -->|"read_file"| T2["String"] -->|"vmrss_field, then parse"| RSS["rss_kb"]
    PID --> P["Process"]
    F1 --> P
    ST --> P
    RSS --> P
    P -->|"push, then sort"| S["Snapshot.processes"]
    S -->|"print_table, ProcState::word"| OUT["table row on stdout"]
```

### Worked example: the lab's sleeping process (PID 19926)

This process is `sleep 100000`, started by `lab/lab.sh`. All values below were read from the real machine.

**Step 1: find the folder.** `/proc` contains a folder named `19926`. `"19926".parse::<i32>()` gives `19926`, so this is a process ([collector.rs:64](../src/collector.rs#L64)).

**Step 2: read `stat`** ([collector.rs:80](../src/collector.rs#L80)). The text starts:
```
19926 (sleep) S 19547 19926 19547 34818 ... 607184 18075648 1994 ...
```

**Step 3: split it** (`parse_stat`, [collector.rs:114-122](../src/collector.rs#L114-L122)). The positions count characters from 0:
```
1 9 9 2 6 _ ( s l e e p ) _ S _ 1 9 5 4 7 ...
0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 ...
```
| Step | Code | Result |
|---|---|---|
| first `(` | `text.find('(')` | `open = 6` |
| last `)` | `text.rfind(')')` | `close = 12` |
| name | `text.get(7..12)` | `"sleep"` |
| the rest | `text.get(14..)`, split on spaces | `["S", "19547", "19926", ...]` |
| state | first piece, first letter, then `from_letter` | `'S'` → `ProcState::Sleeping` |
| parent | second piece, parsed as a number | `19547` |

**Step 4: read `status`** ([collector.rs:81](../src/collector.rs#L81)). It contains, among other lines:
```
Name:	sleep
State:	S (sleeping)
PPid:	19547
VmRSS:	    8092 kB
```

**Step 5: find the memory** ([collector.rs:85-92](../src/collector.rs#L85-L92)). `vmrss_field` returns `"    8092 kB"`. The first word, `"8092"`, is parsed to `8092`.
`stat` field 24 says 1994 pages × 4 KB = 7976 KB. The code does not use that value; it uses `VmRSS`, which is what `ps` uses.

**Step 6: build the record** ([collector.rs:94](../src/collector.rs#L94)):
```
Process { pid: 19926, ppid: 19547, state: Sleeping, name: "sleep", rss_kb: 8092 }
```

**Step 7: print it** ([ui.rs:9](../src/ui.rs#L9)). `ProcState::word` gives `"sleeping"`:
```
    PID    PPID STATE       RSS(KB)  NAME
  19926   19547 sleeping       8092  sleep
```
For comparison, `ps -o pid,ppid,s,rss,comm -p 19926` prints `19926 19547 S 8092 sleep`, which is the same values.

---

## 7. Error handling

| Situation | Error number / kind | Outcome group | What the code does | Where |
|---|---|---|---|---|
| `/proc` cannot be opened | any `io::Error` | Fatal (outside the three groups) | `load` returns `Err`; `main` prints `Cannot read /proc: ...` to stderr | [collector.rs:55](../src/collector.rs#L55), [main.rs:8](../src/main.rs#L8) |
| An entry of the `/proc` listing fails | any `io::Error` | Unexpected | Records `Problem::ListEntry` and continues | [collector.rs:58-61](../src/collector.rs#L58-L61) |
| Entry name is not valid text or not a number | not an error | (not a process) | Skipped silently | [collector.rs:64-66](../src/collector.rs#L64-L66) |
| Process ended before `stat` or `status` was opened | errno 2, ENOENT, `ErrorKind::NotFound` | Gone | Process skipped silently | [collector.rs:102-103](../src/collector.rs#L102-L103), [69](../src/collector.rs#L69) |
| Process ended after open, before read | errno 3, ESRCH, `raw_os_error() == Some(3)` | Gone | Process skipped silently | [collector.rs:102-103](../src/collector.rs#L102-L103), [69](../src/collector.rs#L69) |
| Process ended between reading `stat` and `status` | errno 2 or 3 on `status` | Gone | The whole process is skipped (not kept with partial data) | [collector.rs:81](../src/collector.rs#L81) |
| Permission denied | errno 13, EACCES | Unexpected | Records `Problem::Unreadable`, process skipped | [collector.rs:105](../src/collector.rs#L105), [70](../src/collector.rs#L70) |
| Any other read error | any other `io::Error` | Unexpected | Records `Problem::Unreadable`, process skipped | [collector.rs:105](../src/collector.rs#L105) |
| `stat` text has no `(` or `)`, or too few values | none (parse failure) | Unexpected | Records `Problem::BadFormat` for `stat`, process skipped | [collector.rs:83](../src/collector.rs#L83), [114-122](../src/collector.rs#L114-L122) |
| Parent PID in `stat` is not a number | none (parse failure) | Unexpected | Records `Problem::BadFormat` for `stat` | [collector.rs:120](../src/collector.rs#L120) |
| Unknown state letter (e.g. `P`) | not an error | (accepted) | Becomes `ProcState::Other(letter)`; process kept | [process.rs:29](../src/process.rs#L29) |
| No `VmRSS:` line (zombie, kernel thread) | not an error | Field missing | Process kept, `rss_kb = 0` | [collector.rs:86](../src/collector.rs#L86) |
| `VmRSS:` line present but the number cannot be parsed | none (parse failure) | Unexpected | Records `Problem::BadFormat` for `status`, process skipped | [collector.rs:87-91](../src/collector.rs#L87-L91) |

### Match with `lab/notes/conventions.md`

What matches:
- **Error numbers 2 and 3 both mean "gone"** (conventions lines 6-11). The code checks both ([collector.rs:102](../src/collector.rs#L102)).
- **Three outcome groups** (conventions lines 15-19). "Field missing" gives 0 ([collector.rs:86](../src/collector.rs#L86)), and "unexpected" is skipped and recorded ([collector.rs:70](../src/collector.rs#L70)).
- **"The collector never prints"** (conventions line 22). `collector.rs` contains no `print!`, `println!`, `eprint!` or `eprintln!`. `lab/tests/04_lpm_only_reads.sh` checks this.
- **"Problems are returned"** (conventions line 23). They are returned in `Snapshot.problems` ([collector.rs:16](../src/collector.rs#L16)).
- **"/proc unreadable → load() returns Err, main prints"** (conventions line 25). See [collector.rs:55](../src/collector.rs#L55) and [main.rs:8](../src/main.rs#L8).

Where the code does **not** match:
1. **Conventions line 16** says a gone process is "count[ed] as 'vanished'". The code does not count it; `Gone` is dropped with no counter ([collector.rs:69](../src/collector.rs#L69)), and `Snapshot` has no field for it.
2. **Conventions line 24** gives `"69 processes (1 unreadable)"` as the example display. The code prints `N processes` and then one `warning: ...` line per problem ([ui.rs:11-14](../src/ui.rs#L11-L14)). It shows no "(N unreadable)" summary. The convention marks it as an example ("e.g."), so this may be acceptable.
3. **Conventions line 33** says error entries while listing `/proc` "are skipped (`.flatten()`)". The code no longer uses `.flatten()`. It records them as `Problem::ListEntry` ([collector.rs:58-61](../src/collector.rs#L58-L61)), so here the conventions file is out of date rather than the code.

---

## 8. Concurrency model

The program is **single-threaded**. It creates no threads, uses no async code and has no dependencies ([Cargo.toml](../Cargo.toml) lists none). It reads one process after another, in order.

What that implies:
- **No data races inside the program.** Only one piece of code touches the lists at any time, so no locks are needed.
- **The snapshot is not perfectly consistent.** The system keeps running while the program reads. Process 100 is read a moment before process 200, so the list is not a photo of a single instant. Processes can start after their folder was passed, or end before they are read (the "gone" case).
- **Each process is read as two separate files.** `stat` and `status` are read one after the other ([collector.rs:80-81](../src/collector.rs#L80-L81)), so their values can come from slightly different moments.
- **The program itself appears in the list.** It is a process too (e.g. `lpm` in the `running` state).

---

## 9. Design decisions and alternatives

| Decision | Reason | Alternative rejected |
|---|---|---|
| Find processes by listing the numbered folders in `/proc` ([collector.rs:55-66](../src/collector.rs#L55-L66)) | That is the kernel's interface; it is what `ps` does | Calling `ps` and parsing its output: slower, and hides the mechanism |
| Read memory from `VmRSS` in `status`, not `stat` field 24 ([collector.rs:85-92](../src/collector.rs#L85-L92)) | It matches `ps` exactly and is given in kB (8092 kB vs 7976 KB from 1994 pages) | `stat` field 24 × page size: less precise, and would not match `ps` |
| Name = text up to the **last** `)` ([collector.rs:116](../src/collector.rs#L116)) | A process can put `)` in its own name, e.g. `a) b`; the last `)` is always the real end | The first `)`, or splitting on spaces: both break on such names |
| `state` is an enum, not a `char` ([process.rs:5](../src/process.rs#L5), [53](../src/process.rs#L53)) | Names instead of letters; the compiler checks every `match`; the UI can show words | Keep the bare `char`: no meaning attached to it |
| `Other(char)` variant ([process.rs:14](../src/process.rs#L14)) | An unexpected letter must not drop a process or crash | Failing on an unknown letter |
| Separate reading (`read_file`) from parsing (`parse_stat`, `vmrss_field`) ([collector.rs:98-132](../src/collector.rs#L98-L132)) | Read failures and format failures need different handling; the parsers can be tested without real processes | One function that reads and parses together (the earlier version) |
| Both files must be read, or the process is skipped ([collector.rs:80-81](../src/collector.rs#L80-L81)) | A process that ends between the two reads is "gone", not "a process with 0 memory" | Keep it with `rss_kb = 0` (the earlier behaviour) |
| Errno 2 **and** 3 both mean "gone" ([collector.rs:102](../src/collector.rs#L102)) | Tested: open after exit gives 2, read after exit gives 3 (`lab/tests/02_vanished_process_errors.py`) | Checking only `NotFound`: errno 3 would be reported wrongly as a problem |
| Name the number 3 as `ESRCH` ([collector.rs:11](../src/collector.rs#L11)) | Readable, with no new dependency | The `libc` crate (`libc::ESRCH`): an extra dependency for one number |
| The collector returns problems in a `Snapshot` instead of printing them ([collector.rs:14-17](../src/collector.rs#L14-L17)) | A future full-screen interface would be corrupted by stray prints; the interface decides how to show them | `eprintln!` inside the collector |
| `Problem` implements `Display` ([collector.rs:29-41](../src/collector.rs#L29-L41)) | The UI prints `{problem}` without knowing the variants | The UI does a `match` on `Problem` itself |
| `ListEntry` is its own variant ([collector.rs:25](../src/collector.rs#L25)) | A failed entry has no PID; each variant holds only the data it really has | `pid: Option<i32>` on one variant; or dropping such entries with `.flatten()` |
| `ReadError` is private ([collector.rs:44](../src/collector.rs#L44)) | "Gone" is an internal detail; callers only see results and problems | Exposing it publicly |
| Sort by PID at the end ([collector.rs:74](../src/collector.rs#L74)) | `read_dir` gives no guaranteed order | Leaving the order unsorted |
| Missing `VmRSS` gives 0, not "no value" ([collector.rs:86](../src/collector.rs#L86)) | It matches `ps`, which helps the comparison step | `rss_kb: Option<u64>` shown as `-`: more honest, deferred |

---

## 10. Known limitations and open issues

Not handled yet, or handled only approximately:
- **One snapshot only.** There is no refresh, no CPU %, no tree view, no search and no actions such as kill *(planned)*.
- **PID reuse is not detected.** A process is identified only by its PID ([process.rs:51](../src/process.rs#L51)). Using (PID, start time) from `stat` field 22 is *(planned)* for Cycle 2, before refreshes and kills.
- **Names are limited to 15 characters.** The kernel cuts them in `stat`; the full command line (`/proc/<pid>/cmdline`) is not read.
- **A zombie's memory shows as 0.** It really has no memory ([collector.rs:86](../src/collector.rs#L86)); "no value" might be clearer (an open decision).
- **The `VmRSS` unit is not checked.** The code takes the first word and assumes it is kB ([collector.rs:87-90](../src/collector.rs#L87-L90)). It does not check that the second word is `kB`.
- **Kernel-thread states are untested here.** `Idle` and the unknown `P` (parked) cannot be seen on WSL2, where kernel threads are not visible (`lab/tests/03_state_letters.sh`).
- **Problem paths are untested.** No `Unreadable`, `BadFormat` or `ListEntry` problem has been observed on this machine, so the warning messages have not been seen on screen.
- **There are no unit tests.** `cargo test` runs 0 tests.

Possible bugs or inconsistencies (reported, not fixed):
1. **Gone processes are not counted**, which conventions line 16 requires ([collector.rs:69](../src/collector.rs#L69)). See section 7.
2. **No "(N unreadable)" summary** as in the conventions example ([ui.rs:11-14](../src/ui.rs#L11-L14)). See section 7.
3. **`conventions.md` line 33 is out of date.** It describes `.flatten()`, which the code no longer uses ([collector.rs:55-62](../src/collector.rs#L55-L62)).
4. **Warnings go to standard output, not standard error** ([ui.rs:13](../src/ui.rs#L13)). A command like `lpm | grep sleep` mixes them with table rows. This may be intended, since the UI owns the output.
5. **`Other(c)` loses its letter on screen.** `word()` prints `other` without the letter ([process.rs:44](../src/process.rs#L44)), so `P` and any other unknown letter look the same.
6. **`P` (parked kernel thread) has no variant** ([process.rs:19-31](../src/process.rs#L19-L31)). It falls into `Other('P')`.
7. **Typo in a comment:** "infromation" ([collector.rs:1](../src/collector.rs#L1)).

---

## 11. How to test it

Commands, run from `lpm/` unless noted:

| Command | What it does | Expected output |
|---|---|---|
| `cargo build` | Compiles the program | No errors or warnings |
| `cargo run` | Builds and runs it | A header `PID PPID STATE RSS(KB) NAME`, one row per process sorted by PID, then `N processes`, then a `warning:` line for each problem (normally none) |
| `cargo run \| grep -w 19926` and `ps -o pid,ppid,s,rss,comm -p 19926` | Compare one lab process with `ps` | Same PID, parent, state (word vs letter), RSS and name |
| `cargo test` | Runs the Rust unit tests | `running 0 tests` (none written yet) |
| `bash ../lab/tests/01_stat_vs_status.sh` | `stat` and `status` agree; names are at most 15 characters | `4 passed, 0 failed` |
| `python3 ../lab/tests/02_vanished_process_errors.py` | A vanished process gives errno 2 or 3 | `4 passed, 0 failed` |
| `bash ../lab/tests/03_state_letters.sh` | Which state letters exist now (start the lab first: `source ../lab/lab.sh`) | Counts of `S`, `R`, `T`, `Z`; "Kernel threads are NOT visible here (WSL2)" |
| `bash ../lab/tests/04_lpm_only_reads.sh` | The LPM only reads `/proc` and the collector prints nothing | `PASS collector prints nothing`, `PASS no file writes` |

**Pure functions** (no file access, same input always gives the same output), which are easy to unit-test:
- `parse_stat` ([collector.rs:114](../src/collector.rs#L114)): give it a made-up `stat` line, including names with `)` or broken text.
- `vmrss_field` ([collector.rs:125](../src/collector.rs#L125)): give it `status` text with and without a `VmRSS:` line.
- `ProcState::from_letter` and `ProcState::word` ([process.rs:19](../src/process.rs#L19), [34](../src/process.rs#L34)).
- `Problem`'s `Display` ([collector.rs:29](../src/collector.rs#L29)): check the message text.
- `bad_format` ([collector.rs:109](../src/collector.rs#L109)): trivial.

Not pure (they touch the real `/proc`): `load`, `read_process`, `read_file`. `main` and `print_table` write to the terminal.

---

## Questions the code cannot answer

1. **What exactly are the Calculate, Act and Protect layers?** The code has only Read and Display. I placed `process.rs` under Read as the data model; is that the intended split?
2. **Should gone processes be counted** (conventions line 16), or not counted (as agreed in conversation, and as the code does)? The two disagree.
3. **Should the display be `N processes (M unreadable)`** as in the conventions example, instead of, or as well as, the `warning:` lines?
4. **Should warnings go to standard error** instead of standard output?
5. **Is "Cycle 1" the right name for the current milestone?** It comes from `lab/notes/Mynotes.md`, not from the code.
6. **Where should the conventions file live?** The spec refers to `docs/conventions.md`, but the file is at `lab/notes/conventions.md`, and `lpm/docs/` did not exist before this report.
