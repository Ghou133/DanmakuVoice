"""Offline synthetic regressions; run with python -B scripts/native-perf/test_compare_tree_memory.py."""
from datetime import datetime, timedelta
import io
import itertools
import json
import random
import statistics
import unittest

import compare_tree_memory as tool


def tree(ms, base, width=1, *, shared=False, incomplete=False, missing=False):
    birth = "2026-01-01T00:00:00Z"
    at = datetime(2026, 1, 1) + timedelta(milliseconds=ms)
    procs = []
    for i in range(width):
        pid = 999 if i == 1 and shared else base + i
        procs.append({"pid": pid, "group": "main" if i == 0 else "other",
                      "processStartUtc": birth, "processIdentity": f"{pid}:639028224000000000",
                      "workingSetBytes": None if missing and i == 0 else ms + i,
                      "privateBytes": ms + 2 * i,
                      "privateWorkingSetBytes": None if missing and i == 0 else ms + 3 * i})
    return {"phase": "live", "privateWorkingSetSampleUtc": at.isoformat(timespec="milliseconds") + "Z",
            "processes": procs, "privateWorkingSetCoverage": {
                "observedProcesses": width - int(missing), "expectedProcesses": width + int(incomplete)}}


def oracle(app, obs, limit):
    # Deliberately exhaustive, independent of bracket/cursor implementation.
    a_ts, o_ts = [[ms for ms, _ in rows] for rows in (app, obs)]

    def closest(rows, at):
        distances = [abs(t - at) for t in rows]
        shortest = min(distances)
        return distances.index(shortest) if distances.count(shortest) == 1 else None

    skews, overlap, fields = [], 0, {k: ([], []) for k in tool.FIELDS}
    for i, (at, a) in enumerate(app):
        j = closest(o_ts, at)
        if j is None:
            continue
        ot, o = obs[j]
        if abs(at - ot) > limit or closest(a_ts, ot) != i:
            continue
        if {p["pid"] for p in a["processes"]} & {p["pid"] for p in o["processes"]}:
            overlap += 1
            continue
        skews.append(abs(at - ot))
        for field, (aa, oo) in fields.items():
            if all(r["privateWorkingSetCoverage"]["expectedProcesses"] == len(r["processes"])
                   and all(p[field] is not None for p in r["processes"]) for r in (a, o)):
                aa.append(sum(p[field] for p in a["processes"]))
                oo.append(sum(p[field] for p in o["processes"]))
    return {"phase": "live", "maxAllowedSkewMs": limit, "appRows": len(app), "obsRows": len(obs),
            "matchedDisjointPairs": len(skews), "overlappingPairsRejected": overlap,
            "maxMatchedSkewMs": max(skews, default=None), "metrics": {
                k: {"completePairs": len(aa), "appMedianBytes": statistics.median(aa) if aa else None,
                    "obsMedianBytes": statistics.median(oo) if oo else None}
                for k, (aa, oo) in fields.items()}}


class StreamingComparison(unittest.TestCase):
    def compare_with_oracle(self, left, right, limit):
        actual = tool.compare((r for _, r in left), (r for _, r in right), "live", limit)
        self.assertEqual(actual, oracle(left, right, limit))

    def test_every_small_time_grid(self):
        grid = [0, 1, 2, 4, 8]
        choices = [sub for n in range(1, len(grid) + 1) for sub in itertools.combinations(grid, n)]
        for aa, oo in itertools.product(choices, repeat=2):
            self.compare_with_oracle([(at, tree(at, 1)) for at in aa], [(ot, tree(ot, 2)) for ot in oo], 2)

    def test_ranges_missing_data_and_pid_reuse(self):
        rng = random.Random(180)
        for _ in range(64):
            def series(base):
                return [(ms, tree(ms, base, width=2, shared=rng.randrange(2) == 0,
                                  incomplete=rng.randrange(7) == 0, missing=rng.randrange(4) == 0))
                        for ms in sorted(rng.sample(range(80), rng.randrange(1, 50)))]
            self.compare_with_oracle(series(100), series(200), rng.choice([0, 1, 4, 1000]))

    def test_never_reads_a_whole_tree_stream_ahead_on_lockstep_inputs(self):
        counts = [0, 0]

        def lines(index):
            for ms in range(80):
                counts[index] += 1
                # Two adjacent observations plus a single lookahead suffice.
                self.assertLessEqual(abs(counts[0] - counts[1]), 3)
                yield json.dumps(tree(ms, index + 1)) + "\n"

        report = tool.compare(tool.json_lines(lines(0)), tool.json_lines(lines(1)), "live", 0)
        self.assertEqual(report["matchedDisjointPairs"], 80)
        self.assertEqual(counts, [80, 80])

    def test_bad_unmatched_tails_abort_in_either_input(self):
        for a, o in ((1, 2), (2, 1)):
            good = json.dumps(tree(0, a)) + "\n"
            prefix = "".join(json.dumps(tree(ms, o)) + "\n" for ms in (0, 10, 20))
            for tail in ("{", json.dumps(tree(25, o + 500)) + "\n", json.dumps(tree(19, o)) + "\n"):
                inputs = (good, prefix + tail) if a == 1 else (prefix + tail, good)
                with self.assertRaises(ValueError):
                    tool.compare(*(tool.json_lines(io.StringIO(t)) for t in inputs), "live", 0)


if __name__ == "__main__":
    unittest.main()
