"""Measure fixed regions in the 2x legacy/before/after pbuffer storyboard."""
import argparse
import hashlib
import json
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageStat

REGIONS = {
    "upper": (90, 328, 350, 461),
    "mirror": (90, 476, 350, 592),
    "near birds": (115, 114, 154, 145),
    "far bird": (540, 196, 572, 220),
    "orb": (700, 125, 890, 355),
}

def summarize(source, dest):
    dest.mkdir(parents=True, exist_ok=True)
    data = {"css_pixels": REGIONS, "device_scale": 2, "frames": []}
    shots = []
    baseline = source / "legacy"
    measurements = json.loads((baseline / "motion.json").read_text(encoding="utf8"))
    for row in measurements:
        state, ms = row["state"], row["ms"]
        name = f"{state}-{ms}.png"
        paths = [source / stage / name for stage in ("legacy", "before", "after")]
        images = []
        for path in paths:
            with Image.open(path) as image:
                assert image.size == (2080, 1480), path
                images.append(image.convert("RGB"))
        results = {}
        for key in (("near birds", "far bird") if state == "bird" else
                    ("orb",) if state == "transition" else ("upper", "mirror")):
            rect = tuple(v * 2 for v in REGIONS[key])
            crops = [img.crop(rect) for img in images]
            results[key] = [
                round(sum(ImageStat.Stat(ImageChops.difference(crops[0], c)).mean) / 3, 4)
                for c in crops[1:]
            ]
            # Representative native-pixel crops. Metrics always use the entire
            # named region including the pixels outside these illustrations.
            if (state, ms, key) in {("bird", 10325, "near birds"),
                    ("caption", 320, "upper"), ("caption", 2400, "mirror"),
                    ("transition", 475, "orb"), ("reduced", 100, "upper")}:
                shots.append((f"{state} {ms} ms / {key}", crops))
        data["frames"].append({"file": name, "mae_before_after": results,
                               "sha256_legacy_before_after": [
                                   hashlib.sha256(p.read_bytes()).hexdigest() for p in paths]})
    for stage in ("before", "after"):
        with Image.open(source/stage/"reduced-100.png") as a, Image.open(source/stage/"reduced-2400.png") as b:
            assert a.tobytes() == b.tobytes(), f"{stage} reduced frames changed"
    data["native_reduced_full_frame_identical_at_ms"] = [100, 2400]
    (dest / "metrics.json").write_text(json.dumps(data, indent=2) + "\n", encoding="utf8")
    width = max(c[0].width for _, c in shots)
    board = Image.new("RGB", (width * 3, sum(c[0].height + 30 for _, c in shots)), "#11131a")
    draw = ImageDraw.Draw(board)
    y = 0
    for label, crops in shots:
        for index, (stage, crop) in enumerate(zip(("Legacy", "Native before", "Native after"), crops)):
            draw.text((index*width + 4, y+6), f"{stage}  |  {label}", fill="white")
            board.paste(crop, (index*width, y+30))
        y += crops[0].height + 30
    board.save(dest / "storyboard.png")

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("dest", type=Path)
    args = parser.parse_args()
    summarize(args.source, args.dest)
