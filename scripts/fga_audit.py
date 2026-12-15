"""Offline inventory and sanitized action timings for Epic 2. Run from repo root."""
import argparse
import csv
import hashlib
from pathlib import Path
import re
import statistics

BASE = Path("docs/epic2")
SHA = "972ff4c3469a2122da49054bb7210c29f15aa994"
# All production Kotlin sources in the four modules of the pinned Git tree.
SOURCE_DIGEST = "110b08047ffffbbf94f0bbee0f8618c18f16c6e2f3a22dafa21d6cac4093becb"
STAGES = ("rust", "tests", "frames", "device", "done")
LABELS = ("実装済み", "自動テスト済み", "保存画像検証済み", "実機検証済み", "完了")


def stage_of(row):
    label = "実装中" if row["work"] != "-" else "未着手"
    gap = False
    for stage, name in zip(STAGES, LABELS):
        if row[stage] == "-":
            gap = True
        elif gap:
            raise ValueError(f"missing prerequisite for {stage}")
        else:
            label = name
    return label


def core_settings(source):
    # Pinned FGA uses both immutable and mutable preference handles.
    return [key for key in re.findall(r"^    (?:override )?(?:val|var) (\w+)", source, re.M)
            if key != "sharedPrefs"]


def verified_sources(upstream, expected=SOURCE_DIGEST):
    files = sorted(path.relative_to(upstream).as_posix()
                   for module in ("app", "scripts", "prefs", "libautomata")
                   for path in (upstream / module / "src/main").rglob("*.kt"))
    digest = hashlib.sha256()
    for name in files:
        digest.update(name.encode() + b"\0" + hashlib.sha256((upstream / name).read_bytes()).digest())
    if not files or digest.hexdigest() != expected:
        raise ValueError(f"FGA production Kotlin sources differ from {SHA} ({len(files)} files)")
    return set(files)


# Digest of the sorted, newline-terminated production paths. This lets a
# checkout without upstream Kotlin files detect missing and replaced rows.
PATH_DIGEST = "fa631ed928b604f8e65492987ba06c9edc2ae0d9e3d61a784f22200ad8e6b3ea"


def validate_map(entries, features, expected=None):
    assigned = set()
    for item in entries:
        source = item.get("source")
        if (set(item) != {"source", "feature", "role", "note"}
                or not source or source in assigned or item["feature"] not in features
                or item["role"] not in ("behavior", "platform", "plumbing")
                or (item["note"] or "").strip() in ("", "-")):
            raise ValueError(f"invalid source map row: {source}")
        assigned.add(source)
    if expected is None:
        inventory_bytes = "".join(f"{name}\n" for name in sorted(assigned)).encode()
        if hashlib.sha256(inventory_bytes).hexdigest() != PATH_DIGEST:
            raise ValueError("source map differs from pinned inventory")
    elif assigned != expected:
        raise ValueError(f"source map inventory mismatch: {sorted(assigned ^ expected)}")
    return assigned


def inventory(upstream, details=False):
    with (BASE / "features.tsv").open() as f:
        rows = list(csv.DictReader(f, delimiter="\t"))
    if not rows or len({r["feature"] for r in rows}) != len(rows):
        raise ValueError("empty or duplicate feature")
    if {row["issue"] for row in rows} != {str(i) for i in [1, *range(4, 19)]}:
        raise ValueError("missing or unexpected feature owner")
    with (BASE / "source-map.tsv").open() as f:
        sources = validate_map(csv.DictReader(f, delimiter="\t"), {r["feature"] for r in rows})
    if upstream and verified_sources(upstream) != sources:
        raise ValueError("source map does not match upstream")
    print("mapped Kotlin files", len(sources))
    missing = []
    for row in rows:
        if row["issue"] not in {str(i) for i in range(1, 19) if i != 2}:
            missing.append(row["feature"])
        if not all(row.values()) or row["existing"] != "-" and not Path(row["existing"]).exists():
            raise ValueError(row["feature"])
        for source in row["source"].split(","):
            if source not in sources:
                raise ValueError(source)
        label = stage_of(row)
        if details:
            print(row["issue"], row["feature"], label, sep="\t")
        for stage in ("work", *STAGES):
            if row[stage] != "-" and not Path(row[stage]).is_file():
                raise ValueError(row[stage])
    for stage in STAGES:
        print(f"{stage} {sum(row[stage] != '-' for row in rows)}/{len(rows)}")
    print("unassigned", len(missing), *missing)
    if upstream:
        print("pinned Kotlin files", len(sources))
        lines = []
        for path in sorted(upstream.glob("prefs/**/*Core.kt")):
            for key in core_settings(path.read_text()):
                lines.append((str(path.relative_to(upstream)), key))
        with (BASE / "settings.tsv").open() as f:
            settings = list(csv.DictReader(f, delimiter="\t"))
        if not lines or lines != [(s["source"], s["key"]) for s in settings]:
            raise ValueError("upstream preference inventory changed")
        if any(s["issue"] not in {r["issue"] for r in rows} for s in settings):
            raise ValueError("unassigned setting")
        print("settings", len(lines))
    return bool(missing)


def trace(log, run):
    # Do not copy log fragments, user identifiers, candidate names or error details.
    marker = re.compile(r"^[a-f0-9]+ / (\d+)周 / Wave [^/]+ / ([A-Za-z]+(?:\([0-9A-Za-z, ]+\))?) / 使用・予約")
    timing = re.compile(r"確認と送信 (\d+)ms")
    active = False
    pending = None
    samples = []
    errors = 0
    reason = False
    for line in log.read_text().splitlines():
        match = marker.match(line)
        if match:
            active = int(match[1]) == run
            pending = match[2] if active else None
        elif active and line.startswith("Error:"):
            pending = None
            errors += 1
            print("stop")
            reason = True
        if active and reason and ("確認できません" in line or "変わりました" in line):
            for key in ("数量変更", "geometry", "rows", "master_spent"):
                if key in line:
                    print("reason", key)
                    reason = False
                    break
        elif pending and (duration := timing.match(line)):
            samples.append(int(duration[1]))
            print(pending, samples[-1])
            pending = None
    if not samples:
        raise ValueError("no timed actions")
    print("count", len(samples), "median_ms", statistics.median(samples),
          "range_ms", min(samples), max(samples), "errors", errors)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", type=Path, help=f"extracted FGA {SHA}")
    parser.add_argument("--log", type=Path)
    parser.add_argument("--run", type=int, default=49)
    parser.add_argument("--details", action="store_true")
    args = parser.parse_args()
    if args.log:
        trace(args.log, args.run)
    else:
        raise SystemExit(inventory(args.upstream, args.details))
