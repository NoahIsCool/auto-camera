"""The soak's verdict, apart from the run itself so that it can be tested
(scripts/test_soak_verdict.py): what a run's samples and summary mean.

Leaks hold whatever else the machine does, so they always fail. Real time
(no frame dropped, no output restart, a summary that is ok) cannot be
judged on a machine with more runnable work than cores: when the load was
above 1.5 per core in a fifth of the samples or more, a breach of it is
INCONCLUSIVE. See soak.py for the reasons.
"""

from __future__ import annotations

#: Exit status of a passed soak.
PASS = 0
#: Exit status of a failed soak.
FAIL = 1
#: Exit status of a soak that leaked nothing but could not be judged for
#: real time (ac-ci.py writes INCONCLUSIVE for it).
INCONCLUSIVE = 75

#: A sample: seconds into the run, resident MB, open files, threads, and
#: the machine's one-minute load.
Row = tuple[float, float, int, int, float]


def leaks(rows: list[Row], seconds: float) -> tuple[list[str], str]:
    """The leak problems in `rows` of a run of `seconds`, and a line that
    says where memory, files and threads went.

    The first tenth of the run is warm-up. The warm level is the highest of
    the first tenth of the samples after it; memory may rise 10 % and 16 MB
    above it, files and threads may differ from theirs by 4.
    """
    warm = [r for r in rows if r[0] >= seconds / 10]
    if len(warm) < 4:
        return ["too few samples"], f"{len(warm)} samples after the warm-up"
    base = warm[: max(1, len(warm) // 10)]
    b_rss = max(r[1] for r in base)
    b_fd = max(r[2] for r in base)
    b_th = max(r[3] for r in base)
    problems = []
    for t, rss, _, _, _ in warm:
        if rss > b_rss * 1.10 + 16:
            problems.append(f"memory {rss} MB at {t}s (warm {b_rss} MB)")
            break
    for t, _, fds, _, _ in warm:
        if abs(fds - b_fd) > 4:
            problems.append(f"files {fds} at {t}s (warm {b_fd})")
            break
    for t, _, _, th, _ in warm:
        if abs(th - b_th) > 4:
            problems.append(f"threads {th} at {t}s (warm {b_th})")
            break
    last = warm[-1]
    return problems, f"warm rss {b_rss} MB -> {last[1]} MB, fds {b_fd} -> {last[2]}, threads {b_th} -> {last[3]}"


def late(summary: dict, code: int) -> list[str]:
    """The real-time problems of a run that printed `summary` (empty when
    it printed none) and exited with `code`."""
    out = []
    output = summary.get("output") or {}
    if summary and not summary.get("ok"):
        out.append(f"not ok: {summary.get('error')}")
    elif code != 0:
        out.append(f"exit {code}")
    if summary and (output.get("frames_dropped", 1) != 0 or output.get("restarts", 1) != 0):
        out.append(f"dropped {output.get('frames_dropped')} restarts {output.get('restarts')}")
    return out


def busy(rows: list[Row], cores: int) -> bool:
    """True when the load was above 1.5 per core in a fifth of `rows` or
    more: too busy a machine to judge real time on."""
    above = sum(1 for r in rows if r[4] > 1.5 * cores)
    return above * 5 >= max(1, len(rows))


def verdict(rows: list[Row], summary: dict, code: int, seconds: float, cores: int,
            unreadable: str | None = None) -> tuple[int, list[str]]:
    """The exit status of a soak and the lines to print for it.

    `unreadable` is why the summary could not be read, if it could not:
    that always fails, as a leak does.
    """
    problems, trend = leaks(rows, seconds)
    if unreadable:
        problems.insert(0, f"no summary: {unreadable}")
    slow = late(summary, code)
    loads = sorted(r[4] for r in rows) or [0.0]
    above = sum(1 for r in rows if r[4] > 1.5 * cores)
    lines = [
        trend,
        f"load: median {loads[len(loads) // 2]:.0f}, highest {loads[-1]:.0f} on {cores} cores; "
        f"{above} of {len(rows)} samples above {1.5 * cores:.0f}",
    ]
    if problems:
        return FAIL, lines + ["FAIL: " + "; ".join(problems + slow)]
    if slow and busy(rows, cores):
        why = "INCONCLUSIVE (no leak; the machine was too busy for real time): "
        return INCONCLUSIVE, lines + [why + "; ".join(slow)]
    if slow:
        return FAIL, lines + ["FAIL: " + "; ".join(slow)]
    return PASS, lines + ["PASS"]
