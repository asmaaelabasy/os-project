## CPU % — measured by hand and compared (yes, PID 19923, ticks/s = 100)
- Fields 14 (utime) + 15 (stime) of /proc/<PID>/stat = total CPU time in ticks.
- Over 5 s: utime +11, stime +488 → 499 ticks of 500 available → 99%.
  top showed 100.0%, ps showed 99.9%.
- yes spends most time in the KERNEL (stime), because it constantly writes to /dev/null.
- Paused for 20 s (state T): top 0.0%, ps 99.8%.
  → ps = average over the whole lifetime; top = usage during the last interval.
- Decision for LPM: use top's interval method (what is busy NOW).
- top also shows PR = 20 + NI, and RES = same value as VmRSS.
------------------------

An idea for later: your LPM's explain mode could use the split. "This process spends 98% of its CPU time in the kernel: it's making a huge number of requests, like writing or reading constantly." None of the tools you surveyed explain that, so it's another small example of turning raw kernel data into an answer.