"""Compare warm Rust and legacy Python recognition on a private reference manifest."""
import argparse
from collections import Counter
import json
import math
import os
from pathlib import Path
from statistics import median
import subprocess
import sys
from time import perf_counter_ns


REPO = Path(__file__).resolve().parents[2]
TIMINGS = "recognition_timings "


def run_python(cases, root, warmups):
    from reference_frames import Recognizer, recognize, reference_catalog

    base = root / ".local"
    index = json.loads((base / "catalog.json").read_text())
    catalogs = {variant: reference_catalog(base, index, variant) for variant in ("karna", "melu")}
    frames = [(root / case["frame"]).read_bytes() for case in cases]
    timings = []
    reader = Recognizer()
    try:
        for pass_index in range(warmups + 1):
            for i, (case, frame) in enumerate(zip(cases, frames, strict=True), 1):
                catalog = catalogs[case["variant"]]
                start = perf_counter_ns()
                try:
                    actual = recognize(reader, frame, catalog, [0, 0])
                except Exception:
                    raise ValueError(f"recognition failed for frame {i}") from None
                elapsed = perf_counter_ns() - start
                if actual != case["expected"]:
                    raise ValueError(f"observation differs for frame {i}")
                if pass_index == warmups:
                    timings.append(elapsed)
    finally:
        reader.close()
    print(TIMINGS + json.dumps(timings))


def collect(command, env, count, engine):
    result = subprocess.run(command, cwd=REPO, env=env, capture_output=True, text=True)
    if result.returncode:
        raise ValueError(f"{engine} pass failed (exit {result.returncode})")
    lines = [line.removeprefix(TIMINGS) for line in result.stdout.splitlines() if line.startswith(TIMINGS)]
    if len(lines) != 1:
        raise ValueError(f"{engine} produced no unique timing record")
    samples = json.loads(lines[0])
    if len(samples) != count or any(type(value) is not int or value <= 0 for value in samples):
        raise ValueError(f"{engine} produced invalid timings")
    return samples


def p95(samples):
    return sorted(samples)[math.ceil(len(samples) * 0.95) - 1]


def milliseconds(ns):
    return ns / 1_000_000


def stats(samples):
    return {"p50_ms": milliseconds(median(samples)), "p95_ms": milliseconds(p95(samples))}


def benchmark(args, cases):
    env = dict(os.environ, FGO_REFERENCE_FRAMES=str(args.manifest),
               FGO_REFERENCE_ROOT=str(args.reference_root), FGO_REFERENCE_WARMUPS=str(args.warmups))
    rust = ["cargo", "test", "--locked", "--quiet", "--profile", args.profile, "--test", "live_vision",
            "--", "--ignored", "--exact", "--nocapture", "saved_observations_match_the_live_reader"]
    python = [sys.executable, str(Path(__file__).resolve()), str(args.manifest),
              "--reference-root", str(args.reference_root), "--warmups", str(args.warmups), "--python-pass"]
    commands = {"rust": rust, "python": python}
    if args.compare_rust:
        commands = {
            name: [str(binary), "--ignored", "--exact", "--nocapture",
                   "saved_observations_match_the_live_reader"]
            for name, binary in zip(("before", "after"), args.compare_rust)
        }
    runs = {name: [] for name in commands}
    for i in range(args.runs):
        order = list(commands.items())
        if i % 2:
            order.reverse()
        for engine, command in order:
            runs[engine].append(collect(command, env, len(cases), engine))

    return {
        "frames": len(cases),
        "screen_counts": dict(Counter(case["expected"]["screen"] for case in cases)),
        "runs_per_engine": args.runs,
        "warmup_passes": args.warmups,
        "rust_profile": "prebuilt" if args.compare_rust else args.profile,
        "summary": {engine: stats([sample for run in batches for sample in run])
                    for engine, batches in runs.items()},
        "runs": {engine: [dict(stats(run), total_ms=milliseconds(sum(run))) for run in batches]
                 for engine, batches in runs.items()},
        "per_frame": [
            {
                "index": i + 1,
                "screen": case["expected"]["screen"],
                **{engine: stats([run[i] for run in batches]) for engine, batches in runs.items()},
            }
            for i, case in enumerate(cases)
        ],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=lambda value: Path(value).resolve())
    parser.add_argument("--reference-root", type=lambda value: Path(value).resolve(), default=REPO)
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--warmups", type=int, default=1)
    parser.add_argument("--profile", default="dev")
    parser.add_argument("--compare-rust", type=lambda value: Path(value).resolve(),
                        nargs=2, metavar=("BEFORE", "AFTER"),
                        help="Compare two trusted live_vision test executables on identical inputs")
    parser.add_argument("--python-pass", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.runs < 1 or args.warmups < 0:
        parser.error("runs must be positive and warmups must be nonnegative")
    try:
        cases = [json.loads(line) for line in args.manifest.read_text().splitlines()]
        if not cases:
            parser.error("manifest is empty")
        if args.python_pass:
            run_python(cases, args.reference_root, args.warmups)
        else:
            print(json.dumps(benchmark(args, cases), indent=2))
    except ValueError as error:
        parser.error(str(error))
    except (KeyError, OSError):
        parser.error("cannot load benchmark input or start recognizer")


if __name__ == "__main__":
    main()
