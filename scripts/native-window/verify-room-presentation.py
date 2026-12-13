"""Check compositor output in the isolated night room test, independently of UIA."""
import csv
import hashlib
import json
from pathlib import Path
import sys


def verify(run: Path, name: str, duration_ms: int) -> dict:
    if not (run.parent / "lake-test.json").is_file() or not name.isidentifier():
        raise ValueError("Missing project sandbox or invalid step")
    meta = json.loads((run / f"{name}.json").read_text(encoding="utf-8-sig"))
    if meta["iconic"] or not meta["visible"] or not meta["foreground"]:
        raise ValueError("Room was not in the foreground")
    # On this signed-out, dark fixture the filled login button is bright.
    # The same rectangle on the settings home page has no such button.
    button, = [n for n in meta["nodes"] if n["name"] == "扫码登录" and n["kind"] == "Button"]
    x, y, w, h = button["box"]
    width, height = meta["client"][2:]
    if button["off"] or not button["enabled"] or not (
            width / 2 < x < x + w <= width and 0 < y < y + h <= height):
        raise ValueError("Unexpected login button bounds")
    folder = run / name
    with (folder / "frames.csv").open(encoding="utf-8", newline="") as f:
        frames = list(csv.DictReader(f))
    # capture-overlay.cpp writes one BGRA sample per 4x4 square, only for
    # frames that differ from the preceding WGC buffer. Alternating stale
    # swap buffers can look like 60 fps, so count *unique* lake images too.
    cols, rows = width // 4, height // 4
    points = [4 * (j * cols + i)
              for j in range(int((y + h * .15) / 4), int((y + h * .85) / 4))
              for i in range(int((x + w * .1) / 4), int((x + w * .9) / 4))]
    if not points:
        raise ValueError("No button pixels")
    size = rows * cols * 4
    seen = set()
    times = []
    ratios = []
    last_time = -1
    with (folder / "samples.bgra").open("rb") as f:
        for frame in frames:
            stamp = int(frame["time100ns"])
            if (int(frame["width"]), int(frame["height"])) != (width, height) or (
                    stamp <= last_time or frame["front"] != "1" or int(frame["span"]) < 10):
                raise ValueError("Resized, out of order, background or blank WGC frame")
            last_time = stamp
            if frame["changed"] == "1":
                data = f.read(size)
                if len(data) != size:
                    raise ValueError("Incomplete WGC image")
                bright = sum(sum(data[k:k+3]) > 3 * 145 for k in points)
                ratios.append(bright / len(points))
                # Restrict the motion check to the lake. Exclude the mouse,
                # title bar, drawer, room status, clock and voice name.
                water = hashlib.sha256()
                for j in range(rows * 64 // 100, rows * 80 // 100):
                    start = j * cols * 4
                    water.update(data[start + 4 * 8:start + 4 * (cols // 3)])
                digest = water.digest()
                if digest not in seen:
                    seen.add(digest)
                    times.append(int(frame["ms"]))
            if int(frame["frame"]) != len(ratios):
                raise ValueError("Unexpected WGC frame index")
        if f.read(1):
            raise ValueError("Extra WGC image")
    boundaries = [0, *times, duration_ms]
    longest = max(b-a for a, b in zip(boundaries, boundaries[1:]))
    report = dict(stage=name, received=len(frames), images=len(ratios), unique_lake=len(times),
                  longest_ms=longest, min_button_fill=round(min(ratios, default=0), 3))
    print(json.dumps(report))
    if min(ratios, default=0) < .50:
        raise ValueError("The login button exists in UIA but is not visible in the actual frames")
    if len(times) < duration_ms * .015 or longest > 350:
        raise ValueError("The lake is frozen, stalled or reusing old frames")
    return report


if __name__ == "__main__":
    verify(Path(sys.argv[1]), sys.argv[2], int(sys.argv[3]))
