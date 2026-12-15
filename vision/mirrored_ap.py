"""JP 868pt AP dialog. All points are relative to the calibrated viewport."""
import json
import re

import cv2

from vision.scenes import match


def digits(reader, patches):
    frames = [cv2.resize(p, None, fx=4, fy=4, interpolation=cv2.INTER_CUBIC) for p in patches]
    values, _ = reader.session.ocr_service.get_ocr().text_recognizer(frames + [255-p for p in frames])
    n = len(frames)
    if len(values) != 2*n:
        return [None]*n
    return [a if a == b and min(s, t) >= .98 else None
            for (a, s), (b, t) in zip(values[:n], values[n:])]


def detect(reader, img, root):
    layout = root / "counts.json"
    if reader is None or not layout.is_file() or img.shape[:2] != (392, 697):
        return None

    def hit(name, x, y, w, h):
        area = img[y:y+h, x:x+w]
        path = root/(name+".png")
        if match(area, path, threshold=.972):
            return True
        # Smooth 1x vs downsampled Retina text edges only on the heading.
        # Fruit, OK button, stock, amount and AP still require separate checks.
        if name != "preview-fruit-dialog" or not path.is_file():
            return False
        ref = cv2.imread(str(path))
        if ref is None or ref.shape != (24, 184, 3) or ref.std() < 1:
            return False
        return cv2.matchTemplate(cv2.GaussianBlur(area, (3, 3), 0),
                                 cv2.GaussianBlur(ref, (3, 3), 0),
                                 cv2.TM_CCOEFF_NORMED).max() >= .972

    def region(key):
        x, y, w, h = json.loads(layout.read_text())[key]
        return img[round(y*392):round((y+h)*392), round(x*697):round((x+w)*697)]

    unknown = {"screen": "unknown"}
    if hit("preview-fruit-dialog", 233, 15, 212, 40):
        kinds = [k for k in ("bronze", "silver") if hit("preview-kind-"+k, 145, 53, 192, 80)]
        if len(kinds) != 1 or not hit("confirm-ok", 370, 294, 148, 43):
            return unknown
        # The entire label shifts left by half a glyph at 10+ items.
        # Read the full label and cross-check against the icon and count.
        ap, amount, stock, after, maximum, label = digits(reader, [
            region("ap"), img[192:209,390:434], img[60:84,427:474],
            img[244:264,345:426], img[150:174,518:550], img[191:210,236:436]])
        if ap is None:
            # A centred one-digit AP leaves the colon on the crop boundary.
            # Re-read the entire labelled line with the same dual OCR checks.
            line, = digits(reader, [img[209:230,246:435]])
            full = re.fullmatch(r"現在のAP[:：]([0-9]{1,4}/[1-9][0-9]{0,2})", line or "")
            if not full:
                return unknown
            ap = full[1]
        ap = ap.lstrip(":：")
        after = (after or "").lstrip(":：")
        fruit = {"bronze": "赤銅", "silver": "白銀"}[kinds[0]]
        if not amount or (label or "").replace(":", "：") != f"{fruit}の果実の消費数：{amount}":
            return unknown
        ap_fraction = r"([0-9]{1,4})/([1-9][0-9]{0,2})"
        current = re.fullmatch(ap_fraction, ap)
        projected = re.fullmatch(ap_fraction, after)
        if not (current and projected and current[2] == projected[2]
                and re.fullmatch(r"[1-9][0-9]{0,2}", maximum or "")
                and re.fullmatch(r"[1-9][0-9]{0,2}個", amount)
                and re.fullmatch(r"[0-9]{1,5}", stock or "")):
            return unknown
        return dict(screen="confirm", selected=kinds[0], quantity=int(amount[:-1]), quantity_max=int(maximum),
                    after_ap=int(projected[1]), stock={kinds[0]: int(stock)}, ap=int(current[1]),
                    ap_cap=int(current[2]), confirm_at=[445/697, 317/392])
    if hit("preview-refill-top", 525, 53, 30, 177) and hit("preview-refill-list", 140, 222, 202, 72):
        return dict(screen="refill_top")
    if not hit("preview-refill-bottom", 525, 143, 30, 174):
        return None
    kinds = {"bronze": 271, "silver": 110}
    if not all(hit("item-"+k, 148, y-34, 184, 69) for k, y in kinds.items()):
        return unknown
    values = digits(reader, [region(k) for k in kinds] + [img[277:297,235:269]])
    counts, minimum = values[:2], values[2]
    required = re.fullmatch(r"([1-9][0-9]{0,2})個消", minimum or "")
    if required is None:
        return unknown
    if not all(re.fullmatch(r"[0-9]{1,5}", v or "") for v in counts):
        return unknown
    return dict(screen="refill", bronze_required=int(required[1]), stock={k: int(v) for k, v in zip(kinds, counts)},
                items={k: [191/697, y/392] for k, y in kinds.items()})
