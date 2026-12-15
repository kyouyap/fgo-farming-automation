use fgo::{
    Decision, Intent,
    battle::{Battle, next},
    config::{Color, Quest, parse},
    vision::{CaptureOrigins, Observation},
};

fn quest(turns: &str) -> Quest {
    parse(&format!(
        "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {{}}\nturns:\n{turns}"
    ))
    .unwrap()
}

fn battlefield() -> Observation {
    Observation {
        id: 1,
        screen: "battle".into(),
        wave: Some(1),
        turn: Some(1),
        master_open: Some(false),
        enemies: vec![1, 2],
        enemy_target: Some(2),
        ..Default::default()
    }
}

fn check(q: &Quest, b: &mut Battle, o: &mut Observation, expected: Decision) {
    assert_eq!(next(q, b, o), expected);
    o.id += 1;
}

fn cards(o: &mut Observation, nps: &[u8]) {
    o.screen = "cards".into();
    o.nps = nps.to_vec();
    o.cards = [Some(Color::Arts); 5];
    o.picks = 0;
}

#[test]
fn conditional_skill_uses_the_selected_enemy_and_waits_for_cast_feedback() {
    let q = quest(
        r#"  - wave: 1
    actions: [{skill: {servant: 1, slot: 1}}]
    auto_casts:
      skills:
        - {skill: {servant: 1, slot: 2}, if_enemy_target: 1}
        - {skill: {servant: 1, slot: 3}}
        - {skill: {servant: 2, slot: 1, target: 3}, if_enemy_target: 2}
        - {skill: {servant: 1, slot: 1}}
skill_choice_dialogs:
  single-target: {title: [100, 100, 32, 12], targets: {3: [410, 205, 32, 12]}}
"#,
    );
    let mut b = Battle::default();
    let mut o = battlefield();
    o.ready = vec![1, 2, 4];
    o.geometry.window = 1;
    o.capture_origins = Some(CaptureOrigins {
        skills: 43,
        master: 117,
        cards: 86,
    });

    check(&q, &mut b, &mut o, Decision::Act(Intent::Skill(1, 1)));
    check(&q, &mut b, &mut o, Decision::Wait);
    o.ready = vec![2, 4];
    o.spent = vec![1];
    check(&q, &mut b, &mut o, Decision::Act(Intent::Skill(2, 1)));
    check(&q, &mut b, &mut o, Decision::Wait);
    o.screen = "skill_choice".into();
    o.skill_target = Some(fgo::vision::SkillTargetObservation {
        dialog: "single-target".into(),
        targets: [(3, [426, 211])].into(),
    });
    check(
        &q,
        &mut b,
        &mut o,
        Decision::Act(Intent::SkillChoiceTarget("single-target".into(), 3)),
    );
    check(&q, &mut b, &mut o, Decision::Wait);
    o.screen = "battle".into();
    o.skill_target = None;
    o.ready = vec![1, 2];
    o.spent = vec![4];
    check(&q, &mut b, &mut o, Decision::Act(Intent::Attack));
}

#[test]
fn conditional_casts_skip_unknown_enemy_or_skill_state() {
    let q = quest(
        r#"  - wave: 1
    actions: []
    auto_casts:
      skills: [{skill: {servant: 1, slot: 1}, if_enemy_target: 2}]
      nps: [{np: 3, if_enemy_target: 2}]
"#,
    );
    for (enemies, selected) in [(vec![1, 2], None), (vec![1], Some(2))] {
        let mut o = battlefield();
        o.ready = vec![1];
        o.enemies = enemies;
        o.enemy_target = selected;
        let mut b = Battle::default();
        check(&q, &mut b, &mut o, Decision::Act(Intent::Attack));
        cards(&mut o, &[3]);
        check(&q, &mut b, &mut o, Decision::Act(Intent::Card(1)));
    }

    let mut o = battlefield();
    o.ready = vec![1];
    o.spent = vec![1];
    let mut b = Battle::default();
    check(&q, &mut b, &mut o, Decision::Act(Intent::Attack));
    cards(&mut o, &[3]);
    check(&q, &mut b, &mut o, Decision::Act(Intent::Np(3)));
}

#[test]
fn automatic_np_respects_leading_cards_and_never_replaces_a_required_np() {
    let q = quest(
        r#"  - wave: 1
    cards_before_np: 1
    actions: [{np: 2}]
    auto_casts:
      nps: [{np: 3}, {np: 2}, {np: 1}]
"#,
    );
    let mut b = Battle::default();
    let mut o = battlefield();
    o.capture_origins = Some(CaptureOrigins {
        skills: 43,
        master: 117,
        cards: 86,
    });
    check(&q, &mut b, &mut o, Decision::Act(Intent::Attack));
    cards(&mut o, &[1, 3]);
    for _ in 0..4 {
        check(&q, &mut b, &mut o, Decision::Wait);
    }
    check(
        &q,
        &mut b,
        &mut o,
        Decision::Stop("予定の宝具を5回の画面取得で確認できません"),
    );

    let mut b = Battle::default();
    let mut o = battlefield();
    check(&q, &mut b, &mut o, Decision::Act(Intent::Attack));
    cards(&mut o, &[1, 2, 3]);
    for (count, intent) in [Intent::Card(1), Intent::Np(2), Intent::Np(3)]
        .into_iter()
        .enumerate()
    {
        o.picks = count as u8;
        check(&q, &mut b, &mut o, Decision::Act(intent));
    }
}

#[test]
fn automatic_np_plan_never_adds_a_late_candidate_or_picks_a_lost_one() {
    let q = quest(
        r#"  - wave: 1
    actions: [{np: 2}]
    auto_casts:
      nps: [{np: 3}]
"#,
    );
    for (first, after, expected) in [
        (vec![2], vec![3], Decision::Act(Intent::Card(1))),
        (vec![2, 3], vec![], Decision::Stop("宝具使用不可")),
    ] {
        let mut b = Battle::default();
        let mut o = battlefield();
        check(&q, &mut b, &mut o, Decision::Act(Intent::Attack));
        cards(&mut o, &first);
        check(&q, &mut b, &mut o, Decision::Act(Intent::Np(2)));
        o.nps = after;
        o.picks = 1;
        check(&q, &mut b, &mut o, expected);
    }
}

#[test]
fn follow_up_can_repeat_a_ready_np_and_stops_at_its_turn_limit() {
    let q = quest(
        r#"  - wave: 1
    actions: []
    auto_casts: {nps: [{np: 2}]}
    if_enemies_remain:
      max_turns: 2
      auto_casts: {nps: [{np: 2}]}
"#,
    );
    for (wave, reason) in [(1, "追撃上限"), (2, "Waveの戦闘手順なし")] {
        let mut b = Battle::default();
        let mut o = battlefield();
        for (turn, ready) in [(1, true), (2, false), (3, true)] {
            o.screen = "battle".into();
            o.turn = Some(turn);
            check(&q, &mut b, &mut o, Decision::Act(Intent::Attack));
            let nps = if ready { &[2][..] } else { &[] };
            cards(&mut o, nps);
            let intents = if ready {
                [Intent::Np(2), Intent::Card(1), Intent::Card(2)]
            } else {
                [Intent::Card(1), Intent::Card(2), Intent::Card(3)]
            };
            for (count, intent) in intents.into_iter().enumerate() {
                o.picks = count as u8;
                check(&q, &mut b, &mut o, Decision::Act(intent));
            }
        }
        o.screen = "battle".into();
        o.turn = Some(4);
        o.wave = Some(wave);
        check(&q, &mut b, &mut o, Decision::Stop(reason));
    }
}

#[test]
fn yaml_rejects_out_of_range_and_duplicate_rules() {
    let yaml = |auto: &str| {
        format!(
            "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {{}}\nturns: [{{wave: 1, actions: [], auto_casts: {{{auto}}}}}]"
        )
    };
    let valid = yaml(
        "skills: [{skill: {servant: 3, slot: 1, target: 3}}], nps: [{np: 1, if_enemy_target: 3}]",
    );
    assert!(parse(&valid).is_ok());
    assert!(parse(&valid.replace("mirrored: true", "mirrored: false")).is_err());
    for bad in [
        "skills: [{skill: {servant: 0, slot: 1}}]",
        "skills: [{skill: {servant: 3, slot: 4}}]",
        "skills: [{skill: {servant: 3, slot: 1, target: 4}}]",
        "skills: [{skill: {servant: 3, slot: 1}}, {skill: {servant: 3, slot: 1, target: 1}}]",
        "nps: [{np: 0}]",
        "nps: [{np: 4}]",
        "nps: [{np: 1}, {np: 1, if_enemy_target: 2}]",
        "nps: [{np: 1, if_enemy_target: 4}]",
        "nps: [{np: 1, if_enemy_slot: 2}]",
        "nps: [{np: 1, when: {actor: ../other}}]",
        "nps: [{np: 1, when: {actor: ''}}]",
        "nps: [{np: 1, when: {priority_enemy: danger}}]",
    ] {
        assert!(parse(&yaml(bad)).is_err(), "{bad}");
    }
}

#[test]
fn danger_rules_use_only_the_selected_visible_priority_enemy() {
    let q = quest(
        r#"  - wave: 1
    actions: []
    auto_casts:
      skills: [{skill: {servant: 1, slot: 1}, when: {priority_enemy: true}}]
      nps: [{np: 3, if_enemy_target: 2, when: {priority_enemy: true}}]
"#,
    );
    for (priority, enemies, selected, casts) in [
        (vec![2], vec![1, 2], Some(2), true),
        (vec![1], vec![1, 2], Some(2), false),
        (vec![2], vec![1], Some(2), false),
        (vec![2], vec![1, 2], None, false),
        (vec![], vec![1, 2], Some(2), false),
    ] {
        let mut b = Battle::default();
        let mut o = battlefield();
        o.ready = vec![1];
        o.priority_enemies = priority;
        o.enemies = enemies;
        o.enemy_target = selected;
        if casts {
            check(&q, &mut b, &mut o, Decision::Act(Intent::Skill(1, 1)));
            o.ready.clear();
            o.spent = vec![1];
        }
        check(&q, &mut b, &mut o, Decision::Act(Intent::Attack));
        cards(&mut o, &[3]);
        let outcome = if casts {
            Intent::Np(3)
        } else {
            Intent::Card(1)
        };
        check(&q, &mut b, &mut o, Decision::Act(outcome));
    }
}

#[test]
fn actor_bound_np_checks_the_actor_on_the_hud_and_before_picking() {
    let q = quest(
        r#"  - wave: 1
    cards_before_np: 1
    actions: [{np: 3}]
    auto_casts:
      nps: [{np: 2, when: {actor: reserve}}]
"#,
    );
    for (hud, hand, locked) in [
        (Some("reserve"), Some("reserve"), true),
        (Some("wrong"), Some("reserve"), false),
        (Some("reserve"), None, false),
    ] {
        let mut b = Battle::default();
        let mut o = battlefield();
        o.front_actors[1] = hud.map(str::to_owned);
        check(&q, &mut b, &mut o, Decision::Act(Intent::Attack));
        cards(&mut o, &[2, 3]);
        o.front_actors[1] = hand.map(str::to_owned);
        check(&q, &mut b, &mut o, Decision::Act(Intent::Card(1)));
        o.picks = 1;
        o.front_actors[1] = Some("wrong".into());
        if locked {
            assert!(matches!(next(&q, &mut b, &o), Decision::Stop(_)));
        } else {
            check(&q, &mut b, &mut o, Decision::Act(Intent::Np(3)));
            o.picks = 2;
            check(&q, &mut b, &mut o, Decision::Act(Intent::Card(2)));
        }
    }
}
