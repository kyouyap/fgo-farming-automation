use fgo::{Intent, mirror::*, vision::*};
fn geometry() -> Geometry {
    let f: serde_json::Value = serde_json::from_str(include_str!("data/mcp.json")).unwrap();
    let mut g = Geometry::parse(
        f["status"].as_str().unwrap(),
        f["summary"].as_str().unwrap(),
        42,
    )
    .unwrap();
    g.rect = [120, 0, 2160, 1200];
    g
}
#[test]
fn retina_once() {
    let g = geometry();
    assert_eq!(g.points([0.25, 0.5]).unwrap(), [330, 300]);
    assert!(g.points([-1., 0.5]).is_err());
}

#[test]
fn taller_capture_uses_width_for_both_axes() {
    let status = "Connected — mirroring active (window: 1200x600 pt, pos=(12,50), landscape)";
    let summary = "Screenshot: 2400x1280 px showing the whole 1200x600 pt window (2 px per point).";
    let mut g = Geometry::parse(status, summary, 42).unwrap();
    assert_eq!(g.points([0.25, 0.5]).unwrap(), [300, 320]);
    assert!(g.points([0.25, 0.95]).is_err());
    assert!(g.points([0.25, 1199.0 / 1280.0]).is_err());

    g.rect = [120, 60, 2160, 1200];
    assert_eq!(g.points([0.25, 0.5]).unwrap(), [330, 330]);
    g.rect[3] += 30;
    assert!(g.points([0.25, 0.5]).is_err());
}

#[test]
fn taller_capture_taps_and_swipes_use_window_points_once() {
    let mut g = geometry();
    g.pixels[1] = 1280;
    g.rect[1] = 40;
    let before = Observation {
        id: 1,
        screen: "support".into(),
        geometry: g,
        rows: vec![Row {
            y: 0.4,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut next = before.clone();
    next.id += 1;
    let tap = guard(&before, &next, Intent::Pick(0)).unwrap();
    assert_eq!(tap.arguments(), &serde_json::json!({"x":492,"y":260}));
    let swipe = guard(&before, &next, Intent::Scroll).unwrap();
    assert_eq!(
        swipe.arguments(),
        &serde_json::json!({
            "from_x":578,"from_y":506,"to_x":578,"to_y":254,"duration_ms":470,"expect_change":true
        })
    );
    next.id += 1;
    next.geometry.pixels[1] += 1;
    assert!(tap.verify_latest(&next).is_err());
    assert!(swipe.verify_latest(&next).is_err());
}
#[test]
fn stale_capture() {
    let a = Observation {
        id: 1,
        screen: "support".into(),
        geometry: geometry(),
        rows: vec![Row {
            y: 0.4,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut b = a.clone();
    assert!(guard(&a, &b, Intent::Pick(0)).is_err());
    b.id = 2;
    let tap = guard(&a, &b, Intent::Pick(0)).unwrap();
    assert_eq!(tap.method(), "tap");
    assert!(tap.arguments().get("image_size").is_none());
    let swipe = guard(&a, &b, Intent::Scroll).unwrap();
    assert_eq!(swipe.arguments()["expect_change"], true);
    for i in 0..6 {
        let mut changed = b.clone();
        match i {
            0 => changed.geometry.window += 1,
            1 => changed.geometry.origin[0] += 1,
            2 => changed.geometry.pixels[1] += 1,
            3 => changed.geometry.rect[0] += 1,
            4 => changed.rows[0].y += 0.2,
            _ => changed.screen = "unknown".into(),
        }
        assert!(guard(&a, &changed, Intent::Pick(0)).is_err());
    }
    for status in [
        "Paused — locked",
        "Not running",
        "Connected — mirroring active (window: 600x1200 pt, pos=(12,50), portrait)",
    ] {
        assert!(Geometry::parse(status, "", 42).is_err())
    }
}
#[test]
fn mock_transport_has_one_send() {
    let mut sent = Vec::new();
    let before = Observation {
        id: 10,
        screen: "support".into(),
        geometry: geometry(),
        ..Default::default()
    };
    let mut after = before.clone();
    after.id += 1;
    let approved = guard(&before, &after, Intent::Scroll).unwrap();
    let err = approved.deliver(|name, args| {
        sent.push((name.to_string(), args));
        anyhow::bail!("response lost")
    });
    assert!(err.is_err());
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "swipe");
    assert_eq!(sent[0].1["from_y"], 486);
    assert_eq!(sent[0].1["expect_change"], true);
}

#[test]
fn final_frame_must_match_before_send() {
    let a = Observation {
        id: 1,
        screen: "support".into(),
        geometry: geometry(),
        rows: vec![Row {
            y: 0.4,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut b = a.clone();
    b.id += 1;
    let checked = guard(&a, &b, Intent::Pick(0)).unwrap();
    assert!(checked.verify_latest(&b).is_err());
    b.id += 1;
    assert!(checked.verify_latest(&b).is_ok());
    for i in 0..4 {
        let mut changed = b.clone();
        match i {
            0 => changed.geometry.rect[0] += 5,
            1 => changed.geometry.pixels[0] *= 2,
            2 => changed.screen = "party".into(),
            _ => changed.rows[0].fingerprint = Some("different player".into()),
        }
        assert!(checked.verify_latest(&changed).is_err());
    }
}

#[test]
fn animation_skip_only_accepts_the_verified_skill_animation() {
    let battle = Observation {
        id: 10,
        screen: "battle".into(),
        geometry: geometry(),
        capture_origins: Some(CaptureOrigins {
            skills: 43,
            master: 117,
            cards: 86,
        }),
        wave: Some(1),
        turn: Some(1),
        ..Default::default()
    };
    let mut animation = battle.clone();
    animation.id += 1;
    animation.screen = "skill_animation".into();
    for change in [
        |o: &mut Observation| o.screen_overlap = true,
        |o: &mut Observation| o.mirror_canvas = Some([0, 0, 868, 440]),
    ] {
        let mut altered = animation.clone();
        change(&mut altered);
        assert!(guard_animation_skip(&battle, &altered).is_err());
        let mut altered = battle.clone();
        change(&mut altered);
        assert!(guard_animation_skip(&altered, &animation).is_err());
    }
    let skip = guard_animation_skip(&battle, &animation).unwrap();
    assert_eq!(skip.method(), "tap");
    assert_eq!(skip.arguments(), &serde_json::json!({"x":276,"y":336}));

    animation.id += 1;
    assert!(skip.verify_latest(&animation).is_ok());
    for change in [
        |o: &mut Observation| o.screen = "battle".into(),
        |o: &mut Observation| o.geometry.rect[0] += 1,
        |o: &mut Observation| o.turn = Some(2),
    ] {
        let mut changed = animation.clone();
        changed.id += 1;
        change(&mut changed);
        assert!(skip.verify_latest(&changed).is_err());
    }
    assert!(guard_animation_skip(&animation, &animation).is_err());
}

#[test]
fn mismatch_reports_field_names_without_row_contents() {
    let before = Observation {
        id: 1,
        screen: "support".into(),
        geometry: geometry(),
        rows: vec![Row {
            player_alias: Some("private".into()),
            fingerprint: Some("private-hash".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut after = before.clone();
    after.id += 1;
    after.rows[0].fingerprint = Some("changed-hash".into());
    let error = match guard(&before, &after, Intent::Scroll) {
        Ok(_) => panic!("the changed support row must reject the gesture"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("[rows]"));
    assert!(!error.contains("private"));
    assert!(!error.contains("changed-hash"));
}

#[test]
fn battle_controls_follow_hud_and_window_geometry() {
    let mut o = Observation {
        screen: "battle".into(),
        wave: Some(1),
        turn: Some(1),
        geometry: geometry(),
        master_open: Some(false),
        enemies: vec![1, 2, 3],
        enemy_target: Some(3),
        ..Default::default()
    };
    let check = |a: &Observation, intent| {
        let mut b = a.clone();
        b.id += 1;
        guard(a, &b, intent)
    };
    let point = |a: &Observation, intent| {
        let tap = check(a, intent).unwrap();
        [
            tap.arguments()["x"].as_u64().unwrap(),
            tap.arguments()["y"].as_u64().unwrap(),
        ]
    };
    assert!(matches!(point(&o, Intent::EnemyTarget(2)), [348, 27 | 28]));
    assert!(check(&o, Intent::EnemyTarget(3)).is_err());
    assert!(check(&o, Intent::EnemyTarget(4)).is_err());
    assert_eq!(point(&o, Intent::MasterMenu(true)), [1068, 260]);
    assert!(check(&o, Intent::MasterSkill(1)).is_err());
    o.master_open = Some(true);
    o.master_ready = vec![1, 2, 3];
    assert!(check(&o, Intent::MasterMenu(true)).is_err());
    assert!(check(&o, Intent::EnemyTarget(2)).is_err());
    assert!(check(&o, Intent::Attack).is_err());
    assert_eq!(point(&o, Intent::MasterSkill(1)), [825, 262]);
    assert_eq!(point(&o, Intent::MasterSkill(3)), [976, 262]);
    let tap = check(&o, Intent::MasterSkill(1)).unwrap();
    o.id = 3;
    o.master_spent = vec![1];
    assert!(tap.verify_latest(&o).is_err());
    assert!(check(&o, Intent::MasterSkill(1)).is_err());
    o.master_open = None;
    assert!(check(&o, Intent::MasterMenu(false)).is_err());
}

#[test]
fn empty_scrollbar_jitter_does_not_relax_candidate_checks() {
    let mut a = Observation {
        id: 1,
        screen: "support".into(),
        geometry: geometry(),
        capture_origins: Some(CaptureOrigins {
            skills: 43,
            master: 117,
            cards: 86,
        }),
        scroll_position: Some(105),
        refresh_ready: true,
        end: true,
        ..Default::default()
    };
    let mut b = a.clone();
    b.id = 2;
    b.scroll_position = Some(106);
    assert!(guard(&a, &b, Intent::Refresh).is_ok());
    b.scroll_position = Some(107);
    assert!(guard(&a, &b, Intent::Refresh).is_err());
    b.scroll_position = Some(106);
    a.rows.push(Row {
        y: 0.4,
        ..Default::default()
    });
    b.rows = a.rows.clone();
    assert!(guard(&a, &b, Intent::Pick(0)).is_err());
    let refresh = guard(&a, &b, Intent::Refresh).unwrap();
    b.id += 1;
    b.scroll_position = Some(105);
    refresh.verify_latest(&b).unwrap();
    b.rows[0].y += 0.1;
    assert!(refresh.verify_latest(&b).is_err());
}

#[test]
fn phone_use_reports_a_disconnect_before_image_parsing() {
    let status = "Paused — the window says “iPhoneが使用されました” “iPhoneが使用されたためiPhoneミラーリングが終了しました。";
    let err = Geometry::parse(status, "", 42).unwrap_err().to_string();
    assert!(err.contains("iPhone本体の使用"), "{err}");
}

#[test]
fn enemy_clear_requires_third_card_and_fresh_identical_confirmation() {
    let mut cards = Observation {
        id: 20,
        screen: "cards".into(),
        geometry: geometry(),
        capture_origins: Some(CaptureOrigins {
            skills: 43,
            master: 117,
            cards: 86,
        }),
        picks: 1,
        ..Default::default()
    };
    let mut clear = cards.clone();
    clear.id += 1;
    clear.screen = "enemy_clear".into();
    clear.picks = 0;
    assert!(guard_animation_skip(&cards, &clear).is_err());
    cards.picks = 2;
    let mut overlap = clear.clone();
    overlap.screen_overlap = true;
    assert!(guard_animation_skip(&cards, &overlap).is_err());
    let skip = guard_animation_skip(&cards, &clear).unwrap();
    assert!(skip.verify_latest(&clear).is_err());
    clear.id += 1;
    assert!(skip.verify_latest(&clear).is_ok());
    for screen in [
        "skill_animation",
        "battle",
        "win",
        "bond_up",
        "repeat",
        "unknown",
    ] {
        clear.screen = screen.into();
        assert!(skip.verify_latest(&clear).is_err());
        assert!(guard_animation_skip(&cards, &clear).is_err());
    }
}

#[test]
fn swipe_uses_the_validated_loot_track_on_the_cards_origin_at_both_scales() {
    use fgo::loot_pages::{Page, Row};
    for scale in [1, 2] {
        let row = Row {
            counts: Default::default(),
            samples: vec![100; 252],
        };
        let o = Observation {
            screen: "loot".into(),
            geometry: Geometry {
                window: 9,
                origin: [0, 0],
                points_size: [868, 440],
                pixels: [868 * scale, 440 * scale],
                rect: [98, 39, 697, 392].map(|v| v * scale),
            },
            capture_origins: Some(CaptureOrigins {
                skills: 43 * scale,
                master: 117 * scale,
                cards: 86 * scale,
            }),
            loot_page: Some(Page {
                index: 0,
                rows: [row.clone(), row],
                drag: Some([250, 322]),
            }),
            ..Default::default()
        };
        let mut check = o.clone();
        check.id = 1;
        let swipe = guard(&o, &check, Intent::LootScroll).unwrap();
        let x = swipe.arguments()["from_x"].as_u64().unwrap();
        assert!((713..=715).contains(&x));
        assert!(swipe.arguments()["from_y"].as_u64() < swipe.arguments()["to_y"].as_u64());
        check.id = 2;
        check.loot_page.as_mut().unwrap().drag = None;
        assert!(swipe.verify_latest(&check).is_err());
        assert!(guard(&o, &check, Intent::LootScroll).is_err());
    }
}

#[test]
fn calibrated_mirror_selects_the_same_window_point_at_one_x_and_retina() {
    use serde_json::{Value, json};
    // The same 868x440 pt mirroring window, captured at 1x and 2x pixels.
    let frame = |scale: u32, screen: &str, extra: &Value| {
        let mut o = json!({
            "id": 1,
            "screen": screen,
            "capture_origins": {"skills": 43 * scale, "master": 117 * scale, "cards": 86 * scale},
            "geometry": {
                "window": 1,
                "points_size": [868, 440],
                "pixels": [868 * scale, 440 * scale],
                "rect": [98 * scale, 39 * scale, 697 * scale, 392 * scale],
            },
        });
        let fields = o.as_object_mut().unwrap();
        fields.extend(extra.as_object().unwrap().clone());
        serde_json::from_value::<Observation>(o).unwrap()
    };
    let tap = |scale: u32, screen: &str, extra: &Value, intent: Intent| {
        let before = frame(scale, screen, extra);
        let mut now = before.clone();
        now.id += 1;
        let checked = guard(&before, &now, intent).unwrap();
        (checked.method().to_string(), checked.arguments().clone())
    };
    let list = json!({"scroll_position": 200});
    let battle = json!({"master_open": false, "enemies": [1, 2, 3], "enemy_target": 3});
    let hand = json!({"nps": [1]});
    for (screen, extra, intent) in [
        ("support", &list, Intent::ScrollTop),
        ("support", &list, Intent::Scroll),
        (
            "support",
            &json!({"scroll_position": 96, "refresh_ready": true}),
            Intent::Refresh,
        ),
        (
            "support",
            &json!({"scroll_position": 200, "rows": [{"y": 0.47, "fingerprint": "row"}]}),
            Intent::Pick(0),
        ),
        ("party", &json!({"party_ok": true}), Intent::Start),
        ("battle", &battle, Intent::Skill(2, 3)),
        ("battle", &battle, Intent::MasterMenu(true)),
        ("battle", &battle, Intent::EnemyTarget(2)),
        ("battle", &battle, Intent::Attack),
        ("cards", &hand, Intent::Card(1)),
        ("cards", &hand, Intent::Np(1)),
        ("win", &json!({}), Intent::Bond),
        ("exp", &json!({"exp_prompt": true}), Intent::Exp),
        ("loot", &json!({}), Intent::Loot),
        ("repeat", &json!({}), Intent::Repeat),
    ] {
        let one_x = tap(1, screen, extra, intent.clone());
        let retina = tap(2, screen, extra, intent.clone());
        assert_eq!(one_x, retina, "{screen} {intent:?}");
    }
}
