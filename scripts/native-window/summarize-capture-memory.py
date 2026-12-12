"""Join each capture toggle to its own DXGI and PDH readings. No other PIDs."""
import argparse
import json
import runpy
from pathlib import Path

checks = runpy.run_path(str(Path(__file__).with_name("compare-resident.py")))
ev, metrics, require = checks["ev"], checks["metrics"], checks["require"]


def analyze(root):
    run, = root.glob("run-*")
    events = list(metrics.records(run / "actions.jsonl"))
    audit = ev.audit_run(run, events, "measure-capture-memory.ps1", False)
    plan = audit["plan"]
    pid = plan["pid"]
    options = plan["options"]
    points = [a["details"] for a in events if a["kind"] == "memory"]
    expected = ["initial"]
    for i in range(1, options["cycles"]+1):
        expected.extend((f"on{i}", f"off{i}"))
    require([p["phase"] for p in points] == expected+["rest"], "Missing or reordered cycle")
    mode = ev.display_mode([p["state"] for p in points])
    samples = list(metrics.records(run / "processes.jsonl"))
    rows = []
    for p in points:
        tag, state = p["phase"], p["state"]
        main = state["main"]
        require(main["pid"] == p["pid"] == pid and main["foreground"] and main["visible"]
                and not main["iconic"] and main["dpi"] == points[0]["state"]["main"]["dpi"]
                and main["hwnd"] == points[0]["state"]["main"]["hwnd"], f"{tag}: main state")
        enabled = tag.startswith("on") and not options["settingsOnly"]
        child = state["overlay"]
        require(bool(child) == enabled and (not child or (child["visible"] and not child["iconic"]
                and not child["foreground"] and child["pid"] == pid and child["owner"]
                and child["client"][2:] == [1920, 1080])), f"{tag}: output state")
        span = [r for r in samples if r["phase"] == tag]
        require(span, f"{tag}: no samples")
        usage = metrics.process_video_memory(p["video"], span, pid)
        require(usage and (not rows or usage["dxgi_luid"] == rows[0]["dxgi_luid"]),
                f"{tag}: missing or changed adapter")
        endpoint = metrics.perf(span[-1:])
        require(endpoint["main_pids"] == [pid] and not endpoint["invalid_counters"]
                and endpoint["dedicated"] is not None and endpoint["shared"] is not None,
                f"{tag}: invalid PDH readings")
        rows.append(dict(phase=tag, **usage, dedicated=endpoint["dedicated"], shared=endpoint["shared"],
                         ws=endpoint["ws"], commit=endpoint["commit"], handles=p["handles"]))
    return dict(evidence=audit, mode=mode, rows=rows, units=ev.UNITS)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("root", type=Path)
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    result = analyze(args.root)
    keys = ("phase", "dedicated", "dxgi_local", "shared", "dxgi_nonlocal", "ws", "commit", "handles")
    print(*keys, sep="\t")
    for row in result["rows"]:
        print(*(metrics.display(row[k]) for k in keys), sep="\t")
    if args.json:
        with args.json.open("x", encoding="utf8") as f:
            json.dump(result, f, indent=2, allow_nan=False)
