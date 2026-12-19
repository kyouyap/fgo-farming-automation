//! An old quest YAML keeps its meaning through the monitor's import and generation.
//!
//! `tests/data/FgaConfigTransferTest.swift` imports `tests/data/fga_configs/legacy-*.yaml`,
//! generates the run YAML and writes it to `FGA_TEST_LEGACY_ROUNDTRIP_DIR`. Without that
//! variable this test reads the committed `*.generated.yaml` copies.
use fgo::config::{Quest, parse};
use std::path::{Path, PathBuf};

fn read(path: &Path) -> Quest {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    parse(&text).unwrap_or_else(|e| panic!("{}: {e:#}", path.display()))
}

fn generated(name: &str) -> Quest {
    let path = match std::env::var_os("FGA_TEST_LEGACY_ROUNDTRIP_DIR") {
        Some(dir) => PathBuf::from(dir).join(format!("{name}.yaml")),
        None => Path::new("tests/data/fga_configs").join(format!("{name}.generated.yaml")),
    };
    read(&path)
}

fn turns(q: &Quest) -> Vec<String> {
    q.turns
        .iter()
        .map(|t| format!("{} {:?} {:?}", t.wave, t.actions, t.if_enemies_remain))
        .collect()
}

fn assert_same_quest(name: &str) {
    let old = read(&Path::new("tests/data/fga_configs").join(format!("{name}.yaml")));
    let new = generated(name);
    assert_eq!(new.quest, old.quest, "{name}: quest");
    assert_eq!(new.notes, old.notes, "{name}: notes");
    assert_eq!(new.server, old.server, "{name}: server");
    assert_eq!(new.party, old.party, "{name}: party");
    assert_eq!(
        new.party_selection, old.party_selection,
        "{name}: party_selection"
    );
    assert_eq!(new.ap_cost, old.ap_cost, "{name}: ap_cost");
    assert_eq!(new.ap_cap, old.ap_cap, "{name}: ap_cap");
    assert_eq!(turns(&new), turns(&old), "{name}: turns");
    // Budget, given through the start dialog as the import report says.
    assert_eq!(
        format!("{:?}", new.apples),
        format!("{:?}", old.apples),
        "{name}: apples"
    );
    assert_eq!(new.runs, old.runs, "{name}: runs");
    assert_eq!(
        new.natural_ap_wait_secs, old.natural_ap_wait_secs,
        "{name}: natural_ap_wait_secs"
    );
    assert_eq!(new.batch_refill, old.batch_refill, "{name}: batch_refill");
    // Support selection.
    assert_eq!(new.support.mode, old.support.mode, "{name}: support.mode");
    assert_eq!(
        new.support.fallback, old.support.fallback,
        "{name}: support.fallback"
    );
    assert_eq!(
        new.support.class_tab, old.support.class_tab,
        "{name}: support.class_tab"
    );
    assert_eq!(
        new.support.also_check_all, old.support.also_check_all,
        "{name}: also_check_all"
    );
    assert_eq!(
        format!("{:?}", new.support.fga_preferred),
        format!("{:?}", old.support.fga_preferred),
        "{name}: fga_preferred"
    );
    // The colour order is now the FGA card priority of every wave.
    assert!(!new.wave_cards.is_empty(), "{name}: wave_cards");
    for (wave, cards) in &new.wave_cards {
        assert_eq!(
            cards.card_priority.map(|p| format!("{p:?}")),
            Some(format!("{:?}", old.card_priority)),
            "{name}: card priority of wave {wave}"
        );
    }
    assert_eq!(
        format!("{:?}", new.mirror_canvas),
        format!("{:?}", old.mirror_canvas),
        "{name}: mirror_canvas"
    );
}

#[test]
fn legacy_yaml_survives_import_and_generation() {
    assert_same_quest("legacy-quest");
}

#[test]
fn legacy_turns_the_command_cannot_express_are_inherited() {
    assert_same_quest("legacy-inherit");
}

#[test]
fn legacy_anchors_resolve_into_the_skill_command() {
    assert_same_quest("legacy-anchors");
}
