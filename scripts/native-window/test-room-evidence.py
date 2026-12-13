"""Negative controls for visible room navigation, including alternating stale buffers."""
import json
from pathlib import Path
import runpy
import tempfile
import unittest

verify = runpy.run_path(str(Path(__file__).with_name("verify-room-presentation.py")))["verify"]


class RoomPresentationTests(unittest.TestCase):
    def evidence(self, states=25, login=True, foreground=True):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        root.joinpath("lake-test.json").write_text("{}")
        run = root / "run-fixture"
        motion = run / "room"
        motion.mkdir(parents=True)
        button = dict(name="扫码登录", kind="Button", off=False, enabled=True, box=[240, 32, 96, 36])
        meta = dict(visible=True, iconic=False, foreground=True,
                    client=[0, 0, 400, 240], nodes=[button])
        run.joinpath("room.json").write_text(json.dumps(meta))
        rows = ["ms,width,height,time100ns,changed,frame,front,drifts,span,lakeDelta,textDelta,panelDelta"]
        with motion.joinpath("samples.bgra").open("wb") as images:
            for i in range(25):
                # The panel keeps changing outside the button, even when the
                # lake has frozen. Whole-frame deduplication alone would pass.
                buf = bytearray(100 * 60 * 4)
                buf[4 * (100 * 40 + 12)] = i % states
                buf[4 * (100 * 40 + 82)] = i
                if login:
                    for y in range(8, 17):
                        buf[4*(100*y+60):4*(100*y+84)] = b"\xe0" * 96
                images.write(buf)
                rows.append(f"{i*40},400,240,{i*400000},1,{i+1},{int(foreground)},0,220,1,0,1")
        motion.joinpath("frames.csv").write_text("\n".join(rows))
        return run

    def test_lake_and_room_are_both_presented(self):
        self.assertEqual(verify(self.evidence(), "room", 1000)["unique_lake"], 25)

    def test_automation_cannot_prove_the_room_page_was_shown(self):
        with self.assertRaisesRegex(ValueError, "not visible"):
            verify(self.evidence(login=False), "room", 1000)

    def test_static_and_alternating_lakes_fail_even_with_a_moving_panel(self):
        for states in (1, 2):
            with self.subTest(states=states), self.assertRaisesRegex(ValueError, "frozen"):
                verify(self.evidence(states=states), "room", 1000)

    def test_background_passes_are_not_foreground_evidence(self):
        with self.assertRaisesRegex(ValueError, "background"):
            verify(self.evidence(foreground=False), "room", 1000)


if __name__ == "__main__":
    unittest.main()
