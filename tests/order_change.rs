use fgo::{
    Decision::{Act, Stop, Wait},
    Intent::*,
    battle::{Battle, next},
    catalog::Catalog,
    config::{Action, OrderChange, OrderChangeRow::*, Quest, parse},
    mirror::{Geometry, guard},
    native_vision::Recognizer,
    vision::{Frame, Observation, OrderChangeSelection, Vision},
};
use serde_json::{Value, json};
use std::{fs, path::Path};

const FIXTURES: &str = ".local/upstream/mash/sidecar/cv-code/tests/test_data";
const ACTION: &str = "{master_skill: {slot: 3, order_change: {front: 2, back: 4}}}";

fn yaml(actions: &str) -> String {
    format!(
        "version: 1\nquest: q\nparty: p\nsupport: {{}}\nruns: 1\nturns: [{{wave: 1, actions: [{actions}]}}]"
    )
}

fn quest() -> (Quest, OrderChange) {
    let q = parse(&yaml(&format!(
        "{ACTION}, {{skill: {{servant: 2, slot: 1}}}}, {{np: 2}}"
    )))
    .unwrap();
    let Action::MasterSkill { master_skill } = &q.turns[0].actions[0] else {
        unreachable!()
    };
    let change = master_skill.order_change.unwrap();
    (q, change)
}

fn frame(id: u64, fields: Value) -> Observation {
    let mut data = json!({
        "screen":"battle", "id":id, "turn":1, "wave":1, "master_open":false,
        "geometry":{"window":1,"pixels":[868,440],"points_size":[434,220],"rect":[98,39,697,392]},
        "capture_origins":{"skills":43,"master":117,"cards":86}
    });
    data.as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    serde_json::from_value(data).unwrap()
}

fn picker(front: Option<u8>, back: Option<u8>) -> Value {
    json!({"screen":"order_change", "order_change":{"front":front,"back":back}})
}

#[test]
fn the_swap_requires_one_front_one_reserve_and_slot_three() {
    assert!(parse(&yaml(ACTION)).is_ok());
    for action in [
        "{master_skill: {slot: 2, order_change: {front: 2, back: 4}}}",
        "{master_skill: {slot: 3, target: 2, order_change: {front: 2, back: 4}}}",
        "{master_skill: {slot: 3, order_change: {front: 0, back: 4}}}",
        "{master_skill: {slot: 3, order_change: {front: 4, back: 2}}}",
        "{master_skill: {slot: 3, order_change: {front: 3, back: 7}}}",
        "{master_skill: {slot: 3, order_change: {front: 2}}}",
        "{master_skill: {slot: 3, order_change: {front: 2, back: 4, other: 1}}}",
    ] {
        assert!(parse(&yaml(action)).is_err(), "{action}");
    }
}

#[test]
fn swap_waits_for_each_selection_and_cooldown_before_next_skill() {
    let (q, change) = quest();
    let mut s = Battle::default();
    for (i, (data, decision)) in [
        (json!({}), Act(MasterMenu(true))),
        (
            json!({"master_open":true,"master_ready":[3]}),
            Act(OrderChangeSkill),
        ),
        (json!({}), Wait),
        (picker(None, None), Act(OrderChangeSelect(change, Front))),
        (picker(None, None), Wait),
        (picker(Some(2), None), Act(OrderChangeSelect(change, Back))),
        (picker(Some(2), None), Wait),
        (picker(Some(2), Some(4)), Act(OrderChangeConfirm(change))),
        (picker(Some(2), Some(4)), Wait),
        (json!({"screen":"loading"}), Wait),
        (json!({"ready":[4]}), Act(MasterMenu(true))),
        (
            json!({"master_open":true,"ready":[4],"master_spent":[3],"master_ready":[3]}),
            Wait,
        ),
        (
            json!({"master_open":true,"ready":[4],"master_spent":[3]}),
            Act(MasterMenu(false)),
        ),
        (json!({"ready":[4]}), Act(Skill(2, 1))),
        (json!({"spent":[4]}), Act(Attack)),
        (json!({"screen":"cards","nps":[2]}), Act(Np(2))),
    ]
    .into_iter()
    .enumerate()
    {
        let o = frame(i as u64 + 1, data);
        assert_eq!(next(&q, &mut s, &o), decision, "frame {}", o.id);
        assert_eq!(next(&q, &mut s, &o), Wait, "repeat {}", o.id);
    }
}

#[test]
fn unexpected_dialog_selection_or_changed_geometry_stops_the_swap() {
    let (q, change) = quest();
    let mut s = Battle::default();
    assert!(matches!(
        next(&q, &mut s, &frame(1, picker(None, None))),
        Stop(_)
    ));
    for bad in [
        picker(Some(1), None),
        picker(None, Some(4)),
        json!({"screen":"target"}),
        json!({"screen":"battle", "master_spent":[3]}),
        json!({"screen":"order_change"}),
        json!({"screen":"order_change", "geometry":{"window":2}}),
    ] {
        let mut s = Battle::default();
        assert_eq!(
            next(
                &q,
                &mut s,
                &frame(1, json!({"master_open":true, "master_ready":[3]}))
            ),
            Act(OrderChangeSkill)
        );
        assert!(matches!(next(&q, &mut s, &frame(2, bad)), Stop(_)));
    }
    let mut s = Battle::default();
    next(
        &q,
        &mut s,
        &frame(1, json!({"master_open":true, "master_ready":[3]})),
    );
    assert_eq!(
        next(&q, &mut s, &frame(2, picker(None, None))),
        Act(OrderChangeSelect(change, Front))
    );
    assert!(matches!(next(&q, &mut s, &frame(3, json!({}))), Stop(_)));
}

#[test]
fn guard_uses_the_centered_viewport_and_rechecks_the_pair() {
    let (_, change) = quest();
    for (data, intent, xy) in [
        (
            json!({"master_open":true, "master_ready":[3]}),
            OrderChangeSkill,
            [354, 105],
        ),
        (
            picker(None, None),
            OrderChangeSelect(change, Front),
            [135, 115],
        ),
        (
            picker(Some(2), None),
            OrderChangeSelect(change, Back),
            [244, 115],
        ),
        (
            picker(Some(2), Some(4)),
            OrderChangeConfirm(change),
            [217, 190],
        ),
    ] {
        let before = frame(1, data.clone());
        let checked = guard(&before, &frame(2, data.clone()), intent).unwrap();
        assert_eq!(checked.arguments(), &json!({"x":xy[0],"y":xy[1]}));
        assert!(checked.verify_latest(&frame(3, data)).is_ok());
        assert!(
            checked
                .verify_latest(&frame(4, picker(Some(1), Some(4))))
                .is_err()
        );
        assert!(checked.verify_latest(&before).is_err());
    }
    let wrong = picker(Some(1), Some(4));
    assert!(
        guard(
            &frame(1, wrong.clone()),
            &frame(2, wrong),
            OrderChangeConfirm(change)
        )
        .is_err()
    );
}

#[test]
fn both_saved_jp_dialogs_recognize_their_own_selection() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(
        tmp.path().join("preview.json"),
        br#"{"size":[868,440],"viewport":[98,39,697,392],"battle":{"skills":43,"master":117,"cards":86}}"#,
    )
    .unwrap();
    let saved = Recognizer::open(tmp.path()).unwrap();
    let mut vision = Vision::open().unwrap();
    let (_, planned) = quest();
    let catalog = Catalog::default();
    let mirrored = Catalog {
        mirrored: true,
        templates: tmp.path().into(),
        ..Default::default()
    };
    for (i, (name, front)) in [
        ("jp_order_change_confirm.png", 2),
        ("jp_order_change_confirm_current.png", 1),
    ]
    .into_iter()
    .enumerate()
    {
        let path = Path::new(FIXTURES)
            .join("screenshots/battle/actions")
            .join(name);
        let expected = Some(OrderChangeSelection {
            front: Some(front),
            back: Some(4),
        });
        let r = saved.recognize(&path).unwrap();
        assert_eq!(r.screen, "order_change");
        assert_eq!(r.order_change, expected);
        let observed = vision
            .observe(
                &Frame {
                    id: (2 * i + 1) as u64,
                    png: fs::read(&path).unwrap(),
                    geometry: Geometry {
                        window: 1,
                        pixels: [2560, 1440],
                        points_size: [1280, 720],
                        ..Default::default()
                    },
                },
                &catalog,
            )
            .unwrap();
        assert_eq!(observed.screen, "order_change");
        assert_eq!(observed.order_change, expected);
        let mut recheck = observed.clone();
        recheck.id += 1;
        assert_eq!(
            guard(&observed, &recheck, OrderChangeConfirm(planned)).is_ok(),
            front == planned.front()
        );

        let transformed = tmp.path().join(name);
        assert!(
            std::process::Command::new(".venv/bin/python")
                .args([
                    "-c",
                    "from PIL import Image; import sys; src = Image.open(sys.argv[1]); \
                     frame = Image.new('RGB', (868, 440)); \
                     frame.paste(src.resize((697, 392), Image.Resampling.BOX), (86, 39)); \
                     frame.save(sys.argv[2])",
                ])
                .arg(&path)
                .arg(&transformed)
                .status()
                .unwrap()
                .success()
        );
        let observed = vision
            .observe(
                &Frame {
                    id: recheck.id,
                    png: fs::read(&transformed).unwrap(),
                    geometry: Geometry {
                        window: 1,
                        pixels: [868, 440],
                        points_size: [434, 220],
                        ..Default::default()
                    },
                },
                &mirrored,
            )
            .unwrap();
        assert_eq!(observed.screen, "order_change");
        assert_eq!(observed.order_change, expected);
        assert_eq!(
            saved.recognize(&transformed).unwrap().order_change,
            expected
        );
        let mut recheck = observed.clone();
        recheck.id += 1;
        let checked = guard(&observed, &recheck, OrderChangeConfirm(planned));
        if front == planned.front() {
            assert_eq!(checked.unwrap().arguments(), &json!({"x":217,"y":190}));
        } else {
            assert!(checked.is_err());
        }
    }
    for path in [
        "screenshots/team/change.png",
        "stream/jp_skill_target_896.png",
        "stream/jp_attack_clear_904.png",
    ] {
        let r = saved.recognize(&Path::new(FIXTURES).join(path)).unwrap();
        assert_ne!(r.screen, "order_change", "{path}");
    }
}

#[test]
fn automatic_skill_after_swap_checks_the_actor_in_the_front_slot() {
    let q = parse(&format!(
        "version: 1\nquest: q\nparty: p\nsupport: {{}}\nruns: 1\nmirrored: true\nturns:\n- wave: 1\n  actions: [{ACTION}]\n  auto_casts:\n    skills: [{{skill: {{servant: 2, slot: 1}}, when: {{actor: reserve}}}}]\n"
    )).unwrap();
    let Action::MasterSkill { master_skill } = &q.turns[0].actions[0] else {
        unreachable!()
    };
    let change = master_skill.order_change.unwrap();
    for actor in [Some("reserve"), Some("initial"), None] {
        let mut s = Battle::default();
        let result = if actor == Some("reserve") {
            Act(Skill(2, 1))
        } else {
            Act(Attack)
        };
        for (i, (data, decision)) in [
            (
                json!({"master_open":true,"master_ready":[3],"front_actors":[null,"initial",null]}),
                Act(OrderChangeSkill),
            ),
            (picker(None, None), Act(OrderChangeSelect(change, Front))),
            (picker(Some(2), None), Act(OrderChangeSelect(change, Back))),
            (picker(Some(2), Some(4)), Act(OrderChangeConfirm(change))),
            (
                json!({"ready":[4],"master_spent":[3],"front_actors":[null,actor,null]}),
                result,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let o = frame(i as u64 + 1, data);
            assert_eq!(next(&q, &mut s, &o), decision);
        }
    }
}

#[test]
fn named_spam_follows_the_reserve_after_the_registered_swap() {
    let q = parse(&format!(
        "version: 1\nquest: q\nparty: p\nsupport: {{}}\nruns: 1\nmirrored: true\nspam: {{reserve: {{skills: [{{slot: 1}}]}}}}\nturns: [{{wave: 1, actions: [{ACTION}]}}]\n"
    )).unwrap();
    let Action::MasterSkill { master_skill } = &q.turns[0].actions[0] else {
        unreachable!()
    };
    let change = master_skill.order_change.unwrap();
    for (identities, key, intent) in [
        (json!([null, "reserve", null]), 4, Skill(2, 1)),
        (json!(["reserve", null, null]), 1, Skill(1, 1)),
        (json!(["reserve", "reserve", null]), 4, Attack),
    ] {
        let mut battle = Battle::default();
        for (i, (data, expected)) in [
            (
                json!({"master_open":true,"master_ready":[3],"front_actors":[null,"initial",null]}),
                OrderChangeSkill,
            ),
            (picker(None, None), OrderChangeSelect(change, Front)),
            (picker(Some(2), None), OrderChangeSelect(change, Back)),
            (picker(Some(2), Some(4)), OrderChangeConfirm(change)),
            (
                json!({"spam_ready":[key],"master_spent":[3],"front_actors":identities}),
                intent,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                next(&q, &mut battle, &frame(i as u64 + 1, data)),
                Act(expected)
            );
        }
    }
}
