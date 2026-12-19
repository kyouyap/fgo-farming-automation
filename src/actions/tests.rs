use super::*;

fn check(policy: &str, screen: &str) -> Result<Usage> {
    let yaml = format!(
        "policy: {{{policy}}}\nobservations:\n  - receipt: one\n    before: &s {{{screen}}}\n    recheck: *s\n    confirmed: true"
    );
    replay(&serde_yaml_ng::from_str(&yaml)?)
}

#[test]
fn replay_rejects_conflicting_receipts_and_unconfirmed_spend() {
    let yaml = include_str!("../../examples/review-actions.yaml");
    let parse = |s: &str| serde_yaml_ng::from_str::<Review>(s).unwrap();
    let duplicate =
        format!("{yaml}  - {{receipt: fp-1, before: *fp, recheck: *fp, confirmed: true}}");
    assert_eq!(replay(&parse(&duplicate)).unwrap().spent, 2000);
    assert!(
        replay(&parse(
            &duplicate.replace("receipt: fp-1,", "receipt: fp-2,")
        ))
        .is_err()
    );
    for change in [
        yaml.replace("confirmed: true", "confirmed: false"),
        yaml.replace("points: 3000", "points: 1999"),
        yaml.replace("free_slots: 10", "free_slots: 9"),
        yaml.replace("recheck: *fp", "recheck: {screen: unknown}"),
        yaml.replace("pool: regular\n", "pool: limited\n"),
    ] {
        assert!(replay(&parse(&change)).is_err());
    }
}

#[test]
fn lottery_requires_empty_box_and_budget_for_the_next_box() {
    let policy =
        "mode: lottery, event: winter, first_box: 1, max_boxes: 2, max_draws: 20, max_currency: 40";
    let legacy = "screen: reset, event: winter, box_number: 1, remaining: 0, reset_available: true";
    assert!(check(policy, legacy).is_err());
    let reset = "screen: reset, event: winter, box_number: 1, remaining: 0, reset_available: true, next_draw: {draws: 10, currency: 20, cost: 20, gift_slots: 10}";
    assert_eq!(check(policy, reset).unwrap().resets, 1);
    assert!(check(policy, &reset.replace("remaining: 0", "remaining: 1")).is_err());
    assert!(check(&policy.replace("max_boxes: 2", "max_boxes: 1"), reset).is_err());
    for denied in [
        reset.replace("currency: 20", "currency: 19"),
        reset.replace("gift_slots: 10", "gift_slots: 9"),
        reset.replace("draws: 10", "draws: 0"),
        reset.replace("cost: 20", "cost: 0"),
    ] {
        assert!(check(policy, &denied).is_err(), "{denied}");
    }
    assert!(check(&policy.replace("max_draws: 20", "max_draws: 9"), reset).is_err());
    assert!(
        check(
            &policy.replace("max_currency: 40", "max_currency: 19"),
            reset
        )
        .is_err()
    );
    let draw = "screen: lottery, event: winter, box_number: 1, draws: 10, currency: 20, cost: 20, gift_slots: 10";
    assert_eq!(check(policy, draw).unwrap().count, 10);
    assert!(check(policy, &draw.replace("currency: 20", "currency: 19")).is_err());
    assert!(check(policy, &draw.replace("gift_slots: 10", "gift_slots: 0")).is_err());
}

#[test]
fn recorded_legacy_lottery_reset_replays_without_authorizing_a_new_reset() {
    let policy: Policy = serde_yaml_ng::from_str(
        "{mode: lottery, event: winter, first_box: 1, max_boxes: 2, max_draws: 10, max_currency: 20}",
    ).unwrap();
    let screen: Screen = serde_yaml_ng::from_str(
        "{screen: reset, event: winter, box_number: 1, remaining: 0, reset_available: true, next_draw: {draws: 10, currency: 20, cost: 20, gift_slots: 10}}",
    ).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("actions.sqlite3");
    {
        let mut journal = Journal::open(&path, &policy).unwrap();
        assert_eq!(
            journal.reserve("old", &screen, &screen).unwrap(),
            Reservation::Reserved
        );
    }
    rusqlite::Connection::open(&path).unwrap().execute(
        "UPDATE action_receipts SET screen=json_remove(screen, '$.next_draw') WHERE receipt='old'",
        [],
    ).unwrap();

    let mut journal = Journal::open(&path, &policy).unwrap();
    let (_, legacy) = journal.pending().unwrap().unwrap();
    assert!(matches!(
        legacy,
        Screen::Reset {
            next_draw: None,
            ..
        }
    ));
    let (state, before) = journal
        .playback_usage(&policy, &BTreeSet::from(["old"]))
        .unwrap();
    assert_eq!(state.resets, 1);
    let mut replayed = before["old"].clone();
    journal
        .review_playback("old", &legacy, &mut replayed)
        .unwrap();
    assert_eq!(state, replayed);
    assert!(
        journal
            .review_playback("new", &legacy, &mut Usage::default())
            .is_err()
    );
    assert_eq!(journal.confirm("old").unwrap(), state);
    assert!(journal.reserve("new", &legacy, &legacy).is_err());
}

#[test]
fn gift_filters_by_item_stack_and_space() {
    let p = "mode: gifts, item: ember, max_stack: 5, max_total: 10";
    let s = "screen: gift, row: row1, item: ember, quantity: 5, free_slots: 7";
    assert_eq!(check(p, s).unwrap().count, 5);
    for bad in [
        s.replace("ember", "other"),
        s.replace("quantity: 5", "quantity: 6"),
        s.replace("slots: 7", "slots: 4"),
    ] {
        assert!(check(p, &bad).is_err());
    }
}

#[test]
fn gift_budget_rejections_identify_the_constraint() {
    let single = "mode: gifts, item: ember, max_stack: 5, max_total: 4";
    let direct = "screen: gift, row: a, item: ember, quantity: 5, free_slots: 7";
    for (input, reason) in [
        (direct.to_owned(), "累積上限"),
        (direct.replace("item: ember", "item: unknown"), "受取対象"),
        (direct.replace("quantity: 5", "quantity: 6"), "受取個数"),
        (direct.replace("free_slots: 7", "free_slots: 4"), "空き枠"),
    ] {
        let error = check(single, &input).unwrap_err().to_string();
        assert!(error.contains(reason), "{input}: {error}");
        assert_eq!(error.contains("累積上限"), reason == "累積上限", "{error}");
    }
    let mixed: Policy = serde_json::from_value(serde_json::json!({
        "mode": "gifts", "select_gifts": true, "max_gift_rows": 2, "max_total": 9,
        "items": [
            {"item": "gold_xp", "max_stack": 4, "max_total": 5},
            {"item": "silver_xp", "max_stack": 5}
        ]
    }))
    .unwrap();
    let stored = Usage {
        count: 6,
        received_items: BTreeMap::from([("gold_xp".into(), 4), ("silver_xp".into(), 2)]),
        ..Usage::default()
    };
    for (item, quantity, slots, reason) in [
        ("gold_xp", 2, 9, "品目別の累積上限"),
        ("silver_xp", 4, 9, "累積上限"),
        ("silver_xp", 3, 2, "空き枠"),
        ("other", 3, 9, "受取対象"),
    ] {
        let mut state = stored.clone();
        let action = Screen::SelectGift {
            gift: GiftRow {
                row: "r".into(),
                item: item.into(),
                quantity,
            },
            previous_gifts: vec![],
            free_slots: slots,
            selected_total: 0,
        };
        let error = mixed.review(&action, &mut state).unwrap_err().to_string();
        assert!(error.contains(reason), "{item}: {error}");
        assert_eq!(state, stored);
    }
}

#[test]
fn enhancements_check_identity_and_resources() {
    for target in [
        "kind: servant, id: a",
        "kind: craft_essence, id: a",
        "kind: skill, id: a, slot: 2",
    ] {
        let p = format!(
            "mode: enhance, target: {{{target}}}, goal: 10, max_qp: 100, materials: {{x: 2}}"
        );
        let s = format!(
            "screen: enhance, target: {{{target}}}, current: 8, after: 9, level_cap: 10, qp: 100, cost: 90, selected_total: 2, selected: [{{item: x, quantity: 2, stock: 2, protected: false, equipped: false}}]"
        );
        assert_eq!(check(&p, &s).unwrap().level, Some(9));
        for bad in [
            s.replace("id: a", "id: b"),
            s.replace("protected: false", "protected: true"),
            s.replace("equipped: false", "equipped: true"),
            s.replace("item: x", "item: y"),
            s.replace("qp: 100", "qp: 20"),
            s.replace("after: 9", "after: 11"),
        ] {
            assert!(check(&p, &bad).is_err());
        }
        if target.contains("skill") {
            assert!(check(&p, &s.replace("slot: 2", "slot: 3")).is_err());
        }
    }
}

fn check_restart(policy: &str, screen: &str, expected: Usage) {
    let policy = serde_yaml_ng::from_str(policy).unwrap();
    let screen = serde_yaml_ng::from_str(screen).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("actions.sqlite3");

    let mut journal = Journal::open(&path, &policy).unwrap();
    assert!(journal.reserve("one", &screen, &Screen::Unknown).is_err());
    assert!(journal.pending().unwrap().is_none());
    assert_eq!(journal.usage().unwrap(), Usage::default());
    assert_eq!(
        journal.reserve("one", &screen, &screen).unwrap(),
        Reservation::Reserved
    );
    drop(journal);

    let mut journal = Journal::open(&path, &policy).unwrap();
    assert_eq!(journal.usage().unwrap(), expected);
    assert_eq!(
        journal.pending().unwrap(),
        Some(("one".to_owned(), screen.clone()))
    );
    assert_eq!(
        journal.reserve("one", &screen, &screen).unwrap(),
        Reservation::Pending
    );
    assert!(journal.reserve("two", &screen, &screen).is_err());
    assert!(journal.confirm("two").is_err());
    assert_eq!(journal.confirm("one").unwrap(), expected);
    drop(journal);

    let mut journal = Journal::open(&path, &policy).unwrap();
    assert!(journal.pending().unwrap().is_none());
    assert_eq!(
        journal.reserve("one", &screen, &screen).unwrap(),
        Reservation::AlreadyConfirmed
    );
    assert!(
        journal
            .reserve("one", &Screen::Unknown, &Screen::Unknown)
            .is_err()
    );
    assert!(journal.reserve("two", &screen, &screen).is_err());
    assert_eq!(journal.confirm("one").unwrap(), expected);
    assert_eq!(journal.usage().unwrap(), expected);
}

#[test]
fn persisted_reservations_cover_draws_reset_gifts_and_all_enhancements() {
    check_restart(
        "{mode: friend_points, pool: regular, max_draws: 10, max_points: 2000}",
        "{screen: friend_points, pool: regular, draws: 10, points: 3000, cost: 2000, free_slots: 10}",
        Usage {
            count: 10,
            spent: 2000,
            ..Usage::default()
        },
    );
    check_restart(
        "{mode: lottery, event: winter, first_box: 1, max_boxes: 2, max_draws: 10, max_currency: 20}",
        "{screen: lottery, event: winter, box_number: 1, draws: 10, currency: 20, cost: 20, gift_slots: 10}",
        Usage {
            count: 10,
            spent: 20,
            ..Usage::default()
        },
    );
    check_restart(
        "{mode: lottery, event: winter, first_box: 1, max_boxes: 2, max_draws: 10, max_currency: 20}",
        "{screen: reset, event: winter, box_number: 1, remaining: 0, reset_available: true, next_draw: {draws: 10, currency: 20, cost: 20, gift_slots: 10}}",
        Usage {
            resets: 1,
            ..Usage::default()
        },
    );
    check_restart(
        "{mode: gifts, item: ember, max_stack: 5, max_total: 5}",
        "{screen: gift, row: row1, item: ember, quantity: 5, free_slots: 7}",
        Usage {
            count: 5,
            ..Usage::default()
        },
    );
    for target in [
        "kind: servant, id: a",
        "kind: craft_essence, id: a",
        "kind: skill, id: a, slot: 2",
    ] {
        check_restart(
            &format!(
                "{{mode: enhance, target: {{{target}}}, goal: 9, max_qp: 90, materials: {{x: 2}}}}"
            ),
            &format!(
                "{{screen: enhance, target: {{{target}}}, current: 8, after: 9, level_cap: 10, qp: 100, cost: 90, selected_total: 2, selected: [{{item: x, quantity: 2, stock: 2, protected: false, equipped: false}}]}}"
            ),
            Usage {
                spent: 90,
                level: Some(9),
                materials: BTreeMap::from([("x".to_owned(), 2)]),
                ..Usage::default()
            },
        );
    }
}

#[test]
fn rejected_batches_leave_usage_available_and_cannot_change_the_policy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("actions.sqlite3");
    let policy =
        "{mode: enhance, target: {kind: servant, id: a}, goal: 9, max_qp: 90, materials: {x: 2}}";
    let mut journal = Journal::open(&path, &serde_yaml_ng::from_str(policy).unwrap()).unwrap();
    let mut screen = Screen::Enhance {
        ce_bomb: None,
        exp: None,
        target: Target::Servant { id: "a".into() },
        current: 8,
        after: 9,
        level_cap: 10,
        qp: 100,
        cost: 90,
        selected_total: 3,
        selected: vec![
            Material {
                item: "x".into(),
                quantity: 2,
                stock: 2,
                protected: false,
                equipped: false,
                copy: None,
            },
            Material {
                item: "y".into(),
                quantity: 1,
                stock: 1,
                protected: false,
                equipped: false,
                copy: None,
            },
        ],
    };
    assert!(journal.reserve("one", &screen, &screen).is_err());
    assert!(journal.pending().unwrap().is_none());
    assert_eq!(journal.usage().unwrap(), Usage::default());
    let Screen::Enhance {
        selected,
        selected_total,
        ..
    } = &mut screen
    else {
        unreachable!()
    };
    selected.pop();
    *selected_total = 2;
    assert_eq!(
        journal.reserve("one", &screen, &screen).unwrap(),
        Reservation::Reserved
    );
    assert_eq!(journal.confirm("one").unwrap().spent, 90);
    drop(journal);
    let new_policy = serde_yaml_ng::from_str(&policy.replace("max_qp: 90", "max_qp: 180")).unwrap();
    assert!(Journal::open(&path, &new_policy).is_err());
    let journal = Journal::open(&path, &serde_yaml_ng::from_str(policy).unwrap()).unwrap();
    assert_eq!(journal.usage().unwrap().spent, 90);
}

#[test]
fn competing_writers_leave_only_one_pending_receipt() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("actions.sqlite3");
    let policy = Policy::FriendPoints {
        pool: "regular".into(),
        max_draws: 20,
        max_points: 4000,
        max_summons: None,
        allow_daily_free: false,
    };
    let mut screen = Screen::FriendPoints {
        pool: "regular".into(),
        draws: 10,
        points: 4000,
        cost: 2000,
        free_slots: 20,
    };

    let left = Journal::open(&path, &policy).unwrap();
    let right = Journal::open(&path, &policy).unwrap();
    let start = std::sync::Barrier::new(2);
    let (left, right) = std::thread::scope(|scope| {
        let reserve = |mut journal: Journal, receipt| {
            start.wait();
            journal.reserve(receipt, &screen, &screen)
        };
        let left = scope.spawn(move || reserve(left, "left"));
        let right = scope.spawn(move || reserve(right, "right"));
        (left.join().unwrap(), right.join().unwrap())
    });
    let (reserved, blocked) = match (left, right) {
        (Ok(Reservation::Reserved), Err(_)) => ("left", "right"),
        (Err(_), Ok(Reservation::Reserved)) => ("right", "left"),
        outcomes => panic!("expected exactly one reservation, got {outcomes:?}"),
    };

    let mut journal = Journal::open(&path, &policy).unwrap();
    assert_eq!(
        journal.pending().unwrap(),
        Some((reserved.to_owned(), screen.clone()))
    );
    assert_eq!(journal.confirm(reserved).unwrap().spent, 2000);
    let Screen::FriendPoints {
        points, free_slots, ..
    } = &mut screen
    else {
        unreachable!()
    };
    *points = 2000;
    *free_slots = 10;
    assert_eq!(
        journal.reserve(blocked, &screen, &screen).unwrap(),
        Reservation::Reserved
    );
    assert_eq!(journal.confirm(blocked).unwrap().spent, 4000);
}

#[test]
fn live_receipts_cannot_be_settled_by_offline_input_or_a_new_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("test.sqlite3");
    let policy = super::Policy::Gifts(super::GiftPlan {
        select_gifts: false,
        max_gift_rows: 0,
        max_scrolls: 0,
        item: Some("ember".into()),
        max_stack: Some(5),
        max_total: 10,
        items: None,
    });
    let screen = super::Screen::Gift {
        item: "ember".into(),
        row: "r1".into(),
        quantity: 5,
        free_slots: 10,
    };
    let mut live = super::Journal::live(&db, &policy, "profile").unwrap();
    assert_eq!(
        live.reserve("a", &screen, &screen).unwrap(),
        super::Reservation::Reserved
    );
    drop(live);
    assert!(super::Journal::open(&db, &policy).is_err());
    assert!(super::Journal::live(&db, &policy, "changed").is_err());
    let live = super::Journal::live(&db, &policy, "profile").unwrap();
    assert_eq!(live.pending().unwrap(), Some(("a".to_string(), screen)));
    assert_eq!(live.usage().unwrap().count, 5);
}

#[test]
fn daily_free_is_opt_in_and_must_never_fall_back_to_paid() {
    let policy =
        "mode: friend_points, pool: regular, max_draws: 20, max_points: 0, allow_daily_free: true";
    let free = "screen: daily_free, pool: regular, draws: 10, free_slots: 10, free: true";
    let usage = check(policy, free).unwrap();
    assert_eq!((usage.daily_free, usage.count, usage.spent), (true, 10, 0));
    assert!(check(&policy.replace(", allow_daily_free: true", ""), free).is_err());
    for bad in [
        free.replace("10, free:", "9, free:"),
        free.replace("true", "false"),
        free.replace("regular", "limited"),
        free.replace(", free: true", ""),
    ] {
        assert!(check(policy, &bad).is_err());
    }
    let debit =
        "screen: friend_points, pool: regular, draws: 10, free_slots: 10, points: 2000, cost: 2000";
    assert!(check(policy, debit).is_err());
    assert!(check(policy, &debit.replace("cost: 2000", "cost: 0")).is_err());
    let plan:Review=serde_yaml_ng::from_str(&format!("policy: {{{policy}}}\nobservations:\n  - {{receipt: a, before: &f {{{free}}}, recheck: *f, confirmed: true}}\n  - {{receipt: b, before: *f, recheck: *f, confirmed: true}}")).unwrap();
    let mut db = Journal::memory(&plan.policy).unwrap();
    assert!(db.replay(&plan).is_err());
    assert_eq!(db.usage().unwrap(), usage);
}

#[test]
fn friend_points_summon_cap_counts_confirmations_including_daily_free() {
    let policy = "mode: friend_points, pool: regular, max_draws: 200, max_points: 90000, allow_daily_free: true";
    let paid = "screen: friend_points, pool: regular, draws: 100, free_slots: 100, points: 90000, cost: 20000";
    let free = "screen: daily_free, pool: regular, draws: 10, free_slots: 100, free: true";
    let plan = |policy: &str| {
        serde_yaml_ng::from_str::<Review>(&format!(
            "policy: {{{policy}}}\nobservations:\n  - {{receipt: daily, before: &f {{{free}}}, recheck: *f, confirmed: true}}\n  - {{receipt: paid, before: &p {{{paid}}}, recheck: *p, confirmed: true}}"
        ))
        .unwrap()
    };
    let without = plan(policy);
    let usage = replay(&without).unwrap();
    assert_eq!((usage.count, usage.spent, usage.summons), (110, 20000, 0));
    assert!(
        serde_json::to_value(&usage)
            .unwrap()
            .get("summons")
            .is_none()
    );
    assert!(
        serde_json::to_value(&without.policy)
            .unwrap()
            .get("max_summons")
            .is_none()
    );

    let limited = format!("{policy}, max_summons: 2");
    let review = plan(&limited);
    let mut journal = Journal::memory(&review.policy).unwrap();
    let [daily, regular] = review.observations.as_slice() else {
        panic!()
    };
    for (index, observation) in [daily, regular].into_iter().enumerate() {
        let count = index as u32 + 1;
        assert!(!operation::reached(
            &review.policy,
            &journal.usage().unwrap()
        ));
        assert_eq!(
            journal
                .reserve(
                    &observation.receipt,
                    &observation.before,
                    &observation.recheck
                )
                .unwrap(),
            Reservation::Reserved
        );
        assert_eq!(journal.usage().unwrap().summons, count);
        assert_eq!(
            journal
                .reserve(
                    &observation.receipt,
                    &observation.before,
                    &observation.recheck
                )
                .unwrap(),
            Reservation::Pending
        );
        assert_eq!(
            journal.confirm(&observation.receipt).unwrap().summons,
            count
        );
    }
    let usage = journal.usage().unwrap();
    assert_eq!((usage.count, usage.spent, usage.summons), (110, 20000, 2));
    assert!(operation::reached(&review.policy, &usage));
    assert!(
        journal
            .reserve("over-cap", &regular.before, &regular.recheck)
            .is_err()
    );
    assert_eq!(journal.usage().unwrap(), usage);

    for denied in [
        limited.replace("max_summons: 2", "max_summons: 1"),
        limited.replace("max_draws: 200", "max_draws: 109"),
        limited.replace("max_points: 90000", "max_points: 19999"),
    ] {
        assert!(replay(&plan(&denied)).is_err());
    }
    let zero = limited.replace("max_summons: 2", "max_summons: 0");
    assert!(check(&zero, free).is_err());
    assert!(check(&zero, paid).is_err());
}

#[test]
fn experience_only_progress_is_pinned_to_the_next_attempt_even_after_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("xp.sqlite3");
    let policy:Policy=serde_yaml_ng::from_str("{mode: enhance, target: {kind: craft_essence,id: base}, goal: 35, max_qp: 180, materials: {fodder: 3}}").unwrap();
    let screen = |remaining: u32, gain: u32, after: u32| -> Screen {
        serde_json::from_value(serde_json::json!({"screen":"enhance","target":{"kind":"craft_essence","id":"base"},"current":32,"after":after,"level_cap":50,"qp":200,"cost":60,"selected_total":1,"selected":[{"item":"fodder","quantity":1,"stock":4,"protected":false,"equipped":false}],"exp":{"remaining":remaining,"gain":gain}})).unwrap()
    };
    let mut j = Journal::open(&path, &policy).unwrap();
    for bad in [
        screen(3000, 0, 32),
        screen(3000, 3000, 32),
        screen(3000, 1000, 33),
    ] {
        assert!(j.reserve("bad", &bad, &bad).is_err());
    }
    let first = screen(3000, 1000, 32);
    assert_eq!(
        j.reserve("one", &first, &first).unwrap(),
        Reservation::Reserved
    );
    assert_eq!(j.confirm("one").unwrap().remaining_exp, Some(2000));
    drop(j);
    let mut j = Journal::open(&path, &policy).unwrap();
    assert!(j.reserve("stale", &first, &first).is_err());
    let last = screen(2000, 2000, 33);
    assert_eq!(
        j.reserve("two", &last, &last).unwrap(),
        Reservation::Reserved
    );
    let used = j.confirm("two").unwrap();
    assert_eq!(
        (used.spent, used.level, used.remaining_exp),
        (120, Some(33), None)
    );
}

#[test]
fn ce_bomb_requires_a_second_allowed_level_one_copy_per_base() {
    let plan = "mode: enhance, target: {kind: craft_essence, id: a}, goal: 9, max_qp: 300, materials: {a: 3}, ce_bomb: {rarity: 1, max_bases: 2}";
    let screen = "screen: enhance, target: {kind: craft_essence, id: a}, current: 1, after: 9, level_cap: 10, qp: 300, cost: 90, selected_total: 1, selected: [{item: a, quantity: 1, stock: 2, protected: false, equipped: false}], ce_bomb: {base_rarity: 1, duplicate_rarity: 1, duplicate_id: a, duplicate_level: 1}";
    assert_eq!(check(plan, screen).unwrap().count, 1);
    for invalid in [
        "stock: 1",
        "protected: true",
        "equipped: true",
        "duplicate_level: 2",
        "duplicate_id: b",
        "current: 2",
        "after: 8",
        "base_rarity: 2",
        "duplicate_rarity: 2",
    ] {
        let key = invalid.split(':').next().unwrap();
        let original = screen
            .split(['{', ',', '}'])
            .map(str::trim)
            .find(|s| s.starts_with(&format!("{key}:")))
            .unwrap();
        assert!(
            check(plan, &screen.replace(original, invalid)).is_err(),
            "{invalid}"
        );
    }
    assert!(
        check(
            &plan.replace("craft_essence", "servant"),
            &screen.replace("craft_essence", "servant")
        )
        .is_err()
    );
    let policy = serde_yaml_ng::from_str(&format!("{{{plan}}}")).unwrap();
    let mut journal = Journal::memory(&policy).unwrap();
    for (i, balance) in [300, 210, 120].iter().enumerate() {
        let obs = serde_yaml_ng::from_str(&format!(
            "{{{}}}",
            screen.replace("qp: 300", &format!("qp: {balance}"))
        ))
        .unwrap();
        let receipt = i.to_string();
        let reserved = journal.reserve(&receipt, &obs, &obs);
        if i == 2 {
            assert!(reserved.is_err());
        } else {
            assert_eq!(reserved.unwrap(), Reservation::Reserved);
            assert_eq!(journal.confirm(&receipt).unwrap().count, i as u32 + 1);
        }
    }
    assert_eq!(journal.usage().unwrap().spent, 180);
}

#[test]
fn redirect_is_not_an_ascension_or_permission_to_spend_a_grail() {
    let plan = "mode: enhance, target: {kind: servant, id: unit}, goal: 80, max_qp: 200, materials: {gem: 2}";
    let menu = "screen: redirect, target: {kind: servant, id: unit}, current: 60, level_cap: 60, stage: 1, destination: ascension";
    let asc = "screen: ascend, target: {kind: servant, id: unit}, current: 60, level_cap: 60, stage: 1, next_cap: 70, qp: 300, cost: 90, selected_total: 2, selected: [{item: gem, quantity: 2, stock: 2, equipped: false, protected: false}]";
    let redirect = format!("{plan}, redirect: ascension");
    assert!(check(plan, menu).is_err());
    assert!(check(&redirect, asc).is_err());
    assert!(check(&redirect, &menu.replace("ascension", "grail")).is_err());
    assert!(check(&redirect, &menu.replace("stage: 1", "stage: 4")).is_err());
    let both = format!("{redirect}, ascend_to: 2");
    for (a, b) in [
        ("stage: 1", "stage: 2"),
        ("next_cap: 70", "next_cap: 60"),
        ("stock: 2", "stock: 1"),
        ("cost: 90", "cost: 201"),
        ("current: 60", "current: 59"),
        ("item: gem", "item: grail"),
    ] {
        assert!(check(&both, &asc.replace(a, b)).is_err());
    }
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("trial");
    let policy = serde_yaml_ng::from_str(&format!("{{{both}}}")).unwrap();
    let mut journal = Journal::open(&db, &policy).unwrap();
    let parse = |value: &str| serde_yaml_ng::from_str::<Screen>(&format!("{{{value}}}")).unwrap();
    let m = parse(menu);
    assert_eq!(
        journal.reserve("menu", &m, &m).unwrap(),
        Reservation::Reserved
    );
    assert_eq!(journal.confirm("menu").unwrap().spent, 0);
    drop(journal);
    let mut journal = Journal::open(&db, &policy).unwrap();
    assert!(journal.reserve("menu2", &m, &m).is_err());
    let a = parse(asc);
    assert_eq!(
        journal.reserve("asc", &a, &a).unwrap(),
        Reservation::Reserved
    );
    let progress = journal.confirm("asc").unwrap();
    assert_eq!(
        (progress.spent, progress.stage, progress.cap),
        (90, Some(2), Some(70))
    );
    assert!(journal.reserve("again", &a, &a).is_err());
}

#[test]
fn multiple_ce_materials_reserve_the_matching_level_one_copy_within_the_slot_cap() {
    let policy: Policy = serde_yaml_ng::from_str(
        "mode: enhance
target: {kind: craft_essence, id: base}
goal: 9
pick_materials: true
max_pick_materials: 2
max_qp: 100
ce_bomb: {rarity: 2, max_bases: 1}
materials: {base: 1, other: 1, extra: 1}",
    )
    .unwrap();
    let target = Target::CraftEssence { id: "base".into() };
    let empty = InventorySelection {
        returning: false,
        page: None,
        base_slot: None,
        target: target.clone(),
        current: 1,
        level_cap: 10,
        selected: BTreeMap::new(),
    };
    let fodder = Material {
        item: "other".into(),
        quantity: 1,
        stock: 1,
        protected: false,
        equipped: false,
        copy: None,
    };
    let duplicate = Material {
        item: "base".into(),
        stock: 2,
        ..fodder.clone()
    };
    let mut usage = Usage::default();
    assert!(
        policy
            .review(
                &Screen::SelectMaterial {
                    projection: None,
                    selection: empty.clone(),
                    slot: "bad".into(),
                    material: Material {
                        stock: 1,
                        ..duplicate.clone()
                    },
                },
                &mut usage
            )
            .is_err()
    );
    policy
        .review(
            &Screen::SelectMaterial {
                projection: None,
                selection: empty,
                slot: "first".into(),
                material: fodder.clone(),
            },
            &mut usage,
        )
        .unwrap();
    let selected = usage.material_inventory.clone().unwrap();
    assert!(
        policy
            .review(
                &Screen::ReviewMaterials {
                    projection: None,
                    selection: selected.clone()
                },
                &mut usage
            )
            .is_err()
    );
    assert!(
        policy
            .review(
                &Screen::SelectMaterial {
                    projection: None,
                    selection: selected.clone(),
                    slot: "second".into(),
                    material: Material {
                        item: "extra".into(),
                        ..fodder.clone()
                    },
                },
                &mut usage
            )
            .is_err()
    );
    policy
        .review(
            &Screen::SelectMaterial {
                projection: None,
                selection: selected,
                slot: "second".into(),
                material: duplicate.clone(),
            },
            &mut usage,
        )
        .unwrap();
    assert_eq!(usage.spent, 0);
    assert!(usage.materials.is_empty());
    policy
        .review(
            &Screen::Enhance {
                target,
                current: 1,
                after: 9,
                level_cap: 10,
                qp: 100,
                cost: 90,
                ce_bomb: Some(BombProof {
                    base_slot: None,
                    base_rarity: 2,
                    duplicate_rarity: 2,
                    duplicate_level: 1,
                    duplicate_id: "base".into(),
                }),
                selected_total: 2,
                selected: vec![duplicate, fodder],
                exp: None,
            },
            &mut usage,
        )
        .unwrap();
    assert_eq!((usage.spent, usage.count), (90, 1));
    assert_eq!(
        usage.materials,
        BTreeMap::from([("base".into(), 1), ("other".into(), 1)])
    );
    assert!(usage.material_inventory.is_none());
}

#[test]
fn ce_base_and_duplicate_stay_bound_across_inventory_and_confirmation() {
    let policy: Policy = serde_yaml_ng::from_str(
        "mode: enhance
target: {kind: craft_essence, id: base}
goal: 9
pick_materials: true
max_pick_materials: 2
max_qp: 100
ce_bomb: {rarity: 2, max_bases: 1, select_base: true}
materials: {base: 1, filler: 1}",
    )
    .unwrap();
    let target = Target::CraftEssence { id: "base".into() };
    let base = CeBaseSelection {
        slot: "base-row".into(),
        duplicate_slot: "duplicate-row".into(),
        item: "base".into(),
        level: 1,
        rarity: 2,
    };
    let mut usage = Usage::default();
    assert!(
        policy
            .review(
                &Screen::SelectCeBase {
                    base: CeBaseSelection {
                        duplicate_slot: base.slot.clone(),
                        ..base.clone()
                    }
                },
                &mut usage
            )
            .is_err()
    );
    policy
        .review(&Screen::SelectCeBase { base: base.clone() }, &mut usage)
        .unwrap();
    let open = Screen::OpenCeMaterials {
        base_slot: base.slot.clone(),
        target: target.clone(),
        level: 1,
        rarity: 2,
        selected_total: 0,
    };
    let wrong_open = Screen::OpenCeMaterials {
        base_slot: base.duplicate_slot.clone(),
        target: target.clone(),
        level: 1,
        rarity: 2,
        selected_total: 0,
    };
    assert!(policy.review(&wrong_open, &mut usage).is_err());
    assert!(!usage.ce_base.as_ref().unwrap().materials_open);
    policy.review(&open, &mut usage).unwrap();
    assert!(policy.review(&open, &mut usage).is_err());
    let inventory = InventorySelection {
        returning: false,
        page: None,
        base_slot: Some(base.slot.clone()),
        target: target.clone(),
        current: 1,
        level_cap: 10,
        selected: BTreeMap::new(),
    };
    let duplicate = Material {
        item: "base".into(),
        quantity: 1,
        stock: 2,
        protected: false,
        equipped: false,
        copy: Some(MaterialCopy {
            slot_id: base.duplicate_slot.clone(),
            level: base.level,
            rarity: base.rarity,
        }),
    };
    for slot in [&base.slot, &"wrong-duplicate".to_owned()] {
        assert!(
            policy
                .review(
                    &Screen::SelectMaterial {
                        projection: None,
                        selection: inventory.clone(),
                        slot: slot.clone(),
                        material: duplicate.clone(),
                    },
                    &mut usage
                )
                .is_err()
        );
    }
    policy
        .review(
            &Screen::SelectMaterial {
                projection: None,
                selection: inventory,
                slot: base.duplicate_slot.clone(),
                material: duplicate.clone(),
            },
            &mut usage,
        )
        .unwrap();
    let copy = duplicate.copy.clone().unwrap();
    for (base_slot, material_copy, allowed) in [
        (base.duplicate_slot.clone(), Some(copy.clone()), false),
        (base.slot.clone(), None, false),
        (
            base.slot.clone(),
            Some(MaterialCopy {
                slot_id: "different-copy".into(),
                ..copy.clone()
            }),
            false,
        ),
        (
            base.slot.clone(),
            Some(MaterialCopy {
                level: 3,
                ..copy.clone()
            }),
            false,
        ),
        (
            base.slot.clone(),
            Some(MaterialCopy {
                rarity: 1,
                ..copy.clone()
            }),
            false,
        ),
        (base.slot, Some(copy), true),
    ] {
        let before = usage.clone();
        let action = Screen::Enhance {
            target: target.clone(),
            current: 1,
            after: 9,
            level_cap: 10,
            qp: 100,
            cost: 90,
            ce_bomb: Some(BombProof {
                base_slot: Some(base_slot),
                base_rarity: 2,
                duplicate_rarity: 2,
                duplicate_level: 1,
                duplicate_id: "base".into(),
            }),
            selected_total: 1,
            selected: vec![Material {
                copy: material_copy,
                ..duplicate.clone()
            }],
            exp: None,
        };
        assert_eq!(policy.review(&action, &mut usage).is_ok(), allowed);
        if !allowed {
            assert_eq!(usage, before);
        }
    }
    assert!(usage.ce_base.is_none() && usage.material_inventory.is_none());
    assert_eq!((usage.count, usage.spent), (1, 90));
}

#[test]
fn ce_allowlist_keeps_active_identity_and_excludes_other_bases_and_used_slots() {
    let policy: Policy = serde_yaml_ng::from_str(
        "mode: enhance
target: {kind: craft_essence, id: first}
goal: 9
max_qp: 200
pick_materials: true
max_pick_materials: 2
ce_bomb: {rarity: 2, max_bases: 2, select_base: true, base_ids: [first, second]}
materials: {first: 2, second: 1, filler: 2}",
    )
    .unwrap();
    let base = CeBaseSelection {
        slot: "base-2".into(),
        duplicate_slot: "duplicate-2".into(),
        item: "second".into(),
        level: 1,
        rarity: 2,
    };
    let mut usage = Usage {
        count: 1,
        spent: 90,
        used_ce_slots: ["base-1".into(), "duplicate-1".into()].into(),
        materials: [("first".into(), 1)].into(),
        ..Default::default()
    };
    for invalid in [
        CeBaseSelection {
            slot: "base-1".into(),
            ..base.clone()
        },
        CeBaseSelection {
            duplicate_slot: "duplicate-1".into(),
            ..base.clone()
        },
        CeBaseSelection {
            item: "filler".into(),
            ..base.clone()
        },
        CeBaseSelection {
            rarity: 1,
            ..base.clone()
        },
    ] {
        assert!(
            policy
                .review(&Screen::SelectCeBase { base: invalid }, &mut usage)
                .is_err()
        );
    }
    policy
        .review(&Screen::SelectCeBase { base: base.clone() }, &mut usage)
        .unwrap();
    let open = |id: &str| Screen::OpenCeMaterials {
        base_slot: base.slot.clone(),
        target: Target::CraftEssence { id: id.into() },
        level: 1,
        rarity: 2,
        selected_total: 0,
    };
    assert!(policy.review(&open("first"), &mut usage).is_err());
    policy.review(&open("second"), &mut usage).unwrap();

    let selection = InventorySelection {
        returning: false,
        base_slot: Some(base.slot),
        page: None,
        target: Target::CraftEssence {
            id: "second".into(),
        },
        current: 1,
        level_cap: 10,
        selected: BTreeMap::new(),
    };
    let select = |item: &str, slot: &str, selection: InventorySelection| Screen::SelectMaterial {
        selection,
        slot: slot.into(),
        material: Material {
            item: item.into(),
            quantity: 1,
            stock: 3,
            protected: false,
            equipped: false,
            copy: Some(MaterialCopy {
                slot_id: slot.into(),
                level: 1,
                rarity: 2,
            }),
        },
        projection: None,
    };
    assert!(
        policy
            .review(&select("first", "fodder", selection.clone()), &mut usage)
            .is_err()
    );
    assert!(
        policy
            .review(
                &select("filler", "duplicate-1", selection.clone()),
                &mut usage
            )
            .is_err()
    );
    assert!(
        policy
            .review(
                &select(
                    "second",
                    "duplicate-2",
                    InventorySelection {
                        target: Target::CraftEssence { id: "first".into() },
                        ..selection.clone()
                    }
                ),
                &mut usage
            )
            .is_err()
    );
    let mut paged = usage.clone();
    let mut selection_on_page = InventorySelection {
        page: Some(1),
        ..selection.clone()
    };
    let navigate = |selection: &InventorySelection, next_page| Screen::AdvanceMaterialPage {
        selection: selection.clone(),
        next_page,
        projection: None,
    };
    assert!(
        policy
            .review(
                &select("filler", "allowed-copy", selection_on_page.clone()),
                &mut paged
            )
            .is_err()
    );
    assert!(
        policy
            .review(&navigate(&selection_on_page, 3), &mut paged)
            .is_err()
    );
    policy
        .review(&navigate(&selection_on_page, 2), &mut paged)
        .unwrap();
    selection_on_page = paged.material_inventory.clone().unwrap();
    assert!(
        policy
            .review(&navigate(&selection_on_page, 1), &mut paged)
            .is_err()
    );
    policy
        .review(
            &select("second", "duplicate-2", selection_on_page),
            &mut paged,
        )
        .unwrap();
    selection_on_page = paged.material_inventory.clone().unwrap();
    policy
        .review(&navigate(&selection_on_page, 1), &mut paged)
        .unwrap();
    selection_on_page = paged.material_inventory.clone().unwrap();
    assert!(selection_on_page.returning);
    assert!(
        policy
            .review(&navigate(&selection_on_page, 2), &mut paged)
            .is_err()
    );
    policy
        .review(
            &select("filler", "allowed-copy", selection_on_page),
            &mut paged,
        )
        .unwrap();
    assert_eq!(paged.spent, usage.spent);
    assert_eq!(paged.materials, usage.materials);
    assert_eq!(paged.material_inventory.unwrap().selected.len(), 2);
    policy
        .review(&select("second", "duplicate-2", selection), &mut usage)
        .unwrap();
    assert_eq!(usage.spent, 90);
}

#[test]
fn gift_checkbox_prefix_and_budget_are_required_for_every_row() {
    let policy = |cap: u32| {
        serde_json::from_value::<Policy>(serde_json::json!({
        "mode":"gifts","item":"ember","max_stack":5,"max_total":9,"select_gifts":true,"max_gift_rows":cap
    })).unwrap()
    };
    let row = |id: &str, n| GiftRow {
        row: id.into(),
        item: "ember".into(),
        quantity: n,
    };
    let first = row("a", 2);
    let second = row("b", 5);
    let select = |gift, previous_gifts: Vec<GiftRow>| Screen::SelectGift {
        gift,
        free_slots: 7,
        selected_total: previous_gifts.len() as u32,
        previous_gifts,
    };
    let receive = |previous: GiftRow, gift: GiftRow, free_slots| Screen::ReceiveGift {
        gift,
        previous_gifts: vec![previous],
        free_slots,
        selected_total: 2,
    };
    let mut state = Usage {
        count: 2,
        ..Usage::default()
    };
    let p = policy(2);
    p.review(&select(first.clone(), vec![]), &mut state)
        .unwrap();
    let pick = select(second.clone(), vec![first.clone()]);
    for cap in [0, 1, 100] {
        assert!(policy(cap).review(&pick, &mut state).is_err());
    }
    assert!(
        p.review(&select(first.clone(), vec![first.clone()]), &mut state)
            .is_err()
    );
    p.review(&pick, &mut state).unwrap();
    assert_eq!(state.count, 2);
    let saved = state.clone();
    for invalid in [
        receive(second.clone(), first.clone(), 7),
        receive(first.clone(), second.clone(), 6),
        receive(first.clone(), row("b", 4), 7),
    ] {
        assert!(p.review(&invalid, &mut state).is_err());
        assert_eq!(saved, state);
    }
    let receipt = receive(first, second, 7);
    let mut insufficient = Usage {
        count: 3,
        ..saved.clone()
    };
    assert!(p.review(&receipt, &mut insufficient).is_err());
    p.review(&receipt, &mut state).unwrap();
    assert_eq!(state.count, 9);
    assert!(state.selected_gift.is_none() && state.previous_gifts.is_empty());
    assert!(p.review(&receipt, &mut state).is_err());
}

#[test]
fn skill_shortage_is_opt_in_exact_and_durable_without_spend() {
    let plan = "mode: skill_upgrade, servant: base, skill_goals: {1: 9, 2: 9}, max_qp: 100, materials: {stone: 4}";
    let screen = "screen: skip_skill_shortage, servant: base, slot: 1, current: 8, shortage: {material: stone, required: 2, stock: 0}";
    assert!(check(plan, screen).is_err());
    let opt_in = format!("{plan}, skip_material_shortages: true");
    for evidence in [
        screen.replace("stock: 0", "stock: 2"),
        screen.replace("stock: 0", "stock: null"),
        screen.replace("servant: base", "servant: other"),
        screen.replace("slot: 1", "slot: 2"),
        screen.replace("current: 8", "current: 9"),
    ] {
        assert!(check(&opt_in, &evidence).is_err());
    }
    let usage = check(&opt_in, screen).unwrap();
    assert_eq!(usage.spent, 0);
    assert!(usage.materials.is_empty());
    assert_eq!(usage.skill_levels, BTreeMap::from([(1, 8)]));
    assert_eq!(usage.skill_shortages[&1].stock, 0);
    check_restart(
        &format!("{{{opt_in}}}"),
        &format!("{{{screen}}}"),
        usage.clone(),
    );

    let policy: Policy = serde_yaml_ng::from_str(&format!("{{{opt_in}}}")).unwrap();
    let stale: Screen = serde_yaml_ng::from_str(&format!("{{{screen}}}")).unwrap();
    assert_eq!(policy.next_skill(&usage), Some((2, 9)));
    assert!(policy.review(&stale, &mut usage.clone()).is_err());
    let wrong_menu = Screen::OpenSkill {
        servant: "base".into(),
        slot: 2,
        locked_skills: BTreeSet::new(),
        levels: [Some(9), Some(7), None],
    };
    assert!(policy.review(&wrong_menu, &mut usage.clone()).is_err());
    let next_menu = Screen::OpenSkill {
        servant: "base".into(),
        slot: 2,
        locked_skills: BTreeSet::new(),
        levels: [Some(8), Some(7), None],
    };
    let mut continued = usage;
    policy.review(&next_menu, &mut continued).unwrap();
    assert_eq!(continued.skill_levels[&2], 7);
}

#[test]
fn mixed_gift_limits_are_independent_and_preserve_legacy_plans() {
    use serde_json::json;
    let configuration = json!({
        "mode":"gifts", "select_gifts":true, "max_gift_rows":2, "max_total":10,
        "items":[
            {"item":"gold_xp", "min_stack":3, "max_stack":5, "max_total":5},
            {"item":"silver_xp", "max_stack":4}
        ]
    });
    let policy: Policy = serde_json::from_value(configuration.clone()).unwrap();
    assert_eq!(serde_json::to_value(&policy).unwrap(), configuration);
    let legacy = json!({"mode":"gifts","item":"ember","max_stack":5,"max_total":10});
    let old: Policy = serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(serde_json::to_value(&old).unwrap(), legacy);
    for invalid in [
        json!({"items":[]}),
        json!({"items":[{"item":"gold_xp","max_stack":5},{"item":"gold_xp","max_stack":4}]}),
        json!({"items":[{"item":"gold_xp","min_stack":5,"max_stack":4},{"item":"silver_xp","max_stack":4}]}),
        json!({"select_gifts":false}),
        json!({"item":"ember","max_stack":5}),
    ] {
        let mut mixed = configuration.clone();
        mixed
            .as_object_mut()
            .unwrap()
            .extend(invalid.as_object().unwrap().clone());
        assert!(
            serde_json::from_value::<Policy>(mixed)
                .unwrap()
                .validate_plan()
                .is_err()
        );
    }

    let row = |at: &str, item: &str, quantity| GiftRow {
        row: at.into(),
        item: item.into(),
        quantity,
    };
    let gold = row("a", "gold_xp", 5);
    let silver = row("b", "silver_xp", 3);
    let choose = |gift, previous_gifts: Vec<GiftRow>| Screen::SelectGift {
        gift,
        free_slots: 8,
        selected_total: previous_gifts.len() as u32,
        previous_gifts,
    };
    let receive = |free_slots| Screen::ReceiveGift {
        gift: silver.clone(),
        previous_gifts: vec![gold.clone()],
        free_slots,
        selected_total: 2,
    };
    let mut usage = Usage::default();
    for invalid in [
        row("a", "gold_xp", 2),
        row("a", "gold_xp", 6),
        row("b", "silver_xp", 5),
        row("a", "other", 1),
    ] {
        assert!(policy.review(&choose(invalid, vec![]), &mut usage).is_err());
    }
    policy
        .review(&choose(gold.clone(), vec![]), &mut usage)
        .unwrap();
    assert!(
        policy
            .review(
                &choose(row("c", "gold_xp", 3), vec![gold.clone()]),
                &mut usage
            )
            .is_err()
    );
    policy
        .review(&choose(silver.clone(), vec![gold.clone()]), &mut usage)
        .unwrap();
    assert_eq!(usage.count, 0);
    assert!(usage.received_items.is_empty());
    assert!(policy.review(&receive(7), &mut usage).is_err());
    policy.review(&receive(8), &mut usage).unwrap();
    assert_eq!(usage.count, 8);
    assert_eq!(
        usage.received_items,
        BTreeMap::from([("gold_xp".into(), 5), ("silver_xp".into(), 3)])
    );
    let mut transfer = configuration.clone();
    transfer.as_object_mut().unwrap().remove("mode");
    let lottery: Policy = serde_json::from_value(json!({
        "mode":"lottery", "event":"winter", "first_box":1, "max_boxes":1,
        "max_draws":10, "max_currency":20, "on_full": transfer
    }))
    .unwrap();
    let mut boxed = Usage::default();
    assert!(
        lottery
            .review(&choose(gold.clone(), vec![]), &mut boxed)
            .is_err()
    );
    lottery
        .review(
            &Screen::LotteryFull {
                event: "winter".into(),
                box_number: 1,
                gift_slots: 0,
                full: true,
            },
            &mut boxed,
        )
        .unwrap();
    lottery
        .review(&choose(gold.clone(), vec![]), &mut boxed)
        .unwrap();
    lottery
        .review(&choose(silver.clone(), vec![gold.clone()]), &mut boxed)
        .unwrap();
    lottery.review(&receive(8), &mut boxed).unwrap();
    assert_eq!(boxed.count, 0);
    assert_eq!(boxed.received, Some(8));
    assert_eq!(boxed.received_items, usage.received_items);

    let mut restored: Usage =
        serde_json::from_value(serde_json::to_value(&usage).unwrap()).unwrap();
    assert!(policy.review(&choose(gold, vec![]), &mut restored).is_err());
    assert!(
        policy
            .review(&choose(silver, vec![]), &mut restored)
            .is_err()
    );
    policy
        .review(&choose(row("c", "silver_xp", 2), vec![]), &mut restored)
        .unwrap();
    usage.received_items.clear();
    assert!(
        policy
            .review(&choose(row("c", "silver_xp", 2), vec![]), &mut usage)
            .is_err()
    );
}

#[test]
fn skill_lock_evidence_cannot_override_prior_levels_or_be_reinterpreted_as_a_level() {
    let plan = |enabled| {
        serde_json::from_value::<Policy>(serde_json::json!({
            "mode": "skill_upgrade",
            "servant": "fixture",
            "skill_goals": {"1": 10, "2": 9},
            "skip_locked_skills": enabled,
            "max_qp": 100,
            "materials": {"gem": 2}
        }))
        .unwrap()
    };
    let menu = |levels, locked_skills| Screen::OpenSkill {
        servant: "fixture".into(),
        slot: 2,
        levels,
        locked_skills,
    };

    let proof = menu([None, Some(8), None], [1].into());
    assert!(plan(false).review(&proof, &mut Usage::default()).is_err());
    assert!(
        plan(true)
            .review(
                &menu([None, Some(8), None], BTreeSet::new()),
                &mut Usage::default()
            )
            .is_err()
    );
    let mut recorded = Usage {
        skill_levels: [(1, 9)].into(),
        ..Default::default()
    };
    assert!(plan(true).review(&proof, &mut recorded).is_err());
    assert_eq!(recorded.skill_levels, [(1, 9)].into());

    let mut usage = Usage::default();
    plan(true).review(&proof, &mut usage).unwrap();
    assert_eq!(usage.locked_skills, [1].into());
    assert_eq!(usage.skill_levels, [(2, 8)].into());
    assert_eq!(plan(true).next_skill(&usage), Some((2, 9)));
    let stale = usage.clone();
    assert!(
        plan(true)
            .review(&menu([Some(9), Some(8), None], BTreeSet::new()), &mut usage)
            .is_err()
    );
    assert_eq!(usage, stale);
}

#[test]
fn gift_review_lists_planned_excluded_and_remaining() {
    use serde_json::json;
    let mixed: Policy = serde_json::from_value(json!({
        "mode":"gifts", "select_gifts":true, "max_gift_rows":3, "max_total":12,
        "items":[
            {"item":"gold_xp", "min_stack":2, "max_stack":4, "max_total":6},
            {"item":"silver_xp", "max_stack":5, "max_total":5}
        ]
    }))
    .unwrap();
    let gold = GiftRow {
        row: "r2".into(),
        item: "gold_xp".into(),
        quantity: 3,
    };
    let excluded = gifts::ExcludedGift {
        row: "r1".into(),
        item: "fou".into(),
        quantity: 3,
        reason: "受取対象が一致しません".into(),
    };
    let received = BTreeMap::from([("silver_xp".to_owned(), 2)]);
    let review = mixed.gift_plan().unwrap().review(
        9,
        2,
        &received,
        std::slice::from_ref(&gold),
        vec![excluded],
        1,
    );
    assert_eq!(
        serde_json::to_value(&review).unwrap(),
        json!({
            "free_slots": 9,
            "planned": [gold],
            "planned_total": 3,
            "remaining_slots": 6,
            "excluded": [{"row":"r1","item":"fou","quantity":3,"reason":"受取対象が一致しません"}],
            "unregistered": 1,
            "limits": [
                {"item":"gold_xp","min_stack":2,"max_stack":4,"received":0,"planned":3,"max_total":6},
                {"item":"silver_xp","min_stack":1,"max_stack":5,"received":2,"planned":0,"max_total":5}
            ],
            "total": {"received":2,"planned":3,"max_total":12}
        })
    );
    let single: Policy =
        serde_json::from_value(json!({"mode":"gifts","item":"ember","max_stack":5,"max_total":10}))
            .unwrap();
    let review = single
        .gift_plan()
        .unwrap()
        .review(7, 5, &BTreeMap::new(), &[], vec![], 0);
    assert_eq!(
        serde_json::to_value(&review.limits).unwrap(),
        json!([{"item":"ember","min_stack":1,"max_stack":5,"received":5,"planned":0,"max_total":10}])
    );
    assert_eq!((review.remaining_slots, review.total.received), (7, 5));
}

#[test]
fn gift_budget_shortage_names_each_limit() {
    use serde_json::json;
    let mixed: Policy = serde_json::from_value(json!({
        "mode":"gifts", "select_gifts":true, "max_gift_rows":3, "max_total":12,
        "items":[
            {"item":"gold_xp", "min_stack":2, "max_stack":4, "max_total":6},
            {"item":"silver_xp", "max_stack":5, "max_total":5}
        ]
    }))
    .unwrap();
    let used = BTreeMap::from([("gold_xp".to_owned(), 6), ("silver_xp".to_owned(), 5)]);
    let budget = mixed.gift_plan().unwrap().budget(9, 11, &used).unwrap();
    assert!(!budget.has_space());
    let message = budget.shortage();
    for part in ["gold_xp 6/6", "silver_xp 5/5", "合計 11/12", "空き枠 9"] {
        assert!(message.contains(part), "{message}");
    }
    let silver = BTreeMap::from([("silver_xp".to_owned(), 5)]);
    let room = mixed.gift_plan().unwrap().budget(1, 5, &silver).unwrap();
    assert!(!room.has_space() && room.shortage().contains("空き枠 1"));
}
