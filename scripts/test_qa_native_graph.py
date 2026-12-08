"""Synthetic local-only Cargo fixtures; no downloads, executables or credentials."""
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from qa_native_graph import Inconclusive, check


class NativeGraphTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.manifest = self.root / "Cargo.toml"
        self.manifest.write_text('[workspace]\nmembers=["candidate","engine","wry","webview2-com","tauri"]\nresolver="2"\n')
        for crate, body in {
            "candidate": """[dependencies]
engine = { path = "../engine" }
bad = { package = "webview2-com", path = "../webview2-com", optional = true }
[features]
default = []
browser = ["dep:bad"]
desktop = []
[[bin]]
name = "native"
path = "src/main.rs"
required-features = ["desktop"]
[target.'cfg(not(windows))'.dependencies]
wry = { path = "../wry" }
[dev-dependencies]
tauri = { path = "../tauri" }
[build-dependencies]
wry = { path = "../wry" }
""",
            "engine": "", "wry": "", "webview2-com": "", "tauri": ""
        }.items():
            path = self.root / crate
            (path / "src").mkdir(parents=True)
            (path / "Cargo.toml").write_text(f'[package]\nname="{crate}"\nversion="0.1.0"\nedition="2021"\n' + body)
            source = "main.rs" if crate == "candidate" else "lib.rs"
            (path / "src" / source).write_text("fn main() {}" if crate == "candidate" else "")
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.root, check=True, capture_output=True,
                       env={**os.environ, "RUSTUP_AUTO_INSTALL": "0"})

    def test_locked_workspace_peer_dev_build_and_other_targets_do_not_fail_candidate(self):
        report = check(self.manifest, "candidate", "native", ["desktop"])
        self.assertEqual(report["result"], "pass")
        self.assertEqual(report["blocked"], [])
        self.assertEqual(report["name_version_pairs"], 2)

    def test_windows_dependency_alias_uses_actual_name(self):
        report = check(self.manifest, "candidate", "native", ["desktop,browser"])
        self.assertEqual(report["blocked"], ["webview2-com 0.1.0"])

    def test_transitive_dependency_detected(self):
        with (self.root / "engine/Cargo.toml").open("a") as f:
            f.write('\n[dependencies]\nwry = { path = "../wry" }\n')
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.root, check=True, capture_output=True,
                       env={**os.environ, "RUSTUP_AUTO_INSTALL": "0"})
        self.assertEqual(check(self.manifest, "candidate", "native", ["desktop"])["blocked"], ["wry 0.1.0"])

    def test_library_only_or_disabled_binary_never_passes(self):
        with self.assertRaisesRegex(Inconclusive, "binary target"):
            check(self.manifest, "engine", "engine")
        with self.assertRaisesRegex(Inconclusive, "disabled"):
            check(self.manifest, "candidate", "native")
        with self.assertRaisesRegex(Inconclusive, "workspace member"):
            check(self.manifest, "unknown", "unknown")

    def test_missing_lock_fails_closed(self):
        (self.root / "Cargo.lock").unlink()
        with self.assertRaisesRegex(Inconclusive, "cargo tree exited|cargo metadata exited"):
            check(self.manifest, "candidate", "native", ["desktop"])
        self.assertFalse((self.root / "Cargo.lock").exists())


if __name__ == "__main__":
    unittest.main()