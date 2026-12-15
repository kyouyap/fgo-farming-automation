#!/usr/bin/env python3
"""Compare the offline Rust recognizer and current Python worker on the same saved PNGs."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
from time import perf_counter

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from vision.support import Recognizer
from vision.worker import recognize


NUMBERS = ("wave", "turn", "ap", "ap_cap", "selected", "quantity", "quantity_max", "after_ap", "bronze_required", "stock")
POSITIONS = ("items", "confirm_at")


def project(result):
    return {
        "screen": result.get("screen", "unknown"),
        **({key: result.get(key) for key in ("cards", "nps", "picks")}
           if result.get("screen") == "cards" else {}),
        "numbers": {key: result[key] for key in NUMBERS if result.get(key) not in (None, {})},
        "positions": {key: result[key] for key in POSITIONS if result.get(key) not in (None, {})},
        **({"error": result["error"]} if "error" in result else {}),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--templates", type=Path, required=True)
    parser.add_argument("--catalog", type=Path, help="Optional existing recognition catalog JSON")
    parser.add_argument("frames", nargs="+", type=Path)
    args = parser.parse_args()
    catalog = json.loads(args.catalog.read_text()) if args.catalog else {}
    catalog.update(mirrored=True, templates=str(args.templates))
    native = subprocess.run(
        [args.binary, "--templates", args.templates, *args.frames],
        check=True,
        capture_output=True,
        text=True,
    )
    rows = [json.loads(line) for line in native.stdout.splitlines()]
    reader = Recognizer()
    try:
        for frame, rust in zip(args.frames, rows, strict=True):
            if rust["frame"] != str(frame):
                raise ValueError(f"Rust response is out of order: {rust['frame']}")
            png = frame.read_bytes()
            start = perf_counter()
            try:
                legacy = recognize(reader, png, catalog, [0, 0])
            except (ValueError, OSError) as error:
                legacy = {"error": str(error)}
            elapsed = (perf_counter() - start) * 1000
            python_result = project(legacy)
            rust_result = project(rust["recognition"])
            comparison = {
                "frame": frame.name,
                "python": {**python_result, "elapsed_ms": round(elapsed, 3)},
                "rust": {**rust_result, "elapsed_ms": round(rust["elapsed_ms"], 3)},
                "difference_ms": round(rust["elapsed_ms"] - elapsed, 3),
                "different": [key for key in sorted(python_result.keys() | rust_result.keys())
                              if python_result.get(key) != rust_result.get(key)],
            }
            print(json.dumps(comparison, ensure_ascii=False))
    finally:
        reader.close()


if __name__ == "__main__":
    main()
