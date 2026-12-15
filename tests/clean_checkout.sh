#!/bin/bash
# Native macOS smoke. Only --fresh-deps downloads the locked dependencies.
set -euo pipefail
cd "$(dirname "$0")/.."
fresh=false
case "$#:${1:-}" in
    0:) ;;
    1:--fresh-deps) fresh=true ;;
    *) echo "usage: tests/clean_checkout.sh [--fresh-deps]" >&2; exit 2 ;;
esac
export GIT_ALLOW_PROTOCOL=
tmp="$(mktemp -d "${TMPDIR:-/tmp}/fgo-clean.XXXXXX")"
trap 'rm -rf -- "$tmp"' EXIT
revision="$(git rev-parse HEAD)"
echo "source $revision"
# Compile and exercise only the native source set. Do not copy vision/,
# the old image label, or the developer-only Python mock services.
git archive "$revision" -- Cargo.toml Cargo.lock rust-toolchain.toml build.rs upstream.lock.json \
    THIRD_PARTY_NOTICES.md 'src/*.rs' 'examples/*.yaml' scripts/monitor/install.sh \
    'scripts/monitor/*.swift' tests/{native_runtime,monitor_bundle,monitor_offline}.sh \
    tests/{migrate,pinned_ocr,detect_mode}.rs tests/monitor_roundtrip.swift tests/data/gift-panel.yaml \
    tests/data/{MonitorStart,TemplateEditor,PanelRegions,PanelMaterials,QuestFile,PanelTaskEditor,SupportImages}Test.swift \
    | tar -x -C "$tmp"
if grep -nE '(^|/)(python[0-9.]*|java|kotlin)([[:space:]]|$)' "$tmp"/tests/data/*.swift; then
    echo "Unexpected interpreter in native monitor fixtures" >&2
    exit 1
fi
pin="$(/usr/bin/plutil -extract mash.sha raw -o - "$tmp/upstream.lock.json")"
mkdir -p "$tmp/.local/upstream/mash"
# Pull only fixed public inputs from the pinned source. No local screenshots,
# templates from the user's library, or old Python services are copied.
shots=sidecar/cv-code/tests/test_data/screenshots
git -C .local/upstream/mash archive "$pin" src-tauri/src/runner \
    src-tauri/resources/servers/{shared,jp}/templates \
    sidecar/cv-runtime/models/{PP-OCRv6_rec_small.onnx,PP-OCRv6_small_rec_dict.txt} \
    "$shots"/friend_point_summon/{confirmation_regular,confirmation_limited,home_limited}.png \
    "$shots"/enhancement/craft_essence/confirm.png "$shots"/support/jp_select.png |
    tar -x -C "$tmp/.local/upstream/mash"
cd "$tmp"
export CARGO_TARGET_DIR="$tmp/target" CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
if "$fresh"; then
    export CARGO_HOME="$tmp/cargo-home" ORT_CACHE_DIR="$tmp/ort-cache"
    mkdir -m 700 "$CARGO_HOME" "$ORT_CACHE_DIR"
    unset ORT_LIB_PATH ORT_IOS_XCFWK_PATH ORT_STRATEGY
    echo 'Bootstrapping empty Cargo and ONNX Runtime caches'
    cargo build --locked --bins
    test -d "$CARGO_HOME/registry/src"
    test -d "$ORT_CACHE_DIR/dfbin"
    # Discard only this disposable build before verifying the offline path.
    cargo clean --target-dir "$tmp/target"
    echo 'Fresh dependencies ready; rebuilding without network'
fi
# Cargo --offline does not restrict network calls made by dependency build scripts.
/usr/bin/sandbox-exec -p '(version 1) (allow default) (deny network*)' cargo build --offline --locked --bins
swiftc -swift-version 5 -warnings-as-errors -module-cache-path "$tmp/swift-modules" scripts/monitor/*.swift -o "$tmp/Monitor"
for name in Monitor target/debug/{fgo,farm-status,panel-action,review-actions,recognize,support-crops,detect-mode}; do
    libs="$(otool -L "$name")"
    if grep -Ei 'python|libjvm|kotlin|libjava' <<<"$libs"; then
        echo "unexpected runtime dependency in $name" >&2
        exit 1
    fi
done
# Recreate the old SQLite format here, never in the caller's live workspace.
# The test executes the new CLI and status binary against the same private fixture.
/usr/bin/sandbox-exec -p '(version 1) (allow default) (deny network*)' \
    cargo test --offline --locked --test migrate --test pinned_ocr
/usr/bin/sandbox-exec -p '(version 1) (allow default) (deny network*)' \
    cargo test --offline --locked --test detect_mode -- --exact \
        saved_support_list_suggests_image_crops_only_on_request | tee "$tmp/support.log"
grep -q 'test result: ok. 1 passed;' "$tmp/support.log"
tests/native_runtime.sh
tests/monitor_offline.sh --native-only
tests/monitor_bundle.sh
echo "clean source smoke passed $revision"
