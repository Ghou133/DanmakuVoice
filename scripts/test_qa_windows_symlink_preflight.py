from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import qa_windows_symlink_preflight as qa


class PreflightTests(unittest.TestCase):
    def under_clean_temp(self, **kwargs):
        with tempfile.TemporaryDirectory() as parent:
            result = qa.preflight(system="nt", parent=parent, **kwargs)
            self.assertEqual(list(Path(parent).iterdir()), [])
            return result

    def test_unsupported_without_creating_temp(self):
        with patch.object(qa, "TemporaryDirectory", side_effect=AssertionError):
            code, report = qa.preflight(system="posix")
        self.assertEqual((code, report["status"], report["links"]), (2, "unsupported_system", {}))

    def test_both_win32_1314_failures_remain_nonzero_and_independent(self):
        calls = []

        def deny(target, link, *, target_is_directory):
            self.assertTrue(target.is_absolute())
            self.assertEqual(target.parent, link.parent)
            self.assertEqual(target.is_dir(), target_is_directory)
            calls.append(target_is_directory)
            error = OSError("fixture")
            error.winerror = 1314
            raise error

        code, report = self.under_clean_temp(create_link=deny)
        self.assertEqual(calls, [False, True])
        self.assertEqual((code, report["status"]), (1, "privilege_not_held"))
        for row in report["links"].values():
            self.assertEqual((row["status"], row["stage"], row["winerror"]),
                             ("privilege_not_held", "create_link", 1314))

    def test_regular_entry_not_accepted_as_symlink_and_error_takes_precedence(self):
        def bad_creator(target, link, *, target_is_directory):
            if target_is_directory:
                error = OSError("fixture")
                error.winerror = 1314
                raise error
            link.touch()

        code, report = self.under_clean_temp(create_link=bad_creator)
        self.assertEqual((code, report["status"]), (2, "error"))
        self.assertEqual(report["links"]["file"]["stage"], "verify_link_type")
        self.assertEqual(report["links"]["directory"]["status"], "privilege_not_held")

    def test_other_windows_errors_not_called_privilege_failures(self):
        def deny(*args, **kwargs):
            error = PermissionError("private path must not be printed")
            error.winerror = 5
            raise error

        code, report = self.under_clean_temp(create_link=deny)
        self.assertEqual((code, report["status"]), (2, "error"))
        self.assertEqual(report["links"]["file"]["winerror"], 5)
        self.assertNotIn("private path", str(report))

    def test_1314_outside_symlink_creation_is_not_classified_as_missing_privilege(self):
        error = OSError("fixture")
        error.winerror = 1314
        with patch.object(qa, "TemporaryDirectory", side_effect=error):
            code, report = qa.preflight(system="nt")
        self.assertEqual((code, report["status"], report["stage"]), (2, "error", "create_temp"))

    def test_success_means_only_fixture_prerequisites(self):
        with patch.object(qa, "probe", return_value={"status": "available"}) as probe:
            code, report = self.under_clean_temp()
        self.assertEqual(probe.call_count, 2)
        self.assertEqual((code, report["status"], report["scope"]),
                         (0, "prerequisites_available", "workspace_test_fixture_only"))


if __name__ == "__main__":
    unittest.main()
