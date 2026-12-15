from vision.support import Recognizer, CODE
from vision.scenes import scene
import cv2
import pytest

ROOT = CODE / "tests/test_data/screenshots/battle"


@pytest.fixture(scope="module")
def reader():
    instance = Recognizer()
    try:
        yield instance
    finally:
        instance.close()


def read(name, height=1440):
    image = cv2.imread(str(ROOT / (name + ".png")))
    return cv2.resize(image, (height * 16 // 9, height), interpolation=cv2.INTER_AREA)


@pytest.mark.parametrize("height", [720, 1080, 1440])
def test_real_jp_enemy_and_master_hud(reader, tmp_path, height):
    closed = read("scene/wave_1_of_3", height)
    opened = read("actions/equipment", height)
    h, w = opened.shape[:2]
    ready = opened[int(.401*h):int(.47*h), int(.757*w):int(.796*w)]
    for slot in [1, 2]:
        cv2.imwrite(str(tmp_path / f"master-ready-{slot}.png"), ready)
    for image, expected in [(closed, False), (opened, True)]:
        result = scene(reader, image, {"templates":str(tmp_path)})
        assert result["screen"] == "battle"
        assert result.get("master_open") is expected
        assert result["enemies"] == [1, 2, 3] and result["enemy_target"] == 3
        assert result["master_ready"] == ([2] if expected else [])
        assert result["master_spent"] == []


def test_missing_or_double_marker_fails_closed(reader):
    img = read("scene/wave_1_of_3")
    img[:155, 500:670] = img[:155, 1000:1170]
    result = scene(reader, img, {})
    assert result.get("enemy_target") is None
    img[:155, 1000:1170] = 0
    img[475:775, 2220:2540] = 0
    result = scene(reader, img, {})
    assert result.get("enemy_target") == 2
    assert result["master_open"] is None
    img[:155, 500:985] = 0
    result = scene(reader, img, {})
    assert result.get("enemy_target") is None and 2 not in result["enemies"]


def test_master_target_overlay_never_reads_as_castable(reader, tmp_path):
    image = read("actions/select")
    assert scene(reader, image, {})["screen"] != "battle"
    cv2.imwrite(str(tmp_path/"target.png"), image[340:421, 965:1590])
    assert scene(reader, image, {"templates":str(tmp_path)})["screen"] == "target"


@pytest.mark.parametrize("height", [720,1080,1440])
def test_six_enemy_geometry_only(height):
    from vision import scenes
    # Cross-check only the shared HUD geometry on Mash's six-enemy CN fixture.
    result = scenes.battle_controls(read("actions/cn_attack_button_six_enemies",height), None)
    assert result["enemies"] == [1,2,3,4,5,6]
    assert result["enemy_target"] == 6


def test_order_change_is_not_a_normal_skill_target(reader):
    assert scene(reader, read("actions/jp_order_change_confirm_current"), {})["screen"] == "unknown"
