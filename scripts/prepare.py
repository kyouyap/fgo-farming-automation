"""Prepare only project-local pinned checkouts. Never start a device session."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
UPSTREAM = ROOT / ".local/upstream"


def git(path, *args):
    return subprocess.run(["git","-C",str(path),*args],check=True,
        capture_output=True,text=True).stdout.strip()


def verify(path, sha):
    try:
        return (Path(git(path, "rev-parse", "--show-toplevel")).resolve() == path.resolve()
                and git(path,"rev-parse","HEAD") == sha
                and not git(path,"status","--porcelain","--untracked-files=no"))
    except (OSError,subprocess.CalledProcessError):
        return False


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args()
    pins = json.loads((ROOT/"upstream.lock.json").read_text())
    for key, pin in pins.items():
        dest = UPSTREAM/key
        if not dest.exists() and not args.offline:
            dest.mkdir(parents=True)
            git(dest,"init","-q")
            git(dest,"fetch","--depth=1",f"https://github.com/{pin['repo']}.git",pin["sha"])
            git(dest,"checkout","--detach","FETCH_HEAD")
        if not verify(dest,pin["sha"]):
            sys.exit(f"{dest}: missing, different SHA or modified tracked files")
    mirror=UPSTREAM/"mirror"
    if not args.offline:
        subprocess.run(["swiftc","scripts/window.swift","-o",".local/window-id"],cwd=ROOT,check=True)
        subprocess.run(["swift","build","-c","release","--product","mirroir-mcp","-j","4"],
                       cwd=mirror,env={**os.environ,"MIRROIR_DISABLE_EMBACLE":"1"},check=True)
    mash=UPSTREAM/"mash"
    required=[mash/"src-tauri/resources/servers"/server/"templates" for server in ("jp","shared")]
    required += [mash/"sidecar/cv-runtime/models"/f"PP-OCRv6_{name}_small.onnx" for name in ("det","rec")]
    missing=[str(p) for p in required if not p.exists()]
    binary=mirror/".build/release/mirroir-mcp"
    if not os.access(binary,os.X_OK):
        missing.append(str(binary))
    if not os.access(ROOT/".local/window-id",os.X_OK):
        missing.append(".local/window-id")
    if missing:
        sys.exit("missing: "+", ".join(missing))
    print("Pinned upstream sources, OCR resources and mirroir-mcp ready")


if __name__=="__main__":
    main()
