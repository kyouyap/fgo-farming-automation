from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import audit_notices


class AssetRoot(unittest.TestCase):
    def test_nested_archive_does_not_audit_the_parent_repository(self):
        with TemporaryDirectory() as temp:
            root = Path(temp).resolve()

            def git(*args):
                subprocess.run(["git", "-C", str(root), "-c", "core.hooksPath=/dev/null",
                                "-c", "user.name=Fixture", "-c", "user.email=test@example.invalid",
                                *args], check=True)

            git("init", "-q")
            (root / "mark.png").write_bytes(b"image")
            git("add", "mark.png")
            git("commit", "--no-gpg-sign", "-qm", "reference")
            nested = root / "extracted"
            nested.mkdir()
            with patch.object(audit_notices, "ROOT", nested):
                with self.assertRaisesRegex(ValueError, "checkout root"):
                    audit_notices.tracked_assets()
            with patch.object(audit_notices, "ROOT", root):
                self.assertEqual(audit_notices.tracked_assets(), ["mark.png"])
