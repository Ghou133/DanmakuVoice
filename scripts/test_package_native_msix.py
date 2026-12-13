"""Negative controls for the native submission allowlist and source binding."""
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from xml.etree import ElementTree as ET
from zipfile import ZipFile

import package_native_msix as native


class NativeMsixTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.files = {name: name.encode() for name in native.BINS}
        self.files["AppxManifest.xml"] = b"test manifest"
        self.commit = "2" * 40

    def test_original_application_and_startup_identity(self):
        source = native.msix.ROOT / "packaging/store-identity.json"
        identity = json.loads(source.read_bytes())
        self.assertEqual(identity["store_id"], native.PRODUCT)
        self.assertEqual(identity["package_family_name"], native.FAMILY)
        family = native.msix.ROOT / "crates/desktop/src/native_profile/migration.rs"
        self.assertIn('FAMILY: &str = "' + native.FAMILY + '"', family.read_text(encoding="utf-8"))
        root = ET.fromstring(native.msix.manifest(identity, "0.4.0"))
        props = root.find("{*}Identity")
        self.assertEqual(props.attrib, {"Name": "CurePirsm.334999D231AD4",
                                       "Publisher": "CN=1049AC53-C23A-44DB-89F9-D37EC0C2B00A",
                                       "Version": "1.4.0.0", "ProcessorArchitecture": "x64"})
        apps = root.findall(".//{*}Application")
        self.assertEqual([(a.get("Id"), a.get("Executable")) for a in apps], [("App", native.EXE)])
        self.assertEqual(root.find(".//{*}StartupTask").get("TaskId"), "DanmakuVoiceStartup")
        self.assertEqual(root.find(".//{*}Extension").get("Executable"), native.EXE)
        self.assertEqual(root.find(".//{*}StartupTask").get("Enabled"), "false")

    def test_only_three_expected_binaries_and_no_profiles_or_launchers(self):
        native.check_files(self.files)
        for name in ("extra.exe", "wrong.dll", "test.CMD", "trial.ps1", "data.sqlite3",
                     "a/../z", "AppxManifest.XML", "data.pdb"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                native.check_files({**self.files, name: b"unexpected"})
        for name in native.BINS:
            with self.subTest(name=name), self.assertRaises(ValueError):
                native.check_files({key: value for key, value in self.files.items() if key != name})

    def test_runtime_binds_auth_dll_exe_and_decoder_to_the_exact_commit(self):
        digest = native.msix.digest
        audit = dict(result="verified", source_commit=self.commit, target=native.runtime.TARGET,
                     qa_trial_markers_absent=True)
        for key, file in (("exe", native.runtime.EXE), ("auth_dll", native.runtime.AUTH)):
            (self.root / file).write_bytes(file.encode())
            audit[key] = dict(file=file, sha256=digest(file.encode()))
        with patch.object(native.msix, "FFMPEG_SHA256", digest(b"decoder")):
            def assemble(ref=self.commit, decoder=b"decoder"):
                return native.app_files(lambda _: decoder, self.root, audit, ref)
            self.assertEqual(set(assemble()), native.BINS)
            self.assertEqual(assemble()[native.EXE], native.runtime.EXE.encode())
            with self.assertRaises(ValueError):
                assemble("3" * 40)
            with self.assertRaises(ValueError):
                assemble(decoder=b"different")
            for name in (native.runtime.EXE, native.runtime.AUTH):
                (self.root / name).write_bytes(b"wrong")
                with self.assertRaises(ValueError):
                    assemble()
                (self.root / name).write_bytes(name.encode())

    def test_extra_missing_replaced_and_duplicate_parts_are_rejected(self):
        path = self.root / "fixture.msix"

        def write(files):
            with ZipFile(path, "w") as package:
                for name, data in files.items():
                    package.writestr(name, data)
                package.writestr("AppxBlockMap.xml", b"blockmap")
                package.writestr("[Content_Types].xml", b"content")

        write(self.files)
        native.verify_bytes(path, self.files)
        for files in ({**self.files, "extra.txt": b"extra"},
                      {**self.files, native.EXE: b"other"},
                      {**self.files, "DanmakuVoice%2Eexe": b"duplicate"},
                      {k: v for k, v in self.files.items() if k != native.runtime.AUTH}):
            write(files)
            with self.assertRaises(ValueError):
                native.verify_bytes(path, self.files)
