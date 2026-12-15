use fgo::{battle::*, config::*, mirror::*, vision::Observation, *};

const ORDER: &str = "[WQ, WB, WA, A, B, Q, RB, RA, RQ]";

fn quest(policy: &str, turns: &str) -> Result<Quest, anyhow::Error> {
    parse(&format!(
        "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {{}}\n{policy}\nturns: {turns}"
    ))
}

fn hud(id: u64, wave: u8, turn: u32) -> Observation {
    Observation {
        id,
        wave: Some(wave),
        turn: Some(turn),
        screen: "battle".into(),
        master_open: Some(false),
        ..Default::default()
    }
}

fn hand(id: u64) -> Observation {
    use Affinity::*;
    use Color::*;
    Observation {
        id,
        geometry: Geometry {
            window: 1,
            pixels: [1920, 1080],
            points_size: [960, 540],
            rect: [0, 0, 1920, 1080],
            ..Default::default()
        },
        screen: "cards".into(),
        cards: [
            Some(Arts),
            Some(Buster),
            Some(Quick),
            Some(Arts),
            Some(Quick),
        ],
        card_affinities: [
            Some(Normal),
            Some(Weak),
            Some(Weak),
            Some(Resist),
            Some(Weak),
        ],
        card_owners: [Some(3), Some(2), Some(1), Some(3), Some(1)],
        ..Default::default()
    }
}

#[test]
fn accepts_each_affinity_and_color_once() {
    let turn = "[{wave: 1, actions: []}]";
    for valid in [ORDER, "[Arts, Buster, Quick]"] {
        assert!(quest(&format!("card_priority: {valid}"), turn).is_ok());
    }
    for bad in [
        "[WB, WA, WQ]",
        "[WQ, WB, WA, A, B, Q, RB, RA, RA]",
        "[WQ, WB, WA, A, B, Q, RB, RA, Unknown]",
        "[WQ, WB, WA, Arts, B, Q, RB, RA, RQ]",
    ] {
        assert!(
            quest(&format!("card_priority: {bad}"), turn).is_err(),
            "{bad}"
        );
        assert!(
            quest("", &format!("[{{wave: 1, actions: [], if_enemies_remain: {{max_turns: 1, card_priority: {bad}}}}}]")).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn same_hand_uses_color_or_affinity_and_respects_owner_and_chain() {
    let turn = "[{wave: 1, actions: []}]";
    for (policy, turns, expected) in [
        ("".to_owned(), turn, [1, 4, 2]),
        (format!("card_priority: {ORDER}"), turn, [3, 5, 2]),
        (
            format!("card_owner_priority: [3, 1, 2]\ncard_priority: {ORDER}"),
            turn,
            [1, 4, 3],
        ),
        (
            format!("card_priority: {ORDER}"),
            "[{wave: 1, actions: [], chain_priority: [Mighty]}]",
            [3, 2, 1],
        ),
    ] {
        let q = quest(&policy, turns).unwrap();
        let mut s = Battle::default();
        assert_eq!(
            next(&q, &mut s, &hud(1, 1, 1)),
            Decision::Act(Intent::Attack)
        );
        let mut o = hand(2);
        for n in expected {
            assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Card(n)));
            o.id += 1;
            o.picks += 1;
        }
    }
}

#[test]
fn wave_turn_and_follow_up_accept_the_same_priority_formats() {
    let q = quest(
        &format!("wave_cards: {{1: {{card_priority: {ORDER}}}}}"),
        "[{wave: 1, actions: []}, {wave: 1, actions: [], card_priority: [Buster, Arts, Quick], if_enemies_remain: {max_turns: 1, card_priority: [RA, RQ, RB, Q, A, B, WA, WB, WQ]}}]",
    ).unwrap();
    let mut s = Battle::default();
    for (turn, order) in [(1, [3, 5, 2]), (2, [2, 1, 4]), (3, [4, 1, 2])] {
        let id = u64::from(turn) * 10;
        assert_eq!(
            next(&q, &mut s, &hud(id, 1, turn)),
            Decision::Act(Intent::Attack)
        );
        let mut o = hand(id + 1);
        for n in order {
            assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Card(n)));
            o.id += 1;
            o.picks += 1;
        }
    }
}

#[test]
fn absent_or_changed_affinity_refuses_card_input_and_planned_np() {
    let q = quest(
        &format!("card_priority: {ORDER}"),
        "[{wave: 1, actions: [{np: 1}]}]",
    )
    .unwrap();
    let mut o = hand(2);
    o.nps = vec![1];
    let mut s = Battle::default();
    assert_eq!(
        next(&q, &mut s, &hud(1, 1, 1)),
        Decision::Act(Intent::Attack)
    );
    let mut incomplete = o.clone();
    incomplete.card_affinities[4] = None;
    assert!(matches!(next(&q, &mut s, &incomplete), Decision::Stop(_)));

    let mut s = Battle::default();
    assert_eq!(
        next(&q, &mut s, &hud(1, 1, 1)),
        Decision::Act(Intent::Attack)
    );
    assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Np(1)));
    let mut verify = o.clone();
    verify.id += 1;
    let checked = guard(&o, &verify, Intent::Np(1)).unwrap();
    verify.id += 1;
    assert!(checked.verify_latest(&verify).is_ok());
    verify.card_affinities[4] = Some(Affinity::Normal);
    assert!(guard(&o, &verify, Intent::Np(1)).is_err());
    assert!(checked.verify_latest(&verify).is_err());
    verify.picks = 1;
    assert!(matches!(next(&q, &mut s, &verify), Decision::Stop(_)));
}

#[test]
fn fga_priority_import_uses_default_or_repeats_last_wave() {
    use CardScore::*;
    let turns = "[{wave: 1, actions: []}, {wave: 2, actions: []}, {wave: 3, actions: []}]";
    let q = quest("fga_card_priority: ''", turns).unwrap();
    assert_eq!(
        q.card_priority,
        Priority::Affinities([WB, WA, WQ, B, A, Q, RB, RA, RQ])
    );
    let mut state = Battle::default();
    assert_eq!(
        next(&q, &mut state, &hud(1, 1, 1)),
        Decision::Act(Intent::Attack)
    );
    assert_eq!(
        next(&q, &mut state, &hand(2)),
        Decision::Act(Intent::Card(2))
    );
    let q=quest("wave_cards: {1: {rearrange_cards: true}}\nfga_card_priority: |\n  wq, wb, wa, xa, xb, xq, rb, ra, rq\n  A,B,Q,WB,WA,WQ,RB,RA,RQ",turns).unwrap();
    assert_eq!(q.wave_cards[&1].rearrange_cards, Some(true));
    assert_eq!(
        q.wave_cards[&1].card_priority,
        Some(Priority::Affinities([WQ, WB, WA, A, B, Q, RB, RA, RQ]))
    );
    assert_eq!(
        q.card_priority,
        Priority::Affinities([A, B, Q, WB, WA, WQ, RB, RA, RQ])
    );
    assert!(!q.wave_cards.contains_key(&3));
}

#[test]
fn fga_priority_import_rejects_bad_tokens_conflicts_and_unused_waves() {
    for policy in [
        "fga_card_priority: WB,WA,WQ,A,Q,B,RB,RA,RA",
        "fga_card_priority: WB,WA,WQ,A,Q,B,RB,RA,YQ",
        "fga_card_priority: A,B,Q",
        "fga_card_priority: |\n  WB,WA,WQ,A,Q,B,RB,RA,RQ\n  WB,WA,WQ,A,Q,B,RB,RA,RQ",
        "fga_card_priority: ''\ncard_priority: [Buster, Arts, Quick]",
        "fga_card_priority: ''\nwave_cards: {1: {card_priority: [Buster, Arts, Quick]}}",
    ] {
        assert!(
            quest(policy, "[{wave: 1, actions: []}]").is_err(),
            "{policy}"
        );
    }
}
