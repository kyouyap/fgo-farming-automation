"""Drive the real CLI and recognizer over pinned Mash PNGs."""
import base64
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

import cv2
import numpy as np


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

        # A live menu start reads two admission frames before planning a tap.
        menu = root / "menu.png"
        original = cv2.imread(str(fixtures / "quests/interlude/jp_list_scrolled.jpg"))
        sample = cv2.resize(original, (1280, 720), interpolation=cv2.INTER_AREA)
        assert cv2.imwrite(str(menu), sample)
        game = cv2.resize(cv2.cvtColor(sample, cv2.COLOR_BGR2GRAY), (697, 392),
                          interpolation=cv2.INTER_AREA)
        areas = dict(anchor=[421, 72, 151, 22], proof=[421, 110, 46, 24], button=[602, 93, 42, 43])
        for role, (x, y, w, h) in areas.items():
            assert cv2.imwrite(str(templates / f"flow-quest_menu-{role}.png"), game[y:y+h, x:x+w])
        with (root / "q.yaml").open("a") as yaml:
            yaml.write("flow:\n  quest_menu: " + json.dumps(areas) + "\n")
        for copies in [1, 3, 4]:
            result, changed = replay([frame(menu)] * copies + [frame(support)])
            assert result.returncode and not changed, (copies, changed, result.stderr)
        result, planned = replay([frame(menu)] * 5 + [frame(support)] * 3)
        assert not result.returncode and len(planned) == 3, (planned, result.stderr)
        assert planned[0]["frame"] == 5 and "QuestMenu" in planned[0]["intent"], planned
        configure("{}")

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
        # The same saved route captured at Retina. The registered party image is
        # bound to its capture pixels (README: 拡大縮小せず), so the 1x one stops
        # before Start instead of guessing a scale.
        retina_route = [frame(png) for png in route for _ in range(3)]
        result, stopped = replay(retina_route)
        assert result.returncode != 0 and "画面・編成・進行が一致しません" in result.stderr, result.stderr
        assert [entry["intent"] for entry in stopped] == ["Pick(0)"], stopped
        # Registered at Retina, every scale-independent target and window point is unchanged.
        (local / "party.png").unlink()
        (local / "party.png").symlink_to(party)
        result, retina = replay(retina_route)
        assert result.returncode == 0, result.stderr
        assert retina == output, (retina, output)
        (local / "party.png").unlink()
        (local / "party.png").symlink_to(party_one_x)

        # Composite sequence. Keep the real JP hand and HUD layout, synthesise
        # selection tokens and later counters because the upstream capture stops at 1/3.
        def save(name, image):
            dest = root / name
            assert cv2.imwrite(str(dest), image)
            return dest

        multi = (base / "examples/multiwave.yaml").read_text()
        (root / "q.yaml").write_text(multi.replace("三波テスト", "p").replace("runs: 1", "runs: 2"))
        hand = cv2.imread(str(at_one_x(fixtures / "battle/cards/jp_command.png")))
        cards = [save("hand.png", hand)]
        for i in (1, 2):
            token = np.random.default_rng(i).integers(0, 256, (42, 66, 3), dtype=np.uint8)
            path = templates / f"selected-{i}.png"
            path.unlink()  # temporary symlink to a read-only upstream fixture
            save(path, token)
            hand[247:289, i * 145:i * 145 + 66] = token
            cards.append(save(f"hand-{i}.png", hand))
        steps = [one_x, party_one_x]
        for wave in [1, 2, 3]:
            hud = cv2.imread(str(at_one_x(route[2])))
            if wave > 1:
                for y in (33, 103):
                    cv2.rectangle(hud, (877, y - 21), (895, y + 1), (11, 11, 11), -1)
                    cv2.putText(hud, str(wave), (879, y), cv2.FONT_HERSHEY_SIMPLEX,
                                0.72, (240, 240, 240), 2, cv2.LINE_AA)
            steps.extend([save(f"wave-{wave}.png", hud), *cards])
        steps.extend(at_one_x(page) for page in route[3:])
        result, plan = replay([frame(img) for img in steps for _ in range(3)])
        assert result.returncode == 0, result.stderr
        assert [entry["intent"] for entry in plan[:-1]] == [
            "Pick(0)", "Start",
            "Attack", "Card(4)", "Card(1)", "Card(3)",
            "Attack", "Card(1)", "Card(4)", "Card(3)",
            "Attack", "Card(3)", "Card(5)", "Card(1)",
            "Bond", "Exp", "Loot", "Repeat", "Pick(0)",
        ], plan
        assert plan[-1] == {"wins": 1, "planned_count": 19, "finished": False}, plan

        configure("{mode: first}")
        result, first = replay([frame(support)] * 3)
        assert result.returncode == 0, result.stderr
        assert first[0]["intent"] == "PickFirst(0)"
        assert first[0]["arguments"] == one[0]["arguments"]

        for offset in (0, 70):
            altered = cv2.imread(str(support))
            stripe = altered[:, int(altered.shape[1] * .973):]
            stripe[:] = np.roll(stripe, offset, axis=0) if offset else 0
            changed = save(f"thumb-{offset}.png", altered)
            result, blocked = replay([frame(changed)] * 3)
            assert result.returncode != 0 and not blocked, (result.stderr, blocked)
        # Caster is selected in the JP fixture. Simulate an unselected
        # diamond by substituting a crop from an adjacent class.
        configure("{class_tab: caster}")
        page = cv2.resize(cv2.imread(str(support)), (1920, 1080), interpolation=cv2.INTER_CUBIC)
        on = page[144:240, 596:692].copy()
        off = page[144:240, 192:288].copy()
        page[144:240, 596:692] = off
        stale = save("tab-old.png", page)
        page[345:530, 72:296] = 20
        changed = save("tab-off.png", page)
        def register(png, state):
            return subprocess.run(
                [str(Path(binary).with_name("support-crops")), str(png),
                 "--tab-yaml", "q.yaml", "--tab-state", state],
                cwd=root, capture_output=True, text=True, timeout=30,
                env={"PATH": "/nonexistent", "HOME": str(root)},
            )
        assert register(party, "on").returncode != 0
        for source, state in [(support, "on"), (changed, "off")]:
            registered = register(source, state)
            assert registered.returncode == 0, registered.stderr
        assert register(changed, "on").returncode != 0
        result, stalled = replay([frame(stale)] * 3 + [frame(support)] * 4)
        assert [a["intent"] for a in stalled if "intent" in a] == ["SupportTab(Caster)"], stalled
        result, chosen = replay([frame(changed)] * 3 + [frame(support)] * 3)
        assert result.returncode == 0, (result.stderr, chosen)
        assert [a["intent"] for a in chosen[:-1]] == ["SupportTab(Caster)", "Pick(0)"], chosen
        assert chosen[0]["arguments"] == {"x": 429, "y": 128}, chosen
        save(templates / "class-tabs/tab-caster-off.png", on)
        result, ambiguous = replay([frame(support)] * 3)
        assert not any("intent" in row for row in ambiguous), ambiguous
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

        library = local / "support-library"
        second = library / "second"
        first = library / "first"
        second.mkdir(parents=True)
        first.mkdir()
        crop_command = [str(Path(binary).with_name("support-crops")), str(grand_friend),
                        "--library", str(library)]

        def inspect_crops(*options):
            return json.loads(subprocess.check_output([*crop_command, *options], cwd=root))

        crops = inspect_crops("--include-crops")
        assert len(crops) == 2 and all(len(row) == 6 for row in crops), crops
        assert all("png" not in crop for row in inspect_crops() for crop in row)

        def save_crop(row, kind, destination):
            crop = next(item for item in crops[row] if item["kind"] == kind)
            destination.write_bytes(base64.b64decode(crop["png"]))

        save_crop(1, "portrait", second / "portrait-a.png")
        save_crop(1, "portrait", second / "portrait-b.png")
        save_crop(1, "grand_ce1", second / "grand-1-a.png")
        save_crop(0, "grand_ce1", first / "grand-1-a.png")
        configure("{images: {portrait: second, grand_ce1: second}}")
        for source in [grand_friend, at_one_x(grand_friend)]:
            result, matched = replay([frame(source)] * 3)
            assert result.returncode == 0 and matched[0]["intent"] == "Pick(1)", (result.stderr, matched)
        configure("{images: {portrait: second, grand_ce1: first}}")
        result, split = replay([frame(grand_friend)] * 3)
        assert result.returncode == 0 and split[0]["intent"] == "Scroll", (result.stderr, split)

        save_crop(1, "portrait", first / "portrait-a.png")
        configure("{images: {portrait: second, grand_ce1: second}}")
        assert inspect_crops()[1][0]["status"] == "ambiguous"
        result, ambiguous = replay([frame(grand_friend)] * 3)
        assert result.returncode == 0 and ambiguous[0]["intent"] == "Scroll", (result.stderr, ambiguous)


if __name__ == "__main__":
    exercise(sys.argv[1])
