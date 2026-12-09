"""Offline tests for the motion comparator; generated pixels, not screenshots."""

import json
from pathlib import Path
import runpy
import tempfile
import unittest

from PIL import Image


evaluate = runpy.run_path(str(Path(__file__).with_name("compare-motion.py")))["evaluate"]


class CompareMotionTest(unittest.TestCase):
    def test_fixed_2x_regions_and_triptych_without_resampling(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            ref, before, after = (root / name for name in ("legacy", "before", "after"))
            for folder in (ref, before, after):
                folder.mkdir()
            phase = 14_960
            native_frame = f"native-night-{phase}.png"
            (ref / "reference.json").write_text(
                json.dumps(
                    {
                        "dpr": 2,
                        "browser": "synthetic fixture (no browser)",
                        "frames": [{"ms": phase, "shot": "reference.png"}],
                    }
                ),
                encoding="utf-8",
            )
            width, height = 2_080, 1_480
            # Fixed reference path 174..550 × 50..160 in logical pixels.
            left, top, right, bottom = 348, 100, 1_100, 320
            comparison = [
                (ref / "reference.png", 0),
                (before / native_frame, 90),
                (after / native_frame, 30),
            ]
            for path, red in comparison:
                image = Image.new("RGB", (width, height))
                image.paste((red, 0, 0), (left, top, right, bottom))
                image.save(path)

            output = root / "output"
            report = evaluate(ref, before, after, output)
            self.assertEqual(report["dpr"], 2)
            zones = report["frames"][0]["regions"]
            self.assertEqual(zones["meteor_path"], {"before_8bit": 30.0, "after_8bit": 10.0})
            self.assertEqual(zones["light_path"], {"before_8bit": 0.0, "after_8bit": 0.0})
            crop_width = right - left
            crop_height = bottom - top
            self.assertAlmostEqual(
                zones["frame"]["before_8bit"], 30 * crop_width * crop_height / (width * height)
            )
            with Image.open(output / f"{phase}-meteor_path-legacy-before-after.png") as panel:
                self.assertEqual(panel.size, (3 * crop_width, crop_height))
                self.assertEqual(
                    [panel.getpixel((index * crop_width, 0)) for index in range(3)],
                    [(0, 0, 0), (90, 0, 0), (30, 0, 0)],
                )

            Image.new("RGB", (width + 1, height)).save(after / native_frame)
            rejected = root / "rejected"
            with self.assertRaisesRegex(ValueError, r"Geometry mismatch at 14960ms; no resizing allowed"):
                evaluate(ref, before, after, rejected)
            self.assertFalse((rejected / "metrics.json").exists())


if __name__ == "__main__":
    unittest.main()
