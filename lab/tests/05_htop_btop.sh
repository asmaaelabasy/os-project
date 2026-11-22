#!/usr/bin/env bash
# Test 05: htop and btop on the lab (survey, tools 3 and 4).
#   usage   - CPU % and memory each tool uses while running (60 s each, default settings)
#   renice  - can each tool change a process's priority? (raise, then try to lower)
#   history - how far back btop's CPU graph goes (time a CPU burst stays visible)
# Run: bash lab/tests/05_htop_btop.sh [usage|renice|history|all]   (default: all, about 8 minutes)
# The tools run inside a private, hidden tmux server (-L lpmtest), 120x40 characters.
# Nothing in the lab is changed: renice is tried on a `sleep` this script starts itself.
# Note: the first btop run creates ~/.config/btop/btop.conf (btop's normal behaviour).

PART=${1:-all}
COLS=120; ROWS=40
TMUX_CMD="tmux -L lpmtest"
HZ=$(getconf CLK_TCK)                 # kernel clock ticks per second (usually 100)

cleanup() { $TMUX_CMD kill-server 2>/dev/null; [ -n "$TARGET" ] && kill "$TARGET" 2>/dev/null; }
trap cleanup EXIT

# Start a program in a hidden terminal; print the PID of the program itself.
start_tool() {   # $1 = session name, $2 = command
  $TMUX_CMD new-session -d -s "$1" -x $COLS -y $ROWS "$2"
  sleep 1
  local pid; pid=$($TMUX_CMD display -p -t "$1" '#{pane_pid}')
  local name=${2%% *}
  if [ "$(cat /proc/$pid/comm)" != "$name" ]; then pid=$(pgrep -P "$pid" -x "$name" | head -1); fi
  echo "$pid"
}
stop_tool() { $TMUX_CMD kill-session -t "$1" 2>/dev/null; sleep 0.5; }
screen_of() { $TMUX_CMD capture-pane -p -t "$1"; }

# Values from /proc/<pid>/stat, counted after the last ")" (field N = position N-2).
cpu_ticks() { local s; s=$(cat /proc/$1/stat) || return 1; echo "${s##*) }" | awk '{print $12 + $13}'; } # fields 14+15
nice_of()   { local s; s=$(cat /proc/$1/stat) || return 1; echo "${s##*) }" | awk '{print $17}'; }       # field 19
kb_of()     { awk -v k="$2:" '$1==k {print $2}' /proc/$1/status; }                                    # VmRSS, VmHWM

# ---------------------------------------------------------------- usage
measure() {   # $1 = label, $2 = command
  local s=m_$1 pid; pid=$(start_tool "$s" "$2")
  sleep 10                                       # skip the start-up burst
  local t0 c0 sum=0 n=0
  t0=$(date +%s.%N); c0=$(cpu_ticks "$pid")
  for i in $(seq 1 12); do sleep 5; sum=$((sum + $(kb_of "$pid" VmRSS))); n=$((n + 1)); done
  local t1 c1; t1=$(date +%s.%N); c1=$(cpu_ticks "$pid")
  local cpu; cpu=$(awk -v d=$((c1 - c0)) -v hz="$HZ" -v t="$(echo "$t1 - $t0" | bc)" 'BEGIN{printf "%.2f", d/hz/t*100}')
  printf "%-5s PID %-7s CPU %5s%% of one core   RSS avg %6s kB   RSS peak (VmHWM) %6s kB   own nice %s   threads %s\n" \
    "$1" "$pid" "$cpu" $((sum / n)) "$(kb_of "$pid" VmHWM)" "$(nice_of "$pid")" "$(kb_of "$pid" Threads)"
  stop_tool "$s"
}
part_usage() {
  echo "== usage: 60 s each, default refresh (htop 1.5 s, btop $(awk -F' = ' '/^update_ms/{print $2}' ~/.config/btop/btop.conf 2>/dev/null || echo 2000) ms)"
  measure htop "htop"
  measure btop "btop"
}

# ---------------------------------------------------------------- renice
new_target() {   # a sleep with a unique command line, so btop's filter finds only it
  bash -c 'exec -a lpm-renice-target sleep 600' &
  TARGET=$!; sleep 0.3
}
part_renice() {
  echo "== renice: target is a fresh 'sleep' started by this script"
  # htop: -p shows only the target, so it is already selected. F8 = nice +1, F7 = nice -1.
  new_target; local before=$(nice_of $TARGET)
  start_tool r_htop "htop -p $TARGET" > /dev/null; sleep 2
  $TMUX_CMD send-keys -t r_htop F8; sleep 2; local up=$(nice_of $TARGET)
  $TMUX_CMD send-keys -t r_htop F7; sleep 2; local down=$(nice_of $TARGET)
  stop_tool r_htop
  echo "htop  nice before $before -> after F8 (raise) $up -> after F7 (lower) $down"
  kill $TARGET; TARGET=

  # btop: filter on the unique command line, select it, N = renice, type the value, Enter.
  new_target; before=$(nice_of $TARGET)
  # The filter is TYPED inside btop (f, text, Enter), not passed with -f: btop's filter matches
  # any command line containing the text, and "btop -f <text>" would put the text into the
  # command lines of btop, tmux and the shell too, so the wrong process would be selected.
  # btop ignores text pasted in one go, so the filter is typed one key at a time.
  start_tool r_btop "btop" > /dev/null; sleep 4
  $TMUX_CMD send-keys -t r_btop f; sleep 0.5
  for c in $(echo lpm-renice-target | grep -o .); do $TMUX_CMD send-keys -t r_btop "$c"; sleep 0.1; done
  $TMUX_CMD send-keys -t r_btop Enter; sleep 2
  local listed; listed=$(screen_of r_btop | grep -c 'lpm-renice-target [0-9]')

  # SAFETY: press N, read the PID in btop's prompt, and only type a value if it is OUR target.
  # Otherwise Escape, move down one row and try again. Never renice anything else.
  btop_renice_target() {   # $1 = new nice value; returns 1 if the target could not be selected
    local try
    for try in 1 2 3 4 5; do
      $TMUX_CMD send-keys -t r_btop Down; sleep 0.7
      $TMUX_CMD send-keys -t r_btop N; sleep 1
      if screen_of r_btop | grep -q "Renice PID $TARGET "; then
        local k   # one key at a time: clear the pre-filled value, type the new one, Enter
        for k in BSpace BSpace BSpace "$1" Enter; do $TMUX_CMD send-keys -t r_btop "$k"; sleep 0.4; done
        sleep 2
        return 0
      fi
      $TMUX_CMD send-keys -t r_btop Escape; sleep 0.5
    done
    return 1
  }
  if btop_renice_target 5; then
    up=$(nice_of $TARGET)
    $TMUX_CMD send-keys -t r_btop Up; sleep 0.5          # btop_renice_target starts with Down
    if btop_renice_target 0; then down=$(nice_of $TARGET); else down="(not attempted: target not selected)"; fi
    local msg; msg=$(screen_of r_btop | grep -oiE '[^│]*(fail|denied|permission|error)[^│]*' | head -1)
    echo "btop  nice before $before -> after N 5 (raise) $up -> after N 0 (lower) $down"
    echo "      message after lowering: ${msg:-none}"
  else
    echo "btop  SKIPPED: could not select the target safely (rows matching filter: $listed)"
  fi
  stop_tool r_btop
  kill $TARGET; TARGET=
  echo "      (normal users may raise nice, i.e. lower priority, but not lower it again: that needs root)"
}

# ---------------------------------------------------------------- history
# btop's main CPU graph is rows 2-11 of the screen; new samples enter on the right and
# scroll left. A burst to 100% reaches the TOP row (row 2); normal load does not.
# We time how long the burst stays in that row.
top_row_cols() {   # columns 1-76 of screen row 2 that are not blank
  screen_of h_btop | sed -n 2p | cut -c4- | awk '{ n=split($0, a, ""); out="";
    for (i=1; i<=76 && i<=n; i++) if (a[i] != " ") out = out i " "; print out }'
}
part_history() {
  local ms; ms=$(awk -F' = ' '/^update_ms/{print $2}' ~/.config/btop/btop.conf 2>/dev/null); ms=${ms:-2000}
  echo "== history: btop CPU graph, ${COLS}x${ROWS} terminal, update every $ms ms"
  start_tool h_btop "btop" > /dev/null
  sleep 60                                         # let the start-up burst scroll away first
  echo "top row before burst: '$(top_row_cols)' (should be empty)"
  local n; n=$(nproc)
  for i in $(seq 1 "$n"); do timeout 6 yes > /dev/null & done; wait
  local t0; t0=$(date +%s)
  echo "burst: $n cores at 100% for 6 s"
  local first="" last_seen=$t0
  while :; do
    sleep 5
    local cols; cols=$(top_row_cols); local now=$(( $(date +%s) - t0 ))
    if [ -n "$cols" ]; then
      local left=${cols%% *}; [ -z "$first" ] && first=$left
      printf "  +%3ss  burst at column %s\n" "$now" "$left"; last_seen=$now
    else
      printf "  +%3ss  burst gone\n" "$now"; break
    fi
    [ $now -gt 900 ] && { echo "  gave up after 15 min"; break; }
  done
  echo "RESULT: the burst stayed on screen for about ${last_seen}-$((last_seen + 5)) s after it ended"
  echo "        (graph width ~76 columns at ${COLS} columns wide; a wider terminal keeps more history)"
  stop_tool h_btop
}

case $PART in
  usage)   part_usage ;;
  renice)  part_renice ;;
  history) part_history ;;
  all)     part_usage; echo; part_renice; echo; part_history ;;
  *) echo "usage: $0 [usage|renice|history|all]"; exit 2 ;;
esac
