"""Negative controls for normal Release vs normal Release comparisons."""
import copy
import runpy
import unittest
from pathlib import Path

idle = runpy.run_path(str(Path(__file__).with_name("summarize-portable-idle.py")))


class PortableComparisons(unittest.TestCase):
    def test_matching_empty_profile_trials_are_required(self):
        order = ("StartingPoint", "Account", "Account", "StartingPoint", "StartingPoint", "Account")
        rows, audits = [], []
        for i, entry in enumerate(order):
            measurements = {k: 7 if entry == "Account" else 9 for k in idle["ev"].METRICS}
            rows.append(dict(entry=entry, binary=entry, name="tray", warmup=7,
                             start=2*i, end=2*i+1, dpi=192, display_mode="3024x1900@120", **measurements))
            audits.append(dict(plan=dict(options=dict(duration=72, imageAudit="images"),
                                         scripts={"source": "same"})))
        paired = idle["paired"]
        self.assertEqual(paired(rows, audits)["ws"]["signal"], "lower")
        for field, wrong in (("entry", "Direct"), ("binary", "wrong"), ("dpi", 144),
                             ("display_mode", "3024x1900@60"), ("name", "editor"), ("start", 2), ("warmup", 4)):
            changed = copy.deepcopy(rows)
            changed[3][field] = wrong
            with self.subTest(field=field), self.assertRaises(ValueError):
                paired(changed, audits)
        for key, wrong in (("duration", 70), ("imageAudit", "other")):
            changed = copy.deepcopy(audits)
            changed[1]["plan"]["options"][key] = wrong
            with self.assertRaises(ValueError):
                paired(rows, changed)
        with self.assertRaises(ValueError):
            paired(rows[:-1], audits[:-1])
        with self.assertRaises(ValueError):
            paired(rows, audits[::-1][:-1])

    def test_complete_ordinary_plan(self):
        runner = runpy.run_path(str(Path(__file__).with_name("run-portable-idle.py")))
        route, schedule = runner["ROUTES"], runner["SCHEDULE"]
        self.assertEqual(len(set(schedule)), 30)
        self.assertEqual("".join(slot[0] for _, slot in schedule), "abbaab" * 4 + "d" * 6)
        self.assertEqual([name for name, slot in schedule if slot == "d"], list(idle["SCENES"]))
        self.assertTrue(all(not name.endswith("-overlay") or slot == "d" for name, slot in schedule))
        self.assertEqual(route, {"a": "StartingPoint", "b": "Account", "d": "Direct"})
        with self.assertRaises(ValueError):
            runner["report"]([], [])

    def test_daily_has_no_starting_point_overlay_or_partial_pairs(self):
        runner = runpy.run_path(str(Path(__file__).with_name("run-portable-idle.py")))
        daily = runner["DAILY"]
        expected = [("min", s) for s in ("a1", "b1", "b2", "a2", "a3", "b3")]
        self.assertEqual(daily, expected + [("min", "d"), ("tray-overlay", "d")])
        with self.assertRaises(ValueError):
            runner["report"]([], [], daily)
        with self.assertRaises(ValueError):
            runner["previous"](None, {"schedule": []}, daily)

    def test_wrong_binary_or_entry_cannot_be_resumed(self):
        runner = runpy.run_path(str(Path(__file__).with_name("run-portable-idle.py")))
        plan = dict(binaries=dict(a="old", b="new"), scripts={"file": "1"}, imageAudit="image")
        row = dict(name="tray", entry="Direct", binary="new", warmup=7, display_mode="3024x1900@120", dpi=192)
        proof = dict(plan=dict(scripts=plan["scripts"], options=dict(imageAudit="image", duration=72)))
        runner["idle"]["validate"] = lambda _: (row, proof)
        verify = runner["verify"]
        args = (Path("."), plan, "tray")
        self.assertEqual(verify(*args, "d", "tray-d-1"), (row, proof))
        for slot, name in (("d", "../another"), ("b1", "tray-b1-2"), ("d", "tray-d-1/file")):
            with self.subTest(name=name), self.assertRaises(ValueError):
                verify(*args, slot, name)
        row["binary"] = "old"
        with self.assertRaises(ValueError):
            verify(*args, "d", "tray-d-1")


if __name__ == "__main__":
    unittest.main()
