#!/bin/bash
# Development verification, never an entry point for the installed app or a live test.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ $# -gt 1 || ( $# -eq 1 && $1 != --archives ) ]]; then
    echo 'usage: tests/epic2_offline.sh [--archives]' >&2
    exit 2
fi
: "${CARGO_TARGET_DIR:=$PWD/.local/epic2-target}"
mkdir -p "$CARGO_TARGET_DIR"
CARGO_TARGET_DIR="$(cd "$CARGO_TARGET_DIR" && pwd -P)"
export CARGO_TARGET_DIR
# ort-sys skips even its pinned local cache when CARGO_NET_OFFLINE is set.
# Use Cargo flags instead, and deny network access to the build below.
unset CARGO_NET_OFFLINE
if [[ "$CARGO_TARGET_DIR" == "$(pwd -P)/target" ]]; then
    echo 'Choose a separate build directory for offline tests' >&2
    exit 2
fi
if [[ ! -x .venv/bin/python || ! -d .local/upstream/mash ]]; then
    echo 'Prepare the development dependencies and pinned Mash checkout first' >&2
    exit 2
fi
if [[ $# -eq 1 ]]; then
    : "${FGO_FACE_FRAMES:?}" "${FGO_REFERENCE_FRAMES:?}" "${FGO_VI_FRAMES:?}"
    : "${FGO_NATURAL_AP_REFERENCE_DIR:?}" "${FGO_NATURAL_AP_TEMPLATES:?}"
    : "${FGO_FRUIT_FRAMES:?}" "${FGO_FRUIT_TEMPLATES:?}"
fi
# Never run all ignored tests. The separate device target contains real gestures.
archived() {
    local target="$1" count log
    shift
    count="$#"
    log="$(cargo test --offline --locked "$target" -- --ignored --exact "$@" 2>&1)" || {
        printf '%s\n' "$log" >&2
        return 1
    }
    printf '%s\n' "$log"
    grep -Fq "test result: ok. $count passed;" <<<"$log"
}
# The runner pauses while the display sleeps, which stalls the monitor fixtures.
caffeinate -du -w $$ &
revision="$(git rev-parse HEAD)"
echo "Offline tests starting at $revision"
cargo fmt --check
/usr/bin/sandbox-exec -p '(version 1) (allow default) (deny network*)' cargo build --offline --locked --bins
cargo clippy --offline --locked --all-targets -- -D warnings
cargo test --offline --locked --no-fail-fast
if [[ $# -eq 1 ]]; then
    archived --lib \
        native_vision::cards::tests::saved_np_marker_confirms_buster_only_in_its_ready_slot \
        native_vision::details::tests::saved_form_change_rechecks_skill_portrait_and_np_color \
        native_vision::faces::tests::registered_faces_allow_shuffling_when_the_only_ready_np_has_no_face_card \
        native_vision::faces::tests::saved_faces_follow_the_active_roster_and_the_selected_np
    archived --test=live_vision \
        consecutive_refill_captures_preserve_exact_balances_and_quantities \
        mirrored_reader_uses_registered_later_wave_and_rejects_conflicting_turns \
        padded_window_preserves_decisions_and_offsets_all_origins \
        saved_group_is_pinned_and_reusable_without_matching_the_next_row \
        saved_observations_match_the_live_reader
    archived --test=detect_mode archived_suggestions_match_the_monitor_cli
    archived --test=natural_ap saved_jp_frames_wait_without_purchasing_on_timeout
    archived --test=lancer_live repeat_only_branch_replays_one_complete_victory_in_a_disposable_journal
    archived --test=native_vision registered_fruit_rows_are_page_specific
else
    echo 'Private archive tests skipped'
fi
if [[ -n "${FGA_DRAWABLE:-}" ]]; then
    archived --lib native_vision::loot::tests::registered_candidates_return_through_the_same_loot_reader
    archived --test=material_candidates pinned_materials_locate_jp_and_cn_cells_without_a_ledger
fi
cargo build --offline --locked --bins
area_dir=$(mktemp -d "${TMPDIR:-/tmp}/fgo-area.XXXXXX")
trap 'rm -rf -- "$area_dir"' EXIT
export FGO_SYNTHETIC_AREA_PAIR="$area_dir/area.json"
FARM_STATUS_BIN="$CARGO_TARGET_DIR/debug/farm-status" .venv/bin/python -m pytest -q vision/tests scripts/monitor
tests/native_runtime.sh
unset FGO_SYNTHETIC_AREA_PAIR
tests/monitor_offline.sh
bash tests/monitor_hosting.sh
tests/diagnostic_movie.sh
tests/setup.sh
python3 scripts/check_settings_coverage.py
if [[ -n "${FGA_SOURCE:-}" ]]; then
    python3 scripts/fga_audit.py --upstream "$FGA_SOURCE"
else
    echo 'Upstream content verification skipped (FGA_SOURCE unset)'
    python3 scripts/fga_audit.py
fi
python3 -m unittest discover -s scripts -p 'test_*py'
git diff --check
[[ "$(git rev-parse HEAD)" == "$revision" ]] || { echo 'Revision changed during verification' >&2; exit 1; }
echo "Offline checks passed for $revision"
