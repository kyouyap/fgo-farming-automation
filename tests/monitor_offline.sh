#!/bin/bash
# Exercise the standalone monitor tests without opening the app or connecting a phone.
set -euo pipefail
native_only=false
if [[ "$#" == 1 && "$1" == --native-only ]]; then
    native_only=true
elif [[ "$#" != 0 ]]; then
    echo "usage: $0 [--native-only]" >&2
    exit 2
fi
cd "$(dirname "$0")/.."
bin="$(cd "${CARGO_TARGET_DIR:-target}/debug" && pwd -P)"
for name in fgo panel-action support-crops; do
    if [[ ! -x "$bin/$name" ]]; then
        echo "Build the local helpers first with cargo build --locked --bins" >&2
        exit 1
    fi
done
scratch="$(mktemp -d /tmp/fgo-monitor-tests.XXXXXX)"
trap 'rm -rf -- "$scratch"' EXIT
export TMPDIR="$scratch/"
compile_test() {
    local name="$1"
    shift
    /usr/bin/swiftc -swift-version 5 -warnings-as-errors -module-cache-path "$scratch/modules" \
        "$@" "tests/data/${name}Test.swift" -o "$scratch/$name"
}
for name in MonitorStart TemplateEditor PanelRegions; do
    compile_test "$name" "scripts/monitor/$name.swift"
    "$scratch/$name"
done
compile_test PanelMaterials scripts/monitor/{PanelRegions,PanelMaterials}.swift
"$scratch/PanelMaterials"
compile_test PanelTaskEditor scripts/monitor/PanelTaskEditor.swift
"$scratch/PanelTaskEditor" "$bin/panel-action"
compile_test QuestFile scripts/monitor/{QuestEditor,QuestTurnHistory}.swift
"$scratch/QuestFile" "$bin/fgo"
compile_test FgaStore scripts/monitor/{FgaModels,FgaStore}.swift
"$scratch/FgaStore"
compile_test FgaSkillCommand scripts/monitor/FgaSkillCommand.swift
"$scratch/FgaSkillCommand"
compile_test FgaFineTune scripts/monitor/{FgaModels,FgaFineTune}.swift
"$scratch/FgaFineTune" "$bin/fgo"
compile_test FgaYamlCompiler scripts/monitor/{FgaModels,FgaStore,FgaSkillCommand,FgaFineTune,FgaYamlCompiler}.swift
FGA_TEST_CARD_YAML="$scratch/card-policy.yaml" FGA_TEST_FINE_TUNE_YAML="$scratch/fine-tune.yaml" \
    "$scratch/FgaYamlCompiler" "$bin/fgo" "$bin/panel-action"
compile_test FgaLootSettings scripts/monitor/{FgaModels,FgaStore,FgaSkillCommand,FgaFineTune,FgaYamlCompiler}.swift
"$scratch/FgaLootSettings" "$bin/fgo"
compile_test FgaConfigTransfer scripts/monitor/{FgaModels,FgaStore,FgaSkillCommand,FgaFineTune,FgaYamlCompiler,FgaConfigTransfer}.swift
FGA_TEST_LEGACY_ROUNDTRIP_DIR="$scratch/legacy-roundtrip" "$scratch/FgaConfigTransfer" "$bin/fgo"
compile_test FgaStoppedRecovery scripts/monitor/MonitorStart.swift
"$scratch/FgaStoppedRecovery"

compile_test FgaOverlayLogic scripts/monitor/{FgaModels,FgaOverlayController}.swift
"$scratch/FgaOverlayLogic"
compile_test FgaSetupChecklist scripts/monitor/{FgaModels,FgaOverlayController,MonitorStart,FgaSetupChecklist}.swift
"$scratch/FgaSetupChecklist"
compile_test SupportImages scripts/monitor/SupportImageLibrary.swift
"$scratch/SupportImages" --mock-only "$bin/support-crops"
echo "Monitor native checks passed (16 harnesses)"
if ! "$native_only"; then
    FGA_TEST_CARD_YAML="$scratch/card-policy.yaml" cargo test --offline --locked --test card_order fga_compiled_card_policy_selects_differently_by_wave
    FGA_TEST_FINE_TUNE_YAML="$scratch/fine-tune.yaml" cargo test --offline --locked --test fine_tune
    FGA_TEST_LEGACY_ROUNDTRIP_DIR="$scratch/legacy-roundtrip" cargo test --offline --locked --test config_roundtrip
    # These harnesses launch Python stand-ins for services or helpers.
    /usr/bin/python3 tests/data/panel_mcp.py "$bin/panel-action" "$scratch/PanelTaskEditor" skill-ui
    .venv/bin/python tests/data/offline_mcp.py "$bin/fgo" crops-ui "$scratch/SupportImages"
    for name in UpdateNotice ModeDetector; do
        compile_test "$name" "scripts/monitor/$name.swift"
        "$scratch/$name"
    done
    compile_test PanelSession scripts/monitor/Panel{Response,Session}.swift
    "$scratch/PanelSession"
    echo "Monitor offline tests passed (10 harnesses)"
fi
