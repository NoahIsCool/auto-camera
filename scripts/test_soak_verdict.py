"""Tests of the soak's verdict (server-ci/nightly/soak_verdict.py) over
made-up runs: a leak fails on any machine, dropped frames fail on a quiet
machine and are inconclusive on a busy one."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent / "server-ci" / "nightly"))

import soak_verdict as sv  # noqa: E402

CORES = 20
SECONDS = 7200


def run(rss=lambda t: 180, fds=lambda t: 14, threads=lambda t: 78, load=lambda t: 5.0):
    """Samples every 30 s of a two-hour run."""
    return [(t, rss(t), fds(t), threads(t), load(t)) for t in range(30, SECONDS, 30)]


def summary(ok=True, dropped=0, restarts=0, error=None):
    """A headless summary with the fields the verdict reads."""
    return {"ok": ok, "error": error, "output": {"frames_dropped": dropped, "restarts": restarts}}


class Verdict(unittest.TestCase):
    def verdict(self, rows, summ=None, code=0, unreadable=None):
        return sv.verdict(rows, summary() if summ is None else summ, code, SECONDS, CORES, unreadable)

    def test_a_flat_clean_run_passes(self):
        status, lines = self.verdict(run())
        self.assertEqual((status, lines[-1]), (sv.PASS, "PASS"))

    def test_a_clean_run_passes_on_a_busy_machine_too(self):
        self.assertEqual(self.verdict(run(load=lambda t: 140.0))[0], sv.PASS)

    def test_memory_that_grows_fails_and_names_when(self):
        status, lines = self.verdict(run(rss=lambda t: 180 + t // 60))
        self.assertEqual(status, sv.FAIL)
        self.assertRegex(lines[-1], r"^FAIL: memory \d+ MB at \d+s \(warm \d+ MB\)$")

    def test_memory_within_ten_percent_and_16_mb_passes(self):
        # Warm 180 MB: the limit is 180 * 1.10 + 16 = 214 MB.
        self.assertEqual(self.verdict(run(rss=lambda t: 214 if t > 3600 else 180))[0], sv.PASS)
        self.assertEqual(self.verdict(run(rss=lambda t: 215 if t > 3600 else 180))[0], sv.FAIL)

    def test_memory_that_falls_passes(self):
        # The first night: 185 MB at warm-up, 154 MB at the end.
        self.assertEqual(self.verdict(run(rss=lambda t: 185 if t < 2400 else 154))[0], sv.PASS)

    def test_growth_during_the_warm_up_is_not_a_leak(self):
        self.assertEqual(self.verdict(run(rss=lambda t: 60 if t < 600 else 180))[0], sv.PASS)

    def test_files_and_threads_may_differ_by_four_and_no_more(self):
        late = lambda base, d: (lambda t: base + d if t > 3600 else base)  # noqa: E731
        self.assertEqual(self.verdict(run(fds=late(14, 4)))[0], sv.PASS)
        self.assertEqual(self.verdict(run(threads=late(78, -4)))[0], sv.PASS)
        status, lines = self.verdict(run(fds=late(14, 5)))
        self.assertEqual(status, sv.FAIL)
        self.assertIn("files 19 at", lines[-1])
        status, lines = self.verdict(run(threads=late(78, 5)))
        self.assertEqual(status, sv.FAIL)
        self.assertIn("threads 83 at", lines[-1])

    def test_a_leak_on_a_busy_machine_still_fails(self):
        rows = run(rss=lambda t: 180 + t // 30, load=lambda t: 140.0)
        status, lines = self.verdict(rows, summary(ok=False, dropped=12122, error="the output failed"))
        self.assertEqual(status, sv.FAIL)
        self.assertTrue(lines[-1].startswith("FAIL: memory"), lines[-1])
        self.assertIn("dropped 12122", lines[-1])

    def test_drops_on_a_quiet_machine_fail(self):
        status, lines = self.verdict(run(), summary(dropped=3))
        self.assertEqual((status, lines[-1]), (sv.FAIL, "FAIL: dropped 3 restarts 0"))

    def test_a_restart_on_a_quiet_machine_fails(self):
        self.assertEqual(self.verdict(run(), summary(restarts=1))[0], sv.FAIL)

    def test_drops_on_a_busy_machine_are_inconclusive(self):
        status, lines = self.verdict(run(load=lambda t: 140.0), summary(ok=False, dropped=12122))
        self.assertEqual(status, sv.INCONCLUSIVE)
        self.assertTrue(lines[-1].startswith("INCONCLUSIVE"), lines[-1])
        self.assertIn("dropped 12122", lines[-1])

    def test_busy_means_a_fifth_of_the_samples_above_one_and_a_half_per_core(self):
        # 30 is 1.5 per core on 20 cores: above it counts, at it does not.
        fifth = SECONDS // 5
        self.assertEqual(self.verdict(run(load=lambda t: 30.0), summary(dropped=1))[0], sv.FAIL)
        busy = run(load=lambda t: 30.1 if t <= fifth else 5.0)
        self.assertEqual(self.verdict(busy, summary(dropped=1))[0], sv.INCONCLUSIVE)
        short = run(load=lambda t: 30.1 if t <= fifth - 60 else 5.0)
        self.assertEqual(self.verdict(short, summary(dropped=1))[0], sv.FAIL)

    def test_a_run_that_printed_no_summary_fails_even_when_busy(self):
        status, lines = self.verdict(run(load=lambda t: 140.0), {}, code=1, unreadable="empty")
        self.assertEqual(status, sv.FAIL)
        self.assertIn("no summary: empty", lines[-1])

    def test_a_nonzero_exit_with_an_ok_summary_is_a_real_time_problem(self):
        self.assertEqual(self.verdict(run(), code=143)[1][-1], "FAIL: exit 143")
        self.assertEqual(self.verdict(run(load=lambda t: 99.0), code=143)[0], sv.INCONCLUSIVE)

    def test_too_few_samples_fail(self):
        status, lines = self.verdict(run()[:20])
        self.assertEqual(status, sv.FAIL)
        self.assertIn("too few samples", lines[-1])

    def test_the_lines_say_where_things_went_and_how_busy_it_was(self):
        _, lines = self.verdict(run(load=lambda t: 47.0))
        self.assertEqual(lines[0], "warm rss 180 MB -> 180 MB, fds 14 -> 14, threads 78 -> 78")
        self.assertEqual(lines[1], "load: median 47, highest 47 on 20 cores; 239 of 239 samples above 30")


if __name__ == "__main__":
    unittest.main()
