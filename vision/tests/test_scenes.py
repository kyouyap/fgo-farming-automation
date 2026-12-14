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
