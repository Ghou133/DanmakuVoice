"""Summarize measure-resident.ps1 evidence. Only the Python standard library."""
import argparse
import csv
import hashlib
import json
import math
import re
import statistics
import sys
from collections import defaultdict
from pathlib import Path


def records(path):
    with path.open(encoding="utf-8-sig") as f:
        for line in f:
            if line.strip():
                yield json.loads(line)


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def q(values, level):
    items = sorted(i for i in values if i is not None)
    return items[math.ceil(len(items) * level) - 1] if items else None


def mean(items):
    items = [i for i in items if i is not None]
    return statistics.fmean(items) if items else None


def perf(rows):
    """Aggregate each PDH engine over all PIDs first. Missing data stays null."""
    data = defaultdict(list)
    invalid_counters = 0
    for idx, row in enumerate(rows):
        procs = row["processes"]
        coverage = row["privateWorkingSetCoverage"]
        if procs and len(procs) == coverage["expectedProcesses"]:
            for label, key in [("cpu", "cpuOneCorePercent"),
                               ("ws", "privateWorkingSetBytes"),
                               ("commit", "privateBytes"), ("handles", "handles")]:
                if key == "cpuOneCorePercent" and idx == 0:
                    # The first delta includes the end of the previous phase.
                    continue
                vals = [p.get(key) for p in procs]
                if all(v is not None and math.isfinite(v) and v >= 0 for v in vals):
                    data[label].append(sum(vals) / (2 ** 20 if key.endswith("Bytes") else 1))
        if procs and len(procs) == coverage["expectedProcesses"] and not row.get("gpuError") and row.get("gpu"):
            engines = defaultdict(float)
            memory = defaultdict(list)
            for counter in row["gpu"]:
                name = counter["counter"]
                v = counter["value"]
                if v is None or v < 0 or not math.isfinite(v):
                    invalid_counters += 1
                    continue
                if name == "utilization percentage":
                    engines[counter["instance"].partition("_luid_")[2]] += v
                elif name in ("dedicated usage", "shared usage"):
                    memory[name.split()[0]].append(v / 2 ** 20)
            if engines:
                data["gpu"].append(max(engines.values()))
                for name, value in engines.items():
                    data["engine_" + name].append(value)
            for name, values in memory.items():
                data[name].append(sum(values))
    result = {"n": len(rows), "span": rows[-1]["seconds"] - rows[0]["seconds"] if rows else None,
              "tree_max": max((len(i["processes"]) for i in rows), default=None)}
    result["max_gap"] = max((b["seconds"] - a["seconds"] for a, b in zip(rows, rows[1:])), default=None)
    result["main_pids"] = sorted({p["pid"] for row in rows for p in row["processes"] if p["group"] == "main"})
    for key in ["cpu", "ws", "commit", "gpu", "dedicated", "shared", "handles"]:
        values = data[key]
        result[key] = mean(values)
        result[key + "_n"] = len(values)
        result[key + "_p95"] = q(values, .95)
        result[key + "_max"] = max(values, default=None)
    result["engines"] = {k[7:]: mean(v) for k, v in data.items() if k.startswith("engine_")}
    result["invalid_counters"] = invalid_counters
    return result


def process_video_memory(video, samples, pid):
    """An independent endpoint, never summed across mirror adapters."""
    keys = set()
    pattern = rf"pid_{pid}_luid_0x([0-9a-f]+)_0x([0-9a-f]+)_phys_(\d+)"
    for row in samples:
        for counter in row.get("gpu") or []:
            if counter["counter"] != "dedicated usage":
                continue
            found = re.fullmatch(pattern, counter.get("instance", ""), flags=re.I)
            if found:
                hi, lo, node = found.groups()
                keys.add((int(hi, 16), int(lo, 16), int(node)))
    if len(keys) != 1 or not video or "error" in video:
        return None
    rows = [v for v in video["adapters"]
            if (v["luid"][0] & 0xffffffff, v["luid"][1], v["node"]) in keys]
    if len(rows) != 1:
        return None
    result = rows[0]
    if any(type(result[k]) is not int or result[k] < 0 for k in ("local", "nonlocal")):
        raise ValueError("Invalid process-local video memory usage")
    return dict(dxgi_local=result["local"]/2**20, dxgi_nonlocal=result["nonlocal"]/2**20,
                dxgi_luid=result["luid"], dxgi_node=result["node"])


def analyze(run):
    trace = list(records(run / "actions.jsonl"))
    begun = {a["details"]["name"]: a["details"] for a in trace if a["kind"] == "begin"}
    restored = {a["details"]["name"]: a["details"] for a in trace if a["kind"] == "restore"}
    by = defaultdict(list)
    for row in records(run / "processes.jsonl"):
        by[row["phase"]].append(row)
    editing = False
    keys = []
    for a in trace:
        if a["kind"] == "begin":
            editing = a["details"]["name"] == "editor-idle-off"
            keys = []
        if editing and a["kind"] == "key":
            keys.append(a["details"])
        if a["kind"] != "phase":
            continue
        result = dict(a["details"])
        name = result["name"]
        result["editor_edits"] = 0
        if editing:
            # End, backspace and replace the preceding digit, as driven by the harness.
            edits = (len(keys)+2)//3
            expected = [key for i in range(edits) for key in (35, 8, 49+i % 8)][2:]
            if not keys or keys != expected:
                raise ValueError(f"{name}: incorrect editor keystroke sequence")
            result["editor_edits"] = edits
            editing = False
        start = begun[name]
        result.update(perf(by[name]))
        result["sha"] = hashlib.sha256((run / (name + "-input.json")).read_bytes()).hexdigest().upper()
        if result["sha"] != start["sha256"]:
            raise ValueError(f"{name}: input SHA256 mismatch")
        result["restore"] = restored.get(name, {}).get("firstDrawMs")
        before, after = (read(run / "resident" / (str(result[k]) + ".json"))
                         for k in ("before", "after"))
        if after.get("video"):
            result.update(process_video_memory(after.get("video"), by[name], start["state"]["main"]["pid"]) or {})
        samples = after["samples"]
        result["unchanged"] = samples.get("unchanged")
        result["pcm_samples"] = sum(p[4] for p in samples["pcm"])
        result["initial_history"] = before["live"]["history"]["messages"]
        first = [(row[2] - row[1]) / 1000 for row in samples["pcm"]]
        jitter = [(row[2] - row[1]) / 1000 for row in samples["input"]]
        result.update(first=statistics.median(first) if first else None, first95=q(first, .95), first99=q(first, .99),
                      jitter95=q(jitter, .95), total=after["live"]["history"]["messages"])
        for key in ("received", "enqueued", "errors", "filtered", "no_voice"):
            result[key] = after["live"][key] - before["live"][key]
        result["history"] = result["total"] - before["live"]["history"]["messages"]
        result["drained"] = (not any(after[x] for x in ("playing", "busy", "pending", "old_open"))
                             and all(result[x] == result["expected"] for x in
                                     ("history", "received", "enqueued", "pcm"))
                             and [r[0] for r in samples["pcm"]] == [r[0] for r in samples["input"]]
                             and not samples["cancelled"] and not samples["faults"])
        for key in ("root", "child"):
            frames = samples[key]
            deltas = [(b[0] - a[0]) / 1000 for a, b in zip(frames, frames[1:])]
            result[key + "_p50"] = q(deltas, .5)
            result[key + "_p95"] = q(deltas, .95) if len(deltas) >= 20 else None
            result[key + "_p99"] = q(deltas, .99) if len(deltas) >= 100 else None
            result[key + "_draw95"] = q([(b - a) / 1000 for a, b in frames], .95)
        state, _, display = name.split("-")
        states = read(run / (name + "-states.json"))
        result["states"] = len(states)
        result["dpi"] = states[0]["main"]["dpi"]
        result["overlay_geometry"] = ([states[0]["overlay"]["dpi"], *states[0]["overlay"]["client"][2:]]
                                      if states[0]["overlay"] else None)
        result["state_gap_ms"] = max((b["ms"] - a["ms"] for a, b in zip(states, states[1:])), default=None)
        result["wrong"] = sum(
            s["main"]["iconic"] != (state == "min") or s["main"]["visible"] == (state == "tray")
            or s["peer"] != (state in ("beside", "covered", "min", "tray"))
            or (s["peer"] and not (s.get("placement") or {}).get("hwnd"))
            or (state in ("beside", "covered") and not (s.get("placement") or {}).get(state, False))
            or s["main"]["foreground"] != (state in ("lake", "editor"))
            or bool(s["overlay"]) != (display == "on")
            or bool(s["overlay"] and (not s["overlay"]["visible"] or
                    s["overlay"]["foreground"] or s["overlay"]["iconic"]))
            for s in states)
        result["run"] = run.parent.name
        result["binary"] = read(run.parent / "lake-test.json")["sha256"]
        yield result


def display(value):
    if value is None:
        return "—"
    return round(value, 3) if isinstance(value, float) else value


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("roots", nargs="+", type=Path)
    parser.add_argument("--json", type=Path)
    parser.add_argument("--keys", default="run name n span cpu rootCpu ws commit gpu dedicated shared "
                        "feed logic projections root child pcm first95 peak restore wrong drained")
    args = parser.parse_args()
    keys = args.keys.split()
    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    writer.writerow(keys)
    all_data = []
    for base in args.roots:
        for folder in ([base] if (base / "actions.jsonl").exists() else sorted(base.glob("run-*"))):
            for measurement in analyze(folder):
                writer.writerow(display(measurement[k]) for k in keys)
                all_data.append(measurement)
    if args.json:
        with args.json.open("x", encoding="utf8") as f:
            json.dump(all_data, f, ensure_ascii=False, indent=2, allow_nan=False)
    if not all_data:
        sys.exit("No completed phases")
