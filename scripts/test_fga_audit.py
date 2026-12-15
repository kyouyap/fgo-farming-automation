import unittest
from fga_audit import core_settings, stage_of


class CoreSettings(unittest.TestCase):
    def test_mutable_public_handles_and_property_scope(self):
        source = """    override val sharedPrefs = store
    val gameServerRaw = maker.string()
    var showGameServer = maker.serialized(
        val local = helper()
    )
    private val maker = factory()
    override var another = maker.int()
"""
        self.assertEqual(core_settings(source), ["gameServerRaw", "showGameServer", "another"])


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


class PinnedSources(unittest.TestCase):
    def test_changed_removed_or_extra_sources_cannot_pass(self):
        from hashlib import sha256
        from pathlib import Path
        from tempfile import TemporaryDirectory
        from fga_audit import verified_sources

        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            name = "scripts/src/main/Script.kt"
            source = root / name
            source.parent.mkdir(parents=True)
            source.write_bytes(b"original")
            pin = sha256(name.encode() + b"\0" + sha256(b"original").digest()).hexdigest()
            self.assertEqual(verified_sources(root, pin), {name})
            source.write_bytes(b"changed")
            with self.assertRaises(ValueError):
                verified_sources(root, pin)
            source.write_bytes(b"original")
            source.with_name("More.kt").touch()
            with self.assertRaises(ValueError):
                verified_sources(root, pin)
            source.unlink()
            with self.assertRaises(ValueError):
                verified_sources(root, pin)


class SourceMap(unittest.TestCase):
    def test_map_cannot_hide_an_unassigned_or_duplicated_file(self):
        from fga_audit import validate_map

        entry = dict(source="scripts/src/main/One.kt", feature="battle",
                     role="behavior", note="ターンの開始を判定する")
        expected = {entry["source"]}
        validate_map([entry], {"battle"}, expected)
        for rows in ([], [entry, entry], [dict(entry, source="other.kt")],
                     [dict(entry, feature="unknown")], [dict(entry, role="")],
                     [dict(entry, note=" - ")], [dict(entry, note=None)]):
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                validate_map(rows, {"battle"}, expected)

    def test_offline_checks_the_inventory_even_without_upstream(self):
        from fga_audit import validate_map

        with self.assertRaisesRegex(ValueError, "inventory"):
            validate_map([dict(source="Other.kt", feature="battle",
                               role="behavior", note="設定を読む")], {"battle"})
