#!/bin/bash
# Offline build smoke on macOS. Uses the host Cargo and ONNX caches, no workspace target.
set -euo pipefail
cd "$(dirname "$0")/.."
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
    tests/migrate.rs tests/monitor_roundtrip.swift tests/data/gift-panel.yaml \
    tests/data/{MonitorStart,TemplateEditor,QuestFile,PanelTaskEditor,SupportImages}Test.swift \
    | tar -x -C "$tmp"
if grep -nE '(^|/)(python[0-9.]*|java|kotlin)([[:space:]]|$)' "$tmp"/tests/data/*.swift; then
    echo "Unexpected interpreter in native monitor fixtures" >&2
    exit 1
fi
pin="$(/usr/bin/plutil -extract mash.sha raw -o - "$tmp/upstream.lock.json")"
mkdir -p "$tmp/.local/upstream/mash"
git -C .local/upstream/mash archive "$pin" src-tauri/src/runner |
    tar -x -C "$tmp/.local/upstream/mash"
cd "$tmp"
export CARGO_TARGET_DIR="$tmp/target" CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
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
    cargo test --offline --locked --test migrate
tests/native_runtime.sh
tests/monitor_offline.sh --native-only
tests/monitor_bundle.sh
echo "clean source smoke passed $revision"
