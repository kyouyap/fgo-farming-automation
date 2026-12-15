#!/bin/bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/fgo-setup-test.XXXXXX")"
trap 'rm -rf -- "$tmp"' EXIT
fixture="$tmp/project with spaces"
mkdir -p "$fixture/scripts" "$tmp/remotes/mash" "$tmp/remotes/mirror" "$tmp/tools"
cp "$root/scripts/prepare.sh" "$fixture/scripts/"
cd "$fixture"

export GIT_CONFIG_GLOBAL="$tmp/gitconfig" GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file
git config --global user.name 'Setup test'
git config --global user.email 'setup@example.invalid'
git config --global "url.file://$tmp/remotes/.insteadOf" https://github.com/

mash="$tmp/remotes/mash/test.git"
mirror="$tmp/remotes/mirror/test.git"
git init -q "$mash"
git init -q "$mirror"
for server in jp shared; do
    templates="$mash/src-tauri/resources/servers/$server/templates"
    mkdir -p "$templates"
    printf 'template\n' > "$templates/sample.png"
done
models="$mash/sidecar/cv-runtime/models"
mkdir -p "$models"
for file in PP-OCRv6_det_small.onnx PP-OCRv6_rec_small.onnx PP-OCRv6_small_rec_dict.txt; do
    printf 'resource\n' > "$models/$file"
done
git -C "$mash" add .
git -C "$mash" commit -qm mash
mash_sha="$(git -C "$mash" rev-parse HEAD)"
printf 'stock\n' > "$mirror/content"
git -C "$mirror" add .
git -C "$mirror" commit -qm mirror
mirror_sha="$(git -C "$mirror" rev-parse HEAD)"
cat > upstream.lock.json <<LOCK
{
  "mash": {"repo": "mash/test", "sha": "$mash_sha"},
  "mirror": {"repo": "mirror/test", "sha": "$mirror_sha"}
}
LOCK

printf 'window\n' > scripts/window.swift
cat > scripts/mirror-fast.patch <<'PATCH'
--- a/content
+++ b/content
@@ -1 +1 @@
-stock
+fast
PATCH

export SETUP_TEST_LOG="$tmp/compiler.log"
export PATH="$tmp/tools:/usr/bin:/bin:/usr/sbin:/sbin"
cat > "$tmp/tools/swiftc" <<'SWIFTC'
#!/bin/bash
set -eu
[[ $# -eq 3 && "$1" == scripts/window.swift && "$2" == -o ]]
printf '#!/bin/bash\nprintf "window\\n"\n' > "$3"
chmod +x "$3"
printf 'window\n' >> "$SETUP_TEST_LOG"
SWIFTC
cat > "$tmp/tools/swift" <<'SWIFT'
#!/bin/bash
set -eu
[[ "$MIRROIR_DISABLE_EMBACLE" == 1 ]]
case "$*" in
    'build -c release --product mirroir-mcp -j 4')
        mkdir -p .build/release
        printf '#!/bin/bash\nprintf "%%s\\n" "%s"\n' "$(cat content)" > .build/release/mirroir-mcp
        chmod +x .build/release/mirroir-mcp
        printf 'build %s\n' "$(cat content)" >> "$SETUP_TEST_LOG"
        ;;
    'test --filter ExpectChangeTests.testFgo -j 4')
        [[ "$(cat content)" == fast ]]
        printf 'test fast\n' >> "$SETUP_TEST_LOG"
        ;;
    *) exit 2 ;;
esac
SWIFT
chmod +x "$tmp/tools/swift" "$tmp/tools/swiftc"

reject_setup() {
    if scripts/prepare.sh "$@" > "$tmp/output" 2>&1; then
        printf 'Expected setup to fail with arguments: %s\n' "$*" >&2
        exit 1
    fi
}

reject_setup --offline
[[ ! -e .local && ! -e "$SETUP_TEST_LOG" ]]

mv "$mash" "$mash.hidden"
reject_setup
[[ ! -e .local/upstream/mash && ! -e "$SETUP_TEST_LOG" ]]
mv "$mash.hidden" "$mash"
scripts/prepare.sh
[[ "$(git -C .local/upstream/mash rev-parse HEAD)" == "$mash_sha" ]]
[[ "$(git -C .local/upstream/mirror rev-parse HEAD)" == "$mirror_sha" ]]
[[ "$(.local/window-id)" == window ]]
[[ "$(.local/upstream/mirror/.build/release/mirroir-mcp)" == stock ]]
[[ "$(cat "$SETUP_TEST_LOG")" == $'window\nbuild stock' ]]

mv "$tmp/remotes" "$tmp/remotes.hidden"
scripts/prepare.sh --offline
[[ "$(cat "$SETUP_TEST_LOG")" == $'window\nbuild stock' ]]
scripts/prepare.sh --offline --test-fast --build-fast
[[ "$(.local/mirroir-mcp-fast)" == fast ]]
[[ "$(.local/upstream/mirror/.build/release/mirroir-mcp)" == stock ]]
[[ "$(cat .local/upstream/mirror/content)" == stock ]]
[[ "$(cat "$SETUP_TEST_LOG")" == $'window\nbuild stock\ntest fast\nbuild fast' ]]

printf 'tampered\n' > .local/upstream/mirror/content
reject_setup --offline
[[ "$(cat .local/upstream/mirror/content)" == tampered ]]
git -C .local/upstream/mirror restore content

printf 'untracked\n' > .local/upstream/mash/note
scripts/prepare.sh --offline
[[ "$(cat .local/upstream/mash/note)" == untracked ]]

git -C .local/upstream/mash add note
git -C .local/upstream/mash commit -qm 'different SHA'
different_sha="$(git -C .local/upstream/mash rev-parse HEAD)"
reject_setup
[[ "$(git -C .local/upstream/mash rev-parse HEAD)" == "$different_sha" ]]
git -C .local/upstream/mash reset --hard -q "$mash_sha"

chmod -x .local/window-id
reject_setup --offline
scripts/prepare.sh
[[ "$(.local/window-id)" == window ]]
printf '%s\n' 'setup tests passed'
