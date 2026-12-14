use fgo::{Intent, mirror::*, vision::*};
fn geometry() -> Geometry {
    let f: serde_json::Value = serde_json::from_str(include_str!("data/mcp.json")).unwrap();
    let mut g = Geometry::parse(
        f["status"].as_str().unwrap(),
        f["summary"].as_str().unwrap(),
        42,
    )
    .unwrap();
    g.rect = [120, 0, 2160, 1200];
    g
}
#[test]
fn retina_once() {
    let g = geometry();
    assert_eq!(g.points([0.25, 0.5]).unwrap(), [330, 300]);
    assert!(g.points([-1., 0.5]).is_err());
}
#[test]
fn stale_capture() {
    let a = Observation {
        id: 1,
        screen: "support".into(),
        geometry: geometry(),
        rows: vec![Row {
            y: 0.4,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut b = a.clone();
    assert!(guard(&a, &b, Intent::Pick(0)).is_err());
    b.id = 2;
    let tap = guard(&a, &b, Intent::Pick(0)).unwrap();
    assert_eq!(tap.method(), "tap");
    assert!(tap.arguments().get("image_size").is_none());
    let swipe = guard(&a, &b, Intent::Scroll).unwrap();
    assert_eq!(swipe.arguments()["expect_change"], true);
    for i in 0..6 {
        let mut changed = b.clone();
        match i {
            0 => changed.geometry.window += 1,
            1 => changed.geometry.origin[0] += 1,
            2 => changed.geometry.pixels[1] += 1,
            3 => changed.geometry.rect[0] += 1,
            4 => changed.rows[0].y += 0.2,
            _ => changed.screen = "unknown".into(),
        }
        assert!(guard(&a, &changed, Intent::Pick(0)).is_err());
    }
    for status in [
        "Paused — locked",
        "Not running",
        "Connected — mirroring active (window: 600x1200 pt, pos=(12,50), portrait)",
    ] {
        assert!(Geometry::parse(status, "", 42).is_err())
    }
}
#[test]
fn mock_transport_has_one_send() {
    let mut sent = Vec::new();
    let before = Observation {
        id: 10,
        screen: "support".into(),
        geometry: geometry(),
        ..Default::default()
    };
    let mut after = before.clone();
    after.id += 1;
    let approved = guard(&before, &after, Intent::Scroll).unwrap();
    let err = approved.deliver(|name, args| {
        sent.push((name.to_string(), args));
        anyhow::bail!("response lost")
    });
    assert!(err.is_err());
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "swipe");
    assert_eq!(sent[0].1["from_y"], 486);
    assert_eq!(sent[0].1["expect_change"], true);
}

#[test]
fn final_frame_must_match_before_send() {
    let a = Observation {
        id: 1,
        screen: "support".into(),
        geometry: geometry(),
        rows: vec![Row {
            y: 0.4,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut b = a.clone();
    b.id += 1;
    let checked = guard(&a, &b, Intent::Pick(0)).unwrap();
    assert!(checked.verify_latest(&b).is_err());
    b.id += 1;
    assert!(checked.verify_latest(&b).is_ok());
    for i in 0..4 {
        let mut changed = b.clone();
        match i {
            0 => changed.geometry.rect[0] += 5,
            1 => changed.geometry.pixels[0] *= 2,
            2 => changed.screen = "party".into(),
            _ => changed.rows[0].fingerprint = Some("different player".into()),
        }
        assert!(checked.verify_latest(&changed).is_err());
    }
}
