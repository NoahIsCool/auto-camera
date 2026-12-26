#!/usr/bin/env python3
"""How the ideal crops of a trace move, and how a camera axis follows them.

    follow18.py [--things] [--across] [--all] TRACE [TRACE ...]
    follow18.py --made-up

Reads eval-runner traces (one JSON object a tick). For every subject shot it
takes the centre of the ideal crop ("target") and of the crop the framer
made, tick by tick, and prints, for the traces given together:

P  two ports of the framer's axis run on the same targets, against the
   recorded crops: the plain axis (dead zone, spring, speed cap, walls) and
   the axis that carries its target's speed, as built. The port of the
   build that made the trace should agree with it to many places: exactly
   away from the picture's edges, and to about a thousandth of a crop on
   them (a wall that closes in gives a camera on it the zoom's own speed,
   which a trace does not hold; here it is taken from the crop's widths).
L  what the targets do from one tick to the next: how often a target is
   exactly the one before and how long it then stays, how often it leaps
   (faster than 2 crop sizes a second), how many leaps come in a row, how
   many would be no leap if the time the target stood were counted, and
   how often it steps back and forth.
S  followers run on the same targets: how far the camera is behind a moving
   target, how much of the wanted part the crop shows, how often the camera
   turns back and how far, and what the target did before such a turn.
Y  (--made-up) the same followers on made-up targets that a reading of the
   pace must survive.

The followers differ in how the pace is read. `age`: a leap frame ages the
two averages (True: every leap; "against": only a leap against the way the
slow average reads). `give`: the reading is also held to the target's
travel as a whole, the leaps given back over so many seconds. `clamp`: what
is carried is held to the cap of the frame. `steady`: no pace is read on
the sample that changes the fast average's direction, nor until the next
sample. `wait`: a target that is exactly the one before tells nothing new,
and its time is added to the next step's, for as long as "last" (the time
between the last two changes, when that is 0.25 s at most), "two" (the
longer of the last two such times) or a number of seconds (that or the last
time, whichever is longer); after that it stands. `every`: the camera is
shown the target of every so many ticks only (a source slower than the
program), or after each of a cycle of so many ticks.

Only numbers are read and printed: boxes, crops, ids, prompt names.
"""

import json
import math
import sys
from collections import defaultdict

HALF_LIFE = 0.45
BANDS = {"x": 0.08, "y": 0.05}
BAND = BANDS["x"]
RELEASE = 0.25
CAP = 0.4
SLACK = BAND + 0.07 / 2.0
Y = 2.0 * math.log(2.0) / HALF_LIFE
# The target speed at which today's spring trails by exactly the release line.
SLOW = BAND * RELEASE * Y / 2.0


def set_axis(axis):
    """The dead zone, its slack and the release speed of `axis`."""
    global BAND, SLACK, SLOW
    BAND = BANDS[axis]
    SLACK = BAND + 0.07 / 2.0
    SLOW = BAND * RELEASE * Y / 2.0


BLANK = 0.5 + 0.3 * 0.45  # quality 0.3 as a share shown
H = 7  # ticks either side for a smoothed speed


def load(path, axis="x"):
    """Shot id -> list of segments; a segment is a list of tick tuples, of
    the picture's `axis`: "x" across (positions and sizes in picture
    widths) or "y" down (in picture heights)."""
    at, size = ("x", "w") if axis == "x" else ("y", "h")
    shots = defaultdict(list)
    last_tick = {}
    last_query = {}
    with open(path, encoding="utf-8") as f:
        for line in f:
            d = json.loads(line)
            t = d["pts_ns"] / 1e9
            subj = {}
            for s in d.get("sources", []):
                for x in s.get("subjects", []):
                    subj[(s["id"], x["id"])] = x
            for sh in d.get("shots", []):
                if sh.get("subject") is None:
                    continue
                sid = sh["id"]
                x = subj.get((sh["source"], sh["subject"]))
                if x is not None:
                    last_query[sid] = x["query"]
                tg, cr = sh.get("target"), sh["crop"]
                box = x["bbox"] if x is not None else None
                rec = (
                    t,
                    None if tg is None else tg[at] + tg[size] / 2.0,
                    None if tg is None else tg[size],
                    cr[at] + cr[size] / 2.0,
                    cr[size],
                    None if box is None else box[at],
                    None if box is None else box[at] + box[size],
                    sh.get("quality", 0.0),
                    cr["w"],
                )
                if last_tick.get(sid) != d["tick"] - 1:
                    shots[sid].append([])
                shots[sid][-1].append(rec)
                last_tick[sid] = d["tick"]
    return shots, last_query


def spring(x, v, goal, dt, vmax):
    """The closed form of crates/ac-framing/src/spring.rs."""
    j0 = x - goal
    j1 = v + j0 * Y
    decay = math.exp(-Y * dt)
    nx = goal + decay * (j0 + j1 * dt)
    nv = decay * (v - j1 * Y * dt)
    step = nx - x
    if abs(step) > vmax * dt:
        return x + math.copysign(vmax * dt, step), math.copysign(vmax, step)
    return nx, nv


class Estimate:
    """The target's speed: the smaller of a slow and a fast average.

    `gate`: a step faster than this many crop widths a second is a jump; it
    is left out (`clamp` False) or counted as the gate's speed (`clamp`).
    """

    def __init__(self, slow, fast, gate=None, clamp=False):
        self.ts, self.tf, self.gate, self.clamp = slow, fast, gate, clamp
        self.reset()

    def reset(self):
        self.prev = None
        self.slow = 0.0
        self.fast = 0.0

    def update(self, target, t, dt, width):
        if self.prev is not None and dt > 0.0:
            raw = (target - self.prev) / dt
            if self.gate is not None and abs(raw) > self.gate * width:
                raw = math.copysign(self.gate * width, raw) if self.clamp else None
            if raw is not None:
                self.slow += (raw - self.slow) * (1.0 - math.exp(-dt / self.ts))
                if self.tf is None:
                    self.fast = self.slow
                else:
                    self.fast += (raw - self.fast) * (1.0 - math.exp(-dt / self.tf))
        self.prev = target

    def speed(self):
        if self.slow * self.fast <= 0.0:
            return 0.0
        return math.copysign(min(abs(self.slow), abs(self.fast)), self.slow)


class Median:
    """The target's speed: the median slope between every two of the
    positions of the last `window` seconds (Theil and Sen's line)."""

    def __init__(self, window):
        self.window = window
        self.reset()

    def reset(self):
        self.points = []

    def update(self, target, t, dt, width):
        self.points.append((t, target))
        while self.points and t - self.points[0][0] > self.window + 1e-9:
            self.points.pop(0)

    def speed(self):
        pts = self.points
        if len(pts) < 4 or pts[-1][0] - pts[0][0] < 0.5 * self.window:
            return 0.0
        slopes = sorted(
            (pts[j][1] - pts[i][1]) / (pts[j][0] - pts[i][0])
            for i in range(len(pts))
            for j in range(i + 1, len(pts))
            if pts[j][0] > pts[i][0]
        )
        n = len(slopes)
        return slopes[n // 2] if n % 2 else 0.5 * (slopes[n // 2 - 1] + slopes[n // 2])


def follow(seg, est, cap, wall=True, floor=0.0, turn=None, gain=1.0, hold=0.0, slew=None):
    """The camera centre of every tick; `est` None is today's axis.

    `wall`: the carried speed toward an edge of the picture is at most what
    the spring can brake in the room left. `floor`: no speed under it (crop
    widths a second) is carried. `turn`: a camera that comes to a stop past
    a standing target, within that share of the dead zone, rests there.
    `gain`: the share of the target's speed that is carried. `hold`: an axis
    that came to rest stays for at least so many seconds. `slew`: the carried
    speed changes by at most so many crop widths a second each second.
    """
    x, v, goal, moving = seg[0][3], 0.0, seg[0][3], False
    out = [(x, 0.0, False)]
    rested, carried = float("inf"), 0.0
    if est is not None:
        est.reset()
    for k in range(1, len(seg)):
        t, tc, _tw, _cc, wnew = seg[k][:5]
        dt = t - seg[k - 1][0]
        wprev = seg[k - 1][4]
        band, vmax = BAND * wprev, CAP * wprev
        u, raw_u = 0.0, 0.0
        if not moving:
            rested += dt
        if tc is not None:
            if est is not None:
                est.update(tc, t, dt, wprev)
                raw_u = est.speed()
            if not moving and abs(tc - x) > band and rested >= hold:
                moving = True
            if moving:
                goal = tc
                u = gain * max(-cap * wprev, min(cap * wprev, raw_u))
        elif est is not None:
            est.reset()
        half = min(wnew / 2.0, 0.5)
        if abs(u) < floor * wprev:
            u = 0.0
        if wall:
            u = max(-Y * max(x - half, 0.0), min(Y * max(1.0 - half - x, 0.0), u))
        if slew is not None:
            u = max(carried - slew * wprev * dt, min(carried + slew * wprev * dt, u))
        carried = u
        before = v
        if dt > 0.0:
            if moving and u != 0.0:
                # The spring in the target's frame, uncapped; then the camera's
                # own speed is held to the cap plus the speed it carries, which
                # can only slow it.
                nx, nv = spring(x, v - u, goal - u * dt, dt, float("inf"))
                nx, nv = nx + u * dt, nv + u
                lim = vmax + abs(u)
                if abs(nx - x) > lim * dt:
                    nx, nv = x + math.copysign(lim * dt, nx - x), math.copysign(lim, nx - x)
                x, v = nx, nv
            else:
                x, v = spring(x, v, goal, dt, vmax)
        closing = half * (math.log(wnew) - math.log(wprev)) / dt if dt > 0.0 else 0.0
        if x < half:
            x, v = half, max(v, closing)
        elif x > 1.0 - half:
            x, v = 1.0 - half, min(v, -closing)
        reach = min(max(goal, half), 1.0 - half)
        was = moving
        if moving and abs(reach - x) < band * RELEASE:
            if est is None or abs(raw_u) < SLOW * wprev:
                moving = False
        if moving and turn is not None and before * v <= 0.0 and before != 0.0:
            if abs(raw_u) < SLOW * wprev and abs(reach - x) <= turn * band:
                goal, moving = x, False
        if was and not moving:
            rested = 0.0
        out.append((x, v, moving))
    return out


MAX_WAIT = 0.25  # no source slower than this is waited for


def built(seg, most=1.0, every=1, age=False, give=None, clamp=False, steady=False, wait=None):
    """The camera centre of every tick as crates/ac-framing/src/axis.rs makes
    it: the pace read off the targets (the smaller of two averages that
    agree, a frame's step faster than 2 crop widths a second left out),
    carried while the axis moves, at most `most` crop widths a second and
    changing by at most 4 a second each second; the release that waits for
    a slow pace; the approach to a wall slowed by 2 a second each second;
    the goal of a subject that is not seen going on at the pace still told
    and staying with a camera that reaches it. `most` 0 is the plain axis.
    The other arguments are the changes tried (see the top of the file).
    """
    x, v, goal, moving = seg[0][3], 0.0, seg[0][3], False
    half0 = min(seg[0][4] / 2.0, 0.5)
    last, slow, fast, carried, walls = None, 0.0, 0.0, 0.0, (half0, 1.0 - half0)
    undone, fast_was = 0.0, 0.0
    idle, standing, period, turned = 0.0, False, (0.0, 0.0), False
    out = [(x, 0.0, False)]
    carry = most > 0.0
    shown_target = seg[0][1]
    pattern = every if isinstance(every, tuple) else (every,)
    due, turn_of = pattern[0], 0
    for k in range(1, len(seg)):
        t = seg[k][0]
        due -= 1
        if due == 0:
            shown_target = seg[k][1]
            turn_of += 1
            due = pattern[turn_of % len(pattern)]
        tc = shown_target
        dt = t - seg[k - 1][0]
        size_prev, size_new, wprev = seg[k - 1][4], seg[k][4], seg[k - 1][8]
        band, vmax = BAND * size_prev, CAP * wprev
        reading, wanted = 0.0, 0.0
        if tc is not None:
            if carry:
                fast_was = fast
                if last is None:
                    last, idle, standing, period = tc, 0.0, False, (0.0, 0.0)
                elif dt > 0.0:
                    idle += dt
                    step, span = None, dt
                    if wait is None:
                        step, last = tc - last, tc
                    elif tc != last:
                        step, span = tc - last, dt if standing else idle
                        period = (period[1], idle if idle <= MAX_WAIT + 1e-9 else 0.0)
                        last, idle, standing = tc, 0.0, False
                    elif standing:
                        step = 0.0
                    else:
                        if wait == "last":
                            allowed = period[1]
                        elif wait == "two":
                            allowed = max(period)
                        else:
                            allowed = max(wait, period[1])
                        if idle > allowed - dt / 2.0:
                            step, span, standing = 0.0, idle, True
                    if step is not None:
                        sample = step / span
                        if give is not None:
                            undone *= math.exp(-span / give)
                        if abs(sample) <= 2.0 * wprev:
                            slow += (sample - slow) * (1.0 - math.exp(-span / 0.35))
                            fast += (sample - fast) * (1.0 - math.exp(-span / 0.12))
                        else:
                            if age is True or (age == "against" and sample * slow < 0.0):
                                slow *= math.exp(-span / 0.35)
                                fast *= math.exp(-span / 0.35)
                            if give is not None:
                                undone += step
                        turned = fast * fast_was <= 0.0
                if slow * fast > 0.0:
                    reading = math.copysign(min(abs(slow), abs(fast)), slow)
                    if give is not None:
                        whole = slow + undone / give
                        if whole * slow > 0.0:
                            reading = math.copysign(min(abs(reading), abs(whole)), slow)
                        else:
                            reading = 0.0
                    if steady and turned:
                        reading = 0.0
            if not moving and abs(tc - x) > band:
                moving = True
            if moving:
                goal = tc
                if carry:
                    wanted = max(-most * wprev, min(most * wprev, reading))
        else:
            last, slow, fast, undone, fast_was = None, 0.0, 0.0, 0.0, 0.0
            idle, standing, period, turned = 0.0, False, (0.0, 0.0), False
        if carry:
            change = 4.0 * wprev * max(dt, 0.0)
            carried = min(max(wanted, carried - change), carried + change)
            if clamp:
                carried = max(-most * wprev, min(most * wprev, carried))
        else:
            carried = 0.0
        start = x
        before = x - goal
        unseen = carry and tc is None
        if unseen and dt > 0.0:
            goal += carried * dt
        if dt > 0.0:
            j0 = x - (goal - carried * dt)
            j1 = (v - carried) + j0 * Y
            decay = math.exp(-Y * dt)
            nx = goal + decay * (j0 + j1 * dt)
            nv = carried + decay * ((v - carried) - j1 * Y * dt)
            lim = vmax + abs(carried)
            if abs(nx - x) > lim * dt:
                nx, nv = x + math.copysign(lim * dt, nx - x), math.copysign(lim, nx - x)
            x, v = nx, nv
        half = min(size_new / 2.0, 0.5)
        lo, hi = half, 1.0 - half
        closing = half * (math.log(size_new) - math.log(size_prev)) / dt if dt > 0.0 else 0.0
        if carry and dt > 0.0:
            was = walls
            brake = 2.0 * wprev
            toward, wall_was, wall = (1.0, was[1], hi) if x > start else (-1.0, was[0], lo)
            room = toward * (wall_was - start)
            if room > 0.0:
                time = math.sqrt(2.0 * room / brake)
                if dt < time:
                    left = time - dt
                    nearest = wall - toward * brake * left * left / 2.0
                    if toward * (x - nearest) > 0.0:
                        if toward * (nearest - start) <= 0.0:
                            x, v = start, 0.0
                        else:
                            x = nearest
                            v = toward * max(brake * left + toward * (wall - wall_was) / dt, 0.0)
        if x < lo:
            x, v = lo, max(v, closing)
        elif x > hi:
            x, v = hi, min(v, -closing)
        walls = (lo, hi)
        if unseen and before * (x - goal) <= 0.0:
            goal = x
        reach = min(max(goal, lo), hi)
        walking = carry and abs(reading) >= band * RELEASE * Y / 2.0
        if moving and not walking and abs(reach - x) < band * RELEASE:
            moving = False
        out.append((x, v, moving))
    return out


def smooth_speed(seg, k):
    """Target speed around tick k in crop widths a second, or None."""
    a, b = k - H, k + H
    if a < 0 or b >= len(seg):
        return None
    for i in range(a, b + 1):
        if seg[i][1] is None:
            return None
        if i > a and abs(seg[i][1] - seg[i - 1][1]) > 0.05 * seg[i][4]:
            return None
    return (seg[b][1] - seg[a][1]) / (seg[b][0] - seg[a][0]) / seg[k][4]


def shown(seg, k, cam):
    """Share of the wanted part (x only) the crop at `cam` shows, as the
    engine counts it, or None without a box or a target."""
    _t, tc, tw, _cc, cw, b0, b1 = seg[k][:7]
    if tc is None or b0 is None:
        return None
    t0, t1 = tc - tw / 2.0, tc + tw / 2.0
    c0, c1 = cam - cw / 2.0, cam + cw / 2.0
    if t0 >= c0 - SLACK * cw and t1 <= c1 + SLACK * cw:
        return 1.0
    w0, w1 = max(b0, t0), min(b1, t1)
    if w1 <= w0:
        return 1.0
    return max(0.0, min(w1, c1) - max(w0, c0)) / (w1 - w0)


def pct(values, q):
    if not values:
        return float("nan")
    s = sorted(values)
    return s[min(len(s) - 1, int(q * len(s)))]


def before_turn(seg, k):
    """What the target did in the second before tick k: "jolt" (a step of
    0.05 crop sizes or more in a tick), "walk" (0.1 a second or faster over
    the half second that ended half a second ago), "unseen" (no target for
    some of it) or "other"."""
    a = max(k - 30, 1)
    if any(seg[i][1] is None or seg[i - 1][1] is None for i in range(a, k + 1)):
        return "unseen"
    w = seg[k][4]
    if any(abs(seg[i][1] - seg[i - 1][1]) >= 0.05 * w for i in range(a, k + 1)):
        return "jolt"
    m = max(k - 15, a)
    if seg[m][0] > seg[a][0] and abs(seg[m][1] - seg[a][1]) / (seg[m][0] - seg[a][0]) / w >= 0.1:
        return "walk"
    return "other"


def measure(segs, run):
    """One follower over `segs`: the numbers of a line of table S. `run`
    makes the camera of a stretch."""
    behind, off, blank, seen, rest, n, turns, acc, top = [], [], 0, 0, 0, 0, 0, [], 0.0
    hunts, standing, far, why = 0, [], [], defaultdict(int)
    seconds = 0.0
    for seg in segs:
        cam = run(seg)
        sign = 0
        hunting, turned_at, kind = False, 0.0, "other"
        for k in range(1, len(seg)):
            x, v, moving = cam[k]
            w = seg[k][4]
            dt = seg[k][0] - seg[k - 1][0]
            seconds += dt
            n += 1
            rest += not moving
            vc = v / w
            top = max(top, abs(vc))
            if dt > 0.0:
                acc.append(abs(v - cam[k - 1][1]) / dt / w)
            sv = smooth_speed(seg, k)
            if abs(vc) > 0.02:
                s = 1 if vc > 0 else -1
                if sign != 0 and s != sign:
                    if hunting:
                        d = abs(x - turned_at) / w
                        far.append(d)
                        why[kind] += d >= 0.02
                    turns += 1
                    # Not the target's turn: it stands, or still goes the old way.
                    hunting = sv is not None and sv * s < 0.05
                    hunts += hunting
                    turned_at, kind = x, before_turn(seg, k)
                sign = s
            elif hunting and abs(vc) < 0.005:
                d = abs(x - turned_at) / w
                far.append(d)
                why[kind] += d >= 0.02
                hunting = False
            if seg[k][1] is None:
                continue
            o = (seg[k][1] - x) / w
            off.append(abs(o))
            if sv is not None and abs(sv) >= 0.1:
                behind.append(o if sv > 0 else -o)
            if sv is not None and abs(sv) < 0.03:
                standing.append(abs(o))
            sh = shown(seg, k, x)
            if sh is not None:
                seen += 1
                blank += sh < BLANK
    minutes = seconds / 60.0 or 1e-9
    mean = sum(behind) / len(behind) if behind else float("nan")
    big = sum(f >= 0.02 for f in far)
    reasons = " ".join(f"{name} {why[name]}" for name in ("jolt", "walk", "unseen", "other"))
    return (
        f"behind {mean:+.3f} p95 {pct(behind, 0.95):+.3f} | off p99 {pct(off, 0.99):.3f} standing p99 {pct(standing, 0.99):.3f} | "
        f"blank {100.0 * blank / max(seen, 1):.2f} % | rest {100.0 * rest / max(n, 1):.0f} % | turns {turns / minutes:.2f} a min, "
        f"not the target's {hunts / minutes:.2f}, of those 0.02 or further {big} in all ({reasons}) | "
        f"accel p99.9 {pct(acc, 0.999):.1f} top {top:.2f}"
    )


def leaps(segs):
    """Table L of `segs`: what the targets do from one tick to the next."""
    n = same = leap = late = swing = swings3 = 0
    seconds = 0.0
    stays, rows, gaps = defaultdict(int), defaultdict(int), defaultdict(int)
    for seg in segs:
        stay = row = swung = 0
        idle, step_was = 0.0, 0.0
        for k in range(1, len(seg)):
            now, was = seg[k][1], seg[k - 1][1]
            dt = seg[k][0] - seg[k - 1][0]
            if now is None or was is None or dt <= 0.0:
                if row:
                    rows[min(row, 6)] += 1
                stay = row = swung = 0
                idle, step_was = 0.0, 0.0
                continue
            n += 1
            seconds += dt
            w = seg[k - 1][8]
            if now == was:
                same += 1
                stay += 1
                idle += dt
                if row:
                    rows[min(row, 6)] += 1
                row = 0
                continue
            gaps[min(stay + 1, 5)] += 1
            step = now - was
            if abs(step) / dt > 2.0 * w:
                leap += 1
                row += 1
                late += stay > 0 and idle <= MAX_WAIT and abs(step) / (idle + dt) <= 2.0 * w
            else:
                if row:
                    rows[min(row, 6)] += 1
                row = 0
            if step * step_was < 0.0 and min(abs(step), abs(step_was)) >= 0.02 * seg[k][4]:
                swing += 1
                swung += 1
                swings3 += swung == 3
            else:
                swung = 0
            stay, idle, step_was = 0, 0.0, step
        if row:
            rows[min(row, 6)] += 1
    minutes = seconds / 60.0 or 1e-9
    changes = sum(gaps.values()) or 1
    return (
        f"{n} ticks, {minutes:.1f} min | the same as the tick before {100.0 * same / max(n, 1):.1f} % | a change comes after 1 tick "
        f"{100.0 * gaps[1] / changes:.1f} %, 2: {100.0 * gaps[2] / changes:.1f} %, 3: {100.0 * gaps[3] / changes:.1f} %, 4: {100.0 * gaps[4] / changes:.1f} %, "
        f"5 or more: {100.0 * gaps[5] / changes:.2f} % | leaps {leap / minutes:.1f} a min ({100.0 * leap / max(n, 1):.2f} % of ticks), "
        f"no leap over the time stood {late / minutes:.1f} a min | leaps in a row: 1: {rows[1]}, 2: {rows[2]}, 3: {rows[3]}, 4: {rows[4]}, 5: {rows[5]}, "
        f"6 or more: {rows[6]} | steps of 0.02 or more back and forth {swing / minutes:.1f} a min, three in a row {swings3}"
    )


CURE = dict(age="against", give=1.0, steady=True, clamp=True)
HALF = dict(age="against", give=0.5, steady=True, clamp=True)
LEGEND = """   plain: the camera before following. built: the camera as built.
   age: every leap ages the reading. against: a leap against the reading ages it.
   A: against, the leaps given back over 1 s, no pace from a fast average that
   has just turned, what is carried held to the frame's cap. A.5: over 0.5 s.
   B: A, and a target that stays is waited for as long as the last time
   between two changes. C: for that or 0.05 s. D: for the longer of the last
   two such times. D.5: D with 0.5 s.
   /2, /3: the camera is shown a new target every 2 or 3 ticks only;
   /1,2,1,1,2,2 and /2,3: after so many ticks, in a cycle."""
UNEVEN = (1, 2, 1, 1, 2, 2)
FOLLOWERS = [
    ("plain", lambda seg: built(seg, 0.0)),
    ("built", built),
    ("age", lambda seg: built(seg, age=True)),
    ("against", lambda seg: built(seg, age="against")),
    ("A", lambda seg: built(seg, **CURE)),
    ("A.5", lambda seg: built(seg, **HALF)),
    ("B", lambda seg: built(seg, wait="last", **CURE)),
    ("C", lambda seg: built(seg, wait=0.05, **CURE)),
    ("D", lambda seg: built(seg, wait="two", **CURE)),
    ("D.5", lambda seg: built(seg, wait="two", **HALF)),
    ("built /2", lambda seg: built(seg, every=2)),
    ("D /2", lambda seg: built(seg, every=2, wait="two", **CURE)),
    ("built /3", lambda seg: built(seg, every=3)),
    ("D /3", lambda seg: built(seg, every=3, wait="two", **CURE)),
    ("built /1,2,1,1,2,2", lambda seg: built(seg, every=UNEVEN)),
    ("B /1,2,1,1,2,2", lambda seg: built(seg, every=UNEVEN, wait="last", **CURE)),
    ("C /1,2,1,1,2,2", lambda seg: built(seg, every=UNEVEN, wait=0.05, **CURE)),
    ("D /1,2,1,1,2,2", lambda seg: built(seg, every=UNEVEN, wait="two", **CURE)),
    ("built /2,3", lambda seg: built(seg, every=(2, 3))),
    ("D /2,3", lambda seg: built(seg, every=(2, 3), wait="two", **CURE)),
]
# The followers run on footage unless --all is given.
ON_FOOTAGE = ("plain", "built", "against", "A", "A.5", "D", "D.5", "built /2", "D /2", "built /3", "D /3", "built /1,2,1,1,2,2", "D /1,2,1,1,2,2", "built /2,3", "D /2,3")
# The followers run on the shots of things.
ON_THINGS = ("plain", "built", "D", "D.5", "built /3", "D /3")
# Tried on the made-up targets and dropped: the leaps given back without
# ageing (a box that creeps and leaps back has the camera turn 13 times in
# 4 s), given back over 2 s (too slow), and the spring's own travel capped
# either side of the pace (a pace that is wrong then pushes the camera
# along: 1.5 crop widths off its subject behind a flicker, where the cap on
# the speed's size lets the spring hold against it).
THINGS = ("guitar", "microphone", "monitor", "amplifier", "drum", "keyboard", "piano", "lectern", "screen")


def made(steps, start=0.15, width=0.2, hz=30.0):
    """A stretch in a trace's form from `steps`, each (seconds, what the
    target does): a number is a pace in crop widths a second; ("leap",
    d) moves it d crop widths in one frame; ("flicker", d) has it leap d
    crop widths back and forth every frame; ("saw", d, n) creeps d crop
    widths over n frames and leaps back in one; ("ramp", a, b) is a pace
    that goes evenly from a to b."""
    seg, t, x = [], 0.0, start
    def put():
        seg.append((t, x, width, start, width, x - 0.3 * width, x + 0.3 * width, 1.0, width))
    put()
    for seconds, what in steps:
        n = round(seconds * hz)
        for k in range(n):
            t += 1.0 / hz
            if isinstance(what, tuple) and what[0] == "leap":
                x += what[1] * width if k == 0 else 0.0
            elif isinstance(what, tuple) and what[0] == "flicker":
                x += what[1] * width * (1.0 if k % 2 == 0 else -1.0)
            elif isinstance(what, tuple) and what[0] == "saw":
                d, frames = what[1], what[2]
                x += -d * width if k % (frames + 1) == frames else d * width / frames
            elif isinstance(what, tuple) and what[0] == "ramp":
                x += (what[1] + (what[2] - what[1]) * (k + 1) / n) * width / hz
            else:
                x += what * width / hz
            put()
    return seg


def told(seg, cam, since, until=None):
    """Of the ticks from `since` seconds on: the camera's mean and largest
    distance ahead of its target, its slowest and fastest speed, the
    share of ticks it moves and how often it turns round, all in crop
    widths and seconds."""
    w = seg[0][4]
    ks = [k for k in range(1, len(seg)) if seg[k][0] >= since and (until is None or seg[k][0] < until)]
    off = [(cam[k][0] - seg[k][1]) / w for k in ks]
    speed = [cam[k][1] / w for k in ks]
    turns, sign = 0, 0
    for v in speed:
        if abs(v) > 0.02:
            now = 1 if v > 0 else -1
            turns += sign != 0 and now != sign
            sign = now
    return (
        f"ahead mean {sum(off) / len(off):+.3f} most {max(off, key=abs):+.3f} | speed {min(speed):+.2f} to {max(speed):+.2f} | "
        f"moving {100.0 * sum(cam[k][2] for k in ks) / len(ks):.0f} % | turns {turns}"
    )


CASES = [
    ("a walk at 0.5 for 1.5 s, then the box flickers 0.1 every frame for 4 s; told from 1 s into the flicker", [(1.5, 0.5), (4.0, ("flicker", 0.1))], 2.5),
    ("a walk at 1.0 for 1.5 s, then the same flicker; from 1 s into it", [(1.5, 1.0), (4.0, ("flicker", 0.1))], 2.5),
    ("a walk at 0.5 for 1.5 s, then the box flickers 0.05 every frame (no leap: 1.5 a second) for 4 s; from 1 s into it", [(1.5, 0.5), (4.0, ("flicker", 0.05))], 2.5),
    ("standing, the box creeps 0.1 over six frames and leaps back in one, 6 s; from 2 s", [(6.0, ("saw", 0.1, 6))], 2.0),
    ("standing, the box creeps 0.15 in 2 s and is re-seated, 12 s; from 4 s", [(12.0, ("saw", 0.15, 60))], 4.0),
    ("standing, the box creeps 0.10 in 2 s and is re-seated, 12 s; from 4 s", [(12.0, ("saw", 0.10, 60))], 4.0),
    ("a walk at 0.5, re-seated 0.1 backward after 3 s; from then", [(3.0, 0.5), (1.0 / 30.0, ("leap", -0.1)), (3.0, 0.5)], 3.0),
    ("a walk at 0.5, re-seated 0.1 forward after 3 s; from then", [(3.0, 0.5), (1.0 / 30.0, ("leap", 0.1)), (3.0, 0.5)], 3.0),
    ("a walk at 0.3, re-seated 0.3 backward after 3 s; from then", [(3.0, 0.3), (1.0 / 30.0, ("leap", -0.3)), (3.0, 0.3)], 3.0),
    ("a walk at 0.3 for 12 s, re-seated 0.1 backward every 2 s; from 4 s", [(2.0, 0.3), (1.0 / 30.0, ("leap", -0.1))] * 6, 4.0),
    ("standing 2 s, re-seated 0.1 backward, standing 0.5 s, then a walk at 0.3 for 3 s; from the walk's start", [(2.0, 0.0), (1.0 / 30.0, ("leap", -0.1)), (0.5, 0.0), (3.0, 0.3)], 2.5),
    ("standing 2.5 s, then a walk at 0.3 for 3 s (nothing re-seated); from the walk's start", [(2.5, 0.0), (1.0 / 30.0, 0.0), (3.0, 0.3)], 2.5),
    ("a pace that quickens from 0.5 to 2.5 in 2 s and stays there 1 s; the last second", [(1.0, 0.5), (2.0, ("ramp", 0.5, 2.5)), (1.0, 2.5)], 3.0),
    ("a walk at 0.8 for 4 s; from 1 s", [(4.0, 0.8)], 1.0),
    ("a walk at 1.2 for 4 s; from 1 s", [(4.0, 1.2)], 1.0),
    ("a walk at 0.6 for 2 s, then a stop; from the stop", [(2.0, 0.6), (3.0, 0.0)], 2.0),
    ("a walk at 0.3 for 2 s, a pause of 0.2 s, on at 0.3 for 2 s; from the pause", [(2.0, 0.3), (0.2, 0.0), (2.0, 0.3)], 2.0),
]


def made_up():
    """Table Y: the followers on made-up targets."""
    set_axis("x")
    print(LEGEND)
    print("Y  made-up targets (crop widths, seconds; the camera's place against its target's):")
    for name, steps, since in CASES:
        seg = made(steps)
        print(f"   {name}:")
        for label, run in FOLLOWERS:
            print(f"      {label}: {told(seg, run(seg), since)}")


def main(paths, kinds, axes, every):
    if not paths:
        made_up()
        return
    print(f"=== {len(paths)} traces: " + " ".join(p.rsplit("/", 1)[-1] for p in paths))
    print(LEGEND)
    for axis, word in axes:
        set_axis(axis)
        groups = {"people": [], "things": []}
        names = {"people": set(), "things": set()}
        diffs = {"plain": [], "built": [], "ports": []}
        same, ticks = {"people": 0, "things": 0}, {"people": 0, "things": 0}
        for path in paths:
            shots, query = load(path, axis)
            for sid, segs in shots.items():
                prompt = query.get(sid, "?")
                kind = "things" if any(word in prompt for word in THINGS) else "people"
                names[kind].add(prompt)
                for seg in segs:
                    if len(seg) < 2 * H + 2:
                        continue
                    groups[kind].append(seg)
                    old, plain, new = follow(seg, None, 0.0), built(seg, 0.0), built(seg)
                    for k in range(len(seg)):
                        diffs["plain"].append(abs(plain[k][0] - seg[k][3]) / seg[k][4])
                        diffs["built"].append(abs(new[k][0] - seg[k][3]) / seg[k][4])
                        diffs["ports"].append(abs(plain[k][0] - old[k][0]) / seg[k][4])
                        if k and seg[k][1] is not None and seg[k - 1][1] is not None:
                            ticks[kind] += 1
                            same[kind] += seg[k][1] == seg[k - 1][1]
        for name, label in (("plain", "the plain port"), ("built", "the port of the camera as built")):
            d = diffs[name]
            print(f"P  {word}: {label} against the recorded crops, in crop sizes: median {pct(d, 0.5):.2e} p99 {pct(d, 0.99):.2e} p99.9 {pct(d, 0.999):.2e} worst {max(d) if d else 0.0:.2e} over {len(d)} ticks")
        print(f"P  {word}: this script's two plain ports against each other: worst {max(diffs['ports']) if diffs['ports'] else 0.0:.2e}")
        for kind in kinds:
            if groups[kind]:
                print(f"L  {kind} {word}: {leaps(groups[kind])}")
        print(f"S  {word}: followers on the recorded targets (crop sizes, seconds):")
        for kind in kinds:
            if not groups[kind]:
                continue
            print(f"   {kind} {word}: {' '.join(sorted(names[kind]))} ({len(groups[kind])} stretches):")
            wanted = ON_THINGS if kind == "things" else ON_FOOTAGE
            for name, run in FOLLOWERS:
                if every or name in wanted:
                    print(f"      {name}: {measure(groups[kind], run)}")


if __name__ == "__main__":
    args = sys.argv[1:]
    if not args:
        sys.exit(__doc__)
    kinds = ("people", "things") if "--things" in args else ("people",)
    axes = (("x", "across"),) if "--across" in args else (("x", "across"), ("y", "down"))
    main([a for a in args if not a.startswith("--")], kinds, axes, "--all" in args)
