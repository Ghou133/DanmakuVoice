"""Join soak-resident with full-tree PDH samples. Use --pilot for short or legacy runs."""
import argparse
import importlib.util
import json
import sys
from collections import defaultdict
from pathlib import Path

sys.dont_write_bytecode = True


def sibling(name):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


ev = sibling("resident_evidence")
require = ev.require
metrics = sibling("summarize-resident")
active = sibling("active-intervals")


def diff(after, before):
    return None if after is None or before is None else after - before


def classify_rooms(events, plan, cycles, quick, bursts, duration, rest):
    """Keep every load. A rejected room never contributes to qualified time."""
    options = plan["options"] if plan else {}
    target = options.get("cycles", cycles)
    extra = options.get("extraRooms", 0)
    expected = dict(quick=quick, cycles=target, bursts=bursts, duration=duration, rest=rest)
    if extra:
        require(not quick and type(extra) is int and 1 <= extra <= 8 and target >= 6,
                "Invalid extension budget")
        expected["extraRooms"] = extra
    require(not plan or options == expected, "Unexpected soak plan")
    require(target <= cycles <= target + extra, "Room count outside plan")
    losses, rejected, receipts = [], set(), []
    for e in events:
        if e["kind"] == "soak-load" and (data := e["details"])["wrong"]:
            i = int(data["name"].split("-")[0][4:])
            require(extra and 1 <= i <= cycles and type(data["wrong"]) is int and data["wrong"] > 0,
                    "Unexpected state loss")
            rejected.add(i)
            losses.append(dict(cycle=i, name=data["name"], samples=data["wrong"]))
    require([e["details"] for e in events if e["kind"] == "soak-peer-loss"] == losses,
            "Missing or inconsistent interruption receipt")
    if extra:
        accepted = 0
        for i in range(1, cycles + 1):
            require(accepted < target, "Unexpected load after completion")
            accepted += int(i not in rejected)
            receipts.append(dict(cycle=i, rejected=i in rejected, accepted=accepted))
    require([e["details"] for e in events if e["kind"] == "soak-room"] == receipts
            and cycles - len(rejected) == target, "Incomplete uninterrupted room count")
    return sorted(rejected)


def check_rejected(states, state, overlay, pid, duration, count):
    """Only loss of the separate foreground peer can invalidate a replaceable room."""
    ev.check_application_windows(states, state, overlay, pid, duration)
    where = (states[0].get("placement") or {}).get("hwnd")
    require(state in ("tray", "min") and where and where != states[0]["main"]["hwnd"]
            and states[0]["peer"] is True and count > 0, "Invalid initial peer")
    losses = 0
    for s in states:
        if s["peer"] is False:
            require(s["placement"] is None, "Unexpected placement for absent peer")
            losses += 1
        else:
            require(s["peer"] is True and (s["placement"] or {}).get("hwnd") == where,
                    "Changed foreground peer")
    require(losses == count, "Wrong interruption count")


def report(base, pilot=False):
    runs = list(base.glob("run-*"))
    if len(runs) != 1:
        raise ValueError("one isolated invocation per directory")
    run = runs[0]
    events = list(metrics.records(run / "actions.jsonl"))
    complete = [a["details"] for a in events if a["kind"] == "soak-complete"]
    audit = ev.audit_run(run, events, "soak-resident.ps1", pilot)
    require(len(complete) == 1, "Missing or duplicate soak completion")
    plan = audit["plan"]
    quick = complete[0]["quick"]
    cycles = len([a for a in events if a["kind"] == "soak-load"]) // 4
    require(cycles >= 1, "No complete room")
    bursts, duration, rest = (4, 4, 3) if quick else (250, 151, 12)
    timeline = metrics.read(run / "events.json")
    require(timeline == [[150 + i*600, 10, 40] for i in range(bursts)], "Incorrect soak input")
    signature = ev.sha(run / "events.json")
    names = [f"room{i}-{stage}" for i in range(1, cycles+1)
             for stage in ("min-off", "tray-on", "min-on", "tray-off")]
    for action in ("soak-begin", "soak-load", "restore"):
        require([e["details"]["name"] for e in events if e["kind"] == action] == names,
                f"Unexpected {action} order or count")
    checkpoints = ["start-0"] + [s for i in range(1, cycles+1)
                                 for s in (f"full{i}-{40*bursts}", f"clean{i}-0")]
    require([e["details"]["phase"] for e in events if e["kind"] == "checkpoint"] == checkpoints,
            "Missing or unordered clean/full checkpoints")
    for a in events:
        if a["kind"] == "soak-begin":
            require(a["details"]["sha256"] == signature and a["details"]["expected"] == 10*bursts,
                    "Soak input count or SHA256 mismatch")
    rejected = classify_rooms(events, plan, cycles, quick, bursts, duration, rest)
    if not pilot:
        require(not quick and cycles - len(rejected) >= 6 and complete[0]["seconds"] >= 3600
                and complete[0]["messages"] == cycles*10000, "Short soak, use --pilot")
    rows = defaultdict(list)
    for row in metrics.records(run / "processes.jsonl"):
        rows[row["phase"]].append(row)
    restores = {a["details"]["name"]: a["details"]
                for a in events if a["kind"] == "restore"}
    hashes = {s: ev.sha(Path(__file__).with_name(s)) for s in
              ("summarize-soak.py", "active-intervals.py", "resident_evidence.py", "summarize-resident.py")}
    result = {"complete": complete[0], "binary": audit["binary"], "evidence": audit, "pilot": pilot,
              "analysis": hashes, "units": ev.UNITS, "rejected_rooms": rejected,
              "loads": [], "checkpoints": [], "growth": []}
    messages = 0
    last_number = 0
    clean = full = None
    session = None
    for evt in events:
        data = evt["details"]
        if evt["kind"] == "soak-load":
            name = data["name"]
            data["qualified"] = int(name.split("-")[0][4:]) not in rejected
            require(data["expected"] == data["pcm"] == 10*bursts,
                    f"{name}: state or count mismatch")
            before, after = [ev.reply(run, data[key]) for key in ("before", "after")]
            active.check_input(timeline, before, after, data["expected"])
            for k in ["received", "enqueued"]:
                require(after["live"][k] - before["live"][k] == data["pcm"], f"{name}: {k}")
            history = after["live"]["history"]
            require(history["messages"] - before["live"]["history"]["messages"] == data["pcm"]
                    and history["session_id"] == before["live"]["history"]["session_id"] == session
                    and not any(after["live"][k] for k in ("errors", "filtered", "no_voice")),
                    f"{name}: history, session or speech errors")
            samples = after["samples"]
            indices = [v[0] for v in samples["input"]]
            frames = samples["child"]
            require(indices == list(range(last_number + 1, last_number + 1 + data["pcm"])),
                    f"{name}: nonconsecutive input")
            last_number = indices[-1]
            messages += len(indices)
            latencies = [(v[2] - v[1]) / 1000 for v in samples["pcm"]]
            data.update(metrics.perf(rows[name]))
            if plan:
                data.update(metrics.process_video_memory(after.get("video"), rows[name], plan["pid"]) or {})
            _, state, display = name.split("-")
            overlay = display == "on"
            require(before["live"]["overlay"] == after["live"]["overlay"] == overlay
                    and len(frames) == data["child"] and len(samples["root"]) == data["root"]
                    and (not overlay or frames), f"{name}: missing or inconsistent callback")
            if not pilot:
                require(duration <= data["seconds"] <= duration + 2, f"{name}: duration mismatch")
                ev.coverage(data, duration, plan["pid"])
                states = metrics.read(run / (name + "-states.json"))
                mode = ev.display_mode(states)
                require(result.setdefault("display_mode", mode) == mode, "mode changed between loads")
                if data["wrong"]:
                    check_rejected(states, state, overlay, plan["pid"], duration, data["wrong"])
                else:
                    ev.states_ok(states, state, overlay, plan["pid"], duration)
                ev.restored(run, restores[name], history, plan["pid"])
            data.update(restore=restores[name]["firstDrawMs"],
                        pcm50=metrics.q(latencies, .5), pcm95=metrics.q(latencies, .95),
                        pcm99=metrics.q(latencies, .99),
                        frame95=metrics.q([(b[0] - a[0])/1000 for a, b in zip(frames, frames[1:])], .95))
            result["loads"].append(data)
        elif evt["kind"] == "checkpoint":
            name = data["phase"]
            # Discard the boundary interval, where the previous state may overlap.
            relevant = rows[name][1:] if len(rows[name]) > 2 else rows[name]
            if not pilot:
                mode = ev.display_mode([data["windows"]])
                require(result.setdefault("display_mode", mode) == mode, "mode changed at checkpoint")
            entry = metrics.perf(relevant)
            entry.update(phase=name, total=messages, room=data["room"], messages=data["messages"],
                         end_commit=data["commit"] / 2 ** 20, end_handles=data["handles"],
                         end_threads=data.get("threads"))
            now = ev.reply(run, data["id"])
            entry.update(dxgi_local=None, dxgi_nonlocal=None)
            if plan:
                entry.update(metrics.process_video_memory(now.get("video"), relevant, plan["pid"]) or {})
            history = now["live"]["history"]
            require(entry["messages"] == history["messages"] and data["total"] == messages
                    and history["room_id"] == data["room"] and data["windows"]["main"]["foreground"]
                    and not data["windows"]["overlay"] and not now["live"]["overlay"]
                    and not any(now[k] for k in ("pending", "playing", "busy", "old_open")),
                    f"{name}: unsettled checkpoint")
            if not pilot:
                ev.view(now, history)
                ev.coverage(entry, rest, plan["pid"], checkpoint=True)
            require((session == history["session_id"]) == bool(entry["messages"]),
                    f"{name}: unexpected session transition")
            session = history["session_id"]
            result["checkpoints"].append(entry)
            if entry["messages"]:
                full = entry
            else:
                if clean:
                    require(full and full["total"] == messages and full["room"] != entry["room"],
                            f"{name}: incomplete room turnover")
                    delta = dict(total=messages, interval=full["messages"])
                    for k in ["ws", "commit", "gpu", "dedicated", "shared", "dxgi_local", "dxgi_nonlocal", "handles",
                              "end_commit", "end_handles", "end_threads"]:
                        delta[k] = {"full_minus_prior_clean": diff(full[k], clean[k]),
                                    "clean_minus_full": diff(entry[k], full[k]),
                                    "clean_minus_prior_clean": diff(entry[k], clean[k])}
                    result["growth"].append(delta)
                clean = entry
    require(messages == complete[0]["messages"] and len(result["growth"]) == cycles,
            "Incomplete soak or missing checkpoints")
    valid = [r for r in result["loads"] if r["qualified"]]
    result["qualified_seconds"] = sum(r["seconds"] for r in valid)
    result["qualified_messages"] = sum(r["pcm"] for r in valid)
    if not pilot:
        require(result["qualified_seconds"] >= 3600 and result["qualified_messages"] >= 60000,
                "Insufficient uninterrupted load")
    clean_rows = [c for c in result["checkpoints"] if not c["messages"]]
    result["clean_trend"] = {}
    for k in ("ws", "commit", "dedicated", "shared", "dxgi_local", "dxgi_nonlocal", "handles", "end_commit", "end_handles", "end_threads"):
        levels = [c[k] for c in clean_rows]
        if None not in levels:
            result["clean_trend"][k] = dict(
                final_minus_start=levels[-1]-levels[0], final_minus_first_clean=levels[-1]-levels[1],
                rises_after_first_clean=sum(b > a for a, b in zip(levels[1:], levels[2:])),
                intervals_after_first_clean=len(levels)-2)
    return result


def write_table(rows, fields):
    print("\t".join(fields))
    for row in rows:
        print("\t".join(str(metrics.display(row[k])) for k in fields))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("root", type=Path)
    parser.add_argument("--json", type=Path)
    parser.add_argument("--pilot", action="store_true", help="exploratory, quick or legacy runs")
    args = parser.parse_args()
    summary = report(args.root, args.pilot)
    print("pilot" if args.pilot else "formal", summary["complete"])
    for warning in summary["evidence"]["warnings"]:
        print(warning)
    write_table(summary["loads"], "name qualified wrong span cpu ws commit gpu root child projections pcm pcm95 peak restore".split())
    write_table(summary["checkpoints"], "phase total n ws commit dedicated shared end_commit end_handles".split())
    if args.json:
        with args.json.open("x", encoding="utf8") as f:
            json.dump(summary, f, allow_nan=False, ensure_ascii=False, indent=2)
