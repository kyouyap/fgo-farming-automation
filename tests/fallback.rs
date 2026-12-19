use fgo::{
    Decision, Intent, config,
    journal::{Event, Journal},
    runner::Runner,
    vision::Observation,
};
use std::{path::Path, time::Duration};

fn active(dir: &Path) -> (Runner, Journal) {
    let mut j = Journal::open(dir).unwrap();
    let id = j.start(Path::new("test.yaml"), "digest").unwrap().id;
    j.apply(&id, Event::ChooseRoute(0)).unwrap();
    let run = j.apply(&id, Event::Depart).unwrap();
    let q = config::parse(include_str!("../examples/lancer-vi.yaml")).unwrap();
    (Runner::new(q, run, Some(48)), j)
}

fn frame(screen: &str) -> Observation {
    let mut o:Observation=serde_json::from_str(r#"{"id":1,"screen":"battle","wave":1,"turn":1,"master_open":false,"enemies":[1,2,3],"enemy_target":2,"ready":[1,3,5,7,9],"capture_origins":{"skills":43,"master":117,"cards":86}}"#).unwrap();
    o.screen = screen.to_owned();
    o
}

#[test]
fn active_battle_blocks_apple_and_unverified_win() {
    for name in [
        "refill_top",
        "refill",
        "confirm",
        "support",
        "battle",
        "cards",
        "unknown",
        "defeat",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (mut r, mut j) = active(dir.path());
        let o = frame(name);
        assert!(r.recover_results(&mut j, &o).is_err());
        if matches!(name, "refill_top" | "refill" | "confirm" | "support") {
            r.resume_turn_one(&frame("battle")).unwrap();
            assert!(matches!(
                r.step(&o, Duration::ZERO, &mut j).unwrap(),
                Decision::Stop(_)
            ));
        }
        let saved = j.get(&r.run.id).unwrap();
        assert!(saved.active && saved.wins == 0 && saved.usage.counts.is_empty());
    }
}

#[test]
fn recovered_victory_not_counted_twice() {
    for name in ["win", "bond_up", "exp", "loot", "repeat"] {
        let dir = tempfile::tempdir().unwrap();
        let (mut r, mut j) = active(dir.path());
        let mut o = frame(name);
        let origins = o.capture_origins.take();
        assert!(r.recover_results(&mut j, &o).is_err());
        o.capture_origins = origins;
        r.recover_results(&mut j, &o).unwrap();
        assert!(r.run.just_won());
        assert!(r.recover_results(&mut j, &o).is_err());
        if name == "loot" {
            assert_eq!(
                r.step(&o, Duration::ZERO, &mut j).unwrap(),
                Decision::Act(Intent::Loot)
            );
        }
        assert_eq!(j.get(&r.run.id).unwrap().wins, 1);
    }
}

#[test]
fn abort_then_win_does_not_block_future_repeat_or_reset_history() {
    let dir = tempfile::tempdir().unwrap();
    let (r, mut j) = active(dir.path());
    let id = &r.run.id;
    assert!(j.resolve_battle(id, 2, true).is_err());
    let aborted = j.resolve_battle(id, 1, false).unwrap();
    assert!(!aborted.just_won());
    assert!(j.resolve_battle(id, 1, true).is_err());
    j.apply(id, Event::Depart).unwrap();
    assert!(j.resolve_battle(id, 1, true).is_err());
    let won = j.resolve_battle(id, 2, true).unwrap();
    assert_eq!((won.wins, won.departure), (1, 2));
    assert!(won.just_won());
    let mut next = Runner::new(r.q, won, Some(48));
    next.resume_repeat_support(&frame("support")).unwrap();
}

#[test]
fn second_turn_without_follow_up_stops_even_when_middle_target_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let (mut r, mut j) = active(dir.path());
    r.q.turns[0].if_enemies_remain = None;
    let mut o = frame("battle");
    r.resume_turn_one(&o).unwrap();
    o.turn = Some(2);
    o.enemy_target = None;
    assert!(
        matches!(r.step(&o,Duration::ZERO,&mut j).unwrap(),Decision::Stop(reason) if reason.contains("追撃指定なし"))
    );
    assert!(r.run.active);
}

#[test]
fn lancer_vi_after_buffs_follows_once_with_normal_cards_only() {
    use fgo::config::Color::*;
    let dir = tempfile::tempdir().unwrap();
    let (mut r, mut j) = active(dir.path());
    let mut o = frame("battle");
    o.spent = std::mem::take(&mut o.ready);
    o.master_spent = vec![1];
    r.resume_turn_one(&o).unwrap();
    for turn in 1..=2 {
        o.id += 1;
        o.screen = "battle".into();
        o.turn = Some(turn);
        if turn == 2 {
            o.enemies = vec![3];
            o.enemy_target = None;
        }
        assert_eq!(
            r.step(&o, Duration::ZERO, &mut j).unwrap(),
            Decision::Act(Intent::Attack)
        );
        o.screen = "cards".into();
        o.cards = [Some(Arts), Some(Quick), Some(Buster), Some(Quick), None];
        o.nps = vec![1, 3];
        let picks = if turn == 1 {
            [Intent::Np(3), Intent::Np(1), Intent::Card(3)]
        } else {
            [Intent::Card(3), Intent::Card(1), Intent::Card(2)]
        };
        for (i, intent) in picks.into_iter().enumerate() {
            o.id += 1;
            o.picks = i as u8;
            assert_eq!(
                r.step(&o, Duration::ZERO, &mut j).unwrap(),
                Decision::Act(intent)
            );
        }
    }
    o.id += 1;
    o.screen = "battle".into();
    o.turn = Some(3);
    assert_eq!(
        r.step(&o, Duration::ZERO, &mut j).unwrap(),
        Decision::Stop("追撃上限")
    );
    assert!(r.run.active);
}

#[test]
fn vi_routes_select_and_restore_the_borrowed_servants_actions() {
    use fgo::support::{Choice, Search, choose, reason};
    let q = config::parse(include_str!("../examples/lancer-vi.yaml")).unwrap();
    let mut o = frame("support");
    let mut row:fgo::vision::Row=serde_json::from_str(r#"{"y":0.41,"name":"インドラ","np":"神の雷","grand":true,"friend":true,"bond_np50":true,"level":120,"np_level":2,"skills":[10,10,10],"class_score":62,"grand_score":16,"panel":"owned","ce":48,"mlb":true}"#).unwrap();
    let mut melu = row.clone();
    melu.name = Some("妖精騎士ランスロット".into());
    melu.np_level = Some(5);
    melu.y = 0.7;
    assert_eq!(
        choose(
            &[row.clone(), melu.clone()],
            &q,
            &mut Search {
                ce: Some(48),
                ..Default::default()
            }
        ),
        Choice::Pick(1)
    );
    let black = row.clone();
    row.ce = None;
    row.mlb = None;
    assert!(reason(&row, &q, Some(48)).is_some());
    row.np_level = Some(5);
    row.bond_np50 = None;
    assert!(reason(&row, &q, Some(48)).is_some());
    row.bond_np50 = Some(true);
    let mut karna = black.clone();
    karna.name = Some("カルナ".into());
    karna.np = Some("日輪よ、死に随え".into());
    karna.class_score = Some(52);
    assert!(reason(&karna, &q, Some(48)).is_some());
    karna.player_alias = Some("K".into());
    assert!(reason(&karna, &q, Some(48)).is_none());
    assert_eq!(
        choose(
            std::slice::from_ref(&karna),
            &q,
            &mut Search {
                ce: Some(48),
                ..Default::default()
            }
        ),
        Choice::Scroll
    );
    for mut low in [melu.clone(), black.clone(), row.clone()] {
        low.class_score = Some(61);
        assert!(reason(&low, &q, Some(48)).is_some());
    }
    for (index, candidate) in [melu, black, row, karna].into_iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let mut j = Journal::open(dir.path()).unwrap();
        let id = j.start(Path::new("test.yaml"), "digest").unwrap().id;
        j.apply(&id, Event::Depart).unwrap();
        let run = j.apply(&id, Event::Victory).unwrap();
        let mut r = Runner::new(q.clone(), run, Some(48));
        o.rows = vec![candidate];
        o.id = 1;
        o.scroll_position = Some(96);
        o.end = false;
        let rows = std::mem::take(&mut o.rows);
        r.resume_repeat_support(&o).unwrap();
        assert_eq!(
            r.step(&o, Duration::ZERO, &mut j).unwrap(),
            Decision::Act(Intent::Scroll)
        );
        o.id += 1;
        o.rows = rows;
        o.scroll_position = Some(127);
        o.end = true;
        o.refresh_ready = true;
        assert_eq!(
            r.step(&o, Duration::ZERO, &mut j).unwrap(),
            Decision::Act(Intent::ScrollBack(96))
        );
        o.id += 1;
        o.scroll_position = Some(105);
        assert_eq!(
            r.step(&o, Duration::ZERO, &mut j).unwrap(),
            Decision::Act(Intent::Pick(0))
        );
        assert!(r.run.active && r.run.repeat_support_pending);
        assert_eq!(r.run.battle_route, Some(index));
        assert!(j.apply(&id, Event::Depart).is_err());
        let run = j.get(&id).unwrap();
        assert_eq!(run.departure, 2);
        assert_eq!(run.battle_route, Some(index));
        let mut resumed = Runner::new(q.clone(), run, Some(48));
        let mut battle = frame("battle");
        if index > 0 {
            battle.ready = serde_json::from_str("[1,3,5,7,8,9]").unwrap();
        }
        resumed.resume_turn_one(&battle).unwrap();
        assert_eq!(resumed.q.party, r.q.party);
        assert_eq!(
            resumed.q.turns[0].actions.len(),
            if matches!(index, 1 | 2) { 10 } else { 9 }
        );
    }
}

#[test]
fn karna_resume_only_after_a_verified_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let (r, mut j) = active(dir.path());
    let mut run = r.run.clone();
    run.battle_route = Some(3);
    let mut o = frame("battle");
    o.ready = vec![3, 8, 9];
    o.spent = vec![1, 5];
    for i in 0..5 {
        let mut changed = o.clone();
        match i {
            0 => changed.spent = vec![3, 5],
            1 => changed.ready.push(1),
            2 => changed.ready.clear(),
            3 => changed.enemy_target = Some(3),
            _ => changed.master_spent.push(1),
        }
        assert!(
            Runner::new(r.q.clone(), run.clone(), Some(48))
                .resume_turn_one(&changed)
                .is_err()
        );
    }
    let mut resumed = Runner::new(r.q, run, Some(48));
    resumed.resume_turn_one(&o).unwrap();
    assert_eq!(
        resumed.step(&o, Duration::ZERO, &mut j).unwrap(),
        Decision::Act(Intent::Skill(1, 3))
    );
}

#[test]
fn bond_prompt_permits_only_one_extra_touch_after_the_tally() {
    let dir = tempfile::tempdir().unwrap();
    let (mut runner, mut journal) = active(dir.path());
    let mut obs = frame("win");
    runner.recover_results(&mut journal, &obs).unwrap();
    for (id, prompt, seconds, tap) in [
        (2, false, 0, true),
        (3, false, 7, false),
        (4, true, 3, false),
        (5, true, 4, true),
        (6, true, 8, false),
    ] {
        obs.id = id;
        obs.bond_prompt = prompt;
        let next = runner
            .step(&obs, Duration::from_secs(seconds), &mut journal)
            .unwrap();
        assert_eq!(matches!(next, Decision::Act(Intent::Bond)), tap);
    }
    assert_eq!(runner.run.wins, 1);
}

#[test]
fn mirrored_exp_only_retries_once_after_verified_prompt_and_then_explains_next_step() {
    for drift in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut runner, mut journal) = active(dir.path());
        let mut obs = frame("exp");
        obs.geometry = fgo::mirror::Geometry {
            window: 17,
            points_size: [868, 440],
            pixels: [868, 440],
            rect: [98, 39, 697, 392],
            ..Default::default()
        };
        runner.recover_results(&mut journal, &obs).unwrap();
        for (id, prompt, seconds, expected) in [
            (2, false, 0, Decision::Wait),
            (3, true, 1, Decision::Act(Intent::Exp)),
            (4, true, 2, Decision::Wait),
            (
                5,
                true,
                4,
                if drift {
                    Decision::Wait
                } else {
                    Decision::Act(Intent::Exp)
                },
            ),
        ] {
            obs.id = id;
            obs.exp_prompt = prompt;
            if drift && id == 5 {
                obs.pause_epoch += 1;
            }
            assert_eq!(
                runner
                    .step(&obs, Duration::from_secs(seconds), &mut journal)
                    .unwrap(),
                expected
            );
        }
        obs.id += 1;
        let result = runner
            .step(&obs, Duration::from_secs(12), &mut journal)
            .unwrap();
        assert!(
            matches!(result, Decision::Stop(reason) if reason.contains("経験値") && reason.contains("次:"))
        );
        assert_eq!(runner.run.wins, 1);
        assert!(runner.run.usage.counts.is_empty());
    }
}

#[test]
fn bounded_no_refill_can_resume_only_a_recorded_win_at_the_exact_exp_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let (mut runner, mut journal) = active(dir.path());
    runner.run = journal.apply(&runner.run.id, Event::Victory).unwrap();
    runner.q.confirm_departure = false;
    runner.q.runs = config::Runs::Count(2);
    runner.q.apples.clear();
    runner.q.allow_quartz = false;
    let mut obs = frame("exp");
    obs.geometry = fgo::mirror::Geometry {
        window: 17,
        points_size: [868, 440],
        pixels: [868, 440],
        rect: [98, 39, 697, 392],
        ..Default::default()
    };
    assert!(runner.resume_results(&obs).is_err());
    obs.exp_prompt = true;
    runner.recover_results(&mut journal, &obs).unwrap();
    assert_eq!(runner.run.wins, 1);
}

#[test]
fn resuming_opening_turn_with_automatic_casts_requires_manual_resolution() {
    let dir = tempfile::tempdir().unwrap();
    let (mut r, _) = active(dir.path());
    let yaml = include_str!("../examples/lancer-vi.yaml").replace(
        "    if_enemies_remain:",
        "    auto_casts: {nps: [{np: 2}]}\n    if_enemies_remain:",
    );
    r.q = config::parse(&yaml).unwrap();
    let error = r.resume_turn_one(&frame("battle")).unwrap_err();
    assert!(error.to_string().contains("自動発動"));
}

#[test]
fn opening_adoption_requires_matching_complete_buff_prefix_and_never_spends_resources() {
    let mut q = config::parse(include_str!("../examples/lancer-vi.yaml")).unwrap();
    q.runs = config::Runs::Count(1);
    q.apples.clear();
    q.allow_quartz = false;
    q.command_spell = None;
    q.initial_refill = false;
    q.support.routes.clear();
    q.shuffle = None;
    q.auto_choose_target = false;
    q.turns[0].auto_casts = Default::default();
    q.turns[0].actions = vec![
        config::Action::Skill {
            skill: config::Skill {
                servant: 1,
                slot: 1,
                target: Some(2),
            },
        },
        config::Action::Np { np: 1 },
    ];
    let mut o = frame("battle");
    o.geometry = fgo::mirror::Geometry {
        window: 17,
        points_size: [868, 440],
        pixels: [868, 440],
        rect: [98, 39, 697, 392],
        ..Default::default()
    };
    o.spent = vec![1];
    o.ready.retain(|key| *key != 1);
    assert!(Runner::verified_opening_takeover(&q, &o).is_ok());
    o.spent.push(2);
    assert!(Runner::verified_opening_takeover(&q, &o).is_err());
    o.spent.pop();
    o.screen = "cards".into();
    assert!(Runner::verified_opening_takeover(&q, &o).is_err());
    o.screen = "battle".into();
    q.allow_quartz = true;
    assert!(Runner::verified_opening_takeover(&q, &o).is_err());
}

#[test]
fn no_refill_reports_ap_shortage_when_repeat_opens_upper_picker() {
    let dir = tempfile::tempdir().unwrap();
    let (mut runner, mut journal) = active(dir.path());
    runner.q.apples.clear();
    runner.q.natural_ap_wait_secs = None;
    runner
        .recover_results(&mut journal, &frame("repeat"))
        .unwrap();
    assert_eq!(
        runner
            .step(&frame("repeat"), Duration::ZERO, &mut journal)
            .unwrap(),
        Decision::Act(Intent::Repeat)
    );
    let mut refill = frame("refill_top");
    refill.id = 2;
    assert!(
        matches!(runner.step(&refill, Duration::from_secs(1), &mut journal).unwrap(),
              Decision::Stop(reason) if reason.contains("AP不足") && reason.contains("次:"))
    );
    assert!(runner.run.usage.counts.is_empty());
}
