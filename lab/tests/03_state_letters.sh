#!/usr/bin/env bash
# Test 03: which state letters (stat field 3) exist on this machine right now?
# Start the lab first (source lab/lab.sh) to see R (cpu-hog), T (stopped) and Z (zombie).
# Also checks for kernel threads: on WSL2 there are none, so I and P never appear.
# Run: bash lab/tests/03_state_letters.sh
echo "Count  State"
for f in /proc/[0-9]*/stat; do
  s=$(cat "$f" 2>/dev/null) || continue      # process may vanish: skip it, like the LPM
  r=${s##*) }; echo "${r%% *}"               # first value after the LAST ")"
done | sort | uniq -c

KTHREADD=$(awk '/^Name:/ {print $2}' /proc/2/status 2>/dev/null)
echo
echo "PID 2 is '$KTHREADD' (on normal Linux it is 'kthreadd', the parent of all kernel threads)"
if [ "$KTHREADD" = "kthreadd" ]; then echo "Kernel threads are visible: expect I/P states, and no VmRSS for them."
else echo "Kernel threads are NOT visible here (WSL2): I and P states will not appear."; fi

echo "Page size: $(getconf PAGESIZE) bytes"
