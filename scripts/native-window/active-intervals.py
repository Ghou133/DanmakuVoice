"""Report activity in measure-resident.ps1 runs. Pass one or more run-* or parent folders.

Each timeline group spans [first actual send, last job's first nonzero PCM + 320 ms].
Both endpoints are inclusive. Overlaps and incomplete windows invalidate the phase.
Use child callbacks when the overlay is on, otherwise root callbacks for a visible
main window. Times measure callback starts, without verifying content, presentation
or scan-out. A callback already running at the send time is excluded.

first = send to first callback. interval = consecutive callbacks within a group.
gap = first and interval pooled. tail = last callback to the right boundary.
A group without a callback contributes zero frames and its whole duration as tail,
with first unavailable. No interval crosses an idle gap. p50 is the median, p95
and p99 use nearest rank. JSON also includes individual group boundaries in us.
"""
import argparse
import bisect
import csv
import hashlib
import json
import math
import statistics
import sys
from pathlib import Path


ENTRANCE_US = 320_000
LONG_US = 20_000


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check_input(timeline, before, after, expected):
    """Check workload and timing, including soak bursts whose visual windows overlap."""
    samples = after["samples"]
    events, pcm = samples["input"], samples["pcm"]
    require(len(events) == len(pcm) == expected == sum(g[1] for g in timeline),
            "input, PCM or timeline count mismatch")
    require(not any(after[k] for k in ("busy", "playing", "pending", "old_open"))
            and not samples["cancelled"] and not samples["faults"], "undrained or failed input")
    start, stop = before["now_us"], after["now_us"]
    cursor = 0
    last_pcm = -1
    groups = []
    for at_ms, count, duration in timeline:
        require(count > 0 and duration > 0, "empty timeline group")
        first_id, _, sent = events[cursor]
        for idx in range(cursor, cursor + count):
            seq, nominal, actual = events[idx]
            job, received, first, end, size = pcm[idx]
            require(nominal == start + at_ms * 1000, f"wrong scheduled group at event {seq}")
            require(seq == job and actual == received and size == 24 * duration,
                    f"missing or mismatched PCM at event {seq}")
            require(idx == 0 or (seq > events[idx-1][0] and actual >= events[idx-1][2]),
                    f"input out of order at event {seq}")
            require(start <= actual <= first <= end <= stop and first >= last_pcm,
                    f"invalid PCM timing at event {seq}")
            last_pcm = first
        cursor += count
        groups.append((first_id, seq, sent, last_pcm + ENTRANCE_US))
    return groups


def windows(timeline, before, after, expected):
    """Use the recorded schedule to group input. Never group by rounded send time."""
    groups = check_input(timeline, before, after, expected)
    last_end = -1
    for first_id, seq, sent, end in groups:
        require(sent > last_end, f"overlapping activity at event {first_id}")
        require(end <= after["now_us"], f"window truncated after event {seq}")
        last_end = end
    return groups


def distribution(label, values):
    ordered = sorted(values)
    result = {label + "_n": len(ordered)}
    for key, quantile in [("p50", .5), ("p95", .95), ("p99", .99), ("max", 1)]:
        value = None
        if ordered:
            value = (statistics.median(ordered) if key == "p50"
                     else ordered[math.ceil(len(ordered) * quantile) - 1]) / 1000
        result[f"{label}_{key}_ms"] = value
    result[label + "_gt20ms"] = sum(v > LONG_US for v in ordered)
    return result


def measure(groups, frames):
    starts = [t for t, _ in frames]
    require(starts == sorted(starts) and all(t <= end for t, end in frames),
            "invalid callback order")
    details, counts, response, intervals, tails = [], [], [], [], []
    for first_id, last_id, sent, end in groups:
        left = bisect.bisect_left(starts, sent)
        right = bisect.bisect_right(starts, end)
        active = starts[left:right]
        counts.append(len(active))
        first = active[0] - sent if active else None
        if first is not None:
            response.append(first)
        deltas = [b - a for a, b in zip(active, active[1:])]
        intervals.extend(deltas)
        tails.append(end - (active[-1] if active else sent))
        details.append(dict(first_id=first_id, last_id=last_id, start_us=sent, end_us=end,
                            frames=len(active), first_us=first, tail_us=tails[-1],
                            interval_max_us=max(deltas, default=None)))
    result = dict(no_callback=counts.count(0), active_frames=sum(counts),
                  frames_min=min(counts), frames_p50=statistics.median(counts),
                  frames_max=max(counts), windows=details)
    for key, values in [("first", response), ("interval", intervals),
                        ("gap", response + intervals), ("tail", tails)]:
        result.update(distribution(key, values))
    return result


def phase(run, row, begin, data):
    name = row["name"]
    state, kind, display = name.split("-")
    viewport = "child" if display == "on" else ("root" if state not in ("min", "tray") else None)
    row.update(viewport=viewport, expected=data["expected"], root=data["root"], child=data["child"])
    path = run / (name + "-input.json")
    row["sha"] = hashlib.sha256(path.read_bytes()).hexdigest().upper()
    require(row["sha"] == begin["sha256"] and begin["expected"] == row["expected"],
            "input signature mismatch")
    before, after = [read(run / "resident" / f"{data[k]}.json") for k in ("before", "after")]
    require(before["live"]["overlay"] == after["live"]["overlay"] == (display == "on"),
            "incorrect overlay state")
    for key in ("root", "child", "pcm"):
        require(len(after["samples"][key]) == data[key], f"{key} count mismatch")
    groups = windows(read(path), before, after, row["expected"])
    require(bool(groups) == (kind != "idle"), "unexpected empty or nonempty timeline")
    row.update(groups=len(groups), active_ms=sum(end - start for _, _, start, end in groups) / 1000)
    if not groups:
        row["status"] = "idle"
    elif viewport is None:
        row["status"] = "no_visible_surface"
    else:
        row.update(measure(groups, after["samples"][viewport]))
        row["status"] = "missing_callbacks" if row["no_callback"] else "ok"


def analyze(run):
    with (run / "actions.jsonl").open(encoding="utf-8-sig") as f:
        trace = [json.loads(line) for line in f if line.strip()]
    require(trace and trace[-1]["kind"] == "exit" and trace[-1]["details"] == 0
            and any(a["kind"] == "complete" for a in trace)
            and not any(a["kind"] in ("failed", "forced-test-cleanup") for a in trace),
            f"incomplete run at {run}")
    begins = [a["details"] for a in trace if a["kind"] == "begin"]
    phases = [a["details"] for a in trace if a["kind"] == "phase"]
    names = [d["name"] for d in begins]
    require(names and names == [d["name"] for d in phases] and len(set(names)) == len(names),
            f"missing or duplicate phases at {run}")
    binary = read(run.parent / "lake-test.json")["sha256"]
    for begin, data in zip(begins, phases):
        row = dict(run=run.parent.name, folder=run.name, name=data["name"], binary=binary)
        try:
            phase(run, row, begin, data)
        except (KeyError, TypeError, ValueError, IndexError, OSError) as exc:
            row.update(status="invalid", reason=str(exc))
        yield row


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("roots", nargs="+", type=Path)
    parser.add_argument("--format", choices=("csv", "json"), default="csv")
    args = parser.parse_args()
    rows = []
    seen = set()
    for root in args.roots:
        runs = [root] if (root / "actions.jsonl").is_file() else sorted(root.glob("run-*"))
        if not runs:
            parser.error(f"no resident runs at {root}")
        for run in runs:
            if run.resolve() in seen:
                parser.error(f"duplicate run at {run}")
            seen.add(run.resolve())
            try:
                rows.extend(analyze(run))
            except (KeyError, TypeError, ValueError, IndexError, OSError) as exc:
                parser.error(f"{run}: {exc}")
    if args.format == "json":
        json.dump(rows, sys.stdout, allow_nan=False, indent=2)
        print()
    else:
        keys = dict.fromkeys(k for row in rows for k in row if k != "windows")
        writer = csv.DictWriter(sys.stdout, fieldnames=list(keys), extrasaction="ignore", lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
    return int(any(row["status"] in ("missing_callbacks", "invalid") for row in rows))


if __name__ == "__main__":
    sys.exit(main())
