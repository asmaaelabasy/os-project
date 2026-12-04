#!/usr/bin/env bash
# bench.sh - measures the CPU and memory cost of process monitors under the same conditions.
#
# Each tool runs alone in a pseudo-terminal (via `script`) with a 2-second refresh, while this
# script reads its CPU time and memory straight from /proc - the same data source the tools use.
# Close any other open top, htop or LPM first.
#
# Usage:  bash bench.sh [seconds] [path-to-lpm]       e.g.  bash bench.sh 60 ./target/release/lpm
#         EXTRA=500 bash bench.sh 60 ...              adds 500 idle processes first (load test)
# Output: a table on screen, and the same rows appended to bench-results.csv

DURATION=${1:-60}
LPM=${2:-$HOME/os-project/lpm/target/release/lpm}
EXTRA=${EXTRA:-0}
HZ=$(getconf CLK_TCK)
CSV=bench-results.csv
FEED=99999        # the tool's idle input: its own duration, so it can be found and stopped
FILLER=""; TOOL_PID=""

# name | command (refresh every 2 s in all three)
TOOLS=(
  "top|top -d 2"
  "htop|htop -d 20"
  "lpm|$LPM --user"
)

cleanup() {
  [ -n "$TOOL_PID" ] && kill "$TOOL_PID" 2>/dev/null
  [ -n "$FILLER" ] && kill $FILLER 2>/dev/null
  pkill -x -f "sleep $FEED" 2>/dev/null
}
trap cleanup EXIT

# Newest process named $2 that descends from PID $1 (so a copy you have open is never measured).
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
ticks()  { awk '{print $14 + $15}' "/proc/$1/stat" 2>/dev/null; }      # utime + stime
rss_kb() { awk '/^VmRSS/ {print $2}' "/proc/$1/status" 2>/dev/null; }

if [ "$EXTRA" -gt 0 ]; then
  echo "Starting $EXTRA extra idle processes..."
  for i in $(seq "$EXTRA"); do sleep 100000 & FILLER="$FILLER $!"; done
  sleep 1
fi

[ -f "$CSV" ] || echo "date,tool,extra_processes,total_processes,seconds,cpu_percent,avg_rss_mb,max_rss_mb" > "$CSV"
NPROC=$(ls -d /proc/[0-9]* | wc -l)
printf "%-6s %8s %12s %12s  (processes: %s, %s s each)\n" TOOL "CPU %" "avg RSS MB" "max RSS MB" "$NPROC" "$DURATION"

for entry in "${TOOLS[@]}"; do
  name=${entry%%|*}; cmd=${entry#*|}
  bin=${cmd%% *}
  if ! command -v "$bin" >/dev/null 2>&1 && [ ! -x "$bin" ]; then
    printf "%-6s %s\n" "$name" "not installed - skipped"; continue
  fi

  # Run the tool in its own pseudo-terminal, with nothing typed into it.
  sleep $FEED | setsid script -qfc "TERM=xterm-256color $cmd" /dev/null > /dev/null 2>&1 &
  spid=$!; sleep 3                                     # let it start and settle
  TOOL_PID=$(child_named "$spid" "$(basename "$bin")")
  if [ -z "$TOOL_PID" ]; then
    kill "$spid" 2>/dev/null; pkill -x -f "sleep $FEED"
    printf "%-6s %s\n" "$name" "did not start - skipped"; continue
  fi

  t0=$(ticks "$TOOL_PID"); sum=0; n=0; max=0
  for ((s = 0; s < DURATION; s += 2)); do
    sleep 2
    r=$(rss_kb "$TOOL_PID"); [ -z "$r" ] && break
    sum=$((sum + r)); n=$((n + 1)); [ "$r" -gt "$max" ] && max=$r
  done
  t1=$(ticks "$TOOL_PID")
  kill "$TOOL_PID" "$spid" 2>/dev/null; TOOL_PID=""
  pkill -x -f "sleep $FEED"; sleep 1                   # its input, else it is left behind

  if [ -z "$t1" ] || [ "$n" -eq 0 ]; then printf "%-6s %s\n" "$name" "ended early - skipped"; continue; fi
  cpu=$(awk -v d=$((t1 - t0)) -v hz="$HZ" -v s="$DURATION" 'BEGIN {printf "%.2f", d / hz / s * 100}')
  avg=$(awk -v a=$((sum / n)) 'BEGIN {printf "%.1f", a / 1024}')
  mx=$(awk -v a="$max" 'BEGIN {printf "%.1f", a / 1024}')
  printf "%-6s %8s %12s %12s\n" "$name" "$cpu" "$avg" "$mx"
  echo "$(date -Iseconds),$name,$EXTRA,$NPROC,$DURATION,$cpu,$avg,$mx" >> "$CSV"
done
