"""Recognition of individual support rows, using Mash's local JP resources."""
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
            button = anchors._pick_confirm_button_anchor_for_row(buttons, region, img.shape[:2])
            if not button:
                continue
            panel, owned, _ = skills._support_extract_skill_details(self.store, img, region)
            y = float(button["y"])+anchors.SUPPORT_CONFIRM_BUTTON_TO_ROW_TOP_DY
            rows.append(dict(y=y, panel=panel, skills=owned or [None]*3,
                             name=name, np=item.get("npMatchedName"), level=item.get("servantLevel")))
        return rows
