"""Synthetic ZIPs and local Git only. No app, toolchain build or real userdata."""
from contextlib import redirect_stdout
import hashlib
import io
import json
from pathlib import Path
import stat
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
import zipfile

import qa_native_source_zip as qa


def sha(content):
    return hashlib.sha256(content).hexdigest()


def local_git(root, *arguments):
    return subprocess.check_output([
        "git", "-c", "user.name=QA fixture", "-c", "user.email=qa@example.invalid",
        "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false", "-C", str(root), *arguments,
    ], stderr=subprocess.STDOUT)


class SourceZipTests(unittest.TestCase):
    def setUp(self):
        self.tmp = TemporaryDirectory(prefix="danmaku-source-zip-qa-")
        self.addCleanup(self.tmp.cleanup)
        root = Path(self.tmp.name)
        self.repo = root / "repo"
        self.repo.mkdir()
        self.source = root / "fixture.zip"
        self.supplement = qa.SUPPLEMENTS + "test/LICENSE-notice"
        self.tracked = dict.fromkeys(qa.REQUIRED, b"fixture values\n")
        self.tracked.update({
            "crates/native-shell/src/main.rs": b"fn main() {}\n",
            self.supplement: b"synthetic supplemental notice\n",
        })
        self.tracked[qa.SUPPLEMENT_INDEX] = json.dumps({
            "schemaVersion": 1, "entries": [{"files": [{
                "path": self.supplement.removeprefix(qa.SUPPLEMENTS),
                "sha256": sha(self.tracked[self.supplement]),
            }]}],
        }).encode()
        self.crate_archive = qa.RUST + "crate-archives/demo-0.1.0.crate"
        self.crate_bytes = b"original pinned synthetic crate bytes\n"
        digest = sha(self.crate_bytes)
        self.tracked["Cargo.lock"] = (
            '[[package]]\nname = "workspace"\nversion = "0.0.1"\n'
            f'[[package]]\nname = "demo"\nversion = "0.1.0"\nsource = "{qa.CRATES_IO}"\n'
            f'checksum = "{digest}"\n'
        ).encode()
        local_git(self.repo, "init", "-q")
        for name, contents in self.tracked.items():
            p = self.repo / name
            p.parent.mkdir(exist_ok=True, parents=True)
            p.write_bytes(contents)
        local_git(self.repo, "add", ".")
        local_git(self.repo, "commit", "-qm", "source fixtures")
        self.commit = local_git(self.repo, "rev-parse", "HEAD").strip().decode()
        self.prefix = f"DanmakuVoice-source-{self.commit[:12]}/"

        index = {"schemaVersion": 1, "archives": [{
            "name": "demo", "version": "0.1.0", "archive": "demo-0.1.0.crate", "sha256": digest,
        }]}
        decoder = {name: f"paired {name}".encode() for name in qa.DECODER_MATERIALS}
        self.members = {
            **self.tracked,
            **decoder,
            qa.COMMIT_FILE: f"DanmakuVoice source commit: {self.commit}\n".encode(),
            qa.BUILD_INDEX: json.dumps(index).encode(),
            qa.RESOLVER_INDEX: json.dumps(index).encode(),
            self.crate_archive: self.crate_bytes,
        }
        for fake in (
            patch.object(qa, "DECODER_MATERIALS", {name: sha(contents) for name, contents in decoder.items()}),
            patch.object(qa, "EMBEDDED_SHA", sha(self.tracked[qa.EMBEDDED])),
        ):
            fake.start()
            self.addCleanup(fake.stop)

    def write_zip(self, attrs=None):
        attrs = attrs or {}
        with zipfile.ZipFile(self.source, "w") as archive:
            for name, data in self.members.items():
                entry = zipfile.ZipInfo(self.prefix + name)
                if name in attrs:
                    entry.create_system = 3
                    entry.external_attr = attrs[name] << 16
                archive.writestr(entry, data)

    def run_cli(self, expected, *, reason=None, commit=None):
        result = io.StringIO()
        with redirect_stdout(result):
            status = qa.main([str(self.source), "--repo", str(self.repo), "--commit", commit or self.commit])
        payload = json.loads(result.getvalue())
        self.assertEqual(status, expected, payload)
        if reason:
            self.assertIn(reason, payload["reason"])
        return payload

    def test_complete_immutable_zip(self):
        (self.repo / "crates/native-shell/src/main.rs").write_bytes(b"uncommitted build edits")
        self.write_zip()
        report = self.run_cli(0)
        self.assertEqual(report["tracked_git_blobs"], len(self.tracked))
        self.assertEqual(report["locked_crate_archives"], 1)
        self.assertEqual(report["pinned_license_supplements"], 1)
        self.assertEqual(report["zip_sha256"], sha(self.source.read_bytes()))
        self.assertIn("license adequacy or Store readiness", report["not_verified"])

    def test_changed_project_bytes_cannot_pass_with_accurate_commit_label(self):
        self.members["crates/native-shell/src/main.rs"] = b"fn different() {}\n"
        self.write_zip()
        self.run_cli(1, reason="tracked bytes differ: crates/native-shell/src/main.rs")

    def test_omitting_tracked_build_source(self):
        del self.members["crates/native-shell/src/main.rs"]
        self.write_zip()
        self.run_cli(1, reason="omits required tracked source")

    def test_laundered_lock_and_crate_checksums_cannot_pass(self):
        self.members[self.crate_archive] = b"fake crate"
        old = sha(self.crate_bytes).encode()
        new = sha(self.members[self.crate_archive]).encode()
        for name in ("Cargo.lock", qa.BUILD_INDEX, qa.RESOLVER_INDEX):
            self.members[name] = self.members[name].replace(old, new)
        self.write_zip()
        self.run_cli(1, reason="Cargo.lock differs from the Git commit")

    def test_repacked_wrong_crate_or_decoder_notice(self):
        for name in (self.crate_archive, qa.FFMPEG + "COPYING.LGPLv2.1"):
            with self.subTest(name=name):
                old = self.members[name]
                self.members[name] = b"different bytes, fresh valid ZIP checksum"
                self.write_zip()
                self.run_cli(1, reason="locked Rust source or pinned decoder material differs")
                self.members[name] = old

    def test_wrong_resolver_inventory(self):
        row = json.loads(self.members[qa.RESOLVER_INDEX])
        row["archives"][0]["version"] = "0.1.1"
        self.members[qa.RESOLVER_INDEX] = json.dumps(row).encode()
        self.write_zip()
        self.run_cli(1, reason="misidentified locked crate")

    def test_unlisted_file_is_refused_without_disclosing_its_name(self):
        self.members["crates/example-sensitive-fixture.txt"] = b"This is synthetic."
        self.write_zip()
        report = self.run_cli(1, reason="unlisted files")
        self.assertNotIn("example-sensitive-fixture", str(report))

    def test_duplicate_and_linked_records_are_never_treated_as_files(self):
        self.members["cargo.lock"] = self.members["Cargo.lock"]
        self.write_zip()
        self.run_cli(2)
        del self.members["cargo.lock"]
        self.write_zip({"Cargo.lock": stat.S_IFLNK | 0o777})
        self.run_cli(2)

    def test_rejects_dirty_provenance_and_unavailable_pinned_commit(self):
        self.members[qa.COMMIT_FILE] += b"Development snapshot: True\n"
        self.write_zip()
        self.run_cli(1, reason="does not identify this single clean commit")
        self.run_cli(2, commit="f" * 40)

    def test_corrupt_stored_zip_member_is_not_trusted(self):
        self.write_zip()
        content = self.source.read_bytes()
        self.assertEqual(content.count(self.crate_bytes), 1)
        self.source.write_bytes(content.replace(self.crate_bytes, b"x" * len(self.crate_bytes)))
        self.run_cli(2, reason="BadZipFile")


if __name__ == "__main__":
    unittest.main()
