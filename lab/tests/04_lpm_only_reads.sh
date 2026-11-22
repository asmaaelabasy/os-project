#!/usr/bin/env bash
# Test 04: does the LPM only READ from /proc and only WRITE to the terminal?
# Searches lpm/src for every file-reading, file-writing and printing call.
# Run: bash lab/tests/04_lpm_only_reads.sh
SRC="$(cd "$(dirname "$0")/../../lpm/src" && pwd)"

echo "== Reads (expected: read_dir and read_to_string on /proc only)"
grep -nE 'read_dir|read_to_string|File::open' "$SRC"/*.rs

echo "== Terminal output (expected: println! in ui.rs, eprintln! in main.rs only)"
grep -nE 'e?print(ln)?!' "$SRC"/*.rs

echo "== Printing from the collector (expected: none; the interface decides what to show)"
if grep -nE 'e?print(ln)?!' "$SRC"/collector.rs; then echo "FAIL  collector prints"; fail=1; else echo "PASS  collector prints nothing"; fi

echo "== File writes (expected: none)"
if grep -nE 'fs::write|File::create|OpenOptions|create_dir|remove_file|rename\(' "$SRC"/*.rs; then echo "FAIL  found a write"; fail=1; else echo "PASS  no file writes"; fi

exit ${fail:-0}
