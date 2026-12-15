use fgo::{battle::*, config::*, vision::Observation, *};
fn q() -> Quest {
    let mut q = parse(include_str!("../examples/quest.yaml")).unwrap();
    q.turns[0].actions.clear();
    q.turns[1]
        .actions
        .retain(|a| matches!(a, Action::Np { .. }));
    q
}
fn frame(id: u64, wave: u8, turn: u32) -> Observation {
    Observation {
        id,
        wave: Some(wave),
        turn: Some(turn),
        screen: "battle".into(),
        ..Default::default()
    }
}
fn play(s: &mut Battle, q: &Quest, wave: u8, turn: u32) {
    let mut obs = frame(turn as u64 * 10, wave, turn);
    assert_eq!(next(q, s, &obs), Decision::Act(Intent::Attack));
    assert_eq!(next(q, s, &obs), Decision::Wait);
    obs.screen = "cards".into();
    obs.cards = [Some(Color::Arts); 5];
    for i in 0..3 {
        obs.id += 1;
        obs.picks = i;
        assert_eq!(next(q, s, &obs), Decision::Act(Intent::Card(i + 1)));
        assert_eq!(next(q, s, &obs), Decision::Wait);
    }
}
#[test]
fn stable_frame() {
    let mut s = Battle::default();
    play(&mut s, &q(), 1, 1);
    assert_eq!(next(&q(), &mut s, &frame(15, 1, 1)), Decision::Wait);
}
#[test]
fn wave_rules() {
    let q = q();
    let mut s = Battle::default();
    play(&mut s, &q, 1, 1);
    play(&mut s, &q, 1, 2);
    assert!(matches!(
        next(&q, &mut s, &frame(30, 1, 3)),
        Decision::Stop(_)
    ));
    let mut s = Battle::default();
    play(&mut s, &q, 1, 1);
    assert_eq!(
        next(&q, &mut s, &frame(20, 2, 2)),
        Decision::Act(Intent::Attack)
    );
    let mut cards = frame(21, 2, 2);
    cards.screen = "cards".into();
    assert!(matches!(next(&q, &mut s, &cards), Decision::Stop(_)));
}
#[test]
fn no_follow_up() {
    let mut q = q();
    q.turns[0].if_enemies_remain = None;
    let mut s = Battle::default();
    play(&mut s, &q, 1, 1);
    assert!(matches!(
        next(&q, &mut s, &frame(20, 1, 2)),
        Decision::Stop(_)
    ));
}
#[test]
fn wave_without_a_plan_stops_before_attack() {
    let mut quest = q();
    quest.turns.truncate(1);
    let mut s = Battle::default();
    play(&mut s, &quest, 1, 1);
    assert_eq!(
        next(&quest, &mut s, &frame(20, 2, 2)),
        Decision::Stop("Waveの戦闘手順なし")
    );
}
#[test]
fn skills_require_ack() {
    let q = parse(include_str!("../examples/quest.yaml")).unwrap();
    let mut s = Battle::default();
    let mut o = frame(1, 1, 1);
    o.ready = vec![4, 5];
    assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Skill(2, 1)));
    o.id += 1;
    assert_eq!(next(&q, &mut s, &o), Decision::Wait);
    o.id += 1;
    o.spent = vec![4];
    o.ready = vec![5];
    assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Skill(2, 2)));
    o.id += 1;
    o.screen = "target".into();
    assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Target(1)));
    o.id += 1;
    o.screen = "win".into();
    assert_eq!(next(&q, &mut s, &o), Decision::Done);
}

#[test]
fn mirrored_follow_up_obeys_yaml_and_does_not_repeat_skills_or_np() {
    let mut quest = q();
    quest.mirrored = true;
    let mut s = Battle::default();
    play(&mut s, &quest, 1, 1);
    let mut o = frame(20, 1, 2);
    o.master_open = Some(false);
    assert_eq!(next(&quest, &mut s, &o), Decision::Act(Intent::Attack));
    o.screen = "cards".into();
    o.nps = vec![1, 2, 3];
    o.cards = [
        Some(Color::Arts),
        Some(Color::Buster),
        Some(Color::Quick),
        Some(Color::Buster),
        None,
    ];
    for (i, slot) in [2, 4, 1].into_iter().enumerate() {
        o.id += 1;
        o.picks = i as u8;
        assert_eq!(next(&quest, &mut s, &o), Decision::Act(Intent::Card(slot)));
    }
    assert_eq!(
        next(&quest, &mut s, &frame(30, 1, 3)),
        Decision::Stop("追撃上限")
    );
}

fn mirrored_np_screen() -> (Quest, Battle, Observation) {
    let mut quest = q();
    quest.mirrored = true;
    quest.turns[0].actions = vec![Action::Np { np: 3 }, Action::Np { np: 1 }];
    let mut s = Battle::default();
    let mut o = frame(1, 1, 1);
    o.master_open = Some(false);
    o.capture_origins = Some(vision::CaptureOrigins {
        skills: 43,
        master: 117,
        cards: 86,
    });
    assert_eq!(next(&quest, &mut s, &o), Decision::Act(Intent::Attack));
    o.screen = "cards".into();
    o.id += 1;
    (quest, s, o)
}

#[test]
fn np_recheck_requires_one_complete_frame_and_never_replays_a_pick() {
    let (q, mut s, mut o) = mirrored_np_screen();
    for slot in [1, 3, 1, 3] {
        o.nps = vec![slot];
        assert_eq!(next(&q, &mut s, &o), Decision::Wait);
        o.id += 1;
    }
    o.nps = vec![1, 3];
    assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Np(3)));
    o.id += 1;
    o.picks = 1;
    o.nps.clear();
    assert_eq!(next(&q, &mut s, &o), Decision::Wait);
    o.id += 1;
    o.nps = vec![1];
    assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Np(1)));
}

#[test]
fn np_recheck_stops_on_missing_np_or_changed_context() {
    for mode in 0..4 {
        let (q, mut s, mut o) = mirrored_np_screen();
        for _ in 0..4 {
            assert_eq!(next(&q, &mut s, &o), Decision::Wait);
            o.id += 1;
        }
        if mode != 0 {
            o.nps = vec![1, 3];
        }
        match mode {
            1 => o.geometry.window += 1,
            2 => o.picks = 1,
            3 => o.screen = "battle".into(),
            _ => {}
        }
        assert!(matches!(next(&q, &mut s, &o), Decision::Stop(_)));
    }
}

#[test]
fn follows_wave_chain_order_without_replaying_the_opening_turn() {
    let quest = parse(include_str!("../examples/multiwave.yaml")).unwrap();
    let mut state = Battle::default();
    for (turn, expected) in [(1, [1, 2, 3]), (2, [4, 1, 5]), (3, [5, 1, 2])] {
        let mut obs = frame(turn * 10, turn as u8, turn as u32);
        assert_eq!(
            next(&quest, &mut state, &obs),
            Decision::Act(Intent::Attack)
        );
        obs.screen = "cards".into();
        use Color::*;
        obs.cards = [Arts, Arts, Arts, Buster, Quick].map(Some);
        for (index, card) in expected.into_iter().enumerate() {
            obs.id += 1;
            obs.picks = index as u8;
            assert_eq!(
                next(&quest, &mut state, &obs),
                Decision::Act(Intent::Card(card))
            );
        }
    }
}

#[test]
fn chain_never_selects_an_unknown_card_or_substitutes_after_a_change() {
    let quest = parse(include_str!("../examples/multiwave.yaml")).unwrap();
    let mut state = Battle::default();
    let mut obs = frame(1, 1, 1);
    assert_eq!(
        next(&quest, &mut state, &obs),
        Decision::Act(Intent::Attack)
    );
    obs.screen = "cards".into();
    obs.id += 1;
    use Color::*;
    obs.cards = [None, Some(Arts), Some(Quick), None, Some(Buster)];
    assert_eq!(
        next(&quest, &mut state, &obs),
        Decision::Act(Intent::Card(2))
    );
    obs.picks = 1;
    obs.id += 1;
    obs.cards[4] = None;
    assert!(matches!(next(&quest, &mut state, &obs), Decision::Stop(_)));
}

#[test]
fn wave_card_rules_apply_to_planned_turns_and_follow_up() {
    use Color::*;
    let quest = parse(
        r#"
version: 1
quest: q
party: p
runs: 1
support: {}
wave_cards:
  1: {card_priority: [Buster, Arts, Quick], chain_priority: [Arts]}
  2: {card_priority: [Quick, Buster, Arts], chain_priority: [Mighty]}
turns:
  - {wave: 1, actions: []}
  - wave: 1
    actions: []
    chain_priority: []
    if_enemies_remain: {max_turns: 1, card_priority: [Quick, Arts, Buster]}
  - wave: 2
    actions: []
    if_enemies_remain: {max_turns: 1, chain_priority: [Avoid]}
"#,
    )
    .unwrap();
    let mut state = Battle::default();
    for (turn, wave, expected) in [
        (1, 1, [1, 2, 5]),
        (2, 1, [3, 1, 2]),
        (3, 1, [1, 2, 5]),
        (4, 2, [4, 3, 1]),
        (5, 2, [4, 1, 2]),
    ] {
        let mut obs = frame(u64::from(turn) * 10, wave, turn);
        assert_eq!(
            next(&quest, &mut state, &obs),
            Decision::Act(Intent::Attack)
        );
        obs.screen = "cards".into();
        obs.cards = [Arts, Arts, Buster, Quick, Arts].map(Some);
        for (index, card) in expected.into_iter().enumerate() {
            obs.id += 1;
            obs.picks = index as u8;
            assert_eq!(
                next(&quest, &mut state, &obs),
                Decision::Act(Intent::Card(card))
            );
        }
    }
}

#[test]
fn later_wave_uses_targeted_skills_then_cards_and_nps_in_yaml_order() {
    use Decision::*;
    use Intent::*;
    use serde_json::json;
    let quest = parse(
        r#"
version: 1
quest: q
party: p
runs: 1
support: {}
wave_cards:
  2: {card_priority: [Quick, Arts, Buster]}
turns:
  - {wave: 1, actions: []}
  - wave: 2
    cards_before_np: 1
    actions:
      - {enemy_target: 2}
      - {skill: {servant: 2, slot: 3, target: 1}}
      - {master_skill: {slot: 2, target: 3}}
      - {np: 3}
      - {np: 1}
"#,
    )
    .unwrap();
    let mut state = Battle::default();
    play(&mut state, &quest, 1, 1);
    let steps = [
        (json!({"enemy_target": 3}), Act(EnemyTarget(2))),
        (json!({"ready": [6]}), Act(Skill(2, 3))),
        (json!({"screen": "target"}), Act(Target(1))),
        (json!({"ready": [6], "spent": [6]}), Wait),
        (json!({"spent": [6]}), Act(MasterMenu(true))),
        (
            json!({"master_open": true, "master_ready": [2]}),
            Act(MasterSkill(2)),
        ),
        (json!({"screen": "target"}), Act(Target(3))),
        (
            json!({"master_open": true, "master_spent": [2]}),
            Act(MasterMenu(false)),
        ),
        (json!({}), Act(Attack)),
        (
            json!({"screen": "cards", "nps": [1, 3], "cards": ["Arts", "Quick", null, null, null]}),
            Act(Card(2)),
        ),
        (
            json!({"screen": "cards", "nps": [1, 3], "picks": 1}),
            Act(Np(3)),
        ),
        (
            json!({"screen": "cards", "nps": [1], "picks": 2}),
            Act(Np(1)),
        ),
        (json!({"screen": "win"}), Done),
    ];
    for (i, (fields, expected)) in steps.into_iter().enumerate() {
        let mut data = json!({"screen":"battle","id":20 + i,"turn":2,"wave":2,"master_open":false,"enemies":[2,3],"enemy_target":2});
        data.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        let obs = serde_json::from_value(data).unwrap();
        assert_eq!(
            next(&quest, &mut state, &obs),
            expected,
            "observation {obs:?}"
        );
    }
}

#[test]
fn missing_np_or_insufficient_cards_prevents_selection_before_np() {
    let quest = parse(
        r#"
version: 1
quest: q
party: p
runs: 1
support: {}
turns:
  - {wave: 1, cards_before_np: 1, actions: [{np: 2}]}
"#,
    )
    .unwrap();
    for (nps, hand) in [
        (vec![], [Some(Color::Arts); 5]),
        (vec![2], [Some(Color::Arts), None, None, None, None]),
    ] {
        let mut state = Battle::default();
        let mut obs = frame(1, 1, 1);
        assert_eq!(
            next(&quest, &mut state, &obs),
            Decision::Act(Intent::Attack)
        );
        obs.id += 1;
        obs.screen = "cards".into();
        obs.nps = nps;
        obs.cards = hand;
        assert!(matches!(next(&quest, &mut state, &obs), Decision::Stop(_)));
    }
}

#[test]
fn owner_priority_uses_active_slots_and_rechecks_the_remaining_card() {
    let mut quest = q();
    quest.mirrored = true;
    quest.card_owner_priority = vec![3, 1];
    let mut battle = Battle::default();
    let mut o = frame(1, 1, 1);
    assert_eq!(next(&quest, &mut battle, &o), Decision::Act(Intent::Attack));
    o.screen = "cards".into();
    o.cards = [
        Some(Color::Buster),
        Some(Color::Quick),
        Some(Color::Arts),
        Some(Color::Buster),
        Some(Color::Buster),
    ];
    o.card_owners = [None, Some(3), Some(1), Some(3), Some(2)];
    o.id += 1;
    assert_eq!(
        next(&quest, &mut battle, &o),
        Decision::Act(Intent::Card(4))
    );
    o.id += 1;
    o.picks = 1;
    assert_eq!(
        next(&quest, &mut battle, &o),
        Decision::Act(Intent::Card(2))
    );
    o.id += 1;
    o.picks = 2;
    o.card_owners[2] = None;
    assert_eq!(
        next(&quest, &mut battle, &o),
        Decision::Stop("カード選択中に手札が変化")
    );
}

#[test]
fn an_unidentified_owner_stops_before_a_planned_np_pick() {
    let (mut quest, mut battle, mut o) = mirrored_np_screen();
    quest.card_owner_priority = vec![2];
    o.nps = vec![1, 3];
    o.cards = [Some(Color::Arts); 5];
    o.card_owners = [Some(1), Some(3), Some(1), Some(3), None];
    assert_eq!(
        next(&quest, &mut battle, &o),
        Decision::Stop("指定した前衛の通常カードを必要枚数確認できません")
    );
}

fn chain_quest(turn: &str) -> Quest {
    parse(&format!(
        "version: 1\nquest: q\nparty: p\nruns: 1\nsupport: {{}}\nturns: [{turn}]"
    ))
    .unwrap()
}

#[test]
fn brave_uses_verified_owners_and_preserves_the_plan() {
    use Color::*;
    use Intent::*;
    let quest = chain_quest("{wave: 1, chain_priority: [Arts, Brave], actions: []}");
    for (owners, picks) in [
        ([Some(3), Some(1), Some(3), Some(3), None], [3, 1, 4]),
        ([Some(3), Some(1), None, Some(3), None], [2, 3, 1]),
    ] {
        let mut battle = Battle::default();
        let mut o = frame(1, 1, 1);
        assert_eq!(next(&quest, &mut battle, &o), Decision::Act(Attack));
        o.screen = "cards".into();
        o.cards = [Buster, Arts, Arts, Quick, Buster].map(Some);
        o.card_owners = owners;
        for (count, pick) in picks.into_iter().enumerate() {
            o.id += 1;
            o.picks = count as u8;
            assert_eq!(next(&quest, &mut battle, &o), Decision::Act(Card(pick)));
        }
    }

    let mut battle = Battle::default();
    let mut o = frame(1, 1, 1);
    assert_eq!(next(&quest, &mut battle, &o), Decision::Act(Attack));
    o.screen = "cards".into();
    o.cards = [Buster, Arts, Arts, Quick, Buster].map(Some);
    o.card_owners = [Some(3), Some(1), Some(3), Some(3), None];
    o.id += 1;
    assert_eq!(next(&quest, &mut battle, &o), Decision::Act(Card(3)));
    o.id += 1;
    o.picks = 1;
    o.card_owners[3] = None;
    assert_eq!(
        next(&quest, &mut battle, &o),
        Decision::Stop("カード選択中に手札が変化")
    );
}

#[test]
fn brave_counts_only_the_owner_of_the_scheduled_np() {
    use Color::*;
    use Intent::*;
    for (np, picks) in [
        (3, [Card(3), Np(3), Card(1)]),
        (2, [Card(2), Np(2), Card(3)]),
    ] {
        let quest = chain_quest(&format!(
            "{{wave: 1, chain_priority: [Brave], cards_before_np: 1, actions: [{{np: {np}}}]}}"
        ));
        let mut battle = Battle::default();
        let mut o = frame(1, 1, 1);
        assert_eq!(next(&quest, &mut battle, &o), Decision::Act(Attack));
        o.screen = "cards".into();
        o.cards = [Buster, Arts, Arts, Quick, Buster].map(Some);
        o.card_owners = [Some(3), Some(1), Some(3), Some(3), None];
        o.nps = vec![2, 3];
        for (count, pick) in picks.into_iter().enumerate() {
            o.id += 1;
            o.picks = count as u8;
            assert_eq!(next(&quest, &mut battle, &o), Decision::Act(pick));
        }
    }
}

#[test]
fn mighty_uses_confirmed_np_color_and_rechecks_it_before_the_np_pick() {
    use Color::*;
    use Intent::*;
    let quest =
        chain_quest("{wave: 1, chain_priority: [Mighty], cards_before_np: 1, actions: [{np: 3}]}");
    for (np_color, changes, expected) in [
        (Some(Buster), false, Decision::Act(Card(3))),
        (None, false, Decision::Act(Card(2))),
        (
            Some(Buster),
            true,
            Decision::Stop("カード選択中に宝具の色が変化"),
        ),
    ] {
        let mut battle = Battle::default();
        let mut o = frame(1, 1, 1);
        assert_eq!(next(&quest, &mut battle, &o), Decision::Act(Attack));
        o.screen = "cards".into();
        o.cards = [Arts, Arts, Quick, Buster, Buster].map(Some);
        o.nps = vec![3];
        o.np_colors[2] = np_color;
        o.id += 1;
        assert_eq!(next(&quest, &mut battle, &o), Decision::Act(Card(1)));
        o.id += 1;
        o.picks = 1;
        if changes {
            o.np_colors[2] = None;
            assert_eq!(next(&quest, &mut battle, &o), expected);
            continue;
        }
        assert_eq!(next(&quest, &mut battle, &o), Decision::Act(Np(3)));
        o.id += 1;
        o.picks = 2;
        o.nps.clear();
        o.np_colors[2] = None;
        assert_eq!(next(&quest, &mut battle, &o), expected);
    }
}

#[test]
fn chain_preferences_fill_the_one_free_card_without_reordering_two_nps() {
    use Color::*;
    use Intent::*;
    for (chain, np_colors, expected) in [
        ("Buster", [Some(Buster), None, Some(Buster)], 3),
        ("Mighty", [Some(Arts), None, Some(Quick)], 3),
        ("Avoid", [Some(Buster), None, Some(Quick)], 3),
        ("Brave", [None; 3], 1),
    ] {
        let quest = chain_quest(&format!(
            "{{wave: 1, chain_priority: [{chain}], actions: [{{np: 3}}, {{np: 1}}]}}"
        ));
        let mut battle = Battle::default();
        let mut o = frame(1, 1, 1);
        assert_eq!(next(&quest, &mut battle, &o), Decision::Act(Attack));
        o.screen = "cards".into();
        o.cards = [Arts, Arts, Buster, Quick, Quick].map(Some);
        o.card_owners = [Some(3); 5];
        o.nps = vec![1, 3];
        o.np_colors = np_colors;
        for (count, pick) in [Np(3), Np(1), Card(expected)].into_iter().enumerate() {
            o.id += 1;
            o.picks = count as u8;
            assert_eq!(next(&quest, &mut battle, &o), Decision::Act(pick));
        }
    }
}

#[test]
fn native_card_sequence_requires_the_expected_widget_at_each_ordinal() {
    use fgo::vision::CardWidget::{Face, Np};

    let quest = parse(
        "version: 1
quest: q
party: p
support: {}
runs: 1
mirrored: true
turns: [{wave: 1, cards_before_np: 1, actions: [{np: 3}, {np: 1}]}]",
    )
    .unwrap();
    let hud: Observation = serde_json::from_str(
        r#"{"id":1,"screen":"battle","wave":1,"turn":1,"master_open":false,
        "capture_origins":{"skills":43,"master":117,"cards":86},
        "geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#,
    )
    .unwrap();
    let fresh_hand = || {
        let mut battle = Battle::default();
        assert_eq!(
            next(&quest, &mut battle, &hud),
            Decision::Act(Intent::Attack)
        );
        let mut hand = hud.clone();
        hand.id = 2;
        hand.screen = "cards".into();
        hand.nps = vec![1, 3];
        hand.cards[1] = Some(fgo::config::Color::Buster);
        hand.selected_widgets = Some([None, None]);
        assert_eq!(
            next(&quest, &mut battle, &hand),
            Decision::Act(Intent::Card(2))
        );
        hand.id += 1;
        hand.picks = 1;
        (battle, hand)
    };

    let (mut battle, mut hand) = fresh_hand();
    assert_eq!(next(&quest, &mut battle, &hand), Decision::Wait);
    for _ in 0..8 {
        assert_eq!(next(&quest, &mut battle, &hand), Decision::Wait);
    }
    hand.id += 1;
    hand.selected_widgets = Some([Some(Face(2)), None]);
    assert_eq!(
        next(&quest, &mut battle, &hand),
        Decision::Act(Intent::Np(3))
    );
    hand.id += 1;
    hand.picks = 2;
    hand.selected_widgets = Some([Some(Face(2)), Some(Np(3))]);
    assert_eq!(
        next(&quest, &mut battle, &hand),
        Decision::Act(Intent::Np(1))
    );
    hand.id += 1;
    assert_eq!(next(&quest, &mut battle, &hand), Decision::Wait);

    for bad in [Some([Some(Np(2)), None]), Some([Some(Face(3)), None]), None] {
        let (mut battle, mut hand) = fresh_hand();
        hand.selected_widgets = bad;
        assert!(matches!(
            next(&quest, &mut battle, &hand),
            Decision::Stop(_)
        ));
    }
    let (mut battle, mut hand) = fresh_hand();
    hand.selected_widgets = Some([Some(Face(2)), None]);
    hand.capture_origins.as_mut().unwrap().cards += 1;
    assert!(matches!(
        next(&quest, &mut battle, &hand),
        Decision::Stop(_)
    ));

    let (mut battle, mut hand) = fresh_hand();
    hand.selected_widgets = Some([Some(Face(2)), None]);
    assert_eq!(
        next(&quest, &mut battle, &hand),
        Decision::Act(Intent::Np(3))
    );
    hand.id += 1;
    hand.picks = 2;
    hand.selected_widgets = Some([Some(Np(3)), Some(Face(2))]);
    assert!(matches!(
        next(&quest, &mut battle, &hand),
        Decision::Stop(_)
    ));

    // A missing badge has the same deadline as an ambiguous badge. Each
    // complete selection starts a fresh budget for the next card.
    for count in [0, 1] {
        let (mut battle, mut hand) = fresh_hand();
        hand.picks = count;
        for _ in 0..4 {
            assert_eq!(next(&quest, &mut battle, &hand), Decision::Wait);
            hand.id += 1;
        }
        assert!(matches!(
            next(&quest, &mut battle, &hand),
            Decision::Stop(_)
        ));
    }

    let (mut battle, mut hand) = fresh_hand();
    for _ in 0..4 {
        assert_eq!(next(&quest, &mut battle, &hand), Decision::Wait);
        hand.id += 1;
    }
    hand.selected_widgets = Some([Some(Face(2)), None]);
    assert_eq!(
        next(&quest, &mut battle, &hand),
        Decision::Act(Intent::Np(3))
    );
    hand.id += 1;
    hand.selected_widgets = Some([None, Some(Np(3))]);
    hand.picks = 2;
    assert_eq!(next(&quest, &mut battle, &hand), Decision::Wait);
    hand.id += 1;
    hand.selected_widgets = Some([Some(Face(2)), Some(Np(1))]);
    assert!(matches!(
        next(&quest, &mut battle, &hand),
        Decision::Stop(_)
    ));

    let (mut battle, mut hand) = fresh_hand();
    hand.nps.clear();
    hand.selected_widgets = Some([Some(Face(2)), None]);
    assert_eq!(next(&quest, &mut battle, &hand), Decision::Wait);
    hand.id += 1;
    hand.picks = 0;
    hand.selected_widgets = Some([None, None]);
    assert_eq!(next(&quest, &mut battle, &hand), Decision::Wait);
    hand.id += 1;
    hand.picks = 1;
    hand.selected_widgets = Some([Some(Face(2)), None]);
    hand.nps = vec![1, 3];
    assert_eq!(
        next(&quest, &mut battle, &hand),
        Decision::Act(Intent::Np(3))
    );
}
