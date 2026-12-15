use fgo::{
    Decision::{Act, Stop, Wait},
    Intent::{Attack, SkillChoiceOpen, SkillChoicePick},
    battle::{Battle, next},
    catalog::resolve,
    config::{Quest, parse},
    mirror::{Geometry, guard},
    vision::{Frame, Observation, SkillChoiceObservation, Vision},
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

fn noise(seed: u32) -> Vec<u8> {
    let mut rng = seed;
    (0..32 * 12)
        .map(|_| {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            (rng >> 24) as u8
        })
        .collect()
}

fn png(size: [usize; 2], pixels: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, size[0] as u32, size[1] as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(pixels)
        .unwrap();
    data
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
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let templates = root.join("templates");
    fs::create_dir(&templates).unwrap();
    fs::write(
        root.join("catalog.json"),
        r#"{"parties":{"p":"party.png"}}"#,
    )
    .unwrap();
    fs::write(root.join("party.png"), b"fixture").unwrap();
    fs::write(
        templates.join("preview.json"),
        r#"{"size":[868,440],"viewport":[98,39,697,392],"battle":{"skills":43,"master":117,"cards":86}}"#,
    )
    .unwrap();
    let first = [noise(1), noise(2), noise(3)];
    let second = [noise(4), noise(5), noise(6), noise(7)];
    assert!(resolve(&q, root).is_err());
    save_dialog(&templates, "first", &first);
    save_dialog(&templates, "second", &second);
    let cat = resolve(&q, root).unwrap();
    let (cat, _pin) = cat.pin(&q, root).unwrap();
    let mut vision = Vision::open().unwrap();
    let make_frame = |markers: usize| {
        let mut pixels = vec![41; 868 * 440];
        for ([x, y], mark) in [[200, 70], [110, 205], [410, 205]]
            .into_iter()
            .zip(&first)
            .take(markers)
        {
            for (row, line) in mark.chunks_exact(32).enumerate() {
                let i = (39 + y + row) * 868 + 86 + x;
                pixels[i..i + 32].copy_from_slice(line);
            }
        }
        Frame {
            id: markers as u64,
            png: png([868, 440], &pixels),
            geometry: Geometry {
                window: 1,
                pixels: [868, 440],
                points_size: [868, 440],
                ..Default::default()
            },
        }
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
    let overlap_catalog = resolve(&overlap_quest, root).unwrap();
    let overlap = vision.observe(&make_frame(3), &overlap_catalog).unwrap();
    assert_eq!(overlap.screen, "skill_choice_uncertain");
    assert!(overlap.skill_choice.is_none());

    save_dialog(&templates, "first", &[noise(1), noise(2), noise(2)]);
    assert!(resolve(&q, root).is_err());
}
