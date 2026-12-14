use fgo::{catalog::resolve, config::parse};
#[test]
fn check_is_local() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let q = parse(include_str!("../examples/quest.yaml")).unwrap();
    assert!(resolve(&q, root).is_err());
    std::fs::write(root.join("catalog.json"),r#"{"servants":{"アルトリア・キャスター":["きみをいだく希望の星"]},"ces":{"カルデア・ティータイム":48},"parties":{"周回編成A":"party.png"}}"#).unwrap();
    assert!(resolve(&q, root).is_err());
    std::fs::write(root.join("party.png"), b"image").unwrap();
    let c = resolve(&q, root).unwrap();
    assert_eq!(c.ce, Some(48));
    assert_eq!(c.nps.len(), 1);
    let summary = c.summary(&q);
    assert!(
        summary.contains("Unlimited")
            && summary.find("Bronze=10").unwrap() < summary.find("Gold=2").unwrap()
    );
}

#[test]
fn preflight_lists_every_missing_template() {
    let tmp = tempfile::tempdir().unwrap();
    let q = parse(include_str!("../examples/quest.yaml")).unwrap();
    let cat = fgo::catalog::Catalog {
        ce: Some(42),
        templates: tmp.path().into(),
        party: tmp.path().join("team.png"),
        ..Default::default()
    };
    let err = cat.preflight(&q).unwrap_err().to_string();
    for file in [
        "ready-4.png",
        "spent-5.png",
        "friend.png",
        "team.png",
        "ce-42.png",
        "target.png",
        "selected-2.png",
        "np-1.png",
        "confirm-gold-one.png",
        "counts.json",
    ] {
        assert!(err.contains(file), "{err}");
    }
    assert!(!err.contains("item-silver"));
}

#[test]
fn pinned_templates_do_not_follow_replacements() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let q = parse(
        "version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 1\nturns: [{wave: 1, actions: []}]",
    )
    .unwrap();
    std::fs::write(root.join("catalog.json"), r#"{"parties":{"p":"p.png"}}"#).unwrap();
    std::fs::create_dir(root.join("templates")).unwrap();
    let image = root.join("templates").join("target.png");
    std::fs::write(&image, b"old").unwrap();
    std::fs::write(root.join("p.png"), b"party").unwrap();
    let cat = resolve(&q, root).unwrap();
    let (pinned, _keep) = cat.pin(&q, root).unwrap();
    std::fs::write(&image, b"new").unwrap();
    assert_eq!(
        std::fs::read(pinned.templates.join("target.png")).unwrap(),
        b"old"
    );
    assert!(cat.pin(&q, root).is_err());
}
