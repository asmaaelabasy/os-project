#!/usr/bin/env bash
# run_tests.sh - runs LPM's automatic tests (unit, latency, stress, robustness) and writes a report.
#
# Run it from ~/os-project/lpm, in the terminal where the lab is running, with no other copy of
# LPM, top or htop open:
#     bash run_tests.sh                     # about 10 minutes (5-minute memory test)
#     LEAK=1800 bash run_tests.sh           # 30-minute memory test instead
#
# Output folder: test-results/<date-time>/
#     report.md    - shareable report: environment, every test, result, measured values
#     results.csv  - the same table for Excel / Google Sheets
#     results.tex  - the same rows, ready to \input into the LaTeX report
#     logs/        - raw output of each test (evidence)
# Results: PASS, FAIL, or CHECK (the script cannot decide; read the note and judge).

LPM=${1:-./target/release/lpm}
LEAK=${LEAK:-300}                       # length of the memory test, in seconds
FEED=99998                              # idle input for LPM in a pseudo-terminal (unique duration)
OUT=test-results/$(date +%Y-%m-%d_%H-%M); LOGS=$OUT/logs
MD=$OUT/report.md; CSV=$OUT/results.csv; TEX=$OUT/results.tex
FILLER=""; LOAD=""; TUI=""; SPID=""

[ -x "$LPM" ] || { echo "LPM not found at $LPM - run: cargo build --release"; exit 1; }
[ -f Cargo.toml ] || { echo "Run this from the project folder (~/os-project/lpm)"; exit 1; }
mkdir -p "$LOGS"

# Everything this script starts is stopped on exit, also after Ctrl+C.
cleanup() {
  [ -n "$TUI" ] && kill "$TUI" 2>/dev/null
  [ -n "$SPID" ] && kill "$SPID" 2>/dev/null
  [ -n "$FILLER" ] && kill $FILLER 2>/dev/null
  [ -n "$LOAD" ] && kill $LOAD 2>/dev/null
  pkill -x -f "sleep $FEED" 2>/dev/null
}
trap cleanup EXIT

# ---------- helpers ----------
nprocs() { ls -d /proc/[0-9]* | wc -l; }
ms_now() { date +%s%N; }
median() { sort -n | awk '{a[NR]=$1} END {print (NR%2) ? a[(NR+1)/2] : (a[NR/2]+a[NR/2+1])/2}'; }

# Run a command 5 times; print the median wall-clock time in ms.
time_ms() {
  for i in 1 2 3 4 5; do
    t0=$(ms_now); eval "$1" > /dev/null 2>&1; t1=$(ms_now)
    echo $(( (t1 - t0) / 1000000 ))
  done | median
}

add_filler()  { for i in $(seq "$1"); do sleep 100000 & FILLER="$FILLER $!"; done; sleep 1; }
drop_filler() { [ -n "$FILLER" ] && { kill $FILLER 2>/dev/null; wait $FILLER 2>/dev/null; }; FILLER=""; sleep 1; }

# Newest process named $2 that descends from PID $1 (so another open LPM is never picked).
child_named() {
  local p q
  for p in $(pgrep -x "$2" | sort -rn); do
    q=$p
    while [ "$q" -gt 1 ]; do
      [ "$q" = "$1" ] && { echo "$p"; return; }
      q=$(awk '{print $4}' "/proc/$q/stat" 2>/dev/null || echo 1)
    done
  done
}

# Open LPM in its own pseudo-terminal, as a user would; sets TUI to its PID.
start_tui() {
  sleep $FEED | setsid script -qfc "TERM=xterm-256color $LPM --user" /dev/null > /dev/null 2>&1 &
  SPID=$!; sleep 3
  TUI=$(child_named "$SPID" "$(basename "$LPM")")
}
stop_tui() {   # LPM, its terminal wrapper, and its input
  [ -n "$TUI" ] && kill "$TUI" 2>/dev/null; [ -n "$SPID" ] && kill "$SPID" 2>/dev/null
  TUI=""; SPID=""; sleep 1; pkill -x -f "sleep $FEED" 2>/dev/null
}
alive()    { [ -n "$1" ] && kill -0 "$1" 2>/dev/null; }
rss_mb()   { awk '/^VmRSS/ {printf "%.1f", $2/1024}' "/proc/$1/status" 2>/dev/null; }

PASS=0; FAIL=0; CHECK=0
record() {   # id | category | test | PASS/FAIL/CHECK | measured value or note
  case $4 in PASS) PASS=$((PASS+1));; FAIL) FAIL=$((FAIL+1));; *) CHECK=$((CHECK+1));; esac
  printf "%-3s %-5s %-40s %s\n" "$1" "$4" "$3" "$5"
  echo "| $1 | $2 | ${3//|//} | **$4** | ${5//|//} |" >> "$MD"
  echo "\"$1\",\"$2\",\"${3//\"/\"\"}\",\"$4\",\"${5//\"/\"\"}\"" >> "$CSV"
  local mark='\half'; [ "$4" = PASS ] && mark='\yes'; [ "$4" = FAIL ] && mark='\no'
  echo "$1 & $2 & $(tex "$3") & $(tex "$5") & $mark \\\\" >> "$TEX"
}
tex() {   # escape LaTeX special characters
  printf '%s' "$1" | sed -e 's/\\/\\textbackslash{}/g' -e 's/[%$#&_{}]/\\&/g' \
    -e 's/\^/\\^{}/g' -e 's/~/\\~{}/g' -e 's/--/-{}-/g'
}
clean() { tr -d '\000-\010\013-\037' | tr '\n' ' ' | cut -c1-100; }   # one printable line

# ---------- report header ----------
CPU=$(lscpu 2>/dev/null | sed -n 's/^Model name:[[:space:]]*//p' | head -n1)
{
  echo "# LPM Test Report"
  echo
  echo "Generated $(date '+%Y-%m-%d %H:%M') by \`run_tests.sh\`."
  echo
  echo "## Environment"
  echo
  echo "| Item | Value |"
  echo "|---|---|"
  echo "| System | $(lsb_release -ds 2>/dev/null || grep PRETTY /etc/os-release | cut -d'"' -f2) |"
  echo "| Kernel | $(uname -r) |"
  echo "| CPU | ${CPU:-unknown}, $(nproc) cores |"
  echo "| Memory | $(free -h | awk '/^Mem/ {print $2}') |"
  echo "| LPM | $($LPM --version 2>/dev/null | head -n1) |"
  echo "| Processes at start | $(nprocs) |"
  echo "| Lab running | $(pgrep -x -f 'sleep 100300' > /dev/null && echo yes || echo no) |"
  echo
  echo "## Results"
  echo
  echo "| ID | Category | Test | Result | Measured / note |"
  echo "|---|---|---|---|---|"
} > "$MD"
echo "id,category,test,result,note" > "$CSV"
: > "$TEX"

echo "LPM tests - results in $OUT"
echo "---------------------------------------------------------------------------"

# ---------- U: unit tests ----------
cargo test > "$LOGS/U1-cargo-test.log" 2>&1; rc=$?
passed=$(grep -o '[0-9]\+ passed' "$LOGS/U1-cargo-test.log" | awk '{s+=$1} END {print s+0}')
failed=$(grep -o '[0-9]\+ failed' "$LOGS/U1-cargo-test.log" | awk '{s+=$1} END {print s+0}')
[ $rc -eq 0 ] && r=PASS || r=FAIL
record U1 Unit "All unit tests (cargo test)" $r "$passed passed, $failed failed"

# ---------- L: latency ----------
# Time for one complete "lpm --once" run: start, read every process, print, exit.
# Compared with ps doing the same job. Pass: below LPM's 2-second refresh interval.
P0=$(nprocs)
a=$(time_ms "$LPM --once"); b=$(time_ms "ps -eo pid,ppid,stat,rss,cmd")
[ "$a" -lt 2000 ] && r=PASS || r=FAIL
record L1 Latency "One full scan, $P0 processes" $r "LPM $a ms, ps $b ms (median of 5)"

add_filler 500; P1=$(nprocs)
a=$(time_ms "$LPM --once"); b=$(time_ms "ps -eo pid,ppid,stat,rss,cmd")
[ "$a" -lt 2000 ] && r=PASS || r=FAIL
record L2 Latency "One full scan, $P1 processes" $r "LPM $a ms, ps $b ms (median of 5)"
drop_filler

# ---------- S: stress ----------
add_filler 2000; P2=$(nprocs)
a=$(time_ms "$LPM --once")
start_tui; sleep 20
if alive "$TUI"; then r=PASS; note="kept running 20 s; scan $a ms; memory $(rss_mb "$TUI") MB"
else r=FAIL; note="LPM ended or did not start"; fi
record S1 Stress "Open with $P2 processes" $r "$note"
stop_tui; drop_filler

start_tui
for i in $(seq 300); do sleep 0.$((RANDOM % 9 + 1)) & done
sleep 10
alive "$TUI" && { r=PASS; note="kept running while 300 processes started and ended"; } \
             || { r=FAIL; note="LPM ended or did not start"; }
record S2 Stress "300 short-lived processes" $r "$note"
stop_tui

for c in $(seq "$(nproc)"); do yes > /dev/null & LOAD="$LOAD $!"; done   # own PIDs: the lab runs yes too
sleep 2
a=$(time_ms "$LPM --once")
start_tui; sleep 10
alive "$TUI" && [ "$a" -lt 2000 ] && r=PASS || r=FAIL
record S3 Stress "Every core busy ($(nproc) x yes)" $r "scan $a ms; $(alive "$TUI" && echo kept running || echo ended)"
stop_tui; kill $LOAD 2>/dev/null; LOAD=""

# Memory: measured at the start, halfway and at the end. LPM's history fills up first, so
# growth in the first half is expected; the second half must be flat.
start_tui
sleep 10; m0=$(rss_mb "$TUI")
sleep $((LEAK / 2)); m1=$(rss_mb "$TUI")
sleep $((LEAK / 2)); m2=$(rss_mb "$TUI")
if alive "$TUI"; then
  d=$(awk -v a="$m1" -v b="$m2" 'BEGIN {printf "%.1f", b - a}')
  awk -v d="$d" 'BEGIN {exit !(d < 0.5)}' && r=PASS || r=FAIL
  note="$m0 MB at start, $m1 MB at $((LEAK/2)) s, $m2 MB at $LEAK s (second half +$d MB)"
else r=FAIL; note="LPM ended during the run"; fi
record S4 Stress "Memory stays flat ($LEAK s)" $r "$note"
stop_tui

# ---------- R: robustness ----------
# R1: the reader closes the pipe at once, so LPM writes to a closed pipe.
$LPM --once 2> "$LOGS/R1.err" | true; rc=${PIPESTATUS[0]}
if grep -qi panick "$LOGS/R1.err"; then r=FAIL; note="crash message: $(clean < "$LOGS/R1.err")"
else r=PASS; note="exit code $rc, no crash message"; fi
record R1 Robustness "Output pipe closed early" $r "$note"

# R2: no terminal (input from /dev/null, output to a file).
# setsid -w: no controlling terminal at all (else LPM opens /dev/tty and is stopped by SIGTTOU).
setsid -w timeout 5 $LPM --user < /dev/null > "$LOGS/R2.out" 2> "$LOGS/R2.err"; rc=$?
if [ $rc -eq 124 ]; then r=FAIL; note="still running after 5 s"
elif grep -qi panick "$LOGS/R2.err"; then r=FAIL; note="crash message: $(clean < "$LOGS/R2.err")"
else r=PASS; note="exit code $rc: $(clean < "$LOGS/R2.err")"; fi
record R2 Robustness "Started without a terminal" $r "$note"

# R3: unknown option must be refused.
$LPM --no-such-option > "$LOGS/R3.out" 2>&1; rc=$?
[ $rc -ne 0 ] && r=PASS || r=FAIL
record R3 Robustness "Unknown option --no-such-option" $r "exit code $rc: $(clean < "$LOGS/R3.out")"

# R4: both modes at once. The script cannot tell a proper refusal from a failure for another
# reason (e.g. no terminal), so the message is recorded for you to judge.
setsid -w timeout 5 $LPM --admin --user < /dev/null > "$LOGS/R4.out" 2>&1; rc=$?
record R4 Robustness "Options --admin and --user together" CHECK "exit code $rc: $(clean < "$LOGS/R4.out")"

# ---------- summary ----------
{
  echo
  echo "**Summary:** $PASS passed, $FAIL failed, $CHECK to check by hand."
  echo
  echo "Latency is the time for one complete \`lpm --once\` run (start, read every process,"
  echo "print, exit), so it is an upper bound for one refresh inside the interface."
  echo
  echo "Manual tests (T01-T26, L3, R5-R7) are described in TESTING-GUIDE.md."
} >> "$MD"
echo "---------------------------------------------------------------------------"
echo "$PASS passed, $FAIL failed, $CHECK to check.   Report: $MD"
