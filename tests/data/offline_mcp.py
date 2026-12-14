"""Isolated fake server. Only the real JP fixture and vision worker are shared."""
import base64
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

import cv2


def server():
    image = cv2.imread(".local/p.png")
    captures = 0
    for line in sys.stdin:
        msg = json.loads(line)
        name = msg.get("params", {}).get("name", msg["method"])
        with open("events", "a") as log:
            print(name, file=log)
        if "id" not in msg:
            continue
        if name == "initialize":
            result = {"protocolVersion": "2025-11-25"}
        elif name == "status":
            result = {"content": [{"text": "Connected — mirroring active (window: 1280x720 pt, pos=(20,40), landscape)"}]}
        elif name == "screenshot":
            captures += 1
            if captures == 3:
                image = cv2.resize(image, (1280, 720))
            h, w = image.shape[:2]
            b64 = base64.b64encode(cv2.imencode(".png", image)[1]).decode()
            summary = f"Screenshot: {w}x{h} px showing the whole 1280x720 pt window ({w//1280} px per point)."
            result = {"content": [{"text": summary}, {"mimeType": "image/png", "data": b64}]}
        else:
            raise RuntimeError(name)
        print(json.dumps({"jsonrpc": "2.0", "id": msg["id"], "result": result}), flush=True)


def exercise(binary, case):
    base = Path.cwd()
    with TemporaryDirectory() as directory:
        root = Path(directory)
        prefix = root / ".local"
        stub = prefix / "upstream/mirror/.build/release/mirroir-mcp"
        stub.parent.mkdir(parents=True)
        for p in [".venv", ".local/upstream/mash"]:
            (root / p).symlink_to(base / p, target_is_directory=True)
        if case == "interrupt":
            (root / "vision").mkdir()
            (root / "vision/validate.py").symlink_to(base / "vision/validate.py")
            (root / "vision/worker.py").write_text(
                "import os,sys,time,signal\nsys.stdin.readline()\n"
                "os.kill(os.getppid(),signal.SIGINT)\ntime.sleep(4)\n")
        else:
            (root / "vision").symlink_to(base / "vision", target_is_directory=True)
        (root / "scripts").mkdir()
        (root / "scripts/prepare.py").write_text('import sys\nassert sys.argv[1:]==["--offline"]\n')
        (prefix / "window-id").write_text("#!/bin/sh\necho 1\n")
        (prefix / "window-id").chmod(0o755)
        (prefix / "catalog.json").write_text(json.dumps({"parties": {"p": "p.png"}}))
        (root / "q.yaml").write_text("version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 1\nturns: [{wave: 1, actions: []}]")
        fixture = base / ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/support/jp_select.png"
        (prefix / "templates").mkdir()
        for file in ["p.png", "templates/selected-1.png", "templates/selected-2.png"]:
            (prefix / file).symlink_to(fixture)
        stub.write_text('#!/bin/sh\nexec .venv/bin/python "' + str(Path(__file__).resolve()) + '" server\n')
        stub.chmod(0o755)
        run = subprocess.run([binary, "inspect" if case == "readonly" else "run", "q.yaml"],
                             cwd=root, timeout=25, env={**os.environ, "HOME": directory},
                             capture_output=True, text=True)
        events = (root / "events").read_text().splitlines()
        assert set(events) <= {"initialize", "notifications/initialized", "status", "screenshot"}, events
        if case == "readonly":
            assert run.returncode == 0 and events.count("screenshot") == 1, run.stderr
        elif case == "interrupt":
            assert run.returncode != 0 and "手動停止" in run.stderr, run.stderr
        else:
            assert events.count("screenshot") == 3 and "直前の画面" in run.stderr, (events, run.stderr)


if __name__ == "__main__":
    if sys.argv[1] == "server":
        server()
    else:
        exercise(sys.argv[1], sys.argv[2])
