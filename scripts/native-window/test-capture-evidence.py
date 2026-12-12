"""Negative controls for the project-only window capture trace."""
from pathlib import Path
import runpy
import unittest

capture = runpy.run_path(str(Path(__file__).with_name("summarize-capture.py")))


class CaptureEvidenceTests(unittest.TestCase):
    def test_clock_requires_brackets_and_rejects_time_jumps(self):
        marks = {k: dict(lo=t, hi=t, frequency=10_000_000, utc100ns=1_000_000 + t)
                 for k, t in zip(("start", "ready", "finishing", "end"),
                                 (5000, 6000, 9000, 10000), strict=True)}
        a = dict(now_us=50, utc_us=100550)
        b = dict(now_us=450, utc_us=100950)
        convert = capture["capture_clock"]
        self.assertEqual(convert(marks, a, b), (-5000, 0))
        with self.assertRaises(ValueError):
            convert(marks, dict(a, utc_us=100490), b)
        marks["end"]["utc100ns"] += 100_000
        with self.assertRaises(ValueError):
            convert(marks, a, b)

    def test_gaps_over_50_ms_are_preserved(self):
        frames = [dict(ms=str(ms), width="1920", height="1080", time100ns=str(ms*10000),
                       changed=str(changed), frame=str(i))
                  for ms, changed, i in [(100, 1, 1), (122, 0, 1), (210, 1, 2), (240, 1, 3)]]
        times = capture["image_times"](frames, -5000)
        self.assertEqual(times, [99500, 209500, 239500])
        result = capture["active"].measure([(1, 1, 95000, 325000)], [(t, t) for t in times])
        self.assertEqual(result["interval_p99_ms"], 110)
        self.assertEqual(result["interval_n"], 2)
        frames[-1]["frame"] = "4"
        with self.assertRaises(ValueError):
            capture["image_times"](frames, -5000)

    def test_captures_require_exact_size_and_monotonic_times(self):
        row = dict(width="1920", height="1080", time100ns="15000", changed="1", frame="1")
        next_frame = dict(row, time100ns="18000", frame="2")
        for item in [dict(next_frame, time100ns="14999"), dict(next_frame, width="1919"),
                     dict(next_frame, height="1024"), dict(next_frame, changed="0")]:
            with self.assertRaises(ValueError):
                capture["image_times"]([row, item], 0)


if __name__ == "__main__":
    unittest.main()
