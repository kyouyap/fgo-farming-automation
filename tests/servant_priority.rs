use fgo::{
    Decision::{Act, Stop},
    Intent::{Attack, Card},
    battle::{Battle, next},
    config::{Color::*, Quest, parse},
    mirror::guard,
    vision::Observation,
};

const HEADER: &str = "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {}\ncard_priority: [Buster, Arts, Quick]\n";

fn quest(options: &str, turns: &str) -> Quest {
    parse(&format!("{HEADER}{options}\nturns: {turns}")).unwrap()
}

fn hud(id: u64, wave: u8, turn: u32) -> Observation {
    Observation {
        id,
        screen: "battle".into(),
        wave: Some(wave),
        turn: Some(turn),
        master_open: Some(false),
        ..Default::default()
    }
}

fn hand(id: u64) -> Observation {
    let mut frame: Observation = serde_json::from_str(
        r#"{"screen":"cards","capture_origins":{"skills":98,"master":98,"cards":98},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#,
    )
    .unwrap();
    frame.id = id;
    frame.cards = [Quick, Arts, Buster, Buster, Arts].map(Some);
    frame.card_owners = [3, 2, 1, 2, 1].map(Some);
    frame.card_owner_roster_verified = true;
    frame
}

fn select(q: &Quest, state: &mut Battle, mut frame: Observation, slots: [u8; 3]) {
    for slot in slots {
        assert_eq!(
            next(q, state, &frame),
            Act(Card(slot)),
            "pick {}",
            frame.picks
        );
        frame.id += 1;
        frame.picks += 1;
    }
}

#[test]
fn wave_turn_and_followup_override_priority_and_empty_disables_it() {
    let q = quest(
        "servant_priority: [1]\nwave_cards: {1: {servant_priority: [2]}}",
        "[{wave: 1, actions: []}, {wave: 1, actions: [], servant_priority: [], if_enemies_remain: {max_turns: 1, servant_priority: [3]}}, {wave: 2, actions: []}]",
    );
    let mut state = Battle::default();
    for (wave, turn, slots) in [
        (1, 1, [4, 2, 1]),
        (1, 2, [3, 4, 2]),
        (1, 3, [1, 2, 3]),
        (2, 4, [3, 5, 1]),
    ] {
        let id = u64::from(turn) * 10;
        assert_eq!(next(&q, &mut state, &hud(id, wave, turn)), Act(Attack));
        select(&q, &mut state, hand(id + 1), slots);
    }
}

#[test]
fn absent_scoped_priority_preserves_legacy_filtering() {
    let legacy = quest("card_owner_priority: [1]", "[{wave: 1, actions: []}]");
    let disabled = quest(
        "card_owner_priority: [1]",
        "[{wave: 1, actions: [], servant_priority: []}]",
    );
    let mut state = Battle::default();
    assert_eq!(next(&legacy, &mut state, &hud(1, 1, 1)), Act(Attack));
    assert!(matches!(next(&legacy, &mut state, &hand(2)), Stop(_)));

    let mut state = Battle::default();
    assert_eq!(next(&disabled, &mut state, &hud(1, 1, 1)), Act(Attack));
    select(&disabled, &mut state, hand(2), [3, 4, 2]);
}

#[test]
fn named_priority_follows_the_confirmed_actor_and_binds_the_plan() {
    let q = quest(
        "servant_priority: [{actor: reserve}, 1]",
        "[{wave: 1, actions: [], if_enemies_remain: {max_turns: 1}}]",
    );
    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1, 1)), Act(Attack));
    let mut frame = hand(2);
    frame.front_actors[1] = Some("reserve".into());
    select(&q, &mut state, frame, [4, 2, 3]);
    assert_eq!(next(&q, &mut state, &hud(10, 1, 2)), Act(Attack));

    let mut frame = hand(11);
    frame.front_actors[2] = Some("reserve".into());
    assert_eq!(next(&q, &mut state, &frame), Act(Card(1)));
    let mut fresh = frame.clone();
    fresh.id += 1;
    let checked = guard(&frame, &fresh, Card(1)).unwrap();
    let mut changed = fresh.clone();
    changed.id += 1;
    changed.front_actors.swap(1, 2);
    assert!(checked.verify_latest(&changed).is_err());
    changed.picks = 1;
    assert!(matches!(next(&q, &mut state, &changed), Stop(_)));
}

#[test]
fn incomplete_owner_evidence_and_duplicate_resolutions_stop_before_picking() {
    let q = quest(
        "servant_priority: [{actor: reserve}, 1]",
        "[{wave: 1, actions: []}]",
    );
    let mut missing_owner = hand(2);
    missing_owner.front_actors[1] = Some("reserve".into());
    missing_owner.card_owners[2] = None;
    let mut overlap = hand(2);
    overlap.front_actors[0] = Some("reserve".into());
    for frame in [hand(2), missing_owner, overlap] {
        let mut state = Battle::default();
        assert_eq!(next(&q, &mut state, &hud(1, 1, 1)), Act(Attack));
        assert!(matches!(next(&q, &mut state, &frame), Stop(_)));
    }

    let mut frame = hand(2);
    frame.front_actors = ["first", "second", "third"].map(|actor| Some(actor.into()));
    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1, 1)), Act(Attack));
    select(&q, &mut state, frame, [3, 5, 1]);
}

#[test]
fn only_a_positively_disabled_face_may_be_excluded_from_ranking() {
    let q = quest("servant_priority: [1]", "[{wave: 1, actions: []}]");
    let mut frame = hand(2);
    frame.cards[2] = None;
    frame.card_owners[2] = None;
    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1, 1)), Act(Attack));
    let decision = next(&q, &mut state, &frame);
    assert!(matches!(decision, Stop(_)), "{decision:?}");

    frame.disabled_cards[2] = true;
    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1, 1)), Act(Attack));
    select(&q, &mut state, frame.clone(), [5, 1, 2]);

    let mut check = frame.clone();
    check.id += 1;
    assert!(guard(&frame, &check, Card(3)).is_err());

    frame.disabled_cards[2] = false;
    let legacy = quest("", "[{wave: 1, actions: []}]");
    let mut state = Battle::default();
    assert_eq!(next(&legacy, &mut state, &hud(1, 1, 1)), Act(Attack));
    select(&legacy, &mut state, frame, [4, 2, 5]);
}

#[test]
fn priority_cannot_use_a_hand_with_only_partial_roster_proof() {
    let q = quest("servant_priority: [1]", "[{wave: 1, actions: []}]");
    let mut frame = hand(2);
    frame.card_owner_roster_verified = false;
    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1, 1)), Act(Attack));
    assert!(matches!(next(&q, &mut state, &frame), Stop(_)));

    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1, 1)), Act(Attack));
    frame.card_owner_roster_verified = true;
    assert_eq!(next(&q, &mut state, &frame), Act(Card(3)));
    frame.id += 1;
    frame.picks = 1;
    frame.card_owner_roster_verified = false;
    assert!(matches!(next(&q, &mut state, &frame), Stop(_)));
}

#[test]
fn servant_priorities_validate_every_config_scope() {
    for yaml in [
        "servant_priority: null\nturns: [{wave: 1, actions: []}]",
        "servant_priority: [4]\nturns: [{wave: 1, actions: []}]",
        "servant_priority: [{actor: '../reserve'}]\nturns: [{wave: 1, actions: []}]",
        "wave_cards: {1: {servant_priority: [1, 1]}}\nturns: [{wave: 1, actions: []}]",
        "turns: [{wave: 1, actions: [], servant_priority: [{actor: a, slot: 1}]}]",
        "turns: [{wave: 1, actions: [], if_enemies_remain: {max_turns: 1, servant_priority: [{actor: a}, {actor: a}]}}]",
        "servant_priority: [1, 2, 3, {actor: a}, {actor: b}, {actor: c}, {actor: d}]\nturns: [{wave: 1, actions: []}]",
    ] {
        assert!(parse(&format!("{HEADER}{yaml}")).is_err(), "{yaml}");
    }
    let standard = HEADER.replace("mirrored: true", "mirrored: false");
    assert!(
        parse(&format!(
            "{standard}servant_priority: [1]\nturns: [{{wave: 1, actions: []}}]"
        ))
        .is_err()
    );
    assert!(
        parse(&format!(
            "{standard}servant_priority: []\nturns: [{{wave: 1, actions: []}}]"
        ))
        .is_ok()
    );

    let dir = tempfile::tempdir().unwrap();
    let q = quest(
        "wave_cards: {1: {servant_priority: [{actor: reserve}]}}",
        "[{wave: 1, actions: []}]",
    );
    let cat = fgo::catalog::Catalog {
        templates: dir.path().into(),
        ..Default::default()
    };
    let error = cat.preflight(&q).unwrap_err();
    assert!(format!("{error:#}").contains("card-owner-1-name.png"));
}
