"""Drive the real CLI and recognizer over pinned Mash PNGs."""
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

import cv2


def exercise(binary):
    base = Path.cwd()
    fixtures = base / ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots"
    support = fixtures / "support/jp_select.png"
    party = fixtures / "team/confirm.png"
    with TemporaryDirectory() as directory:
        root = Path(directory)
        local = root / ".local"
        templates = local / "templates"
        templates.mkdir(parents=True)
        (local / "upstream").symlink_to(base / ".local/upstream", target_is_directory=True)
        (local / "catalog.json").write_text(json.dumps({"parties": {"p": "party.png"}}))
        def at_one_x(png):
            path = root / png.name
            assert cv2.imwrite(str(path), cv2.resize(cv2.imread(str(png)), (1280, 720),
                                                       interpolation=cv2.INTER_AREA))
            return path

        party_one_x = at_one_x(party)
        (local / "party.png").symlink_to(party_one_x)
        for index in [1, 2]:
            (templates / f"selected-{index}.png").symlink_to(party)
        def configure(support_options):
            (root / "q.yaml").write_text(
                f"version: 1\nquest: saved\nparty: p\nsupport: {support_options}\nruns: 2\n"
                "turns: [{wave: 1, actions: []}]\n"
            )

        configure("{}")

        def frame(png, **kwargs):
            return {"png": str(png), "points": [1280, 720], **kwargs}

        def replay(frames):
            (root / "frames.json").write_text(json.dumps(frames))
            result = subprocess.run(
                [binary, "replay", "q.yaml", "frames.json"],
                cwd=root, capture_output=True, text=True, timeout=90,
                env={"PATH": "/nonexistent", "HOME": str(root)},
            )
            output = [json.loads(line) for line in result.stdout.splitlines() if line.startswith("{")]
            assert not (local / "runs.sqlite3").exists()
            assert not (local / "run.lock").exists()
            return result, output

        one_x = at_one_x(support)
        result, one = replay([frame(one_x)] * 3)
        assert result.returncode == 0, result.stderr
        result, retina = replay([frame(support)] * 3)
        assert result.returncode == 0, result.stderr
        assert len(one) == len(retina) == 2, (one, retina)
        assert one[0]["method"] == retina[0]["method"] == "tap"
        assert one[0]["arguments"] == retina[0]["arguments"] == {"x": 512, "y": 297}

        result, moved = replay([frame(support)] * 2 + [frame(support, origin=[100, 40])])
        assert result.returncode != 0 and "直前の画面" in result.stderr and not moved, result.stderr
        result, truncated = replay([frame(support)] * 2)
        assert result.returncode != 0 and "確認画像が不足" in result.stderr and not truncated, result.stderr

        route = [
            support, party, fixtures / "battle/scene/wave_1_of_3.png",
            fixtures / "battle_result/bond.png", fixtures / "battle_result/exp.png",
            fixtures / "battle_result/loot.png", fixtures / "battle_result/continue.png", support,
        ]
        result, output = replay([
            frame(png) for source in route for png in [at_one_x(source)] for _ in range(3)
        ])
        assert result.returncode == 0, result.stderr
        assert len(output) == 9, output
        assert [entry["frame"] for entry in output[:-1]] == list(range(3, 25, 3)), output
        assert [entry["method"] for entry in output[:-1]] == ["tap"] * 8, output
        assert output[-1] == {"wins": 1, "planned_count": 8, "finished": False}, output
        expected = ("Pick(0)", "Start", "Attack", "Bond", "Exp", "Loot", "Repeat", "Pick(0)")
        actions = [entry["intent"] for entry in output[:-1]]
        assert tuple(actions) == expected, actions

        configure("{mode: first}")
        result, first = replay([frame(support)] * 3)
        assert result.returncode == 0, result.stderr
        assert first[0]["intent"] == "PickFirst(0)"
        assert first[0]["arguments"] == one[0]["arguments"]

        configure("{mode: manual}")
        result, manual = replay([frame(support)] * 3)
        assert result.returncode != 0 and "手動で選択" in result.stderr, result.stderr
        assert not manual, manual

        configure("{friends_only: true}")
        grand_friend = fixtures / "support/jp_score_grand_14_16_62_16.png"
        friend = cv2.imread(str(grand_friend))[630:727, 2240:2347]
        assert cv2.imwrite(str(templates / "friend.png"), friend)
        (local / "catalog.json").write_text(json.dumps({
            "parties": {"p": "party.png"}, "friend_template_height": 1440,
        }))
        result, friends = replay([frame(grand_friend)] * 3)
        assert result.returncode == 0, result.stderr
        assert friends[0]["intent"] == "Pick(0)", friends
        assert cv2.imwrite(str(templates / "friend.png"), cv2.rotate(friend, cv2.ROTATE_180))
        result, unconfirmed = replay([frame(grand_friend)] * 3)
        assert result.returncode == 0, result.stderr
        assert unconfirmed[0]["intent"] == "Scroll", unconfirmed


if __name__ == "__main__":
    exercise(sys.argv[1])
