use fgo::{
    Intent,
    catalog::resolve,
    config::{Quest, parse},
    mirror::guard,
    support::{Choice, Search, choose},
    vision::{Observation, Row},
};
use std::fs;

const HEADER: &str =
    "version: 1\nquest: q\nparty: p\nruns: 1\nturns: [{wave: 1, actions: []}]\nsupport:\n";

fn configured(support: &str) -> Quest {
    parse(&format!("{HEADER}{support}")).unwrap()
}

fn candidate(y: f64) -> Row {
    Row {
        y,
        fingerprint: Some(format!("row-{y}")),
        preferred_servant_match: Some(true),
        preferred_friend_match: Some(true),
        equipped_ce_match: Some(true),
        fga_friend: Some(true),
        friend: Some(false),
        ..Default::default()
    }
}

#[test]
fn fga_chooses_first_visible_eligible_row_and_ignores_friend_names_unless_enabled() {
    let q = configured(
        "  fga_preferred: {servants: [portrait_a, portrait_b], friend_names: [player_a]}\n  preferred_ces: [{ce: Tea, mlb: true}, {ce: Bond}]",
    );
    let first = Row {
        preferred_friend_match: None,
        fga_friend: None,
        preferred_normal_ce: Some("Bond".into()),
        ..candidate(0.42)
    };
    let second = Row {
        preferred_normal_ce: Some("Tea".into()),
        mlb: Some(true),
        ..candidate(0.65)
    };
    let rows = [second, first];
    assert_eq!(choose(&rows, &q, &mut Search::default()), Choice::Pick(1));
    let native = configured("  preferred_ces: [{ce: Tea, mlb: true}, {ce: Bond}]");
    assert_eq!(
        choose(&rows, &native, &mut Search::default()),
        Choice::Pick(0)
    );
}

#[test]
fn fga_requires_same_row_evidence_of_equipment_portrait_name_and_badge() {
    let q = configured(
        "  friends_only: true\n  fga_preferred: {servants: [portrait_a], friend_names: [player_a], equipped_ces: [Tea]}",
    );
    let valid = candidate(0.42);
    let incomplete = [
        Row {
            equipped_ce_match: None,
            preferred_reward_ce: Some("Tea".into()),
            ..valid.clone()
        },
        Row {
            preferred_servant_match: Some(false),
            ..valid.clone()
        },
        Row {
            preferred_friend_match: None,
            ..valid.clone()
        },
        Row {
            fga_friend: None,
            ..valid.clone()
        },
    ];
    assert_eq!(
        choose(&incomplete, &q, &mut Search::default()),
        Choice::Scroll
    );
    assert_eq!(
        choose(std::slice::from_ref(&valid), &q, &mut Search::default()),
        Choice::Pick(0)
    );

    let native = configured("  friends_only: true");
    assert_eq!(
        choose(&[valid], &native, &mut Search::default()),
        Choice::Scroll
    );
}

#[test]
fn unconfirmed_automatic_routes_still_require_a_true_friend() {
    let yaml = HEADER.replace("runs: 1", "runs: unlimited\nmirrored: true");
    let q = parse(&format!(
        "{yaml}  grand: true\n  friends_only: true\n  fga_preferred: {{equipped_ces: [Tea]}}\n  routes: [{{label: route, servant: Actor, party: p, actions: [{{np: 1}}], min_level: 1, min_np_level: 1}}]"
    )).unwrap();
    let mut row = Row {
        name: Some("Actor".into()),
        np: Some("NP".into()),
        np_level: Some(1),
        level: Some(1),
        grand: Some(true),
        ..candidate(0.42)
    };
    assert_eq!(
        choose(std::slice::from_ref(&row), &q, &mut Search::default()),
        Choice::Scroll
    );
    row.friend = Some(true);
    assert_eq!(choose(&[row], &q, &mut Search::default()), Choice::Pick(0));
}

#[test]
fn fga_uses_screen_order_even_with_ranked_routes() {
    let yaml = HEADER.replace("runs: 1", "runs: 1\nconfirm_departure: true");
    let support = "  servant: Actor\n  preferred_ces: [{ce: Tea}, {ce: Bond}]\n  routes: [{label: higher, min_level: 100, min_np_level: 1}, {label: lower, min_level: 1, min_np_level: 1}]";
    let legacy = parse(&format!("{yaml}{support}")).unwrap();
    let fga = parse(&format!("{yaml}{support}\n  fga_preferred: {{}}")).unwrap();
    let row = Row {
        name: Some("Actor".into()),
        np: Some("NP".into()),
        np_level: Some(1),
        level: Some(90),
        preferred_normal_ce: Some("Tea".into()),
        ..candidate(0.42)
    };
    let rows = [
        row.clone(),
        Row {
            level: Some(100),
            y: 0.65,
            ..row
        },
    ];
    assert_eq!(
        choose(&rows, &legacy, &mut Search::default()),
        Choice::Pick(1)
    );
    assert_eq!(choose(&rows, &fga, &mut Search::default()), Choice::Pick(0));
}

#[test]
fn tap_guard_rechecks_fga_evidence_on_the_selected_row() {
    let mut before: Observation = serde_json::from_str(
        r#"{"id":1,"screen":"support","scroll_position":96,"capture_origins":{"skills":98,"master":98,"cards":98},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#,
    )
    .unwrap();
    before.rows.push(candidate(0.42));
    let mut fresh = before.clone();
    fresh.id += 1;
    let checked = guard(&before, &fresh, Intent::Pick(0)).unwrap();
    let row = &before.rows[0];
    for unreadable in [
        Row {
            equipped_ce_match: None,
            ..row.clone()
        },
        Row {
            preferred_servant_match: None,
            ..row.clone()
        },
        Row {
            preferred_friend_match: None,
            ..row.clone()
        },
        Row {
            fga_friend: None,
            ..row.clone()
        },
    ] {
        let mut latest = fresh.clone();
        latest.id += 1;
        latest.rows = vec![unreadable];
        assert!(guard(&before, &latest, Intent::Pick(0)).is_err());
        assert!(checked.verify_latest(&latest).is_err());
    }
}

#[test]
fn configuration_requires_a_positive_selection_and_a_normal_ce_proof() {
    for invalid in [
        "  fga_preferred: {}",
        "  fga_preferred: {friend_names: [player_a], equipped_ces: [Tea]}",
        "  fga_preferred: {servants: [portrait_a]}",
        "  fga_preferred: {servants: [portrait_a, portrait_a], equipped_ces: [Tea]}",
        "  mode: first\n  fga_preferred: {}\n  preferred_ces: [{ce: Tea}]",
        "  fga_preferred: {equipped_ces: [Tea]}\n  preferred_ces: [{ce: Tea}]",
    ] {
        assert!(parse(&format!("{HEADER}{invalid}")).is_err(), "{invalid}");
    }
}

#[test]
fn catalog_validates_equipped_ce_proof_and_only_enabled_name_images() {
    let q = configured(
        "  servant: Actor\n  fga_preferred: {friend_names: [player_a], equipped_ces: [Tea]}",
    );
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("party.png"), b"fixture").unwrap();
    let index = root.join("catalog.json");
    fs::write(
        &index,
        r#"{"parties":{"p":"party.png"},"servants":{"Actor":["NP"]}}"#,
    )
    .unwrap();
    assert!(resolve(&q, root).is_err());
    fs::write(
        index,
        r#"{"parties":{"p":"party.png"},"servants":{"Actor":["NP"]},"ces":{"Tea":42}}"#,
    )
    .unwrap();
    let catalog = resolve(&q, root).unwrap();
    assert!(
        catalog
            .preflight(&q)
            .unwrap_err()
            .to_string()
            .contains("ce-42.png")
    );

    let mut friends = q.clone();
    friends.support.friends_only = true;
    assert!(resolve(&friends, root).is_err());
}
