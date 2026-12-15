use fgo::{
    Decision::{Act, Stop, Wait},
    Intent,
    battle::{Battle, next},
    config::{Color::*, parse},
    vision::{CaptureOrigins, Observation},
};
const QUEST: &str = "version: 1
quest: test
runs: 1
party: p
support: {}
mirrored: true
transformation_forms:
  2: {area: [232,190,42,26], np_colors: [Arts,Buster]}
turns: [{wave: 1, actions: [{transform: {servant: 2, slot: 3}}, {np: 2}]}]";
fn hud(id: u64, form: Option<u8>, spent: bool) -> Observation {
    Observation {
        id,
        screen: "battle".into(),
        wave: Some(1),
        turn: Some(1),
        master_open: Some(false),
        capture_origins: Some(CaptureOrigins {
            skills: 43,
            master: 117,
            cards: 86,
        }),
        forms: [None, form, None],
        spent: if spent { vec![6] } else { vec![] },
        ready: if spent { vec![] } else { vec![6] },
        ..Default::default()
    }
}
#[test]
fn waiting_for_a_changed_portrait_and_cooldown_never_recasts() {
    let q = parse(QUEST).unwrap();
    for (before, after, color) in [(0, 1, Buster), (1, 0, Arts)] {
        for observed in [Some(Arts), Some(Buster), None] {
            let mut s = Battle::default();
            assert_eq!(
                next(&q, &mut s, &hud(1, Some(before), false)),
                Act(Intent::Skill(2, 3))
            );
            for frame in [
                hud(2, Some(before), true),
                hud(3, None, true),
                hud(4, Some(after), false),
                hud(5, Some(after), true),
            ] {
                assert_eq!(next(&q, &mut s, &frame), Wait);
            }
            assert_eq!(
                next(&q, &mut s, &hud(6, Some(after), true)),
                Act(Intent::Attack)
            );
            let hand = Observation {
                id: 7,
                screen: "cards".into(),
                cards: [Some(Quick); 5],
                nps: vec![2],
                np_colors: [None, observed, None],
                ..Default::default()
            };
            let choice = next(&q, &mut s, &hand);
            if observed == Some(color) {
                assert_eq!(choice, Act(Intent::Np(2)))
            } else {
                assert!(matches!(choice, Stop(_)))
            }
        }
    }
}
#[test]
fn ambiguous_form_or_changed_view_never_advances() {
    let q = parse(QUEST).unwrap();
    assert!(matches!(
        next(&q, &mut Battle::default(), &hud(1, None, false)),
        Stop(_)
    ));
    let mut moved = hud(3, Some(1), true);
    moved.geometry.window = 3;
    for changed in [
        moved,
        hud(3, Some(0), true),
        hud(3, None, true),
        hud(3, Some(1), false),
    ] {
        let mut s = Battle::default();
        assert_eq!(
            next(&q, &mut s, &hud(1, Some(0), false)),
            Act(Intent::Skill(2, 3))
        );
        assert_eq!(next(&q, &mut s, &hud(2, Some(1), true)), Wait);
        assert!(matches!(next(&q, &mut s, &changed), Stop(_)));
    }
}
#[test]
fn requires_an_in_bounds_mirrored_pair_for_the_same_slot() {
    for (key, bad) in [
        ("232", "698"),
        ("  2:", "  3:"),
        ("slot: 3", "slot: 3, target: 1"),
        ("Arts,Buster", "Arts"),
        ("true", "false"),
    ] {
        assert!(parse(&QUEST.replace(key, bad)).is_err(), "{key}");
    }
}
