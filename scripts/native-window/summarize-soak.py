"""Join a soak-resident run with full-tree PDH samples. No external packages."""
import argparse
import importlib.util
import json
import sys
from collections import defaultdict
from pathlib import Path

sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("metrics", Path(__file__).with_name("summarize-resident.py"))
metrics = importlib.util.module_from_spec(spec)
spec.loader.exec_module(metrics)


def diff(after, before):
    return None if after is None or before is None else after - before


def report(base):
    runs = list(base.glob("run-*"))
    if len(runs) != 1:
        raise ValueError("one isolated invocation per directory")
    run = runs[0]
    events = list(metrics.records(run / "actions.jsonl"))
    complete = [a["details"] for a in events if a["kind"] == "soak-complete"]
    assert len(complete) == 1 and events[-1]["kind"] == "exit" and events[-1]["details"] == 0
    rows = defaultdict(list)
    for row in metrics.records(run / "processes.jsonl"):
        rows[row["phase"]].append(row)
    restores = {a["details"]["name"]: a["details"]["firstDrawMs"]
                for a in events if a["kind"] == "restore"}
    result = {"complete": complete[0], "binary": metrics.read(base / "lake-test.json")["sha256"],
              "loads": [], "checkpoints": [], "growth": []}
    messages = 0
    last_number = 0
    clean = full = None
    for evt in events:
        data = evt["details"]
        if evt["kind"] == "soak-load":
            name = data["name"]
            assert not data["wrong"] and data["expected"] == data["pcm"]
            before, after = [metrics.read(run / "resident" / f"{data[key]}.json")
                             for key in ("before", "after")]
            for k in ["received", "enqueued"]:
                assert after["live"][k] - before["live"][k] == data["pcm"]
            assert (after["live"]["history"]["messages"] - before["live"]["history"]["messages"]
                    == data["pcm"])
            assert not any(after[k] for k in ("busy", "playing", "pending", "old_open"))
            samples = after["samples"]
            indices = [v[0] for v in samples["input"]]
            frames = samples["child"]
            assert indices == list(range(last_number + 1, last_number + 1 + data["pcm"]))
            assert [v[0] for v in samples["pcm"] if v[4] > 0] == indices
            last_number = indices[-1]
            messages += len(indices)
            latencies = [(v[2] - v[1]) / 1000 for v in samples["pcm"]]
            data.update(metrics.perf(rows[name]))
            data.update(restore=restores.get(name),
                        pcm50=metrics.q(latencies, .5), pcm95=metrics.q(latencies, .95),
                        pcm99=metrics.q(latencies, .99),
                        frame95=metrics.q([(b[0] - a[0])/1000 for a, b in zip(frames, frames[1:])], .95))
            result["loads"].append(data)
        elif evt["kind"] == "checkpoint":
            name = data["phase"]
            # Discard the boundary interval, where the previous state may overlap.
            relevant = rows[name][1:] if len(rows[name]) > 2 else rows[name]
            entry = metrics.perf(relevant)
            entry.update(phase=name, total=messages, room=data["room"], messages=data["messages"],
                         end_commit=data["commit"] / 2 ** 20, end_handles=data["handles"])
            result["checkpoints"].append(entry)
            if entry["messages"]:
                full = entry
            else:
                if clean:
                    assert full["total"] == messages and full["room"] != entry["room"]
                    delta = dict(total=messages, interval=full["messages"])
                    for k in ["ws", "commit", "gpu", "dedicated", "shared", "handles", "end_commit", "end_handles"]:
                        delta[k] = {"full_minus_prior_clean": diff(full[k], clean[k]),
                                    "clean_minus_full": diff(entry[k], full[k]),
                                    "clean_minus_prior_clean": diff(entry[k], clean[k])}
                    result["growth"].append(delta)
                clean = entry
    assert messages == complete[0]["messages"] and len(result["growth"]) * 4 == len(result["loads"])
    return result


def write_table(rows, fields):
    print("\t".join(fields))
    for row in rows:
        print("\t".join(str(metrics.display(row[k])) for k in fields))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("root", type=Path)
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    summary = report(args.root)
    print(summary["complete"])
    write_table(summary["loads"], "name span cpu ws commit gpu root child projections pcm pcm95 peak restore".split())
    write_table(summary["checkpoints"], "phase total n ws commit dedicated shared end_commit end_handles".split())
    if args.json:
        with args.json.open("x", encoding="utf8") as f:
            json.dump(summary, f, allow_nan=False, ensure_ascii=False, indent=2)
