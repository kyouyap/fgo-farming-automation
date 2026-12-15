"""Read JP HUD with Mash and local, position-specific crops."""
from functools import lru_cache
from pathlib import Path
import re
import cv2
from vision.support import SERVERS
from vision.battle_controls import battle_controls
from mash_cv.battle import cards, predictions
from mash_cv.battle.scene import _read_battle_scene
from mash_cv.detection.screen import _detect_screen
from mash_cv.detection.elements import _find_element_by_name

RESULTS = {"BattleResultBondLevelUp":"bond_up", "BattleResultMasterLevelUp":"master_up",
           "BattleResultExpLevelUp":"exp_up", "BattleResultBond":"win", "BattleResultExp":"exp",
           "BattleResultLoot":"loot","BattleResultLootEvent":"loot",
           "BattleResultContinue":"repeat","BattleResultFriendRequest":"friend_request"}


def wave_number(reader, img):
    r = _read_battle_scene(reader.session.digits, reader.store, img,
                           dict(x=.587,y=0.,w=.16,h=.062))
    return r.get("scene")


def turn_number(reader, img):
    label = predictions._read_turn_count_model_label(img)
    if label.isdecimal():
        return int(label)
    # JP layouts can shift the turn digit outside Mash's fixed digit window.
    h, w = img.shape[:2]
    hud = img[:round(h * .177), round(w * .547):round(w * .82)]
    words, _ = reader.session.ocr_service.get_ocr()(hud)
    turns = [int(text[:-3]) for _, text, score in words or []
             if score >= .98 and re.fullmatch(r"[1-9][0-9]{0,2}ターン", text)]
    return turns[0] if len(turns) == 1 else None


def card_colors(reader, img):
    found=cards._find_command_cards(reader.store,img,list(cards.DEFAULT_COMMAND_CARD_SLOTS),
                                    [],None,include_critical_chance=False)
    return [{"a":"Arts","b":"Buster","q":"Quick"}.get(c.get("suit"))
            if not c["isStunned"] and c.get("iconScore",0)>.5 else None for c in found["cards"]]


@lru_cache(maxsize=128)
def _template(path, inode, mtime, ctime, size):
    # Cache the registered image only. A live screen is always read anew.
    ref = cv2.imread(str(path))
    if ref is None or max(cv2.meanStdDev(ref)[1].ravel()) < 3:
        return None
    ref.flags.writeable = False
    return ref


def match(img, path, center=None, threshold=.94, inset=0):
    if not path:
        return False
    path = Path(path)
    try:
        stat = path.stat()
    except OSError:
        return False
    ref = _template(path, stat.st_ino, stat.st_mtime_ns, stat.st_ctime_ns, stat.st_size)
    if ref is None:
        return False
    if inset and min(ref.shape[:2]) >= 27:
        ref = ref[inset:-inset, inset:-inset]
    h,w=img.shape[:2]
    if center:
        x,y=center
        img=img[int(max(y-.085,0)*h):int((y+.085)*h),int(max(x-.058,0)*w):int((x+.058)*w)]
    if any(a>b for a,b in zip(ref.shape,img.shape)):
        return False
    return bool(cv2.matchTemplate(img,ref,cv2.TM_CCOEFF_NORMED).max()>=threshold)


def skill_icons(img, root):
    xs = (.058, .127, .196, .305, .374, .443, .553, .622, .691)
    return {state: [i for i, x in enumerate(xs, 1)
                    if root and any(match(img, root/f"{state}-{i}{suffix}.png", (x, .807))
                                    for suffix in ("", "-2x"))]
            for state in ("ready", "spent")}


def command_cards(reader, img, root, *, mirrored=False):
    def local(label, center=None):
        # Animated gold highlights cross the portrait. Keep the search
        # restricted to that servant’s NP slot and leave pick markers strict.
        threshold = .86 if mirrored and label.startswith("np-") else .94
        if not root:
            return False
        path = root/f"{label}.png"
        # NP picks are usually in the upper band. Keep the full search for
        # ordinary cards and for layouts where that position differs.
        if mirrored and label.startswith("selected-"):
            h, w = img.shape[:2]
            band = img[h//8:3*h//8, w//4:3*w//4]
            if match(band, path, threshold=threshold):
                return True
        if match(img, path, center, threshold):
            return True
        # Alternate ascension portraits share the same NP slot and threshold.
        return (mirrored and label.startswith("np-")
                and any(match(img, root/f"{label}-{variant}.png", center, threshold)
                        for variant in ("alt", "1x")))

    return dict(screen="cards", cards=card_colors(reader, img),
                nps=[i for i, x in enumerate((.319, .497, .68), 1) if local(f"np-{i}", (x, .242))],
                picks=2 if local("selected-2") else int(local("selected-1")))


def scene(reader,img,catalog):
    sess=reader.session
    if not getattr(reader,"configured",False):
        sess.settings.load_config(str(SERVERS/"shared/cv.json"))
        sess.settings.load_config(str(SERVERS/"jp/cv.json"),merge=True)
        reader.configured=True
    def element(screen,name):
        return _find_element_by_name(sess.ocr_service,sess.settings,reader.store,img,screen,name).get("found",False)
    def local(label,center=None):
        root=catalog.get("templates")
        return bool(root and match(img,Path(root)/(label+".png"),center))

    result={"screen":"unknown","rows":[]}
    if img.std()<3:
        return result
    if local("defeat", (.5, .5)):
        return dict(screen="defeat", rows=[])
    if local("loading") or local("animation"):
        return dict(screen="loading", rows=[])
    detected=_detect_screen(sess.settings,reader.store,img)["screen"]
    root=Path(catalog["templates"]) if catalog.get("templates") else None
    if root:
        import json
        layout=root/"counts.json"
        boxes=json.loads(layout.read_text()) if layout.is_file() else {}
        dialog=confirm_dialog(img,root)
        if dialog:
            return dialog
        if detected=="APRecovery":
            result.update(recovery_screen(reader,img,root,boxes))
        if detected in ("APRecovery","SupportSelect","TeamConfirm"):
            result["ap"]=read_count(reader,img,boxes.get("ap"))
    if detected in RESULTS:
        result["screen"]=RESULTS[detected]
    elif detected=="TeamConfirm":
        result.update(screen="party",party_ok=bool(element("TeamConfirm","mission_start") and
                      match(img,catalog.get("party"))))
    elif detected=="SupportSelect":
        if element("SupportSelect","dialog_refresh_support"):
            return dict(screen="refresh_confirm",rows=[])
        if reader.anchors(img):
            on = local("caster-on", (.3355, .178))
            off = local("caster-off", (.3355, .178))
            result.update(screen="support", caster_tab=on if on != off else None,rows=reader.rows(img,catalog),
                          end=bool(element("SupportSelect","support_scroll_end")),
                          refresh_ready=bool(element("SupportSelect","refresh_available")))
    elif detected in ("Battle","Attack") or local("target"):
        if detected == "Battle" and element("Battle", "order_change_close_button"):
            return result
        if local("target"):
            return dict(screen="target",rows=[])
        if detected == "Battle" and element("Battle", "skill_target_close_button"):
            return result
        if detected=="Attack":
            result.update(command_cards(reader, img, root))
        elif element("Battle","attack_button"):
            result.update(screen="battle",wave=wave_number(reader,img),
                          turn=turn_number(reader,img))
            result.update(battle_controls(img, root))
            result.update(skill_icons(img, root))
    return result


FRUITS=("bronze","blue","silver","gold")


def locate(img,path):
    if not path.is_file():
        return None
    ref=cv2.imread(str(path))
    if ref is None or max(cv2.meanStdDev(ref)[1].ravel())<3 or any(a>b for a,b in zip(ref.shape,img.shape)):
        return None
    h,w=ref.shape[:2]
    scores=cv2.matchTemplate(img,ref,cv2.TM_CCOEFF_NORMED)
    _,score,_,(x,y)=cv2.minMaxLoc(scores)
    if score<.965:
        return None
    scores[max(0,y-h//2):y+h//2+1,max(0,x-w//2):x+w//2+1]=0
    if scores.max()>=.94:
        return None
    return [(x+w/2)/img.shape[1],(y+h/2)/img.shape[0]]


def confirm_dialog(img,root):
    # A crop must include both the fruit identity and the "one" indication.
    types=[key for key in FRUITS if locate(img,root/f"confirm-{key}-one.png")]
    if not types:
        return None
    button=locate(img,root/"confirm-ok.png")
    if len(types)!=1 or not button or not (.5<button[0]<.92 and .45<button[1]<.95):
        return {"screen":"unknown"}
    return dict(screen="confirm",selected=types[0],quantity=1,confirm_at=button)


def read_count(reader,img,region):
    if not region:
        return None
    x,y,w,h=region
    height,width=img.shape[:2]
    patch=img[int(y*height):int((y+h)*height),int(x*width):int((x+w)*width)]
    if not patch.size:
        return None
    results,_=reader.session.ocr_service.get_ocr()(patch)
    if results and len(results)==1:
        _,text,score=results[0][:3]
        if score>=.95 and re.fullmatch(r"[0-9]{1,6}",text):
            return int(text)
    return None


def recovery_screen(reader,img,root,boxes):
    result=dict(screen="refill",items={},stock={})
    for key in FRUITS:
        point=locate(img,root/f"item-{key}.png")
        rect=boxes.get(key)
        if not point or not rect or abs(point[1]-rect[1]-rect[3]/2)>.045:
            continue
        count=read_count(reader,img,rect)
        if count is not None:
            result["items"][key]=point
            result["stock"][key]=count
    return result
