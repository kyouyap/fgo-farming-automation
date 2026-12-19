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
fn fga_always_needs_chain_priority_for_a_brave_chain_without_np() {
    for (options, turn, expected) in [
        ("", "", [Card(1), Card(3), Card(4)]),
        ("card_order: fga", "", [Card(1), Card(2), Card(3)]),
        (
            "card_order: fga\nwave_cards: {1: {chain_priority: [Arts]}}",
            "",
            [Card(1), Card(3), Card(4)],
        ),
        (
            "card_order: fga\nwave_cards: {1: {chain_priority: [Arts]}}",
            ", chain_priority: []",
            [Card(1), Card(2), Card(3)],
        ),
    ] {
        let q = quest(
            &format!("brave_chain: always\n{options}"),
            &format!("[{{wave: 1, actions: []{turn}}}]"),
        );
        let mut state = Battle::default();
        assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
        select(&q, &mut state, hand(2, &[]), expected);
    }
}

#[test]
fn fga_without_chain_priority_promotes_even_one_verified_np_owner_card() {
    for (mode, actions, ready, order) in [
        ("with_np", "[{np: 3}]", &[3][..], [Np(3), Card(5), Card(1)]),
        ("always", "[{np: 3}]", &[3][..], [Np(3), Card(5), Card(1)]),
        (
            "with_np",
            "[{np: 3}, {np: 1}]",
            &[1, 3][..],
            [Np(3), Np(1), Card(5)],
        ),
    ] {
        let q = quest(
            &format!("card_order: fga\nbrave_chain: {mode}"),
            &format!("[{{wave: 1, actions: {actions}}}]"),
        );
        let mut state = Battle::default();
        assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
        let mut cards = hand(2, ready);
        cards.cards[1] = None;
        select(&q, &mut state, cards, order);
    }
}

#[test]
fn fga_rearranges_across_np_with_chain_priority_or_with_np_mode() {
    for (options, order) in [
        ("", [Card(1), Np(3), Card(2)]),
        ("brave_chain: with_np", [Card(1), Np(3), Card(5)]),
        ("brave_chain: always", [Card(1), Np(3), Card(5)]),
        (
            "wave_cards: {1: {chain_priority: [Arts]}}",
            [Card(2), Np(3), Card(1)],
        ),
    ] {
        let q = quest(
            &format!("card_order: fga\nrearrange_cards: true\n{options}"),
            "[{wave: 1, cards_before_np: 1, actions: [{np: 3}]}]",
        );
        let mut state = Battle::default();
        assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
        let mut cards = hand(2, &[3]);
        cards.np_colors[2] = Some(Arts);
        select(&q, &mut state, cards, order);
    }
}

#[test]
fn fga_waits_for_np_pick_and_rechecks_a_preferred_face_owner() {
    let q = quest(
        "card_order: fga\nbrave_chain: with_np",
        "[{wave: 1, actions: [{np: 3}]}]",
    );
    let fresh_cards = |state: &mut Battle| {
        assert_eq!(next(&q, state, &hud(1, 1)), Act(Attack));
        hand(2, &[3])
    };
    let mut state = Battle::default();
    let mut cards = fresh_cards(&mut state);
    cards.nps.clear();
    assert!(matches!(next(&q, &mut state, &cards), Decision::Stop(_)));

    let mut state = Battle::default();
    let mut cards = fresh_cards(&mut state);
    cards.cards = [None; 5];
    assert!(matches!(next(&q, &mut state, &cards), Decision::Stop(_)));

    let mut state = Battle::default();
    let mut cards = fresh_cards(&mut state);
    assert_eq!(next(&q, &mut state, &cards), Act(Np(3)));
    cards.id += 1;
    assert_eq!(next(&q, &mut state, &cards), Decision::Wait);
    cards.id += 1;
    cards.picks = 1;
    cards.nps.clear();
    cards.card_owners[4] = None;
    assert!(matches!(next(&q, &mut state, &cards), Decision::Stop(_)));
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
fn fga_preflight_checks_portraits_on_effective_turns_and_follow_ups() {
    use fgo::catalog::Catalog;
    let tmp = tempfile::tempdir().unwrap();
    let cat = Catalog {
        templates: tmp.path().into(),
        ..Default::default()
    };
    for (options, turn, needs_portraits) in [
        ("", "", false),
        ("wave_cards: {1: {chain_priority: [Arts]}}", "", true),
        (
            "wave_cards: {1: {chain_priority: [Arts]}}",
            ", chain_priority: []",
            false,
        ),
        (
            "wave_cards: {1: {chain_priority: [Arts]}}",
            ", chain_priority: [], if_enemies_remain: {max_turns: 1}",
            true,
        ),
        (
            "wave_cards: {1: {chain_priority: [Arts]}}",
            ", chain_priority: [], if_enemies_remain: {max_turns: 1, chain_priority: []}",
            false,
        ),
    ] {
        let q = quest(
            &format!("card_order: fga\nbrave_chain: always\n{options}"),
            &format!("[{{wave: 1, actions: []{turn}}}]"),
        );
        let error = cat.preflight(&q).unwrap_err();
        assert_eq!(
            format!("{error:#}").contains("card-owner-1-name.png"),
            needs_portraits
        );
    }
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

#[test]
fn fga_avoid_chain_prefers_a_different_owner_even_without_brave_avoid() {
    for (order, expected) in [("fga", [1, 3, 2]), ("native", [1, 2, 3])] {
        let q = quest(
            &format!("card_order: {order}\ncard_priority: [Buster, Arts, Quick]"),
            "[{wave: 1, actions: [], chain_priority: [Avoid]}]",
        );
        let mut cards = hand(2, &[]);
        cards.cards = [Buster, Buster, Arts, Arts, Buster].map(Some);
        cards.card_owners = [2, 2, 3, 3, 2].map(Some);
        let mut state = Battle::default();
        assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
        select(&q, &mut state, cards, expected.map(Card));
    }
}

#[test]
fn fga_avoid_chain_rechecks_owners_and_defaults_to_color_if_evidence_is_incomplete() {
    let q = quest(
        "card_order: fga\ncard_priority: [Buster, Arts, Quick]",
        "[{wave: 1, actions: [], chain_priority: [Avoid]}]",
    );
    let mut cards = hand(2, &[]);
    cards.cards = [Buster, Buster, Arts, Arts, Quick].map(Some);
    cards.card_owners = [1, 1, 1, 2, 3].map(Some);
    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
    select(&q, &mut state, cards.clone(), [Card(1), Card(4), Card(2)]);

    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
    assert_eq!(next(&q, &mut state, &cards), Act(Card(1)));
    let mut changed = cards.clone();
    changed.id += 1;
    changed.picks = 1;
    changed.card_owners[3] = None;
    assert!(matches!(next(&q, &mut state, &changed), Decision::Stop(_)));

    let mut state = Battle::default();
    cards.card_owners[3] = None;
    assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
    select(&q, &mut state, cards, [Card(1), Card(2), Card(3)]);
}

#[test]
fn fga_avoid_chain_with_two_nps_does_not_depend_on_the_single_face_owner() {
    let q = quest(
        "card_order: fga",
        "[{wave: 1, actions: [{np: 1}, {np: 2}], chain_priority: [Avoid]}]",
    );
    let mut cards = hand(2, &[1, 2]);
    cards.np_colors = [Some(Arts), Some(Arts), None];
    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
    assert_eq!(next(&q, &mut state, &cards), Act(Np(1)));
    cards.id += 1;
    cards.picks = 1;
    cards.nps.remove(0);
    cards.card_owners[3] = None;
    assert_eq!(next(&q, &mut state, &cards), Act(Np(2)));
    cards.id += 1;
    cards.picks = 2;
    cards.nps.clear();
    assert_eq!(next(&q, &mut state, &cards), Act(Card(4)));
}

#[test]
fn fga_avoid_chain_keeps_a_required_brave_chain() {
    let q = quest(
        "card_order: fga\nbrave_chain: always\ncard_priority: [Buster, Arts, Quick]",
        "[{wave: 1, actions: [], chain_priority: [Avoid]}]",
    );
    let mut cards = hand(2, &[]);
    cards.cards = [Buster, Buster, Arts, Arts, Quick].map(Some);
    cards.card_owners = [1, 1, 1, 2, 3].map(Some);
    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
    select(&q, &mut state, cards, [Card(1), Card(2), Card(3)]);
}

#[test]
fn fga_avoid_chain_preflight_requests_owner_templates_for_effective_turns() {
    let temp = tempfile::tempdir().unwrap();
    let catalog = fgo::catalog::Catalog {
        templates: temp.path().into(),
        ..Default::default()
    };
    for (options, turn, expects_portraits) in [
        ("card_order: native", "chain_priority: [Avoid]", false),
        ("card_order: fga", "chain_priority: [Avoid]", true),
        ("card_order: fga", "chain_priority: [Mighty]", false),
        (
            "card_order: fga\nwave_cards: {1: {chain_priority: [Avoid]}}",
            "chain_priority: []",
            false,
        ),
        (
            "card_order: fga\nwave_cards: {1: {chain_priority: [Avoid]}}",
            "chain_priority: [], if_enemies_remain: {max_turns: 1}",
            true,
        ),
    ] {
        let q = quest(options, &format!("[{{wave: 1, actions: [], {turn}}}]"));
        let message = format!("{:#}", catalog.preflight(&q).unwrap_err());
        assert_eq!(
            message.contains("card-owner-1-name.png"),
            expects_portraits,
            "{message}"
        );
    }
}

#[test]
fn fga_avoid_orders_the_top_three_owners_once() {
    for (owners, slots) in [
        ([1, 1, 2, 3, 3], [1, 3, 2]),
        ([1, 2, 2, 3, 3], [2, 1, 3]),
        ([1, 2, 1, 3, 3], [1, 2, 3]),
        ([1, 2, 3, 2, 1], [1, 3, 2]),
        ([1, 1, 1, 3, 2], [1, 4, 2]),
        ([1, 1, 1, 1, 1], [1, 2, 3]),
    ] {
        let q = quest(
            "card_order: fga\nbrave_chain: avoid\nrearrange_cards: true",
            "[{wave: 1, actions: []}]",
        );
        let mut state = Battle::default();
        let mut cards = hand(2, &[]);
        cards.cards = [Some(Arts); 5];
        cards.card_owners = owners.map(Some);
        assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
        select(&q, &mut state, cards, slots.map(Card));
    }
}

#[test]
fn explicit_fga_chain_mode_can_be_enabled_with_every_chain_disabled() {
    let q = quest(
        "card_order: fga\nwave_cards: {1: {fga_chain_priority_enabled: true, chain_priority: [], brave_chain: always}}",
        "[{wave: 1, actions: []}]",
    );
    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
    select(&q, &mut state, hand(2, &[]), [Card(1), Card(3), Card(4)]);
}

#[test]
fn fga_compiled_card_policy_selects_differently_by_wave() {
    // Same output as FgaYamlCompilerTest.cardPolicyRoundTrip. The offline
    // harness can instead pass the actual generated document.
    let text = std::env::var_os("FGA_TEST_CARD_YAML")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap()
        .unwrap_or_else(|| {
            r#"version: 1
quest: q
party: p
mirrored: true
runs: unlimited
support: {}
card_order: fga
wave_cards:
  1:
    card_priority: [Arts, Quick, Buster]
    rearrange_cards: false
    brave_chain: always
    chain_priority: []
    servant_priority: [2, 1, 3]
  2:
    card_priority: [Quick, Buster, Arts]
    rearrange_cards: true
    brave_chain: avoid
    chain_priority: [Mighty, Avoid]
    servant_priority: []
shuffle: {when: no_np_matching, wave: 2}
turns:
- wave: 1
  cards_before_np: 1
  actions: [{np: 1}]
- wave: 2
  actions: [{np: 2}]
"#
            .to_owned()
        });
    let q = parse(&text).unwrap();
    let mut state = Battle::default();
    assert_eq!(next(&q, &mut state, &hud(1, 1)), Act(Attack));
    let mut first = hand(2, &[1]);
    first.card_owner_roster_verified = true;
    select(&q, &mut state, first, [Card(1), Np(1), Card(3)]);

    let mut second = hud(6, 2);
    second.wave = Some(2);
    assert_eq!(next(&q, &mut state, &second), Act(Attack));
    let mut cards = hand(7, &[2]);
    cards.np_colors[1] = Some(Arts);
    select(&q, &mut state, cards, [Np(2), Card(4), Card(5)]);
}
