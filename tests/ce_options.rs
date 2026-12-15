use fgo::{
    Intent,
    catalog::resolve,
    config::{Quest, parse},
    mirror::guard,
    support::{Choice, Search, choose, route},
    vision::{Observation, Row},
};
use std::fs;

const HEADER: &str = "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nconfirm_departure: true\nturns: [{wave: 1, actions: []}]\nsupport:\n";
const LIST: &str = "  preferred_ces: [{ce: Tea, mlb: true}, {ce: Bond}]\n";

fn config(text: &str) -> Quest {
    parse(&format!("{HEADER}{text}")).unwrap()
}

fn candidate(normal: Option<&str>, reward: Option<&str>, mlb: Option<bool>) -> Row {
    Row {
        y: 0.41,
        grand: Some(true),
        level: Some(120),
        np_level: Some(5),
        mlb,
        reward_mlb: mlb,
        preferred_normal_ce: normal.map(str::to_owned),
        preferred_reward_ce: reward.map(str::to_owned),
        ..Default::default()
    }
}

#[test]
fn each_slot_matches_its_own_ce_and_mlb_proof() {
    let ordinary = config(LIST);
    let either = config(&format!("  grand: true\n{LIST}"));
    let both = config(&format!(
        "  grand: true\n{LIST}  require_both_normal_and_reward_match: true\n"
    ));
    for (q, row, expected) in [
        (
            &ordinary,
            Row {
                grand: Some(false),
                ..candidate(Some("Bond"), None, None)
            },
            Choice::Pick(0),
        ),
        (
            &ordinary,
            Row {
                grand: Some(false),
                ..candidate(None, Some("Bond"), None)
            },
            Choice::Scroll,
        ),
        (
            &either,
            candidate(None, Some("Bond"), None),
            Choice::Pick(0),
        ),
        (&either, candidate(None, Some("Tea"), None), Choice::Scroll),
        (
            &either,
            candidate(None, Some("Tea"), Some(true)),
            Choice::Pick(0),
        ),
        (
            &both,
            candidate(Some("Tea"), Some("Bond"), Some(true)),
            Choice::Pick(0),
        ),
        (
            &both,
            candidate(Some("Tea"), Some("Bond"), None),
            Choice::Scroll,
        ),
        (
            &both,
            candidate(Some("Tea"), None, Some(true)),
            Choice::Scroll,
        ),
        (
            &both,
            candidate(Some("Bond"), Some("Bond"), None),
            Choice::Pick(0),
        ),
    ] {
        assert_eq!(choose(&[row], q, &mut Search::default()), expected);
    }
    let mut row = candidate(Some("Tea"), Some("Bond"), None);
    row.reward_mlb = Some(true);
    assert_eq!(
        choose(&[row], &both, &mut Search::default()),
        Choice::Scroll
    );
    let rows = [
        candidate(Some("Tea"), None, Some(true)),
        candidate(None, Some("Bond"), None),
    ];
    assert_eq!(choose(&rows, &both, &mut Search::default()), Choice::Scroll);
}

#[test]
fn routes_prioritize_proven_matches_and_reapply_them_to_the_same_row() {
    let q = config(
        "  servant: Indra\n  grand: true\n  preferred_ces: [{ce: Tea}, {ce: Bond}]\n  routes:\n    - {label: both, min_level: 120, min_np_level: 5, preferred_ces: [{ce: Tea, mlb: true}, {ce: Bond}], require_both_normal_and_reward_match: true}\n    - {label: fallback, min_level: 120, min_np_level: 5, preferred_ces: [{ce: Bond}]}\n",
    );
    let mut only_reward = candidate(None, Some("Bond"), None);
    only_reward.name = Some("Indra".into());
    only_reward.np = Some("Thunder".into());
    let mut both = only_reward.clone();
    both.preferred_normal_ce = Some("Tea".into());
    both.mlb = Some(true);
    assert_eq!(route(&only_reward, &q, None), Some(1));
    assert_eq!(route(&both, &q, None), Some(0));
    assert_eq!(
        choose(&[only_reward, both.clone()], &q, &mut Search::default()),
        Choice::Pick(1)
    );
    both.fingerprint = Some("row identity".into());
    let mut before: Observation = serde_json::from_str(
        r#"{"id":1,"screen":"support","scroll_position":96,"capture_origins":{"skills":98,"master":98,"cards":98},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#,
    )
    .unwrap();
    before.rows = vec![both];
    let mut fresh = before.clone();
    fresh.id += 1;
    let intent = Intent::Pick(0);
    let checked = guard(&before, &fresh, intent.clone()).unwrap();
    for (normal, reward, mark) in [
        (None, Some("Bond"), Some(true)),
        (Some("Tea"), Some("Bond"), None),
        (Some("Tea"), None, Some(true)),
        (Some("Tea"), Some("Tea"), Some(true)),
    ] {
        let mut changed = fresh.clone();
        changed.id += 1;
        changed.rows[0].preferred_normal_ce = normal.map(str::to_owned);
        changed.rows[0].preferred_reward_ce = reward.map(str::to_owned);
        changed.rows[0].mlb = mark;
        assert!(guard(&before, &changed, intent.clone()).is_err());
        assert!(checked.verify_latest(&changed).is_err());
    }
}

#[test]
fn configuration_and_catalog_reject_incomplete_or_ambiguous_preferences() {
    for support in [
        "  require_both_normal_and_reward_match: true\n",
        "  preferred_ces: [{ce: Tea}]\n  require_both_normal_and_reward_match: true\n",
        "  preferred_ces: [{ce: Tea}, {ce: Tea, mlb: true}]\n",
        "  preferred_ces: [{ce: ' '}]\n",
    ] {
        assert!(parse(&format!("{HEADER}{support}")).is_err(), "{support}");
    }
    let q = parse(&format!("{HEADER}{LIST}").replace("mirrored: true", "mirrored: false")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("party.png"), b"fixture").unwrap();
    fs::write(
        root.join("catalog.json"),
        r#"{"parties":{"p":"party.png"},"ces":{"Tea":1}}"#,
    )
    .unwrap();
    assert!(resolve(&q, root).is_err());
    fs::write(
        root.join("catalog.json"),
        r#"{"parties":{"p":"party.png"},"ces":{"Tea":1,"Bond":1}}"#,
    )
    .unwrap();
    assert!(resolve(&q, root).is_err());
    fs::write(
        root.join("catalog.json"),
        r#"{"parties":{"p":"party.png"},"ces":{"Tea":1,"Bond":2}}"#,
    )
    .unwrap();
    let catalog = resolve(&q, root).unwrap();
    let error = catalog.preflight(&q).unwrap_err().to_string();
    assert!(
        error.contains("ce-1.png") && error.contains("ce-2.png"),
        "{error}"
    );
}
