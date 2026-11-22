# Lab tests

Small experiments that check what the LPM assumes about `/proc`.
They only read; none of them changes the LPM code.

| Test | What it checks | Run |
|---|---|---|
| 01_stat_vs_status.sh | `stat` and `status` agree on name, state and parent; memory differs (pages vs VmRSS); names are at most 15 characters | `bash lab/tests/01_stat_vs_status.sh` |
| 02_vanished_process_errors.py | A process gone before open gives ENOENT (2); gone after open but before read gives ESRCH (3). Both mean "gone". | `python3 lab/tests/02_vanished_process_errors.py` |
| 03_state_letters.sh | Which state letters exist right now; whether kernel threads are visible (not on WSL2) | `bash lab/tests/03_state_letters.sh` |
| 04_lpm_only_reads.sh | The LPM only reads `/proc`, never writes files, and the collector prints nothing | `bash lab/tests/04_lpm_only_reads.sh` |
| 05_htop_btop.sh | Survey tools 3 and 4: CPU and memory htop and btop use while running; whether each can renice (raise and lower); how far back btop's CPU graph goes. Runs them in a hidden tmux; renice only touches a `sleep` it starts itself. About 8 minutes. | `bash lab/tests/05_htop_btop.sh [usage\|renice\|history\|all]` |

PASS/FAIL lines mean the test checks something; INFO lines only report.
Start the lab first (`source lab/lab.sh`) so test 03 shows R, T and Z states.
