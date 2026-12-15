#!/bin/bash
# Stage the same .app layout used by the installer in a throwaway workspace.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd -P)"
bin="${CARGO_TARGET_DIR:-$root/target}/debug"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/monitor-bundle.XXXXXX")"
trap 'rm -rf -- "$tmp"' EXIT
work="$tmp/日本語 workspace"
mkdir -p "$work/scripts/monitor" "$work/target/debug"
cp "$root/scripts/monitor/"{*.swift,install.sh} "$work/scripts/monitor"
cp "$root/THIRD_PARTY_NOTICES.md" "$work"
for name in fgo farm-status support-crops panel-action detect-mode; do
    cp "$bin/$name" "$work/target/debug/$name"
done
cd "$work"
app="$work/周回モニター.app"
export SWIFT_MODULECACHE_PATH="$tmp/modules" GIT_CEILING_DIRECTORIES="$tmp"
bash scripts/monitor/install.sh --stage-only "$app"
if bash scripts/monitor/install.sh --stage-only "$app" 2>/dev/null; then exit 1; fi
cmp THIRD_PARTY_NOTICES.md "$app/Contents/Resources/THIRD_PARTY_NOTICES.md"
test "$(plutil -extract CFBundleIdentifier raw -o - "$app/Contents/Info.plist")" = local.fgo.farmmonitor
exe="$app/Contents/MacOS/FarmMonitor"
if otool -L "$exe" | grep -Ei 'python|libjvm|kotlin|libjava'; then exit 1; fi
probe() {
    /usr/bin/sandbox-exec -p '(version 1) (allow default) (deny network*) (deny file-write*)' \
        /usr/bin/env -i PATH=/nonexistent HOME="$tmp" TMPDIR="$tmp" "$exe" --check-workspace
}
cd "$tmp"
probe > "$tmp/check"
for name in fgo farm-status support-crops panel-action detect-mode; do
    grep -Fx "OK $name" "$tmp/check"
done
mv "$work/target/debug/panel-action" "$tmp/hidden"
if probe > /dev/null 2>&1; then exit 1; fi
test ! -e "$work/.local"
echo 'Staged monitor verified five native helpers and rejected a missing helper'
