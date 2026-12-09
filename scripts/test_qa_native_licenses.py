"""Minimal locked archives, fabricated fonts/licenses. No Cargo cache or network required."""
import hashlib
import io
import json
from pathlib import Path
import tarfile
import tempfile
import tomllib
import unittest

from qa_native_licenses import EP_FONTS, app_materials, scan
from qa_native_graph import Inconclusive


class InventoryPinTests(unittest.TestCase):
    def test_open_materials_match_locked_archives(self):
        root = Path(__file__).resolve().parents[1]
        inventory = json.loads((root / "docs/native-license-materials.json").read_bytes())
        lock = tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))
        archives = {(row["name"], row["version"]): row["checksum"]
                    for row in lock["package"] if row.get("source", "").startswith("registry+")}
        seen = set()
        for row in inventory["open_materials"]:
            identity = row["name"], row["version"]
            with self.subTest(package=identity):
                self.assertNotIn(identity, seen)
                seen.add(identity)
                self.assertEqual(row["archive_sha256"], archives[identity])
                self.assertRegex(row["archive_vcs_revision"], r"^[0-9a-f]{40}$")


class ArchiveTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.base = Path(self.temp.name)
        self.archive = self.base/"fixture.crate"

    def pack(self, files, package="fixture", version="0.1.0"):
        with tarfile.open(self.archive, "w:gz") as t:
            for name, content in files.items():
                ti = tarfile.TarInfo(f"{package}-{version}/{name}")
                ti.size = len(content)
                t.addfile(ti, io.BytesIO(content))
        return hashlib.sha256(self.archive.read_bytes()).hexdigest()

    def test_original_license_and_notice_bytes_not_spdx_alone(self):
        digest = self.pack({"LICENSE-MIT":b"license","vendor/NOTICE":b"credit"})
        notices, full, _, issues, _ = scan(self.archive,"fixture","0.1.0",digest)
        self.assertTrue(full)
        self.assertEqual(issues, [])
        self.assertEqual(notices["vendor/NOTICE"],hashlib.sha256(b"credit").hexdigest())
        with self.assertRaisesRegex(ValueError,"digest mismatch"):
            scan(self.archive,"fixture","0.1.0","0"*64)

    def test_readme_or_font_only_is_not_a_root_license(self):
        digest = self.pack({"README.md":b"SPDX: MIT","fonts/OFL.txt":b"sub-licence"})
        self.assertFalse(scan(self.archive,"fixture","0.1.0",digest)[1])
        digest = self.pack({"legals/terms.md":b"explicit license-file"})
        self.assertTrue(scan(self.archive,"fixture","0.1.0",digest,"legals/terms.md")[1])

    def test_default_fonts_require_all_four_fonts_and_notices_individually(self):
        package = "epaint_default_fonts"
        files = {name:b"fixture" for name in [*EP_FONTS, *EP_FONTS.values()]}
        digest = self.pack(files,package)
        result = scan(self.archive,package,"0.1.0",digest)
        self.assertEqual(result[3], [])
        self.assertEqual(result[4]["fonts/Ubuntu-Light.ttf"], hashlib.sha256(b"fixture").hexdigest())
        del files["fonts/UFL.txt"]
        del files["fonts/Hack-Regular.ttf"]
        digest = self.pack(files,package)
        issues = scan(self.archive,package,"0.1.0",digest)[3]
        self.assertEqual(issues, ["missing archive member fonts/Hack-Regular.ttf","missing archive member fonts/UFL.txt"])

    def test_embedded_notice_is_checked_but_not_a_root_license(self):
        package, version = "accesskit", "0.24.1"
        body = b"original header LICENSE-APACHE LICENSE-MIT LICENSE.chromium"
        expected = hashlib.sha256(body).hexdigest()
        digest = self.pack({"src/lib.rs":body},package,version)
        _, full, _, issues, extras = scan(self.archive,package,version,digest)
        self.assertFalse(full)
        self.assertEqual(issues, [])
        self.assertEqual(extras, {"src/lib.rs":expected})
        digest = self.pack({"src/lib.rs":b"truncated header"},package,version)
        with self.assertRaisesRegex(ValueError, "notice content mismatch"):
            scan(self.archive,package,version,digest)
        digest = self.pack({"Cargo.toml":b"not the header"},package,version)
        result = scan(self.archive,package,version,digest)
        self.assertEqual(result[3], ["missing embedded notice member src/lib.rs"])

    def test_missing_project_font_material_is_not_a_pass(self):
        with self.assertRaises(Inconclusive):
            app_materials(self.base)


if __name__ == "__main__":
    unittest.main()
