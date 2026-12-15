"""Mock the mirroring process in an isolated cwd. Never connects to a device."""
import base64
import json
import os
from pathlib import Path
import shlex
import sqlite3
import subprocess
import sys


def server():
    captures = statuses = 0
    for line in sys.stdin:
        msg = json.loads(line)
        if "id" not in msg:
            continue
        name = msg.get("params", {}).get("name", msg["method"])
        case = Path("case").read_text()
        if name == "initialize":
            data = {"protocolVersion": "2025-11-25"}
        elif name == "status":
            statuses += 1
            x = 26 if case == "move" and statuses >= 4 else 20
            status = f"Connected — mirroring active (window: 320x180 pt, pos=({x},40), landscape)"
            data = {"content": [{"text": status}]}
        elif name == "screenshot":
            captures += 1
            file = Path("screen").read_text()
            if (case, captures) in {("change", 3), ("late", 4)}:
                file = "other"
            data = {"content": [
                {"text": "Screenshot: 320x180 px showing the whole 320x180 pt window (1 px per point)."},
                {"mimeType": "image/png", "data": base64.b64encode(Path(file).read_bytes()).decode()},
            ]}
        elif name == "tap":
            with open("touches", "a") as f:
                print(json.dumps(msg["params"]["arguments"]), file=f)
            if case.startswith("fp"):
                Path("screen").write_text({"before": "success", "success": "other", "other": "last"}[Path("screen").read_text()])
            elif case.startswith("batch") and Path("screen").read_text() == "success":
                Path("screen").write_text("other" if case == "batch-change" else "before")
            else:
                Path("screen").write_text("success")
            if case == "lost":
                return
            data = {"content": []}
        else:
            raise AssertionError(name)
        print(json.dumps({"jsonrpc": "2.0", "id": msg["id"], "result": data}), flush=True)


def exercise(binary, root):
    base = Path.cwd()
    local = root / ".local"
    mirror = local / "upstream/mirror"
    stub = mirror / ".build/release/mirroir-mcp"
    stub.parent.mkdir(parents=True)
    (local / "upstream/mash").symlink_to(base / ".local/upstream/mash", target_is_directory=True)
    git = ["git", "-C", str(mirror), "-c", "core.hooksPath=/dev/null"]
    subprocess.run([*git, "init", "-q"], check=True)
    subprocess.run([*git, "-c", "user.name=Fixture", "-c", "user.email=test@example.invalid",
                    "commit", "--no-gpg-sign", "-qm", "fixture", "--allow-empty"], check=True)
    pins = json.loads((base / "upstream.lock.json").read_text())
    pins["mirror"]["sha"] = subprocess.check_output([*git, "rev-parse", "HEAD"], text=True).strip()
    (root / "upstream.lock.json").write_text(json.dumps(pins))
    stub.write_text("#!/bin/sh\nexec /usr/bin/python3 " + shlex.quote(str(Path(__file__).resolve())) + " stub\n")
    stub.chmod(0o755)
    probe = local / "window-id"
    probe.write_text("#!/bin/sh\necho 1\n")
    probe.chmod(0o755)
    profile = Path(__file__).with_name("gift-panel.yaml").read_text()
    os.chdir(root)
    Path("touches").touch()

    def run(case, token=None, ok=True, limit=None):
        Path("case").write_text(case)
        args = [binary, "task.yaml"]
        if limit is not None:
            args += ["--batch-limit", str(limit)]
        if token:
            args += ["--approve-batch" if limit else "--approve-once", token]
        out = subprocess.run(args, capture_output=True, text=True, timeout=20)
        assert (out.returncode == 0) == ok, (case, out.stdout, out.stderr)
        if ok:
            return json.loads(out.stdout)

    Path("screen").write_text("before")
    for value in ["!digits [318,40,40,30]", "!choices []",
                  "!choices [{image: success, rect: [130,40,40,30], value: 4}]"]:
        bad = profile.rsplit("quantity:", 1)[0] + "quantity: " + value + "\n"
        Path("task.yaml").write_text("job: edit\n" + bad)
        run("preview", ok=False)
        assert not (local / "actions/edit.sqlite3").exists()
    assert not Path("touches").read_text()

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
            run("reconcile", ok=False)
        assert [json.loads(x) for x in Path("touches").read_text().splitlines()] == [
            {"x": 230, "y": 132}
        ] * min(n, 2)
        with sqlite3.connect(local / f"actions/job-{n}.sqlite3") as db:
            assert db.execute("SELECT confirmed FROM action_receipts").fetchall() == [(int(case != "move"),)]
    # Isolate the next simulated workspace from the unconfirmed move.
    (local / "actions").rename(local / "move-fixture")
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
    assert len(Path("touches").read_text().splitlines()) == 4
    (local / "actions").rename(local / "late-fixture")
    for case, count in [("batch", 3), ("batch-change", 2), ("batch-no-advance", 1)]:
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
        res = run(case, batch, ok=case != "batch-change", limit=3)
        if res:
            assert res["completed"] == (2 if case == "batch" else 1)
            assert res["usage"]["count"] == res["completed"] * 5
        assert len(Path("touches").read_text().splitlines()) == count
        with sqlite3.connect(local / f"actions/{case}.sqlite3") as db:
            assert db.execute("SELECT sum(confirmed) FROM action_receipts").fetchone()[0] == (count+1)//2
    # Different layouts for successive balances. Every number and label must
    # have a positive visual match; no scripted observations enter the engine.
    def fp_panel(image, points, result=False, advance=False):
        fields = {"pool": "regular", "points": points}
        if not result:
            fields.update(draws=10, cost=2000, free_slots=10, balance_after=points-2000)
        lines = ["    - screen: friend_points" + ("_result" if result else ""),
                 f"      title: {{image: {image}, rect: [0,0,40,32]}}",
                 f"      button: {{image: {image}, rect: [200,120,60,25]}}",
                 "      advance: " + ("true" if advance else "false"), "      fields:"]
        for index, (name, value) in enumerate(fields.items()):
            lines.append(f"        {name}: !choices [{{image: {image}, rect: [{45+45*index},40,40,30], value: {value}}}]")
        return "\n".join(lines) + "\n"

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

    assert not (local / "runs.sqlite3").exists()


if __name__ == "__main__":
    if sys.argv[1] == "stub":
        server()
    else:
        exercise(sys.argv[1], Path(sys.argv[2]))
