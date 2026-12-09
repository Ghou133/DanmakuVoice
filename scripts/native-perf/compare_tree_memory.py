"""Pair memory observations from two sample-native-performance.ps1 runs (Python 3.11+).

Use on independently sampled app + OBS trees on the SAME Windows host with the same
phase file. No processes are started, sampled or identified by name. Collector UTC
is the private-working-set query's observation timestamp, not the provider's
exact measurement time. Maximum skew applies only to these collector observations,
not to individual working-set/commit reads earlier in each tree scan.
Example: python compare_tree_memory.py app.json obs.json --phase minimized --same-host
For an input sampled with -JsonLines, set --app-format jsonl or --obs-format jsonl.
JSONL allows line-by-line decode but requires complete LF-terminated observations.
Pairing retains the selected phase in memory; it does not claim constant space.
Output separates the two trees. Not a causal measurement of overlay cost: use
matched isolated scenes with/without a source for that. Working set sums can
double-count shared pages; private bytes are commit, not resident RAM. Medians
are conditional on complete disjoint pairs for that metric, not weighted by
elapsed time. Missing/overlapping rows are excluded. No GPU/CPU inference.
"""
import argparse
from collections.abc import Iterator
from bisect import bisect_left
from datetime import date, datetime, timezone
import io
import json
from pathlib import Path
import re
from statistics import median
import sys

EPOCH = date(1, 1, 1)
UTC = re.compile(r"^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2})(?:\.(\d{1,7}))?Z$")
FIELDS = ("workingSetBytes", "privateBytes", "privateWorkingSetBytes")


def ticks(stamp):
    match = UTC.fullmatch(stamp) if isinstance(stamp, str) else None
    if not match:
        raise ValueError("missing or invalid UTC observation/creation timestamp")
    dt = datetime.fromisoformat(match[1]).replace(tzinfo=timezone.utc)
    sec = (dt.date() - EPOCH).days * 86400 + dt.hour * 3600 + dt.minute * 60 + dt.second
    return sec * 10_000_000 + int((match[2] or "").ljust(7, "0"))


def uint(value):
    return type(value) is int and value >= 0


def json_lines(stream):
    for number, line in enumerate(stream, 1):
        if not line.endswith("\n"):
            raise ValueError(f"unterminated JSONL observation on line {number}")
        try:
            row = json.loads(line)
        except ValueError as exc:
            raise ValueError(f"invalid JSONL observation on line {number}") from exc
        if not isinstance(row, dict):
            raise ValueError(f"JSONL observation on line {number} is not an object")
        yield row


def read_json_lines(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        yield from json_lines(stream)


def series(rows, phase):
    # PowerShell ConvertTo-Json may serialize a single piped row as an object.
    if isinstance(rows, dict):
        rows = [rows]
    if not isinstance(rows, (list, Iterator)):
        raise ValueError("expected collector rows")
    chosen, root = [], None
    for row in rows:
        if not isinstance(row, dict):
            raise ValueError("invalid collector row")
        if row.get("phase") != phase:
            continue
        at = ticks(row.get("privateWorkingSetSampleUtc"))
        if chosen and at <= chosen[-1][0]:
            raise ValueError("collector UTC did not increase strictly; split the run")
        processes = row.get("processes")
        if not isinstance(processes, list) or not processes:
            raise ValueError("empty process tree")
        pids, roots = set(), []
        for proc in processes:
            pid = proc["pid"]
            if not uint(pid) or not pid or pid in pids:
                raise ValueError("duplicate or invalid PID in a tree")
            birth = ticks(proc.get("processStartUtc"))
            if birth > at:
                raise ValueError("process creation after collector observation")
            ident = f"{pid}:{birth}"
            if proc.get("processIdentity") != ident:
                raise ValueError("process identity does not match PID and creation time")
            pids.add(pid)
            if proc.get("group") == "main":
                roots.append(ident)
        if len(roots) != 1 or (root is not None and root != roots[0]):
            raise ValueError("missing, duplicated or changed root identity")
        root = roots[0]
        coverage = row.get("privateWorkingSetCoverage")
        if not isinstance(coverage, dict):
            raise ValueError("collector lacks process coverage; do not impute")
        observed, expected = (coverage.get(k) for k in ("observedProcesses", "expectedProcesses"))
        if not uint(observed) or not uint(expected) or expected < len(processes):
            raise ValueError("invalid process coverage")
        totals = {}
        for field in FIELDS:
            vals = [p.get(field) for p in processes]
            if any(v is not None and not uint(v) for v in vals):
                raise ValueError("invalid non-null byte counter")
            complete = all(v is not None for v in vals)
            if field == "privateWorkingSetBytes" and sum(v is not None for v in vals) != observed:
                raise ValueError("private resident coverage does not match rows")
            totals[field] = sum(vals) if expected == len(processes) and complete else None
        chosen.append((at, pids, totals))
    if not chosen:
        raise ValueError("no observations for this phase")
    return chosen, root


def nearest(times, t):
    i = bisect_left(times, t)
    if i == 0:
        return 0
    if i == len(times):
        return i - 1
    left, right = t - times[i-1], times[i] - t
    return None if left == right else i - 1 if left < right else i


def compare(app_rows, obs_rows, phase, skew_ms):
    if phase in ("", "transition", "starting"):
        raise ValueError("select a stable named phase")
    if type(skew_ms) is not int or not 0 <= skew_ms <= 1000:
        raise ValueError("max-skew-ms must be an integer from 0 to 1000")
    app, app_root = series(app_rows, phase)
    obs, obs_root = series(obs_rows, phase)
    if app_root == obs_root:
        raise ValueError("app and OBS resolve to the same root")
    a_times, o_times = [r[0] for r in app], [r[0] for r in obs]
    matched, overlap, skews = [], 0, []
    for i, (at, pids, a) in enumerate(app):
        j = nearest(o_times, at)
        if j is None or nearest(a_times, o_times[j]) != i:
            continue
        ot, opids, o = obs[j]
        skew = abs(at - ot)
        if skew > skew_ms * 10000:
            continue
        # Discard even same PID/different birth across the observation gap:
        # never count a shared renderer or PID reuse as independent attribution.
        if pids & opids:
            overlap += 1
            continue
        matched.append((a, o))
        skews.append(skew / 10000)
    metrics = {}
    for field in FIELDS:
        valid = [(a[field], o[field]) for a, o in matched if None not in (a[field], o[field])]
        metrics[field] = {
            "completePairs": len(valid),
            "appMedianBytes": median(a for a, _ in valid) if valid else None,
            "obsMedianBytes": median(o for _, o in valid) if valid else None,
        }
    return {"phase": phase, "maxAllowedSkewMs": skew_ms, "appRows": len(app),
            "obsRows": len(obs), "matchedDisjointPairs": len(matched), "overlappingPairsRejected": overlap,
            "maxMatchedSkewMs": max(skews, default=None), "metrics": metrics}


def self_test():
    def proc(pid, resident=5, group="main", birth="2026-01-01T00:00:00.1234567Z"):
        return {"pid": pid, "processStartUtc": birth, "processIdentity": f"{pid}:{ticks(birth)}",
                "group": group, "workingSetBytes": 10, "privateBytes": 20, "privateWorkingSetBytes": resident}

    def row(ms, *procs, expected=None):
        return {"phase": "live", "privateWorkingSetSampleUtc": f"2026-12-01T00:00:00.{ms:03}Z",
                "processes": list(procs), "privateWorkingSetCoverage": {
                    "observedProcesses": sum(p["privateWorkingSetBytes"] is not None for p in procs),
                    "expectedProcesses": len(procs) if expected is None else expected}}

    def check(actual, expected):
        if actual != expected:
            raise AssertionError(f"{actual!r} != {expected!r}")

    a, o = proc(1), proc(2, resident=0)
    # Missing vs measured zero, and partial expected process membership.
    result = compare([row(0, a), row(350, proc(1, None)), row(900, a, expected=2)],
                     [row(10, o), row(355, o), row(901, o)], "live", 30)
    check(result["metrics"]["privateWorkingSetBytes"], {"completePairs": 1, "appMedianBytes": 5, "obsMedianBytes": 0})
    check(result["metrics"]["workingSetBytes"]["completePairs"], 2)
    check(result["maxMatchedSkewMs"], 10)
    # An unmatched gap or equidistant neighbor does not pick or reuse an observation.
    check(compare([row(100, a), row(200, a)], row(150, o), "live", 100)["matchedDisjointPairs"], 0)
    check(compare(row(0, a), row(200, o), "live", 100)["metrics"]["privateBytes"]["appMedianBytes"], None)
    # PID overlap, even on reuse between timestamps, is never added to a tree.
    other = proc(1, group="other", birth="2026-01-03T00:00:00Z")
    check(compare(row(1, a), row(2, o, other), "live", 100)["overlappingPairsRejected"], 1)
    # Validate exact 100ns identity without round-off.
    check(ticks("0001-01-01T00:00:00.0000001Z"), 1)
    for left, right in [(row(0, a), row(0, a)), (row(0, {**a, "processIdentity": "1:0"}), row(0, o)),
                        ([row(2, a), row(1, a)], row(0, o)), (row(0, a, a), row(0, o)),
                        ([row(0, a), row(2, proc(3))], row(0, o)),
                        (row(1, proc(1, birth="2026-12-02T00:00:00.0000001Z")), row(1, o))]:
        try:
            compare(left, right, "live", 10)
        except ValueError:
            continue
        raise AssertionError("ambiguous/malformed fixture accepted")


    rendered = json.dumps({**row(0, a), "gpuError": "a\n\u6e56"})
    line_input = io.StringIO(rendered + "\n")
    mixed = compare(json_lines(line_input), row(25, o), "live", 30)
    check(mixed, compare(row(0, a), row(25, o), "live", 30))
    for corrupt in (rendered, rendered + "\n\n", rendered + "\n[]\n", rendered + "\n{\n"):
        try:
            compare(json_lines(io.StringIO(corrupt)), row(25, o), "live", 30)
        except ValueError:
            continue
        raise AssertionError("incomplete/malformed JSONL accepted")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("app", type=Path, nargs="?")
    p.add_argument("obs", type=Path, nargs="?")
    p.add_argument("--app-format", choices=("json", "jsonl"), default="json")
    p.add_argument("--obs-format", choices=("json", "jsonl"), default="json")
    p.add_argument("--phase")
    p.add_argument("--max-skew-ms", type=int, default=250)
    p.add_argument("--same-host", action="store_true", help="confirm inputs came from one host and shared phase file")
    p.add_argument("--self-test", action="store_true")
    args = p.parse_args()
    if args.self_test:
        self_test()
        print("synthetic tree pairing tests passed; no live processes or metrics collected")
        return 0
    if not (args.app and args.obs and args.phase and args.same_host):
        p.error("provide two collector JSON files, --phase, and --same-host")
    try:
        rows = [
            read_json_lines(path) if fmt == "jsonl" else json.loads(path.read_text(encoding="utf-8-sig"))
            for path, fmt in ((args.app, args.app_format), (args.obs, args.obs_format))
        ]
        # A validation error can abort before a generator exhausts its file.
        try:
            report = compare(*rows, args.phase, args.max_skew_ms)
        finally:
            for row_iter in rows:
                if isinstance(row_iter, Iterator):
                    row_iter.close()
    except (OSError, UnicodeError, ValueError, KeyError, TypeError) as exc:
        p.exit(2, f"invalid or unavailable collector evidence: {exc}\n")
    print(json.dumps(report, indent=2, allow_nan=False))
    # A fully missing metric is not a successful three-metric comparison.
    return 0 if all(m["completePairs"] for m in report["metrics"].values()) else 1


if __name__ == "__main__":
    sys.exit(main())
