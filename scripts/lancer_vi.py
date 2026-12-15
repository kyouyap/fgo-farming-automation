"""Run or resume one Lancer VI budget. Never start over after a stop."""
import fcntl
import json
import os
from pathlib import Path
import sqlite3
import sys
import signal
import unicodedata
import subprocess

os.chdir(Path(__file__).resolve().parents[1])
profile = Path("examples/lancer-vi.yaml").resolve()
db = Path(".local/runs.sqlite3")
if not db.is_file():
    sys.exit("周回台帳が見つかりません")
with sqlite3.connect(f"file:{db}?mode=ro", uri=True) as connection:
    runs = [json.loads(row[0]) for row in connection.execute("SELECT state FROM runs")
            if unicodedata.normalize("NFC", json.loads(row[0])["path"]) == unicodedata.normalize("NFC", str(profile))]
if len(runs) > 1 or (runs and runs[0]["finished"]):
    sys.exit("この予算は終了済み、または重複しています")
args = sys.argv[1:]
expected_pid = None
if args[:1] == ["--monitor"]:
    if len(args) != 4 or not runs or args[1] != runs[0]["id"]:
        sys.exit("表示中の台帳を確認できません。再読み込みしてください")
    expected_pid, mode = args[2:]
    modes = {"stop": ["--stop"], "support": [], "repeat": ["--repeat-support"],
             "battle": ["--turn-one"], "results": ["--results"], "refill": ["--repeat-refill"]}
    if mode not in modes:
        sys.exit("再開位置を選択してください")
    args = modes[mode]
    if mode != "stop" and (runs[0]["usage"]["pending"] or runs[0]["usage"]["selection"]):
        sys.exit("回復履歴が未確定です。台帳を確認してください")
if args in (["--status"], ["--stop"]):
    if not runs:
        sys.exit("予算付き実行はありません")
    run = runs[0]
    counts = run["usage"]["counts"]
    print(f"予算付き実行 {run['id']}  勝利 {run['wins']}  出撃 {run['departure']}"
          f"  使用・予約 赤銅 {counts.get('bronze', 0)}/200  白銀 {counts.get('silver', 0)}/10")
    if args == ["--status"]:
        with sqlite3.connect(f"file:{db}?mode=ro", uri=True) as journal:
            last = journal.execute(
                "SELECT datetime(created,'localtime'),event FROM events WHERE id=? ORDER BY rowid DESC LIMIT 1",
                (run["id"],),
            ).fetchone()
            win = journal.execute(
                "SELECT datetime(created,'localtime') FROM events WHERE id=? AND event='Victory' ORDER BY rowid DESC LIMIT 1",
                (run["id"],),
            ).fetchone()
        if win:
            print(f"最終勝利 {win[0]}")
        if last:
            print(f"最終記録 {last[0]} {last[1]}")
    pid_file = Path(".local/verify2/vi.pid")
    pid = int(pid_file.read_text()) if pid_file.exists() else 0
    cmd = subprocess.run(["ps", "-p", str(pid), "-o", "command="],
                         capture_output=True, text=True).stdout.strip() if pid > 1 else ""
    if not (cmd.startswith(f"fgo resume {run['id']} ") or cmd == f"fgo resume {run['id']}"
            or cmd in (f"fgo run {profile}", f"fgo run {profile} --repeat-refill")):
        sys.exit("対象プロセスを確認できません")
    if args == ["--stop"]:
        if expected_pid is not None and str(pid) != expected_pid:
            sys.exit("実行プロセスが変わりました。画面を再確認してください")
        os.kill(pid, signal.SIGINT)
        print("停止要求を送信しました")
    else:
        print(f"実行中 PID {pid}")
    sys.exit(0)
if args and args != ["--repeat-refill"] and (not runs or args not in (["--turn-one"], ["--results"], ["--repeat-support"])):
    sys.exit("再開位置を確認してください")
if runs:
    run = runs[0]
    if (run["usage"]["pending"] or run["usage"]["selection"]
            or (args != ["--results"] and run["active"] != (args == ["--turn-one"]))):
        sys.exit("回復・出撃履歴の照合が必要です " + run["id"])
    command = ["resume", run["id"], *args]
else:
    command = ["run", str(profile), *args]
pid_path = Path(".local/verify2/vi.pid")
pid_path.parent.mkdir(exist_ok=True)
# Serialize launcher requests even as the native runner takes over run.lock.
with open(".local/verify2/vi.launch", "a") as launch, open(".local/run.lock", "a") as lock:
    try:
        fcntl.flock(launch, fcntl.LOCK_EX | fcntl.LOCK_NB)
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        sys.exit("別の実行が進行中です")
    if expected_pid is not None:
        if (pid_path.read_text().strip() if pid_path.exists() else "0") != expected_pid:
            sys.exit("実行プロセスが変わりました。画面を再確認してください")
        if not os.access("target/debug/fgo", os.X_OK):
            sys.exit("周回プログラムが見つかりません")
        with open(".local/verify2/vi.log", "ab", buffering=0) as log:
            fcntl.flock(lock, fcntl.LOCK_UN)
            child = subprocess.Popen(["fgo", *command], executable="target/debug/fgo",
                                     stdin=subprocess.DEVNULL, stdout=log, stderr=log,
                                     start_new_session=True)
        pid_path.write_text(str(child.pid))
        sys.exit(0)
    pid_path.write_text(str(os.getpid()))
os.execv("target/debug/fgo", ["fgo", *command])
