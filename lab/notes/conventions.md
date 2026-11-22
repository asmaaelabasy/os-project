# LPM conventions: reading /proc safely

## Error numbers (errno) seen when reading /proc
| Number | Name   | Meaning                    | When it happens                                   |
|--------|--------|----------------------------|---------------------------------------------------|
| 2      | ENOENT | No such file or directory  | Process exited BEFORE its file was opened         |
| 3      | ESRCH  | No such process            | Process exited AFTER opening, BEFORE reading      |
| 13     | EACCES | Permission denied          | Rare: only if /proc is mounted with hiding options|

- Both 2 and 3 can happen inside ONE fs::read_to_string call (it opens, then reads).
- Rust maps 2 to ErrorKind::NotFound; 3 has no named kind → check raw_os_error() == Some(3).
- Values 1–34 are identical on every Linux architecture (shared header asm-generic/errno-base.h).
- Later, with the libc crate, the same values are available as libc::ENOENT, libc::ESRCH.

## Three kinds of outcome when reading a process
1. Gone (errno 2 or 3)            → skip the process silently; count it as "vanished".
2. Field missing (no VmRSS line)   → keep the process, memory = 0 (zombies, kernel threads).
3. Unexpected (other I/O error,
   text in an unexpected format)   → skip the process, record it as a Problem (never hide it).

## Layer rules
- The collector READS and RETURNS data; it never prints anything.
- Problems are returned to the caller; the UI decides how to show them
  (e.g. "69 processes (1 unreadable)").
- /proc itself unreadable → load() returns Err, main prints the message.

## Known limitations (for the report)
- A snapshot is never perfectly consistent: processes change while being read.
- PID reuse between reading stat and status is practically impossible
  (PIDs increase up to a very large limit before reuse); not handled.
- PID reuse between refreshes and before a kill DOES matter → identify a process
  by (PID, start time) from Cycle 2 on.
- Error entries while listing /proc are skipped (.flatten()); extremely rare.