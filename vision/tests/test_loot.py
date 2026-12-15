from pathlib import Path

import cv2

from vision.loot import read_loot
from vision.support import Recognizer
from vision.worker import recognize


BASE = Path(".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots")


def capture(name):
    image = cv2.imread(str(BASE / name))
    assert image is not None
    return image


def test_archive_fixture_matches_only_registered_reward_on_the_loot_screen(tmp_path):
    image = capture("battle_result/loot.png")
    normal = cv2.resize(image, (1920, 1080), interpolation=cv2.INTER_AREA)
    assert cv2.imwrite(str(tmp_path / "loot-layout.png"), normal[20:99, 80:490])
    assert cv2.imwrite(str(tmp_path / "loot-material-2.png"), normal[150:311, 252:390])
    catalog = {"templates": str(tmp_path), "loot": {"templates": {"material": [2]}}}
    reader = Recognizer()

    def classify(img):
        return recognize(reader, cv2.imencode(".png", img)[1].tobytes(),
                         catalog, list(img.shape[:2][::-1]))

    observed = classify(image)
    assert observed["screen"] == "loot"
    assert observed["loot"] == {"material": 2}

    assert "loot" not in classify(capture("battle_result/exp.png"))
    assert cv2.imwrite(str(tmp_path / "loot-material-1.png"), normal[150:311, 252:390])
    catalog["loot"]["templates"]["material"].append(1)
    assert classify(image)["loot"] is None


def test_saved_five_star_drop_counts_once_when_slot_and_quantity_match(tmp_path):
    image = capture("battle_result/five_star_ce_drop_one_cell.jpg")
    assert cv2.imwrite(str(tmp_path / "loot-layout.png"), image[20:99, 80:490])
    assert cv2.imwrite(str(tmp_path / "loot-ce-1.png"), image[158:310, 462:592])
    catalog = {"templates": str(tmp_path), "loot": {"templates": {"ce": [1]}}}
    assert read_loot(image, catalog) == {"ce": 1}
    unrelated = cv2.resize(capture("battle_result/loot.png"), (1920, 1080))
    assert read_loot(unrelated, catalog) is None
