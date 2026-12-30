#!/usr/bin/env python3
"""Runs a command on a timer that keeps time coarsely.

A sleep ends when the machine's timer next looks. At a desk that is within
a fraction of a millisecond of the time asked for. A virtual machine may
look far less often, and a test that needs a thread awake again within a
few milliseconds then fails there and nowhere else: the first failure of
this repository's tests on GitHub's macOS runners was one such, and it
could not be had back on any machine at hand.

This gives a command, and everything the command starts, such a timer.
Every sleep, every timed wait on a lock or a channel and every poll with a
timeout may end up to MS milliseconds after its time, and on a quiet
machine ends that late (measured: with 17, a sleep of 2 ms takes 19). The
timer is the kernel's timer slack of the calling thread
(`prctl(PR_SET_TIMERSLACK)`): the threads and processes a thread creates
take it over, and it survives `exec`, so this sets its own and then
becomes the command. Linux only; no other kernel has the setting.

With 17 the test named above fails as it did on the runners (it has since
been changed), so a timing failure seen only there can be looked for here
first, and the whole suite can be held against a coarse timer before it
meets one.

Usage: `python3 scripts/coarse_timer.py MS COMMAND [ARG...]`, as in
`python3 scripts/coarse_timer.py 17 cargo test --workspace`. MS is a whole
number from 1 to 4000. Ends with the command's status; with 2 on bad usage
or where the timer cannot be set, and with 127 when the command cannot be
run.
"""

import ctypes
import os
import sys

PR_SET_TIMERSLACK = 29
PR_GET_TIMERSLACK = 30
NS_PER_MS = 1_000_000

# The slack is an unsigned long of nanoseconds, which holds 4,294 ms where
# it has 32 bits.
MAX_MS = 4000


def prctl(option, value=0):
    """Calls `prctl(option, value)` and returns its result. Raises OSError
    where it fails."""
    libc = ctypes.CDLL(None, use_errno=True)
    libc.prctl.restype = ctypes.c_long
    libc.prctl.argtypes = [ctypes.c_int] + [ctypes.c_ulong] * 4
    result = libc.prctl(option, value, 0, 0, 0)
    if result < 0:
        errno = ctypes.get_errno()
        raise OSError(errno, os.strerror(errno))
    return result


def slack_ns():
    """The calling thread's timer slack, in nanoseconds."""
    return prctl(PR_GET_TIMERSLACK)


def set_slack_ms(ms):
    """Sets the calling thread's timer slack to `ms` milliseconds; 0 sets
    it back to what the thread began with."""
    prctl(PR_SET_TIMERSLACK, ms * NS_PER_MS)


def parse_ms(text):
    """The whole number of milliseconds `text` names, or None when it names
    none from 1 to `MAX_MS`."""
    try:
        ms = int(text)
    except ValueError:
        return None
    return ms if 1 <= ms <= MAX_MS else None


def main(argv=None):
    """Runs the command line. Returns a status only when it could not
    become the command."""
    args = sys.argv[1:] if argv is None else argv
    if len(args) < 2:
        print("usage: coarse_timer.py MS COMMAND [ARG...]", file=sys.stderr)
        return 2
    ms = parse_ms(args[0])
    if ms is None:
        print(
            f"coarse_timer: MS must be a whole number from 1 to {MAX_MS}: {args[0]}",
            file=sys.stderr,
        )
        return 2
    if not sys.platform.startswith("linux"):
        print("coarse_timer: only Linux has a timer slack to set", file=sys.stderr)
        return 2
    try:
        set_slack_ms(ms)
        got = slack_ns()
    except OSError as error:
        print(f"coarse_timer: the timer slack cannot be set: {error.strerror}", file=sys.stderr)
        return 2
    if got != ms * NS_PER_MS:
        set_slack_ms(0)
        print(f"coarse_timer: the kernel kept a timer slack of {got} ns", file=sys.stderr)
        return 2
    try:
        os.execvp(args[1], args[1:])
    except OSError as error:
        # Still this process: give it back the timer it had.
        set_slack_ms(0)
        print(f"coarse_timer: {args[1]}: {error.strerror}", file=sys.stderr)
        return 127


if __name__ == "__main__":
    sys.exit(main())
