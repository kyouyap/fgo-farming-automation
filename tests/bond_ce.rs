use fgo::{
    Intent,
    catalog::resolve,
    config::{BondCeEffect, Quest, parse},
    mirror::guard,
    support::{Choice, Search, choose, route},
    vision::{Observation, Row},
};
use std::fs;

const HEADER: &str = "version: 1\nquest: q\nparty: p\nruns: 1\nconfirm_departure: true\nturns: [{wave: 1, actions: []}]\nsupport:\n";
const ROUTES: &str = "  servant: Example\n  grand: true\n  routes:\n    - {label: normal effect, min_level: 100, min_np_level: 3, bond_ce_effect: normal}\n    - {label: NP effect, min_level: 100, min_np_level: 3, require_bond_np50: true}\n";

fn quest(support: &str) -> Quest {
    parse(&format!("{HEADER}{support}")).unwrap()
}

fn candidate(effect: Option<BondCeEffect>, legacy_np50: Option<bool>) -> Row {
    Row {
        y: 0.41,
        fingerprint: Some("row".into()),
        name: Some("Example".into()),
        np: Some("Example NP".into()),
        grand: Some(true),
        level: Some(100),
        np_level: Some(3),
        bond_ce_effect: effect,
        bond_np50: legacy_np50,
        ..Default::default()
    }
}

#[test]
fn normal_effect_requires_registered_proof_and_keeps_legacy_np_matching() {
    let normal = quest("  grand: true\n  bond_ce_effect: normal\n");
    let np = quest("  grand: true\n  require_bond_np50: true\n");
    let routes = quest(ROUTES);
    let normal_row = candidate(Some(BondCeEffect::Normal), Some(false));
    let stock_only = candidate(None, Some(false));
    let np_row = candidate(None, Some(true));
    let unreadable = candidate(None, None);
    assert_eq!(
        choose(
            &[stock_only.clone(), np_row.clone(), normal_row.clone()],
            &normal,
            &mut Search::default()
        ),
        Choice::Pick(2)
    );
    assert_eq!(
        choose(
            &[normal_row.clone(), unreadable.clone(), np_row.clone()],
            &np,
            &mut Search::default()
        ),
        Choice::Pick(2)
    );
    assert_eq!(route(&normal_row, &routes, None), Some(0));
    assert_eq!(route(&np_row, &routes, None), Some(1));
    assert_eq!(route(&stock_only, &routes, None), None);
    assert_eq!(route(&unreadable, &routes, None), None);
    assert_eq!(
        choose(&[np_row, normal_row], &routes, &mut Search::default()),
        Choice::Pick(1)
    );
}

#[test]
fn positive_bond_effect_must_survive_each_fresh_pick_guard() {
    let mut before: Observation = serde_json::from_str(
        r#"{"id":1,"screen":"support","scroll_position":96,"capture_origins":{"skills":98,"master":98,"cards":98},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#,
    )
    .unwrap();
    before.rows = vec![candidate(Some(BondCeEffect::Normal), Some(false))];
    let mut fresh = before.clone();
    fresh.id += 1;
    let intent = Intent::Pick(0);
    let checked = guard(&before, &fresh, intent.clone()).unwrap();
    fresh.id += 1;
    fresh.rows[0].bond_ce_effect = None;
    assert!(guard(&before, &fresh, intent).is_err());
    assert!(checked.verify_latest(&fresh).is_err());
}

#[test]
fn normal_effect_config_rejects_missing_grand_and_inherited_conflicts() {
    for support in [
        "  bond_ce_effect: normal\n",
        "  grand: true\n  bond_ce_effect: np50\n",
        "  grand: true\n  bond_ce_effect: normal\n  require_bond_np50: true\n",
        &format!("{ROUTES}  bond_ce_effect: normal\n"),
        &format!("{ROUTES}  require_bond_np50: true\n"),
        &ROUTES.replace("  grand: true\n", ""),
    ] {
        assert!(parse(&format!("{HEADER}{support}")).is_err(), "{support}");
    }
    assert!(parse(&format!("{HEADER}{ROUTES}")).is_ok());
}

#[test]
fn only_a_configured_normal_effect_requires_a_registered_template() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("templates")).unwrap();
    fs::write(root.join("party.png"), b"fixture").unwrap();
    fs::write(
        root.join("catalog.json"),
        r#"{"parties":{"p":"party.png"},"servants":{"Example":["Example NP"]}}"#,
    )
    .unwrap();
    let q = quest("  grand: true\n  require_bond_np50: true\n");
    let error = resolve(&q, root).unwrap().preflight(&q).unwrap_err();
    assert!(!error.to_string().contains("bond-effect-normal.png"));
    for q in [
        quest(ROUTES),
        quest("  grand: true\n  bond_ce_effect: normal\n"),
    ] {
        let catalog = resolve(&q, root).unwrap();
        let error = catalog.preflight(&q).unwrap_err();
        assert!(error.to_string().contains("bond-effect-normal.png"));
    }
    fs::write(root.join("templates/bond-effect-normal.png"), b"invalid").unwrap();
    let q = quest("  grand: true\n  bond_ce_effect: normal\n");
    let error = resolve(&q, root).unwrap().preflight(&q).unwrap_err();
    assert!(error.to_string().contains("bond-effect-normal.png"));
}
