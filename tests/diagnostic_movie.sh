#!/bin/bash
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd -P)"
scratch="$(mktemp -d "${TMPDIR:-/tmp}/fgo-diagnostic-movie.XXXXXX")"
trap 'rm -r "$scratch"' EXIT
mkdir "$scratch/capture-root"
/usr/bin/env -u TMPDIR swiftc -swift-version 5 -warnings-as-errors -module-cache-path "$scratch/modules" \
    "$repo/scripts/monitor/DiagnosticMovie.swift" "$repo/tests/data/DiagnosticMovieTest.swift" -o "$scratch/test"
/usr/bin/sandbox-exec -p '(version 1) (allow default) (deny network*)' \
    /usr/bin/env TMPDIR="$scratch" "$scratch/test" "$scratch/capture-root"
