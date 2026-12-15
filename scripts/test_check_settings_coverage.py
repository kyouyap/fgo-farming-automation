from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

CHECK = Path(__file__).with_name("check_settings_coverage.py").resolve()
INVENTORY = "issue\tsource\tkey\n17\tprefs/First.kt\tname\n8\tprefs/Second.kt\tname\n"
COLUMNS = "issue\tsource\tkey\tstatus\tequivalent\tevidence\tremaining\n"
FIRST = "17\tprefs/First.kt\tname\tmatched\tquest\tsrc/config.rs\tName only.\n"
SECOND = "8\tprefs/Second.kt\tname\tpartial\tparty\tsrc/catalog.rs\tDifferent scope.\n"


def run_check(coverage):
    with TemporaryDirectory() as folder:
        settings = Path(folder) / "settings.tsv"
        report = Path(folder) / "settings-coverage.tsv"
        settings.write_text(INVENTORY, encoding="utf-8")
        report.write_text(coverage, encoding="utf-8")
        return subprocess.run(
            [sys.executable, str(CHECK), "--settings", str(settings), "--coverage", str(report)],
            capture_output=True,
            text=True,
            check=False,
        )


class SettingsCoverage(unittest.TestCase):
    def test_default_files_cover_the_pinned_inventory(self):
        result = subprocess.run(
            [sys.executable, str(CHECK)], capture_output=True, text=True, check=False
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("settings 113\n", result.stdout)

    def test_same_key_in_different_upstream_files_is_distinct(self):
        result = run_check(COLUMNS + FIRST + SECOND)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("settings 2\n", result.stdout)
        self.assertIn("matched 1\n", result.stdout)
        self.assertIn("partial 1\n", result.stdout)

    def test_missing_duplicate_and_unexpected_identity_fail(self):
        for report, diagnostic in [
            (FIRST, "missing assessment: prefs/Second.kt:name"),
            (FIRST + FIRST + SECOND, "duplicate prefs/First.kt:name"),
            (
                FIRST + SECOND.replace("prefs/Second.kt", "prefs/Other.kt"),
                "unexpected setting: prefs/Other.kt:name",
            ),
        ]:
            with self.subTest(diagnostic=diagnostic):
                result = run_check(COLUMNS + report)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(diagnostic, result.stderr)

    def test_invalid_issue_status_evidence_and_blank_fields_fail(self):
        for old, new, diagnostic in [
            ("17\t", "8\t", "issue differs"),
            ("\tmatched\t", "\tunknown\t", "unknown status"),
            ("src/config.rs", "src/does-not-exist.rs", "invalid evidence path"),
            ("Name only.", "", "incomplete row"),
        ]:
            with self.subTest(diagnostic=diagnostic):
                result = run_check(COLUMNS + FIRST.replace(old, new) + SECOND)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(diagnostic, result.stderr)


if __name__ == "__main__":
    unittest.main()
