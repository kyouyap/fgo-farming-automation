"""Mock the mirroring process in an isolated cwd. Never connects to a device."""
import base64
import hashlib
from itertools import count
import json
import os
import random
import re
import struct
import zlib
from pathlib import Path
import shlex
import sqlite3
import subprocess
import sys

FRAMES = ("before", "success", "other", "last")


def server():
    captures = statuses = since_tap = taps = 0
    for line in sys.stdin:
        msg = json.loads(line)
        if "id" not in msg:
            continue
        name = msg.get("params", {}).get("name", msg["method"])
        case = Path("case").read_text()
        if name == "initialize":
            data = {"protocolVersion": "2025-11-25"}
        elif name == "tools/list":
            data = {"tools": [{"name": tool} for tool in ["screenshot", "status"]
                              + ["tap"] * (case != "no-tap") + ["swipe"] * (case != "no-swipe")]}
        elif name == "status":
            statuses += 1
            if case == "late-status" and statuses == 5:
                Path("screen").write_text("other")
            if case in {"ledger", "no-device"}:
                raise AssertionError("settled query must not access the device")
            moved = case == "relocated" or (case == "move" and statuses >= 4)
            moved |= case == "mode-move" and statuses >= 2
            moved |= case == "after-move" and Path("screen").read_text() == "success"
            x = 26 if moved else 20
            status = f"Connected — mirroring active (window: 320x180 pt, pos=({x},40), landscape)"
            data = {"content": [{"text": status}]}
        elif name == "screenshot":
            captures += 1
            since_tap += 1
            file = Path("screen").read_text()
            # A result behind a long animation, and the transition after closing one.
            if case == "slow-result" and file == "success" and since_tap <= 22:
                file = "other"
            # First the closed result lingers, then nothing readable is shown.
            if case == "batch-slow" and file == "before" and taps == 2 and since_tap <= 5:
                file = "success" if since_tap <= 2 else "other"
            if case.startswith("mode-"):
                with open("reads","a") as log:
                    print("read", file=log)
                if captures == 2 and case == "mode-change":
                    file = "success"
            if case in {"dialog-late", "dialog-stuck"} and file == "success":
                if case == "dialog-stuck" or captures <= 7:
                    file = "before"
            if (case, captures) in {("change", 3), ("late", 4)}:
                file = "other"
            if case == "asc-return-late" and captures == 12:
                file = "last"
            data = {"content": [
                {"text": "Screenshot: 320x180 px showing the whole 320x180 pt window (1 px per point)."},
                {"mimeType": "image/png", "data": base64.b64encode(Path(file).read_bytes()).decode()},
            ]}
        elif name == "swipe":
            assert case.startswith(("scroll", "checkbox-scroll", "gift-"))
            with open("touches","a") as f:
                print(json.dumps(msg["params"]["arguments"]),file=f)
            if case.startswith("gift-"):
                frame = Path("screen").read_text()
                Path("screen").write_text(json.loads(Path("transitions").read_text())[frame])
                print(json.dumps({"jsonrpc": "2.0", "id": msg["id"], "result": {"content": []}}), flush=True)
                continue
            destinations = {"scroll-wrong": "last", "checkbox-scroll": "checkbox-base",
                            "checkbox-scroll-prechecked": "checkbox-checked"}
            Path("screen").write_text(destinations.get(case, "before"))
            if case=="scroll-lost":
                return
            data={"content":[]}
        elif name == "tap":
            since_tap = 0
            taps += 1
            with open("touches", "a") as f:
                print(json.dumps(msg["params"]["arguments"]), file=f)
            if Path("next-screen").is_file():
                Path("screen").write_text(Path("next-screen").read_text())
            elif case.startswith("gift-"):
                # Each fixture names the screen that a tap on the current one shows.
                frame = Path("screen").read_text()
                Path("screen").write_text(json.loads(Path("transitions").read_text())[frame])
                if case == "gift-lost":
                    return
            elif case == "skill-batch":
                frame = Path("screen").read_text()
                Path("screen").write_text({
                    "before": "slot2-lv8", "slot2-lv8": "slot2-result9",
                    "slot1-lv7": "slot1-result8", "slot1-result8": "slot1-lv8",
                    "slot1-lv8": "slot1-result9", "slot1-result9": "slot2-lv8",
                }[frame])
            elif case.startswith("ember-"):
                frame = Path("screen").read_text()
                destination = {
                    "before": ("ember-low-check" if case == "ember-fallback-opener" else
                               "ember-low" if case.startswith("ember-fallback") else "ember-ready"),
                    "ember-low-check": "ember-low",
                    "ember-low": "ember-ready",
                    "ember-ready": "ember-confirm",
                    "ember-confirm": "success",
                }[frame]
                Path("screen").write_text(destination)
                if case == "ember-lost":
                    return
            elif case.startswith("asc-return"):
                frame = Path("screen").read_text()
                Path("screen").write_text({
                    "before": "success",
                    "success": "last" if case.startswith(("asc-return-direct", "asc-return-legacy")) else "other",
                    "other": "other" if case == "asc-return-stuck" else "last",
                    "last": "level-result",
                }[frame])
                if case == "asc-return-lost" and frame == "other":
                    return
            elif case.startswith("ce-repeat"):
                frame = Path("screen").read_text()
                next_frame = {
                    "before": "inventory-base-ready", "inventory-base-ready": "inventory-empty",
                    "inventory-empty": "inventory-one", "inventory-one": "inventory-two",
                    "inventory-two": "other", "other": "success",
                    "success": "last" if case == "ce-repeat-wrong-return" else "second-list",
                    "second-list": "second-ready", "second-ready": "second-empty",
                    "second-empty": "second-one", "second-one": "second-two",
                    "second-two": "second-confirm", "second-confirm": "second-result",
                }[frame]
                Path("screen").write_text(next_frame)
                if case == "ce-repeat-lost" and frame == "second-list":
                    return
            elif case.startswith("inventory"):
                frame = Path("screen").read_text()
                next_frame = {"inventory-empty": "inventory-one", "inventory-one": "inventory-two",
                              "inventory-two": "other", "other": "success",
                              "before": "inventory-base-ready", "inventory-base-ready": "inventory-empty"}[frame]
                Path("screen").write_text(next_frame)
                if case in ("inventory-lost", "inventory-base-lost"):
                    return
            elif case.startswith("pages"):
                frame = Path("screen").read_text()
                destination = {
                    "page-one-empty": "page-two-empty" if case == "pages-empty" else "page-one-selected",
                    "page-one-selected": "page-two-empty" if case == "pages-lost" else "page-two-one",
                    "page-two-one": "page-two-two", "page-two-two": "other", "other": "success",
                }[frame]
                Path("screen").write_text(destination)
                if case == "pages-lost":
                    return
            elif case == "checkbox-bound":
                frame = Path("screen").read_text()
                Path("screen").write_text({
                    "checkbox-base": "checkbox-wrong",
                    "checkbox-wrong": "checkbox-receipt",
                    "checkbox-receipt": "checkbox-following",
                    "checkbox-following": "checkbox-following-checked",
                    "checkbox-following-checked": "checkbox-last-receipt",
                }[frame])
            elif case == "checkbox-two":
                frame = Path("screen").read_text()
                Path("screen").write_text({"checkbox-base": "checkbox-wrong", "checkbox-wrong": "checkbox-two",
                                           "checkbox-two": "checkbox-receipt"}[frame])
            elif case.startswith("checkbox"):
                frame = Path("screen").read_text()
                next_frame = {
                    "other": "checkbox-base", "checkbox-base": "checkbox-checked", "checkbox-checked": "success",
                }[frame]
                Path("screen").write_text(next_frame)
                if case == "checkbox-lost":
                    return
            elif case == "full":
                Path("screen").write_text({"other":"before","before":"success"}[Path("screen").read_text()])
            elif case.startswith("dialog-"):
                Path("screen").write_text({"before": "success" if case in {"dialog-ok","dialog-late","dialog-stuck","dialog-gone"} else "last",
                                           "success": "last" if case == "dialog-gone" else "other"}[Path("screen").read_text()])
            elif case.startswith("fp"):
                Path("screen").write_text({"before": "success", "success": "other", "other": "last"}[Path("screen").read_text()])
            elif case.startswith("batch") and Path("screen").read_text() == "success":
                Path("screen").write_text("other" if case == "batch-change" else "before")
            else:
                Path("screen").write_text("success")
            if case in ("lost", "lost-pick", "shortage-lost"):
                return
            data = {"content": []}
        else:
            raise AssertionError(name)
        print(json.dumps({"jsonrpc": "2.0", "id": msg["id"], "result": data}), flush=True)


def write_png(path, rows):
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))
    path.write_bytes(b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", 320, 180, 8, 0, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def panel(screen, image, fields, *, advance=False):
    regions = count()

    def mapping(values):
        return "{" + ", ".join(f"{key}: {field(value)}" for key, value in values.items()) + "}"

    def field(value):
        if isinstance(value, dict):
            return "!group " + mapping(value)
        if isinstance(value, list):
            return "!rows [" + ", ".join(map(mapping, value)) + "]"
        row, col = divmod(next(regions), 10)
        rect = [10 + 28 * col, 40 + 24 * row, 20, 20]
        mark = {"image": image, "rect": rect, "value": value}
        return "!choices " + json.dumps([mark])

    return (
        f"    - screen: {screen}\n"
        f"      title: {{image: {image}, rect: [0,0,40,32]}}\n"
        f"      button: {{image: {image}, rect: [200,120,60,25]}}\n"
        f"      advance: {str(advance).lower()}\n"
        f"      fields: {mapping(fields)}\n"
    )


def exercise_lottery_and_enhancement(root, run, *, only_skill=False, only_lottery=False):
    def workspace(name):
        cwd = root / name
        local = cwd / ".local"
        local.mkdir(parents=True)
        (local / "upstream").symlink_to(root / ".local/upstream", target_is_directory=True)
        (local / "window-id").symlink_to(root / ".local/window-id")
        for file in (*FRAMES, "upstream.lock.json"):
            (cwd / file).symlink_to(root / file)
        (cwd / "touches").touch()
        return cwd

    def task(cwd, policy, *panels):
        encoded = json.dumps(policy)
        if policy["mode"] == "skill_upgrade":
            goals = policy["skill_goals"]
            encoded = encoded.replace(json.dumps(goals), "{" + ", ".join(f"{slot}: {goal}" for slot, goal in goals.items()) + "}")
        (cwd / "task.yaml").write_text(
            f"job: {cwd.name}\npolicy: {encoded}\n"
            "profile:\n  size: [320,180]\n  panels:\n" + "".join(panels)
        )

    def touches(cwd):
        return [json.loads(line) for line in (cwd / "touches").read_text().splitlines()]

    def reject(cwd, before, error):
        (cwd / "screen").write_text(before)
        run("preview", ok=False, cwd=cwd, error=error)
        assert touches(cwd) == [], cwd.name
        assert not (cwd / ".local/actions" / f"{cwd.name}.sqlite3").exists(), cwd.name

    def confirm(cwd, before, result, expected, *, prior=0, wrong_result=None, wrong_target=None):
        (cwd / "screen").write_text(before)
        (cwd / "next-screen").write_text(result)
        points = [{"x": 230, "y": 132.5}]
        preview = run("preview", cwd=cwd)
        assert not preview["sent"] and preview["projected"] == expected, (cwd.name, preview)
        assert touches(cwd) == points * prior, cwd.name
        token = preview["approve_once"]
        if wrong_target is not None:
            (cwd / "screen").write_text(wrong_target)
            run("normal", token, ok=False, cwd=cwd, error="強化対象またはレベル")
            assert touches(cwd) == points * prior, cwd.name
            (cwd / "screen").write_text(before)
        if wrong_result is None:
            response = run("normal", token, cwd=cwd)
            assert response["sent"] and response["completed"] == 1, (cwd.name, response)
        else:
            run("lost", token, ok=False, cwd=cwd)
            assert touches(cwd) == points * (prior + 1), cwd.name
            run("normal", token, ok=False, cwd=cwd, error="結果確認のみ可能")
            (cwd / "screen").write_text(wrong_result)
            run("reconcile", ok=False, cwd=cwd, error="結果未確認")
            (cwd / "screen").write_text(result)
            response = run("reconcile", cwd=cwd)
            assert response["sent"] is False, (cwd.name, response)
        assert response["confirmed"] and response["usage"] == expected, (cwd.name, response)
        (cwd / "screen").write_text(before)
        run("normal", token, ok=False, cwd=cwd)
        assert touches(cwd) == points * (prior + 1), cwd.name

    def double_check(tag, policy, original, changed, proof, *, name=None):
        for valid in [True, False]:
            cwd = workspace((name or tag) + ("-ok" if valid else "-reject"))
            task(cwd, policy, panel(tag+"_ready", "before", original),
                 panel(tag, "success", original), panel(tag, "last", changed),
                 panel(tag+"_result", "other", proof))
            (cwd / "screen").write_text("before")
            offer = run("preview", cwd=cwd)
            assert offer["opens_dialog"] and not touches(cwd)
            response = run("dialog-ok" if valid else "dialog-change", offer["approve_once"],
                           ok=valid, cwd=cwd, error=None if valid else "対象または消費条件")
            assert len(touches(cwd)) == (2 if valid else 1)
            if valid:
                assert response["confirmed"] and response["usage"] == offer["projected"]
            else:
                assert run("ledger", cwd=cwd)["usage"] == usage
                (cwd / "screen").write_text("before")
                run("dialog-ok", offer["approve_once"], ok=False, cwd=cwd)
                assert len(touches(cwd)) == 1
                assert run("preview", cwd=cwd)["approve_once"] != offer["approve_once"]

    if not only_lottery:
        exercise_skill_upgrades(workspace, task, run, reject, touches)
    if only_skill:
        return

    usage = dict(daily_free=False, count=0, spent=0, resets=0, level=None, materials={})
    cwd = workspace("lottery")
    policy = dict(mode="lottery", event="winter", first_box=1, max_boxes=2, max_draws=20, max_currency=40)
    box = dict(event="winter", box_number=1)
    draw = dict(box, draws=10, currency=30, cost=20, gift_slots=10)
    legacy_reset = dict(box, remaining=0, reset_available=True)
    next_draw = dict(draws=10, currency=20, cost=20, gift_slots=10)
    reset = dict(legacy_reset, next_draw=next_draw)
    double_check("lottery", policy, draw, dict(draw, cost=30), dict(box, currency=10))
    double_check("reset", policy, reset, dict(reset, remaining=1), dict(box, box_number=2))
    affordable = dict(next_draw, currency=30, gift_slots=20)
    for key, value in [("currency", 25), ("gift_slots", 12), ("cost", 21), ("draws", 11)]:
        # Affordable conditions still have to match the preview at confirmation.
        adjusted = dict(reset, next_draw=affordable)
        changed = dict(reset, next_draw=dict(affordable, **{key: value}))
        double_check("reset", policy, adjusted, changed, dict(box, box_number=2), name="reset-" + key)
    draw_result = panel("lottery_result", "success", dict(box, currency=10))
    reset_result = panel("reset_result", "last", dict(box, box_number=2))
    for fields, reason in [
        (dict(draw, gift_slots=9), "通貨またはプレゼント枠"),
        (dict(draw, currency=19), "操作後の残高"),
    ]:
        task(cwd, policy, panel("lottery", "before", fields), draw_result)
        reject(cwd, "before", reason)
    task(cwd, policy, panel("reset", "other", dict(reset, remaining=1)), reset_result)
    reject(cwd, "other", "箱切替条件")
    for denied in [
        legacy_reset,
        dict(reset, next_draw=dict(next_draw, currency=0)),
        dict(reset, next_draw=dict(next_draw, currency=19)),
        dict(reset, next_draw=dict(next_draw, gift_slots=0)),
        dict(reset, next_draw=dict(next_draw, gift_slots=9)),
        dict(reset, next_draw=dict(next_draw, draws=0)),
        dict(reset, next_draw=dict(next_draw, cost=0)),
    ]:
        task(cwd, policy, panel("reset", "other", denied), reset_result)
        reject(cwd, "other", "箱切替後の抽選")
    for budget in [dict(policy, max_draws=9), dict(policy, max_currency=19)]:
        task(cwd, budget, panel("reset", "other", reset), reset_result)
        reject(cwd, "other", "箱切替後の抽選")
    overlap = panel("reset", "other", reset).replace("[206, 40, 20, 20]", "[150, 40, 20, 20]")
    task(cwd, policy, overlap, reset_result)
    reject(cwd, "other", "別々の画像範囲")
    for rule, facts in [("never", reset), ("empty", dict(reset, prize_claimed=False)),
                        ("prize_claimed", reset), ("prize_claimed", dict(reset, prize_claimed=False))]:
        task(cwd, dict(policy, reset_when=rule), panel("reset", "other", facts), reset_result)
        reject(cwd, "other", "箱切替条件")
    prize = workspace("prize")
    task(prize, dict(policy, reset_when="prize_claimed"),
         panel("reset", "other", dict(reset, remaining=13, prize_claimed=True)), reset_result)
    confirm(prize, "other", "last", dict(usage, resets=1))
    task(cwd, policy, panel("lottery", "before", draw), draw_result,
         panel("reset", "other", reset), reset_result)
    confirm(cwd, "before", "success", dict(usage, count=10, spent=20))
    confirm(cwd, "other", "last", dict(usage, count=10, spent=20, resets=1),
            prior=1, wrong_result="success")

    legacy = workspace("legacy-reset")
    task(legacy, policy, panel("reset", "other", reset), reset_result)
    (legacy / "screen").write_text("other")
    approval = run("preview", cwd=legacy)["approve_once"]
    run("lost", approval, ok=False, cwd=legacy)
    db = legacy / ".local/actions/legacy-reset.sqlite3"
    with sqlite3.connect(db) as con:
        con.execute("UPDATE action_receipts SET screen = json_remove(screen, '$.next_draw')")
    run("normal", approval, ok=False, cwd=legacy, error="結果確認のみ可能")
    (legacy / "screen").write_text("last")
    resolved = run("reconcile", cwd=legacy, check=True)
    assert not resolved["sent"] and resolved["confirmed"] and resolved["usage"] == dict(usage, resets=1)
    assert touches(legacy) == [{"x": 230, "y": 132.5}]

    if only_lottery:
        return

    for kind in ["servant", "skill", "craft_essence"]:
        cwd = workspace(kind)
        target = dict(kind=kind, id="base")
        wrong_target = dict(target, id="other")
        if kind == "skill":
            target["slot"] = 2
            wrong_target = dict(target, slot=3)
        policy = dict(mode="enhance", target=target, goal=9, max_qp=90, materials={"material": 2})
        material = dict(item="material", quantity=2, stock=3, protected=False, equipped=False)
        before = dict(target=target, current=8, after=9, level_cap=10, qp=100, cost=90, selected_total=2, selected=[material])
        result = dict(target=target, level=9, qp=10)
        if kind != "skill":
            def candidate(y, **attrs):
                fields = []
                for index, (key, val) in enumerate(dict(material,quantity=1,**attrs).items()):
                    proof = dict(image="before",rect=[12+index*40,y+3,20,20],value=val)
                    fields.append(key+": !choices "+json.dumps([proof]))
                return (f"        - slot: [5,{y},300,26]\n"
                        f"          button: {{image: before, rect: [260,{y+3},20,20]}}\n"
                        "          fields: {"+", ".join(fields)+"}\n")
            plan=dict(policy,pick_materials=True)
            header=panel("material_list","before",dict(target=target,current=8,level_cap=10,selected_total=0))+"      candidates:\n"
            allowed=dict(material,quantity=1)
            single=dict(before,selected_total=1,selected=[allowed])
            confirm_one=panel("enhance","success",single)
            outcome=panel("enhance_result","other",result)
            inventory=header+candidate(70,protected=True)+candidate(150)
            test=workspace(kind+"-inventory")
            (test/"screen").write_text("before")
            for bad in [header+candidate(70,protected=True)+candidate(150,equipped=True),
                        header+candidate(70,item="wrong"),header+candidate(70,stock=0)]:
                task(test,plan,bad,confirm_one,outcome)
                reject(test,"before","素材候補")
            task(test,plan,panel("pick_material","before",dict(target=target,current=8,level_cap=10,selected_total=0,material=allowed)),confirm_one,outcome)
            reject(test,"before","material_list")
            task(test,policy,inventory,confirm_one,outcome)
            reject(test,"before","素材選択が許可")
            task(test,plan,inventory,confirm_one,outcome,panel("enhance","last",dict(single,selected=[dict(allowed,stock=4)])))
            reject(test,"success","選択記録")
            (test/"screen").write_text("before")
            if kind=="servant":
                interrupted=workspace("lost-selection")
                task(interrupted,plan,inventory,confirm_one,outcome,
                     panel("enhance","last",dict(single,cost=101)))
                (interrupted/"screen").write_text("before")
                token=run("preview",cwd=interrupted)["approve_once"]
                run("lost-pick",token,cwd=interrupted,ok=False)
                (interrupted/"screen").write_text("before")
                run("preview",cwd=interrupted,ok=False,error="結果未確認")
                run("normal",token,cwd=interrupted,ok=False)
                (interrupted/"screen").write_text("last")
                run("normal",cwd=interrupted,check=True,ok=False)
                (interrupted/"screen").write_text("success")
                settled=run("normal",cwd=interrupted,check=True)
                assert not settled["sent"] and settled["confirmed"]
                assert settled["usage"]["staged"]["material"]==allowed and settled["usage"]["spent"]==0
                assert touches(interrupted)==[{"x":270,"y":163}]
                assert run("ledger",cwd=interrupted)["settled_count"]==1
            limit=2 if kind=="servant" else None
            preview=run("preview",cwd=test,limit=limit)
            assert preview["projected"]["staged"]["material"]==allowed
            res=run("dialog-ok",preview["approve_batch" if limit else "approve_once"],cwd=test,limit=limit)
            assert touches(test)[0]=={"x":270,"y":163}
            if not limit:
                assert res["completed"]==1 and res["usage"]==preview["projected"] and res["usage"]["spent"]==0
                (test/"screen").write_text("last")
                run("preview",ok=False,cwd=test,error="選択した素材")
                assert len(touches(test))==1
                (test/"screen").write_text("success")
                res=run("dialog-ok",run("preview",cwd=test)["approve_once"],cwd=test)
            assert res["usage"]==dict(usage,level=9,spent=90,materials={"material":1})
            assert len(touches(test))==2 and run("ledger",cwd=test)["settled_count"]==2
        task(cwd, policy, panel("enhance", "before", dict(before, selected_total=3)),
             panel("enhance_result", "success", result))
        reject(cwd, "before", "素材の選択総数")
        good_result = panel("enhance_result", "success", result)
        wrong_result = panel("enhance_result", "other", dict(result, target=wrong_target))
        wrong_confirmation = panel("enhance", "last", dict(before, target=wrong_target))

        forbidden_material = {"servant": {"protected": True}, "skill": {"stock": 1},
                              "craft_essence": {"equipped": True}}[kind]
        task(cwd, policy, panel("enhance", "before", dict(before, selected=[dict(material, **forbidden_material)])),
             good_result)
        reject(cwd, "before", "素材の保護・重複・装備・在庫")

        task(cwd, policy, panel("enhance", "before", before), wrong_confirmation, good_result, wrong_result)
        confirm(cwd, "before", "success", dict(usage, spent=90, level=9, materials={"material": 2}),
                wrong_result="other", wrong_target="last")

        if kind == "servant":
            for dest, stage in [("ascension", 1), ("grail", 4)]:
                route = workspace(dest)
                prompt = dict(target=target, current=60, level_cap=60, stage=stage, destination=dest)
                arrived = dict(target=target, level=60, level_cap=60, stage=stage, destination=dest)
                task(route, dict(policy, redirect=dest, goal=70), panel("redirect", "before", prompt),
                     panel("redirect_result", "success", arrived))
                confirm(route, "before", "success",
                        dict(usage, level=60, cap=60, stage=stage, redirected=dest))
            asc = workspace("ascend")
            ascend = dict(target=target, current=60, level_cap=60, stage=1, next_cap=70, qp=100,
                          cost=90, selected_total=2, selected=[material])
            asc_result = dict(target=target, level=60, level_cap=70, stage=2, qp=10)
            asc_plan = dict(policy, goal=70, ascend_to=2)
            task(asc, policy, panel("ascend", "before", ascend), panel("ascend_result", "success", asc_result))
            reject(asc, "before", "許可されていない操作")
            task(asc, asc_plan, panel("ascend", "before", ascend),
                 panel("ascend_result", "success", asc_result),
                 panel("ascend_result", "other", dict(asc_result, level_cap=60)))
            confirm(asc, "before", "success",
                    dict(usage, spent=90, level=60, stage=2, cap=70, materials={"material": 2}),
                    wrong_result="other")
            double_check("ascend", asc_plan, ascend, dict(ascend, stage=2), asc_result)

        if kind == "craft_essence":
            double_check("enhance", policy, before, dict(before, selected=[dict(material, protected=True)]), result)
            bomb = workspace("bomb")
            plan = dict(policy, materials={"base": 1}, ce_bomb=dict(rarity=2, max_bases=1))
            extra = dict(base_rarity=2, duplicate_id="base", duplicate_level=1, duplicate_rarity=2)
            pair = dict(before, current=1, selected_total=1, ce_bomb=extra,
                        selected=[dict(material, item="base", quantity=1, stock=2)])
            outcome = panel("enhance_result", "success", dict(result, base_rarity=2))
            for wrong in [dict(duplicate_id="other"), dict(duplicate_rarity=1),
                          dict(base_rarity=1), dict(duplicate_level=2)]:
                task(bomb, plan, panel("enhance", "before", dict(pair, ce_bomb=dict(extra, **wrong))), outcome)
                reject(bomb, "before", "経験値礼装" if "base_rarity" not in wrong else "結果に必要")
            task(bomb, plan, panel("enhance", "before", pair), outcome)
            confirm(bomb, "before", "success", dict(usage, count=1, spent=90, level=9, materials={"base": 1}))
            # Normal success can consume CE fodder without crossing a level.
            cwd = workspace("progress")
            same = dict(before, after=8, exp=dict(remaining=24400, gain=1000))
            proof = dict(result, level=8, remaining_exp=23400)
            task(cwd, policy, panel("enhance", "before", same), panel("enhance_result", "success", proof),
                 panel("enhance_result", "other", dict(proof, remaining_exp=24400)))
            confirm(cwd, "before", "success",
                    dict(usage, spent=90, level=8, remaining_exp=23400, materials={"material": 2}), wrong_result="other")


def exercise_skill_upgrades(workspace, task, run, reject, touches):
    policy = dict(mode="skill_upgrade", servant="base", skill_goals={3: 9, 1: 9, 2: 9},
                  max_qp=100, materials={"stone": 4})
    profiles = {}
    material = dict(item="stone", quantity=1, stock=8, protected=False, equipped=False)
    for slot, level, servant in [(1, 7, "base"), (1, 8, "base"), (2, 8, "base"), (3, 8, "base"),
                                 (1, 0, "base"), (1, 7, "other")]:
        target = dict(kind="skill", id=servant, slot=slot)
        name = f"slot{slot}-lv{level}" if servant == "base" else "wrong-servant"
        profiles[name] = panel("enhance", name, dict(target=target, current=level, after=level+1,
                                 level_cap=10, qp=200, cost=20, selected_total=1, selected=[material]))
        name += "-proof"
        if level and servant == "base":
            name = f"slot{slot}-result{level+1}"
        profiles[name] = panel("enhance_result", name, dict(target=target, level=level+1, qp=180),
                               advance=True)

    def configure(cwd, plan=policy, *, missing=None):
        rng = random.Random(51)
        def png(name, rows):
            write_png(cwd / name, rows)
        for name in profiles:
            rows = b"".join(b"\0" + rng.randbytes(320) for _ in range(180))
            png(name, rows)
            if name == "slot1-lv7":
                # Hide just the current-level glyph without changing the panel or skill identity.
                hidden = bytearray(rows)
                for y in range(40, 60):
                    offset = y * 321 + 1 + 94
                    hidden[offset:offset + 20] = bytes(20)
                png("unreadable", hidden)
        task(cwd, plan, *(profile for name, profile in profiles.items() if name != missing))

    def menu(ceilings=(9, 8, 8), image="before"):
        result = panel("skill_menu", image, dict(servant="base"))
        result += "      skill_rows:\n"
        for slot, level in enumerate(ceilings, 1):
            x = 10 + (slot - 1) * 90
            result += (f"        - slot: {slot}\n"
                       f"          area: [{x}, 65, 88, 50]\n"
                       f"          button: {{image: {image}, rect: [{x}, 70, 35, 32]}}\n"
                       f"          level: !choices [{{image: {image}, rect: [{x+40}, 70, 25, 25], value: {level}}}]\n")
        return result

    for name, fixture in [("locked", menu((9,0,8))), ("at-goal", menu((10,9,9))),
                          ("alias", menu().replace("[100, 65, 88, 50]", "[10, 65, 88, 50]")),
                          ("wrong", menu().replace("base", "other"))]:
        cwd = workspace("menu-" + name)
        configure(cwd)
        task(cwd, policy, *profiles.values(), fixture)
        (cwd / "screen").write_text("before")
        run("preview", ok=False, cwd=cwd)
        assert not touches(cwd)

    ready = profiles["slot2-lv8"].replace("screen: enhance", "screen: enhance_ready").replace("image: slot2-lv8", "image: success")
    other_level = panel("enhance", "slot2-lv8", dict(
        target=dict(kind="skill", id="base", slot=2), current=7, after=8, level_cap=10,
        qp=200, cost=20, selected_total=1, selected=[material]))
    for name, consuming, error in [
        ("menu-ready-only", [], "全スキル枠"),
        ("menu-ready-wrong-level", [other_level], "現在レベルに対応する強化確認"),
    ]:
        cwd = workspace(name)
        configure(cwd)
        (cwd / "screen").write_text("before")
        task(cwd, policy, *profiles.values(), ready, menu())
        token = run("preview", cwd=cwd)["approve_once"]
        remaining = [body for key, body in profiles.items() if key != "slot2-lv8"]
        task(cwd, policy, *remaining, ready, *consuming, menu())
        run("preview", ok=False, error=error, cwd=cwd)
        run("normal", token, ok=False, error=error, cwd=cwd)
        assert not touches(cwd)
        assert not list((cwd / ".local/actions").glob("*.sqlite3"))

    cwd = workspace("menu-recover")
    configure(cwd)
    task(cwd, policy, *profiles.values(), menu((9, 8, 9)))
    (cwd / "screen").write_text("before")
    offer = run("preview", cwd=cwd)
    assert offer["confirmation"] == dict(screen="open_skill", servant="base", slot=2, levels=[9, 8, 9])
    assert offer["projected"]["spent"] == 0 and offer["projected"]["skill_levels"] == {"1":9, "2":8, "3":9}
    (cwd / "next-screen").write_text("slot3-lv8")
    run("normal", offer["approve_once"], ok=False, cwd=cwd)
    run("normal", check=True, ok=False, cwd=cwd)
    (cwd / "screen").write_text("slot2-lv8")
    recovered = run("normal", check=True, cwd=cwd)
    assert recovered["usage"] == offer["projected"] and not recovered["sent"]
    assert touches(cwd) == [dict(x=117.5, y=86)]

    cwd = workspace("menu-batch")
    configure(cwd)
    task(cwd, policy, *profiles.values(), menu((9, 8, 9)))
    (cwd / "screen").write_text("before")
    if os.environ.get("FGO_TEST_MODE_CLI"):
        for source, screen in [("before","open_skill"), ("slot2-lv8","enhance"), ("slot2-result9","enhance_result")]:
            cmd = [os.environ["FGO_TEST_MODE_CLI"], source, "--panel", "task.yaml"]
            detected = json.loads(subprocess.check_output(cmd, cwd=cwd))
            assert detected["mode"] == "skill_enhance" and detected["screen"] == screen
        assert not touches(cwd)
    offer = run("preview", limit=4, cwd=cwd)
    result = run("skill-batch", offer["approve_batch"], limit=4, cwd=cwd)
    assert result["usage"]["skill_levels"] == {"1":9,"2":9,"3":9} and result["usage"]["spent"] == 20
    (cwd / "screen").write_text("slot3-lv8")
    run("preview", ok=False, error="目標に到達済み", cwd=cwd)
    assert result["completed"] == 2 and touches(cwd) == [dict(x=117.5,y=86),dict(x=230,y=132.5)]

    cwd = workspace("skill-goals")
    configure(cwd, missing="slot3-result9")
    reject(cwd, "slot1-lv7", "全スキル枠")
    configure(cwd)
    profile = cwd / "task.yaml"
    valid = profile.read_text()
    profile.write_text(valid.replace('"rect": [66, 40, 20, 20]', '"rect": [38, 40, 20, 20]', 1))
    reject(cwd, "slot1-lv7", "別々の領域")
    profile.write_text(valid)
    for frame in ("wrong-servant", "slot3-lv8", "slot2-lv8"):
        reject(cwd, frame, "次のスキル枠が不一致")
    reject(cwd, "slot1-lv0", "現在値")
    reject(cwd, "unreadable", "操作条件をすべて読み取れません")

    screen = cwd / "screen"
    screen.write_text("slot1-lv7")
    offer = run("preview", limit=3, cwd=cwd)
    assert offer["projected"]["skill_levels"] == {"1": 8}
    first = run("skill-batch", offer["approve_batch"], limit=3, cwd=cwd)
    assert first["completed"] == 2 and first["usage"]["skill_levels"] == {"1": 9}
    assert first["usage"]["level"] is None and first["usage"]["spent"] == 40
    point = {"x": 230, "y": 132.5}
    assert touches(cwd) == [point] * 3   # Two upgrades and only the first result close.
    screen.write_text("slot3-lv8")
    run("preview", cwd=cwd, ok=False, error="次のスキル枠が不一致")

    screen.write_text("slot2-lv8")
    (cwd / "next-screen").write_text("slot2-result9")
    offered = run("preview", cwd=cwd)
    token = offered["approve_once"]
    assert offered["usage"]["skill_levels"] == {"1": 9}
    assert offered["projected"]["skill_levels"] == {"1": 9, "2": 9}
    run("lost", token, cwd=cwd, ok=False)
    run("normal", token, cwd=cwd, ok=False, error="結果確認のみ可能")
    screen.write_text("slot3-result9")
    run("normal", cwd=cwd, check=True, ok=False, error="結果未確認")
    screen.write_text("slot2-result9")
    offered = run("relocated", cwd=cwd, check=True)
    assert offered["relocation"]["action"]["target"]["slot"] == 2 and not offered["sent"]
    settled = run("relocated", cwd=cwd, check=True, accept=offered["relocation"]["token"])
    assert settled["usage"]["skill_levels"] == {"1": 9, "2": 9} and not settled["sent"]
    assert settled["usage"]["spent"] == 60 and touches(cwd) == [point] * 4

    screen.write_text("slot3-lv8")
    (cwd / "next-screen").write_text("slot3-result9")
    final = run("normal", run("preview", cwd=cwd)["approve_once"], cwd=cwd)
    assert final["usage"]["skill_levels"] == {"1": 9, "2": 9, "3": 9}
    assert final["usage"]["spent"] == 80 and final["usage"]["materials"] == {"stone": 4}
    assert touches(cwd) == [point] * 5 and run("ledger", cwd=cwd)["settled_count"] == 4
    screen.write_text("slot3-lv8")
    run("preview", cwd=cwd, ok=False, error="目標に到達済み")

    stale = workspace("skill-stale")
    configure(stale)
    (stale / "screen").write_text("slot1-lv7")
    (stale / "next-screen").write_text("slot1-result8")
    first = run("normal", run("preview", cwd=stale)["approve_once"], cwd=stale)
    assert first["usage"]["skill_levels"] == {"1": 8}
    (stale / "screen").write_text("slot1-lv7")
    run("preview", cwd=stale, ok=False, error="現在値")
    assert touches(stale) == [point]

    for name, limit in [("skill-qp", dict(max_qp=59)), ("skill-stone", dict(materials={"stone": 2}))]:
        capped = workspace(name)
        configure(capped, dict(policy, **limit))
        (capped / "screen").write_text("slot1-lv7")
        offer = run("preview", limit=2, cwd=capped)
        run("skill-batch", offer["approve_batch"], limit=2, cwd=capped)
        (capped / "screen").write_text("slot2-lv8")
        run("preview", cwd=capped, ok=False, error="累積上限")
        assert touches(capped) == [point] * 3
        ledger = run("ledger", cwd=capped)
        assert ledger["settled_count"] == 2 and ledger["usage"]["skill_levels"] == {"1": 9}
    shortage = dict(material="stone", required=2, stock=0)
    shortage_fields = dict(servant="base", slot=2, current=8, shortage=shortage)
    for name, details in [("shortage", shortage_fields),
                          ("shortage-full", dict(shortage_fields, shortage=dict(shortage, stock=2))),
                          ("shortage-slot", dict(shortage_fields, slot=3)),
                          ("shortage-other", dict(shortage_fields, servant="other"))]:
        profiles[name] = panel("skip_skill_shortage", name, details)
    profiles["menu-stale"] = menu((10, 8, 8), image="menu-stale")
    plan = dict(policy, skip_material_shortages=True)
    cwd = workspace("shortage-disabled")
    configure(cwd)
    reject(cwd, "shortage", "スキップが無効")
    for name, error in [("shortage-full", "不足を確認できません"),
                        ("shortage-other", "現在レベルの手本がありません"),
                        ("shortage-slot", "サーヴァント・枠")]:
        cwd = workspace(name)
        configure(cwd, plan)
        # Set slot 1 to its goal so the expected shortage is in slot 2.
        task(cwd, plan, *profiles.values(), menu())
        (cwd / "screen").write_text("before")
        (cwd / "next-screen").write_text("shortage")
        opened = run("normal", run("preview", cwd=cwd)["approve_once"], cwd=cwd)
        assert opened["usage"]["spent"] == 0
        (cwd / "screen").write_text(name)
        run("preview", ok=False, error=error, cwd=cwd)
        assert touches(cwd) == [dict(x=117.5, y=86)]

    cwd = workspace("shortage-restart")
    configure(cwd, plan)
    task(cwd, plan, *profiles.values(), menu())
    if os.environ.get("FGO_TEST_MODE_CLI"):
        cmd = [os.environ["FGO_TEST_MODE_CLI"], "shortage", "--panel", "task.yaml"]
        detected = json.loads(subprocess.check_output(cmd, cwd=cwd))
        assert detected["mode"] == "skill_enhance" and detected["screen"] == "skip_skill_shortage"
        assert not touches(cwd)
    (cwd / "screen").write_text("before")
    (cwd / "next-screen").write_text("shortage")
    opening = run("preview", limit=4, cwd=cwd)
    arrived = run("normal", opening["approve_batch"], limit=4, cwd=cwd)
    assert arrived["completed"] == 1 and "skill_shortages" not in arrived["usage"]
    assert touches(cwd) == [dict(x=117.5, y=86)]  # Never dismiss from the batch that opened the slot.
    run("normal", opening["approve_batch"], limit=4, ok=False, error="承認時", cwd=cwd)
    skip = run("preview", limit=4, cwd=cwd)
    assert skip["confirmation"] == dict(screen="skip_skill_shortage", **shortage_fields)
    assert skip["projected"]["skill_shortages"] == {"2": shortage}
    assert skip["projected"]["spent"] == 0 and skip["projected"]["materials"] == {}
    (cwd / "next-screen").write_text("menu-stale")
    run("shortage-lost", skip["approve_batch"], limit=4, ok=False, cwd=cwd)
    run("normal", skip["approve_batch"], limit=4, ok=False, error="結果確認のみ可能", cwd=cwd)
    run("normal", check=True, ok=False, error="スキルレベルが一致しません", cwd=cwd)
    (cwd / "screen").write_text("before")
    moved = run("relocated", check=True, cwd=cwd)
    assert moved["relocation"]["action"] == skip["confirmation"] and not moved["sent"]
    recovered = run("relocated", check=True, accept=moved["relocation"]["token"], cwd=cwd)
    assert recovered["usage"] == skip["projected"] and not recovered["sent"]
    assert touches(cwd) == [dict(x=117.5, y=86), point]
    (cwd / "next-screen").write_text("slot3-lv8")
    next_offer = run("preview", cwd=cwd)
    assert next_offer["confirmation"]["slot"] == 3
    run("normal", next_offer["approve_once"], cwd=cwd)
    (cwd / "next-screen").write_text("slot3-result9")
    final = run("normal", run("preview", cwd=cwd)["approve_once"], cwd=cwd)
    assert final["usage"]["skill_shortages"] == {"2": shortage}
    assert final["usage"]["skill_levels"] == {"1": 9, "2": 8, "3": 9}
    assert final["usage"]["spent"] == 20 and final["usage"]["materials"] == {"stone": 1}
    assert touches(cwd) == [dict(x=117.5, y=86), point, dict(x=207.5, y=86), point]

    cwd = workspace("shortage-final-slot")
    configure(cwd, plan)
    task(cwd, plan, *profiles.values(), menu((9, 8, 9)))
    (cwd / "screen").write_text("before")
    (cwd / "next-screen").write_text("shortage")
    run("normal", run("preview", cwd=cwd)["approve_once"], cwd=cwd)
    (cwd / "next-screen").write_text("before")
    skip = run("preview", limit=4, cwd=cwd)
    result = run("normal", skip["approve_batch"], limit=4, cwd=cwd)
    assert result["completed"] == 1 and result["usage"] == skip["projected"]
    run("preview", ok=False, error="選択できる対象がありません", cwd=cwd)
    assert touches(cwd) == [dict(x=117.5, y=86), point]
    print("Skill goals verify ordered slots, share budgets, and recover exactly one matching result")


def exercise_checkboxes(root, run, *, boundary_only=False):
    def png(path, pixels):
        def chunk(tag, data):
            return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

        rows = b"".join(b"\0" + pixels[y * 320:(y + 1) * 320] for y in range(180))
        path.write_bytes(b"\x89PNG\r\n\x1a\n"
                         + chunk(b"IHDR", struct.pack(">IIBBBBB", 320, 180, 8, 0, 0, 0, 0))
                         + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))

    noise = random.Random(180)
    base = noise.randbytes(320 * 180)
    total = [138, 5, 25, 22]
    receive = [268, 5, 42, 25]
    boxes = [[200, 50, 60, 25], [200, 120, 60, 25]]
    other_total = noise.randbytes(total[2] * total[3])
    other_receive = noise.randbytes(receive[2] * receive[3])
    checked_boxes = [noise.randbytes(w * h) for _, _, w, h in boxes]

    def with_patches(*patches, source=base):
        image = bytearray(source)
        for (x, y, w, h), data in patches:
            for line in range(h):
                start = (y + line) * 320 + x
                image[start:start + w] = data[line * w:(line + 1) * w]
        return image

    first = (boxes[0], checked_boxes[0])
    second = (boxes[1], checked_boxes[1])
    one = (total, other_total)
    enabled = (receive, other_receive)
    preceding_title = ([0, 0, 40, 32], noise.randbytes(40 * 32))
    receipt_count = [10, 40, 20, 20]
    extra_row = [15, 84, 208, 24]
    receipt_image = noise.randbytes(320 * 180)
    two = (total, noise.randbytes(total[2] * total[3]))
    pictures = {
        "checkbox-receipt": receipt_image,
        "checkbox-wrong-items": with_patches(
            preceding_title,
            ([66, 40, 20, 20], noise.randbytes(20 * 20)),
            source=receipt_image,
        ),
        "checkbox-extra-receipt": with_patches(
            (receipt_count, noise.randbytes(receipt_count[2] * receipt_count[3])),
            (extra_row, noise.randbytes(extra_row[2] * extra_row[3])),
            source=receipt_image,
        ),
        "checkbox-base": base,
        "checkbox-prior": with_patches(preceding_title),
        "checkbox-checked": with_patches(second, one, enabled),
        "checkbox-wrong": with_patches(first, one, enabled),
        "checkbox-multi": with_patches(first, second, one, enabled),
        "checkbox-offscreen": with_patches(one, enabled),
        "checkbox-no-button": with_patches(second, one),
        "checkbox-two": with_patches(first, second, two, enabled),
        # Only one of the two checked gifts appears in the visible rows.
        "checkbox-hidden-checked": with_patches(second, two, enabled),
    }
    following_title = ([0, 0, 40, 32], noise.randbytes(40 * 32))
    pictures.update({
        "checkbox-following": with_patches(following_title),
        "checkbox-following-checked": with_patches(following_title, second, one, enabled),
        "checkbox-last-receipt": noise.randbytes(320 * 180),
    })
    for name, pixels in pictures.items():
        png(root / name, pixels)

    policy = dict(mode="gifts", item="ember", max_stack=5, max_total=5, select_gifts=True)
    expected = dict(row="r1", item="ember", quantity=5)

    def file(name, job_policy=policy, *, listing=None, result_panel=None):
        cwd = root / name
        local = cwd / ".local"
        local.mkdir(parents=True, exist_ok=True)
        if not (local / "upstream").exists():
            (local / "upstream").symlink_to(root / ".local/upstream", target_is_directory=True)
            (local / "window-id").symlink_to(root / ".local/window-id")
            for frame in (*pictures, "other", "success", "upstream.lock.json"):
                (cwd / frame).symlink_to(root / frame)
            (cwd / "touches").touch()
        results = result_panel if result_panel is not None else panel("gift_result", "success", expected)
        if job_policy["mode"] == "lottery":
            results += panel("lottery_full", "other", dict(event="winter", box_number=1, gift_slots=0, full=True))
        (cwd / "task.yaml").write_text(f"job: {name}\npolicy: {json.dumps(job_policy)}\n"
                                      "profile:\n  size: [320,180]\n  panels:\n"
                                      + (checkboxes if listing is None else listing) + results)
        return cwd

    def touches(cwd):
        return [json.loads(line) for line in (cwd / "touches").read_text().splitlines()]

    checkboxes = Path(__file__).with_name("gift-list.yaml").read_text().split("    - screen: gift_list\n", 1)[1]
    checkboxes = "    - screen: gift_list\n" + checkboxes.split("    - screen: gift_result", 1)[0]
    checkboxes = checkboxes.replace("image: before", "image: checkbox-base")
    options = [dict(image=image, rect=total, value=n) for n, image in enumerate(["checkbox-base", "checkbox-checked"])]
    checkboxes = checkboxes.replace("      gift_rows:",
        f"        selected_total: !choices {json.dumps(options)}\n"
        f"      receive_button: {{image: checkbox-checked, rect: {receive}}}\n"
        "      gift_rows:")
    for rect, reference in zip(boxes, ["checkbox-wrong", "checkbox-checked"]):
        mark = f"          button: {{image: checkbox-base, rect: [{','.join(map(str, rect))}]}}"
        checkboxes = checkboxes.replace(mark, mark + f"\n          checked_button: {{image: {reference}, rect: {rect}}}")

    visible = checkboxes.replace("value: 6", "value: 2")
    top, middle, bottom = visible.partition("        - band: [100,160]")
    for name, one_row, first_item, second_item in [
        ("checkbox-bound-mixed", {
            "mode": "gifts", "max_total": 10, "select_gifts": True,
            "items": [{"item": "silver_xp", "max_stack": 3}, {"item": "gold_xp", "max_stack": 5}],
        }, "silver_xp", "gold_xp"),
        ("checkbox-bound-legacy", dict(policy, max_total=10, max_gift_rows=1), "ember", "ember"),
    ]:
        before = top.replace("value: ember", f"value: {first_item}") + middle + bottom.replace("value: ember", f"value: {second_item}")
        following = before.replace("checkbox-base", "checkbox-following").replace("checkbox-checked", "checkbox-following-checked")
        following_top, divider, following_bottom = following.partition("        - band: [100,160]")
        following = following_top.replace("value: r2", "value: excluded").replace(f"value: {first_item}", "value: discarded") + divider + following_bottom
        approved = dict(row="r2", item=first_item, quantity=2)
        next_gift = dict(row="r1", item=second_item, quantity=5)
        receipts = (panel("gift_result", "checkbox-receipt", approved, advance=True)
                    + panel("gift_result", "checkbox-last-receipt", next_gift))
        cwd = file(name, one_row, listing=before + following, result_panel=receipts)
        (cwd / "screen").write_text("checkbox-base")
        offer = run("preview", limit=4, cwd=cwd)
        assert offer["confirmation"]["gift"] == approved
        result = run("checkbox-bound", offer["approve_batch"], limit=4, cwd=cwd)
        assert touches(cwd) == [{"x": 230, "y": 62.5}, {"x": 289, "y": 17.5}], (name, touches(cwd))
        assert (cwd / "screen").read_text() == "checkbox-receipt"
        assert result["completed"] == 2 and result["usage"]["count"] == 2
        assert offer["confirmation"]["gift_plan"] == [approved]
    # A full lottery navigates to the gift list, but never grants
    # permission to receive from a full inventory or an exhausted page.
    transfer_policy = dict(mode="lottery", event="winter", first_box=1, max_boxes=1,
                           max_draws=10, max_currency=20,
                           on_full={k: v for k, v in policy.items() if k != "mode"})
    exhausted = checkboxes.replace("value: 5}", "value: 6}").replace(
        "      gift_rows:", "      end_mark: {image: checkbox-base, rect: [300,120,14,20]}\n      gift_rows:")
    for key, landing in [("exhausted", exhausted),
                         ("no-space", checkboxes.replace("value: 7}", "value: 0}"))]:
        cwd = file("transfer-" + key, transfer_policy, listing=landing)
        (cwd / "screen").write_text("other")
        approval = run("preview", limit=3, cwd=cwd)["approve_batch"]
        response = run("checkbox-normal", approval, limit=3, cwd=cwd)
        assert response["completed"] == 1 and response["usage"]["received"] == 0
        assert response["usage"]["spent"] == response["usage"]["count"] == 0
        assert len(touches(cwd)) == 1
        assert run("ledger", cwd=cwd)["settled_count"] == 1
        run("preview", ok=False, cwd=cwd)
        assert len(touches(cwd)) == 1
    cwd = file("transfer-reconnect", transfer_policy, listing=exhausted)
    (cwd / "screen").write_text("other")
    approval = run("preview", limit=3, cwd=cwd)["approve_batch"]
    run("checkbox-lost", approval, limit=3, cwd=cwd, ok=False)
    (cwd / "screen").write_text("checkbox-hidden-checked")
    run("preview", check=True, cwd=cwd, ok=False)
    assert len(touches(cwd)) == 1
    (cwd / "screen").write_text("checkbox-base")
    receipt = run("preview", check=True, cwd=cwd)
    assert receipt["confirmed"] and not receipt["sent"] and receipt["usage"]["received"] == 0
    assert run("ledger", cwd=cwd)["settled_count"] == 1 and len(touches(cwd)) == 1
    if boundary_only:
        return

    alias = [dict(image=image, rect=boxes[1], value=n)
             for n, image in enumerate(["checkbox-base", "checkbox-checked"])]
    bad = file("checkbox-aliased-total", listing=checkboxes.replace(json.dumps(options), json.dumps(alias)))
    (bad / "screen").write_text("checkbox-hidden-checked")
    run("preview", ok=False, cwd=bad, error="一覧全体の選択数", validate=True)
    run("preview", ok=False, cwd=bad, error="一覧全体の選択数")
    assert not touches(bad)

    count_two = dict(image="checkbox-two", rect=total, value=2)
    true_total = checkboxes.replace(json.dumps(options), json.dumps(options + [count_two]))
    hidden = file("checkbox-hidden-row", listing=true_total)
    (hidden / "screen").write_text("checkbox-hidden-checked")
    run("preview", ok=False, cwd=hidden, error="一覧全体の選択数と表示行")
    assert not touches(hidden)

    cwd = file("checkbox-single")
    for invalid in ["checkbox-checked", "checkbox-multi", "checkbox-offscreen", "checkbox-no-button"]:
        (cwd / "screen").write_text(invalid)
        run("preview", ok=False, cwd=cwd)
    assert not touches(cwd)
    bad = file("checkbox-disabled", dict(policy, select_gifts=False))
    (bad / "screen").write_text("checkbox-base")
    run("preview", ok=False, cwd=bad)
    assert not touches(bad)

    (cwd / "screen").write_text("checkbox-base")
    offer = run("preview", cwd=cwd)
    assert offer["confirmation"]["screen"] == "select_gift" and offer["confirmation"]["gift"] == expected
    assert offer["projected"]["selected_gift"] == expected and offer["projected"]["count"] == 0
    click = {"x": 230, "y": 132.5}
    receive_click = {"x": 289, "y": 17.5}
    run("checkbox-lost", offer["approve_once"], ok=False, cwd=cwd)
    assert touches(cwd) == [click]
    for invalid in ["checkbox-base", "checkbox-wrong", "checkbox-multi", "checkbox-offscreen", "checkbox-no-button"]:
        (cwd / "screen").write_text(invalid)
        run("normal", check=True, ok=False, cwd=cwd)
    (cwd / "screen").write_text("checkbox-checked")
    run("checkbox-lost", offer["approve_once"], ok=False, cwd=cwd)
    result = run("normal", check=True, cwd=cwd)
    assert not result["sent"] and result["usage"]["selected_gift"] == expected and touches(cwd) == [click]
    offer = run("preview", cwd=cwd)
    assert offer["confirmation"]["screen"] == "receive_gift" and offer["projected"]["count"] == 5
    assert "selected_gift" not in offer["projected"]
    response = run("checkbox-normal", offer["approve_once"], cwd=cwd)
    assert response["usage"] == offer["projected"] and touches(cwd) == [click, receive_click]

    both = dict(policy, max_total=7, max_gift_rows=2)
    previous = dict(row="r2", item="ember", quantity=2)
    many = checkboxes.replace("value: 6", "value: 2").replace(json.dumps(options),
           json.dumps(options + [dict(image="checkbox-two", rect=total, value=2)]))
    rows = [previous, expected]
    proof = panel("gift_result", "checkbox-receipt", dict(row_count=2, rows=rows))
    two_rows = dict(image="checkbox-receipt", rect=receipt_count, value=2)
    three_rows = dict(image="checkbox-extra-receipt", rect=receipt_count, value=3)
    proof = proof.replace(json.dumps([two_rows]), json.dumps([two_rows, three_rows]))
    for name, bad_proof, error in [
        ("single-proof", panel("gift_result", "success", expected), "結果に必要"),
        ("reversed-proof", panel("gift_result", "success", dict(row_count=2, rows=rows[::-1])), "結果に必要"),
        ("missing-count", panel("gift_result", "success", dict(rows=rows)), "row_count が必要"),
        ("shared-count", proof.replace('rect": [10, 40, 20, 20]', 'rect": [38, 40, 20, 20]'), "重ならない画像範囲"),
        ("shared-row", proof.replace('rect": [122, 40, 20, 20]', 'rect": [38, 40, 20, 20]'), "重ならない画像範囲"),
    ]:
        cwd = file(name, both, listing=many, result_panel=bad_proof)
        (cwd / "screen").write_text("checkbox-base")
        run("preview", ok=False, cwd=cwd, error=error)
        assert not touches(cwd)
    cwd = file("checkbox-together", both, listing=many, result_panel=proof)
    (cwd / "screen").write_text("checkbox-base")
    offer = run("preview", cwd=cwd)
    assert offer["confirmation"]["gift"] == previous
    run("checkbox-two", offer["approve_once"], cwd=cwd)
    offer = run("preview", cwd=cwd)
    assert offer["confirmation"]["previous_gifts"] == [previous] and offer["confirmation"]["gift"] == expected
    assert offer["projected"]["count"] == 0
    run("checkbox-two", offer["approve_once"], cwd=cwd)
    for invalid in ["checkbox-checked", "checkbox-multi", "checkbox-wrong", "checkbox-offscreen"]:
        (cwd / "screen").write_text(invalid)
        run("preview", ok=False, cwd=cwd)
    (cwd / "screen").write_text("checkbox-two")
    offer = run("preview", cwd=cwd)
    assert offer["confirmation"]["selected_total"] == 2 and offer["projected"]["count"] == 7
    (cwd / "next-screen").write_text("checkbox-extra-receipt")
    run("checkbox-two", offer["approve_once"], ok=False, cwd=cwd, error="結果未確認")
    run("normal", check=True, ok=False, cwd=cwd, error="結果未確認")
    with sqlite3.connect(cwd / ".local/actions/checkbox-together.sqlite3") as db:
        assert db.execute("SELECT confirmed FROM action_receipts ORDER BY confirmed").fetchall() == [(0,), (1,), (1,)]
    (cwd / "screen").write_text("checkbox-receipt")
    result = run("normal", check=True, cwd=cwd)
    assert result["confirmed"] and not result["sent"]
    assert result["usage"] == offer["projected"] and "previous_gifts" not in result["usage"]
    assert touches(cwd) == [{"x":230, "y":62.5}, click, receive_click]

    cwd = file("checkbox-combined", both, listing=many, result_panel=proof)
    (cwd / "screen").write_text("checkbox-base")
    offer = run("preview", limit=3, cwd=cwd)
    assert offer["confirmation"]["gift_plan"] == [previous, expected]
    result = run("checkbox-two", offer["approve_batch"], limit=3, cwd=cwd)
    assert result["completed"] == 3 and result["usage"]["count"] == 7
    assert touches(cwd) == [{"x":230, "y":62.5}, click, receive_click]

    mixed = dict(mode="gifts", max_total=10, max_gift_rows=2, select_gifts=True,
                 items=[dict(item="gold_xp", min_stack=3, max_stack=5, max_total=5),
                        dict(item="silver_xp", max_stack=4, max_total=4)])
    silver = dict(previous, item="silver_xp")
    gold = dict(expected, item="gold_xp")
    top, middle, bottom = many.partition("        - band: [100,160]")
    mixed_list = top.replace("value: ember", "value: silver_xp") + middle + bottom.replace("value: ember", "value: gold_xp")
    mixed_receipts = (
        panel("gift_result", "checkbox-receipt", dict(row_count=2, rows=[silver, gold]))
        + panel("gift_result", "checkbox-wrong-items", dict(row_count=2, rows=[dict(silver, item="gold_xp"), gold]))
        + panel("gift_result", "success", silver)
    )
    cwd = file("checkbox-mixed", mixed, listing=mixed_list, result_panel=mixed_receipts)
    (cwd / "screen").write_text("checkbox-base")
    offer = run("preview", limit=3, cwd=cwd)
    assert offer["confirmation"]["gift_plan"] == [silver, gold]
    assert not touches(cwd)
    for gift in [silver, gold]:
        offer = run("preview", cwd=cwd)
        assert offer["confirmation"]["gift"] == gift
        checked = run("checkbox-two", offer["approve_once"], cwd=cwd)
        assert checked["usage"]["count"] == 0 and "received_items" not in checked["usage"]
    offer = run("preview", cwd=cwd)
    totals = {"gold_xp": 5, "silver_xp": 2}
    assert offer["confirmation"]["previous_gifts"] == [silver]
    assert offer["projected"]["count"] == 7 and offer["projected"]["received_items"] == totals
    (cwd / "next-screen").write_text("checkbox-wrong-items")
    run("checkbox-two", offer["approve_once"], cwd=cwd, ok=False, error="結果未確認")
    run("normal", check=True, cwd=cwd, ok=False, error="結果未確認")
    (cwd / "screen").write_text("checkbox-receipt")
    result = run("normal", check=True, cwd=cwd)
    assert result["confirmed"] and not result["sent"]
    assert result["usage"]["received_items"] == totals
    (cwd / "screen").write_text("checkbox-base")
    offer = run("preview", limit=3, cwd=cwd)
    assert offer["confirmation"]["gift_plan"] == [silver]
    assert touches(cwd) == [{"x":230, "y":62.5}, click, receive_click]

    lottery = dict(mode="lottery", event="winter", first_box=1, max_boxes=1, max_draws=10, max_currency=20,
                   on_full={key: value for key, value in policy.items() if key != "mode"})
    cwd = file("checkbox-lottery", lottery)
    (cwd / "screen").write_text("other")
    approval = run("preview", limit=3, cwd=cwd)["approve_batch"]
    response = run("checkbox-normal", approval, limit=3, cwd=cwd)
    assert response["completed"] == 1 and response["usage"]["received"] == 0
    assert touches(cwd) == [click]
    gift_approval = run("preview", limit=3, cwd=cwd)
    assert gift_approval["confirmation"]["gift_plan"] == [expected]
    response = run("checkbox-normal", gift_approval["approve_batch"], limit=3, cwd=cwd)
    assert response["completed"] == 2 and response["usage"]["received"] == 5 and response["usage"]["count"] == 0
    assert touches(cwd) == [click, click, receive_click]
    preceding = checkboxes.replace("image: checkbox-base", "image: checkbox-prior")
    preceding = (preceding.replace("value: r2", "value: r3").replace("value: r1", "value: r2")
                 .replace("value: 5", "value: 6"))
    preceding = preceding.replace("      gift_rows:",
                                  "      scroll: {thumb: {image: checkbox-prior, rect: [298,126,14,20]}, x: 307}\n"
                                  "      gift_rows:")
    gesture = dict(from_x=307, from_y=130, to_x=307, to_y=65, duration_ms=470, expect_change=True)
    for name in ["checkbox-scroll", "checkbox-scroll-prechecked"]:
        cwd = file(name, dict(policy, max_scrolls=1), listing=preceding + checkboxes)
        (cwd / "screen").write_text("checkbox-prior")
        offer = run("preview", limit=3, cwd=cwd)
        assert offer["confirmation"]["screen"] == "scroll_gifts"
        if name == "checkbox-scroll":
            response = run(name, offer["approve_batch"], limit=3, cwd=cwd)
            assert response["completed"] == 1 and response["usage"]["count"] == 0 and response["usage"]["scrolls"] == 1
            assert touches(cwd) == [gesture]
            gift_approval = run("preview", limit=3, cwd=cwd)
            assert gift_approval["confirmation"]["gift_plan"] == [expected]
            response = run("checkbox-normal", gift_approval["approve_batch"], limit=3, cwd=cwd)
            assert response["completed"] == 2 and response["usage"]["count"] == 5 and response["usage"]["scrolls"] == 1
            assert touches(cwd) == [gesture, click, receive_click]
        else:
            run(name, offer["approve_batch"], limit=3, ok=False, cwd=cwd)
            assert touches(cwd) == [gesture]
            run("normal", check=True, ok=False, cwd=cwd)
            (cwd / "screen").write_text("checkbox-base")
            assert run("normal", check=True, cwd=cwd)["usage"]["count"] == 0
            assert len(touches(cwd)) == 1
    print("Checked gift flow preserved the reserved row, rejected multiple/unknown selections, and received only after approval")


def exercise_gift_embers(root, run):
    """Three-row ember lists composed from small image tokens (Issue #36)."""
    rng = random.Random(36)
    tokens_dir = root / "embers"
    tokens_dir.mkdir()

    def gray(path, width, height, pixels):
        def chunk(tag, data):
            return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

        rows = b"".join(b"\0" + pixels[y * width:(y + 1) * width] for y in range(height))
        path.write_bytes(b"\x89PNG\r\n\x1a\n"
                         + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0))
                         + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))

    free_rect, total_rect, receive_rect = [90, 5, 40, 22], [138, 5, 25, 22], [268, 5, 42, 25]
    thumb_rect, end_rect = [296, 140, 14, 20], [296, 100, 14, 20]
    tops = [36, 84, 132]

    def cell(column, top):
        return [10 + 40 * column, top + 12, 30, 20]

    def box(top):
        return [200, top + 12, 40, 20]

    tokens = {}

    def token(name, rect):
        tokens[name] = rng.randbytes(rect[2] * rect[3])
        gray(tokens_dir / name, rect[2], rect[3], tokens[name])

    row_ids = [f"r{n}" for n in range(1, 27)]
    items = ["gold_xp", "silver_xp", "fou"]
    quantities = list(range(1, 7))
    frees = [1, 3, 8, 9, 12]
    for kind, values, rect in [("row", row_ids, cell(0, 36)), ("item", items + ["gem"], cell(1, 36)),
                               ("qty", quantities, cell(2, 36)), ("free", frees, free_rect),
                               ("total", range(4), total_rect)]:
        for value in values:
            token(f"{kind}-{value}", rect)
    for name, rect in [("box-off", box(36)), ("box-on", box(36)), ("recv", receive_rect),
                       ("thumb", thumb_rect), ("end", end_rect)]:
        token(name, rect)
    base = rng.randbytes(320 * 180)
    gray(tokens_dir / "base", 320, 180, base)

    def choices(kind, values, rect):
        return json.dumps([dict(image=f"tok/{kind}-{value}", rect=rect, value=value) for value in values])

    listing = [
        "    - screen: gift_list",
        "      title: {image: tok/base, rect: [0,0,40,32]}",
        "      button: {image: tok/base, rect: [200,5,60,25]}",
        "      fields:",
        f"        free_slots: !choices {choices('free', frees, free_rect)}",
        f"        selected_total: !choices {choices('total', list(range(4)), total_rect)}",
        f"      receive_button: {{image: tok/recv, rect: {receive_rect}}}",
        f"      scroll: {{x: 300, thumb: {{image: tok/thumb, rect: {thumb_rect}}}}}",
        f"      end_mark: {{image: tok/end, rect: {end_rect}}}",
        "      gift_rows:",
    ]
    for top in tops:
        listing += [
            f"        - band: [{top},{top + 44}]",
            f"          button: {{image: tok/box-off, rect: {box(top)}}}",
            f"          checked_button: {{image: tok/box-on, rect: {box(top)}}}",
            "          fields:",
            f"            row: !choices {choices('row', row_ids, cell(0, top))}",
            f"            item: !choices {choices('item', items, cell(1, top))}",
            f"            quantity: !choices {choices('qty', quantities, cell(2, top))}",
        ]
    listing = "\n".join(listing) + "\n"

    def g(row, item, quantity, checked=False):
        return dict(row=row, item=item, quantity=quantity, checked=checked)

    def plain(*rows):
        return [{key: row[key] for key in ("row", "item", "quantity")} for row in rows]

    def screen(name, rows, free, *, thumb=False, end=False):
        image = bytearray(base)

        def paint(rect, data):
            x, y, width, height = rect
            for line in range(height):
                start = (y + line) * 320 + x
                image[start:start + width] = data[line * width:(line + 1) * width]

        checked = sum(row["checked"] for row in rows)
        paint(free_rect, tokens[f"free-{free}"])
        paint(total_rect, tokens[f"total-{checked}"])
        if checked:
            paint(receive_rect, tokens["recv"])
        if thumb:
            paint(thumb_rect, tokens["thumb"])
        if end:
            paint(end_rect, tokens["end"])
        for top, row in zip(tops, rows):
            paint(cell(0, top), tokens[f"row-{row['row']}"])
            paint(cell(1, top), tokens[f"item-{row['item']}"])
            paint(cell(2, top), tokens[f"qty-{row['quantity']}"])
            paint(box(top), tokens["box-on" if row["checked"] else "box-off"])
        gray(tokens_dir / name, 320, 180, bytes(image))
        return "tok/" + name

    results = ""

    def result(name, *rows):
        nonlocal results
        gray(tokens_dir / name, 320, 180, rng.randbytes(320 * 180))
        rows = plain(*rows)
        results += panel("gift_result", "tok/" + name,
                         rows[0] if len(rows) == 1 else dict(row_count=len(rows), rows=rows))
        return "tok/" + name

    policy = dict(mode="gifts", select_gifts=True, max_gift_rows=3, max_total=12, max_scrolls=1,
                  items=[dict(item="gold_xp", min_stack=2, max_stack=4, max_total=6),
                         dict(item="silver_xp", max_stack=5, max_total=5)])

    def workspace(name, transitions, job_policy=policy, extra=""):
        cwd = root / name
        local = cwd / ".local"
        local.mkdir(parents=True)
        (local / "upstream").symlink_to(root / ".local/upstream", target_is_directory=True)
        (local / "window-id").symlink_to(root / ".local/window-id")
        (cwd / "upstream.lock.json").symlink_to(root / "upstream.lock.json")
        (cwd / "tok").symlink_to(tokens_dir, target_is_directory=True)
        (cwd / "touches").touch()
        (cwd / "transitions").write_text(json.dumps(transitions))
        (cwd / "task.yaml").write_text(f"job: {name}\npolicy: {json.dumps(job_policy)}\nprofile:\n"
                                       "  size: [320,180]\n  panels:\n" + listing + results + extra)
        return cwd

    def touches(cwd):
        return [json.loads(line) for line in (cwd / "touches").read_text().splitlines()]

    def show(cwd, frame):
        (cwd / "screen").write_text(frame)

    def tap(index):
        return {"x": 220, "y": tops[index] + 22}

    receive = {"x": 289, "y": 17.5}

    def limits(gold, silver):
        return [dict(item="gold_xp", min_stack=2, max_stack=4, received=gold[0], planned=gold[1], max_total=6),
                dict(item="silver_xp", min_stack=1, max_stack=5, received=silver[0], planned=silver[1], max_total=5)]

    def excluded(row, reason):
        return dict(plain(row)[0], reason=reason)

    # Rows: r1..r26. Each scenario builds its screens before the job YAML,
    # because every planned receipt needs its result template.
    fou, gold5, silver2 = g("r1", "fou", 3), g("r2", "gold_xp", 5), g("r3", "silver_xp", 2)
    mixed = screen("a1", [fou, gold5, silver2], 9, end=True)
    mixed_checked = screen("a1c", [fou, gold5, dict(silver2, checked=True)], 9, end=True)
    checked_out_of_range = screen("a2", [fou, dict(gold5, checked=True), silver2], 9, end=True)
    mixed_result = result("res-r3", silver2)

    r4, r5, r6 = g("r4", "gold_xp", 3), g("r5", "silver_xp", 3), g("r6", "gold_xp", 2)

    def on(row):
        return dict(row, checked=True)

    ordered = screen("b1", [r4, r5, r6], 9, end=True)
    shifted = screen("b1s", [g("r7", "silver_xp", 1), r4, r5], 9, end=True)
    fewer_slots = screen("b1f", [r4, r5, r6], 8, end=True)
    reordered = screen("b1r", [on(r4), r6, r5], 9, end=True)
    reordered_one = screen("b1r6", [on(r4), on(r6), r5], 9, end=True)
    reordered_all = screen("b1r65", [on(r4), on(r6), on(r5)], 9, end=True)
    ordered_one = screen("b1c4", [on(r4), r5, r6], 9, end=True)
    ordered_two = screen("b1c45", [on(r4), on(r5), r6], 9, end=True)
    swapped_checked = screen("b1x45", [on(r5), on(r4), r6], 9, end=True)
    ordered_result = result("res-456", r4, r5, r6)
    reordered_result = result("res-465", r4, r6, r5)
    r19, r20 = g("r19", "gold_xp", 2), g("r20", "silver_xp", 2)
    gold_spent = screen("b9", [r19, r20], 9, end=True)
    result("res-r20", r20)

    r8, r9 = g("r8", "gold_xp", 4), g("r9", "silver_xp", 5)
    first_pair = screen("c1", [r8, r9], 12, end=True)
    first_pair_one = screen("c1a", [on(r8), r9], 12, end=True)
    first_pair_two = screen("c1b", [on(r8), on(r9)], 12, end=True)
    first_pair_result = result("res-89", r8, r9)
    r10, r11, r12 = g("r10", "silver_xp", 1), g("r11", "gold_xp", 2), g("r12", "gold_xp", 3)
    one_slot = screen("c2s", [r10, r11, r12], 1, thumb=True)
    silver_spent = screen("c2", [r10, r11, r12], 12, end=True)
    silver_spent_one = screen("c2a", [r10, on(r11), r12], 12, end=True)
    silver_spent_result = result("res-r11", r11)
    both_spent = screen("c3", [g("r13", "silver_xp", 1), g("r14", "gold_xp", 2), g("r18", "gold_xp", 3)], 9, thumb=True)

    r15, r16, gem = g("r15", "silver_xp", 2), g("r16", "gold_xp", 3), g("r26", "gem", 1)
    tight = screen("d1", [r15, r16, gem], 3, end=True)
    result("res-r15", r15)

    r21, r22, r23 = g("r21", "fou", 2), g("r22", "gold_xp", 5), g("r23", "silver_xp", 6)
    r24, r25 = g("r24", "gold_xp", 2), g("r25", "silver_xp", 1)
    upper = screen("e1", [r21, r22, r23], 9, thumb=True)
    lower = screen("e2", [r23, r24, r25], 9, end=True)
    lower_one = screen("e2a", [r23, on(r24), r25], 9, end=True)
    lower_two = screen("e2b", [r23, on(r24), on(r25)], 9, end=True)
    lower_result = result("res-2425", r24, r25)
    full_box = "tok/full-box"
    gray(tokens_dir / "full-box", 320, 180, rng.randbytes(320 * 180))

    # Mixed list: a registered item outside the policy and a gold stack above
    # max_stack are listed with their reasons and never tapped.
    cwd = workspace("gift-mixed", {mixed: mixed_checked, mixed_checked: mixed_result})
    show(cwd, mixed)
    review = dict(free_slots=9, planned=plain(silver2), planned_total=2, remaining_slots=7,
                  excluded=[excluded(fou, "受取対象が一致しません"), excluded(gold5, "1行の受取個数が範囲外です")],
                  unregistered=0, limits=limits((0, 0), (0, 2)), total=dict(received=0, planned=2, max_total=12))
    once = run("preview", cwd=cwd)
    assert once["confirmation"]["gift"] == plain(silver2)[0] and "gift_plan" not in once["confirmation"]
    assert once["gift_review"] == review, once["gift_review"]
    offer = run("preview", limit=3, cwd=cwd)
    assert offer["confirmation"]["gift_plan"] == plain(silver2) and offer["gift_review"] == review
    done = run("gift-run", offer["approve_batch"], limit=3, cwd=cwd)
    assert done["completed"] == 2 and done["usage"]["count"] == 2, done
    assert done["usage"]["received_items"] == {"silver_xp": 2}
    assert touches(cwd) == [tap(2), receive]
    show(cwd, checked_out_of_range)
    run("preview", ok=False, cwd=cwd, error="条件外の受取行が選択されています")
    assert touches(cwd) == [tap(2), receive]

    # The rows change after the preview: no input is sent with the old approval.
    cwd = workspace("gift-order", {ordered: reordered, reordered: reordered_one,
                                   reordered_one: reordered_all, reordered_all: reordered_result})
    show(cwd, ordered)
    offer = run("preview", limit=3, cwd=cwd)
    assert offer["confirmation"]["gift_plan"] == plain(r4, r5, r6)
    assert offer["gift_review"]["remaining_slots"] == 1 and offer["gift_review"]["excluded"] == []
    show(cwd, shifted)
    run("gift-run", offer["approve_batch"], limit=3, ok=False, cwd=cwd)
    show(cwd, fewer_slots)
    run("gift-run", offer["approve_batch"], limit=3, ok=False, cwd=cwd, error="承認時の画面")
    assert touches(cwd) == []
    # The unchecked rows are sorted differently after the first pick. The
    # batch ends before the next tap, and the new order needs a new approval.
    show(cwd, ordered)
    offer = run("preview", limit=3, cwd=cwd)
    done = run("gift-run", offer["approve_batch"], limit=3, cwd=cwd)
    assert done["completed"] == 1 and done["usage"]["selected_gift"] == plain(r4)[0], done
    assert touches(cwd) == [tap(0)]
    # Restart between the picks: each run is a new process. A checked row is never tapped again.
    step = run("preview", cwd=cwd)
    assert step["confirmation"]["previous_gifts"] == plain(r4) and step["confirmation"]["gift"] == plain(r6)[0]
    assert step["gift_review"]["planned"] == plain(r4, r6, r5)
    run("gift-run", step["approve_once"], cwd=cwd)
    step = run("preview", cwd=cwd)
    assert step["confirmation"]["gift"] == plain(r5)[0]
    run("gift-run", step["approve_once"], cwd=cwd)
    assert touches(cwd) == [tap(0), tap(1), tap(2)]
    step = run("preview", cwd=cwd)
    assert step["confirmation"]["screen"] == "receive_gift" and step["projected"]["count"] == 8
    assert step["projected"]["received_items"] == {"gold_xp": 5, "silver_xp": 3}
    # The reply to the receive tap is lost. Only the result may be checked afterwards.
    run("gift-lost", step["approve_once"], ok=False, cwd=cwd)
    assert touches(cwd) == [tap(0), tap(1), tap(2), receive]
    show(cwd, reordered_all)
    run("preview", ok=False, cwd=cwd, error="結果未確認")
    run("gift-run", step["approve_once"], ok=False, cwd=cwd, error="結果確認のみ")
    show(cwd, reordered_result)
    settled = run("gift-run", check=True, cwd=cwd)
    assert settled["confirmed"] and not settled["sent"] and settled["usage"]["count"] == 8
    assert settled["usage"]["received_items"] == {"gold_xp": 5, "silver_xp": 3}
    # After the confirmation, neither the stale list nor a repeat of the old
    # approval sends the receipt again.
    for frame in [reordered_all, ordered]:
        show(cwd, frame)
        run("gift-run", step["approve_once"], ok=False, cwd=cwd)
    assert touches(cwd) == [tap(0), tap(1), tap(2), receive]
    assert run("ledger", cwd=cwd)["usage"]["count"] == 8
    # Gold has one left, below its min_stack of 2: only silver is planned.
    show(cwd, gold_spent)
    step = run("preview", cwd=cwd)
    assert step["confirmation"]["gift"] == plain(r20)[0]
    assert step["gift_review"]["excluded"] == [excluded(r19, "品目別の累積上限")]
    assert step["gift_review"]["limits"] == limits((5, 0), (3, 2))

    # The checked rows change order: the pick stays unconfirmed until the
    # original order returns, and nothing else is tapped meanwhile.
    cwd = workspace("gift-shift", {ordered: ordered_one, ordered_one: swapped_checked})
    show(cwd, ordered)
    offer = run("preview", limit=3, cwd=cwd)
    run("gift-run", offer["approve_batch"], limit=3, ok=False, cwd=cwd, error="結果未確認")
    assert touches(cwd) == [tap(0), tap(1)]
    # The swapped list cannot prove the reserved order, so the pick stays open.
    run("gift-run", check=True, ok=False, cwd=cwd)
    show(cwd, ordered_two)
    settled = run("gift-run", check=True, cwd=cwd)
    assert settled["confirmed"] and not settled["sent"]
    assert settled["usage"]["previous_gifts"] == plain(r4) and settled["usage"]["selected_gift"] == plain(r5)[0]
    step = run("preview", cwd=cwd)
    assert step["confirmation"]["previous_gifts"] == plain(r4, r5) and step["confirmation"]["gift"] == plain(r6)[0]
    assert touches(cwd) == [tap(0), tap(1)]

    # Silver reaches its own limit first, then gold. Slots that cannot hold
    # any item's smallest stack, or exhausted limits, stop without scrolling.
    cwd = workspace("gift-limits", {first_pair: first_pair_one, first_pair_one: first_pair_two,
                                    first_pair_two: first_pair_result,
                                    silver_spent: silver_spent_one, silver_spent_one: silver_spent_result})
    show(cwd, first_pair)
    offer = run("preview", limit=3, cwd=cwd)
    done = run("gift-run", offer["approve_batch"], limit=3, cwd=cwd)
    assert done["completed"] == 3 and done["usage"]["received_items"] == {"gold_xp": 4, "silver_xp": 5}
    show(cwd, one_slot)
    for part in ["受け取れる残りの上限または空き枠がありません", "silver_xp 5/5", "空き枠 1"]:
        run("preview", ok=False, cwd=cwd, error=part)
    show(cwd, silver_spent)
    offer = run("preview", limit=3, cwd=cwd)
    assert offer["confirmation"]["gift_plan"] == plain(r11)
    # After r11, r12 is over the shared total first (11 + 3 > 12).
    assert offer["gift_review"]["excluded"] == [excluded(r10, "品目別の累積上限"), excluded(r12, "数量または累積上限")]
    assert offer["gift_review"]["limits"] == limits((4, 2), (5, 0))
    assert offer["gift_review"]["total"] == dict(received=9, planned=2, max_total=12)
    done = run("gift-run", offer["approve_batch"], limit=3, cwd=cwd)
    assert done["usage"]["count"] == 11 and done["usage"]["received_items"] == {"gold_xp": 6, "silver_xp": 5}
    show(cwd, both_spent)
    for part in ["gold_xp 6/6", "silver_xp 5/5", "合計 11/12", "空き枠 9"]:
        run("preview", ok=False, cwd=cwd, error=part)
    assert touches(cwd) == [tap(0), tap(1), receive, tap(1), receive]

    # Both items need two or more and one slot is free, with more rows below.
    # Reading, mode detection and a transfer's arrival still see scroll_gifts;
    # only the scroll action is refused, with the counts.
    pairs = dict(policy, items=[dict(item="gold_xp", min_stack=2, max_stack=4, max_total=6),
                                dict(item="silver_xp", min_stack=2, max_stack=5, max_total=5)])
    cwd = workspace("gift-detect", {}, pairs)
    show(cwd, one_slot)
    if os.environ.get("FGO_TEST_MODE_CLI"):
        detected = subprocess.run([os.environ["FGO_TEST_MODE_CLI"], one_slot, "--panel", "task.yaml"],
                                  cwd=cwd, capture_output=True, text=True, timeout=15)
        assert detected.returncode == 0, detected.stderr
        assert json.loads(detected.stdout)["mode"] == "gifts", detected.stdout
    run("preview", ok=False, cwd=cwd, error="受け取れる残りの上限または空き枠がありません")
    transfer = dict(mode="lottery", event="winter", first_box=1, max_boxes=1, max_draws=10, max_currency=20,
                    on_full={key: value for key, value in pairs.items() if key != "mode"})
    cwd = workspace("gift-transfer", {full_box: one_slot}, transfer,
                    panel("lottery_full", full_box, dict(event="winter", box_number=1, gift_slots=0, full=True)))
    show(cwd, full_box)
    # As before #36, the arrival check reviews the next move on the landing
    # page. The page is read (no reading error); the scroll is refused, so
    # the move stays open for --check-result or --close-pending.
    run("gift-run", run("preview", cwd=cwd)["approve_once"], ok=False, cwd=cwd,
        error="受け取れる残りの上限または空き枠がありません（gold_xp 0/6、silver_xp 0/5、合計 0/12、空き枠 1）")
    run("gift-run", check=True, ok=False, cwd=cwd, error="受け取れる残りの上限または空き枠がありません")
    assert touches(cwd) == [{"x": 230, "y": 132.5}]

    # Too few slots for the next row, and a row whose item is not registered.
    cwd = workspace("gift-room", {})
    show(cwd, tight)
    step = run("preview", cwd=cwd)
    assert step["gift_review"] == dict(
        free_slots=3, planned=plain(r15), planned_total=2, remaining_slots=1,
        excluded=[excluded(r16, "受取の空き枠が不足しています")], unregistered=1,
        limits=limits((0, 0), (0, 2)), total=dict(received=0, planned=2, max_total=12)), step["gift_review"]

    # Nothing on the first page fits: only the scroll is approved. The rows
    # revealed below need their own approval.
    cwd = workspace("gift-scroll", {upper: lower, lower: lower_one, lower_one: lower_two, lower_two: lower_result})
    show(cwd, upper)
    offer = run("preview", limit=3, cwd=cwd)
    assert offer["confirmation"]["screen"] == "scroll_gifts" and offer["projected"]["scrolls"] == 1
    assert offer["gift_review"]["planned"] == [] and [row["reason"] for row in offer["gift_review"]["excluded"]] == [
        "受取対象が一致しません", "1行の受取個数が範囲外です", "1行の受取個数が範囲外です"]
    done = run("gift-run", offer["approve_batch"], limit=3, cwd=cwd)
    gesture = dict(from_x=300, from_y=154, to_x=300, to_y=58, duration_ms=470, expect_change=True)
    assert done["completed"] == 1 and done["usage"]["count"] == 0 and done["usage"]["scrolls"] == 1, done
    assert touches(cwd) == [gesture], touches(cwd)
    offer = run("preview", limit=3, cwd=cwd)
    assert offer["confirmation"]["gift_plan"] == plain(r24, r25)
    done = run("gift-run", offer["approve_batch"], limit=3, cwd=cwd)
    assert done["completed"] == 3 and done["usage"]["received_items"] == {"gold_xp": 2, "silver_xp": 1}
    assert touches(cwd) == [gesture, tap(1), tap(2), receive]
    print("Mixed ember lists received only approved in-range rows and stopped on reorder, limits and lost replies")


def verify_ce_page_replay(cwd, profile, steps, legacy_digest):
    review = os.environ["FGO_TEST_REVIEW_CLI"]
    fixture = cwd / "ce-page-replay.yaml"

    def replay(database, *, return_image="ce-page-1-picked", error=None):
        observations = [
            dict(receipt=receipt, before=before, recheck=before,
                 result=return_image if receipt == "return" else result)
            for receipt, before, result in steps
        ]
        fixture.write_text(profile + "observations: " + json.dumps(observations) + "\n")
        out = subprocess.run([review, fixture, "--frames", "--journal", database],
                             cwd=cwd, capture_output=True, text=True, timeout=15)
        if error is None:
            assert out.returncode == 0, out.stderr
            assert "消費 0" in out.stdout, out.stdout
            with sqlite3.connect(cwd / database) as db:
                usage, = db.execute("SELECT usage FROM action_policy").fetchone()
                inventory = json.loads(usage)["material_inventory"]
                assert inventory["page"] == 1 and inventory["returning"]
                assert db.execute("SELECT COUNT(*) FROM action_receipts WHERE confirmed").fetchone() == (5,)
        else:
            assert out.returncode != 0 and error in out.stderr, (out.stdout, out.stderr)

    replay("return.sqlite3")
    replay("return.sqlite3")
    conflict = "結果画像と記録IDが競合"
    replay("return.sqlite3", return_image="ce-page-revisited", error=conflict)
    replay("wrong-arrival.sqlite3", return_image="ce-page-wrong-confirm", error="結果未確認")
    with sqlite3.connect(cwd / "wrong-arrival.sqlite3") as db:
        assert db.execute("SELECT confirmed FROM action_receipts WHERE receipt = 'return'").fetchone() == (0,)
    live = cwd / ".local" / "actions" / (cwd.name + ".sqlite3")
    rejected = subprocess.run([review, fixture, "--frames", "--journal", live],
                              cwd=cwd, capture_output=True, text=True, timeout=15)
    assert rejected.returncode != 0 and "実機の台帳は照合用に使用できません" in rejected.stderr

    replay("legacy-return.sqlite3", return_image="ce-page-revisited")
    # Before reverse proofs included the transition, a unique arrival used
    # the raw normalized-frame digest even when returning to an earlier page.
    with sqlite3.connect(cwd / "legacy-return.sqlite3") as db:
        assert db.execute(
            "UPDATE action_proofs SET digest = ? WHERE receipt = 'return'", (legacy_digest,),
        ).rowcount == 1
    replay("legacy-return.sqlite3", return_image="ce-page-revisited")
    replay("legacy-return.sqlite3", error=conflict)
    with sqlite3.connect(cwd / "legacy-return.sqlite3") as db:
        assert db.execute("SELECT digest FROM action_proofs WHERE receipt = 'return'").fetchone() == (legacy_digest,)


def exercise_material_inventory(root, run, *, ce_base=False, pages_only=False, ce_repeat=False, ce_pages=False):
    rng = random.Random(91)
    base_pixels = rng.randbytes(320 * 180)
    total = [122, 40, 20, 20]
    buttons = [[260, 73, 20, 20], [260, 153, 20, 20]]
    done = [268, 5, 42, 25]

    def patch(rect):
        return (rect, rng.randbytes(rect[2] * rect[3]))

    first, second = map(patch, buttons)
    one, two = patch(total), patch(total)
    enabled = patch(done)
    level_rect, qp_rect = [210, 42, 20, 16], [242, 42, 20, 16]
    forecasts = [[patch(level_rect), patch(qp_rect)] for _ in range(3)]

    def frame(name, *draws):
        image = bytearray(base_pixels)
        for (x, y, w, h), data in draws:
            for line in range(h):
                offset = (y + line) * 320 + x
                image[offset:offset + w] = data[line * w:(line + 1) * w]
        def chunk(tag, data):
            return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))
        rows = b"".join(b"\0" + image[y * 320:(y + 1) * 320] for y in range(180))
        (root / name).write_bytes(b"\x89PNG\r\n\x1a\n"
                                 + chunk(b"IHDR", struct.pack(">IIBBBBB", 320, 180, 8, 0, 0, 0, 0))
                                 + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
        return hashlib.sha256(struct.pack(">II", 320, 180) + image).digest()

    frame("inventory-empty", *forecasts[0])
    frame("inventory-one", first, one, enabled, *forecasts[1])
    frame("inventory-two", first, second, two, enabled, *forecasts[2])
    frame("inventory-wrong", second, one, enabled)
    frame("inventory-count", first, two, enabled)
    wrong_copies = {"slot_id": "different-copy", "level": 3, "rarity": 1}
    copy_regions = [[176, 148, 20, 20], [204, 148, 20, 20], [232, 148, 20, 20]]
    if ce_base:
        # Only the selected row’s copy evidence differs between the confirmation frames.
        frame("inventory-base-ready", patch([0, 0, 40, 32]))
        marker = patch([0, 0, 40, 32])
        frame("ce-confirm", marker)
        for name, rect in zip(wrong_copies, copy_regions):
            frame(f"ce-wrong-{name}", marker, patch(rect))

    target = dict(kind="craft_essence" if ce_base else "servant", id="base")
    current = 1 if ce_base else 8
    material = dict(item="ember", quantity=1, stock=3, protected=False, equipped=False)
    other = dict(material, item="base" if ce_base else "fou")
    duplicate_slot = "duplicate-row" if ce_base else "second"
    selections = {"first": material, duplicate_slot: other}
    policy = dict(mode="enhance", target=target, goal=9, max_qp=100, pick_materials=True,
                  max_pick_materials=2, materials={material["item"]: 1, other["item"]: 1})
    common = dict(target=target, current=current, level_cap=10, selected_total=0)
    if ce_base:
        policy["ce_bomb"] = dict(rarity=2, max_bases=1, select_base=True)
        common["base_slot"] = "base-row"
    header = panel("material_list", "inventory-empty", common)
    start = header.index("selected_total:")
    choices = [dict(image=f"inventory-{name}", rect=total, value=index)
               for index, name in enumerate(["empty", "one", "two"])]
    header = header[:start] + "selected_total: !choices " + json.dumps(choices) + "}\n"
    if ce_base:
        base = dict(image="inventory-empty", rect=[150, 40, 20, 20], value="base-row")
        header = header.rstrip()[:-1] + ", base_slot: !choices " + json.dumps([base]) + "}\n"
    header += f"      selection_done: {{image: inventory-two, rect: {done}}}\n"
    header += "      candidates:\n"
    for ((slot, candidate), y, button) in zip(selections.items(), [70, 150], buttons):
        if ce_base:
            candidate = dict(candidate, slot_id=slot, level=1, rarity=2)
        marks = [f"{key}: !choices " + json.dumps([dict(image="inventory-empty", value=value,
                                                         rect=[12 + index * 28, y + 3, 20, 20])])
                 for index, (key, value) in enumerate(candidate.items())]
        header += (f"        - slot: [5,{y},300,26]\n          id: {slot}\n"
                   f"          button: {{image: inventory-empty, rect: {button}}}\n"
                   f"          selected_button: {{image: inventory-two, rect: {button}}}\n"
                   "          fields: {" + ", ".join(marks) + "}\n")
    confirmation = dict(target=target, current=current, after=9, level_cap=10,
                        qp=100, cost=90, selected_total=2)
    if ce_base:
        confirmation["ce_bomb"] = dict(base_slot="base-row", base_rarity=2, duplicate_id="base",
                                       duplicate_level=1, duplicate_rarity=2)
    confirm = panel("enhance", "other", confirmation)
    selected = []
    first_slot_y = 94 if ce_base else 70
    for (slot, candidate), y in zip(selections.items(), [first_slot_y, 148]):
        marks = [f"{key}: !choices " + json.dumps([dict(image="other", rect=[12 + index * 32, y, 20, 20], value=value)])
                 for index, (key, value) in enumerate(candidate.items())]
        if ce_base:
            copy = []
            for (name, value), (x, _, width, height) in zip(
                    dict(slot_id=slot, level=1, rarity=2).items(), copy_regions):
                rect = [x, y, width, height]
                options = [dict(image="other", rect=rect, value=value)]
                if slot == duplicate_slot:
                    options.append(dict(image=f"ce-wrong-{name}", rect=rect, value=wrong_copies[name]))
                copy.append(f"{name}: !choices " + json.dumps(options))
            marks.append("copy: !group {" + ", ".join(copy) + "}")
        selected.append("{" + ", ".join(marks) + "}")
    confirm = confirm.rstrip()[:-1] + ", selected: !rows [" + ", ".join(selected) + "]}\n"
    width = 260 if ce_base else 210
    confirm += f"      material_slots: [[5,{first_slot_y},{width},24],[5,148,{width},24]]\n"
    outcome = dict(target=target, level=9, qp=10)
    if ce_base:
        outcome.update(base_slot="base-row", base_rarity=2)
    result = panel("enhance_result", "success", outcome)
    base_panels = ""
    if ce_base:
        base_panels = panel("ce_base_list", "before", dict(empty=True)) + "      candidates:\n"
        for slot, y in [("base-row", 70), (duplicate_slot, 150)]:
            face = dict(item="base", level=1, rarity=2, protected=False, equipped=False, slot_id=slot)
            marks = [f"{key}: !choices " + json.dumps([dict(image="before", value=value,
                                                             rect=[12 + index * 40, y + 3, 20, 20])])
                     for index, (key, value) in enumerate(face.items())]
            base_panels += (f"        - slot: [5,{y},300,26]\n          id: {slot}\n"
                            f"          button: {{image: before, rect: [260,{y + 3},20,20]}}\n"
                            "          fields: {" + ", ".join(marks) + "}\n")
        for image, slot in [("inventory-base-ready", "base-row"), ("last", "wrong-row")]:
            base_panels += panel("open_ce_materials", image, dict(base_slot=slot, target=target,
                                                                 level=1, rarity=2, selected_total=0))

    def workspace(name):
        cwd = root / name
        local = cwd / ".local"
        local.mkdir(parents=True)
        (local / "upstream").symlink_to(root / ".local/upstream", target_is_directory=True)
        (local / "window-id").symlink_to(root / ".local/window-id")
        for image in ["inventory-empty", "inventory-one", "inventory-two", "inventory-wrong", "inventory-count",
                      "other", "success", "upstream.lock.json"]:
            source = "ce-confirm" if ce_base and image == "other" else image
            (cwd / image).symlink_to(root / source)
        if ce_base:
            for image in ["before", "last", "inventory-base-ready", *(f"ce-wrong-{name}" for name in wrong_copies)]:
                (cwd / image).symlink_to(root / image)
        (cwd / "screen").write_text("before" if ce_base else "inventory-empty")
        (cwd / "touches").touch()
        (cwd / "task.yaml").write_text(f"job: {name}\npolicy: {json.dumps(policy)}\n"
                                      "profile:\n  size: [320,180]\n  panels:\n" + base_panels + header + confirm + result)
        return cwd

    def touches(cwd):
        return [json.loads(line) for line in (cwd / "touches").read_text().splitlines()]

    first_click = {"x": 270, "y": 83}
    second_click = {"x": 270, "y": 163}
    finish_click = {"x": 289, "y": 17.5}
    enhance_click = {"x": 230, "y": 132.5}
    if ce_pages:
        move = patch([270, 44, 34, 20])
        titles = [patch([0, 0, 40, 32]) for _ in range(2)]
        _, rows = header.split("      candidates:\n", 1)
        row_first, row_duplicate = rows.split("        - slot: [5,150", 1)
        row_duplicate = "        - slot: [5,150" + row_duplicate
        empty = "ce-page-1-empty"
        frame("ce-page-wrong-confirm", patch([0, 0, 40, 32]))
        wrong_confirm = panel("enhance", "ce-page-wrong-confirm", dict(confirmation, selected_total=1))
        wrong_confirm = (wrong_confirm.rstrip()[:-1] + ", selected: !rows ["
                         + selected[1].replace('"image": "other"', '"image": "ce-page-wrong-confirm"')
                         + "]}\n")
        wrong_confirm += f"      material_slots: [[5,148,{width},24]]\n"

        for reverse in (False, True):
            layout = [row_first, row_duplicate] if reverse else [row_duplicate, row_first]
            for number, title in enumerate(titles, 1):
                frame(f"ce-page-{number}-empty", title, move)
                frame(f"ce-page-{number}-held", title, move, one, enabled)
                frame(f"ce-page-{number}-picked", title, move, second, one, enabled)
                frame(f"ce-page-{number}-both", title, move, first, two, enabled)
            frame("ce-page-other-base", titles[0], move, one, enabled, patch([150, 40, 20, 20]))
            frame("ce-page-protected", titles[0], move, one, enabled, patch([96, 73, 20, 20]))
            frame("ce-page-protected-two", titles[1], move, one, enabled, patch([96, 73, 20, 20]))
            old_digest = frame("ce-page-revisited", titles[0], move, second, one, enabled,
                               ([319, 179, 1, 1], bytes([base_pixels[-1] ^ 255])))

            def page(number, row):
                name = f"ce-page-{number}-empty"
                record = panel("material_list", name, common)
                base_marks = [dict(image="inventory-empty", rect=[150, 40, 20, 20], value="base-row")]
                if reverse and number == 1:
                    base_marks.append(dict(image="ce-page-other-base", rect=[150, 40, 20, 20], value="wrong-row"))
                record = record[:record.index("selected_total:")] + "selected_total: !choices " + json.dumps(choices)
                record += ", base_slot: !choices " + json.dumps(base_marks) + "}\n"
                button_key = "next_button" if number == 1 else "previous_button"
                record += f"      material_page: {{number: {number}, {button_key}: {{image: {name}, rect: {move[0]}}}}}\n"
                record += f"      selection_done: {{image: inventory-two, rect: {done}}}\n"
                if number == (1 if reverse else 2):
                    old = '"value": false, "rect": [96, 73, 20, 20]}]'
                    protected = "ce-page-protected" if reverse else "ce-page-protected-two"
                    added = old[:-1] + f', {{"image": "{protected}", "rect": [96, 73, 20, 20], "value": true}}]'
                    assert old in row
                    row = row.replace(old, added)
                return record + "      candidates:\n" + row

            name = "ce-pages-back" if reverse else "ce-pages-forward"
            cwd = workspace(name)
            for image in root.glob("ce-page-*"):
                (cwd / image.name).symlink_to(image)
            task = cwd / "task.yaml"
            task.write_text(f"job: {name}\npolicy: {json.dumps(policy)}\n"
                            "profile:\n  size: [320,180]\n  panels:\n"
                            + base_panels + page(1, layout[0]) + page(2, layout[1]) + confirm + wrong_confirm + result)
            screen = cwd / "screen"

            def send(destination, tag, *, lost=False):
                (cwd / "next-screen").write_text(destination)
                offer = run("preview", cwd=cwd)
                assert offer["confirmation"]["screen"] == tag, offer
                response = run("lost-pick" if lost else "normal", offer["approve_once"], ok=not lost, cwd=cwd)
                return offer, response

            send("inventory-base-ready", "select_ce_base")
            _, opened = send(empty, "open_ce_materials")
            assert opened["usage"]["ce_base"]["materials_open"]
            if not reverse:
                if "FGO_TEST_REVIEW_CLI" in os.environ:
                    steps = [
                        ("base", "before", "inventory-base-ready"),
                        ("open", "inventory-base-ready", "ce-page-1-empty"),
                        ("pick", "ce-page-1-empty", "ce-page-1-picked"),
                        ("advance", "ce-page-1-picked", "ce-page-protected-two"),
                        ("return", "ce-page-protected-two", "ce-page-1-picked"),
                    ]
                    verify_ce_page_replay(cwd, task.read_text().split("\n", 1)[1], steps, old_digest)
                send("ce-page-1-picked", "select_material")
                arrival, moved = send("ce-page-2-held", "advance_material_page")
                assert moved["usage"] == arrival["projected"]
                assert moved["usage"]["material_inventory"]["selected"].keys() == {duplicate_slot}
                send("ce-page-2-both", "select_material")
            else:
                send("ce-page-2-empty", "advance_material_page")
                send("ce-page-2-picked", "select_material")
                lost, _ = send("ce-page-other-base", "advance_material_page", lost=True)
                assert lost["confirmation"]["next_page"] == 1
                expected = lost["projected"]["material_inventory"]
                assert expected["returning"] and expected["selected"].keys() == {duplicate_slot}
                run("normal", lost["approve_once"], ok=False, cwd=cwd, error="結果確認のみ可能")
                run("preview", check=True, ok=False, cwd=cwd, error="素材一覧のページまたは選択記録")
                screen.write_text("ce-page-1-held")
                recovered = run("preview", check=True, cwd=cwd)
                assert recovered["usage"]["material_inventory"] == expected and not recovered["sent"]
                before = touches(cwd)
                screen.write_text("ce-page-protected")
                protected = run("preview", cwd=cwd)["confirmation"]
                assert protected["screen"] == "review_materials"
                assert protected["selection"]["selected"].keys() == {duplicate_slot}
                assert touches(cwd) == before
                screen.write_text("ce-page-1-held")
                send("ce-page-1-both", "select_material")

            _, staged = send("other", "review_materials")
            assert staged["usage"]["spent"] == 0 and staged["usage"]["materials"] == {}
            assert set(staged["usage"]["material_inventory"]["selected"]) == {"first", duplicate_slot}
            screen.write_text("ce-wrong-slot_id")
            prior = touches(cwd)
            run("preview", ok=False, cwd=cwd)
            assert touches(cwd) == prior
            screen.write_text("other")
            _, enhanced = send("success", "enhance")
            assert enhanced["usage"]["spent"] == 90 and enhanced["usage"]["count"] == 1
            assert enhanced["usage"]["materials"] == {"base": 1, "ember": 1}
            assert touches(cwd)[-3:] == [first_click, finish_click, enhance_click]
        print("CE pages retain the bound same-name copy and reject changed, protected, and wrong-base readings")
        return
    if ce_repeat:
        replacement = {
            "before": "second-list", "inventory-base-ready": "second-ready", "inventory-empty": "second-empty",
            "inventory-one": "second-one", "inventory-two": "second-two", "other": "second-confirm",
            "success": "second-result",
        }
        new_material_title = patch([0, 0, 40, 32])
        for name, marks in {
            "second-list": [patch([0, 0, 40, 32])],
            "second-ready": [patch([0, 0, 40, 32])],
            "second-empty": [new_material_title, *forecasts[0]],
            "second-one": [new_material_title, first, one, enabled, *forecasts[1]],
            "second-two": [new_material_title, first, second, two, enabled, *forecasts[2]],
            "second-confirm": [patch([0, 0, 40, 32])],
            "second-result": [patch([0, 0, 40, 32])],
        }.items():
            frame(name, *marks)
        primary = (base_panels + header + confirm.replace('"value": 100', '"value": 200')
                   + result.replace('"value": 10', '"value": 110').replace("advance: false", "advance: true"))
        second_profiles = base_panels[:base_panels.rindex("    - screen: open_ce_materials")]
        second_profiles += (header + confirm.replace('"value": 100', '"value": 110')
                            + result.replace('"value": 10', '"value": 20'))
        pattern = r"\b(?:" + "|".join(replacement) + r")\b"
        second_profiles = re.sub(pattern, lambda match: replacement[match[0]], second_profiles)
        second_profiles = (second_profiles.replace('"base"', '"alternate"')
                            .replace("base-row", "alternate-base-row")
                            .replace("duplicate-row", "alternate-duplicate-row"))
        repeat_policy = dict(policy, max_qp=200, materials={"base": 1, "alternate": 1, "ember": 2},
                             ce_bomb=dict(policy["ce_bomb"], base_ids=["base", "alternate"], max_bases=2))
        for case in ["ce-repeat", "ce-repeat-wrong-return", "ce-repeat-lost"]:
            cwd = workspace(case)
            for name in replacement.values():
                (cwd / name).symlink_to(root / name)
            task = cwd / "task.yaml"
            def configure(plan):
                task.write_text(f"job: {case}\npolicy: {json.dumps(plan)}\n"
                                "profile:\n  size: [320,180]\n  panels:\n" + primary + second_profiles)
            if case == "ce-repeat":
                for ids in [[], ["alternate", "base"], ["base", "base"], ["base", "other"]]:
                    configure(dict(repeat_policy, ce_bomb=dict(repeat_policy["ce_bomb"], base_ids=ids)))
                    run("preview", cwd=cwd, validate=True, ok=False, error="許可一覧")
                assert touches(cwd) == []
            configure(repeat_policy)
            if case == "ce-repeat" and os.environ.get("FGO_TEST_MODE_CLI"):
                def suggest(name):
                    return subprocess.run([os.environ["FGO_TEST_MODE_CLI"], name, "--panel", "task.yaml"],
                                          cwd=cwd, capture_output=True, text=True, timeout=15)
                for name in ["second-list", "second-ready", "second-confirm", "second-result"]:
                    match = suggest(name)
                    assert match.returncode == 0, (name, match.stderr)
                    assert json.loads(match.stdout)["mode"] == "craft_essence_enhance"
                # The material screen identifies a mode, never a choice of copy or a spend.
                for name in ["second-empty", "second-one", "second-two"]:
                    match = suggest(name)
                    assert match.returncode == 0, (name, match.stderr)
                    assert json.loads(match.stdout)["screen"] == "material_list"
                configure(dict(repeat_policy, ce_bomb=dict(repeat_policy["ce_bomb"], base_ids=["base"])))
                for name in ["second-list", "second-ready", "second-empty", "second-confirm", "second-result"]:
                    mismatch = suggest(name)
                    assert mismatch.returncode != 0 and not mismatch.stdout, (name, mismatch.stdout)
                configure(repeat_policy)
                assert touches(cwd) == []
                assert not (cwd / ".local/actions").exists()
            offer = run("preview", cwd=cwd, limit=12)
            assert offer["confirmation"]["base"]["item"] == "base"
            if case == "ce-repeat-lost":
                run(case, offer["approve_batch"], cwd=cwd, limit=12, ok=False)
                assert len(touches(cwd)) == 8
                recovered = run("preview", cwd=cwd, check=True)
                assert recovered["confirmed"] and not recovered["sent"]
                assert recovered["usage"]["count"] == 1 and recovered["usage"]["spent"] == 90
                assert recovered["usage"]["ce_base"]["base"]["item"] == "alternate"
                assert len(touches(cwd)) == 8
                (cwd / "screen").write_text("before")
                run("preview", cwd=cwd, ok=False)
            else:
                response = run(case, offer["approve_batch"], cwd=cwd, limit=12)
                repeated = case == "ce-repeat"
                assert response["completed"] == (12 if repeated else 6)
                assert bool(response.get("ce_base_list_unverified")) != repeated
                used = response["usage"]
                assert used["count"] == (2 if repeated else 1) and used["spent"] == (180 if repeated else 90)
                assert set(used["used_ce_slots"]) == ({"base-row", "duplicate-row", "alternate-base-row", "alternate-duplicate-row"}
                                                       if repeated else {"base-row", "duplicate-row"})
                assert len(touches(cwd)) == (13 if repeated else 7)
        return
    if ce_base:
        cwd = workspace("ce-base-lost")
        task_file = cwd / "task.yaml"
        original = task_file.read_text()
        second = '"value": 2, "rect": [92, 153, 20, 20]'
        assert second in original
        task_file.write_text(original.replace(second, second.replace('"value": 2', '"value": 1')))
        run("preview", ok=False, cwd=cwd)
        assert not touches(cwd)
        task_file.write_text(original)
        approval = run("preview", cwd=cwd)
        base = dict(slot="base-row", duplicate_slot=duplicate_slot, item="base", level=1, rarity=2)
        assert approval["confirmation"] == dict(screen="select_ce_base", base=base)
        stale = approval["approve_once"]
        assert approval["projected"]["ce_base"] == dict(base=base, materials_open=False)
        run("inventory-base-lost", stale, ok=False, cwd=cwd)
        assert touches(cwd) == [first_click]
        (cwd / "screen").write_text("last")
        run("normal", check=True, ok=False, cwd=cwd)
        (cwd / "screen").write_text("inventory-base-ready")
        recovered = run("normal", check=True, cwd=cwd)
        assert recovered["confirmed"] and not recovered["sent"] and recovered["usage"]["ce_base"]["base"] == base
        run("inventory-normal", stale, ok=False, cwd=cwd)
        assert touches(cwd) == [first_click]
        approval = run("preview", limit=4, cwd=cwd)
        assert approval["confirmation"]["screen"] == "open_ce_materials"
        staged = run("inventory-normal", approval["approve_batch"], limit=4, cwd=cwd)
        assert staged["completed"] == 4 and staged["usage"]["spent"] == 0
        previous_touches = touches(cwd)
        approval = run("preview", cwd=cwd)
        duplicate = approval["confirmation"]["selected"][1]
        assert duplicate["copy"] == dict(slot_id=duplicate_slot, level=1, rarity=2)
        for name in wrong_copies:
            (cwd / "screen").write_text(f"ce-wrong-{name}")
            run("preview", ok=False, cwd=cwd)
            run("inventory-normal", approval["approve_once"], ok=False, cwd=cwd)
            assert touches(cwd) == previous_touches
            assert run("normal", check=True, cwd=cwd)["usage"]["spent"] == 0
        (cwd / "screen").write_text("other")
        done = run("inventory-normal", approval["approve_once"], cwd=cwd)
        assert done["completed"] == 1 and done["usage"]["count"] == 1 and done["usage"]["spent"] == 90
        assert done["usage"]["materials"] == {"base": 1, "ember": 1} and "ce_base" not in done["usage"]
        assert touches(cwd) == [first_click, enhance_click, first_click, second_click, finish_click, enhance_click]
        # Recreate a pre-fix pending receipt in this isolated fixture, without altering its debit.
        path = cwd / ".local/actions/ce-base-lost.sqlite3"
        with sqlite3.connect(path) as db:
            receipt, screen = db.execute(
                "SELECT receipt, screen FROM action_receipts ORDER BY rowid DESC LIMIT 1"
            ).fetchone()
            legacy = json.loads(screen)
            for material in legacy["selected"]:
                material.pop("copy")
            db.execute("UPDATE action_receipts SET screen=?, confirmed=0 WHERE receipt=?",
                       (json.dumps(legacy), receipt))
            db.execute("DELETE FROM action_proofs WHERE receipt=?", (receipt,))
        before = path.read_bytes()
        run("normal", check=True, ok=False, cwd=cwd, error="予約した同名素材の実物を照合できません")
        assert path.read_bytes() == before
        assert touches(cwd) == previous_touches + [enhance_click]
        print("CE base, bound copy details and legacy pending receipt guard verified without sending stale input")
        return

    title_one, title_two = patch([0, 0, 40, 32]), patch([0, 0, 40, 32])
    nav = patch([270, 44, 34, 20])
    frame("page-one-empty", title_one, nav)
    frame("page-one-selected", title_one, nav, first, one, enabled)
    frame("page-two-empty", title_two)
    frame("page-two-one", title_two, one, enabled)
    frame("page-two-two", title_two, second, two, enabled)
    _, rows = header.split("      candidates:\n", 1)
    row_one, row_two = rows.split("        - slot: [5,150", 1)
    row_two = "        - slot: [5,150" + row_two

    def page(number, name, row):
        record = panel("material_list", name, common)
        record = record[:record.index("selected_total:")] + "selected_total: !choices " + json.dumps(choices) + "}\n"
        record += f"      material_page: {{number: {number}"
        if number == 1:
            record += f", next_button: {{image: page-one-empty, rect: {nav[0]}}}"
        return (record + "}\n" + f"      selection_done: {{image: inventory-two, rect: {done}}}\n"
                + "      candidates:\n" + row)

    def paged_workspace(name, *, plan=policy):
        cwd = workspace(name)
        for path in root.glob("page-*"):
            (cwd / path.name).symlink_to(path)
        (cwd / "task.yaml").write_text(
            f"job: {name}\npolicy: {json.dumps(plan)}\nprofile:\n  size: [320,180]\n  panels:\n"
            + page(1, "page-one-empty", row_one) + page(2, "page-two-empty", row_two) + confirm + result)
        (cwd / "screen").write_text("page-one-empty")
        return cwd

    for internal_tag in ("advance_material_page", "material_page_arrived"):
        raw = paged_workspace(f"raw-{internal_tag}")
        path = raw / "task.yaml"
        prefix = path.read_text().split("  panels:\n", 1)[0] + "  panels:\n"
        selection = dict(page=1, target=target, current=current, level_cap=10, selected={})
        fields = dict(selection=selection, next_page=2) if internal_tag == "advance_material_page" else dict(selection=selection)
        path.write_text(prefix + panel(internal_tag, "page-one-empty", fields) + confirm + result)
        run("preview", ok=False, cwd=raw, error="素材選択は material_list", validate=True)
        run("preview", ok=False, cwd=raw, error="素材選択は material_list")
        assert not touches(raw)

    aliased = paged_workspace("paged-aliased-total")
    path = aliased / "task.yaml"
    independent = path.read_text()
    aliased_choices = [dict(choice, rect=[94, 40, 20, 20]) for choice in choices]
    path.write_text(independent.replace(json.dumps(choices), json.dumps(aliased_choices)))
    run("preview", ok=False, cwd=aliased, error="一覧全体の選択数", validate=True)
    assert not touches(aliased)

    old, new = ('"rect": [206, 40, 20, 20], "value": 2', '"rect": [178, 40, 20, 20], "value": 2')
    assert old in confirm
    path.write_text(independent.replace(confirm, confirm.replace(old, new)))
    run("preview", ok=False, cwd=aliased, error="素材の選択総数", validate=True)
    assert not touches(aliased)

    cwd = paged_workspace("paged-material")
    screen = cwd / "screen"
    (cwd / "last").symlink_to(root / "last")
    screen.write_text("page-two-empty")
    run("preview", ok=False, cwd=cwd)
    screen.write_text("page-one-empty")
    path = cwd / "task.yaml"
    original = path.read_text()
    path.write_text(original.replace("id: second\n", "id: first\n"))
    run("preview", ok=False, error="ページ間で重複", cwd=cwd)
    wrong_review = (confirm.replace("image: other", "image: last")
                    .replace('"image": "other"', '"image": "last"')
                    .replace('"value": "ember"', '"value": "unrelated"'))
    path.write_text(original + wrong_review)
    approval = run("preview", limit=4, cwd=cwd)
    picked = run("pages", approval["approve_batch"], limit=4, cwd=cwd)
    assert picked["completed"] == 1 and picked["usage"]["material_inventory"]["selected"] == {"first": material}
    assert touches(cwd) == [first_click]
    approval = run("preview", cwd=cwd)
    assert approval["confirmation"]["screen"] == "advance_material_page"
    assert approval["confirmation"]["next_page"] == 2
    assert approval["projected"]["material_inventory"]["page"] == 2
    run("pages-lost", approval["approve_once"], ok=False, cwd=cwd)
    run("normal", approval["approve_once"], ok=False, error="結果確認のみ可能", cwd=cwd)
    run("normal", check=True, ok=False, cwd=cwd)
    screen.write_text("page-one-selected")
    run("normal", check=True, ok=False, cwd=cwd)
    screen.write_text("page-two-one")
    moved = run("relocated", check=True, cwd=cwd)
    settled = run("relocated", check=True, accept=moved["relocation"]["token"], cwd=cwd)
    assert settled["usage"] == approval["projected"] and not settled["sent"]
    assert touches(cwd) == [first_click, {"x": 287, "y": 54}]
    approval = run("preview", cwd=cwd)
    assert approval["confirmation"]["selection"]["selected"] == {"first": material}
    chosen = run("pages", approval["approve_once"], cwd=cwd)
    assert chosen["usage"]["material_inventory"]["selected"] == selections
    screen.write_text("last")
    run("preview", ok=False, error="素材一覧の選択記録と強化画面が不一致", cwd=cwd)
    assert touches(cwd) == [first_click, {"x": 287, "y": 54}, second_click]
    screen.write_text("page-two-two")
    approval = run("preview", limit=4, cwd=cwd)
    final = run("pages", approval["approve_batch"], limit=4, cwd=cwd)
    assert final["completed"] == 2 and final["usage"]["spent"] == 90
    assert final["usage"]["materials"] == {"ember": 1, "fou": 1}
    assert touches(cwd) == [first_click, {"x": 287, "y": 54}, second_click, finish_click, enhance_click]

    cwd = paged_workspace("paged-material-empty", plan=dict(policy, materials={"fou": 1}))
    approval = run("preview", limit=4, cwd=cwd)
    moved = run("pages-empty", approval["approve_batch"], limit=4, cwd=cwd)
    assert moved["completed"] == 1 and moved["usage"]["material_inventory"]["selected"] == {}
    assert moved["usage"]["material_inventory"]["page"] == 2
    assert touches(cwd) == [{"x": 287, "y": 54}]
    assert run("preview", cwd=cwd)["confirmation"]["slot"] == "second"
    print("Material page transitions preserve selected identity and require separate approval")
    if pages_only:
        return

    cwd = workspace("inventory-batch")
    approval = run("preview", limit=4, cwd=cwd)
    assert approval["confirmation"]["slot"] == "first"
    assert approval["projected"]["material_inventory"]["selected"] == {"first": material}
    response = run("inventory-normal", approval["approve_batch"], limit=4, cwd=cwd)
    assert response["completed"] == 4 and response["usage"]["spent"] == 90
    assert response["usage"]["materials"] == {"ember": 1, "fou": 1}
    assert "material_inventory" not in response["usage"]
    assert touches(cwd) == [first_click, second_click, finish_click, enhance_click]

    cwd = workspace("inventory-restart")
    stale = run("preview", cwd=cwd)["approve_once"]
    run("inventory-lost", stale, ok=False, cwd=cwd)
    for state in ["inventory-empty", "inventory-wrong", "inventory-count", "inventory-two", "other"]:
        (cwd / "screen").write_text(state)
        run("normal", check=True, ok=False, cwd=cwd)
    (cwd / "screen").write_text("inventory-one")
    resumed = run("normal", check=True, cwd=cwd)
    assert resumed["confirmed"] and not resumed["sent"] and resumed["usage"]["spent"] == 0
    assert resumed["usage"]["material_inventory"]["selected"] == {"first": material}
    run("inventory-normal", stale, ok=False, cwd=cwd)
    assert touches(cwd) == [first_click]
    offer = run("preview", cwd=cwd)
    assert offer["confirmation"]["slot"] == "second" and offer["projected"]["material_inventory"]["selected"] == selections
    response = run("inventory-normal", offer["approve_once"], cwd=cwd)
    assert response["usage"]["material_inventory"]["selected"] == selections and response["usage"]["spent"] == 0
    assert touches(cwd) == [first_click, second_click]
    for name, levels, costs in [
        ("inventory-at-level-goal", [8, 9, 9], [0, 90, 90]),
        ("inventory-at-qp-limit", [8, 8, 9], [0, 100, 110]),
    ]:
        cwd = workspace(name)
        task = cwd / "task.yaml"
        old = "selected_total: !choices " + json.dumps(choices) + "}"
        new = old[:-1]
        for key, rect, values in [("projected_level", level_rect, levels),
                                  ("projected_qp", qp_rect, costs)]:
            marks = [dict(image=image, rect=rect, value=value)
                     for image, value in zip(["inventory-empty", "inventory-one", "inventory-two"], values)]
            new += f", {key}: !choices " + json.dumps(marks)
        task.write_text(task.read_text().replace(old, new + "}"))
        start = run("preview", cwd=cwd)
        assert start["confirmation"]["projection"] == dict(level=8, qp=0)
        run("inventory-normal", start["approve_once"], cwd=cwd)
        review = run("preview", cwd=cwd)
        assert review["confirmation"]["screen"] == "review_materials"
        assert review["confirmation"]["projection"] == dict(level=levels[1], qp=costs[1])
        assert touches(cwd) == [first_click] and review["projected"]["spent"] == 0

    for name, old, new in [
        ("inventory-level-blocked", '"rect": [94, 40, 20, 20], "value": 9',
                                    '"rect": [94, 40, 20, 20], "value": 10'),
        ("inventory-qp-blocked", '"max_qp": 100', '"max_qp": 80'),
    ]:
        cwd = workspace(name)
        task = cwd / "task.yaml"
        original = task.read_text()
        assert old in original
        task.write_text(original.replace(old, new))
        start = run("preview", limit=3, cwd=cwd)
        run("inventory-normal", start["approve_batch"], limit=3, ok=False, cwd=cwd)
        assert touches(cwd) == [first_click, second_click, finish_click]
        (cwd / "screen").write_text("inventory-one")
        run("normal", check=True, ok=False, cwd=cwd)
        (cwd / "screen").write_text("other")
        run("preview", ok=False, cwd=cwd)
        acknowledged = run("normal", check=True, cwd=cwd)
        assert acknowledged["confirmed"] and acknowledged["review_blocked"] and not acknowledged["sent"]
        assert acknowledged["usage"]["spent"] == 0 and acknowledged["usage"]["materials"] == {}
        assert acknowledged["usage"]["material_inventory"]["selected"] == selections
        run("preview", ok=False, cwd=cwd)
        assert run("ledger", check=True, cwd=cwd)["settled_count"] == 3
        assert touches(cwd) == [first_click, second_click, finish_click]
    print("Multiple material previews honor level and QP; exact blocked reviews reconcile without spending")


def exercise_ember_choices(root, run):
    target = dict(kind="servant", id="servant")
    choice = dict(target=target, current=60, level_cap=70, qp=100, mode="auto_fill")
    low = dict(choice, mode="minimum", required_qp=120)
    check_low = dict(low, mode="check_low_qp")
    material = dict(item="ember", quantity=1, stock=10, protected=False, equipped=False)
    ready = dict(target=target, current=60, level_cap=70, after=61, qp=100,
                 cost=10, selected_total=1, selected=[material])
    result = dict(target=target, level=61, qp=90)
    for case in ("ember-normal", "ember-lost", "ember-fallback", "ember-fallback-disabled",
                 "ember-fallback-excess", "ember-fallback-invalid", "ember-fallback-opener", "ember-over-budget",
                 "ember-too-many", "ember-mismatched", "ember-protected", "ember-disabled"):
        cwd = root / case
        (cwd / ".local").mkdir(parents=True)
        for name in ("upstream", "window-id"):
            (cwd / ".local" / name).symlink_to(root / ".local" / name)
        for name in (*FRAMES, "upstream.lock.json"):
            (cwd / name).symlink_to(root / name)
        for seed, name in enumerate(("ember-low", "ember-ready", "ember-confirm", "ember-low-check",
                                     "ember-changed", "ember-wrong-confirm", "ember-changed-result"), 910):
            rng = random.Random(seed)
            write_png(cwd / name, b"".join(b"\0" + rng.randbytes(320) for _ in range(180)))
        screen, touches, task = (cwd / name for name in ("screen", "touches", "task.yaml"))
        screen.write_text("before")
        touches.touch()
        policy = dict(mode="enhance", target=target, goal=65, max_qp=100,
                      materials={"ember": 5}, ember_selection={
                          "max_embers": 2, "allow_minimum": not case.endswith("disabled")
                      })
        if case == "ember-disabled":
            del policy["ember_selection"]
        elif case == "ember-over-budget":
            policy["max_qp"] = 9
        observed = ready
        if case in ("ember-too-many", "ember-fallback-excess"):
            count = 3 if case == "ember-too-many" else 2
            observed = dict(ready, selected_total=count, selected=[dict(material, quantity=count)])
        elif case == "ember-mismatched":
            observed = dict(ready, qp=99)
        elif case == "ember-protected":
            observed = dict(ready, selected=[dict(material, protected=True)])
        panels = [
            panel("choose_embers", "before", dict(choice=choice)),
            panel("choose_embers", "ember-low", dict(choice=(
                dict(low, required_qp=100) if case == "ember-fallback-invalid" else low))),
            panel("choose_embers", "ember-low-check", dict(choice=check_low)),
            panel("ember_ready", "ember-ready", observed),
            panel("ember_ready", "ember-changed", dict(ready, cost=11)),
            panel("enhance", "ember-confirm", ready),
            panel("enhance", "ember-wrong-confirm", dict(ready, cost=11)),
            panel("enhance_result", "success", result),
            panel("enhance_result", "ember-changed-result", dict(result, qp=89)),
        ]
        yaml = f"job: {case}\npolicy: {json.dumps(policy)}\nprofile:\n  size: [320,180]\n  panels:\n"
        task.write_text(yaml + "".join(panels))
        if case == "ember-normal":
            overlap = panels[0].replace("[10, 40, 20, 20]", "[10, 10, 20, 20]")
            task.write_text(yaml + "".join([overlap, *panels[1:]]))
            run("preview", ok=False, cwd=cwd, validate=True, error="種火選択の各項目")
            task.write_text(yaml + "".join(panels))
            run("preview", cwd=cwd, validate=True)
            screen.write_text("ember-low")
            run("preview", ok=False, cwd=cwd, error="確定済みのQP不足")
            screen.write_text("ember-ready")
            run("preview", ok=False, cwd=cwd, error="確定済みの種火")
            screen.write_text("before")
        if case == "ember-disabled":
            run("preview", ok=False, cwd=cwd, error="種火の自動選択が許可されていません")
            assert not touches.read_text()
            continue
        limit = 3
        offered = run("preview", limit=limit, cwd=cwd)
        token = offered["approve_batch"]
        assert offered["confirmation"] == dict(screen="choose_embers", choice=choice), offered
        assert offered["projected"]["ember_stage"] == dict(stage="awaiting_selection", choice=choice)
        assert offered["projected"]["spent"] == 0 and not touches.read_text()
        if case in ("ember-fallback-invalid", "ember-too-many", "ember-over-budget",
                    "ember-mismatched", "ember-protected", "ember-lost"):
            run(case, token, limit=limit, cwd=cwd, ok=False)
            assert len(touches.read_text().splitlines()) == 1, case
            if case != "ember-lost":
                run("preview", cwd=cwd, ok=False)
                assert len(touches.read_text().splitlines()) == 1, case
                continue
            response = run("preview", check=True, cwd=cwd)
            assert response["sent"] is False and response["confirmed"] is True, response
        else:
            response = run(case, token, limit=limit, cwd=cwd)
            assert response["completed"] == 1, response
        assert response["usage"]["spent"] == 0 and response["usage"]["materials"] == {}, response
        assert len(touches.read_text().splitlines()) == 1, case
        if case == "ember-fallback-opener":
            assert response["usage"]["ember_stage"] == dict(stage="low_qp_check", choice=check_low)
            offered = run("preview", cwd=cwd)
            assert offered["confirmation"]["choice"] == check_low
            response = run(case, offered["approve_once"], cwd=cwd)
            assert response["completed"] == 1 and response["usage"]["spent"] == 0
        if case.startswith("ember-fallback"):
            assert response["usage"]["ember_stage"] == dict(stage="low_qp", choice=low)
            if case == "ember-fallback-disabled":
                run("preview", cwd=cwd, ok=False, error="確定済みのQP不足")
                assert len(touches.read_text().splitlines()) == 1
                continue
            offered = run("preview", cwd=cwd)
            assert offered["confirmation"]["choice"] == low and offered["usage"]["spent"] == 0
            if case == "ember-fallback-excess":
                run(case, offered["approve_once"], cwd=cwd, ok=False)
                run("preview", check=True, cwd=cwd, ok=False)
                assert len(touches.read_text().splitlines()) == 2
                continue
            response = run(case, offered["approve_once"], cwd=cwd)
            assert response["completed"] == 1 and response["usage"]["spent"] == 0
        selected = response["usage"]["ember_stage"]
        assert selected == dict(stage="selected", confirmation=dict(screen="enhance", **ready)), response
        assert run("ledger", cwd=cwd)["usage"]["ember_stage"] == selected
        tap_count = 3 if case == "ember-fallback-opener" else 2 if case.startswith("ember-fallback") else 1
        run(case, token, limit=limit, cwd=cwd, ok=False, error="承認")
        screen.write_text("ember-changed")
        run("preview", cwd=cwd, ok=False, error="確定済みの種火")
        assert len(touches.read_text().splitlines()) == tap_count
        screen.write_text("ember-ready")
        offered = run("preview", cwd=cwd)
        assert offered["confirmation"] == selected["confirmation"]
        assert offered["projected"]["spent"] == 10 and "ember_stage" not in offered["projected"]
        if case == "ember-normal":
            (cwd / "next-screen").write_text("ember-wrong-confirm")
            run(case, offered["approve_once"], cwd=cwd, ok=False)
            assert len(touches.read_text().splitlines()) == tap_count + 1
            assert run("ledger", cwd=cwd)["usage"]["spent"] == 0
            (cwd / "next-screen").unlink()
            screen.write_text("ember-ready")
            offered = run("preview", cwd=cwd)
            tap_count += 1
        response = run("ember-normal", offered["approve_once"], cwd=cwd)
        assert response["completed"] == 1 and response["usage"]["spent"] == 10
        assert response["usage"]["materials"] == {"ember": 1} and "ember_stage" not in response["usage"]
        assert len(touches.read_text().splitlines()) == tap_count + 2


def exercise_ascension_return(root, run):
    target = dict(kind="servant", id="servant")
    policy = dict(mode="enhance", target=target, goal=70, max_qp=100,
                  ascend_to=2, materials={"piece": 1, "ember": 1})
    piece = dict(item="piece", quantity=1, stock=2, protected=False, equipped=False)
    ember = dict(piece, item="ember")
    ascend = dict(target=target, current=60, level_cap=60, stage=1, next_cap=70,
                  qp=100, cost=90, selected_total=1, selected=[piece])
    receipt = dict(target=target, level=60, level_cap=70, stage=2, qp=10)
    enhance = dict(target=target, current=60, level_cap=70, after=70,
                   qp=10, cost=10, selected_total=1, selected=[ember])
    result = dict(target=target, level=70, qp=0)
    for case, tap_count, completed in [
        ("asc-return-ok", 4, 2),
        ("asc-return-direct", 3, 2),
        ("asc-return-legacy", 3, 2),
        ("asc-return-legacy-wrong-qp", 2, 1),
        ("asc-return-once", 1, 1),
        ("asc-return-wrong-stage", 2, 1),
        ("asc-return-wrong-qp", 3, 1),
        ("asc-return-wrong-level", 3, 1),
        ("asc-return-stuck", 3, 1),
        ("asc-return-late", 2, 1),
        ("asc-return-lost", 3, 1),
    ]:
        cwd = root / case
        (cwd / ".local").mkdir(parents=True)
        for name in ["upstream", "window-id"]:
            (cwd / ".local" / name).symlink_to(root / ".local" / name)
        for name in (*FRAMES, "upstream.lock.json"):
            (cwd / name).symlink_to(root / name)
        rng = random.Random(928)
        write_png(cwd / "level-result", b"".join(
            b"\0" + rng.randbytes(320) for _ in range(180)
        ))
        (cwd / "screen").write_text("before")
        (cwd / "touches").touch()
        return_proof = dict(receipt, stage=3) if case.endswith("wrong-stage") else receipt
        landing = enhance
        if case.endswith("wrong-qp"):
            landing = dict(enhance, qp=11)
        if case.endswith("wrong-level"):
            landing = dict(enhance, current=61)
        return_panel = panel("ascend_return", "other", return_proof).replace(
            "rect: [200,120,60,25]", "rect: [270,120,40,28]"
        )
        level_panel = panel("enhance", "last", landing).replace(
            "rect: [200,120,60,25]", "rect: [120,122,48,24]"
        )
        panels = [
            panel("ascend", "before", ascend),
            panel("ascend_result", "success", receipt, advance=True),
            *([] if case.startswith("asc-return-legacy") else [return_panel]),
            level_panel,
            panel("enhance_result", "level-result", result),
        ]
        yaml = f"job: {case}\npolicy: {json.dumps(policy)}\nprofile:\n  size: [320,180]\n  panels:\n"
        (cwd / "task.yaml").write_text(yaml + "".join(panels))
        if case == "asc-return-ok":
            overlapping = return_panel.replace("rect: [270,120,40,28]", "rect: [10,0,40,32]")
            (cwd / "task.yaml").write_text(yaml + "".join(panels).replace(return_panel, overlapping))
            run("preview", ok=False, cwd=cwd, validate=True, error="再臨から戻るボタン")
            assert not (cwd / "touches").read_text()
            (cwd / "task.yaml").write_text(yaml + "".join(panels))
        limit = None if case.endswith("once") else 2
        approval = run("preview", cwd=cwd, limit=limit)[
            "approve_once" if limit is None else "approve_batch"
        ]
        succeeded = not case.endswith(("late", "lost"))
        response = run(case, approval, ok=succeeded, cwd=cwd, limit=limit)
        if succeeded:
            assert response["completed"] == completed, (case, response)
            assert bool(response.get("ascension_return_unverified")) == case.endswith(
                ("wrong-stage", "wrong-level", "wrong-qp", "stuck")
            ), (case, response)
        taps = [{"x": 230, "y": 132.5}] * min(2, tap_count)
        if tap_count >= 3 and not case.endswith(("direct", "legacy")):
            taps.append({"x": 290, "y": 134})
        if completed == 2:
            taps.append({"x": 144, "y": 134})
        assert len(taps) == tap_count
        assert [json.loads(line) for line in (cwd / "touches").read_text().splitlines()] == taps, case
        ledger = run("ledger", cwd=cwd)
        assert ledger["settled_count"] == completed, (case, ledger)
        assert ledger["usage"]["spent"] == (100 if completed == 2 else 90), (case, ledger)
        assert ledger["usage"]["materials"] == (
            {"piece": 1, "ember": 1} if completed == 2 else {"piece": 1}
        ), (case, ledger)


def exercise_enhancement_outcomes(root, run):
    material = dict(item="ember", quantity=2, stock=3, protected=False, equipped=False)
    servant = dict(kind="servant", id="servant")
    essence = dict(kind="craft_essence", id="essence")
    for job, target in [
        ("great-and-refund", servant),
        ("refund-only", servant),
        ("legacy-refund-advance", servant),
        ("great-same-level", servant),
        ("normal-same-level", servant),
        ("great-advanced", servant),
        ("super-ce-bomb", essence),
        ("wrong-ce-base", essence),
        ("missing-bonus", servant),
        ("unexpected-qp", servant),
        ("excessive-refund", servant),
        ("wrong-exp", servant),
    ]:
        cwd = root / job
        (cwd / ".local").mkdir(parents=True)
        for name in ["upstream", "window-id"]:
            (cwd / ".local" / name).symlink_to(root / ".local" / name)
        for name in (*FRAMES, "upstream.lock.json"):
            (cwd / name).symlink_to(root / name)
        (cwd / "touches").touch()
        is_ce = target == essence
        policy = dict(mode="enhance", target=target, goal=9 if is_ce else 12,
                      max_qp=100, materials={"essence": 1} if is_ce else {"ember": 4})
        before = dict(target=target, current=8, after=9, level_cap=12, qp=100, cost=90,
                      selected_total=2, selected=[material])
        next_step = ""
        result = dict(target=target, level=10, qp=25, remaining_exp=2400, success="great",
                      refund=dict(shown=True, qp=15))
        if is_ce:
            policy["ce_bomb"] = dict(rarity=2, max_bases=1)
            before.update(current=1, level_cap=10, selected_total=1,
                          selected=[dict(material, item="essence", quantity=1)])
            before["ce_bomb"] = dict(base_slot="alpha", base_rarity=2,
                                     duplicate_id="essence", duplicate_level=1, duplicate_rarity=2)
            result = dict(target=target, level=10, qp=10, success="super", base_slot="alpha", base_rarity=2)
        if job == "wrong-ce-base":
            result["base_slot"] = "beta"
        if job in ("refund-only", "legacy-refund-advance"):
            result.update(level=9)
            result.pop("success")
        if job in ("great-same-level", "normal-same-level", "great-advanced", "wrong-exp"):
            before.update(after=8, exp=dict(remaining=500, gain=100))
            result.update(level=8, remaining_exp=300)
            if job == "wrong-exp":
                result["remaining_exp"] = 400
            if job == "normal-same-level":
                result.update(remaining_exp=400, success="normal")
            if job == "great-advanced":
                result.update(level=9, remaining_exp=2400)
        if job == "missing-bonus":
            result.pop("success")
        if job == "unexpected-qp":
            result["qp"] = 23
        if job == "excessive-refund":
            result.update(qp=101, refund=dict(shown=True, qp=91))
        if job == "great-and-refund":
            next_step = panel("enhance", "last", dict(before, current=10, after=10, qp=25, cost=10,
                                                     exp=dict(remaining=2400, gain=100)))
        if job == "legacy-refund-advance":
            rng = random.Random(431)
            write_png(cwd / "second", b"".join(b"\0" + rng.randbytes(320) for _ in range(180)))
            next_step = (panel("enhance", "last", dict(before, current=9, after=10, qp=25, cost=10, exp=dict(remaining=2400, gain=2500)))
                         + panel("enhance_result", "second", dict(target=target, level=10, qp=15)))
        before_panel = panel("enhance", "before", before)
        result_panel = panel("enhance_result", "success", result)
        common = f"policy: {json.dumps(policy)}\nprofile:\n  size: [320,180]\n  panels:\n"
        task = cwd / "task.yaml"
        # The exact result is available for preflight even if the alternate receipt has bad values.
        exact = dict(target=target, level=before["after"], qp=10)
        if is_ce:
            exact.update(base_slot="alpha", base_rarity=2)
        if before.get("exp"):
            exact["remaining_exp"] = 400
        if job == "great-and-refund":
            rng = random.Random(69)
            write_png(cwd / "second", b"\0".join([b""] + [rng.randbytes(320) for _ in range(180)]))
            next_step += panel("enhance_result", "second", dict(target=target, level=10, qp=15, remaining_exp=2300))
        config = (f"job: {job}\n" + common + before_panel + result_panel
                  + panel("enhance_result", "other", exact) + next_step)
        if job == "great-and-refund":
            overlapping = result_panel.replace("[150, 40, 20, 20]", "[0, 0, 40, 32]")
            assert overlapping != result_panel
            task.write_text(config.replace(result_panel, overlapping))
            run("preview", cwd=cwd, validate=True, ok=False, error="別々の画面範囲")
        (cwd / "screen").write_text("before")
        (cwd / "next-screen").write_text("success")
        standalone = f"job: {job}\n" + common + before_panel
        if job in ("great-and-refund", "great-same-level", "great-advanced", "super-ce-bomb", "refund-only"):
            # Bonus/refund support alone cannot settle the ordinary result.
            for alternative in (result, {k: v for k, v in dict(result, qp=10).items() if k != "refund"}):
                if "success" not in alternative and "refund" not in alternative:
                    continue
                task.write_text(standalone + panel("enhance_result", "success", alternative))
                run("preview", cwd=cwd, ok=False, error="結果に必要な値")
                assert not (cwd / "touches").read_text()
                assert not (cwd / ".local/actions" / f"{job}.sqlite3").exists()
        if job == "normal-same-level":
            result.update(qp=10)
            result.pop("refund")
            config = standalone + panel("enhance_result", "success", result)
            for remaining in (399, 401):
                task.write_text(standalone + panel("enhance_result", "success", dict(result, remaining_exp=remaining)))
                run("preview", cwd=cwd, ok=False, error="結果に必要な値")
                assert not (cwd / "touches").read_text()
                assert not (cwd / ".local/actions" / f"{job}.sqlite3").exists()
        task.write_text(config)
        if job == "refund-only":
            batch = run("preview", limit=2, cwd=cwd)
            task.write_text(config.replace(result_panel, panel("enhance_result", "success", result, advance=True)))
            run("preview", validate=True, cwd=cwd, ok=False, error="advance: true")
            run("preview", limit=2, cwd=cwd, ok=False, error="advance: true")
            run("normal", batch["approve_batch"], limit=2, cwd=cwd, ok=False, error="advance: true")
            assert (cwd / "touches").read_text() == ""
            assert not (cwd / ".local/actions" / f"{job}.sqlite3").exists()
            task.write_text(config)
        approval = run("preview", cwd=cwd)
        assert approval["projected"]["spent"] == 90 and approval["projected"]["level"] == before["after"]
        uninterrupted = job == "refund-only"
        if not uninterrupted:
            run("lost", approval["approve_once"], cwd=cwd, ok=False)
            run("normal", approval["approve_once"], cwd=cwd, ok=False, error="結果確認のみ可能")
        if job == "legacy-refund-advance":
            legacy = config.replace(result_panel, panel("enhance_result", "success", result, advance=True))
            task.write_text(legacy)
            if os.environ.get("FGO_TEST_MODE_CLI"):
                # The detector does not know whether a legacy task has a pinned
                # ledger. It must recognize its screen without approving a tap.
                detect = subprocess.run(
                    [os.environ["FGO_TEST_MODE_CLI"], "success", "--panel", "task.yaml"],
                    capture_output=True, text=True, cwd=cwd, timeout=15)
                assert detect.returncode == 0, detect.stderr
                assert json.loads(detect.stdout)["screen"] == "enhance_result"
                assert len((cwd / "touches").read_text().splitlines()) == 1
            # Emulate a pending reservation written by a CLI that accepted this exact profile.
            inputs = [task, *(cwd / name for name in ("before", "success", "other", "last", "second"))]
            pin = hashlib.sha256(b"".join(hashlib.sha256(path.read_bytes()).digest() for path in inputs)).hexdigest()
            with sqlite3.connect(cwd / ".local/actions" / f"{job}.sqlite3") as db:
                db.execute("UPDATE live_profile SET digest=?", (pin,))
            run("normal", approval["approve_once"], cwd=cwd, ok=False, error="結果確認のみ可能")
        bad = job in ("wrong-ce-base", "missing-bonus", "unexpected-qp", "excessive-refund", "wrong-exp")
        if bad:
            run("normal", check=True, cwd=cwd, ok=False, error="結果未確認")
            database = cwd / ".local/actions" / f"{job}.sqlite3"
            with sqlite3.connect(database) as db:
                assert db.execute("SELECT confirmed FROM action_receipts").fetchall() == [(0,)]
                assert json.loads(db.execute("SELECT usage FROM action_policy").fetchone()[0])["spent"] == 90
        else:
            token = approval["approve_once"] if uninterrupted else None
            response = run("normal", token, check=not uninterrupted, cwd=cwd)
            assert response["confirmed"] and response["sent"] == uninterrupted
            actual = response["usage"]
            assert actual["spent"] == 90 and actual["level"] == result["level"]
            assert actual.get("remaining_exp") == result.get("remaining_exp")
            assert actual["materials"] == approval["projected"]["materials"]
            assert run("ledger", cwd=cwd)["usage"] == actual
        assert len((cwd / "touches").read_text().splitlines()) == 1
        if job == "legacy-refund-advance":
            (cwd / "screen").write_text("last")
            resumed = run("preview", cwd=cwd)
            assert resumed["projected"]["spent"] == 100 and resumed["usage"]["spent"] == 90
            assert len((cwd / "touches").read_text().splitlines()) == 1
        if job == "great-and-refund":
            (cwd / "screen").write_text("last")
            resumed = run("preview", cwd=cwd)
            assert resumed["projected"]["spent"] == 100
            assert resumed["projected"]["remaining_exp"] == 2300

            offline = cwd / "review.yaml"
            review = os.environ["FGO_TEST_REVIEW_CLI"]
            history = (
                "observations:\n  - {receipt: first, before: before, recheck: before, result: success}\n"
            )
            args = [review, offline, "--frames", "--journal", cwd / "offline.sqlite3"]
            offline.write_text(common + before_panel + result_panel + next_step + history)
            for _ in range(2):
                complete = subprocess.run(args, capture_output=True, text=True, timeout=20)
                assert complete.returncode == 0, complete.stderr
                assert "消費 90" in complete.stdout and "到達レベル Some(10)" in complete.stdout
    print("Exceptional enhancement outcomes settle against positive evidence and keep gross reservations")


def exercise_locked_skills(root, run, editor=None):
    def row(slot, x, evidence):
        choices = [dict(image=image, rect=[x + 44, 70, 20, 20], value=value) for image, value in evidence]
        return (f"        - slot: {slot}\n"
                f"          area: [{x}, 65, 92, 48]\n"
                f"          button: {{image: before, rect: [{x + 5},70,30,30]}}\n"
                f"          level: !choices {json.dumps(choices)}\n")

    for case in ["skill-locked", "skill-lock-disabled", "skill-lock-unreadable", "skill-lock-ambiguous"]:
        cwd = root / case
        (cwd / ".local").mkdir(parents=True)
        for name in ["upstream", "window-id"]:
            (cwd / ".local" / name).symlink_to(root / ".local" / name)
        for name in (*FRAMES, "upstream.lock.json"):
            (cwd / name).symlink_to(root / name)
        (cwd / "touches").touch()

        policy = ("{mode: skill_upgrade, servant: fixture, skill_goals: {1: 10, 2: 10}, "
                  "max_qp: 150, materials: {gem: 2}, skip_locked_skills: "
                  + ("false}" if case == "skill-lock-disabled" else "true}"))
        lock_marks = [("last" if case == "skill-lock-unreadable" else "before", "locked")]
        if case == "skill-lock-ambiguous":
            lock_marks.append(("before", 9))
        menu = panel("skill_menu", "before", dict(servant="fixture")) + "      skill_rows:\n"
        menu += row(1, 5, lock_marks) + row(2, 100, [("before", 9)])
        target = dict(kind="skill", id="fixture", slot=2)
        material = dict(item="gem", quantity=1, stock=4, protected=False, equipped=False)
        before = dict(target=target, current=9, after=10, level_cap=10, qp=200, cost=100,
                      selected_total=1, selected=[material])
        result = dict(target=target, level=10, qp=100)
        profiles = menu + panel("enhance", "other", before) + panel("enhance_result", "success", result)
        if case in ("skill-lock-disabled", "skill-lock-ambiguous"):
            first = dict(target, slot=1)
            profiles += panel("enhance", "last", dict(before, target=first))
            profiles += panel("enhance_result", "before", dict(result, target=first)).replace(
                "image: before, rect: [0,0,40,32]", "image: last, rect: [0,0,40,32]").replace(
                "rect: [0,0,40,32]", "rect: [55,2,35,25]")
        (cwd / "task.yaml").write_text(f"job: {case}\npolicy: {policy}\nprofile:\n  size: [320,180]\n  panels:\n" + profiles)
        (cwd / "screen").write_text("before")
        if editor:
            (cwd / "case").write_text("preview")
            bindir = cwd / "target/debug"
            bindir.mkdir(parents=True)
            (bindir / "panel-action").symlink_to(editor[0])
            subprocess.run([editor[1], "--skill-ui"], cwd=cwd, check=True, timeout=20,
                           env={**os.environ, "HOME": str(root)})
            assert not (cwd / ".local/actions").exists() and not (cwd / "touches").read_text()
            return
        if case == "skill-locked":
            info = run("preview", cwd=cwd, edit=["--read-skills"])
            assert info == dict(servant="fixture", levels=[None, 9, None], goals={"1": 10, "2": 10}, locked=[1])
            revised = run("preview", cwd=cwd, edit=["--set-skill-goals", '{"1":10,"2":9}'])
            assert "2: 9" in revised["yaml"] and "max_qp: 150" in revised["yaml"]
            assert "job: skill-locked" in revised["yaml"]
            for bad in ['{"1":5,"1":10,"2":9}', '{"1":10}', '{"1":10,"2":11}', '{"1":10,"3":9}', '{"1":10,"2":1}']:
                run("preview", cwd=cwd, edit=["--set-skill-goals", bad], ok=False)
            run("preview", cwd=cwd, token="unused", edit=["--read-skills"], ok=False)
            assert not (cwd / ".local/actions").exists() and not (cwd / "touches").read_text()
        elif case in ("skill-lock-unreadable", "skill-lock-ambiguous"):
            run("preview", cwd=cwd, edit=["--read-skills"], ok=False)
        if case != "skill-locked":
            expected = {"skill-lock-disabled": "未解放表示", "skill-lock-unreadable": "レベルが不明",
                        "skill-lock-ambiguous": "ambiguous"}[case]
            run("preview", cwd=cwd, ok=False, error=expected)
            assert not (cwd / ".local/actions" / f"{case}.sqlite3").is_file()
            assert (cwd / "touches").read_text() == ""
            continue
        review = run("preview", cwd=cwd)
        assert review["confirmation"] == dict(screen="open_skill", servant="fixture", slot=2,
                                             levels=[None, 9, None], locked_skills=[1])
        assert review["projected"]["locked_skills"] == [1] and review["projected"]["spent"] == 0
        (cwd / "next-screen").write_text("other")
        run("lost-pick", review["approve_once"], cwd=cwd, ok=False)
        run("normal", review["approve_once"], cwd=cwd, ok=False, error="結果確認のみ可能")
        (cwd / "screen").write_text("success")
        run("normal", check=True, cwd=cwd, ok=False, error="結果未確認")
        (cwd / "screen").write_text("other")
        recovered = run("normal", check=True, cwd=cwd)
        assert recovered["confirmed"] and not recovered["sent"] and recovered["usage"] == review["projected"]
        assert recovered["usage"]["skill_levels"] == {"2": 9}
        assert len((cwd / "touches").read_text().splitlines()) == 1
        review = run("preview", cwd=cwd)
        (cwd / "next-screen").write_text("last")
        run("lost", review["approve_once"], cwd=cwd, ok=False)
        run("normal", check=True, cwd=cwd, ok=False)
        run("normal", review["approve_once"], cwd=cwd, ok=False, error="結果確認のみ可能")
        (cwd / "screen").write_text("success")
        response = run("normal", check=True, cwd=cwd)
        assert response["confirmed"] and not response["sent"]
        completed = response["usage"]
        assert completed["locked_skills"] == [1] and completed["skill_levels"] == {"2": 10}
        assert completed["spent"] == 100 and completed["materials"] == {"gem": 1}
        assert len((cwd / "touches").read_text().splitlines()) == 2
    print("Registered locked skills are skipped, and missing or ambiguous evidence cannot send input")


def fp_panel(image, points, result=False, advance=False):
    fields = {"pool": "regular", "points": points}
    if not result:
        fields.update(draws=10, cost=2000, free_slots=10, balance_after=points-2000)
    return panel("friend_points_result" if result else "friend_points", image, fields, advance=advance)


def exercise_live_suggestion(env):
    mode = os.environ["FGO_TEST_MODE_CLI"]
    home = dict(pool="regular", draws=10, free_slots=20, free=True)
    Path("task.yaml").write_text(
        "policy: {mode: friend_points, pool: regular, max_draws: 10, max_points: 0, allow_daily_free: true}\n"
        "profile:\n  size: [320,180]\n  panels:\n"
        + panel("daily_free_home", "before", home) + panel("daily_free", "success", home))
    Path("screen").write_text("before")
    previous = set(Path(".local").iterdir())
    def probe(*args):
        return subprocess.run([mode, *args, "--panel", "task.yaml"], env=env, capture_output=True,
                              text=True, timeout=15)
    Path("case").write_text("mode-stable")
    saved = probe("before")
    assert saved.returncode == 0, saved.stderr
    assert probe("before", "--live").returncode != 0
    assert probe("--root", "other", "--live").returncode != 0
    assert probe().returncode != 0
    assert not Path("reads").exists()
    current = probe("--live")
    assert current.returncode == 0 and current.stdout == saved.stdout, current.stderr
    assert json.loads(current.stdout)["screen"] == "daily_free_home"
    assert Path("reads").read_text().splitlines() == ["read", "read"]
    for case, reason in (("mode-change", "画面または設定"), ("mode-move", "位置や倍率")):
        Path("case").write_text(case)
        stopped = probe("--live")
        assert stopped.returncode != 0 and not stopped.stdout and reason in stopped.stderr, (case, stopped.stderr)
    assert not Path("touches").read_text()
    assert previous == set(Path(".local").iterdir())
    Path("reads").unlink()


def exercise_daily_home(run):
    free = dict(pool="regular", draws=10, free_slots=20, free=True)
    def clips():
        return sorted(Path(".local/recordings").glob("*"))
    def configure(name, dialog, record=False):
        Path("screen").write_text("before")
        Path("touches").write_text("")
        Path("task.yaml").write_text(
            f"job: {name}\n{'record_screen: true' if record else ''}\npolicy: {{mode: friend_points, pool: regular, max_draws: 20, "
            "max_points: 0, allow_daily_free: true}\nprofile:\n  size: [320,180]\n  panels:\n"
            + panel("daily_free_home", "before", free)
            + dialog
            + panel("daily_free_result", "other", dict(pool="regular", draws=10, claimed=True)))
    same = panel("daily_free", "success", free)
    configure("free-missing", fp_panel("success", 2000))
    run("preview", ok=False, error="確認画面")
    assert not Path("touches").read_text()
    for suffix, other in [("paid", fp_panel("last", 2000)),
                          ("slots", panel("daily_free", "last", dict(free, free_slots=19))),
                          ("wrong", panel("daily_free", "last", dict(free, pool="limited")))]:
        configure("free-" + suffix, same + other)
        offer = run("preview")
        assert offer["opens_dialog"] and offer["confirmation"]["free"]
        run("dialog-change", offer["approve_once"], ok=False, error="消費条件")
        assert len(Path("touches").read_text().splitlines()) == 1
        assert run("ledger")["settled_count"] == 0
    assert not clips()  # Off by default, including operations that reached the dialog.
    # A stopped operation keeps its clip. Previews never record.
    configure("free-record-stop", same + panel("daily_free", "last", dict(free, free_slots=19)), record=True)
    offer = run("preview")
    assert not clips()
    run("dialog-change", offer["approve_once"], ok=False, error="消費条件")
    assert len(clips()) == 1
    # A result that can no longer be read blocks every job until it is closed by hand.
    configure("free-lost", same)
    run("dialog-gone", run("preview")["approve_once"], ok=False, error="結果未確認")
    yaml = Path("task.yaml").read_text()
    taps = Path("touches").read_text()
    Path("task.yaml").write_text(yaml.replace("job: free-lost", "job: free-other"))
    run("preview", ok=False, error="free-lost")
    Path("task.yaml").write_text(yaml)
    shown = run("no-device", options=["--show-pending"])
    receipt = shown["pending"]["receipt"]
    assert shown["pending"]["action"]["screen"] == "daily_free" and shown["usage"]["count"] == 10
    run("no-device", options=["--close-pending", "0" * 64], ok=False, error="記録が変わりました")
    Path("success").rename("success-moved")  # The reference images are not needed.
    closed = run("no-device", options=["--close-pending", receipt])
    Path("success-moved").rename("success")
    assert closed["closed_by_hand"] and closed["usage"] == shown["usage"]
    run("no-device", options=["--close-pending", receipt], ok=False, error="記録が変わりました")
    assert run("no-device", options=["--show-pending"])["settled_count"] == 1
    run("preview", ok=False)  # The free draw stays used.
    assert Path("touches").read_text() == taps
    configure("free-ok", same, record=True)
    result = run("dialog-ok", run("preview")["approve_once"])
    assert len(clips()) == 2
    for clip in clips():
        data = clip.read_bytes()
        assert clip.suffix == ".apng" and b"acTL" in data and clip.stat().st_mode & 0o077 == 0
        assert struct.unpack(">II", data[16:24]) == (320, 180)
    usage = result["usage"]
    assert usage["daily_free"] and usage["count"] == 10 and usage["spent"] == 0
    Path("screen").write_text("before")
    run("preview", ok=False)
    assert len(Path("touches").read_text().splitlines()) == 2
    assert run("ledger")["settled_count"] == 1


def exercise_dialogs(run, binary, env):
    exercise_daily_home(run)
    for suffix, wrong in [("late", {}), ("stuck", {}), ("ok", {}), ("wrong", {"pool": "limited"}), ("count", {"draws": 100})]:
        # Test-only input and journal isolated for each interrupted navigation.
        name = "dialog-" + suffix
        home = dict(pool="regular", points=4000, draws=10, cost=2000, free_slots=12)
        dialog = dict(pool="regular", points=4000, cost=2000, balance_after=2000)
        text = (f"job: {name}\npolicy: {{mode: friend_points, pool: regular, max_draws: 10, max_points: 2000}}\n"
                "profile:\n  size: [320,180]\n  panels:\n"
                + panel("friend_points_home", "before", home)
                + panel("friend_points", "success", dialog)
                + panel("friend_points", "last", dict(dialog, **wrong))
                + fp_panel("other", 2000, True))
        Path("task.yaml").write_text(text)
        Path("screen").write_text("before")
        Path("touches").write_text("")
        offer = run("preview")
        assert offer["opens_dialog"] and not offer["sent"]
        token = offer["approve_once"]
        res = run(name, token, ok=not wrong and suffix != "stuck")
        if wrong or suffix == "stuck":
            assert len(Path("touches").read_text().splitlines()) == 1
            run(name, token, ok=False)
            assert len(Path("touches").read_text().splitlines()) == 1
            assert run("ledger")["settled_count"] == 0
            Path("screen").write_text("before")
            assert run("preview")["approve_once"] != token
        else:
            assert res["confirmed"] and res["usage"]["spent"] == 2000
            assert run("ledger")["settled_count"] == 1
            assert len(Path("touches").read_text().splitlines()) == 2
            playback = (text.split("\n", 1)[1] + "observations:\n  - {receipt: round, before: before, recheck: before, "
                        "dialog: success, dialog_recheck: success, result: other}\n")
            for sample, accepted in [("success", True), ("other", False), ("before", False)]:
                Path("offline.yaml").write_text(playback.replace("dialog_recheck: success", "dialog_recheck: "+sample))
                review = subprocess.run([str(Path(binary).with_name("review-actions")), "offline.yaml", "--frames"],
                                        capture_output=True, text=True, env=env, timeout=10)
                assert (review.returncode == 0) == accepted, review.stderr


def exercise(binary, root, *, only=None):
    assert set(root.iterdir()) == {root / file for file in FRAMES}, root
    assert all((root / file).is_file() and not (root / file).is_symlink() for file in FRAMES), root
    local = root / ".local"
    mirror = local / "upstream/mirror"
    mash = local / "upstream/mash"
    stub = mirror / ".build/release/mirroir-mcp"
    stub.parent.mkdir(parents=True)
    for server_name in ["jp", "shared"]:
        (mash / f"src-tauri/resources/servers/{server_name}/templates").mkdir(parents=True)
    models = mash / "sidecar/cv-runtime/models"
    models.mkdir(parents=True)
    for name in ["PP-OCRv6_rec_small.onnx", "PP-OCRv6_small_rec_dict.txt"]:
        (models / name).touch()
    env = {**os.environ, "HOME": str(root)}
    pins = {}
    for dep in [mash, mirror]:
        git = ["git", "-C", str(dep), "-c", "core.hooksPath=/dev/null"]
        subprocess.run([*git, "init", "-q"], check=True, env=env)
        subprocess.run([*git, "-c", "user.name=Fixture", "-c", "user.email=test@example.invalid",
                        "commit", "--no-gpg-sign", "-qm", "fixture", "--allow-empty"], check=True, env=env)
        sha = subprocess.check_output([*git, "rev-parse", "HEAD"], text=True, env=env).strip()
        pins[dep.name] = {"sha": sha}
    (root / "upstream.lock.json").write_text(json.dumps(pins))
    stub.write_text("#!/bin/sh\nexec /usr/bin/python3 " + shlex.quote(str(Path(__file__).resolve())) + " stub\n")
    stub.chmod(0o755)
    probe = local / "window-id"
    probe.write_text("#!/bin/sh\necho 1\n")
    probe.chmod(0o755)
    profile = Path(__file__).with_name("gift-panel.yaml").read_text()
    os.chdir(root)
    Path("touches").touch()

    def run(case, token=None, ok=True, limit=None, *, cwd=root, error=None, check=False, accept=None, validate=False, edit=None, options=()):
        (cwd / "case").write_text(case)
        args = [binary, "task.yaml"]
        if case == "ledger" or check:
            args += ["--check-result"]
        if accept:
            args += ["--accept-relocation",accept]
        if limit is not None:
            args += ["--batch-limit", str(limit)]
        if token:
            args += ["--approve-batch" if limit else "--approve-once", token]
        if validate:
            args += ["--validate-stdin"]
        if edit:
            args += edit
        args += options
        yaml_input = (cwd / "task.yaml").read_text() if validate or edit else None
        out = subprocess.run(args, cwd=cwd, env=dict(env,FGO_PANEL_PROGRESS="1"), input=yaml_input,
                             capture_output=True, text=True, timeout=20)
        events = [json.loads(line[13:]) for line in out.stderr.splitlines() if line.startswith("FGO_PROGRESS ")]
        if not token:
            assert events == []
        elif ok and case == "batch":
            assert [(e["round"],e["phase"],e["usage"]["count"]) for e in events] == [
                (1,"checking",0),(1,"dispatching",0),(1,"verifying",5),(1,"confirmed",5),(1,"advancing",5),
                (2,"checking",5),(2,"dispatching",5),(2,"verifying",10),(2,"confirmed",10)]
            assert all(e["limit"]==3 for e in events)
        elif case == "lost" and events:
            assert events[-1]["phase"] == "dispatching"
        assert (out.returncode == 0) == ok, (cwd.name, case, out.stdout, out.stderr)
        if error is not None:
            assert error in out.stderr, (cwd.name, case, out.stderr)
        if ok and not validate:
            return json.loads(out.stdout)

    if only in (None, "mode") and os.environ.get("FGO_TEST_MODE_CLI"):
        exercise_live_suggestion(env)
        if only == "mode":
            return
    if only == "dialogs":
        exercise_dialogs(run, binary, env)
        return
    if only == "enhancement-outcomes":
        exercise_enhancement_outcomes(root, run)
        return
    if only == "embers":
        exercise_ember_choices(root, run)
        return
    if only == "ascension-return":
        exercise_ascension_return(root, run)
        return
    if isinstance(only, tuple) and only[0] == "skill-ui":
        exercise_locked_skills(root, run, (binary, only[1]))
        return
    if only == "locked-skills":
        exercise_locked_skills(root, run)
        return
    if only == "skill":
        exercise_lottery_and_enhancement(root, run, only_skill=True)
        return
    if only == "lottery":
        exercise_lottery_and_enhancement(root, run, only_lottery=True)
        return
    if only == "gift-embers":
        exercise_gift_embers(root, run)
        return
    if only in ("checkbox", "checkbox-bound"):
        exercise_checkboxes(root, run, boundary_only=only == "checkbox-bound")
        return
    if only == "ce-pages":
        exercise_material_inventory(root, run, ce_base=True, ce_pages=True)
        return
    if only == "ce-repeat":
        exercise_material_inventory(root, run, ce_base=True, ce_repeat=True)
        return
    if only in ("inventory", "ce-base", "pages"):
        exercise_material_inventory(root, run, ce_base=only == "ce-base", pages_only=only == "pages")
        return

    Path("screen").write_text("before")
    for value in ["!digits [318,40,40,30]", "!choices []",
                  "!choices [{image: success, rect: [130,40,40,30], value: 4}]"]:
        bad = profile.rsplit("quantity:", 1)[0] + "quantity: " + value + "\n"
        Path("task.yaml").write_text("job: edit\n" + bad)
        run("preview", ok=False)
        assert not (local / "actions/edit.sqlite3").exists()
    assert not Path("touches").read_text()

    Path("task.yaml").write_text("job: edit\n" + profile)
    offered = run("preview")["approve_once"]
    Path("task.yaml").write_text("job: edit\n" + profile.replace("max_total: 10", "max_total: 11"))
    run("stale", offered, ok=False)
    assert not (local / "actions/edit.sqlite3").exists()
    Path("task.yaml").write_text("job: edit\n" + profile)
    assert run("preview")["approve_once"] == offered
    run("relocated", offered, ok=False, error="承認時の画面")
    assert not Path("touches").read_text()
    assert run("ledger")["settled_count"] == 0
    for n, case in enumerate(["lost", "normal", "move"], 1):
        Path("task.yaml").write_text(f"job: job-{n}\n" + profile)
        Path("screen").write_text("before")
        preview = run("preview")
        assert preview["job"] == f"job-{n}" and preview["policy"]["max_total"] == 10
        assert preview["usage"]["count"] == 0 and preview["projected"]["count"] == 5
        token = preview["approve_once"]
        run("change", token, False)
        run("stale", "x" * 64, False)
        assert len(Path("touches").read_text().splitlines()) == n - 1
        res = run(case, token, case == "normal")
        run(case, token, False)
        if case == "lost":
            Path("task.yaml").write_text("job: another\n" + profile)
            run("preview", ok=False)
            assert not (local / "actions/another.sqlite3").exists()
            Path("task.yaml").write_text(f"job: job-{n}\n" + profile)
            res = run("reconcile")
            assert res["sent"] is False
        if case != "move":
            assert res["confirmed"] and res["usage"]["count"] == 5
            Path("screen").write_text("before")
            run("stale", token, False)
        else:
            assert run("ledger")["settled_count"] == 0
            assert run("preview")["approve_once"] != token
        assert [json.loads(x) for x in Path("touches").read_text().splitlines()] == [
            {"x": 230, "y": 132.5}
        ] * min(n, 2)
        with sqlite3.connect(local / f"actions/job-{n}.sqlite3") as db:
            assert db.execute("SELECT confirmed FROM action_receipts").fetchall() == ([(1,)] if case != "move" else [])
    # The next job must start without manually moving or editing the journal.
    Path("task.yaml").write_text("job: after-move\n" + profile)
    Path("screen").write_text("before")
    run("after-move", run("preview")["approve_once"], ok=False, error="結果画面の位置")
    run("after-move", ok=False, error="結果画面の位置")
    offer = run("relocated", check=True)
    assert offer["sent"] is False and "confirmed" not in offer
    value = offer["relocation"]["token"]
    run("relocated", check=True, accept="0"*64, ok=False)
    run("normal", check=True, accept=value, ok=False)
    Path("screen").write_text("other")
    run("relocated", check=True, accept=value, ok=False)
    Path("screen").write_text("success")
    assert run("relocated", check=True, accept=value)["confirmed"]
    run("relocated", check=True, accept=value, ok=False)
    with sqlite3.connect(local / "actions/after-move.sqlite3") as db:
        assert db.execute("select count(*) from action_relocations").fetchone() == (1,)
    Path("task.yaml").write_text("job: same\n" + profile)
    for expected in [5, 10]:
        Path("screen").write_text("before")
        token = run("preview")["approve_once"]
        res = run("normal", token)
        assert res["confirmed"] and res["usage"]["count"] == expected
    Path("screen").write_text("before")
    run("preview", ok=False)
    Path("task.yaml").write_text("job: late\n" + profile)
    token = run("preview")["approve_once"]
    run("late", token, ok=False)
    run("normal", token, ok=False)
    assert len(Path("touches").read_text().splitlines()) == 5
    assert run("ledger")["usage"]["count"] == 0
    assert run("preview")["approve_once"] != token
    run("late-status", run("preview")["approve_once"], ok=False)
    assert len(Path("touches").read_text().splitlines()) == 5
    assert run("ledger")["settled_count"] == 0
    Path("task.yaml").write_text("job: interrupted-batch\n" + profile)
    Path("screen").write_text("before")
    token = run("preview", limit=3)["approve_batch"]
    run("lost", token, ok=False, limit=3)
    run("normal", token, ok=False, limit=3, error="今回の確定 0回、未確定 1回")
    assert run("reconcile")["confirmed"]
    for name, wait, ok in [("slow-default", "", False), ("slow-patient", "  result_wait_secs: 25\n", True)]:
        Path("task.yaml").write_text(f"job: {name}\n" + profile.replace("profile:\n", "profile:\n" + wait))
        Path("screen").write_text("before")
        res = run("slow-result", run("preview")["approve_once"], ok=ok, error=None if ok else "結果未確認")
        if not ok:
            res = run("reconcile")
        assert res["confirmed"] and res["usage"]["count"] == 5
    for case, count in [("batch", 3), ("batch-slow", 3), ("batch-change", 2), ("batch-no-advance", 1)]:
        text = profile if case == "batch-no-advance" else profile.replace(
            "screen: gift_result", "screen: gift_result\n      advance: true")
        Path("task.yaml").write_text(f"job: {case}\n" + text)
        Path("screen").write_text("before")
        Path("touches").write_text("")
        preview = run(case, limit=3)
        assert preview["batch_limit"] == 3 and "approve_once" not in preview
        batch = preview["approve_batch"]
        run(case, batch, ok=False, limit=4)
        run(case, batch, ok=False)
        run(case, run(case)["approve_once"], ok=False, limit=3)
        assert not Path("touches").read_text()
        res = run(case, batch, ok=case != "batch-change", limit=3,
                  error="今回の確定 1回、未確定 0回" if case == "batch-change" else None)
        query=run("ledger")
        assert query["settled_count"] == (count+1)//2 and not query["sent"]
        assert query["usage"]["count"] == 5 * query["settled_count"]
        if res:
            assert res["completed"] == (2 if case in {"batch", "batch-slow"} else 1)
            assert res["usage"]["count"] == res["completed"] * 5
        assert len(Path("touches").read_text().splitlines()) == count
        with sqlite3.connect(local / f"actions/{case}.sqlite3") as db:
            assert db.execute("SELECT sum(confirmed) FROM action_receipts").fetchone()[0] == (count+1)//2
    for case, points, expected in [("fp", 4000, 2), ("fp-budget", 2000, 1)]:
        text = (f"job: {case}\npolicy: {{mode: friend_points, pool: regular, max_draws: 30, max_points: {points}}}\n"
                "profile:\n  size: [320,180]\n  panels:\n" + fp_panel("before", 4000)
                + fp_panel("success", 2000, True, True) + fp_panel("other", 2000)
                + fp_panel("last", 0, True, True))
        Path("task.yaml").write_text(text)
        Path("screen").write_text("before")
        Path("touches").write_text("")
        token = run(case, limit=3)["approve_batch"]
        res = run(case, token, limit=3)
        assert res["completed"] == expected and res["usage"]["spent"] == points
        assert res["usage"]["count"] == expected*10
        assert len(Path("touches").read_text().splitlines()) == 2*expected-1
        Path("screen").write_text("before")
        run(case, token, ok=False, limit=3)
        assert len(Path("touches").read_text().splitlines()) == 2*expected-1

    exercise_dialogs(run, binary, env)

    listing = Path(__file__).resolve().with_name("gift-list.yaml").read_text()
    transfer = ("job: transfer\npolicy: {mode: lottery, event: winter, first_box: 1, max_boxes: 1, "
                "max_draws: 10, max_currency: 20, on_full: {item: ember, max_stack: 5, max_total: 5}}\n"
                + listing[listing.index("profile:"):]
                + panel("lottery_full", "other", dict(event="winter", box_number=1, gift_slots=0, full=True)))
    Path("screen").write_text("other")
    Path("touches").write_text("")
    for bad in [transfer.replace("first_box: 1","first_box: 2"),
                transfer.replace('"value": true','"value": false'),
                transfer.replace(", on_full: {item: ember, max_stack: 5, max_total: 5}","")]:
        Path("task.yaml").write_text(bad)
        run("preview",ok=False)
    Path("task.yaml").write_text(transfer)
    Path("screen").write_text("before")
    run("preview", ok=False, error="満杯画面")
    Path("screen").write_text("other")
    offer = run("preview",limit=2)
    assert offer["projected"]["received"] == 0 and not Path("touches").read_text()
    switched = run("full",offer["approve_batch"],limit=2)
    assert switched["completed"] == 2 and switched["usage"]["received"] == 5
    assert switched["usage"]["spent"] == switched["usage"]["count"] == 0
    assert len(Path("touches").read_text().splitlines()) == 2
    for after in ["before","other"]:
        Path("screen").write_text(after)
        run("preview",ok=False)
    assert run("ledger")["settled_count"] == 2
    Path("task.yaml").write_text(transfer.replace("job: transfer","job: transfer-once"))
    single = run("full",run("preview")["approve_once"])
    assert single["usage"]["received"] == 0 and Path("screen").read_text() == "before"
    assert run("preview")["projected"]["received"] == 5

    Path("screen").write_text("before")
    Path("touches").write_text("")
    for bad in [listing.replace("140,115", "140,48"),
                listing.replace("100,160", "85,160"),
                listing.replace("value: r2", "value: r1"),
                listing.replace("value: ember", "value: ce"),
                listing.replace("value: 7", "value: 4")]:
        Path("task.yaml").write_text(bad)
        run("preview", ok=False)
    # Items that are not registered are left alone. The lower ember is still found.
    item = "{image: before, rect: [90,48,40,30], value: ember}"
    assert item in listing
    Path("task.yaml").write_text(listing.replace(item, item.replace("image: before", "image: last")))
    assert run("preview")["confirmation"]["row"] == "r1"
    # Without a candidate, an unknown row must not pass for the end of the list.
    end_mark = "      end_mark: {image: before, rect: [300,120,14,30]}\n      gift_rows:"
    unknown = listing.replace(item, item.replace("image: before", "image: last")).replace("max_stack: 5", "max_stack: 4")
    Path("task.yaml").write_text(unknown.replace("      gift_rows:", end_mark))
    run("preview", ok=False, error="登録していない品")
    # A short list leaves the lower position empty.
    tail = listing.index("        - band: [100,160]")
    cut = listing.index("    - screen: gift_result")
    first = listing[:tail].replace("value: 6", "value: 5").replace("value: r2", "value: r1")
    second = listing[tail:cut].replace("image: before", "image: last").replace("value: r1", "value: r3")
    Path("task.yaml").write_text(first + second + listing[cut:])
    assert run("preview")["confirmation"]["row"] == "r1"
    # A gap above a readable row is not a short list.
    head = listing.index("        - band: [40,90]")
    Path("task.yaml").write_text(listing[:head] + listing[head:tail].replace("image: before", "image: last") + listing[tail:])
    run("preview", ok=False, error="間に読み取れない行")
    assert not Path("touches").read_text()
    other = listing[listing.index("    - screen: gift_list"):listing.index("    - screen: gift_result")]
    other = other.replace("image: before", "image: other")
    for a, b in [("r1", "r2"), ("value: 5", "value: 6")]:
        other = other.replace(a, "_swap_").replace(b, a).replace("_swap_", b)
    Path("task.yaml").write_text(listing + other)
    lower = run("preview")["approve_once"]
    Path("screen").write_text("other")
    upper = run("preview")["approve_once"]
    assert lower != upper
    run("stale", lower, ok=False)
    Path("screen").write_text("before")
    run("change", lower, ok=False)
    assert not Path("touches").read_text()
    assert run("normal", lower)["usage"]["count"] == 5
    assert json.loads(Path("touches").read_text()) == {"x": 230, "y": 132.5}

    # Five already received. A stack of six is legal by itself but not within the remaining five.
    Path("task.yaml").write_text(listing.replace("job: sorted", "job: limited")
                                .replace("max_stack: 5", "max_stack: 6")
                                .replace("image: before", "image: other")
                                + profile[profile.index("    - screen: gift\n"):profile.index("    - screen: gift_result")])
    Path("screen").write_text("before")
    assert run("normal", run("preview")["approve_once"])["usage"]["count"] == 5
    Path("screen").write_text("other")
    assert run("preview")["confirmation"]["quantity"] == 5

    # First page: r3(6), r2(6). Second page: r2(6), r1(5).
    top = listing[listing.index("    - screen: gift_list"):listing.index("    - screen: gift_result")]
    top = top.replace("image: before","image: other").replace("value: r2","value: r3").replace("value: r1","value: r2").replace("value: 5","value: 6")
    top = top.replace("      gift_rows:", "      scroll: {x: 76, thumb: {image: other, rect: [300,40,14,30]}}\n      gift_rows:")
    scroll = listing.replace("job: sorted","job: scrolling").replace("max_total: 10","max_total: 10, max_scrolls: 1")+top
    Path("touches").write_text("")
    Path("screen").write_text("other")
    for invalid in [scroll.replace("x: 76","x: 220"),scroll.replace("max_scrolls: 1","max_scrolls: 0"),
                    scroll.replace("max_scrolls: 1","max_scrolls: 101"),scroll.replace("thumb: {image: other","thumb: {image: last"),
                    scroll.replace("max_total: 10","max_total: 0")]:
        Path("task.yaml").write_text(invalid)
        run("preview",ok=False)
    assert not Path("touches").read_text()
    Path("task.yaml").write_text(scroll)
    offer=run("preview",limit=2)
    assert offer["confirmation"]["screen"]=="scroll_gifts" and offer["projected"]["scrolls"]==1
    for case in ["no-tap", "no-swipe"]:
        run(case,offer["approve_batch"],limit=2,ok=False,error="permissions.json")
        assert not Path("touches").read_text() and run("ledger")["settled_count"]==0
        offer=run("preview",limit=2)  # Nothing is pending once the input is allowed.
    res=run("scroll",offer["approve_batch"],limit=2)
    assert res["usage"]["count"]==5 and res["usage"]["scrolls"]==1 and res["completed"]==2
    gesture=dict(from_x=76,from_y=130,to_x=76,to_y=65,duration_ms=470,expect_change=True)
    assert list(map(json.loads,Path("touches").read_text().splitlines()))==[gesture,dict(x=230,y=132.5)]
    Path("screen").write_text("other")
    run("preview",ok=False,error="累積上限")
    bad_page=listing[listing.index("    - screen: gift_list"):listing.index("    - screen: gift_result")].replace("image: before","image: last").replace("value: r2","value: r4")
    for case in ["scroll-wrong","scroll-lost"]:
        Path("screen").write_text("other")
        Path("touches").write_text("")
        Path("task.yaml").write_text(scroll.replace("job: scrolling","job: "+case)+bad_page)
        run(case,run("preview")["approve_once"],ok=False)
        Path("screen").write_text("last")
        run("preview",ok=False,error="結果未確認")
        Path("screen").write_text("before")
        assert run("normal",check=True)["confirmed"]
        assert json.loads(Path("touches").read_text())==gesture
        assert run("ledger")["usage"]["count"]==0

    end = bad_page.replace("value: r4","value: r2").replace("value: 5","value: 9")
    end = end.replace("      gift_rows:","      end_mark: {image: last, rect: [300,120,14,30]}\n      gift_rows:")
    Path("task.yaml").write_text(scroll.replace("job: scrolling","job: scroll-end")+end)
    Path("screen").write_text("other")
    Path("touches").write_text("")
    res=run("scroll-wrong",run("preview",limit=3)["approve_batch"],limit=3)
    assert res["completed"]==1 and res["usage"]["count"]==0
    assert json.loads(Path("touches").read_text())==gesture

    exercise_lottery_and_enhancement(root, run)
    exercise_checkboxes(root, run)
    exercise_material_inventory(root, run)
    exercise_material_inventory(root, run, ce_base=True)
    exercise_material_inventory(root, run, ce_base=True, ce_pages=True)
    assert not list(root.rglob("runs.sqlite3"))


if __name__ == "__main__":
    if sys.argv[1] == "stub":
        server()
    elif len(sys.argv) == 4 and sys.argv[3] == "skill-ui":
        import tempfile
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            rng = random.Random(66)
            for name in FRAMES:
                write_png(root / name, b"".join(b"\0" + bytes(rng.randrange(256) for _ in range(320)) for _ in range(180)))
            exercise(str(Path(sys.argv[1]).resolve()), root, only=("skill-ui", str(Path(sys.argv[2]).resolve())))
    else:
        exercise(sys.argv[1], Path(sys.argv[2]), only=sys.argv[3] if len(sys.argv) > 3 else None)
