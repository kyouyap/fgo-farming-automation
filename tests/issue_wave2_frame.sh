#!/bin/bash
# Read-only validation with privately captured frames. Does not dispatch taps.
set -euo pipefail
: "${FGO_BIN:?set FGO_BIN to the engine under test}"
: "${FGO_PROFILE:?set FGO_PROFILE to the tested quest YAML}"
: "${FGO_WAVE2_STOP_FRAME:?provide the stable Wave 2 / Turn 2 regression PNG}"
: "${FGO_WAVE2_TARGET_FRAME:?provide the matching target picker PNG}"
: "${FGO_WAVE2_CARDS_FRAME:?provide the matching cards PNG}"
inspect() { "$FGO_BIN" inspect "$FGO_PROFILE" --image "$1"; }
out="$(inspect "$FGO_WAVE2_STOP_FRAME")"
printf '%s\n' "$out"
grep -Fq '画面 battle / Wave Some(2)' <<<"$out"
grep -Eq 'ターン 2 .*マスタースキル 閉' <<<"$out"
for expected in skill_choice cards; do
    if [[ "$expected" == skill_choice ]]; then
        frame="$FGO_WAVE2_TARGET_FRAME"
    else
        frame="$FGO_WAVE2_CARDS_FRAME"
    fi
    out="$(inspect "$frame")"
    printf '%s\n' "$out"
    grep -Fq "画面 $expected /" <<<"$out"
done

# Optional edited controls omit exactly one piece of otherwise valid evidence.
for frame in "${FGO_UNKNOWN_NO_WAVE_FRAME:-}" "${FGO_UNKNOWN_NO_TURN_FRAME:-}" \
    "${FGO_UNKNOWN_NO_ATTACK_FRAME:-}"; do
    [[ -z "$frame" ]] && continue
    out="$(inspect "$frame")"
    printf '%s\n' "$out"
    grep -Fq '画面 unknown /' <<<"$out"
done
if [[ -n "${FGO_STRICT_COUNTER_PROFILE:-}" ]]; then
    out="$("$FGO_BIN" inspect "$FGO_STRICT_COUNTER_PROFILE" --image "$FGO_WAVE2_STOP_FRAME")"
    printf '%s\n' "$out"
    grep -Fq '画面 unknown /' <<<"$out"
fi
