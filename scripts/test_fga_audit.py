import unittest
from fga_audit import stage_of


class Stages(unittest.TestCase):
    def test_partial_work_does_not_count_as_full_coverage(self):
        row = dict(work="src/vision.rs", rust="-", tests="-", frames="-", device="-", done="-")
        self.assertEqual(stage_of(row), "実装中")
        row["frames"] = "tests/replay.rs"
        with self.assertRaises(ValueError):
            stage_of(row)

    def test_each_gate_requires_earlier_evidence(self):
        row = dict.fromkeys(("work", "rust", "tests", "frames", "device", "done"), "-")
        self.assertEqual(stage_of(row), "未着手")
        for key, label in zip(("rust", "tests", "frames", "device", "done"),
                              ("実装済み", "自動テスト済み", "保存画像検証済み", "実機検証済み", "完了")):
            row[key] = "tests/vision.rs"
            self.assertEqual(stage_of(row), label)
        row["device"] = "-"
        with self.assertRaises(ValueError):
            stage_of(row)
