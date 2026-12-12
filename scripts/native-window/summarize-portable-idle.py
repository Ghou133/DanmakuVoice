"""Check ordinary empty-profile measurements, never a Bench or legacy executable.

For --paired supply six chronological runs of the same scene. Compare
StartingPoint (afcc1c7) and Account with AB BA AB. A Direct shipping launch
is checked separately, with the same metrics and no synthetic feed.
"""
import argparse
import json
import runpy
from pathlib import Path

bench = runpy.run_path(str(Path(__file__).with_name("compare-resident.py")))
ev, metrics, require = (bench[k] for k in ("ev", "metrics", "require"))
SCENES = ("lake", "editor", "min", "tray", "min-overlay", "tray-overlay")


def validate(folder, pilot=False):
    runs = list(folder.glob("run-*"))
    require(len(runs) == 1, f"{folder}: expected one process")
    run = runs[0]
    trace = list(metrics.records(run / "actions.jsonl"))
    audit = ev.audit_run(run, trace, "measure-portable-idle.ps1", pilot)
    plan = audit["plan"]
    opt = plan["options"]
    entry, name = opt["entry"], opt["scene"]
    duration, warmup = opt["duration"], opt["warmup"]
    require(name in SCENES and 8 <= duration <= 180 and (pilot or duration >= 72) and 3 <= warmup <= 30,
            f"{folder}: expected a full scene and warmup")
    overlay = name.endswith("-overlay")
    require(not overlay or entry != "StartingPoint", "original overlay is not equivalent")
    state = name.split("-")[0]
    pid = plan["pid"]

    def entries(kind):
        return [e for e in trace if e["kind"] == kind]

    def event(kind):
        found = entries(kind)
        require(len(found) == 1, f"{folder}: missing or duplicated {kind}")
        return found[0]

    first = event("initial")["details"]
    require(not first["modules"] and not first["authWindow"] and not entries("interrupted"),
            f"{folder}: unexpected host or focus interruption")
    start, wait, end = event("begin"), event("idle-warmup"), event("measured")
    seconds = end["details"]["seconds"]
    require(start["details"]["name"] == wait["details"] == end["details"]["name"] == name
            and start["ms"] - wait["ms"] >= warmup * 1000 - 20 and duration <= seconds <= duration + 1
            and abs(end["ms"] - start["ms"] - seconds * 1000) <= 800,
            f"{folder}: phase mismatch")
    clicks = entries("click")
    require(clicks and all(e["details"]["foreground"] and not start["ms"] <= e["ms"] <= end["ms"]
                           for e in clicks), f"{folder}: unexpected input or focus")
    labels = [e["details"]["label"] for e in clicks if e["ms"] < wait["ms"]]
    expected = ["进入湖面，下次直接打开"]
    if state == "editor":
        expected.extend(["设置", "播报规则"])
        if entry != "StartingPoint":
            expected.append("播报哪些消息")
        expected.append("礼物最低金额（元）")
        require([s["details"] for s in entries("editor-focus")] == [True, True],
                f"{folder}: lost editor")
    if overlay:
        expected.extend(["设置", "OBS 叠加层", "打开透明窗", "关闭设置"])
        require(clicks[-1]["details"]["label"] == "关闭透明窗", f"{folder}: missing shutdown")
    require(expected == labels, f"{folder}: unverified setup {labels}")

    pixels = entries("client-check")
    require(len(pixels) == 2 and pixels[0]["ms"] < wait["ms"] and pixels[1]["ms"] > end["ms"],
            f"{folder}: missing pre/post images or capture during measurement")
    states = ev.read(run / (name+"-states.json"))
    ev.states_ok(states, state, overlay, pid, seconds)
    require(start["details"]["state"] == states[0], f"{folder}: wrong first state")
    window = states[0]["main"]
    images = {}
    for key, record in zip(("before", "after"), pixels):
        proof = record["details"]
        view = proof["view"]
        images[key] = ev.sha(run / (key + ".png"))
        require(key == proof["name"] and images[key] == proof["hash"] and view["visible"]
                and view["foreground"] and not view["iconic"] and view["pid"] == pid
                and view["hwnd"] == window["hwnd"] and view["dpi"] == window["dpi"]
                and view["client"][2:] == [round(i*window["dpi"]/96) for i in (1040, 740)],
                f"{folder}: changed client {key}")
    records = [r for r in metrics.records(run / "processes.jsonl") if r["phase"] == name]
    require(records, f"{folder}: no measured samples")
    row = metrics.perf(records)
    row.update(name=name, seconds=seconds, warmup=warmup, states=len(states),
               entry=entry, binary=audit["binary"], directory=folder.name, dpi=window["dpi"], display_mode=ev.display_mode(states, pilot),
               images=images, start=trace[0]["utc"], end=trace[-1]["utc"],
               rootCpu=end["details"]["rootCpu"],
               retry=sum(r.get("gpuRetry") is not None for r in records))
    if not pilot:
        ev.coverage(row, duration, pid)
        require(row["tree_max"] == 1, f"{folder}: unexpected helper process")
    return row, audit


def paired(rows, audits):
    require(len(rows) == len(audits) == 6 and [r["entry"] for r in rows] ==
            ["StartingPoint", "Account", "Account", "StartingPoint", "StartingPoint", "Account"],
            "provide three pairs in AB BA AB order")
    require(all(a["end"] < b["start"] for a, b in zip(rows, rows[1:])), "trial order or overlap")
    require(len({(r["dpi"], r["display_mode"], r["name"], r["warmup"]) for r in rows}) == 1 and
            len({(a["plan"]["options"]["duration"], a["plan"]["options"]["imageAudit"])
                 for a in audits}) == 1 and
            all(a["plan"]["scripts"] == audits[0]["plan"]["scripts"] for a in audits),
            "changed conditions or drivers")
    variants = [[r for r in rows if r["entry"] == entry] for entry in ("StartingPoint", "Account")]
    require(len({r["binary"] for r in rows}) == 2 and
            all(len({r["binary"] for r in group}) == 1 for group in variants),
            "expected two stable binaries")
    return {k: bench["delta"](*[[r[k] for r in group] for group in variants]) for k in ev.METRICS}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folders", type=Path, nargs="+")
    parser.add_argument("--pilot", action="store_true")
    parser.add_argument("--paired", action="store_true")
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    rows, audits = map(list, zip(*(validate(f, args.pilot) for f in args.folders)))
    output = dict(rows=rows, evidence=audits, pilot=args.pilot, units=ev.UNITS)
    if args.paired:
        require(not args.pilot, "pilot runs cannot certify a pair")
        output["comparison"] = paired(rows, audits)
    for row in rows:
        print(row["directory"], row["entry"], row["name"], *(metrics.display(row[k]) for k in ev.METRICS))
    if args.json:
        with args.json.open("x", encoding="utf8") as f:
            json.dump(output, f, ensure_ascii=False, allow_nan=False, indent=2)
