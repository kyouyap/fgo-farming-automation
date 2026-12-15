#!/bin/bash
# Compile a throwaway Swift client and run the shipping backends with no PATH tools.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd -P)"
bin="${CARGO_TARGET_DIR:-$root/target}/debug"
bin="$(cd "$bin" && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/fgo-native.XXXXXX")"
trap 'rm -rf -- "$tmp"' EXIT
fixture="$tmp/test workspace"
mkdir -p "$fixture"/{.local,settings,home,target/debug}
for name in fgo farm-status review-actions support-crops panel-action recognize; do
    test -x "$bin/$name"
    ln -s "$bin/$name" "$fixture/target/debug/$name"
done
swiftc -swift-version 5 -D FGO_MONITOR_TEST "$root"/scripts/monitor/*.swift "$root/tests/monitor_roundtrip.swift" -o "$fixture/client"
cp "$root/examples/lancer-vi.yaml" "$fixture/source.yaml"
cp "$root/examples/review-actions.yaml" "$fixture/preview.yaml"
cd "$fixture"
printf '%s' "$(pwd -P)" > workspace
sqlite3 .local/runs.sqlite3 <<'SQL'
CREATE TABLE runs(state TEXT);
CREATE TABLE events(id TEXT, created TEXT DEFAULT CURRENT_TIMESTAMP, event TEXT);
INSERT INTO runs VALUES(json_object('id','fixture','path',cast(readfile('workspace') AS text)||'/settings/別の編成.yaml','finished',json('false'),'wins',3,'departure',3,'reason','手動停止','usage',json('{"counts":{"bronze":7}}')));
INSERT INTO events(id,event) VALUES('fixture','Victory'),('fixture','Stop("手動停止")');
SQL
cp .local/runs.sqlite3 saved
cp source.yaml untouched
run() {
    env -i PATH=/nonexistent HOME="$PWD/home" LANG=en_US.UTF-8 "$@"
}
run "$PWD/client"
cmp source.yaml settings/別の編成.yaml
cmp saved .local/runs.sqlite3
cmp source.yaml untouched
run "$PWD/target/debug/review-actions" preview.yaml --journal preview.db
for name in panel-action support-crops recognize; do
    run "$PWD/target/debug/$name" --help >/dev/null
done
test ! -e .local/run.lock
