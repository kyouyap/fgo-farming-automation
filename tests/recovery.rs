use fgo::{
    config::{Fruit::*, *},
    recovery::*,
    vision::Observation,
    *,
};
fn input() -> (Quest, Observation) {
    let mut q = parse(include_str!("../examples/quest.yaml")).unwrap();
    q.apples = [Bronze, Blue, Silver, Gold]
        .map(|kind| Apple {
            kind,
            limit: 1,
            batch_max: None,
        })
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

#[test]
fn lancer_vi_budget_and_ap_gate() {
    let q = parse(include_str!("../examples/lancer-vi.yaml")).unwrap();
    assert_eq!(q.ap_cost, Some(40));
    assert_eq!(q.apples.len(), 2);
    let (_, mut o) = input();
    o.bronze_required = Some(1);
    o.ap_cap = Some(142);
    o.quantity_max = Some(8);
    let mut u = Usage::default();
    for (kind, limit) in [(Bronze, 200), (Silver, 10)] {
        u.counts.insert(kind, limit - 1);
        assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Apple(kind)));
        u.selection = Some(kind);
        u.before_stock = Some(8);
        o.screen = "confirm".into();
        o.selected = Some(kind);
        o.quantity_max = Some(if kind == Bronze { 8 } else { 2 });
        o.confirm_at = Some([0.64, 0.8]);
        o.quantity = Some(1);
        for ap in [None, Some(40), Some(128)] {
            o.ap = ap;
            assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
        }
        o.ap = Some(39);
        o.after_ap = Some(if kind == Bronze { 49 } else { 110 });
        assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Confirm(kind)));
        o.stock.insert(kind, 7);
        assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
        o.screen = "refill".into();
        u.selection = None;
        u.counts.insert(kind, limit);
    }
    assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
}

#[test]
fn default_bronze_must_be_minimal_and_fit_budget() {
    let q = parse(&include_str!("../examples/lancer-vi.yaml").replace("batch_refill: true", ""))
        .unwrap();
    let (_, mut o) = input();
    let mut u = Usage::default();
    o.bronze_required = Some(3);
    u.counts.insert(Bronze, 198);
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Apple(Silver)));
    u.selection = Some(Bronze);
    u.before_stock = Some(8);
    o.selected = Some(Bronze);
    o.screen = "confirm".into();
    o.confirm_at = Some([0.64, 0.8]);
    o.ap = Some(11);
    o.ap_cap = Some(142);
    o.quantity_max = Some(8);
    o.quantity = Some(3);
    o.after_ap = Some(41);
    assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
    u.counts.insert(Bronze, 197);
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Confirm(Bronze)));
    o.quantity = Some(4);
    o.after_ap = Some(51);
    u.counts.clear();
    assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
    o.ap = Some(3);
    assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
    o.after_ap = Some(43);
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Confirm(Bronze)));
}

#[test]
fn batch_targets_visible_max_bounded_by_budget_and_stock() {
    let q = parse(include_str!("../examples/lancer-vi.yaml")).unwrap();
    assert!(q.batch_refill);
    let mut u = Usage {
        selection: Some(Bronze),
        before_stock: Some(633),
        ..Default::default()
    };
    let mut o = Observation {
        screen: "confirm".into(),
        selected: Some(Bronze),
        ap_cap: Some(142),
        confirm_at: Some([0.64, 0.81]),
        ..Default::default()
    };
    for ap in 0u32..40 {
        let needed = (40 - ap).div_ceil(10);
        for stock in [needed, 7, 633] {
            u.before_stock = Some(stock);
            o.stock.insert(Bronze, stock);
            let max = (142 - ap).div_ceil(10).min(stock);
            o.ap = Some(ap);
            o.quantity_max = Some(max);
            for left in [0, needed - 1, needed, 6, 14, 167] {
                u.counts.insert(Bronze, 200 - left);
                for n in 1..=16 {
                    o.quantity = Some(n);
                    o.after_ap = Some(ap + 10 * n);
                    let d = next(&q, &u, &o);
                    if n < needed || n > max.min(left) {
                        assert!(matches!(d, Decision::Stop(_)));
                    } else if n == max.min(left) {
                        assert_eq!(d, Decision::Act(Intent::Confirm(Bronze)));
                    } else {
                        assert_eq!(d, Decision::Act(Intent::IncreaseFruit(max.min(left))));
                    }
                }
            }
        }
    }
    o.ap = Some(11);
    o.quantity = Some(14);
    o.after_ap = Some(151);
    for max in [None, Some(13), Some(15)] {
        o.quantity_max = max;
        assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
    }
    o.quantity_max = Some(14);
    o.after_ap = Some(141);
    assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
}

#[test]
fn silver_two_only_when_budget_stock_and_screen_allow() {
    let q = parse(include_str!("../examples/lancer-vi.yaml")).unwrap();
    let mut u = Usage {
        selection: Some(Silver),
        before_stock: Some(579),
        ..Default::default()
    };
    let mut o = Observation {
        screen: "confirm".into(),
        selected: Some(Silver),
        ap_cap: Some(142),
        ap: Some(11),
        quantity: Some(1),
        quantity_max: Some(2),
        after_ap: Some(82),
        confirm_at: Some([0.64, 0.81]),
        ..Default::default()
    };
    o.stock.insert(Silver, 579);
    u.counts.insert(Silver, 8);
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::IncreaseFruit(2)));
    o.quantity = Some(2);
    o.after_ap = Some(153);
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Confirm(Silver)));
    u.counts.insert(Silver, 9);
    assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
    o.quantity = Some(1);
    o.after_ap = Some(82);
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Confirm(Silver)));
    u.counts.insert(Silver, 8);
    o.quantity_max = Some(1);
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Confirm(Silver)));
    o.quantity_max = Some(3);
    assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
    o.quantity_max = Some(2);
    o.stock.insert(Silver, 1);
    u.before_stock = Some(1);
    assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
}

#[test]
fn adjusting_a_batch_never_confirms_on_the_old_frame() {
    use fgo::{
        journal::{Event, Journal},
        mirror::guard,
        runner::Runner,
    };
    use std::{path::Path, time::Duration};
    for (kind, n, goal, gain) in [(Bronze, 3, 14, 10), (Silver, 1, 2, 71)] {
        let dir = tempfile::tempdir().unwrap();
        let mut j = Journal::open(dir.path()).unwrap();
        let id = j.start(Path::new("q"), "digest").unwrap().id;
        j.apply(&id, Event::Depart).unwrap();
        let run = j.apply(&id, Event::Victory).unwrap();
        let mut r = Runner::new(
            parse(include_str!("../examples/lancer-vi.yaml")).unwrap(),
            run,
            None,
        );
        let mut o:Observation=serde_json::from_str(r#"{"id":1,"screen":"support","capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
        r.resume_repeat_support(&o).unwrap();
        r.record(&mut j, Event::Select(kind, None, 600)).unwrap();
        o.screen = "confirm".into();
        o.confirm_at = Some([445. / 697., 317. / 392.]);
        o.stock.insert(kind, 600);
        o.ap = Some(11);
        o.ap_cap = Some(142);
        o.quantity = Some(n);
        o.selected = Some(kind);
        o.quantity_max = Some(goal);
        o.after_ap = Some(11 + n * gain);
        assert_eq!(
            r.step(&o, Duration::ZERO, &mut j).unwrap(),
            Decision::Act(Intent::IncreaseFruit(goal))
        );
        let first = o.clone();
        o.id += 1;
        let adjustment = guard(&first, &o, Intent::IncreaseFruit(goal)).unwrap();
        assert_eq!(adjustment.arguments()["y"], 203);
        assert_eq!(r.step(&o, Duration::ZERO, &mut j).unwrap(), Decision::Wait);
        o.id += 1;
        o.quantity = Some(goal);
        o.after_ap = Some(11 + goal * gain);
        assert!(adjustment.verify_latest(&o).is_err());
        assert_eq!(
            r.step(&o, Duration::ZERO, &mut j).unwrap(),
            Decision::Act(Intent::Confirm(kind))
        );
        let ready = o.clone();
        o.id += 1;
        assert_eq!(
            guard(&ready, &o, Intent::Confirm(kind))
                .unwrap()
                .arguments()["y"],
            356
        );
        assert!(r.run.usage.counts.is_empty());
    }
}

#[test]
fn configurable_cap_cost_and_batch_limit() {
    let profile = include_str!("../examples/lancer-vi.yaml")
        .replace("ap_cost: 40", "ap_cost: 55\nap_cap: 160")
        .replace("limit: 200", "limit: 200, batch_max: 6");
    let q = parse(&profile).unwrap();
    let mut used = Usage::default();
    let (_, mut o) = input();
    o.bronze_required = Some(5);
    o.stock.insert(Bronze, 4);
    assert_eq!(next(&q, &used, &o), Decision::Act(Intent::Apple(Silver)));
    o.stock.insert(Bronze, 100);
    assert_eq!(next(&q, &used, &o), Decision::Act(Intent::Apple(Bronze)));
    used.selection = Some(Bronze);
    used.before_stock = Some(100);
    o.screen = "confirm".into();
    o.selected = Some(Bronze);
    o.confirm_at = Some([0.64, 0.81]);
    o.ap = Some(11);
    o.ap_cap = Some(160);
    o.after_ap = Some(61);
    o.quantity = Some(5);
    o.quantity_max = Some(15);
    assert_eq!(next(&q, &used, &o), Decision::Act(Intent::IncreaseFruit(6)));
    let inferred = parse(&profile.replace("ap_cap: 160", "")).unwrap();
    assert_eq!(
        next(&inferred, &used, &o),
        Decision::Act(Intent::IncreaseFruit(6))
    );
    for cap in [None, Some(54), Some(1000)] {
        let mut uncertain = o.clone();
        uncertain.ap_cap = cap;
        assert!(matches!(
            next(&inferred, &used, &uncertain),
            Decision::Stop(_)
        ));
    }
    used.counts.insert(Bronze, 195);
    assert_eq!(next(&q, &used, &o), Decision::Act(Intent::Confirm(Bronze)));
    used.counts.insert(Bronze, 196);
    assert!(matches!(next(&q, &used, &o), Decision::Stop(_)));
    used.counts.clear();
    o.ap_cap = Some(142);
    assert!(matches!(next(&q, &used, &o), Decision::Stop(_)));
    o.ap_cap = Some(160);
    o.quantity_max = Some(16);
    assert!(matches!(next(&q, &used, &o), Decision::Stop(_)));
    o.selected = Some(Gold);
    used.selection = Some(Gold);
    assert!(matches!(next(&q, &used, &o), Decision::Stop(_)));
    assert!(parse(&profile.replace("ap_cap: 160", "ap_cap: 54")).is_err());
    assert!(parse(&profile.replace("batch_max: 6", "batch_max: 0")).is_err());
}

#[test]
fn insufficient_silver_falls_through_to_bronze_at_the_list() {
    let q = parse(
        "version: 1\nquest: q\nparty: p\nruns: unlimited\nmirrored: true\nap_cost: 120\nap_cap: 160\n\
         apples: [{type: silver, limit: 2}, {type: bronze, limit: 12}]\n\
         support: {}\nturns: [{wave: 1, actions: []}]",
    )
    .unwrap();
    let (_, mut o) = input();
    o.bronze_required = Some(12);
    o.stock.insert(Bronze, 12);
    o.stock.insert(Silver, 1);
    let mut u = Usage::default();
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Apple(Bronze)));

    o.stock.insert(Silver, 2);
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Apple(Silver)));
    u.counts.insert(Silver, 1);
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Apple(Bronze)));

    o.ap_cap = Some(160);
    o.bronze_required = Some(9);
    o.ap = Some(39);
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Apple(Bronze)));
    o.bronze_required = Some(8);
    o.ap = Some(40);
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Apple(Silver)));
}

#[test]
fn natural_ap_never_confirms_a_pending_apple() -> anyhow::Result<()> {
    use fgo::{
        journal::{Event, Journal},
        runner::Runner,
        vision::CaptureOrigins,
    };
    use std::{path::Path, time::Duration};

    let q = parse(&include_str!("../examples/lancer-vi.yaml").replace("batch_refill: true", ""))?;
    let dir = tempfile::tempdir()?;
    let mut j = Journal::open(dir.path())?;
    let id = j.start(Path::new("q"), "digest")?.id;
    j.apply(&id, Event::Depart)?;
    let run = j.apply(&id, Event::Victory)?;
    let mut r = Runner::new(q, run, None);
    let mut o = Observation {
        id: 1,
        screen: "support".into(),
        geometry: fgo::mirror::Geometry {
            window: 1,
            ..Default::default()
        },
        capture_origins: Some(CaptureOrigins {
            skills: 43,
            master: 117,
            cards: 86,
        }),
        ..Default::default()
    };
    r.resume_repeat_support(&o)?;
    r.record(&mut j, Event::Select(Bronze, None, 20))?;
    o.screen = "confirm".into();
    o.selected = Some(Bronze);
    o.confirm_at = Some([0.64, 0.81]);
    o.ap = Some(30);
    o.ap_cap = Some(142);
    o.after_ap = Some(40);
    o.quantity = Some(1);
    o.quantity_max = Some(12);
    o.stock.insert(Bronze, 20);
    assert_eq!(
        r.step(&o, Duration::ZERO, &mut j)?,
        Decision::Act(Intent::Confirm(Bronze))
    );
    r.record(
        &mut j,
        Event::ReserveBatch(
            Bronze,
            1,
            RefillAp {
                current: 30,
                cap: 142,
            },
            40,
        ),
    )?;

    o.id += 1;
    o.ap = Some(31);
    o.after_ap = Some(41);
    assert_eq!(r.step(&o, Duration::ZERO, &mut j)?, Decision::Wait);
    assert_eq!(j.get(&id)?.usage.pending, Some(Bronze));

    o.id += 1;
    o.screen = "support".into();
    o.support_empty = true;
    o.refresh_ready = true;
    assert_eq!(r.step(&o, Duration::ZERO, &mut j)?, Decision::Wait);
    let pending = j.get(&id)?;
    assert_eq!(pending.usage.pending, Some(Bronze));
    assert_eq!(pending.support_refreshes, 0);
    o.support_empty = false;

    o.id += 1;
    o.screen = "refill".into();
    o.bronze_required = Some(1);
    assert_eq!(r.step(&o, Duration::ZERO, &mut j)?, Decision::Wait);
    assert_eq!(j.get(&id)?.usage.pending, Some(Bronze));

    o.id += 1;
    for n in [19, 20, 19] {
        o.stock.insert(Bronze, n);
        assert_eq!(r.step(&o, Duration::ZERO, &mut j)?, Decision::Wait);
        assert_eq!(j.get(&id)?.usage.pending, Some(Bronze));
        o.id += 1;
    }
    assert!(matches!(
        r.step(&o, Duration::ZERO, &mut j)?,
        Decision::Stop(_)
    ));
    let usage = j.get(&id)?.usage;
    assert_eq!(usage.pending, None);
    assert_eq!(usage.counts[&Bronze], 1);
    Ok(())
}

#[test]
fn mirrored_blue_and_gold_require_accurate_projection_stock_and_budget() {
    for (kind, name, gain, n, max) in [(Blue, "blue", 40, 2, 4), (Gold, "gold", 155, 1, 1)] {
        let q=parse(&format!("version: 1\nquest: extra\nmirrored: true\nparty: p\nruns: 1\nsupport: {{}}\nturns: [{{wave: 1, actions: []}}]\nap_cost: 75\nap_cap: 155\napples: [{{type: {name}, limit: {n}, batch_max: {n}}}]")).unwrap();
        let (_, mut o) = input();
        o.ap = Some(5);
        o.ap_cap = Some(155);
        o.bronze_required = Some(7);
        o.stock.remove(&Gold);
        let mut used = Usage::default();
        assert_eq!(
            next(&q, &used, &o),
            Decision::Act(if kind == Gold {
                Intent::RefillTop
            } else {
                Intent::Apple(Blue)
            })
        );
        used.selection = Some(kind);
        used.before_stock = Some(8);
        o.stock.insert(kind, 8);
        o.screen = "confirm".into();
        o.selected = Some(kind);
        o.confirm_at = Some([0.64, 0.81]);
        o.quantity = Some(n);
        o.quantity_max = Some(max);
        o.after_ap = Some(5 + gain * n);
        assert_eq!(next(&q, &used, &o), Decision::Act(Intent::Confirm(kind)));
        for after in [None, Some(5), Some(5 + gain * n - 1)] {
            assert!(matches!(
                next(
                    &q,
                    &used,
                    &Observation {
                        after_ap: after,
                        ..o.clone()
                    }
                ),
                Decision::Stop(_)
            ));
        }
        o.stock.insert(kind, 7);
        assert!(matches!(next(&q, &used, &o), Decision::Stop(_)));
        o.stock.insert(kind, 8);
        used.counts.insert(kind, 1);
        assert!(matches!(next(&q, &used, &o), Decision::Stop(_)));
        used.before_ap = Some(5);
        assert!(!used.refilled_before_first_departure(0));
        assert!(!used.refilled_before_first_departure(1));
    }
}

#[test]
fn disabled_budget_keeps_batch_preferences_inert() {
    let profile = include_str!("../examples/lancer-vi.yaml");
    let (_, mut o) = input();
    o.bronze_required = Some(2);
    for items in ["[]", "[{type: bronze, limit: 0, batch_max: 9}]"] {
        let q = parse(&profile.replace(
            "[{type: bronze, limit: 200}, {type: silver, limit: 10}]",
            items,
        ))
        .unwrap();
        assert!(q.batch_refill);
        assert!(q.apples.iter().all(|a| a.limit == 0));
        assert!(matches!(next(&q, &Usage::default(), &o), Decision::Stop(_)));
    }
}

#[test]
fn upper_row_receipt_uses_the_upper_list_once_and_never_reselects_on_return() -> anyhow::Result<()>
{
    use fgo::{
        journal::{Event, Journal},
        runner::Runner,
        vision::CaptureOrigins,
    };
    use std::{path::Path, time::Duration};
    for (kind, changed) in [(Gold, false), (Gold, true), (Quartz, false), (Quartz, true)] {
        let dir = tempfile::tempdir()?;
        let resource = if kind == Quartz { "quartz" } else { "gold" };
        let q = parse(&format!(
            "version: 1\nquest: receipt\nmirrored: true\nparty: p\nruns: unlimited\nsupport: {{}}\nturns: [{{wave: 1, actions: []}}]\nap_cost: 40\nconfirm_departure: true\nallow_quartz: {}\napples: [{{type: {resource}, limit: 1}}, {{type: bronze, limit: 20}}]",
            kind == Quartz
        ))?;
        let mut journal = Journal::open(dir.path())?;
        let id = journal.start(Path::new("q"), "digest")?.id;
        journal.apply(&id, Event::Depart)?;
        let mut r = Runner::new(q, journal.apply(&id, Event::Victory)?, None);
        let mut o = Observation {
            id: 1,
            screen: "support".into(),
            capture_origins: Some(CaptureOrigins {
                skills: 43,
                master: 117,
                cards: 86,
            }),
            ..Default::default()
        };
        o.geometry.window = 12;
        r.resume_repeat_support(&o)?;
        r.record(&mut journal, Event::Select(kind, None, 8))?;
        o.screen = "confirm".into();
        o.selected = Some(kind);
        o.ap = Some(5);
        o.ap_cap = Some(142);
        o.after_ap = Some(147);
        o.quantity = Some(1);
        o.quantity_max = Some(1);
        o.confirm_at = Some([0.64, 0.81]);
        o.stock.insert(kind, 8);
        assert_eq!(
            r.step(&o, Duration::ZERO, &mut journal)?,
            Decision::Act(Intent::Confirm(kind))
        );
        r.record(
            &mut journal,
            Event::ReserveBatch(
                kind,
                1,
                RefillAp {
                    current: 5,
                    cap: 142,
                },
                40,
            ),
        )?;
        let mut top = Observation {
            screen: "refill_top".into(),
            geometry: o.geometry.clone(),
            capture_origins: o.capture_origins.clone(),
            ..Default::default()
        };
        for (id, n) in [(2, 8), (3, 6)] {
            top.id = id;
            top.stock.insert(kind, n);
            assert_eq!(r.step(&top, Duration::ZERO, &mut journal)?, Decision::Wait);
        }
        top.id = 4;
        top.stock.insert(kind, 7);
        assert_eq!(r.step(&top, Duration::ZERO, &mut journal)?, Decision::Wait);
        assert_eq!(journal.get(&id)?.usage.pending, Some(kind));
        // Duplicate IDs never corroborate a previous reading.
        assert_eq!(r.step(&top, Duration::ZERO, &mut journal)?, Decision::Wait);
        top.id += 1;
        if changed {
            top.geometry.window += 1;
        }
        assert!(matches!(
            r.step(&top, Duration::ZERO, &mut journal)?,
            Decision::Stop(_)
        ));
        let usage = journal.get(&id)?.usage;
        assert_eq!(usage.pending, changed.then_some(kind));
        assert_eq!(usage.counts[&kind], 1);
        assert!(!usage.counts.contains_key(&Bronze));
    }
    Ok(())
}
#[test]
fn rounded_shortage_prefers_a_sufficient_budget_until_exact_ap_is_known() {
    let mut q = parse(
        "version: 1\nquest: q\nparty: p\nruns: unlimited\nmirrored: true\nap_cost: 95\nap_cap: 167\n\
         apples: [{type: silver, limit: 1}, {type: bronze, limit: 9}]\n\
         support: {}\nturns: [{wave: 1, actions: []}]",
    ).unwrap();
    let (_, mut o) = input();
    o.bronze_required = Some(9);
    o.stock.insert(Bronze, 9);
    let choose = |q: &Quest, o: &Observation| next(q, &Usage::default(), o);
    assert_eq!(choose(&q, &o), Decision::Act(Intent::Apple(Bronze)));
    o.ap = Some(7);
    assert_eq!(choose(&q, &o), Decision::Act(Intent::Apple(Bronze)));
    o.ap = Some(12);
    assert_eq!(choose(&q, &o), Decision::Act(Intent::Apple(Silver)));
    o.ap = None;
    q.ap_cost = Some(83);
    assert_eq!(choose(&q, &o), Decision::Act(Intent::Apple(Silver)));
    q.ap_cost = Some(95);
    let visible = o.items.remove(&Bronze).unwrap();
    assert_eq!(choose(&q, &o), Decision::Act(Intent::Apple(Silver)));
    o.items.insert(Bronze, visible);
    q.ap_cap = None;
    assert_eq!(choose(&q, &o), Decision::Act(Intent::Apple(Bronze)));
    q.apples.truncate(1);
    assert_eq!(choose(&q, &o), Decision::Act(Intent::Apple(Silver)));
}

#[test]
fn quartz_requires_specific_opt_in_and_only_one_per_confirmation() {
    let yaml = "version: 1\nquest: pages\nmirrored: true\nconfirm_departure: true\nallow_quartz: true\nparty: p\nruns: 1\nsupport: {}\nturns: [{wave: 1, actions: []}]\nap_cost: 40\napples: [{type: quartz, limit: 2}]";
    for key in ["mirrored", "confirm_departure", "allow_quartz"] {
        assert!(parse(&yaml.replace(&format!("{key}: true"), "")).is_err());
    }
    assert!(parse(&yaml.replace("limit: 2", "limit: 2, batch_max: 2")).is_err());
    let mut q = parse(&format!("{yaml}\nbatch_refill: true")).unwrap();
    let mut u = Usage {
        selection: Some(Quartz),
        before_stock: Some(8),
        ..Default::default()
    };
    let mut o = Observation {
        screen: "confirm".into(),
        ap: Some(5),
        ap_cap: Some(140),
        after_ap: Some(145),
        selected: Some(Quartz),
        quantity: Some(1),
        quantity_max: Some(1),
        confirm_at: Some([0.6, 0.8]),
        stock: [(Quartz, 8)].into(),
        ..Default::default()
    };
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Confirm(Quartz)));
    o.quantity_max = Some(2);
    assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
    o.quantity_max = Some(1);
    o.quantity = Some(2);
    assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
    o.quantity = Some(1);
    u.counts.insert(Quartz, 2);
    assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
    u.counts.clear();
    q.allow_quartz = false;
    assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
}

#[test]
fn quartz_drive_binds_one_approval_to_the_rechecked_dialog() -> anyhow::Result<()> {
    use fgo::{
        journal::{Event, Journal, Run},
        mirror::CheckedIntent,
        runner::Runner,
        session::{
            Device,
            confirmation::{Kind, Outcome},
            drive,
            monitor_stop::Request,
        },
    };
    use std::{path::Path, sync::atomic::AtomicBool};
    struct Sim {
        o: Observation,
        mode: &'static str,
        approved: bool,
        sent: u32,
    }
    impl Device for Sim {
        fn observe(&mut self) -> anyhow::Result<Observation> {
            self.o.id += 1;
            anyhow::ensure!(self.o.id < 16);
            if self.approved && self.mode == "changed" {
                self.o.stock.insert(Quartz, 7);
            }
            Ok(self.o.clone())
        }
        fn confirm_input(
            &mut self,
            _: &Quest,
            run: &Run,
            kind: Kind,
            before: &Observation,
        ) -> anyhow::Result<Outcome> {
            assert!(!self.approved);
            assert_eq!(kind, Kind::Quartz);
            assert_eq!(before.quantity, Some(1));
            assert!(run.usage.counts.is_empty());
            self.approved = true;
            anyhow::ensure!(self.mode != "reject", "denied");
            Ok(Outcome::Approved)
        }
        fn send(&mut self, action: CheckedIntent) -> anyhow::Result<()> {
            assert!(self.approved);
            assert_eq!(action.method(), "tap");
            self.sent += 1;
            anyhow::bail!("lost response")
        }
        fn stop_request(&self) -> anyhow::Result<Option<Request>> {
            Ok((self.approved && self.mode == "stop").then_some(Request::AfterRun))
        }
    }
    for mode in ["reject", "changed", "stop", "lost"] {
        let dir = tempfile::tempdir()?;
        let mut journal = Journal::open(dir.path())?;
        let id = journal.start(Path::new("q"), "digest")?.id;
        journal.apply(&id, Event::Depart)?;
        let q = parse(
            "version: 1\nquest: q\nmirrored: true\nparty: p\nconfirm_departure: true\nallow_quartz: true\nruns: 2\nsupport: {}\nturns: [{wave: 1, actions: []}]\nap_cost: 40\napples: [{type: quartz, limit: 2}]",
        )?;
        let mut runner = Runner::new(q, journal.apply(&id, Event::Victory)?, None);
        let mut o: Observation = serde_json::from_str(
            r#"{"id":1,"screen":"support","capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#,
        )?;
        runner.resume_repeat_support(&o)?;
        runner.record(&mut journal, Event::Select(Quartz, None, 8))?;
        o.screen = "confirm".into();
        o.confirm_at = Some([445. / 697., 317. / 392.]);
        o.ap = Some(5);
        o.ap_cap = Some(142);
        o.after_ap = Some(147);
        o.quantity = Some(1);
        o.quantity_max = Some(1);
        o.selected = Some(Quartz);
        o.stock.insert(Quartz, 8);
        let mut sim = Sim {
            o,
            mode,
            approved: false,
            sent: 0,
        };
        let result = drive(&mut sim, &mut runner, &mut journal, &AtomicBool::new(false));
        assert!(sim.approved, "{mode} {result:?}");
        assert_eq!(sim.sent, u32::from(mode == "lost"), "{mode} {result:?}");
        let usage = journal.get(&id)?.usage;
        assert_eq!(usage.pending, (mode == "lost").then_some(Quartz));
        assert_eq!(
            usage.counts.get(&Quartz).copied().unwrap_or_default(),
            sim.sent
        );
    }
    Ok(())
}

#[test]
fn silver_rounds_half_ap_up_and_requires_matching_preview() {
    let mut q = parse(
        "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nap_cost: 84\nap_cap: 167\n\
         apples: [{type: silver, limit: 1}]\n\
         support: {}\nturns: [{wave: 1, actions: []}]",
    )
    .unwrap();
    let mut o = Observation {
        screen: "refill".into(),
        ap: Some(0),
        ap_cap: Some(167),
        bronze_required: Some(9),
        stock: [(Silver, 4)].into(),
        items: [(Silver, [0.27, 0.28])].into(),
        ..Default::default()
    };
    assert_eq!(
        next(&q, &Usage::default(), &o),
        Decision::Act(Intent::Apple(Silver))
    );
    let u = Usage {
        selection: Some(Silver),
        before_stock: Some(4),
        ..Default::default()
    };
    o.screen = "confirm".into();
    o.selected = Some(Silver);
    o.confirm_at = Some([0.64, 0.8]);
    o.quantity = Some(1);
    o.quantity_max = Some(2);
    o.after_ap = Some(84);
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Confirm(Silver)));
    o.after_ap = Some(83);
    assert!(matches!(next(&q, &u, &o), Decision::Stop(_)));
    q.ap_cap = None;
    q.ap_cost = Some(63);
    o.ap_cap = Some(125);
    o.after_ap = Some(63);
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Confirm(Silver)));
}

#[test]
fn recognizes_budget_stock_and_single_refill_shortage_separately() {
    let (_, mut o) = input();
    let mut q = parse(include_str!("../examples/lancer-vi.yaml")).unwrap();
    q.apples.truncate(1);
    q.apples[0].limit = 10;
    o.bronze_required = Some(4);
    o.ap = Some(0);
    o.ap_cap = Some(142);
    o.stock.insert(Bronze, 50);
    let mut used = Usage::default();
    used.counts.insert(Bronze, 9);
    assert!(
        matches!(next(&q, &used, &o), Decision::Stop(reason) if reason.starts_with("[AP_REMAINDER_BRONZE]"))
    );
    o.stock.insert(Bronze, 2);
    assert!(
        matches!(next(&q, &used, &o), Decision::Stop(reason) if reason.starts_with("[AP_STOCK_INSUFFICIENT]"))
    );
    o.stock.insert(Bronze, 50);
    q.apples[0].batch_max = std::num::NonZeroU32::new(2);
    assert!(
        matches!(next(&q, &used, &o), Decision::Stop(reason) if reason.starts_with("[AP_BATCH_TOO_SMALL]"))
    );
}

#[test]
fn compact_gold_uses_the_verified_prior_stock_and_never_implies_slider_stock() {
    let q = parse("version: 1\nquest: q\nparty: p\nruns: unlimited\nmirrored: true\nap_cost: 40\nap_cap: 142\nsupport: {}\nturns: [{wave: 1, actions: []}]\napples: [{type: gold, limit: 1}]").unwrap();
    let o = Observation {
        screen: "confirm".into(),
        compact_gold: true,
        selected: Some(Gold),
        quantity: Some(1),
        ap: Some(12), ap_cap: Some(142), after_ap: Some(154),
        confirm_at: Some([0.637, 0.783]),
        ..Default::default()
    };
    let u = Usage { selection: Some(Gold), before_stock: Some(616), ..Default::default() };
    assert_eq!(next(&q, &u, &o), Decision::Act(Intent::Confirm(Gold)));
    for (changed, usage) in [
        (Observation { selected: Some(Silver), ..o.clone() }, u.clone()),
        (Observation { selected: None, ..o.clone() }, u.clone()),
        (Observation { after_ap: Some(155), ..o.clone() }, u.clone()),
        (Observation { ap: None, ..o.clone() }, u.clone()),
        (Observation { ap_cap: Some(141), ..o.clone() }, u.clone()),
        (Observation { quantity: Some(2), ..o.clone() }, u.clone()),
        (Observation { quantity_max: Some(1), ..o.clone() }, u.clone()),
        (Observation { confirm_at: None, ..o.clone() }, u.clone()),
        (Observation { stock: [(Gold, 616)].into(), ..o.clone() }, u.clone()),
        (o.clone(), Usage { before_stock: None, ..u.clone() }),
        (o.clone(), Usage { before_stock: Some(0), ..u.clone() }),
        (o.clone(), Usage { before_ap: Some(13), ..u.clone() }),
        (o.clone(), Usage { counts: [(Gold, 1)].into(), ..u.clone() }),
    ] {
        assert!(matches!(next(&q, &usage, &changed), Decision::Stop(_)));
    }
}
