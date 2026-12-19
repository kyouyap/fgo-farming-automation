# macOS版 Fate/Grand Automata (FGA) UI完全再現 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (recommended here for speed/token efficiency) or superpowers:subagent-driven-development to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Rebuild the macOS SwiftUI/AppKit front-end in `scripts/monitor/` into a faithful 2-layer Fate/Grand Automata (FGA) native macOS app covering all 113 `docs/epic2/settings.tsv` settings and all 8 automation modes while keeping the Rust fail-closed binaries unchanged.

**Architecture:** Layer 1 is a normal Dock-capable SwiftUI `NSWindow` (`Home → Battle Configs → Skill Maker / More Options / Fine-Tune / Support Images / Troubleshooting`) backed by an FGA-native JSON store (`prefs.json`, `battle_configs/*.json`) with pinned `972ff4c3` Android FGA `.fga`/`.json` import/export. Layer 2 is a non-activating floating AppKit `NSPanel` (`▶`/`■`/`⏸`) tracking iPhone Mirroring via `CGWindowListCopyWindowInfo` plus an AutoDetect Start Dialog and 5 on-demand safety/resume/approval/binding modals bridging to the 5 existing Rust binaries (`fgo`, `farm-status`, `panel-action`, `support-crops`, `detect-mode`) via content-hashed immutable YAMLs.

**Tech Stack:** Swift 5 (`-warnings-as-errors`), SwiftUI, AppKit, Foundation, SQLite3 read-only CLI/C API, existing Rust CLI binaries in `target/debug/`.

**Spec:** `docs/superpowers/specs/2026-12-18-fga-ui-parity-design.md`

## Global Constraints

- Zero Rust binary changes (`fgo`, `farm-status`, `panel-action`, `support-crops`, `detect-mode` and fail-closed SQLite ledger/approval invariants remain untouched).
- All Swift sources live flat under `scripts/monitor/*.swift` and compile cleanly under `swiftc -swift-version 5 -warnings-as-errors` with zero Python/JVM dynamic library linkage.
- Bundle contract preserved: `CFBundleIdentifier = local.fgo.farmmonitor`, executable `Contents/MacOS/FarmMonitor`, `--check-workspace` passes in read-only sandbox (`tests/monitor_bundle.sh`), `LSUIElement` removed so Dock + Cmd+Tab work normally alongside a menu bar `NSStatusItem`.
- `Monitor.swift` preserves `-D FGO_MONITOR_TEST` symbols (`Monitor.controlArguments`, `Monitor.request`, `Snapshot`, `Selection`, `FarmRecognitionDisplay`) and `PanelWindow.swift` stays compatible with `tests/monitor_hosting.sh`.
- All 113 keys in `docs/epic2/settings.tsv` are persisted in `prefs.json` / `FgaBattleConfig` and tracked in `docs/epic2/settings-coverage.tsv`.
- Never overwrite or delete a generated Battle YAML referenced by an unfinished run or a generated Panel YAML referenced by an unsettled receipt.

## Review Focus

1. **Android FGA `.fga` edge inputs**: missing keys, unknown future keys, stringified ints (`autoskill_party: "-1"`, `raid_delay_seconds: "3"`), empty `spam_x`, and batch JSON arrays must import losslessly without crashing (pinned in Task 1 `FgaStoreTest`).
2. **Invalid or uncalibrated Battle/Panel launches**: enabling SQ, Command Spell, `spam`, `materials`, `storySkip`, `receiveEmbersWhenGiftBoxFull`, or `shouldPerformAscension` without matching `macBinding`/base panel calibration must return structured gate diagnostics before launch rather than emitting broken YAML (pinned in Task 2 `FgaYamlCompilerTest`).
3. **Immutable YAML & cross-config unfinished run protection**: editing a config or tweaking Start Dialog options must mint a new `<uuid>-<8hex>.yaml` / `<mode>-<8hex>.yaml` path without touching earlier unfinished files (pinned in Task 2 & Task 3 tests).
4. **iPhone Mirroring window resize/hide/off-screen clamping**: overlay button coordinates must clamp cleanly inside visible bounds, hide when mirroring disappears, and restore exact relative offset (`playBtnLocation`) on return (pinned in Task 3 `FgaOverlayLogicTest`).
5. **`detect-mode --live` single-quest constraint**: AutoDetect must pass at most one `--quest` YAML (active server config) and omit `--support-images` on `▶` so Support screens default to Battle without multi-match error (pinned in Task 3 & Task 6).

---

### Task 1: FGA Core Models & Store (`FgaModels.swift`, `FgaStore.swift`)

**Files:**
- Create: `scripts/monitor/FgaModels.swift`
- Create: `scripts/monitor/FgaStore.swift`
- Test: `tests/data/FgaStoreTest.swift`

**Interfaces:**
- Produces:
  - `FgaGameServer`, `FgaScriptMode`, `FgaSupportPrefs`, `FgaSpamServantConfig`, `FgaMacBinding`, `FgaBattleConfig`
  - `FgaRefillPrefs`, `FgaServerPrefs`, `FgaServantEnhancementPrefs`, `FgaFineTunePrefs`, `FgaPrefs` (covering all 113 keys from `docs/epic2/settings.tsv` plus `panelBindings: [String: String]` and `activePanelJobs: [String]`)
  - `FgaStore`: `loadPrefs() -> FgaPrefs`, `savePrefs(_:) throws`, `listConfigs(server:) -> [FgaBattleConfig]`, `saveConfig(_:) throws`, `deleteConfig(id:) throws`, `importAndroidFgaJSON(_: Data) throws -> [FgaBattleConfig]`, `exportAndroidFgaJSON(_: [FgaBattleConfig]) throws -> Data`, `importLegacyQuestYAML(at: URL) throws -> FgaBattleConfig`

- [ ] **Step 1: Write `tests/data/FgaStoreTest.swift` covering all 113 prefs round-trip, pinned `972ff4c3` flat `snake_case` `.fga` single/array import & export (excluding `macBinding`, tolerating unknown keys & stringified ints), internal `camelCase` import, and legacy `.local/*.yaml` import.**
- [ ] **Step 2: Run compile check to confirm it fails before implementation.**
  Run: `swiftc -swift-version 5 -warnings-as-errors tests/data/FgaStoreTest.swift -o /tmp/FgaStoreTest` -> Expected: FAIL (missing `FgaModels` / `FgaStore`).
- [ ] **Step 3: Implement `scripts/monitor/FgaModels.swift` and `scripts/monitor/FgaStore.swift`.**
- [ ] **Step 4: Compile & run `FgaStoreTest` with `-warnings-as-errors`.**
  Run: `swiftc -swift-version 5 -warnings-as-errors scripts/monitor/FgaModels.swift scripts/monitor/FgaStore.swift scripts/monitor/QuestEditor.swift scripts/monitor/QuestTurnHistory.swift tests/data/FgaStoreTest.swift -o /tmp/FgaStoreTest && /tmp/FgaStoreTest` -> Expected: PASS.
- [ ] **Step 5: Commit `FgaModels.swift`, `FgaStore.swift`, `tests/data/FgaStoreTest.swift`.**

---

### Task 2: FGA `skillCommand` Compiler & Immutable YAML Synchronizer (`FgaSkillCommand.swift`, `FgaYamlCompiler.swift`)

**Files:**
- Create: `scripts/monitor/FgaSkillCommand.swift`
- Create: `scripts/monitor/FgaYamlCompiler.swift`
- Test: `tests/data/FgaSkillCommandTest.swift`
- Test: `tests/data/FgaYamlCompilerTest.swift`

**Interfaces:**
- Consumes: `FgaBattleConfig`, `FgaPrefs`, `FgaServerPrefs`, `FgaMacBinding` from Task 1
- Produces:
  - `FgaSkillStep` enum + `FgaSkillCommandParser`: `parse(_ command: String) throws -> [FgaSkillStep]`, `serialize(_ steps: [FgaSkillStep]) -> String`, `containsCommandSpell(_ steps: [FgaSkillStep]) -> Bool`
  - `FgaCompileGate` (structured missing-binding / missing-calibration report for Modal #5)
  - `FgaYamlCompiler`:
    - `compileBattleYAML(config: FgaBattleConfig, prefs: FgaPrefs, serverPrefs: FgaServerPrefs, dirRoot: URL, workspaceRoot: URL) throws -> FgaBattleCompileResult` (writes immutable `generated/<uuid>-<8hex>.yaml`, applies `confirm_departure` rule: default `false`, auto `true` on SQ or Command Spell + `runs: 1` for Command Spell, targets top-level `Quest.spam`, validates via `fgo check`)
    - `compilePanelYAML(mode: FgaScriptMode, prefs: FgaPrefs, dirRoot: URL, panelActionBinary: URL) throws -> FgaPanelCompileResult` (returns base YAML unchanged when params match, otherwise writes persistent `panel_jobs/<mode>-<8hex>.yaml` with absolute image paths, deterministic `<baseJob>-<8hex>` `job:`, enforces `ServantEnhancement` mutual-exclusion / `Lottery` `on_full` / `CEBomb` validation via `panel-action --validate-stdin`)

- [ ] **Step 1: Write `tests/data/FgaSkillCommandTest.swift` (round-trip for `a`–`i`, targets `1..3`, 2-ally, choice skills, Master `j/k/l`, Order Change `x`, enemy targets `t1..t6`, NPs `4/5/6`, No-op `0/n`, multi-wave `,#,`, Command Spell) and `tests/data/FgaYamlCompilerTest.swift` (battle compilation verified with real `target/debug/fgo check`, `confirm_departure` auto-upgrade, `Quest.spam` output, immutable hash filenames, missing-calibration gates, panel YAML absolute-path patching & persistent job hash).**
- [ ] **Step 2: Run compile check to confirm failure.**
- [ ] **Step 3: Implement `scripts/monitor/FgaSkillCommand.swift` and `scripts/monitor/FgaYamlCompiler.swift`.**
- [ ] **Step 4: Compile & run both harnesses against `target/debug/fgo` and `target/debug/panel-action`.**
  Expected: PASS with 0 warnings.
- [ ] **Step 5: Commit Task 2 files.**

---

### Task 3: Engine Bridge Refactor & Floating Overlay Controller (`Monitor.swift`, `FgaOverlayController.swift`)

**Files:**
- Modify: `scripts/monitor/Monitor.swift` (retain `farm-status` IPC, `-D FGO_MONITOR_TEST` symbols, add read-only `.local/runs.sqlite3` cross-config blocker lookup; remove legacy menu-bar popover views)
- Create: `scripts/monitor/FgaOverlayController.swift`
- Test: `tests/data/FgaOverlayLogicTest.swift`

**Interfaces:**
- Consumes: `FgaPrefs`, `FgaStore`, `FgaScriptMode`
- Produces:
  - `Monitor.findUnfinishedRunInLedger(workspaceRoot: URL) -> (runId: String, profilePath: String)?`
  - `FgaOverlayGeometry`: `clampedOrigin(mirrorFrame: CGRect, relativeOffset: CGPoint, buttonSize: CGSize) -> CGPoint`, `relativeOffset(origin: CGPoint, mirrorFrame: CGRect) -> CGPoint`
  - `FgaOverlayState`: `.stopped | .idle | .detecting | .showingDialog | .running | .paused | .summary`
  - `FgaOverlayController`: `startService()`, `stopService()`, `updateMirrorFrame(_:)`, `setDebugRegions(_:)`, non-activating floating `NSPanel` for `▶`/`■`/`⏸`, click-through debug region `NSPanel`

- [ ] **Step 1: Write `tests/data/FgaOverlayLogicTest.swift` testing coordinate clamping, `playBtnLocation` persistence across mirroring moves/resizes, mirroring hide/show visibility, `hidePlayButton` during active run, and state machine transitions.**
- [ ] **Step 2: Implement `scripts/monitor/FgaOverlayController.swift` and refactor `scripts/monitor/Monitor.swift` (keeping `tests/monitor_roundtrip.swift` symbols intact).**
- [ ] **Step 3: Compile & run `FgaOverlayLogicTest` and `tests/native_runtime.sh` (`monitor_roundtrip.swift`).**
  Expected: PASS.
- [ ] **Step 4: Commit Task 3 files.**

---

### Task 4: Layer 1 — App Shell, Home, More Options & Fine-Tune (`FgaApp.swift`, `FgaHomeView.swift`, `FgaMoreOptionsView.swift`)

**Files:**
- Create: `scripts/monitor/FgaApp.swift`
- Create: `scripts/monitor/FgaHomeView.swift`
- Create: `scripts/monitor/FgaMoreOptionsView.swift`

**Interfaces:**
- Consumes: `FgaStore`, `FgaModels`, `Monitor`, `FgaOverlayController`, `MonitorStart`, `SupportImages`, `DiagnosticMovie`, `UpdateNotice`
- Produces:
  - `@main` / `AppDelegate` entry with `--check-workspace`, Dock-capable main `NSWindow`, menu bar `NSStatusItem` fallback (Open Window / Toggle Service / Stop Run), `FgaAppCoordinator` shared observable state
  - `FgaHomeView` (Top server picker, 4 main FGA tiles, Start/Stop Service FAB, Troubleshooting/Permissions subview)
  - `FgaMoreOptionsView` + `FgaFineTuneView` (all 4 More Options categories, all Fine-Tune sliders/steppers + reset defaults + saved-only captions, guided Support Image Manager jump for `supportImagesExtractedVersion`)

- [ ] **Step 1: Implement `FgaApp.swift`, `FgaHomeView.swift`, and `FgaMoreOptionsView.swift` with native macOS SwiftUI controls.**
- [ ] **Step 2: Compile-verify against existing Swift files with `swiftc -swift-version 5 -warnings-as-errors`.**
- [ ] **Step 3: Commit Task 4 files.**

---

### Task 5: Layer 1 — Battle Configs List, Detail Editor & Skill Maker (`FgaBattleConfigListView.swift`, `FgaBattleConfigDetailView.swift`, `FgaSkillMakerView.swift`)

**Files:**
- Create: `scripts/monitor/FgaBattleConfigListView.swift`
- Create: `scripts/monitor/FgaBattleConfigDetailView.swift`
- Create: `scripts/monitor/FgaSkillMakerView.swift`

**Interfaces:**
- Consumes: `FgaStore`, `FgaSkillCommand`, `PanelMaterials`, `SupportImages`
- Produces:
  - `FgaBattleConfigListView`: server filter, search, create, duplicate, delete, `.fga`/`.json` import/export, `.local/*.yaml` import
  - `FgaBattleConfigDetailView`: Basic, Skill Command preview + Skill Maker sheet, Support full options + routes, Card Priority (Wave-wise drag reorder) + Brave/Chain/Rearrange/Servant Priority + Shuffle, Spam (front 1–3, Wave/mode/target), Auto Target, Raid Delay, 97-material picker
  - `FgaSkillMakerView`: horizontal FGO battle layout (Wave/Turn bar, clickable history chips, undo/clear/done, Enemy Targets 1–6, Servants 1–3 × Skills 1–3, Master 1–3, Order Change 6-slot modal, Attack/NP 1–3/Next Turn/Next Wave/No-op modal, Single/2-Ally/Choice-Skill modals, Command Spell modal)

- [ ] **Step 1: Implement `FgaBattleConfigListView.swift`, `FgaBattleConfigDetailView.swift`, and `FgaSkillMakerView.swift`.**
- [ ] **Step 2: Compile-verify full app target with `swiftc -swift-version 5 -warnings-as-errors`.**
- [ ] **Step 3: Commit Task 5 files.**

---

### Task 6: Layer 2 — AutoDetect Start Dialog & 5 On-Demand Modals (`FgaStartDialogView.swift`)

**Files:**
- Create: `scripts/monitor/FgaStartDialogView.swift`

**Interfaces:**
- Consumes: `FgaStore`, `FgaYamlCompiler`, `FgaOverlayController`, `Monitor`, `ModeDetector`, `PanelWindow`, `PanelSession`, `PanelTaskEditor`, `SupportImages`, `TemplateEditor`
- Produces:
  - `FgaStartDialogView`: runs `detect-mode --live` (single active `--quest` + bound `--panel`s, omitting `--support-images` so Support defaults to Battle), renders all 8 mode panels + manual `scriptMode` dropdown
  - All 5 on-demand modals: ① Pause/Stop Summary (`stopAfterThisRun`), ② Battle Safety Confirmation (Quartz/Command Spell/Departure), ③ PanelSession Preview/Approval/Result Modal (`PanelWindow`), ④ Interrupted Run Resume/Settle Modal (including read-only SQLite cross-config lookup), ⑤ Lightweight `macBinding` & Missing Template/Panel Picker Modal

- [ ] **Step 1: Implement `FgaStartDialogView.swift` and wire it into `FgaOverlayController.swift` & `FgaApp.swift`.**
- [ ] **Step 2: Compile-verify full app target with `swiftc -swift-version 5 -warnings-as-errors`.**
- [ ] **Step 3: Commit Task 6 files.**

---

### Task 7: Build Script, Cleanup Prototype Files, Test Harnesses, Audit Table & Full Verification

**Files:**
- Delete: `scripts/monitor/SkillMaker.swift`, `scripts/monitor/BattleConfigEditor.swift`, `scripts/monitor/QuestLibrary.swift`
- Modify: `scripts/monitor/install.sh` (remove `LSUIElement`, compile all `Fga*.swift` + retained modules)
- Modify: `tests/monitor_offline.sh` (add `FgaStore`, `FgaSkillCommand`, `FgaYamlCompiler`, `FgaOverlayLogic`; update `QuestFile` / remove superseded `SkillMaker` harness)
- Modify: `docs/epic2/settings-coverage.tsv` (sync file references to new `Fga*.swift` modules)

- [ ] **Step 1: Delete superseded prototype files and update `scripts/monitor/install.sh`, `tests/monitor_offline.sh`, and `docs/epic2/settings-coverage.tsv`.**
- [ ] **Step 2: Run full offline & bundle verification suites:**
  - `bash tests/monitor_offline.sh`
  - `bash tests/monitor_bundle.sh`
  - `bash tests/monitor_hosting.sh`
  - `python3 scripts/check_settings_coverage.py`
  - `PATH="$HOME/.cargo/bin:$PATH" cargo test --offline --locked --lib --test mirror --test support_frames --test command_spell --test native_vision --test support --test preferred_support --test fallback --test skill_choices`
  Expected: ALL PASS with 0 errors and 0 Swift warnings.
- [ ] **Step 3: Run `scripts/monitor/install.sh` to build, sign, and launch `~/Applications/FGO 周回モニター.app`, and verify Dock window + `--check-workspace`.**
- [ ] **Step 4: Commit Task 7 files.**
