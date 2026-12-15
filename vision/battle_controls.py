"""Read the JP battle HUD in Mash's 2560x1440 reference coordinates."""
from functools import cache

import cv2
import numpy as np

from vision.support import CODE


@cache
def _references():
    def reference(path):
        image = cv2.imread(str(CODE / "tests/test_data/screenshots/battle" / path))
        if image is None or image.shape[:2] != (1440, 2560):
            raise ValueError("Mashの戦闘画面の手本がありません")
        return cv2.cvtColor(image, cv2.COLOR_BGR2GRAY)

    base = reference("scene/wave_1_of_3.png")
    compact = reference("actions/cn_attack_button_six_enemies.png")
    # Right chevron of an HP bar and the JP master-button inscription.
    tip = base[72:104, 445:468].copy()
    return tip, compact[54:80, 565:583].copy(), base[577:682, 2320:2460].copy()


def _score(area, template):
    return float(cv2.matchTemplate(area, template, cv2.TM_CCOEFF_NORMED).max())


def _highlight(blue, x, y, radius):
    # Both left edges of the diamond must glow. Do not accept a solid blue
    # backdrop, a single edge, or an incomplete transition as confirmation.
    d = np.arange(round(.16 * radius), round(.55 * radius))
    offsets = np.arange(-7, 8)
    edges = []
    for sign in (-1, 1):
        ys = (y + sign * d)[:, None]
        xs = (x - radius + d)[:, None] + offsets
        edges.append(np.any(blue[ys, xs], axis=1).mean())
        if np.any(blue[ys, xs + 23], axis=1).mean() > .65:
            return None
    if min(edges) >= .8:
        return True
    if max(edges) <= .15:
        return False
    return None


def _enemies(gray, blue, normal_tip, small_tip):
    # (class diamond x/y, HP bar end x). Mash numbers the upper row first.
    layouts = [
        (82, normal_tip, [(90+500*i, 87, 463+500*i) for i in range(3)]),
        (66, small_tip, [(282+400*i, 66, 580+400*i) for i in range(3)] +
                        [(85+400*i, 264, 383+400*i) for i in range(3)]),
    ]
    readings = []
    for radius, tip, positions in layouts:
        present = []
        selected = []
        for i, (x, y, end) in enumerate(positions, 1):
            if _score(gray[y-30:y+30, end-25:end+28], tip) < .78:
                continue
            present.append(i)
            if _highlight(blue, x, y, radius):
                selected.append(i)
        if present:
            readings.append((present, selected))
    if len(readings) != 1:
        return [], None
    present, selected = readings[0]
    return present, selected[0] if len(selected) == 1 else None


def battle_controls(img, templates):
    normal, small, label = _references()
    hud = cv2.resize(img, (2560, 1440))[:790]
    gray = cv2.cvtColor(hud, cv2.COLOR_BGR2GRAY)
    blue = cv2.inRange(cv2.cvtColor(hud, cv2.COLOR_BGR2HSV), (94, 100, 155), (115, 255, 255))
    enemies, selected = _enemies(gray, blue, normal, small)
    opened = None
    if _score(gray[557:701, 2280:2500], label) >= .90:
        opened = _highlight(blue, 2390, 624, 132)
    result = dict(enemies=enemies, enemy_target=selected, master_open=opened,
                  master_ready=[], master_spent=[])
    if opened and templates:
        h, w = img.shape[:2]
        for slot, x in enumerate((.708, .777, .848), 1):
            area = img[round(.38*h):round(.49*h), round((x-.033)*w):round((x+.033)*w)]
            for state in ("ready", "spent"):
                path = templates / f"master-{state}-{slot}.png"
                if not path.is_file():
                    continue
                ref = cv2.imread(str(path))
                if (ref is not None and max(cv2.meanStdDev(ref)[1].ravel()) >= 3
                        and all(a <= b for a, b in zip(ref.shape, area.shape))
                        and _score(area, ref) >= .94):
                    result[f"master_{state}"].append(slot)
    return result
