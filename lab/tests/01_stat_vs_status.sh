#!/usr/bin/env bash
# Test 01: do /proc/<PID>/stat and /proc/<PID>/status agree?
# Checks the facts the LPM collector relies on, using this script's own process.
# Run: bash lab/tests/01_stat_vs_status.sh
PID=$$
STAT=$(cat /proc/$PID/stat)
REST=${STAT##*) }                      # everything after the LAST ")"
NAME=${STAT#*(}; NAME=${NAME%)*}       # between the first "(" and the last ")"
read -r S_STATE S_PPID _ <<< "$REST"   # stat field 3 and field 4
S_RSS_PAGES=$(echo "$REST" | awk '{print $22}')   # stat field 24 (22nd after the name)

ST_NAME=$(awk '/^Name:/  {print $2}' /proc/$PID/status)
ST_STATE=$(awk '/^State:/ {print $2}' /proc/$PID/status)
ST_PPID=$(awk '/^PPid:/  {print $2}' /proc/$PID/status)
ST_RSS=$(awk '/^VmRSS:/ {print $2}' /proc/$PID/status)
PAGE_KB=$(( $(getconf PAGESIZE) / 1024 ))

echo "stat line : $STAT" | cut -c1-80
pass=0; fail=0
check() { if [ "$2" = "$3" ]; then echo "PASS  $1: $2"; pass=$((pass+1)); else echo "FAIL  $1: stat=$2 status=$3"; fail=$((fail+1)); fi; }
check "name  (stat field 2 vs Name:) " "$NAME"    "$ST_NAME"
check "state (stat field 3 vs State:)" "$S_STATE" "$ST_STATE"
check "ppid  (stat field 4 vs PPid:) " "$S_PPID"  "$ST_PPID"

# Memory is NOT expected to match: stat counts pages, status counts kB more precisely.
echo "INFO  rss: stat field 24 = $S_RSS_PAGES pages x $PAGE_KB KB = $((S_RSS_PAGES * PAGE_KB)) KB, status VmRSS = $ST_RSS kB"
echo "      (the LPM uses VmRSS, the same source as ps)"

# The kernel cuts names to 15 characters; no Name: line should be longer.
MAXLEN=$(grep -h '^Name:' /proc/[0-9]*/status 2>/dev/null | awk '{print length($2)}' | sort -n | tail -1)
if [ "$MAXLEN" -le 15 ]; then echo "PASS  longest process name is $MAXLEN chars (limit 15)"; pass=$((pass+1));
else echo "FAIL  longest process name is $MAXLEN chars (limit 15)"; fail=$((fail+1)); fi

echo "$pass passed, $fail failed"
[ $fail -eq 0 ]
