"""Isolated fake server. Only the real JP fixture and MCP fixture are shared."""
import base64
import json
import os
from pathlib import Path
import subprocess
import sys
import time
from tempfile import TemporaryDirectory

import cv2
import numpy as np


# Cases that start on the support list and move to the party screen after a tap.
WINDOW_ID_CASES = {f"window-id-{mode}" for mode in ("transient", "persistent", "replaced", "moved", "startup")}
# #46: window-id exit codes that only name the reason (76 hidden, 77 no phone
# window, 78 several candidates). From the 7th status on, like "persistent";
# "window-id-hidden-transient" is hidden for the 7th status only.
WINDOW_REASON_CASES = {"window-id-hidden": 76, "window-id-nowindow": 77, "window-id-ambiguous": 78}
TRANSPORT_CASES = ({"recovered", "moved", "changed-dialog", "disconnected", "lost",
                    "window-id-hidden-transient"}
                   | WINDOW_ID_CASES | set(WINDOW_REASON_CASES))
# Cases on a calibrated 868x440 mirror whose first input is a routine scrollbar tap,
# which the fast transport sends with "fgo_skip_report". The 4th status is the final
# check before that tap.
MIRRORED_CASES = {"mirrored-sent", "mirrored-moved", "mirrored-disconnected", "mirrored-changed"}


def server(case: str, transport: str = "stock") -> None:
    testing_recovery = case.startswith("gui-") or case in TRANSPORT_CASES
    # Record which stub binary the CLI launched, so a fast run proves it used the fast path.
    with open("transport", "a") as log:
        print(transport, file=log)
    mirrored = case in MIRRORED_CASES
    party = cv2.imread(".local/p.png")
    image = cv2.imread(".local/support.png") if testing_recovery else party
    if mirrored:
        image = cv2.imread(".local/list.png")
    size = "868x440" if case == "crops-iphone" or mirrored else "1280x720"
    captures = statuses = taps = 0
    replies_lost = False
    for line in sys.stdin:
        msg = json.loads(line)
        name = msg.get("params", {}).get("name", msg["method"])
        with open("events", "a") as log:
            print(name, file=log)
        if "id" not in msg or replies_lost:
            continue
        if name == "initialize":
            result = {"protocolVersion": "2025-11-25"}
        elif name == "tools/list":
            result = {"tools": [{"name": tool} for tool in
                                ["screenshot", "status"] + ["tap"] * (case != "gui-permission")]}
        elif name == "status":
            statuses += 1
            if case == "changed-dialog" and statuses >= 7:
                image = cv2.imread(".local/support.png")
            if case == "gui-display" and Path("changed").exists():
                image = cv2.imread(".local/support.png")
            if case == "mirrored-changed" and statuses >= 4:
                image = cv2.imread(".local/list-scrolled.png")
            moved = ((case == "moved" and statuses >= 7)
                     or (case == "window-id-moved" and statuses >= 8)
                     or (case == "mirrored-moved" and statuses >= 4)
                     or (case == "gui-geometry" and Path("changed").exists()))
            x = 100 if moved else 20
            status = f"Connected — mirroring active (window: {size} pt, pos=({x},40), landscape)"
            # The 7th status is the final check before the second tap (see "moved").
            if ((testing_recovery and taps == 2) or (case == "disconnected" and statuses >= 7)
                    or (case == "mirrored-disconnected" and statuses >= 4)):
                status = "Disconnected"
            if case == "mirrored-sent" and taps:
                # Not a transient calibration error, so the CLI stops at once.
                status = "Paused by the owner"
            result = {"content": [{"text": status}]}
        elif name == "screenshot":
            if case == "interrupt" and captures == 0:
                import signal
                os.kill(os.getppid(), signal.SIGINT)
            captures += 1
            # The prompt disappears once the runner accepts the answer, so this
            # pause lands between the approval and the final tap.
            if (Path("pause.json").exists() and not list(Path(".local").rglob("pending.json"))):
                for command in json.loads(Path("pause.json").read_text()):
                    subprocess.run(command, check=True, timeout=10, stdout=subprocess.DEVNULL)
                Path("pause.json").rename("paused")
            if case == "crops-changed" and captures == 2:
                image[:, image.shape[1] // 4:image.shape[1] // 3] = 0
            if not testing_recovery and not mirrored and captures == 3:
                image = cv2.resize(image, (1280, 720))
            h, w = image.shape[:2]
            b64 = base64.b64encode(cv2.imencode(".png", image)[1]).decode()
            scale = w // int(size.split("x")[0])
            summary = f"Screenshot: {w}x{h} px showing the whole {size} pt window ({scale} px per point)."
            result = {"content": [{"text": summary}, {"mimeType": "image/png", "data": b64}]}
        elif name == "tap" and (testing_recovery or mirrored):
            taps += 1
            with open("taps", "a") as log:
                print(json.dumps(msg["params"]["arguments"], sort_keys=True), file=log)
            if case == "lost":
                # The input reached the server, but no reply ever reaches the CLI.
                # Keep recording requests so that a resend or a later capture shows.
                replies_lost = True
                continue
            if not mirrored:
                image = party
            result = {"content": []}
        else:
            raise RuntimeError(name)
        print(json.dumps({"jsonrpc": "2.0", "id": msg["id"], "result": result}), flush=True)


def write_mirrored_list(prefix: Path, fixture: Path) -> None:
    """Register a calibrated 868x440 support list on which no candidate matches.

    The list carries the JP support anchor, a header marker and a scrollbar
    thumb, so the CLI reads a calibrated list and plans a routine scrollbar tap.
    Writes ``list.png``, the mirror preview templates and a portrait library
    under ``prefix``. Templates the list must not match are random noise.
    """
    templates = prefix / "templates"
    (templates / "preview.json").write_text(
        '{"size":[868,440],"viewport":[98,39,697,392],"battle":{"skills":43,"master":117,"cards":86}}')
    anchor = prefix / "upstream/mash/src-tauri/resources/servers/jp/templates/screen_support/button_support_form_confirm.png"
    image = cv2.resize(cv2.imread(str(fixture), 0), (868, 440))
    marker = image[52:72, 650:670].copy()
    assert cv2.imwrite(str(templates / "preview-support.png"), marker)
    image[:, :] = 24
    image[52:72, 650:670] = marker
    image[160:184, 695:744] = cv2.resize(cv2.imread(str(anchor), 0), (49, 24), interpolation=cv2.INTER_AREA)
    image[135:166, 785:789] = 230
    assert cv2.imwrite(str(prefix / "list.png"), image)
    # The same list after it moved by itself: the scrollbar thumb is 40 px lower.
    image[135:166, 785:789] = 24
    image[175:206, 785:789] = 230
    assert cv2.imwrite(str(prefix / "list-scrolled.png"), image)
    noise = np.random.default_rng(33)
    for name in ["attack", "cards", "hud", "master-cooldown", "master", "menu", "party",
                 "refresh-dialog", "refresh-yes", "refresh", "start", "turn-1", "wave-1"]:
        patch = noise.integers(0, 256, (20, 24, 3), dtype=np.uint8)
        assert cv2.imwrite(str(templates / f"preview-{name}.png"), patch)
    library = prefix / "support-library/new"
    library.mkdir(parents=True)
    portrait = noise.integers(0, 256, (68, 85, 3), dtype=np.uint8)
    assert cv2.imwrite(str(library / "portrait-noise.png"), portrait)


def exercise(binary: str, case: str, monitor: str | None = None,
             fast: bool = False) -> tuple[list[str], list[str], bool] | None:
    """Run one fake-MCP case and return what the CLI sent.

    With ``fast`` the same stub is also installed as the fast transport, so the
    CLI takes its fast input path under the same scenario. The generic run cases
    return ``(events, tap arguments, failed)``; other cases return ``None``.
    """
    base = Path.cwd()
    with TemporaryDirectory() as directory:
        root = Path(directory)
        prefix = root / ".local"
        stub = prefix / "upstream/mirror/.build/release/mirroir-mcp"
        stub.parent.mkdir(parents=True)
        (prefix / "upstream/mash").symlink_to(base / ".local/upstream/mash", target_is_directory=True)
        mirror = prefix / "upstream/mirror"
        git = ["git", "-C", str(mirror), "-c", "core.hooksPath=/dev/null"]
        subprocess.run([*git, "init", "-q"], check=True)
        subprocess.run([*git, "-c", "user.name=Fixture", "-c", "user.email=test@example.invalid",
                        "commit", "--no-gpg-sign", "-qm", "fixture", "--allow-empty"], check=True)
        pins = json.loads((base / "upstream.lock.json").read_text())
        pins["mirror"]["sha"] = subprocess.check_output([*git, "rev-parse", "HEAD"], text=True).strip()
        (root / "upstream.lock.json").write_text(json.dumps(pins))
        window_probe = "#!/bin/sh\necho 1\n"
        if case == "recovered":
            window_probe = """#!/bin/sh
if [ "$(grep -c '^status$' events)" -eq 7 ]; then
    exit 75
fi
echo 1
"""
        if case in WINDOW_ID_CASES:
            window_probe = """#!/bin/sh
n="$(grep -c '^status$' events)"
case "%s:$n" in
window-id-startup:1|window-id-*:7) exit 1 ;;
window-id-persistent:*) if [ "$n" -gt 7 ]; then exit 1; fi ;;
window-id-replaced:8) echo 2; exit 0 ;;
esac
echo 1
""" % case
        if case in WINDOW_REASON_CASES:
            window_probe = ("#!/bin/sh\n[ \"$(grep -c '^status$' events)\" -ge 7 ] && exit %d\necho 1\n"
                            % WINDOW_REASON_CASES[case])
        if case == "window-id-hidden-transient":
            window_probe = "#!/bin/sh\n[ \"$(grep -c '^status$' events)\" -eq 7 ] && exit 76\necho 1\n"
        (prefix / "window-id").write_text(window_probe)
        (prefix / "window-id").chmod(0o755)
        (prefix / "catalog.json").write_text(json.dumps({"parties": {"p": "p.png"}}))
        yaml = "version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 1\nturns: [{wave: 1, actions: []}]\n"
        if case.startswith("gui-"):
            yaml += "confirm_departure: true\n"
        if case == "gui-pause":
            yaml += "record_screen: true\nrecord_scope: run\n"
        (root / "q.yaml").write_text(yaml)
        fixture = base / ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/support/jp_select.png"
        (prefix / "templates").mkdir()
        for file in ["templates/selected-1.png", "templates/selected-2.png"]:
            (prefix / file).symlink_to(fixture)
        if case.startswith("gui-") or case in TRANSPORT_CASES:
            for file, png in [
                ("support.png", fixture),
                ("p.png", fixture.parent.parent / "team/confirm.png"),
            ]:
                image = cv2.resize(cv2.imread(str(png)), (1280, 720), interpolation=cv2.INTER_AREA)
                assert cv2.imwrite(str(prefix / file), image)
        else:
            (prefix / "p.png").symlink_to(fixture)
        if case in MIRRORED_CASES:
            write_mirrored_list(prefix, fixture)
            yaml = yaml.replace("support: {}", "mirrored: true\nsupport: {images: {portrait: new}}")
            (root / "q.yaml").write_text(yaml)
        stub.write_text('#!/bin/sh\nexec "' + sys.executable + '" "' + str(Path(__file__).resolve()) + '" server ' + case + '\n')
        stub.chmod(0o755)
        if fast:
            fast_stub = prefix / "mirroir-mcp-fast"
            fast_stub.write_text(stub.read_text().replace("server " + case, "server " + case + " fast"))
            fast_stub.chmod(0o755)
        if case == "crops-iphone":
            # Use the JP button as a stand-in for a locally registered English
            # anchor. Only the party folder has it; there is no default library.
            region = prefix / "servers/en"
            folder = region / "team"
            folder.mkdir(parents=True)
            (region / "catalog.json").write_text('{"party_templates":{"p":"team"}}')
            (folder / "preview.json").write_text(
                '{"size":[868,440],"viewport":[98,39,697,392],"battle":{"skills":43,"master":117,"cards":86}}')
            yaml = yaml.replace("support: {}", "server: en\nmirrored: true\nsupport: {images: {portrait: new}}")
            (root / "q.yaml").write_text(yaml)
            anchor = prefix / "upstream/mash/src-tauri/resources/servers/jp/templates/screen_support/button_support_form_confirm.png"
            (folder / "server-en-button_support_form_confirm.png").symlink_to(anchor)
            image = cv2.resize(cv2.imread(str(fixture), 0), (868, 440))
            marker = image[52:72, 650:670].copy()
            assert cv2.imwrite(str(folder / "preview-support.png"), marker)
            image[:, :] = 24
            image[52:72, 650:670] = marker
            image[160:184, 695:744] = cv2.resize(cv2.imread(str(anchor), 0), (49, 24), interpolation=cv2.INTER_AREA)
            image[135:166, 785:789] = 230
            (prefix / "p.png").unlink()
            assert cv2.imwrite(str(prefix / "p.png"), image)
            cropper = Path(binary).with_name("support-crops")
            run = subprocess.run([cropper, "--live", "--profile-library", "--quest", "q.yaml"],
                                 cwd=root, timeout=30, env={**os.environ, "HOME": directory},
                                 capture_output=True, text=True)
            assert run.returncode == 0, run.stderr
            result = json.loads(run.stdout)
            assert result["server"] == "en" and len(result["rows"]) == 1
            assert all(item.get("png") and item["status"] == "unmatched" for item in result["rows"][0])
            assert not (region / "support-library").exists()
            events = (root / "events").read_text().splitlines()
            assert events.count("screenshot") == 2
            assert set(events) <= {"initialize", "notifications/initialized", "status", "screenshot"}
            return
        if case == "crops-ui":
            helper = root / "target/debug/support-crops"
            helper.parent.mkdir(parents=True)
            helper.symlink_to(Path(binary).resolve().with_name("support-crops"))
            (root / "fixture-only").touch()
            subprocess.run([monitor, "--mock-bridge"], cwd=root, timeout=30,
                           env={**os.environ, "HOME": directory}, check=True)
            events = (root / "events").read_text().splitlines()
            assert events.count("screenshot") == 2
            assert set(events) <= {"initialize", "notifications/initialized", "status", "screenshot"}
            saved = list((prefix / "support-library").rglob("*.png"))
            assert len(saved) == 1 and saved[0].name.startswith("portrait-")
            return
        if case == "crops":
            (prefix / "catalog.json").unlink()
            cropper = Path(binary).with_name("support-crops")
            initial = set(prefix.rglob("*"))
            for variant in ["crops", "crops-changed"]:
                stub.write_text(stub.read_text().replace("server crops", "server " + variant))
                run = subprocess.run([cropper, "--live", "--profile-library", "--quest", "q.yaml"],
                                     cwd=root, timeout=30, env={**os.environ, "HOME": directory},
                                     capture_output=True, text=True)
                if variant == "crops":
                    assert run.returncode == 0, run.stderr
                    preview = json.loads(run.stdout)
                    assert preview["server"] == "jp" and preview["rows"]
                    for row in preview["rows"]:
                        assert len(row) == 6
                        for item in row:
                            assert base64.b64decode(item["png"]).startswith(b"\x89PNG")
                else:
                    assert run.returncode and not run.stdout
                    assert "候補が変わりました" in run.stderr, run.stderr
                events = (root / "events").read_text().splitlines()
                assert events.count("screenshot") == 2
                assert set(events) <= {"initialize", "notifications/initialized", "status", "screenshot"}
                (root / "events").unlink()
                assert set(prefix.rglob("*")) == initial
            return
        if case == "check":
            assert not (root / ".venv").exists()
            def check():
                return subprocess.run([binary, "check", "q.yaml"], cwd=root,
                                      capture_output=True, text=True, timeout=30)
            result = check()
            assert result.returncode == 0, result.stderr
            assert not (root / "events").exists() and not (prefix / "runs.sqlite3").exists()
            def cli(*args):
                return subprocess.run([binary, *args], cwd=root, capture_output=True,
                                      text=True, timeout=30)
            digest = cli("check", "q.yaml", "--print-digest")
            assert digest.returncode == 0, digest.stderr
            key = digest.stdout.strip()
            assert len(key) == 64 and int(key, 16)
            assert cli("check", "q.yaml", "--print-digest", "--yaml-only").returncode != 0
            profile = root / "q.yaml"
            profile.write_text(profile.read_text() + "\n# changed after confirmation\n")
            stale = cli("run", "q.yaml", "--expected-digest", key)
            assert stale.returncode != 0 and "設定・手本" in stale.stderr, stale.stderr
            assert not (root / "events").exists()
            pins["mirror"]["sha"] = "0" * 40
            (root / "upstream.lock.json").write_text(json.dumps(pins))
            result = check()
            assert result.returncode != 0 and "mirror" in result.stderr
            return
        if case.startswith("gui-"):
            exercise_monitor(root, binary, monitor, case)
            return
        env = {key: value for key, value in os.environ.items() if key != "FGO_STOCK_MIRROR"}
        run = subprocess.run([binary, "inspect" if case == "readonly" else "run", "q.yaml"],
                             cwd=root, timeout=90, env={**env, "HOME": directory},
                             capture_output=True, text=True)
        events = (root / "events").read_text().splitlines()
        allowed = {"initialize", "notifications/initialized", "status", "screenshot"}
        if case != "readonly":
            allowed.add("tools/list")
        if case in TRANSPORT_CASES | MIRRORED_CASES:
            allowed.add("tap")
        assert set(events) <= allowed, events
        if case == "recovered":
            assert events.count("tap") == 2 and run.returncode != 0, (events, run.stderr)
            second_tap = len(events) - 1 - events[::-1].index("tap")
            assert events[second_tap - 4:second_tap] == ["status", "screenshot"] * 2, events
            assert "Mission Control終了 画面を再確認" in run.stderr, run.stderr
            assert "ミラーリング未接続" in run.stderr, run.stderr
        elif case in WINDOW_REASON_CASES:
            # Re-read like a missing window, then the stop names the reason.
            assert run.returncode != 0 and events.count("tap") == 1, (events, run.stderr)
            assert events[-1] == "status" and events.count("status") == 10, (events, run.stderr)
            tag = {76: "[MIRROR_WINDOW_HIDDEN]", 77: "[MIRROR_WINDOW_HIDDEN]",
                   78: "[MIRROR_WINDOW_AMBIGUOUS]"}[WINDOW_REASON_CASES[case]]
            assert tag in run.stderr and "ミラーリングウインドウを特定できません" in run.stderr, run.stderr
        elif case == "window-id-hidden-transient":
            # A briefly hidden window recovers like the transient missing one.
            assert run.returncode != 0 and events.count("tap") == 2, (events, run.stderr)
            second_tap = len(events) - 1 - events[::-1].index("tap")
            assert events[second_tap - 5:second_tap] == ["status", "status", "screenshot", "status", "screenshot"], events
            assert "同じミラーリングウインドウを再確認" in run.stderr, run.stderr
        elif case in WINDOW_ID_CASES:
            assert run.returncode != 0, (events, run.stderr)
            if case == "window-id-transient":
                assert events.count("tap") == 2, (events, run.stderr)
                second_tap = len(events) - 1 - events[::-1].index("tap")
                assert events[second_tap - 5:second_tap] == ["status", "status", "screenshot", "status", "screenshot"], events
                assert "同じミラーリングウインドウを再確認" in run.stderr, run.stderr
                assert "ミラーリング未接続" in run.stderr, run.stderr
            elif case == "window-id-startup":
                assert events.count("tap") == 0 and events.count("status") == 1, (events, run.stderr)
                assert "ミラーリングウインドウを特定できません" in run.stderr, run.stderr
            else:
                assert events.count("tap") == 1, (events, run.stderr)
                assert events[-1] == "status", (events, run.stderr)
                assert events.count("status") == (10 if case == "window-id-persistent" else 8), (events, run.stderr)
                expected = "ミラーリングウインドウを特定できません" if case == "window-id-persistent" else "再確認中にミラーリングウインドウが変更されました"
                assert expected in run.stderr, run.stderr
        elif case == "changed-dialog":
            assert events.count("tap")==1 and run.returncode!=0, (events,run.stderr)
            assert events[-2:]==["status","screenshot"] and "直前の画面" in run.stderr, (events,run.stderr)
        elif case == "moved":
            assert events.count("tap") == 1 and run.returncode != 0, (events, run.stderr)
            assert "window changed" in run.stderr, run.stderr
        elif case == "disconnected":
            # The final status before the second tap is a disconnect: no image, no input.
            assert events.count("tap") == 1 and run.returncode != 0, (events, run.stderr)
            assert events[-1] == "status" and "ミラーリング未接続" in run.stderr, (events, run.stderr)
            # Stopped by the pre-dispatch window check, not by a capture diagnostic.
            assert "[MIRROR_CONNECTION]" not in run.stderr, run.stderr
        elif case == "lost":
            # The server keeps recording without replying. The unanswered tap is
            # neither sent again nor followed by another capture.
            assert events.count("tap") == 1 and events[-1] == "tap", events
            assert run.returncode != 0 and "timed out" in run.stderr, run.stderr
        elif case == "mirrored-sent":
            assert events.count("tap") == 1 and run.returncode != 0, (events, run.stderr)
            assert "一時停止" in run.stderr, run.stderr
        elif case in MIRRORED_CASES:
            # The routine scrollbar tap is prepared, then the final check stops it.
            assert "tap" not in events and run.returncode != 0, (events, run.stderr)
            reason = {"mirrored-moved": "window changed", "mirrored-disconnected": "ミラーリング未接続",
                      "mirrored-changed": "直前の画面"}[case]
            assert reason in run.stderr, run.stderr
            if case == "mirrored-disconnected":
                assert events[-1] == "status", events
                # Not a capture retry: the pre-dispatch window check stops at once.
                assert "[MIRROR_CONNECTION]" not in run.stderr and "ミラーリングを再確認" not in run.stderr
        elif case == "readonly":
            assert run.returncode == 0 and events.count("screenshot") == 1, run.stderr
        elif case == "interrupt":
            assert run.returncode != 0 and "手動停止" in run.stderr, run.stderr
        else:
            assert events.count("screenshot") == 3 and "直前の画面" in run.stderr, (events, run.stderr)
        if case == "readonly":
            return None
        transport = "fast" if fast else "stock"
        assert (root / "transport").read_text().split() == [transport], transport
        assert ("座標タップ 高速版" if fast else "座標タップ 標準版") in run.stderr, run.stderr
        taps = (root / "taps").read_text().splitlines() if (root / "taps").exists() else []
        return events, taps, run.returncode != 0


def exercise_monitor(root, binary, monitor, case):
    target = root / "target/debug"
    target.mkdir(parents=True)
    (target / "fgo").symlink_to(Path(binary).resolve())

    def request(*args, ok=True):
        command = [monitor, "--root", str(root), "--profile", "q.yaml", *args]
        result = subprocess.run(command, cwd=root, timeout=10, capture_output=True, text=True,
                                env={**os.environ, "HOME": str(root)})
        assert (result.returncode == 0) == ok, (command, result.stdout, result.stderr)
        return json.loads(result.stdout) if ok and result.stdout else None

    def wait(expected):
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            snapshot = request()
            if expected(snapshot):
                return snapshot
            time.sleep(.05)
        raise AssertionError(snapshot)

    digest = request("preflight")["digest"]
    request("control", "", "0", "start", "--digest", digest)
    if case == "gui-permission":
        stopped = wait(lambda state: "permissions.json" in state["detail"])
        # Nothing was recorded, so the same settings can start once allowed.
        assert stopped["runId"] == "" and not stopped["runs"], stopped
        assert "screenshot" not in (root / "events").read_text()
        wait(lambda state: state["canStart"])
        return
    current = wait(lambda state: state.get("confirmation"))
    run, pid, token = current["runId"], str(current["pid"]), current["processToken"]
    initial = current["confirmation"]
    assert initial["runId"] == run and initial["kind"] == "support", initial

    def taps():
        return (root / "events").read_text().splitlines().count("tap")

    assert taps() == 0 and current["departures"] == 0
    request("departure", run, pid, "--process-token", token, "--challenge", initial["challenge"], "approve")
    current = wait(lambda state: (state.get("confirmation") or {}).get("kind") == "start")
    prompt = current["confirmation"]
    assert prompt["runId"] == run and prompt["challenge"] != initial["challenge"], prompt

    def respond(*, id=run, process=pid, process_token=token, challenge=prompt["challenge"],
                answer="approve", ok=True):
        request("departure", id, process, "--process-token", process_token,
                "--challenge", challenge, answer, ok=ok)

    assert taps() == 1 and current["departures"] == 0
    respond(challenge=initial["challenge"], ok=False)
    if case == "gui-approve":
        respond(id="old-run", ok=False)
        respond(process=str(int(pid) + 1), ok=False)
        respond(process_token="old-process", ok=False)
        respond(challenge="old-prompt", ok=False)
        assert taps() == 1 and request()["confirmation"] == prompt
        respond()
        settled = wait(lambda state: state["departures"] == 1
                       and not state.get("confirmation") and taps() == 2)
        respond(ok=False)
        assert settled["wins"] == 0 and taps() == 2
    elif case == "gui-pause":
        base = [monitor, "--root", str(root), "--profile", "q.yaml", "control", run, pid]
        (root / "pause.json").write_text(json.dumps([
            [*base, mode, "--process-token", token, "--pause-epoch", str(epoch)]
            for epoch, mode in enumerate(["pause", "continue"])]))
        respond()
        settled = wait(lambda state: state["state"] == "停止"
                       and "承認を取り直してください" in state["detail"])
        assert (root / "paused").exists()
        # Only the support list was reached, which a battle clip would leave out.
        wait(lambda state: not state.get("processToken"))
        assert list((root / ".local/recordings").glob("screen-*-01-*.apng"))
        assert settled["departures"] == 0 and taps() == 1
    elif case == "gui-reject":
        respond(answer="reject")
        settled = wait(lambda state: state["state"] == "停止" and "取り消しました" in state["detail"])
        assert settled["departures"] == 0 and taps() == 1
    elif case == "gui-stop":
        request("control", run, pid, "stop", "--process-token", token)
        settled = wait(lambda state: state["state"] == "停止")
        respond(ok=False)
        assert settled["departures"] == 0 and taps() == 1
    else:
        (root / "changed").touch()
        settled = wait(lambda state: state["state"] == "停止"
                       and "確認中に画面が変わりました" in state["detail"])
        respond(ok=False)
        assert settled["departures"] == 0 and taps() == 1
    wait(lambda state: not state.get("processToken"))


if __name__ == "__main__":
    if sys.argv[1] == "server":
        server(*sys.argv[2:])
    elif sys.argv[2].startswith("parity-"):
        from transport_parity import compare_transports
        compare_transports(exercise, sys.argv[1], sys.argv[2].removeprefix("parity-"))
    else:
        exercise(sys.argv[1], sys.argv[2], *sys.argv[3:])
