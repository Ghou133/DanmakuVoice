"""Synthetic negative cases for native source rebuild preflight; no app or Cargo."""
import hashlib
import io
import json
import os
from pathlib import Path
import tarfile
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import qa_native_rebuild_preflight as qa


class MetadataTests(unittest.TestCase):
    def setUp(self):
        self.temp = TemporaryDirectory(prefix="DV-native-metadata-qa-")
        self.addCleanup(self.temp.cleanup)
        self.project = (Path(self.temp.name) / "project").resolve()
        self.native = {
            "name": qa.PACKAGE, "id": "local-native", "source": None, "version": "0.3.8",
            "manifest_path": str(self.project / qa.NATIVE_MANIFEST),
            "targets": [{"name": qa.PACKAGE, "kind": ["bin"], "src_path": str(self.project / qa.NATIVE_MAIN)}],
            "features": {"native-login-trial": []},
        }
        self.metadata = {"workspace_root": str(self.project), "workspace_members": ["local-native"], "packages": [self.native]}

    def test_accepts_exact_staged_single_default_native_target(self):
        self.assertEqual(qa.select_native(self.metadata, self.project), "0.3.8")

    def test_rejects_same_package_name_from_a_relabelled_legacy_manifest(self):
        self.native["manifest_path"] = str(self.project / "crates/desktop/Cargo.toml")
        with self.assertRaisesRegex(ValueError, "not the staged native-shell manifest"):
            qa.select_native(self.metadata, self.project)

    def test_rejects_implicit_qa_default_and_gated_binary(self):
        self.native["features"]["default"] = ["qa-fixtures"]
        with self.assertRaisesRegex(ValueError, "new default features"):
            qa.select_native(self.metadata, self.project)
        self.native["features"]["default"] = []
        self.native["targets"][0]["required-features"] = ["qa-fixtures"]
        with self.assertRaisesRegex(ValueError, "ordinary native-shell main"):
            qa.select_native(self.metadata, self.project)


class TreeTests(unittest.TestCase):
    def rows(self):
        return [f"{qa.PACKAGE} v0.3.8|", *[
            f"{name} v1.0.0|default,render" for name in sorted(qa.REQUIRED_PACKAGES - {qa.PACKAGE})
        ]]

    def test_requires_native_root_and_no_extra_features(self):
        for first in ("danmakuvoice v0.3.8|", f"{qa.PACKAGE} v0.3.8|default,native-receive-trial"):
            rows = self.rows()
            rows[0] = first
            with self.subTest(first=first), self.assertRaisesRegex(qa.Mismatch, "enabled native features"):
                qa.check_graph(rows, "0.3.8")

    def test_rejects_late_old_package_or_runtime_and_missing_renderer(self):
        for extra in ("danmakuvoice v0.3.8|", "wry v0.3.8|", "tauri-build v0.3.8|"):
            with self.subTest(extra=extra), self.assertRaisesRegex(qa.Mismatch, "legacy desktop"):
                qa.check_graph(self.rows() + [extra], "0.3.8")
        with self.assertRaisesRegex(qa.Mismatch, "render/controller graph"):
            qa.check_graph([row for row in self.rows() if not row.startswith("glow ")], "0.3.8")

    def test_graph_fingerprint_distinguishes_features_and_canonicalizes_order(self):
        rows = self.rows()
        count, pairs, features = qa.check_graph(rows, "0.3.8")
        self.assertEqual(count, len(qa.REQUIRED_PACKAGES))
        self.assertEqual(qa.check_graph(rows[:1] + list(reversed(rows[1:])), "0.3.8"), (count, pairs, features))
        rows[1] = rows[1].replace("default,render", "default,extra")
        new_count, new_pairs, new_features = qa.check_graph(rows, "0.3.8")
        self.assertEqual((new_count, new_pairs), (count, pairs))
        self.assertNotEqual(new_features, features)


class StageTests(unittest.TestCase):
    def setUp(self):
        self.temp = TemporaryDirectory(prefix="DV-native-vendor-qa-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name).resolve()
        self.crate = self.root / "demo-1.2.0"

    def tar(self, alternate=None, special=False):
        data = b"verified synthetic Rust manifest"
        stream = io.BytesIO()
        with tarfile.open(fileobj=stream, mode="w:gz") as archive:
            item = tarfile.TarInfo(alternate or "demo-1.2.0/Cargo.toml")
            if special:
                item.type = tarfile.SYMTYPE
                item.linkname = "different-file"
                archive.addfile(item)
            else:
                item.size = len(data)
                archive.addfile(item, io.BytesIO(data))
        stream.seek(0)
        return stream, data

    def test_staged_file_and_generated_cargo_checksums_match(self):
        stream, manifest = self.tar()
        qa.vendor_one(stream, self.crate, "a" * 64, [4096, 100])
        blob = json.loads((self.crate / ".cargo-checksum.json").read_text(encoding="utf-8"))
        self.assertEqual(blob, {"files": {"Cargo.toml": hashlib.sha256(manifest).hexdigest()}, "package": "a" * 64})
        self.assertEqual((self.crate / "Cargo.toml").read_bytes(), manifest)

    def test_stage_rejects_traversal_and_links_in_synthetic_archive(self):
        for index, (name, special) in enumerate((
            ("demo-1.2.0/../escape", False),
            ("demo-1.2.0/Cargo.toml", True),
        )):
            parent = self.root / f"case{index}"
            parent.mkdir()
            stream, _ = self.tar(name, special)
            with self.subTest(name=name, link=special), self.assertRaises(ValueError):
                qa.vendor_one(stream, parent / self.crate.name, "a" * 64, [4096, 100])
            self.assertFalse((parent / "escape").exists())

    def test_env_cannot_reuse_user_cargo_home_and_refuses_parent_config(self):
        (self.root / ".cargo").mkdir()
        config = self.root / ".cargo/config.toml"
        config.write_text("ignored synthetic settings", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "ancestor Cargo configuration"):
            qa.cargo_environment(self.root, self.root / "project", self.root / "vendor")
        config.unlink()
        # patch.dict clears the process environment on exit. On Windows that
        # can drop inherited empty values and break Git in the next test.
        with patch.object(os, "environ", {
            "PATH": "synthetic-tools",
            "CARGO_HOME": "fake-user", "CARGO_NET_OFFLINE": "false",
            "RUSTC_WRAPPER": "fake-hook", "GITHUB_TOKEN": "synthetic-credential",
        }):
            env = qa.cargo_environment(self.root, self.root / "project", self.root / "vendor")
        self.assertEqual(env["PATH"], "synthetic-tools")
        self.assertEqual(env["CARGO_HOME"], str(self.root / "cargo-home"))
        self.assertEqual(env["CARGO_NET_OFFLINE"], "true")
        self.assertNotIn("RUSTC_WRAPPER", env)
        self.assertNotIn("GITHUB_TOKEN", env)


if __name__ == "__main__":
    unittest.main()
