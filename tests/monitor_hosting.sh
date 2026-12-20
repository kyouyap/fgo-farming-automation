#!/bin/bash
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd -P)"
scratch="$(mktemp -d /tmp/fgo-hosting.XXXXXX)"
trap 'rm -rf -- "$scratch"' EXIT
cd "$scratch"

# Compile the private SwiftUI views and the test in the same source file.
cat "$repo/scripts/monitor/PanelResponse.swift" \
    "$repo/scripts/monitor/PanelRegions.swift" \
    "$repo/scripts/monitor/PanelSession.swift" \
    "$repo/scripts/monitor/PanelWindow.swift" \
    "$repo/scripts/monitor/PanelTaskEditor.swift" \
    "$repo/scripts/monitor/SupportImageLibrary.swift" \
    "$repo/scripts/monitor/SupportImages.swift" \
    "$repo/scripts/monitor/ModeDetector.swift" \
    "$repo/tests/data/MonitorHostingTest.swift" > HostingTest.swift

TMPDIR="$scratch" /usr/bin/swiftc -swift-version 5 -warnings-as-errors -parse-as-library \
    -module-cache-path "$scratch/modules" HostingTest.swift -o HostingTest
/usr/bin/sandbox-exec -p '(version 1) (allow default) (deny network*) (deny file-write*)' \
    ./HostingTest "$scratch"
