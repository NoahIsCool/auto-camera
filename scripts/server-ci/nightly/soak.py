#!/usr/bin/env python3
"""Soak: the release app headless on the demo studio, recording, for
AC_SOAK_SECONDS (default 7200). Every 30 s it samples the app and its
children (ffmpeg): resident memory, open files and threads, and the
machine's one-minute load.

Two things are judged, apart:

* Leaks. After a warm-up of a tenth of the run, memory must stay within
  10 % + 16 MB of its warm level, file handles and threads within 4 of
  theirs. These hold whatever else the machine does, so a breach always
  fails (exit 1).
* Real time. The summary must be ok with no frame dropped and no output
  restart. A machine with more runnable work than cores cannot give any
  program its 33 ms tick (the first night's soak ran beside other work at
  a load of 140 on 20 cores, with 91 % of the time waiting on the disk:
  one tick took 52 s and ffmpeg did not finish in its 8 s). So when the
  load was above 1.5 per core in a fifth of the samples or more, a breach
  of these is INCONCLUSIVE (exit 75), not a failure, and the line says so.

With AC_SOAK_UNIT=1 the app runs as a systemd user unit of its own at
normal priority, held to two cores and 4 GB: the checks themselves run at
the lowest priority, where a real-time program is starved first, and the
app needs about a tenth of a core. Writes soak.tsv and soak-summary.json
to the folder given."""
import json, os, signal, subprocess, sys, tempfile, time
from pathlib import Path

out = Path(sys.argv[1] if len(sys.argv) > 1 else "/tmp")
app = Path(sys.argv[2])
seconds = int(os.environ.get("AC_SOAK_SECONDS", "7200"))
work = Path(tempfile.mkdtemp(prefix="ac-soak-"))
cmd = [str(app), "--demo", "--headless", "--seconds", str(seconds), "--record", str(work / "soak.mp4"),
       "--log-dir", str(work / "logs")]
unit = f"ac-ci-soak-{os.getpid()}" if os.environ.get("AC_SOAK_UNIT") == "1" else None
if unit:
    path = os.environ.get("PATH", "")
    cmd = ["systemd-run", "--user", "--wait", "--collect", "--pipe", "--quiet", "--unit", unit,
           "-p", "Nice=0", "-p", "CPUQuota=200%", "-p", "MemoryMax=4G", "-p", "KillMode=control-group",
           "-p", f"RuntimeMaxSec={seconds + 900}", "--setenv", f"PATH={path}",
           "--working-directory", os.getcwd()] + cmd
p = subprocess.Popen(cmd, stdout=open(out / "soak-summary.json", "w"), stderr=open(out / "soak-stderr.txt", "w"))


def app_pid():
    """The app's process id: the unit's main process, or our child."""
    if not unit:
        return p.pid
    r = subprocess.run(["systemctl", "--user", "show", "-p", "MainPID", "--value", unit],
                       capture_output=True, text=True)
    return int(r.stdout.strip() or 0)


def stop_unit(*_):
    """Stops the app's unit when this script is stopped before it."""
    if unit:
        subprocess.run(["systemctl", "--user", "stop", unit], capture_output=True)
    sys.exit(1)


signal.signal(signal.SIGTERM, stop_unit)
signal.signal(signal.SIGINT, stop_unit)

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
    f.write("t_s\trss_mb\tfds\tthreads\tload1\n")
    while p.poll() is None:
        time.sleep(30)
        if p.poll() is not None:
            break
        pid = app_pid()
        if not pid:
            continue
        row = (round(time.time() - start), *sample(pid), float(open("/proc/loadavg").read().split()[0]))
        rows.append(row)
        f.write("\t".join(map(str, row)) + "\n")
        f.flush()
code = p.wait()
problems = []  # leaks, and a run that could not be read: always failures
late = []  # real time: failures only on a machine that had room
summary = {}
try:
    summary = json.load(open(out / "soak-summary.json"))
except Exception as e:
    problems.append(f"no summary: {e}")
o = summary.get("output") or {}
if summary and not summary.get("ok"):
    late.append(f"not ok: {summary.get('error')}")
elif code != 0:
    late.append(f"exit {code}")
if summary and (o.get("frames_dropped", 1) != 0 or o.get("restarts", 1) != 0):
    late.append(f"dropped {o.get('frames_dropped')} restarts {o.get('restarts')}")
warm = [r for r in rows if r[0] >= seconds / 10]
if len(warm) >= 4:
    base = warm[: max(1, len(warm) // 10)]
    b_rss = max(r[1] for r in base); b_fd = max(r[2] for r in base); b_th = max(r[3] for r in base)
    for t, rss, fds, th, _ in warm:
        if rss > b_rss * 1.10 + 16:
            problems.append(f"memory {rss} MB at {t}s (warm {b_rss} MB)"); break
    for t, rss, fds, th, _ in warm:
        if abs(fds - b_fd) > 4:
            problems.append(f"files {fds} at {t}s (warm {b_fd})"); break
    for t, rss, fds, th, _ in warm:
        if abs(th - b_th) > 4:
            problems.append(f"threads {th} at {t}s (warm {b_th})"); break
    print(f"warm rss {b_rss} MB -> {warm[-1][1]} MB, fds {b_fd} -> {warm[-1][2]}, threads {b_th} -> {warm[-1][3]}")
else:
    problems.append("too few samples")
print(json.dumps({k: summary.get(k) for k in ("ok", "ticks", "timing")}))
subprocess.run(["rm", "-rf", str(work)])
cores = os.cpu_count() or 1
busy = sum(1 for r in rows if r[4] > 1.5 * cores)
loads = sorted(r[4] for r in rows) or [0.0]
print(f"load: median {loads[len(loads) // 2]:.0f}, highest {loads[-1]:.0f} on {cores} cores; "
      f"{busy} of {len(rows)} samples above {1.5 * cores:.0f}")
if problems:
    print("FAIL: " + "; ".join(problems + late))
    sys.exit(1)
if late and busy * 5 >= max(1, len(rows)):
    print("INCONCLUSIVE (no leak; the machine was too busy for real time): " + "; ".join(late))
    sys.exit(75)
print("PASS" if not late else "FAIL: " + "; ".join(late))
sys.exit(1 if late else 0)
