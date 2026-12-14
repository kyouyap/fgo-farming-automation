use fgo::{
    config::{Fruit::*, *},
    recovery::*,
    vision::Observation,
    *,
};
fn input() -> (Quest, Observation) {
    let mut q = parse(include_str!("../examples/quest.yaml")).unwrap();
    q.apples = [Bronze, Blue, Silver, Gold]
        .map(|kind| Apple { kind, limit: 1 })
        .into();
    let mut o = Observation {
        screen: "refill".into(),
        ..Default::default()
    };
    for a in &q.apples {
        o.stock.insert(a.kind, 8);
        o.items.insert(a.kind, [0.5, 0.6]);
    }
    (q, o)
}
#[test]
fn ordered_budget() {
    let (q, o) = input();
    let mut used = Usage::default();
    for (kind, key) in [
        (Bronze, "items/item_apple_bronze"),
        (Blue, "items/item_apple_bronzed_cobalt"),
        (Silver, "items/item_apple_silver"),
        (Gold, "items/item_apple_gold"),
    ] {
        assert_eq!(item_key(kind), key);
        assert_eq!(next(&q, &used, &o), Decision::Act(Intent::Apple(kind)));
        used.counts.insert(kind, 1);
    }
    assert!(matches!(next(&q, &used, &o), Decision::Stop(_)));
}
#[test]
fn reject_unsafe() {
    let (mut q, mut o) = input();
    let mut used = Usage::default();
    o.stock.clear();
    assert!(matches!(next(&q, &used, &o), Decision::Stop(_)));
    used.selection = Some(Bronze);
    o.screen = "confirm".into();
    o.quantity = Some(1);
    o.confirm_at = Some([0.7, 0.7]);
    for choice in [None, Some(Blue)] {
        o.selected = choice;
        assert!(matches!(next(&q, &used, &o), Decision::Stop(_)))
    }
    o.selected = Some(Bronze);
    o.quantity = Some(2);
    assert!(matches!(next(&q, &used, &o), Decision::Stop(_)));
    o.quantity = Some(1);
    assert_eq!(next(&q, &used, &o), Decision::Act(Intent::Confirm(Bronze)));
    q.apples[0].limit = 0;
    assert!(matches!(next(&q, &used, &o), Decision::Stop(_)));
    q.apples.clear();
    assert!(matches!(next(&q, &used, &o), Decision::Stop(_)));
}
