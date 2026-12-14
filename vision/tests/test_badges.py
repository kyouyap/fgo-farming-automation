from vision.support import friend_badge
import cv2
import numpy as np

def test_badge_stays_inside_row(tmp_path):
    rng=np.random.default_rng(2)
    img=rng.integers(0,255,(720,1280,3),dtype=np.uint8)
    cv2.imwrite(str(tmp_path/'friend.png'),img[300:325,400:480])
    assert friend_badge(img,0.42,tmp_path) is True
    assert friend_badge(img,0.70,tmp_path) is None
