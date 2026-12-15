import cv2
import numpy as np

from vision.support import SupportOCR
from vision.scenes import match


def test_only_exact_support_inputs_are_reused():
    class Fake:
        calls = 0

        def get_ocr(self):
            return self

        def __call__(self, img):
            self.calls += 1
            return [str(img.sum())], 1

        def text_recognizer(self, images):
            self.calls += 1
            return [str(img.sum()) for img in images], 1

    service = Fake()
    ocr = SupportOCR(service)
    a = np.zeros((8, 12, 3), np.uint8)
    b = a.copy()
    b[3, 0, 0] = 1
    assert ocr(a)[0] == ["0"]
    assert ocr.text_recognizer([a, b])[0] == ["0", "1"]
    ocr.begin_frame()
    assert ocr(a.copy())[0] == ["0"]
    assert ocr.text_recognizer([a.copy(), b.copy()])[0] == ["0", "1"]
    assert service.calls == 2
    assert ocr(b)[0] == ["1"]
    assert ocr.text_recognizer([b, a])[0] == ["1", "0"]
    assert ocr.text_recognizer([a])[0] == ["0"]
    assert service.calls == 5
    ocr.begin_frame()
    ocr.begin_frame()
    assert ocr(a)[0] == ["0"]
    assert service.calls == 6


def test_replaced_or_removed_template_never_matches_from_cache(tmp_path):
    img = np.random.default_rng(2).integers(0, 256, (60, 90, 3), dtype=np.uint8)
    path = tmp_path / "badge.png"
    cv2.imwrite(str(path), img[:25, :25])
    assert match(img, path)
    cv2.imwrite(str(path), 255 - img[:25, :25])
    assert not match(img, path)
    path.unlink()
    assert not match(img, path)
