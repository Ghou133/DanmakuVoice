"""Check the locked C11 inventory without opening the application."""
import unittest
from pathlib import Path

from qa_native_graph import Inconclusive, check
from qa_native_licenses import collect


class AuthInventoryTests(unittest.TestCase):
    manifest = Path(__file__).resolve().parents[1] / "Cargo.toml"
    package = "danmakuvoice-doubao-auth-window"
    target = "danmakuvoice_doubao_auth_window"

    def test_dll_is_not_a_binary_or_a_main_window_exemption(self):
        with self.assertRaises(Inconclusive):
            check(self.manifest, self.package, self.target)
        with self.assertRaises(Inconclusive):
            check(self.manifest, "danmakuvoice-native", "danmakuvoice-native", auth_dll=True)

    def test_locked_dll_materials(self):
        report = collect(self.manifest, self.package, self.target, [], False, auth_dll=True)
        graph = report["dependency_gate"]
        self.assertIn("wry 0.57.0", graph["web_dependencies"])
        self.assertFalse(graph["blocked"])
        rows = {row["name"]: row for row in report["packages"]}
        self.assertIn("x64/WebView2LoaderStatic.lib", rows["webview2-com-sys"]["archive_payload_sha256"])
        self.assertIn("webview2-rs/LICENSE", rows["webview2-com-sys"]["supplements"])
        self.assertNotIn("epaint_default_fonts", rows)
        self.assertTrue(any("SDK" in reason for reason in report["blockers"]))
