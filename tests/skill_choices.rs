#[path = "common/dialog_frames.rs"]
mod dialog_frames;
use dialog_frames::*;
use fgo::{
    Decision::{Act, Stop, Wait},
    Intent::{Attack, SkillChoiceOpen, SkillChoicePick, SkillChoiceTarget},
    battle::{Battle, next},
    catalog::resolve,
    config::{Quest, parse},
    mirror::guard,
    vision::{Observation, SkillChoiceObservation, SkillTargetObservation, Vision},
};
use std::{fs, path::Path};

const HEAD: &str = r#"version: 1
quest: q
party: p
runs: 1
mirrored: true
support: {}
skill_choice_dialogs:
  first: {title: [200, 70, 32, 12], options: [[110, 205, 32, 12], [410, 205, 32, 12]]}
  second: {title: [200, 70, 32, 12], options: [[110, 205, 32, 12], [300, 205, 32, 12], [490, 205, 32, 12]]}
"#;
const ACTION: &str = "{skill_choice: {servant: 1, slot: 2, choices: [{dialog: first, option: 2}, {dialog: second, option: 3}]}}";

const TARGETS: &str = r#"  ally: {title: [200, 70, 32, 12], targets: {1: [110, 205, 32, 12], 3: [410, 205, 32, 12]}}
  another: {title: [200, 110, 32, 12], targets: {2: [220, 205, 32, 12]}}
"#;

fn mixed_quest(steps: &str) -> Quest {
    parse(&format!(
        "{HEAD}{TARGETS}turns: [{{wave: 1, actions: [{{skill_choice: {{servant: 1, slot: 2, choices: [{steps}]}}}}]}}]"
    )).unwrap()
}

fn quest() -> Quest {
    parse(&format!("{HEAD}turns: [{{wave: 1, actions: [{ACTION}]}}]")).unwrap()
}

fn hud(id: u64) -> Observation {
    let mut o: Observation = serde_json::from_str(
        r#"{"screen":"battle","wave":1,"turn":1,"master_open":false,"ready":[2],"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"window":1,"pixels":[868,440],"points_size":[868,440],"rect":[98,39,697,392]}}"#,
    )
    .unwrap();
    o.id = id;
    o
}

fn dialog(id: u64, key: &str, options: &[[usize; 2]]) -> Observation {
    let mut o = hud(id);
    o.screen = "skill_choice".into();
    o.ready.clear();
    o.wave = None;
    o.turn = None;
    o.skill_choice = Some(SkillChoiceObservation {
        dialog: key.into(),
        options: options.into(),
    });
    o
}

fn targets(id: u64, key: &str, points: &[(u8, [usize; 2])]) -> Observation {
    let mut o = dialog(id, key, &[]);
    o.skill_choice = None;
    o.skill_target = Some(SkillTargetObservation {
        dialog: key.into(),
        targets: points.iter().copied().collect(),
    });
    o
}

#[test]
fn mixed_cast_uses_separate_proofs_for_each_target_and_option() {
    let q = mixed_quest(
        "{dialog: ally, target: 3}, {dialog: first, option: 2}, {dialog: another, target: 2}, {dialog: second, option: 3}",
    );
    let first_target = [(1, [126, 211]), (3, [426, 211])];
    let last_target = [(2, [236, 211])];
    let first_choice = [[126, 211], [426, 211]];
    let last_choice = [[126, 211], [316, 211], [506, 211]];
    let mut battle = Battle::default();
    for (view, expected) in [
        (hud(1), Act(SkillChoiceOpen(1, 2))),
        (
            targets(2, "ally", &first_target),
            Act(SkillChoiceTarget("ally".into(), 3)),
        ),
        (targets(3, "ally", &first_target), Wait),
        (
            dialog(4, "first", &first_choice),
            Act(SkillChoicePick("first".into(), 2)),
        ),
        (dialog(5, "first", &first_choice), Wait),
        (
            targets(6, "another", &last_target),
            Act(SkillChoiceTarget("another".into(), 2)),
        ),
        (targets(7, "another", &last_target), Wait),
        (
            dialog(8, "second", &last_choice),
            Act(SkillChoicePick("second".into(), 3)),
        ),
        (hud(9), Wait),
    ] {
        assert_eq!(next(&q, &mut battle, &view), expected);
    }
    let mut spent = hud(10);
    spent.ready.clear();
    spent.spent = vec![2];
    assert_eq!(next(&q, &mut battle, &spent), Act(Attack));
}

#[test]
fn wrong_target_shape_and_stale_target_coordinates_are_rejected() {
    let q = mixed_quest("{dialog: ally, target: 3}, {dialog: another, target: 2}");
    let valid = [(1, [126, 211]), (3, [426, 211])];
    for bad in [
        targets(2, "another", &[(2, [236, 211])]),
        targets(2, "ally", &[(3, [426, 211])]),
        targets(2, "ally", &[(1, [426, 211]), (3, [426, 211])]),
        dialog(2, "ally", &[[126, 211], [426, 211]]),
    ] {
        let mut battle = Battle::default();
        assert_eq!(next(&q, &mut battle, &hud(1)), Act(SkillChoiceOpen(1, 2)));
        assert!(matches!(next(&q, &mut battle, &bad), Stop(_)), "{bad:?}");
    }

    let mut battle = Battle::default();
    assert_eq!(next(&q, &mut battle, &hud(1)), Act(SkillChoiceOpen(1, 2)));
    assert_eq!(
        next(&q, &mut battle, &targets(2, "ally", &valid)),
        Act(SkillChoiceTarget("ally".into(), 3))
    );
    assert_eq!(
        next(&q, &mut battle, &targets(3, "another", &[(2, [236, 211])])),
        Act(SkillChoiceTarget("another".into(), 2))
    );
    assert!(matches!(
        next(&q, &mut battle, &targets(4, "ally", &valid)),
        Stop(_)
    ));

    let before = targets(2, "ally", &valid);
    let fresh = targets(3, "ally", &valid);
    let intent = SkillChoiceTarget("ally".into(), 3);
    let checked = guard(&before, &fresh, intent.clone()).unwrap();
    assert_eq!(checked.arguments(), &serde_json::json!({"x":512,"y":250}));
    assert!(guard(&before, &fresh, SkillChoiceTarget("ally".into(), 2)).is_err());
    assert!(guard(&before, &fresh, SkillChoicePick("ally".into(), 2)).is_err());
    let changed = targets(4, "ally", &[(1, [126, 211]), (3, [427, 211])]);
    assert!(guard(&before, &changed, intent).is_err());
    assert!(checked.verify_latest(&changed).is_err());
}

#[test]
fn sequence_never_replays_a_lingering_choice_and_requires_spent_skill() {
    let q = quest();
    let mut battle = Battle::default();
    assert_eq!(next(&q, &mut battle, &hud(1)), Act(SkillChoiceOpen(1, 2)));
    assert_eq!(next(&q, &mut battle, &hud(2)), Wait);
    let first = [[126, 211], [426, 211]];
    assert_eq!(
        next(&q, &mut battle, &dialog(3, "first", &first)),
        Act(SkillChoicePick("first".into(), 2))
    );
    assert_eq!(next(&q, &mut battle, &dialog(4, "first", &first)), Wait);
    let second = [[126, 211], [316, 211], [506, 211]];
    assert_eq!(
        next(&q, &mut battle, &dialog(5, "second", &second)),
        Act(SkillChoicePick("second".into(), 3))
    );
    assert_eq!(next(&q, &mut battle, &dialog(6, "second", &second)), Wait);
    assert_eq!(next(&q, &mut battle, &hud(7)), Wait);
    let mut spent = hud(8);
    spent.ready.clear();
    spent.spent = vec![2];
    assert_eq!(next(&q, &mut battle, &spent), Act(Attack));
}

#[test]
fn wrong_partial_unplanned_and_early_cooldown_screens_stop() {
    let q = quest();
    let valid = [[126, 211], [426, 211]];
    assert!(matches!(
        next(&q, &mut Battle::default(), &dialog(1, "first", &valid)),
        Stop(_)
    ));

    let mut changed = dialog(2, "first", &valid);
    changed.geometry.window = 2;
    let mut overlap = dialog(2, "first", &valid);
    overlap.screen_overlap = true;
    let mut spent = hud(2);
    spent.ready.clear();
    spent.spent = vec![2];
    for bad in [
        dialog(2, "second", &[[126, 211], [316, 211], [506, 211]]),
        dialog(2, "first", &[[126, 211]]),
        dialog(2, "first", &[[126, 211], [697, 211]]),
        changed,
        overlap,
        spent,
    ] {
        let mut battle = Battle::default();
        assert_eq!(next(&q, &mut battle, &hud(1)), Act(SkillChoiceOpen(1, 2)));
        assert!(matches!(next(&q, &mut battle, &bad), Stop(_)), "{bad:?}");
    }
}

#[test]
fn an_identified_victory_still_ends_battle_during_a_choice_skill() {
    let q = quest();
    let mut battle = Battle::default();
    assert_eq!(next(&q, &mut battle, &hud(1)), Act(SkillChoiceOpen(1, 2)));
    let mut victory = hud(2);
    victory.screen = "win".into();
    assert_eq!(next(&q, &mut battle, &victory), fgo::Decision::Done);
}

#[test]
fn each_choice_tap_rechecks_identity_and_options_in_a_fresh_frame() {
    let before = dialog(2, "first", &[[126, 211], [426, 211]]);
    let same = dialog(3, "first", &[[126, 211], [426, 211]]);
    let intent = SkillChoicePick("first".into(), 2);
    let checked = guard(&before, &same, intent.clone()).unwrap();
    assert_eq!(checked.arguments(), &serde_json::json!({"x":512,"y":250}));
    assert!(guard(&before, &same, SkillChoicePick("other".into(), 2)).is_err());
    assert!(guard(&before, &same, SkillChoicePick("first".into(), 3)).is_err());
    for bad in [
        dialog(4, "second", &[[126, 211], [426, 211]]),
        dialog(4, "first", &[[126, 211], [428, 211]]),
    ] {
        assert!(guard(&before, &bad, intent.clone()).is_err());
        assert!(checked.verify_latest(&bad).is_err());
    }
    let mut overlap = same;
    overlap.screen_overlap = true;
    let mut older_overlap = overlap.clone();
    older_overlap.id -= 1;
    assert!(guard(&older_overlap, &overlap, intent).is_err());
}

#[test]
fn yaml_rejects_unknown_incomplete_and_ambiguous_choice_steps() {
    for (config, actions) in [
        (
            HEAD.replace("mirrored: true", "mirrored: false"),
            ACTION.to_owned(),
        ),
        (
            HEAD.into(),
            ACTION.replace("dialog: first", "dialog: unknown"),
        ),
        (
            HEAD.into(),
            ACTION.replace("dialog: first, option: 2", "dialog: first, option: 3"),
        ),
        (
            HEAD.into(),
            ACTION.replace("dialog: second, option: 3", "dialog: first, option: 2"),
        ),
        (HEAD.into(), ACTION.replace("servant: 1", "servant: 4")),
        (HEAD.into(), format!("{{np: 1}}, {ACTION}")),
        (HEAD.replace("410, 205", "110, 205"), ACTION.into()),
        (HEAD.replace("410, 205", "690, 205"), ACTION.into()),
    ] {
        assert!(
            parse(&format!(
                "{config}turns: [{{wave: 1, actions: [{actions}]}}]"
            ))
            .is_err()
        );
    }
}

fn save_dialog(root: &Path, name: &str, markers: &[Vec<u8>]) {
    for (i, marker) in markers.iter().enumerate() {
        let suffix = if i == 0 {
            "title".into()
        } else {
            format!("option-{i}")
        };
        fs::write(
            root.join(format!("skill-choice-{name}-{suffix}.png")),
            png([32, 12], marker),
        )
        .unwrap();
    }
}

#[test]
fn saved_pixels_recognize_only_a_complete_registered_choice_layout() {
    let q = quest();
    let temp = fixture();
    let root = temp.path();
    let templates = root.join("templates");
    let first = [noise(1), noise(2), noise(3)];
    let second = [noise(4), noise(5), noise(6), noise(7)];
    assert!(resolve(&q, root).is_err());
    save_dialog(&templates, "first", &first);
    save_dialog(&templates, "second", &second);
    let cat = resolve(&q, root).unwrap();
    let (cat, _pin) = cat.pin(&q, root).unwrap();
    let mut vision = Vision::open().unwrap();
    let make_frame = |markers: usize| {
        marked_frame(
            markers as u64,
            [[200, 70], [110, 205], [410, 205]]
                .into_iter()
                .zip(first.iter().cloned())
                .take(markers),
        )
    };
    let partial = vision.observe(&make_frame(2), &cat).unwrap();
    assert_eq!(partial.screen, "skill_choice_uncertain");
    assert!(partial.skill_choice.is_none());
    let proof = vision.observe(&make_frame(3), &cat).unwrap();
    assert_eq!(proof.screen, "skill_choice");
    assert_eq!(proof.skill_choice.as_ref().unwrap().dialog, "first");
    assert_eq!(
        proof.skill_choice.unwrap().options,
        [[126, 211], [426, 211]]
    );

    let overlap_config = HEAD.replace(
        "second: {title: [200, 70, 32, 12], options: [[110, 205, 32, 12], [300, 205, 32, 12], [490, 205, 32, 12]]}",
        "second: {title: [200, 70, 32, 12], options: [[110, 205, 32, 12], [410, 205, 32, 12]]}",
    );
    let actions = ACTION.replace("dialog: second, option: 3", "dialog: second, option: 2");
    let overlap_quest = parse(&format!(
        "{overlap_config}turns: [{{wave: 1, actions: [{actions}]}}]"
    ))
    .unwrap();
    save_dialog(&templates, "second", &first);
    assert!(resolve(&overlap_quest, root).is_err());

    save_dialog(&templates, "first", &[noise(1), noise(2), noise(2)]);
    assert!(resolve(&q, root).is_err());
}

#[test]
fn registered_target_pixels_have_their_own_slot_and_overlapping_dialogs_stop() {
    let q = mixed_quest("{dialog: another, target: 2}, {dialog: second, option: 3}");
    let temp = fixture();
    let root = temp.path();
    let templates = root.join("templates");
    let header = noise(10);
    let target = noise(11);
    let options = [noise(4), noise(5), noise(6), noise(7)];
    save_dialog(&templates, "second", &options);
    fs::write(
        templates.join("skill-choice-another-title.png"),
        png([32, 12], &header),
    )
    .unwrap();
    let missing = resolve(&q, root).unwrap_err();
    assert!(format!("{missing:#}").contains("skill-choice-another-target-2.png"));
    fs::write(
        templates.join("skill-choice-another-target-2.png"),
        png([32, 12], &target),
    )
    .unwrap();
    let cat = resolve(&q, root).unwrap();
    let mut vision = Vision::open().unwrap();
    let target_marks = || [([200, 110], header.clone()), ([220, 205], target.clone())];
    let partial = vision
        .observe(&marked_frame(1, target_marks().into_iter().take(1)), &cat)
        .unwrap();
    assert_eq!(partial.screen, "skill_choice_uncertain");
    assert!(partial.skill_target.is_none());
    let proven = vision
        .observe(&marked_frame(2, target_marks().into_iter()), &cat)
        .unwrap();
    assert_eq!(
        proven.skill_target,
        Some(SkillTargetObservation {
            dialog: "another".into(),
            targets: [(2, [236, 211])].into(),
        }),
    );
    assert!(proven.skill_choice.is_none());
    let both = target_marks().into_iter().chain(
        [[200, 70], [110, 205], [300, 205], [490, 205]]
            .into_iter()
            .zip(options),
    );
    let overlap = vision.observe(&marked_frame(3, both), &cat).unwrap();
    assert_eq!(overlap.screen, "skill_choice_uncertain");
    assert!(overlap.skill_choice.is_none());
    assert!(overlap.skill_target.is_none());
}

#[test]
fn registered_single_ally_target_works_for_servant_and_master_and_refuses_a_moved_dialog() {
    use fgo::Intent::{MasterSkill, Skill};
    let temp = fixture();
    let title = noise(50);
    let target = noise(51);
    for (kind, mark) in [("title", &title), ("target-2", &target)] {
        fs::write(
            temp.path()
                .join(format!("templates/skill-choice-single-target-{kind}.png")),
            png([32, 12], mark),
        )
        .unwrap();
    }
    for (action, expected) in [
        ("{skill: {servant: 1, slot: 2, target: 2}}", Skill(1, 2)),
        ("{master_skill: {slot: 2, target: 2}}", MasterSkill(2)),
    ] {
        let text = format!(
            "{HEAD}  single-target: {{title: [200,110,32,12], targets: {{2: [220,205,32,12]}}}}\nturns: [{{wave: 1, actions: [{action}]}}]"
        );
        let q = parse(&text).unwrap();
        let cat = resolve(&q, temp.path()).unwrap();
        let mut v = Vision::open().unwrap();
        let mut modal = v
            .observe(
                &marked_frame(
                    2,
                    [([200, 110], title.clone()), ([220, 205], target.clone())].into_iter(),
                ),
                &cat,
            )
            .unwrap();
        let mut start = hud(1);
        let mut done = hud(4);
        if expected == MasterSkill(2) {
            start.master_open = Some(true);
            start.master_ready = vec![2];
            done.master_spent = vec![2];
        } else {
            done.ready.clear();
            done.spent = vec![2];
        }
        for moved in [true, false] {
            let mut s = Battle::default();
            assert_eq!(next(&q, &mut s, &start), Act(expected.clone()));
            modal.id = 2;
            if moved {
                let mut other = modal.clone();
                other.geometry.window += 1;
                assert!(matches!(next(&q, &mut s, &other), Stop(_)));
                continue;
            }
            assert_eq!(
                next(&q, &mut s, &modal),
                Act(SkillChoiceTarget("single-target".into(), 2))
            );
            modal.id += 1;
            assert_eq!(next(&q, &mut s, &modal), Wait);
            assert_eq!(next(&q, &mut s, &done), Act(Attack));
        }
        let missing = parse(&text.replace("single-target", "another")).unwrap();
        assert!(matches!(
            next(&missing, &mut Battle::default(), &start),
            Stop(_)
        ));
    }
}

#[test]
fn two_person_pixels_prove_left_and_right_for_servant_and_master_casts() {
    use fgo::Intent::MasterSkill;
    let tmp = fixture();
    let marks = [
        ([200, 110], noise(133)),
        ([240, 205], noise(134)),
        ([430, 205], noise(135)),
    ];
    for ((_, pixels), suffix) in marks.iter().zip(["title", "target-1", "target-2"]) {
        fs::write(
            tmp.path().join(format!(
                "templates/skill-choice-single-target-two-{suffix}.png"
            )),
            png([32, 12], pixels),
        )
        .unwrap();
    }
    for (action, start, expected, button) in [
        (
            "{skill_choice: {servant: 1, slot: 2, choices: [{dialog: single-target-two, side: left}]}}",
            hud(1),
            SkillChoiceOpen(1, 2),
            1,
        ),
        (
            "{master_skill: {slot: 2, choice: {dialog: single-target-two, side: right}}}",
            Observation {
                master_open: Some(true),
                master_ready: vec![2],
                ..hud(1)
            },
            MasterSkill(2),
            2,
        ),
    ] {
        let q = parse(&format!("{HEAD}  single-target-two: {{title: [200,110,32,12], two_targets: [[240,205,32,12], [430,205,32,12]]}}\nturns: [{{wave: 1, actions: [{action}]}}]")).unwrap();
        let cat = resolve(&q, tmp.path()).unwrap();
        let mut vision = Vision::open().unwrap();
        let complete = |id| marked_frame(id, marks.clone().into_iter());
        let modal = vision.observe(&complete(2), &cat).unwrap();
        let missing = marked_frame(3, marks.clone().into_iter().take(2));
        let partial = vision.observe(&missing, &cat).unwrap();
        assert_eq!(partial.screen, "skill_choice_uncertain");
        assert!(partial.skill_target.is_none());
        let mut battle = Battle::default();
        assert_eq!(next(&q, &mut battle, &start), Act(expected));
        let input = SkillChoiceTarget("single-target-two".into(), button);
        assert_eq!(next(&q, &mut battle, &modal), Act(input.clone()));
        assert!(guard(&modal, &partial, input.clone()).is_err());
        let latest = vision.observe(&complete(4), &cat).unwrap();
        let checked = guard(&modal, &latest, input).unwrap();
        assert_eq!(
            checked.arguments()["x"],
            if button == 1 { 342 } else { 532 }
        );
        assert_eq!(next(&q, &mut battle, &latest), Wait);
    }
}

#[test]
fn compacted_target_requires_two_proven_members_and_the_requested_slot() {
    use fgo::Intent::Skill;
    let q = parse(&format!("{HEAD}  single-target: {{title: [200,110,32,12], targets: {{2: [320,205,32,12]}}}}\n  single-target-two: {{title: [200,110,32,12], two_targets: [[240,205,32,12], [430,205,32,12]]}}\nturns: [{{wave: 1, actions: [{{skill: {{servant: 1, slot: 2, target: 2}}}}]}}]")).unwrap();
    for (ready, expected) in [
        (vec![2, 4], Some(2)),
        (vec![2], None),
        (vec![2, 7], None),
        (vec![2, 4, 7], None),
    ] {
        let mut battle = Battle::default();
        let start = Observation { ready, ..hud(1) };
        assert_eq!(next(&q, &mut battle, &start), Act(Skill(1, 2)));
        let modal = targets(2, "single-target-two", &[(1, [256, 211]), (2, [446, 211])]);
        let decision = next(&q, &mut battle, &modal);
        if let Some(button) = expected {
            assert_eq!(
                decision,
                Act(SkillChoiceTarget("single-target-two".into(), button))
            );
            assert_eq!(next(&q, &mut battle, &Observation { id: 3, ..modal }), Wait);
        } else {
            assert!(matches!(decision, Stop(_)));
        }
    }
}

#[test]
fn single_target_templates_are_loaded_only_for_active_party_actions() {
    let tmp = fixture();
    let root = tmp.path();
    fs::create_dir(root.join("picked")).unwrap();
    fs::write(root.join("catalog.json"),r#"{"parties":{"p":"party.png","a":"party.png","b":"party.png"},"servants":{"one":["x"],"two":["y"]},"party_templates":{"a":"picked"}}"#).unwrap();
    let yaml=HEAD.replace("support: {}",r#"confirm_departure: true
support:
  routes:
    - {label: one, servant: one, party: a, min_level: 90, min_np_level: 1, actions: [{skill: {servant: 1, slot: 2, target: 2}}]}
    - {label: two, servant: two, party: b, min_level: 90, min_np_level: 1, actions: [{np: 1}]}"#);
    let q=parse(&format!("{yaml}  single-target: {{title: [200,110,32,12], targets: {{2: [220,205,32,12]}}}}\nturns: [{{wave: 1, actions: []}}]")).unwrap();
    let error = resolve(&q, root).unwrap_err();
    assert!(
        format!("{error:#}").contains("picked/skill-choice-single-target-title.png"),
        "{error:#}"
    );
    for (kind, mark) in [("title", noise(60)), ("target-2", noise(61))] {
        fs::write(
            root.join(format!("picked/skill-choice-single-target-{kind}.png")),
            png([32, 12], &mark),
        )
        .unwrap();
    }
    let catalog = resolve(&q, root).unwrap();
    catalog.pin(&q, root).unwrap();
}

#[test]
fn automatic_targets_need_a_registered_dialog_even_without_manual_actions() {
    let tmp = fixture();
    let q = parse(&format!("{HEAD}  single-target: {{title: [200,110,32,12], targets: {{1: [220,205,32,12]}}}}\nturns: [{{wave: 1, actions: [], if_enemies_remain: {{max_turns: 1, auto_casts: {{skills: [{{skill: {{servant: 2, slot: 3, target: 1}}}}]}}}}}}]")).unwrap();
    let error = resolve(&q, tmp.path()).unwrap_err();
    assert!(
        format!("{error:#}").contains("skill-choice-single-target-title.png"),
        "{error:#}"
    );
}

#[test]
fn only_transforming_parties_need_both_form_assets_including_later_routes() {
    let tmp = fixture();
    let root = tmp.path();
    fs::create_dir(root.join("picked")).unwrap();
    fs::write(root.join("catalog.json"),r#"{"parties":{"p":"party.png","a":"party.png","b":"party.png"},"servants":{"one":["x"],"two":["y"]},"party_templates":{"a":"picked"}}"#).unwrap();
    let q=parse(r#"version: 1
quest: q
party: p
runs: 1
mirrored: true
confirm_departure: true
transformation_forms: {1: {area: [120,110,32,12], np_colors: [Arts,Buster]}}
support:
  routes:
    - {label: normal, servant: one, party: a, min_level: 100, min_np_level: 5, actions: [{np: 1}]}
    - {label: change, servant: one, party: a, min_level: 90, min_np_level: 1, actions: [{transform: {servant: 1, slot: 2}}, {np: 1}]}
    - {label: other, servant: two, party: b, min_level: 90, min_np_level: 1, actions: [{np: 1}]}
turns: [{wave: 1, actions: []}]"#).unwrap();
    let error = resolve(&q, root).unwrap_err();
    assert!(
        format!("{error:#}").contains("picked/details-form-1-1.png"),
        "{error:#}"
    );
    for id in [1, 2] {
        fs::write(
            root.join(format!("picked/details-form-1-{id}.png")),
            png([32, 12], &noise(id)),
        )
        .unwrap();
    }
    let (mut cat, _pin) = resolve(&q, root).unwrap().pin(&q, root).unwrap();
    assert!(cat.transformation_forms.is_empty());
    for (party, expected) in [("a", 1), ("b", 0), ("a", 1)] {
        cat.select_battle(party).unwrap();
        assert_eq!(cat.transformation_forms.len(), expected);
    }
}

#[test]
fn master_option_waits_for_registered_choice_and_cooldown_without_replay() {
    use fgo::Intent::MasterSkill;
    let yaml = format!(
        "{HEAD}turns: [{{wave: 1, actions: [{{master_skill: {{slot: 2, choice: {{dialog: first, option: 2, option_count: 2}}}}}}]}}]"
    );
    let q = parse(&yaml).unwrap();
    for invalid in [
        "target: 1, choice:",
        "order_change: {front: 1, back: 4}, choice:",
    ] {
        assert!(parse(&yaml.replace("slot: 2, choice:", &format!("slot: 3, {invalid}"))).is_err());
    }
    assert!(parse(&yaml.replace("option_count: 2", "option_count: 3")).is_err());
    let mut start = hud(1);
    start.master_open = Some(true);
    start.master_ready = vec![2];
    let mut s = Battle::default();
    assert_eq!(next(&q, &mut s, &start), Act(MasterSkill(2)));
    start.id += 1;
    assert_eq!(next(&q, &mut s, &start), Wait);
    let mut picker = dialog(3, "first", &[[126, 211], [426, 211]]);
    assert_eq!(
        next(&q, &mut s, &picker),
        Act(SkillChoicePick("first".into(), 2))
    );
    picker.id += 1;
    assert_eq!(next(&q, &mut s, &picker), Wait);
    let mut done = hud(5);
    done.master_spent = vec![2];
    assert_eq!(next(&q, &mut s, &done), Act(Attack));

    let mut s = Battle::default();
    assert_eq!(next(&q, &mut s, &start), Act(MasterSkill(2)));
    picker.geometry.window += 1;
    assert!(matches!(next(&q, &mut s, &picker), Stop(_)));
}

#[test]
fn transform_choice_requires_the_dialog_then_two_matching_changed_faces() {
    let yaml = format!(
        "{HEAD}turns: [{{wave: 1, actions: [{{skill_choice: {{servant: 1, slot: 2, transform: true, choices: [{{dialog: first, option: 2}}]}}}}]}}]"
    );
    assert!(parse(&yaml).is_err());
    let q = parse(&format!(
        "{yaml}\ntransformation_forms: {{1: {{area: [90,221,50,42], np_colors: [Arts,Buster]}}}}"
    ))
    .unwrap();
    let mut s = Battle::default();
    assert!(matches!(next(&q, &mut s, &hud(1)), Stop(_)));
    for changed in [true, false] {
        let mut s = Battle::default();
        let mut before = hud(1);
        before.forms[0] = Some(0);
        assert_eq!(next(&q, &mut s, &before), Act(SkillChoiceOpen(1, 2)));
        assert_eq!(
            next(&q, &mut s, &dialog(2, "first", &[[126, 211], [426, 211]])),
            Act(SkillChoicePick("first".into(), 2))
        );
        let mut after = hud(3);
        after.ready.clear();
        after.spent = vec![2];
        after.forms[0] = Some(0);
        assert_eq!(next(&q, &mut s, &after), Wait);
        after.id += 1;
        after.forms[0] = Some(1);
        assert_eq!(next(&q, &mut s, &after), Wait);
        after.id += 1;
        if changed {
            assert_eq!(next(&q, &mut s, &after), Act(Attack));
        } else {
            after.forms[0] = Some(0);
            assert!(matches!(next(&q, &mut s, &after), Stop(_)));
        }
    }
}

#[test]
fn solo_target_needs_a_unique_modal_and_the_same_surviving_slot() {
    use fgo::Intent::Skill;
    let temp = fixture();
    for (name, seed) in [("single-target", 60), ("single-target-one", 65)] {
        let button = if name == "single-target" { 1 } else { 2 };
        for (kind, data) in [
            ("title".to_owned(), noise(seed)),
            (format!("target-{button}"), noise(seed + 1)),
        ] {
            fs::write(
                temp.path()
                    .join(format!("templates/skill-choice-{name}-{kind}.png")),
                png([32, 12], &data),
            )
            .unwrap();
        }
    }
    let text = format!(
        "{HEAD}  single-target: {{title: [200,110,32,12], targets: {{1: [220,205,32,12]}}}}\n  single-target-one: {{title: [200,110,32,12], targets: {{2: [330,205,32,12]}}}}\nturns: [{{wave: 1, actions: [{{skill: {{servant: 1, slot: 2, target: 1}}}}]}}]"
    );
    let q = parse(&text).unwrap();
    let cat = resolve(&q, temp.path()).unwrap();
    let mut v = Vision::open().unwrap();
    let modal = v
        .observe(
            &marked_frame(
                2,
                [([200, 110], noise(65)), ([330, 205], noise(66))].into_iter(),
            ),
            &cat,
        )
        .unwrap();
    assert_eq!(
        modal.skill_target.as_ref().unwrap().dialog,
        "single-target-one"
    );
    for extra in [false, true] {
        let mut battle = Battle::default();
        let mut start = hud(1);
        if extra {
            start.spent.push(8);
        }
        assert_eq!(next(&q, &mut battle, &start), Act(Skill(1, 2)));
        let decision = next(&q, &mut battle, &modal);
        if extra {
            assert!(matches!(decision, Stop(_)));
            continue;
        }
        let action = SkillChoiceTarget("single-target-one".into(), 2);
        assert_eq!(decision, Act(action.clone()));
        let latest = Observation {
            id: 3,
            ..modal.clone()
        };
        assert!(guard(&modal, &latest, action).is_ok());
        assert_eq!(next(&q, &mut battle, &latest), Wait);
    }
    let other = parse(
        &text
            .replace("target: 1", "target: 3")
            .replace("1: [220", "3: [220"),
    )
    .unwrap();
    let mut state = Battle::default();
    assert_eq!(next(&other, &mut state, &hud(1)), Act(Skill(1, 2)));
    assert!(matches!(next(&other, &mut state, &modal), Stop(_)));
    assert!(parse(&text.replace("2: [330", "1: [330")).is_err());
}

#[test]
fn ordinary_target_picker_rereads_uncertain_frames_without_replaying_input() {
    let q = parse(&format!("{HEAD}  single-target: {{title: [200,110,32,12], targets: {{2: [220,205,32,12]}}}}\nturns: [{{wave: 1, actions: [{{skill: {{servant: 1, slot: 2, target: 2}}}}]}}]")).unwrap();
    let open = Act(fgo::Intent::Skill(1, 2));
    let uncertain = |id| {
        let mut o = hud(id);
        o.screen = "skill_choice_uncertain".into();
        o.wave = None;
        o.turn = None;
        o
    };
    let target = |id| targets(id, "single-target", &[(2, [236, 211])]);

    let mut b = Battle::default();
    assert_eq!(next(&q, &mut b, &hud(1)), open);
    assert_eq!(next(&q, &mut b, &uncertain(2)), Wait);
    assert_eq!(next(&q, &mut b, &uncertain(3)), Wait);
    assert_eq!(
        next(&q, &mut b, &target(4)),
        Act(SkillChoiceTarget("single-target".into(), 2))
    );
    assert_eq!(next(&q, &mut b, &target(5)), Wait);
    assert!(matches!(next(&q, &mut b, &uncertain(6)), Stop(_)));

    let mut b = Battle::default();
    assert_eq!(next(&q, &mut b, &hud(1)), open);
    assert_eq!(next(&q, &mut b, &uncertain(2)), Wait);
    assert_eq!(next(&q, &mut b, &uncertain(3)), Wait);
    assert!(matches!(next(&q, &mut b, &uncertain(4)), Stop(_)));

    let mut b = Battle::default();
    assert_eq!(next(&q, &mut b, &hud(1)), open);
    let mut different_window = uncertain(2);
    different_window.geometry.window += 1;
    assert!(matches!(next(&q, &mut b, &different_window), Stop(_)));
}
