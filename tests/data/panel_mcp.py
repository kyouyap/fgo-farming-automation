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

    def run(case, token=None, ok=True):
        Path("case").write_text(case)
        args = [binary, "task.yaml"]
        if token:
            args += ["--approve-once", token]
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
    assert not (local / "runs.sqlite3").exists()


if __name__ == "__main__":
    if sys.argv[1] == "stub":
        server()
    else:
        exercise(sys.argv[1], Path(sys.argv[2]))
