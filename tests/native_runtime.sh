#!/bin/bash
# Run the native backends in a throwaway workspace. Panel preview sees only Git and a scripted mirror.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd -P)"
bin="${CARGO_TARGET_DIR:-$root/target}/debug"
bin="$(cd "$bin" && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/fgo-native.XXXXXX")"
trap 'rm -rf -- "$tmp"' EXIT
fixture="$tmp/test workspace"
mkdir -p "$fixture"/{.local,settings,home,target/debug,tools}
for name in fgo farm-status review-actions support-crops panel-action recognize detect-mode; do
    test -x "$bin/$name"
    ln -s "$bin/$name" "$fixture/target/debug/$name"
done
swiftc -swift-version 5 -warnings-as-errors -module-cache-path "$tmp/swift-modules" -D FGO_MONITOR_TEST "$root"/scripts/monitor/*.swift "$root/tests/monitor_roundtrip.swift" -o "$fixture/client"
if [[ -n "${FGO_SYNTHETIC_AREA_PAIR:-}" ]]; then
    "$fixture/client" --farm-status-pair < "$FGO_SYNTHETIC_AREA_PAIR"
fi
cp "$root/examples/lancer-vi.yaml" "$fixture/source.yaml"
cp "$root/examples/review-actions.yaml" "$fixture/preview.yaml"
{
    printf 'job: smoke-gifts\n'
    sed -e 's/image: before,/image: "受取 確認.png",/g' -e 's/image: success,/image: "受取 結果.png",/g' \
        "$root/tests/data/gift-panel.yaml"
} > "$fixture/settings/パネル original.yaml"
if [[ -n "${FGA_DRAWABLE:-}" ]]; then
    drawable="$(cd "$FGA_DRAWABLE" && pwd -P)"
fi
cd "$fixture"
printf '%s' "$(pwd -P)" > workspace
sqlite3 .local/runs.sqlite3 <<'SQL'
CREATE TABLE runs(id TEXT PRIMARY KEY,state TEXT NOT NULL,finished INTEGER NOT NULL);
CREATE TABLE events(id TEXT, departure INTEGER, event TEXT, created TEXT DEFAULT CURRENT_TIMESTAMP);
INSERT INTO runs VALUES('fixture',json_object('id','fixture','path',cast(readfile('workspace') AS text)||'/settings/別の編成.yaml','finished',json('false'),'wins',3,'departure',3,'reason','手動停止','usage',json('{"counts":{"bronze":7}}')),0);
INSERT INTO events(id,departure,event) VALUES('fixture',3,'Victory'),('fixture',3,'Stop("手動停止")');
SQL
cp .local/runs.sqlite3 saved
cp source.yaml untouched
run() {
    /usr/bin/sandbox-exec -p '(version 1) (allow default) (deny network*)' \
        /usr/bin/env -i PATH=/nonexistent HOME="$PWD/home" TMPDIR="$tmp" LANG=en_US.UTF-8 \
        GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_ALLOW_PROTOCOL= "$@"
}
run "$PWD/client"
if [[ -n "${FGA_DRAWABLE:-}" ]]; then
    run "$PWD/client" --material-preview \
        "$root/.local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/battle_result/jp_loot_event.png" "$drawable"
fi
cmp source.yaml settings/別の編成.yaml
cmp saved .local/runs.sqlite3
cmp source.yaml untouched
run "$PWD/target/debug/review-actions" preview.yaml --journal preview.db
for name in support-crops recognize; do
    run "$PWD/target/debug/$name" --help >/dev/null
done
test ! -e .local/run.lock
test ! -e .local/actions

# The real panel backend verifies the local pins before it requests a screenshot.
mash=.local/upstream/mash
mirror=.local/upstream/mirror
mkdir -p "$mash"/src-tauri/resources/servers/{jp,shared}/templates \
    "$mash/sidecar/cv-runtime/models" "$mirror/.build/release"
touch "$mash"/sidecar/cv-runtime/models/{PP-OCRv6_rec_small.onnx,PP-OCRv6_small_rec_dict.txt}
for path in "$mash" "$mirror"; do
    run /usr/bin/git -C "$path" init -q
    run /usr/bin/git -C "$path" -c core.hooksPath=/dev/null -c user.name=Fixture \
        -c user.email=fixture@example.invalid commit --no-gpg-sign --allow-empty -qm fixture
done
printf '{"mash":{"sha":"%s"},"mirror":{"sha":"%s"}}\n' \
    "$(run /usr/bin/git -C "$mash" rev-parse HEAD)" \
    "$(run /usr/bin/git -C "$mirror" rev-parse HEAD)" > upstream.lock.json
cat > "$mirror/.build/release/mirroir-mcp" <<'SH'
#!/bin/sh
exec ./client --mock-mirror
SH
cat > .local/window-id <<'SH'
#!/bin/sh
echo 1
SH
chmod +x "$mirror/.build/release/mirroir-mcp" .local/window-id
ln -s /usr/bin/git tools/git
: > mirror-requests
run /usr/bin/env "PATH=$PWD/tools" "$PWD/client" --panel-preview
# The live schematic emits only status and geometry. A redraw between
# captures must invalidate it instead of carrying a stale overlay forward.
diagram() {
    run /usr/bin/env "PATH=$PWD/tools" "$PWD/target/debug/detect-mode" --live-regions --panel settings/パネルコピー.yaml
}
: > mirror-requests
diagram > report.json
test "$(grep -c '^screenshot$' mirror-requests)" = 2
grep -q '"live":true' report.json
grep -q '"task_sha256":' report.json
grep -q '"status":"matched"' report.json
if grep -Eq '"sha256":|ember|smoke-gifts|"action":|"value":|base64|受取 確認.png' report.json; then exit 1; fi
: > mirror-requests
touch change-frame
if diagram > changed.json 2>reject.log; then exit 1; fi
test ! -s changed.json
test "$(grep -c '^screenshot$' mirror-requests)" = 2
echo 'Live region diagram rejected a changed screen without transferring pixels'
cmp saved .local/runs.sqlite3
test ! -d .local/actions || test -z "$(find .local/actions -mindepth 1 -print)"
