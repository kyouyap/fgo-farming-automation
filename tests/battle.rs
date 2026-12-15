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

#[test]
fn mirrored_follow_up_obeys_yaml_and_does_not_repeat_skills_or_np() {
    let mut quest = q();
    quest.mirrored = true;
    let mut s = Battle::default();
    play(&mut s, &quest, 1, 1);
    let mut o = frame(20, 1, 2);
    o.master_open = Some(false);
    assert_eq!(next(&quest, &mut s, &o), Decision::Act(Intent::Attack));
    o.screen = "cards".into();
    o.nps = vec![1, 2, 3];
    o.cards = [
        Some(Color::Arts),
        Some(Color::Buster),
        Some(Color::Quick),
        Some(Color::Buster),
        None,
    ];
    for (i, slot) in [2, 4, 1].into_iter().enumerate() {
        o.id += 1;
        o.picks = i as u8;
        assert_eq!(next(&quest, &mut s, &o), Decision::Act(Intent::Card(slot)));
    }
    assert_eq!(
        next(&quest, &mut s, &frame(30, 1, 3)),
        Decision::Stop("追撃上限")
    );
}

fn mirrored_np_screen() -> (Quest, Battle, Observation) {
    let mut quest = q();
    quest.mirrored = true;
    quest.turns[0].actions = vec![Action::Np { np: 3 }, Action::Np { np: 1 }];
    let mut s = Battle::default();
    let mut o = frame(1, 1, 1);
    o.master_open = Some(false);
    o.capture_origins = Some(vision::CaptureOrigins {
        skills: 43,
        master: 117,
        cards: 86,
    });
    assert_eq!(next(&quest, &mut s, &o), Decision::Act(Intent::Attack));
    o.screen = "cards".into();
    o.id += 1;
    (quest, s, o)
}

#[test]
fn np_recheck_requires_one_complete_frame_and_never_replays_a_pick() {
    let (q, mut s, mut o) = mirrored_np_screen();
    for slot in [1, 3, 1, 3] {
        o.nps = vec![slot];
        assert_eq!(next(&q, &mut s, &o), Decision::Wait);
        o.id += 1;
    }
    o.nps = vec![1, 3];
    assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Np(3)));
    o.id += 1;
    o.picks = 1;
    o.nps.clear();
    assert_eq!(next(&q, &mut s, &o), Decision::Wait);
    o.id += 1;
    o.nps = vec![1];
    assert_eq!(next(&q, &mut s, &o), Decision::Act(Intent::Np(1)));
}

#[test]
fn np_recheck_stops_on_missing_np_or_changed_context() {
    for mode in 0..4 {
        let (q, mut s, mut o) = mirrored_np_screen();
        for _ in 0..4 {
            assert_eq!(next(&q, &mut s, &o), Decision::Wait);
            o.id += 1;
        }
        if mode != 0 {
            o.nps = vec![1, 3];
        }
        match mode {
            1 => o.geometry.window += 1,
            2 => o.picks = 1,
            3 => o.screen = "battle".into(),
            _ => {}
        }
        assert!(matches!(next(&q, &mut s, &o), Decision::Stop(_)));
    }
}

#[test]
fn follows_wave_chain_order_without_replaying_the_opening_turn() {
    let quest = parse(include_str!("../examples/multiwave.yaml")).unwrap();
    let mut state = Battle::default();
    for (turn, expected) in [(1, [1, 2, 3]), (2, [4, 1, 5]), (3, [5, 1, 2])] {
        let mut obs = frame(turn * 10, turn as u8, turn as u32);
        assert_eq!(
            next(&quest, &mut state, &obs),
            Decision::Act(Intent::Attack)
        );
        obs.screen = "cards".into();
        use Color::*;
        obs.cards = [Arts, Arts, Arts, Buster, Quick].map(Some);
        for (index, card) in expected.into_iter().enumerate() {
            obs.id += 1;
            obs.picks = index as u8;
            assert_eq!(
                next(&quest, &mut state, &obs),
                Decision::Act(Intent::Card(card))
            );
        }
    }
}

#[test]
fn chain_never_selects_an_unknown_card_or_substitutes_after_a_change() {
    let quest = parse(include_str!("../examples/multiwave.yaml")).unwrap();
    let mut state = Battle::default();
    let mut obs = frame(1, 1, 1);
    assert_eq!(
        next(&quest, &mut state, &obs),
        Decision::Act(Intent::Attack)
    );
    obs.screen = "cards".into();
    obs.id += 1;
    use Color::*;
    obs.cards = [None, Some(Arts), Some(Quick), None, Some(Buster)];
    assert_eq!(
        next(&quest, &mut state, &obs),
        Decision::Act(Intent::Card(2))
    );
    obs.picks = 1;
    obs.id += 1;
    obs.cards[4] = None;
    assert!(matches!(next(&quest, &mut state, &obs), Decision::Stop(_)));
}
