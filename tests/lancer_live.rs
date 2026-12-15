use fgo::{Intent, config, mirror::guard, support::reason, vision::*};
#[test]
fn non_grail_indra_needs_all_other_conditions() {
    let q = config::parse(include_str!("../examples/lancer-v.yaml")).unwrap();
    let mut row = Row {
        y: 0.41,
        name: Some("インドラ".into()),
        np: Some("神の雷".into()),
        grand: Some(true),
        friend: Some(true),
        bond_np50: Some(true),
        level: Some(120),
        np_level: Some(5),
        panel: Some("owned".into()),
        skills: [Some(10); 3],
        class_score: Some(62),
        grand_score: Some(16),
        ..Default::default()
    };
    assert_eq!(reason(&row, &q, None), None);
    row.level = Some(119);
    assert!(reason(&row, &q, None).is_some());
    row.level = Some(120);
    row.friend = None;
    assert!(reason(&row, &q, None).is_some());
}

#[test]
fn calibrated_controls_use_the_correct_origins() {
    let mut a:Observation=serde_json::from_str(r#"{"capture_origins":{"skills":43,"master":117,"cards":86},"id":1,"screen":"battle","ready":[1],"master_open":false,"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
    let tap = |o: &Observation, i| {
        let mut b = o.clone();
        b.id += 1;
        guard(o, &b, i).unwrap().arguments().clone()
    };
    assert_eq!(tap(&a, Intent::Skill(1, 1))["x"], 83);
    assert_eq!(tap(&a, Intent::Skill(1, 1))["y"], 343);
    assert_eq!(tap(&a, Intent::MasterMenu(true))["x"], 767);
    a.master_open = Some(true);
    a.master_ready = vec![1];
    assert_eq!(tap(&a, Intent::MasterSkill(1))["x"], 610);
    a.screen = "cards".into();
    a.nps = vec![1, 3];
    assert_eq!(tap(&a, Intent::Np(3))["x"], 560);
    assert_eq!(tap(&a, Intent::Card(4))["x"], 577);
    a.screen = "support".into();
    a.scroll_position = Some(96);
    assert_eq!(
        tap(&a, Intent::Scroll),
        serde_json::json!({"x":787,"y":175})
    );
    for position in [109, 123, 127, 134] {
        a.scroll_position = Some(position);
        assert_eq!(
            tap(&a, Intent::ScrollBack(96)),
            serde_json::json!({"x":787,"y":145})
        );
    }
    a.scroll_position = Some(123);
    a.end = true;
    a.refresh_ready = true;
    assert_eq!(
        tap(&a, Intent::Refresh),
        serde_json::json!({"x":574,"y":108})
    );
    a.screen = "party".into();
    a.party_ok = true;
    assert_eq!(tap(&a, Intent::Start), serde_json::json!({"x":760,"y":389}));
}

#[test]
fn friend_routes_prioritize_damage_conditions_and_require_confirmation() {
    use fgo::support::{Choice, Search, choose, route};
    let yaml = include_str!("../examples/lancer-v.yaml");
    let q = config::parse(yaml).unwrap();
    let mut r:Row=serde_json::from_str(r#"{"y":0.41,"name":"インドラ","np":"神の雷","grand":true,"friend":true,"bond_np50":true,"level":120,"np_level":2,"skills":[10,10,10],"class_score":62,"grand_score":16,"panel":"owned","ce":48,"mlb":true,"player_alias":"B"}"#).unwrap();
    assert_eq!(route(&r, &q, Some(48)), Some(1));
    assert!(reason(&r, &q, Some(48)).is_none());
    let mut personal = config::parse(yaml).unwrap();
    let mut known = personal.support.routes.remove(1);
    known.player_alias = Some("B".into());
    personal.support.routes.insert(0, known);
    assert_eq!(route(&r, &personal, Some(48)), Some(0));
    r.player_alias = None;
    assert_eq!(route(&r, &personal, Some(48)), None);
    personal.support.routes.truncate(1);
    assert!(reason(&r, &personal, Some(48)).is_some());
    let mut better = r.clone();
    better.np_level = Some(5);
    better.ce = None;
    better.mlb = None;
    assert_eq!(
        choose(
            &[r.clone(), better],
            &q,
            &mut Search {
                ce: Some(48),
                ..Default::default()
            }
        ),
        Choice::Pick(1)
    );
    r.mlb = None;
    assert!(reason(&r, &q, Some(48)).is_some());
    r.np_level = Some(3);
    assert_eq!(route(&r, &q, None), Some(2));
    r.bond_np50 = None;
    assert!(reason(&r, &q, Some(48)).is_some());
    assert!(
        config::parse(&yaml.replace("confirm_departure: true", "confirm_departure: false"))
            .is_err()
    );
    assert!(config::parse(&yaml.replace("runs: 1", "runs: 2")).is_ok());
    assert!(config::parse(&yaml.replace("runs: 1", "runs: unlimited")).is_err());
}

#[test]
fn battle_start_recovery_requires_active_unspent_first_turn() {
    use fgo::{journal::Run, runner::Runner};
    let q = config::parse(include_str!("../examples/lancer-v.yaml")).unwrap();
    let mut r = Runner::new(q, Run::default(), Some(48));
    let mut a:Observation=serde_json::from_str(r#"{"capture_origins":{"skills":43,"master":117,"cards":86},"screen":"battle","wave":1,"turn":1,"master_open":false,"enemies":[1,2,3],"enemy_target":3,"ready":[1,3,5,7,8,9]}"#).unwrap();
    assert!(r.resume_turn_one(&a).is_err());
    r.run.active = true;
    r.run.departure = 1;
    a.turn = Some(2);
    assert!(r.resume_turn_one(&a).is_err());
    a.turn = Some(1);
    a.spent.push(5);
    assert!(r.resume_turn_one(&a).is_err());
    a.ready.clear();
    a.spent = vec![1, 3, 5, 7, 8, 9];
    a.master_spent = vec![1];
    assert!(r.resume_turn_one(&a).is_err());
    a.enemy_target = Some(2);
    let mut buffed = Runner::new(
        config::parse(include_str!("../examples/lancer-v.yaml")).unwrap(),
        r.run.clone(),
        Some(48),
    );
    buffed.resume_turn_one(&a).unwrap();
    a.master_spent.clear();
    assert!(r.resume_turn_one(&a).is_err());
    a.ready = vec![1, 3, 5, 7, 8, 9];
    a.spent.clear();
    a.ready.pop();
    assert!(r.resume_turn_one(&a).is_err());
    a.ready.push(9);
    r.resume_turn_one(&a).unwrap();
    assert_eq!(r.run.departure, 1);
    assert!(r.resume_turn_one(&a).is_err());
}

#[test]
fn results_resume_requires_victory_and_keeps_confirmation() {
    use fgo::{journal::Run, runner::Runner};
    let q = config::parse(&include_str!("../examples/lancer-v.yaml").replace("runs: 1", "runs: 2"))
        .unwrap();
    let mut r = Runner::new(q, Run::default(), Some(48));
    let mut o: Observation = serde_json::from_str(
        r#"{"screen":"repeat","capture_origins":{"skills":43,"master":117,"cards":86}}"#,
    )
    .unwrap();
    assert!(r.resume_results(&o).is_err());
    r.run.departure = 1;
    r.run.wins = 1;
    r.run.last_victory = Some(1);
    o.screen = "support".into();
    assert!(r.resume_results(&o).is_err());
    o.screen = "repeat".into();
    r.resume_results(&o).unwrap();
    assert!(r.needs_confirmation(&o));
    assert_eq!(r.run.departure, 1);
}

#[test]
fn refresh_timer_can_expire_during_scroll_only() {
    let mut a: Observation = serde_json::from_str(r#"{"id":1,"screen":"support","geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
    a.capture_origins = Some(CaptureOrigins {
        skills: 43,
        master: 117,
        cards: 86,
    });
    a.scroll_position = Some(128);
    a.rows.push(Row {
        y: 0.4,
        ..Default::default()
    });
    let mut b = a.clone();
    b.id += 1;
    let mut c = b.clone();
    c.id += 1;
    c.refresh_ready = true;
    for action in [Intent::ScrollBack(96), Intent::Scroll] {
        let tap = guard(&a, &b, action.clone()).unwrap();
        assert!(tap.verify_latest(&c).is_ok());
        assert!(guard(&b, &c, action).is_ok());
        let mut moved = c.clone();
        moved.rows[0].y += 0.1;
        assert!(tap.verify_latest(&moved).is_err());
    }
    assert!(guard(&b, &c, Intent::Refresh).is_err());
    assert!(
        guard(&a, &b, Intent::Pick(0))
            .unwrap()
            .verify_latest(&c)
            .is_err()
    );
}

#[test]
fn pick_is_bound_to_the_same_complete_row_not_unrelated_ocr() {
    let a:Observation=serde_json::from_str(r#"{"id":1,"screen":"support","scroll_position":96,"last_level":100,"end":true,"refresh_ready":true,"rows":[{"y":0.3},{"y":0.61,"fingerprint":"same","name":"インドラ","np_level":5,"friend":true}],"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
    let mut b = a.clone();
    b.id = 2;
    b.rows.remove(0);
    b.last_level = None;
    b.end = false;
    b.refresh_ready = false;
    let tap = guard(&a, &b, Intent::Pick(1)).unwrap();
    assert_eq!(tap.arguments()["y"], 278);
    let mut c = a.clone();
    c.id = 3;
    assert!(tap.verify_latest(&c).is_ok());
    for i in 0..6 {
        let mut changed = c.clone();
        match i {
            0 => changed.rows[1].fingerprint = None,
            1 => changed.rows[1].np_level = Some(1),
            2 => changed.rows[1].y += 0.01,
            3 => changed.scroll_position = Some(97),
            4 => changed.rows[1].friend = None,
            _ => changed.geometry.window = 2,
        }
        assert!(tap.verify_latest(&changed).is_err());
    }
}

#[test]
fn scroll_back_tolerates_a_single_bright_pixel_but_pick_remains_strict() {
    let a: Observation = serde_json::from_str(r#"{"id":1,"screen":"support","capture_origins":{"skills":43,"master":117,"cards":86},"rows":[{"y":0.41,"fingerprint":"same"}],"end":true,"refresh_ready":true,"last_level":100,"scroll_position":129,"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
    let mut b = a.clone();
    b.id += 1;
    let back = guard(&a, &b, Intent::ScrollBack(100)).unwrap();
    let pick = guard(&a, &b, Intent::Pick(0)).unwrap();
    b.id += 1;
    b.scroll_position = Some(130);
    assert!(back.verify_latest(&b).is_ok());
    assert!(pick.verify_latest(&b).is_err());
    b.scroll_position = Some(131);
    assert!(back.verify_latest(&b).is_err());
}

#[test]
fn first_pick_verifies_the_top_row_before_sending() {
    let a: Observation = serde_json::from_str(r#"{"id":1,"screen":"support","scroll_position":96,"rows":[{"y":0.41,"fingerprint":"first"},{"y":0.71,"fingerprint":"second"}],"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
    let mut b = a.clone();
    b.id += 1;
    let pick = guard(&a, &b, Intent::PickFirst(0)).unwrap();
    assert_eq!(pick.arguments()["y"], 200);
    b.id += 1;
    assert!(pick.verify_latest(&b).is_ok());
    b.rows.remove(0);
    assert!(pick.verify_latest(&b).is_err());
    let mut c = b.clone();
    c.id += 1;
    assert!(guard(&b, &c, Intent::PickFirst(0)).is_err());
    b.scroll_position = Some(200);
    c.scroll_position = b.scroll_position;
    let top = guard(&b, &c, Intent::ScrollTop).unwrap();
    assert_eq!(top.arguments(), &serde_json::json!({"x":787, "y":135}));
}

#[test]
#[ignore = "requires private JP frames and a calibrated local catalog"]
fn repeat_only_branch_replays_one_complete_victory_in_a_disposable_journal() {
    use std::process::Command;
    let root = std::path::PathBuf::from(std::env::var_os("FGO_VI_FRAMES").unwrap())
        .canonicalize()
        .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let manifest = tmp.path().join("sequence.json");
    let mut frames = Vec::new();
    for (name, count) in [
        ("karna-support", 4),
        ("k-initial", 4),
        ("k-center", 3),
        ("k-artoria", 3),
        ("k-e1", 3),
        ("k-e3", 3),
        ("k-s2", 3),
        ("k-s3", 3),
        ("k-menu", 3),
        ("k-buffed", 4),
        ("k-cards", 2),
        ("k-np3", 2),
        ("k-np1", 2),
        ("k-result", 3),
        ("ap-repeat", 3),
        ("karna-support", 3),
    ] {
        for i in 0..count {
            frames.push(serde_json::json!({"png":root.join(format!("{name}.png")),
                "points":[868,440],"delay_ms":if i==0 {2100}else{150}}));
        }
    }
    let replay = |frames: &[serde_json::Value]| {
        std::fs::write(&manifest, serde_json::to_vec(frames).unwrap()).unwrap();
        Command::new(env!("CARGO_BIN_EXE_fgo"))
            .args(["replay", "examples/lancer-vi.yaml"])
            .arg(&manifest)
            .arg("--repeat-support")
            .env("PATH", "/nonexistent")
            .output()
            .unwrap()
    };
    let start = std::time::Instant::now();
    let output = replay(&frames);
    eprintln!("48 saved observations in {:?}", start.elapsed());
    assert!(output.status.success(), "private replay failed");
    let json = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter(|s| s.starts_with('{'))
        .map(|s| serde_json::from_str::<serde_json::Value>(s).unwrap())
        .collect::<Vec<_>>();
    let intents = json
        .iter()
        .filter_map(|v| v["intent"].as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        intents,
        [
            "Pick(0)",
            "EnemyTarget(2)",
            "Skill(2, 2)",
            "Skill(1, 1)",
            "Skill(1, 3)",
            "Skill(3, 2)",
            "Skill(3, 3)",
            "MasterMenu(true)",
            "MasterSkill(1)",
            "Attack",
            "Np(3)",
            "Np(1)",
            "Card(2)",
            "Bond",
            "Repeat",
            "Pick(0)"
        ]
    );
    let result = json.last().unwrap();
    assert_eq!(result["initial_wins"], 1);
    assert_eq!(result["wins"], 1);
    assert_eq!(result["planned_count"], 16);
    let interrupted = replay(&frames[4..8]);
    assert!(!interrupted.status.success());
    assert!(!String::from_utf8_lossy(&interrupted.stdout).contains("\"intent\""));
}
