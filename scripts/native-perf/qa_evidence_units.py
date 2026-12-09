"""Verify scoped synthetic archive/dedup medians and express their units explicitly.

Read-only. Does not run a probe, establish process provenance or measure the
application. Pair count and workload shape are independent inputs, not inferred
from whatever rows remain in the evidence file.
"""

import argparse
import csv
from decimal import Decimal
import io
import json
from pathlib import Path
import re
import statistics
import sys

SIDES = ("baseline", "candidate")
SCOPE = "Synthetic in-process archive ONLY. Not whole-app latency, RSS, real chat, GPU or soak."
WORKLOAD_COUNTS = {"events", "events_per_case", "query_repetitions", "unique_viewers_before_rotation", "retained_events"}
HISTORY_SCENARIOS = {"legacy archive A/B", "repeated-viewers", "unique-rotation", "viewer-keys", "room-retirement", "broadcast-rotation"}
CSV_COLUMNS = ["unique", "round", "baseline_us", "candidate_us"]
UNIT_SUFFIX = re.compile(r"_(?:ns|us|ms|s|nsec|usec|msec|seconds)$", re.I)
UINT = re.compile(r"(?:0|[1-9][0-9]{0,17})")


def strict_object(pairs):
    output = {}
    for name, value in pairs:
        if name in output:
            raise ValueError("duplicate JSON evidence field")
        output[name] = value
    return output


def bounded(value):
    if type(value) not in (int, Decimal):
        raise ValueError("benchmark values must be numeric, not booleans or strings")
    value = Decimal(value)
    if not value.is_finite() or not 0 <= value < 10**18:
        raise ValueError("benchmark value is invalid or outside bounds")
    return value


def text(number):
    if not number:
        return "0"
    exact = format(number, "f")
    return exact.rstrip("0").rstrip(".") if "." in exact else exact


def scaled(number, raw_unit):
    factor = 1000 if raw_unit == "ns" else 1
    us = number / factor
    return {raw_unit: text(number), "us": text(us), "ms": text(us / 1000)}


def history_report(data, pairs, events):
    evidence = json.loads(data, parse_float=Decimal, object_pairs_hook=strict_object)
    scenario = evidence.get("scenario", "legacy archive A/B")
    if evidence["scope"] != SCOPE or evidence["profile"] != "release" or scenario not in HISTORY_SCENARIOS:
        raise ValueError("expected scoped synthetic archive/Release evidence")
    raw, claimed = evidence["per_process_results"], evidence["median"]
    if set(raw) != set(SIDES) or set(claimed) != set(SIDES) or any(len(raw[side]) != pairs for side in SIDES):
        raise ValueError("baseline and candidate must each match the expected pair count")
    names = set(raw["baseline"][0])
    duration_names = sorted(name for name in names if UNIT_SUFFIX.search(name))
    if not duration_names or not all(name.endswith("_ns") for name in duration_names):
        raise ValueError("archive duration fields must be explicitly in ns")
    workload = names & {"events", "events_per_case"}
    if len(workload) != 1:
        raise ValueError("expected one workload event-count field")
    constants = {}
    recomputed = {}
    for side in SIDES:
        if set(claimed[side]) != names:
            raise ValueError("median fields differ from raw measurement fields")
        sample = {name: [] for name in names}
        for row in raw[side]:
            if set(row) != names:
                raise ValueError("raw measurement fields differ between samples")
            for name, value in row.items():
                value = bounded(value)
                if value != value.to_integral_value():
                    raise ValueError("raw archive measurements must be integer ns or counters")
                value = Decimal(int(value))
                if name in WORKLOAD_COUNTS:
                    if value != constants.setdefault(name, value):
                        raise ValueError("workload counts differ between samples")
                if name in workload and value != events:
                    raise ValueError("raw event count differs from the independent workload pin")
                sample[name].append(value)
        recomputed[side] = {}
        for name, values in sample.items():
            actual = statistics.median(values)
            if bounded(claimed[side][name]) != actual:
                raise ValueError("declared median differs from the raw samples")
            if name in duration_names:
                recomputed[side][name] = scaled(actual, "ns")
    return {
        "scope": "synthetic archive samples only", "scenario": scenario,
        "pairs_per_workload": pairs, "events_per_process": events, "duration_medians": recomputed,
    }


def csv_number(value):
    if not isinstance(value, str) or not UINT.fullmatch(value):
        raise ValueError("CSV values must be bounded, nonnegative integers")
    return int(value)


def dedup_report(data, pairs, warmup, unique_counts):
    rows = csv.DictReader(io.StringIO(data, newline=""))
    if rows.fieldnames != CSV_COLUMNS:
        raise ValueError("unexpected dedup CSV columns; durations must be in us")
    evidence = {unique: {} for unique in unique_counts}
    if len(evidence) != len(unique_counts) or min(unique_counts) <= 0:
        raise ValueError("expected unique-ID workload pins must be distinct and positive")
    for row in rows:
        if None in row:
            raise ValueError("unexpected extra dedup CSV field")
        unique, index, before, after = (csv_number(row[name]) for name in CSV_COLUMNS)
        if unique not in evidence or index in evidence[unique] or index >= pairs + warmup:
            raise ValueError("unexpected workload or duplicate/out-of-range pair")
        evidence[unique][index] = (before, after)
    results = {}
    for unique, values in sorted(evidence.items()):
        if set(values) != set(range(pairs + warmup)):
            raise ValueError("missing dedup measurement or warm-up pair")
        samples = (values[index] for index in range(warmup, warmup + pairs))
        results[str(unique)] = {
            side: scaled(statistics.median(map(Decimal, runs)), "us")
            for side, runs in zip(SIDES, zip(*samples), strict=True)
        }
    return {
        "scope": "synthetic dedup loop only", "pairs_per_workload": pairs,
        "excluded_warmup_pairs_per_workload": warmup, "medians_by_unique_ids": results,
    }


def main(argv=None):
    cli = argparse.ArgumentParser(description=__doc__)
    commands = cli.add_subparsers(required=True, dest="format")
    history = commands.add_parser("history-json")
    history.add_argument("--events", required=True, type=int)
    dedup = commands.add_parser("dedup-csv")
    dedup.add_argument("--warmup", required=True, type=int)
    dedup.add_argument("--unique", action="append", required=True, type=int)
    for command in (history, dedup):
        command.add_argument("evidence", type=Path)
        command.add_argument("--pairs", required=True, type=int)
    args = cli.parse_args(argv)
    if (not 1 <= args.pairs <= 40 or (args.format == "history-json" and args.events <= 0)
            or (args.format == "dedup-csv" and not 0 <= args.warmup <= 10)):
        cli.error("invalid independent pair count, warm-up count or workload pin")
    try:
        with args.evidence.open(encoding="utf-8-sig", newline="") as input_file:
            raw = input_file.read(2**20 + 1)
        if len(raw) > 2**20:
            raise ValueError("evidence is outside verifier size bounds")
        if args.format == "history-json":
            report = history_report(raw, args.pairs, args.events)
        else:
            report = dedup_report(raw, args.pairs, args.warmup, args.unique)
    except (OSError, ValueError, TypeError, KeyError, AttributeError, csv.Error) as error:
        reason = str(error) if type(error) is ValueError else type(error).__name__
        print(json.dumps({"result": "evidence-unverified", "reason": reason}))
        return 1
    print(json.dumps({"result": "raw-samples-and-units-verified", **report}, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
