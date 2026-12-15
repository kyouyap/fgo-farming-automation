#!/bin/bash
set -euo pipefail

offline=false
build_fast=false
test_fast=false

usage() {
    cat <<'USAGE'
Usage: scripts/prepare.sh [--offline] [--build-fast] [--test-fast]

With no options, fetch pinned sources and build mirroir-mcp and window-id.
--offline     Use existing checkouts and stock executables without rebuilding them.
--build-fast  Build the patched mirroir-mcp into .local/mirroir-mcp-fast.
--test-fast   Run the patched mirroir-mcp tests with stub input.
USAGE
}

die() {
    printf '%s\n' "$*" >&2
    exit 1
}

for arg in "$@"; do
    case "$arg" in
        --offline) offline=true ;;
        --build-fast) build_fast=true ;;
        --test-fast) test_fast=true ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; die "Unknown option: $arg" ;;
    esac
done

cd "$(dirname "$0")/.."
root="$(pwd -P)"
local_dir="$root/.local"
upstream="$local_dir/upstream"
lockfile="$root/upstream.lock.json"
scratch=""

cleanup() {
    if [[ -n "$scratch" ]]; then
        rm -rf -- "$scratch"
    fi
}
trap cleanup EXIT

pin_value() {
    /usr/bin/plutil -extract "$1" raw -expect string -o - "$lockfile" ||
        die "$lockfile: missing or invalid $1"
}

verify_checkout() {
    local checkout="$1" sha="$2"
    local prefix head changes
    prefix="$(git -C "$checkout" rev-parse --show-prefix 2>/dev/null)" &&
        [[ -z "$prefix" ]] &&
        head="$(git -C "$checkout" rev-parse HEAD 2>/dev/null)" &&
        [[ "$head" == "$sha" ]] &&
        changes="$(GIT_OPTIONAL_LOCKS=0 git -C "$checkout" status --porcelain --untracked-files=no)" &&
        [[ -z "$changes" ]]
}

prepare_checkout() {
    local name="$1" sha="$2" checkout="$upstream/$1"
    local repo staged
    if [[ ! "$sha" =~ ^[0-9a-f]{40}$ ]]; then
        die "$lockfile: invalid SHA for $name"
    fi
    if ! "$offline" && [[ ! -e "$checkout" && ! -L "$checkout" ]]; then
        repo="$(pin_value "$name.repo")"
        if [[ ! "$repo" =~ ^[a-zA-Z0-9_.-]+/[a-zA-Z0-9_.-]+$ ]]; then
            die "$lockfile: invalid repository for $name"
        fi
        staged="$scratch/$name"
        git init --quiet "$staged"
        git -C "$staged" fetch --quiet --no-tags --depth=1 "https://github.com/$repo.git" "$sha"
        git -C "$staged" checkout --quiet --detach FETCH_HEAD
        verify_checkout "$staged" "$sha" || die "$staged: checkout does not match $sha"
        /usr/bin/lockf -k "$upstream/prepare.lock" /bin/bash -s -- "$staged" "$checkout" <<'MOVE_CHECKOUT'
if [[ ! -e "$2" && ! -L "$2" ]]; then
    mv "$1" "$2"
fi
MOVE_CHECKOUT
    fi
    verify_checkout "$checkout" "$sha" ||
        die "$checkout: missing, different SHA or modified tracked files"
}

require_executable() {
    [[ -f "$1" && -x "$1" ]] || die "Missing executable: $1"
}

install_binary() {
    require_executable "$1"
    [[ ! -d "$2" ]] || die "Expected a file: $2"
    mv -f "$1" "$2"
}

mash_sha="$(pin_value mash.sha)"
mirror_sha="$(pin_value mirror.sha)"
if ! "$offline" || "$test_fast" || "$build_fast"; then
    mkdir -p "$local_dir"
    scratch="$(mktemp -d "$local_dir/prepare.XXXXXX")"
fi
if ! "$offline"; then
    mkdir -p "$upstream"
fi
prepare_checkout mash "$mash_sha"
prepare_checkout mirror "$mirror_sha"

mash="$upstream/mash"
for server in jp shared; do
    templates="$mash/src-tauri/resources/servers/$server/templates"
    [[ -d "$templates" ]] || die "Missing template directory: $templates"
done
for model in PP-OCRv6_det_small.onnx PP-OCRv6_rec_small.onnx PP-OCRv6_small_rec_dict.txt; do
    resource="$mash/sidecar/cv-runtime/models/$model"
    [[ -s "$resource" && -f "$resource" ]] || die "Missing OCR resource: $resource"
done

mirror="$upstream/mirror"
export MIRROIR_DISABLE_EMBACLE=1
if ! "$offline"; then
    swiftc scripts/window.swift -o "$scratch/window-id"
    (cd "$mirror" && swift build -c release --product mirroir-mcp -j 4)
    install_binary "$scratch/window-id" "$local_dir/window-id"
fi
require_executable "$mirror/.build/release/mirroir-mcp"
require_executable "$local_dir/window-id"

if "$test_fast" || "$build_fast"; then
    mkdir "$scratch/fast"
    git -C "$mirror" archive "$mirror_sha" | tar -xf - -C "$scratch/fast"
    (
        cd "$scratch/fast"
        git apply --no-index "$root/scripts/mirror-fast.patch"
        if "$test_fast"; then
            swift test --filter ExpectChangeTests.testFgo -j 4
        fi
        if "$build_fast"; then
            swift build -c release --product mirroir-mcp -j 4
        fi
    )
    if "$build_fast"; then
        install_binary "$scratch/fast/.build/release/mirroir-mcp" "$local_dir/mirroir-mcp-fast"
    fi
fi

printf '%s\n' 'Pinned upstream sources, OCR resources and mirroir-mcp ready'
