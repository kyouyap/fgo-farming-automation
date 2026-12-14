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
