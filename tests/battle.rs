use fgo::{battle::*, config::*, vision::Observation, *};
fn q() -> Quest {
    let mut q = parse(include_str!("../examples/quest.yaml")).unwrap();
    q.turns[0].actions.clear();
    q.turns[1]
        .actions
        .retain(|a| matches!(a, Action::Np { .. }));
    q
}
fn frame(id: u64, wave: u8, turn: u32) -> Observation {
    Observation {
        id,
        wave: Some(wave),
        turn: Some(turn),
        screen: "battle".into(),
        ..Default::default()
    }
}
fn play(s: &mut Battle, q: &Quest, wave: u8, turn: u32) {
    let mut obs = frame(turn as u64 * 10, wave, turn);
    assert_eq!(next(q, s, &obs), Decision::Act(Intent::Attack));
    assert_eq!(next(q, s, &obs), Decision::Wait);
    obs.screen = "cards".into();
    obs.cards = [Some(Color::Arts); 5];
    for i in 0..3 {
        obs.id += 1;
        obs.picks = i;
        assert_eq!(next(q, s, &obs), Decision::Act(Intent::Card(i + 1)));
        assert_eq!(next(q, s, &obs), Decision::Wait);
    }
}
#[test]
fn stable_frame() {
    let mut s = Battle::default();
    play(&mut s, &q(), 1, 1);
    assert_eq!(next(&q(), &mut s, &frame(15, 1, 1)), Decision::Wait);
}
#[test]
fn wave_rules() {
    let q = q();
    let mut s = Battle::default();
    play(&mut s, &q, 1, 1);
    play(&mut s, &q, 1, 2);
    assert!(matches!(
        next(&q, &mut s, &frame(30, 1, 3)),
        Decision::Stop(_)
    ));
    let mut s = Battle::default();
    play(&mut s, &q, 1, 1);
    assert_eq!(
        next(&q, &mut s, &frame(20, 2, 2)),
        Decision::Act(Intent::Attack)
    );
    let mut cards = frame(21, 2, 2);
    cards.screen = "cards".into();
    assert!(matches!(next(&q, &mut s, &cards), Decision::Stop(_)));
}
#[test]
fn no_follow_up() {
    let mut q = q();
    q.turns[0].if_enemies_remain = None;
    let mut s = Battle::default();
    play(&mut s, &q, 1, 1);
    assert!(matches!(
        next(&q, &mut s, &frame(20, 1, 2)),
        Decision::Stop(_)
    ));
}
#[test]
fn skills_require_ack() {
    let q = parse(include_str!("../examples/quest.yaml")).unwrap();
    let mut s = Battle::default();
    let mut o = frame(1, 1, 1);
    o.ready = vec![4, 5];
    assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Skill(2, 1)));
    o.id += 1;
    assert_eq!(next(&q, &mut s, &o), Decision::Wait);
    o.id += 1;
    o.spent = vec![4];
    o.ready = vec![5];
    assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Skill(2, 2)));
    o.id += 1;
    o.screen = "target".into();
    assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Target(1)));
    o.id += 1;
    o.screen = "win".into();
    assert_eq!(next(&q, &mut s, &o), Decision::Done);
}
