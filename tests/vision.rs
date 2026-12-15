use fgo::{catalog::Catalog, vision::*};
#[test]
fn cancelled_frame_never_returns_an_observation() {
    let mut v = Vision::with_cancel(std::sync::Arc::new(true.into())).unwrap();
    assert_eq!(
        v.observe(&Frame::default(), &Catalog::default())
            .unwrap_err()
            .to_string(),
        "手動停止"
    );
}

#[test]
fn mismatched_window_never_returns_an_observation() {
    let mut frame = Frame::default();
    frame.geometry.pixels = [868, 440];
    frame.png = std::fs::read(
        ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/support/jp_select.png",
    )
    .unwrap();
    let err = Vision::open()
        .unwrap()
        .observe(&frame, &Catalog::default())
        .unwrap_err();
    assert!(err.to_string().contains("mismatched window"));
}
#[test]
fn observe_saved() {
    let mut v = Vision::open().unwrap();
    let mut frame = Frame::default();
    let c = Catalog::default();
    assert!(v.observe(&frame, &c).is_err());
    frame.id = 1;
    frame.png = std::fs::read(
        ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/support/jp_select.png",
    )
    .unwrap();
    let obs = v.observe(&frame, &c).unwrap();
    assert_eq!(obs.screen, "support");
    assert_eq!(obs.rows[0].skills, [Some(10); 3]);
}

#[test]
fn grand_saved_rows_reach_the_rust_selector() {
    use fgo::{
        config::parse,
        support::{Choice, Search, choose},
    };
    let mut q = parse(
        "version: 1
quest: saved
party: test
runs: 1
support:
  servant: 謎の代行者C.I.E.L
  ce: 黒の聖杯
  mlb: true
  grand: true
  max_ascended: true
  min_np_level: 5
  min_grand_score: 16
  min_skills: [10,10,10]
  reward_ce: ティータイム
  reward_mlb: true
turns: [{wave: 1, actions: []}]",
    )
    .unwrap();
    let root = tempfile::tempdir().unwrap();
    let base = std::path::Path::new(".local/upstream/mash/sidecar/cv-code/tests/test_data");
    let templates = root.path().join("templates");
    std::fs::create_dir(&templates).unwrap();
    for id in [48, 910] {
        std::fs::copy(
            base.join(format!("support/ce_{id}_card.png")),
            templates.join(format!("ce-{id}.png")),
        )
        .unwrap();
    }
    std::fs::write(root.path().join("catalog.json"),r#"{"servants":{"謎の代行者C.I.E.L":["第七聖典・断罪死"]},"ces":{"黒の聖杯":48,"ティータイム":910},"parties":{"test":"party.png"}}"#).unwrap();
    let png = base.join("screenshots/support/jp_score_grand_31_16_0_16.png");
    std::fs::copy(&png, root.path().join("party.png")).unwrap();
    let c = fgo::catalog::resolve(&q, root.path()).unwrap();
    let (pinned, _keep) = c.pin(&q, root.path()).unwrap();
    let frame = Frame {
        id: 1,
        png: std::fs::read(png).unwrap(),
        ..Default::default()
    };
    let obs = Vision::open().unwrap().observe(&frame, &pinned).unwrap();
    assert_eq!(obs.screen, "support");
    assert_eq!(obs.rows.len(), 2);
    let mut search = Search {
        ce: c.ce,
        ..Default::default()
    };
    assert_eq!(choose(&obs.rows, &q, &mut search), Choice::Pick(1));
    // The reward CE must not count as the equipped CE, even when both are in the catalog.
    let alternative = parse(
        "version: 1
quest: saved
party: test
runs: 1
confirm_departure: true
support:
  servant: 謎の代行者C.I.E.L
  grand: true
  max_ascended: true
  routes:
    - {label: tea, min_level: 1, min_np_level: 1, mlb_ce: ティータイム}
    - {label: grail, min_level: 1, min_np_level: 1, mlb_ce: 黒の聖杯}
turns: [{wave: 1, actions: []}]",
    )
    .unwrap();
    let cat = fgo::catalog::resolve(&alternative, root.path()).unwrap();
    let mut reader = Vision::open().unwrap();
    assert_eq!(cat.ce, None);
    let rows = reader.observe(&frame, &cat).unwrap().rows;
    let row = rows
        .iter()
        .find(|r| r.route_ce.as_deref() == Some("黒の聖杯"))
        .unwrap();
    assert_eq!(fgo::support::route(row, &alternative, None), Some(1));
    let mut missing = row.clone();
    missing.route_ce = None;
    assert_eq!(fgo::support::route(&missing, &alternative, Some(48)), None);
    missing.route_ce = Some("黒の聖杯".into());
    missing.mlb = None;
    assert_eq!(fgo::support::route(&missing, &alternative, None), None);
    std::fs::copy(templates.join("ce-48.png"), templates.join("ce-910.png")).unwrap();
    assert!(reader.observe(&frame, &cat).is_err());
    q.support.min_class_score = Some(1);
    assert_eq!(choose(&obs.rows, &q, &mut search), Choice::Scroll);
}
