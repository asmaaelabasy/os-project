# Tool 1: ps (process status)

## Environment
- Ubuntu on WSL2, kernel 6.18.58.1-microsoft-standard-WSL2 (see notes/versions.txt)
- ps version: (copy from notes/versions.txt)
- Test lab started with `source lab.sh`; sleeper process PID 19926 used as the example.

## What I did (method)
1. Started the test lab: 13 fake processes, each in a known situation
   (busy, sleeping, family, zombie, stopped, memory-heavy, waiting, locked, port 8080).
2. Asked ps about one process:
   `ps -o pid,ppid,stat,rss,comm -p 19926`
3. Watched which files ps opens, using strace:
   `strace -e trace=openat ps -o pid,stat,comm -p 19926`
4. Read the raw kernel file myself:
   `cat /proc/19926/stat`
5. Compared the memory value with a second kernel file:
   `grep VmRSS /proc/19926/status`

## What I observed
- ps output: PID 19926, PPID 19547, STAT S, RSS 8092 KB, COMMAND sleep.
- strace showed ps first loads its libraries, including libproc2
  (the procps library that reads /proc), then opens /proc/<PID>/ for each process
  and reads four files inside it: stat, status, environ, cmdline.
- Even when asked about ONE process (-p 19926), ps opened the folders of MANY
  processes: it reads everything, then filters.
- /proc/19926/stat is one line of ~52 space-separated values with no labels:
  position 1 = PID (19926), 2 = name (sleep), 3 = state (S), 4 = parent (19547),
  22 = start time (607184 ticks), 23 = virtual memory (18075648 bytes),
  24 = resident memory in pages (1994).
- Memory mismatch: stat gives 1994 pages × 4 KB = 7976 KB, but ps showed 8092 KB.
  /proc/19926/status contains "VmRSS: 8092 kB" → ps takes memory from status, not stat.

## Findings (for the survey)
- ps is a formatter over /proc: it reads kernel files and prints selected fields.
- It is a one-time snapshot; values do not update.
- It shows raw codes (S, T, Z) with no explanation (gap G2).
- It only displays; acting on a process needs another tool and the PID
  copied by hand (gap G1).
- It scans all processes even when one is requested (efficiency observation).
- The same information exists in two kernel files with slightly different
  precision (stat vs status); tools choose different sources.

## Lessons for my LPM
- List processes by reading the number-named folders in /proc.
- Read name, state and parent from /proc/<PID>/stat
  (split at the LAST ')' because names can contain brackets).
- Read memory from the VmRSS line in /proc/<PID>/status, to match ps.
- When checking a single process (e.g. right before a kill), open only
  /proc/<PID>/ directly instead of scanning everything.
- Skip processes that disappear while being read, instead of crashing.

## Next steps
1. Build mini-ps in lpm/src/main.rs (reads stat + status) and run `cargo run`.
2. Compare: `ps -o pid,ppid,stat,rss,comm -p 19926` vs `cargo run | grep 19926`.
3. If they match, save with git (`git add .` and `git commit`).
4. Cycle 2: study top (live refresh, CPU %), then add live refresh and CPU % to the LPM.


----------------------

When asked about a single process (-p 19926), ps still opened the /proc folder of every process and read four files in each (stat, status, environ, cmdline), then printed only the requested one. It reads all processes and filters afterwards



"Kernel threads are owned by root, have no command line and no user memory, and ignore signals. Under WSL2 they are not visible, because the Ubuntu distribution runs in its own PID namespace; on standard Linux, ps lists them in brackets (e.g. [kworker/0:1])."
---------------------------------------------


1. Command lines can expose secrets. This is a real security observation. Look at the VS Code processes: their command lines contain --connection-token=1787805801-…, a session password used by VS Code. On Linux, any user can read any process's command line (/proc/<PID>/cmdline is readable by everyone by default). So ps, top, htop and your LPM all show it. That's a known Linux risk: programs shouldn't put secrets in command lines, and administrators can hide other users' processes with a special /proc option. Note it for your Security, safety and pitfalls section:

"Command lines are world-readable through /proc/<PID>/cmdline. During testing, the LPM displayed a VS Code connection token passed as an argument. All process viewers share this exposure; secrets should not be passed as arguments."

(You've pasted that token here. It's a local session token, and it changes when VS Code's server restarts, so the risk is low. As a general habit, though, avoid sharing outputs that contain tokens.)


------------------------------------------------------------
## UI/UX preferences — summary of findings
- CLI: scriptable, composable with pipes, fewest steps for experts, low bandwidth;
  requires knowing commands and syntax (beginner barrier).
- TUI: live structured view in the terminal, ~2 KB per screen vs ~6 MB for a GUI
  → works over SSH; keys must be discovered; modern TUIs that redraw constantly
  are hard for screen readers; no WCAG-like standard exists for terminals.
- GUI: lowest learning cost, best for dense visuals; poor for automation and remote
  servers; needs a desktop.
- Decision for LPM: TUI as the main interface + a CLI snapshot mode (--once)
  for scripts and accessibility; TUI avoids animations, redraws only on change,
  never uses colour alone.

Cite these sources in references.bib: the Seneca OPS102 page (bandwidth figures), PhoenixNAP (CLI features), the OSnews / "text mode lie" article (TUI accessibility), and the GitHub blog (terminal accessibility standards).





"Caching command lines reduced file reads per refresh from ~150 to ~100 and lowered LPM's CPU use from 0.8% to 0.5%."

That's much stronger evidence than optimising without numbers.

One honest caveat: a few programs do change their own displayed command while running (some servers do this to show their current status). With the cache, your LPM would keep showing the old text for those. That's a small, acceptable trade-off, and worth one sentence in the report.


It's a hidden dependency. If someone killed a snapfuse process, the app it serves would suddenly lose access to its own files and likely crash. Nothing in the name tells a beginner that. It's a good candidate for your explain mode ("snapfuse serves the files of the 'bottom' app; ending it breaks that app") and for a warning before killing it.
It's owned by root, so a normal user can't kill it anyway. Your permission check would report that in advance.
It's an OS concept you can explain in the report: kernel filesystems vs user-space filesystems (FUSE), with real evidence from two environments.

------------------------------
"When an action needs administrator rights, LPM does not run as root. It offers to perform that single action through sudo, after the usual confirmation and safety warnings, and then continues as a normal user (least privilege, similar to macOS Activity Monitor's per-action authentication)."

"Conventional Linux process managers (kill, top, htop, btop, GNOME System Monitor) terminate only the selected PID and give no indication that its children will survive and be re-parented. Only systemctl stop handles a process family as a unit, and only for services. LPM keeps the conventional default (only the selected process), but warns when the process has children, explains that they will survive, lets the user inspect the family, and offers an explicit whole-family termination: deepest descendants first, polite SIGTERM followed by a single grace period, then a forced SIGKILL only for members that did not exit."

"Whole-family termination signals all members in one pass (deepest first, parent last), close to the simultaneous group signalling used by systemd and process groups. A supervisor that respawns children within that short window could still start new ones; signalling via the process group or cgroup would remove that window."