#!/bin/bash
# Read-only acceptance of an uncommitted local frame. Never talks to the phone.
set -euo pipefail
: "${FGO_BIN:?set FGO_BIN to the engine under test}"
: "${FGO_PROFILE:?set FGO_PROFILE to the tested quest YAML}"
: "${FGO_OPENING_FRAME:?set FGO_OPENING_FRAME to the known Wave 1 / Turn 1 regression PNG}"
out="$("$FGO_BIN" inspect "$FGO_PROFILE" --image "$FGO_OPENING_FRAME")"
printf '%s\n' "$out"
grep -Fq '画面 battle / Wave Some(1)' <<<"$out"
grep -Eq 'ターン 1 .*マスタースキル 閉' <<<"$out"

# With the two optional local setup frames, exercise the actual decision and
# guarded dispatch path against a disposable replay journal.
if [[ -n "${FGO_OPENING_SUPPORT_FRAME:-}" || -n "${FGO_OPENING_PARTY_FRAME:-}" ]]; then
    : "${FGO_OPENING_SUPPORT_FRAME:?provide the populated support frame}"
    : "${FGO_OPENING_PARTY_FRAME:?provide the matching party frame}"
    scratch="$(mktemp -d)"
    trap 'rm -rf "$scratch"' EXIT
    python3 - "$scratch/frames.json" "$FGO_OPENING_SUPPORT_FRAME" \
        "$FGO_OPENING_PARTY_FRAME" "$FGO_OPENING_FRAME" <<'PY'
import json
from pathlib import Path
import struct
import sys

destination, *sources = map(Path, sys.argv[1:])
frames = []
for path, count in zip(sources, (3, 3, 12)):
    with path.open("rb") as file:
        png = file.read(24)
    assert png.startswith(b"\x89PNG\r\n\x1a\n")
    assert struct.unpack(">II", png[16:24]) in ((868, 440), (1736, 880))
    frames.extend(
        {"png": str(path.resolve()), "points": [868, 440], "delay_ms": 600}
        for _ in range(count)
    )
destination.write_text(json.dumps(frames))
PY
    "$FGO_BIN" replay "$FGO_PROFILE" "$scratch/frames.json" > "$scratch/replay.log"
    python3 - "$scratch/replay.log" <<'PY'
import json
from pathlib import Path
import sys

lines = Path(sys.argv[1]).read_text().splitlines()
intents = []
for line in lines:
    if line.startswith("{"):
        record = json.loads(line)
        if "intent" in record:
            intents.append(record["intent"])
assert intents == ["PickFirst(0)", "Start", "Skill(1, 1)"], intents
print("Confirmed one first-skill plan, no replayed tap:", intents)
PY
fi
