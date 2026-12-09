import struct
import tempfile
import unittest
from pathlib import Path

from qa_native_assets import inspect, read_source


def fixture(payload=b"prefix-WOFF-fixture-tail", *, virtual=None, flags=0x40000040, trailer=b""):
    image = bytearray(0x200)
    image[:2] = b"MZ"
    pe = 0x80
    struct.pack_into("<I", image, 0x3c, pe)
    image[pe:pe + 4] = b"PE\0\0"
    struct.pack_into("<HH", image, pe + 4, 0x8664, 1)
    struct.pack_into("<H", image, pe + 20, 240)
    opt = pe + 24
    struct.pack_into("<H", image, opt, 0x20b)
    struct.pack_into("<I", image, opt + 56, 0x2000)
    struct.pack_into("<I", image, opt + 60, 0x200)
    struct.pack_into("<H", image, opt + 68, 2)
    sec = opt + 240
    image[sec:sec + 8] = b".rdata\0\0"
    extent = len(payload) if virtual is None else virtual
    struct.pack_into("<4I", image, sec + 8, extent, 0x1000, len(payload), 0x200)
    struct.pack_into("<I", image, sec + 36, flags)
    return bytes(image) + payload + trailer


class NativeAssetTests(unittest.TestCase):
    def test_content_aliases_can_be_coalesced_by_linker(self):
        result = inspect(fixture(), {"medium": b"WOFF-fixture", "bold": b"WOFF-fixture"})
        self.assertTrue(result["match"])
        self.assertEqual(len(result["assets"]), 1)
        self.assertEqual(result["assets"][0]["source_paths"], ["medium", "bold"])
        self.assertEqual(result["assets"][0]["rdata_file_offset"], 0x207)

    def test_mutated_payload_refuses_even_when_other_asset_matches(self):
        result = inspect(fixture(), {"wrong": b"WOFF-fixturX", "other": b"prefix-"})
        self.assertFalse(result["match"])
        self.assertIsNone(result["assets"][0]["rdata_file_offset"])

    def test_overlay_and_padding_not_loaded(self):
        for image in (fixture(b"other", trailer=b"required"),
                      fixture(b"other-required", virtual=5),
                      fixture(b"req", trailer=b"uired")):
            with self.subTest(image=image[-20:]):
                self.assertFalse(inspect(image, {"font": b"required"})["match"])

    def test_unreadable_or_writable_or_discardable_section_inconclusive(self):
        for flags in (0x40, 0xc0000040, 0x60000040, 0x42000040):
            with self.subTest(flags=flags), self.assertRaisesRegex(ValueError, "read-only"):
                inspect(fixture(flags=flags), {"font": b"WOFF"})

    def test_invalid_source_ref_is_not_worktree_fallback(self):
        with tempfile.TemporaryDirectory() as tmp:
            for ref in ("HEAD", "0" * 40):
                with self.assertRaises(ValueError):
                    read_source(Path(tmp), ref)

    def test_unmapped_section_rejected_even_if_bytes_exist(self):
        raw = bytearray(fixture())
        struct.pack_into("<I", raw, 0x80 + 24 + 56, 0x1000)
        with self.assertRaisesRegex(ValueError, "outside mapped"):
            inspect(raw, {"font": b"WOFF"})

    def test_truncated_image_inconclusive(self):
        for size in (0, 63, 130, 511, len(fixture()) - 1):
            with self.subTest(size=size), self.assertRaises(ValueError):
                inspect(fixture()[:size], {"font": b"WOFF"})


if __name__ == "__main__":
    unittest.main()
