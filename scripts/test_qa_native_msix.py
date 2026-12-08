"""Synthetic ZIP inputs only. No MSIX is extracted, installed, signed, or opened."""
import contextlib
from io import StringIO
import json
from pathlib import Path
import stat
import tempfile
import unittest
from unittest.mock import patch
import warnings
import zipfile

import qa_native_msix as gate


BASE = dict(name="Fixture.Only", publisher="CN=Synthetic", application_id="Launcher",
            architecture="x64", minimum_version="1.9.0.1")


def xml(*, name="Fixture.Only", publisher="CN=Synthetic", architecture="x64",
        version="1.10.0.0", apps=None):
    if apps is None:
        apps = '<Application Id="Launcher" Executable="Bin\\Preview.exe"/>'
    return f"""<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="{gate.NS}">
 <Identity Name="{name}" Publisher="{publisher}" ProcessorArchitecture="{architecture}" Version="{version}"/>
 <Applications>{apps}</Applications>
</Package>"""


class IdentityTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.path = self.root / "synthetic.msix"

    def package(self, manifest=None, *, payload=b"deliberately not a PE", extra=()):
        with zipfile.ZipFile(self.path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            archive.writestr("AppxManifest.xml", xml() if manifest is None else manifest)
            if payload is not None:
                archive.writestr("Bin/Preview.exe", payload)
            for name, contents in extra:
                archive.writestr(name, contents)
        return self.path

    def read(self, **expected):
        return gate.preflight(self.path, **(BASE | expected))

    def invoke(self):
        args = [str(self.path), "--expected-name", BASE["name"], "--expected-publisher",
                BASE["publisher"], "--expected-application-id", BASE["application_id"],
                "--minimum-version", BASE["minimum_version"]]
        out = StringIO()
        with contextlib.redirect_stdout(out):
            code = gate.main(args)
        return code, json.loads(out.getvalue())

    def test_numeric_not_lexical_order_and_presence_only(self):
        self.package()
        report = self.read()
        self.assertEqual(report["version_order"], "newer")
        self.assertEqual(report["result"], "pass")
        self.assertFalse(report["actual_upgrade_verified"])
        self.assertIn("PE validity or actual payload architecture", report["not_verified"])
        self.assertEqual(report["applications"]["Launcher"]["declared_executable"], r"Bin\Preview.exe")
        self.assertEqual(list(self.root.iterdir()), [self.path])

    def test_equal_passes_nonregressing_gate_but_not_upgrade(self):
        self.package(xml(version=BASE["minimum_version"]))
        report = self.read()
        self.assertEqual(report["result"], "pass")
        self.assertEqual(report["version_order"], "same")
        self.assertFalse(report["actual_upgrade_verified"])

    def test_all_exact_identity_fields_and_old_version_reported(self):
        self.package(xml(name="fixture.only", publisher="CN=sYnThEtIc", architecture="arm64",
                         version="1.9.0.0",
                         apps='<Application Id="launcher" Executable="Bin/Preview.exe"/>'))
        code, report = self.invoke()
        self.assertEqual(code, 1)
        self.assertEqual(report["version_order"], "older")
        self.assertFalse(any(report["checks"].values()))

    def test_reports_missing_payload_without_falsely_rejecting_identity(self):
        self.package(payload=None)
        code, report = self.invoke()
        self.assertEqual(code, 1)
        self.assertTrue(report["checks"]["application_id_present"])
        self.assertFalse(report["applications"]["Launcher"]["payload_entry_present"])
        self.assertFalse(report["checks"]["declared_executable_is_present_and_nonempty"])

    def test_empty_payload_is_present_but_not_accepted(self):
        self.package(payload=b"")
        report = self.read()
        self.assertEqual(report["result"], "mismatch")
        self.assertTrue(report["applications"]["Launcher"]["payload_entry_present"])
        self.assertEqual(report["applications"]["Launcher"]["payload_entry_bytes"], 0)

    def test_case_collisions_traversal_reserved_and_unsafe_paths(self):
        for name in ("bin/PREVIEW.exe", "../bad.txt", "/bad.txt", r"X:\bad.txt",
                     "Assets/NUL.txt", "Assets/Bad. ", "A" * (gate.MAX_PATH + 1)):
            with self.subTest(name=name):
                self.package(extra=[(name, b"not extracted")])
                self.assertEqual(self.invoke()[0], 2)
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            self.package(extra=[("AppxManifest.xml", xml())])
        self.assertEqual(self.invoke()[0], 2)

    def test_rejects_unsafe_manifest_executable_and_duplicate_application_ids(self):
        for apps in (
            '<Application Id="Launcher" Executable="../x.exe"/>',
            '<Application Id="Launcher" Executable="Bin/Preview.exe"/>'
            '<Application Id="LAUNCHER" Executable="Bin/Other.exe"/>',
            '<Application Id="Launcher" Executable="readme.txt"/>',
        ):
            with self.subTest(apps=apps):
                self.package(xml(apps=apps))
                self.assertEqual(self.invoke()[0], 2)

    def test_rejects_symlink_and_file_as_ancestor(self):
        link = zipfile.ZipInfo("Assets/art.png")
        link.create_system = 3
        link.external_attr = (stat.S_IFLNK | 0o777) << 16
        self.package(extra=[(link, b"not resolved")])
        self.assertEqual(self.invoke()[0], 2)
        self.package(extra=[("Bin", b"not a directory")])
        self.assertEqual(self.invoke()[0], 2)

    def test_bad_version_invalid_xml_and_bundle_are_inconclusive(self):
        for text in (xml(version="65536.9.0.1"), xml(version="1.9.0"), "<NotClosed>"):
            with self.subTest(text=text[:25]):
                self.package(text)
                self.assertEqual(self.invoke()[0], 2)
        with zipfile.ZipFile(self.path, "w") as archive:
            archive.writestr("AppxMetadata/AppxBundleManifest.xml", b"<Bundle/>")
        self.assertEqual(self.invoke()[0], 2)

    def test_dtd_rejected_even_in_utf16(self):
        doctype = xml().replace('encoding="utf-8"', 'encoding="utf-16"').replace(
            "<Package", '<!DOCTYPE Package [<!ENTITY hidden "not expanded">]><Package'
        ).encode("utf-16")
        self.package(doctype)
        code, report = self.invoke()
        self.assertEqual(code, 2)
        self.assertIn("DTD", report["error"])

    def test_utf16_allowed_without_dtd(self):
        self.package(xml().replace('encoding="utf-8"', 'encoding="utf-16"').encode("utf-16"))
        self.assertEqual(self.invoke()[0], 0)

    def test_member_and_index_limits_checked_before_reading_manifest(self):
        self.package(xml() + " " * gate.MAX_MANIFEST)
        self.assertEqual(self.invoke()[0], 2)
        self.package()
        for key, val in (("MAX_ENTRIES", 1), ("MAX_DIRECTORY", 8), ("MAX_PACKAGE", 64)):
            with self.subTest(key=key), patch.object(gate, key, val), patch.object(
                gate.zipfile, "ZipFile", side_effect=AssertionError("central directory loaded")
            ):
                self.assertEqual(self.invoke()[0], 2)

    def as_zip64(self, corrupt_offset=0, multi_disk=False):
        self.package()
        raw = self.path.read_bytes()
        end = len(raw) - gate.EOCD.size
        _, _, _, count, _, size, offset, comment = gate.EOCD.unpack(raw[end:])
        self.assertEqual(comment, 0)
        ext = gate.ZIP64_EOCD.pack(
            gate.ZIP64_EOCD_MAGIC, 44, 45, 45, 0, 0, count, count, size, offset
        )
        locator = gate.ZIP64_LOCATOR.pack(
            gate.ZIP64_LOCATOR_MAGIC, 0, end + corrupt_offset, 2 if multi_disk else 1
        )
        eocd = gate.EOCD.pack(gate.EOCD_MAGIC, 65535, 65535, 65535, 65535,
                              0xFFFFFFFF, 0xFFFFFFFF, 0)
        self.path.write_bytes(raw[:end] + ext + locator + eocd)

    def test_small_single_volume_zip64_layout_from_makeappx_is_supported(self):
        self.as_zip64()
        code, report = self.invoke()
        self.assertEqual(code, 0)
        self.assertEqual(report["zip_members"], 2)

    def test_multi_disk_bad_zip64_offsets_and_big_index_are_rejected(self):
        for flags in ({"multi_disk": True}, {"corrupt_offset": 3}):
            with self.subTest(flags=flags):
                self.as_zip64(**flags)
                self.assertEqual(self.invoke()[0], 2)
        self.as_zip64()
        with patch.object(gate, "MAX_DIRECTORY", 8), patch.object(
            gate.zipfile, "ZipFile", side_effect=AssertionError("ZIP64 central directory loaded")
        ):
            self.assertEqual(self.invoke()[0], 2)

    def test_trailing_bytes_and_truncation_fail_closed(self):
        self.package()
        original = self.path.read_bytes()
        self.path.write_bytes(original + b"unexpected")
        self.assertEqual(self.invoke()[0], 2)
        self.path.write_bytes(original[:-8])
        self.assertEqual(self.invoke()[0], 2)


if __name__ == "__main__":
    unittest.main()
