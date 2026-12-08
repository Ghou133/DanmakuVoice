"""Compare same-phase app-only frames from the original CSS and two native builds."""
import argparse
import json
from pathlib import Path

from PIL import Image, ImageChops, ImageStat

# Fixed in the reference 1040x740 composition. No search, scaling, or alignment.
REGIONS = {
    "meteor_path": (174, 50, 550, 160),
    "light_path": (722, 478, 858, 738),
    "light_path_top": (722, 478, 858, 518),
    "ripple_one": (343, 524, 598, 600),
    "ripple_three": (431, 657, 692, 724),
}

def evaluate(ref, pre, post, out):
    root = json.loads((ref / "reference.json").read_text(encoding="utf-8"))
    out.mkdir(parents=True, exist_ok=True)
    def read_rgb(file):
        with Image.open(file) as image:
            return image.convert("RGB")
    stats = []
    for frame in root["frames"]:
        t = frame["ms"]
        paths = [ref / frame["shot"], *(p / f"native-night-{t}.png" for p in [pre, post])]
        a, b, c = [read_rgb(p) for p in paths]
        dpr = root["dpr"]
        if a.size != b.size or a.size != c.size or a.size != (1040 * dpr, 740 * dpr):
            raise ValueError(f"Geometry mismatch at {t}ms; no resizing allowed: {a.size}, {b.size}, {c.size}")
        diffs = [ImageChops.difference(a, b), ImageChops.difference(a, c)]
        def score(diff, box):
            return sum(ImageStat.Stat(diff.crop(box)).mean) / 3
        boxes = {"frame": (0, 0, *a.size)} | {k: tuple(round(x * dpr) for x in v) for k, v in REGIONS.items()}
        zones = {k: {stage: score(diff, v) for stage, diff in zip(["before_8bit", "after_8bit"], diffs)} for k, v in boxes.items()}
        for k, box in boxes.items():
            if k == "frame":
                continue
            img = Image.new("RGB", ((box[2] - box[0]) * 3, box[3] - box[1]))
            for i, raw in enumerate([a, b, c]):
                img.paste(raw.crop(box), (img.width // 3 * i, 0))
            img.save(out / f"{t}-{k}-legacy-before-after.png")
        stats.append({"ms": t, "regions": zones})
    report = {"kind": "legacy-css-and-native-actual-framebuffer-motion", "dpr": root["dpr"],
              "reference_browser": root["browser"], "frames": stats}
    (out / "metrics.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    return report

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ["reference_dir", "native_before_dir", "native_after_dir", "output_dir"]:
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    data = evaluate(args.reference_dir, args.native_before_dir, args.native_after_dir, args.output_dir)
    for frame in data["frames"]:
        print(f'{frame["ms"]:5}ms ' + " | ".join(
            f'{name}: {m["before_8bit"]:.3f} -> {m["after_8bit"]:.3f}'
            for name, m in frame["regions"].items()))
