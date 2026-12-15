"""Window calibration. Live use requires an explicit mirrored quest."""
import hashlib
import json
import re
from pathlib import Path

import cv2
import numpy as np

from vision.mirrored_ap import detect as detect_ap
from vision.scenes import match, skill_icons, command_cards, RESULTS, scene


def registered_number(root, key, matches):
    numbers = {int(m[1]) for file in root.glob(f"preview-{key}-*.png")
               if (m := re.fullmatch(rf"preview-{key}-([1-9][0-9]{{0,2}})(?:-2x)?[.]png", file.name))
               and int(m[1]) <= 255}
    hits = [number for number in numbers if matches(number)]
    return hits[0] if len(hits) == 1 else None


def animation_digits(image, root, key, top, threshold, number=1):
    # FGO removes the opaque HUD background during skills. Compare bright glyphs.
    area = cv2.cvtColor(image[top:top+30, 600:686], cv2.COLOR_BGR2GRAY)
    for suffix in ("-2x", ""):
        path = root / f"preview-{key}-{number}{suffix}.png"
        if not path.is_file():
            continue
        ref = cv2.imread(str(path), cv2.IMREAD_GRAYSCALE)
        if ref is None or any(a < b for a, b in zip(area.shape, ref.shape)):
            continue
        for cutoff in (145, 155) if key == "wave" else (145, 135):
            glyph = (ref > cutoff).astype(np.uint8)
            if glyph.min() == glyph.max():
                continue
            _, score, _, (x, y) = cv2.minMaxLoc(cv2.matchTemplate(
                (area > cutoff).astype(np.uint8), glyph, cv2.TM_CCOEFF_NORMED))
            if score >= threshold:
                return True
            # At 1x the suffix is blurred. Require the numeral itself at
            # the same match location before accepting the softer text.
            if key == "turn" and number == 1 and cutoff == 135 and ref.shape == (18, 37) and score >= .82:
                if cv2.matchTemplate(area[y+2:y+16, x+5:x+14], ref[2:16, 5:14],
                                     cv2.TM_CCOEFF_NORMED).max() >= .80:
                    return True
    return False


def cooldown_digits(image, path):
    # The "あと13" glyphs are outlined over an animated background.
    if not path.is_file():
        return False
    ref = cv2.imread(str(path), cv2.IMREAD_GRAYSCALE)
    if ref is None or ref.shape != (19, 54) or image.shape[:2] != (440, 868):
        return False
    patch = cv2.cvtColor(image[230:259, 730:802], cv2.COLOR_BGR2GRAY)
    edges = cv2.Laplacian(patch, cv2.CV_32F)
    digits = cv2.Laplacian(ref, cv2.CV_32F)[3:-3, 5:-5]
    _, score, _, (x, y) = cv2.minMaxLoc(cv2.matchTemplate(edges, digits, cv2.TM_CCOEFF_NORMED))
    # A moving weapon can cross the label. Check the "13" separately.
    return bool(score >= .84 or (score >= .78 and cv2.matchTemplate(
        edges[y:y+13, x+17:x+31], digits[:, 17:31], cv2.TM_CCOEFF_NORMED).max() >= .90))


def scroll_thumb(game):
    """Read the white handle on the dark support track in native pixels."""
    h, w = game.shape[:2]
    start, stop = round(.236*h), round(.986*h)
    strip = game[start:stop, round(.986*w):round(.992*w)]
    light = (strip.min(axis=2) > 190).mean(axis=1) >= .75
    changes = np.flatnonzero(np.diff(np.r_[False, light, False]))
    runs = [(start + int(a), start + int(b)) for a, b in changes.reshape(-1, 2)
            if b-a >= .036*h]
    if len(runs) != 1:
        return None
    top, bottom = runs[0]
    return top, bottom >= stop - .014*h


def party_matches(game, path, root):
    if not path or not Path(path).is_file():
        return False
    if match(game, path):
        return True
    # The session pins the primary image as party.png. Key alternate full
    # lineups by its content so a different quest cannot inherit them.
    key = hashlib.sha256(Path(path).read_bytes()).hexdigest()
    primary = cv2.imread(str(path))
    if primary is None:
        return False
    for variant in root.glob(f"preview-party-{key}-*.png"):
        ref = cv2.imread(str(variant))
        if ref is not None and ref.shape == primary.shape and match(game, variant):
            return True
    return False


def later_turn(reader, image):
    """Only the calibrated JP layout. A missing first-turn badge is not proof of turn 2."""
    if reader is None or image.shape[:2] != (440, 868):
        return None
    patches = [cv2.resize(image[t:b, 618:675], None, fx=k, fy=k)
               for t, b, k in ((80, 99, 4), (82, 98, 5))]
    words, _ = reader.session.ocr_service.get_ocr().text_recognizer(patches)
    if not words or len(words) != 2:
        return None
    (a, sa), (b, sb) = words
    if a != b or min(sa, sb) < .98 or not re.fullmatch(r"[1-9][0-9]{0,2}ターン", a or ""):
        return None
    turn = int(a[:-3])
    return turn if turn > 1 else None


def enemy_clear(image, root, viewport):
    """Opt in with a calibrated JP ENEMY / remaining-zero strip."""
    path = root / "preview-enemy-zero.png"
    if not path.is_file():
        return False
    x, y, w, h = viewport
    game = image[y:y+h, x:x+w]
    if (w, h) != (697, 392):
        game = cv2.resize(game, (697, 392), interpolation=cv2.INTER_AREA)
    strip = game[23:41, 470:574]
    ref = cv2.imread(str(path))
    if ref is None or ref.shape != strip.shape or ref.std() < 1:
        return False
    # Correlation alone also matches the dimmed HUD behind results.
    delta = cv2.absdiff(strip, ref)
    return (delta.mean() < 10 and delta[:, 76:91].mean() < 7
            and cv2.matchTemplate(strip[:, 76:91], ref[:, 76:91],
                                  cv2.TM_CCOEFF_NORMED).max() >= .96)


def preview(reader, image, catalog):
    root = Path(catalog.get("templates") or ".")
    settings = root / "preview.json"
    if not catalog.get("templates") or not settings.is_file():
        return None
    data = json.loads(settings.read_text())
    height, width = image.shape[:2]
    if data["size"] != [width, height]:
        return None
    x, y, w, h = data["viewport"]
    if not (0 <= x < x+w <= width and 0 <= y < y+h <= height and abs(w/h-16/9) < .01):
        raise ValueError("invalid preview viewport")
    result = dict(screen="unknown", rows=[], geometry=dict(rect=[x, y, w, h]))

    mirrored = catalog.get("mirrored") is True
    if mirrored:
        offsets = data.get("battle", {})
        if not all(type(offsets.get(k)) is int and 0 <= offsets[k] <= width-w
                   for k in ("skills", "master", "cards")):
            raise ValueError("missing battle calibration")
        result["capture_origins"] = offsets
        ap = detect_ap(reader, image[y:y+h, x:x+w], root)
        if ap:
            result.update(ap)
            return result

    def badge(key, left, top, right, bottom, threshold=.96):
        area = image[y+int(max(0, top)*h):y+int(min(1, bottom)*h),
                     max(0, x+int(left*w)):x+int(right*w)]
        return bool(area.size and any(
            # Outer pixels of the side class icons show the animated background.
            match(area, root/f"preview-{key}{suffix}.png", threshold=threshold,
                  inset=4 if key in ("enemy-1", "enemy-3") else 0)
            for suffix in ("", "-2x")
        ))

    if mirrored and badge("refresh-dialog", .21, .37, .78, .57):
        if badge("refresh-yes", .50, .70, .78, .86):
            result.update(screen="refresh_confirm")
        return result

    # The battle HUD remains visible behind some result overlays.
    if mirrored:
        if badge("defeat", .31, .20, .69, .60):
            result.update(screen="defeat")
            return result
        if badge("repeat", .24, .10, .73, .21) and badge("repeat-button", .50, .74, .76, .90):
            result.update(screen="repeat")
            return result
        if badge("loot", .04, 0, .30, .13) and badge("result-next", .74, .81, .98, .96):
            result.update(screen="loot")
            return result
        if badge("result-title", .30, 0, .65, .14):
            if badge("bond-up", .45, .10, .99, .31):
                result.update(screen="bond_up")
                return result
            if badge("result-exp", .44, .19, .73, .37):
                result.update(screen="exp")
                return result

    if (mirrored and not badge("result-title", .30, 0, .65, .14)
            and enemy_clear(image, root, data["viewport"])
            and not badge("attack", .78, .73, 1.01, .95, .65)
            and not badge("cards", .87, .85, 1.03, .97)):
        result.update(screen="enemy_clear")
        return result

    support = badge("support", .70, 0, 1, .12)
    party = badge("party", .70, 0, 1, .12)
    if not support and catalog.get("battle_templates"):
        root = Path(catalog["battle_templates"])
    if not support and not party and data.get("battle"):
        # On wide phones FGO positions the two skill bars relative to
        # opposite edges. Each group has a separate tap origin.
        def view(name):
            left = data["battle"][name]
            if not 0 <= left <= width-w:
                raise ValueError("invalid battle origin")
            return cv2.resize(image[y:y+h, left:left+w], (1920, 1080),
                              interpolation=cv2.INTER_CUBIC)

        cards = badge("cards", .87, .85, 1.03, .97)
        battle = badge("hud", .64, 0, .85, .17)
        if (mirrored and not cards and (width, height) == (868, 440)
                and match(image[325:350, 395:665], Path(__file__).with_name("skill-level.png"),
                          threshold=.84)
                and not badge("attack", .78, .73, 1.01, .95, .65)
                and badge("hud", .64, 0, .85, .17, .60)):
            wave = registered_number(root, "wave", lambda n: animation_digits(
                image, root, "wave", 39, .93, n))
            turn = registered_number(root, "turn", lambda n: animation_digits(
                image, root, "turn", 76, .85, n))
            if wave and turn and wave <= turn:
                result.update(screen="skill_animation", wave=wave, turn=turn)
            return result
        # The original 89x44 HUD includes enemy count and turn digits.
        # Use only the static labels for later turns, still requiring both OCR reads.
        wave = None
        if mirrored and not cards:
            wave = registered_number(root, "wave", lambda n: badge(
                f"wave-{n}", .72, 0, .84, .075, .985))
        later_hud = False
        if (mirrored and not battle and not cards and (width, height) == (868, 440)
                and wave
                and badge("attack", .78, .73, 1.01, .95, .65)):
            for suffix in ("", "-2x"):
                path = root / f"preview-hud{suffix}.png"
                ref = cv2.imread(str(path)) if path.is_file() else None
                if ref is not None and ref.shape == (44, 89, 3) and cv2.matchTemplate(
                        image[44:96, 566:612], ref[:, :37], cv2.TM_CCOEFF_NORMED).max() >= .94:
                    later_hud = True
                    break
        if cards and not battle:
            result.update(command_cards(reader, view("cards"), root, mirrored=mirrored))
        elif (battle or later_hud) and not cards:
            if mirrored:
                if not (wave
                        and badge("attack", .78, .73, 1.01, .95, .65)):
                    return result
                if later_hud and badge("turn-1", .72, .09, .84, .17, .985):
                    return result
                turn = (1 if battle and badge("turn-1", .72, .09, .84, .17, .985)
                        else later_turn(reader, image))
                if turn is None or wave > turn:
                    return result
            icons = skill_icons(view("skills"), root)
            if mirrored:
                if not (icons["ready"] or icons["spent"]):
                    return result
                result.update(wave=wave, turn=turn)
            result.update(screen="battle", **icons)
            menu = badge("menu", .75, .37, .85, .50)
            closed = (badge("master", .90, .37, 1.03, .50) or
                      badge("master-cooldown", .90, .46, 1.03, .56))
            # The menu button stays visible when the skill icons expand.
            result["master_open"] = True if menu else (False if closed else None)
            if mirrored and closed and not menu and (badge("master-slot1-spent", .90, .46, 1.03, .56, .95)
                    or any(cooldown_digits(image, root/f"preview-master-slot1-spent{s}.png")
                           for s in ("", "-2x", "-1x"))):
                result["master_spent"] = [1]
            if result["master_open"]:
                master = view("master")
                for state in ("ready", "spent"):
                    result["master_"+state] = [
                        i for i, cx in enumerate((.708, .777, .848), 1)
                        if match(master, root/f"master-{state}-{i}.png", (cx, .434))]
            slots = list(enumerate((-.016, .18, .375), 1))
            def markers(kind):
                return [i for i, cx in slots
                        if badge(f"{kind}-{i}", cx-.05, 0, cx+.05, .16)]
            result["enemies"] = markers("enemy")
            selected = markers("target")
            if mirrored and not selected and badge("right-label", .28,.17,.39,.37,.88):
                selected = [3]
            if len(selected) == 1 and selected[0] in result["enemies"]:
                result["enemy_target"] = selected[0]
        elif mirrored and reader is not None and not cards and not battle:
            # Only accept Mash result screens from the centred 16:9 view.
            detected = scene(reader, view("cards"), {})["screen"]
            if detected in RESULTS.values():
                result.update(screen=detected)
                if detected == "win":
                    result["bond_prompt"] = match(image[y+int(.84*h):y+int(.96*h), x+int(.25*w):x+int(.70*w)],
                                                  Path(catalog["templates"])/"preview-bond-prompt.png", threshold=.90)
        return result
    if support == party:
        return result
    game = cv2.resize(image[y:y+h, x:x+w], (1920, 1080), interpolation=cv2.INTER_CUBIC)
    if party:
        result.update(screen="party", party_ok=badge("start", .84, .82, 1.05, 1)
                      and party_matches(game, catalog.get("battle_party") if catalog.get("battle_templates") else catalog.get("party"), root))
    elif reader.anchors(game):
        result.update(screen="support", rows=reader.rows(game, catalog))
        if mirrored:
            thumb = scroll_thumb(image[y:y+h, x:x+w])
            if thumb is None:
                result.update(screen="unknown", rows=[])
                return result
            position, end = thumb
            minimum = catalog.get("min_level")
            if minimum and badge("level-desc", .85, .11, 1.03, .24, .985):
                level = reader.last_support_level(game)
                if level is not None and 1 <= level <= 120:
                    result["last_level"] = level
                    end |= level < minimum
            result.update(scroll_position=position, end=end,
                          refresh_ready=end and badge("refresh", .62, .11, .74, .24))
        for row in result["rows"]:
            line = row["y"]
            if not .25 <= line <= .86:
                continue
            if row.get("friend") is None and badge("friend", .85, line+.005, .94, line+.12):
                row["friend"] = True
            if (row.get("grand") and row.get("bond_np50") is None
                    and badge("np50", .16, line-.06, .21, line+.02)):
                row["bond_np50"] = True
    return result
