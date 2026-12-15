use fgo::{
    Decision::{Act, Stop, Wait},
    Intent::*,
    battle::{Battle, next},
    config::{Quest, parse},
    vision::Observation,
};

const DOC: &str = r#"version: 1
quest: example
party: p
runs: 1
mirrored: true
support: {}
timing: {servant_details_wait_ms: 700}
servant_details:
  open: [[34,368,82,12],[207,368,82,12],[378,368,82,12]]
  identity: [300,40,82,12]
  close: [595,220,24,24]
  tab: [112,50,25,20]
  info: [112,50,25,20]
  face: [142,150]
turns: [{wave: 1, actions: []}]
"#;
fn observation(id: u64, screen: &str, n: u8) -> Observation {
    Observation {
        id,
        screen: screen.into(),
        turn: Some(1),
        wave: Some(1),
        master_open: Some(false),
        detail_slot: Some(n),
        detail_button: Some([25, 30]),
        detail_pixels: if screen == "detail_info" {
            vec![8; 23 * 25]
        } else {
            vec![]
        },
        ..Default::default()
    }
}
fn start() -> (Quest, Battle) {
    let q = parse(DOC).unwrap();
    let mut b = Battle::default();
    assert_eq!(
        next(&q, &mut b, &observation(1, "battle", 1)),
        Act(DetailOpen(1))
    );
    (q, b)
}
#[test]
fn input_is_never_repeated_during_open_tab_or_close() {
    let (q, mut b) = start();
    for (id, screen, expected) in [
        (2, "battle", Wait),
        (3, "detail_tab", Act(DetailInfo(1))),
        (4, "detail_tab", Wait),
        (5, "detail_info", Act(DetailClose(1))),
        (6, "detail_info", Wait),
    ] {
        assert_eq!(next(&q, &mut b, &observation(id, screen, 1)), expected);
    }
    assert_eq!(
        next(&q, &mut b, &observation(7, "battle", 2)),
        Act(DetailOpen(2))
    );
    assert_eq!(
        next(&q, &mut b, &observation(8, "detail_info", 2)),
        Act(DetailClose(2))
    );
    assert!(matches!(
        next(&q, &mut b, &observation(9, "battle", 1)),
        Stop(_)
    ));
}
#[test]
fn refuses_wrong_actor_moved_window_blurred_or_missing_face() {
    let mut moved = observation(2, "detail_info", 1);
    moved.geometry.window = 2;
    let mut incomplete = observation(2, "detail_info", 1);
    incomplete.detail_pixels.pop();
    for seen in [
        observation(2, "detail_tab", 2),
        observation(2, "detail_info", 3),
        moved,
        incomplete,
    ] {
        let (q, mut b) = start();
        assert!(matches!(next(&q, &mut b, &seen), Stop(_)));
    }
}
#[test]
fn wait_and_registration_require_supported_geometry() {
    assert_eq!(parse(DOC).unwrap().timing.servant_details_wait_ms, 700);
    for bad in [
        DOC.replace("700", "5001"),
        DOC.replace("mirrored: true", "mirrored: false"),
        DOC.replace("[142,150]", "[700,200]"),
        DOC.replace("207,368", "35,368"),
    ] {
        assert!(parse(&bad).is_err());
    }
}
