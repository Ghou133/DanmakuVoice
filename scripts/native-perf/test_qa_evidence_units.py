import json
import unittest

import qa_evidence_units as qa


class ArchiveUnits(unittest.TestCase):
    def setUp(self):
        self.raw = {
            "scope": qa.SCOPE, "profile": "release",
            "per_process_results": {
                "baseline": [{"events": 2, "read_ns": 1_000_000}, {"events": 2, "read_ns": 2_000_001}],
                "candidate": [{"events": 2, "read_ns": 1_000}, {"events": 2, "read_ns": 2_001}],
            },
            "median": {
                "baseline": {"events": 2, "read_ns": 1_500_000.5},
                "candidate": {"events": 2, "read_ns": 1_500.5},
            },
        }

    def check(self, pairs=2, events=2):
        return qa.history_report(json.dumps(self.raw), pairs, events)

    def test_even_median_uses_ns_to_us_and_ms_without_rounding(self):
        actual = self.check()["duration_medians"]
        self.assertEqual(actual["baseline"]["read_ns"], {"ns": "1500000.5", "us": "1500.0005", "ms": "1.5000005"})
        self.assertEqual(actual["candidate"]["read_ns"], {"ns": "1500.5", "us": "1.5005", "ms": "0.0015005"})

    def test_missing_samples_or_wrong_events_reject(self):
        with self.assertRaisesRegex(ValueError, "expected pair count"):
            self.check(pairs=3)
        with self.assertRaisesRegex(ValueError, "independent workload pin"):
            self.check(events=12)

    def test_false_median_is_not_accepted(self):
        self.raw["median"]["baseline"]["read_ns"] /= 1000
        with self.assertRaisesRegex(ValueError, "median differs"):
            self.check()

    def test_wrong_units_and_boolean_measurements_reject(self):
        row = self.raw["per_process_results"]["baseline"][0]
        old = row.pop("read_ns")
        row["read_ms"] = old
        with self.assertRaisesRegex(ValueError, "explicitly in ns"):
            self.check()
        del row["read_ms"]
        row["read_ns"] = True
        with self.assertRaisesRegex(ValueError, "not booleans"):
            self.check()


class DedupUnits(unittest.TestCase):
    CSV = "unique,round,baseline_us,candidate_us\n64,0,5000,9000\n64,1,1000,2400\n64,2,2001,1401\n"

    def check(self, rows=None, counts=(64,)):
        return qa.dedup_report(rows or self.CSV, 2, 1, counts)

    def test_warmup_excluded_and_even_median_precise(self):
        report = self.check()
        self.assertEqual(report["excluded_warmup_pairs_per_workload"], 1)
        values = report["medians_by_unique_ids"]["64"]
        self.assertEqual(values["baseline"], {"us": "1500.5", "ms": "1.5005"})
        self.assertEqual(values["candidate"], {"us": "1900.5", "ms": "1.9005"})

    def test_duplicate_or_missing_pair_not_accepted(self):
        with self.assertRaisesRegex(ValueError, "duplicate/out-of-range"):
            self.check(self.CSV + "64,1,1000,2400\n")
        with self.assertRaisesRegex(ValueError, "missing dedup measurement"):
            self.check(self.CSV.replace("64,0,5000,9000\n", ""))

    def test_absent_workload_or_wrong_declared_units_not_accepted(self):
        with self.assertRaisesRegex(ValueError, "missing dedup measurement"):
            self.check(counts=(64, 100_000))
        with self.assertRaisesRegex(ValueError, "durations must be in us"):
            self.check(self.CSV.replace("candidate_us", "candidate_ms"))


if __name__ == "__main__":
    unittest.main()
