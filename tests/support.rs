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
