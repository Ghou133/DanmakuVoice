"""Regression: hardware-mode changes invalidate cross-run presentation claims."""
import copy
import runpy
import unittest
from pathlib import Path

comp = runpy.run_path(str(Path(__file__).with_name("summarize-competition.py")))


class DisplayAndFocus(unittest.TestCase):
    def test_nominal_refresh_is_not_hardcoded(self):
        a = "10 192 3840 2160 60 0 60000 1001 100 90 60"
        b = "20010 192 3840 2160 60 0 60000 1001 1300 700 695"
        parse = comp["display_timing"]
        stats = parse([a, b], 1000, None)
        self.assertAlmostEqual(stats["nominal_hz"], 60000/1001)
        self.assertEqual((stats["refresh"], stats["displayed"]), (1200, 635))
        with self.assertRaises(ValueError):
            parse([a, b], 1000, 1000/120)
        with self.assertRaises(ValueError):
            parse([a, b.replace(" 192 ", " 144 ")], 1000, None)
        missing = [s.replace(" 0 60000 1001 ", " -1 0 0 ") for s in (a,b)]
        actual = parse(missing, 1000, None)
        self.assertEqual(actual["nominal_hz"], 60)
        self.assertIsNone(actual["refresh"])
        with self.assertRaises(ValueError):
            parse([a], 1000, None)

    def test_three_rotations_have_stable_clocks_foreground_and_load(self):
        validate = comp["validate_series"]
        rows = []
        for i, turn in enumerate("0abb0aab0"):
            r = dict(seconds=72, warmup=8, waves=120, wrong=0, seconds_observed=72.01,
                     goUtcMicros=i*90_000_000, nominal=1000/60, alone=turn=="0", peer="renderer",
                     display=dict(width=3840, height=2160, dpi=192))
            if not r["alone"]:
                r.update(app=turn, events="original", expected=94, overlay=True)
            rows.append(r)
        validate(rows)
        for key, value in (("seconds", 10), ("wrong", 1), ("display", None), ("nominal", 1000/120),
                           ("events", "substitution"), ("overlay", False), ("peer", "other"),
                           ("goUtcMicros", 1), ("app", "a")):
            variant = copy.deepcopy(rows)
            variant[2][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                validate(variant)
        with self.assertRaises(ValueError):
            validate(rows[:-1])


if __name__ == "__main__":
    unittest.main()
