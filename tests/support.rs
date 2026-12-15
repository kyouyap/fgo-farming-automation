use fgo::{config::*, support::*, vision::Row};
fn quest() -> Quest {
    parse(include_str!("../examples/quest.yaml")).unwrap()
}
fn row() -> Row {
    Row {
        y: 0.45,
        name: quest().support.servant,
        np: Some("宝具".into()),
        skills: [Some(10); 3],
        panel: Some("owned".into()),
        ce: Some(48),
        friend: Some(true),
        mlb: Some(true),
        ..Row::default()
    }
}
#[test]
fn same_row_only() {
    let q = quest();
    let mut search = Search {
        ce: Some(48),
        ..Search::default()
    };
    for friend in [None, Some(false)] {
        let mut a = row();
        a.friend = friend;
        let mut b = row();
        b.mlb = Some(false);
        assert_eq!(choose(&[a, b], &q, &mut search), Choice::Scroll);
    }
    assert_eq!(choose(&[row(), row()], &q, &mut search), Choice::Pick(0));
    let mut a = row();
    a.y = 0.98;
    assert_eq!(choose(&[a], &q, &mut search), Choice::Scroll);
}
#[test]
fn skill_floor() {
    let mut q = quest();
    let mut r = row();
    r.skills = [Some(6), Some(10), Some(6)];
    for (min, expect) in [
        (Some(6), Choice::Pick(0)),
        (Some(7), Choice::Scroll),
        (None, Choice::Pick(0)),
    ] {
        q.support.min_skills = [Some(6), Some(10), min];
        assert_eq!(
            choose(
                &[r.clone()],
                &q,
                &mut Search {
                    ce: Some(48),
                    ..Default::default()
                }
            ),
            expect
        );
    }
    r.panel = Some("append".into());
    assert_eq!(
        choose(
            &[r],
            &q,
            &mut Search {
                ce: Some(48),
                ..Default::default()
            }
        ),
        Choice::Wait
    );
}
#[test]
fn refresh_limit() {
    let q = quest();
    let mut s = Search {
        end: true,
        ready: true,
        ..Default::default()
    };
    for _ in 0..3 {
        assert_eq!(choose(&[], &q, &mut s), Choice::Refresh);
    }
    assert_eq!(choose(&[], &q, &mut s), Choice::Stop);
    assert_eq!(s.refreshes, 3);
}

#[test]
fn grand_conditions_must_all_hold_on_the_same_row() {
    let q = parse(&include_str!("../examples/quest.yaml").replace(
        "support:",
        "support:
  grand: true
  min_level: 100
  min_np_level: 5
  min_class_score: 62
  min_grand_score: 16
  require_bond_np50: true
  reward_ce: 報酬
  reward_mlb: true",
    ))
    .unwrap();
    let mut search = Search {
        ce: Some(48),
        ..Default::default()
    };
    let mut good = serde_json::to_value(row()).unwrap();
    let mut bad = Vec::new();
    for (key, value, wrong) in [
        ("grand", true.into(), false.into()),
        ("level", 100.into(), 99.into()),
        ("np_level", 5.into(), 4.into()),
        ("class_score", 62.into(), 61.into()),
        ("grand_score", 16.into(), 15.into()),
        ("bond_np50", true.into(), false.into()),
        ("reward_ce_matched", true.into(), false.into()),
        ("reward_mlb", true.into(), false.into()),
    ] {
        good[key] = value;
        bad.push((key, wrong));
    }
    let valid: Row = serde_json::from_value(good.clone()).unwrap();
    assert_eq!(
        choose(std::slice::from_ref(&valid), &q, &mut search),
        Choice::Pick(0)
    );
    for (key, wrong) in bad {
        for value in [wrong, serde_json::Value::Null] {
            let mut changed = good.clone();
            changed[key] = value;
            let changed = serde_json::from_value(changed).unwrap();
            assert_eq!(
                choose(&[changed, valid.clone()], &q, &mut search),
                Choice::Pick(1),
                "{key}"
            );
        }
    }
}

#[test]
fn first_fallback_retains_friend_and_skill_requirements() {
    let mut q = quest();
    q.support.fallback = Some(SupportFallback::First);
    let mut search = Search {
        ce: Some(48),
        refreshes: q.support.max_refreshes,
        end: true,
        ..Default::default()
    };
    let mut unpreferred = row();
    unpreferred.name = None;
    unpreferred.ce = None;
    unpreferred.mlb = None;
    assert_eq!(
        choose(&[unpreferred.clone(), row()], &q, &mut search),
        Choice::Pick(1)
    );
    assert_eq!(
        choose(&[unpreferred.clone()], &q, &mut search),
        Choice::Wait
    );
    assert_eq!(
        choose(&[unpreferred.clone()], &q, &mut search),
        Choice::PickFirst(0)
    );
    unpreferred.friend = None;
    assert_eq!(
        choose(&[unpreferred.clone()], &q, &mut search),
        Choice::Manual
    );
    unpreferred.friend = Some(true);
    unpreferred.skills = [Some(1); 3];
    assert_eq!(choose(&[unpreferred], &q, &mut search), Choice::Manual);
}

#[test]
fn max_ascension_requires_a_positive_match_on_the_eligible_row() {
    let mut q = quest();
    q.support.max_ascended = true;
    let mut candidate = row();
    assert_eq!(reason(&candidate, &q, Some(48)), Some("最終再臨未確認"));
    candidate.max_ascended = Some(true);
    assert_eq!(reason(&candidate, &q, Some(48)), None);
    candidate.max_ascended = Some(false);
    assert!(reason(&candidate, &q, Some(48)).is_some());
}
