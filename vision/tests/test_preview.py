import json
from types import SimpleNamespace

import cv2
import numpy as np
import pytest

from vision.worker import recognize


def test_preview_only_for_saved_images_with_matching_title_and_button(tmp_path):
    image = np.random.default_rng(1).integers(0, 255, (440, 868, 3), dtype=np.uint8)
    data = {"size": [868, 440], "viewport": [98, 39, 697, 392]}
    (tmp_path/"preview.json").write_text(json.dumps(data))
    party = tmp_path/"party.png"
    catalog = dict(templates=str(tmp_path), party=str(party))
    reader = SimpleNamespace(anchors=lambda _: [1], rows=lambda *_: [dict(y=.41, grand=True)])

    def read(pixels=None):
        return recognize(reader, cv2.imencode(".png", image)[1], catalog, pixels or [0, 0])

    cv2.imwrite(str(tmp_path/"preview-party.png"), image[45:75, 650:770])
    cv2.imwrite(str(party), cv2.resize(image[39:431, 98:795], (1920, 1080),
                                      interpolation=cv2.INTER_CUBIC)[280:480, 30:900])
    assert not read().get("party_ok")
    cv2.imwrite(str(tmp_path/"preview-start.png"), image[375:403, 727:790])
    assert read()["party_ok"]
    image[130:230, 110:225] = 0
    assert not read()["party_ok"]
    cv2.imwrite(str(tmp_path/"preview-support.png"), image[45:75, 650:770])
    assert read()["screen"] == "unknown"
    (tmp_path/"preview-party.png").unlink()
    cv2.imwrite(str(tmp_path/"preview-friend.png"), image[315:340, 710:733])
    assert not read()["rows"][0].get("friend")
    cv2.imwrite(str(tmp_path/"preview-friend.png"), image[211:235, 710:733])
    assert read()["rows"][0]["friend"]
    with pytest.raises(ValueError, match="wide viewport"):
        read([868, 440])


def test_saved_battle_uses_separate_skill_and_master_origins(tmp_path):
    image = np.random.default_rng(8).integers(0, 255, (440, 868, 3), dtype=np.uint8)
    data = {"size": [868, 440], "viewport": [98, 39, 697, 392],
            "battle": {"skills": 43, "master": 117, "cards": 86}}
    (tmp_path/"preview.json").write_text(json.dumps(data))
    catalog = dict(templates=str(tmp_path))

    def read():
        return recognize(None, cv2.imencode(".png", image)[1], catalog, [0, 0])

    def scaled(offset):
        return cv2.resize(image[39:431, offset:offset+697], (1920, 1080),
                          interpolation=cv2.INTER_CUBIC)

    cv2.imwrite(str(tmp_path/"preview-hud.png"), image[48:92, 570:659])
    cv2.imwrite(str(tmp_path/"preview-menu.png"), image[193:225, 642:674])
    cv2.imwrite(str(tmp_path/"master-ready-1.png"), scaled(117)[420:518, 1315:1402])
    cv2.imwrite(str(tmp_path/"spent-1.png"), scaled(43)[786:886, 66:154])
    result = read()
    assert result["screen"] == "battle" and result["master_ready"] == [1]
    assert result["spent"] == [1] and result["ready"] == []
    assert not result.get("enemy_target")
    image[190:230, 640:680] = 0
    assert not read().get("master_ready")
    image[40:96, 560:670] = 0
    assert read()["screen"] == "unknown"


def test_live_profile_requires_exact_size_and_explicit_opt_in(tmp_path):
    a = np.random.default_rng(22).integers(0,255,(440,868,3),dtype=np.uint8)
    cfg = {"size":[868,440],"viewport":[98,39,697,392],
           "battle":{"skills":43,"master":117,"cards":86}}
    (tmp_path/"preview.json").write_text(json.dumps(cfg))
    catalog = dict(templates=str(tmp_path), mirrored=True)
    def observe():
        return recognize(None, cv2.imencode(".png", a)[1], catalog, [868,440])
    cv2.imwrite(str(tmp_path/"preview-refresh-dialog.png"), a[201:243,281:599])
    cv2.imwrite(str(tmp_path/"preview-refresh-yes.png"), a[334:358,488:601])
    assert observe()["screen"] == "refresh_confirm"
    a[320:370,480:610]=0
    assert observe()["screen"] == "unknown"
    cfg["size"] = [870,440]
    (tmp_path/"preview.json").write_text(json.dumps(cfg))
    with pytest.raises(ValueError, match="calibration"):
        observe()


def test_support_scroll_position_needs_one_complete_thumb():
    from vision.preview import scroll_thumb
    game = np.zeros((392, 697, 3), dtype=np.uint8)
    assert scroll_thumb(game) is None
    game[95:126, 685:694] = 240
    assert scroll_thumb(game) == (95, False)
    game[353:384, 685:694] = 235
    assert scroll_thumb(game) is None
    game[:140] = 0
    assert scroll_thumb(game) == (353, True)


def test_level_cutoff_requires_descending_order_and_lower_level(tmp_path):
    image = np.random.default_rng(11).integers(0, 170, (440, 868, 3), dtype=np.uint8)
    image[134:165, 783:793] = 235
    cfg = {"size": [868, 440], "viewport": [98, 39, 697, 392],
           "battle": {"skills": 43, "master": 117, "cards": 86}}
    (tmp_path/"preview.json").write_text(json.dumps(cfg))
    cv2.imwrite(str(tmp_path/"preview-support.png"), image[45:75, 650:770])
    cv2.imwrite(str(tmp_path/"preview-refresh.png"), image[93:124, 553:595])
    catalog = dict(templates=str(tmp_path), mirrored=True, min_level=120)
    reader = SimpleNamespace(anchors=lambda _: [1], rows=lambda *_: [],
                             last_support_level=lambda _: 104)
    def read():
        return recognize(reader, cv2.imencode(".png", image)[1], catalog, [868, 440])

    assert not read()["end"]
    cv2.imwrite(str(tmp_path/"preview-level-desc.png"), image[90:125, 705:796])
    assert read()["refresh_ready"] and read()["end"]
    doubled = image.repeat(2, axis=0).repeat(2, axis=1)
    high = recognize(reader, cv2.imencode(".png", doubled)[1], catalog, [1736, 880])
    assert high["geometry"]["rect"] == [196, 78, 1394, 784]
    assert high["capture_origins"] == {"skills": 86, "master": 234, "cards": 172}
    assert high["refresh_ready"] and high["scroll_position"] == read()["scroll_position"]
    for level in (120, None, 0, 121):
        reader.last_support_level = lambda _, level=level: level
        assert not read()["end"]
    image[134:165, 783:793] = 0
    assert read()["screen"] == "unknown"


def test_support_header_tolerates_capture_noise_but_rejects_a_different_name():
    from vision.support import Recognizer
    r = Recognizer.__new__(Recognizer)
    original = np.full((48, 490, 3), 205, dtype=np.uint8)
    original[8:44, 20:30] = 10
    baseline = r.header_fingerprint(original)
    assert r.header_fingerprint(original + 2) == baseline
    changed = original.copy()
    changed[10:36, 100:104] = 50
    assert r.header_fingerprint(changed) != baseline


def test_friend_alias_requires_badge_and_confident_exact_name():
    from vision.support import player_alias
    crop = np.full((67, 528, 3), 230, dtype=np.uint8)
    ocr = SimpleNamespace(text_recognizer=lambda _: ([("名前", .99)], 0))
    assert player_alias(ocr, crop, {"名前":"A"}) is None
    crop[10:50, 135:170] = [0, 200, 240]
    assert player_alias(ocr, crop, {"名前":"A"}) == "A"
    assert player_alias(ocr, crop, {"名前2":"B"}) is None
    ocr.text_recognizer = lambda _: ([("名前", .80)], 0)
    assert player_alias(ocr, crop, {"名前":"A"}) is None


def test_party_variant_bound_to_primary_and_bond_badge_to_row(tmp_path):
    import hashlib
    from vision.preview import party_matches, preview
    a = np.random.default_rng(40).integers(0, 255, (440, 868, 3), dtype=np.uint8)
    primary = tmp_path / "party.png"
    cv2.imwrite(str(primary), a[200:260, 200:500])
    digest = hashlib.sha256(primary.read_bytes()).hexdigest()
    variant = tmp_path / f"preview-party-{digest}-alt.png"
    cv2.imwrite(str(variant), a[120:180, 200:500])
    assert party_matches(a[100:190], primary, tmp_path)
    wrong = a[100:190].copy()
    wrong[:, 400:500] = 0
    assert not party_matches(wrong, primary, tmp_path)
    cv2.imwrite(str(primary), a[270:330, 200:500])
    assert not party_matches(a[100:190], primary, tmp_path)
    cfg = {"size":[868,440],"viewport":[98,39,697,392]}
    (tmp_path/"preview.json").write_text(json.dumps(cfg))
    cv2.imwrite(str(tmp_path/"preview-support.png"), a[45:75, 650:770])
    cv2.imwrite(str(tmp_path/"preview-np50-2x.png"), a[188:203,217:231])
    reader = SimpleNamespace(anchors=lambda _: [1], rows=lambda *_: [
        dict(y=.41, grand=True), dict(y=.69, grand=True),
        dict(y=.41, grand=True, bond_np50=False), dict(y=.41, grand=False)])
    result = preview(reader, a, dict(templates=str(tmp_path)))
    assert [row.get("bond_np50") for row in result["rows"]] == [True, None, False, None]


def test_last_level_skips_clipped_row(monkeypatch):
    from vision.support import Recognizer, anchors, rec
    reader = Recognizer.__new__(Recognizer)
    reader.session = SimpleNamespace(ocr_service=None)
    dy = anchors.SUPPORT_CONFIRM_BUTTON_TO_ROW_TOP_DY
    reader.anchors = lambda _: [{"y": y-dy} for y in (.48, .76, 1.04)]
    monkeypatch.setattr(rec, "_support_extract_servant_level",
                        lambda _, img, row: 120 if row["y"] < .86 else 118)
    assert reader.last_support_level(None) == 120
    reader.anchors = lambda _: [{"y": 1.04-dy}]
    assert reader.last_support_level(None) is None


def test_animation_requires_first_turn_hud_and_level_banner_without_attack(tmp_path):
    from pathlib import Path
    image = np.random.default_rng(19).integers(0, 180, (440, 868, 3), dtype=np.uint8)
    cfg = {"size": [868, 440], "viewport": [98, 39, 697, 392],
           "battle": {"skills": 43, "master": 117, "cards": 86}}
    (tmp_path/"preview.json").write_text(json.dumps(cfg))
    for key, crop in [('hud', image[42:94, 568:618]), ('wave-1', image[43:60, 620:650]),
                      ('turn-1', image[83:97, 620:655])]:
        cv2.imwrite(str(tmp_path/f"preview-{key}.png"), crop)

    def screen():
        return recognize(None, cv2.imencode(".png", image)[1],
                         dict(templates=str(tmp_path), mirrored=True), [868, 440])["screen"]

    assert screen() == 'unknown'
    image[328:347, 470:500] = cv2.imread(str(Path(__file__).parents[1]/"skill-level.png"))
    assert screen() == 'skill_animation'
    cv2.imwrite(str(tmp_path/'preview-attack.png'), image[345:383, 703:775])
    assert screen() != 'skill_animation'
    (tmp_path/'preview-attack.png').unlink()
    image[83:97, 620:655] = 0
    assert screen() == 'unknown'


def test_later_turn_requires_two_confident_matching_reads():
    from types import SimpleNamespace
    from vision.preview import later_turn
    image = np.zeros((440, 868, 3), np.uint8)

    def read(words, frame=image):
        ocr = SimpleNamespace(text_recognizer=lambda batch: (words, 0))
        session = SimpleNamespace(ocr_service=SimpleNamespace(get_ocr=lambda: ocr))
        return later_turn(SimpleNamespace(session=session), frame)

    good = ("2ターン", .99)
    assert read([good, good]) == 2
    for other in [("3ターン", .99), ("2ターン", .90), ("2", .99)]:
        assert read([good, other]) is None
    assert read([("1ターン", 1)] * 2) is None
    assert read([good]) is None
    assert read([good, good], image[:-1]) is None


def test_mirrored_second_turn_needs_hud_attack_and_wave(tmp_path, monkeypatch):
    import vision.preview as preview
    image = np.random.default_rng(41).integers(0, 240, (440, 868, 3), dtype=np.uint8)
    cfg = {"size": [868, 440], "viewport": [98, 39, 697, 392],
           "battle": {"skills": 43, "master": 117, "cards": 86}}
    (tmp_path / "preview.json").write_text(json.dumps(cfg))
    for key, crop in [('hud', image[42:94, 568:618]), ('wave-1', image[43:60, 620:650]),
                      ('attack', image[345:383, 703:775])]:
        cv2.imwrite(str(tmp_path / f"preview-{key}.png"), crop)
    monkeypatch.setattr(preview, 'skill_icons', lambda *a: dict(ready=[2], spent=[1]))
    monkeypatch.setattr(preview, 'later_turn', lambda *a: 2)
    def read():
        return preview.preview(None, image, dict(templates=str(tmp_path), mirrored=True))
    assert (read()['screen'], read()['turn']) == ('battle', 2)
    for crop in (image[345:383, 703:775], image[43:60, 620:650], image[42:94, 568:618]):
        original = crop.copy()
        crop[:] = 0
        assert read()['screen'] == 'unknown'
        crop[:] = original


def test_later_hud_allows_changed_counts_only_with_independent_checks(tmp_path, monkeypatch):
    import vision.preview as preview
    image = np.random.default_rng(77).integers(0, 240, (440, 868, 3), dtype=np.uint8)
    cfg = {"size": [868, 440], "viewport": [98, 39, 697, 392],
           "battle": {"skills": 43, "master": 117, "cards": 86}}
    (tmp_path / "preview.json").write_text(json.dumps(cfg))
    for key, crop in [('hud', image[48:92, 570:659]), ('wave-1', image[44:59, 621:656]),
                      ('attack', image[356:382, 681:755])]:
        cv2.imwrite(str(tmp_path / f"preview-{key}.png"), crop)
    image[62:92, 618:659] = 0
    monkeypatch.setattr(preview, 'skill_icons', lambda *a: dict(ready=[2], spent=[]))
    monkeypatch.setattr(preview, 'later_turn', lambda *a: 2)
    def read():
        return preview.preview(None, image, dict(templates=str(tmp_path), mirrored=True))
    assert read()['turn'] == 2
    for crop in (image[48:92, 570:607], image[44:59, 621:656], image[356:382, 681:755]):
        original = crop.copy()
        crop[:] = 0
        assert read()['screen'] == 'unknown'
        crop[:] = original
    monkeypatch.setattr(preview, 'later_turn', lambda *a: None)
    assert read()['screen'] == 'unknown'


def test_yellow_friend_name_requires_separate_gold_badge():
    from vision.support import player_alias
    crop = np.full((92, 528, 3), 230, dtype=np.uint8)
    crop[30:75, 22:145] = [0, 230, 230]
    ocr = SimpleNamespace(text_recognizer=lambda _: ([("Player", .99)], 0))
    assert player_alias(ocr, crop, {"Player": "A"}) is None
    crop[25:72, 170:218] = [0, 165, 240]
    assert player_alias(ocr, crop, {"Player": "A"}) == "A"


def test_proportional_window_maps_to_native_pixels_and_rejects_wrong_aspect(tmp_path):
    cfg = {"size":[868,440], "viewport":[98,39,697,392],
           "battle":{"skills":43,"master":117,"cards":86}}
    (tmp_path/"preview.json").write_text(json.dumps(cfg))
    catalog = dict(templates=str(tmp_path), mirrored=True)
    frame = np.random.default_rng(6).integers(0,255,(660,1302,3),dtype=np.uint8)
    small = cv2.resize(frame,(868,440),interpolation=cv2.INTER_AREA)
    cv2.imwrite(str(tmp_path/"preview-refresh-dialog.png"),small[201:243,281:599])
    cv2.imwrite(str(tmp_path/"preview-refresh-yes.png"),small[334:358,488:601])
    o = recognize(None,cv2.imencode(".png",frame)[1],catalog,[1302,660])
    assert o["screen"] == "refresh_confirm"
    assert o["geometry"]["rect"] == [147,58,1046,588]
    assert o["capture_origins"]["cards"] == 129
    with pytest.raises(ValueError,match="calibration"):
        recognize(None,cv2.imencode(".png",frame[:,:1250])[1],catalog,[1250,660])


def test_skill_animation_recovers_dim_glyphs_but_not_missing_numerals(tmp_path):
    from vision.preview import animation_digits
    rng = np.random.default_rng(45)
    image = np.zeros((440, 868, 3), np.uint8)
    for key, top, value, cutoff in [('turn', 76, 140, .85), ('wave', 39, 150, .93)]:
        ref = rng.choice([40, 210], (18, 37)).astype(np.uint8)
        cv2.imwrite(str(tmp_path / f'preview-{key}-1.png'), ref)
        crop = image[top+5:top+23, 618:655]
        crop[:] = np.where(ref > 145, value if key == 'turn' else 210,
                           value if key == 'wave' else 40)[:, :, None]
        assert animation_digits(image, tmp_path, key, top, cutoff)
        crop[:] = 0
        assert not animation_digits(image, tmp_path, key, top, cutoff)


def test_zero_enemy_requires_calibrated_undimmed_number(tmp_path):
    from vision.preview import enemy_clear
    frame = np.random.default_rng(62).integers(0, 255, (440, 868, 3), dtype=np.uint8)
    viewport = [98, 39, 697, 392]
    assert not enemy_clear(frame, tmp_path, viewport)
    cv2.imwrite(str(tmp_path/'preview-enemy-zero.png'), frame[62:80, 568:672])
    assert enemy_clear(frame, tmp_path, viewport)
    assert not enemy_clear(frame // 2, tmp_path, viewport)
    frame[62:80, 644:659] = 255 - frame[62:80, 644:659]
    assert not enemy_clear(frame, tmp_path, viewport)


def test_mirrored_wave_requires_one_distinct_registered_badge(tmp_path, monkeypatch):
    import vision.preview as preview
    image = np.random.default_rng(33).integers(0, 230, (440, 868, 3), dtype=np.uint8)
    cfg = {"size": [868, 440], "viewport": [98, 39, 697, 392],
           "battle": {"skills": 43, "master": 117, "cards": 86}}
    (tmp_path / "preview.json").write_text(json.dumps(cfg))
    wave = image[43:60, 620:650]
    for key, crop in [('hud', image[42:94, 568:618]), ('wave-2', wave),
                      ('attack', image[345:383, 703:775])]:
        cv2.imwrite(str(tmp_path / f"preview-{key}.png"), crop)
    monkeypatch.setattr(preview, "skill_icons", lambda *a: dict(ready=[2], spent=[1]))
    monkeypatch.setattr(preview, "later_turn", lambda *a: 3)

    def read():
        return preview.preview(None, image, dict(templates=str(tmp_path), mirrored=True))

    result = read()
    assert (result["screen"], result["wave"], result["turn"]) == ("battle", 2, 3)
    cv2.imwrite(str(tmp_path / "preview-wave-1.png"), wave)
    assert read()["screen"] == "unknown"
    wave[:] = 0
    assert read()["screen"] == "unknown"
