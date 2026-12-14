use fgo::config::*;
const EX: &str = include_str!("../examples/quest.yaml");
#[test]
fn example_defaults() {
    let q = parse(EX).unwrap();
    assert_eq!(q.turns.len(), 3);
    assert_eq!(q.support.min_skills, [Some(10), Some(10), Some(8)]);
    let q=parse("version: 1\nquest: x\nparty: p\nruns: 2\nsupport: {}\nturns: [{wave: 1, actions: []}, {wave: 1, actions: []}]").unwrap();
    assert_eq!(q.support.max_refreshes, 3);
    assert!(q.apples.is_empty());
    assert_eq!(q.card_priority, [Color::Arts, Color::Buster, Color::Quick]);
}
#[test]
fn reject_invalid() {
    for (a, b) in [
        ("version: 1", "version: 1\nversion: 1"),
        ("quest:", "z:"),
        ("party: 周回編成A", ""),
        ("unlimited", "0"),
        ("bronze", "gold"),
        ("limit: 10", "limit: -1"),
        ("bronze", "rainbow"),
        ("wave: 2", "wave: 4"),
        ("wave: 2", "wave: 1"),
        ("target: 1", "target: 4"),
        ("np: 1", "np: 1\n      - np: 1"),
        ("np: 1", "np: 1\n      - skill: {servant: 1, slot: 1}"),
        ("Buster", "Arts"),
        ("10, 10, 8", "0, 10, 8"),
        ("max_turns: 1", "max_turns: 0"),
        ("slot: 1", "slot: 1, slot: 2"),
        (
            "np: 1",
            "np: 1\n      - np: 2\n      - np: 3\n      - np: 1",
        ),
    ] {
        assert!(parse(&EX.replace(a, b)).is_err(), "{b}");
    }
}
