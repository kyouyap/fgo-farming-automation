from types import SimpleNamespace

import numpy as np

from vision.mirrored_ap import digits


def test_double_read_disagreement_and_confidence():
    def read(images):
        assert len(images) == 6
        return [("666", 1), ("42", 1), ("3", .90), ("666", 1), ("12", 1), ("3", 1)], 0

    ocr = SimpleNamespace(text_recognizer=read)
    reader = SimpleNamespace(session=SimpleNamespace(ocr_service=SimpleNamespace(get_ocr=lambda: ocr)))
    assert digits(reader, [np.zeros((15, 30, 3), dtype=np.uint8)]*3) == ["666", None, None]


def test_single_digit_ap_needs_exact_label_if_number_crop_fails(tmp_path, monkeypatch):
    import json
    from vision import mirrored_ap
    (tmp_path/"counts.json").write_text(json.dumps({"ap":[.49,.53,.1,.05]}))
    monkeypatch.setattr(mirrored_ap, "match", lambda _, path, **kw: "silver" not in path.name)
    for label, expected in [("現在のAP：4/142", "confirm"), ("回復後のAP：4/142", "unknown"), (None, "unknown")]:
        reads = iter([[None,"14個","608","144/142","14","赤銅の果実の消費数：14個"], [label]])
        monkeypatch.setattr(mirrored_ap, "digits", lambda *_: next(reads))
        result = mirrored_ap.detect(object(),np.zeros((392,697,3),np.uint8),tmp_path)
        assert result["screen"] == expected
        if expected == "confirm":
            assert (result["ap"],result["ap_cap"],result["quantity"],result["after_ap"]) == (4,142,14,144)

def test_mirrored_dialog_reads_and_matches_both_ap_caps(tmp_path, monkeypatch):
    import json
    from vision import mirrored_ap
    (tmp_path/"counts.json").write_text(json.dumps({"ap":[.49,.53,.1,.05]}))
    monkeypatch.setattr(mirrored_ap, "match", lambda _, path, **kw: "silver" not in path.name)
    img = np.zeros((392,697,3), np.uint8)
    for after_cap, expected in [(160, "confirm"), (142, "unknown")]:
        monkeypatch.setattr(mirrored_ap, "digits", lambda *_: [
            "5/160", "16個", "608", f"165/{after_cap}", "16", "赤銅の果実の消費数：16個"])
        result = mirrored_ap.detect(object(), img, tmp_path)
        assert result["screen"] == expected
        if expected == "confirm":
            assert (result["ap_cap"], result["quantity"], result["after_ap"]) == (160, 16, 165)
