"""Recognition of individual support rows, using Mash's local JP resources."""
import hashlib
import os
import sys
from pathlib import Path

MASH = Path(__file__).resolve().parents[1]/".local/upstream/mash"
CODE = MASH/"sidecar/cv-code"
SERVERS = MASH/"src-tauri/resources/servers"
sys.path.insert(0, str(CODE))
os.environ["PYTHONPATH"] = str(CODE)
from mash_cv.core.session import CvSession
from mash_cv.support import anchors, skills, recognition as rec


def same_row(item, buttons, shape):
    """Bind both OCR strips and skill slots to one visible row button."""
    matches = [b for b in buttons if anchors._pick_confirm_button_anchor_for_row(
        [b], item["rowRegion"], shape) is not None]
    if len(matches) != 1:
        return None
    button = matches[0]
    top = float(button["y"])
    if item.get("scoreAnchor") != button:
        return None
    if not (0 <= top and top + .24 <= 1):
        return None
    name, np = item.get("nameRegion"), item.get("npRegion")
    if not name or not np or name["y"] >= np["y"]:
        return None
    for region in (name, np):
        if not (top <= region["y"] < region["y"] + region["h"] <= top + .24):
            return None
    return button


class Recognizer:
    def __init__(self):
        self.session = CvSession()
        self.session.ocr_service.set_server("JP")
        self.store = self.session.store
        self.store.load_templates(str(SERVERS/"shared/templates"), key_prefix="shared")
        self.store.load_templates(str(SERVERS/"jp/templates"), append=True)

    def close(self):
        self.session.close()

    def anchors(self, img):
        return anchors._support_find_confirm_button_anchors(self.store, img)

    def rows(self, img, catalog):
        buttons = self.anchors(img)
        if not buttons:
            return []
        name = catalog.get("name")
        if name:
            result = rec._find_supports(
                self.session.ocr_service, self.store, img, rec.SUPPORT_LIST_REGION,
                name, catalog["nps"], rec.SUPPORT_NAME_THRESHOLD, rec.SUPPORT_NP_THRESHOLD,
                rec.SUPPORT_ROW_PAIR_DY, True, require_np_match=True,
            )
            if result.get("error"):
                raise ValueError(result["error"])
            candidates = result["supports"]
        else:
            candidates = [{"rowRegion":{"y":float(b["y"])+anchors.SUPPORT_CONFIRM_BUTTON_TO_ROW_TOP_DY}}
                          for b in buttons]
        rows = []
        for item in candidates:
            region = item["rowRegion"]
            button = (same_row(item, buttons, img.shape[:2]) if name else
                      anchors._pick_confirm_button_anchor_for_row(buttons, region, img.shape[:2]))
            if name and not button:
                raise ValueError("サポートの行を特定できません")
            if not button:
                continue
            panel, owned, _ = skills._support_extract_skill_details(self.store, img, region)
            anchor = anchors._support_score_anchor_from_row_anchor(button)
            kind = anchors._support_panel_kind_from_anchor(img, anchor)
            if kind != "owned" or panel != kind:
                panel, owned = kind if kind == "append" else None, None
            y = float(button["y"])+anchors.SUPPORT_CONFIRM_BUTTON_TO_ROW_TOP_DY
            h, w = img.shape[:2]
            # Compare the same row's player header without retaining names or pixels.
            header = img[int(max(0, y-.116)*h):int((y-.052)*h), int(.2*w):int(.62*w)]
            fingerprint = hashlib.sha256(header.tobytes()).hexdigest()
            rows.append(dict(y=y, fingerprint=fingerprint, panel=panel, skills=owned or [None]*3,
                             name=name, np=item.get("npMatchedName"), level=item.get("servantLevel"), **badges(self.store,img,y,catalog)))
        return rows


def friend_badge(img, y, templates):
    import cv2
    h = img.shape[0]
    # Restrict all comparisons to this row, never the adjacent user's label.
    crop = img[int(max(0,y-.107)*h):int(min(1,y+.138)*h)]
    matches = []
    for key in ("friend", "guest", "follow"):
        path = templates/f"{key}.png"
        if not path.exists():
            continue
        ref = cv2.imread(str(path))
        if ref is None or ref.std() < 2 or any(a>b for a,b in zip(ref.shape,crop.shape)):
            continue
        if cv2.matchTemplate(crop, ref, cv2.TM_CCOEFF_NORMED).max() >= .94:
            matches.append(key)
    if len(matches)==1:
        return matches[0]=="friend"
    return None


def badges(store, img, y, catalog):
    from mash_cv.support.craft_essence import _verify_support_ce
    if not catalog.get("templates"):
        return {}
    templates = Path(catalog["templates"])
    info = {"friend":friend_badge(img,y,templates)}
    ce = catalog.get("ce")
    path = templates/f"ce-{ce}.png"
    if ce and path.is_file() and .25 <= y <= .86:
        region = {"x":.030,"y":y-.116+.200-.040,"w":.145,"h":.080}
        match = _verify_support_ce(store,img,region,str(path),.85)
        if match["passed"]:
            info["ce"] = ce
            check = _verify_support_ce(store,img,region,str(path),.85,mlb_required=True)
            if check["passed"]:
                info["mlb"]=True
            elif check.get("iconChecks") and check["iconChecks"][0]["score"] < .45:
                info["mlb"]=False
    return info
