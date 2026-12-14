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
