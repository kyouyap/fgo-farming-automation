#!/bin/bash
set -eu
cd "$(dirname "$0")/../.."
# Rust-only updates leave the already authorized app byte-for-byte unchanged.
# Acquire the same controller then runner locks, in the same order as
# farm-status, so a refresh cannot race a new or active automatic run.
if [ "$#" -eq 1 ] && [ "$1" = --runtime-only ]; then
    mkdir -p .local/verify2
    exec /usr/bin/perl -MFcntl=:flock -e '
        open(my $controller, ">>", ".local/verify2/vi.launch") or die "開始ロックを開けません: $!\n";
        flock($controller, LOCK_EX | LOCK_NB) or die "開始処理中です。停止後に再試行してください。\n";
        open(my $runner, ">>", ".local/run.lock") or die "周回ロックを開けません: $!\n";
        flock($runner, LOCK_EX | LOCK_NB) or die "周回中です。停止後に再試行してください。\n";
        my $status = system @ARGV;
        exit($status == 0 ? 0 : 1);
    ' cargo build --locked --target-dir target --bin fgo --bin farm-status --bin support-crops --bin panel-action --bin detect-mode
fi
local_git() (
    unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR
    GIT_OPTIONAL_LOCKS=0 GIT_NO_LAZY_FETCH=1 GIT_ALLOW_PROTOCOL= GIT_NO_REPLACE_OBJECTS=1 \
        /usr/bin/git -c core.fsmonitor=false "$@"
)
build_commit=$(local_git rev-parse --verify HEAD 2>/dev/null) || build_commit=
build_upstream=$(local_git rev-parse --symbolic-full-name '@{upstream}' 2>/dev/null) || build_upstream=
build_changes=$(local_git status --porcelain --untracked-files=normal 2>/dev/null) || build_changes=unknown
# Staging is for an isolated checkout with prebuilt helpers. Reject all
# malformed arguments before building, signing, installing or launching.
if [ "$#" -eq 0 ]; then
    cargo build --locked --target-dir target --bin fgo --bin farm-status --bin support-crops --bin panel-action --bin detect-mode
    app="$HOME/Applications/FGO 周回モニター.app"
elif [ "$#" -eq 2 ] && [ "$1" = --stage-only ] && [[ "$2" = /*.app ]]; then
    app="$2"
    for helper in fgo farm-status support-crops panel-action detect-mode; do
        test -x "target/debug/$helper" || { echo "missing target/debug/$helper" >&2; exit 1; }
    done
    mkdir "$app"
else
    echo 'usage: install.sh [--runtime-only | --stage-only /new/path/Monitor.app]' >&2
    exit 2
fi
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
swiftc -swift-version 5 -warnings-as-errors scripts/monitor/FgaModels.swift scripts/monitor/FgaStore.swift scripts/monitor/FgaConfigTransfer.swift scripts/monitor/FgaSkillCommand.swift scripts/monitor/FgaYamlCompiler.swift scripts/monitor/FgaFineTune.swift scripts/monitor/FgaOverlayController.swift scripts/monitor/FgaSetupChecklist.swift scripts/monitor/FgaApp.swift scripts/monitor/FgaHomeView.swift scripts/monitor/FgaMoreOptionsView.swift scripts/monitor/FgaBattleConfigListView.swift scripts/monitor/FgaBattleConfigDetailView.swift scripts/monitor/FgaSkillMakerView.swift scripts/monitor/FgaStartDialogView.swift scripts/monitor/Monitor.swift scripts/monitor/MonitorStart.swift scripts/monitor/QuestEditor.swift scripts/monitor/QuestTurnHistory.swift scripts/monitor/SupportImageLibrary.swift scripts/monitor/SupportImages.swift scripts/monitor/Panel*.swift scripts/monitor/TemplateEditor.swift scripts/monitor/ModeDetector.swift scripts/monitor/UpdateNotice.swift scripts/monitor/DiagnosticMovie.swift -o "$contents/MacOS/FarmMonitor"
if [ -L "$contents/Resources/root" ]; then unlink "$contents/Resources/root"; fi
cat > "$contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.fgo.farmmonitor</string>
<key>CFBundleName</key><string>FGO 周回モニター</string>
<key>CFBundleExecutable</key><string>FarmMonitor</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
PLIST
plutil -insert FarmWorkspace -string "$PWD" "$contents/Info.plist"
if [ -n "$build_commit" ]; then
    final_commit=$(local_git rev-parse --verify HEAD 2>/dev/null) || final_commit=
    final_changes=$(local_git status --porcelain --untracked-files=normal 2>/dev/null) || final_changes=unknown
    if [ "$build_commit" = "$final_commit" ]; then
        build_dirty=true
        if [ -z "$build_changes" ] && [ -z "$final_changes" ]; then build_dirty=false; fi
        plutil -insert FarmBuildCommit -string "$build_commit" "$contents/Info.plist"
        plutil -insert FarmBuildUpstream -string "$build_upstream" "$contents/Info.plist"
        plutil -insert FarmBuildDirty -bool "$build_dirty" "$contents/Info.plist"
    fi
fi
cp THIRD_PARTY_NOTICES.md "$contents/Resources/"
plutil -lint "$contents/Info.plist"
if [ "$#" -gt 0 ]; then
    exit 0
fi
codesign --force --sign - --identifier local.fgo.farmmonitor "$app"
codesign --verify --strict "$app"
open -g "$app"
