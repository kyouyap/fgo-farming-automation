#!/bin/bash
set -eu
cd "$(dirname "$0")/../.."
cargo build --locked --target-dir target --bin fgo --bin farm-status --bin support-crops --bin panel-action --bin detect-mode
app="$HOME/Applications/FGO 周回モニター.app"
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
swiftc -swift-version 5 scripts/monitor/Monitor.swift scripts/monitor/QuestEditor.swift scripts/monitor/SupportImages.swift scripts/monitor/Panel*.swift scripts/monitor/TemplateEditor.swift scripts/monitor/ModeDetector.swift -o "$contents/MacOS/FarmMonitor"
if [ -L "$contents/Resources/root" ]; then unlink "$contents/Resources/root"; fi
cat > "$contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.fgo.farmmonitor</string>
<key>CFBundleName</key><string>FGO 周回モニター</string>
<key>CFBundleExecutable</key><string>FarmMonitor</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSUIElement</key><true/>
</dict></plist>
PLIST
plutil -insert FarmWorkspace -string "$PWD" "$contents/Info.plist"
codesign --force --sign - --identifier local.fgo.farmmonitor "$app"
codesign --verify --strict "$app"
open -g "$app"
