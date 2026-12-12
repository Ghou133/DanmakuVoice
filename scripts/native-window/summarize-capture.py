"""Check actual WGC image changes against the recorded synthetic input.

Call with one or more test-capture-cadence.ps1 output directories in time
order. --paired demands six 70-message tray runs in AB BA AB order. No
frame intervals are suppressed. Active intervals use each group's own
input-through-first-PCM-plus-320-ms window, not a short-gap filter.
"""
import argparse
import csv
import json
from pathlib import Path
import runpy
import statistics

bench = runpy.run_path(str(Path(__file__).with_name("compare-resident.py")))
ev = bench["ev"]
require = ev.require
active = bench["active"]


def capture_clock(marks, before, after):
    offsets = []
    freq = marks["start"]["frequency"]
    end = None
    for name in ("start", "ready", "finishing", "end"):
        m = marks[name]
        require(0 < freq == m["frequency"] and 0 < m["lo"] <= m["hi"]
                and (end is None or end <= m["lo"]), "invalid QPC brackets")
        require((m["hi"] - m["lo"]) * 1000 <= freq, "UTC sample uncertainty over one ms")
        offsets.append(m["utc100ns"] - round((m["lo"] + m["hi"]) * 5_000_000 / freq))
        end = m["hi"]
    drift = max(offsets) - min(offsets)
    require(drift < 50_000, "QPC and UTC drifted by five ms or more")
    origin = before["utc_us"] - before["now_us"]
    require(abs(origin + after["now_us"] - after["utc_us"]) < 5000, "app clock drift")
    for snap, lo, hi in [(before, "start", "ready"), (after, "finishing", "end")]:
        require(marks[lo]["utc100ns"] <= snap["utc_us"] * 10 + 10
                and snap["utc_us"] * 10 <= marks[hi]["utc100ns"], "command outside its UTC bounds")
    return round(statistics.median(offsets)) - 10 * origin, drift / 10_000


def image_times(rows, offset):
    times = []
    last = -1
    for item in rows:
        require(item["width"] == "1920" and item["height"] == "1080", "capture size changed")
        stamp = int(item["time100ns"])
        require(last <= stamp and item["changed"] in ("0", "1"), "bad WGC trace")
        last = stamp
        if item["changed"] == "1":
            times.append((stamp + offset) / 10)
        require(int(item["frame"]) == len(times), "missing or duplicated WGC change counter")
    require(len(times) >= 2, "not enough changed frames")
    return times


def verify(folder):
    run, = folder.glob("run-*")
    proof = ev.read(folder / "lake-test.json")
    exe = folder / "app" / "danmakuvoice-native.exe"
    require(proof["mode"] == "Bench" and proof["sha256"] == ev.sha(exe), "missing QA binary")
    trace = list(bench["metrics"].records(run / "actions.jsonl"))
    require(trace[-1]["kind"] == "exit" and trace[-1]["details"] == 0
            and sum(e["kind"] == "complete" for e in trace) == 1
            and not any(e["kind"] in ("forced-test-cleanup", "failed") for e in trace),
            "application did not complete")
    plan, = (e["details"] for e in trace if e["kind"] == "capture-plan")
    state, count = plan["state"], plan["count"]
    require(state in ("tray", "min", "beside") and 6 <= count <= 70
            and plan["span"] == 1800 + 840 * count, "capture plan changed")
    timeline = ev.read(run / "capture-input.json")
    require(timeline == [[800 + i * 840, 1, 740] for i in range(count)], "wrong input schedule")
    lanes = ev.read(run / "capture-states.json")
    require(lanes == [e["details"] for e in trace if e["kind"] == "capture-lane"],
            "incomplete capture lane trace")
    ev.states_ok(lanes, state, True, plan["pid"], plan["span"] / 1000)
    child = lanes[0]["overlay"]
    require(child["hwnd"] == plan["hwnd"] and child["client"][2:] == [1920, 1080]
            and child["owner"] and child["exstyle"] & 0x08000020 == 0x08000020, "unexpected capture target")
    capture = ev.read(run / "capture.json")
    before, after = [ev.reply(run, capture[k]) for k in ("before", "after")]
    require(before["live"]["overlay"] and after["live"]["overlay"]
            and before["live"]["history"]["session_id"] == after["live"]["history"]["session_id"]
            and not (after["pending"] or after["old_open"] or after["playing"]), "wrong room or overlay")
    for name in ("received", "enqueued"):
        require(after["live"][name] - before["live"][name] == count, "incomplete speech")
    require(after["live"]["history"]["messages"] - before["live"]["history"]["messages"] == count
            and capture["pcm"] == count, "incomplete history or PCM")
    groups = active.windows(timeline, before, after, count)
    offset, drift = capture_clock(ev.read(run / "clock.json"), before, after)
    with (run / "cadence" / "frames.csv").open(encoding="utf-8-sig", newline="") as f:
        frames = list(csv.DictReader(f))
    times = image_times(frames, offset)
    require(capture["changed"] == len(times) and times[0] < groups[0][2]
            and times[-1] > groups[-1][2], "capture did not span input")
    activity = active.measure(groups, [(t, t) for t in times])
    require(activity["no_callback"] == 0, "at least one entry had no image change")
    gaps = [b - a for a, b in zip(times, times[1:])]
    all_gaps = active.distribution("all", gaps)
    paths = ["actions.jsonl", "capture.json", "capture-input.json", "clock.json", "capture-states.json",
             "cadence/frames.csv", *(f"resident/{capture[k]}.json" for k in ("before", "after"))]
    return dict(folder=folder.name, window=[trace[0]["utc"], trace[-1]["utc"]], state=state,
                count=count, binary=proof["sha256"], dpi=child["dpi"], root_dpi=lanes[0]["main"]["dpi"],
                display_mode=ev.display_mode(lanes),
                probe=plan["probe"], states=len(lanes), clock_drift_ms=drift, changed=len(times),
                frames=len(frames), callbacks=len(after["samples"]["child"]),
                unchanged=len(frames) - len(times), all_gt100ms=sum(g > 100_000 for g in gaps),
                **all_gaps, **activity, files={k: ev.sha(run / k) for k in paths})


def summarize(rows, paired):
    fields = ["changed", "callbacks", "active_frames", "frames_min", "frames_p50",
              "first_p95_ms", "interval_p50_ms", "interval_p95_ms", "interval_p99_ms",
              "gap_p95_ms", "gap_p99_ms", "gap_max_ms", "all_p95_ms", "all_p99_ms", "all_gt100ms"]
    result = dict(rows=rows, paired=paired)
    print("folder", *fields)
    for r in rows:
        print(r["folder"], *(round(r[k], 3) if r[k] is not None else "-" for k in fields))
    if paired:
        require(len(rows) == 6 and all(a["window"][1] < b["window"][0] for a, b in zip(rows, rows[1:])),
                "supply six chronological non-overlapping trials")
        require(len({(r["dpi"], r["root_dpi"], r["display_mode"], r["state"], r["count"], r["probe"]) for r in rows}) == 1
                and rows[0]["count"] == 70 and rows[0]["state"] == "tray", "conditions changed")
        a, b = rows[0]["binary"], rows[1]["binary"]
        require(a != b and [r["binary"] for r in rows] == [a, b, b, a, a, b], "expected AB BA AB")
        result["comparison"] = {
            k: bench["delta"]([rows[i][k] for i in (0, 3, 4)], [rows[i][k] for i in (1, 2, 5)])
            for k in fields
        }
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folders", type=Path, nargs="+")
    parser.add_argument("--paired", action="store_true")
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    output = summarize([verify(folder) for folder in args.folders], args.paired)
    if args.json:
        with args.json.open("x", encoding="utf8") as f:
            json.dump(output, f, ensure_ascii=False, allow_nan=False, indent=2)
