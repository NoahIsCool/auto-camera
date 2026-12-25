#!/usr/bin/env python3
"""Soak: the release app headless on the demo studio, recording, for
AC_SOAK_SECONDS (default 7200). Every 30 s it samples the app and its
children (ffmpeg): resident memory, open files and threads. After a
warm-up of a tenth of the run, each must stay flat: memory within 10 % +
16 MB of its warm level, file handles and threads within 4 of theirs.
The summary must be ok with no frame dropped and no output restart.
Writes soak.tsv and soak-summary.json to the folder given."""
import json, os, subprocess, sys, tempfile, time
from pathlib import Path

out = Path(sys.argv[1] if len(sys.argv) > 1 else "/tmp")
app = Path(sys.argv[2])
seconds = int(os.environ.get("AC_SOAK_SECONDS", "7200"))
work = Path(tempfile.mkdtemp(prefix="ac-soak-"))
cmd = [str(app), "--demo", "--headless", "--seconds", str(seconds), "--record", str(work / "soak.mp4"),
       "--log-dir", str(work / "logs")]
p = subprocess.Popen(cmd, stdout=open(out / "soak-summary.json", "w"), stderr=open(out / "soak-stderr.txt", "w"))

def tree(pid):
    pids, todo = [], [pid]
    while todo:
        q = todo.pop()
        pids.append(q)
        try:
            kids = Path(f"/proc/{q}/task/{q}/children").read_text().split()
        except OSError:
            kids = []
        todo += [int(k) for k in kids]
    return pids

def sample(pid):
    rss = fds = threads = 0
    for q in tree(pid):
        try:
            status = Path(f"/proc/{q}/status").read_text()
            rss += int(next(l for l in status.splitlines() if l.startswith("VmRSS")).split()[1])
            threads += int(next(l for l in status.splitlines() if l.startswith("Threads")).split()[1])
            fds += len(os.listdir(f"/proc/{q}/fd"))
        except (OSError, StopIteration):
            pass
    return rss // 1024, fds, threads

rows = []
start = time.time()
with open(out / "soak.tsv", "w") as f:
    f.write("t_s\trss_mb\tfds\tthreads\n")
    while p.poll() is None:
        time.sleep(30)
        if p.poll() is not None:
            break
        row = (round(time.time() - start), *sample(p.pid))
        rows.append(row)
        f.write("\t".join(map(str, row)) + "\n")
        f.flush()
code = p.wait()
problems = []
summary = {}
try:
    summary = json.load(open(out / "soak-summary.json"))
except Exception as e:
    problems.append(f"no summary: {e}")
if code != 0:
    problems.append(f"exit {code}")
o = summary.get("output") or {}
if not summary.get("ok"):
    problems.append(f"not ok: {summary.get('error')}")
if o.get("frames_dropped", 1) != 0 or o.get("restarts", 1) != 0:
    problems.append(f"dropped {o.get('frames_dropped')} restarts {o.get('restarts')}")
warm = [r for r in rows if r[0] >= seconds / 10]
if len(warm) >= 4:
    base = warm[: max(1, len(warm) // 10)]
    b_rss = max(r[1] for r in base); b_fd = max(r[2] for r in base); b_th = max(r[3] for r in base)
    for t, rss, fds, th in warm:
        if rss > b_rss * 1.10 + 16:
            problems.append(f"memory {rss} MB at {t}s (warm {b_rss} MB)"); break
    for t, rss, fds, th in warm:
        if abs(fds - b_fd) > 4:
            problems.append(f"files {fds} at {t}s (warm {b_fd})"); break
    for t, rss, fds, th in warm:
        if abs(th - b_th) > 4:
            problems.append(f"threads {th} at {t}s (warm {b_th})"); break
    print(f"warm rss {b_rss} MB -> {warm[-1][1]} MB, fds {b_fd} -> {warm[-1][2]}, threads {b_th} -> {warm[-1][3]}")
else:
    problems.append("too few samples")
print(json.dumps({k: summary.get(k) for k in ("ok", "ticks", "timing")}))
subprocess.run(["rm", "-rf", str(work)])
print("PASS" if not problems else "FAIL: " + "; ".join(problems))
sys.exit(1 if problems else 0)
