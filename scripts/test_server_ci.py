"""Tests of how the server's checks (server-ci/ac-ci.py) take a machine that
is off the network: a fetch that fails gives git's reason in one line, a poll
then tests nothing and says why, and a night's tiers run on main as last
fetched. No git and no network: the commands are stand-ins."""

import importlib.util
import io
import subprocess
import tempfile
import unittest
from contextlib import redirect_stderr
from pathlib import Path
from unittest import mock

# The script's name has a hyphen, so it is loaded by its path.
SPEC = importlib.util.spec_from_file_location("ac_ci", Path(__file__).parent / "server-ci" / "ac-ci.py")
ci = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(ci)

REASON = "fatal: unable to access 'https://example.invalid/': Could not resolve host: example.invalid"


def done(args, stdout=""):
    """A command that ran well."""
    return subprocess.CompletedProcess(args, 0, stdout=stdout, stderr="")


def unreachable(stderr):
    """A stand-in for `sh` on a machine without a network: git's clone and
    fetch fail with `stderr`, and every other git command answers."""

    def sh(args, cwd=None, check=True, **kw):
        if args[:2] in (["git", "clone"], ["git", "fetch"]):
            raise subprocess.CalledProcessError(128, args, output="", stderr=stderr)
        return done(args, stdout="0123abc\n")

    return sh


class Stopped(Exception):
    """Raised by a stand-in to end a function where the test has seen enough."""


class Fetch(unittest.TestCase):
    def test_a_first_fetch_clones_and_then_fetches_every_branch(self):
        calls = []
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(ci, "SRC", Path(tmp) / "src"):
            with mock.patch.object(ci, "sh", lambda args, **kw: calls.append(args[:2]) or done(args)):
                self.assertIsNone(ci.fetch())
        self.assertEqual(calls, [["git", "clone"], ["git", "fetch"]])

    def test_a_later_fetch_does_not_clone_again(self):
        calls = []
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(ci, "SRC", Path(tmp)):
            with mock.patch.object(ci, "sh", lambda args, **kw: calls.append(args[:2]) or done(args)):
                self.assertIsNone(ci.fetch())
        self.assertEqual(calls, [["git", "fetch"]])

    def test_a_fetch_that_fails_gives_gits_last_line(self):
        said = f"Cloning into 'src'...\n{REASON}\n"
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(ci, "SRC", Path(tmp)):
            with mock.patch.object(ci, "sh", unreachable(said)):
                self.assertEqual(ci.fetch(), REASON)

    def test_a_git_that_fails_without_a_word_is_named_by_its_exit(self):
        for silent in ("", "\n", None):
            with tempfile.TemporaryDirectory() as tmp, mock.patch.object(ci, "SRC", Path(tmp)):
                with mock.patch.object(ci, "sh", unreachable(silent)):
                    self.assertEqual(ci.fetch(), "git exit 128", repr(silent))

    def test_a_failure_of_another_kind_is_not_swallowed(self):
        def missing(args, **kw):
            raise FileNotFoundError("git")

        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(ci, "SRC", Path(tmp)):
            with mock.patch.object(ci, "sh", missing), self.assertRaises(FileNotFoundError):
                ci.fetch()


class Poll(unittest.TestCase):
    def test_a_poll_without_a_fetch_tests_nothing_and_says_why(self):
        def never(*a, **kw):
            raise AssertionError("a poll that could not fetch went on")

        with mock.patch.object(ci, "fetch", lambda: REASON), mock.patch.object(ci, "heads", never):
            with mock.patch.object(ci, "done_shas", never), mock.patch.object(ci, "run", never):
                with self.assertRaises(SystemExit) as end:
                    ci.poll()
        self.assertEqual(end.exception.code, f"no fetch, nothing tested: {REASON}")

    def test_a_poll_that_fetched_tests_the_heads_without_a_verdict(self):
        ran = []
        with mock.patch.object(ci, "fetch", lambda: None), mock.patch.object(ci, "done_shas", lambda: {"aaa"}):
            with mock.patch.object(ci, "heads", lambda: [("aaa", "main"), ("bbb", "pr/7"), ("bbb", "pr/8")]):
                with mock.patch.object(ci, "run", lambda sha, ref: ran.append((sha, ref)) or "line"):
                    with mock.patch("builtins.print"):
                        ci.poll()
        self.assertEqual(ran, [("bbb", "pr/7")])


class Nightly(unittest.TestCase):
    def night(self, src):
        """Runs `nightly` off the network with the clone at `src`, up to its
        checkout: what it wrote to stderr, and the commit it checked out
        (None when it ended before that)."""

        def checkout(sha):
            raise Stopped(sha)

        heard = io.StringIO()
        with mock.patch.object(ci, "SRC", src), mock.patch.object(ci, "sh", unreachable(REASON)):
            with mock.patch.object(ci, "checkout", checkout), redirect_stderr(heard):
                try:
                    ci.nightly()
                except Stopped as at:
                    return heard.getvalue(), at.args[0], None
                except SystemExit as end:
                    return heard.getvalue(), None, end.code
        raise AssertionError("nightly went past its checkout")

    def test_a_night_without_a_network_runs_on_main_as_last_fetched_and_says_so(self):
        with tempfile.TemporaryDirectory() as tmp:
            heard, sha, ended = self.night(Path(tmp))
        self.assertEqual(heard, f"no fetch, so the tiers run on main as last fetched: {REASON}\n")
        self.assertEqual((sha, ended), ("0123abc", None))

    def test_a_night_without_a_network_and_without_a_clone_ends_in_words(self):
        with tempfile.TemporaryDirectory() as tmp:
            heard, sha, ended = self.night(Path(tmp) / "never-cloned")
        self.assertIn(REASON, heard)
        self.assertEqual((sha, ended), (None, "and there is no clone yet"))


if __name__ == "__main__":
    unittest.main()
