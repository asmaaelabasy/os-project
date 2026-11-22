# Test 02: which error does Linux give when a process disappears while we read it?
#
# Two moments, matching the two windows inside Rust's fs::read_to_string:
#   - process gone BEFORE the file is opened -> expect ENOENT (2), Rust: ErrorKind::NotFound
#   - process gone AFTER open, BEFORE read   -> expect ESRCH  (3), Rust: raw_os_error() == Some(3)
# The collector must treat BOTH as "gone" (skip silently), not as a problem.
#
# Run: python3 lab/tests/02_vanished_process_errors.py
import errno
import os
import subprocess

results = []

def expect(label, expected, action):
    try:
        action()
        results.append((False, f"{label}: no error (expected {errno.errorcode[expected]})"))
    except OSError as e:
        ok = e.errno == expected
        results.append((ok, f"{label}: errno {e.errno} ({errno.errorcode[e.errno]}), expected {expected} ({errno.errorcode[expected]})"))

for name in ("stat", "status"):
    p = subprocess.Popen(["sleep", "100"])
    fd = os.open(f"/proc/{p.pid}/{name}", os.O_RDONLY)  # 1. open while the process is alive
    p.kill()
    p.wait()                                            # 2. process ends and its parent reaps it
    expect(f"{name}: read after exit", errno.ESRCH, lambda: os.read(fd, 4096))
    os.close(fd)
    expect(f"{name}: open after exit", errno.ENOENT, lambda: open(f"/proc/{p.pid}/{name}"))

for ok, line in results:
    print(("PASS  " if ok else "FAIL  ") + line)
failed = sum(not ok for ok, _ in results)
print(f"{len(results) - failed} passed, {failed} failed")
raise SystemExit(1 if failed else 0)
