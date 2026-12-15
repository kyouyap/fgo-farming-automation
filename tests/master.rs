use fgo::{
    Decision::*,
    Intent::*,
    battle::{Battle, next},
    config::{Quest, parse},
    vision::Observation,
};
use serde_json::{Value, json};

fn quest(actions: &str) -> Quest {
    parse(&format!("version: 1\nquest: q\nparty: p\nruns: 1\nsupport: {{}}\nturns: [{{wave: 1, actions: [{actions}]}}]")).unwrap()
}

fn frame(id: u64, fields: Value) -> Observation {
    let mut data = json!({"screen":"battle","id":id,"turn":1,"wave":1,"master_open":false,"enemies":[1,2,3],"enemy_target":2});
    data.as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    serde_json::from_value(data).unwrap()
}

#[test]
fn center_then_buff_then_two_nps_never_resends() {
    let q = quest("{enemy_target: 2}, {master_skill: {slot: 1}}, {np: 3}, {np: 1}");
    let mut s = Battle::default();
    let steps = [
        (json!({"enemy_target":3}), Act(EnemyTarget(2))),
        (json!({"enemy_target":3}), Wait),
        (json!({}), Act(MasterMenu(true))),
        (json!({}), Wait),
        (
            json!({"master_open":true,"master_ready":[1]}),
            Act(MasterSkill(1)),
        ),
        (json!({"master_open":true,"master_ready":[1]}), Wait),
        (json!({}), Act(MasterMenu(true))),
        (json!({}), Wait),
        (
            json!({"master_open":true,"master_spent":[1]}),
            Act(MasterMenu(false)),
        ),
        (json!({"master_open":true,"master_spent":[1]}), Wait),
        (json!({}), Act(Attack)),
        (json!({"screen":"cards","nps":[3,1]}), Act(Np(3))),
        (json!({"screen":"cards","nps":[1],"picks":1}), Act(Np(1))),
    ];
    for (i, (fields, expected)) in steps.into_iter().enumerate() {
        let o = frame(i as u64 + 1, fields);
        assert_eq!(next(&q, &mut s, &o), expected, "frame {i}");
        assert_eq!(next(&q, &mut s, &o), Wait);
    }
}

#[test]
fn targeted_master_uses_ally_picker_and_keeps_open_for_next_skill() {
    let q =
        quest("{enemy_target: 2}, {master_skill: {slot: 2, target: 3}}, {master_skill: {slot: 1}}");
    let mut s = Battle::default();
    let opened = json!({"master_open":true,"master_ready":[2,1]});
    assert_eq!(next(&q, &mut s, &frame(1, opened)), Act(MasterSkill(2)));
    assert_eq!(next(&q, &mut s, &frame(2, json!({}))), Wait);
    for (id, d) in [(3, Act(Target(3))), (4, Wait)] {
        assert_eq!(next(&q, &mut s, &frame(id, json!({"screen":"target"}))), d);
    }
    let second = frame(
        5,
        json!({"master_open":true,"master_spent":[2],"master_ready":[1]}),
    );
    assert_eq!(next(&q, &mut s, &second), Act(MasterSkill(1)));
}

#[test]
fn unknown_or_wrong_hud_never_advances() {
    for fields in [
        json!({"enemy_target":null}),
        json!({"enemies":[1,3],"enemy_target":1}),
        json!({"enemy_target":3,"master_open":null}),
    ] {
        assert!(matches!(
            next(
                &quest("{enemy_target: 2}"),
                &mut Battle::default(),
                &frame(1, fields)
            ),
            Stop(_)
        ));
    }
    for fields in [
        json!({"master_open":null}),
        json!({"master_open":true,"master_spent":[1]}),
        json!({"master_open":true,"master_ready":[1],"master_spent":[1]}),
    ] {
        assert!(matches!(
            next(
                &quest("{master_skill: {slot: 1}}"),
                &mut Battle::default(),
                &frame(1, fields)
            ),
            Stop(_)
        ));
    }
    let mut s = Battle::default();
    let q = quest("{enemy_target: 2}, {skill: {servant: 1, slot: 1}}");
    assert_eq!(
        next(&q, &mut s, &frame(1, json!({"ready":[1]}))),
        Act(Skill(1, 1))
    );
    assert!(matches!(
        next(&q, &mut s, &frame(2, json!({"spent":[1],"enemy_target":1}))),
        Stop(_)
    ));
}

#[test]
fn menu_controls_are_never_issued_to_unrelated_turns() {
    let mut s = Battle::default();
    assert!(matches!(
        next(
            &quest("{np: 1}"),
            &mut s,
            &frame(1, json!({"master_open":true}))
        ),
        Stop(_)
    ));
    let mut s = Battle::default();
    assert!(matches!(
        next(
            &quest("{enemy_target: 2}"),
            &mut s,
            &frame(1, json!({"master_open":null}))
        ),
        Stop(_)
    ));
}

#[test]
fn ambiguous_cooldown_never_approves_attack() {
    let q = quest("{master_skill: {slot: 1}}");
    let mut s = Battle::default();
    assert_eq!(
        next(
            &q,
            &mut s,
            &frame(1, json!({"master_open":true,"master_ready":[1]}))
        ),
        Act(MasterSkill(1))
    );
    for (i, data) in [
        json!({"master_open":true,"master_spent":[2]}),
        json!({"master_open":true,"master_spent":[1],"master_ready":[1]}),
        json!({"master_open":null}),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(next(&q, &mut s, &frame(i as u64 + 2, data)), Wait);
    }
}

#[test]
fn jp_frames_to_guarded_taps_without_a_device() {
    use fgo::{
        catalog::Catalog,
        mirror::{Geometry, guard},
        vision::{Frame, Vision},
    };
    let dir = tempfile::tempdir().unwrap();
    assert!(
        std::process::Command::new(".venv/bin/python")
            .arg("tests/data/master_frames.py")
            .arg(dir.path())
            .status()
            .unwrap()
            .success()
    );
    let catalog = Catalog {
        templates: dir.path().into(),
        ..Default::default()
    };
    let mut vision = Vision::open().unwrap();
    let mut s = Battle::default();
    let q = quest("{enemy_target: 2}, {master_skill: {slot: 1}}, {np: 3}, {np: 1}");
    let geometry = Geometry {
        window: 1,
        pixels: [2560, 1440],
        points_size: [1280, 720],
        ..Default::default()
    };
    let mut id = 0;
    for (name, intent, x, y) in [
        ("initial", EnemyTarget(2), 341, 33),
        ("center", MasterMenu(true), 1194, 312),
        ("opened", MasterSkill(1), 906, 314),
        ("center", MasterMenu(true), 1194, 312),
        ("spent", MasterMenu(false), 1194, 312),
        ("center", Attack, 1135, 608),
    ] {
        let mut observe = || {
            id += 1;
            let png = std::fs::read(dir.path().join(format!("{name}.png"))).unwrap();
            vision
                .observe(
                    &Frame {
                        id,
                        png,
                        geometry: geometry.clone(),
                    },
                    &catalog,
                )
                .unwrap()
        };
        let before = observe();
        let action = next(&q, &mut s, &before);
        assert_eq!(action, Act(intent.clone()), "{name}: {before:?}");
        let checked = guard(&before, &observe(), intent).unwrap();
        checked.verify_latest(&observe()).unwrap();
        checked
            .deliver(|method, args| {
                assert_eq!(method, "tap");
                assert_eq!(args, json!({"x":x,"y":y}));
                Ok(())
            })
            .unwrap();
    }
}

#[test]
fn lancer_example_stops_after_one_run_and_keeps_np_order() {
    let q = parse(include_str!("../examples/lancer-v.yaml")).unwrap();
    assert_eq!(q.runs, fgo::config::Runs::Count(1));
    assert!(q.apples.is_empty());
    let mut s = Battle::default();
    let mut o = frame(1, json!({"enemy_target":3,"ready":[1,3,5,7,8,9]}));
    assert_eq!(next(&q, &mut s, &o), Act(EnemyTarget(2)));
    o.enemy_target = Some(2);
    for (servant, slot, key) in [
        (2, 2, 5),
        (1, 1, 1),
        (1, 3, 3),
        (3, 1, 7),
        (3, 2, 8),
        (3, 3, 9),
    ] {
        o.id += 1;
        assert_eq!(next(&q, &mut s, &o), Act(Skill(servant, slot)));
        o.ready.retain(|k| *k != key);
        o.spent.push(key);
    }
    o.id += 1;
    assert_eq!(next(&q, &mut s, &o), Act(MasterMenu(true)));
    o.master_open = Some(true);
    o.master_ready = vec![1];
    o.id += 1;
    assert_eq!(next(&q, &mut s, &o), Act(MasterSkill(1)));
    o.master_ready.clear();
    o.master_spent = vec![1];
    o.id += 1;
    assert_eq!(next(&q, &mut s, &o), Act(MasterMenu(false)));
    o.master_open = Some(false);
    o.id += 1;
    assert_eq!(next(&q, &mut s, &o), Act(Attack));
    o.screen = "cards".into();
    o.nps = vec![1, 3];
    for (picks, slot) in [(0, 3), (1, 1)] {
        o.picks = picks;
        o.id += 1;
        assert_eq!(next(&q, &mut s, &o), Act(Np(slot)));
    }
}

#[test]
fn mirrored_slot_cooldown_acknowledges_cast_without_reopening() {
    let q = quest("{master_skill: {slot: 1}}");
    let mut s = Battle::default();
    let opened = json!({"master_open":true,"master_ready":[1]});
    assert_eq!(next(&q, &mut s, &frame(1, opened)), Act(MasterSkill(1)));
    let closed = json!({"capture_origins":{"skills":43,"master":117,"cards":86},
                         "master_open":false,"master_spent":[1]});
    assert_eq!(next(&q, &mut s, &frame(2, closed)), Act(Attack));
}

#[test]
fn priority_target_requires_a_positive_marker_and_locks_the_selected_enemy() {
    let yaml = "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {}\nturns: [{wave: 1, actions: [{auto_target: [3, 2, 1]}, {np: 1}]}]";
    let q = parse(yaml).unwrap();
    for bad in ["[]", "[4]", "[1,1]", "[0]"] {
        assert!(parse(&yaml.replace("[3, 2, 1]", bad)).is_err());
    }
    assert!(parse(&yaml.replace("mirrored: true", "mirrored: false")).is_err());
    let mut s = Battle::default();
    let marked = json!({"priority_enemies":[1,3]});
    assert_eq!(
        next(&q, &mut s, &frame(1, marked.clone())),
        Act(EnemyTarget(3))
    );
    assert_eq!(next(&q, &mut s, &frame(2, marked.clone())), Wait);
    assert_eq!(
        next(
            &q,
            &mut s,
            &frame(3, json!({"priority_enemies":[1,3],"enemy_target":3}))
        ),
        Act(Attack)
    );
    for bad in [
        json!({}),
        json!({"priority_enemies":[3],"enemies":[1,2]}),
        json!({"priority_enemies":[1],"enemy_target":null}),
    ] {
        assert!(matches!(
            next(&q, &mut Battle::default(), &frame(1, bad)),
            Stop(_)
        ));
    }
    let left = parse(&yaml.replace("[3, 2, 1]", "[1, 3]")).unwrap();
    assert_eq!(
        next(&left, &mut Battle::default(), &frame(1, marked)),
        Act(EnemyTarget(1))
    );
    assert_eq!(
        next(
            &q,
            &mut Battle::default(),
            &frame(1, json!({"priority_enemies":[2]}))
        ),
        Act(Attack)
    );
}

#[test]
fn quest_target_selects_once_per_turn_including_follow_up_without_skipping_skills() {
    let yaml = "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nauto_choose_target: true\nsupport: {}\nturns: [{wave: 1, actions: [{skill: {servant: 1, slot: 1}}], if_enemies_remain: {max_turns: 1}}]";
    assert!(parse(&yaml.replace("mirrored: true", "mirrored: false")).is_err());
    let q = parse(yaml).unwrap();
    let mut s = Battle::default();
    for (i, (fields, expected)) in [
        (json!({"priority_enemies":[3,1]}), Act(EnemyTarget(3))),
        (json!({"priority_enemies":[1]}), Wait),
        (json!({"enemy_target":3,"ready":[1]}), Act(Skill(1, 1))),
        (json!({"enemy_target":3,"spent":[1]}), Act(Attack)),
        (json!({"screen":"cards","cards":(["Arts";5])}), Act(Card(1))),
        (
            json!({"screen":"cards","cards":(["Arts";5]),"picks":1}),
            Act(Card(2)),
        ),
        (
            json!({"screen":"cards","cards":(["Arts";5]),"picks":2}),
            Act(Card(3)),
        ),
        (
            json!({"turn":2,"priority_enemies":[1]}),
            Act(EnemyTarget(1)),
        ),
        (json!({"turn":2,"enemy_target":1}), Act(Attack)),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            next(&q, &mut s, &frame(i as u64 + 1, fields)),
            expected,
            "{i}"
        );
    }
    for values in [
        json!({"enemy_target":null}),
        json!({"enemies":[2],"priority_enemies":[1]}),
    ] {
        assert!(matches!(
            next(&q, &mut Battle::default(), &frame(1, values)),
            Stop(_)
        ));
    }
    for values in [
        json!({"ready":[1]}),
        json!({"ready":[1],"priority_enemies":[2]}),
    ] {
        assert_eq!(
            next(&q, &mut Battle::default(), &frame(1, values)),
            Act(Skill(1, 1))
        );
    }
    let manual =
        parse(&yaml.replace("{skill: {servant: 1, slot: 1}}", "{enemy_target: 1}")).unwrap();
    assert_eq!(
        next(
            &manual,
            &mut Battle::default(),
            &frame(1, json!({"priority_enemies":[3]}))
        ),
        Act(EnemyTarget(1))
    );
}
