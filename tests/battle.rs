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

// #46: a battle whose Wave and turn digits stay below the template floor.
mod unread_stage {
    use fgo::{
        battle::*,
        config::*,
        mirror::Geometry,
        native_vision::StageCounter,
        vision::{CaptureOrigins, Observation},
        *,
    };

    /// The digit region of the counter. A wide static mark sits outside it.
    const FOCUS: [usize; 4] = [2, 4, 20, 22];

    /// A counter showing an eight-pixel "1", "2" or "3", plus the static mark.
    fn gray(digit: u8) -> Vec<u8> {
        let mut gray = vec![40u8; 85 * 30];
        let mut ink = |x: usize, y: usize| gray[y * 85 + x] = 250;
        let (x0, top, bottom) = (5, 8, 22);
        let bars = |rows: &[usize], ink: &mut dyn FnMut(usize, usize)| {
            for &y in rows {
                (x0..x0 + 8).for_each(|x| ink(x, y));
            }
        };
        match digit {
            1 => (top..bottom).for_each(|y| ink(x0 + 4, y)),
            2 => {
                bars(&[top, bottom - 1], &mut ink);
                (0..13).for_each(|k| ink(x0 + 7 - (k * 7 + 6) / 12, top + k));
            }
            _ => {
                bars(&[top, bottom - 1], &mut ink);
                (top..bottom).for_each(|y| ink(x0 + 7, y));
                (x0 + 3..x0 + 8).for_each(|x| ink(x, 15));
            }
        }
        for x in 40..70 {
            for y in 10..20 {
                ink(x, y);
            }
        }
        gray
    }

    fn counter(digit: u8) -> StageCounter {
        StageCounter::new(85, 30, &gray(digit), Some(FOCUS)).unwrap()
    }

    /// A fading counter: `a` and `b` mixed `percent` to `100 - percent`.
    fn fading(a: u8, b: u8, percent: u16) -> StageCounter {
        let mixed: Vec<u8> = gray(a)
            .iter()
            .zip(gray(b))
            .map(|(&x, y)| ((u16::from(x) * percent + u16::from(y) * (100 - percent)) / 100) as u8)
            .collect();
        StageCounter::new(85, 30, &mixed, Some(FOCUS)).unwrap()
    }

    fn unread(id: u64, digit: u8, ready: &[u8], spent: &[u8]) -> Observation {
        Observation {
            id,
            screen: "battle_unread".into(),
            geometry: Geometry {
                window: 1,
                points_size: [868, 440],
                pixels: [868, 440],
                rect: [98, 39, 697, 392],
                ..Default::default()
            },
            capture_origins: Some(CaptureOrigins {
                skills: 43,
                master: 117,
                cards: 86,
            }),
            stage: Some(counter(digit)),
            ready: ready.to_vec(),
            spent: spent.to_vec(),
            master_open: Some(false),
            ..Default::default()
        }
    }

    fn quest() -> Quest {
        parse(
            "version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 1\nturns:\n  - wave: 1\n    actions: [{skill: {servant: 1, slot: 1}}]\n  - wave: 1\n    actions: [{skill: {servant: 1, slot: 2}}]\n  - wave: 2\n    actions: [{skill: {servant: 2, slot: 1}}]\n  - wave: 3\n    actions: [{skill: {servant: 3, slot: 1}}]\n",
        )
        .unwrap()
    }

    /// Two identical frames start the turn, then the skill is acknowledged,
    /// Attack is sent and three cards are picked. Returns the next frame id.
    fn turn(s: &mut Battle, q: &Quest, id: u64, digit: u8, skill: Intent, key: u8) -> u64 {
        let frame = unread(id, digit, &[key], &[]);
        assert_eq!(next(q, s, &frame), Decision::Wait, "first of two frames");
        assert!(s.attributed(id).is_none());
        let second = unread(id + 1, digit, &[key], &[]);
        assert_eq!(next(q, s, &second), Decision::Act(skill));
        let spent = unread(id + 2, digit, &[], &[key]);
        assert_eq!(next(q, s, &spent), Decision::Act(Intent::Attack));
        let mut hand = Observation {
            id: id + 3,
            screen: "cards".into(),
            cards: [Some(Color::Arts); 5],
            ..spent
        };
        for i in 0..3 {
            hand.id += 1;
            hand.picks = i;
            assert_eq!(next(q, s, &hand), Decision::Act(Intent::Card(i + 1)));
        }
        hand.id + 1
    }

    #[test]
    fn only_a_recorded_departure_starts_an_unread_battle() {
        let q = quest();
        let mut s = Battle::default();
        let opening = |id| unread(id, 1, &[1], &[]);
        for id in [1, 2, 3] {
            assert_eq!(next(&q, &mut s, &opening(id)), Decision::Wait);
        }
        assert!(s.unread_reason().unwrap().contains("出撃の直後ではない"));
        // A frame captured before the departure was sent is stale.
        s.arm_opening(10, (0, 0));
        assert_eq!(next(&q, &mut s, &opening(10)), Decision::Wait);
        assert!(s.unread_reason().unwrap().contains("送信する前"));
        assert_eq!(next(&q, &mut s, &opening(11)), Decision::Wait);
        assert!(s.unread_reason().unwrap().contains("2回"));
        assert_eq!(
            next(&q, &mut s, &opening(12)),
            Decision::Act(Intent::Skill(1, 1))
        );
        assert_eq!(s.attributed(12), Some((1, 1)));
        assert!(!s.awaiting_opening());
        // A frame that differs from the candidate restarts the two-frame check.
        let mut s = Battle::default();
        s.arm_opening(0, (0, 0));
        assert_eq!(next(&q, &mut s, &opening(1)), Decision::Wait);
        let mut moved = opening(2);
        moved.geometry.origin = [10, 0];
        assert_eq!(next(&q, &mut s, &moved), Decision::Wait);
        assert_eq!(next(&q, &mut s, &opening(3)), Decision::Wait);
        assert_eq!(
            next(&q, &mut s, &opening(4)),
            Decision::Act(Intent::Skill(1, 1))
        );
    }

    #[test]
    fn an_opening_that_contradicts_a_fresh_battle_stops_without_input() {
        let q = quest();
        let changes: [fn(&mut Observation); 4] = [
            |o| o.spent = vec![2],
            |o| o.master_spent = vec![1],
            |o| o.wave = Some(2),
            |o| o.turn = Some(2),
        ];
        for change in changes {
            let mut s = Battle::default();
            s.arm_opening(0, (0, 0));
            let mut o = unread(1, 1, &[1], &[]);
            change(&mut o);
            let Decision::Stop(why) = next(&q, &mut s, &o) else {
                panic!("an opening conflict must stop")
            };
            assert!(why.starts_with("[BATTLE_OPENING_CONFLICT]"), "{why}");
        }
        // Read digits that agree with the opening are fine.
        let mut s = Battle::default();
        s.arm_opening(0, (0, 0));
        let mut o = unread(1, 1, &[1], &[]);
        o.wave = Some(1);
        assert_eq!(next(&q, &mut s, &o), Decision::Wait);
        o.id = 2;
        assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Skill(1, 1)));
    }

    #[test]
    fn unread_turns_follow_the_cards_and_the_wave_counter() {
        let q = quest();
        let mut s = Battle::default();
        s.arm_opening(0, (0, 0));
        let id = turn(&mut s, &q, 1, 1, Intent::Skill(1, 1), 1);
        // The same counter after three cards: the second turn of Wave 1.
        let start = id;
        let id = turn(&mut s, &q, id, 1, Intent::Skill(1, 2), 2);
        assert_eq!(s.attributed(start + 2), Some((1, 2)));
        // The counter changed: the first turn of Wave 2, then of Wave 3.
        let start = id;
        let id = turn(&mut s, &q, id, 2, Intent::Skill(2, 1), 4);
        assert_eq!(s.attributed(start + 2), Some((2, 3)));
        let start = id;
        let id = turn(&mut s, &q, id, 3, Intent::Skill(3, 1), 7);
        assert_eq!(s.attributed(start + 2), Some((3, 4)));
        let win = Observation {
            id,
            screen: "win".into(),
            ..Default::default()
        };
        assert_eq!(next(&q, &mut s, &win), Decision::Done);
    }

    #[test]
    fn a_transition_or_an_invisible_counter_sends_nothing() {
        let q = quest();
        let mut s = Battle::default();
        s.arm_opening(0, (0, 0));
        let id = turn(&mut s, &q, 1, 1, Intent::Skill(1, 1), 1);
        // Half way between two counters: no input, however long it lasts.
        let mut mixed = unread(id, 1, &[2], &[]);
        mixed.stage = Some(fading(1, 2, 55));
        for k in 0..3 {
            mixed.id = id + k;
            assert_eq!(next(&q, &mut s, &mixed), Decision::Wait);
            assert!(s.unread_reason().unwrap().contains("変化を確定できません"));
        }
        let mut dark = unread(id + 3, 1, &[2], &[]);
        dark.stage = Some(StageCounter::new(85, 30, &[40; 85 * 30], Some(FOCUS)).unwrap());
        assert_eq!(next(&q, &mut s, &dark), Decision::Wait);
        dark.id += 1;
        dark.stage = None;
        assert_eq!(next(&q, &mut s, &dark), Decision::Wait);
        assert!(s.unread_reason().unwrap().contains("見えません"));
        // Once the counter settles, the turn continues on the same Wave.
        turn(&mut s, &q, id + 5, 1, Intent::Skill(1, 2), 2);
    }

    #[test]
    fn read_digits_must_agree_with_the_tracked_stage() {
        let q = quest();
        let mut s = Battle::default();
        s.arm_opening(0, (0, 0));
        let id = turn(&mut s, &q, 1, 1, Intent::Skill(1, 1), 1);
        let mut o = unread(id, 1, &[2], &[]);
        o.turn = Some(3);
        let Decision::Stop(why) = next(&q, &mut s, &o) else {
            panic!("a contradicting digit must stop")
        };
        assert!(why.starts_with("[BATTLE_STAGE_CONFLICT]"), "{why}");
        // A digit that agrees corroborates the tracked stage.
        let mut s = Battle::default();
        s.arm_opening(0, (0, 0));
        let id = turn(&mut s, &q, 1, 1, Intent::Skill(1, 1), 1);
        let mut o = unread(id, 2, &[4], &[]);
        o.wave = Some(2);
        assert_eq!(next(&q, &mut s, &o), Decision::Wait);
        o.id += 1;
        assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Skill(2, 1)));
    }

    #[test]
    fn a_read_turn_sets_the_counter_for_later_unread_turns() {
        let q = quest();
        let mut s = Battle::default();
        // Turn 1 is read normally. Read digits need no departure record.
        let read = Observation {
            screen: "battle".into(),
            wave: Some(1),
            turn: Some(1),
            ..unread(1, 1, &[1], &[])
        };
        assert_eq!(next(&q, &mut s, &read), Decision::Act(Intent::Skill(1, 1)));
        let spent = Observation {
            id: 2,
            ready: vec![],
            spent: vec![1],
            ..read
        };
        assert_eq!(next(&q, &mut s, &spent), Decision::Act(Intent::Attack));
        let mut hand = Observation {
            id: 3,
            screen: "cards".into(),
            cards: [Some(Color::Arts); 5],
            ..spent
        };
        for i in 0..3 {
            hand.id += 1;
            hand.picks = i;
            assert_eq!(next(&q, &mut s, &hand), Decision::Act(Intent::Card(i + 1)));
        }
        turn(&mut s, &q, 10, 2, Intent::Skill(2, 1), 4);
    }

    /// The counter of `digit` without the region of the registered template.
    fn unplaced(digit: u8) -> StageCounter {
        StageCounter::new(85, 30, &gray(digit), None).unwrap()
    }

    #[test]
    fn a_counter_without_the_digit_region_never_starts_or_changes_a_stage() {
        let q = quest();
        // The opening needs the region where the Wave template fits.
        let mut s = Battle::default();
        s.arm_opening(0, (0, 0));
        for id in 1..=4 {
            let mut o = unread(id, 1, &[1], &[]);
            o.stage = Some(unplaced(1));
            assert_eq!(next(&q, &mut s, &o), Decision::Wait);
            assert!(s.unread_reason().unwrap().contains("手本の位置"));
        }
        // A read first turn whose counter has no region: the next unread
        // turn is not attributed, although the whole areas of 1 and 2 match.
        let mut s = Battle::default();
        let read = Observation {
            screen: "battle".into(),
            wave: Some(1),
            turn: Some(1),
            stage: Some(unplaced(1)),
            ..unread(1, 1, &[1], &[])
        };
        assert_eq!(next(&q, &mut s, &read), Decision::Act(Intent::Skill(1, 1)));
        let spent = Observation {
            id: 2,
            ready: vec![],
            spent: vec![1],
            ..read
        };
        assert_eq!(next(&q, &mut s, &spent), Decision::Act(Intent::Attack));
        let mut hand = Observation {
            id: 3,
            screen: "cards".into(),
            cards: [Some(Color::Arts); 5],
            ..spent
        };
        for i in 0..3 {
            hand.id += 1;
            hand.picks = i;
            assert_eq!(next(&q, &mut s, &hand), Decision::Act(Intent::Card(i + 1)));
        }
        for id in 10..14 {
            assert_eq!(
                next(&q, &mut s, &unread(id, 2, &[2, 4], &[])),
                Decision::Wait
            );
            assert!(s.unread_reason().unwrap().contains("手本の位置"));
        }
    }

    #[test]
    fn a_flat_counter_after_the_cards_sends_nothing() {
        let q = quest();
        let mut s = Battle::default();
        s.arm_opening(0, (0, 0));
        let id = turn(&mut s, &q, 1, 1, Intent::Skill(1, 1), 1);
        let mut flat = unread(id, 1, &[2], &[]);
        flat.stage = Some(StageCounter::new(85, 30, &[250; 85 * 30], Some(FOCUS)).unwrap());
        for k in 0..4 {
            flat.id = id + k;
            assert_eq!(next(&q, &mut s, &flat), Decision::Wait);
            assert!(s.unread_reason().unwrap().contains("変化を確定できません"));
        }
    }

    #[test]
    fn a_pause_or_a_reacquired_window_stops_an_unread_battle() {
        let q = quest();
        let paused: [fn(&mut Observation); 2] = [|o| o.pause_epoch = 1, |o| o.window_gap = 1];
        for change in paused {
            // Skill(1, 1) was sent on Wave 1, turn 1. During a pause the turn
            // was finished by hand. The same counter must not be turn 1 again.
            let mut s = Battle::default();
            s.arm_opening(0, (0, 0));
            assert_eq!(
                next(&q, &mut s, &unread(1, 1, &[1, 2], &[])),
                Decision::Wait
            );
            assert_eq!(
                next(&q, &mut s, &unread(2, 1, &[1, 2], &[])),
                Decision::Act(Intent::Skill(1, 1))
            );
            let mut later = unread(3, 1, &[2], &[1]);
            change(&mut later);
            let Decision::Stop(why) = next(&q, &mut s, &later) else {
                panic!("an unread frame after a pause must stop")
            };
            assert!(why.starts_with("[BATTLE_STAGE_UNREAD]") && why.contains("一時停止"));
            // Nor may a departure that was planned before the pause start.
            let mut s = Battle::default();
            s.arm_opening(0, (0, 0));
            let mut opening = unread(1, 1, &[1], &[]);
            change(&mut opening);
            assert!(matches!(next(&q, &mut s, &opening), Decision::Stop(_)));
        }
        // Read digits confirm the turn after a pause; unread frames continue.
        let mut s = Battle::default();
        s.arm_opening(0, (0, 0));
        assert_eq!(next(&q, &mut s, &unread(1, 1, &[1], &[])), Decision::Wait);
        assert_eq!(
            next(&q, &mut s, &unread(2, 1, &[1], &[])),
            Decision::Act(Intent::Skill(1, 1))
        );
        let read = Observation {
            screen: "battle".into(),
            wave: Some(1),
            turn: Some(1),
            pause_epoch: 1,
            ..unread(3, 1, &[1], &[])
        };
        assert_eq!(next(&q, &mut s, &read), Decision::Wait);
        let mut spent = unread(4, 1, &[], &[1]);
        spent.pause_epoch = 1;
        assert_eq!(next(&q, &mut s, &spent), Decision::Act(Intent::Attack));
    }

    /// A frame whose digits main's calibrated reading settled.
    fn settled(id: u64, digit: u8, wave: u8, turn: u32, ready: &[u8]) -> Observation {
        Observation {
            screen: "battle".into(),
            wave: Some(wave),
            turn: Some(turn),
            stage_secondary: true,
            ..unread(id, digit, ready, &[])
        }
    }

    #[test]
    fn a_settled_opening_never_waits_for_the_tracking() {
        // Main's Wave 1 opening reading is the first path: no departure
        // record, no second frame, nothing attributed.
        let q = quest();
        let mut s = Battle::default();
        assert_eq!(
            next(&q, &mut s, &settled(1, 1, 1, 1, &[1])),
            Decision::Act(Intent::Skill(1, 1))
        );
        assert_eq!(s.attributed(1), None);
    }

    #[test]
    fn a_secondary_reading_that_contradicts_the_counter_sends_nothing() {
        let q = quest();
        let after_first_turn = || {
            let mut s = Battle::default();
            s.arm_opening(0, (0, 0));
            let id = turn(&mut s, &q, 1, 1, Intent::Skill(1, 1), 1);
            (s, id)
        };
        // Wave 2 by the secondary reading, but the counter is unchanged.
        let (mut s, id) = after_first_turn();
        let Decision::Stop(why) = next(&q, &mut s, &settled(id, 1, 2, 2, &[4])) else {
            panic!("two paths that disagree must stop")
        };
        assert!(why.starts_with("[BATTLE_STAGE_CONFLICT]"), "{why}");
        // Wave 1 by the secondary reading, but the counter changed.
        let (mut s, id) = after_first_turn();
        assert!(matches!(
            next(&q, &mut s, &settled(id, 2, 1, 2, &[2])),
            Decision::Stop(_)
        ));
        // Agreement keeps the secondary reading.
        let (mut s, id) = after_first_turn();
        assert_eq!(
            next(&q, &mut s, &settled(id, 2, 2, 2, &[4])),
            Decision::Act(Intent::Skill(2, 1))
        );
        // The regular 0.985 reading is not second-guessed.
        let (mut s, id) = after_first_turn();
        let regular = Observation {
            stage_secondary: false,
            ..settled(id, 1, 2, 2, &[4])
        };
        assert_eq!(
            next(&q, &mut s, &regular),
            Decision::Act(Intent::Skill(2, 1))
        );
    }

    #[test]
    fn details_or_command_spells_need_read_digits() {
        let details = "servant_details:\n  open: [[34,368,82,12],[207,368,82,12],[378,368,82,12]]\n  identity: [300,40,82,12]\n  close: [595,220,24,24]\n  tab: [112,50,25,20]\n  info: [112,50,25,20]\n  face: [142,150]\nturns: [{wave: 1, actions: []}]\n";
        let spell = "confirm_departure: true\nturns: [{wave: 1, actions: [{command_spell_np: 2}, {np: 2}]}]\ncommand_spell:\n  limit: 1\n  before_count: 3\n  slot: 2\n  open: {anchor: [4,20,32,12], proof: [4,50,32,12], button: [4,80,32,12]}\n  charge: {anchor: [4,100,32,12], proof: [4,130,32,12], button: [4,160,32,12]}\n  confirm: {anchor: [4,190,32,12], proof: [4,220,32,12], button: [4,250,32,12]}\n  target: {anchor: [4,280,32,12], proof: [330,173,32,12], button: [330,240,32,12]}\n  spent: {anchor: [4,50,32,12], proof: [280,300,32,12]}\n";
        for tail in [details, spell] {
            let q = parse(&format!(
                "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {{}}\n{tail}"
            ))
            .unwrap();
            let mut s = Battle::default();
            s.arm_opening(0, (0, 0));
            let Decision::Stop(why) = next(&q, &mut s, &unread(1, 1, &[1, 2], &[])) else {
                panic!("details and spells need read digits")
            };
            assert!(why.starts_with("[BATTLE_STAGE_UNREAD]"), "{why}");
        }
    }
}
