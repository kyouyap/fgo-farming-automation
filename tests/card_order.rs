use fgo::{
    Decision::{self, Act},
    Intent::{self, *},
    battle::{Battle, next},
    config::{Color::*, Quest, parse},
    vision::Observation,
};

fn quest(options: &str, turns: &str) -> Quest {
    parse(&format!(
        "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {{}}\n{options}\nturns: {turns}"
    ))
    .unwrap()
}

fn hud(id: u64, turn: u32) -> Observation {
    Observation {
        id,
        screen: "battle".into(),
        wave: Some(1),
        turn: Some(turn),
        master_open: Some(false),
        ..Default::default()
    }
}

fn hand(id: u64, ready: &[u8]) -> Observation {
    Observation {
        id,
        screen: "cards".into(),
        cards: [Arts, Arts, Arts, Buster, Quick].map(Some),
        card_owners: [1, 2, 1, 1, 3].map(Some),
        nps: ready.to_vec(),
        ..Default::default()
    }
}

fn select(q: &Quest, state: &mut Battle, mut hand: Observation, expected: [Intent; 3]) {
    for intent in expected {
        assert_eq!(
            next(q, state, &hand),
            Act(intent.clone()),
            "pick {}",
            hand.picks
        );
        hand.id += 1;
        hand.picks += 1;
        if let Np(slot) = intent {
            hand.nps.retain(|&np| np != slot);
        }
    }
}

#[test]
fn rearranges_only_the_last_two_faces_and_never_changes_the_np_order() {
    for (options, ready, expected) in [
        ("actions: []", &[][..], [Card(1), Card(3), Card(2)]),
        ("actions: [{np: 3}]", &[3], [Np(3), Card(2), Card(1)]),
        (
            "cards_before_np: 1, actions: [{np: 3}]",
            &[3],
            [Card(2), Np(3), Card(1)],
        ),
        (
            "cards_before_np: 2, actions: [{np: 3}]",
            &[3],
            [Card(1), Card(2), Np(3)],
        ),
        (
            "actions: [{np: 3}, {np: 1}]",
            &[1, 3],
            [Np(3), Np(1), Card(1)],
        ),
        (
            "actions: [{np: 3}, {np: 1}, {np: 2}]",
            &[1, 2, 3],
            [Np(3), Np(1), Np(2)],
        ),
    ] {
        let q = quest(
            "rearrange_cards: true",
            &format!("[{{wave: 1, {options}}}]"),
        );
        let mut state = Battle::default();
        assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
        select(&q, &mut state, hand(2, ready), expected);
    }
}

#[test]
fn an_automatic_np_changes_order_only_if_it_can_be_picked() {
    let q = quest(
        "rearrange_cards: true",
        "[{wave: 1, actions: [], auto_casts: {nps: [{np: 3}]}}]",
    );
    for (ready, order) in [
        (&[][..], [Card(1), Card(3), Card(2)]),
        (&[3][..], [Np(3), Card(2), Card(1)]),
    ] {
        let mut state = Battle::default();
        assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
        select(&q, &mut state, hand(2, ready), order);
    }
}

#[test]
fn brave_modes_distinguish_no_np_single_np_and_color_priority() {
    for (mode, actions, ready, expected) in [
        ("with_np", "[]", &[][..], [Card(1), Card(2), Card(3)]),
        ("always", "[]", &[], [Card(1), Card(3), Card(4)]),
        ("with_np", "[{np: 1}]", &[1], [Np(1), Card(1), Card(3)]),
        ("avoid", "[{np: 1}]", &[1], [Np(1), Card(1), Card(2)]),
    ] {
        let q = quest(
            &format!("wave_cards: {{1: {{chain_priority: [Arts], brave_chain: {mode}}}}}"),
            &format!("[{{wave: 1, actions: {actions}}}]"),
        );
        let mut state = Battle::default();
        assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
        let mut cards = hand(2, ready);
        cards.np_colors[0] = Some(Arts);
        select(&q, &mut state, cards, expected);
    }
}

#[test]
fn avoiding_a_brave_chain_uses_verified_owners_and_stops_on_lost_evidence() {
    let q = quest("brave_chain: avoid", "[{wave: 1, actions: []}]");
    let mut cards = hand(2, &[]);
    cards.card_owners = [1, 1, 1, 2, 3].map(Some);
    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
    select(&q, &mut state, cards.clone(), [Card(1), Card(4), Card(2)]);

    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
    assert_eq!(next(&q, &mut state, &cards), Act(Card(1)));
    cards.id += 1;
    cards.picks = 1;
    cards.card_owners[3] = None;
    assert!(matches!(next(&q, &mut state, &cards), Decision::Stop(_)));

    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
    cards.id = 2;
    cards.picks = 0;
    cards.card_owners[4] = None;
    assert!(matches!(next(&q, &mut state, &cards), Decision::Stop(_)));

    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
    cards.card_owners = [Some(1); 5];
    select(&q, &mut state, cards, [Card(1), Card(2), Card(3)]);
}

#[test]
fn turn_and_follow_up_can_disable_or_replace_wave_card_options() {
    let q = quest(
        "wave_cards: {1: {rearrange_cards: true, brave_chain: always}}",
        "[{wave: 1, actions: []}, {wave: 1, actions: [], rearrange_cards: false, brave_chain: none, if_enemies_remain: {max_turns: 1, brave_chain: none}}]",
    );
    let mut state = Battle::default();
    for (turn, order) in [
        (1, [Card(1), Card(4), Card(3)]),
        (2, [Card(1), Card(2), Card(3)]),
        (3, [Card(1), Card(3), Card(2)]),
    ] {
        let id = u64::from(turn) * 10;
        assert_eq!(next(&q, &mut state, &hud(id, turn)), Act(Attack));
        select(&q, &mut state, hand(id + 1, &[]), order);
    }
}

#[test]
fn no_np_brave_modes_require_registered_names_and_faces() {
    use fgo::catalog::Catalog;
    let tmp = tempfile::tempdir().unwrap();
    let cat = Catalog {
        templates: tmp.path().into(),
        ..Default::default()
    };
    for mode in ["always", "avoid"] {
        let q = quest(&format!("brave_chain: {mode}"), "[{wave: 1, actions: []}]");
        let error = cat.preflight(&q).unwrap_err();
        assert!(format!("{error:#}").contains("card-owner-1-name.png"));
    }
    let q = quest("brave_chain: with_np", "[{wave: 1, actions: [{np: 1}]}]");
    let error = cat.preflight(&q).unwrap_err();
    assert!(!format!("{error:#}").contains("card-owner-1-name.png"));
}

#[test]
fn brave_settings_are_typed_and_require_the_mirrored_owner_reader() {
    let base = "version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 1\nmirrored: true\nturns: [{wave: 1, actions: []}]";
    assert!(parse(&format!("{base}\nbrave_chain: with_np")).is_ok());
    assert!(parse(&format!("{base}\nbrave_chain: Arts")).is_err());
    assert!(parse(&format!("{base}\nrearrange_cards: yes")).is_err());
    assert!(
        parse(
            &format!("{base}\nwave_cards: {{1: {{brave_chain: always}}}}")
                .replace("mirrored: true", "mirrored: false")
        )
        .is_err()
    );
}
