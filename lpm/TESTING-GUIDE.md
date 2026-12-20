# LPM Testing Guide

This guide explains how LPM is tested, step by step, and where every result ends up.
Testing has two parts:

| Part | What it covers | How | Result goes to |
|---|---|---|---|
| **A. Automatic** | Unit tests, latency, stress, robustness (U1, L1–L2, S1–S4, R1–R4) | `run_tests.sh` | `test-results/<date>/report.md`, `.csv`, `.tex` |
| **B. Benchmark** | CPU and memory cost compared with `top` and `htop` | `bench.sh` | `bench-results.csv` |
| **C. Manual** | Everything you must look at on screen (T01–T26, L3, R5–R7) | You, following this guide | Result column of `test-cases.tex` |

Total time: about 1 hour (A: 10 min, B: 6 min, C: 40 min).

**Which terminal?** Use **terminal 1** (the one where you start the lab) for parts A and B, and
don't have LPM, `top` or `htop` open anywhere else while they run. Open **terminal 2** only for
part C, to run LPM by hand.

---

## 0. Before you start (once)

1. Close the browser, VS Code and other heavy programs, so they don't disturb the measurements.
2. Open **one** Ubuntu terminal. Run every step in this same terminal.
3. Copy the files into the project folder. Windows saves downloads in `/mnt/c/Users/<you>/Downloads`:

   ```bash
   cd ~/os-project/lpm
   cp /mnt/c/Users/*/Downloads/run_tests.sh /mnt/c/Users/*/Downloads/bench.sh .
   sed -i 's/\r$//' run_tests.sh bench.sh      # remove Windows line endings
   bash -n run_tests.sh && bash -n bench.sh && echo "scripts OK"
   ```

4. Build the release version of LPM:

   ```bash
   cargo build --release
   ./target/release/lpm --version
   ```

5. Start the lab (the test processes) and check it:

   ```bash
   source ~/os-project/lab/lab.sh
   ss -ltnp | grep 8080                          # the web server must appear
   ```

   You should see 10 names with PIDs and `Lab ready`. Keep this terminal open: if you close it,
   the lab stops.

6. Check the WSL settings the tests depend on. Run each line; the expected answer is on the right:

   ```bash
   ps -p 1 -o comm=                     # systemd   (systemd is on: needed for T20 and services)
   systemctl --user is-system-running   # running   (or "degraded"; both are fine)
   ls /proc/pressure                    # cpu io memory   (pressure info: System Info panel)
   stat -fc %T /sys/fs/cgroup           # cgroup2fs (cgroup v2: service detection)
   cat /proc/sys/kernel/yama/ptrace_scope   # note the number for the report
   ```

   If the first line doesn't print `systemd`, turn it on: `sudo nano /etc/wsl.conf`, add

   ```
   [boot]
   systemd=true
   ```

   save, then in **Windows PowerShell** run `wsl --shutdown`, reopen Ubuntu, and check again.
   Write the answers in the report's test-environment paragraph (see section D).

---

## A. Automatic tests: `run_tests.sh`

### Run

```bash
cd ~/os-project/lpm
bash run_tests.sh
```

It takes about **10 minutes** (5 of them are the memory test). Don't type while it runs; a line
appears as each test finishes. Each result is **PASS**, **FAIL** or **CHECK** (the script can't
decide; read the note and judge it yourself). For a stronger memory test, run `LEAK=1800 bash run_tests.sh`
(30 minutes).

### What each test does

| ID | Test | What the script does | Passes when |
|---|---|---|---|
| U1 | Unit tests | Runs `cargo test` | All pass |
| L1 | Scan time | Times `lpm --once` (start, read every process, print, exit) 5 times and takes the middle value; same for `ps` | Under 2000 ms (one refresh) |
| L2 | Scan time, +500 | Same, with 500 extra processes | Under 2000 ms |
| S1 | Many processes | Adds 2000 processes, opens LPM for 20 s | LPM still running |
| S2 | Churn | Opens LPM, starts 300 processes that end within 1 s | LPM still running |
| S3 | Full CPU load | Keeps every core busy, opens LPM | Still running; scan under 2000 ms |
| S4 | Memory over time | Measures LPM's memory at the start, halfway and at the end of 5 min | Second half grows less than 0.5 MB (the first half may grow while the history fills) |
| R1 | Pipe closed early | `lpm --once` writing into a pipe that is already closed | No crash message |
| R2 | No terminal | Starts LPM with no keyboard/screen | Exits within 5 s, no crash |
| R3 | Unknown option | `lpm --no-such-option` | Error exit code (not 0) |
| R4 | Conflicting options | `lpm --admin --user` | **CHECK**: read the message. Pass if it says the two can't be used together |

The script only ever measures and stops the copies of LPM it started itself, and it stops
everything it started when it ends, even after `Ctrl+C`.

### Results

The script prints the folder at the end, e.g. `test-results/2026-12-03_17-05/`:

- `report.md`: the shareable report (environment, table of results, summary). Open it in VS Code
  (`code test-results/…/report.md`, then `Ctrl+Shift+V` for preview) or paste it into Google Docs.
- `results.csv`: the same table for Excel or Google Sheets.
- `results.tex`: table rows for the LaTeX report (see section D).
- `logs/`: raw output of each test, the evidence behind each result.

A **FAIL is a valid result.** Don't hide it: write it in the report's Limitations with one
sentence on why.

---

## B. Benchmark: `bench.sh`

Measures how much CPU and memory `top`, `htop` and LPM use while they watch the system, each for
60 seconds, all refreshing every 2 seconds.

```bash
cd ~/os-project/lpm
bash bench.sh 60 ./target/release/lpm                 # 3 minutes
EXTRA=500 bash bench.sh 60 ./target/release/lpm       # 3 minutes, 500 extra processes
pgrep -c -f '^sleep 9999[89]$'                        # must print 0 (nothing left behind)
```

Run the two one after the other; wait for each table before starting the next. Both runs are
added to `bench-results.csv`. Copy the numbers into the benchmark table of the report
(`tab:bench`).

---

## C. Manual tests

Open a **second** terminal for LPM, and keep the first one for commands:

```bash
cd ~/os-project/lpm && ./target/release/lpm --user
```

For each test, do the steps, compare with "Expect", and write the result in `test-cases.tex`:
`\yes` (as expected), `\no` (not as expected) or `\half` (partly). Take a screenshot
(`Win+Shift+S`) of every test marked 📷; they're needed for the report and the video.

Find a lab PID with `cat ~/os-project/lab/pids.txt`. In LPM, `/` searches and `h` shows the keys.

### Viewing

| Test | Steps | Expect |
|---|---|---|
| T01 | In terminal 1: `ps -o pid,ppid,stat,rss,cmd -p <sleeper PID>`. Find the same PID in LPM | Same PID, parent, memory |
| T02 📷 | Find the zombie (search `python3`) and `sleep 100300`; press `h` | States in words ("zombie", "stopped"); help explains them |
| T03 | Select `yes` (cpu-hog), press `p`, wait 4 s | Its CPU goes to 0 %. Press `p` again to resume |
| T04 | `/`, type `200000`, Enter | Exactly the three `sleep 200000` |
| T05 | Press `s` several times, then `S` | Sort column changes, then the order reverses |
| T06 📷 | Press `t` | The lab `bash` with its two `sleep`s under it |
| T07 | Select `sleep 100000`, press `t` twice, wait 4 s | The same process is still selected |
| T08 | In terminal 1: `free -h; cat /proc/loadavg`. Compare with LPM's System Info | Same memory and load (±rounding) |
| T09 | Press `Space` | Not implemented → `\no` (or delete the row if you dropped FR-09) |
| T10 | Press `2` | `sleep` appears once, with its count |
| T11 📷 | Press `3`, wait 1 minute | CPU, memory and network graphs fill up |
| T12 📷 | Press `4` (the cpu-hog has been running a while) | Alert for `yes` and the zombie; badge on the tab |

### Acting (restart the lab after T13–T22 if processes are gone: `lab_cleanup`, then `source ~/os-project/lab/lab.sh` in terminal 1)

| Test | Steps | Expect |
|---|---|---|
| T13 📷 | Terminal 1: `bash -c 'trap "" TERM; sleep 100001' &`. In LPM select `sleep 100001`'s parent `bash`, `k`, Enter | 5-second countdown, then an offer to force; `f` ends it |
| T14 | Select `sleep 100000`, `p`, then `p` again | "stopped", then "sleeping" |
| T15 | Select `sleep 100000`, `=` | Warning, then nice 0 → 1 |
| T16 | Terminal 1: `sudo sleep 100000 &`. In LPM select it, `k` | Refused with an explanation; nothing sent |
| T17 | Select a `sleep 200000`, `k` (don't confirm). Terminal 1: `kill <its PID>`. Back in LPM press Enter | "changed or ended … nothing was sent" |

### Safety

| Test | Steps | Expect |
|---|---|---|
| T18 | Select the zombie, `k` | Explains it already finished; selection moves to its parent |
| T19 📷 | Select the lab `bash` (parent+2kids), `k` | Warning about 2 children. Try `v`, Enter, `t`, `c` (restart the lab between tries) |
| T20 📷 | Terminal 1: `systemd-run --user --unit=lpm-demo -p Restart=always sleep 100003`. In LPM select it, `k`, Enter; then again with `s` | Warns it restarts; after Enter it comes back; `s` stops it for good |
| T21 📷 | Select `python3 -m http.server`, `k`. Then terminal 1: `echo hi > ~/test.txt; sleep 100002 >> ~/test.txt &`, select it, `k` | Port 8080 warning; then a "file open for writing" warning |
| T22 | Select LPM's own terminal shell (`bash`, parent of `lpm`), `k`, then Esc | Must type "yes" to continue |
| T23 📷 | Quit LPM. Start `./target/release/lpm`, press `a`, type your password. Restart and type a wrong one | ROOT marker shown; wrong password → normal mode |

### Interface

| Test | Steps | Expect |
|---|---|---|
| T24 | `./target/release/lpm --once \| head` | A table printed, then exit |
| T25 | Press `h`, then Esc; press F1 | Help shows every key; closes |
| T26 | `NO_COLOR=1 ./target/release/lpm --user` | No colours; states still readable |

### Extra manual checks (latency and robustness)

| Test | Steps | Expect |
|---|---|---|
| L3 | Terminal 1: `for i in $(seq 500); do sleep 100000 & done`. In LPM, search, sort, change tabs. Then `pkill -u $USER -f '^sleep 100000$'` and restart the lab | Screen reacts immediately to every key |
| R5 | Make the window very small (about 40×10) | No crash; clipped screen or "too small" message |
| R6 | Resize the window back and forth several times | Redraws correctly |
| R7 | Terminal 1: `kill $(pgrep -n -x lpm)` | LPM ends **and the terminal works normally** (cursor visible, typing shown). If not, type `reset` and mark `\no` |

---

## D. Putting the results into the report

1. **Automatic tests:** in the Testing section:

   ```latex
   \begin{tabular}{@{}l l p{5cm} p{5cm} c@{}}
   \toprule
   \textbf{ID} & \textbf{Category} & \textbf{Test} & \textbf{Measured} & \textbf{Result} \\
   \midrule
   \input{results}          % copy test-results/<date>/results.tex next to main.tex
   \bottomrule
   \end{tabular}
   ```

2. **Manual tests:** the filled-in `test-cases.tex` table.
3. **Benchmark:** the numbers from `bench-results.csv` in `tab:bench`, and L1/L2 as the latency
   result.
4. **Failures:** one sentence each in Limitations.
5. **Test environment:** one paragraph with the machine (from `report.md`'s Environment table)
   and the WSL settings from step 0.6, for example: *"Tests ran on Ubuntu 24.04 under WSL2
   (kernel 6.18, Microsoft build) with systemd enabled as PID 1 (`systemd=true` in
   `/etc/wsl.conf`), cgroup v2 and pressure information available. Because WSL2 runs inside a
   lightweight virtual machine, absolute timings may differ on native Linux; all tools were
   measured under the same conditions."*
6. **To share:** `report.md` + `bench-results.csv` + the screenshots, as one zip:

   ```bash
   cd ~/os-project/lpm
   zip -r lpm-test-evidence.zip test-results bench-results.csv
   ```

## E. Clean up

```bash
lab_cleanup
systemctl --user stop lpm-demo 2>/dev/null
pkill -u $USER -f 'sleep 10000[123]'
rm -f ~/test.txt
```
