from vision.support import Recognizer, MASH
from vision.scenes import scene, wave_number, card_colors
import cv2
import numpy as np

ROOT=MASH/'sidecar/cv-code/tests/test_data/screenshots'
def test_scenes():
    reader=Recognizer()
    try:
        image=np.zeros((1080,1920,3),dtype=np.uint8)
        assert scene(reader,image,{})['screen']=='unknown'
        roi=cv2.imread(str(ROOT/'battle/scene/jp_wave_3_of_3.png'))
        x=int(.587*1920)
        image[:roi.shape[0],x:x+roi.shape[1]]=roi
        assert wave_number(reader,image)==3
        cards=cv2.imread(str(ROOT/'battle/cards/jp_command.png'))
        assert len([c for c in card_colors(reader,cards) if c])==5
    finally:
        reader.close()

def test_recovery_dialog(tmp_path):
    from vision.scenes import confirm_dialog
    img=np.random.default_rng(1).integers(0,255,(360,640,3),dtype=np.uint8)
    assert confirm_dialog(img,tmp_path) is None
    cv2.imwrite(str(tmp_path/"confirm-gold-one.png"),img[90:140,200:320])
    cv2.imwrite(str(tmp_path/"confirm-ok.png"),img[254:290,380:480])
    data=confirm_dialog(img,tmp_path)
    assert data["quantity"]==1 and data["selected"]=="gold"
    cv2.imwrite(str(tmp_path/"confirm-blue-one.png"),img[90:140,200:320])
    assert confirm_dialog(img,tmp_path)["screen"]=="unknown"

def test_only_calibrated_transition_waits(tmp_path):
    reader=Recognizer()
    try:
        img=np.random.default_rng(1).integers(0,255,(360,640,3),dtype=np.uint8)
        cat={"templates":str(tmp_path)}
        assert scene(reader,img,cat)["screen"]=="unknown"
        cv2.imwrite(str(tmp_path/"loading.png"),img[90:140,200:320])
        assert scene(reader,img,cat)["screen"]=="loading"
    finally:
        reader.close()


def test_turn_counter_japanese_layout():
    reader = Recognizer()
    try:
        source = cv2.imread(str(ROOT / 'battle/scene/turn_6.png'))
        for h in (1440, 1080, 720):
            frame = cv2.resize(source, (h * 16 // 9, h), interpolation=cv2.INTER_AREA)
            result = scene(reader, frame, {})
            assert (result['screen'], result['wave'], result['turn']) == ('battle', 1, 6)
    finally:
        reader.close()


def test_animation_overrides_visible_attack(tmp_path):
    reader = Recognizer()
    try:
        img = cv2.imread(str(ROOT / 'battle/scene/wave_1_of_3.png'))
        assert scene(reader, img, {})['screen'] == 'battle'
        cv2.imwrite(str(tmp_path / "animation.png"), img[720:815, 480:580])
        assert scene(reader, img, {"templates": str(tmp_path)})['screen'] == 'loading'
    finally:
        reader.close()


def test_level_up_overlays():
    reader = Recognizer()
    try:
        for filename, expected in [('jp_bond_level_up_2_spartacus', 'bond_up'),
                                   ('jp_master_level_up', 'master_up')]:
            img = cv2.imread(str(ROOT / f'battle_result/{filename}.png'))
            assert scene(reader, img, {})['screen'] == expected
    finally:
        reader.close()


def test_alternate_np_stays_in_its_own_slot(tmp_path, monkeypatch):
    from vision.scenes import command_cards
    monkeypatch.setattr("vision.scenes.card_colors", lambda *_: [])
    ref = np.random.default_rng(2).integers(0, 255, (25, 25, 3), dtype=np.uint8)
    assert cv2.imwrite(str(tmp_path / "np-3-alt.png"), ref)
    for x, expected in [(319, []), (680, [3])]:
        frame = np.zeros((600, 1000, 3), dtype=np.uint8)
        frame[130:155, x:x+25] = ref
        assert command_cards(None, frame, tmp_path, mirrored=True)["nps"] == expected
        assert command_cards(None, frame, tmp_path)["nps"] == []


def test_mirrored_bond_overlay_at_both_display_scales(tmp_path):
    import json
    from vision.worker import recognize
    (tmp_path / "preview.json").write_text(json.dumps({
        "size": [868, 440], "viewport": [98, 39, 697, 392],
        "battle": {"skills": 43, "master": 117, "cards": 86}}))
    src = cv2.imread(str(ROOT / "battle_result/jp_bond_level_up_2_spartacus.png"))
    reader = Recognizer()
    try:
        for scale in (1, 2):
            frame = np.zeros((440*scale, 868*scale, 3), np.uint8)
            frame[39*scale:431*scale, 86*scale:783*scale] = cv2.resize(
                src, (697*scale, 392*scale), interpolation=cv2.INTER_AREA)
            obs = recognize(reader, cv2.imencode(".png", frame)[1],
                            dict(templates=str(tmp_path), mirrored=True), [868*scale, 440*scale])
            assert obs["screen"] == "bond_up"
    finally:
        reader.close()
