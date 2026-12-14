use fgo::{catalog::Catalog, vision::*};
#[test]
fn reject_wrong_id() {
    assert!(reply(8, r#"{"id":7,"screen":"support","rows":[]}"#).is_err());
    assert!(reply(8, r#"{"id":8,"error":"bad image"}"#).is_err());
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
