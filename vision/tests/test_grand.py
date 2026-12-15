"""Offline JP fixtures from the pinned Mash checkout."""
import shutil

import cv2
import pytest

from vision.support import CODE, Recognizer

DATA = CODE / "tests/test_data"


@pytest.fixture(scope="module")
def reader():
    r = Recognizer()
    try:
        yield r
    finally:
        r.close()


def frame(suffix, height):
    path = DATA / "screenshots/support" / f"jp_{suffix}.png"
    return cv2.resize(cv2.imread(str(path)), (height * 16 // 9, height),
                      interpolation=cv2.INTER_AREA)


@pytest.mark.parametrize("height", [1440, 1080, 720])
@pytest.mark.parametrize("suffix,expected", [
    ("14_16_62_16", [(14, 16, False, 48), (62, 16, True, None)]),
    ("31_16_0_16", [(31, 16, False, None), (0, 16, False, 48)]),
    ("9_15_5_8", [(9, 15, False, 48), (5, 8, None, 48)]),
])
def test_grand_slots_are_local_to_each_visible_row(reader, tmp_path, height, suffix, expected):
    shutil.copy(DATA / "support/ce_48_card.png", tmp_path / "ce-48.png")
    img = frame(f"score_grand_{suffix}", height)
    rows = reader.rows(img, dict(templates=str(tmp_path), ce=48, reward_ce=48, read_details=True))
    visible = [r for r in rows if .25 <= r["y"] <= .86]
    assert len(visible) == 2
    assert all(r.get("grand") is True for r in visible)
    assert [(r["class_score"], r["grand_score"], r["bond_np50"], r.get("ce"))
            for r in visible] == expected
    for r in visible:
        if r.get("ce"):
            assert r["mlb"] is True
        assert not r.get("reward_ce_matched")


@pytest.mark.parametrize("height", [1440, 1080, 720])
def test_grand_named_match_with_np50(reader, height):
    img = frame("score_grand_14_16_62_16", height)
    row, = reader.rows(img, dict(name="マルタ", nps=["荒れ狂う哀しき竜よ"]))
    assert row.get("grand") is True
    assert (row["np_level"], row["level"], row["skills"]) == (5, 120, [10]*3)
    assert (row["class_score"], row["grand_score"], row["bond_np50"]) == (62, 16, True)


def test_ordinary_support_is_not_grand(reader):
    row, = reader.rows(frame("select", 720),
                       dict(name="アルトリア・キャスター", nps=["きみをいだく希望の星"]))
    assert row.get("grand") is False
    assert row["class_score"] == 38 and row["np_level"] == 2
    assert row.get("grand_score") is None and row.get("bond_np50") is None


def test_missing_grand_marker_is_not_inferred_from_other_row(reader):
    img = frame("score_grand_14_16_62_16", 1440)
    img[390:480, 430:500] = 0
    a, b = reader.rows(img, {})[:2]
    assert a.get("grand") is not True and b.get("grand") is True


def test_np_level_without_name_handles_clipped_row(reader):
    rows = reader.rows(frame("score_grand_31_16_0_16", 720), dict(read_details=True))
    assert [(r.get("np_level"), r.get("level")) for r in rows] == [(3, 104), (5, 106)]


@pytest.mark.parametrize("height", [1440, 1080, 720])
def test_reference_friend_icon_scales_without_accepting_nonfriends(reader, tmp_path, height):
    ref = frame("score_grand_14_16_62_16", 1440)[630:727, 2240:2347]
    assert cv2.imwrite(str(tmp_path / "friend.png"), ref)
    catalog = dict(templates=str(tmp_path), friend_template_height=1440)
    rows = reader.rows(frame("score_grand_31_16_0_16", height), catalog)
    assert [r.get("friend") for r in rows[:2]] == [True, True]
    rows = reader.rows(frame("score_grand_9_15_5_8", height), catalog)
    assert all(r.get("friend") is not True for r in rows)
