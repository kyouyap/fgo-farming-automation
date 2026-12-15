"""Drive saved mirrored support transitions through the offline CLI."""
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

import cv2
import numpy as np


def exercise(binary, root):
    local = root / ".local"
    templates = local / "templates"
    templates.mkdir(parents=True)
    (local / "upstream").symlink_to(Path.cwd() / ".local/upstream", target_is_directory=True)
    (local / "catalog.json").write_text('{"parties":{"p":"party.png"}}')
    (templates / "preview.json").write_text(
        '{"size":[868,440],"viewport":[98,39,697,392],"battle":{"skills":43,"master":117,"cards":86}}'
    )
    (root / "q.yaml").write_text(
        "version: 1\nquest: q\nparty: p\nruns: 2\nmirrored: true\n"
        "support: {max_refreshes: 1}\nturns: [{wave: 1, actions: []}]\n"
    )

    def save(path, image):
        assert cv2.imwrite(str(path), image)

    preview = (
        "support", "support-empty", "refresh", "refresh-dialog", "refresh-yes",
        "party", "start", "cards", "hud", "turn-1", "attack", "master",
        "menu", "master-cooldown", "wave-1",
    )
    rng = np.random.default_rng(59)
    marks = {key: rng.integers(64, 235, (20, 20), dtype=np.uint8) for key in preview}
    for key, mark in marks.items():
        save(templates / f"preview-{key}.png", mark)
    save(local / "party.png", marks["party"])
    for number in (1, 2):
        save(templates / f"selected-{number}.png", marks["cards"])

    positions = {
        "support": (650, 52), "support-empty": (415, 272), "refresh": (560, 100),
        "refresh-dialog": (410, 205), "refresh-yes": (531, 330), "hud": (570, 69),
        "party": (650, 52), "cards": (737, 384), "attack": (702, 350),
    }
    row_button = cv2.imread(str(local / "upstream/mash/src-tauri/resources/servers/jp/templates"
                               "/screen_support/button_support_form_confirm.png"), cv2.IMREAD_GRAYSCALE)
    row_button = cv2.resize(row_button, (49, 24), interpolation=cv2.INTER_AREA)

    def frame(name, keys, *, thumbs=(), row=False, disabled=False):
        image = np.full((440, 868), 24, dtype=np.uint8)
        for key in keys:
            x, y = positions[key]
            mark = marks[key]
            image[y:y+20, x:x+20] = mark // 2 if disabled and key == "refresh" else mark
        for y in thumbs:
            image[y:y+31, 785:789] = 230
        if row:
            image[160:184, 695:744] = row_button
        save(root / f"{name}.png", image)
        return {"png": f"{name}.png", "points": [868, 440]}

    support = ("support", "support-empty", "refresh")
    empty = frame("empty", support)
    confirm = frame("confirm", ("refresh-dialog", "refresh-yes"))
    disabled = frame("disabled", support, disabled=True)
    blank = frame("blank", ("support", "refresh"))
    no_header = frame("no-header", ("support-empty", "refresh"))
    combat = frame("combat", (*support, "hud"))
    thumb = frame("thumb", support, thumbs=(135,))
    thumbs = frame("thumbs", support, thumbs=(135, 215))
    row = frame("row", support, row=True)
    populated_combat = frame("populated-combat", ("support", "hud"), row=True, thumbs=(135,))
    mixed_party = frame("mixed-party", ("party", "cards"))
    mixed_dialog = frame("mixed-dialog", ("refresh-dialog", "refresh-yes", "attack"))
    contradictions = [blank, no_header, combat, thumb, thumbs, row, populated_combat, mixed_party, mixed_dialog]

    def replay(frames, *args):
        (root / "frames.json").write_text(json.dumps(frames))
        result = subprocess.run(
            [binary, "replay", "q.yaml", "frames.json", *args], cwd=root,
            capture_output=True, text=True, timeout=30,
        )
        output = [json.loads(line) for line in result.stdout.splitlines() if line.startswith("{")]
        return result, output

    result, observations = replay([empty, disabled, *contradictions], "--observe-only")
    assert result.returncode == 0, result.stderr
    expected = [("support", True, True), ("support", True, False)]
    expected += [("unknown", None, None)] * len(contradictions)
    assert [(obs["screen"], obs.get("support_empty"), obs.get("refresh_ready"))
            for obs in observations] == expected, observations

    detection = subprocess.run(
        [str(Path(binary).with_name("detect-mode")), "empty.png", "--quest", "q.yaml", "--support-images"],
        cwd=root, capture_output=True, text=True, timeout=30,
    )
    assert detection.returncode == 0, detection.stderr
    assert json.loads(detection.stdout)["mode"] == "battle"

    for mixed in (populated_combat, mixed_party, mixed_dialog):
        detection = subprocess.run(
            [str(Path(binary).with_name("detect-mode")), mixed["png"], "--quest", "q.yaml", "--support-images"],
            cwd=root, capture_output=True, text=True, timeout=30,
        )
        assert detection.returncode and not detection.stdout
    result, plan = replay([empty] * 3 + [confirm] * 3 + [empty] * 2)
    assert result.returncode and "サポート更新上限" in result.stderr, result.stderr
    assert [step["intent"] for step in plan] == ["Refresh", "RefreshConfirm"], plan
    for changed in [disabled, *contradictions]:
        _, plan = replay([empty, empty] + [changed] * 4)
        assert not any("intent" in step for step in plan), plan

    (templates / "preview-support-empty.png").unlink()
    result, observations = replay([empty], "--observe-only")
    assert result.returncode == 0, result.stderr
    assert observations[0]["screen"] == "unknown", observations
    assert not (local / "runs.sqlite3").exists()


with TemporaryDirectory() as directory:
    exercise(sys.argv[1], Path(directory))
