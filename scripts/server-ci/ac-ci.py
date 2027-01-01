#!/usr/bin/env python3
"""Pull-based checks for this repository on the project's server.

Why pull and not a self-hosted Actions runner: the repository is public, so a
runner that took pull requests would run strangers' code from forks here. This
script only tests commits that are the head of `main` or of an open pull
request whose branch lives in the repository itself (head.repo == base.repo),
which only people with write access can push.

Commands:
  ac-ci.py poll            test every new head (what the timer runs)
  ac-ci.py run <sha> [ref] test one commit now
  ac-ci.py verdict <sha>   print the verdict line(s) for a commit (prefix ok)
  ac-ci.py list [n]        the last n verdicts
  ac-ci.py nightly         the heavy tiers on the head of main
  ac-ci.py log <sha>       print the log path of a commit's run

State lives in ~/repos/ac-ci: src/ (the clone), work/ (the worktree under
test), target/ (shared build cache), runs/<sha>/ (logs), verdicts.tsv.
Standard library only.
"""

from __future__ import annotations

import fcntl
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

REPO = "NoahIsCool/auto-camera"
HOME = Path.home()
STATE = HOME / "repos" / "ac-ci"
SRC = STATE / "src"
WORK = STATE / "work"
RUNS = STATE / "runs"
VERDICTS = STATE / "verdicts.tsv"
LOCK = STATE / "lock"
#: BtbN's static ffmpeg 8.1 (GPL, with libavdevice). The johnvansickle 7.0.2
#: build in ~/.local/opt/ffmpeg lacks the device options that
#: ac-sources' inventory test reads; AC_CI_FFMPEG picks another folder.
FFMPEG_DIR = Path(os.environ.get("AC_CI_FFMPEG", HOME / ".local" / "opt" / "ffmpeg-8.1"))
ORT_DIR = STATE / "ort"  # ONNX Runtime GPU build, if installed (nightly tier)

#: Each gate: (name, argv, extra environment, timeout in seconds).
GATES: list[tuple[str, list[str], dict[str, str], int]] = [
    ("fmt", ["cargo", "+1.97.0", "fmt", "--all", "--check"], {}, 300),
    (
        "clippy",
        ["cargo", "+1.97.0", "clippy", "--locked", "--workspace", "--all-targets", "--", "-D", "warnings"],
        {},
        2400,
    ),
    (
        "clippy-onnx",
        ["cargo", "+1.97.0", "clippy", "--locked", "--workspace", "--features", "auto-camera/onnx",
         "--all-targets", "--", "-D", "warnings"],
        {"ORT_SKIP_DOWNLOAD": "1"},
        2400,
    ),
    (
        "clippy-mac",
        ["cargo", "+1.97.0", "clippy", "--locked", "--target", "aarch64-apple-darwin", "--workspace",
         "--features", "auto-camera/coreaudio,ac-sources/coreaudio-hw", "--all-targets", "--", "-D", "warnings"],
        {},
        2400,
    ),
    ("test", ["cargo", "+1.97.0", "test", "--locked", "--workspace", "--no-fail-fast"],
     {"AC_REQUIRE_FFMPEG": "1", "AC_REQUIRE_X11": "1", "AC_XVFB_ROOT": str(HOME / ".local/opt/xvfb/usr")}, 3600),
    ("msrv", ["cargo", "+1.92", "check", "--locked", "--workspace", "--all-targets"], {}, 2400),
    # The documentation, private items too, with warnings denied: on this
    # machine's own build, on the CUDA build and for the Mac.
    ("docs", ["cargo", "+1.97.0", "doc", "--locked", "--workspace", "--no-deps", "--document-private-items"], {"RUSTDOCFLAGS": "-D warnings"}, 1800),
    ("docs-cuda", ["cargo", "+1.97.0", "doc", "--locked", "--workspace", "--no-deps", "--document-private-items", "--features", "auto-camera/cuda"],
     {"RUSTDOCFLAGS": "-D warnings", "ORT_SKIP_DOWNLOAD": "1"}, 1800),
    ("docs-mac", ["cargo", "+1.97.0", "doc", "--locked", "--workspace", "--no-deps", "--document-private-items", "--target", "aarch64-apple-darwin",
      "--features", "auto-camera/coreaudio,ac-sources/coreaudio-hw,ac-sources/capture-hw"], {"RUSTDOCFLAGS": "-D warnings"}, 1800),
    ("module-size", ["python3", "-B", "scripts/module_size.py"], {}, 120),
    ("licence-manifest", ["python3", "-B", "scripts/licence_manifest.py"], {}, 120),
    ("script-tests", ["python3", "-B", "-m", "unittest", "discover", "-s", "scripts", "-p", "test_*.py"], {}, 300),
    ("sidecar-tests", ["sh", "-c", "cd sidecars/sam3-mlx && python3 -B -m unittest"], {}, 600),
    ("ruff", ["sh", "-c", "cd sidecars/sam3-mlx && uvx ruff@0.16.8 check . && uvx ruff@0.16.8 format --check ."], {}, 300),
    ("deny", ["cargo", "+1.92", "deny", "--all-features", "--locked", "check", "advisories", "licenses"], {}, 900),
    ("test-onnx", ["cargo", "+1.97.0", "test", "--locked", "--no-fail-fast", "-p", "ac-vision", "--features", "onnx"], {}, 2400),
    ("release-demo", ["sh", str(STATE / "gates" / "release-demo.sh")], {}, 2400),
]

#: Gates that are known to be sensitive to machine load (HANDOFF.md): a
#: failure is rerun once with fewer test threads, and the verdict says so.
RETRY_GATES = {"test", "test-onnx"}


def sh(args: list[str], cwd: Path | None = None, check: bool = True, **kw) -> subprocess.CompletedProcess:
    """Run a command and return its result (text output captured)."""
    return subprocess.run(args, cwd=cwd, check=check, text=True, capture_output=True, **kw)


def env_for(extra: dict[str, str]) -> dict[str, str]:
    """The environment every gate runs in: low priority, part of the cores."""
    env = dict(os.environ)
    path = [str(FFMPEG_DIR), str(HOME / ".cargo" / "bin"), str(HOME / ".local" / "bin")]
    env["PATH"] = os.pathsep.join(path + [env.get("PATH", "/usr/bin:/bin")])
    env["CARGO_TARGET_DIR"] = str(STATE / "target")
    env["CARGO_BUILD_JOBS"] = env.get("AC_CI_JOBS", "8")
    env["RUST_TEST_THREADS"] = env.get("AC_CI_TEST_THREADS", "8")
    env["CARGO_TERM_COLOR"] = "never"
    env["CARGO_INCREMENTAL"] = "0"
    env.update(extra)
    return env


def fetch() -> str | None:
    """Fetch every branch of the repository (public, no credentials).

    Returns None, or why the repository could not be reached: git's own
    last line, so that a machine off the network says so in one line
    instead of a traceback with no reason in it.
    """
    try:
        if not SRC.exists():
            sh(["git", "clone", "-q", f"https://github.com/{REPO}.git", str(SRC)])
        sh(["git", "fetch", "-q", "--prune", f"https://github.com/{REPO}.git",
            "+refs/heads/*:refs/remotes/origin/*"], cwd=SRC)
    except subprocess.CalledProcessError as err:
        lines = (err.stderr or "").strip().splitlines()
        return lines[-1] if lines else f"git exit {err.returncode}"
    return None


def heads() -> list[tuple[str, str]]:
    """(sha, ref) for main and for each open same-repository pull request."""
    out = [(sh(["git", "rev-parse", "refs/remotes/origin/main"], cwd=SRC).stdout.strip(), "main")]
    req = urllib.request.Request(
        f"https://api.github.com/repos/{REPO}/pulls?state=open&per_page=100",
        headers={"Accept": "application/vnd.github+json", "User-Agent": "ac-ci"},
    )
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            pulls = json.load(resp)
    except Exception as err:  # noqa: BLE001 - the API is best effort
        print(f"pull request list unavailable: {err}", file=sys.stderr)
        pulls = []
    for pr in pulls:
        head, base = pr.get("head") or {}, pr.get("base") or {}
        if (head.get("repo") or {}).get("full_name") != (base.get("repo") or {}).get("full_name"):
            continue  # a fork: never run it here
        sha = head.get("sha", "")
        # Test only what our own fetch saw on the repository's branch.
        have = sh(["git", "rev-parse", "-q", "--verify", f"refs/remotes/origin/{head.get('ref')}"],
                  cwd=SRC, check=False).stdout.strip()
        if sha and have == sha:
            out.append((sha, f"PR {pr['number']} {head.get('ref')}"))
    return out


def done_shas() -> set[str]:
    """Commits that already have a verdict."""
    if not VERDICTS.exists():
        return set()
    return {line.split("\t", 1)[0] for line in VERDICTS.read_text().splitlines() if line}


def checkout(sha: str) -> None:
    """Point the single test worktree at `sha`, clean."""
    if not WORK.exists():
        sh(["git", "worktree", "add", "-q", "--detach", str(WORK), sha], cwd=SRC)
    sh(["git", "checkout", "-q", "--detach", "--force", sha], cwd=WORK)
    sh(["git", "clean", "-qfdx"], cwd=WORK)


#: Exit status with which a nightly tier says it could not judge (the
#: machine was too busy for a real-time run): neither a pass nor a failure.
INCONCLUSIVE = 75


def run_gate(name: str, argv: list[str], extra: dict[str, str], timeout: int, log, codes: list | None = None) -> bool:
    """Run one gate, appending its output to `log`; True when it passed.

    The exit status (None after a timeout) is appended to `codes` if given.
    """
    log.write(f"\n===== {name}: {' '.join(argv)}\n")
    log.flush()
    start = time.monotonic()
    try:
        proc = subprocess.run(argv, cwd=WORK, env=env_for(extra), stdout=log, stderr=subprocess.STDOUT,
                              timeout=timeout, start_new_session=True)
        ok = proc.returncode == 0
        why = f"exit {proc.returncode}"
        code = proc.returncode
    except subprocess.TimeoutExpired:
        ok, why, code = False, f"timeout after {timeout}s", None
    if codes is not None:
        codes.append(code)
    log.write(f"===== {name}: {'PASS' if ok else 'FAIL'} ({why}, {time.monotonic() - start:.0f}s)\n")
    log.flush()
    return ok


def run(sha: str, ref: str) -> str:
    """Run every gate on `sha`; record and return the verdict line."""
    run_dir = RUNS / sha
    run_dir.mkdir(parents=True, exist_ok=True)
    checkout(sha)
    failed, retried = [], []
    started = time.strftime("%Y-%m-%dT%H:%M:%S%z")
    with open(run_dir / "log.txt", "w") as log:
        log.write(f"commit {sha} ({ref}) started {started}\n")
        for name, argv, extra, timeout in GATES:
            ok = run_gate(name, argv, extra, timeout, log)
            if not ok and name in RETRY_GATES:
                retried.append(name)
                ok = run_gate(name + " (retry, 2 threads)", argv, {**extra, "RUST_TEST_THREADS": "2"},
                              timeout, log)
            if not ok:
                failed.append(name)
    verdict = "PASS" if not failed else "FAIL"
    note = ("failed: " + ",".join(failed)) if failed else "all gates"
    if retried:
        note += "; retried: " + ",".join(retried)
    line = "\t".join([sha, time.strftime("%Y-%m-%dT%H:%M:%S%z"), verdict, note, ref, str(run_dir / "log.txt")])
    with open(VERDICTS, "a") as f:
        f.write(line + "\n")
    (run_dir / "verdict.txt").write_text(line + "\n")
    return line


def locked(fn, wait: bool = False):
    """Run `fn` holding the state lock, so a timer tick never overlaps a run.

    Polls skip when the lock is held; the nightly run waits for it.
    """
    STATE.mkdir(parents=True, exist_ok=True)
    with open(LOCK, "w") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | (0 if wait else fcntl.LOCK_NB))
        except BlockingIOError:
            print("another run holds the lock; skipping")
            return
        fn()


def poll() -> None:
    """Test every head that has no verdict yet, main first."""
    if why := fetch():
        sys.exit(f"no fetch, nothing tested: {why}")
    seen = done_shas()
    for sha, ref in heads():
        if sha not in seen:
            print(run(sha, ref))
            seen.add(sha)


def nightly() -> None:
    """The heavy tiers on the head of main (scripts in ~/repos/ac-ci/nightly).

    The tiers need no network, so a night without one still runs them, on
    the head of main as last fetched, and says so.
    """
    if why := fetch():
        print(f"no fetch, so the tiers run on main as last fetched: {why}", file=sys.stderr)
        if not SRC.exists():
            sys.exit("and there is no clone yet")
    sha = sh(["git", "rev-parse", "refs/remotes/origin/main"], cwd=SRC).stdout.strip()
    checkout(sha)
    night = RUNS / "nightly" / time.strftime("%Y-%m-%d")
    night.mkdir(parents=True, exist_ok=True)
    results = []
    for script in sorted((STATE / "nightly").glob("*.sh")):
        with open(night / f"{script.stem}.log", "w") as log:
            codes: list = []
            ok = run_gate(script.stem, ["sh", str(script), str(night)], {}, 4 * 3600, log, codes)
        word = "PASS" if ok else "INCONCLUSIVE" if codes == [INCONCLUSIVE] else "FAIL"
        results.append(f"{script.stem}={word}")
    line = f"{sha}\t{time.strftime('%Y-%m-%dT%H:%M:%S%z')}\t{' '.join(results)}\n"
    with open(RUNS / "nightly.tsv", "a") as f:
        f.write(line)
    print(line, end="")


def verdict(prefix: str) -> int:
    """Print every verdict line for commits starting with `prefix`."""
    lines = [ln for ln in (VERDICTS.read_text().splitlines() if VERDICTS.exists() else [])
             if ln.startswith(prefix)]
    if not lines:
        print(f"no verdict for {prefix} yet")
        return 2
    for ln in lines:
        sha, when, v, note, ref, _ = (ln.split("\t") + [""] * 6)[:6]
        print(f"{sha[:10]} {v} {when} [{ref}] {note}")
    return 0 if lines[-1].split("\t")[2] == "PASS" else 1


def main(argv: list[str]) -> int:
    """Dispatch the command line."""
    cmd = argv[1] if len(argv) > 1 else "poll"
    if cmd == "poll":
        locked(poll)
    elif cmd == "run":
        locked(lambda: (fetch(), print(run(argv[2], argv[3] if len(argv) > 3 else "manual"))), wait=True)
    elif cmd == "nightly":
        locked(nightly, wait=True)
    elif cmd == "verdict":
        return verdict(argv[2])
    elif cmd == "list":
        n = int(argv[2]) if len(argv) > 2 else 10
        for ln in (VERDICTS.read_text().splitlines() if VERDICTS.exists() else [])[-n:]:
            print("\t".join(ln.split("\t")[:5]))
    elif cmd == "log":
        print(RUNS / argv[2] / "log.txt")
    else:
        print(__doc__)
        return 2
    return 0


if __name__ == "__main__":
    shutil.which("git") or sys.exit("git missing")
    sys.exit(main(sys.argv))
