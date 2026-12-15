"""Recognition of individual support rows, using Mash's local JP resources."""
import hashlib
from functools import cached_property
import os
import sys
from pathlib import Path

MASH = Path(__file__).resolve().parents[1]/".local/upstream/mash"
CODE = MASH/"sidecar/cv-code"
SERVERS = MASH/"src-tauri/resources/servers"
sys.path.insert(0, str(CODE))
os.environ["PYTHONPATH"] = str(CODE)
from mash_cv.core.session import CvSession
from mash_cv.support import anchors, craft_essence as ce, grand, scores, skills, recognition as rec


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


def player_alias(ocr, crop, aliases):
    # The gold badge separates the outlined name from the master level.
    import cv2
    import numpy as np
    if crop.shape[0] < 32 or crop.shape[1] < 60:
        return None
    hsv = cv2.cvtColor(crop, cv2.COLOR_BGR2HSV)[9:-6, 12:]
    saturation = hsv[:, :, 1]
    badge = np.flatnonzero((saturation > 110).sum(axis=0) > 5)
    if badge.size and badge[0] < 24:
        # Yellow player names are saturated too. Isolate the orange badge.
        gold = ((hsv[:,:,0] > 9) & (hsv[:,:,0] < 25)
                & (saturation > 110) & (hsv[:,:,2] > 130))
        badge = np.flatnonzero(gold.sum(axis=0) > 5)
    if not badge.size or badge[0] < 24:
        return None
    name = crop[6:, 10:int(badge[0])+6]
    words, _ = ocr.text_recognizer([name])
    if words and len(words) == 1 and words[0][1] >= .96:
        return aliases.get(words[0][0].strip())
    return None


class SupportOCR:
    """Reuse only identical JP support OCR inputs across adjacent checks."""

    def __init__(self, service):
        self.service = service
        self.current = {}
        self.previous = {}

    def begin_frame(self):
        self.previous, self.current = self.current, {}

    def get_ocr(self):
        return self if self.service.get_ocr() is not None else None

    def _read(self, batch, images):
        key = batch, tuple((im.shape, im.dtype.str, hashlib.sha256(im.tobytes()).digest())
                           for im in images)
        result = self.current.get(key, self.previous.get(key))
        if result is None:
            ocr = self.service.get_ocr()
            result, elapsed = ocr.text_recognizer(images) if batch else ocr(images[0])
        else:
            elapsed = 0.0
        if result:
            self.current[key] = result
        return result, elapsed

    def __call__(self, image):
        return self._read(False, [image])

    def text_recognizer(self, images):
        return self._read(True, images)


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

    def header_fingerprint(self, header):
        """Keep a fixed reference for a short sequence of guarded live reads."""
        import cv2
        from collections import deque
        if not hasattr(self, "_headers"):
            self._headers = deque(maxlen=4)
        for reference, digest in self._headers:
            if reference.shape != header.shape:
                continue
            delta = cv2.absdiff(header, reference)
            if delta.max() <= 12 and delta.mean() <= 2:
                return digest
        digest = hashlib.sha256(header.tobytes()).hexdigest()
        self._headers.append((header.copy(), digest))
        return digest

    @cached_property
    def support_ocr(self):
        return SupportOCR(self.session.ocr_service)

    def last_support_level(self, img):
        # A clipped bottom row can flicker between a level and None, changing
        # the refresh decision between successive reads of a stationary list.
        centers = (b["y"] + anchors.SUPPORT_CONFIRM_BUTTON_TO_ROW_TOP_DY
                   for b in self.anchors(img))
        y = max((y for y in centers if .25 <= y <= .86), default=None)
        if y is not None:
            return rec._support_extract_servant_level(self.support_ocr, img, {"y": y})
        return None

    def rows(self, img, catalog):
        self.support_ocr.begin_frame()
        candidates = catalog.get("candidates")
        if not candidates:
            return self._rows(img, catalog)
        rows = []
        for name, nps in candidates.items():
            rows.extend(self._rows(img, dict(catalog, name=name, nps=nps)))
        # Never guess between two OCR identities assigned to one physical row.
        return sorted([r for r in rows if sum(abs(other["y"]-r["y"]) < .06
                                               for other in rows) == 1], key=lambda r: r["y"])

    def _rows(self, img, catalog):
        ocr = self.support_ocr if catalog.get("mirrored") else self.session.ocr_service
        buttons = self.anchors(img)
        if not buttons:
            return []
        name = catalog.get("name")
        read_details = bool(name or catalog.get("read_details"))
        if read_details:
            result = rec._find_supports(
                ocr, self.store, img, rec.SUPPORT_LIST_REGION,
                name or "", catalog.get("nps", []), rec.SUPPORT_NAME_THRESHOLD, rec.SUPPORT_NP_THRESHOLD,
                rec.SUPPORT_ROW_PAIR_DY, True, require_np_match=bool(name), match_any_servant=not name,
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
            button = (same_row(item, buttons, img.shape[:2]) if read_details else
                      anchors._pick_confirm_button_anchor_for_row(buttons, region, img.shape[:2]))
            if name and not button:
                # A partial bottom row can expose both OCR labels but not
                # the full skills. Never select it or mix it with another row.
                anchor = item.get("scoreAnchor")
                if (catalog.get("mirrored") and anchor in buttons
                        and float(anchor["y"]) + .24 > 1 and region["y"] > anchor["y"]):
                    continue
                raise ValueError("サポートの行を特定できません")
            if not button:
                continue
            # The list may contain both ordinary and Grand rows at once.
            badge, = grand._support_grand_badge_scores_per_anchor(self.store, img, [button])
            is_grand = None if badge is None else badge >= grand.SUPPORT_GRAND_BADGE_MATCH_THRESHOLD
            if not read_details and is_grand:
                item.update(scores._support_read_score_info(ocr, img, button))
            panel, owned, _ = skills._support_extract_skill_details(self.store, img, region)
            anchor = anchors._support_score_anchor_from_row_anchor(button)
            kind = anchors._support_panel_kind_from_anchor(img, anchor)
            if kind != "owned" or panel != kind:
                panel, owned = kind if kind == "append" else None, None
            y = float(button["y"])+anchors.SUPPORT_CONFIRM_BUTTON_TO_ROW_TOP_DY
            h, w = img.shape[:2]
            # Never log the player name. Exclude animated CE decorations in
            # mirrored captures and compare only against in-memory references.
            if catalog.get("mirrored"):
                header = img[int((y-.114)*h):int((y-.073)*h), int(.30*w):int(.565*w)]
                fingerprint = self.header_fingerprint(header)
            else:
                header = img[int(max(0, y-.116)*h):int((y-.052)*h), int(.2*w):int(.62*w)]
                fingerprint = hashlib.sha256(header.tobytes()).hexdigest()
            alias = None
            if catalog.get("player_aliases") and catalog.get("mirrored") and .25 <= y <= .86:
                crop = img[int((y-.14)*h):int((y-.055)*h), int(.29*w):int(.565*w)]
                alias = player_alias(ocr.get_ocr(), crop, catalog["player_aliases"])
            rows.append(dict(
                player_alias=alias, y=y, fingerprint=fingerprint, panel=panel, skills=owned or [None]*3,
                name=name, np=item.get("npMatchedName"), level=item.get("servantLevel"),
                np_level=item.get("npLevel"), grand=is_grand,
                class_score=item.get("starMapScore"),
                grand_score=item.get("grandStarMapScore") if is_grand else None,
                **badges(self.store, img, button, catalog, is_grand),
            ))
        return rows


def friend_badge(img, y, templates, reference_height=None):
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
        if ref is None:
            continue
        if reference_height and reference_height != h:
            scale = h / reference_height
            if any(not 1 <= round(a * scale) <= b for a, b in zip(ref.shape[:2], crop.shape[:2])):
                continue
            ref = cv2.resize(ref, None, fx=scale, fy=scale, interpolation=cv2.INTER_AREA)
        if max(cv2.meanStdDev(ref)[1].ravel()) < 2 or any(a>b for a,b in zip(ref.shape,crop.shape)):
            continue
        if cv2.matchTemplate(crop, ref, cv2.TM_CCOEFF_NORMED).max() >= .94:
            matches.append(key)
    if len(matches)==1:
        return matches[0]=="friend"
    return None


def grand_slot(top, slot):
    # Mash runner/support/craft_essence.rs, relative to the confirm button.
    # Zero-based slots: main CE, bond CE, reward CE.
    return dict(x=.172, y=top + .020 + .064 * slot, w=.124, h=.064)


def bond_np50(store, img, region):
    # Check both icons. An empty slot or conflicting readings prove neither mode.
    np = ce._verify_ce_decoration_icon(
        store, img, region, ce.CE_GRAND_BOND_NP_TEMPLATE, "grandBondNp",
        dict(x=-.08, y=-.45, w=.66, h=1.20))
    ordinary = ce._verify_ce_decoration_icon(
        store, img, region, ce.CE_GRAND_BOND_TEMPLATE, "grandBond",
        dict(x=-.05, y=-.35, w=.58, h=1.05))
    return np["passed"] if np["passed"] != ordinary["passed"] else None


def check_ce(store, img, region, templates, ce_id):
    path = templates / f"ce-{ce_id}.png"
    if not ce_id or not path.is_file():
        return None, None
    match = ce._verify_support_ce(store, img, region, str(path), .85)
    if not match["passed"]:
        return None, None
    check = ce._verify_support_ce(store, img, region, str(path), .85, mlb_required=True)
    if check["passed"]:
        return ce_id, True
    if check.get("iconChecks") and check["iconChecks"][0]["score"] < .45:
        return ce_id, False
    return ce_id, None


def badges(store, img, button, catalog, is_grand):
    top = float(button["y"])
    y = top + anchors.SUPPORT_CONFIRM_BUTTON_TO_ROW_TOP_DY
    if not .25 <= y <= .86:
        return {}
    info = {}
    if is_grand:
        info["bond_np50"] = bond_np50(store, img, grand_slot(top, 1))
    if not catalog.get("templates"):
        return info
    templates = Path(catalog["templates"])
    info["friend"] = friend_badge(img, y, templates, catalog.get("friend_template_height"))
    main = grand_slot(top, 0) if is_grand else dict(x=.030, y=top+.160, w=.145, h=.080)
    info["ce"], info["mlb"] = check_ce(store, img, main, templates, catalog.get("ce"))
    if is_grand and catalog.get("reward_ce"):
        reward, info["reward_mlb"] = check_ce(
            store, img, grand_slot(top, 2), templates, catalog["reward_ce"])
        if reward is not None:
            info["reward_ce_matched"] = True
    return info
