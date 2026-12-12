"""Shared offline checks for the isolated QA process. No sampling or app calls."""
import hashlib
import json
import math
from pathlib import Path, PureWindowsPath


METRICS = ("cpu", "ws", "commit", "handles", "gpu", "dedicated", "shared")
UNITS = {
    "cpu": "sum of process CPU percentages, 100 = one logical core",
    "ws": "private working set MiB",
    "commit": "private bytes MiB",
    "gpu": "busiest PDH engine percentage per sample after summing matching process engines",
    "dedicated": "dedicated GPU memory MiB",
    "shared": "shared GPU memory MiB",
    "dxgi_local": "root process DXGI local CurrentUsage MiB after measurement, one matched adapter/node",
    "dxgi_nonlocal": "root process DXGI non-local CurrentUsage MiB after measurement, one matched adapter/node",
    "callbacks": "UI callback times in ms, not presentation or scanout",
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(path):
    digest = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest().upper()


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def reply(run, number):
    require(type(number) is int and number > 0, "invalid resident command ID")
    result = read(run / "resident" / f"{number}.json")
    require(result["id"] == number and not result.get("error") and not result["live"]["device"]
            and not result["live"]["web"], f"{run}: failed or non-isolated command {number}")
    return result


def audit_run(run, trace, entry, pilot):
    """Use the local copy only. Never follow the absolute EXE path from a report."""
    require(trace and trace[-1]["kind"] == "exit" and trace[-1]["details"] == 0
            and sum(e["kind"] == "complete" for e in trace) == 1
            and not any(e["kind"] in ("forced-test-cleanup", "failed") for e in trace),
            f"{run}: incomplete run")
    plans = [e["details"] for e in trace if e["kind"] == "resident-plan"]
    require(len(plans) == 1 or (pilot and not plans), f"{run}: missing or duplicate resident plan")
    plan = plans[0] if plans else None
    proof = read(run.parent / "lake-test.json")
    exe = PureWindowsPath(proof["file"]).name
    expected_mode = "Bench"
    if entry == "measure-portable-idle.ps1":
        route = plan["options"]["entry"] if plan else None
        require(route in ("Direct", "StartingPoint", "Account"), f"{run}: missing portable route")
        expected_mode = "Direct" if route == "Direct" else "Account"
    require(proof["mode"] == expected_mode and exe.lower().endswith(".exe") and ":" not in exe,
            f"{run}: expected isolated {expected_mode} EXE")
    binary = run.parent / "app" / exe
    warnings = []
    if binary.is_file() and binary.resolve().parent == run.parent.resolve() / "app":
        require(sha(binary) == proof["sha256"], f"{run}: executable SHA256 mismatch")
    else:
        require(pilot, f"{run}: missing isolated executable")
        warnings.append("missing isolated executable, recorded SHA256 only")
    if plan:
        drivers = {entry, "window.ps1", "resident.ps1", "resident-sampling.ps1", "foreground-peer.ps1",
                   "../sample-native-performance.ps1", "../native-process-memory.ps1", "../native-process-tree.ps1"}
        require(plan["schema"] == 1 and plan["entry"] == entry and plan["executable"] == exe
                and plan["binary"] == proof["sha256"] and set(plan["scripts"]) == drivers
                and all(len(v) == 64 and int(v, 16) >= 0 for v in plan["scripts"].values()),
                f"{run}: invalid resident plan or executable identity")
    else:
        warnings.append("legacy run, missing plan, driver hashes and root UI readback")
    # Commit the raw files used for this report to a stable, relative-name digest.
    files = [run.parent / "lake-test.json", run / "actions.jsonl", run / "processes.jsonl"]
    files += list(run.glob("*-states.json")) + list(run.glob("*-input.json"))
    files += [p for p in (run / "resident").glob("*.json") if p.stem.isdecimal()]
    if entry == "soak-resident.ps1":
        files.append(run / "events.json")
    hashes = {p.relative_to(run.parent).as_posix(): sha(p) for p in files}
    digest = hashlib.sha256(json.dumps(hashes, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
    return dict(run=run.parent.name, directory=run.name, binary=proof["sha256"], plan=plan,
                warnings=warnings, raw_sha256=digest.upper(), files=hashes)


def coverage(row, duration, pid, checkpoint=False):
    """Dense PDH cadence is about two seconds. Require complete measured rows."""
    n = row["n"]
    label = row.get("name", row.get("phase"))
    require(not row["invalid_counters"], f"{label}: invalid PDH values")
    require(n >= (2 if checkpoint else math.ceil(duration / 3)) and row["main_pids"] == [pid]
            and row["span"] >= (1 if checkpoint else max(60, duration - 9))
            and row["max_gap"] <= 6, f"{label}: sparse sampler, wrong process or short span")
    for key in METRICS:
        # The first CPU delta straddles the phase boundary.
        count = n - int(key == "cpu")
        require(row[key + "_n"] == count, f"{label}: incomplete {key} ({row[key + '_n']}/{count})")


def view(snapshot, history, since=0):
    ui = snapshot.get("ui")
    require(ui and ui["at_us"] >= since and history["session_id"] and snapshot["live"]["running"]
            and snapshot["live"]["room"] == history["room_id"]
            and all(snapshot["live"]["history"][k] == ui[k] == history[k]
                    for k in ("session_id", "messages", "room_id"))
            and ui["last_sequence"] == (history["messages"] or None),
            f"command {snapshot['id']}: stale or missing root UI readback")


def restored(run, event, history, pid):
    main = event["main"]
    before, after = (reply(run, event[k]) for k in ("before", "after"))
    start = before["now_us"] + event["utc"] - before["utc_us"]
    first = next((end for t, end in after["samples"]["root"] if t >= start), None)
    require(main["pid"] == pid and main["foreground"] and main["visible"] and not main["iconic"]
            and first is not None and first >= start
            and abs(event["firstDrawMs"] - (first-start) / 1000) < .001,
            f"{event['name']}: invalid restore time or focus")
    view(after, history, start)


def display_mode(states, pilot=False):
    """Verify the configured mode separately from measured frame delivery."""
    require(states, "missing window states")
    mode = states[0].get("displayMode")
    if pilot and all("displayMode" not in s for s in states):
        return None
    require(isinstance(mode, list) and len(mode) == 3
            and all(type(x) is int and x > 1 for x in mode)
            and all(s.get("displayMode") == mode for s in states),
            "missing or changing primary display mode")
    return f"{mode[0]}x{mode[1]}@{mode[2]}"


def states_ok(states, state, overlay, pid, seconds):
    """Recheck every stored HWND state, including the independently visible child."""
    check_application_windows(states, state, overlay, pid, seconds)
    first = states[0]["main"]
    peer = state in ("covered", "beside", "min", "tray")
    where = (states[0].get("placement") or {}).get("hwnd")
    if peer:
        require(bool(where) and where != first["hwnd"], f"{state}: missing foreground peer")
    for s in states:
        require(s["peer"] == peer
                and (not peer or (s.get("placement") or {}).get("hwnd") == where)
                and (state not in ("covered", "beside") or s["placement"][state]),
                f"{state}: foreground peer mismatch")


def check_application_windows(states, state, overlay, pid, seconds):
    """Mandatory even for independent, discarded foreground interruptions."""
    first = states[0]["main"]
    dpi = first["dpi"]
    child = states[0]["overlay"]
    times = [s["ms"] for s in states]
    require(times[-1] - times[0] >= seconds * 1000 - 1000
            and all(0 <= b-a <= 1800 for a, b in zip(times, times[1:])), f"{state}: state sampling gap")
    for s in states:
        root = s["main"]
        require(root["pid"] == pid and root["hwnd"] == first["hwnd"] and root["dpi"] == dpi
                and root["iconic"] == (state == "min") and root["visible"] == (state != "tray")
                and root["foreground"] == (state in ("lake", "editor"))
                and (state == "min" or root["client"][2:] == [round(i*dpi/96) for i in (1040, 740)]),
                f"{state}: root state mismatch")
        current = s["overlay"]
        require(bool(current) == overlay and (not overlay or
                (current["pid"] == pid and current["visible"] and not current["iconic"]
                 and not current["foreground"] and current["hwnd"] == child["hwnd"]
                 and current["dpi"] == child["dpi"] and current["client"] == child["client"]
                 and min(current["client"][2:]) > 0)), f"{state}: overlay state mismatch")
