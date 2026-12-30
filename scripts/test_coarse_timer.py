"""Tests for `coarse_timer.py`: its command line, and on Linux that the
timer it sets reaches the command, the command's threads and the processes
the command starts. How late a sleep then ends is the kernel's to say and
depends on what else the machine does, so no test here measures time."""

import contextlib
import io
import subprocess
import sys
import unittest
from pathlib import Path

import coarse_timer

SCRIPT = Path(coarse_timer.__file__)
LINUX = sys.platform.startswith("linux")

# Prints the calling thread's timer slack, in nanoseconds.
SLACK = """
import ctypes
libc = ctypes.CDLL(None)
libc.prctl.restype = ctypes.c_long
print(libc.prctl(30, 0, 0, 0, 0))
"""

# Prints the timer slack of the command's main thread, of a thread it
# starts and of a process it starts (which runs its first argument).
REPORT = """
import ctypes, subprocess, sys, threading

def slack():
    libc = ctypes.CDLL(None)
    libc.prctl.restype = ctypes.c_long
    return libc.prctl(30, 0, 0, 0, 0)

seen = []
thread = threading.Thread(target=lambda: seen.append(slack()))
thread.start()
thread.join()
command = [sys.executable, "-c", sys.argv[1]]
child = subprocess.run(command, capture_output=True, text=True, check=True)
print(slack(), seen[0], child.stdout.strip())
"""


def run(*args):
    """Runs the script as a command; returns the finished process."""
    return subprocess.run(
        [sys.executable, "-B", str(SCRIPT), *args],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )


def usage_error(*args):
    """Runs `main` on a command line it must refuse; returns (status,
    stderr)."""
    err = io.StringIO()
    with contextlib.redirect_stderr(err):
        status = coarse_timer.main(list(args))
    return status, err.getvalue()


class CommandLine(unittest.TestCase):
    """What the command line takes and refuses, on every system: a refusal
    comes before the timer is touched."""

    def test_a_command_line_without_a_command_is_refused(self):
        for args in ([], ["17"]):
            status, err = usage_error(*args)
            self.assertEqual(status, 2, args)
            self.assertIn("usage:", err)

    def test_milliseconds_that_are_no_whole_number_in_range_are_refused(self):
        for ms in ("0", "-5", "4001", "1.5", "seventeen", ""):
            status, err = usage_error(ms, "true")
            self.assertEqual(status, 2, ms)
            self.assertIn("whole number from 1 to 4000", err)

    def test_the_range_of_milliseconds_is_read_as_written(self):
        self.assertEqual(coarse_timer.parse_ms("1"), 1)
        self.assertEqual(coarse_timer.parse_ms("17"), 17)
        self.assertEqual(coarse_timer.parse_ms(" 17 "), 17)
        self.assertEqual(coarse_timer.parse_ms("4000"), 4000)
        self.assertIsNone(coarse_timer.parse_ms("4001"))
        self.assertIsNone(coarse_timer.parse_ms("0"))

    @unittest.skipIf(LINUX, "Linux has the setting")
    def test_a_system_without_the_setting_is_told_so(self):
        status, err = usage_error("17", "true")
        self.assertEqual(status, 2)
        self.assertIn("only Linux", err)


@unittest.skipUnless(LINUX, "the timer slack is a Linux setting")
class OnLinux(unittest.TestCase):
    """The timer the script sets, read back by the command it becomes."""

    def test_the_command_its_threads_and_its_children_have_the_timer(self):
        done = run("17", sys.executable, "-c", REPORT, SLACK)
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(done.stdout.split(), ["17000000"] * 3, done.stderr)

    def test_the_tests_own_timer_is_left_alone(self):
        before = coarse_timer.slack_ns()
        done = run("40", "true")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(coarse_timer.slack_ns(), before)

    def test_the_commands_status_and_output_are_its_own(self):
        done = run("17", sys.executable, "-c", "import sys; print('said'); sys.exit(7)")
        self.assertEqual(done.returncode, 7)
        self.assertEqual(done.stdout, "said\n")
        self.assertEqual(done.stderr, "")

    def test_a_command_that_cannot_be_run_is_named(self):
        done = run("17", "/nonexistent/command-of-no-machine")
        self.assertEqual(done.returncode, 127)
        self.assertIn("/nonexistent/command-of-no-machine", done.stderr)

    def test_a_failed_run_gives_the_process_its_timer_back(self):
        before = coarse_timer.slack_ns()
        status, err = usage_error("17", "/nonexistent/command-of-no-machine")
        self.assertEqual(status, 127)
        self.assertIn("/nonexistent/command-of-no-machine", err)
        self.assertEqual(coarse_timer.slack_ns(), before)


if __name__ == "__main__":
    unittest.main()
